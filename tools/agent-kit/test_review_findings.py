import unittest
from datetime import datetime, timedelta, timezone

import review_findings as rf

HEAD = "## Review findings\n\n| # | Finding | Severity | Outcome |\n|---|---|---|---|\n"
OK = HEAD + "| 1 | a | low | Fixed in abc1234: sorts by time |\n"
T0 = datetime(2026, 12, 1, tzinfo=timezone.utc)


def at(minute, body, association="OWNER", minimized=False):
    return rf.Comment(T0 + timedelta(minutes=minute), body, association, minimized)


def problem(*bodies):
    return rf.findings_problem([at(i, b) for i, b in enumerate(bodies)])


def row(cells_text):
    return problem(HEAD + cells_text + "\n")


class OutcomeTests(unittest.TestCase):
    def test_fixed_with_a_commit_passes(self):
        self.assertIsNone(row("| 1 | a | high | Fixed in 1a2b3c4d: x, test test_x |"))

    def test_fixed_with_a_commit_in_backticks_passes(self):
        self.assertIsNone(row("| 1 | a | high | fixed in `1a2b3c4` |"))

    def test_filed_with_an_issue_passes(self):
        self.assertIsNone(row("| 1 | a | low | Filed #1700 |"))

    def test_no_effect_with_a_reason_passes(self):
        self.assertIsNone(row("| 1 | a | nit | No effect: comment wording only |"))

    def test_severity_words_and_placeholders_are_not_outcomes(self):
        for cell in ("TODO", "low", "owner's call", "-", "&nbsp;", "fixed", "Fixed in this PR",
                     "Filed", "Filed #", "No effect", "No effect: -", "fixed in abc12"):
            with self.subTest(cell=cell):
                self.assertIn("Outcome is not", row(f"| 1 | a | low | {cell} |"))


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
        self.assertIsNone(row("| 1 | a \\| b | low | No effect: see x \\| y |"))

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

    def test_a_fenced_example_before_the_table_is_ignored(self):
        body = OK.replace("\n\n", "\n\n```\n| x | y |\n```\n\n", 1)
        self.assertIsNone(problem(body))

    def test_crlf_line_ends_work(self):
        self.assertIsNone(problem(OK.replace("\n", "\r\n")))


class NoneTests(unittest.TestCase):
    def test_the_single_word_none_passes(self):
        self.assertIsNone(problem("## Review findings\n\nnone"))

    def test_none_with_a_full_stop_and_capital_passes(self):
        self.assertIsNone(problem("## Review findings\nNone."))

    def test_none_with_a_fenced_block_beside_it_passes(self):
        self.assertIsNone(problem("## Review findings\nnone\n```\n| a | b |\n```"))

    def test_none_inside_a_sentence_fails(self):
        self.assertIn("not just the word", problem("## Review findings\nNone of the three findings are fixed yet."))

    def test_a_word_that_starts_with_none_fails(self):
        self.assertIn("not just the word", problem("## Review findings\nnonexistent"))

    def test_heading_with_nothing_after_fails(self):
        self.assertIn("not just the word", problem("## Review findings"))


class HeadingTests(unittest.TestCase):
    def test_no_comment_fails(self):
        self.assertIn("has no comment whose first line", rf.findings_problem([]))

    def test_an_unrelated_comment_fails_without_a_hint(self):
        self.assertNotIn("first line is not", problem("looks good"))

    def test_the_heading_after_other_text_fails_with_a_hint(self):
        self.assertIn("its first line is not exactly", problem("Round 2.\n" + OK))

    def test_another_level_or_case_fails_with_a_hint(self):
        for head in ("### Review findings", "## review findings", "##  Review findings"):
            with self.subTest(head=head):
                self.assertIn("its first line is not exactly", problem(OK.replace("## Review findings", head, 1)))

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
    """`gh pr view --json comments,reviews` into Comments."""

    def test_comments_and_reviews_are_merged_by_time(self):
        data = {"comments": [{"body": "c1", "createdAt": "2026-12-01T10:00:00Z", "authorAssociation": "OWNER"},
                             {"body": "c2", "createdAt": "2026-12-01T12:00:00Z", "authorAssociation": "OWNER"}],
                "reviews": [{"body": "r1", "submittedAt": "2026-12-01T11:00:00Z", "authorAssociation": "MEMBER"}]}
        self.assertEqual([c.body for c in rf.comments_from_view(data)], ["c1", "r1", "c2"])

    def test_an_old_review_with_a_table_loses_to_a_newer_unfinished_comment(self):
        data = {"comments": [{"body": "## Review findings\nsee above", "createdAt": "2026-12-02T00:00:00Z",
                              "authorAssociation": "OWNER"}],
                "reviews": [{"body": OK, "submittedAt": "2026-12-01T00:00:00Z", "authorAssociation": "OWNER"}]}
        self.assertIsNotNone(rf.findings_problem(rf.comments_from_view(data)))

    def test_an_unsubmitted_review_and_null_bodies_are_handled(self):
        data = {"comments": [{"body": None, "createdAt": "2026-12-01T10:00:00Z"}],
                "reviews": [{"body": OK, "submittedAt": None}]}
        self.assertEqual([c.body for c in rf.comments_from_view(data)], [""])

    def test_hidden_flag_and_association_are_read(self):
        data = {"comments": [{"body": "x", "createdAt": "2026-12-01T10:00:00Z", "authorAssociation": "NONE",
                              "isMinimized": True}]}
        comment = rf.comments_from_view(data)[0]
        self.assertEqual((comment.association, comment.minimized), ("NONE", True))


if __name__ == "__main__":
    unittest.main()
