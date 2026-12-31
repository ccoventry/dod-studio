import threading
import time
import unittest
from unittest import mock

import hidden_desktop as hd


USERS_DESKTOP, HIDDEN_DESKTOP = 7, 8
PID = 42


class FakeWin32:
    """A PC whose program shows its windows on the user's desktop from the look `shows_at` on, and
    ends by itself after `lives` looks."""

    def __init__(self, shows_at=None, lives=5):
        self.kernel = self
        self.looks, self.shows_at, self.lives = 0, shows_at, lives
        self.waits = []

    def WaitForSingleObject(self, _process, timeout):
        self.waits.append(timeout)
        return 0 if self.looks >= self.lives else 258

    def windows_of(self, desktop, pid):
        assert pid == PID, pid
        self.looks += 1
        return [1] if desktop == USERS_DESKTOP and self.looks == self.shows_at else []


def program_on(win):
    """A Program that was started on `win`, not yet watched."""
    program = hd.Program.__new__(hd.Program)
    program.win, program.shown, program.pid, program.process = win, False, PID, 9
    program.users_desktop, program.desktop = USERS_DESKTOP, HIDDEN_DESKTOP
    return program


def watched(win):
    """What the watch made of the program: (shown, the commands it ran)."""
    program = program_on(win)
    with mock.patch.object(hd.subprocess, "run") as run, mock.patch.object(hd.time, "sleep"):
        program.watch()
    return program.shown, [call.args[0] for call in run.call_args_list]


class WatchTests(unittest.TestCase):
    def test_a_window_on_the_users_desktop_ends_the_program_and_what_it_started(self):
        self.assertEqual(watched(FakeWin32(shows_at=3)), (True, [["taskkill", "/PID", "42", "/T", "/F"]]))

    def test_a_program_that_stays_hidden_is_left_to_run(self):
        win = FakeWin32()
        self.assertEqual(watched(win), (False, []))
        self.assertEqual(win.looks, win.lives)


class KeptHiddenTests(unittest.TestCase):
    def test_a_program_that_showed_is_gone_before_it_is_said(self):
        program = program_on(FakeWin32(shows_at=1))
        order, asked = [], threading.Event()

        def end(*_args, **_kwargs):
            asked.wait(5)
            order.append("ended")

        program.watcher = threading.Thread(target=program.watch)
        with mock.patch.object(hd.subprocess, "run", end):
            program.watcher.start()
            while not program.shown and program.watcher.is_alive():
                time.sleep(0.001)
            self.assertTrue(program.shown)
            threading.Timer(0.05, asked.set).start()
            order.append(program.kept_hidden())
        self.assertEqual(order, ["ended", False])
        self.assertEqual(program.win.waits[-1], hd.END_WAIT_MS)

    def test_one_that_did_not_show_is_not_waited_for(self):
        program = program_on(FakeWin32())
        self.assertTrue(program.kept_hidden())


class EnvironmentTests(unittest.TestCase):
    def test_the_block_is_sorted_by_name_in_any_case_each_ended_by_a_null(self):
        self.assertEqual(hd.environment_block({"b": "2", "A": "1=x", "C": ""}), "A=1=x\0b=2\0C=\0")


if __name__ == "__main__":
    unittest.main()
