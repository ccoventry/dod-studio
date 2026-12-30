import unittest

import popup_log as pl

CONSOLE = pl.WindowInfo("ConsoleWindowClass", "taskkill", 12)
TASKLIST = '''"System","4","Services","0","144 K"
"WindowsTerminal.exe","900","Console","1","{memory} K"
"taskkill.exe","12","Console","1","5,000 K"

INFO: something else
'''


def watched(looks, lines):
    """The lines logged over `looks`, one answer per look."""
    looks, logged = list(looks), []
    pl.watch(lambda: looks.pop(0), lines, logged.append, lambda: not looks, 0)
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

    def test_a_look_without_an_answer_makes_nothing_new(self):
        running = {("taskkill.exe", "12")}
        self.assertEqual(watched([running, None, running], pl.program_lines), [])
        self.assertEqual(watched([None, running, running], pl.program_lines), [])


if __name__ == "__main__":
    unittest.main()
