#!/bin/bash
# The tests of ops/systemd/rustcraft-autoupdate.sh: what it decides (`--dry-run`) against a
# GitHub of files, in a repository and an update folder of a temporary directory. Nothing of the
# machine is read: curl, systemctl and docker are stand-ins put first on the PATH.
#
#   tools/dev/test-autoupdate.sh
#
# The commits: c0, the running images (`built`); c1 and c2, two changes of the server.
set -uo pipefail

script=$(cd "$(dirname "$0")/../.." && pwd)/ops/systemd/rustcraft-autoupdate.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/bin" "$work/state"
# GitHub's API: $FAKE/<the path after repos/OWNER/REPO/, its / as _>.json, or a failure (curl -f)
cat > "$work/bin/curl" << 'EOF'
#!/bin/bash
url=${!#}
path=${url#https://api.github.com/repos/*/*/}
path=${path%%\?*}
file=$FAKE/${path//\//_}.json
[[ -f $file ]] || exit 22
cat "$file"
EOF
printf '#!/bin/sh\necho inactive\n' > "$work/bin/systemctl"
printf '#!/bin/sh\nexit 0\n' > "$work/bin/docker"
chmod +x "$work/bin/"*

git_() { git -C "$work/repo" -c user.name=test -c user.email=test@test "$@"; }
git init -q --bare "$work/origin.git"
git init -q -b main "$work/repo"
git_ remote add origin "$work/origin.git"
git_ commit -q --allow-empty -m c0
C0=$(git_ rev-parse HEAD)
mkdir -p "$work/repo/crates/shared"
echo 1 > "$work/repo/crates/shared/lib.rs"
git_ add -A && git_ commit -q -m c1
C1=$(git_ rev-parse HEAD)
echo 2 > "$work/repo/crates/shared/lib.rs"
git_ commit -q -am c2
C2=$(git_ rev-parse HEAD)
git_ push -q origin main
echo "$C0" > "$work/state/built"

export PATH=$work/bin:$PATH REPO=$work/repo STATE=$work/state FAKE=$work/fake

# runs NAME ID:SHA:STATUS:CONCLUSION... : the runs of the workflow NAME, newest first
runs() {
    local name=$1 run id sha status conclusion sep=
    shift
    {
        printf '{"workflow_runs": ['
        for run in "$@"; do
            IFS=: read -r id sha status conclusion <<< "$run"
            [[ $conclusion == - ]] && conclusion=null || conclusion="\"$conclusion\""
            printf '%s{"id": %s, "head_sha": "%s", "status": "%s", "conclusion": %s}' \
                "$sep" "$id" "$sha" "$status" "$conclusion"
            sep=,
        done
        printf ']}\n'
    } > "$FAKE/actions_workflows_${name}_runs.json"
}

# jobs ID NAME:CONCLUSION... : the jobs of the run ID, without steps
jobs() {
    local id=$1 job name conclusion sep=
    shift
    {
        printf '{"jobs": ['
        for job in "$@"; do
            IFS=: read -r name conclusion <<< "$job"
            printf '%s{"name": "%s", "conclusion": "%s", "steps": []}' "$sep" "$name" "$conclusion"
            sep=,
        done
        printf ']}\n'
    } > "$FAKE/actions_runs_${id}_jobs.json"
}

# legacy_jobs ID CONCLUSION: a run of ci.yml whose unit tests of the server gave CONCLUSION
legacy_jobs() {
    cat > "$FAKE/actions_runs_$1_jobs.json" << EOF
{"jobs": [
  {"name": "fmt", "conclusion": "success", "steps": []},
  {"name": "clippy", "conclusion": "success", "steps": [{"name": "Run clippy", "conclusion": "success"}]},
  {"name": "client-unit", "conclusion": "failure", "steps": []},
  {"name": "shared-server", "conclusion": "failure", "steps": [
    {"name": "Build the mods", "conclusion": "success"},
    {"name": "Run the tests of shared and the Codex", "conclusion": "success"},
    {"name": "Run the unit tests of the server", "conclusion": "$2"},
    {"name": "Run the integration tests of the server", "conclusion": "success"}]}
]}
EOF
}

fresh() {
    rm -rf "$FAKE" "$STATE"
    mkdir -p "$FAKE" "$STATE"
    echo "$C0" > "$STATE/built"
}

failed=0 passed=0
# expect NAME PATTERN: one run of the script decides what PATTERN (an extended regex) says
expect() {
    local output
    output=$("$script" --dry-run 2>&1)
    if grep -Eq -- "$2" <<< "$output"; then
        passed=$((passed + 1))
    else
        failed=$((failed + 1))
        printf 'FAIL %s\n  wanted: %s\n  got:\n%s\n' "$1" "$2" "$(sed 's/^/    /' <<< "$output")"
    fi
}

fresh
runs check.yml "20:$C2:in_progress:-" "10:$C1:completed:success"
jobs 10 plan:success client-unit:skipped deploy-ok:success ok:success
expect "a green run deploys its commit, not the newer one still checked" "would ask for update .* of ${C1:0:8}"

fresh
runs check.yml "20:$C2:completed:failure"
jobs 20 client-e2e:failure shared-server:success deploy-ok:success ok:failure
expect "a red client does not hold the server back" "would ask for update .* of ${C2:0:8}"

fresh
runs check.yml "20:$C2:completed:failure"
jobs 20 shared-server:failure deploy-ok:failure ok:failure
expect "a red server is not deployed" "ci-red ${C2:0:8} Check failed: deploy-ok: failure"

fresh
runs check.yml "20:$C2:completed:success"
jobs 20 ok:success
expect "a run without the job deploy-ok deploys nothing and says why" "ci-red ${C2:0:8} Check failed: no job deploy-ok"

fresh
runs check.yml "20:$C2:completed:cancelled" "10:$C1:completed:success"
jobs 10 deploy-ok:success
expect "a cancelled run is passed over" "would ask for update .* of ${C1:0:8}"

fresh
runs check.yml "20:$C2:queued:-"
expect "nothing ended yet: it waits" "waiting ${C2:0:8} the CI has not ended"

fresh
runs ci.yml "5:$C2:completed:failure"
legacy_jobs 5 success
runs hub.yml
runs docker-image.yml
expect "before check.yml, the steps of ci.yml decide, the client left aside" "would ask for update .* of ${C2:0:8}"

legacy_jobs 5 failure
expect "before check.yml, a red step of the server is not deployed" "ci-red ${C2:0:8} .*Run the unit tests of the server: failure"

legacy_jobs 5 success
runs hub.yml "6:$C2:in_progress:-"
expect "before check.yml, it waits for the workflow Hub" "waiting ${C2:0:8} hub.yml has not ended"

fresh
runs check.yml
runs ci.yml "5:$C1:completed:success"
legacy_jobs 5 success
runs hub.yml
runs docker-image.yml
expect "Check without a run yet: the newest commit of ci.yml goes" "would ask for update .* of ${C1:0:8}"

fresh
expect "GitHub's API does not answer" "api-error - GitHub's API did not answer"

fresh
runs check.yml "10:$C2:completed:success"
jobs 10 deploy-ok:success
echo "$C2 update 1 failed" > "$STATE/autoupdate.rejected"
expect "a commit an update failed on is not deployed again" "skipped ${C2:0:8}"

fresh
touch "$STATE/autoupdate.paused"
expect "paused, it does nothing" "^paused "

fresh
echo "$C2" > "$STATE/built"
expect "nothing new since the running images" "^idle ${C2:0:8}"

if "$script" --paths "$C0" "$C1" | grep -qx crates/shared/lib.rs; then
    passed=$((passed + 1))
else
    failed=$((failed + 1))
    echo "FAIL --paths does not list a change of the server"
fi

echo "test-autoupdate: $passed passed, $failed failed"
((failed == 0))
