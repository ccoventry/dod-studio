import re
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path

import review_findings as rf

HEAD = "## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n"
OK = HEAD + "| 1 | a | low | Fixed in abc1234: sorts by time |\n"
UNFINISHED = HEAD + "| 1 | a | low | TODO |\n"
T0 = datetime(2026, 12, 1, tzinfo=timezone.utc)


def at(minute, body, association="OWNER", minimized=False):
    return rf.Comment(T0 + timedelta(minutes=minute), body, association, minimized)


def problem(*bodies, commits=None):
    return rf.findings_problem([at(i, b) for i, b in enumerate(bodies)], commits)


def row(cells_text, commits=None):
    return problem(HEAD + cells_text + "\n", commits=commits)


class OutcomeTests(unittest.TestCase):
    def test_fixed_with_a_commit_and_what_passes(self):
        self.assertIsNone(row("| 1 | a | high | Fixed in 1a2b3c4d: x, test test_x |"))

    def test_fixed_with_a_commit_in_backticks_passes(self):
        self.assertIsNone(row("| 1 | a | high | fixed in `1a2b3c4`: x |"))

    def test_fixed_in_several_commits_passes(self):
        self.assertIsNone(row("| 1 | a | high | Fixed in 1a2b3c4 and 5d6e7f8: x |"))

    def test_filed_with_an_issue_passes(self):
        self.assertIsNone(row("| 1 | a | low | Filed #1700 |"))

    def test_no_effect_with_a_reason_passes(self):
        self.assertIsNone(row("| 1 | a | nit | No effect: comment wording only |"))

    def test_severity_words_and_placeholders_are_not_outcomes(self):
        for cell in ("TODO", "low", "owner's call", "-", "&nbsp;", "fixed", "Fixed in this PR",
                     "Filed", "Filed #", "No effect", "fixed in abc12: x"):
            with self.subTest(cell=cell):
                self.assertIn("Outcome is not", row(f"| 1 | a | low | {cell} |"))

    def test_fixed_needs_what_after_the_hash(self):
        for cell in ("Fixed in 1a2b3c4", "Fixed in 1a2b3c4 partly; rest is the owner's call",
                     "Fixed in defaced build later"):
            with self.subTest(cell=cell):
                self.assertIn("Outcome is not", row(f"| 1 | a | low | {cell} |"))

    def test_a_step_filed_on_1909_or_waiting_is_not_an_outcome(self):
        self.assertIn("not an outcome", row("| 1 | a | low | Filed #1909 |"))
        self.assertIn("not an outcome", row("| 1 | a | low | filed #1909: step 3 |"))
        self.assertIsNone(row("| 1 | a | low | Filed #19090 |"))
        for cell in ("No effect: waits on the in-front list", "No effect: waiting for the owner",
                     "No effect: still open here", "No effect: not yet run on POST", "No effect: not run yet, owner step",
                     "No effect: pending the owner's test", "No effect: awaiting the owner",
                     "No effect: deferred to the owner", "No effect: owner will run it",
                     "No effect: on #1909's in-front list"):
            with self.subTest(cell=cell):
                self.assertIn("cannot start by saying", row(f"| 1 | a | low | {cell} |"))
        for cell in ("Waiting: #1909 in-front list, step 3", "Waiting: #1936 \"Should the key repeat\""):
            with self.subTest(cell=cell):
                self.assertIn("Outcome is not", row(f"| 1 | a | low | {cell} |"))

    def test_a_finished_row_may_use_the_word_waits(self):
        for cell in ("ran on POST, the loading bar no longer waits at 0%", "the worker waits on the same lock before and after",
                     "ran on PRE, the game was not waiting for input", "ran it, the menu is still open after ESC as it should be",
                     "the function is to be run only by tests", "ran on PRE after waiting for the game lock, seek landed"):
            with self.subTest(cell=cell):
                self.assertIsNone(row(f"| 1 | a | low | No effect: {cell} |"))

    def test_a_step_that_ran_may_mention_the_in_front_list(self):
        self.assertIsNone(row("| 1 | a | low | No effect: ran on PRE from #1909's in-front list, kill feed showed |"))

    def test_placeholder_reasons_and_issue_zero_are_refused(self):
        for cell in ("No effect: nit", "No effect: low", "No effect: TBD", "No effect: owner's call",
                     "No effect: -", "No effect: wording only"):
            with self.subTest(cell=cell):
                self.assertIn("needs a reason", row(f"| 1 | a | low | {cell} |"))
        self.assertIn("Outcome is not", row("| 1 | a | low | Filed #0 |"))

    def test_a_number_written_with_a_thousands_comma_is_refused(self):
        # `Filed #2,273` is not `Filed #2` (#2273's line from #2268's second review).
        for cell in ("Filed #2,273", "Filed #2,273 (1 line)", "filed #1,936"):
            with self.subTest(cell=cell):
                self.assertIn("Outcome is not", row(f"| 1 | a | low | {cell} |"))

    def test_a_comma_after_the_number_still_passes(self):
        for cell in ("Filed #2273, (1 line)", "Filed #2273, #3000", "Filed #3000, a comment there"):
            with self.subTest(cell=cell):
                self.assertIsNone(row(f"| 1 | a | low | {cell} |"))

    def test_a_hash_not_among_the_prs_commits_is_refused(self):
        self.assertIn("not one of this PR's commits",
                      row("| 1 | a | low | Fixed in 0000000: x |", commits={"1a2b3c4" + "0" * 33}))

    def test_every_hash_of_several_is_checked(self):
        commits = {"1a2b3c4" + "0" * 33}
        self.assertIn("commit 5d6e7f8", row("| 1 | a | low | Fixed in 1a2b3c4, 5d6e7f8: x |", commits=commits))

    def test_a_hash_among_the_prs_commits_passes_in_any_case(self):
        self.assertIsNone(row("| 1 | a | low | Fixed in 1A2B3C4: x |", commits={"1a2b3c4" + "0" * 33}))


