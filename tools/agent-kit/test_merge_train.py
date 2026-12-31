import contextlib
import io
import json
import unittest
from datetime import datetime, timedelta, timezone

import merge_queue
import merge_train as mt
import review_findings as rf

REQUIRED = ["Rust workspace tests", "Clippy", "Frontend e2e tests"]


def checks_json(**buckets):
    names = {"rust": "Rust workspace tests", "clippy": "Clippy", "e2e": "Frontend e2e tests",
             "shard": "Frontend e2e shard 1"}
    return json.dumps([{"name": names[k], "bucket": v} for k, v in buckets.items()])


GREEN = checks_json(rust="pass", clippy="pass", e2e="pass")
FINDINGS_OK = ("## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n"
               "| 1 | a | low | Fixed in abc1234: x |\n")
FINDINGS_OPEN = ("## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n"
                 "| 1 | a | low | owner's call |\n")
T0 = datetime(2026, 12, 1, tzinfo=timezone.utc)


def comments(*bodies):
    """Comments by the owner, one minute apart, in the order given."""
    return [rf.Comment(T0 + timedelta(minutes=i), body) for i, body in enumerate(bodies)]
NO_CHECKS = ("", "no checks reported on the 'feat/x' branch")


class FakeGh:
    """Scripted `gh`: each PR has a queue of check results (stdout, stderr) and how far
    behind dev it is; every mutating call is recorded."""

    def __init__(self, prs, required=REQUIRED):
        self.prs = prs
        for number, p in prs.items():
            p.setdefault("head", f"{number:040d}")
        self.required = required
        self.calls = []
        self.after_merge = None  # called with the PR number: what happens while the train runs
        self.issues = {}

    def required_checks(self):
        return self.required

    def view(self, pr):
        p = self.prs[pr]
        return {"number": pr, "title": f"PR {pr}", "state": p.get("state", "OPEN"),
                "isDraft": p.get("draft", False), "baseRefName": p.get("base", "dev"), "headRefName": f"feat/{pr}",
                "mergeable": p.get("mergeable", "MERGEABLE"), "headRefOid": p["head"],
                "autoMergeRequest": None}

    def behind_by(self, head_sha):
        """Pops the PR's next `behind` value; the last one repeats."""
        p = next(p for p in self.prs.values() if p["head"] == head_sha)
        behind = p.setdefault("behind", [0])
        return behind.pop(0) if len(behind) > 1 else behind[0]

    def checks(self, pr):
        queue = self.prs[pr]["checks"]
        out, err = queue.pop(0) if len(queue) > 1 else queue[0]
        return mt.parse_checks(out, err)

    def update_branch(self, pr):
        self.calls.append(("update-branch", pr))
        p = self.prs[pr]
        if p.get("update_error"):
            raise mt.ToolError(p["update_error"])
        p["head"] = "f" * 32 + f"{pr:08d}"

    def merge(self, pr, head_sha):
        self.calls.append(("merge", pr, head_sha))
        self.prs[pr]["state"] = "MERGED"
        if self.after_merge:
            self.after_merge(pr)

    def findings_inputs(self, pr):
        """The PR's `comments` bodies and its `commits` (None: not checked); a list of lists
        of bodies is handed out one read at a time (the last repeats), for a comment posted
        while the train waits."""
        bodies = self.prs[pr].get("comments", [FINDINGS_OK])
        if bodies and isinstance(bodies[0], list):
            bodies = bodies.pop(0) if len(bodies) > 1 else bodies[0]
        return comments(*bodies), self.prs[pr].get("commits")

    def disable_auto(self, pr):
        self.calls.append(("disable-auto", pr))

    def pr_opened(self, pr):
        self.calls.append(("pr-opened", pr))
        return self.prs[pr].get("opened", "2026-12-01T00:00:00Z")

    def issue_facts(self, number):
        """`issues`: {number: (created_at, is_pr, comment count, body)}, or an exception to raise."""
        self.calls.append(("issue-facts", number))
        facts = self.issues[number]
        if isinstance(facts, Exception):
            raise facts
        return facts

    def retarget_after_views(self, pr, views):
        """After this many view() calls of `pr`, its base becomes dev (GitHub retargeting)."""
        real, seen = self.view, [0]

        def view(number):
            if number == pr:
                seen[0] += 1
                self.prs[pr]["base"] = "dev" if seen[0] > views else self.prs[pr]["base"]
            return real(number)
        self.view = view


