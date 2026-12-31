"""game_probe.py's `spectate` step, with the game replaced by a fake.

usage: python -m unittest test_game_probe   (from this folder; any OS: CI runs
it on Linux, as game_probe keeps its Win32 setup behind a check, #1780)
"""
import contextlib
import io
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

import game_probe


class FakeLog:
    """A hook log whose text grows when the fake game gets `+attack`."""

    def __init__(self, lines_per_attack):
        self.lines = []
        self.per_attack = list(lines_per_attack)

    def text(self):
        return "\n".join(self.lines)


class SpectateTests(unittest.TestCase):
    def run_spectate(self, log, index, tries=3, logs_only_with_match_pov=True, on_first_frame=None):
        """`on_first_frame`: a line the fake game logs on the frame after
        Match POV turns on (the camera already on a player), which the probe
        can only see once it has waited (the patched `time.sleep`)."""
        sent = []

        def send(pid, commands, timeout=30):
            sent.extend(commands)
            match_pov = game_probe.SPECTATE_NEEDS in sent
            if commands == ["+attack"] and log.per_attack and (match_pov or not logs_only_with_match_pov):
                log.lines.append(log.per_attack.pop(0))
            return None

        def sleep(_seconds):
            nonlocal on_first_frame
            if on_first_frame and game_probe.SPECTATE_NEEDS in sent:
                log.lines.append(on_first_frame)
                on_first_frame = None

        with mock.patch.object(game_probe, "send_commands", send), mock.patch.object(game_probe.time, "sleep", sleep):
            err = game_probe.spectate(1234, log, index, tries)
        return err, sent

    def test_a_camera_already_on_the_player_is_not_stepped(self):
        # The fix logs "now spectating" a frame after the cvar lands; reading
        # the log at once found nothing and stepped the camera off player 3.
        log = FakeLog(["now spectating idx 4"])
        err, sent = self.run_spectate(log, 3, tries=1, on_first_frame="now spectating idx 3")
        self.assertIsNone(err)
        self.assertNotIn("+attack", sent)

    def test_a_camera_whose_player_was_logged_before_is_not_stepped(self):
        # Match POV already on, camera unmoved: no new line ever comes, and
        # the wait ends with the line already there standing.
        log = FakeLog([])
        log.lines.append("now spectating idx 3")
        err, sent = self.run_spectate(log, 3, tries=1)
        self.assertIsNone(err)
        self.assertNotIn("+attack", sent)

    def test_it_turns_match_pov_on_before_stepping(self):
        # The animation fix logs nothing while Match POV is off, its default
        # since #1770; without the first command this never reaches player 3.
        log = FakeLog(["now spectating idx 2", "now spectating idx 3"])
        err, sent = self.run_spectate(log, 3)
        self.assertIsNone(err)
        self.assertEqual(sent[0], "ds_spec_match_pov 1")

    def test_a_player_never_reached_is_an_error_naming_the_last_seen(self):
        log = FakeLog(["now spectating idx 2"])
        err, _sent = self.run_spectate(log, 9, tries=2)
        self.assertIn("never reached player 9", err)
        self.assertIn("last seen: 2", err)


class PlayCommandTests(unittest.TestCase):
    def test_a_demo_path_with_spaces_stays_one_argument(self):
        self.assertEqual(game_probe.play_command("playdemo", "../Half-Life - X/dod/a"),
                         'playdemo "../Half-Life - X/dod/a"')


class FakeConsole:
    """Answers `volume` the way the game does; config.cfg puts it back `resets` times."""

    def __init__(self, resets=0, answers=True):
        self.lines, self.resets, self.answers = [], resets, answers

    def text(self):
        return "\n".join(self.lines)

    def send(self, _pid, _commands, timeout=30):
        if self.answers:
            value = "0.5" if self.resets else "0"
            self.resets = max(0, self.resets - 1)
            self.lines += [f'"volume" is "{value}"', f'"MP3Volume" is "{value}"']
        return None


