import contextlib
import io
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

import mouse_guard as mg
from mouse_guard import GameWindow, Rect

SCREEN = Rect(-1920, 0, 2560, 1440)
GAME_WINDOW = Rect(640, 360, 1920, 1080)
GAME_AREA = Rect(643, 386, 1917, 1077)
WINDOW = GameWindow(42, GAME_WINDOW, GAME_AREA)
ELSEWHERE = Rect(0, 0, 500, 500)
MOUSE = (6, 10, 1, 10)


class FakeSystem:
    """A PC whose mouse area, games and settings a test sets."""

    def __init__(self, clip=SCREEN, games=()):
        self.area, self.games = clip, list(games)
        self.settings, self.at = MOUSE, (10, 10)
        self.done = []
        self.locks_again = 0
        self.own = ("Default", True)
        self.front = None

    def own_desktop(self):
        return self.own

    def clip(self):
        return self.area

    def screen(self):
        return SCREEN

    def front_window(self):
        return self.front

    def free_mouse(self):
        self.done.append("free")
        if self.locks_again and self.games:
            self.locks_again -= 1
        else:
            self.area = SCREEN

    def pointer(self):
        return self.at

    def mouse_settings(self):
        return self.settings

    def set_mouse_settings(self, settings):
        self.done.append("settings")
        self.settings = settings

    def game_windows(self):
        return list(self.games)

    def end_game(self, pid):
        self.done.append(f"end {pid}")
        self.games = [g for g in self.games if g.pid != pid]
        return "gone"


class GuardCase(unittest.TestCase):
    def verdict_once_gone(self, guard):
        """The verdict after the test's games have ended."""
        guard.system.games = []
        guard.look_for_games()
        return guard.verdict()

    def guard(self, system, strict=False):
        self.lines = []
        guard = mg.Guard(system, self.lines.append, strict)
        guard.look_for_games()
        return guard


class NarrowsTests(unittest.TestCase):
    def test_the_whole_desktop_with_a_second_screen_on_the_left_is_free(self):
        self.assertFalse(mg.narrows(SCREEN, SCREEN))

    def test_a_missing_strip_on_any_side_is_a_lock(self):
        for side in Rect._fields:
            inwards = 5 if side in ("left", "top") else -5
            clip = SCREEN._replace(**{side: getattr(SCREEN, side) + inwards})
            self.assertTrue(mg.narrows(clip, SCREEN), side)


class RefuseTests(unittest.TestCase):
    def test_the_users_own_desktops_are_never_a_tests(self):
        for name in ("Default", "default", "Winlogon", "", " "):
            self.assertIsNotNone(mg.refuse_desktop(name, "Default"), name)

    def test_a_guard_on_the_hidden_desktop_is_refused(self):
        self.assertIn("in use", mg.refuse_desktop("dod-r2", "dod-r2"))

    def test_a_desktop_of_the_tests_own_is_fine(self):
        self.assertIsNone(mg.refuse_desktop("dod-r2", "Default"))

    def test_a_guard_off_the_desktop_in_use_does_not_start(self):
        system = FakeSystem()
        system.own = ("another", False)
        with self.assertRaises(mg.Refused):
            mg.start(system, "dod-r2", strict=False)

    def test_a_mouse_locked_before_the_test_stops_only_a_strict_start(self):
        system = FakeSystem(clip=ELSEWHERE)
        mg.start(system, "dod-r2", strict=False)
        with self.assertRaises(mg.Refused):
            mg.start(system, "dod-r2", strict=True)


