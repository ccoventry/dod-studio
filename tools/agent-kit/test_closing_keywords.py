"""Tests for closing_keywords.py. CI runs them through .github/scripts/test_agent_kit.py; by hand:
python -I -m unittest discover -s tools/agent-kit -p "test_closing_keywords.py"."""
import contextlib
import io
import os
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest import mock

import closing_keywords as ck

REPO = "ccoventry/dod-studio"
ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "close_issues_on_dev.yml"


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

    def test_keywords_that_start_a_line_or_sentence_close_each_issue_once(self):
        body = ("Release note: none\n\nCloses #12\n\nThis also fixes #30, and resolves #31. Done. Resolves #7! "
                "Fixes #12 again.")
        self.assertEqual(closed(body), [7, 12])

    def test_a_keyword_at_a_line_or_sentence_start_closes(self):
        for body in ("Closes #12", "  Closes #12", "- Closes #12", "* Fixes #12", "1. Resolves #12",
                     "- [ ] x\n- Closes #12", "**Closes #12**", "- **Fixes #12**", "(Closes #12)", "[Fixes #12]",
                     "Some changes.  Closes #12", "Or else. Closes #12.", "Why? Fixes #12", "Yes! Fixes #12",
                     "One part; fixes #12", "Release note: Fixes #12", "Release note: none\nFixes #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [12])
        self.assertEqual(closed("Closes #117. Closes #127."), [117, 127])

    def test_a_keyword_after_a_comma_a_dash_or_a_task_list_box_closes(self):
        # Real merged bodies (#87, #780, #71) wrote their closes this way.
        self.assertEqual(closed("Closes #82, closes #80."), [80, 82])
        self.assertEqual(closed("Part of #779 (x), closes #777."), [777])
        self.assertEqual(closed("## 1. Batch-finished toast reports every outcome \u2014 closes #66"), [66])
        for body in ("Also, fixes #12", "Toast \u2014 closes #12", "Toast \u2013 closes #12", "Toast - closes #12",
                     "- [x] Closes #12", "- [ ] Closes #12", "* [X] Fixes #12", "1. [x] **Resolves #12**"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [12])

    def test_a_mention_that_is_not_a_close_closes_nothing(self):
        for body in ("This doesn't fix #12 yet", "It does not close #12", "the POST ESC fix #12 is in",
                     'a "Fixes #12" line', "| 1 | Fixes #12 | ok |",
                     "part of #2273: the toast fix #12 left a gap", "and so fixes #12",
                     # A dash glued to a word is a hyphen, and the `.` of an abbreviation ends no sentence.
                     "Toast -closes #12", "Tested, e.g. fixes #12 on the PC",
                     "Same as the toast, i.e. fix #12's wording later", "Tested E.G. fixes #12", "Tested, e.g., fixes #12",
                     "old vs. fixed #12", "cf. fixes #12",
                     # After a comma or a dash a past or bare form describes a fix (#1390's body), and
                     # an issue's possessive talks about it.
                     "one conflict in x, resolved: #12's rule kept",
                     "The crash, fixed #12 last week, came back", "Same toast, fix #12 left a gap",
                     "Not this - fixed #12 covers it", "The reader \u2014 fixed #12 \u2014 missed it",
                     "The reader \u2013 closed #12", "Fixes #12's crash", "Fixes #12\u2019s crash", "Closes #12's"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])

    def test_after_a_comma_or_a_dash_only_the_present_form_closes(self):
        for word in ("closes", "fixes", "resolves", "Closes", "FIXES"):
            for start in ("Also, ", "Toast \u2014 ", "Toast - ", "Toast, **"):
                with self.subTest(body=start + word):
                    self.assertEqual(closed(f"{start}{word} #12"), [12])
        for word in ("close", "closed", "fix", "fixed", "resolve", "resolved"):
            for start in ("Also, ", "Toast \u2014 ", "Toast \u2013 ", "Toast - "):
                with self.subTest(body=start + word):
                    self.assertEqual(closed(f"{start}{word} #12"), [])
        # Every form still closes at a line's, a sentence's or a bracket's start.
        for body in ("Fixed #12", "Done. Resolved #12", "One part; close #12", "Note: fix #12", "(Fixed #12)"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [12])
        # A possessive is not a number that ends there, but a word after a space is.
        self.assertEqual(closed("Fixes #12's crash. Closes #13"), [13])
        self.assertEqual(closed("Closes #12 so the crash goes"), [12])

    def test_one_keyword_closes_one_issue(self):
        # As on GitHub: the second number needs its own keyword.
        self.assertEqual(closed("Closes #12, #13"), [12])
        self.assertEqual(closed("Closes #12. Closes #13"), [12, 13])
        self.assertEqual(closed("Closes #12\nCloses #13"), [12, 13])

    def test_part_of_and_plain_mentions_close_nothing(self):
        for body in ("Part of #12", "part of #12: the line", "See #12", "(#12)", "Related to #12",
                     "Follows #12", "#12 closes", "Closes the gap in #12",
                     # No line break between a keyword and its issue: not a heading and the next line,
                     # not across a blank line, not across a code block or quote taken out.
                     "### Fixed\n#12 and #13 had the same crash", "What this fixes\n\n#12 is a different bug",
                     "It fixes\n```\nx\n```\n#12 is next", "Fixes\n> quoted\n#12", "Fixes:\n#12"):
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
        self.assertEqual(closed("`code` is fine. Closes #12"), [12])
        self.assertEqual(closed("a stray ` backtick. Closes #12"), [12])

    def test_a_table_row_does_not_count(self):
        for body in ("| 3 | crash, fixes #12 |", "| a | x \u2014 closes #12 |", "| 1 | Fixes #12 | ok |",
                     "  | Closes #12 |", "| a |\n|---|\n| Closes #12. Fixes #13 |"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])
        self.assertEqual(closed("| a | b |\n|---|---|\n| crash, fixes #13 | x |\nCloses #12"), [12])
        self.assertEqual(closed("| a | b |\n|---|---|\n| 1 | 2 |\n\nCloses #12"), [12])

    def test_a_block_quote_and_its_run_on_lines_do_not_count(self):
        for body in ("> Closes #12", "  > Fixes #12", ">> Fixes #12", "> quoted\nCloses #12", "- > Closes #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])
        self.assertEqual(closed("> quoted\n\nCloses #12"), [12])
        self.assertEqual(closed("> quoted\n- Closes #12"), [12])

    def test_html_code_pre_and_blockquote_elements_do_not_count(self):
        for body in ("<code>Closes #12</code>", "<pre>\nx\nCloses #12\n</pre>", "<blockquote>Fixes #12</blockquote>",
                     "<blockquote>\n\nFixes #12\n\n</blockquote>", '<PRE lang="md">Fixes #12</PRE>',
                     "<blockquote><blockquote>a</blockquote>\nFixes #12\n</blockquote>",
                     "<blockquote>\nFixes #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])
        self.assertEqual(closed("<blockquote>a</blockquote>\nCloses #12"), [12])
        self.assertEqual(closed("<pre>a</pre>\n\n<code>b</code>\nCloses #12"), [12])
        # Written as inline code or in a fence, the tag opens nothing.
        self.assertEqual(closed("The `<pre>` tag is kept.\n\nCloses #12"), [12])
        self.assertEqual(closed("```\n<blockquote>\n```\nCloses #12"), [12])
        # Only these three: other tags are prose.
        self.assertEqual(closed("<details><summary>a</summary>\n\nCloses #12\n</details>"), [12])
        self.assertEqual(closed("<codex>\nCloses #12"), [12])

    def test_an_unclosed_code_tag_ends_at_its_paragraph(self):
        # GitHub shows the rest of that paragraph as code, not the rest of the body.
        self.assertEqual(closed("uses <code> for paths\n\nCloses #12"), [12])
        self.assertEqual(closed("text\n<code>\n\nCloses #12"), [12])
        self.assertEqual(closed("The notice now uses <code> for paths.\n\nMore.\n\nCloses #12"), [12])
        self.assertEqual(closed("uses <code> for paths\n \nCloses #12"), [12])
        for body in ("uses <code>Closes #12", "uses <code> for\nCloses #12",
                     # A closing tag further on still ends it there; `<pre>` and `<blockquote>` run on.
                     "<code>a\n\nCloses #12</code>", "uses <pre> for\n\nCloses #12",
                     "uses <blockquote> for\n\nCloses #12"):
            with self.subTest(body=body):
                self.assertEqual(closed(body), [])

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


def close_step():
    """The workflow's close step as (its `env:` lines, its `run:` script)."""
    lines = WORKFLOW.read_text(encoding="utf-8").splitlines()
    start = next(i for i, line in enumerate(lines) if line.strip().startswith("- name: Close (or label)"))
    env_at = next(i for i in range(start, len(lines)) if lines[i].strip() == "env:")
    run_at = next(i for i in range(start, len(lines)) if lines[i].strip() == "run: |")
    script = []
    for line in lines[run_at + 1:]:
        if line.strip() and not line.startswith(" " * 10):
            break
        script.append(line)
    return lines[env_at + 1:run_at], textwrap.dedent("\n".join(script)) + "\n"


# Stands in for `gh` in the close step: answers the calls it makes from files in FAKE_GH, and
# writes each close or label to FAKE_GH/log.
FAKE_GH = r"""
import os, sys
d = os.environ["FAKE_GH"]
args = sys.argv[1:]
def log(line):
    with open(os.path.join(d, "log"), "a", encoding="utf-8") as f:
        f.write(line + "\n")
if args[:2] == ["pr", "view"] and "body" in args:
    if os.path.exists(os.path.join(d, "body_fails")):
        sys.exit(1)
    with open(os.path.join(d, "body"), encoding="utf-8") as f:
        sys.stdout.buffer.write(f.read().encode("utf-8") + b"\n")
elif args[:2] == ["pr", "view"] and "closingIssuesReferences" in args:
    print(os.environ.get("FAKE_LINKED", ""))
elif args[:2] == ["pr", "view"]:
    pass
elif args[0] == "api":
    print("open|false|Issue " + args[1].rsplit("/", 1)[1])
elif args[:2] == ["issue", "close"]:
    log("close " + args[2])
elif args[:2] == ["issue", "edit"]:
    log("label " + args[2])
else:
    sys.exit(2)
"""


class WorkflowTests(unittest.TestCase):
    def test_the_body_is_never_in_an_env_var_or_the_script_and_the_author_type_is(self):
        env, script = close_step()
        self.assertNotIn("pull_request.body", "\n".join(env))
        self.assertNotIn("PR_BODY", "\n".join(env) + script)
        self.assertIn("PR_AUTHOR_TYPE: ${{ github.event.pull_request.user.type }}", [line.strip() for line in env])
        self.assertNotIn("${{", script)

    @unittest.skipIf(os.name == "nt" or not shutil.which("bash") or not shutil.which("python3"),
                     "runs the step's bash script (CI runs it on Linux)")
    def run_step(self, body, author="User", linked="", body_fails=False):
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp)
            (fake / "body").write_text(body, encoding="utf-8")
            if body_fails:
                (fake / "body_fails").write_text("", encoding="utf-8")
            (fake / "gh").write_text(f"#!{sys.executable}\n{FAKE_GH}", encoding="utf-8")
            (fake / "gh").chmod(0o755)
            env = dict(os.environ, PATH=f"{fake}{os.pathsep}{os.environ['PATH']}", FAKE_GH=str(fake),
                       FAKE_LINKED=linked, GH_TOKEN="x", REPO=REPO, PR_NUMBER="99", PR_AUTHOR_TYPE=author)
            env.pop("PR_BODY", None)
            done = subprocess.run(["bash", "-c", close_step()[1]], cwd=ROOT, env=env, capture_output=True,
                                  text=True, encoding="utf-8")
            log = (fake / "log").read_text(encoding="utf-8").split() if (fake / "log").exists() else []
            return done.returncode, log

    def test_the_step_closes_the_issue_a_body_names(self):
        self.assertEqual(self.run_step("Release note: none\n\nFixes #12\n\nPart of #13"), (0, ["close", "12"]))

    def test_a_body_too_big_for_one_env_var_still_closes(self):
        # 65,536 characters of three bytes each: 192 KiB, past Linux's 128 KiB for one variable.
        body = "Fixes #12\n\n" + "\u2603" * (65536 - 12)
        self.assertGreater(len(body.encode("utf-8")), 128 * 1024)
        self.assertEqual(self.run_step(body), (0, ["close", "12"]))

    def test_a_bots_body_is_not_read(self):
        self.assertEqual(self.run_step("Fixes #12", author="Bot"), (0, []))
        self.assertEqual(self.run_step("Fixes #12", author="Bot", linked="14"), (0, ["close", "14"]))

    def test_a_failed_body_read_stops_before_closing_anything(self):
        code, log = self.run_step("Fixes #12", linked="14", body_fails=True)
        self.assertNotEqual(code, 0)
        self.assertEqual(log, [])


if __name__ == "__main__":
    unittest.main()
