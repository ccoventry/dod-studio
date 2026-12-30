"""Release branches, `release/X.Y.Z`: what main takes, what an experimental build
may be made from, and what the release notes list (docs/versioning_and_releases.md,
"Release branches"). The two guards run as written in the workflows.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import os
import re
import shutil
import subprocess
import tempfile
import unittest

from release_notes import find_pr_numbers, is_plumbing
from test_release_ref import IDENT, WORKFLOWS, git, run_script

EXPERIMENTAL_GUARD = "Allow only dev or this version's release branch"
MAIN_GUARD = "Allow only a release branch of this repo"


def text(workflow):
    return (WORKFLOWS / workflow).read_text(encoding="utf-8")


def run_guard(workflow, name, **env):
    return subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", run_script(workflow, name)],
                          env={**os.environ, **env}, capture_output=True, text=True)


@unittest.skipUnless(shutil.which("bash"), "needs bash")
class MainGuardTests(unittest.TestCase):
    def guard(self, ref, repo="o/r"):
        return run_guard("main_only_from_release.yml", MAIN_GUARD, HEAD_REF=ref, HEAD_REPO=repo,
                         HEAD_LABEL=f"o:{ref}", PR_NUMBER="7", GITHUB_REPOSITORY="o/r")

    def test_a_release_branch_is_allowed(self):
        for ref in ("release/0.3.0", "release/10.20.30"):
            with self.subTest(ref):
                done = self.guard(ref)
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_any_other_branch_is_refused(self):
        for ref in ("dev", "fix/x-1", "release/", "release/next", "release/0.3", "release/0.3.0-fix",
                    "release/0.3.0/x", "xrelease/0.3.0"):
            with self.subTest(ref):
                done = self.guard(ref)
                self.assertEqual(done.returncode, 1)
                self.assertIn("::error::", done.stdout)
                self.assertIn(f"o:{ref}'", done.stdout)

    def test_a_forks_release_branch_is_refused(self):
        self.assertEqual(self.guard("release/0.3.0", repo="someone/r").returncode, 1)

    def test_the_check_keeps_the_name_mains_ruleset_requires(self):
        self.assertIn("\n    name: PR into main comes from dev\n", text("main_only_from_release.yml"))


@unittest.skipUnless(shutil.which("bash"), "needs bash")
class ExperimentalGuardTests(unittest.TestCase):
    def guard(self, branch, version="0.3.0"):
        return run_guard("release_experimental.yml", EXPERIMENTAL_GUARD, BRANCH=branch, RELEASE_VERSION=version)

    def test_dev_and_the_versions_own_release_branch_are_allowed(self):
        for branch, version in (("dev", "0.3.0"), ("dev", "0.4.0"), ("release/0.3.0", "0.3.0")):
            with self.subTest(branch=branch, version=version):
                done = self.guard(branch, version)
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_anything_else_is_refused(self):
        for branch, version in (("main", "0.3.0"), ("feat/x-1", "0.3.0"), ("release/next", "next"),
                                ("release/0.3.0-fix", "0.3.0-fix"), ("refs/heads/dev", "0.3.0"),
                                ("release/0.3.0", "0.4.0"), ("release/0.3.0", "v0.3.0"), ("release/0.3.0", "")):
            with self.subTest(branch=branch, version=version):
                done = self.guard(branch, version)
                self.assertEqual(done.returncode, 1)
                self.assertIn("::error::", done.stdout)


class WiringTests(unittest.TestCase):
    def test_the_experimental_build_is_the_branch_the_guard_checked(self):
        workflow = text("release_experimental.yml")
        branch = "${{ github.event.inputs.branch || 'dev' }}"
        guard = workflow.index(f"- name: {EXPERIMENTAL_GUARD}")
        self.assertLess(guard, workflow.index("uses: actions/checkout@"))
        self.assertIn(f"          BRANCH: {branch}\n", workflow[guard:workflow.index("uses: actions/checkout@")])
        self.assertIn(f"          ref: refs/heads/{branch}\n", workflow)
        self.assertRegex(workflow, r"(?m)^      branch:\n(?:        .*\n)*        default: dev$")
        # Release branches share dev's required checks (one ruleset covers both).
        self.assertIn('require_ci_passed.py --sha "$SHA" --branch dev', workflow)

    def test_a_pull_request_into_a_release_branch_gets_devs_workflows(self):
        for name in ("ci.yml", "dependency_audit.yml", "close_issues_on_dev.yml"):
            with self.subTest(workflow=name):
                pull_request = re.search(r"(?ms)^  pull_request:\n(.*?)^(?:  )?\w", text(name)).group(1)
                self.assertRegex(pull_request, r'(?m)^    branches: \[dev, .*"release/\*"\]$')


class PlumbingTests(unittest.TestCase):
    def plumbing(self, head, base, cross=False):
        return is_plumbing({"headRefName": head, "baseRefName": base, "isCrossRepository": cross})

    def test_a_trunk_merged_into_another_is_plumbing(self):
        for head, base in (("release/0.3.0", "main"), ("dev", "main"), ("main", "dev"), ("release/0.3.0", "dev")):
            with self.subTest(head=head, base=base):
                self.assertTrue(self.plumbing(head, base))

    def test_a_change_is_not(self):
        for head, base in (("fix/x-1", "release/0.3.0"), ("fix/x-1", "dev"), ("release/notes-page", "dev")):
            with self.subTest(head=head, base=base):
                self.assertFalse(self.plumbing(head, base))
        self.assertFalse(self.plumbing("dev", "main", cross=True))


@unittest.skipUnless(shutil.which("git"), "needs git")
class ReleaseRangeTests(unittest.TestCase):
    """The PRs each release lists, in a repo where 0.3.0 was cut from dev, fixed and shipped
    while dev went on, and then patched."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.git("init", "-q", "-b", "main")
        cls.commit("start")
        cls.git("tag", "v0.2.1")
        cls.git("branch", "dev")
        cls.merge(1, "feat/before", "dev")
        cls.git("branch", "release/0.3.0", "dev")
        cls.merge(2, "feat/after", "dev")
        cls.merge(3, "fix/in-release", "release/0.3.0")
        cls.back_into_dev(4, "release/0.3.0")
        cls.merge_ref(5, "release/0.3.0", "main")
        cls.git("tag", "v0.3.0", "main")
        cls.back_into_dev(6, "main")
        # The patch: its branch starts from the last release's, its fix from main.
        cls.git("branch", "release/0.3.1", "release/0.3.0")
        cls.merge(7, "fix/patch", "release/0.3.1", start="main")

    @classmethod
    def git(cls, *args):
        return git(cls.tmp.name, *IDENT, *args)

    @classmethod
    def commit(cls, message):
        cls.git("commit", "-q", "--allow-empty", "-m", message)

    @classmethod
    def merge_ref(cls, number, head, base):
        cls.git("checkout", "-q", base)
        cls.git("merge", "-q", "--no-ff", "-m", f"Merge pull request #{number} from o/{head}", head)

    @classmethod
    def merge(cls, number, head, base, start=None):
        cls.git("checkout", "-q", "-b", head, start or base)
        cls.commit(f"work of {number}")
        cls.merge_ref(number, head, base)

    @classmethod
    def back_into_dev(cls, number, source):
        head = f"chore/sync-{number}"
        cls.git("checkout", "-q", "-b", head, "dev")
        cls.git("merge", "-q", "--no-ff", "-m", f"Merge {source} into dev", source)
        cls.merge_ref(number, head, "dev")

    def listed(self, span):
        merges = self.git("log", "--merges", "--format=%s", span).splitlines()
        first_parent = self.git("log", "--first-parent", "--no-merges", "--format=%s", span).splitlines()
        return find_pr_numbers(merges, first_parent)

    def test_the_release_lists_its_fix_and_not_devs_new_work(self):
        self.assertEqual(self.listed("v0.2.1..release/0.3.0"), [1, 3])
        self.assertEqual(self.listed("v0.2.1..v0.3.0"), [1, 3, 5])  # 5, the release PR, is plumbing

    def test_the_next_release_lists_only_what_came_after_the_cut(self):
        self.assertEqual(self.listed("v0.3.0..dev"), [2, 4, 6])  # 4 and 6 are the syncs

    def test_dev_has_all_of_main_again(self):
        self.assertEqual(self.git("log", "--format=%s", "dev..main"), "")

    def test_a_patch_branch_holds_all_of_main_and_lists_only_its_fix(self):
        self.assertEqual(self.git("log", "--format=%s", "release/0.3.1..main"), "")
        self.assertEqual(self.listed("v0.3.0..release/0.3.1"), [7])


if __name__ == "__main__":
    unittest.main()
