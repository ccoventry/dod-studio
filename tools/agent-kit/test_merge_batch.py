import contextlib
import io
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import gh_util
import merge_batch as mb
import merge_queue

REQUIRED = ["Rust workspace tests", "Clippy"]
GREEN = {name: "pass" for name in REQUIRED}


def pull(number, **over):
    return {"number": number, "title": f"PR {number}", "state": "open", "draft": False, "merged": False,
            "base": {"ref": "dev"}, "head": {"sha": f"{number:040d}", "ref": f"feat/{number}", "label": f"o:feat/{number}"},
            **over}


class FakeGitHub:
    def __init__(self, *prs):
        self.prs = {p["number"]: p for p in prs}
        self.results = {}  # sha -> list of check results, the last one repeats
        self.unfinished = set()
        self.calls = []
        self.group = None
        self.on_wait = None  # called when the group's own checks are read

    def required_checks(self):
        return REQUIRED

    def pull(self, number):
        return dict(self.prs[number])

    def checks(self, sha):
        if sha.startswith("group") and self.on_wait:
            self.on_wait()
        results = self.results.get(sha, [GREEN])
        return results.pop(0) if len(results) > 1 else results[0]

    def findings_inputs(self, number):
        body = "no such comment" if number in self.unfinished else "## Review findings\n\nnone"
        return [mb.review_findings.Comment(mb.review_findings.NOTICED_LIST_SINCE, body)], set()

    def open_pr(self, branch):
        return self.group

    def create_pr(self, branch, title, body):
        self.group = pull(900, title=title, body=body)
        self.prs[900] = self.group
        self.calls.append(("create", title))
        return self.group

    def update_pr(self, number, title, body):
        self.calls.append(("update", number))

    def merge(self, number, sha):
        self.calls.append(("merge", number, sha))
        for pr in self.prs.values():
            pr["merged"], pr["state"] = True, "closed"


class FakeGit:
    tree = "wt"

    def __init__(self):
        self.done, self.clashes, self.behind, self.calls, self.commits = {}, {}, 0, [], 0

    def fetch(self, prs):
        self.calls.append("fetch")

    def open_branch(self, branch):
        self.calls.append(branch)

    def merged(self):
        return dict(self.done)

    def merge(self, commit, subject):
        self.commits += 1
        if commit == "origin/dev":
            self.behind -= 1
            return []
        if commit in self.clashes:
            return self.clashes[commit]
        self.done[int(commit)] = commit
        return []

    def joined(self):
        return {}

    def has_dev(self):
        return self.behind <= 0

    def head(self):
        return f"group{self.commits}"

    def push(self, branch):
        self.calls.append("push")

    def clean_up(self, branch):
        self.calls.append("clean up")


class Quiet(unittest.TestCase):
    def batch(self, github, git=None, **options):
        self.said, self.now = [], 0.0

        def sleep(secs):
            self.now += secs

        return mb.Batch(github, git or FakeGit(), mb.Options(**options), clock=lambda: self.now, sleep=sleep,
                        out=self.said.append)

    def stops(self, batch, prs):
        with self.assertRaises(mb.Stop) as caught:
            batch.run(prs)
        self.assertNotIn("merge", [c[0] for c in batch.github.calls])
        return str(caught.exception)


