#!/usr/bin/env python3
"""What the workflow Check (.github/workflows/check.yml) runs for a diff: its job `plan`.

Each changed file belongs to parts of the repository (`RULES`, the first rule that matches a file
wins); each job of Check runs when one of its parts changed. A file that no rule names runs
everything, and `test_ci_plan.py` checks that every tracked file is named, so that a new folder
is classified on purpose rather than by accident.

    ci_plan.py --head SHA --base SHA          a pull request: the diff since the merge base
    ci_plan.py --head SHA --candidate SHA...  a push of main: the diff since the first candidate
                                              that is an ancestor of SHA (the commits of the
                                              last green runs of Check, newest first); none of
                                              them: everything
    ci_plan.py --all REASON                   everything (workflow_dispatch, a diff unreadable)
    ci_plan.py --none                         none of the parts (a scheduled run)
    ci_plan.py --with e2e_full --with install the runs of a schedule or asked by hand
    ci_plan.py --classify FILE...             the parts of each file, for a person

The verdict goes to $GITHUB_OUTPUT (`<part>=true|false`, `base=`) and a table of it to
$GITHUB_STEP_SUMMARY when they are set, and to the standard output always.
"""

from __future__ import annotations

import argparse
import fnmatch
import os
import subprocess
import sys

# The parts that a diff turns on. `hygiene` is not among them: its job runs on every diff.
PARTS = (
    "game",  # the Rust of the root workspace: every job of the game, fmt and clippy included
    "content",  # data the game reads or embeds: the game's tests and builds, not fmt nor clippy
    "hub",  # apps/hub, the web admin, and the crates the hub builds with
    "launcher",
    "web",  # the browser game (apps/web/play): the client's check for wasm32
    "site",  # the sites of apps/web: no job checks them yet
    "mobile",  # Android and iOS: the check of the Android library
    "audio",  # the sounds and the music: their lint
    "docs",  # no job: the docs are read by people (the generated pages are `content`)
    "install",  # tools/dev/install.sh: the install on new machines
    "ci",  # .github: everything but the install and the nightly e2e
)

# Extra runs that no diff turns on, only a schedule or a person (`--with`).
EXTRAS = ("e2e_full", "install")

# What `ci` turns on.
CI_PARTS = tuple(p for p in PARTS if p not in ("install", "ci"))

NONE: tuple[str, ...] = ()

