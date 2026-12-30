"""The weekly code scan stays off PRs and pushes, and scans dev.

GitHub runs 20 jobs at once for this repo, so a scan on every push would hold
the merges up. A scheduled run belongs to main, so without `ref` and `sha` it
would file dev's results under main. These read the workflow as text (no YAML
package needed).

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_workflow_limits import WORKFLOWS, without_comments  # noqa: E402


class CodeScanTests(unittest.TestCase):
    def setUp(self):
        self.text = without_comments((WORKFLOWS / "code_scan.yml").read_text(encoding="utf-8"))

    def test_it_runs_only_weekly_or_by_hand(self):
        triggers = self.text.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertEqual(re.findall(r"""(?m)^  ['"]?([\w-]+)['"]?:""", triggers), ["schedule", "workflow_dispatch"])
        # One time on one weekday.
        self.assertEqual(len(re.findall(r"cron:", triggers)), 1)
        self.assertRegex(triggers, r'cron: "\d+ \d+ \* \* [0-6]"')

    def test_it_saves_nothing_to_the_actions_cache(self):
        self.assertRegex(self.text, r"(?m)^      CODEQL_OVERLAY_DATABASE_MODE: none$")
        self.assertRegex(self.text, r"(?m)^          trap-caching: false$")

    def test_it_scans_dev_and_files_the_results_under_dev(self):
        checkout = self.text.split("uses: actions/checkout@", 1)[1].split("\n      - ", 1)[0]
        self.assertRegex(checkout, r"(?m)^          ref: dev$")
        analyze = self.text.split("uses: github/codeql-action/analyze@", 1)[1]
        self.assertRegex(analyze, r"(?m)^          ref: refs/heads/dev$")
        self.assertRegex(analyze, r"(?m)^          sha: \$\{\{ steps\.scanned\.outputs\.sha \}\}$")


if __name__ == "__main__":
    unittest.main()
