"""Tests for full_run_done.py. No network.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import contextlib
import io
import re
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import full_run_done as frd  # noqa: E402


def check(name, conclusion="success", run_id=1, app="github-actions"):
    return {"id": run_id, "name": name, "conclusion": conclusion, "app": {"slug": app}}


def answer(runs, total=None):
    return frd.full_run_done({"total_count": len(runs) if total is None else total, "check_runs": runs})


FULL = [check(name) for name in sorted(frd.FULL_RUN)]


class FullRunDoneTests(unittest.TestCase):
    def test_a_green_full_run_counts(self):
        self.assertTrue(answer(FULL))

    def test_a_full_run_that_skipped_an_untouched_area_counts(self):
        self.assertTrue(answer([c for c in FULL if c["name"] != "Hooks 32-bit"] + [check("Hooks 32-bit", "skipped")]))

    def test_a_drafts_quick_run_does_not(self):
        quick = [check("Clippy", "skipped"), check("Hooks 32-bit", "skipped"),
                 check("Rust tests wait until ready for review"), check("Page tests wait until ready for review")]
        self.assertFalse(answer(quick))

    def test_a_red_or_unfinished_job_does_not(self):
        for name in sorted(frd.FULL_RUN):
            for conclusion in ("failure", "cancelled", None):
                with self.subTest(name=name, conclusion=conclusion):
                    self.assertFalse(answer([c for c in FULL if c["name"] != name] + [check(name, conclusion)]))

    def test_the_newest_result_of_a_check_decides(self):
        self.assertFalse(answer([check("Clippy", "failure", run_id=9), *FULL]))
        self.assertTrue(answer([*FULL, check("Clippy", "failure", run_id=0)]))

    def test_a_later_quick_run_does_not_hide_a_red_job(self):
        red = [c for c in FULL if c["name"] != "Clippy"] + [check("Clippy", "failure", run_id=2)]
        self.assertFalse(answer([*red, check("Clippy", "skipped", run_id=9)]))
        self.assertTrue(answer([*FULL, check("Clippy", "skipped", run_id=9)]))

    def test_a_red_ffmpeg_test_does_not_count(self):
        self.assertFalse(answer([*FULL, check("FFmpeg tests (9.1)", "failure")]))
        self.assertTrue(answer([*FULL, check("FFmpeg tests (9.1)")]))

    def test_a_cancelled_runs_unsplit_matrix_job_does_not_count(self):
        # A push and marking the PR ready crossed: one of the two runs is cancelled at once and leaves this behind (#2562).
        self.assertTrue(answer([check("FFmpeg tests (${{ matrix.ffmpeg }})", "cancelled"), *FULL]))

    def test_another_apps_check_of_the_same_name_is_not_ours(self):
        self.assertFalse(answer([c for c in FULL if c["name"] != "Clippy"] + [check("Clippy", app="other")]))

    def test_a_second_page_nobody_read_does_not_count(self):
        self.assertFalse(answer(FULL, total=101))

    def test_no_or_broken_input_runs_the_tests(self):
        for text in ("", "not json", "{}", '{"message": "Not Found"}', "[]"):
            out = io.StringIO()
            with self.subTest(text=text), mock.patch("sys.stdin", io.StringIO(text)), \
                    contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(frd.main(), 0)
                self.assertEqual(out.getvalue(), "false\n")

    def test_its_names_are_jobs_of_ci(self):
        ci = (Path(__file__).resolve().parent.parent / "workflows" / "ci.yml").read_text(encoding="utf-8")
        names = "\n".join(re.findall(r"(?m)^    name: (.*)$", ci))
        for name in sorted(frd.FULL_RUN | {frd.ALSO_NOT_RED}):
            self.assertIn(name, names)


if __name__ == "__main__":
    unittest.main()
