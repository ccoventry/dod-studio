"""game_probe.py's `spectate` step, with the game replaced by a fake.

usage: python -m unittest test_game_probe   (from this folder; Windows only, as game_probe is)
"""
import sys
import unittest
from unittest import mock

try:
    import game_probe
except (ImportError, AttributeError, OSError):  # not Windows: no winreg or user32
    game_probe = None


class FakeLog:
    """A hook log whose text grows when the fake game gets `+attack`."""

    def __init__(self, lines_per_attack):
        self.lines = []
        self.per_attack = list(lines_per_attack)

    def text(self):
        return "\n".join(self.lines)


@unittest.skipIf(game_probe is None, "game_probe needs Windows")
class SpectateTests(unittest.TestCase):
    def run_spectate(self, log, index, tries=3, logs_only_with_match_pov=True):
        sent = []

        def send(pid, commands, timeout=30):
            sent.extend(commands)
            match_pov = game_probe.SPECTATE_NEEDS in sent
            if commands == ["+attack"] and log.per_attack and (match_pov or not logs_only_with_match_pov):
                log.lines.append(log.per_attack.pop(0))
            return None

        with mock.patch.object(game_probe, "send_commands", send), mock.patch.object(game_probe.time, "sleep"):
            err = game_probe.spectate(1234, log, index, tries)
        return err, sent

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


if __name__ == "__main__":
    sys.exit(unittest.main())
