# Git for Windows' own sh: its installer leaves it out of the PATH. (`[windows] set shell`, which
# replaces this setting, is unknown to the just of Ubuntu and Debian)
set windows-shell := ["C:/Program Files/Git/bin/sh.exe", "-cu"]

# rustup's cargo, found in the very terminal that ran `just install`, and before any other
# (no home_directory(): the just 1.21 of Ubuntu 24.04 lacks it)
home := env_var_or_default("USERPROFILE", env_var_or_default("HOME", ""))
export PATH := env_var_or_default("CARGO_HOME", home / ".cargo") / "bin" + (if os_family() == "windows" { ";" } else { ":" }) + env_var("PATH")

# This folder, with `/` on Windows too: sh would eat the `\` of a path
root := replace(justfile_directory(), '\', '/')

# On Windows, Bevy is linked in the binary, as in a release: as a library it exports more symbols
# than a DLL may (65535)
features := if os_family() == "windows" { "--no-default-features" } else { "" }

# Lists the recipes (bare `just` must never do anything destructive).
default:
    @just --list

# Installs all that `just play` needs: the system packages, Rust and its toolchain, on Linux, macOS
# and Windows (tools/dev/install.sh). Run again, it installs only what is missing.
install:
    sh tools/dev/install.sh

remove-game-folders:
    rm -rf .run

create-game-folders:
    # The run folders were in appdata/ before: keep their worlds
    if [ -d appdata ] && [ ! -e .run ]; then mv appdata .run; fi
    mkdir -p .run

    # client 1
    mkdir -p .run/client-1 .run/client-1/saves

    # client 2
    mkdir -p .run/client-2 .run/client-2/saves


debug: create-game-folders
    tools/dev/cargo.sh build

release: create-game-folders
    tools/dev/cargo.sh build --release --no-default-features

# Runs the client at release speed with a fast rebuild (the `play` profile). Built through
# tools/dev/cargo.sh first, so that cargo-gc drops the stale `play` builds; `cargo run` then
# only starts it. Extra arguments go to the client.
play *args: create-game-folders
    tools/dev/cargo.sh build --profile play --package rustcraft-game --bin client {{features}}
    cargo run --profile play --package rustcraft-game --bin client {{features}} -- \
        --game-folder-path {{root}}/.run/client-1 \
        --assets-folder-path {{root}}/assets {{args}}

# The `release` profile, Bevy linked statically and no file watchers. Slow to rebuild (1 to
# 3 min after an edit): iterate with `just play`. Extra arguments go to the client.
# Runs the client as the players get it, for the best frame rate.
play-release *args: create-game-folders
    cargo run --release --no-default-features --package rustcraft-game --bin client -- \
        --game-folder-path {{root}}/.run/client-1 \
        --assets-folder-path {{root}}/assets {{args}}

# The cargo profile of `just client`: `dev`, `play` (release speed, quick to
# rebuild) or `release`, set before the recipe: `just profile=play client 2`.
profile := "dev"

# Runs client N, with its own game folder (.run/client-N) and its own name (PlayerOne,
# PlayerTwo, then PlayerN): several clients on one machine. Extra arguments go to the client.
# RUST_LOG replaces the debug logs of our crates.
client n="1" *args="": create-game-folders
    mkdir -p {{root}}/.run/client-{{n}}/saves
    RUST_LOG="${RUST_LOG:-client=debug,shared=debug,rc_audio=debug,rc_core=debug,rc_perf=debug,warn}" \
    cargo run --profile {{profile}} --package rustcraft-game --bin client {{features}} -- \
        --game-folder-path {{root}}/.run/client-{{n}} \
        --assets-folder-path {{root}}/assets \
        --player-name {{ if n == "1" { "PlayerOne" } else if n == "2" { "PlayerTwo" } else { "Player" + n } }} {{args}}

generate-release-folder: create-game-folders
    tools/dev/cargo.sh build --release --no-default-features

    # create folder
    mkdir -p release
    mkdir -p release release/saves release/data release/bin

    # the assets, as the game reads them from its data folder
    cp -r assets/. release/data/

    # add other files 
    cp CHANGELOG.md release/
    cp LICENSE.txt release/
    cp docs/ASSETS.md release/

    # copy paste binaries 
    cp target/release/client release/bin/rustcraft

    # the launcher of the desktop, which names the icon in assets/icons/hicolor
    if [ "$(uname -s)" = Linux ]; then cp ops/linux/rustcraft.desktop release/; fi

# The tasks of the repository written in Rust (tools/xtask), also `cargo xtask <task>`:
#   just xtask changelog          checks the fragments of changelog.d/ and prints the next version
#   just xtask release 0.27.0     assembles them into docs/releases/, CHANGELOG.md and the version
#                                 of the crates; no commit, no tag, no pull request
#   just xtask protocol [--check] regenerates docs/reference/protocol.md from crates/protocol/changes/
#                                 (a release does it too)
#   just xtask docs [--check]     writes the generated pages of docs/reference/ (also `just docs`)
#   just xtask layers             checks that each crate depends only on lower layers
#   just xtask size               lists the source files over 1500 lines
xtask *args:
    cargo run --quiet --package xtask -- {{args}}

# Writes the generated pages of docs/reference/ (cli.md, commands.md, modapi.md) from the code;
# `just docs --check` only tells which differ. See `cargo xtask help`.
docs *args:
    cargo run --quiet --package xtask -- docs {{args}}

# Installs the icon and the launcher of the game for this user: on Wayland, GNOME and KDE show
# the icon of a window only through the desktop file named after its app id (`rustcraft`). The
# launcher runs `just play` in this checkout; EXEC replaces that command.
desktop-entry exec=("just --justfile " + justfile() + " play"):
    #!/usr/bin/env sh
    set -e
    share="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$share/icons" "$share/applications"
    cp -r assets/icons/hicolor "$share/icons/"
    sed 's|^Exec=.*|Exec={{exec}}|' ops/linux/rustcraft.desktop > "$share/applications/rustcraft.desktop"
    gtk-update-icon-cache -q -t "$share/icons/hicolor" 2>/dev/null || true
    update-desktop-database -q "$share/applications" 2>/dev/null || true
    echo "Installed the icon and the launcher in $share"

# Runs the client headless under gamescope for SECONDS with the Bevy Remote Protocol on
# http://127.0.0.1:15702 (the `brp` feature), for an agent to drive it and take screenshots of it.
# Run it in the background; docs/how-to/brp.md lists the calls. Extra arguments go to the client.
brp seconds="240" *args="": create-game-folders
    tools/dev/headless.sh {{seconds}} cargo run --package rustcraft-game --bin client --features brp -- \
        --game-folder-path {{root}}/.run/client-1 \
        --assets-folder-path {{root}}/assets --player-name PlayerOne {{args}}

# Writes the tokens of Braise, the look of every product (assets/ui/braise.toml), into
# apps/web/ui/tokens.css, apps/launcher/src/ui/theme.rs (module `c`) and assets/ui/theme.ron;
# `just tokens --check` only tells which differ (the CI runs it).
tokens *args:
    python3 tools/dev/tokens.py {{args}}

# The generators of the assets (`tools/assetgen/`, a uv project): `just assetgen list`, `just assetgen
# run <target>...`, `just assetgen check` (what assets/ and tools/assetgen/assetgen/manifest.toml
# disagree on, without running anything), `audio-lint`, `sound-master`. Needs uv; uv fetches the
# pinned numpy, scipy, Pillow and fontTools (uv.lock) on the first run.
assetgen *args:
    nice -n 19 uv run --quiet --project tools/assetgen assetgen {{args}}

# Checks the sounds and the music of assets/ (`tools/assetgen/audio_lint.py`): each true peak under its
# family's ceiling, and no harsh 2-5 kHz band. Needs ffmpeg, and a Python with numpy and scipy
# (`PYTHON=... just audio-lint`, or `just assetgen audio-lint`, which brings its own). Extra
# arguments: `--tsv FILE` (every measure), path prefixes.
audio-lint *args:
    nice -n 19 "${PYTHON:-python3}" tools/assetgen/audio_lint.py {{args}}

# The game in a browser page (apps/web/play/README.md): builds the site into target/web-site (the
# `play` profile; `--release` for a release, `--dist` for the build of rustcraft.dev), then serves
# it on a free port of 127.0.0.1 until Ctrl+C. Open the address it prints in Chrome (WebGPU).
web *args:
    tools/dev/web-build.sh {{args}}
    python3 tools/dev/web-serve.py

# `cargo check` of the page's crates for wasm32-unknown-unknown, as `just prepush` and the CI run it.
web-check:
    tools/dev/web-build.sh --check

# The sites of rustcraft.dev (apps/web/README.md), in their one bun workspace: installs it, then
# runs a script of apps/web/package.json, `build` (every app) by default: `just sites check`,
# `just sites dev:wiki`, `just sites build:admin`. Not the browser game: that is `just web`.
sites script="build" *args="":
    cd apps/web && bun install --frozen-lockfile && bun run {{script}} {{args}}

# The game on Android (apps/android/README.md): builds the APK, installs it on the phone or the
# emulator adb sees, starts it and follows its log. The client's options after `--`:
# `--abi x86_64` for the emulator, `--release` for a release APK.
android *args:
    tools/dev/android.sh run {{args}}

# The APK alone, printed at the end (tools/dev/android.sh build): same options as `just android`.
android-build *args:
    tools/dev/android.sh build {{args}}

# `cargo check` of the Android app's library for arm64, as `just prepush` and the CI run it.
android-check:
    tools/dev/android.sh check

# Opens the site `just web` built in Chrome on the real GPU, headless (gamescope), for SECONDS:
# screenshots and the console in target/web-chrome/, and a summary of the problems found
# (tools/dev/web-chrome.py --help for the clicks, the keys and the rest).
web-chrome seconds="40" *args="":
    tools/dev/headless.sh $(( {{seconds}} + 30 )) python3 tools/dev/web-chrome.py --seconds {{seconds}} {{args}}

# The perf viewer (tools/perf-viewer/): the performance reports of .run/*/perf-reports, and of
# the FOLDERS given (game folders or their perf-reports), drawn in the browser from the .json the
# game writes beside each report. Served on http://127.0.0.1:8765 until Ctrl+C.
perf-viewer *folders:
    python3 tools/perf-viewer/serve.py {{folders}}

# The digest of the players' performance telemetry for an agent (apps/hub/README.md, "Performance
# telemetry"): everything since DAY (YYYY-MM-DD, UTC), or the last 24 hours. Reads a token of the
# web admin's Performance page from RUSTCRAFT_TELEMETRY_TOKEN, from the hub RUSTCRAFT_HUB.
telemetry-digest day="":
    #!/usr/bin/env bash
    set -euo pipefail
    : "${RUSTCRAFT_TELEMETRY_TOKEN:?set RUSTCRAFT_TELEMETRY_TOKEN to a token made in the web admin}"
    hub="${RUSTCRAFT_HUB:-https://hub.rustcraft.dev}"
    since=""
    if [ -n "{{day}}" ]; then since="?since={{day}}T00:00:00Z"; fi
    curl -sS --fail-with-body -H "Authorization: Bearer $RUSTCRAFT_TELEMETRY_TOKEN" \
        "$hub/v1/admin/telemetry/digest$since"

# The report of a crash of the game, in plain text: its panics with their stacks, the signal,
# what it was doing, its log. RUN is the id the digest gives; without one, the crashes of the
# last 14 days. Reads the same token as telemetry-digest.
crash run="":
    #!/usr/bin/env bash
    set -euo pipefail
    : "${RUSTCRAFT_TELEMETRY_TOKEN:?set RUSTCRAFT_TELEMETRY_TOKEN to a token made in the web admin}"
    hub="${RUSTCRAFT_HUB:-https://hub.rustcraft.dev}/v1/admin/telemetry"
    get() { curl -sS --fail-with-body -H "Authorization: Bearer $RUSTCRAFT_TELEMETRY_TOKEN" "$1"; }
    if [ -n "{{run}}" ]; then
        get "$hub/runs/{{run}}/text"
    else
        get "$hub/crashes?days=14" | python3 -c '
    import json, sys, time
    for c in json.load(sys.stdin)["crashes"]:
        at = time.strftime("%Y-%m-%d %H:%M", time.gmtime(c["ended_at"]))
        who = c["player"] or c["realm"] or "anonymous"
        print(c["run"], at, who, c["platform"], c["build_version"], c["signature"], sep="  ")
    '
    fi

# Fmt, clippy and the whole suite; returns at once when the tree already passed.
# `just check --force` runs it anyway.
check *args:
    tools/dev/check.sh {{args}}

# Every test. Each client draws with lavapipe, whose threads default to one per core: with 16
# clients at once, 8 each spend less CPU on keeping them busy, and 4 slow the tests of the shaders
# past their waits. The client's tests run through cargo-nextest when it is installed: the longest
# scenes start first, and an end-to-end test takes two places (.config/nextest.toml).
test:
    #!/usr/bin/env bash
    set -u
    tools/dev/cargo.sh test --workspace --no-run --quiet || exit 1
    export LP_NUM_THREADS="${LP_NUM_THREADS:-8}"
    if cargo nextest --version >/dev/null 2>&1; then
        tools/dev/cargo.sh nextest run -p client --no-fail-fast --cargo-quiet
    else
        echo "test: cargo-nextest is not installed, the client's tests run with cargo test" >&2
        tools/dev/cargo.sh test -p client
    fi

test-fast:
    tools/dev/check.sh test-fast

# Profile `smoke` of .config/nextest.toml; with `just test-fast`, what the CI holds a push on
# (every end-to-end test runs each night). Needs cargo-nextest (`cargo install cargo-nextest
# --locked`). Extra arguments go to nextest.
# The client's smoke tests: ~100 end-to-end tests, one per screen and mode, as the CI at each push
test-smoke *args:
    #!/usr/bin/env bash
    set -eu
    LP_NUM_THREADS="${LP_NUM_THREADS:-8}" tools/dev/cargo.sh nextest run -p client --lib --profile smoke {{args}}

# What the CI refuses first, in a minute or two: the tests a diff adds that freeze the content
# (tools/dev/test-hygiene.sh), the formatting of the root and of the hub, and clippy on what changed
# since origin/main (tools/dev/prepush.sh).
prepush:
    tools/dev/prepush.sh

# Refuses a diff that adds a fragile test: a golden, a screenshot assertion, a literal count of
# ten or more, a literal text locator in e2e/ ("Writing tests" in AGENTS.md). Argument: the base
# of the diff, `git merge-base HEAD origin/main` by default. Its own test:
# tools/dev/test-hygiene-selftest.sh.
test-hygiene *args:
    tools/dev/test-hygiene.sh {{args}}

# Makes git run `just prepush` before each push, in every worktree of this clone (they share
# .git/hooks). `git push --no-verify` skips it. Leaves another pre-push hook alone.
install-hooks:
    #!/usr/bin/env bash
    set -eu
    hook="$(git rev-parse --path-format=absolute --git-common-dir)/hooks/pre-push"
    marker="# rustcraft: tools/dev/prepush.sh"
    # The hook installed before tools/ was named after scripts/prepush.sh: ours too
    if [ -e "$hook" ] && ! grep -qF "$marker" "$hook" \
        && ! grep -qF "# rustcraft: scripts/prepush.sh" "$hook"; then
        echo "install-hooks: $hook exists and is not ours; left alone" >&2
        exit 1
    fi
    mkdir -p "$(dirname "$hook")"
    printf '#!/bin/sh\n%s\nexec "$(git rev-parse --show-toplevel)/tools/dev/prepush.sh"\n' "$marker" > "$hook"
    chmod +x "$hook"
    echo "install-hooks: $hook runs tools/dev/prepush.sh before each push"

# Runs the client under the Dioxus CLI with hot patching: a saved change to a system's body is
# patched into the running game, and the screen shown is rebuilt (the menu screen, or the HUD and
# the pause menu). Needs dioxus-cli 0.7.10 (`cargo install dioxus-cli --version 0.7.10 --locked`).
# Extra arguments go to dx: `--interactive=false` prints a plain log. A tool for the owner, who
# runs it on the desktop; agents run it headless only, as
# `tools/dev/headless.sh 240 just hot --interactive=false`. See docs/how-to/hot-reload.md.
hot *dx_args: create-game-folders
    # dx needs the linker arguments of a fresh build of the client: without this, a client left
    # unchanged since the last `just hot` fails to start ("Missing linker args for fat link")
    touch crates/game/src/main.rs
    BEVY_ASSET_ROOT="{{root}}/crates/client" \
    RUST_LOG="${RUST_LOG:-info,bevy_ecs::system=debug,wgpu=error,naga=warn}" \
    dx serve --hot-patch {{dx_args}} \
        -p rustcraft-game --bin client --no-default-features --features hot \
        "--args=--game-folder-path {{root}}/.run/client-1 --assets-folder-path {{root}}/assets --player-name PlayerOne"

# --- Hygiene tools, local only: none of them runs in the CI. Each says how to install its tool.

# Spelling of the code and of the docs (.typos.toml). `just typos -w` writes the corrections.
typos *args:
    #!/usr/bin/env bash
    set -eu
    command -v typos >/dev/null || { echo "typos: not installed; cargo install typos-cli --locked (or a release of https://github.com/crate-ci/typos)" >&2; exit 127; }
    typos --config .typos.toml {{args}}

# Formatting of the root workspace's manifests and of the tools' configurations (.taplo.toml).
# `just toml-fmt --fix` rewrites them.
toml-fmt *args:
    #!/usr/bin/env bash
    set -eu
    command -v taplo >/dev/null || { echo "toml-fmt: taplo is not installed; cargo install taplo-cli --locked (or a release of https://github.com/tamasfe/taplo)" >&2; exit 127; }
    if [ "{{args}}" = "--fix" ]; then taplo fmt --config .taplo.toml; else taplo fmt --config .taplo.toml --check --diff {{args}}; fi

# Advisories, licenses and sources of the dependencies (.cargo/deny.toml). Compiles nothing, reads the
# advisory database from the network. The hub: `just deny --manifest-path apps/hub/Cargo.toml`.
deny *args:
    #!/usr/bin/env bash
    set -eu
    cargo deny --version >/dev/null 2>&1 || { echo "deny: cargo-deny is not installed; cargo install cargo-deny --locked (or a release of https://github.com/EmbarkStudios/cargo-deny)" >&2; exit 127; }
    # named, as the hub's manifest is not beside it
    cargo deny --locked {{args}} check --config "{{root}}/.cargo/deny.toml"

# Dependencies a crate declares and never uses. Reads the sources, compiles nothing.
machete *args:
    #!/usr/bin/env bash
    set -eu
    cargo machete --version >/dev/null 2>&1 || { echo "machete: cargo-machete is not installed; cargo install cargo-machete --locked" >&2; exit 127; }
    cargo machete {{args}}

# The three that need no build, one after the other; the first missing tool stops it.
hygiene: typos toml-fmt deny