class FixedInTestClauseTests(unittest.TestCase):
    """#2036: a `Fixed in` row in a comment posted at or after the cut-over names its test or says
    why it has none; #2422: from the second cut-over, that clause ends the cell."""

    def fixed(self, cell, when=None, commits=None):
        when = rf.TEST_CLAUSE_ENDS_CELL_SINCE if when is None else when
        return rf.findings_problem([rf.Comment(when, HEAD + f"| 1 | a | high | {cell} |\n")], commits)

    def test_a_row_that_names_its_test_passes(self):
        for cell in ("Fixed in 1a2b3c4: sorts by time, test test_newest",
                     "Fixed in 1a2b3c4, 5d6e7f8: sorts by time, tests test_a, test_b",
                     "Fixed in 1a2b3c4: test \"stays forgotten through a save\"",
                     "Fixed in 1a2b3c4: the toast has Undo, e2e test \"the toast's Undo lists them\"",
                     "Fixed in `1a2b3c4`: sorts by time, Test test_newest",
                     "Fixed in 1a2b3c4: sorts by time, test \u2018test_newest\u2019",
                     "Fixed in 1a2b3c4: test added, test test_newest",
                     "Fixed in 1a2b3c4: sorts by time, test steps_keep_their_order",
                     "Fixed in 1a2b3c4: sorts by time, test pass-through-check",
                     "Fixed in 1a2b3c4: sorts by time, test added-row-keeps-order",
                     "Fixed in 1a2b3c4: sorts, tests test_a and test_b",
                     "Fixed in 1a2b3c4: sorts, test test_newest.",
                     "Fixed in 1a2b3c4: sorts, test test_newest (studio)",
                     "Fixed in 1a2b3c4: sorts, test session_tests::keeps_order",
                     "Fixed in 1a2b3c4: sorts, e2e tests \"keeps a\", \"keeps b\"",
                     "Fixed in 1a2b3c4: sorts, test foo, then, test test_newest",
                     # A name's file or job, before a quoted name or after `in` (#2422's review).
                     "Fixed in 1a2b3c4: sorts, test `silent_catches` in Source checks",
                     "Fixed in 1a2b3c4: sorts, test in rescan_carry.test.js",
                     "Fixed in 1a2b3c4: sorts, test `x` in `y.test.js`",
                     "Fixed in 1a2b3c4: sorts, test y.test.js \"keeps order\"",
                     "Fixed in 1a2b3c4: sorts, tests source-checks `crash_sites` and `test_crash_report.py`",
                     "Fixed in 1a2b3c4: sorts, test `x` in Rust tests (native)",
                     # A note with brackets inside it.
                     "Fixed in 1a2b3c4: sorts, test a_b (passes; fails with the old .sum() put back)",
                     "Fixed in 1a2b3c4: sorts, test x (events Starting(1), Cancelled)",
                     # A note before the clause: docs/pr_rules.md's example (#2422's re-check, finding 4).
                     "Fixed in 1a2b3c4: sorts by time (re-run on the PC), e2e test \"keeps order\"",
                     # A place of up to three unquoted words, or one file-like token (finding 5).
                     "Fixed in 1a2b3c4: sorts, test x in studio/tests/unit/y.test.js",
                     "Fixed in 1a2b3c4: sorts, test x in Rust tests native"):
            with self.subTest(cell=cell):
                self.assertIsNone(self.fixed(cell))

    def test_a_row_with_no_test_and_a_reason_passes(self):
        for cell in ("Fixed in 1a2b3c4: one line in the guide, no test: docs wording",
                     "Fixed in 1a2b3c4: no test: comment only",
                     "Fixed in 1a2b3c4: the label reads Save, No test: wording of a label."):
            with self.subTest(cell=cell):
                self.assertIsNone(self.fixed(cell))

    def test_a_row_with_neither_is_refused(self):
        for cell in ("Fixed in 1a2b3c4: sorts by time",
                     "Fixed in 1a2b3c4: covered by the existing clip tests",
                     "Fixed in 1a2b3c4: the test step now passes",
                     "Fixed in 1a2b3c4: sorts by time, tested",
                     "Fixed in 1a2b3c4: sorts by time, test",
                     "Fixed in 1a2b3c4: sorts, test added",
                     "Fixed in 1a2b3c4: sorts, tests pass",
                     "Fixed in 1a2b3c4: sorts, test updated",
                     "Fixed in 1a2b3c4: sorts, tests still green",
                     "Fixed in 1a2b3c4: test step 5 now passes",
                     "Fixed in 1a2b3c4: sorts, test covers it",
                     "Fixed in 1a2b3c4: sorts, tests ok",
                     "Fixed in 1a2b3c4: sorts, test fixed",
                     "Fixed in 1a2b3c4: sorts, test written",
                     "Fixed in 1a2b3c4: sorts, tests included"):
            with self.subTest(cell=cell):
                self.assertIn("names no test", self.fixed(cell))

    def test_a_test_clause_that_does_not_end_the_cell_is_refused(self):
        # The row ends by naming the test (docs/pr_rules.md); a clause after it is not a name
        # (#2273's line from #2396's review).
        for cell in ("Fixed in 1a2b3c4: test foo, sorted by time",
                     "Fixed in 1a2b3c4: sorts, test test_newest, and the label reads Save",
                     "Fixed in 1a2b3c4: sorts, tests test_a, test_b, sorted by time",
                     "Fixed in 1a2b3c4: sorts, e2e test \"keeps order\" then it reloads",
                     "Fixed in 1a2b3c4: sorts, test a_b; run on the PC: passed",
                     "Fixed in 1a2b3c4: sorts, test `x` in `y.test.js`, sorted by time",
                     # A name with spaces is quoted; unquoted, its words after the first are no name.
                     "Fixed in 1a2b3c4: sorts, test the footer shows the look for FFmpeg while it runs",
                     # `in` takes at most three unquoted words: prose is not a place (#2422's re-check, finding 5).
                     "Fixed in 1a2b3c4: sorts, test x in the second pass it also sorts too",
                     "Fixed in 1a2b3c4: sorts, test x in four words of place"):
            with self.subTest(cell=cell):
                self.assertIn("must end the cell", self.fixed(cell))

    def test_the_refusal_says_to_quote_a_name_with_spaces(self):
        problem = self.fixed("Fixed in 1a2b3c4: sorts, test keeps the order")
        self.assertIn("quote a name with spaces", problem)
        self.assertIn("in <file>", problem)
        self.assertIn("put a note before it", problem)

    def test_a_clause_need_not_end_the_cell_before_the_second_cut_over(self):
        # A comment posted between the two cut-overs was written to the docs then on dev, under which
        # a named test anywhere after a comma passed (#2422's re-check, finding 3).
        between = rf.TEST_CLAUSE_ENDS_CELL_SINCE - timedelta(seconds=1)
        self.assertGreaterEqual(between, rf.FIXED_IN_TEST_SINCE)
        for cell in ("Fixed in 1a2b3c4: test foo, sorted by time",
                     "Fixed in 1a2b3c4: sorts, test a_b; run on the PC: passed",
                     "Fixed in 1a2b3c4: sorts, test the footer shows the look for FFmpeg while it runs"):
            with self.subTest(cell=cell):
                self.assertIsNone(self.fixed(cell, when=rf.FIXED_IN_TEST_SINCE))
                self.assertIsNone(self.fixed(cell, when=between))
                self.assertIn("must end the cell", self.fixed(cell, when=rf.TEST_CLAUSE_ENDS_CELL_SINCE))

    def test_a_cell_naming_no_test_is_refused_on_both_sides_of_the_second_cut_over(self):
        between = rf.TEST_CLAUSE_ENDS_CELL_SINCE - timedelta(seconds=1)
        for when in (rf.FIXED_IN_TEST_SINCE, between, rf.TEST_CLAUSE_ENDS_CELL_SINCE):
            for cell in ("Fixed in 1a2b3c4: sorts by time", "Fixed in 1a2b3c4: sorts, tests pass"):
                with self.subTest(when=when, cell=cell):
                    self.assertIn("names no test", self.fixed(cell, when=when))

    def test_no_test_with_an_empty_or_placeholder_reason_is_refused(self):
        for cell in ("Fixed in 1a2b3c4: sorts by time, no test:", "Fixed in 1a2b3c4: sorts by time, no test: ",
                     "Fixed in 1a2b3c4: sorts by time, no test: .", "Fixed in 1a2b3c4: sorts by time, no test: TBD",
                     "Fixed in 1a2b3c4: no test: n/a"):
            with self.subTest(cell=cell):
                self.assertIn("`no test:` needs a reason", self.fixed(cell))

    def test_the_commit_check_still_comes_first(self):
        self.assertIn("not one of this PR's commits",
                      self.fixed("Fixed in 0000000: x, test test_x", commits={"1a2b3c4" + "0" * 33}))

    def test_a_comment_posted_before_the_cut_over_is_not_held_to_it(self):
        before = rf.FIXED_IN_TEST_SINCE - timedelta(seconds=1)
        self.assertIsNone(self.fixed("Fixed in 1a2b3c4: sorts by time", when=before))
        self.assertIn("names no test", self.fixed("Fixed in 1a2b3c4: sorts by time",
                                                  when=rf.FIXED_IN_TEST_SINCE + timedelta(days=3)))

    def test_only_the_newest_comments_time_decides(self):
        old_form = HEAD + "| 1 | a | high | Fixed in 1a2b3c4: sorts by time |\n"
        comments = [rf.Comment(rf.FIXED_IN_TEST_SINCE - timedelta(days=1), old_form),
                    rf.Comment(rf.FIXED_IN_TEST_SINCE + timedelta(minutes=1), old_form)]
        self.assertIn("names no test", rf.findings_problem(comments))

    def test_filed_and_no_effect_rows_need_no_test(self):
        self.assertIsNone(self.fixed("Filed #2273 (1 line)"))
        self.assertIsNone(self.fixed("No effect: the typo is in the report"))

    def test_the_cut_overs_are_aware_utc_times(self):
        self.assertEqual(rf.FIXED_IN_TEST_SINCE.utcoffset(), timedelta(0))
        self.assertEqual(rf.TEST_CLAUSE_ENDS_CELL_SINCE.utcoffset(), timedelta(0))

    def test_the_cut_overs_are_utc_midnights(self):
        # The merge step sets each to the first 00:00 UTC after its PR merges (the MERGE STEP note).
        for since in (rf.FIXED_IN_TEST_SINCE, rf.TEST_CLAUSE_ENDS_CELL_SINCE):
            self.assertEqual(since.timetz().replace(tzinfo=None), datetime.min.time())

    def test_the_second_cut_over_is_not_before_the_first(self):
        self.assertGreaterEqual(rf.TEST_CLAUSE_ENDS_CELL_SINCE, rf.FIXED_IN_TEST_SINCE)

    def test_the_docs_quote_the_cut_overs_date(self):
        # Moving a constant can't leave the docs behind: each doc names each cut-over once, with the
        # constant's date after it.
        repo = Path(__file__).resolve().parents[2]
        for name in ("FIXED_IN_TEST_SINCE", "TEST_CLAUSE_ENDS_CELL_SINCE"):
            want = getattr(rf, name).strftime("%Y-%m-%d")
            for doc in ("docs/pr_rules.md", "tools/agent-kit/README.md"):
                with self.subTest(name=name, doc=doc):
                    text = (repo / doc).read_text(encoding="utf-8")
                    quoted = re.findall(rf"(?<![A-Z_]){name}`[^0-9`|]{{0,40}}?(\d{{4}}-\d{{2}}-\d{{2}})", text)
                    self.assertEqual(quoted, [want])

    def test_the_rules_agents_read_teach_where_the_test_clause_goes(self):
        # CLAUDE.md and the brief templates give the row's form too (#2422's re-check, finding 4).
        repo = Path(__file__).resolve().parents[2]
        for doc in ("CLAUDE.md", "tools/agent-kit/REVIEW_BRIEF.template.md", "tools/agent-kit/BRIEF.template.md"):
            with self.subTest(doc=doc):
                text = (repo / doc).read_text(encoding="utf-8")
                self.assertIn("test <name>` (last in the cell; quote a name with spaces", text)
        rules = (repo / "docs/pr_rules.md").read_text(encoding="utf-8")
        self.assertIn("A note goes before the test clause", rules)
        self.assertIn('`Fixed in 1a2b3c4: sorts by time (re-run on the PC), e2e test "keeps order"`', rules)

    def test_the_help_text_names_both_forms(self):
        self.assertIn("test <name>", rf.OUTCOME_HELP)
        self.assertIn("no test: <reason>", rf.OUTCOME_HELP)


