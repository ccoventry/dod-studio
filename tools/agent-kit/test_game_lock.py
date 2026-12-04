import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

import game_lock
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

    def test_a_ticket_at_exactly_3_minutes_still_counts_and_at_181_s_does_not(self):
        self.assertEqual(decide_queue({"x": t(1, 820)}, "me", 1000)[0], "x")
        self.assertIsNone(decide_queue({"x": t(1, 819)}, "me", 1000)[0])

    def test_a_ticket_stamped_in_the_future_is_dropped_not_ahead(self):
        ahead, tickets = decide_queue({"ghost": t(1, 5000)}, "me", 1000)
        self.assertIsNone(ahead)
        self.assertNotIn("ghost", tickets)


class CommitTests(unittest.TestCase):
    def test_a_game_seen_before_or_after_taking_the_lock_is_busy(self):
        self.assertEqual(decide_commit(False, True)[0], BUSY)
        self.assertEqual(decide_commit(True, False)[0], BUSY)

    def test_no_game_either_time_is_ok(self):
        self.assertEqual(decide_commit(False, False)[0], OK)


class ParserAndStatusTests(unittest.TestCase):
    def test_tasklist_lists_hl_exe(self):
        self.assertTrue(game_lock.tasklist_says_running('"hl.exe","123","Console","1","90,000 K"\n', 0))

    def test_tasklist_saying_no_tasks_is_no_game(self):
        self.assertFalse(game_lock.tasklist_says_running("INFO: No tasks are running which match the specified criteria.\n", 0))

    def test_a_failing_or_silent_tasklist_counts_as_a_game_running(self):
        self.assertTrue(game_lock.tasklist_says_running("", 0))
        self.assertTrue(game_lock.tasklist_says_running("INFO: No tasks are running\n", 1))

    def test_queue_lines_are_oldest_first_and_mark_the_idle(self):
        lines = game_lock.queue_lines({"b": t(200, 990), "a": t(100, 800), "old": t(0, -5000)}, 1000)
        self.assertEqual(len(lines), 2)
        self.assertIn("1: a", lines[0])
        self.assertIn("not counted", lines[0])
        self.assertIn("2: b", lines[1])
        self.assertNotIn("not counted", lines[1])


