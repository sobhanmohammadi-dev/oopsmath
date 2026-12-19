#!/usr/bin/env python3
"""The tests of generate_release.py, nightly_release.py, launcher_index.py and launcher_version.py,
against a GitHub in memory (and openssl, which signs the launcher in the CI too):

    python3 tools/dev/test_release_scripts.py
"""

import contextlib
import hashlib
import io
import json
import subprocess
import tempfile
import unittest
from datetime import date, timedelta
from pathlib import Path

import generate_release
import launcher_index
import launcher_version
import nightly_release
from nightly_release import (
    ARCHIVES, BUILDS, INSTALLERS, KEEP_DAYS, LAUNCHER_TAG, LAUNCHERS, NEXT, PREVIOUS, SUMS, TAG, Build
)

# The files of macOS's launcher: the bundle (LAUNCHERS, under the key the launcher's builds for
# macOS look for) and the disk image (INSTALLERS)
MAC = "macos-aarch64"
MAC_FILES = {LAUNCHERS[MAC]} | {name for name in INSTALLERS if name.endswith(".dmg")}

OLD, NEW = "a" * 40, "b" * 40
REPOSITORY = "owner/repo"


class FakeGitHub:
    """GitHub's releases, tags and image. The write number `fail_at` fails, `times` times in a
    row; with `lost`, it is done and only its answer is lost."""

    def __init__(self):
        self.repository = REPOSITORY
        self.all, self.tags, self.image = [], {}, None
        self.writes, self.fail_at, self.times, self.lost = 0, None, 3, False
        # how many reads of the list a release just made is missing from, as on GitHub
        self.lag, self.unlisted = 0, {}
        # what each asset holds, by its URL
        self.files = {}
        # each asset's id, never given twice, as GitHub's
        self.ids = 0

    def asset(self, tag, name, data):
        url = f"https://github.com/{REPOSITORY}/releases/download/{tag}/{name}"
        self.files[url] = data
        self.ids += 1
        number = self.ids
        digest = f"sha256:{hashlib.sha256(data).hexdigest()}"
        return {"id": number, "name": name, "size": len(data), "digest": digest} | {
            "browser_download_url": url
        }

    def write(self, done):
        self.writes += 1
        fails = self.fail_at is not None and 0 <= self.writes - self.fail_at < self.times
        if not fails or self.lost:
            result = done()
        if fails:
            raise subprocess.CalledProcessError(1, "gh")
        return result

    def releases(self):
        listed = [dict(r) for r in self.all if not self.unlisted.get(r["id"])]
        for number in self.unlisted:
            self.unlisted[number] = max(0, self.unlisted[number] - 1)
        return listed

    def edit_release(self, release, **fields):
        def done():
            found = next(r for r in self.all if r["id"] == release["id"])
            tag, draft = fields["tag_name"], fields["draft"]
            others = [r for r in self.all if r is not found and not r["draft"]]
            if not draft and any(r["tag_name"] == tag for r in others):
                raise subprocess.CalledProcessError(1, "gh: the tag has a release")
            found.update(fields)
            return dict(found)

        return self.write(done)

    def delete_release(self, release):
        self.write(lambda: self.all.remove(next(r for r in self.all if r["id"] == release["id"])))

    def draft(self, tag, commit, title, notes, files):
        assets = [self.asset(tag, f.name, f.read_bytes()) for f in files]
        number = max((r["id"] for r in self.all), default=0) + 1
        release = {"id": number, "tag_name": tag, "target_commitish": commit, "name": title}
        release |= {"draft": True, "assets": assets, "created_at": f"{number:04}"}
        self.write(lambda: self.all.append(release))

    def create_release(self, tag, commit, title, notes, draft=False, prerelease=True):
        number = max((r["id"] for r in self.all), default=0) + 1
        release = {"id": number, "tag_name": tag, "target_commitish": commit, "name": title}
        release |= {"draft": draft, "prerelease": prerelease, "assets": [], "body": notes}
        release |= {"created_at": f"{number:04}", "published_at": f"2026-12-{number:02}T00:00:00Z"}
        release |= {"html_url": f"https://github.com/{REPOSITORY}/releases/tag/{tag}"}
        self.write(lambda: self.all.append(release))
        self.unlisted[number] = self.lag
        return release

    def upload(self, tag, files):
        def done():
            (release,) = [r for r in self.all if r["tag_name"] == tag and not r["draft"]]
            names = {f.name for f in files}
            kept = [a for a in release["assets"] if a["name"] not in names]
            release["assets"] = kept + [self.asset(tag, f.name, f.read_bytes()) for f in files]
            self.uploaded += [f.name for f in files]

        self.uploaded = getattr(self, "uploaded", [])
        self.write(done)

    def delete_asset(self, asset):
        def done():
            for release in self.all:
                release["assets"] = [a for a in release["assets"] if a["id"] != asset["id"]]

        self.write(done)

    def fetch(self, url):
        held = [a for r in self.all for a in r["assets"] if a["browser_download_url"] == url]
        return self.files[url] if held else None

    def tag_commit(self, tag):
        return self.tags.get(tag)

    def move_tag(self, tag, commit):
        self.write(lambda: self.tags.update({tag: commit}))

    def move_image(self, commit):
        self.write(lambda: setattr(self, "image", commit))

    def shown(self):
        """The nightly, as the releases page shows it: not BUILDS, nor the launcher's."""
        others = (BUILDS, *self.launcher_releases())
        return [r for r in self.all if not r["draft"] and r["tag_name"] not in others]

    def launcher_releases(self):
        return {r["tag_name"]: r for r in self.all if r["tag_name"].startswith("launcher-")}

    def builds(self):
        """The names of the files of BUILDS."""
        (release,) = [r for r in self.all if r["tag_name"] == BUILDS]
        return {asset["name"]: asset for asset in release["assets"]}

    def named(self, tag):
        return [r["name"] for r in self.all if r["draft"] and r["tag_name"] == tag]


