import json
import unittest

import merge_train as mt

REQUIRED = ["Rust workspace tests", "Clippy", "Frontend e2e tests"]


def checks_json(**buckets):
    names = {"rust": "Rust workspace tests", "clippy": "Clippy", "e2e": "Frontend e2e tests",
             "shard": "Frontend e2e shard 1"}
    return json.dumps([{"name": names[k], "bucket": v} for k, v in buckets.items()])


GREEN = checks_json(rust="pass", clippy="pass", e2e="pass")
FINDINGS_OK = "## Review findings\n\n| Finding | Outcome |\n|---|---|\n| a | fixed in abc123 |\n"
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

    def comment_bodies(self, pr):
        return self.prs[pr].get("comments", [FINDINGS_OK])

    def disable_auto(self, pr):
        self.calls.append(("disable-auto", pr))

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


def run_train(prs, order, **options):
    gh = FakeGh(prs)
    clock = FakeClock()
    lines = []
    result = mt.Train(gh, mt.Options(interval_secs=30, timeout_secs=600, **options),
                      clock=clock, sleep=clock.sleep, out=lines.append).run(order)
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


class FindingsTests(unittest.TestCase):
    def test_table_with_outcomes_passes(self):
        self.assertIsNone(mt.findings_problem(["hi", FINDINGS_OK]))

    def test_none_passes_without_a_table(self):
        self.assertIsNone(mt.findings_problem(["  ## Review findings\n\nnone"]))
        self.assertIsNone(mt.findings_problem(["## Review findings: None."]))

    def test_no_comment_fails(self):
        self.assertIn("no `## Review findings` comment", mt.findings_problem(["looks good", ""]))
        self.assertIn("no `## Review findings` comment", mt.findings_problem([]))

    def test_heading_only_or_prose_without_none_fails(self):
        self.assertIn("does not say", mt.findings_problem(["## Review findings\n\nsee above"]))

    def test_a_row_without_an_outcome_fails(self):
        body = "## Review findings\n| Finding | Outcome |\n|---|---|\n| a | fixed |\n| b |  |\n"
        self.assertIn("no outcome", mt.findings_problem([body]))

    def test_a_table_with_no_rows_fails(self):
        self.assertIn("no finding rows", mt.findings_problem(["## Review findings\n| F | O |\n|---|---|\n"]))

    def test_the_newest_findings_comment_counts(self):
        bad = "## Review findings\nsee above"
        self.assertIsNone(mt.findings_problem([bad, FINDINGS_OK]))
        self.assertIsNotNone(mt.findings_problem([FINDINGS_OK, bad]))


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

    def test_dry_run_reports_missing_findings(self):
        _gh, result, _lines = run_train({1: pr([(GREEN, "")], comments=[])}, [1], dry_run=True)
        self.assertEqual(result.stopped_at, 1)

    def test_skip_findings_check_skips_only_the_named_pr(self):
        prs = {1: pr([(GREEN, "")], comments=[]), 2: pr([(GREEN, "")], comments=[])}
        gh, result, lines = run_train(prs, [1, 2], skip_findings=(1,))
        self.assertEqual(result.merged, [1])
        self.assertEqual(result.stopped_at, 2)
        self.assertTrue(any("SKIPPED" in line for line in lines))

    def test_summary_names_the_stop(self):
        result = mt.Result(merged=[1], stopped_at=2, reason="red required check: Clippy", untouched=[3])
        self.assertEqual(mt.summary([1, 2, 3], result),
                         ["Merged (1/3): #1", "Stopped at #2: red required check: Clippy", "Not touched: #3",
                          "The queue is kept: run merge_train.py with no PR numbers to continue; `status` shows it."])


if __name__ == "__main__":
    unittest.main()
