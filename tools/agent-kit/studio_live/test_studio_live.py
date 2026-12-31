import contextlib
import ctypes
import io
import json
import shutil
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import studio_live as sl

PATHS_RS = """use std::path::PathBuf;

fn appdata_base() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

fn local_appdata_base() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(appdata_base)
}
"""


class PatchTests(unittest.TestCase):
    def test_the_env_check_goes_first_in_appdata_base(self):
        patched = sl.patched_paths_source(PATHS_RS)
        body = patched.split("fn appdata_base() -> PathBuf {")[1]
        self.assertLess(body.index("DS_LIVE_APPDATA"), body.index("dirs::config_dir"))

    def test_local_app_data_moves_to_a_subfolder_of_the_live_folder(self):
        patched = sl.patched_paths_source(PATHS_RS)
        body = patched.split("fn local_appdata_base() -> PathBuf {")[1]
        self.assertLess(body.index("DS_LIVE_APPDATA"), body.index("dirs::data_local_dir"))
        self.assertIn('PathBuf::from(dir).join("local")', body)

    def test_a_worktree_patched_before_gets_the_local_patch_too(self):
        old = PATHS_RS.split("fn local_appdata_base")[0]
        old = sl.patched_paths_source(old + "fn local_appdata_base() -> PathBuf {\n    x\n}\n")
        self.assertEqual(old.count("DS_LIVE_APPDATA"), 2)
        self.assertEqual(sl.patched_paths_source(old), old)

    def test_patching_twice_changes_nothing(self):
        once = sl.patched_paths_source(PATHS_RS)
        self.assertEqual(sl.patched_paths_source(once), once)

    def test_crlf_files_keep_crlf(self):
        patched = sl.patched_paths_source(PATHS_RS.replace("\n", "\r\n"))
        self.assertNotIn("\n", patched.replace("\r\n", ""))

    def test_a_moved_function_is_refused_not_guessed(self):
        with self.assertRaises(sl.Refused):
            sl.patched_paths_source("fn something_else() {}")


class SeedTests(unittest.TestCase):
    def test_seeded_settings_clear_recents_and_keep_the_game_behind(self):
        s = sl.seeded_settings({"recent_projects": ["a"], "keep_game_behind": False, "x": 1}, "C:/hl.exe",
                               {"capture_mode": "obs"})
        self.assertEqual(s["recent_projects"], [])
        self.assertTrue(s["keep_game_behind"])
        self.assertEqual((s["hl_path"], s["x"], s["capture_mode"]), ("C:/hl.exe", 1, "obs"))

    def test_renders_go_to_the_live_folder_never_the_users_export_folders(self):
        user = {"render_export_dirs": ["E:/Project/Clips"], "render_while_capturing": True}
        s = sl.seeded_settings(user, live_dir="G:/tests/live")
        self.assertEqual(s["render_export_dirs"], [str(Path("G:/tests/live") / "renders")])
        self.assertFalse(s["render_while_capturing"])
        self.assertEqual(sl.seeded_settings(user)["render_export_dirs"], [])

    def test_captures_go_to_the_live_folder_never_the_users_capture_folders(self):
        user = {"target_drives": ["E:/Project/02_HLAE_Raw"]}
        s = sl.seeded_settings(user, live_dir="G:/tests/live")
        self.assertEqual(s["target_drives"], [str(Path("G:/tests/live") / "captures")])
        self.assertEqual(sl.seeded_settings(user)["target_drives"], [])

    def test_nothing_deletes_scans_or_renders_the_users_files(self):
        user = {"take_after_finish": "delete", "take_delete_only_when_space_needed": True,
                "finish_clips_after_batch": True, "pinned_folders": ["D:/demos"],
                "demo_folder_history": ["D:/demos"], "scan_folders_for_demos": True,
                "pick_folders": {"project.open": "E:/Project"}}
        s = sl.seeded_settings(user, live_dir="G:/l")
        self.assertEqual((s["take_after_finish"], s["take_delete_only_when_space_needed"]), ("keep", False))
        self.assertFalse(s["finish_clips_after_batch"])
        self.assertEqual((s["pinned_folders"], s["demo_folder_history"], s["pick_folders"]), ([], [], {}))
        self.assertFalse(s["scan_folders_for_demos"])

    def test_the_users_hook_dll_override_is_dropped_unless_one_is_given(self):
        user = {"goldsrc_hooks_dll_path": "C:/repo/local/test-1892/x.dll"}
        self.assertIsNone(sl.seeded_settings(user)["goldsrc_hooks_dll_path"])
        self.assertEqual(sl.seeded_settings(user, hooks_dll="G:/t/mine.dll")["goldsrc_hooks_dll_path"],
                         "G:/t/mine.dll")

    def test_the_stock_install_is_refused(self):
        stock = "C:/Program Files (x86)/Steam/steamapps/common/Half-Life/hl.exe"
        with self.assertRaises(sl.Refused):
            sl.seeded_settings({"hl_path": stock})
        pre = "C:/Program Files (x86)/Steam/steamapps/common/Half-Life - PRE-Anniversary for Movies/hl.exe"
        self.assertEqual(sl.seeded_settings({"hl_path": stock}, hl_exe=pre)["hl_path"], pre)

    def test_seed_writes_the_live_folders_and_settings(self):
        with tempfile.TemporaryDirectory() as tmp:
            user_dir = Path(tmp) / "Roaming" / "dod-studio"
            user_dir.mkdir(parents=True)
            (user_dir / "settings.json").write_text(
                '{"render_export_dirs": ["E:/P"], "target_drives": ["E:/R"]}', encoding="utf-8")
            live = Path(tmp) / "live"
            real = sl.kit_paths.studio_appdata
            sl.kit_paths.studio_appdata = lambda: user_dir
            try:
                sl.main(["seed", str(live)])
            finally:
                sl.kit_paths.studio_appdata = real
            written = json.loads((live / "dod-studio" / "settings.json").read_text(encoding="utf-8"))
            self.assertEqual(written["render_export_dirs"], [str(live.resolve() / "renders")])
            self.assertEqual(written["target_drives"], [str(live.resolve() / "captures")])
            self.assertTrue((live / "renders").is_dir() and (live / "captures").is_dir())

    def test_a_test_can_turn_render_while_capturing_back_on(self):
        s = sl.seeded_settings({}, extra={"render_while_capturing": True}, live_dir="G:/l")
        self.assertTrue(s["render_while_capturing"])

    def test_the_users_settings_object_is_not_changed(self):
        user = {"recent_projects": ["a"]}
        sl.seeded_settings(user)
        self.assertEqual(user, {"recent_projects": ["a"]})

    def test_set_values_parse_as_json_or_stay_strings(self):
        self.assertEqual(sl.parse_set(["a=true", "b=[1]", "c=plain"]), {"a": True, "b": [1], "c": "plain"})

    def test_a_set_without_a_key_is_refused(self):
        with self.assertRaises(sl.Refused):
            sl.parse_set(["=1"])


