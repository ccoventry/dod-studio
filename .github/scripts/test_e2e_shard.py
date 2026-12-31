"""Tests for e2e_shard.py. No Playwright, no network.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import contextlib
import io
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from e2e_shard import check, lost, share, tests  # noqa: E402

SCRIPT = Path(__file__).resolve().parent / "e2e_shard.py"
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

    def test_a_lost_test_is_named_even_when_an_extra_one_makes_up_the_count(self):
        mine = ["  a.spec.js:1:1 › Repair", "  a.spec.js:9:1 › Render › Retry"]
        found = ["  a.spec.js:1:1 › Repair", "  a.spec.js:4:3 › Repair › inner one"]
        self.assertEqual(lost(mine, found), [mine[1]])
        out = io.StringIO()
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stdout(out):
            paths = [Path(tmp) / "mine.txt", Path(tmp) / "found.txt"]
            paths[0].write_text("\n".join(mine) + "\n", encoding="utf-8")
            paths[1].write_text("\n".join(["Listing tests:", *found, "Total: 2 tests in 1 file"]), encoding="utf-8")
            self.assertEqual(check(*paths), 1)
            # As CI calls it: the exit code is what stops the job.
            done = subprocess.run([sys.executable, str(SCRIPT), "--check", *map(str, paths)], capture_output=True)
            self.assertEqual(done.returncode, 1)
        self.assertIn("a.spec.js:9:1 › Render › Retry", out.getvalue())
        self.assertIn("A title can't hold", out.getvalue())

    def test_extra_tests_are_fine(self):
        self.assertEqual(lost(["  a:1:1 › b"], ["  a:1:1 › b", "  a:2:1 › b › c"]), [])

    def test_the_script_writes_utf8_lines_whatever_the_console(self):
        text = "Listing tests:\n  a.spec.js:1:1 › Été\n  a.spec.js:2:1 › two\nTotal: 2 tests in 1 file\n"
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "all.txt"
            path.write_text(text, encoding="utf-8")
            done = subprocess.run([sys.executable, str(SCRIPT), str(path), "1/2"], capture_output=True, check=True,
                                  env={**os.environ, "PYTHONIOENCODING": "cp1252"})
        self.assertEqual(done.stdout, "  a.spec.js:1:1 › Été\n".encode())

    def test_ci_checks_the_shard_between_the_cut_and_the_run(self):
        ci = CI.read_text(encoding="utf-8")
        cut, checked = ci.index("e2e_shard.py \"$RUNNER_TEMP/all.txt"), ci.index("e2e_shard.py --check")
        run = ci.index('playwright test --test-list "$RUNNER_TEMP/mine.txt"\n')
        self.assertLess(cut, checked)
        self.assertLess(checked, run)

    def test_ci_runs_every_shard_it_cuts(self):
        job = CI.read_text(encoding="utf-8").split("\n  frontend-tests-shard:\n", 1)[1].split("\n  frontend-tests:\n", 1)[0]
        shards = [int(n) for n in re.search(r"shard: \[([\d, ]+)\]", job).group(1).split(",")]
        of = int(re.search(r'e2e_shard\.py \S+ "?\$\{\{ matrix\.shard \}\}/(\d+)', job).group(1))
        self.assertEqual(shards, list(range(1, of + 1)))

    def test_ci_keeps_the_pictures_of_failed_tests(self):
        config = (CI.parents[2] / "studio" / "playwright.config.js").read_text(encoding="utf-8")
        self.assertIn("screenshot: 'only-on-failure'", config)
        # Playwright's own folder for them, which the config leaves as it is.
        self.assertNotIn("outputDir", config)
        job = CI.read_text(encoding="utf-8").split("\n  frontend-tests-shard:\n", 1)[1].split("\n  frontend-tests:\n", 1)[0]
        run, keep = job.index("npx playwright test --test-list"), job.index("uses: actions/upload-artifact@")
        self.assertLess(run, keep)
        self.assertRegex(job[run:], r"if: failure\(\)\n +uses: actions/upload-artifact@")
        self.assertIn("path: studio/test-results/\n", job[keep:])


if __name__ == "__main__":
    unittest.main()
