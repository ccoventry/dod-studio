"""Tests for closing_keywords.py. CI runs them through .github/scripts/test_agent_kit.py; by hand:
python -I -m unittest discover -s tools/agent-kit -p "test_closing_keywords.py"."""
import contextlib
import io
import unittest
from unittest import mock

import closing_keywords as ck

REPO = "ccoventry/dod-studio"


def closed(body):
    return ck.closed_issues(body, REPO)


class KeywordTests(unittest.TestCase):
    def test_every_keyword_closes_in_any_case(self):
        for word in ("Close", "Closes", "Closed", "Fix", "Fixes", "Fixed", "Resolve", "Resolves", "Resolved",
                     "closes", "FIXES", "rEsOlVeD"):
            with self.subTest(word=word):
                self.assertEqual(closed(f"{word} #12"), [12])

    def test_a_colon_after_the_keyword_is_fine(self):
        self.assertEqual(closed("Fixes: #12"), [12])

    def test_keywords_anywhere_in_the_body_close_each_issue_once(self):
        body = "Release note: none\n\nCloses #12\n\nThis also fixes #30, and resolves #7. Fixes #12 again."
        self.assertEqual(closed(body), [7, 12, 30])

    def test_one_keyword_closes_one_issue(self):
        # As on GitHub: the second number needs its own keyword.
        self.assertEqual(closed("Closes #12, #13"), [12])
        self.assertEqual(closed("Closes #12, closes #13"), [12, 13])

    def test_part_of_and_plain_mentions_close_nothing(self):
        for body in ("Part of #12", "part of #12: the line", "See #12", "(#12)", "Related to #12",
                     "Follows #12", "#12 closes", "Closes the gap in #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])

    def test_a_keyword_inside_another_word_does_not_count(self):
        for body in ("unfixed #12", "prefix #12", "Enclosed #12", "auto-fix #12", "hotfixes #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])

    def test_a_number_must_end_there(self):
        for body in ("Closes #12abc", "Closes #2,273", "Closes #0", "Closes #12-b", "Closes#12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])
        self.assertEqual(closed("Closes #12."), [12])
        self.assertEqual(closed("(Closes #12)"), [12])


class RepoTests(unittest.TestCase):
    def test_this_repos_full_reference_and_link_close(self):
        self.assertEqual(closed("Fixes ccoventry/dod-studio#12"), [12])
        self.assertEqual(closed("Fixes CCoventry/DoD-Studio#12"), [12])
        self.assertEqual(closed("Resolves https://github.com/ccoventry/dod-studio/issues/12"), [12])

    def test_another_repos_issue_does_not_count(self):
        for body in ("Fixes ccoventry/dod-web-demo-viewer#12", "Closes other/repo#12",
                     "Closes https://github.com/ccoventry/dod-web-demo-viewer/issues/12",
                     "Closes https://github.com/other/dod-studio/issues/12",
                     "Closes https://example.com/ccoventry/dod-studio/issues/12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])


class QuotedTextTests(unittest.TestCase):
    def test_a_fenced_code_block_does_not_count(self):
        for body in ("```\nCloses #12\n```", "~~~ text\nCloses #12\n~~~", "  ````md\nCloses #12\n```\n````",
                     "```\nCloses #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])

    def test_text_after_a_fence_counts(self):
        self.assertEqual(closed("```\nCloses #12\n```\nCloses #13"), [13])
        self.assertEqual(closed("~~~\n```\nCloses #12\n~~~\nCloses #13"), [13])

    def test_inline_code_does_not_count(self):
        for body in ("Write `Closes #12` in the body", "``Closes #12``", "`` a ` Closes #12 ``",
                     "the form `Fixes\n#12` spans a line"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])
        self.assertEqual(closed("`code` then Closes #12"), [12])
        self.assertEqual(closed("a stray ` backtick, Closes #12"), [12])

    def test_a_block_quote_and_its_run_on_lines_do_not_count(self):
        for body in ("> Closes #12", "  > Fixes #12", ">> Fixes #12", "> quoted\nCloses #12", "- > Closes #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])
        self.assertEqual(closed("> quoted\n\nCloses #12"), [12])
        self.assertEqual(closed("> quoted\n- Closes #12"), [12])

    def test_an_html_comment_does_not_count(self):
        for body in ("<!-- Closes #12 -->", "<!--\nCloses #12\n-->", "text <!-- Fixes #12", "<!-- a --> <!-- Closes #12 -->"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])
        self.assertEqual(closed("<!-- a --> Closes #12"), [12])

    def test_crlf_line_ends_work(self):
        self.assertEqual(closed("```\r\nCloses #12\r\n```\r\nCloses #13\r\n"), [13])

    def test_an_empty_or_missing_body_closes_nothing(self):
        self.assertEqual(closed(""), [])
        self.assertEqual(closed(None), [])


class MainTests(unittest.TestCase):
    def run_main(self, body, *args):
        out = io.StringIO()
        stdin = io.TextIOWrapper(io.BytesIO(body.encode("utf-8")), encoding="utf-8")
        with mock.patch("sys.stdin", stdin), contextlib.redirect_stdout(out):
            code = ck.main(["--repo", REPO, *args])
        return code, out.getvalue()

    def test_prints_one_number_per_line(self):
        self.assertEqual(self.run_main("Closes #30\nFixes #7\nPart of #9"), (0, "7\n30\n"))

    def test_prints_nothing_when_nothing_closes(self):
        self.assertEqual(self.run_main("Part of #9"), (0, ""))

    def test_a_shell_line_in_the_body_is_only_text(self):
        self.assertEqual(self.run_main('Closes #5 $(touch x) "; rm -rf /'), (0, "5\n"))

    def test_a_bad_repo_is_refused(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            ck.main(["--repo", "not a repo"])


if __name__ == "__main__":
    unittest.main()