class QueueFileTests(unittest.TestCase):
    def test_a_ticket_with_a_non_finite_time_is_ignored(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.queue_file(lock).write_text('{"x": {"first": Infinity, "last": 1}, "y": {"first": 1, "last": 2}}', encoding="utf-8")
            self.assertEqual(list(game_lock.read_queue(lock)), ["y"])

    def test_a_failing_replace_is_retried_then_given_up_without_raising_or_leaving_a_tmp_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            with mock.patch.object(game_lock.os, "replace", side_effect=PermissionError("busy")), \
                    mock.patch.object(game_lock.time, "sleep"):
                self.assertFalse(game_lock.write_queue(lock, {"a": t(1)}))
            self.assertEqual(list(Path(tmp).iterdir()), [])

    def test_a_replace_that_works_on_the_second_try_is_written(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            real = game_lock.os.replace
            calls = []

            def flaky(src, dst):
                calls.append(src)
                if len(calls) == 1:
                    raise PermissionError("busy")
                real(src, dst)

            with mock.patch.object(game_lock.os, "replace", side_effect=flaky), \
                    mock.patch.object(game_lock.time, "sleep"):
                self.assertTrue(game_lock.write_queue(lock, {"a": t(1)}))
            self.assertEqual(game_lock.read_queue(lock), {"a": t(1)})

    def test_a_queue_read_that_fails_once_still_returns_the_tickets(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.write_queue(lock, {"a": t(1)})
            real = Path.read_text
            calls = []

            def flaky(self, *args, **kwargs):
                calls.append(1)
                if len(calls) == 1:
                    raise PermissionError("busy")
                return real(self, *args, **kwargs)

            with mock.patch.object(Path, "read_text", flaky), mock.patch.object(game_lock.time, "sleep"):
                self.assertEqual(game_lock.read_queue(lock), {"a": t(1)})

    def test_an_unreadable_queue_is_none_not_empty(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.queue_file(lock).write_text("{}", encoding="utf-8")
            with mock.patch.object(Path, "read_text", side_effect=PermissionError("busy")), \
                    mock.patch.object(game_lock.time, "sleep"):
                self.assertIsNone(game_lock.read_queue(lock))


class TryAcquireTests(unittest.TestCase):
    def run_try(self, lock, owner, hl=(False,), now=1000.0, account=None, sleep=None):
        patches = (
            mock.patch.object(game_lock, "hl_running", side_effect=list(hl) + [hl[-1]] * 4),
            mock.patch.object(game_lock, "account_problem", return_value=account),
            mock.patch.object(game_lock.time, "sleep", side_effect=sleep),
            mock.patch.object(game_lock.time, "time", return_value=now),
        )
        with patches[0], patches[1], patches[2] as slept, patches[3]:
            code = game_lock.try_acquire(lock, owner)[0]
        self.slept = slept
        return code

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

    def test_taking_the_lock_waits_the_settle_time_between_the_two_checks(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.run_try(Path(tmp) / "game.lock", "a"), OK)
            self.slept.assert_called_once_with(game_lock.SETTLE_S)

    def test_a_game_that_starts_right_after_the_first_check_rolls_the_lock_back(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.assertEqual(self.run_try(lock, "a", hl=(False, False, True)), BUSY)
            self.assertIsNone(game_lock.read_holder(lock))

    def test_a_holder_re_acquiring_while_a_game_starts_is_busy_and_keeps_its_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a")
            self.assertEqual(self.run_try(lock, "a", hl=(False, False, True)), BUSY)
            self.assertEqual(game_lock.read_holder(lock), "a")

    def test_the_holder_skips_the_queue_when_it_re_acquires(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a")
            game_lock.write_queue(lock, {"w": t(1, 990)})
            self.assertEqual(self.run_try(lock, "a", now=1000), OK)

    def test_an_interrupt_while_settling_removes_the_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            with self.assertRaises(KeyboardInterrupt):
                self.run_try(lock, "a", sleep=KeyboardInterrupt)
            self.assertIsNone(game_lock.read_holder(lock))

    def test_the_rollback_leaves_another_owners_lock_alone(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"

            def swap(_seconds):
                lock.write_text("other", encoding="utf-8")

            self.assertEqual(self.run_try(lock, "a", hl=(False, False, True), sleep=swap), BUSY)
            self.assertEqual(game_lock.read_holder(lock), "other")

    def test_a_failing_queue_write_never_turns_ok_into_an_exception(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            with mock.patch.object(game_lock.os, "replace", side_effect=PermissionError("busy")):
                self.assertEqual(self.run_try(lock, "a", sleep=None), OK)
                self.assertEqual(game_lock.read_holder(lock), "a")
                self.assertEqual(self.run_try(lock, "b", hl=(True,)), BUSY)

    def test_an_unreadable_queue_is_busy_and_is_not_written_back_empty(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.write_queue(lock, {"early": t(1, 990)})
            with mock.patch.object(game_lock, "read_queue", return_value=None):
                self.assertEqual(self.run_try(lock, "late"), BUSY)
            self.assertEqual(list(game_lock.read_queue(lock)), ["early"])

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


class StuckLockTests(unittest.TestCase):
    def test_a_busy_message_gives_the_lock_age_and_the_release_command(self):
        code, message = decide_acquire("play-through-1", "x", False, None, lock_age_s=125)
        self.assertEqual(code, BUSY)
        self.assertIn("125 s", message)
        self.assertIn("game_lock.py release play-through-1", message)

    def test_a_lock_whose_pid_is_gone_and_no_game_runs_is_stale(self):
        self.assertTrue(game_lock.lock_is_stale("a", 5, False, False, age_s=61))

    def test_a_dead_pid_lock_is_not_stale_until_it_is_60_s_old(self):
        self.assertFalse(game_lock.lock_is_stale("a", 5, False, False, age_s=10))
        self.assertFalse(game_lock.lock_is_stale("a", 5, False, False, age_s=59))
        self.assertTrue(game_lock.lock_is_stale("a", 5, False, False, age_s=60))
        self.assertFalse(game_lock.lock_is_stale("a", 5, False, False))

    def test_a_live_pid_a_running_game_or_no_pid_keeps_the_lock(self):
        self.assertFalse(game_lock.lock_is_stale("a", 5, True, False, age_s=600))
        self.assertFalse(game_lock.lock_is_stale("a", 5, False, True, age_s=600))
        self.assertFalse(game_lock.lock_is_stale("a", 5, False, "tasklist failed (exit 1)", age_s=600))
        self.assertFalse(game_lock.lock_is_stale("a", None, False, False, age_s=600))

    def test_the_pid_goes_on_the_second_line_only_when_given(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a", 4242)
            self.assertEqual((game_lock.read_holder(lock), game_lock.read_pid(lock)), ("a", 4242))
            lock.unlink()
            game_lock.take_lock(lock, "a")
            self.assertIsNone(game_lock.read_pid(lock))

    def acquire_with(self, lock, owner, pid_is_alive, hl=False):
        with mock.patch.object(game_lock, "hl_running", return_value=hl), \
                mock.patch.object(game_lock, "account_problem", return_value=None), \
                mock.patch.object(game_lock, "pid_alive", return_value=pid_is_alive), \
                mock.patch.object(game_lock.time, "sleep"):
            return game_lock.try_acquire(lock, owner)[0]

    def test_the_pid_a_caller_passes_reaches_the_lock_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            with (
                mock.patch.object(game_lock, "hl_running", return_value=False),
                mock.patch.object(game_lock, "account_problem", return_value=None),
                mock.patch.object(game_lock, "pid_alive", return_value=True),
                mock.patch.object(game_lock.time, "sleep"),
            ):
                self.assertEqual(game_lock.try_acquire(lock, "a", 4242)[0], OK)
            self.assertEqual(game_lock.read_pid(lock), 4242)

    def old_lock(self, lock, age_s, owner="play-through-1", pid=99):
        game_lock.take_lock(lock, owner, pid)
        os.utime(lock, (time.time() - age_s, time.time() - age_s))

    def test_a_lock_left_by_a_dead_process_is_taken_over_once_it_is_61_s_old(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.old_lock(lock, 61)
            self.assertEqual(self.acquire_with(lock, "play-through-2", False), OK)
            self.assertEqual(game_lock.read_holder(lock), "play-through-2")

    def test_a_dead_pid_lock_10_s_old_stays_held_while_its_game_may_be_starting(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.old_lock(lock, 10)
            self.assertEqual(self.acquire_with(lock, "play-through-2", False), BUSY)
            self.assertEqual(game_lock.read_holder(lock), "play-through-1")

    def test_a_lock_held_by_a_live_process_or_with_a_game_running_stays_busy(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.old_lock(lock, 600)
            self.assertEqual(self.acquire_with(lock, "x", True), BUSY)
            self.assertEqual(self.acquire_with(lock, "x", False, hl=True), BUSY)
            self.assertEqual(game_lock.read_holder(lock), "play-through-1")

    def test_a_lock_another_agent_took_during_the_check_is_not_deleted(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.old_lock(lock, 600)

            def swap(pid, start=None):
                lock.write_text("other\n123", encoding="utf-8")
                return False

            with mock.patch.object(game_lock, "pid_alive", side_effect=swap):
                holder = game_lock.clear_stale_lock(lock, False)
            self.assertEqual(holder, "other")
            self.assertEqual(game_lock.read_holder(lock), "other")

    def test_a_pid_that_is_not_running_is_refused_and_writes_no_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            with mock.patch.object(game_lock, "pid_alive", return_value=False):
                code, message = game_lock.try_acquire(lock, "a", 99999)
            self.assertEqual(code, REFUSED)
            self.assertIn("not a running process", message)
            self.assertFalse(lock.exists())

    def test_the_cli_rejects_a_pid_of_zero_or_less(self):
        for bad in ("0", "-5"):
            with self.assertRaises(SystemExit):
                game_lock.main(["acquire", "a", "--pid", bad])

    def cli_acquire(self, lock, *extra):
        with (
            mock.patch.object(game_lock, "hl_running", return_value=False),
            mock.patch.object(game_lock, "account_problem", return_value=None),
            mock.patch.object(game_lock, "pid_alive", return_value=True),
            mock.patch.object(game_lock.time, "sleep"),
            mock.patch("builtins.print"),
        ):
            return game_lock.main(["--lock", str(lock), "acquire", "a", *extra])

    def test_the_cli_without_pid_writes_a_one_line_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.assertEqual(self.cli_acquire(lock), OK)
            self.assertEqual(lock.read_text(encoding="utf-8").strip().splitlines(), ["a"])

    def test_the_cli_with_pid_records_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            self.assertEqual(self.cli_acquire(lock, "--pid", "4242"), OK)
            self.assertEqual(game_lock.read_pid(lock), 4242)

    def test_status_lines_give_the_pid_and_whether_it_lives(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a", 4242)
            with mock.patch.object(game_lock, "pid_alive", return_value=False):
                self.assertIn("pid=4242 (gone)", game_lock.lock_lines(lock)[0])
            with mock.patch.object(game_lock, "pid_alive", return_value=True):
                self.assertIn("pid=4242 (alive)", game_lock.lock_lines(lock)[0])


@unittest.skipUnless(sys.platform == "win32", "pid_alive reads Windows process handles")
class PidAliveTests(unittest.TestCase):
    def test_this_process_is_alive(self):
        self.assertTrue(game_lock.pid_alive(os.getpid()))

    def test_an_exited_process_is_gone(self):
        done = subprocess.Popen([sys.executable, "-I", "-c", "pass"])
        done.wait()
        self.assertFalse(game_lock.pid_alive(done.pid))

    def test_a_live_pid_with_another_start_time_is_a_reused_pid_and_not_alive(self):
        child = subprocess.Popen([sys.executable, "-I", "-c", "import time; time.sleep(30)"])
        try:
            start = game_lock.process_start(child.pid)
            self.assertIsNotNone(start)
            self.assertTrue(game_lock.pid_alive(child.pid, start))
            self.assertFalse(game_lock.pid_alive(child.pid, start + 10 ** 7))  # the pid was reused
        finally:
            child.kill()
            child.wait()

    def test_a_pid_beyond_32_bits_or_not_positive_never_raises_and_counts_as_alive(self):
        self.assertTrue(game_lock.pid_alive(2 ** 40))
        self.assertTrue(game_lock.pid_alive(0))

    def test_a_failure_other_than_no_such_process_counts_as_alive(self):
        for error, alive in ((5, True), (8, True), (87, False)):
            with mock.patch("ctypes.get_last_error", return_value=error), \
                    mock.patch("ctypes.WinDLL") as dll:
                dll.return_value.OpenProcess.return_value = None
                self.assertEqual(game_lock.pid_alive(4242), alive, error)

    def test_a_nameless_lock_file_is_cleared_by_release_force_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            lock.write_text("", encoding="utf-8")
            with mock.patch.object(game_lock, "hl_running", return_value=False):
                self.assertEqual(game_lock.release(lock, "x")[0], BUSY)
                self.assertTrue(lock.exists())
                self.assertEqual(game_lock.release(lock, "x", force=True)[0], OK)
            self.assertFalse(lock.exists())


class TasklistFailureTests(unittest.TestCase):
    def test_a_failing_tasklist_says_so_in_the_busy_message(self):
        failed = mock.Mock(stdout="", returncode=1)
        with tempfile.TemporaryDirectory() as tmp, \
                mock.patch.object(game_lock.subprocess, "run", return_value=failed), \
                mock.patch.object(game_lock, "account_problem", return_value=None):
            code, message = game_lock.try_acquire(Path(tmp) / "game.lock", "a")
        self.assertEqual(code, BUSY)
        self.assertIn("tasklist failed (exit 1)", message)
        self.assertNotIn("maybe the user's", message)

    def test_tasklist_that_cannot_start_is_reported_not_raised(self):
        with mock.patch.object(game_lock.subprocess, "run", side_effect=FileNotFoundError("tasklist")):
            self.assertIn("tasklist could not run", game_lock.hl_running())

    def test_release_and_commit_name_the_tasklist_failure(self):
        self.assertIn("tasklist failed", decide_release("a", "a", "tasklist failed (exit 1)", False)[1])
        self.assertIn("tasklist failed", decide_commit(False, "tasklist failed (exit 1)")[1])


class LockRemovalTests(unittest.TestCase):
    def flaky_unlink(self, fails):
        real = Path.unlink
        count = []

        def unlink(path, *args, **kwargs):
            count.append(1)
            if len(count) <= fails:
                raise PermissionError("in use")
            return real(path, *args, **kwargs)

        return unlink

    def test_remove_lock_retries_a_busy_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            lock.write_text("a", encoding="utf-8")
            with mock.patch.object(Path, "unlink", self.flaky_unlink(1)), mock.patch.object(game_lock.time, "sleep"):
                self.assertTrue(game_lock.remove_lock(lock))
            self.assertFalse(lock.exists())

    def test_remove_lock_gives_up_without_raising(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            lock.write_text("a", encoding="utf-8")
            with mock.patch.object(Path, "unlink", self.flaky_unlink(99)), mock.patch.object(game_lock.time, "sleep"):
                self.assertFalse(game_lock.remove_lock(lock))

    def test_release_that_cannot_delete_the_lock_is_busy_not_a_traceback(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a")
            with mock.patch.object(game_lock, "hl_running", return_value=False), \
                    mock.patch.object(Path, "unlink", self.flaky_unlink(99)), mock.patch.object(game_lock.time, "sleep"):
                self.assertEqual(game_lock.release(lock, "a")[0], BUSY)

    def test_release_removes_the_owners_ticket(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a")
            game_lock.write_queue(lock, {"a": t(1, 990), "b": t(2, 990)})
            with mock.patch.object(game_lock, "hl_running", return_value=False):
                self.assertEqual(game_lock.release(lock, "a")[0], OK)
            self.assertEqual(list(game_lock.read_queue(lock)), ["b"])


class CommitEdgeTests(unittest.TestCase):
    def commit(self, lock, owner, took, sleep=None):
        with mock.patch.object(game_lock, "hl_running", return_value=False), \
                mock.patch.object(game_lock.time, "sleep", side_effect=sleep):
            return game_lock.commit_lock(lock, owner, took)[0]

    def test_ok_is_not_returned_when_the_lock_was_taken_from_under_you(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a")

            def swap(_seconds):
                lock.write_text("other", encoding="utf-8")

            self.assertEqual(self.commit(lock, "a", True, sleep=swap), BUSY)
            self.assertEqual(game_lock.read_holder(lock), "other")

    def test_an_interrupt_during_the_ticket_clean_up_removes_the_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a")
            with mock.patch.object(game_lock, "read_queue", side_effect=KeyboardInterrupt), \
                    self.assertRaises(KeyboardInterrupt):
                self.commit(lock, "a", True)
            self.assertFalse(lock.exists())

    def test_the_ticket_goes_with_a_confirmed_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "game.lock"
            game_lock.take_lock(lock, "a")
            game_lock.write_queue(lock, {"a": t(1, 990)})
            self.assertEqual(self.commit(lock, "a", True), OK)
            self.assertEqual(game_lock.read_queue(lock), {})

    def test_a_clock_one_second_back_keeps_the_ticket_ahead(self):
        self.assertEqual(decide_queue({"early": t(1, 1001)}, "late", 1000)[0], "early")

    def test_a_future_ticket_is_not_listed_by_status(self):
        self.assertEqual(game_lock.queue_lines({"ghost": t(1, 9999)}, 1000), [])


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