class RowShapeTests(unittest.TestCase):
    def test_a_row_with_an_empty_outcome_fails(self):
        self.assertIn("empty Outcome cell", row("| 1 | a | low |  |"))

    def test_a_row_with_one_cell_fails(self):
        self.assertIn("1 cells, not 4", row("| b |"))

    def test_a_row_with_a_doubled_closing_pipe_fails(self):
        self.assertIn("cells, not 4", row("| b ||"))

    def test_a_row_without_its_closing_pipe_and_outcome_fails(self):
        self.assertIn("cells, not 4", row("| 1 | b | low | "))

    def test_an_extra_column_fails(self):
        self.assertIn("5 cells, not 4", row("| 1 | a | low | Filed #1 | note |"))

    def test_an_empty_finding_cell_fails(self):
        self.assertIn("empty Finding cell", row("| 1 |  | low | Filed #1 |"))

    def test_an_escaped_pipe_inside_a_cell_is_part_of_it(self):
        self.assertIsNone(row("| 1 | a \\| b | low | No effect: see x \\| y here |"))

    def test_every_row_is_checked(self):
        self.assertIn("Outcome is not", problem(OK + "| 2 | b | low | later |\n"))


class TableShapeTests(unittest.TestCase):
    def test_a_different_header_fails(self):
        self.assertIn("header is not", problem("## Review findings\n| Finding | Outcome |\n|---|---|\n| a | Filed #1 |"))

    def test_a_missing_separator_fails(self):
        body = "## Review findings\n| # | Finding | Severity | Outcome |\n| 1 | a | low | Filed #1 |"
        self.assertIn("separator", problem(body))

    def test_header_and_separator_only_fails(self):
        self.assertIn("no finding rows", problem(HEAD))

    def test_prose_before_the_table_is_fine(self):
        self.assertIsNone(problem(OK.replace("\n\n", "\n\nRound 2 of the review.\n\n", 1)))

    def test_plain_notes_after_the_table_are_fine(self):
        self.assertIsNone(problem(OK + "\nNot yet run inside VEGAS: checked on the next run.\n"))

    def test_a_fenced_example_before_the_table_is_ignored(self):
        self.assertIsNone(problem(OK.replace("\n\n", "\n\n```\n| x | y |\n```\n\n", 1)))

    def test_crlf_line_ends_work(self):
        self.assertIsNone(problem(OK.replace("\n", "\r\n")))

    def test_a_second_unfinished_table_fails(self):
        second = "\n### Standards\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n| 2 | b | low | owner's call |\n"
        self.assertIn("second table or a stray row", problem(OK + second))

    def test_a_row_cut_off_by_a_blank_line_fails(self):
        self.assertIn("second table or a stray row", problem(OK + "\n| 2 | b | low | nit |\n"))

    def test_a_list_of_findings_under_the_table_fails(self):
        self.assertIn("list after the table", problem(OK + "\nAlso:\n- c is left for later\n"))

    def test_a_code_block_after_the_table_fails(self):
        self.assertIn("code block after the table", problem(OK + "\n```\n| 2 | b | low |  |\n```\n"))