# (pattern, parts), the first match wins. A pattern ending in `/**` names a folder and all it
# holds; otherwise it is an fnmatch pattern on the whole path (`*` crosses `/`).
RULES: tuple[tuple[str, tuple[str, ...]], ...] = (
    (".github/**", ("ci",)),
    # the crates of the root workspace that something else builds too
    ("crates/protocol/**", ("game", "hub")),
    ("crates/android/**", ("game", "mobile")),
    ("crates/ios/**", ("game", "mobile")),
    ("crates/web/**", ("game", "web")),
    ("crates/**", ("game",)),
    ("vendor/**", ("game",)),
    ("Cargo.toml", ("game",)),
    ("Cargo.lock", ("game",)),
    (".config/**", ("game",)),
    ("rust-toolchain.toml", ("game", "hub", "launcher")),
    (".cargo/**", ("game", "hub", "launcher")),
    ("assets/sounds/**", ("audio", "content")),
    ("assets/music/**", ("audio", "content")),
    ("assets/**", ("content",)),
    ("games/**", ("content",)),
    # what the game's build and its tests read: the fragments of the changelog
    # (crates/game/build.rs), the release notes, the generated reference pages (a client test
    # compares commands.md with the code)
    ("changelog.d/**", ("content",)),
    ("CHANGELOG.md", ("content",)),
    ("docs/releases/**", ("content",)),
    ("docs/reference/**", ("content",)),
    # the tools
    ("tools/xtask/**", ("game",)),
    ("tools/dev/install.sh", ("install",)),
    ("tools/dev/web-*", ("web",)),
    ("tools/dev/android.sh", ("mobile",)),
    ("tools/dev/ios.sh", ("mobile",)),
    # what the job test-hygiene tests, on every diff
    ("tools/dev/test-hygiene*", NONE),
    ("tools/dev/tokens.py", NONE),
    ("tools/dev/test_release_scripts.py", NONE),
    ("tools/dev/generate_release.py", NONE),
    ("tools/dev/nightly_release.py", NONE),
    ("tools/dev/launcher_index.py", NONE),
    ("tools/dev/launcher_version.py", NONE),
    ("tools/dev/ci_plan.py", NONE),
    ("tools/dev/test_ci_plan.py", NONE),
    ("tools/dev/test-autoupdate.sh", NONE),
    ("tools/dev/test-actions.sh", NONE),
    # tools of a person's desk, that no job runs
    ("tools/dev/claude_traces.py", NONE),
    ("tools/dev/codebase_stats.py", NONE),
    ("tools/dev/worldgen_preview.py", NONE),
    ("tools/dev/panorama.sh", NONE),
    ("tools/dev/prepush.sh", NONE),
    ("tools/dev/__pycache__/**", NONE),
    # the scripts the game's jobs run (cargo.sh, prepush.sh...)
    ("tools/dev/**", ("game",)),
    ("tools/assetgen/sound_master.py", ("audio",)),
    ("tools/assetgen/audio_lint.py", ("audio",)),
    ("tools/assetgen/**", NONE),
    ("tools/bench-rim/**", NONE),
    ("tools/perf-viewer/**", ("hub",)),
    # the products built apart
    ("apps/hub/**", ("hub",)),
    ("apps/web/admin/**", ("hub",)),
    # what the admin builds with besides its folder: the workspace of the sites, apps/web/ui,
    # their shared configuration and the account's skins (apps/hub/Dockerfile)
    ("apps/web/package.json", ("hub", "site")),
    ("apps/web/bun.lock", ("hub", "site")),
    ("apps/web/bunfig.toml", ("hub", "site")),
    ("apps/web/ui/**", ("hub", "site")),
    ("apps/web/config/**", ("hub", "site")),
    ("apps/web/account/static/skins/**", ("hub", "site")),
    ("apps/web/play/**", ("web",)),
    ("apps/web/**", ("site",)),
    ("apps/launcher/**", ("launcher",)),
    ("apps/android/**", ("mobile",)),
    # the executor of the web admin's actions, whose lists a test of the hub reads
    ("ops/systemd/rustcraft-actions.sh", ("hub",)),
    # what goes to a machine: built and checked by the workflows that publish (Docker Image)
    ("ops/**", NONE),
    (".dockerignore", NONE),
    # the docs, and what no job reads
    ("docs/**", ("docs",)),
    ("*.md", ("docs",)),
    ("Justfile", NONE),
    ("LICENSE.txt", NONE),
    ("screenshots/**", NONE),
    (".claude/**", NONE),
    (".vscode/**", NONE),
    (".gitignore", NONE),
    (".gitattributes", NONE),
    (".taplo.toml", NONE),
    (".typos.toml", NONE),
)


def _matches(pattern: str, path: str) -> bool:
    if pattern.endswith("/**"):
        return path.startswith(pattern[:-2])
    return fnmatch.fnmatchcase(path, pattern)


def parts_of(path: str) -> tuple[str, ...] | None:
    """The parts of one file, or None when no rule names it."""
    for pattern, parts in RULES:
        if _matches(pattern, path):
            return parts
    return None


def plan(files: list[str]) -> tuple[dict[str, bool], dict[str, list[str]]]:
    """The parts the files turn on, and the files of each part (`?` for those no rule names)."""
    on = {part: False for part in PARTS}
    why: dict[str, list[str]] = {}
    for path in files:
        parts = parts_of(path)
        if parts is None:
            parts = ("?",)
        for part in parts:
            why.setdefault(part, []).append(path)
            if part == "?":
                on.update({p: True for p in PARTS if p != "install"})
            elif part == "ci":
                on.update({p: True for p in CI_PARTS})
                on["ci"] = True
            else:
                on[part] = True
    return on, why


