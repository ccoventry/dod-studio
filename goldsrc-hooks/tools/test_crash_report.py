"""crash_report.py's log reading: hangs and slow loads (#1557), and known hook-DLL reads (#1783).

usage: python -I test_crash_report.py
"""
import contextlib
import io
import os
import sys
import unittest
from unittest import mock

# `python -I` leaves the script folder off sys.path.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import crash_report
from crash_report import SLOW_LOAD_WHERE, known, log_crashes

START = "[02:49:17.271] [dodstudio_goldsrc_hooks] goldsrc-hooks worker thread started"
SLOW = ("[02:49:53.666] [demo     9.871] [dodstudio_goldsrc_hooks] SLOW-LOAD: no frame for 20.2 s, but the "
        "engine thread is still loading textures (550 since the last frame, the last 0.3 s ago): a long load, "
        "not a hang, so no stack and no dump")
SLOW_END = ("[02:50:03.000] [demo    10.100] [dodstudio_goldsrc_hooks] SLOW-LOAD-END: frames resumed after "
            "29.5 s (900 textures loaded)")
HANG = ("[02:50:13.000] [demo     9.871] [dodstudio_goldsrc_hooks] HANG: no frame for 40.0 s "
        "(engine thread 39700) at ntdll.dll+0x788ac (0x776b88ac)")
HANG_END = "[02:50:20.000] [demo    10.100] [dodstudio_goldsrc_hooks] HANG-END: frames resumed after 47.0 s"


class SlowLoadTests(unittest.TestCase):
    def test_a_session_ending_inside_a_slow_load_is_listed_as_never_coming_back(self):
        found = log_crashes([START, SLOW, START], "2026-11-28", 8)
        self.assertEqual(len(found), 1)
        where, what, detail = found[0][3], found[0][4], found[0][5]
        self.assertEqual(where, SLOW_LOAD_WHERE)
        self.assertEqual(what, "freeze: no frame for 20.2 s")
        self.assertIn("never came back", detail)
        self.assertIn("slow load", detail)
        self.assertIn("the last 0.3 s ago", detail)

    def test_a_slow_load_that_came_back_is_not_listed(self):
        self.assertEqual(log_crashes([START, SLOW, SLOW_END], "2026-11-28", 8), [])

    def test_a_slow_load_that_became_a_hang_under_a_debugger_is_not_listed(self):
        # With a debugger attached no HANG block is logged, only HANG-END.
        self.assertEqual(log_crashes([START, SLOW, HANG_END], "2026-11-28", 8), [])

    def test_a_slow_load_that_became_a_hang_is_listed_once_as_that_hang(self):
        found = log_crashes([START, SLOW, HANG, HANG_END], "2026-11-28", 8)
        self.assertEqual(len(found), 1)
        self.assertEqual(found[0][4], "freeze: no frame for 40.0 s")
        self.assertIn("came back after 47.0 s", found[0][5])


HOOK = "[02:50:13.000] [dodstudio_goldsrc_hooks] "