class NoneTests(unittest.TestCase):
    def test_the_single_word_none_passes(self):
        self.assertIsNone(problem("## Review findings\n\nnone"))

    def test_none_with_a_full_stop_and_capital_passes(self):
        self.assertIsNone(problem("## Review findings\nNone."))

    def test_none_with_a_fenced_block_beside_it_fails(self):
        self.assertIsNotNone(problem("## Review findings\nnone\n```\n| a | b |\n```"))

    def test_a_fenced_unfinished_table_before_none_fails(self):
        self.assertIsNotNone(problem("## Review findings\n```\n| 1 | a | low |  |\n```\nnone"))

    def test_none_inside_a_sentence_fails(self):
        self.assertIn("not just the word", problem("## Review findings\nNone of the three findings are fixed yet."))

    def test_a_word_that_starts_with_none_fails(self):
        self.assertIn("not just the word", problem("## Review findings\nnonexistent"))

    def test_heading_with_nothing_after_fails(self):
        self.assertIn("not just the word", problem("## Review findings"))


class HeadingTests(unittest.TestCase):
    def test_no_comment_fails(self):
        self.assertIn("has no comment whose first line", rf.findings_problem([]))

    def test_an_unrelated_comment_fails_as_missing(self):
        self.assertIn("has no comment whose first line", problem("looks good"))

    def test_the_heading_after_other_text_fails(self):
        self.assertIn("exact first line", problem("Round 2.\n" + OK))

    def test_a_blank_first_line_fails(self):
        self.assertIn("exact first line", problem("\n" + OK))

    def test_another_level_case_or_spacing_fails(self):
        for head in ("### Review findings", "## review findings", "##  Review findings"):
            with self.subTest(head=head):
                self.assertIn("exact first line", problem(OK.replace("## Review findings", head, 1)))

    def test_a_suffix_on_the_heading_fails(self):
        for head in ("## Review findingsX", "## Review findings (round 2)"):
            with self.subTest(head=head):
                self.assertIsNotNone(problem(OK.replace("## Review findings", head, 1)))

    def test_trailing_spaces_on_the_heading_are_fine(self):
        self.assertIsNone(problem(OK.replace("## Review findings", "## Review findings  ", 1)))