class LockTests(GuardCase):
    def test_a_lock_in_the_tests_window_is_freed_and_its_game_ended(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area = GAME_AREA
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])
        self.assertEqual(guard.verdict()[0], mg.TOOK_THE_MOUSE)

    def test_a_game_that_locks_it_again_before_it_ends_does_not_keep_it(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area, system.locks_again = GAME_AREA, 1
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42", "free"])
        self.assertEqual(system.area, SCREEN)

    def test_a_lock_left_by_a_game_that_is_gone_by_the_next_look_is_freed(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area, system.games = GAME_AREA, []
        guard.sample()
        self.assertEqual(system.done, ["free"])
        self.assertEqual(guard.verdict()[0], mg.TOOK_THE_MOUSE)

    def test_the_users_own_lock_is_left_alone_and_logged_once(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area = ELSEWHERE
        guard.sample()
        guard.sample()
        self.assertEqual(system.done, [])
        self.assertEqual(sum("left alone" in line for line in self.lines), 1)
        code, line = self.verdict_once_gone(guard)
        self.assertEqual(code, mg.OK)
        self.assertIn("left alone: 1", line)

    def test_the_users_lock_in_the_place_of_a_game_long_gone_is_left_alone(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.games = []
        guard.look_for_games()
        guard.look_for_games()
        system.area = GAME_AREA
        guard.sample()
        self.assertEqual(system.done, [])

    def test_in_a_strict_watch_every_lock_is_the_tests(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system, strict=True)
        system.area = ELSEWHERE
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])

    def test_a_moment_without_an_answer_changes_nothing(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system, strict=True)
        system.area = None
        guard.sample()
        system.area = SCREEN
        guard.sample()
        self.assertEqual((system.done, self.verdict_once_gone(guard)[0]), ([], mg.OK))

    def test_a_watch_that_never_got_an_answer_proves_nothing(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area = None
        guard.sample()
        self.assertEqual(self.verdict_once_gone(guard)[0], mg.CANNOT_TELL)

    def test_a_watch_that_ends_with_the_game_still_up_proves_nothing(self):
        guard = self.guard(FakeSystem(games=[WINDOW]))
        guard.sample()
        code, line = guard.verdict()
        self.assertEqual(code, mg.CANNOT_TELL)
        self.assertIn("still up", line)

    def test_a_small_lock_of_the_users_inside_the_hidden_window_is_left_alone(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area = Rect(900, 500, 1000, 520)
        guard.sample()
        self.assertEqual(system.done, [])

    def test_the_users_game_in_the_same_place_is_left_alone(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area, system.front = GAME_AREA, WINDOW._replace(pid=7)
        guard.sample()
        self.assertEqual(system.done, [])

    def test_the_users_lock_outlives_the_switch_away_from_their_game(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area, system.front = GAME_AREA, WINDOW._replace(pid=7)
        guard.sample()
        system.front = None
        for _ in range(mg.STAYS_THEIRS):
            guard.sample()
        self.assertEqual(system.done, [])
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])

    def test_a_full_screen_window_in_front_does_not_excuse_a_lock_at_its_centre(self):
        around = Rect(0, 0, 2560, 1440)
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.area, system.front = Rect(1279, 719, 1281, 721), GameWindow(7, around, around)
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])

    def test_only_the_game_that_locked_it_is_ended(self):
        other = GameWindow(43, Rect(0, 0, 640, 480), Rect(3, 26, 637, 477))
        system = FakeSystem(games=[WINDOW, other])
        guard = self.guard(system)
        system.area = GAME_AREA
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])


class LocksLikeTests(unittest.TestCase):
    def test_the_inside_of_the_window_the_whole_of_it_and_its_centre_count(self):
        for clip in (GAME_AREA, GAME_WINDOW, Rect(1279, 730, 1281, 732), Rect(1279, 719, 1281, 721)):
            self.assertTrue(mg.locks_like(WINDOW, clip, SCREEN), clip)

    def test_a_small_box_off_the_centre_does_not(self):
        self.assertFalse(mg.locks_like(WINDOW, Rect(1200, 730, 1202, 732), SCREEN))

    def test_a_window_partly_off_the_screen_locks_what_is_left_of_it(self):
        off = GameWindow(42, Rect(2000, 0, 3000, 500), Rect(2003, 26, 2997, 497))
        self.assertTrue(mg.locks_like(off, Rect(2003, 26, 2560, 497), SCREEN))


class OpenFailureTests(unittest.TestCase):
    def test_only_an_unknown_process_is_gone(self):
        self.assertEqual(mg.open_failure(87), "already gone")
        self.assertIn("refused (5)", mg.open_failure(5))


class SettingsTests(GuardCase):
    def test_a_strict_watch_puts_a_changed_acceleration_back(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system, strict=True)
        system.settings = (0, 0, 1, 10)
        guard.sample()
        self.assertEqual(system.done, ["end 42", "settings"])
        self.assertEqual(system.settings, MOUSE)
        self.assertEqual(guard.verdict()[0], mg.TOOK_THE_MOUSE)

    def test_the_user_may_change_it_while_the_watch_is_not_strict(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system)
        system.settings = (0, 0, 1, 10)
        guard.sample()
        self.assertEqual((system.done, self.verdict_once_gone(guard)[0]), ([], mg.OK))

    def test_a_moment_without_the_settings_changes_nothing(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system, strict=True)
        system.settings = None
        guard.sample()
        self.assertEqual((system.done, self.verdict_once_gone(guard)[0]), ([], mg.OK))

    def test_a_strict_watch_needs_the_settings_to_start(self):
        system = FakeSystem()
        system.settings = None
        mg.start(system, "dod-r2", strict=False)
        with self.assertRaises(mg.Refused):
            mg.start(system, "dod-r2", strict=True)

    def test_a_moved_pointer_is_told_but_is_no_failure(self):
        system = FakeSystem(games=[WINDOW])
        guard = self.guard(system, strict=True)
        system.at = (11, 10)
        guard.sample()
        code, line = self.verdict_once_gone(guard)
        self.assertEqual(code, mg.OK)
        self.assertIn("moves of the pointer: 1", line)


