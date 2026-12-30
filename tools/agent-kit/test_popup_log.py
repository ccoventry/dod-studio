import contextlib
import io
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import popup_log as pl

CONSOLE = pl.WindowInfo("ConsoleWindowClass", "taskkill", 12)
TASKLIST = '''"System","4","Services","0","144 K"
"WindowsTerminal.exe","900","Console","1","{memory} K"
"taskkill.exe","12","Console","1","5,000 K"

INFO: something else
'''


def watched(looks, lines):
    """The lines logged over `looks`, one answer per look; the first is what was there before."""
    (before, *looks), logged = looks, []
    pl.watch(before, lambda: looks.pop(0), lines, logged.append, lambda: not looks, 0)
    return logged


class ProgramTests(unittest.TestCase):
    def test_only_console_programs_are_read(self):
        self.assertEqual(pl.console_programs(TASKLIST.format(memory="70,100")),
                         {("WindowsTerminal.exe", "900"), ("taskkill.exe", "12")})

    def test_a_program_whose_memory_use_changes_is_not_new(self):
        before, now = (pl.console_programs(TASKLIST.format(memory=m)) for m in ("70,100", "70,200"))
        self.assertEqual(pl.program_lines(before, now), [])

    def test_the_same_program_started_again_is_new(self):
        self.assertEqual(pl.program_lines({("taskkill.exe", "12")}, {("taskkill.exe", "13")}),
                         ["NEW PROCESS taskkill.exe pid 13"])


class WatchTests(unittest.TestCase):
    def test_what_was_there_at_the_start_is_not_logged(self):
        self.assertEqual(watched([{1: CONSOLE}, {1: CONSOLE}], pl.window_lines), [])

    def test_a_window_that_comes_goes_and_comes_back_is_logged_twice(self):
        line = "NEW WINDOW 0x1 class 'ConsoleWindowClass' title 'taskkill' pid 12"
        self.assertEqual(watched([{}, {1: CONSOLE}, {1: CONSOLE}, {}, {1: CONSOLE}], pl.window_lines), [line, line])

    def test_looks_without_an_answer_are_said_once_and_make_nothing_new(self):
        running = {("taskkill.exe", "12")}
        self.assertEqual(watched([running, None, None, running], pl.program_lines),
                         [pl.NO_ANSWER, "tasklist answers again"])
        # A first look without an answer is said by the caller.
        self.assertEqual(watched([None, None, running, running], pl.program_lines), ["tasklist answers again"])

    def test_a_tasklist_that_fails_hangs_or_is_not_there_is_no_answer(self):
        with mock.patch.object(pl.subprocess, "run", return_value=mock.Mock(returncode=1, stdout="")):
            self.assertIsNone(pl.running_console_programs())
        for error in (FileNotFoundError(), pl.subprocess.TimeoutExpired("tasklist", 10)):
            with self.subTest(error=error), mock.patch.object(pl.subprocess, "run", side_effect=error) as run:
                self.assertIsNone(pl.running_console_programs())
                self.assertEqual(run.call_args.kwargs["timeout"], pl.TASKLIST_TIMEOUT_S)


class RunTests(unittest.TestCase):
    def test_a_first_look_without_an_answer_is_said_after_the_start(self):
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "popups.log"
            with mock.patch.object(pl, "Desktop"), mock.patch.object(pl, "os", SimpleNamespace(name="nt")), \
                    mock.patch.object(pl, "running_console_programs", return_value=None), \
                    contextlib.redirect_stdout(io.StringIO()):
                pl.Desktop.return_value.visible_windows.return_value = {}
                self.assertEqual(pl.main(["0", str(log)]), 0)
            lines = [line.split("  ", 1)[1] for line in log.read_text(encoding="utf-8").splitlines()]
        self.assertEqual(lines[1:], [pl.NO_ANSWER, "end"])

    def test_what_starts_after_the_start_line_is_logged(self):
        """The first look at both is over before `start` is written."""
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "run" / "popups.log"

            class FakeDesktop:
                def visible_windows(self):
                    return {1: CONSOLE} if log.stat().st_size else {}

            def programs():
                return {("taskkill.exe", "12")} if log.stat().st_size else set()

            system = SimpleNamespace(name="nt")
            with mock.patch.object(pl, "Desktop", FakeDesktop), mock.patch.object(pl, "os", system), \
                    mock.patch.object(pl, "running_console_programs", programs), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(pl.main(["0.5", str(log)]), 0)
            lines = [line.split("  ", 1)[1] for line in log.read_text(encoding="utf-8").splitlines()]
        self.assertEqual(lines[0], "start: 0 windows and 0 console programs are there already")
        self.assertEqual([line.split(" 0x1")[0] for line in sorted(lines[1:-1])],
                         ["NEW PROCESS taskkill.exe pid 12", "NEW WINDOW"])
        self.assertEqual(lines[-1], "end")


if __name__ == "__main__":
    unittest.main()
