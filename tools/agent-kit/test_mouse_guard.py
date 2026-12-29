import unittest

import mouse_guard as mg
from mouse_guard import GameWindow, Rect

SCREEN = Rect(-1920, 0, 2560, 1440)
GAME_WINDOW = Rect(640, 360, 1920, 1080)
GAME_AREA = Rect(643, 386, 1917, 1077)
ELSEWHERE = Rect(0, 0, 500, 500)
MOUSE = (6, 10, 1)


class FakeSystem:
    """A PC whose mouse area, games and settings a test sets."""

    def __init__(self, clip=SCREEN, games=()):
        self.area, self.games = clip, list(games)
        self.settings, self.at = MOUSE, (10, 10)
        self.done = []
        self.locks_again = 0
        self.own = ("Default", True)

    def own_desktop(self):
        return self.own

    def clip(self):
        return self.area

    def screen(self):
        return SCREEN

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
            inwards = 1 if side in ("left", "top") else -1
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
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system)
        system.area = GAME_AREA
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])
        self.assertEqual(guard.verdict()[0], mg.TOOK_THE_MOUSE)

    def test_a_game_that_locks_it_again_before_it_ends_does_not_keep_it(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system)
        system.area, system.locks_again = GAME_AREA, 1
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42", "free"])
        self.assertEqual(system.area, SCREEN)

    def test_a_lock_left_by_a_game_that_is_gone_by_the_next_look_is_freed(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system)
        system.area, system.games = GAME_AREA, []
        guard.sample()
        self.assertEqual(system.done, ["free"])
        self.assertEqual(guard.verdict()[0], mg.TOOK_THE_MOUSE)

    def test_the_users_own_lock_is_left_alone_and_logged_once(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system)
        system.area = ELSEWHERE
        guard.sample()
        guard.sample()
        self.assertEqual(system.done, [])
        self.assertEqual(sum("left alone" in line for line in self.lines), 1)
        self.assertEqual(guard.verdict()[0], mg.OK)

    def test_the_users_lock_in_the_place_of_a_game_long_gone_is_left_alone(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system)
        system.games = []
        guard.look_for_games()
        guard.look_for_games()
        system.area = GAME_AREA
        guard.sample()
        self.assertEqual(system.done, [])

    def test_in_a_strict_watch_every_lock_is_the_tests(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system, strict=True)
        system.area = ELSEWHERE
        guard.sample()
        self.assertEqual(system.done, ["free", "end 42"])

    def test_a_moment_without_an_answer_changes_nothing(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system, strict=True)
        system.area = None
        guard.sample()
        self.assertEqual((system.done, guard.verdict()[0]), ([], mg.OK))


class SettingsTests(GuardCase):
    def test_a_strict_watch_puts_a_changed_acceleration_back(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system, strict=True)
        system.settings = (0, 0, 1)
        guard.sample()
        self.assertEqual(system.done, ["end 42", "settings"])
        self.assertEqual(system.settings, MOUSE)
        self.assertEqual(guard.verdict()[0], mg.TOOK_THE_MOUSE)

    def test_the_user_may_change_it_while_the_watch_is_not_strict(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system)
        system.settings = (0, 0, 1)
        guard.sample()
        self.assertEqual((system.done, guard.verdict()[0]), ([], mg.OK))

    def test_a_moved_pointer_is_told_but_is_no_failure(self):
        system = FakeSystem(games=[GameWindow(42, GAME_WINDOW)])
        guard = self.guard(system, strict=True)
        system.at = (11, 10)
        guard.sample()
        code, line = guard.verdict()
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
        game = [GameWindow(42, GAME_WINDOW)]
        guard, ran, samples, longest = self.run_watch(lambda t: game if 5 <= t < 30 else [])
        self.assertAlmostEqual(ran, 90, delta=1)
        self.assertAlmostEqual(samples, ran / mg.SAMPLE_S, delta=5)
        self.assertAlmostEqual(longest, mg.SAMPLE_S, delta=0.001)
        self.assertEqual(guard.verdict()[0], mg.OK)

    def test_a_second_game_within_that_minute_is_watched_too(self):
        first, second = [GameWindow(42, GAME_WINDOW)], [GameWindow(43, GAME_WINDOW)]
        _, ran, _, _ = self.run_watch(lambda t: first if t < 10 else second if 50 <= t < 70 else [])
        self.assertAlmostEqual(ran, 130, delta=1)

    def test_a_watch_that_saw_no_game_proves_nothing(self):
        guard, ran, _, _ = self.run_watch(lambda t: [], limit_s=20)
        self.assertAlmostEqual(ran, 20, delta=1)
        self.assertEqual(guard.verdict()[0], mg.CANNOT_TELL)


if __name__ == "__main__":
    unittest.main()