def everything() -> dict[str, bool]:
    return {part: part != "install" for part in PARTS}


def git(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run(["git", *args], capture_output=True, text=True)


def is_ancestor(old: str, new: str) -> bool:
    return git("merge-base", "--is-ancestor", old, new).returncode == 0


def changed_files(base: str, head: str) -> list[str] | None:
    """The files changed since the merge base of `base` and `head`; None when git cannot tell."""
    result = git("diff", "--name-only", "--no-renames", f"{base}...{head}")
    if result.returncode != 0:
        return None
    return [line for line in result.stdout.splitlines() if line]


def choose_base(head: str, base: str | None, candidates: list[str]) -> str | None:
    for candidate in candidates:
        if candidate and is_ancestor(candidate, head):
            return candidate
    if base and git("cat-file", "-e", f"{base}^{{commit}}").returncode == 0:
        return base
    return None


def write(
    on: dict[str, bool],
    extras: dict[str, bool],
    base: str,
    reason: str,
    why: dict[str, list[str]],
):
    outputs = dict(on)
    # `install` is a part (its script changed) or an extra (the schedule of the week): one output
    outputs["install"] = on["install"] or extras["install"]
    outputs["e2e_full"] = extras["e2e_full"]
    lines = [f"{name}={'true' if value else 'false'}" for name, value in outputs.items()]
    lines.append(f"base={base}")
    print("\n".join(lines))
    print(f"reason: {reason}")
    if out := os.environ.get("GITHUB_OUTPUT"):
        with open(out, "a") as f:
            f.write("\n".join(lines) + "\n")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a") as f:
            f.write(f"### Plan\n\n{reason}\n\n| Part | Runs | Files (first 5) |\n|---|---|---|\n")
            for line in lines:
                name, value = line.split("=", 1)
                if name == "base":
                    continue
                files = why.get(name, [])
                shown = ", ".join(f"`{p}`" for p in files[:5])
                if len(files) > 5:
                    shown += f" and {len(files) - 5} more"
                f.write(f"| {name} | {value} | {shown} |\n")
            if why.get("?"):
                unnamed = ", ".join(why["?"][:10])
                f.write(f"\nNamed by no rule of ci_plan.py, so everything runs: {unnamed}\n")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--base")
    parser.add_argument("--candidate", action="append", default=[])
    parser.add_argument("--all", metavar="REASON")
    parser.add_argument("--none", action="store_true")
    parser.add_argument("--with", dest="extras", action="append", default=[], choices=EXTRAS)
    parser.add_argument("--classify", nargs="+", metavar="FILE")
    args = parser.parse_args(argv)

    if args.classify:
        for path in args.classify:
            parts = parts_of(path)
            named = "(no rule: everything)" if parts is None else " ".join(parts) or "(none)"
            print(f"{path}\t{named}")
        return 0

    extras = {extra: extra in args.extras for extra in EXTRAS}
    why: dict[str, list[str]] = {}
    base = ""
    if args.none:
        on, reason = {part: False for part in PARTS}, "a run of the schedule: only its own jobs"
    elif args.all:
        on, reason = everything(), f"everything: {args.all}"
    else:
        # candidates may come as one argument of several lines (the output of `gh api --jq`)
        candidates = [c for arg in args.candidate for c in arg.split()]
        chosen = choose_base(args.head, args.base, candidates)
        files = changed_files(chosen, args.head) if chosen else None
        if files is None:
            on = everything()
            if chosen:
                reason = f"everything: git cannot diff {chosen[:8]}...{args.head[:8]}"
            else:
                reason = "everything: no base to compare with"
        else:
            base = chosen
            on, why = plan(files)
            reason = f"{len(files)} files changed since {chosen[:8]}"
    write(on, extras, base, reason, why)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
