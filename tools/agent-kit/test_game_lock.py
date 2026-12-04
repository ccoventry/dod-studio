import tempfile
import unittest
from pathlib import Path

import game_lock
from unittest import mock

from game_lock import BUSY, OK, REFUSED, decide_acquire, decide_commit, decide_queue, decide_release


class AcquireTests(unittest.TestCase):
    def test_a_free_lock_with_no_game_and_the_right_account_is_taken(self):
        self.assertEqual(decide_acquire(None, "me", False, None)[0], OK)

    def test_the_wrong_steam_account_is_refused_before_anything_else(self):
        code, message = decide_acquire(None, "me", False, "another Steam account is signed in")
        self.assertEqual(code, REFUSED)
        self.assertIn("another Steam account", message)

    def test_another_owner_holding_it_is_busy(self):
        self.assertEqual(decide_acquire("them", "me", False, None)[0], BUSY)

    def test_re_acquiring_while_your_own_game_still_runs_is_busy(self):
        code, message = decide_acquire("me", "me", True, None)
        self.assertEqual(code, BUSY)
        self.assertIn("your own earlier game", message)

    def test_a_game_nobody_holds_is_busy(self):
        self.assertEqual(decide_acquire(None, "me", True, None)[0], BUSY)

    def test_re_acquiring_your_own_lock_with_no_game_is_fine(self):
        self.assertEqual(decide_acquire("me", "me", False, None)[0], OK)


def t(first, last=None):
    return {"first": first, "last": first if last is None else last}


class QueueTests(unittest.TestCase):
    def test_the_first_ask_leaves_a_ticket_and_is_ahead_of_nobody(self):
        ahead, tickets = decide_queue({}, "me", 1000)
        self.assertIsNone(ahead)
        self.assertEqual(tickets["me"], t(1000))

    def test_the_oldest_first_ask_is_ahead_whatever_the_retry_timing(self):
        ahead, _ = decide_queue({"early": t(100, 990)}, "late", 1000)
        self.assertEqual(ahead, "early")
        ahead, _ = decide_queue({"late": t(500, 990), "early": t(100, 900)}, "early", 1000)
        self.assertIsNone(ahead)

    def test_a_retry_keeps_the_first_ask(self):
        _, tickets = decide_queue({"me": t(100, 900)}, "me", 1000)
        self.assertEqual(tickets["me"], {"first": 100, "last": 1000})

    def test_an_owner_silent_for_3_minutes_is_skipped_but_keeps_its_place(self):
        ahead, tickets = decide_queue({"gone": t(100, 1000 - 200)}, "me", 1000)
        self.assertIsNone(ahead)
        self.assertIn("gone", tickets)
        ahead, _ = decide_queue({"gone": t(100, 1000 - 200)}, "gone", 1000)
        self.assertIsNone(ahead)
        ahead, _ = decide_queue({"gone": t(100, 1000 - 200), "me": t(300, 990)}, "gone", 1000)
        self.assertIsNone(ahead)

    def test_a_ticket_idle_for_an_hour_is_dropped(self):
        _, tickets = decide_queue({"old": t(0, 0)}, "me", 4000)
        self.assertNotIn("old", tickets)

    def test_ties_go_to_the_name_that_sorts_first(self):
        ahead, _ = decide_queue({"a": t(100, 1000)}, "b", 1000)
        self.assertEqual(ahead, "a")


class CommitTests(unittest.TestCase):
    def test_a_game_seen_before_or_after_taking_the_lock_is_busy(self):
        self.assertEqual(decide_commit(False, True)[0], BUSY)
        self.assertEqual(decide_commit(True, False)[0], BUSY)

    def test_no_game_either_time_is_ok(self):
        self.assertEqual(decide_commit(False, False)[0], OK)


class TryAcquireTests(unittest.TestCase):
    def run_try(self, lock, owner, hl=(False,), now=1000.0, account=None):
        with mock.patch.object(game_lock, "hl_running", side_effect=list(hl) + [hl[-1]] * 4),                 mock.patch.object(game_lock, "account_problem", return_value=account),                 mock.patch.object(game_lock.time, "sleep"),                 mock.patch.object(game_lock.time, "time", return_value=now):
            return game_lock.try_acquire(lock, owner)[0]

    def test_waiters_get_the_game_in_the_order_they_asked(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.assertEqual(self.run_try(lock, "a", hl=(True,), now=1000), BUSY)
            self.assertEqual(self.run_try(lock, "b", hl=(True,), now=1010), BUSY)
            # game exits; b retries first but a asked first
            self.assertEqual(self.run_try(lock, "b", now=1060), BUSY)
            self.assertIsNone(game_lock.read_holder(lock))
            self.assertEqual(self.run_try(lock, "a", now=1070), OK)
            self.assertEqual(game_lock.read_holder(lock), "a")
            self.assertNotIn("a", game_lock.read_queue(lock))
            self.assertIn("b", game_lock.read_queue(lock))

    def test_a_game_that_starts_right_after_the_first_check_rolls_the_lock_back(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.assertEqual(self.run_try(lock, "a", hl=(False, False, True)), BUSY)
            self.assertIsNone(game_lock.read_holder(lock))

    def test_a_refused_account_leaves_no_ticket(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.assertEqual(self.run_try(lock, "a", account="wrong account"), REFUSED)
            self.assertEqual(game_lock.read_queue(lock), {})

    def test_a_corrupt_queue_file_reads_as_empty(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.queue_file(lock).write_text("{nope", encoding="utf-8")
            self.assertEqual(game_lock.read_queue(lock), {})


class ReleaseTests(unittest.TestCase):
    def test_release_waits_for_the_game_to_exit(self):
        self.assertEqual(decide_release("me", "me", True, False)[0], BUSY)

    def test_force_releases_with_a_game_running(self):
        self.assertEqual(decide_release("me", "me", True, True)[0], OK)

    def test_another_owners_lock_is_never_released(self):
        self.assertEqual(decide_release("them", "me", False, True)[0], BUSY)


class LockFileTests(unittest.TestCase):
    def test_the_lock_file_is_created_once_and_names_its_owner(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "sub" / "game.lock"
            self.assertTrue(game_lock.take_lock(lock, "me"))
            self.assertFalse(game_lock.take_lock(lock, "them"))
            self.assertEqual(game_lock.read_holder(lock), "me")

    def test_the_default_lock_file_is_outside_any_checkout(self):
        path = game_lock.default_lock_file({"LOCALAPPDATA": "X:/appdata"})
        self.assertEqual(path, Path("X:/appdata") / "dod-studio-agents" / "game.lock")

    def test_ds_game_lock_overrides_the_default(self):
        self.assertEqual(game_lock.default_lock_file({"DS_GAME_LOCK": "Y:/l"}), Path("Y:/l"))


if __name__ == "__main__":
    unittest.main()