class LiveDirTests(unittest.TestCase):
    def test_the_users_settings_folder_and_its_parent_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            user = Path(tmp) / "Roaming" / "dod-studio"
            for bad in (user, user.parent, user / "sub"):
                with self.assertRaises(sl.Refused):
                    sl.check_live_dir(bad, user)

    def test_a_scratch_folder_is_fine(self):
        with tempfile.TemporaryDirectory() as tmp:
            user = Path(tmp) / "Roaming" / "dod-studio"
            live = Path(tmp) / "scratch" / "live"
            self.assertEqual(sl.check_live_dir(live, user), live.resolve())

    def test_a_fresh_start_makes_a_missing_live_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            live = Path(tmp) / "not" / "made" / "yet"
            sl.prepare_fresh(live)
            self.assertTrue(live.is_dir())
            sl.prepare_fresh(live)  # an empty existing one is fine too

    def test_a_fresh_start_refuses_a_folder_with_settings(self):
        with tempfile.TemporaryDirectory() as tmp:
            live = Path(tmp)
            (live / "dod-studio").mkdir()
            (live / "dod-studio" / "settings.json").write_text("{}", encoding="utf-8")
            with self.assertRaises(sl.Refused):
                sl.prepare_fresh(live)


class FakeUser32:
    """The windows of a PC, front to back: handle -> (pid, class, visible)."""

    def __init__(self, windows):
        self.windows, self.posted = windows, []

    def EnumWindows(self, visit, _):
        for handle in self.windows:
            visit(handle, 0)

    def GetWindowThreadProcessId(self, handle, owner):
        owner._obj.value = self.windows[handle][0]

    def GetClassNameW(self, handle, kind, _size):
        kind.value = self.windows[handle][1]

    def IsWindowVisible(self, handle):
        return self.windows[handle][2]

    def PostMessageW(self, handle, message, _wparam, _lparam):
        self.posted.append((handle, message))


class CloseTests(unittest.TestCase):
    def test_only_studios_own_visible_windows_are_closed_and_never_its_event_loops(self):
        user32 = FakeUser32({1: (42, "Tao Thread Event Target", True), 2: (42, "Tauri Window", True),
                             3: (42, "Tauri Window", False), 4: (7, "Tauri Window", True)})
        with mock.patch.object(ctypes, "WinDLL", lambda *_, **__: user32, create=True), \
                mock.patch.object(ctypes, "WINFUNCTYPE", lambda *_: lambda function: function, create=True):
            self.assertEqual(sl.close_windows_of(42), 1)
        self.assertEqual(user32.posted, [(2, sl.WM_CLOSE)])


