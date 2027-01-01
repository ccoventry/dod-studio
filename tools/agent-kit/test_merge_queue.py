import contextlib
import io
import os
import tempfile
import unittest
from pathlib import Path

import merge_queue
import merge_train as mt
from test_merge_train import GREEN, FakeGh, checks_json, pr


class QueueTrainTests(unittest.TestCase):
    """The train against a queue on disk (a temp folder), with `add` called mid-run."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = tmp.name
        self.store = merge_queue.QueueStore(self.folder, pid=lambda: 100, alive=lambda pid: pid == 100)

    def other(self, pid=200):
        """A second process's view of the same folder (process 100 is alive)."""
        return merge_queue.QueueStore(self.folder, pid=lambda: pid, alive=lambda p: p in (100, pid))

    def main(self, argv, prs):
        gh = FakeGh(prs)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = mt.main(argv, store=self.store, gh=gh)
        return gh, code, out.getvalue()

    def train(self, gh):
        return mt.Train(gh, mt.Options(interval_secs=1, timeout_secs=60), out=lambda _line: None)

    def test_a_pr_added_while_the_train_runs_is_merged_after_the_current_ones(self):
        prs = {1: pr([(GREEN, "")]), 2: pr([(GREEN, "")]), 3: pr([(GREEN, "")])}
        late = self.other()
        gh = FakeGh(prs)
        gh.after_merge = lambda n: late.add([3]) if n == 1 else None
        self.store.acquire([1, 2])
        result = self.train(gh).run(self.store)
        self.assertEqual(result.merged, [1, 2, 3])
        self.assertEqual([c[1] for c in gh.calls], [1, 2, 3])

    def test_a_pr_added_while_the_last_one_merges_is_not_lost(self):
        prs = {1: pr([(GREEN, "")]), 2: pr([(GREEN, "")])}
        late = self.other()
        gh = FakeGh(prs)
        gh.after_merge = lambda n: late.add([2])
        self.store.acquire([1])
        self.assertEqual(self.train(gh).run(self.store).merged, [1, 2])

    def test_add_after_the_train_ended_reports_no_train_and_starts_nothing(self):
        self.store.acquire([1])
        self.store.take()
        self.store.merged(1)
        self.assertIsNone(self.store.take())  # empty: the lock is released in the same step
        self.assertEqual(self.other().add([5]), ([5], [], None))
        self.assertEqual(self.store.snapshot()[0]["pending"], [5])

    def test_duplicates_are_ignored(self):
        self.store.acquire([1, 2])
        added, ignored, _ = self.other().add([2, 3, 3, 4])
        self.assertEqual((added, ignored), ([3, 4], [2, 3]))
        self.assertEqual(self.store.snapshot()[0]["pending"], [1, 2, 3, 4])

    def test_an_already_merged_pr_is_not_queued_again(self):
        self.store.acquire([1])
        self.store.take()
        self.store.merged(1)
        self.assertEqual(self.other().add([1])[:2], ([], [1]))

    def test_stale_lock_from_a_dead_process_is_taken_over(self):
        dead = merge_queue.QueueStore(self.folder, pid=lambda: 999, alive=lambda p: True)
        dead.acquire([7])
        self.assertIsNone(self.store.holder(), "pid 999 is dead as far as this process can tell")
        owned, _added, _ignored = self.store.acquire([8])
        self.assertTrue(owned)
        self.assertEqual(self.store.snapshot()[0]["pending"], [7, 8], "the dead train's queue is kept")
        self.assertEqual(self.store.holder(), 100)

    def test_a_live_lock_is_not_taken_over(self):
        self.store.acquire([1])
        owned, added, _ignored = self.other().acquire([2])
        self.assertEqual((owned, added), (False, [2]))
        self.assertEqual(self.store.holder(), 100)

    def test_a_second_train_joins_the_running_one_instead_of_starting(self):
        self.store.acquire([1])
        gh = FakeGh({2: pr([(GREEN, "")])})
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = mt.main(["2"], store=self.other(), gh=gh)
        self.assertEqual(code, 0)
        self.assertIn("already running", out.getvalue())
        self.assertEqual(gh.calls, [])
        self.assertEqual(self.store.snapshot()[0]["pending"], [1, 2])
        self.assertEqual(self.store.holder(), 100, "the first train still holds the lock")

    def test_stop_keeps_the_queue_and_a_rerun_continues_from_the_stopped_pr(self):
        red = checks_json(rust="pass", clippy="fail", e2e="pass")
        prs = {1: pr([(GREEN, "")]), 2: pr([(red, "")]), 3: pr([(GREEN, "")])}
        _gh, code, _out = self.main(["1", "2", "3"], prs)
        self.assertEqual(code, 1)
        state, holder = self.store.snapshot()
        self.assertIsNone(holder, "the lock is released when the train stops")
        self.assertEqual((state["pending"], state["done"], state["stopped"]["pr"]), ([2, 3], [1], 2))
        self.assertIn("Clippy", state["stopped"]["reason"])
        self.assertIn("Stopped at #2", "\n".join(merge_queue.status_lines(state, holder)))
        prs[2]["checks"] = [(GREEN, "")]
        gh, code, _out = self.main([], prs)
        self.assertEqual(code, 0)
        self.assertEqual([c[1] for c in gh.calls], [2, 3])
        self.assertEqual(self.store.snapshot()[0]["pending"], [])

    def test_merged_and_closed_prs_are_skipped_with_a_line(self):
        prs = {1: pr([(GREEN, "")], state="MERGED"), 2: pr([(GREEN, "")], state="CLOSED"), 3: pr([(GREEN, "")])}
        gh, code, out = self.main(["1", "2", "3"], prs)
        self.assertEqual(code, 0)
        self.assertEqual([c[1] for c in gh.calls], [3])
        self.assertEqual(self.store.snapshot()[0]["skipped"], [1, 2])
        self.assertIn("Skipped", out)

    def test_dry_run_writes_no_queue_and_no_lock(self):
        gh, code, _out = self.main(["1", "--dry-run"], {1: pr([(GREEN, "")], behind=[3])})
        self.assertEqual((code, gh.calls), (0, []))
        self.assertEqual(list(Path(self.folder).iterdir()), [])

    def test_dry_run_with_no_numbers_previews_the_saved_queue(self):
        self.store.acquire([1])
        self.store.release()
        _gh, _code, out = self.main(["--dry-run"], {1: pr([(GREEN, "")])})
        self.assertIn("would merge now", out)
        self.assertEqual(self.store.snapshot()[0]["pending"], [1], "the saved queue is untouched")

    def test_remove_drops_a_queued_pr_but_not_the_one_being_merged(self):
        self.store.acquire([1, 2, 3])
        self.assertEqual(self.store.take(), 1)
        other = self.other()
        self.assertIn("removed", other.remove(2))
        self.assertIn("being merged", other.remove(1))
        self.assertIn("not in the queue", other.remove(9))
        self.assertEqual(self.store.snapshot()[0]["pending"], [1, 3])

    def test_a_train_started_during_a_group_merge_is_told_to_wait_not_queued(self):
        self.store.acquire([], tool="merge_batch.py")
        gh = FakeGh({77: pr([(GREEN, "")])})
        for argv, code, word in ((["77"], 1, "nothing was queued"), (["add", "78"], 0, "does not read this queue"),
                                 (["status"], 0, "merge_batch.py: merging a group (pid 100)")):
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(mt.main(argv, store=self.other(), gh=gh), code, argv)
            self.assertIn(word, out.getvalue())
            self.assertNotIn("picks them up", out.getvalue())
        self.assertEqual(self.store.snapshot()[0]["pending"], [78])
        self.store.release()
        self.assertIsNone(self.store.other_tool())

    def test_status_names_current_queue_and_done(self):
        self.store.acquire([1, 2, 3])
        self.store.take()
        self.store.merged(1)
        self.store.take()
        lines = merge_queue.status_lines(*self.other().snapshot())
        self.assertEqual(lines[:4], ["Train: running (pid 100)", "Merging now: #2", "Queued: #3", "Merged: #1"])

    def test_add_and_status_commands_print(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            mt.main(["add", "4", "4"], store=self.store, gh=FakeGh({}))
            mt.main(["status"], store=self.store, gh=FakeGh({}))
        text = out.getvalue()
        self.assertIn("No train is running", text)
        self.assertIn("Ignored", text)
        self.assertIn("Queued: #4", text)

    def test_a_waiver_for_a_pr_not_queued_is_not_saved_for_a_later_run(self):
        prs = {10: pr([(GREEN, "")], draft=True), 11: pr([(GREEN, "")]), 12: pr([(GREEN, "")], comments=[])}
        _gh, code, out = self.main(["10", "11", "--skip-findings-check", "12"], prs)
        self.assertEqual(code, 1)
        self.assertIn("not queued (ignored, not saved): #12", out)
        self.assertEqual(self.store.skips(), set())
        self.main(["remove", "10"], prs)
        self.main(["remove", "11"], prs)
        gh, code, _out = self.main(["12"], prs)
        self.assertEqual((code, gh.calls), (1, []), "#12 stops: the earlier waiver was not kept")

    def test_remove_drops_the_prs_waiver(self):
        self.store.acquire([12, 13], [12])
        self.store.release()
        self.other().remove(12)
        self.assertEqual(self.store.skips(), set())
        prs = {12: pr([(GREEN, "")], comments=[]), 13: pr([(GREEN, "")])}
        self.main(["remove", "13"], prs)
        gh, code, _out = self.main(["12"], prs)
        self.assertEqual((code, gh.calls), (1, []), "#12 queued again stops: its waiver went with remove")

    def test_add_names_a_waiver_for_a_pr_it_did_not_queue(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            mt.main(["add", "4", "--skip-findings-check", "4,5"], store=self.store, gh=FakeGh({}))
        self.assertIn("waived (kept in the queue): #4", out.getvalue())
        self.assertIn("not queued (ignored, not saved): #5", out.getvalue())
        self.assertEqual(self.store.skips(), {4})

    def test_a_waiver_is_kept_when_the_train_stops_and_is_continued(self):
        red = checks_json(rust="pass", clippy="fail", e2e="pass")
        prs = {1: pr([(red, "")]), 2: pr([(GREEN, "")], comments=[])}
        _gh, code, _out = self.main(["1", "2", "--skip-findings-check", "2"], prs)
        self.assertEqual(code, 1)
        self.assertEqual(self.store.snapshot()[0]["skip_findings"], [2])
        prs[1]["checks"] = [(GREEN, "")]
        gh, code, out = self.main([], prs)
        self.assertEqual(code, 0, out)
        self.assertEqual([c[1] for c in gh.calls], [1, 2])

    def test_add_with_a_waiver_reaches_the_running_train(self):
        prs = {1: pr([(GREEN, "")]), 2: pr([(GREEN, "")], comments=[])}
        gh = FakeGh(prs)
        out = io.StringIO()

        def add_late(n):
            if n == 1:
                with contextlib.redirect_stdout(out):
                    mt.main(["add", "2", "--skip-findings-check", "2"], store=self.other(), gh=FakeGh({}))
        gh.after_merge = add_late
        self.store.acquire([1])
        result = self.train(gh).run(self.store)
        self.assertEqual(result.merged, [1, 2])
        self.assertIn("waived (kept in the queue): #2", out.getvalue())

    def test_joining_a_running_train_keeps_the_waiver(self):
        self.store.acquire([1])
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            mt.main(["2", "--skip-findings-check", "2"], store=self.other(), gh=FakeGh({}))
        self.assertIn("review-findings check waived for #2", out.getvalue())
        self.assertEqual(self.store.skips(), {2})
        self.assertIn("Review-findings check waived for: #2",
                      "\n".join(merge_queue.status_lines(*self.store.snapshot())))

    def test_a_queue_file_from_before_waivers_still_loads(self):
        Path(self.folder).mkdir(exist_ok=True)
        (Path(self.folder) / "queue.json").write_text('{"pending": [3], "done": [], "skipped": [],'
                                                      ' "current": null, "stopped": null}', encoding="utf-8")
        self.assertEqual((self.store.pending(), self.store.skips()), ([3], set()))

    def test_a_reused_pid_with_another_start_time_is_a_dead_train(self):
        dead = merge_queue.QueueStore(self.folder, pid=lambda: 300, alive=lambda p: True, start=lambda p: 111)
        dead.acquire([7])
        reused = merge_queue.QueueStore(self.folder, pid=lambda: 100, alive=lambda p: True, start=lambda p: 222)
        self.assertIsNone(reused.holder(), "PID 300 is alive but started at another time")
        same = merge_queue.QueueStore(self.folder, pid=lambda: 100, alive=lambda p: True, start=lambda p: 111)
        self.assertEqual(same.holder(), 300)
        owned, _added, _ignored = reused.acquire([8])
        self.assertTrue(owned)

    def test_status_shows_an_interrupted_pr(self):
        self.store.acquire([1, 2])
        self.store.take()  # killed here: current stays set, the lock stays on disk
        dead_view = merge_queue.QueueStore(self.folder, pid=lambda: 5, alive=lambda p: False)
        lines = merge_queue.status_lines(*dead_view.snapshot())
        self.assertEqual(lines[0], "Train: not running")
        self.assertIn("Interrupted at #1", lines[1])
        self.assertIn("Queued: #2", lines)

    def test_a_permission_error_on_the_mutex_counts_as_held_and_is_retried(self):
        real_open, calls = merge_queue.os.open, []

        def flaky(path, flags, *a):
            calls.append(path)
            if len(calls) == 1:
                raise PermissionError("delete pending")
            return real_open(path, flags, *a)

        merge_queue.os.open = flaky
        self.addCleanup(setattr, merge_queue.os, "open", real_open)
        self.assertEqual(self.store.add([1])[0], [1])
        self.assertGreaterEqual(len(calls), 2)

    def test_a_stale_mutex_is_cleared_once_and_a_fresh_one_is_left_alone(self):
        Path(self.folder).mkdir(exist_ok=True)
        mutex = Path(self.folder) / "mutex"
        mutex.write_text("")
        clock = [mutex.stat().st_mtime + merge_queue.MUTEX_STALE_SECS + 5]
        stale = merge_queue.QueueStore(self.folder, pid=lambda: 100, alive=lambda p: True,
                                       clock=lambda: clock[0], sleep=lambda s: None)
        self.assertEqual(stale.add([1])[0], [1], "the stale mutex did not block it")
        mutex.write_text("")
        fresh = merge_queue.QueueStore(self.folder, pid=lambda: 100, clock=lambda: mutex.stat().st_mtime + 1,
                                       sleep=lambda s: None)
        fresh._clear_stale_mutex()
        self.assertTrue(mutex.exists(), "a mutex younger than the limit stays")

    def test_dry_run_with_no_numbers_creates_nothing(self):
        folder = Path(self.folder) / "not-yet"
        store = merge_queue.QueueStore(folder, pid=lambda: 100, alive=lambda p: p == 100)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            mt.main(["--dry-run"], store=store, gh=FakeGh({}))
        self.assertFalse(folder.exists())

    def test_the_real_pid_check_knows_this_process_and_a_dead_one(self):
        self.assertTrue(merge_queue.pid_alive(os.getpid()))
        self.assertFalse(merge_queue.pid_alive(2 ** 22 - 3))
        if os.name == "nt":
            self.assertIsNotNone(merge_queue.process_start(os.getpid()))
            self.assertEqual(merge_queue.process_start(os.getpid()), merge_queue.process_start(os.getpid()))


if __name__ == "__main__":
    unittest.main()
