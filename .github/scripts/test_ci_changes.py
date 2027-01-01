"""Tests for ci_changes.py's decisions. No git, no network.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import contextlib
import io
import os
import re
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from ci_changes import FFMPEG, HELD_ON_DRAFT, HOOKS, OUTPUTS, WAITS, decide, main  # noqa: E402


def on(paths, event="pull_request", base="dev"):
    result = decide(event, base, paths)
    return {name for name in OUTPUTS if result[name]}


ALL = set(OUTPUTS)


class EverythingTests(unittest.TestCase):
    def test_push_and_prs_into_main_run_everything(self):
        self.assertEqual(on(["docs/a.md"], event="push", base=""), ALL)
        self.assertEqual(on(["docs/a.md"], base="main"), ALL)

    def test_build_inputs_run_everything(self):
        for path in ("Cargo.toml", "native/Cargo.toml", "Cargo.lock", "studio/package.json",
                     "studio/package-lock.json", ".github/workflows/ci.yml", "rust-toolchain.toml",
                     ".cargo/config.toml", "test-fixtures/ci_fixture.dem"):
            self.assertEqual(on(["docs/a.md", path]), ALL, path)

    def test_an_empty_diff_runs_everything(self):
        self.assertEqual(on([]), ALL)


class AreaTests(unittest.TestCase):
    def test_docs_only_runs_nothing(self):
        self.assertEqual(on(["docs/README.md", "CLAUDE.md", "tools/agent-kit/README.md"]), set())

    def test_the_wiki_and_the_lists_it_is_built_from_run_its_tests(self):
        self.assertEqual(on(["docs/wiki/commands/ds_spec_lock.md"]), {"web_python"})
        for path in ("goldsrc-hooks/ui/Commands.txt", "goldsrc-hooks/src/old_names.rs"):
            self.assertIn("web_python", on([path]), path)

    def test_a_readme_inside_a_crate_still_counts_for_the_crate(self):
        self.assertEqual(on(["goldsrc-hooks/README.md"]), {"rust", "hooks"})

    def test_frontend_files_outside_src_run_only_e2e(self):
        self.assertEqual(on(["studio/tests/e2e/a.spec.js", "studio/index.html"]), {"frontend"})

    def test_studio_modules_run_the_web_analyzer_too(self):
        # Its page is bundled with them (#238).
        for path in ("studio/src/analyzer_report.js", "studio/src/strings/analyzer.js", "studio/src/base.css",
                     "studio/vite.config.web.js", "studio/playwright.config.web.js", "studio/tests/web/site.spec.js"):
            self.assertEqual(on([path]), {"frontend", "web_python"}, path)

    def test_frontend_files_a_rust_test_reads_run_rust_too(self):
        self.assertEqual(on(["studio/src/scan_version.js"]), {"frontend", "rust", "web_python"})
        self.assertEqual(on(["studio/src/covered_demos.js"]), {"frontend", "rust", "web_python"})
        self.assertEqual(on(["studio/src/agr_rate.js"]), {"frontend", "rust", "web_python"})

    def test_tauri_backend_is_rust_not_frontend(self):
        self.assertEqual(on(["studio/src-tauri/src/lib.rs", "studio/src-tauri/capabilities/default.json"]), {"rust"})

    def test_tauri_conf_runs_e2e_too(self):
        # The e2e suite serves the app shell with its content security policy (#2157).
        self.assertEqual(on(["studio/src-tauri/tauri.conf.json"]), {"rust", "frontend"})

    def test_native_runs_rust_and_hooks_only_for_the_files_hook_tests_read(self):
        self.assertEqual(on(["native/src/capture_engine.rs"]), {"rust", "ffmpeg"})
        self.assertEqual(on(["native/src/sys/studio_pipe.rs"]), {"rust", "hooks", "ffmpeg"})

    def test_parser_crates_run_rust_hooks_and_wasm(self):
        self.assertEqual(on(["analysis/src/kill.rs"]), {"rust", "hooks", "web_python"})
        self.assertEqual(on(["localizations/dod_english.txt"]), {"rust", "hooks", "web_python"})
        # Every crate, the hook DLL and the wasm build use the lock helper.
        self.assertEqual(on(["lock-recover/src/lib.rs"]), {"rust", "hooks", "web_python"})

    def test_bundled_scripts_count_as_rust(self):
        self.assertEqual(on(["vegas/DoD Studio Nameplates.cs"]), {"rust"})
        self.assertEqual(on(["blender/agr_render.py"]), {"rust", "web_python"})

    def test_python_tools_run_only_the_python_job(self):
        self.assertEqual(on(["tools/agent-kit/merge_train.py"]), {"web_python"})

    def test_hook_tools_python_runs_only_the_python_job(self):
        # Its Hook tools tests step runs goldsrc-hooks/tools/'s tests (#1780);
        # no Rust or 32-bit hook job reads these files (#1798).
        for path in ("goldsrc-hooks/tools/game_probe.py", "goldsrc-hooks/tools/test_name_hw_dll.py",
                     "goldsrc-hooks/tools/crash_report.py"):
            self.assertEqual(on([path]), {"web_python"}, path)

    def test_a_hook_source_beside_a_hook_tool_still_runs_rust_and_hooks(self):
        self.assertEqual(on(["goldsrc-hooks/tools/game_probe.py", "goldsrc-hooks/src/lib.rs"]),
                         {"rust", "hooks", "web_python"})
        self.assertEqual(on(["goldsrc-hooks/ui/Commands.txt"]), {"rust", "hooks", "web_python"})

    def test_hd_scripts_run_the_hd_tools_job(self):
        # Their tests need numpy, Pillow and SciPy, so they have a job of their
        # own (#1797); every .py also runs the Python job's compile step. Rust
        # too: tests in native/src/hd/ read them and the app ships them (#1798).
        self.assertEqual(on(["goldsrc-hooks/tools/hd/models_hd.py"]), {"rust", "web_python", "hd_tools"})
        self.assertIn("hd_tools", on(["goldsrc-hooks/tools/hd/requirements.txt"]))

    def test_the_apps_wheel_list_runs_the_hd_tools_job(self):
        # The job installs the versions python.rs downloads (hd_tools_pins.py).
        self.assertEqual(on(["native/src/hd/python.rs"]), {"rust", "hd_tools", "ffmpeg"})
        self.assertNotIn("hd_tools", on(["native/src/hd/build.rs"]))

    def test_windows_separators_are_normalised(self):
        self.assertEqual(on(["studio\\src\\main.js"]), {"frontend", "web_python"})


class DraftTests(unittest.TestCase):
    MIXED = ["native/src/sys/studio_pipe.rs", "studio/src/main.js"]

    def test_a_draft_runs_only_the_linux_jobs_and_owes_the_rest(self):
        got = decide("pull_request", "dev", self.MIXED, draft=True)
        self.assertEqual({n for n, on_ in got.items() if on_}, {"web_python", "rust_waits", "frontend_waits"})

    def test_a_release_branch_is_treated_as_dev(self):
        # It takes one fix at a time; the PR into main then runs everything.
        for paths in (["docs/a.md"], ["Cargo.lock"], self.MIXED):
            for draft in (False, True):
                with self.subTest(paths=paths, draft=draft):
                    self.assertEqual(decide("pull_request", "release/0.3.0", paths, draft=draft),
                                     decide("pull_request", "dev", paths, draft=draft))

    def test_a_drafts_build_input_change_waits_too(self):
        got = decide("pull_request", "dev", ["Cargo.lock"], draft=True)
        self.assertEqual({n for n, on_ in got.items() if on_},
                         {"web_python", "hd_tools", "rust_waits", "frontend_waits"})

    def test_a_draft_owes_only_what_it_changes(self):
        for paths, waits in ((["docs/a.md"], set()), (["studio/index.html"], {"frontend_waits"}),
                             (["native/src/lib.rs"], {"rust_waits"})):
            got = decide("pull_request", "dev", paths, draft=True)
            self.assertEqual({n for n in WAITS if got[n]}, waits, paths)

    def test_a_ready_pr_a_push_and_a_pr_into_main_never_wait(self):
        for event, base, draft in (("pull_request", "dev", False), ("push", "", False), ("push", "", True),
                                   ("pull_request", "main", True)):
            got = decide(event, base, self.MIXED, draft=draft)
            self.assertFalse(any(got[n] for n in WAITS), (event, base, draft))
            self.assertTrue(all(got[n] for n in HELD_ON_DRAFT), (event, base, draft))

    def test_a_commit_that_had_its_full_tests_skips_them_and_owes_nothing(self):
        got = decide("pull_request", "dev", self.MIXED, tested=True)
        self.assertEqual({n for n, on_ in got.items() if on_}, {"web_python"})
        self.assertTrue(decide("pull_request", "main", self.MIXED, tested=True)["rust"])

    def test_hooks_and_ffmpeg_never_wait_without_rust(self):
        # Only the Rust and page-test aggregators hold a merge back, so a draft
        # that owes only a hooks or FFmpeg run would look finished.
        for pattern in HOOKS + FFMPEG:
            path = pattern + "x" if pattern.endswith("/") else pattern
            got = decide("pull_request", "dev", [path], draft=True)
            self.assertTrue(got["rust_waits"], path)

    def test_ci_holds_the_required_names_back_while_a_draft_owes_them(self):
        ci = (Path(__file__).resolve().parent.parent / "workflows" / "ci.yml").read_text(encoding="utf-8")
        # The required name only on a plain 'false' or a failed `changes`: a lost
        # output or a cancelled run gives the other one, and nothing merges.
        for output, required in (("rust_waits", "Rust workspace tests"), ("frontend_waits", "Frontend e2e tests")):
            self.assertIn(f"    name: ${{{{ (needs.changes.outputs.{output} == 'false' || needs.changes.result == "
                          f"'failure') && '{required}' || '", ci)
        self.assertRegex(ci, r"(?m)^    types: \[opened, synchronize, reopened, ready_for_review\]$")


class LogLineTests(unittest.TestCase):
    def log_line(self, paths, *more):
        with tempfile.TemporaryDirectory() as tmp:
            files = Path(tmp) / "changed.txt"
            files.write_text("".join(p + "\n" for p in paths), encoding="utf-8")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                self.assertEqual(main(["--event", "pull_request", "--base", "dev", "--files", str(files), *more]), 0)
        return err.getvalue().strip()

    def test_a_docs_only_pr_logs_none(self):
        self.assertEqual(self.log_line(["docs/README.md"]), "1 changed files: none")

    def test_the_log_says_a_draft_waits_and_a_tested_commit_is_skipped(self):
        self.assertIn("a draft: the Windows tests wait", self.log_line(["studio/src/main.js"], "--draft", "true"))
        self.assertNotIn("a draft", self.log_line(["docs/a.md"], "--draft", "true"))
        self.assertIn("had its full tests already", self.log_line(["studio/src/main.js"], "--tested", "true"))

    def test_the_log_lists_the_areas_that_run(self):
        self.assertEqual(self.log_line(["studio/src/main.js"]), "1 changed files: frontend, web_python")


class WiringTests(unittest.TestCase):
    def test_every_area_output_is_read_by_ci(self):
        # An output no job reads is dead code (docs_only was, #2175). `everything`
        # is the log's summary line, not a job switch.
        ci = (Path(__file__).resolve().parent.parent / "workflows" / "ci.yml").read_text(encoding="utf-8")
        for name in OUTPUTS:
            if name == "everything":
                continue
            with self.subTest(output=name):
                self.assertIn(f"{name}: ${{{{ steps.areas.outputs.{name} }}}}", ci)
                self.assertIn(f"needs.changes.outputs.{name}", ci)

    def test_changes_hands_every_output_on(self):
        # An output left out reads as empty, and the job that waits for it as
        # not needed.
        changes = job("changes")
        for name in [*OUTPUTS, *WAITS]:
            if name != "everything":
                self.assertIn(f"      {name}: ${{{{ steps.areas.outputs.{name} }}}}\n", changes)

    def test_the_step_passes_the_draft_state_and_asks_only_when_marked_ready(self):
        changes = job("changes")
        self.assertIn("DRAFT: ${{ github.event.pull_request.draft }}\n", changes)
        self.assertIn('--draft "$DRAFT" --tested "$tested"', changes)
        self.assertIn("      checks: read\n", changes)
        self.assertRegex(changes, r'tested=false\n +if \[ "\$ACTION" = "ready_for_review" \]; then\n +tested="\$\(gh api')
        self.assertEqual(changes.count("gh api"), 1)


def job(name):
    """The text of one job of ci.yml."""
    ci = (Path(__file__).resolve().parent.parent / "workflows" / "ci.yml").read_text(encoding="utf-8")
    return re.search(rf"(?ms)^  {name}:\n.*?(?=^  \S|\Z)", ci).group(0)


@unittest.skipUnless(shutil.which("bash"), "needs bash")
class SummaryJobTests(unittest.TestCase):
    """The shell of the two jobs the rulesets require, run as CI runs it."""

    def passes(self, name, **env):
        script = textwrap.dedent(re.search(r"(?ms)^        run: \|\n(.*)", job(name)).group(1))
        return subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script],
                              env={**os.environ, **env}, capture_output=True).returncode == 0

    def rust(self, **changed):
        return self.passes("rust-tests", **{"CHANGES": "success", "PARTS": "success", "CLIPPY": "success",
                                            "HOOKS": "success", "RUST_NEEDED": "true", "HOOKS_NEEDED": "true",
                                            **changed})

    def test_the_summaries_always_run_and_read_every_job_they_answer_for(self):
        # One skipped because a job it needs is red would count as passed.
        for name, needs, env in (
                ("rust-tests", "changes, rust-tests-part, clippy, hooks-32bit",
                 {"CHANGES": "changes.result", "PARTS": "rust-tests-part.result", "CLIPPY": "clippy.result",
                  "HOOKS": "hooks-32bit.result", "RUST_NEEDED": "changes.outputs.rust",
                  "HOOKS_NEEDED": "changes.outputs.hooks"}),
                ("frontend-tests", "changes, frontend-tests-shard",
                 {"SHARDS": "frontend-tests-shard.result", "CHANGES": "changes.result",
                  "NEEDED": "changes.outputs.frontend"})):
            text = job(name)
            self.assertIn(f"    needs: [{needs}]\n    if: always()\n", text)
            for key, value in env.items():
                self.assertIn(f"          {key}: ${{{{ needs.{value} }}}}\n", text)

    def test_the_rust_summary_answers_for_clippy_and_hooks_too(self):
        self.assertTrue(self.rust())
        for name in ("PARTS", "CLIPPY", "HOOKS"):
            for result in ("failure", "cancelled", "skipped"):
                self.assertFalse(self.rust(**{name: result}), (name, result))

    def test_the_rust_summary_takes_a_skip_only_when_it_was_not_needed(self):
        self.assertTrue(self.rust(HOOKS="skipped", HOOKS_NEEDED="false"))
        skipped = {"PARTS": "skipped", "CLIPPY": "skipped", "HOOKS": "skipped"}
        self.assertTrue(self.rust(**skipped, RUST_NEEDED="false", HOOKS_NEEDED="false"))
        self.assertFalse(self.rust(**skipped, RUST_NEEDED="", HOOKS_NEEDED=""))
        self.assertFalse(self.rust(**skipped, RUST_NEEDED="false", HOOKS_NEEDED="false", CHANGES="failure"))

    def test_the_page_test_summary_takes_a_skip_only_when_it_was_not_needed(self):
        for shards, changes, needed, ok in (("success", "success", "true", True), ("failure", "success", "true", False),
                                            ("skipped", "success", "false", True), ("skipped", "success", "true", False),
                                            ("skipped", "failure", "", False), ("success", "failure", "", True)):
            self.assertEqual(self.passes("frontend-tests", SHARDS=shards, CHANGES=changes, NEEDED=needed), ok,
                             (shards, changes, needed))


if __name__ == "__main__":
    unittest.main()