class HiddenStartTests(unittest.TestCase):
    """`start --desktop`, with every process and port made up."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.worktree, self.live = Path(folder.name) / "worktree", Path(folder.name) / "live"
        (self.worktree / sl.PATHS_RS).parent.mkdir(parents=True)
        (self.worktree / sl.PATHS_RS).write_text(sl.patched_paths_source(PATHS_RS), encoding="utf-8")
        self.exe = self.worktree / "desktop-studio.exe"
        self.exe.touch()
        self.spawned, self.hidden, self.killed = [], [], []
        self.shown, self.exited, self.cdp_up = False, False, True
        self.start_fails = None
        for name, stand_in in (("port_free", lambda port: True), ("wait_for_url", self.answers),
                               ("spawn", self.spawn), ("kill_tree", self.killed.append)):
            self.patch(sl, name, stand_in)
        self.patch(sl.hidden_desktop, "Program", self.start_hidden)
        self.patch(sl.time, "sleep", lambda seconds: None)
        self.patch(sl.kit_paths, "studio_appdata", lambda: Path(folder.name) / "user" / "dod-studio")

    def patch(self, target, name, stand_in):
        patcher = mock.patch.object(target, name, stand_in)
        patcher.start()
        self.addCleanup(patcher.stop)

    def answers(self, url, _timeout):
        return self.cdp_up or "/json/version" not in url

    def spawn(self, args, cwd, env, log):
        self.spawned.append((args, env))
        return 100 + len(self.spawned)

    def start_hidden(self, args, cwd, env, desktop):
        if self.start_fails:
            raise self.start_fails
        self.hidden.append((args, env, desktop))
        return SimpleNamespace(pid=555, kept_hidden=lambda: not self.shown, running=lambda: not self.exited)

    def start(self, *more):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = sl.main(["start", str(self.worktree), str(self.live), "--vite-port", "5222", "--cdp-port", "9322",
                            "--exe", str(self.exe), "--fresh", *more])
        return code, out.getvalue()

    def state(self):
        return json.loads((self.live / "state.json").read_text(encoding="utf-8"))

    def test_without_a_desktop_studio_starts_as_before(self):
        self.assertEqual(self.start()[0], 0)
        (_vite, (args, env)) = self.spawned
        self.assertEqual((args, self.hidden), ([str(self.exe)], []))
        self.assertEqual(env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"], "--remote-debugging-port=9322")
        self.assertEqual((self.state()["studio_pid"], "desktop" in self.state()), (102, False))

    def test_with_one_only_studio_goes_there_with_its_page_kept_awake(self):
        self.assertEqual(self.start("--desktop", "dod-test")[0], 0)
        ((args, env, desktop),) = self.hidden
        self.assertEqual((args, desktop, len(self.spawned)), ([self.exe], "dod-test", 1))
        flags = env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"].split()
        self.assertEqual(flags, ["--remote-debugging-port=9322", *sl.KEEP_PAGE_AWAKE.split()])
        self.assertEqual((self.state()["studio_pid"], self.state()["desktop"]), (555, "dod-test"))

    def test_a_window_on_the_users_desktop_fails_the_start(self):
        self.shown = True
        code, out = self.start("--desktop", "dod-test")
        self.assertEqual(code, 1)
        self.assertIn("FAIL", out)

    def test_a_studio_that_has_exited_is_not_said_to_be_hidden(self):
        self.exited = True
        code, out = self.start("--desktop", "dod-test")
        self.assertEqual(code, 1)
        self.assertIn("already exited", out)

    def test_a_hidden_studio_whose_page_never_answers_fails_the_start(self):
        self.cdp_up = False
        self.assertEqual(self.start("--desktop", "dod-test")[0], 1)

    def test_stop_ends_a_hidden_studio_without_waiting_for_its_window_to_close(self):
        closed = []
        self.patch(sl, "pid_alive", lambda pid: pid not in self.killed)
        self.patch(sl, "close_windows_of", lambda pid: closed.append(pid) or self.killed.append(pid))
        for more, windows_closed in ((("--desktop", "dod-test"), []), ((), [102])):
            with self.subTest(more=more):
                self.spawned.clear(), self.killed.clear(), closed.clear()
                shutil.rmtree(self.live, ignore_errors=True)
                self.start(*more)
                with contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(sl.main(["stop", str(self.live)]), 0)
                self.assertEqual(closed, windows_closed)
                self.assertEqual(self.killed, [self.state()["studio_pid"], 101])

    def test_the_users_own_desktop_is_refused_before_anything_starts(self):
        for name in ("Default", "winlogon", ""):
            with self.subTest(name=name):
                self.assertEqual(self.start("--desktop", name)[0], 2)
        self.assertEqual((self.spawned, self.live.exists()), ([], False))

    def test_a_studio_that_cannot_start_there_takes_vite_down_with_it(self):
        self.start_fails = OSError(5, "no desktop")
        self.assertEqual(self.start("--desktop", "dod-test")[0], 2)
        self.assertEqual(self.killed, [101])


if __name__ == "__main__":
    unittest.main()
