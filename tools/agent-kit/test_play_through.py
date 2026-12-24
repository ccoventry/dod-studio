import re
import unittest
from pathlib import Path

import play_through as pt

PRE = Path("C:/Steam/common/Half-Life - PRE-Anniversary for Movies")
POST = Path("C:/Steam/common/Half-Life - POST-Anniversary for Movies")


class LockOwnerTests(unittest.TestCase):
    def test_two_processes_get_different_lock_owners(self):
        self.assertNotEqual(pt.lock_owner(pid=1), pt.lock_owner(pid=2))

    def test_an_owner_argument_wins(self):
        self.assertEqual(pt.lock_owner(pid=1, name="mine"), "mine")


class RunOneLockTests(unittest.TestCase):
    def run_one(self, acquire, release, owner=None, report=False):
        import tempfile
        from types import SimpleNamespace
        from unittest import mock
        with tempfile.TemporaryDirectory() as tmp:
            run = {"install": "pre", "out": Path(tmp) / "out"}
            if report:
                run["out"].mkdir()
                (run["out"] / "report.json").write_text("{}", encoding="utf-8")
            args = SimpleNamespace(lock=Path(tmp) / "game.lock", lock_wait=0, owner=owner, bad=[])
            with (
                mock.patch("game_lock.acquire", side_effect=acquire) as acq,
                mock.patch("game_lock.release", side_effect=release) as rel,
                mock.patch.object(pt.kit_paths, "install_dir", return_value=Path(tmp)),
                mock.patch.object(pt, "probe_command", return_value=["x"]),
                mock.patch.object(pt.subprocess, "run"),
                mock.patch.object(pt, "wait_for_no_game"),
                mock.patch.object(pt, "summarize", return_value={}),
            ):
                result = pt.run_one(run, args)
        return result, acq, rel

    def test_a_refused_release_lands_in_the_summary_when_there_is_a_report(self):
        result, _, _ = self.run_one(lambda *a: (0, "OK"), lambda *a: (1, "hl.exe is still running"),
                                    owner="mine", report=True)
        self.assertIn("LOCK LEFT HELD by mine", result["lock_left_held"])

    def test_an_oserror_from_acquire_becomes_the_runs_error(self):
        result, _, _ = self.run_one(OSError("disk"), lambda *a: (0, "released"))
        self.assertIn("no game lock", result["error"])

    def test_acquire_and_release_use_the_same_owner_and_the_owner_argument_wins(self):
        _, acq, rel = self.run_one(lambda *a: (0, "OK"), lambda *a: (0, "released"), owner="mine")
        self.assertEqual(acq.call_args.args[1], "mine")
        self.assertEqual(rel.call_args.args[1], "mine")

    def test_the_acquire_records_this_process_pid(self):
        import os
        _, acq, _ = self.run_one(lambda *a: (0, "OK"), lambda *a: (0, "released"))
        self.assertEqual(acq.call_args.args[3], os.getpid())

    def test_a_refused_release_is_reported_loudly(self):
        result, _, _ = self.run_one(lambda *a: (0, "OK"), lambda *a: (1, "hl.exe is still running"), owner="mine")
        self.assertIn("LOCK LEFT HELD by mine", result["error"])
        self.assertIn("release mine", result["error"])

    def test_the_loud_line_names_the_release_command(self):
        self.assertIsNone(pt.lock_left_held_line("a", 0, "released"))
        self.assertIn("game_lock.py release a", pt.lock_left_held_line("a", 1, "refused"))


class PlanTests(unittest.TestCase):
    def test_a_demo_in_the_installs_own_folder_is_its_bare_name(self):
        self.assertEqual(pt.demo_arg(PRE / "dod" / "a_b-c.dem", PRE), "a_b-c")

    def test_another_installs_demo_is_reached_by_a_relative_path(self):
        self.assertEqual(pt.demo_arg(PRE / "dod" / "x.dem", POST),
                         "../../Half-Life - PRE-Anniversary for Movies/dod/x")

    def test_a_bare_name_is_looked_up_in_the_demo_folder(self):
        self.assertEqual(pt.resolve_demo("x", PRE / "dod"), PRE / "dod" / "x.dem")

    def test_installs_are_the_outer_loop(self):
        runs = pt.plan_runs([PRE / "dod" / "a.dem", PRE / "dod" / "b.dem"], ["pre", "post"], Path("out"),
                            {"pre": PRE, "post": POST})
        self.assertEqual([(r["install"], r["demo"]) for r in runs],
                         [("pre", "a"), ("pre", "b"), ("post", "a"), ("post", "b")])

    def test_the_game_is_sent_away_before_the_demo_starts(self):
        steps = pt.probe_steps("viewdemo", "../x", 60)
        self.assertLess(steps.index("cmd ds_capture_batch away"), steps.index('cmd viewdemo "../x"'))
        self.assertTrue(steps[-3].endswith(" 60"))


