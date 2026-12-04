import unittest

import compare_columns as cc

try:
    import numpy as np
except ImportError:
    np = None


class PureTests(unittest.TestCase):
    def test_a_lag_keeps_both_spans_inside_the_clip(self):
        for lag, a0, b0, length in cc.lag_spans(10, 3, 1):
            self.assertLessEqual(a0 + length, 10)
            self.assertLessEqual(b0 + length, 10)
            self.assertEqual(b0 - a0, lag)

    def test_lags_with_too_short_an_overlap_are_dropped(self):
        self.assertEqual([s[0] for s in cc.lag_spans(10, 5, 7)], [-3, -2, -1, 0, 1, 2, 3])

    def test_windows_leave_room_for_every_lag(self):
        self.assertEqual(cc.window_starts(20, 4, 3), [3, 7, 11])

    def test_scope_toggles_are_named_in_and_out(self):
        self.assertEqual(cc.toggles([False, True, True, False]), [(1, "in"), (3, "out")])


@unittest.skipIf(np is None, "numpy not installed")
class LagTests(unittest.TestCase):
    def test_a_delayed_copy_is_found_at_its_delay(self):
        rng = np.random.default_rng(1)
        a = rng.random((60, 4, 4)).astype(np.float32)
        b = np.roll(a, 5, axis=0)
        self.assertEqual(cc.best_lag(a, b, 10)[1], 5)


if __name__ == "__main__":
    unittest.main()