class GroupTests(Quiet):
    def test_a_group_shares_one_pr_and_one_merge(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()
        self.batch(github, git).run([1, 2])
        self.assertEqual(github.calls, [("create", "Merge 2 approved PRs together, tested in one run: #1, #2"),
                                        ("merge", 900, "group2")])
        self.assertEqual(git.calls[-1], "clean up")

    def test_a_pr_that_is_not_ready_stops_the_group_and_every_one_is_named(self):
        github = FakeGitHub(pull(1, draft=True), pull(2), pull(3), pull(4, base={"ref": "main"}), pull(5, state="closed"))
        github.results[pull(2)["head"]["sha"]] = [{**GREEN, "Clippy": "fail"}]
        github.unfinished.add(3)
        said = self.stops(self.batch(github), [1, 2, 3, 4, 5])
        for part in ("#1 is a draft", "#2 has no green run of its own (Clippy)", "#3 ", "#4 targets main", "#5 is closed"):
            self.assertIn(part, said)

    def test_only_the_named_pr_is_waived(self):
        github = FakeGitHub(pull(1), pull(2))
        github.unfinished = {1, 2}
        self.assertNotIn("#1", self.stops(self.batch(github, waived=frozenset({1})), [1, 2]))

    def test_a_pr_that_moves_while_the_tests_run_is_not_merged(self):
        for change in ({"head": {**pull(2)["head"], "sha": "f" * 40}}, {"draft": True}, {"state": "closed"}):
            github = FakeGitHub(pull(1), pull(2))
            github.on_wait = lambda g=github, c=change: g.prs[2].update(c)
            with self.subTest(change=change):
                self.stops(self.batch(github), [1, 2])

    def test_a_red_group_merges_nothing(self):
        github = FakeGitHub(pull(1), pull(2))
        github.results["group2"] = [{}, {**GREEN, "Clippy": "pending"}, {**GREEN, "Clippy": "fail"}]
        self.assertIn("red check (Clippy)", self.stops(self.batch(github), [1, 2]))

    def test_checks_that_never_come_time_out(self):
        github = FakeGitHub(pull(1), pull(2))
        github.results["group2"] = [{}]
        self.assertIn("timed out", self.stops(self.batch(github), [1, 2]))

    def test_dev_that_moved_is_taken_in_and_tested_again(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()

        def once():
            github.on_wait, git.behind = None, 1

        github.on_wait = once
        self.batch(github, git).run([1, 2])
        self.assertEqual([c for c in github.calls if c[0] == "merge"], [("merge", 900, "group3")])
        self.assertEqual(git.calls.count("push"), 2)

    def test_a_clash_names_its_files_and_opens_nothing(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()
        git.clashes[pull(2)["head"]["sha"]] = ["docs/features.md"]
        self.assertIn("#2 clashes in docs/features.md", self.stops(self.batch(github, git), [1, 2]))
        self.assertEqual(github.calls, [])

    def test_a_second_run_goes_on_where_the_first_stopped(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()
        git.done = {1: pull(1)["head"]["sha"]}
        github.group = github.prs[900] = pull(900)
        self.batch(github, git).run([1, 2])
        self.assertEqual(git.commits, 1)
        self.assertEqual([c[0] for c in github.calls], ["update", "merge"])

    def test_a_branch_built_from_an_older_head_is_refused(self):
        git = FakeGit()
        git.done = {1: "e" * 40}
        self.assertIn("#1 has new commits", self.stops(self.batch(FakeGitHub(pull(1), pull(2)), git), [1, 2]))

    def test_a_pr_github_does_not_mark_as_merged_is_reported(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()
        merge = github.merge

        def all_but_two(number, sha):
            merge(number, sha)
            github.prs[2]["merged"] = False

        github.merge = all_but_two
        with self.assertRaisesRegex(mb.Stop, "does not show #2 as merged"):
            self.batch(github, git).run([1, 2])


class TextTests(unittest.TestCase):
    def test_groups_hold_five_in_order(self):
        self.assertEqual(mb.groups(list(range(12))), [[0, 1, 2, 3, 4], [5, 6, 7, 8, 9], [10, 11]])

    def test_the_newest_run_of_a_check_counts(self):
        runs = [{"id": 2, "name": "a", "status": "completed", "conclusion": "success"},
                {"id": 1, "name": "a", "status": "completed", "conclusion": "failure"},
                {"id": 3, "name": "b", "status": "in_progress", "conclusion": None},
                {"id": 4, "name": "c", "status": "completed", "conclusion": "skipped"},
                {"id": 5, "name": "d", "status": "completed", "conclusion": "timed_out"}]
        self.assertEqual(mb.newest_checks(runs), {"a": "pass", "b": "pending", "c": "skipping", "d": "fail"})

    def test_the_body_names_the_heads_and_the_files_joined_by_hand(self):
        member = mb.Member(7, "A fix (part of #3)", "abcdef0123", "o/fix")
        body = mb.pr_body([member], {7: ["docs/a.md"]}, "Kept both.")
        self.assertTrue(body.startswith("Release note: none\n"))
        for part in ("- #7: A fix (part of #3) (head abcdef012)", "- #7: `docs/a.md`", "Kept both."):
            self.assertIn(part, body)
        self.assertNotIn("Joined by hand", mb.pr_body([member], {}, ""))


class CommandTests(unittest.TestCase):
    def run_main(self, argv, github, store):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = mb.main(argv, github, FakeGit(), store)
        return code, out.getvalue()

    def store(self, **over):
        store = mock.Mock(**over)
        store.acquire.return_value = (True, [], [])
        store.peek.return_value = merge_queue.empty_state()
        return store

    def test_a_merged_pr_is_left_out_and_the_lock_is_released(self):
        github, store = FakeGitHub(pull(1, merged=True, state="closed"), pull(2)), self.store()
        code, said = self.run_main(["1", "2"], github, store)
        self.assertEqual(code, 0, said)
        self.assertIn("Merged already: #1", said)
        store.release.assert_called_once()

    def test_it_waits_for_the_merge_train(self):
        busy, queued = self.store(), self.store()
        busy.acquire.return_value = (False, [], [])
        queued.peek.return_value = {**merge_queue.empty_state(), "pending": [5]}
        for store in (busy, queued):
            github = FakeGitHub(pull(2))
            code, said = self.run_main(["2"], github, store)
            self.assertEqual((code, github.calls), (1, []), said)
            store.release.assert_not_called()

    def test_a_dry_run_changes_nothing(self):
        github, store = FakeGitHub(pull(1), pull(2)), self.store()
        code, said = self.run_main(["1", "2", "--dry-run"], github, store)
        self.assertEqual((code, github.calls), (0, []))
        self.assertIn("would merge #2", said)
        store.acquire.assert_not_called()


class GitTests(unittest.TestCase):
    """The branch building, on a real repository in a temp folder."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.repo = self.root / "repo"
        self.git("init", "--quiet", "--bare", str(self.root / "origin.git"), cwd=self.root)
        self.git("init", "--quiet", "-b", "dev", str(self.repo), cwd=self.root)
        self.git("config", "user.name", "t")
        self.git("config", "user.email", "t@example.com")
        self.git("remote", "add", "origin", str(self.root / "origin.git"))
        self.commit("a.txt", "one\n")
        self.git("push", "--quiet", "origin", "dev")
        self.heads = {}
        for number, name, text in ((1, "a.txt", "first\n"), (2, "b.txt", "two\n"), (3, "a.txt", "third\n")):
            self.git("switch", "--quiet", "-c", f"feat/{number}", "origin/dev")
            self.heads[number] = self.commit(name, text)
            self.git("push", "--quiet", "origin", f"HEAD:refs/pull/{number}/head")
        patched = mock.patch.object(gh_util.kit_paths, "REPO", self.repo)
        patched.start()
        self.addCleanup(patched.stop)
        self.batch = mb.Git(self.root / "wt")
        self.batch.fetch([1, 2, 3])
        self.batch.open_branch("batch/1-2-3")

    def git(self, *args, cwd=None):
        return subprocess.run(["git", *args], cwd=cwd or self.repo, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, name, text):
        (self.repo / name).write_text(text, encoding="utf-8")
        self.git("add", name)
        self.git("commit", "--quiet", "-m", name)
        return self.git("rev-parse", "HEAD")

    def join(self, number):
        return self.batch.merge(self.heads[number], f"Merge pull request #{number} from o/feat/{number}")

    def test_each_pr_is_its_own_merge_commit_and_a_clash_can_be_solved_and_gone_on_from(self):
        self.assertEqual((self.join(1), self.join(2), self.join(3)), ([], [], ["a.txt"]))
        with self.assertRaisesRegex(mb.Stop, "a merge is still open"):
            self.batch.open_branch("batch/1-2-3")
        (self.batch.tree / "a.txt").write_text("first and third\n", encoding="utf-8")
        self.git("commit", "--quiet", "-a", "--no-edit", cwd=self.batch.tree)
        self.batch.open_branch("batch/1-2-3")
        self.assertEqual(self.batch.merged(), self.heads)
        self.assertEqual(self.batch.joined(), {3: ["a.txt"]})
        self.assertTrue(self.batch.has_dev())
        self.batch.push("batch/1-2-3")
        self.assertEqual(self.git("ls-remote", "origin", "refs/heads/batch/1-2-3").split()[0], self.batch.head())
        self.batch.clean_up("batch/1-2-3")
        self.assertFalse(self.batch.tree.exists())

    def test_uncommitted_work_in_the_worktree_is_not_touched(self):
        (self.batch.tree / "a.txt").write_text("mine\n", encoding="utf-8")
        with self.assertRaisesRegex(mb.Stop, "aren't committed"):
            self.batch.open_branch("batch/1-2-3")

    def test_dev_that_moved_is_seen(self):
        self.git("switch", "--quiet", "dev")
        self.commit("c.txt", "new\n")
        self.git("push", "--quiet", "origin", "dev")
        self.batch.fetch([1])
        self.assertFalse(self.batch.has_dev())
        self.assertEqual(self.batch.merge("origin/dev", "Merge dev into the group"), [])
        self.assertTrue(self.batch.has_dev())


if __name__ == "__main__":
    unittest.main()