def nightly(day):
    return f"0.27.0-nightly.{day:%Y%m%d}"


# A key of the tests, as the CI's secret is made: never the launcher's own
KEYS = tempfile.TemporaryDirectory()
KEY = str(Path(KEYS.name, "test-key.pem"))
subprocess.run(["openssl", "genpkey", "-algorithm", "ed25519", "-out", KEY], check=True)

BUILD = Build("Fragments", {"id": 1, "hash": f"0x{0:016x}"}, 1, "0.2", KEY)


def verifies(key, message, signature_hex):
    """Whether openssl takes `signature_hex` as the signature of `message` by `key`."""
    with tempfile.TemporaryDirectory() as folder:
        source, signature = Path(folder, "message"), Path(folder, "signature")
        source.write_bytes(message)
        signature.write_bytes(bytes.fromhex(signature_hex))
        command = ["openssl", "pkeyutl", "-verify", "-inkey", key, "-rawin", "-in", source]
        return subprocess.run([*command, "-sigfile", signature], capture_output=True).returncode == 0


class Nightly(unittest.TestCase):
    def publish(self, github, version, commit, build=BUILD, launcher=True, installers=True,
                mac_launcher=True):
        with tempfile.TemporaryDirectory() as dist, contextlib.redirect_stderr(io.StringIO()):
            for name in ARCHIVES.values():
                Path(dist, f"rustcraft-nightly-{name}").write_text(f"{version} {name}")
            for name in LAUNCHERS.values() if launcher else ():
                if mac_launcher or name not in MAC_FILES:
                    Path(dist, name).write_text(f"launcher {version}")
            for name in INSTALLERS if launcher and installers else ():
                if mac_launcher or name not in MAC_FILES:
                    Path(dist, name).write_text(f"installer {version}")
            nightly_release.publish(github, version, commit, "Intro\nNotes", dist, 0, build)

    def published_once(self):
        github = FakeGitHub()
        self.publish(github, "old", OLD)
        github.writes = 0
        return github

    def check_whole(self, github, version, commit):
        (shown,) = github.shown()
        self.assertEqual((shown["tag_name"], shown["name"]), (TAG, f"Nightly {version}"))
        self.assertEqual(github.tags[TAG], commit)
        self.assertEqual(len(shown["assets"]), len(ARCHIVES) + 1)
        self.assertIn(SUMS, [asset["name"] for asset in shown["assets"]])

    def test_a_nightly_replaces_the_one_before_which_is_kept_hidden(self):
        github = self.published_once()
        self.check_whole(github, "old", OLD)
        self.publish(github, "new", NEW)
        self.check_whole(github, "new", NEW)
        self.assertEqual((github.named(PREVIOUS), github.named(NEXT)), (["Nightly old"], []))
        (shown,) = github.shown()
        self.assertTrue(shown["prerelease"])
        self.assertEqual(shown["make_latest"], "false")
        # only one is kept
        self.publish(github, "newer", OLD)
        self.assertEqual(github.named(PREVIOUS), ["Nightly new"])

    def test_a_failure_at_any_step_leaves_one_whole_nightly(self):
        counted = self.published_once()
        self.publish(counted, "new", NEW)
        for step in range(1, counted.writes + 1):
            for lost in (False, True):
                with self.subTest(step=step, lost=lost):
                    github = self.published_once()
                    github.fail_at, github.lost = step, lost
                    with self.assertRaises(subprocess.CalledProcessError):
                        self.publish(github, "new", NEW)
                    if github.shown()[0]["name"] == "Nightly old":
                        self.check_whole(github, "old", OLD)
                    else:
                        self.check_whole(github, "new", NEW)
                    # the next run ends the work
                    github.fail_at = None
                    self.publish(github, "new", NEW)
                    self.check_whole(github, "new", NEW)
                    self.assertEqual(github.named(NEXT), [])
                    self.assertEqual(github.named(PREVIOUS), ["Nightly old"])
                    self.check_kept(github, "new", NEW)

    def check_kept(self, github, version, commit):
        """BUILDS holds the nightly `version` whole, as the launcher reads it."""
        files = github.builds()
        read = lambda name: github.fetch(files[name]["browser_download_url"]).decode()
        described = json.loads(read(f"rustcraft-{version}.json"))
        self.assertEqual((described["version"], described["commit"]), (version, commit))
        self.assertEqual(described["protocol"], BUILD.protocol)
        for name in ARCHIVES.values():
            self.assertEqual(read(f"rustcraft-{version}-{name}"), f"{version} {name}")
        self.assertEqual(read(f"notes-{version}.md"), BUILD.notes)

    def test_each_nightly_is_kept_under_its_version_with_the_launcher(self):
        github = self.published_once()
        self.publish(github, "new", NEW)
        self.check_kept(github, "old", OLD)
        self.check_kept(github, "new", NEW)
        (release,) = [r for r in github.all if r["tag_name"] == BUILDS]
        self.assertFalse(release["draft"])
        self.assertTrue(release["prerelease"])
        files = github.builds()
        for name in LAUNCHERS.values():
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"launcher new")
        launcher = json.loads(github.fetch(files["rustcraft-launcher.json"]["browser_download_url"]))
        self.assertEqual(launcher["version"], BUILD.launcher_version)
        # each file is signed for its version and its key, and for nothing else: the AppImage
        # cannot pass for the bare binary
        digest = hashlib.sha256(b"launcher new").hexdigest()
        for platform in LAUNCHERS:
            signature = launcher["signatures"][platform]
            message = nightly_release.signed_message(BUILD.launcher_version, platform, digest)
            self.assertTrue(verifies(KEY, message, signature), platform)
            older = nightly_release.signed_message("0.1", platform, digest)
            self.assertFalse(verifies(KEY, older, signature), platform)
            for other in set(LAUNCHERS) - {platform}:
                elsewhere = nightly_release.signed_message(BUILD.launcher_version, other, digest)
                self.assertFalse(verifies(KEY, elsewhere, signature), (platform, other))
        # the installer is kept beside them, unsigned
        for name in INSTALLERS:
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"installer new")
            self.assertNotIn(name, launcher["signatures"])
        # the launcher is not an archive of the nightly
        self.check_whole(github, "new", NEW)

    def test_a_run_again_uploads_only_what_is_missing(self):
        github = self.published_once()
        github.uploaded = []
        self.publish(github, "old", OLD)
        # the JSONs may say a new time; the archives and binaries stay as they are
        self.assertFalse([name for name in github.uploaded if not name.endswith(".json")])

    def test_a_night_without_the_installer_keeps_the_last_one_and_the_new_launcher(self):
        github = self.published_once()
        self.publish(github, "new", NEW, installers=False)
        files = github.builds()
        for name in LAUNCHERS.values():
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"launcher new")
        for name in INSTALLERS:
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"installer old")

    def test_each_version_of_the_launcher_gets_one_release_never_replaced(self):
        github = self.published_once()
        self.publish(github, "new", NEW)
        tag = LAUNCHER_TAG.format(BUILD.launcher_version)
        (release,) = github.launcher_releases().values()
        self.assertEqual(release["tag_name"], tag)
        # its own tag, which the game's release workflow and the index never take for the game's
        self.assertFalse(launcher_index.STABLE.fullmatch(tag))
        self.assertFalse(release["prerelease"] or release["draft"])
        files = {asset["name"]: asset for asset in release["assets"]}
        self.assertEqual(set(files), {*LAUNCHERS.values(), *INSTALLERS, "rustcraft-launcher.json"})
        # the files of the first night it was built, not those of a later night
        for name in LAUNCHERS.values():
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"launcher old")
        # a new version gets a release beside it
        newer = Build(BUILD.notes, BUILD.protocol, 1, "0.3", KEY)
        self.publish(github, "newer", OLD, build=newer)
        self.assertEqual(set(github.launcher_releases()), {tag, LAUNCHER_TAG.format("0.3")})

    def test_a_release_github_lists_late_is_waited_for_and_made_once(self):
        github = FakeGitHub()
        github.lag = 2
        self.publish(github, "old", OLD)
        self.check_kept(github, "old", OLD)
        (release,) = github.launcher_releases().values()
        self.assertIn("rustcraft-launcher.json", {asset["name"] for asset in release["assets"]})
        self.assertEqual(len([r for r in github.all if r["tag_name"] == BUILDS]), 1)

    def test_a_launcher_release_made_without_the_installer_gets_it_the_next_night(self):
        github = FakeGitHub()
        self.publish(github, "old", OLD, installers=False)
        (release,) = github.launcher_releases().values()
        self.assertFalse(set(INSTALLERS) & {asset["name"] for asset in release["assets"]})
        self.publish(github, "new", NEW)
        (release,) = github.launcher_releases().values()
        files = {asset["name"]: asset for asset in release["assets"]}
        for name in INSTALLERS:
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"installer new")
        for name in LAUNCHERS.values():
            self.assertEqual(github.fetch(files[name]["browser_download_url"]), b"launcher old")

    def test_a_night_without_the_mac_launcher_keeps_the_game_and_the_launcher_before(self):
        github = FakeGitHub()
        self.publish(github, "old", OLD)
        newer = Build(BUILD.notes, BUILD.protocol, 1, "0.3", KEY)
        self.publish(github, "new", NEW, build=newer, mac_launcher=False)
        self.check_kept(github, "new", NEW)
        files = github.builds()
        launcher = json.loads(github.fetch(files["rustcraft-launcher.json"]["browser_download_url"]))
        self.assertEqual(launcher["version"], BUILD.launcher_version)
        self.assertEqual(set(launcher["signatures"]), set(LAUNCHERS))
        self.assertEqual(len(github.launcher_releases()), 1)

    def test_a_night_without_the_launcher_keeps_the_game(self):
        github = FakeGitHub()
        self.publish(github, "old", OLD, launcher=False)
        self.check_kept(github, "old", OLD)
        self.publish(github, "new", NEW, build=Build("Fragments", BUILD.protocol, 1, None))
        self.check_kept(github, "new", NEW)
        self.assertFalse(set(LAUNCHERS.values()) & set(github.builds()))

    def test_a_launcher_without_a_key_to_sign_it_is_not_kept(self):
        github = FakeGitHub()
        unsigned = Build("Fragments", BUILD.protocol, 1, BUILD.launcher_version, None)
        self.publish(github, "old", OLD, build=unsigned)
        self.check_kept(github, "old", OLD)
        self.assertFalse(set(LAUNCHERS.values()) & set(github.builds()))
        self.assertFalse(set(INSTALLERS) & set(github.builds()))
        self.assertNotIn("rustcraft-launcher.json", github.builds())
        self.assertFalse(github.launcher_releases())

    def test_a_key_that_is_not_the_one_the_launcher_embeds_is_refused(self):
        own = nightly_release.public_key_of(KEY)
        nightly_release.check_key(KEY, own)
        with self.assertRaises(RuntimeError):
            nightly_release.check_key(KEY, nightly_release.embedded_public_key())
        # the launcher's key is where the CI reads it
        self.assertEqual(len(bytes.fromhex(nightly_release.embedded_public_key())), 32)

    def test_the_nightlies_older_than_the_days_kept_are_removed(self):
        github = FakeGitHub()
        first = date(2026, 12, 1)
        days = [first, first + timedelta(days=1), first + timedelta(days=KEEP_DAYS + 1)]
        for day in days:
            self.publish(github, nightly(day), NEW)
        kept = github.builds()
        self.assertFalse([name for name in kept if nightly(days[0]) in name])
        for day in days[1:]:
            self.check_kept(github, nightly(day), NEW)

    def test_one_failure_of_the_swap_is_tried_again(self):
        github = self.published_once()
        # the draft is the first write, the tag the second
        github.fail_at, github.times = 2, 1
        self.publish(github, "new", NEW)
        self.check_whole(github, "new", NEW)

    def test_a_draft_that_lost_a_file_is_never_published(self):
        github = self.published_once()
        whole = github.draft
        github.draft = lambda tag, commit, title, notes, files: whole(
            tag, commit, title, notes, files[1:]
        )
        with self.assertRaises(RuntimeError):
            self.publish(github, "new", NEW)
        self.check_whole(github, "old", OLD)

    def test_a_night_without_one_of_the_systems_is_refused(self):
        github = self.published_once()
        with tempfile.TemporaryDirectory() as dist:
            Path(dist, "rustcraft-nightly-linux-x86_64.tar.gz").write_text("alone")
            with self.assertRaises(RuntimeError):
                nightly_release.publish(github, "new", NEW, "Notes", dist, pause=0)
        self.check_whole(github, "old", OLD)

    def test_a_night_without_the_mac_archive_is_refused(self):
        github = self.published_once()
        with tempfile.TemporaryDirectory() as dist:
            for key, ending in ARCHIVES.items():
                if key != MAC:
                    Path(dist, f"rustcraft-nightly-{ending}").write_text(ending)
            with self.assertRaises(RuntimeError):
                nightly_release.publish(github, "new", NEW, "Notes", dist, pause=0)
        self.check_whole(github, "old", OLD)

    def test_a_night_with_a_mac_archive_but_without_another_one_is_refused(self):
        github = self.published_once()
        with tempfile.TemporaryDirectory() as dist:
            for name in ("linux-x86_64.tar.gz", "macos-aarch64.tar.gz"):
                Path(dist, f"rustcraft-nightly-{name}").write_text(name)
            with self.assertRaises(RuntimeError):
                nightly_release.publish(github, "new", NEW, "Notes", dist, pause=0)
        self.check_whole(github, "old", OLD)

    def test_the_mac_archive_is_published_and_kept(self):
        github = self.published_once()
        self.publish(github, "new", NEW)
        (release,) = github.shown()
        shown = [a["name"] for a in release["assets"]]
        self.assertIn("rustcraft-nightly-macos-aarch64.tar.gz", shown)
        self.assertIn("rustcraft-new-macos-aarch64.tar.gz", github.builds())

    def test_a_rollback_shows_the_previous_nightly_and_can_be_undone(self):
        github = self.published_once()
        with self.assertRaises(RuntimeError):
            nightly_release.rollback(github, pause=0)
        self.publish(github, "new", NEW)
        nightly_release.rollback(github, pause=0)
        self.check_whole(github, "old", OLD)
        self.assertEqual(github.named(PREVIOUS), ["Nightly new"])
        nightly_release.rollback(github, pause=0)
        self.check_whole(github, "new", NEW)

    def test_a_rollback_that_fails_keeps_both(self):
        github = self.published_once()
        self.publish(github, "new", NEW)
        github.fail_at = github.writes + 3
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(subprocess.CalledProcessError):
                nightly_release.rollback(github, pause=0)
        self.check_whole(github, "new", NEW)
        self.assertEqual(github.named(PREVIOUS), ["Nightly old"])


