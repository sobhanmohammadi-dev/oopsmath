#!/usr/bin/env python3
"""The tests of ci_plan.py, the plan of the workflow Check:

    python3 tools/dev/test_ci_plan.py
"""

import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import ci_plan  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
CHECK = ROOT / ".github/workflows/check.yml"


def parts(*files):
    on, _ = ci_plan.plan(list(files))
    return {part for part, value in on.items() if value}


class Classification(unittest.TestCase):
    def test_every_tracked_file_is_named_by_a_rule(self):
        # a new folder that no rule names would run everything on each of its pushes, unseen
        files = subprocess.run(
            ["git", "-C", str(ROOT), "ls-files"], capture_output=True, text=True, check=True
        ).stdout.splitlines()
        self.assertTrue(files)
        unnamed = [f for f in files if ci_plan.parts_of(f) is None]
        self.assertEqual(unnamed, [], "add a rule to RULES of tools/dev/ci_plan.py")

    def test_no_rule_is_hidden_by_an_earlier_one(self):
        # a rule whose literal path an earlier, wider rule takes would never apply
        for pattern, wanted in ci_plan.RULES:
            if not any(c in pattern for c in "*?["):
                self.assertEqual(ci_plan.parts_of(pattern), wanted, pattern)
            elif pattern.endswith("/**") and not any(c in pattern[:-3] for c in "*?["):
                self.assertEqual(ci_plan.parts_of(pattern[:-2] + "x"), wanted, pattern)

    def test_every_part_of_a_rule_is_a_part(self):
        for pattern, named in ci_plan.RULES:
            for part in named:
                self.assertIn(part, ci_plan.PARTS, pattern)

    def test_a_change_of_the_client_runs_the_game_and_not_the_products_apart(self):
        on = parts("crates/client/src/lib.rs")
        self.assertIn("game", on)
        self.assertFalse(on & {"hub", "launcher", "audio", "install"})

    def test_a_change_of_the_hub_runs_the_hub_and_not_the_game(self):
        on = parts("apps/hub/src/main.rs")
        self.assertEqual(on, {"hub"})

    def test_what_the_admin_builds_with_outside_its_folder_runs_the_hub(self):
        # the hub's image builds the admin from the workspace of the sites (apps/hub/Dockerfile)
        for path in ("apps/web/bun.lock", "apps/web/package.json", "apps/web/ui/links.ts",
                     "apps/web/config/vite.js"):
            self.assertIn("hub", parts(path), path)
        self.assertNotIn("hub", parts("apps/web/wiki/src/app.html"))

    def test_a_change_of_the_protocol_runs_the_game_and_the_hub(self):
        self.assertTrue({"game", "hub"} <= parts("crates/protocol/changes/some-change.md"))

    def test_the_toolchain_runs_every_rust_workspace(self):
        self.assertTrue({"game", "hub", "launcher"} <= parts("rust-toolchain.toml"))

    def test_the_docs_alone_run_no_job_of_code(self):
        on = parts("docs/how-to/run-the-tests.md", "README.md")
        self.assertFalse(on & {"game", "content", "hub", "launcher", "web", "mobile"})

    def test_a_generated_reference_page_runs_the_tests_that_compare_it(self):
        self.assertIn("content", parts("docs/reference/commands.md"))

    def test_a_pack_s_data_runs_the_tests_that_read_it(self):
        self.assertEqual(parts("games/lobby/pack.toml"), {"content"})

    def test_a_sound_runs_its_lint_and_the_tests_that_load_it(self):
        self.assertTrue({"audio", "content"} <= parts("assets/sounds/block/stone.ogg"))

    def test_a_change_of_the_ci_runs_everything_but_the_install(self):
        on = parts(".github/workflows/check.yml")
        self.assertEqual(on, set(ci_plan.CI_PARTS) | {"ci"})
        self.assertNotIn("install", on)

    def test_a_file_named_by_no_rule_runs_everything(self):
        on, why = ci_plan.plan(["a-new-folder/file"])
        self.assertIn("a-new-folder/file", why["?"])
        running = {part for part, value in on.items() if value}
        self.assertTrue({"game", "hub", "launcher", "web", "mobile", "audio"} <= running)

    def test_the_install_runs_only_when_its_script_changes(self):
        self.assertEqual(parts("tools/dev/install.sh"), {"install"})
        self.assertFalse(ci_plan.everything()["install"])


