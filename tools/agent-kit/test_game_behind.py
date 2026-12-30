import argparse
import contextlib
import io
import unittest
from unittest import mock

import game_behind as gb


class FakeWindow:
    """A 640x480 game window that notes what is posted to it."""

    def __init__(self, _pid):
        self.posted = []
        FakeWindow.last = self

    def size(self):
        return 640, 480

    def scan_code(self, _key):
        return 0x50

    def post(self, messages):
        self.posted += messages


def run(*argv):
    """Runs one command on a FakeWindow; returns what was posted."""
    args = gb.parse(list(argv))
    with mock.patch.object(gb, "Window", FakeWindow), contextlib.redirect_stdout(io.StringIO()):
        args.run(args)
    return FakeWindow.last.posted


class ClickTests(unittest.TestCase):
    def test_a_click_moves_there_presses_and_lets_go(self):
        at = (300 << 16) | 200
        self.assertEqual(run("click", "42", "200", "300"),
                         [(gb.WM_MOUSEMOVE, 0, at), (gb.WM_LBUTTONDOWN, 1, at), (gb.WM_LBUTTONUP, 0, at)])

    def test_a_double_click_ends_with_windows_own_message_for_one(self):
        kinds = [message for message, _, _ in run("click", "42", "200", "300", "2")]
        self.assertEqual(kinds[-2:], [gb.WM_LBUTTONDBLCLK, gb.WM_LBUTTONUP])

    def test_a_point_outside_the_window_is_refused(self):
        for x, y in (("640", "0"), ("0", "480")):
            with self.subTest(x=x, y=y), self.assertRaises(gb.Refused):
                run("click", "42", x, y)


class KeyTests(unittest.TestCase):
    def test_an_arrow_key_is_an_extended_key_pressed_and_let_go(self):
        held = 1 | (0x50 << 16) | (1 << 24)
        self.assertEqual(run("key", "42", "down"),
                         [(gb.WM_KEYDOWN, 0x28, held), (gb.WM_KEYUP, 0x28, held | 0xC0000000)])

    def test_backspace_also_sends_its_character(self):
        self.assertIn(gb.WM_CHAR, [message for message, _, _ in run("key", "42", "backspace")])

    def test_a_letter_is_sent_as_its_character(self):
        self.assertEqual(run("key", "42", "y"), [(gb.WM_CHAR, ord("y"), 1)])

    def test_an_unknown_key_name_is_refused_not_typed(self):
        with self.assertRaises(gb.Refused):
            run("key", "42", "f1")

    def test_type_sends_every_character(self):
        self.assertEqual([w for _, w, _ in run("type", "42", "map x")], [ord(c) for c in "map x"])

    def test_text_that_starts_with_a_dash_is_typed_not_read_as_an_option(self):
        self.assertEqual([w for _, w, _ in run("type", "42", "-hello", "you")], [ord(c) for c in "-hello you"])


class CommandTests(unittest.TestCase):
    def sent(self, *argv, answer=None, games=(42,)):
        with mock.patch.object(gb.game_probe, "send_commands", return_value=answer) as send, \
                mock.patch.object(gb.game_probe, "pids_named", return_value=set(games)):
            run_args = gb.parse(["cmd", "42", *argv])
            with contextlib.redirect_stdout(io.StringIO()):
                run_args.run(run_args)
        return send.call_args.args

    def test_a_console_command_goes_over_the_pipe_whole(self):
        self.assertEqual(self.sent("ds_hud_deathmsg", "players"), (42, ["ds_hud_deathmsg players"]))

    def test_a_command_that_starts_with_a_dash_is_not_an_option(self):
        self.assertEqual(self.sent("-attack"), (42, ["-attack"]))

    def test_a_pipe_that_never_opens_is_a_failure(self):
        with self.assertRaises(gb.Failed):
            self.sent("status", answer="could not open the pipe")

    def test_a_command_to_no_game_is_refused_without_waiting_for_a_pipe(self):
        with self.assertRaises(gb.Refused):
            self.sent("status", games=())

    def test_nothing_to_send_is_a_usage_error(self):
        for argv in (["cmd", "42"], ["type", "42"], ["type", "42", ""]):
            with self.subTest(argv=argv), contextlib.redirect_stderr(io.StringIO()), \
                    self.assertRaises(SystemExit):
                gb.parse(argv)


class PidTests(unittest.TestCase):
    def test_a_pid_that_is_no_game_is_refused(self):
        with mock.patch.object(gb.game_probe, "pids_named", return_value={7}), self.assertRaises(gb.Refused):
            gb.Window(42)

    def test_a_game_without_a_window_is_a_failure(self):
        with mock.patch.object(gb.game_probe, "pids_named", return_value={42}), \
                mock.patch.object(gb.game_probe, "game_hwnd", return_value=None), self.assertRaises(gb.Failed):
            gb.Window(42)

    def test_a_refusal_is_exit_code_2_and_a_failure_1(self):
        for error, code in ((gb.Refused("x"), 2), (gb.Failed("x"), 1)):
            args = argparse.Namespace(run=mock.Mock(side_effect=error))
            with self.subTest(code=code), mock.patch.object(gb, "parse", return_value=args), \
                    mock.patch.object(gb.os, "name", "nt"), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(gb.main([]), code)


class OutputTests(unittest.TestCase):
    def test_text_outside_the_consoles_encoding_is_no_error(self):
        out = io.TextIOWrapper(io.BytesIO(), encoding="cp1252")
        with mock.patch.object(gb, "Window", FakeWindow), mock.patch.object(gb.os, "name", "nt"), \
                contextlib.redirect_stdout(out):
            self.assertEqual(gb.main(["type", "42", "\u0436"]), 0)


class PictureTests(unittest.TestCase):
    def test_one_colour_throughout_is_flat(self):
        self.assertTrue(gb.is_flat([(0, 0), (12, 12), (0, 0)]))
        self.assertFalse(gb.is_flat([(0, 0), (0, 255), (0, 0)]))


if __name__ == "__main__":
    unittest.main()