class Index(unittest.TestCase):
    STABLE = "v0.26"

    def facts(self, tag):
        return "c" * 40, {"id": 2, "hash": f"0x{2:016x}"}, 1

    def stable(self, github, tag, archives=True, digests=True, mac=True, **fields):
        release = github.create_release(tag, None, tag, f"Notes of {tag}", prerelease=False)
        release.update(fields)
        files = {f"rustcraft-{tag}-{end}": f"{tag} {end}".encode()
                 for key, end in ARCHIVES.items() if archives and (mac or key != MAC)}
        sums = [f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in files.items()]
        files[SUMS] = "".join(sums).encode()
        for name, data in files.items():
            release["assets"].append(github.asset(tag, name, data))
            if not digests:
                release["assets"][-1]["digest"] = None
        return release

    def index(self, github, upload=True):
        with contextlib.redirect_stderr(io.StringIO()):
            return launcher_index.build_index(github, REPOSITORY, self.facts, upload)

    def published(self):
        github = FakeGitHub()
        for day in (date(2026, 12, 10), date(2026, 12, 11)):
            Nightly.publish(self, github, nightly(day), NEW)
        self.stable(github, self.STABLE)
        return github

    def check_files(self, github, entry):
        for file in entry["files"].values():
            data = github.files[file["url"]]
            self.assertEqual(file["size"], len(data))
            self.assertEqual(file["sha256"], hashlib.sha256(data).hexdigest())

    def test_the_index_lists_each_whole_nightly_and_stable_newest_first(self):
        github = self.published()
        index = self.index(github)
        self.assertEqual(index["schema"], launcher_index.SCHEMA)
        versions = [entry["version"] for entry in index["versions"]]
        older, newer = nightly(date(2026, 12, 10)), nightly(date(2026, 12, 11))
        self.assertEqual(set(versions), {older, newer, "0.26.0"})
        built = [entry["built_at"] for entry in index["versions"]]
        self.assertEqual(built, sorted(built, reverse=True))
        self.assertLess(versions.index(newer), versions.index(older))
        for entry in index["versions"]:
            self.assertEqual(set(entry["files"]), set(ARCHIVES))
            self.check_files(github, entry)
            self.assertIn(entry["channel"], ("nightly", "stable"))
        self.assertEqual(index["launcher"]["version"], BUILD.launcher_version)
        self.check_files(github, index["launcher"])
        self.assertEqual(set(index["launcher"]["files"]), set(LAUNCHERS))
        for platform, file in index["launcher"]["files"].items():
            message = nightly_release.signed_message(BUILD.launcher_version, platform, file["sha256"])
            self.assertTrue(verifies(KEY, message, file["signature"]), platform)
        # the installer is for a first install: never offered as an update
        stable = next(e for e in index["versions"] if e["channel"] == "stable")
        self.assertEqual(stable["protocol"], self.facts(self.STABLE)[1])

    def test_a_nightly_that_lacks_an_archive_or_its_json_is_left_out(self):
        github = self.published()
        days = [nightly(date(2026, 12, 10)), nightly(date(2026, 12, 11))]
        files = github.builds()
        github.delete_asset(files[f"rustcraft-{days[0]}-windows-x86_64.zip"])
        github.delete_asset(files[f"rustcraft-{days[1]}.json"])
        versions = [entry["version"] for entry in self.index(github)["versions"]]
        self.assertFalse(set(days) & set(versions))

    def test_a_nightly_from_before_the_mac_archive_is_listed_without_it(self):
        github = self.published()
        before, after = nightly(date(2026, 12, 10)), nightly(date(2026, 12, 11))
        github.delete_asset(github.builds()[f"rustcraft-{before}-macos-aarch64.tar.gz"])
        index = self.index(github)
        files = {e["version"]: set(e["files"]) for e in index["versions"]}
        self.assertEqual(files[before], set(ARCHIVES) - {MAC})
        self.assertEqual(files[after], set(ARCHIVES))
        self.check_files(github, next(e for e in index["versions"] if e["version"] == after))

    def test_a_stable_from_before_the_mac_archive_is_listed_without_it(self):
        github = self.published()
        self.stable(github, "v0.27", mac=False)
        stable = next(e for e in self.index(github)["versions"] if e["version"] == "0.27.0")
        self.assertEqual(set(stable["files"]), set(ARCHIVES) - {MAC})

    def test_a_release_that_is_not_a_published_stable_with_archives_is_left_out(self):
        github = self.published()
        self.stable(github, "v0.27", draft=True)
        self.stable(github, "v0.28", prerelease=True)
        self.stable(github, "v0.25", archives=False)
        self.stable(github, "v0.30-beta")
        stables = [e["version"] for e in self.index(github)["versions"] if e["channel"] == "stable"]
        self.assertEqual(stables, ["0.26.0"])

    def test_the_checksums_file_stands_for_missing_digests_and_none_at_all_leaves_out(self):
        github = self.published()
        self.stable(github, "v0.25.1", digests=False)
        stable = [e for e in self.index(github)["versions"] if e["version"] == "0.25.1"]
        self.check_files(github, stable[0])
        release = next(r for r in github.all if r["tag_name"] == "v0.25.1")
        release["assets"] = [a for a in release["assets"] if a["name"] != SUMS]
        self.assertNotIn("0.25.1", [e["version"] for e in self.index(github)["versions"]])

    def test_the_notes_of_a_stable_are_uploaded_once_and_never_in_a_dry_run(self):
        github = self.published()
        self.index(github, upload=False)
        self.assertNotIn("notes-0.26.0.md", github.builds())
        index = self.index(github)
        stable = next(e for e in index["versions"] if e["channel"] == "stable")
        self.assertEqual(github.fetch(stable["notes_url"]), f"Notes of {self.STABLE}".encode())
        github.uploaded = []
        self.index(github)
        self.assertEqual(github.uploaded, [])

    def test_the_stable_notes_make_the_release_of_the_builds_when_missing(self):
        github = FakeGitHub()
        self.stable(github, self.STABLE)
        index = self.index(github)
        self.assertIsNone(index["launcher"])
        self.assertIn("notes-0.26.0.md", github.builds())

    def test_the_launcher_without_one_of_its_binaries_is_null(self):
        github = self.published()
        github.delete_asset(github.builds()[LAUNCHERS["windows-x86_64"]])
        self.assertIsNone(self.index(github)["launcher"])

    def test_the_launcher_without_its_appimage_still_offers_the_bare_binaries(self):
        github = self.published()
        github.delete_asset(github.builds()[LAUNCHERS["linux-x86_64-appimage"]])
        files = self.index(github)["launcher"]["files"]
        self.assertEqual(set(files), set(LAUNCHERS) - {"linux-x86_64-appimage"})

    def test_the_launcher_without_its_mac_bundle_is_null(self):
        github = self.published()
        self.assertIn(MAC, self.index(github)["launcher"]["files"])
        github.delete_asset(github.builds()[LAUNCHERS[MAC]])
        self.assertIsNone(self.index(github)["launcher"])

    def test_the_protocol_is_counted_as_version_rs_counts_it(self):
        # the example of crates/protocol/src/version.rs, run through it on 2026-12-11; and the
        # protocol of each build is checked against the build's own in the CI (nightly.yml)
        names = ["party-team-key.md", "0001-baseline-149.md", "ender-chest.md", "README.md"]
        expected = {"id": 151, "hash": "0x0a9b03c0259a249a"}
        self.assertEqual(launcher_index.protocol_of(names), expected)
        self.assertEqual(launcher_index.protocol_of(names[::-1]), launcher_index.protocol_of(names))
        # names are hashed whole, not joined
        baseline = "0001-baseline-149.md"
        joined = launcher_index.protocol_of([baseline, "ab.md", "c.md"])
        self.assertNotEqual(joined, launcher_index.protocol_of([baseline, "a.md", "bc.md"]))
        for broken in (["ender-chest.md"], ["0001-baseline-1.md", "0001-baseline-2.md"],
                       ["0001-baseline-1.md", "notes.txt"], ["0001-baseline-0.md"]):
            self.assertIsNone(launcher_index.protocol_of(broken), broken)


