#!/usr/bin/env python3
"""Builds the archive of the game for this system, Linux, Windows or macOS, in the current folder:

    python3 tools/dev/generate_release.py <name>

writes rustcraft-<name>-linux-x86_64.tar.gz, rustcraft-<name>-windows-x86_64.zip or
rustcraft-<name>-macos-aarch64.tar.gz (Apple silicon, signed ad hoc only). <name> is the tag
of a release (v0.27) or the channel (nightly), whose archives keep one name. The game and the
game says the version of RUSTCRAFT_VERSION (as `cargo xtask version` prints it), else that of the
workspace; version.txt says it too. --no-compression leaves the folder instead of the archive.

An archive that lacks a file the game needs is refused.
"""

import argparse
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path

# What every archive holds, beside the binary and the packs
FILES = ["version.txt", "LICENSE.txt", "CHANGELOG.md", "ASSETS.md", "data/credits.txt"]
BINARIES = ["bin/rustcraft"]
# Where the packs of the repository go in an archive (`generate-release-folder` of the Justfile)
PACKS = {"assets/content": "data/content", "games": "data/network"}
# The archive of each system, `<system>-<processor>`, as nightly_release.ARCHIVES names it
TARGETS = {"linux": "linux-x86_64", "windows": "windows-x86_64", "darwin": "macos-aarch64"}


def names_in(archive):
    """The paths of the files of an archive, from its root."""
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as opened:
            names = opened.namelist()
    else:
        with tarfile.open(archive) as opened:
            names = opened.getnames()
    return {name.removeprefix("./") for name in names}


def missing(names, windows):
    """What an archive that holds `names` lacks to play."""
    suffix = ".exe" if windows else ""
    wanted = FILES + [binary + suffix for binary in BINARIES]
    return [name for name in wanted if name not in names]


def sign_ad_hoc(release):
    """Signs the binaries of macOS ad hoc (`codesign -s -`), with no identity: Apple silicon runs
    no binary unsigned. The linker signs them already; signed again here, so that a step that
    changed them after it cannot leave one that macOS kills at start. Not notarized: Gatekeeper
    blocks the archive downloaded until the player lets it through (docs/play/install.md)."""
    for binary in BINARIES:
        path = release / binary
        subprocess.run(["codesign", "--force", "--sign", "-", path], check=True)
        subprocess.run(["codesign", "--verify", "--strict", path], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__.partition("\n")[0])
    parser.add_argument("name", help="what the archive is named after: v0.27, nightly")
    parser.add_argument("--no-compression", action="store_true", help="leave the folder")
    args = parser.parse_args()

    system = platform.system().lower()
    if system not in TARGETS:
        sys.exit("Only Linux, Windows and macOS have an archive")
    if system == "darwin" and platform.machine() != "arm64":
        sys.exit("The archive of macOS is built on Apple silicon")
    folder = Path(f"rustcraft-{args.name}-{TARGETS[system]}")
    if Path("release").exists() or folder.exists():
        sys.exit(f"release/ or {folder}/ is left from another build: remove it first")

    # the commit built, which is not always the one GitHub names in GITHUB_SHA
    env = dict(os.environ)
    if not env.get("RUSTCRAFT_COMMIT"):
        head = ["git", "rev-parse", "--short=7", "HEAD"]
        env["RUSTCRAFT_COMMIT"] = subprocess.check_output(head, text=True).strip()
    subprocess.run(["just", "generate-release-folder"], check=True, env=env)
    version = env.get("RUSTCRAFT_VERSION") or args.name
    Path("release", "version.txt").write_text(version)
    if system == "darwin":
        sign_ad_hoc(Path("release"))
    shutil.move("release", folder)
    if args.no_compression:
        print(f"{folder}/: {version}")
        return

    kind = "zip" if system == "windows" else "gztar"
    archive = Path(shutil.make_archive(str(folder), kind, root_dir=folder))
    lacking = missing(names_in(archive), system == "windows")
    if lacking:
        archive.unlink()
        sys.exit(f"{archive.name} lacks {', '.join(lacking)}")
    print(f"{archive.name}: {version}")


if __name__ == "__main__":
    main()