class NewestTests(unittest.TestCase):
    def test_a_newer_unfinished_comment_replaces_an_older_finished_one(self):
        self.assertIsNotNone(problem(OK, "## Review findings\nsee above"))

    def test_a_newer_finished_comment_replaces_an_older_unfinished_one(self):
        self.assertIsNone(problem("## Review findings\nsee above", OK))

    def test_order_is_by_time_not_by_position(self):
        comments = [at(5, "## Review findings\nsee above"), at(1, OK)]
        self.assertIsNotNone(rf.findings_problem(comments))

    def test_a_newer_near_miss_heading_is_not_skipped(self):
        for head in ("## Review findings (round 2)", "### Review findings", "## Review Findings",
                     "\n## Review findings", "Round 2:\n## Review findings"):
            with self.subTest(head=head):
                newer = UNFINISHED.replace("## Review findings", head, 1)
                self.assertIn("exact first line", problem(OK, newer))

    def test_an_older_near_miss_before_a_finished_comment_is_fine(self):
        self.assertIsNone(problem(UNFINISHED.replace("## Review findings", "## Review findings (round 1)", 1), OK))

    def test_two_comments_in_the_same_second_are_both_checked(self):
        for order in ((OK, UNFINISHED), (UNFINISHED, OK)):
            with self.subTest(first=order[0][-12:]):
                self.assertIsNotNone(rf.findings_problem([at(1, order[0]), at(1, order[1])]))

    def test_outsiders_and_hidden_comments_do_not_count(self):
        for comment in (at(9, "## Review findings\nnone", association="NONE"),
                        at(9, "## Review findings\nnone", association="CONTRIBUTOR"),
                        at(9, "## Review findings\nnone", minimized=True)):
            with self.subTest(comment=comment):
                self.assertIsNotNone(rf.findings_problem([at(1, "lgtm"), comment]))

    def test_members_and_collaborators_count(self):
        for association in ("MEMBER", "COLLABORATOR"):
            self.assertIsNone(rf.findings_problem([at(1, OK, association=association)]))