class FakeClock:
    def __init__(self):
        self.now = 0.0

    def __call__(self):
        return self.now

    def sleep(self, secs):
        self.now += secs


def pr(checks, **extra):
    return {"checks": checks, **extra}


def run_train(prs, order, waivers=(), **options):
    gh = FakeGh(prs)
    clock = FakeClock()
    lines = []
    result = mt.Train(gh, mt.Options(interval_secs=30, timeout_secs=600, **options),
                      clock=clock, sleep=clock.sleep, out=lines.append).run(merge_queue.MemoryQueue(order, waivers))
    return gh, result, lines


class ParseChecksTests(unittest.TestCase):
    def test_no_checks_reported_is_an_empty_list_not_an_error(self):
        self.assertEqual(mt.parse_checks(*NO_CHECKS), {})

    def test_buckets_by_name(self):
        self.assertEqual(mt.parse_checks(checks_json(rust="pass", clippy="pending"), ""),
                         {"Rust workspace tests": "pass", "Clippy": "pending"})

    def test_a_red_run_beside_a_green_rerun_stays_red(self):
        rows = json.dumps([{"name": "Clippy", "bucket": "fail"}, {"name": "Clippy", "bucket": "pass"}])
        self.assertEqual(mt.parse_checks(rows, ""), {"Clippy": "fail"})

    def test_output_that_is_not_json_raises(self):
        with self.assertRaises(mt.ToolError):
            mt.parse_checks("HTTP 502", "")


class VerdictTests(unittest.TestCase):
    def test_all_required_green_passes_and_other_checks_do_not_matter(self):
        checks = mt.parse_checks(checks_json(rust="pass", clippy="pass", e2e="pass", shard="pending"), "")
        self.assertEqual(mt.checks_verdict(REQUIRED, checks), (mt.PASS, []))

    def test_a_skipped_required_check_counts_as_green(self):
        checks = mt.parse_checks(checks_json(rust="skipping", clippy="pass", e2e="pass"), "")
        self.assertEqual(mt.checks_verdict(REQUIRED, checks)[0], mt.PASS)

    def test_red_wins_over_pending(self):
        checks = mt.parse_checks(checks_json(rust="pending", clippy="fail"), "")
        self.assertEqual(mt.checks_verdict(REQUIRED, checks), (mt.FAIL, ["Clippy"]))

    def test_cancelled_is_red(self):
        checks = mt.parse_checks(checks_json(rust="cancel", clippy="pass", e2e="pass"), "")
        self.assertEqual(mt.checks_verdict(REQUIRED, checks), (mt.FAIL, ["Rust workspace tests"]))

    def test_a_missing_required_check_is_pending(self):
        checks = mt.parse_checks(checks_json(rust="pass", clippy="pass"), "")
        self.assertEqual(mt.checks_verdict(REQUIRED, checks), (mt.PENDING, ["Frontend e2e tests"]))


class ProblemTests(unittest.TestCase):
    def base(self, **over):
        return {"state": "OPEN", "isDraft": False, "baseRefName": "dev", "mergeable": "MERGEABLE", **over}

    def test_open_ready_pr_into_dev_is_fine(self):
        self.assertIsNone(mt.pr_problem(self.base()))

    def test_refusals(self):
        self.assertIn("draft", mt.pr_problem(self.base(isDraft=True)))
        self.assertIn("main", mt.pr_problem(self.base(baseRefName="main")))
        self.assertIn("closed", mt.pr_problem(self.base(state="CLOSED")))
        self.assertIn("conflicts", mt.pr_problem(self.base(mergeable="CONFLICTING")))

    def test_unknown_mergeability_is_not_a_conflict(self):
        self.assertIsNone(mt.pr_problem(self.base(mergeable="UNKNOWN")))


