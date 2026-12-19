#!/usr/bin/env python3
"""Publishes the nightly: the GitHub pre-release `nightly` and its tag.
Run by .github/workflows/nightly.yml, with `gh` logged in:

    nightly_release.py publish --version V --commit SHA --notes FILE --dist DIR
        [--protocol-id N --protocol-hash 0xHEX] [--world-format N]
        [--launcher-version V --launcher-key PEM]
    nightly_release.py rollback

The archives keep their names from one night to the next, so a nightly replaces the one before. It
is never replaced file by file: the new one is uploaded whole to a draft, which nobody sees, and
checked; then the two are swapped, the old one becoming the draft `nightly-previous`. If the swap
fails, the old one is put back. `rollback` swaps the nightly with `nightly-previous` again.

Once published, the nightly is also kept under its own version in the release `nightly-builds`,
which the launcher downloads from (tools/dev/launcher_index.py): its archives, notes and a JSON
that describes it, for KEEP_DAYS days, and the launcher's binaries, replaced each night. `dist`
holds the launcher's files beside the archives when they were built: its binaries, AppImage and
macOS bundle (LAUNCHERS), which the launchers installed update from, and its installer for Windows
and disk image for macOS (INSTALLERS), for a first install only. Every system is required: a night
that lacks one of its archives publishes nothing, and one that lacks a file of LAUNCHERS keeps no
launcher.

The launcher's files are kept only signed: `--launcher-key` is the ed25519 private key (PEM,
PKCS#8, as `openssl genpkey -algorithm ed25519` writes it) whose public key the launcher embeds
(PUBLIC_KEY_HEX in apps/launcher/src/selfupdate.rs). The signature of each file of LAUNCHERS, in
rustcraft-launcher.json, is that of `signed_message()`: the launcher refuses a new launcher without
a valid one. The installers are not signed: the launcher never runs them.

Each version of the launcher also gets a release of its own, `launcher-v<version>` (LAUNCHER_TAG),
made the first night that version is built and never replaced: its binaries, installer and
signatures as that night built them. It is never `latest`, which stays the game's: the game's tags
are `v<version>`, and its release workflow (release.yml) runs on `v*` only.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from pathlib import Path

TAG = "nightly"
# The names the drafts go by: a draft makes no tag
NEXT = "nightly-next"
PREVIOUS = "nightly-previous"
SUMS = "SHA256SUMS.txt"

# The release the launcher reads, and how long it keeps a nightly
BUILDS = "nightly-builds"
KEEP_DAYS = 14
BUILDS_TITLE = "Builds for the launcher"
BUILDS_NOTES = (
    "Not a version of the game to download by hand: the files the rustcraft launcher reads. "
    "`index.json` lists the versions it can install; each nightly is kept here under its own "
    f"version, and removed {KEEP_DAYS} days after a newer one. To play, take the latest release "
    "or the launcher.\n"
)
# The end of the name of an archive, after `rustcraft-<name>-`, by its key in the index's `files`
# (the system and the processor, apps/launcher/src/paths.rs `platform_key`)
ARCHIVES = {
    "linux-x86_64": "linux-x86_64.tar.gz",
    "windows-x86_64": "windows-x86_64.zip",
    "macos-aarch64": "macos-aarch64.tar.gz",
}
LAUNCHER = "rustcraft-launcher"
# The launcher's files it updates itself from, by their key in the index's `launcher.files`, which
# is also the system their signature names: the bare binaries, the AppImage, which an AppImage
# takes (apps/launcher/src/paths.rs, APPIMAGE_PLATFORM), and on macOS the bundle `rustcraft
# Launcher.app` in a tar.gz (apps/launcher/packaging/macos/package.sh). The launchers 0.1.0 and 0.2
# know the first two
LAUNCHERS = {
    "linux-x86_64": f"{LAUNCHER}-linux-x86_64",
    "windows-x86_64": f"{LAUNCHER}-windows-x86_64.exe",
    "linux-x86_64-appimage": f"{LAUNCHER}-linux-x86_64.AppImage",
    "macos-aarch64": f"{LAUNCHER}-macos-aarch64.app.tar.gz",
}
# Beside them, for a first install only (the site links to them): never in the index, not signed
INSTALLERS = [f"{LAUNCHER}-windows-x86_64-setup.exe", f"{LAUNCHER}-macos-aarch64.dmg"]
# The tag of the release of a version of the launcher: never `v...`, which are the game's
LAUNCHER_TAG = "launcher-v{}"
# Where the launcher embeds the public key its updates are checked with
LAUNCHER_KEY_SOURCE = Path(__file__).resolve().parents[2] / "apps/launcher/src/selfupdate.rs"


class GitHub:
    """The calls this script makes, through `gh`."""

    def __init__(self, repository):
        self.repository = repository

    def api(self, method, path, body=None):
        command = ["gh", "api", "--method", method, f"repos/{self.repository}/{path}"]
        if body is not None:
            command += ["--input", "-"]
        sent = None if body is None else json.dumps(body)
        out = subprocess.run(command, input=sent, text=True, check=True, stdout=subprocess.PIPE)
        return json.loads(out.stdout) if out.stdout.strip() else None

    def releases(self):
        path = f"repos/{self.repository}/releases?per_page=100"
        command = ["gh", "api", "--paginate", "--slurp", path]
        pages = json.loads(subprocess.check_output(command, text=True))
        return [release for page in pages for release in page]

    def edit_release(self, release, **fields):
        return self.api("PATCH", f"releases/{release['id']}", fields)

    def delete_release(self, release):
        self.api("DELETE", f"releases/{release['id']}")

    def draft(self, tag, commit, title, notes, files):
        command = ["gh", "release", "create", tag, "--repo", self.repository, "--draft"]
        command += ["--prerelease", "--target", commit, "--title", title, "--notes-file", "-"]
        subprocess.run([*command, *map(str, files)], input=notes, text=True, check=True)

    def create_release(self, tag, commit, title, notes, prerelease=True):
        """A published release, never `latest`; at the default branch without `commit`."""
        command = ["gh", "release", "create", tag, "--repo", self.repository]
        if prerelease:
            command += ["--prerelease"]
        command += ["--latest=false", "--title", title, "--notes-file", "-"]
        if commit:
            command += ["--target", commit]
        subprocess.run(command, input=notes, text=True, check=True)

    def upload(self, tag, files):
        """Uploads `files` to the release of `tag`, in place of those of the same name."""
        command = ["gh", "release", "upload", tag, "--repo", self.repository, "--clobber"]
        subprocess.run([*command, *map(str, files)], check=True)

    def delete_asset(self, asset):
        self.api("DELETE", f"releases/assets/{asset['id']}")

    def tag_commit(self, tag):
        """The commit of a tag, or None."""
        refs = self.api("GET", f"git/matching-refs/tags/{tag}")
        found = [ref for ref in refs if ref["ref"] == f"refs/tags/{tag}"]
        return found[0]["object"]["sha"] if found else None

    def move_tag(self, tag, commit):
        if self.tag_commit(tag) is None:
            self.api("POST", "git/refs", {"ref": f"refs/tags/{tag}", "sha": commit})
        else:
            self.api("PATCH", f"git/refs/tags/{tag}", {"sha": commit, "force": True})


def retried(call, *args, pause=5, **kwargs):
    """`call`, tried three times: GitHub fails now and then."""
    for left in (2, 1, 0):
        try:
            return call(*args, **kwargs)
        except subprocess.CalledProcessError as error:
            if left == 0:
                raise
            print(f"tried again in {pause} s: {error}", file=sys.stderr)
            time.sleep(pause)


def tagged(releases, tag, draft):
    return [r for r in releases if r["tag_name"] == tag and r["draft"] == draft]


def show(github, release, commit, pause):
    """Publishes a draft as the nightly. `latest` stays the last stable release."""
    fields = {"tag_name": TAG, "target_commitish": commit, "draft": False}
    fields |= {"prerelease": True, "make_latest": "false"}
    shown = retried(github.edit_release, release, pause=pause, **fields)
    if shown["draft"] or shown["tag_name"] != TAG:
        raise RuntimeError("GitHub did not publish the release")


def swap(github, new, commit, pause):
    """Puts the draft `new` in the place of the nightly, or leaves the nightly as it was."""
    shown = tagged(github.releases(), TAG, draft=False)
    old = shown[0] if shown else None
    old_commit = github.tag_commit(TAG)
    try:
        retried(github.move_tag, TAG, commit, pause=pause)
        if old:
            hidden = retried(github.edit_release, old, pause=pause, draft=True, tag_name=PREVIOUS)
            if not hidden["draft"]:
                raise RuntimeError("GitHub did not turn the old nightly into a draft")
        show(github, new, commit, pause)
    except Exception:
        # the old one again, whatever was done: each of these may be done twice
        print("the swap failed: putting the nightly back as it was", file=sys.stderr)
        if old_commit:
            retried(github.move_tag, TAG, old_commit, pause=pause)
        if old:
            # an answer lost on the way may have published the new one: one release per tag
            name = new["tag_name"]
            retried(github.edit_release, new, pause=pause, draft=True, tag_name=name)
            show(github, old, old_commit or old["target_commitish"], pause)
        raise
    return old


def sha256(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def holds(release, files):
    """Whether the files of a release are `files`, byte for byte."""
    uploaded = {asset["name"]: asset["digest"] for asset in release["assets"]}
    return uploaded == {file.name: f"sha256:{sha256(file)}" for file in files}


@dataclass
class Build:
    """What the launcher is told of a nightly, beside its archives."""

    # the fragments of the changelog, without the introduction of the nightly's page
    notes: str
    # {"id": 166, "hash": "0x1b9bec6e9ab5d655"}, or None
    protocol: dict | None = None
    world_format: int | None = None
    # None: the launcher's binaries are not kept
    launcher_version: str | None = None
    # the private key that signs the launcher's binaries; None: they are not kept
    launcher_key: str | None = None


def signed_message(version, platform, sha256_hex):
    """What the signature of a launcher's file is made over: its version, its key of LAUNCHERS
    (`linux-x86_64`...) and its SHA-256, so that a signed file cannot be offered as another
    version, for another system, or as the AppImage for the bare binary.
    apps/launcher/src/selfupdate.rs (`signed_message`) writes the same bytes."""
    return f"rustcraft-launcher\n{version}\n{platform}\n{sha256_hex.lower()}\n".encode()


def sign(key, message):
    """The ed25519 signature of `message` with the private key in the file `key`, in hex."""
    with tempfile.TemporaryDirectory() as folder:
        source, signature = Path(folder, "message"), Path(folder, "signature")
        source.write_bytes(message)
        command = ["openssl", "pkeyutl", "-sign", "-inkey", key, "-rawin"]
        subprocess.run([*command, "-in", source, "-out", signature], check=True)
        return signature.read_bytes().hex()


def public_key_of(key):
    """The raw public key (32 bytes, hex) of the ed25519 private key in the file `key`."""
    command = ["openssl", "pkey", "-in", key, "-pubout", "-outform", "DER"]
    der = subprocess.run(command, check=True, capture_output=True).stdout
    return der[-32:].hex()


def embedded_public_key(source=LAUNCHER_KEY_SOURCE):
    found = re.search(r'PUBLIC_KEY_HEX: &str =\s*"([0-9a-f]{64})"', Path(source).read_text())
    if not found:
        raise RuntimeError(f"no PUBLIC_KEY_HEX in {source}: say where it went here")
    return found[1]


def check_key(key, expected):
    """Refuses a key whose launchers every launcher would refuse."""
    if public_key_of(key) != expected:
        raise RuntimeError("the signing key of the launcher is not the one it embeds")


def made_once(github, tag, create, pause):
    """The published release of `tag`, made by `create()` when missing. GitHub lists a release it
    has just made only a moment later (on 2026-12-13 the list read right after the creation of
    `launcher-v0.27` lacked it): the list is read again until it holds it."""
    found = tagged(github.releases(), tag, draft=False)
    if found:
        return found[0]
    create()
    for left in range(5, -1, -1):
        found = tagged(github.releases(), tag, draft=False)
        if found:
            return found[0]
        if left:
            time.sleep(pause)
    raise RuntimeError(f"GitHub does not list the release {tag} it made")


def builds_release(github, commit, pause=5):
    """The release BUILDS, made when missing."""
    create = lambda: github.create_release(BUILDS, commit, BUILDS_TITLE, BUILDS_NOTES)
    return made_once(github, BUILDS, create, pause)


def launcher_notes(repository, version, commit):
    """What the page of a version of the launcher says."""
    url = f"https://github.com/{repository}"
    return (
        f"**rustcraft launcher v{version}**, built from [`{commit[:7]}`]({url}/commit/{commit}). "
        "The launchers installed update themselves to it at start. To install it: the AppImage on "
        "Linux, the installer (`-setup.exe`) on Windows, the disk image (`.dmg`) on macOS.\n\n"
        f"Its changes: [the commits of `apps/launcher/`]({url}/commits/{commit}/apps/launcher).\n\n"
        f"Not a version of the game: the game's are the [releases `v0.N`]({url}/releases/latest).\n"
    )


def launcher_release(github, version, commit, files, pause):
    """The release LAUNCHER_TAG of the launcher `version`, made once: a night that builds the same
    version again only adds the files it lacks (an installer missing the first night)."""
    tag = LAUNCHER_TAG.format(version)
    notes = launcher_notes(github.repository, version, commit)
    title = f"rustcraft launcher v{version}"
    create = lambda: github.create_release(tag, commit, title, notes, prerelease=False)
    release = made_once(github, tag, create, pause)
    held = {asset["name"] for asset in release["assets"]}
    missing = [file for file in files if file.name not in held]
    if missing:
        retried(github.upload, tag, missing, pause=pause)


def nightly_day(name):
    """The day of the nightly a dated file of BUILDS belongs to, or None for another file."""
    pattern = r"(?:rustcraft|notes)-\d+\.\d+\.\d+-nightly\.(\d{8})(?:-.+|\.json|\.md)"
    found = re.fullmatch(pattern, name)
    return datetime.strptime(found[1], "%Y%m%d").date() if found else None


def keep_build(github, version, commit, archives, dist, build, pause):
    """Keeps the nightly under its version in BUILDS, and the launcher, then drops the nightlies
    older than KEEP_DAYS. Each file is uploaded once: a run again uploads what is missing."""
    release = builds_release(github, commit, pause)
    uploaded = {asset["name"]: asset.get("digest") for asset in release["assets"]}

    def send(*files):
        new = [f for f in files if uploaded.get(f.name) != f"sha256:{sha256(f)}"]
        if new:
            retried(github.upload, BUILDS, new, pause=pause)

    with tempfile.TemporaryDirectory(dir=dist) as folder:
        dated = []
        for key, ending in ARCHIVES.items():
            (archive,) = [a for a in archives if a.name.endswith(f"-{ending}")]
            dated.append(Path(folder, f"rustcraft-{version}-{ending}"))
            os.link(archive, dated[-1])
        notes = Path(folder, f"notes-{version}.md")
        notes.write_text(build.notes)
        described = Path(folder, f"rustcraft-{version}.json")
        built_at = datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
        fields = {"version": version, "channel": "nightly", "commit": commit, "built_at": built_at}
        fields |= {"protocol": build.protocol, "world_format": build.world_format}
        described.write_text(json.dumps(fields, indent=2) + "\n")
        # the JSON last: the index lists a version once it is there
        send(*dated, notes)
        send(described)

        binaries = {platform: Path(dist, name) for platform, name in LAUNCHERS.items()}
        installers = [Path(dist, name) for name in INSTALLERS]
        if not build.launcher_version or not all(b.exists() for b in binaries.values()):
            print("no launcher to keep: its version or a file is missing", file=sys.stderr)
        elif not build.launcher_key:
            print("no launcher to keep: no key to sign it", file=sys.stderr)
        else:
            # signed before anything is uploaded: the JSON names what the binaries are
            version = build.launcher_version
            signatures = {
                platform: sign(
                    build.launcher_key, signed_message(version, platform, sha256(binary))
                )
                for platform, binary in binaries.items()
            }
            launcher = Path(folder, f"{LAUNCHER}.json")
            launcher.write_text(json.dumps({"version": version, "signatures": signatures}) + "\n")
            send(*binaries.values())
            send(launcher)
            # a night without it keeps the one before, whose launcher updates itself at start
            present = [installer for installer in installers if installer.exists()]
            if len(present) < len(installers):
                print("an installer of the launcher is missing: its last one stays", file=sys.stderr)
            if present:
                send(*present)
            launcher_release(
                github, version, commit, [*binaries.values(), *present, launcher], pause
            )

    release = tagged(github.releases(), BUILDS, draft=False)[0]
    days = {asset["name"]: nightly_day(asset["name"]) for asset in release["assets"]}
    newest = max(filter(None, days.values()), default=None)
    if newest is None:
        return
    oldest = newest - timedelta(days=KEEP_DAYS)
    stale = [asset for asset in release["assets"] if (days[asset["name"]] or oldest) < oldest]
    # the JSON first, so that the index never lists a version whose archives are going
    for asset in sorted(stale, key=lambda a: not a["name"].endswith(".json")):
        github.delete_asset(asset)


def publish(github, version, commit, notes, dist, pause=5, build=None):
    """Publishes the nightly, then keeps it in BUILDS when `build` says what it is."""
    found = sorted(Path(dist).glob("rustcraft-*"))
    archives = [file for file in found if not file.name.startswith(f"{LAUNCHER}-")]
    endings = [e for e in ARCHIVES.values() if any(a.name.endswith(f"-{e}") for a in archives)]
    if len(archives) != len(ARCHIVES) or len(endings) != len(ARCHIVES):
        raise RuntimeError(f"expected one archive of each system: {[a.name for a in archives]}")
    sums = Path(dist, SUMS)
    sums.write_text("".join(f"{sha256(a)}  {a.name}\n" for a in archives))
    files = [*archives, sums]

    shown = tagged(github.releases(), TAG, draft=False)
    if shown and holds(shown[0], files):
        # this job run again after BUILDS failed: the nightly before stays the previous one
        if build:
            keep_build(github, version, commit, archives, dist, build, pause)
        return

    # what a run stopped on its way left
    for left in tagged(github.releases(), NEXT, draft=True):
        github.delete_release(left)
    github.draft(NEXT, commit, f"Nightly {version}", notes, files)
    new = tagged(github.releases(), NEXT, draft=True)[0]
    if not holds(new, files):
        raise RuntimeError("the draft does not hold the files built")

    old = swap(github, new, commit, pause)
    # one nightly is kept to go back to
    if old:
        for older in tagged(github.releases(), PREVIOUS, draft=True):
            if older["id"] != old["id"]:
                github.delete_release(older)
    if build:
        keep_build(github, version, commit, archives, dist, build, pause)


def rollback(github, pause=5):
    """Back to the nightly before; the one left takes its place as the previous one."""
    kept = tagged(github.releases(), PREVIOUS, draft=True)
    if not kept:
        raise RuntimeError("no previous nightly is kept")
    previous = max(kept, key=lambda release: release["created_at"])
    commit = previous["target_commitish"]
    swap(github, previous, commit, pause)
    return commit


def introduction(repository, version, commit):
    """What the page of the nightly says before its changes."""
    url = f"https://github.com/{repository}"
    return (
        f"**{version}**, built from [`{commit[:7]}`]({url}/commit/{commit}): the game as it is on "
        "`main`, before the next version. It may break: keep a copy of the worlds you care for, and "
        f"take the [latest release]({url}/releases/latest) for a stable game.\n\n"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.partition("\n")[0])
    tasks = parser.add_subparsers(dest="task", required=True)
    publishing = tasks.add_parser("publish")
    for option in ("version", "commit", "notes", "dist"):
        publishing.add_argument(f"--{option}", required=True)
    # what the launcher is told of the nightly: none when unknown
    publishing.add_argument("--protocol-id", type=int)
    publishing.add_argument("--protocol-hash")
    publishing.add_argument("--world-format", type=int)
    publishing.add_argument("--launcher-version")
    publishing.add_argument("--launcher-key", help="the PEM file that signs the launcher")
    tasks.add_parser("rollback")
    args = parser.parse_args()

    repository = os.environ["GITHUB_REPOSITORY"]
    github = GitHub(repository)
    if args.task == "publish":
        fragments = Path(args.notes).read_text()
        protocol = None
        if args.protocol_id is not None and args.protocol_hash:
            protocol = {"id": args.protocol_id, "hash": args.protocol_hash}
        if args.launcher_key:
            check_key(args.launcher_key, embedded_public_key())
        build = Build(
            fragments, protocol, args.world_format, args.launcher_version, args.launcher_key
        )
        notes = introduction(repository, args.version, args.commit) + fragments
        publish(github, args.version, args.commit, notes, args.dist, build=build)
        print(f"The nightly is {args.version} ({args.commit[:7]})")
    else:
        print(f"The nightly is back to {rollback(github)[:7]}")


if __name__ == "__main__":
    main()
