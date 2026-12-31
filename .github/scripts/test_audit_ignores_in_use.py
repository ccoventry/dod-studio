"""audit_ignores_in_use.py fails on an ignore entry the report lacks (#2171).

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import json
import tempfile
import unittest
from pathlib import Path

import audit_ignores_in_use as aiu


def report(vulnerabilities=(), **warnings):
    """A cargo audit --json report with these advisory IDs."""
    return {
        "vulnerabilities": {"found": bool(vulnerabilities), "count": len(vulnerabilities),
                            "list": [{"advisory": {"id": id_}} for id_ in vulnerabilities]},
        "warnings": {kind: [{"advisory": {"id": id_} if id_ else None} for id_ in ids]
                     for kind, ids in warnings.items()},
    }


WORKFLOW = Path(__file__).resolve().parent.parent / "workflows" / "dependency_audit.yml"
CONFIG = {"advisories": {"ignore": ["RUSTSEC-2026-0543", "RUSTSEC-2026-0386"]}}


class WorkflowTests(unittest.TestCase):
    def test_the_weekly_run_audits_dev(self):
        # A schedule starts from main; dev holds what the next release ships.
        self.assertIn("ref: ${{ github.event_name == 'schedule' && 'dev' || '' }}\n", WORKFLOW.read_text(encoding="utf-8"))


class UnusedTests(unittest.TestCase):
    def test_every_entry_reported_passes(self):
        both = report(unmaintained=["RUSTSEC-2026-0543"], unsound=["RUSTSEC-2026-0386"])
        self.assertEqual(aiu.unused(CONFIG, both), [])

    def test_an_entry_the_report_lacks_is_named(self):
        # tokio updated: its unsound warning is gone, its ignore entry is not.
        no_tokio = report(unmaintained=["RUSTSEC-2026-0543"], yanked=[None])
        self.assertEqual(aiu.unused(CONFIG, no_tokio), ["RUSTSEC-2026-0386"])

    def test_a_vulnerability_counts_as_reported(self):
        self.assertEqual(aiu.unused(CONFIG, report(["RUSTSEC-2026-0543", "RUSTSEC-2026-0386"])), [])

    def test_an_empty_ignore_list_passes(self):
        self.assertEqual(aiu.unused({}, report()), [])


class MainTests(unittest.TestCase):
    def run_main(self, config_text, report_text):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "audit.toml").write_text(config_text, encoding="utf-8")
            (Path(tmp) / "report.json").write_text(report_text, encoding="utf-8")
            return aiu.main(["--config", str(Path(tmp) / "audit.toml"), "--report", str(Path(tmp) / "report.json")])

    def test_the_repo_config_parses(self):
        repo = Path(__file__).resolve().parent.parent.parent
        with open(repo / ".cargo" / "audit.toml", "rb") as f:
            ids = aiu.ignored(aiu.tomllib.load(f))
        self.assertTrue(ids)
        self.assertTrue(all(id_.startswith("RUSTSEC-") for id_ in ids))

    def test_main_fails_on_a_stale_entry_and_passes_without_one(self):
        config = '[advisories]\nignore = ["RUSTSEC-2026-0543", "RUSTSEC-2026-0386"]\n'
        self.assertEqual(self.run_main(config, json.dumps(report(unmaintained=["RUSTSEC-2026-0543"]))), 1)
        self.assertEqual(self.run_main(config, json.dumps(
            report(unmaintained=["RUSTSEC-2026-0543"], unsound=["RUSTSEC-2026-0386"]))), 0)

    def test_main_fails_on_a_report_that_is_not_json(self):
        self.assertEqual(self.run_main('[advisories]\nignore = []\n', ""), 1)


if __name__ == "__main__":
    unittest.main()