class WatchTests(GuardCase):
    def run_watch(self, games_at, after_s=60, limit_s=600):
        """Runs a watch on a clock that only sleeping moves. `games_at(t)` says which games
        there are at second `t`. Returns (guard, seconds it ran, samples, longest gap)."""
        now = [0.0]
        system = FakeSystem()
        system.game_windows = lambda: games_at(now[0])
        guard = self.guard(system)

        def sleep(seconds):
            now[0] += max(seconds, 0.001)

        samples, longest = mg.watch(guard, after_s, limit_s, lambda: now[0], sleep)
        return guard, now[0], samples, longest

    def test_it_goes_on_for_a_minute_after_the_game_has_gone(self):
        game = [WINDOW]
        guard, ran, samples, longest = self.run_watch(lambda t: game if 5 <= t < 30 else [])
        self.assertAlmostEqual(ran, 90, delta=1)
        self.assertAlmostEqual(samples, ran / mg.SAMPLE_S, delta=5)
        self.assertAlmostEqual(longest, mg.SAMPLE_S, delta=0.001)
        self.assertEqual(guard.verdict()[0], mg.OK)

    def test_a_second_game_within_that_minute_is_watched_too(self):
        first, second = [WINDOW], [WINDOW._replace(pid=43)]
        _, ran, _, _ = self.run_watch(lambda t: first if t < 10 else second if 50 <= t < 70 else [])
        self.assertAlmostEqual(ran, 130, delta=1)

    def test_a_watch_that_saw_no_game_proves_nothing(self):
        guard, ran, _, _ = self.run_watch(lambda t: [], limit_s=20)
        self.assertAlmostEqual(ran, 20, delta=1)
        self.assertEqual(guard.verdict()[0], mg.CANNOT_TELL)

    def report(self, system):
        args = SimpleNamespace(desktop="dod-r2", strict=False, after=60, minutes=1)
        with contextlib.redirect_stdout(io.StringIO()):
            return mg.report(system, [].append, args)

    def test_a_watch_that_breaks_is_no_verdict(self):
        system = FakeSystem()
        system.game_windows = lambda: 1 / 0
        code, line = self.report(system)
        self.assertEqual(code, mg.CANNOT_TELL)
        self.assertIn("ZeroDivisionError", line)

    def test_a_guard_that_cannot_be_set_up_is_no_verdict(self):
        with mock.patch.object(mg, "guarded", side_effect=OSError("no user32")), \
                mock.patch.object(mg.os, "name", "nt"), \
                mock.patch.object(mg, "Path", str), \
                contextlib.redirect_stdout(io.StringIO()) as said:
            code = mg.main(["--desktop", "dod-r2", "--log", "mouse.log"])
        self.assertEqual(code, mg.CANNOT_TELL)
        self.assertIn("BROKE OFF: OSError: no user32", said.getvalue())

    def test_a_guard_whose_log_cannot_be_opened_does_not_start(self):
        with tempfile.TemporaryDirectory() as folder, \
                mock.patch.object(mg, "Windows", return_value=FakeSystem()), \
                self.assertRaises(OSError):
            # A folder is no log file.
            mg.guarded(SimpleNamespace(desktop="dod-r2", strict=False, log=mg.Path(folder)))

    def test_a_full_disk_does_not_keep_the_mouse_locked(self):
        system = FakeSystem(games=[WINDOW])
        with contextlib.redirect_stdout(io.StringIO()) as said:
            guard = mg.Guard(system, mg.never_failing(mock.Mock(side_effect=OSError("disk full"))))
            guard.look_for_games()
            system.area = GAME_AREA
            guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])
        self.assertEqual(guard.verdict()[0], mg.TOOK_THE_MOUSE)
        self.assertIn("disk full", said.getvalue())

    def test_a_disk_that_fills_up_during_the_watch_does_not_either(self):
        system = FakeSystem(games=[WINDOW], clip=GAME_AREA)
        log = mock.Mock(side_effect=[None] + [OSError("disk full")] * 50)
        args = SimpleNamespace(desktop="dod-r2", strict=False, after=0, minutes=1, log=mock.MagicMock())
        with mock.patch.object(mg, "Windows", return_value=system), \
                mock.patch.object(mg, "log_to", return_value=log), \
                contextlib.redirect_stdout(io.StringIO()) as said:
            code, line = mg.guarded(args)
        self.assertEqual(system.done, ["free", "end 42"])
        self.assertEqual(code, mg.TOOK_THE_MOUSE)
        self.assertIn(f"disk full): {line}", said.getvalue())

    def test_a_watch_that_breaks_after_a_lock_still_says_so(self):
        system = FakeSystem(games=[WINDOW], clip=GAME_AREA)
        system.end_game = lambda pid: 1 / 0
        self.assertEqual(self.report(system)[0], mg.TOOK_THE_MOUSE)


if __name__ == "__main__":
    unittest.main()