class LauncherVersion(unittest.TestCase):
    def repository(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        git = lambda *args: subprocess.run(
            ["git", "-C", root, "-c", "user.name=t", "-c", "user.email=t@t", *args],
            check=True, capture_output=True, text=True,
        ).stdout.strip()
        git("init", "-q")

        def commit(path):
            Path(root, path).parent.mkdir(parents=True, exist_ok=True)
            with open(Path(root, path), "a") as file:
                file.write("x")
            git("add", "-A")
            git("commit", "-q", "-m", path)
            return git("rev-parse", "HEAD")

        return root, commit, git

    def test_the_version_moves_by_one_per_release_only_when_the_launcher_changes(self):
        root, commit, git = self.repository()
        commit("apps/launcher/src/main.rs")
        git("tag", "launcher-v0.3")
        self.assertEqual(launcher_version.launcher_version(root), "0.3")
        # a night that does not touch the launcher offers no new one
        commit("shared/lib.rs")
        self.assertEqual(launcher_version.launcher_version(root), "0.3")
        # several commits in apps/launcher/ before the next release move the version by one only
        commit("apps/launcher/src/main.rs")
        self.assertEqual(launcher_version.launcher_version(root), "0.4")
        commit("apps/launcher/README.md")
        self.assertEqual(launcher_version.launcher_version(root), "0.4")
        # an annotated tag for that release freezes 0.4 until apps/launcher/ changes again
        git("tag", "-a", "launcher-v0.4", "-m", "v0.4")
        self.assertEqual(launcher_version.launcher_version(root), "0.4")
        commit("apps/launcher/src/main.rs")
        self.assertEqual(launcher_version.launcher_version(root), "0.5")

    def test_the_newest_merged_tag_wins_numerically(self):
        root, commit, git = self.repository()
        commit("apps/launcher/src/main.rs")
        git("tag", "launcher-v0.9")
        commit("apps/launcher/src/main.rs")
        git("tag", "launcher-v0.10")
        at_ten = commit("shared/lib.rs")
        # a newer tag ahead of head is not counted when building an older commit
        commit("apps/launcher/src/main.rs")
        git("tag", "launcher-v0.11")
        self.assertEqual(launcher_version.launcher_version(root, at_ten), "0.10")
        self.assertEqual(launcher_version.launcher_version(root), "0.11")

    def test_a_launcher_moved_unchanged_since_a_tag_of_its_former_folder_keeps_its_version(self):
        root, commit, git = self.repository()
        commit("launcher/src/main.rs")
        git("tag", "launcher-v0.3")
        Path(root, "apps").mkdir()
        git("mv", "launcher", "apps/launcher")
        git("commit", "-q", "-m", "move")
        self.assertEqual(launcher_version.launcher_version(root), "0.3")
        commit("apps/launcher/src/main.rs")
        self.assertEqual(launcher_version.launcher_version(root), "0.4")

    def test_a_repository_without_a_launcher_tag_is_refused(self):
        root, commit, _ = self.repository()
        commit("apps/launcher/a.rs")
        with self.assertRaises(launcher_version.Unknown):
            launcher_version.launcher_version(root)


class Archive(unittest.TestCase):
    def test_an_archive_without_a_file_of_the_game_is_refused(self):
        whole = {*generate_release.FILES, *generate_release.BINARIES}
        self.assertEqual(generate_release.missing(whole, False), [])
        for name in whole:
            self.assertTrue(generate_release.missing(whole - {name}, False), name)
        # the binary of the other system is not that of this one
        lacking = generate_release.missing(whole, True)
        self.assertEqual(lacking, [f"{name}.exe" for name in generate_release.BINARIES])

    def test_the_names_of_both_kinds_of_archive_are_read_from_their_root(self):
        import shutil

        with tempfile.TemporaryDirectory() as folder:
            tree = Path(folder, "tree")
            (tree / "bin").mkdir(parents=True)
            (tree / "bin/rustcraft").touch()
            for kind in ("gztar", "zip"):
                archive = Path(shutil.make_archive(f"{folder}/made", kind, root_dir=tree))
                self.assertIn("bin/rustcraft", generate_release.names_in(archive))


if __name__ == "__main__":
    unittest.main()