class NamedHangTests(unittest.TestCase):
    """#1406: the hook adds ` in <function>+0x..` where its table names an address."""

    def test_named_frames_are_listed_innermost_first_and_grouping_stays_by_offset(self):
        lines = [START,
                 HOOK + "HANG: no frame for 6.0 s (engine thread 39700) at hw.dll+0x27585 (0x1a27585) "
                        "in Cbuf_Execute+0x15",
                 HOOK + "HANG:   eax=0 ebx=0",
                 HOOK + "HANG:   [ebp#00] hw.dll+0x284f0",
                 HOOK + "HANG:   [esp+0x010] client.dll+0x2a640 in HUD_Frame+0x20",
                 HOOK + "HANG:   [esp+0x020] hw.dll+0x2758a in Cbuf_Execute+0x1a",
                 HOOK + "HANG-END: frames resumed after 6.5 s"]
        found = log_crashes(lines, "2026-12-08", 8)
        self.assertEqual(len(found), 1)
        where, detail, frames = found[0][3], found[0][5], found[0][6]
        self.assertEqual(where, "hw.dll+0x27585")
        self.assertEqual(frames, ["hw.dll+0x284f0", "client.dll+0x2a640", "hw.dll+0x2758a"])
        self.assertIn("stopped at hw.dll+0x27585 in Cbuf_Execute+0x15", detail)
        self.assertIn("in named functions: Cbuf_Execute <- HUD_Frame", detail)

    def test_a_freeze_made_by_ds_debug_hang_test_is_listed_as_a_test_not_a_bug(self):
        lines = [START,
                 HOOK + "ds_debug_hang_test: stopping the engine thread for 6.0 s",
                 # Another thread's line between the two must not matter: the head line says it.
                 HOOK + "texture_hires: folder index built",
                 HOOK + "HANG: no frame for 2.0 s (engine thread 1, made on purpose by ds_debug_hang_test) "
                        "at ntdll.dll+0x7837c (0x776d837c)",
                 HOOK + "HANG:   [ebp#01] dodstudio_goldsrc_hooks.dll+0x2959b9",
                 HOOK + "HANG-END: frames resumed after 6.0 s"]
        found = log_crashes(lines, "2026-12-08", 8)
        self.assertEqual(found[0][4], "freeze: no frame for 2.0 s")
        self.assertIn("stopped at ntdll.dll+0x7837c", found[0][5])
        self.assertEqual(found[0][3], crash_report.HANG_TEST_WHERE)
        self.assertIn("not a bug", known(found[0][3], found[0][5]))

    def test_a_freeze_skips_a_dprintf_buffer_word_for_its_caller(self):
        lines = [START, HANG,
                 HOOK + "HANG:   [esp+0x010] hw.dll+0x53b8e2",
                 HOOK + "HANG:   [esp+0x020] hw.dll+0x1234",
                 HANG_END]
        found = log_crashes(lines, "2026-12-08", 8)
        self.assertEqual(found[0][3], "hw.dll+0x1234")

    def test_a_block_with_no_names_reads_as_before(self):
        found = log_crashes([START, HANG, HANG_END], "2026-11-28", 8)
        self.assertEqual(found[0][3], "ntdll.dll+0x788ac")
        self.assertNotIn("named", found[0][5])


class KnownHookReadTests(unittest.TestCase):
    def test_a_hook_dll_read_of_0xbb8_is_the_local_player_before_a_level(self):
        note = known("dodstudio_goldsrc_hooks.dll+0x73e29", "reading 0xbb8")
        self.assertIn("#1783", note)

    def test_the_0xbb8_note_says_how_to_tell_a_new_bug(self):
        note = known("dodstudio_goldsrc_hooks.dll+0x73e29", "reading 0xbb8")
        self.assertTrue(note.startswith("most likely"))
        self.assertIn("built after PR #1785", note)

    def test_the_same_read_in_another_module_is_not_claimed(self):
        self.assertTrue(known("client.dll+0x1234", "reading 0xbb8").startswith("NOT KNOWN"))

    def test_a_hook_dll_crash_with_no_detail_is_not_known(self):
        self.assertTrue(known("dodstudio_goldsrc_hooks.dll+0x10", None).startswith("NOT KNOWN"))