class Workflow(unittest.TestCase):
    """check.yml and the plan agree on the names of the parts."""

    def setUp(self):
        self.text = CHECK.read_text()

    def test_every_output_the_workflow_reads_is_written_by_the_plan(self):
        written = set(ci_plan.PARTS) | {"e2e_full", "install", "base"}
        read = set(re.findall(r"needs\.plan\.outputs\.([a-z0-9_]+)", self.text))
        self.assertTrue(read)
        self.assertEqual(read - written, set())

    def test_the_plan_job_hands_on_every_output_it_writes(self):
        block = self.text.split("\n  plan:\n", 1)[1].split("\n    steps:\n", 1)[0]
        handed = set(
            re.findall(r"^      ([a-z0-9_]+): \$\{\{ steps\.plan\.outputs\.\1 \}\}$", block, re.M)
        )
        self.assertEqual(handed, set(ci_plan.PARTS) | {"e2e_full", "install", "base"})

    def test_every_part_with_code_has_a_job(self):
        read = set(re.findall(r"needs\.plan\.outputs\.([a-z0-9_]+)", self.text))
        # `site` and `docs` have no job yet; `ci` turns the others on
        for part in set(ci_plan.PARTS) - {"site", "docs", "ci"}:
            self.assertIn(part, read, f"no job of check.yml runs on the part {part}")

    def needs_of(self, job):
        block = self.text.split(f"\n  {job}:\n", 1)[1]
        needs = re.search(r"needs:\s*\[([^\]]*)\]", block, re.S).group(1)
        return {n.strip() for n in needs.split(",") if n.strip()}

    def test_the_job_ok_needs_every_other_job(self):
        jobs = re.findall(r"^  ([a-z0-9-]+):\n", self.text.split("\njobs:\n", 1)[1], re.M)
        self.assertEqual(set(jobs) - {"ok"}, self.needs_of("ok"))

    def test_the_deploy_verdict_waits_for_the_hub_and_not_the_client(self):
        # the hub is the only service left, and nothing that would let a red client hold its
        # deploys back
        needs = self.needs_of("deploy-ok")
        self.assertTrue({"plan", "hub", "hub-admin"} <= needs)
        self.assertFalse({n for n in needs if n.startswith(("client-", "e2e-", "launcher"))})
        job = self.text.split("\n  deploy-ok:\n", 1)[1].split("\n  ok:\n")[0]
        self.assertIn("if: always()", job)


class Base(unittest.TestCase):
    """The base of a push: the newest candidate that is an ancestor of the head."""

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.repo = self.dir.name
        self.cwd = os.getcwd()
        os.chdir(self.repo)
        self.git("init", "-q", "-b", "main")
        self.first = self.commit("crates/client/a.rs")
        self.second = self.commit("apps/hub/b.rs")
        self.git("switch", "-q", "-c", "other", self.first)
        self.elsewhere = self.commit("apps/launcher/c.rs")
        self.git("switch", "-q", "main")

    def tearDown(self):
        os.chdir(self.cwd)
        self.dir.cleanup()

    def git(self, *args):
        return subprocess.run(
            ["git", "-c", "user.name=t", "-c", "user.email=t@t", *args],
            capture_output=True, text=True, check=True,
        ).stdout.strip()

    def commit(self, path):
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        Path(path).write_text(path)
        self.git("add", path)
        self.git("commit", "-q", "-m", path)
        return self.git("rev-parse", "HEAD")

    def run_plan(self, *args):
        out = Path(self.repo) / "out"
        out.unlink(missing_ok=True)
        os.environ["GITHUB_OUTPUT"] = str(out)
        try:
            with open(os.devnull, "w") as null:
                stdout, sys.stdout = sys.stdout, null
                try:
                    ci_plan.main(list(args))
                finally:
                    sys.stdout = stdout
        finally:
            del os.environ["GITHUB_OUTPUT"]
        return dict(line.split("=", 1) for line in out.read_text().splitlines())

    def test_a_candidate_off_the_history_is_passed_over(self):
        head = self.git("rev-parse", "HEAD")
        self.assertEqual(ci_plan.choose_base(head, None, [self.elsewhere, self.first]), self.first)

    def test_only_what_changed_since_the_last_green_run_runs(self):
        candidates = f"{self.elsewhere}\n{self.first}"
        result = self.run_plan("--head", self.second, "--candidate", candidates)
        self.assertEqual(result["base"], self.first)
        self.assertEqual(result["hub"], "true")
        self.assertEqual(result["game"], "false")

    def test_no_candidate_on_the_history_runs_everything(self):
        result = self.run_plan("--head", self.second, "--candidate", self.elsewhere)
        self.assertEqual(result["base"], "")
        self.assertEqual(result["game"], "true")
        self.assertEqual(result["launcher"], "true")

    def test_a_base_git_does_not_know_runs_everything(self):
        result = self.run_plan("--head", self.second, "--base", "0" * 40)
        self.assertEqual(result["game"], "true")

    def test_a_pull_request_runs_what_changed_since_its_merge_base(self):
        # `other` forked from `first`: the hub's commit of main is not its change
        result = self.run_plan("--head", self.elsewhere, "--base", self.second)
        self.assertEqual(result["launcher"], "true")
        self.assertEqual(result["hub"], "false")
        self.assertEqual(result["game"], "false")

    def test_a_scheduled_run_runs_only_its_extra(self):
        result = self.run_plan("--none", "--with", "e2e_full")
        self.assertEqual(result["e2e_full"], "true")
        self.assertEqual(result["install"], "false")
        self.assertTrue(all(result[p] == "false" for p in ci_plan.PARTS if p != "install"))


if __name__ == "__main__":
    unittest.main()