class QuietTests(unittest.TestCase):
    def silence(self, console, send=None):
        now = [0.0]
        with mock.patch.object(game_probe, "send_commands", side_effect=send or console.send):
            return game_probe.silence(1, console, clock=lambda: now[0],
                                      sleep=lambda s: now.__setitem__(0, now[0] + s))

    def test_a_volume_that_stays_off_is_confirmed(self):
        self.assertIsNone(self.silence(FakeConsole()))

    def test_a_volume_config_cfg_puts_back_is_turned_off_again(self):
        console = FakeConsole(resets=2)
        self.assertIsNone(self.silence(console))
        self.assertTrue(console.lines[-1].endswith('is "0"'))

    def test_only_the_last_two_answers_count(self):
        both = lambda value: f'"volume" is "{value}"\n"MP3Volume" is "{value}"\n'
        self.assertTrue(game_probe.is_quiet(both("0.5") + both("0") + both("0.000000")))
        self.assertFalse(game_probe.is_quiet(both("0") + both("0") + both("0.5")))
        self.assertFalse(game_probe.is_quiet(both("0")))
        self.assertFalse(game_probe.is_quiet('"volume" is "0"\n"volume" is "0"\n'))

    def test_a_game_that_never_confirms_it_is_an_error(self):
        self.assertIn("never confirmed", self.silence(FakeConsole(answers=False)))

    def test_a_volume_that_never_goes_down_is_an_error(self):
        self.assertIn("never confirmed", self.silence(FakeConsole(resets=100)))

    def test_a_pipe_that_never_opens_is_an_error(self):
        err = self.silence(FakeConsole(), send=lambda *_a, **_k: "could not open the pipe")
        self.assertIn("could not open the pipe", err)

    def test_a_demo_on_the_launch_line_is_refused(self):
        args = SimpleNamespace(quiet=True, at_launch=True)
        with mock.patch.object(game_probe, "WINDOWS", True), self.assertRaises(game_probe.Refused):
            game_probe.preflight(args)