class HltvPrintCrashTests(unittest.TestCase):
    """#1851: a ucrtbase read of a small address with a stack word in hw.dll's DPrintf buffer."""

    def test_each_builds_buffer_names_its_build(self):
        for frame, build in (("hw.dll+0x53b8e2", "25th Anniversary engine"),
                             ("hw.dll+0x6c3aea", "pre-Anniversary engine"),
                             ("hw.dll+0x6c060a", "pre-Anniversary 2017 (7561) engine")):
            note = known("ucrtbase.dll+0x61cc6", "reading 0x25", [frame, "ucrtbase.dll+0x308ed"])
            self.assertIn("#1851", note, frame)
            self.assertIn(build, note, frame)

    def test_without_a_word_in_the_buffer_it_is_not_claimed(self):
        note = known("ucrtbase.dll+0x61cc6", "reading 0x25", ["hw.dll+0x53d8d0", "hw.dll+0x1bb8e2"])
        self.assertTrue(note.startswith("NOT KNOWN"))

    def test_a_read_of_a_real_looking_address_is_not_claimed(self):
        note = known("ucrtbase.dll+0x61cc6", "reading 0x12345678", ["hw.dll+0x53b8e2"])
        self.assertTrue(note.startswith("NOT KNOWN"))

    def test_the_same_stack_under_another_module_is_not_claimed(self):
        note = known("hw.dll+0x1234", "reading 0x25", ["hw.dll+0x53b8e2"])
        self.assertTrue(note.startswith("NOT KNOWN"))


# The ucrtbase crash of #1851, as the hook's crash recorder wrote it (its 2026-12-07 log).
H = "[02:11:43.132] [demo     4.912] [dodstudio_goldsrc_hooks] CRASH:"
UCRT_BLOCK = [
    H + " access violation (0xc0000005) at ucrtbase.dll+0x61cc6 (0x76591cc6) -- reading 0x25",
    H + "   eip=0x76591cc6 eax=0x00000025 ebx=0x0022df80 ecx=0x00000025 edx=0x00000040 "
        "esi=0x7fffffff edi=0x0000001b esp=0x0022df60 ebp=0x0022df78",
    H + "   [esp+0x000] hw.dll+0x53b8e2",
    H + "   [esp+0x01c] ucrtbase.dll+0x308ed",
    H + "   [esp+0x040] ntdll.dll+0x921a6",
]
NO_MODULE = H + " access violation (0xc0000005) at 0x901f8 (no module) -- writing 0x0"
HYPHEN_MODULE = H + " access violation (0xc0000005) at my-mod.dll+0x10 (0x10001010) -- reading 0x0"


