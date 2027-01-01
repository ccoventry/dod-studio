"""upload_symbols.py, and how the release workflows use it (#2147).

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import contextlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import upload_symbols  # noqa: E402

GITHUB = Path(__file__).resolve().parent.parent
RELEASES = ("release_experimental.yml", "release_stable.yml")
BUILDS = RELEASES + ("release_build_check.yml",)


def workflow(name):
    return (GITHUB / "workflows" / name).read_text(encoding="utf-8")


class FakeCli:
    """Stands in for `subprocess.run`: `ids` gives a file's debug ID, and
    `uploads` the exit code of each upload in turn (None: it hangs)."""

    def __init__(self, ids=None, uploads=(0,), usable=True):
        self.ids = ids or {}
        self.uploads = list(uploads)
        self.usable = usable
        self.commands = []

    def __call__(self, command, **options):
        self.commands.append(command)
        if "check" in command:
            name = Path(command[-1]).name
            found = {
                "variants": [{"debug_id": self.ids.get(name, name.split(".")[0].replace("-", "_").split("_")[0])}],
                "features": "symtab, debug", "is_usable": self.usable, "problem": None if self.usable else "stripped",
            }
            return subprocess.CompletedProcess(command, 0, json.dumps(found), "")
        code = self.uploads.pop(0)
        if code is None:
            raise subprocess.TimeoutExpired(command, options["timeout"])
        return subprocess.CompletedProcess(command, code)


class UploadTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        for program, symbols, sources in upload_symbols.BUILT:
            for name, text in ((program, "MZ"), (symbols, f"...{sources[0]}...")):
                path = self.root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
        # The made-up IDs of the exe and its symbols are the same.
        self.ids = {"dod-studio.exe": "studio", "desktop_studio.pdb": "studio"}

    def run_main(self, cli, what="--upload", token="made-up"):
        """(exit text or None, what it printed)."""
        environment = {"SENTRY_AUTH_TOKEN": token}
        printed, stopped = io.StringIO(), None
        with mock.patch.dict(os.environ, environment), mock.patch.object(upload_symbols.subprocess, "run", cli), \
                contextlib.redirect_stdout(printed):
            try:
                upload_symbols.main(["--cli", "sentry-cli", "--root", str(self.root), what])
            except SystemExit as stop:
                stopped = stop.code
        return stopped, printed.getvalue()

    def test_every_program_goes_with_its_symbols(self):
        cli = FakeCli(self.ids)
        self.assertIsNone(self.run_main(cli)[0])
        sent = [Path(p).name for p in cli.commands[-1][5:]]
        self.assertEqual(sent, ["dod-studio.exe", "desktop_studio.pdb",
                                "dodstudio_goldsrc_hooks.dll", "dodstudio_goldsrc_hooks.pdb"])
        self.assertEqual(cli.commands[-1][1:5], ["debug-files", "upload", "--project", "dod-studio"])

    def test_the_token_is_never_on_the_command_line(self):
        cli = FakeCli(self.ids)
        self.run_main(cli, token="a-secret")
        self.assertNotIn("a-secret", str(cli.commands))

    def test_without_a_token_nothing_is_uploaded_and_the_release_goes_on(self):
        cli = FakeCli(self.ids)
        stopped, printed = self.run_main(cli, token="")
        self.assertIsNone(stopped)
        self.assertIn("::warning::No SENTRY_AUTH_TOKEN", printed)
        self.assertFalse([c for c in cli.commands if "upload" in c])

    def test_a_failed_or_a_hung_try_is_tried_again(self):
        for first in (1, None):
            with self.subTest(first=first):
                cli = FakeCli(self.ids, uploads=(first, 0))
                self.assertIsNone(self.run_main(cli)[0])
                self.assertEqual(cli.uploads, [])

    def test_giving_up_says_so(self):
        self.assertIn("were not uploaded", self.run_main(FakeCli(self.ids, uploads=(1, None)))[0])

    def test_symbols_that_would_not_work_are_refused(self):
        pdb = self.root / "target/release/desktop_studio.pdb"
        with self.subTest("of another build"):
            self.assertIn("is not of the build", self.run_main(FakeCli({**self.ids, pdb.name: "old"}), "--check")[0])
        with self.subTest("unusable"):
            self.assertIn("can't use", self.run_main(FakeCli(self.ids, usable=False), "--check")[0])
        pdb.write_text("core/src/panicking.rs")
        with self.subTest("without our lines"):
            self.assertIn("no line numbers", self.run_main(FakeCli(self.ids), "--check")[0])
        pdb.unlink()
        with self.subTest("missing"):
            self.assertIn("is missing", self.run_main(FakeCli(self.ids), "--check")[0])

    def test_a_check_uploads_nothing(self):
        cli = FakeCli(self.ids)
        self.assertIsNone(self.run_main(cli, "--check")[0])
        self.assertFalse([c for c in cli.commands if "upload" in c])


class WorkflowTests(unittest.TestCase):
    def test_every_release_build_keeps_its_line_numbers(self):
        for name in BUILDS:
            with self.subTest(workflow=name):
                text = workflow(name)
                self.assertIn("      CARGO_PROFILE_RELEASE_DEBUG: line-tables-only\n", text)
                self.assertIn("      CARGO_PROFILE_RELEASE_STRIP: none\n", text)

    def test_only_the_upload_step_gets_the_token(self):
        for path in sorted((GITHUB / "workflows").glob("*.yml")):
            text = path.read_text(encoding="utf-8")
            steps = [s for s in re.split(r"(?m)^      - ", text) if "secrets.SENTRY_AUTH_TOKEN" in s]
            with self.subTest(workflow=path.name):
                self.assertEqual(len(steps), 1 if path.name in RELEASES else 0)
                for step in steps:
                    self.assertTrue(step.startswith("name: Upload the symbols to Sentry\n"))

    def test_the_symbols_never_hold_up_a_release(self):
        for name in RELEASES:
            with self.subTest(workflow=name):
                text = workflow(name)
                after = text[text.index("tauri-apps/tauri-action@"):]
                steps = re.split(r"(?m)^      - ", after)[1:]
                self.assertEqual([re.match("name: (.*)", s).group(1) for s in steps],
                                 ["Keep the symbols", "Install sentry-cli", "Upload the symbols to Sentry"])
                for step in steps:
                    self.assertIn("        continue-on-error: true\n", step)

    def test_what_is_kept_is_what_would_be_uploaded(self):
        files = [f for program, symbols, _ in upload_symbols.BUILT for f in (program, symbols)]
        for name in RELEASES:
            with self.subTest(workflow=name):
                kept = workflow(name).split("          path: |\n", 1)[1].split("          retention-days", 1)[0]
                self.assertEqual(kept.split(), files)
        # The artifact leaves out the folder all of them are in, which the doc
        # has the user make.
        self.assertEqual(os.path.commonpath(files), "target")

    def test_the_tool_is_held_to_a_hash(self):
        lock = json.loads((GITHUB / "sentry_cli" / "package-lock.json").read_text(encoding="utf-8"))
        package = json.loads((GITHUB / "sentry_cli" / "package.json").read_text(encoding="utf-8"))
        for name, version in package["dependencies"].items():
            locked = lock["packages"][f"node_modules/{name}"]
            self.assertEqual(locked["version"], version)
            self.assertTrue(locked["integrity"].startswith("sha512-"))


if __name__ == "__main__":
    unittest.main()
