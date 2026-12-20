"""Every CI job has a time limit, and a PR's newer push cancels its older run (#2155).

Without `timeout-minutes` a hung job runs to GitHub's 6-hour default and holds
the merge train. These read the workflow files as text (no YAML package needed).

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import re
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parent.parent / "workflows"


def without_comments(text):
    return re.sub(r"(?m)^\s*#.*\n", "", text)


def jobs(text):
    """{job id: its text} of a workflow: the two-space keys under `jobs:`."""
    body = text.split("\njobs:\n", 1)[1]
    parts = re.split(r"(?m)^  ([\w-]+):\n", body)
    return dict(zip(parts[1::2], parts[2::2]))


class TimeoutTests(unittest.TestCase):
    def test_every_job_in_every_workflow_has_a_time_limit(self):
        paths = sorted(WORKFLOWS.glob("*.yml"))
        self.assertTrue(paths)
        for path in paths:
            for job, text in jobs(without_comments(path.read_text(encoding="utf-8"))).items():
                with self.subTest(workflow=path.name, job=job):
                    limit = re.search(r"(?m)^    timeout-minutes: (\d+)$", text)
                    self.assertIsNotNone(limit, "no job-level timeout-minutes")
                    # At least 10 so a slow runner doesn't fail a healthy job; at
                    # most an hour, well short of GitHub's six.
                    self.assertGreaterEqual(int(limit.group(1)), 10)
                    self.assertLessEqual(int(limit.group(1)), 60)


class ConcurrencyTests(unittest.TestCase):
    def setUp(self):
        text = without_comments((WORKFLOWS / "ci.yml").read_text(encoding="utf-8"))
        self.head = text.split("\njobs:\n", 1)[0] + "\n"

    def test_ci_cancels_only_a_pull_requests_older_runs(self):
        block = re.search(r"(?m)^concurrency:\n((?:  .*\n)+)", self.head)
        self.assertIsNotNone(block, "ci.yml has no workflow-level concurrency group")
        # A dev push's run saves the Rust cache, so it is never cancelled.
        self.assertIn("cancel-in-progress: ${{ github.event_name == 'pull_request' }}", block.group(1))
        # Per PR, and per commit otherwise, so two dev pushes never share a group
        # (a second pending run would replace the first).
        self.assertIn("github.event.pull_request.number || github.sha", block.group(1))


if __name__ == "__main__":
    unittest.main()