class ViewTests(unittest.TestCase):
    """`gh pr view --json comments` into Comments."""

    def comment(self, body, stamp, **extra):
        return {"body": body, "createdAt": stamp, "authorAssociation": "OWNER", "isMinimized": False, **extra}

    def test_comments_are_sorted_by_time(self):
        data = {"comments": [self.comment("c2", "2026-12-01T12:00:00Z"), self.comment("c1", "2026-12-01T10:00:00Z")]}
        self.assertEqual([c.body for c in rf.comments_from_view(data)], ["c1", "c2"])

    def test_review_bodies_are_not_read(self):
        data = {"comments": [self.comment("lgtm", "2026-12-01T10:00:00Z")],
                "reviews": [{"body": OK, "submittedAt": "2026-12-02T00:00:00Z", "authorAssociation": "OWNER"}]}
        self.assertEqual([c.body for c in rf.comments_from_view(data)], ["lgtm"])
        self.assertIsNotNone(rf.findings_problem(rf.comments_from_view(data)))

    def test_null_bodies_and_missing_times_are_handled(self):
        data = {"comments": [self.comment(None, "2026-12-01T10:00:00Z"), self.comment("x", None)]}
        self.assertEqual([c.body for c in rf.comments_from_view(data)], [""])

    def test_hidden_flag_and_association_are_read(self):
        data = {"comments": [self.comment("x", "2026-12-01T10:00:00Z", authorAssociation="NONE", isMinimized=True)]}
        comment = rf.comments_from_view(data)[0]
        self.assertEqual((comment.association, comment.minimized), ("NONE", True))

    def test_a_comment_without_the_hidden_flag_counts_as_hidden(self):
        data = {"comments": [{"body": OK, "createdAt": "2026-12-01T10:00:00Z", "authorAssociation": "OWNER"}]}
        self.assertTrue(rf.comments_from_view(data)[0].minimized)
        self.assertIsNotNone(rf.findings_problem(rf.comments_from_view(data)))



