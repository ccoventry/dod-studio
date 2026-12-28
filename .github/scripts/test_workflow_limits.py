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


class ReleaseWaitTests(unittest.TestCase):
    # The slowest release build was 23.2 min (experimental, 23 runs to 2026-12-20).
    SLOWEST_BUILD = 25

    def test_release_jobs_outlast_the_ci_wait_the_build_and_the_symbols(self):
        # require_ci_passed.py waits for running checks before the build. If the
        # wait plus the build passes the job limit, the job is killed mid-release,
        # after release_experimental.yml has deleted experimental-latest (#2155).
        script = (WORKFLOWS.parent / "scripts" / "require_ci_passed.py").read_text(encoding="utf-8")
        default = re.search(r'"--timeout", type=float, default=(\d+)', script)
        self.assertIsNotNone(default, "require_ci_passed.py's --timeout default not found")
        for name in ("release_experimental.yml", "release_stable.yml"):
            text = without_comments((WORKFLOWS / name).read_text(encoding="utf-8"))
            for job, body in jobs(text).items():
                if "require_ci_passed.py" not in body:
                    continue
                with self.subTest(workflow=name, job=job):
                    wait = re.search(r"require_ci_passed\.py[^\n]*--timeout (\d+)", body)
                    minutes = int(wait.group(1) if wait else default.group(1))
                    limit = int(re.search(r"(?m)^    timeout-minutes: (\d+)$", body).group(1))
                    # The steps after the release is out have limits of their own.
                    after = re.split(r"(?m)^      - ", body.split("tauri-apps/tauri-action@", 1)[1])[1:]
                    steps = [re.search(r"(?m)^        timeout-minutes: (\d+)", step) for step in after]
                    self.assertNotIn(None, steps, "a step after the release has no limit")
                    self.assertGreaterEqual(limit, minutes + self.SLOWEST_BUILD + sum(int(s.group(1)) for s in steps))

    def test_both_release_workflows_wait_for_ci(self):
        for name in ("release_experimental.yml", "release_stable.yml"):
            with self.subTest(workflow=name):
                self.assertIn("require_ci_passed.py", (WORKFLOWS / name).read_text(encoding="utf-8"))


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