class TrainTests(unittest.TestCase):
    def test_green_prs_merge_in_order(self):
        gh, result, _ = run_train({1: pr([(GREEN, "")]), 2: pr([(GREEN, "")])}, [1, 2])
        self.assertEqual(result.merged, [1, 2])
        self.assertIsNone(result.stopped_at)
        self.assertEqual([c[:2] for c in gh.calls], [("merge", 1), ("merge", 2)])

    def test_merge_pins_the_checked_head_commit(self):
        gh, _, _ = run_train({1: pr([(GREEN, "")])}, [1])
        self.assertEqual(gh.calls, [("merge", 1, f"{1:040d}")])

    def test_red_check_stops_the_train_and_later_prs_are_untouched(self):
        red = checks_json(rust="pass", clippy="fail", e2e="pass")
        gh, result, lines = run_train({1: pr([(GREEN, "")]), 2: pr([(red, "")]), 3: pr([(GREEN, "")])},
                                      [1, 2, 3])
        self.assertEqual(result.merged, [1])
        self.assertEqual((result.stopped_at, result.untouched), (2, [3]))
        self.assertIn("Clippy", result.reason)
        self.assertNotIn(3, [c[1] for c in gh.calls])
        self.assertTrue(any("#2 STOP" in line and "Clippy" in line for line in lines))

    def test_behind_pr_is_updated_and_waits_through_no_checks_reported(self):
        pending = checks_json(rust="pending", clippy="pass", e2e="pending")
        prs = {1: pr([NO_CHECKS, NO_CHECKS, (pending, ""), (GREEN, "")], behind=[4, 0])}
        gh, result, lines = run_train(prs, [1])
        self.assertEqual(result.merged, [1])
        self.assertEqual(gh.calls[0], ("update-branch", 1))
        self.assertEqual(gh.calls[1][:2], ("merge", 1))
        self.assertTrue(gh.calls[1][2].startswith("f"), "merges the updated head, not the old one")
        self.assertTrue(any("no checks reported yet" in line for line in lines))

    def test_timeout_stops_without_merging(self):
        pending = checks_json(rust="pass", clippy="pending", e2e="pass")
        gh, result, _ = run_train({1: pr([(pending, "")]), 2: pr([(GREEN, "")])}, [1, 2])
        self.assertEqual((result.stopped_at, result.untouched), (1, [2]))
        self.assertIn("timed out", result.reason)
        self.assertIn("Clippy", result.reason)
        self.assertEqual(gh.calls, [])

    def test_a_pr_with_only_a_drafts_quick_checks_stops_after_a_short_wait(self):
        quick = json.dumps([{"name": "Clippy", "bucket": "skipping"},
                            {"name": "Rust tests wait until ready for review", "bucket": "pass"}])
        gh, result, _ = run_train({1: pr([(quick, "")])}, [1])
        self.assertEqual((result.stopped_at, gh.calls), (1, []))
        self.assertIn("quick checks", result.reason)
        going = json.dumps([*json.loads(quick), {"name": "Rust tests (native)", "bucket": "pending"}])
        _, result, _ = run_train({1: pr([(going, "")] * 12 + [(GREEN, "")])}, [1])
        self.assertEqual(result.merged, [1], "the full run is going, so it is waited for")
        # The full run shows a moment after the PR was marked ready.
        _, result, _ = run_train({1: pr([(quick, ""), (quick, ""), (GREEN, "")])}, [1])
        self.assertEqual(result.merged, [1])

    def test_draft_and_conflict_stop_before_anything_runs(self):
        for extra, word in (({"draft": True}, "draft"), ({"mergeable": "CONFLICTING"}, "conflicts"),
                            ({"base": "main"}, "main")):
            gh, result, _ = run_train({1: pr([(GREEN, "")], **extra)}, [1])
            self.assertEqual(result.stopped_at, 1)
            self.assertIn(word, result.reason)
            self.assertEqual(gh.calls, [])

    def test_base_moving_during_the_checks_updates_again(self):
        prs = {1: pr([(GREEN, "")], behind=[0, 2, 2, 0])}
        gh, result, _ = run_train(prs, [1])
        self.assertEqual(result.merged, [1])
        self.assertEqual([c[0] for c in gh.calls], ["update-branch", "merge"])

    def test_a_stacked_pr_is_merged_once_github_retargets_it_to_dev(self):
        gh = FakeGh({1: pr([(GREEN, "")]), 2: pr([(GREEN, "")], base="feat/1")})
        gh.retarget_after_views(2, 3)
        clock = FakeClock()
        lines = []
        result = mt.Train(gh, mt.Options(interval_secs=30, timeout_secs=600), clock=clock,
                          sleep=clock.sleep, out=lines.append).run([1, 2])
        self.assertEqual(result.merged, [1, 2])
        self.assertTrue(any("waiting for GitHub to retarget" in line for line in lines))

    def test_a_pr_never_retargeted_stops_after_the_wait(self):
        gh, result, _ = run_train({1: pr([(GREEN, "")], base="feat/one")}, [1])
        self.assertEqual(result.stopped_at, 1)
        self.assertIn("targets feat/one, not dev", result.reason)
        self.assertEqual(gh.calls, [])

    def test_a_pr_into_main_stops_at_once_without_waiting(self):
        clock = FakeClock()
        gh = FakeGh({1: pr([(GREEN, "")], base="main")})
        mt.Train(gh, mt.Options(), clock=clock, sleep=clock.sleep, out=lambda _l: None).run([1])
        self.assertEqual(clock.now, 0)

    def test_update_branch_conflict_says_to_resolve_and_rerun(self):
        err = "gh pr update-branch 1 failed (1): merge conflict between base and head"
        gh, result, _ = run_train({1: pr([(GREEN, "")], behind=[2], update_error=err)}, [1])
        self.assertEqual(result.stopped_at, 1)
        self.assertEqual(result.reason, f"has conflicts with dev: resolve and rerun ({err})")

    def test_a_failure_that_merely_mentions_conflict_is_not_taken_for_one(self):
        err = "gh pr update-branch 1 failed (1): could not resolve conflict-free ref"
        _gh, result, _ = run_train({1: pr([(GREEN, "")], behind=[2], update_error=err)}, [1])
        self.assertEqual(result.reason, err)

    def test_gh_conflict_phrase_is_recognised(self):
        err = "Cannot update PR branch due to conflicts"
        _gh, result, _ = run_train({1: pr([(GREEN, "")], behind=[2], update_error=err)}, [1])
        self.assertTrue(result.reason.startswith("has conflicts with dev"))
        self.assertIn(err, result.reason)

    def test_a_pr_on_a_branch_nobody_merged_stops_without_waiting(self):
        clock = FakeClock()
        gh = FakeGh({1: pr([(GREEN, "")]), 2: pr([(GREEN, "")], base="feat/other")})
        result = mt.Train(gh, mt.Options(), clock=clock, sleep=clock.sleep, out=lambda _l: None).run([1, 2])
        self.assertEqual(result.stopped_at, 2)
        self.assertEqual(clock.now, 0)

    def test_a_child_of_a_parent_merged_in_an_earlier_run_still_waits_for_the_retarget(self):
        gh = FakeGh({1: pr([(GREEN, "")], state="MERGED"), 2: pr([(GREEN, "")], base="feat/1")})
        gh.retarget_after_views(2, 3)
        clock = FakeClock()
        result = mt.Train(gh, mt.Options(interval_secs=30, timeout_secs=600), clock=clock,
                          sleep=clock.sleep, out=lambda _l: None).run([1, 2])
        self.assertEqual((result.skipped, result.merged), ([1], [2]))

    def test_dry_run_still_refuses_a_stacked_draft_or_conflict(self):
        for extra, word in (({"draft": True}, "draft"), ({"mergeable": "CONFLICTING"}, "conflicts")):
            gh = FakeGh({1: pr([(GREEN, "")]), 2: pr([(GREEN, "")], base="feat/1", **extra)})
            result = mt.Train(gh, mt.Options(dry_run=True), out=lambda _l: None).run([1, 2])
            self.assertEqual(result.stopped_at, 2)
            self.assertIn(word, result.reason)

    def test_dry_run_does_not_wait_for_a_retarget(self):
        gh = FakeGh({1: pr([(GREEN, "")]), 2: pr([(GREEN, "")], base="feat/1")})
        clock = FakeClock()
        lines = []
        result = mt.Train(gh, mt.Options(dry_run=True), clock=clock, sleep=clock.sleep,
                          out=lines.append).run([1, 2])
        self.assertIsNone(result.stopped_at)
        self.assertEqual(clock.now, 0)
        self.assertTrue(any("would wait for GitHub to retarget, then merge" in line for line in lines))

    def test_other_update_branch_failures_keep_gh_text(self):
        gh, result, _ = run_train({1: pr([(GREEN, "")], behind=[2], update_error="HTTP 502")}, [1])
        self.assertIn("HTTP 502", result.reason)

    def test_dry_run_changes_nothing(self):
        prs = {1: pr([(GREEN, "")], behind=[3]), 2: pr([(GREEN, "")])}
        gh, result, lines = run_train(prs, [1, 2], dry_run=True)
        self.assertEqual(gh.calls, [])
        self.assertTrue(any("would update-branch" in line for line in lines))
        self.assertTrue(any("would merge now" in line for line in lines))

    def test_a_pr_without_findings_stops_the_train_before_anything_runs(self):
        prs = {1: pr([(GREEN, "")], comments=["lgtm"]), 2: pr([(GREEN, "")])}
        gh, result, _lines = run_train(prs, [1, 2])
        self.assertEqual(result.stopped_at, 1)
        self.assertIn("Review findings", result.reason)
        self.assertIn("--skip-findings-check 1", result.reason)
        self.assertEqual(gh.calls, [])
        self.assertEqual(result.untouched, [2])

    def test_a_waiting_row_stops_the_train(self):
        waiting = FINDINGS_OK + "| 2 | step | low | Waiting: #1909 in-front list, step 3 |\n"
        prs = {1: pr([(GREEN, "")], comments=[waiting])}
        gh, result, _lines = run_train(prs, [1])
        self.assertEqual(result.stopped_at, 1)
        self.assertIn("Outcome is not", result.reason)
        self.assertEqual(gh.calls, [])

    def test_dry_run_reports_missing_findings_and_carries_on(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")])}
        gh, result, _lines = run_train(prs, [1, 2], dry_run=True)
        self.assertIsNone(result.stopped_at)
        self.assertEqual([n for n, _p in result.findings_missing], [1])
        self.assertIn("has no comment whose first line is `## Review findings`", result.findings_missing[0][1])
        self.assertEqual(result.merged, [1, 2])
        self.assertEqual(gh.calls, [])

    def test_dry_run_names_every_pr_without_findings(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")]), 3: pr([(GREEN, "")], comments=[FINDINGS_OPEN])}
        _gh, result, _lines = run_train(prs, [1, 2, 3], dry_run=True)
        self.assertEqual([n for n, _p in result.findings_missing], [1, 3])

    def test_dry_run_checks_a_stacked_child_too(self):
        prs = {1: pr([(GREEN, "")]), 2: pr([(GREEN, "")], base="feat/1", comments=[])}
        _gh, result, lines = run_train(prs, [1, 2], dry_run=True)
        self.assertEqual([n for n, _p in result.findings_missing], [2])
        self.assertTrue(any("would wait for GitHub to retarget" in line for line in lines))

    def test_a_missing_comment_on_a_later_pr_stops_before_the_first_merge(self):
        prs = {1: pr([(GREEN, "")]), 2: pr([(GREEN, "")]), 3: pr([(GREEN, "")], comments=[]),
               4: pr([(GREEN, "")], comments=["lgtm"])}
        gh, result, _lines = run_train(prs, [1, 2, 3, 4])
        self.assertEqual(gh.calls, [])
        self.assertEqual(result.stopped_at, 3)
        self.assertIn("also #4", result.reason)
        self.assertEqual(result.untouched, [1, 2, 4])

    def test_a_real_run_stops_before_anything_at_a_stacked_child_without_findings(self):
        gh = FakeGh({1: pr([(GREEN, "")]), 2: pr([(GREEN, "")], base="feat/1", comments=[])})
        gh.retarget_after_views(2, 3)
        clock = FakeClock()
        result = mt.Train(gh, mt.Options(interval_secs=30, timeout_secs=600), clock=clock, sleep=clock.sleep,
                          out=lambda _l: None).run([1, 2])
        self.assertEqual((result.stopped_at, result.merged, gh.calls), (2, [], []))

    NEW = ("2026-12-22T12:00:00Z", False, 0, "Found by the review of #1")

    def small_filed(self, outcome="Filed #3000", severity="low"):
        return ("## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n"
                f"| 1 | a stale doc (unrelated) | {severity} | {outcome} |\n")

    def gh_with(self, body, issues, prs=(1,), opened="2026-12-22T06:00:00Z"):
        gh = FakeGh({n: {"checks": [(GREEN, "")], "comments": [body], "opened": opened} for n in prs})
        gh.issues = issues
        return gh

    def findings_of(self, body, issues, opened="2026-12-22T06:00:00Z"):
        gh = self.gh_with(body, issues, opened=opened)
        return mt.Train(gh, mt.Options(dry_run=True), out=lambda _l: None).findings_problem(1)

    def test_a_low_row_filed_as_a_new_issue_naming_the_pr_is_refused(self):
        problem = self.findings_of(self.small_filed(), {3000: self.NEW})
        self.assertIn("Filed #3000", problem)
        self.assertIn("noticed list #2273", problem)

    def test_the_refusal_points_at_step_3_for_a_find_that_meets_the_bar(self):
        self.assertIn("step 3, rate it medium", self.findings_of(self.small_filed(), {3000: self.NEW}))

    def test_a_low_row_on_an_issue_opened_before_the_pr_passes(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-11-01T00:00:00Z", False, 0, "")}))

    def test_an_issue_opened_in_the_same_second_as_the_pr_passes(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T06:00:00Z", False, 0, "")}))

    def test_a_fractional_second_after_the_pr_is_still_after_it(self):
        self.assertIsNotNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T06:00:00.5Z", False, 0, "")}))

    def test_a_low_row_on_an_open_pr_passes(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T12:00:00Z", True, 0, "")}))

    def test_a_newer_issue_with_a_comment_that_does_not_name_the_pr_passes(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T12:00:00Z", False, 2, "From an audit")}))

    def test_a_newer_issue_with_comments_that_names_the_pr_is_refused(self):
        self.assertIsNotNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T12:00:00Z", False, 2, "From #1")}))

    def test_a_medium_row_is_not_checked(self):
        self.assertIsNone(self.findings_of(self.small_filed(severity="medium"), {}))

    def test_the_noticed_list_is_not_checked(self):
        self.assertIsNone(self.findings_of(self.small_filed("Filed #2273 (2 lines)"), {}))

    def test_an_issue_opened_after_the_pr_but_before_the_noticed_list_passes(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-12-21T11:39:00Z", False, 0, "From #1")},
                                           opened="2026-12-20T00:00:00Z"))

    def test_an_issue_opened_after_the_noticed_list_but_before_the_rule_merged_passes(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-12-21T16:00:00Z", False, 0, "From #1")},
                                           opened="2026-12-20T00:00:00Z"))

    def test_an_issue_opened_in_the_same_second_as_the_rule_merged_passes(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T04:16:58Z", False, 0, "From #1")},
                                           opened="2026-12-20T00:00:00Z"))

    def test_a_fractional_second_after_the_rule_merged_is_refused(self):
        self.assertIsNotNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T04:16:58.5Z", False, 0, "From #1")},
                                              opened="2026-12-20T00:00:00Z"))

    def test_an_issue_opened_after_the_pr_and_the_rule_merged_is_refused(self):
        self.assertIsNotNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T04:17:00Z", False, 0, "From #1")},
                                              opened="2026-12-20T00:00:00Z"))

    def test_a_body_naming_a_longer_number_does_not_name_the_pr(self):
        self.assertIsNone(self.findings_of(self.small_filed(), {3000: ("2026-12-22T12:00:00Z", False, 1, "From #10")}))

    def test_output_github_returns_that_cannot_be_read_is_a_findings_problem(self):
        self.assertIn("can't read", self.findings_of(self.small_filed(), {3000: ValueError("bad JSON")}))

    def test_a_failure_reading_the_pr_itself_is_raised_not_blamed_on_the_row(self):
        gh = self.gh_with(self.small_filed(), {3000: self.NEW})
        gh.pr_opened = lambda _pr: (_ for _ in ()).throw(mt.ToolError("gh: could not resolve repo"))
        with self.assertRaises(mt.ToolError):
            mt.Train(gh, mt.Options(dry_run=True), out=lambda _l: None).findings_problem(1)

    def test_the_prs_open_time_is_read_once(self):
        gh = self.gh_with(self.small_filed(), {3000: ("2026-11-01T00:00:00Z", False, 0, "")})
        train = mt.Train(gh, mt.Options(dry_run=True), out=lambda _l: None)
        train.findings_problem(1)
        train.findings_problem(1)
        self.assertEqual([c for c in gh.calls if c[0] == "pr-opened"], [("pr-opened", 1)])

    def test_a_number_github_cannot_read_is_a_findings_problem(self):
        problem = self.findings_of(self.small_filed(), {3000: mt.ToolError("gh: Not Found (HTTP 404)")})
        self.assertIn("can't read", problem)
        self.assertIn("#3000", problem)
        self.assertIn("--skip-findings-check 1", problem)

    def test_dry_run_reports_every_pr_when_one_filed_number_is_unreadable(self):
        gh = self.gh_with(self.small_filed(), {3000: mt.ToolError("404")}, prs=(1, 2))
        result = mt.Train(gh, mt.Options(dry_run=True), out=lambda _l: None).run([1, 2])
        self.assertEqual([n for n, _p in result.findings_missing], [1, 2])

    def test_creation_facts_are_read_once_per_number(self):
        gh = self.gh_with(self.small_filed("Filed #3000 and #3001"),
                          {3000: ("2026-11-01T00:00:00Z", False, 0, ""), 3001: ("2026-11-01T00:00:00Z", False, 0, "")})
        train = mt.Train(gh, mt.Options(dry_run=True), out=lambda _l: None)
        train.findings_problem(1)
        train.findings_problem(1)
        self.assertEqual([c for c in gh.calls if c[0] != "pr-opened"], [("issue-facts", 3000), ("issue-facts", 3001)])

    def test_a_merged_pr_without_findings_is_not_reported(self):
        _gh, result, _lines = run_train({1: pr([(GREEN, "")], state="MERGED", comments=[])}, [1], dry_run=True)
        self.assertEqual(result.findings_missing, [])

    def test_waiver_skips_only_the_named_pr(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")], comments=[])}
        gh, result, lines = run_train(prs, [1, 2], waivers=(1,))
        self.assertEqual(result.merged, [])
        self.assertEqual(result.stopped_at, 2)
        prs[2]["comments"] = [FINDINGS_OK]
        gh, result, lines = run_train(prs, [1, 2], waivers=(1,))
        self.assertEqual(result.merged, [1, 2])
        self.assertTrue(any("#1 review-findings check WAIVED" in line for line in lines))

    def test_the_stop_message_says_only_the_owner_waives(self):
        _gh, result, _lines = run_train({1: pr([(GREEN, "")], comments=[])}, [1])
        self.assertIn("Only the owner can waive it: --skip-findings-check 1", result.reason)

    def test_a_newer_unfinished_comment_posted_during_the_wait_stops_before_the_merge(self):
        prs = {1: pr([(GREEN, "")], comments=[[FINDINGS_OK], [FINDINGS_OK], [FINDINGS_OK, FINDINGS_OPEN]])}
        gh, result, _lines = run_train(prs, [1])
        self.assertEqual(result.stopped_at, 1)
        self.assertIn("Outcome", result.reason)
        self.assertEqual(gh.calls, [])

    def test_a_fixed_commit_that_is_not_in_the_pr_stops(self):
        prs = {1: pr([(GREEN, "")], commits=["def5678" + "0" * 33])}
        gh, result, _lines = run_train(prs, [1])
        self.assertIn("commit abc1234, which is not one of this PR's commits", result.reason)
        self.assertEqual(gh.calls, [])

    def test_a_fixed_commit_in_the_pr_passes(self):
        _gh, result, _lines = run_train({1: pr([(GREEN, "")], commits=["abc1234" + "0" * 33])}, [1])
        self.assertEqual(result.merged, [1])

    def test_gh_findings_inputs_reads_comments_and_commit_hashes(self):
        class CannedGh(mt.Gh):
            def _ok(self, args):
                self.args = args
                return json.dumps({"comments": [{"body": "x", "createdAt": "2026-12-01T10:00:00Z",
                                                 "authorAssociation": "OWNER", "isMinimized": False}],
                                   "commits": [{"oid": "a" * 40}, {"oid": "b" * 40}]})
        gh = CannedGh()
        found, commits = gh.findings_inputs(7)
        self.assertEqual(([c.body for c in found], commits), (["x"], {"a" * 40, "b" * 40}))
        self.assertEqual(gh.args, ["pr", "view", "7", "--json", "comments,commits"])

    def test_gh_issue_facts_reads_time_pr_flag_comments_and_body(self):
        class CannedGh(mt.Gh):
            def _ok(self, args):
                self.args = args
                return json.dumps({"created_at": "2026-12-21T15:58:56Z", "pr": False, "comments": 3, "body": None})
        gh = CannedGh()
        self.assertEqual(gh.issue_facts(2273), ("2026-12-21T15:58:56Z", False, 3, ""))
        self.assertEqual(gh.args[:2], ["api", "repos/{owner}/{repo}/issues/2273"])

    def test_gh_pr_opened_reads_rest_created_at(self):
        class CannedGh(mt.Gh):
            def _ok(self, args):
                self.args = args
                return "2026-12-21T15:58:56Z\n"
        gh = CannedGh()
        self.assertEqual(gh.pr_opened(7), "2026-12-21T15:58:56Z")
        self.assertEqual(gh.args, ["api", "repos/{owner}/{repo}/pulls/7", "--jq", ".created_at"])

    def test_a_waiver_for_a_pr_not_in_the_queue_is_dropped(self):
        self.assertEqual(merge_queue.MemoryQueue([1], (1, 1613)).skips(), {1})

    def test_the_summary_names_waivers_that_were_not_saved(self):
        result = mt.Result(merged=[1], unused_waivers=[1613])
        self.assertIn("--skip-findings-check named PRs that are not queued (ignored, not saved): #1613",
                      mt.summary([1], result))

    def test_summary_names_the_stop(self):
        result = mt.Result(merged=[1], stopped_at=2, reason="red required check: Clippy", untouched=[3])
        self.assertEqual(mt.summary([1, 2, 3], result),
                         ["Merged (1/3): #1", "Stopped at #2: red required check: Clippy", "Not touched: #3",
                          "The queue is kept: run merge_train.py with no PR numbers to continue; `status` shows it."])


class CommandLineTests(unittest.TestCase):
    """`main` with a fake gh and a memory-only queue (--dry-run writes nothing)."""

    def run_main(self, argv, prs):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = mt.main(argv, store=merge_queue.QueueStore("unused-dir"), gh=FakeGh(prs))
        return code, out.getvalue()

    def test_the_waiver_flag_reaches_the_train_after_the_numbers(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")], comments=[])}
        code, out = self.run_main(["1", "2", "--dry-run", "--skip-findings-check", "1"], prs)
        self.assertEqual(code, 1)
        self.assertIn("Would stop at #2 (review findings)", out)
        self.assertNotIn("Would stop at #1", out)

    def test_the_waiver_flag_takes_one_number_and_the_rest_are_prs(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")], comments=[])}
        _code, out = self.run_main(["--dry-run", "--skip-findings-check", "1", "2"], prs)
        self.assertIn("Would stop at #2", out, "2 is a PR to ride, not a second waiver")
        self.assertIn("Would merge (0/1): none", out)
        self.assertIn("not queued (ignored, not saved): #1", out)

    def test_a_comma_list_waives_both(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")], comments=[])}
        code, out = self.run_main(["1", "2", "--dry-run", "--skip-findings-check", "1,2"], prs)
        self.assertEqual(code, 0)
        self.assertNotIn("Would stop", out)

    def test_numbers_on_both_sides_of_the_waiver_flag_are_all_prs(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")], comments=[])}
        code, out = self.run_main(["1", "--dry-run", "--skip-findings-check", "1", "2"], prs)
        self.assertEqual(code, 1)
        self.assertIn("Would stop at #2", out)
        self.assertIn("Would merge (1/2): #1", out)


if __name__ == "__main__":
    unittest.main()
