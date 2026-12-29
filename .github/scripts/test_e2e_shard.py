"""Tests for e2e_shard.py. No Playwright, no network.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from e2e_shard import share, tests  # noqa: E402

CI = Path(__file__).resolve().parent.parent / "workflows" / "ci.yml"


def listing(count, total=None):
    lines = [f"  a.spec.js:{n}:3 › group › test {n}" for n in range(count)]
    return "\n".join(["Listing tests:", *lines, f"Total: {count if total is None else total} tests in 1 file", ""])


class E2eShardTests(unittest.TestCase):
    def test_the_shards_hold_every_test_once(self):
        found = tests(listing(23))
        dealt = [t for n in range(1, 6) for t in share(found, n, 5)]
        self.assertEqual(sorted(dealt), sorted(found))
        self.assertEqual({len(share(found, n, 5)) for n in range(1, 6)}, {4, 5})

    def test_neighbours_go_to_different_shards(self):
        self.assertEqual([t[-1] for t in share(tests(listing(9)), 2, 4)], ["1", "5"])

    def test_one_test_reads_too(self):
        self.assertEqual(len(tests("Listing tests:\n  a.spec.js:1:1 › one\nTotal: 1 test in 1 file\n")), 1)

    def test_a_list_that_does_not_add_up_fails(self):
        for text in ("", "Listing tests:\nTotal: 0 tests in 0 files\n", listing(5, total=6),
                     listing(5).rsplit("Total", 1)[0]):
            with self.subTest(text=text[-40:]), self.assertRaises(ValueError):
                tests(text)

    def test_a_shard_past_the_last_fails(self):
        for number in (0, 6):
            with self.assertRaises(ValueError):
                share(["a"], number, 5)

    def test_ci_runs_every_shard_it_cuts(self):
        job = CI.read_text(encoding="utf-8").split("\n  frontend-tests-shard:\n", 1)[1].split("\n  frontend-tests:\n", 1)[0]
        shards = [int(n) for n in re.search(r"shard: \[([\d, ]+)\]", job).group(1).split(",")]
        of = int(re.search(r'e2e_shard\.py \S+ "?\$\{\{ matrix\.shard \}\}/(\d+)', job).group(1))
        self.assertEqual(shards, list(range(1, of + 1)))


if __name__ == "__main__":
    unittest.main()