class EndPatternTests(unittest.TestCase):
    # demo_damage.rs's start-up line, as each build logs it (#2069, #1979).
    HOOK_START_UP = [
        "demo_damage: watching Host_EndGame (+0x55ea0) and Host_Error (+0x55f60) for a damaged demo's end"
        " (pre-Anniversary hw.dll) (#1373)",
        "demo_damage: watching Host_EndGame (+0x1d26e0) and Host_Error (+0x1d27c0) for a damaged demo's end"
        " (25th Anniversary hw.dll) (#1373)",
    ]

    DEMO_DAMAGE_RS = Path(__file__).resolve().parents[2] / "goldsrc-hooks" / "src" / "demo_damage.rs"

    def hook_format(self, pattern):
        # The line's format read from the hook's source, so a rewording there is tested here
        # rather than a stale copy (#2069).
        source = self.DEMO_DAMAGE_RS.read_text(encoding="utf-8")
        found = re.search(pattern, source)
        self.assertIsNotNone(found, f"{pattern} not in {self.DEMO_DAMAGE_RS.name}")
        return found.group(1)

    def hook_start_up_lines(self):
        fmt = self.hook_format(r'"(demo_damage: watching [^"]*)"')
        return [fmt.replace("{end_game:#x}", end_game).replace("{error:#x}", error).replace("{build}", build)
                for end_game, error, build in [("0x55ea0", "0x55f60", "pre-Anniversary"),
                                               ("0x1d26e0", "0x1d27c0", "25th Anniversary")]]

    def test_the_hooks_start_up_line_is_not_the_demos_end(self):
        for line in self.HOOK_START_UP + self.hook_start_up_lines():
            with self.subTest(line=line):
                self.assertIsNone(re.search(pt.END_WAIT, line))
                self.assertEqual(pt.END_LINE.findall(line), [])

    def test_the_hooks_own_end_report_is_an_end(self):
        fmt = self.hook_format(r'"(demo_damage: \{\}: \{\} \(demo playing: \{playing\}; not a damaged-demo end\))"')
        line = fmt.replace("{}", "Host_EndGame", 1).replace("{}", "End of demo.", 1).replace("{playing}", "true")
        self.assertEqual(line, "demo_damage: Host_EndGame: End of demo. (demo playing: true; not a damaged-demo end)")
        self.assertIsNotNone(re.search(pt.END_WAIT, line))
        self.assertTrue(pt.END_LINE.findall(line))

    def test_the_engines_host_endgame_line_is_the_demos_end(self):
        line = "Host_EndGame: Demo message > MAX_POSSIBLE_MSG"
        self.assertIsNotNone(re.search(pt.END_WAIT, line))
        self.assertEqual(pt.END_LINE.findall(line), [line])

    def test_the_engines_host_error_line_is_the_demos_end(self):
        line = "Host_Error: CL_ParseServerMessage: Illegible server message - svc_bad"
        self.assertIsNotNone(re.search(pt.END_WAIT, line))
        self.assertEqual(pt.END_LINE.findall(line), [line])

    def test_a_hook_start_up_line_in_the_hook_log_leaves_the_end_line_to_the_console(self):
        s = pt.summarize({"hook_log": self.HOOK_START_UP[0], "console_log": pt.NEXT_DEMO,
                          "steps": [], "crashes": []})
        self.assertTrue(s["end_line"].startswith("end of file"))


class SummaryTests(unittest.TestCase):
    def report(self, hook, console, **extra):
        return {"hook_log": hook, "console_log": console, "steps": [], "crashes": [], **extra}

    def test_the_last_stamp_is_where_the_demo_stopped(self):
        s = pt.summarize(self.report("[demo  12.5] a\n[demo 40.0] b\n[demo 41.0] c", ""))
        self.assertEqual((s["first_demo_s"], s["last_demo_s"]), (12.5, 41.0))
        self.assertEqual(s["jumps"], [(12.5, 40.0)])

    def test_an_engine_error_wins_over_the_routine_next_demo_line(self):
        console = "Host_Error: CL_ParseServerMessage: Illegible server message - svc_bad\n" + pt.NEXT_DEMO
        s = pt.summarize(self.report("", console))
        self.assertTrue(s["end_line"].startswith("Host_Error"))
        self.assertTrue(any("svc_bad" in line for line in s["bad_lines"]))

    def test_a_clean_end_reads_as_end_of_file(self):
        s = pt.summarize(self.report("", "some kill\n" + pt.NEXT_DEMO + "\n"))
        self.assertTrue(s["end_line"].startswith("end of file"))
        self.assertEqual(s["bad_lines"], [])

    def test_no_stamps_and_no_end_line_say_none(self):
        s = pt.summarize(self.report("", ""))
        self.assertIsNone(s["last_demo_s"])
        self.assertIsNone(s["end_line"])

    def test_a_run_whose_game_wrote_no_hook_log_is_flagged(self):
        s = pt.summarize(self.report("", pt.NEXT_DEMO, no_hook_log="the game wrote no hook log at x"))
        self.assertIn("NO HOOK LOG", pt.table_line({"install": "pre", "demo": "a"}, s))
        s = pt.summarize(self.report("", pt.NEXT_DEMO))
        self.assertNotIn("NO HOOK LOG", pt.table_line({"install": "pre", "demo": "a"}, s))

    def test_a_backwards_clock_step_counts_as_a_jump(self):
        self.assertEqual(pt.clock_jumps([1956.4, 4.4, 5.0]), [(1956.4, 4.4)])

    def test_new_snapshot_files_are_the_ones_not_there_before(self):
        self.assertEqual(pt.new_files({"a.bmp"}, {"a.bmp", "b.bmp"}), ["b.bmp"])


if __name__ == "__main__":
    unittest.main()
