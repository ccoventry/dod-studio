"""A release can be rebuilt only from its own tag, and lands on the commit built (#2158).

The stable workflow's `ref` input once took any branch, tag or commit, and the
experimental one had the same input: either could publish other code as the
newest release, tagged at the commit the run was dispatched from. These run
the stable workflow's guard step as written in a scratch git repo, and check
the workflows' inputs and tauri-action settings.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent
WORKFLOWS = REPO / ".github" / "workflows"
GUARD = "Allow ref only as an existing release tag"


def run_script(workflow, name):
    """The `run: |` block of the step called `name`, unindented."""
    lines = (WORKFLOWS / workflow).read_text(encoding="utf-8").split("\n")
    start = lines.index(f"      - name: {name}")
    script, in_run = [], False
    for line in lines[start + 1:]:
        if line.startswith("      - ") or (line.strip() and not line.startswith("        ")):
            break
        if re.match(r"^        \S", line):
            in_run = line.strip() == "run: |"
            continue
        if in_run:
            script.append(line[10:])
    return "\n".join(script)


def git(cwd, *args):
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


@unittest.skipUnless(shutil.which("bash") and shutil.which("git"), "needs bash and git")
class GuardTests(unittest.TestCase):
    """The stable workflow's guard, in a repo where v0.11.3 tags an older commit."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.repo = cls.tmp.name
        ident = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]
        git(cls.repo, "init", "-q")
        git(cls.repo, *ident, "commit", "-q", "--allow-empty", "-m", "old release")
        git(cls.repo, *ident, "tag", "-a", "v0.11.3", "-m", "v0.11.3")
        cls.tagged = git(cls.repo, "rev-parse", "HEAD")
        git(cls.repo, *ident, "commit", "-q", "--allow-empty", "-m", "main now")
        cls.main = git(cls.repo, "rev-parse", "HEAD")
        cls.script = run_script("release_stable.yml", GUARD)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def guard(self, ref, version, sha):
        env = {**os.environ, "REF": ref, "MANUAL_VERSION": version, "SHA": sha}
        return subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", self.script],
                              cwd=self.repo, env=env, capture_output=True, text=True)

    def test_no_ref_builds_main_as_before(self):
        self.assertEqual(self.guard("", "", self.main).returncode, 0)
        self.assertEqual(self.guard("", "0.11.9", self.main).returncode, 0)

    def test_a_tag_with_its_own_version_at_its_commit_is_allowed(self):
        done = self.guard("v0.11.3", "0.11.3", self.tagged)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_anything_else_is_refused(self):
        cases = {
            "a tag with a blank version": ("v0.11.3", "", self.tagged),
            "a tag with another version": ("v0.11.3", "0.11.6", self.tagged),
            "a tag that points elsewhere than the commit built": ("v0.11.3", "0.11.3", self.main),
            "a tag that doesn't exist": ("v0.11.9", "0.11.9", self.main),
            "a branch": ("dev", "0.11.3", self.main),
            "a commit": (self.tagged, "0.11.3", self.tagged),
            "a tag without its v": ("0.11.3", "0.11.3", self.tagged),
        }
        for what, (ref, version, sha) in cases.items():
            with self.subTest(what):
                done = self.guard(ref, version, sha)
                self.assertNotEqual(done.returncode, 0)
                self.assertIn("::error::", done.stdout)


class WorkflowTests(unittest.TestCase):
    def text(self, name):
        return (WORKFLOWS / name).read_text(encoding="utf-8")

    def test_the_experimental_release_builds_dev_only(self):
        text = self.text("release_experimental.yml")
        inputs = text[text.index("workflow_dispatch:"):text.index("permissions:")]
        self.assertNotIn("ref:", inputs)
        self.assertIn("          ref: dev\n", text)

    def test_the_stable_guard_runs_before_anything_is_built(self):
        text = self.text("release_stable.yml")
        guard_at = text.index(f"- name: {GUARD}")
        self.assertLess(text.index("- name: Record the commit being built"), guard_at)
        self.assertLess(guard_at, text.index("- name: Build goldsrc-hooks"))

    def test_each_release_tags_the_commit_built_and_builds_locked(self):
        for name in ("release_stable.yml", "release_experimental.yml"):
            with self.subTest(workflow=name):
                text = self.text(name)
                action = text[text.index("uses: tauri-apps/tauri-action@"):]
                self.assertIn("releaseCommitish: ${{ steps.commit.outputs.SHA }}\n", action)
                self.assertIn('args: "-- --locked"\n', action)

    def test_manual_build_checks_of_different_refs_do_not_share_a_group(self):
        text = self.text("release_build_check.yml")
        group = re.search(r"(?m)^  group: (.*)$", text).group(1)
        self.assertIn("github.event.inputs.ref", group)


if __name__ == "__main__":
    unittest.main()