class MainReportTests(unittest.TestCase):
    def run_main(self, crashes, errors):
        out = io.StringIO()
        with mock.patch.object(sys, "argv", ["crash_report.py", "--game", "x"]),                 mock.patch.object(crash_report, "hook_crashes", return_value=crashes),                 mock.patch.object(crash_report, "engine_errors", return_value=errors),                 contextlib.redirect_stdout(out):
            crash_report.main()
        return out.getvalue()

    def test_a_ucrtbase_crash_called_from_hw_dll_is_reported_not_a_traceback(self):
        crashes = log_crashes(UCRT_BLOCK, "2026-12-07", 8)
        text = self.run_main(crashes, {})
        self.assertIn("ucrtbase.dll (#1851)  x1  "
                      "(access violation (0xc0000005), reading 0x25)", text)
        self.assertIn("stopped inside ucrtbase.dll+0x61cc6", text)
        self.assertIn("#1851", text)
        self.assertIn("25th Anniversary engine", text)
        self.assertIn("call stack runs through: hw.dll <- ucrtbase.dll <- ntdll.dll", text)

    def test_the_1851_crash_at_two_ucrtbase_offsets_is_one_group_with_its_note(self):
        # Only a DPrintf-buffer word of ours on the stack: a Windows update must not split it (#1997).
        moved = [UCRT_BLOCK[0].replace("+0x61cc6", "+0x62a10")] + UCRT_BLOCK[1:]
        text = self.run_main(log_crashes(UCRT_BLOCK, "2026-12-07", 8) + log_crashes(moved, "2026-12-08", 8), {})
        self.assertIn("ucrtbase.dll (#1851)  x2", text)
        self.assertIn("hltv_print_fix", text)
        self.assertNotIn("ucrtbase.dll+0x61cc6  x", text)
        self.assertNotIn("ucrtbase.dll+0x62a10  x", text)

    def test_a_windows_crash_with_no_frame_of_ours_and_no_note_groups_by_the_module(self):
        crashes = []
        for offset in ("0x1000", "0x2000"):
            crashes += log_crashes([
                H + f" access violation (0xc0000005) at ntdll.dll+{offset} (0x77001000) -- reading 0x12345678",
                H + "   [esp+0x004] kernel32.dll+0x921a6",
            ], "2026-12-07", 8)
        self.assertIn("ntdll.dll (no frame of ours on the stack)  x2", self.run_main(crashes, {}))

    def test_a_crash_in_the_c_runtime_groups_by_our_frame(self):
        crashes = log_crashes([
            H + " access violation (0xc0000005) at vcruntime140.dll+0x1234 (0x76591234) -- reading 0x12345678",
            H + "   [esp+0x010] hw.dll+0x5678",
        ], "2026-12-07", 8)
        self.assertEqual(crash_report.crash_group(crashes[0][3], crashes[0][5], crashes[0][6]), "hw.dll+0x5678")
        self.assertIn("hw.dll+0x5678 (first word of ours on the stack)  x1", self.run_main(crashes, {}))

    def test_a_crash_at_an_address_in_no_module_is_listed(self):
        found = log_crashes([NO_MODULE], "2026-11-06", 8)
        self.assertEqual(len(found), 1)
        self.assertEqual(found[0][3], "0x901f8 (no module)")
        self.assertIn("0x901f8 (no module)", self.run_main(found, {}))

    def test_a_crash_in_a_module_with_a_hyphen_is_listed(self):
        found = log_crashes([HYPHEN_MODULE], "2026-11-06", 8)
        self.assertEqual([c[3] for c in found], ["my-mod.dll+0x10"])

    def test_a_crash_inside_a_windows_dll_groups_by_its_first_frame_in_our_modules(self):
        # The same crash before and after a Windows update moved ucrtbase.dll's offsets (#1997).
        crashes = []
        for offset in ("0x61cc6", "0x62a10"):
            crashes += log_crashes([
                H + f" access violation (0xc0000005) at ucrtbase.dll+{offset} (0x76591cc6) -- reading 0x12345678",
                H + "   [esp+0x004] ntdll.dll+0x921a6",
                H + "   [esp+0x010] hw.dll+0x1234",
            ], "2026-12-07", 8)
        text = self.run_main(crashes, {})
        self.assertIn("hw.dll+0x1234 (first word of ours on the stack)  x2", text)
        self.assertNotIn("ucrtbase.dll+0x61cc6  x", text)

    def test_a_crash_grouped_by_our_frame_still_says_which_windows_dll_it_stopped_in(self):
        crashes = log_crashes([
            H + " access violation (0xc0000005) at ucrtbase.dll+0x61cc6 (0x76591cc6) -- reading 0x12345678",
            H + "   [esp+0x010] hw.dll+0x1234",
        ], "2026-12-07", 8)
        self.assertIn("stopped inside ucrtbase.dll+0x61cc6", self.run_main(crashes, {}))

    def test_the_1851_crash_stays_one_group_whatever_data_words_the_stack_scan_read(self):
        # On a real machine three of six #1851 crashes held a stray word of ours
        # (hw.dll outside its DPrintf buffer, nvgpucomp32.dll) and split into groups (#1997).
        crashes = log_crashes(UCRT_BLOCK, "2026-12-07", 8)
        for word in ("hw.dll+0x1bba05", "hw.dll+0x242401", "nvgpucomp32.dll+0xcc5c68"):
            block = UCRT_BLOCK[:4] + [H + f"   [esp+0x030] {word}"] + UCRT_BLOCK[4:]
            crashes += log_crashes(block, "2026-12-08", 8)
        text = self.run_main(crashes, {})
        self.assertIn("ucrtbase.dll (#1851)  x4", text)
        self.assertNotIn("first word of ours on the stack", text)
        self.assertIn("hltv_print_fix", text)

    def test_a_crash_in_our_own_module_groups_where_it_stopped(self):
        crashes = log_crashes([
            H + " access violation (0xc0000005) at client.dll+0x2c59b (0x1902c59b) -- reading 0x0",
            H + "   [esp+0x010] hw.dll+0x1234",
        ], "2026-12-07", 8)
        text = self.run_main(crashes, {})
        self.assertIn("client.dll+0x2c59b  x1", text)
        self.assertNotIn("stopped inside", text)
        self.assertNotIn("first word of ours on the stack", text)

    def test_a_crash_and_a_freeze_at_one_frame_of_ours_are_two_groups(self):
        crashes = log_crashes([
            H + " access violation (0xc0000005) at ntdll.dll+0x44d2b (0x77c44d2b) -- reading 0x25",
            H + "   [esp+0x010] hw.dll+0x4444",
        ], "2026-12-07", 8)
        date, time, demo, _, _, detail, frames, before, level, session = crashes[0]
        freeze = (date, time, demo, "hw.dll+0x4444", "freeze: no frame for 20.2 s", detail, frames, before, level, session)
        text = self.run_main(crashes + [freeze], {})
        self.assertEqual(text.count("hw.dll+0x4444 (first word of ours on the stack)  x1"), 1)
        self.assertEqual(text.count("hw.dll+0x4444  x1  (freeze: no frame for 20.2 s"), 1)

    def test_a_crash_with_a_dump_names_the_dump(self):
        dumped = UCRT_BLOCK + [H + "   dump D:\\logs\\dumps\\crash_20261220_090507_42.dmp (31.4 MB)"]
        found = log_crashes(dumped, "2026-12-20", 8)
        self.assertEqual(len(found), 1)
        self.assertEqual(found[0][5], "reading 0x25; dump D:\\logs\\dumps\\crash_20261220_090507_42.dmp")
        self.assertEqual(len(found[0][6]), 3)

    def test_a_dump_line_that_names_its_fault_still_names_the_dump(self):
        dumped = UCRT_BLOCK + [H + "   dump D:\\logs\\dumps\\crash_20261220_090507_42.dmp (31.4 MB); "
                                   "fault (0xc0000005) at ucrtbase.dll+0x1c3 (0x7a0001c3)"]
        found = log_crashes(dumped, "2026-12-20", 8)
        self.assertEqual(found[0][5], "reading 0x25; dump D:\\logs\\dumps\\crash_20261220_090507_42.dmp")

    def test_a_dump_deleted_because_the_game_went_on_is_not_named(self):
        dumped = UCRT_BLOCK + [H + "   dump D:\\logs\\dumps\\crash_20261220_090507_42.dmp (31.4 MB)",
                               H + "   the game went on after this fault, so its dump "
                                   "D:\\logs\\dumps\\crash_20261220_090507_42.dmp was deleted"]
        found = log_crashes(dumped, "2026-12-20", 8)
        self.assertEqual(found[0][5], "reading 0x25")

    def test_a_deleted_dump_is_not_named_when_other_lines_come_between(self):
        dumped = UCRT_BLOCK + [H + "   dump D:\\logs\\dumps\\crash_20261220_090507_42.dmp (31.4 MB)",
                               "[05:01:02.000] [demo    10.100] [dodstudio_goldsrc_hooks] level: dod_avalanche",
                               H + "   the game went on after this fault, so its dump "
                                   "D:\\logs\\dumps\\crash_20261220_090507_42.dmp was deleted"]
        found = log_crashes(dumped, "2026-12-20", 8)
        self.assertEqual(found[0][5], "reading 0x25")

    def test_an_engine_error_is_reported_with_its_known_note(self):
        text = self.run_main([], {"Cannot continue without model x": ["demo1"]})
        self.assertIn("a demo needs a file that is missing", text)


if __name__ == "__main__":
    unittest.main()
