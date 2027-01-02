import contextlib
import io
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import closing_keywords
import gh_util
import merge_batch as mb
import merge_queue

REQUIRED = ["Rust workspace tests", "Clippy"]
GREEN = {name: "pass" for name in REQUIRED}
RELEASE = "release/0.3.2"


def pull(number, **over):
    return {"number": number, "title": f"PR {number}", "body": None, "state": "open", "draft": False, "merged": False,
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

    def required_checks(self, base):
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

    def open_pr(self, branch, base):
        return self.group if self.group and self.group["base"]["ref"] == base else None

    def create_pr(self, branch, base, title, body):
        self.group = pull(900, title=title, body=body, base={"ref": base})
        self.prs[900] = self.group
        self.calls.append(("create", title))
        return self.group

    def update_pr(self, number, title, body):
        self.group["body"] = body
        self.calls.append(("update", number))

    def pr_opened(self, number):
        return "2026-12-20T00:00:00Z"

    def issue_facts(self, number):
        return "2026-12-29T00:00:00Z", False, 0, "found in a review"

    def merge(self, number, sha):
        self.calls.append(("merge", number, sha))
        for pr in self.prs.values():
            pr["merged"], pr["state"] = True, "closed"


class FakeGit:
    tree = "wt"
    runs_from_it = False

    def __init__(self, base="dev"):
        self.base, self.from_dev = base, {}
        self.done, self.clashes, self.behind, self.calls, self.commits = {}, {}, 0, [], 0
        self.hand, self.reviewed, self.inside, self.left = [], set(), set(), None

    def holds_file(self, file):
        return self.runs_from_it

    def fetch(self, prs):
        self.calls.append("fetch")

    def open_branch(self, branch):
        self.calls.append(branch)

    def merged(self):
        return dict(self.done)

    def merge(self, commit, subject):
        self.commits += 1
        if commit == f"origin/{self.base}":
            self.behind -= 1
            return []
        if commit in self.clashes:
            return self.clashes[commit]
        if commit not in self.inside:
            self.done[int(commit)] = commit
        return []

    def by_hand(self, heads):
        return self.hand

    def dev_work(self, head):
        return self.from_dev.get(head, [])

    def holds(self, commit, tip="HEAD"):
        return commit in self.reviewed

    def open_tree(self):
        pass

    def known(self, branch):
        return bool(self.done)

    def pushed(self, branch):
        return None

    def drop_branch(self, branch):
        self.done, self.hand = {}, []
        self.calls.append("drop " + branch)

    def has_base(self):
        return self.behind <= 0

    def head(self):
        return f"group{self.commits}"

    def push(self, branch):
        self.calls.append("push")

    def clean_up(self, branch):
        self.calls.append("clean up")
        return self.left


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

    def test_a_small_row_filed_on_a_new_issue_is_refused(self):
        github = FakeGitHub(pull(1))
        table = ("## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n"
                 "| 1 | A thing | low | Filed #3000 |")
        github.findings_inputs = lambda n: ([mb.review_findings.Comment(mb.review_findings.NOTICED_LIST_SINCE, table)], set())
        self.assertIn("Filed #3000", self.stops(self.batch(github), [1]))

    def test_a_hand_made_change_in_code_is_opened_and_waits_for_its_review(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()
        git.hand = [mb.ByHand("a" * 40, "#2", ("src/a.rs",)), mb.ByHand("b" * 40, "a fix", ("docs/a.md",))]
        said = self.stops(self.batch(github, git), [1, 2])
        self.assertIn("--joins-reviewed aaaaaaaaa", said)
        self.assertNotIn("a fix", said)
        self.assertEqual([c[0] for c in github.calls], ["create"])
        self.assertIn("- `a fix` in bbbbbbbbb: `docs/a.md`", github.group["body"])
        git.reviewed.add("a" * 40)
        self.batch(github, git, joins_reviewed="aaaaaaaaa").run([1, 2])
        self.assertEqual(github.calls[-1][0], "merge")

    def test_a_pr_already_inside_another_is_refused(self):
        git = FakeGit()
        git.inside.add(pull(1)["head"]["sha"])
        self.assertIn("no merge commit of its own", self.stops(self.batch(FakeGitHub(pull(1), pull(2)), git), [2, 1]))

    def test_rebuild_starts_the_group_again_after_a_new_commit(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()
        git.done, git.hand = {1: "e" * 40}, [mb.ByHand("a" * 40, "#1", ("src/a.rs",))]
        self.assertIn("--drop-joins", self.stops(self.batch(github, git, rebuild=True), [1, 2]))
        self.batch(github, git, rebuild=True, drop_joins=True).run([1, 2])
        self.assertIn("drop batch/1-2", git.calls)
        self.assertEqual(github.calls[-1][0], "merge")

    def test_a_second_run_keeps_the_note(self):
        github = FakeGitHub(pull(1), pull(2))
        github.results["group2"] = [{**GREEN, "Clippy": "fail"}]
        self.assertIn("close #900", self.stops(self.batch(github, note="Both kept.\nTwice."), [1, 2]))
        del github.results["group2"]
        self.batch(github).run([1, 2])
        self.assertEqual(mb.note_of(github.group["body"]), "Both kept.\nTwice.")

    def test_a_failed_clean_up_does_not_stop_the_run(self):
        git = FakeGit()
        git.left = "wt holds files"
        self.batch(FakeGitHub(pull(1)), git).run([1])
        self.assertIn("not cleaned up, the group is in all the same: wt holds files", self.said)

    def test_the_open_pr_names_the_waived_ones(self):
        github = FakeGitHub(pull(1), pull(2))
        github.unfinished = {2}
        self.batch(github, waived=frozenset({2})).run([1, 2])
        self.assertIn("except #2, which the owner let through", github.group["body"])

    def test_a_pr_github_does_not_mark_as_merged_is_reported(self):
        github, git = FakeGitHub(pull(1), pull(2)), FakeGit()
        merge = github.merge

        def all_but_two(number, sha):
            merge(number, sha)
            github.prs[2]["merged"] = False

        github.merge = all_but_two
        with self.assertRaisesRegex(mb.Stop, "does not show #2 as merged"):
            self.batch(github, git).run([1, 2])


class ReleaseGroupTests(Quiet):
    """A group into a release branch."""

    def release_pull(self, number, **over):
        return pull(number, **{"base": {"ref": RELEASE}, **over})

    def test_a_group_with_two_targets_is_refused_either_way(self):
        def github():
            return FakeGitHub(self.release_pull(1), pull(2), pull(3, base={"ref": "release/0.3.1"}),
                              pull(4, base={"ref": "main"}))

        self.assertEqual(self.stops(self.batch(github(), FakeGit(RELEASE)), [1, 2, 3, 4]),
                         "; ".join(f"#{n} targets {target}, not {RELEASE}"
                                   for n, target in ((2, "dev"), (3, "release/0.3.1"), (4, "main"))))
        self.assertIn(f"#1 targets {RELEASE}, not dev", self.stops(self.batch(github()), [1, 2]))

    def test_a_pr_whose_target_changes_while_the_tests_run_is_not_merged(self):
        github = FakeGitHub(self.release_pull(1), self.release_pull(2))
        github.on_wait = lambda: github.prs[2].update(base={"ref": "dev"})
        self.assertIn("#2 targets dev", self.stops(self.batch(github, FakeGit(RELEASE)), [1, 2]))

    def test_a_release_branch_that_moved_is_taken_in_and_tested_again(self):
        github, git = FakeGitHub(self.release_pull(1), self.release_pull(2)), FakeGit(RELEASE)

        def once():
            github.on_wait, git.behind = None, 1

        github.on_wait = once
        self.batch(github, git).run([1, 2])
        self.assertEqual([c for c in github.calls if c[0] == "merge"], [("merge", 900, "group3")])
        self.assertIn(f"{RELEASE} moved while the checks ran; taking it in and testing again", self.said)

    def test_a_pr_made_from_dev_is_refused_before_anything_is_built(self):
        github, git = FakeGitHub(self.release_pull(1), self.release_pull(2)), FakeGit(RELEASE)
        git.from_dev = {pull(2)["head"]["sha"]: ["a one", "b two", "c three", "d four", "e five"]}
        batch = self.batch(github, git)
        for attempt in (batch.preview, batch.run):
            with self.assertRaisesRegex(mb.Stop, r"does not have would come in with #2 \(a one, b two, c three and 2 more\)"):
                attempt([1, 2])
        self.assertEqual((set(git.calls), github.calls), ({"fetch"}, []))

    def test_a_group_pr_whose_target_changes_while_the_tests_run_is_not_merged(self):
        for base, other in ((RELEASE, "main"), ("dev", RELEASE)):
            github = FakeGitHub(pull(1, base={"ref": base}))
            github.on_wait = lambda g=github, o=other: g.group.update(base={"ref": o})
            self.assertIn(f"#900, the group's PR, targets {other} now, not {base}",
                          self.stops(self.batch(github, FakeGit(base)), [1]))

    def test_a_second_run_goes_on_with_the_open_pr_into_the_release(self):
        github, git = FakeGitHub(self.release_pull(1)), FakeGit(RELEASE)
        github.results["group1"] = [{**GREEN, "Clippy": "fail"}]
        self.stops(self.batch(github, git), [1])
        del github.results["group1"]
        self.batch(github, git).run([1])
        self.assertEqual([c[0] for c in github.calls], ["create", "update", "merge"])

    def test_a_clash_joined_by_hand_names_the_release_branch_in_the_pr(self):
        github, git = FakeGitHub(self.release_pull(1)), FakeGit(RELEASE)
        git.hand = [mb.ByHand("a" * 40, "#1", ("docs/a.md",))]
        self.batch(github, git).run([1])
        self.assertIn(f"or with {RELEASE},", github.group["body"])

    def test_the_texts_name_the_release_branch(self):
        self.assertEqual(mb.pr_title([7], RELEASE), f"Merge #7, tested on the newest {RELEASE}")
        self.assertIn(f"or with {RELEASE},", mb.pr_body([], [mb.ByHand("a" * 40, RELEASE, ("a.rs",))], base=RELEASE))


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
        body = mb.pr_body([member], [mb.ByHand("c" * 40, "#7", ("docs/a.md",))], "Kept both.")
        self.assertTrue(body.startswith("Release note: none\n"))
        for part in ("- #7: `A fix (part of #3)` (head abcdef012)", "- #7 in ccccccccc: `docs/a.md`", "Kept both."):
            self.assertIn(part, body)
        self.assertNotIn("by hand", mb.pr_body([member]))

    def test_a_waived_pr_is_named_in_the_body(self):
        members = [mb.Member(n, "A", "a" * 40, "o/a") for n in (7, 8)]
        self.assertIn("except #8, which the owner let through", mb.pr_body(members, waived={8, 9}))

    def test_a_title_that_says_fixes_closes_nothing_from_the_group_pr(self):
        body = mb.pr_body([mb.Member(7, "Fixes #12, the `crash`", "a" * 40, "o/a")])
        body += mb.pr_body([], [mb.ByHand("a" * 40, "#5 follow-up: fixes #12", ("a.rs",))])
        self.assertEqual(list(closing_keywords.closed_issues(body, closing_keywords.THIS_REPO)), [])

    def test_the_issue_workflow_leaves_a_groups_commit_titles_alone(self):
        self.assertTrue(mb.branch_name([1, 2]).startswith("batch/"))
        workflow = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "close_issues_on_dev.yml"
        self.assertIn('[ "${HEAD_REF#batch/}" = "$HEAD_REF" ]', workflow.read_text(encoding="utf-8"))

    def test_a_group_of_one_has_a_title_of_its_own(self):
        self.assertEqual(mb.pr_title([7]), "Merge #7, tested on the newest dev")


class GitHubTests(unittest.TestCase):
    def ask(self, answer, call):
        """(what `call` gives, the `gh` calls it made)."""
        asked = []

        def gh_json(args):
            asked.append(args)
            return answer(args)

        with mock.patch.object(gh_util, "gh_json", gh_json):
            return call(mb.GitHub()), asked

    def test_the_merge_names_the_checked_commit(self):
        _, asked = self.ask(lambda a: {}, lambda g: g.merge(9, "abc"))
        self.assertEqual(asked, [["api", "-X", "PUT", "repos/{owner}/{repo}/pulls/9/merge", "-f", "merge_method=merge",
                                  "-f", "sha=abc"]])

    def test_a_release_groups_pr_and_checks_are_those_of_its_branch(self):
        rules = ('[{"type": "required_status_checks", "parameters": {"required_status_checks":'
                 ' [{"context": "Clippy"}]}}]')
        github = mb.GitHub()
        for base in ("dev", RELEASE):
            _, asked = self.ask(lambda a: [], lambda g, b=base: (g.open_pr("batch/1", b), g.create_pr("batch/1", b, "t", "b")))
            self.assertIn(f"&base={base}&", asked[0][1])
            self.assertIn(f"base={base}", asked[1])
            with mock.patch.object(github, "_ok", return_value=rules) as ok:
                self.assertEqual(github.required_checks(base), ["Clippy"])
            ok.assert_called_once_with(["api", f"repos/{{owner}}/{{repo}}/rules/branches/{base}"])
            with mock.patch.object(github, "_ok", return_value="[]"):
                with self.assertRaisesRegex(mb.ToolError, f"the {base} ruleset lists no required checks"):
                    github.required_checks(base)

    def test_pages_are_read_to_the_end(self):
        run = {"name": "x", "status": "completed", "conclusion": "success"}
        pages = {"1": [{**run, "id": n, "name": str(n)} for n in range(100)], "2": [{**run, "id": 100, "name": "last"}]}
        found, asked = self.ask(lambda a: {"check_runs": pages[a[1][-1]]}, lambda g: g.checks("abc"))
        self.assertEqual((len(found), found["last"], len(asked)), (101, "pass", 2))

    def test_a_forks_branch_of_the_same_name_is_not_the_group(self):
        def pr(repo):
            return {"head": {"ref": "batch/1-2", "repo": repo}, "base": {"repo": {"full_name": "o/r"}}}
        for repo, found in (({"full_name": "x/r"}, False), (None, False), ({"full_name": "o/r"}, True)):
            got, _ = self.ask(lambda a, r=repo: [pr(r)], lambda g: g.open_pr("batch/1-2", "dev"))
            self.assertEqual(got is not None, found, repo)

    def test_a_hidden_findings_comment_does_not_count(self):
        comment = {"body": "## Review findings\n\nnone", "created_at": "2026-12-29T00:00:00Z",
                   "author_association": "OWNER"}
        for hidden, counts in (({"minimized": None}, True), ({"minimized": {"reason": "outdated"}}, False), ({}, False)):
            rows = [{**comment, **hidden}]
            (comments, _), _ = self.ask(lambda a, r=rows: r if "/comments" in a[1] else [{"sha": "a" * 40}],
                                        lambda g: g.findings_inputs(1))
            self.assertEqual(mb.review_findings.findings_problem(comments, set()) is None, counts, hidden)


class CommandTests(unittest.TestCase):
    def run_main(self, argv, github, store, git=FakeGit):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = mb.main(argv, github, git() if git is FakeGit else git, store)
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

    def test_every_group_is_checked_before_the_first_merge(self):
        for extra in ([], ["--dry-run"]):
            github = FakeGitHub(*(pull(n) for n in range(1, 8)))
            github.prs[1]["draft"], github.unfinished = True, {7}
            code, said = self.run_main([str(n) for n in range(1, 8)] + extra, github, self.store())
            self.assertEqual((code, github.calls), (1, []), said)
            self.assertIn("#1 is a draft; #7 ", said)

    def test_a_run_that_ended_before_its_clean_up_is_cleaned_up_by_the_next(self):
        git, github = FakeGit(), FakeGitHub(pull(1, merged=True, state="closed"))
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(mb.main(["1"], github, git, self.store()), 0)
        self.assertEqual(git.calls, ["clean up"])

    def test_the_copy_in_the_folder_it_deletes_refuses_to_run(self):
        git, github, out = FakeGit(), FakeGitHub(pull(1)), io.StringIO()
        git.runs_from_it = True
        with contextlib.redirect_stdout(out):
            self.assertEqual(mb.main(["1"], github, git, self.store()), 1)
        self.assertIn("run it from the main checkout", out.getvalue())
        self.assertEqual((git.calls, github.calls), ([], []))

    def test_a_waiver_for_a_pr_not_given_is_named(self):
        code, said = self.run_main(["1", "--dry-run", "2", "--skip-findings-check", "99"], FakeGitHub(pull(1), pull(2)),
                                   self.store())
        self.assertEqual(code, 0, said)
        self.assertIn("not queued (ignored, not saved): #99", said)

    def test_options_for_one_group_are_refused_with_two(self):
        for extra in (["--note", "x"], ["--rebuild"], ["--joins-reviewed", "abcdef0"]):
            with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                mb.parse(["1", "2", "3", "4", "5", "6", *extra])

    def test_only_dev_and_a_release_branch_are_taken(self):
        self.assertEqual(mb.parse(["1"]).into, "dev")
        for name in ("dev", RELEASE, "release/10.20.30"):
            self.assertEqual(mb.parse(["1", "--into", name]).into, name)
        for name in ("main", "", "release/0.3", "release/0.3.2-rc", "release/0.3.2\n", "xrelease/0.3.2", "release/*",
                     "origin/dev", "refs/heads/main", "feat/1"):
            with self.subTest(name=name), self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                mb.parse(["1", "--into", name])

    def test_the_branch_named_is_the_runs_one_target(self):
        for extra, base in (([], "dev"), (["--into", RELEASE], RELEASE)):
            github = FakeGitHub(pull(1, base={"ref": base}))
            with (mock.patch.object(github, "required_checks", return_value=REQUIRED) as checks,
                  mock.patch.object(mb, "Git", side_effect=FakeGit) as git):
                code, said = self.run_main(["1", *extra], github, self.store(), git=None)
            self.assertEqual(code, 0, said)
            git.assert_called_once_with(base=base)
            checks.assert_called_once_with(base)
            self.assertEqual(github.group["base"], {"ref": base})
            self.assertEqual(github.calls[0], ("create", f"Merge #1, tested on the newest {base}"))

    def test_a_dry_run_names_the_release_branch(self):
        code, said = self.run_main(["1", "--dry-run", "--into", RELEASE], FakeGitHub(pull(1, base={"ref": RELEASE})),
                                   self.store(), FakeGit(RELEASE))
        self.assertEqual(code, 0, said)
        self.assertIn(f"Merge #1, tested on the newest {RELEASE}", said)

    def test_a_fix_that_went_into_dev_is_not_taken_for_one_in_the_release(self):
        def github():
            return FakeGitHub(pull(1, merged=True, state="closed"), pull(2, base={"ref": RELEASE}))
        hub = github()
        code, said = self.run_main(["1", "2", "--into", RELEASE], hub, self.store(), FakeGit(RELEASE))
        self.assertEqual((code, hub.calls), (1, []), said)
        self.assertIn("#1 is merged already, into dev", said)
        hub = github()
        hub.prs[1]["base"] = {"ref": RELEASE}
        code, said = self.run_main(["1", "2", "--into", RELEASE], hub, self.store(), FakeGit(RELEASE))
        self.assertEqual(code, 0, said)
        self.assertIn("Merged already: #1\n", said)
        hub = FakeGitHub(pull(1, merged=True, state="closed", base={"ref": RELEASE}), pull(2))
        code, said = self.run_main(["1", "2"], hub, self.store())
        self.assertEqual(code, 0, said)
        self.assertIn(f"Merged already: #1 (into {RELEASE})\n", said)

    def test_joins_reviewed_takes_only_a_commit_hash(self):
        self.assertEqual(mb.parse(["1", "--joins-reviewed", "abcdef0"]).joins_reviewed, "abcdef0")
        for name in ("HEAD", "batch/1", "abc", "origin/dev"):
            with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                mb.parse(["1", "--joins-reviewed", name])

    def test_the_lock_names_this_tool(self):
        store = self.store()
        self.run_main(["1"], FakeGitHub(pull(1)), store)
        store.acquire.assert_called_once_with([], tool="merge_batch.py")

    def test_a_title_outside_cp1252_is_printed(self):
        raw = io.BytesIO()
        with contextlib.redirect_stdout(io.TextIOWrapper(raw, encoding="cp1252")) as out:
            code = mb.main(["1", "--dry-run"], FakeGitHub(pull(1, title="a \u2192 b \u2605")), FakeGit(), self.store())
            out.flush()
            self.assertEqual((code, "a \u2192 b \u2605" in raw.getvalue().decode("utf-8")), (0, True))

    def test_a_dry_run_changes_nothing(self):
        github, store = FakeGitHub(pull(1), pull(2)), self.store()
        code, said = self.run_main(["1", "2", "--dry-run"], github, store)
        self.assertEqual((code, github.calls), (0, []))
        self.assertIn("would merge #2", said)
        store.acquire.assert_not_called()


class RealRepo(unittest.TestCase):
    """A real repository in a temp folder, with a bare one as its GitHub."""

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
        patched = mock.patch.object(gh_util.kit_paths, "REPO", self.repo)
        patched.start()
        self.addCleanup(patched.stop)

    def git(self, *args, cwd=None):
        return subprocess.run(["git", *args], cwd=cwd or self.repo, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, name, text):
        (self.repo / name).write_text(text, encoding="utf-8")
        self.git("add", name)
        self.git("commit", "--quiet", "-m", name)
        return self.git("rev-parse", "HEAD")

    def open_pr(self, number, start, name, text):
        """A PR whose branch starts at `start` and changes one file."""
        self.git("switch", "--quiet", "-c", f"feat/{number}", start)
        self.heads[number] = self.commit(name, text)
        self.git("push", "--quiet", "origin", f"HEAD:refs/pull/{number}/head")


class ReleaseRepoTests(RealRepo):
    """Whole runs into a release branch. Only GitHub's answers are made up: its merge is a push."""

    def setUp(self):
        super().setUp()
        self.git("push", "--quiet", "origin", "dev:main", f"dev:{RELEASE}")
        self.git("switch", "--quiet", "-c", "feat/9")
        self.commit("feature.txt", "dev only\n")
        self.git("switch", "--quiet", "dev")
        self.git("merge", "--quiet", "--no-ff", "-m", "Merge pull request #9 from o/feat/9", "feat/9")
        self.feature = self.git("rev-parse", "HEAD")
        self.git("push", "--quiet", "origin", "dev")
        self.git("fetch", "--quiet", "origin")
        for number in (1, 2):
            self.open_pr(number, f"origin/{RELEASE}", f"fix{number}.txt", "fix\n")
        self.before = self.refs()

    def refs(self):
        """{branch: commit} of the made-up GitHub."""
        lines = self.git("for-each-ref", "--format=%(refname:short) %(objectname)", "refs/heads", cwd=self.root / "origin.git")
        return dict(line.split() for line in lines.splitlines())

    def move(self, branch, name):
        """Somebody else's commit lands on `branch`."""
        self.git("fetch", "--quiet", "origin")
        self.git("switch", "--quiet", "--detach", f"origin/{branch}")
        self.commit(name, "late\n")
        self.git("push", "--quiet", "origin", f"HEAD:{branch}")

    def github(self, *numbers):
        github = FakeGitHub(*(pull(n, base={"ref": RELEASE}, head={**pull(n)["head"], "sha": self.heads[n]}) for n in numbers))
        answer = github.merge

        def merge(number, sha):
            self.git("push", "--quiet", "origin", f"{sha}:{RELEASE}")
            answer(number, sha)

        github.merge = merge
        return github

    def run_group(self, github, numbers, **options):
        batch = mb.Batch(github, mb.Git(self.root / "wt", RELEASE), mb.Options(**options), sleep=lambda _s: None,
                         out=lambda _t: None)
        batch.preview(numbers)
        batch.run(numbers)

    def files(self, branch):
        return set(self.git("ls-tree", "--name-only", branch, cwd=self.root / "origin.git").split())

    def subjects(self):
        return self.git("log", "--first-parent", "--format=%s", f"{self.before[RELEASE]}..{RELEASE}",
                        cwd=self.root / "origin.git").splitlines()

    def test_a_group_lands_on_the_release_branch_alone(self):
        self.run_group(self.github(1, 2), [1, 2])
        self.assertEqual(self.files(RELEASE), {"a.txt", "fix1.txt", "fix2.txt"})
        self.assertEqual(self.subjects(), ["Merge pull request #2 from o/feat/2", "Merge pull request #1 from o/feat/1"])
        self.assertEqual({b: c for b, c in self.refs().items() if b in ("dev", "main")},
                         {b: self.before[b] for b in ("dev", "main")})
        self.assertFalse((self.root / "wt").exists())

    def test_a_release_branch_that_moves_during_the_tests_is_taken_in_before_the_merge(self):
        github, tested = self.github(1, 2), []
        github.checks = lambda sha: (tested.append(sha), GREEN)[1]
        opened = github.create_pr

        def create_pr(*args):
            self.move(RELEASE, "late.txt")
            return opened(*args)

        github.create_pr = create_pr
        self.run_group(github, [1, 2])
        self.assertEqual(self.files(RELEASE), {"a.txt", "fix1.txt", "fix2.txt", "late.txt"})
        self.assertIn(self.refs()[RELEASE], tested, "what landed is what was tested")
        self.assertEqual(self.subjects()[0], f"Merge {RELEASE} into the group")

    def test_a_red_group_leaves_every_branch_as_it_was(self):
        github = self.github(1, 2)
        checks = github.checks
        github.checks = lambda sha: checks(sha) if sha in self.heads.values() else {**GREEN, "Clippy": "fail"}
        with self.assertRaisesRegex(mb.Stop, "red check"):
            self.run_group(github, [1, 2])
        after = self.refs()
        self.assertEqual(after.pop("batch/1-2"), self.git("rev-parse", "batch/1-2"))
        self.assertEqual(after, self.before)

    def test_a_branch_made_from_dev_is_refused_and_one_that_brings_main_is_not(self):
        self.open_pr(3, "origin/dev", "fix3.txt", "fix\n")
        # Retargeted, then brought up to date with a release that is back in dev: two merge bases.
        self.move(RELEASE, "late.txt")
        self.git("fetch", "--quiet", "origin")
        self.git("switch", "--quiet", "-c", "back", "origin/dev")
        self.git("merge", "--quiet", "--no-edit", f"origin/{RELEASE}")
        self.git("push", "--quiet", "origin", "HEAD:dev")
        self.open_pr(4, self.feature, "fix4.txt", "fix\n")
        self.git("merge", "--quiet", "--no-edit", f"origin/{RELEASE}")
        self.heads[4] = self.git("rev-parse", "HEAD")
        self.git("push", "--quiet", "origin", "HEAD:refs/pull/4/head")
        for number in (3, 4):
            with self.assertRaisesRegex(mb.Stop, rf"come in with #{number} \(.*{self.feature[:9]} Merge pull request #9 "):
                self.run_group(self.github(1, number), [1, number])
        self.assertNotIn("batch/1-3", self.refs())
        # main's own commit, which dev has too by then, belongs in a release.
        self.move("main", "shipped.txt")
        self.git("fetch", "--quiet", "origin")
        self.git("switch", "--quiet", "back")
        self.git("merge", "--quiet", "--no-edit", "origin/main")
        self.git("push", "--quiet", "origin", "HEAD:dev")
        self.open_pr(5, "origin/main", "fix5.txt", "fix\n")
        self.run_group(self.github(5), [5])
        self.assertEqual(self.files(RELEASE), {"a.txt", "late.txt", "shipped.txt", "fix5.txt"})

    def test_a_branch_made_from_dev_is_refused_when_this_clone_has_an_older_dev(self):
        other = self.root / "other"
        self.git("clone", "--quiet", "-b", "dev", str(self.root / "origin.git"), str(other), cwd=self.root)
        self.git("config", "user.name", "t", cwd=other)
        self.git("config", "user.email", "t@example.com", cwd=other)
        # The release has all of dev this clone knows of; what came after is only on GitHub.
        self.git("push", "--quiet", "origin", f"origin/dev:{RELEASE}")
        for title, ref in (("new feature", "refs/heads/dev"), ("fix", "refs/pull/3/head")):
            self.git("commit", "--quiet", "--allow-empty", "-m", title, cwd=other)
            self.git("push", "--quiet", "origin", f"HEAD:{ref}", cwd=other)
        self.heads[3] = self.git("rev-parse", "HEAD", cwd=other)
        with self.assertRaisesRegex(mb.Stop, r"come in with #3 \([0-9a-f]{9} new feature\)"):
            self.run_group(self.github(3), [3])

    def test_a_fix_dev_already_has_is_refused_and_named(self):
        self.git("switch", "--quiet", "--detach", "origin/dev")
        self.git("merge", "--quiet", "--no-ff", "-m", "Merge pull request #1 from o/feat/1", self.heads[1])
        self.git("push", "--quiet", "origin", "HEAD:dev")
        with self.assertRaisesRegex(mb.Stop, rf"#1 \({self.heads[1][:9]} fix1.txt\).*git cherry-pick -x"):
            self.run_group(self.github(1, 2), [1, 2])

    def test_a_group_branch_left_from_dev_is_not_used_for_the_release(self):
        self.move("dev", "late.md")  # a plain commit of Markdown, which could pass for one of the group's own
        old = mb.Git(self.root / "wt")
        old.fetch([1])
        old.open_branch("batch/1-2")
        old.merge(self.heads[1], "Merge pull request #1 from o/feat/1")
        old.push("batch/1-2")
        before, github = self.refs(), self.github(1, 2)
        with self.assertRaisesRegex(mb.Stop, "batch/1-2 holds commits of dev .* --rebuild --drop-joins"):
            self.run_group(github, [1, 2])
        self.assertEqual((self.refs(), github.calls), (before, []))
        self.run_group(self.github(1, 2), [1, 2], rebuild=True, drop_joins=True)
        self.assertEqual(self.files(RELEASE), {"a.txt", "fix1.txt", "fix2.txt"})


class GitTests(RealRepo):
    """The branch building."""

    def setUp(self):
        super().setUp()
        for number, name, text in ((1, "a.txt", "first\n"), (2, "b.txt", "two\n"), (3, "a.txt", "third\n")):
            self.open_pr(number, "origin/dev", name, text)
        self.batch = mb.Git(self.root / "wt")
        self.batch.fetch([1, 2, 3])
        self.batch.open_branch("batch/1-2-3")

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
        self.assertEqual([(h.what, h.files) for h in self.batch.by_hand(self.heads)], [("#3", ("a.txt",))])
        self.assertTrue(self.batch.has_base())
        self.batch.push("batch/1-2-3")
        self.assertEqual(self.git("ls-remote", "origin", "refs/heads/batch/1-2-3").split()[0], self.batch.head())
        self.assertIn("did not go in", self.batch.clean_up("batch/1-2-3"))
        self.assertTrue(self.batch.tree.exists())
        self.land()
        self.assertIsNone(self.batch.clean_up("batch/1-2-3"))
        self.assertFalse(self.batch.tree.exists())
        self.assertEqual(self.git("branch", "--list", "batch/*"), "")
        self.assertIsNone(self.batch.clean_up("batch/1-2-3"), "nothing left to clean")

    def land(self):
        self.git("push", "--quiet", "origin", "batch/1-2-3:dev")

    def commit_here(self, name, text, title):
        (self.batch.tree / name).write_text(text, encoding="utf-8")
        self.git("add", name, cwd=self.batch.tree)
        self.git("commit", "--quiet", "-m", title, cwd=self.batch.tree)

    def test_the_new_branch_does_not_track_dev(self):
        self.assertEqual(self.git("for-each-ref", "--format=%(upstream)", "refs/heads/batch"), "")

    def test_a_commit_of_its_own_and_a_dev_merge_solved_by_hand_are_listed(self):
        self.join(1)
        self.commit_here("b.md", "x\n", "hand fix")
        self.git("switch", "--quiet", "-C", "dev", "origin/dev")
        self.commit("a.txt", "dev's\n")
        self.git("push", "--quiet", "origin", "dev")
        self.batch.fetch([])
        self.assertEqual(self.batch.merge("origin/dev", "Merge dev into the group"), ["a.txt"])
        (self.batch.tree / "a.txt").write_text("both\n", encoding="utf-8")
        self.git("commit", "--quiet", "-a", "--no-edit", cwd=self.batch.tree)
        found = self.batch.by_hand(self.heads)
        self.assertEqual([(h.what, h.files, h.is_docs()) for h in found],
                         [("hand fix", ("b.md",), True), ("dev", ("a.txt",), False)])
        self.assertFalse(self.batch.holds(found[1].commit, found[0].commit))
        self.assertTrue(self.batch.holds(found[0].commit, found[1].commit))

    def solved(self, *files):
        """Commits an open clash as it stands in the folder."""
        self.git("add", *files, cwd=self.batch.tree)
        self.git("commit", "--quiet", "--no-edit", cwd=self.batch.tree)
        return [(h.what, h.files) for h in self.batch.by_hand(self.heads)]

    def test_a_clash_solved_by_keeping_one_side_is_listed(self):
        self.join(1)
        self.assertEqual(self.join(3), ["a.txt"])
        self.git("checkout", "--quiet", "--ours", "a.txt", cwd=self.batch.tree)
        self.assertEqual(self.solved("a.txt"), [("#3", ("a.txt",))])

    def test_a_binary_clash_kept_as_ours_is_listed(self):
        for number in (4, 5):
            self.head(number, lambda n=number: (self.repo / "x.bin").write_bytes(b"\0" + bytes([n])))
        self.join(4)
        self.assertEqual(self.join(5), ["x.bin"])
        self.assertEqual(self.solved("x.bin"), [("#5", ("x.bin",))])

    def amended(self, *change):
        """What is listed after a clean merge of #2 was amended with `git <change>`."""
        self.join(2)
        self.git(*change, cwd=self.batch.tree)
        self.git("commit", "--quiet", "--amend", "--no-edit", cwd=self.batch.tree)
        return [(h.what, h.files, h.is_docs()) for h in self.batch.by_hand(self.heads)]

    def test_an_amended_merge_that_moves_code_to_markdown_is_not_docs(self):
        self.assertEqual(self.amended("mv", "a.txt", "a.md"), [("#2", ("a.md", "a.txt"), False)])

    def test_an_amended_merge_that_drops_a_file_is_listed(self):
        self.assertEqual(self.amended("rm", "--quiet", "b.txt"), [("#2", ("b.txt",), False)])

    def test_a_binary_clash_with_dev_is_listed(self):
        self.head(4, lambda: (self.repo / "x.bin").write_bytes(b"\0a"))
        self.head(5, lambda: (self.repo / "x.bin").write_bytes(b"\0b"))
        self.git("push", "--quiet", "origin", "HEAD:dev")
        self.join(4)
        self.batch.fetch([])
        self.assertEqual(self.batch.merge("origin/dev", "Merge dev into the group"), ["x.bin"])
        self.assertEqual(self.solved("x.bin"), [("dev", ("x.bin",))])

    def test_a_file_deleted_by_one_and_changed_by_the_other_is_listed(self):
        self.head(4, lambda: (self.repo / "a.txt").unlink())
        self.join(1)
        self.assertEqual(self.join(4), ["a.txt"])
        self.assertEqual(self.solved("a.txt"), [("#4", ("a.txt",))])

    def head(self, number, change):
        """A PR of its own, from dev, with what `change` does to the folder."""
        self.git("switch", "--quiet", "--detach", "origin/dev")
        change()
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", f"PR {number}")
        self.heads[number] = self.git("rev-parse", "HEAD")

    def test_a_code_file_moved_to_markdown_is_not_docs(self):
        self.git("mv", "a.txt", "a.md", cwd=self.batch.tree)
        self.git("commit", "--quiet", "-m", "move", cwd=self.batch.tree)
        self.assertEqual([(h.files, h.is_docs()) for h in self.batch.by_hand({})], [(("a.md", "a.txt"), False)])

    def test_a_change_made_after_the_reviewed_commit_stops(self):
        self.commit_here("x.rs", "1\n", "one")
        read = self.batch.head()
        batch = mb.Batch(None, self.batch, mb.Options(joins_reviewed=read[:9]))
        batch.stop_unreviewed(9, self.batch.by_hand({}))
        self.commit_here("x.rs", "2\n", "two")
        with self.assertRaisesRegex(mb.Stop, r"in code \(two\)"):
            batch.stop_unreviewed(9, self.batch.by_hand({}))

    def test_rebuild_keeps_hand_work_that_is_only_on_github(self):
        self.commit_here("x.rs", "1\n", "by hand")
        self.batch.push("batch/1-2-3")
        self.git("switch", "--quiet", "--detach", "origin/dev", cwd=self.batch.tree)
        self.git("branch", "--quiet", "-D", "batch/1-2-3")
        with self.assertRaisesRegex(mb.Stop, "holds changes made by hand"):
            mb.Batch(None, self.batch, mb.Options(rebuild=True)).start_again([], "batch/1-2-3")
        self.assertNotEqual(self.git("ls-remote", "origin", "refs/heads/batch/*"), "")

    def test_a_merge_of_a_pr_outside_the_group_stops(self):
        self.join(1)
        self.join(2)
        with self.assertRaisesRegex(mb.Stop, "not in the group"):
            self.batch.by_hand({1: self.heads[1]})

    def test_a_pushed_group_is_picked_up_from_another_clone(self):
        self.join(1)
        self.batch.push("batch/1-2-3")
        first = self.batch.head()
        self.join(2)
        self.batch.push("batch/1-2-3")
        newest = self.batch.head()
        # As after "Update branch" on GitHub: the one here is behind.
        self.git("reset", "--quiet", "--hard", first, cwd=self.batch.tree)
        self.batch.open_branch("batch/1-2-3")
        self.assertEqual(self.batch.head(), newest)
        # As in a new clone: none here.
        self.git("switch", "--quiet", "--detach", "origin/dev", cwd=self.batch.tree)
        self.git("branch", "--quiet", "-D", "batch/1-2-3")
        self.batch.open_branch("batch/1-2-3")
        self.assertEqual(self.batch.head(), newest)
        # The two went apart.
        self.git("reset", "--quiet", "--hard", first, cwd=self.batch.tree)
        self.commit_here("c.txt", "x\n", "mine")
        for start in (self.batch.open_branch,
                      lambda b: mb.Batch(None, self.batch, mb.Options(rebuild=True)).start_again([], b)):
            with self.assertRaisesRegex(mb.Stop, "gone apart.*--rebuild --drop-joins"):
                start("batch/1-2-3")
        self.batch.drop_branch("batch/1-2-3")
        self.assertEqual(self.git("ls-remote", "origin", "refs/heads/batch/*"), "")
        self.batch.open_branch("batch/1-2-3")
        self.assertEqual(self.batch.head(), self.git("rev-parse", "origin/dev"))

    def test_a_folder_that_is_no_worktree_is_named(self):
        self.git("worktree", "remove", str(self.batch.tree))
        self.batch.tree.mkdir()
        with self.assertRaisesRegex(mb.Stop, "is in the way"):
            self.batch.open_branch("batch/1-2-3")
        self.assertTrue(self.batch.tree.exists())

    def test_a_worktree_folder_without_its_git_file_is_named(self):
        (self.batch.tree / ".git").unlink()
        with self.assertRaisesRegex(mb.Stop, "is in the way"):
            self.batch.open_branch("batch/1-2-3")

    def test_a_deleted_folder_does_not_keep_the_branch(self):
        self.join(1)
        self.land()
        shutil.rmtree(self.batch.tree)
        self.assertIsNone(self.batch.clean_up("batch/1-2-3"))
        self.assertFalse(self.batch.known("batch/1-2-3"))

    def test_a_folder_git_cannot_remove_is_reported(self):
        self.join(1)
        self.land()
        self.git("worktree", "lock", str(self.batch.tree))
        self.assertIn("lock", self.batch.clean_up("batch/1-2-3"))
        self.assertTrue(self.batch.is_worktree())
        self.assertTrue(self.batch.holds_file(self.batch.tree / "a.txt"))
        self.assertFalse(self.batch.holds_file(mb.__file__))

    def failing(self, *words):
        """`git <words...>` fails from here on, as when Windows refuses it."""
        real = gh_util.git

        def git(args):
            if tuple(args[:len(words)]) == words:
                raise gh_util.ToolError("Permission denied")
            return real(args)

        return mock.patch.object(gh_util, "git", git)

    def test_a_folder_another_program_holds_stays_whole_for_the_next_group(self):
        self.join(1)
        self.land()
        with self.failing("worktree", "move"):
            self.assertIn("open in another program", self.batch.clean_up("batch/1-2-3"))
        self.assertTrue(self.batch.is_worktree())
        self.assertFalse(self.batch.known("batch/1-2-3"))
        self.batch.open_branch("batch/7")
        self.assertIsNone(self.batch.clean_up("batch/7"))
        self.assertFalse(self.batch.tree.exists())

    def test_a_commit_made_in_a_folder_that_stayed_is_kept(self):
        self.join(1)
        self.land()
        with self.failing("worktree", "move"):
            self.batch.clean_up("batch/1-2-3")
        (self.batch.tree / "notes.txt").write_text("mine", encoding="utf-8")
        self.batch._in_tree("add", "notes.txt")
        self.batch._in_tree("commit", "--quiet", "-m", "mine")
        with self.assertRaisesRegex(mb.Stop, "on no branch"):
            self.batch.open_branch("batch/7")
        self.batch._in_tree("branch", "mine")
        self.batch.open_branch("batch/7")

    def test_the_folder_of_the_next_group_is_not_the_merged_ones_to_delete(self):
        self.join(1)
        self.land()
        self.batch.open_branch("batch/7")
        self.assertIsNone(self.batch.clean_up("batch/1-2-3"))
        self.assertFalse(self.batch.known("batch/1-2-3"))
        self.assertTrue(self.batch.is_worktree())

    def test_files_git_is_told_not_to_list_are_kept_too(self):
        self.join(1)
        self.land()
        self.git("config", "status.showUntrackedFiles", "no")
        (self.batch.tree / "notes.txt").write_text("mine", encoding="utf-8")
        self.assertIn("aren't committed", self.batch.clean_up("batch/1-2-3"))
        self.assertTrue((self.batch.tree / "notes.txt").exists())

    def test_a_leftover_deleted_by_hand_blocks_no_later_clean_up(self):
        self.join(1)
        self.land()
        aside = self.batch.tree.with_name("wt-old-1")
        with self.failing("worktree", "remove"):
            self.batch.clean_up("batch/1-2-3")
        self.batch.open_branch("batch/7")
        shutil.rmtree(aside)
        self.assertIsNone(self.batch.clean_up("batch/7"))
        self.assertFalse(self.batch.tree.exists() or aside.exists())

    def test_a_program_standing_in_the_folder_blocks_nothing_for_good(self):
        # On Windows the first clean-up is refused; elsewhere it goes through.
        self.join(1)
        self.land()
        inside = subprocess.Popen([sys.executable, "-c", "print('in', flush=True); input()"], cwd=self.batch.tree,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        try:
            inside.stdout.readline()
            said = self.batch.clean_up("batch/1-2-3")
            self.assertEqual(said is None, not self.batch.tree.exists(), said)
            self.assertFalse(self.batch.known("batch/1-2-3"), said)
            self.batch.open_branch("batch/7")
        finally:
            inside.communicate(b"\n")
        self.assertIsNone(self.batch.clean_up("batch/7"))
        self.assertFalse(self.batch.tree.exists())
        self.assertEqual(self.git("branch", "--list", "batch/*"), "")

    def test_a_folder_git_only_half_deletes_is_named_and_out_of_the_way(self):
        self.join(1)
        self.land()
        with self.failing("worktree", "remove"):
            self.assertRegex(self.batch.clean_up("batch/1-2-3"), "wt-old-1 is left: look at what it holds")
        self.batch.open_branch("batch/7")
        self.assertIsNone(self.batch.clean_up("batch/7"))
        self.assertTrue(self.batch.tree.with_name("wt-old-1").exists(), "never deleted without git's word")

    def test_a_folder_that_is_no_worktree_is_kept_and_named_by_the_clean_up(self):
        self.join(1)
        self.land()
        (self.batch.tree / ".git").unlink()
        self.assertIn("not a worktree", self.batch.clean_up("batch/1-2-3"))
        self.assertTrue((self.batch.tree / "a.txt").exists())

    def test_files_and_commits_made_during_the_run_are_kept(self):
        self.join(1)
        self.land()
        (self.batch.tree / "a.txt.orig").write_text("x", encoding="utf-8")
        self.assertIn("aren't committed", self.batch.clean_up("batch/1-2-3"))
        self.assertTrue((self.batch.tree / "a.txt.orig").exists())
        (self.batch.tree / "a.txt.orig").unlink()
        self.commit_here("late.txt", "x\n", "late hand work")
        self.assertIn("did not go in", self.batch.clean_up("batch/1-2-3"))
        self.assertTrue(self.batch.known("batch/1-2-3"))

    def test_uncommitted_work_in_the_worktree_is_not_touched(self):
        (self.batch.tree / "a.txt").write_text("mine\n", encoding="utf-8")
        with self.assertRaisesRegex(mb.Stop, "aren't committed"):
            self.batch.open_branch("batch/1-2-3")

    def test_dev_that_moved_is_seen(self):
        self.git("switch", "--quiet", "dev")
        self.commit("c.txt", "new\n")
        self.git("push", "--quiet", "origin", "dev")
        self.batch.fetch([1])
        self.assertFalse(self.batch.has_base())
        self.assertEqual(self.batch.merge("origin/dev", "Merge dev into the group"), [])
        self.assertTrue(self.batch.has_base())


if __name__ == "__main__":
    unittest.main()