class SmallFiledNumbersTest(unittest.TestCase):
    AT = datetime(2026, 12, 22, tzinfo=timezone.utc)

    def numbers(self, *rows):
        body = "## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n" + "".join(rows)
        return rf.small_filed_numbers([rf.Comment(self.AT, body)])

    def test_a_low_row_filed_on_an_issue_is_listed(self):
        self.assertEqual(self.numbers("| 1 | a | low | Filed #3000 |\n"), [3000])

    def test_a_low_and_nit_row_is_listed(self):
        self.assertEqual(self.numbers("| 1 | a | low, nit | Filed #3001 (a comment) |\n"), [3001])

    def test_a_severity_with_an_extra_word_is_still_small(self):
        self.assertEqual(self.numbers("| 1 | a | low (unrelated) | Filed #3000 |\n"), [3000])

    def test_a_standards_row_is_small(self):
        self.assertEqual(self.numbers("| 1 | a | standards | Filed #3000 |\n"), [3000])

    def test_a_row_that_also_says_medium_is_not_small(self):
        self.assertEqual(self.numbers("| 1 | a | low, medium | Filed #3000 |\n"), [])

    def test_a_medium_row_is_not_listed(self):
        self.assertEqual(self.numbers("| 1 | a | medium | Filed #3002 |\n"), [])

    def test_the_noticed_list_is_not_listed(self):
        self.assertEqual(self.numbers("| 1 | a | nit | Filed #2273 (2 lines) |\n"), [])

    def test_every_number_a_filed_row_names_is_listed(self):
        self.assertEqual(self.numbers("| 1 | a | low | Filed #2273, #3000 |\n"), [3000])

    def test_numbers_joined_by_and_are_listed(self):
        self.assertEqual(self.numbers("| 1 | a | low | Filed #3000 and #3001 |\n"), [3000, 3001])

    def test_a_fixed_row_is_not_listed(self):
        self.assertEqual(self.numbers("| 1 | a | low | Fixed in abc1234: x |\n"), [])

    def test_a_wording_row_is_small(self):
        self.assertEqual(self.numbers("| 1 | a | wording | Filed #3000 |\n"), [3000])

    def test_a_row_only_in_an_older_superseded_findings_comment_is_not_listed(self):
        old = "## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n| 1 | a | low | Filed #3000 |\n"
        new = "## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n| 1 | a | low | Fixed in abc1234: x |\n"
        comments = [rf.Comment(self.AT, old), rf.Comment(self.AT + timedelta(minutes=1), new)]
        self.assertEqual(rf.small_filed_numbers(comments), [])

    def test_no_findings_comment_lists_nothing(self):
        self.assertEqual(rf.small_filed_numbers([]), [])


class StandingListsTest(unittest.TestCase):
    def test_the_close_issues_workflow_skips_exactly_the_standing_lists(self):
        workflow = (Path(__file__).resolve().parents[2] / ".github" / "workflows" / "close_issues_on_dev.yml").read_text()
        line = next(l for l in workflow.splitlines() if l.strip().startswith('standing="'))
        self.assertEqual({int(n) for n in line.split('"')[1].split()}, set(rf.STANDING_LISTS))


if __name__ == "__main__":
    unittest.main()