class VolumePutBackTests(unittest.TestCase):
    """A game that quits by itself saves the volume --quiet turned off."""

    BEFORE = b'unbindall\r\nMP3Volume "0.8"\r\nvolume "0.5"\r\nzoom "1"\r\n'

    def put_back(self, after):
        with tempfile.TemporaryDirectory() as tmp:
            config = game_probe.Path(tmp) / "config.cfg"
            config.write_bytes(after)
            note = game_probe.put_volumes_back(config, self.BEFORE)
            return note, config.read_bytes()

    def test_a_quiet_game_that_quit_leaves_its_volume_as_it_was(self):
        note, config = self.put_back(self.BEFORE.replace(b'"0.8"', b'"0"').replace(b'"0.5"', b'"0.000000"'))
        self.assertEqual(config, self.BEFORE)
        self.assertIn("put back", note)

    def test_what_else_the_game_saved_stays(self):
        _, config = self.put_back(b'unbindall\r\nMP3Volume "0"\r\nvolume "0"\r\nzoom "2"\r\n')
        self.assertEqual(config, self.BEFORE.replace(b'zoom "1"', b'zoom "2"'))

    def test_a_file_the_game_did_not_save_is_not_written(self):
        self.assertEqual(self.put_back(self.BEFORE), (None, self.BEFORE))

    def test_a_volume_line_only_one_of_the_two_has(self):
        self.assertEqual(game_probe.with_volumes_of(b'a "1"\n', b'a "1"\nvolume "0"\n'), b'a "1"\n')
        self.assertEqual(game_probe.with_volumes_of(b'volume "1"\n', b'a "1"\n'), b'a "1"\nvolume "1"\r\n')
        self.assertEqual(game_probe.with_volumes_of(b'volume "1"', b'a "1"'), b'a "1"\r\nvolume "1"\r\n')

    def test_a_line_without_an_end_never_runs_into_the_next(self):
        self.assertEqual(game_probe.with_volumes_of(b'zoom "1"\nvolume "0.5"', b'volume "0"\nzoom "1"\n'),
                         b'volume "0.5"\nzoom "1"\n')

    def test_a_file_that_sets_the_volume_twice_and_was_not_saved_is_not_written(self):
        twice = b'volume "0.5"\nvolume "0.7"\n'
        with tempfile.TemporaryDirectory() as tmp:
            config = game_probe.Path(tmp) / "config.cfg"
            config.write_bytes(twice)
            self.assertIsNone(game_probe.put_volumes_back(config, twice))
            self.assertEqual(config.read_bytes(), twice)

    def test_an_install_without_a_config_yet_does_not_start_out_muted(self):
        with tempfile.TemporaryDirectory() as tmp:
            config = game_probe.Path(tmp) / "config.cfg"
            self.assertIsNone(game_probe.put_volumes_back(config, b""))
            config.write_bytes(b'volume "0"\nzoom "1"\n')
            self.assertIn("put back", game_probe.put_volumes_back(config, b""))
            self.assertEqual(config.read_bytes(), b'zoom "1"\n')

    def test_a_linked_config_stays_a_link(self):
        with tempfile.TemporaryDirectory() as tmp:
            shared = game_probe.Path(tmp) / "shared.cfg"
            shared.write_bytes(b'volume "0"\n')
            link = game_probe.Path(tmp) / "config.cfg"
            try:
                link.symlink_to(shared)
            except OSError as why:
                self.skipTest(f"no links here: {why}")
            game_probe.put_volumes_back(link, b'volume "0.5"\n')
            self.assertTrue(link.is_symlink())
            self.assertEqual(shared.read_bytes(), b'volume "0.5"\n')

    def test_a_failed_write_leaves_the_file_whole(self):
        with tempfile.TemporaryDirectory() as tmp:
            config = game_probe.Path(tmp) / "config.cfg"
            config.write_bytes(b'volume "0"\n')
            with mock.patch.object(game_probe.os, "replace", side_effect=OSError("full")):
                note = game_probe.put_volumes_back(config, self.BEFORE)
            self.assertIn("could not be put back", note)
            self.assertEqual(config.read_bytes(), b'volume "0"\n')
            self.assertEqual([p.name for p in game_probe.Path(tmp).iterdir()], ["config.cfg"])

    def test_a_command_that_only_starts_like_it_is_left_alone(self):
        self.assertEqual(game_probe.with_volumes_of(b"", b'volume_x "0"\n'), b'volume_x "0"\n')

    def test_the_report_says_the_run_was_quiet(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = game_probe.Path(tmp)
            report = {"started": "now", "install": "pre", "demo": None, "dll": "x", "account": "test", "steps": [],
                      "crashes": [], "hook_log": "", "console_log": "", "quiet": True,
                      "volume_put_back": "the volume line"}
            game_probe.write_report(report, out)
            text = (out / "report.md").read_text(encoding="utf-8")
        self.assertIn("quiet", text)
        self.assertIn("the volume line", text)


class HookLogPathTests(unittest.TestCase):
    """A test run that read the user's own log would report "no crash" for a run
    that crashed, so the probe reads the folder the game was told to log to."""

    def test_the_log_dir_variable_moves_the_log(self):
        with mock.patch.dict(game_probe.os.environ, {"DOD_STUDIO_LOG_DIR": "/tests/run1"}):
            path = game_probe.hook_log_path()
        self.assertEqual(path.parent, game_probe.Path("/tests/run1"))
        self.assertTrue(path.name.startswith("dodstudio_goldsrc_hooks_"))

    def test_unset_or_empty_keeps_the_default_folder(self):
        with mock.patch.dict(game_probe.os.environ):
            game_probe.os.environ.pop("DOD_STUDIO_LOG_DIR", None)
            game_probe.os.environ.pop("DOD_STUDIO_DATA_DIR", None)
            self.assertEqual(game_probe.hook_log_path().parent, game_probe.APPDATA / "logs")
        with mock.patch.dict(game_probe.os.environ, {"DOD_STUDIO_LOG_DIR": "", "DOD_STUDIO_DATA_DIR": ""}):
            self.assertEqual(game_probe.hook_log_path().parent, game_probe.APPDATA / "logs")

    def test_the_data_folder_variable_moves_the_log_when_no_log_dir_is_set(self):
        # #1923: the hook logs into the data folder it was given.
        env = {"DOD_STUDIO_LOG_DIR": "", "DOD_STUDIO_DATA_DIR": "G:/tests/live/dod-studio"}
        with mock.patch.dict(game_probe.os.environ, env):
            self.assertEqual(game_probe.hook_log_path().parent,
                             game_probe.Path("G:/tests/live/dod-studio") / "logs")
        env["DOD_STUDIO_LOG_DIR"] = "/tests/run1"
        with mock.patch.dict(game_probe.os.environ, env):
            self.assertEqual(game_probe.hook_log_path().parent, game_probe.Path("/tests/run1"))

    def test_a_relative_data_folder_is_ignored_as_the_hook_ignores_it(self):
        env = {"DOD_STUDIO_LOG_DIR": "", "DOD_STUDIO_DATA_DIR": "live/dod-studio"}
        with mock.patch.dict(game_probe.os.environ, env):
            self.assertEqual(game_probe.hook_log_path().parent, game_probe.APPDATA / "logs")


class GameEnvTests(unittest.TestCase):
    """#2038: a probe's game keeps the hook's files in the run's folder, not the user's."""

    OUT = "G:/tests/game-probe/run1"

    def test_the_game_gets_a_data_folder_under_the_probes_output_by_default(self):
        env = game_probe.game_env(self.OUT, owner_data=False, env={"APPDATA": "C:/Roaming"})
        self.assertEqual(env["DOD_STUDIO_DATA_DIR"], str(game_probe.Path(self.OUT) / "dod-studio"))

    def test_owner_data_leaves_the_data_folder_unset(self):
        env = game_probe.game_env(self.OUT, owner_data=True, env={"APPDATA": "C:/Roaming"})
        self.assertNotIn("DOD_STUDIO_DATA_DIR", env)

    def test_a_data_folder_the_environment_already_names_is_kept(self):
        env = game_probe.game_env(self.OUT, owner_data=False, env={"DOD_STUDIO_DATA_DIR": "G:/tests/live/dod-studio"})
        self.assertEqual(env["DOD_STUDIO_DATA_DIR"], "G:/tests/live/dod-studio")

    def test_the_game_always_gets_steams_app_id(self):
        for owner_data in (False, True):
            self.assertEqual(game_probe.game_env(self.OUT, owner_data=owner_data, env={})["SteamAppId"], "30")

    def test_the_hook_log_is_read_from_the_probes_data_folder(self):
        env = game_probe.game_env(self.OUT, owner_data=False, env={})
        self.assertEqual(game_probe.hook_log_path(env).parent,
                         game_probe.Path(self.OUT) / "dod-studio" / "logs")

    def test_a_log_dir_still_moves_the_log_out_of_the_probes_data_folder(self):
        env = game_probe.game_env(self.OUT, owner_data=False, env={"DOD_STUDIO_LOG_DIR": "/tests/logs"})
        self.assertEqual(game_probe.hook_log_path(env).parent, game_probe.Path("/tests/logs"))


    def test_a_relative_data_folder_in_the_environment_is_replaced_by_the_runs(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            env = game_probe.game_env(self.OUT, owner_data=False, env={"DOD_STUDIO_DATA_DIR": "rel\\dod-studio"})
        self.assertEqual(env["DOD_STUDIO_DATA_DIR"], str(game_probe.Path(self.OUT) / "dod-studio"))
        self.assertIn("not a full path", out.getvalue())


class RunLaunchTests(unittest.TestCase):
    """#2038: run() launches the game with game_env's folder and reads the hook log from it."""

    def test_the_game_is_launched_with_the_runs_data_folder_and_its_hook_log_is_read(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = game_probe.Path(tmp).resolve()
            args = SimpleNamespace(out=str(root / "run1"), owner_data=False, fullscreen=False, game="dod",
                                   width=1280, height=720, addons=False, demoedit=False, launch_args="",
                                   demo=None, at_launch=False, quiet=False, install="pre", account_label="test")
            paths = (root, root / "hl.exe", root / "hlae" / "HLAE.exe", root / "afx.dll", root / "hooks.dll")
            clean = {k: v for k, v in game_probe.os.environ.items()
                     if k not in ("DOD_STUDIO_DATA_DIR", "DOD_STUDIO_LOG_DIR")}
            # The hook's full-path test, on this OS's paths, so a temp folder counts as one.
            with mock.patch.dict(game_probe.os.environ, clean, clear=True), \
                    mock.patch.object(game_probe, "PureWindowsPath", game_probe.Path), \
                    mock.patch.object(game_probe, "preflight", return_value=paths), \
                    mock.patch.object(game_probe, "check_account"), \
                    mock.patch.object(game_probe, "pids_named", return_value=set()), \
                    mock.patch.object(game_probe, "find_new_hl", return_value=None), \
                    mock.patch.object(game_probe.time, "sleep"), \
                    mock.patch.object(game_probe.subprocess, "Popen") as popen, \
                    mock.patch.object(game_probe, "Tail", wraps=game_probe.Tail) as tail:
                report, _ = game_probe.run(args)
            self.assertIn("wrote no hook log at", report["no_hook_log"])
            data = root / "run1" / "dod-studio"
            env = popen.call_args.kwargs["env"]
            self.assertEqual(env["DOD_STUDIO_DATA_DIR"], str(data))
            self.assertEqual(env["SteamAppId"], "30")
            self.assertIn(data / "logs", [call.args[0].parent for call in tail.call_args_list])


class AtLaunchCopyTests(unittest.TestCase):
    """run() with --at-launch: its copy of the demo never stays in the game's folder (#2135)."""

    def run_at_launch(self, demo="a-b", **patches):
        """What the game's folder held as the game started, and once the run was over."""
        with tempfile.TemporaryDirectory() as tmp:
            root = game_probe.Path(tmp).resolve()
            (root / "dod").mkdir()
            (root / "dod" / f"{demo}.dem").write_bytes(b"demo")
            args = SimpleNamespace(out=str(root / "run1"), owner_data=False, fullscreen=False, game="dod",
                                   width=1280, height=720, addons=False, demoedit=False, launch_args="",
                                   demo=demo, play="viewdemo", at_launch=True, quiet=False, install="pre",
                                   account_label="test", step=[])
            paths = (root, root / "hl.exe", root / "hlae" / "HLAE.exe", root / "afx.dll", root / "hooks.dll")

            def demos():
                return sorted(p.name for p in (root / "dod").iterdir())

            during = []

            def start(*_args, **_kwargs):
                during.extend(demos())
                if "start_error" in patches:
                    raise patches["start_error"]
                return mock.Mock()

            with mock.patch.object(game_probe, "preflight", return_value=paths), \
                    mock.patch.object(game_probe, "check_account", side_effect=patches.get("account_error")), \
                    mock.patch.object(game_probe, "pids_named", return_value=set()), \
                    mock.patch.object(game_probe, "find_new_hl", return_value=None), \
                    mock.patch.object(game_probe.time, "sleep"), \
                    mock.patch.object(game_probe.subprocess, "Popen", side_effect=start):
                try:
                    game_probe.run(args)
                except (game_probe.Refused, OSError, KeyboardInterrupt):
                    pass
            return during, demos()

    def test_the_copy_is_there_for_the_game_and_gone_after_the_run(self):
        self.assertEqual(self.run_at_launch(), (["a-b.dem", "dstest_probe.dem"], ["a-b.dem"]))

    def test_a_run_refused_or_never_started_leaves_no_copy(self):
        refused = self.run_at_launch(account_error=game_probe.Refused("another account"))
        self.assertEqual(refused, ([], ["a-b.dem"]))
        for error in (OSError("no HLAE"), KeyboardInterrupt()):
            _, after = self.run_at_launch(start_error=error)
            self.assertEqual(after, ["a-b.dem"])

    def test_a_demo_with_the_copys_own_name_is_refused_and_kept(self):
        self.assertEqual(self.run_at_launch(demo="dstest_probe"), ([], ["dstest_probe.dem"]))


class QuietRunTests(unittest.TestCase):
    """run() with --quiet, on a made-up install whose game saves its volume as it quits."""

    def run_quiet(self, silence_error=None, config=None):
        with tempfile.TemporaryDirectory() as tmp:
            root = game_probe.Path(tmp).resolve()
            (root / "dod").mkdir()
            path = root / "dod" / "config.cfg"
            if config is not None:
                path.write_bytes(config)
            args = SimpleNamespace(out=str(root / "run1"), owner_data=False, fullscreen=False, game="dod",
                                   width=1280, height=720, addons=False, demoedit=False, launch_args="",
                                   demo=None, at_launch=False, quiet=True, install="pre", account_label="test",
                                   step=[])
            paths = (root, root / "hl.exe", root / "hlae" / "HLAE.exe", root / "afx.dll", root / "hooks.dll")

            def silence(_pid, _console):
                path.write_bytes(b'volume "0"\nMP3Volume "0"\n')
                return silence_error

            with mock.patch.object(game_probe, "preflight", return_value=paths), \
                    mock.patch.object(game_probe, "check_account"), \
                    mock.patch.object(game_probe, "pids_named", return_value=set()), \
                    mock.patch.object(game_probe, "find_new_hl", return_value=7), \
                    mock.patch.object(game_probe, "alive", return_value=False), \
                    mock.patch.object(game_probe, "silence", side_effect=silence), \
                    mock.patch.object(game_probe.time, "sleep"), \
                    mock.patch.object(game_probe.subprocess, "Popen"):
                report, out = game_probe.run(args)
            return report, path.read_bytes(), (out / game_probe.CONFIG_COPY).read_bytes()

    def test_the_volume_comes_back_and_the_run_keeps_the_file_from_before(self):
        before = b'volume "0.5"\nMP3Volume "0.8"\n'
        report, after, copy = self.run_quiet(config=before)
        self.assertEqual((after, copy), (before, before))
        self.assertTrue(report["quiet"])
        self.assertIn(game_probe.CONFIG_COPY, report["volume_put_back"])

    def test_an_install_without_a_config_does_not_stay_muted(self):
        report, after, _ = self.run_quiet()
        self.assertEqual(after, b"")
        self.assertIn("put back", report["volume_put_back"])

    def test_a_game_that_never_confirmed_it_is_not_reported_as_quiet(self):
        report, _, _ = self.run_quiet(silence_error="its console never confirmed it")
        self.assertFalse(report.get("quiet"))
        self.assertIn("never confirmed", report["error"])


class MissingHookLogTests(unittest.TestCase):
    def test_a_game_that_wrote_no_hook_log_is_named_with_what_to_pass(self):
        path = game_probe.Path("hooks.log")
        self.assertIn("--owner-data", game_probe.missing_hook_log(path, "", owner_data=False))
        self.assertNotIn("--owner-data", game_probe.missing_hook_log(path, "", owner_data=True))
        self.assertIsNone(game_probe.missing_hook_log(path, "hello", owner_data=False))


class PreflightTests(unittest.TestCase):
    def test_off_windows_it_refuses_before_any_win32_call(self):
        with mock.patch.object(game_probe, "WINDOWS", False), \
                mock.patch.object(game_probe, "check_account") as account:
            with self.assertRaises(game_probe.Refused) as caught:
                game_probe.preflight(mock.Mock())
        self.assertIn("only runs on Windows", str(caught.exception))
        account.assert_not_called()


if __name__ == "__main__":
    sys.exit(unittest.main())
