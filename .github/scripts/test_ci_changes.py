"""Tests for ci_changes.py's decisions. No git, no network.

    python -m unittest discover -s .github/scripts -p "test_*.py"
"""

import contextlib
import io
import re
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from ci_changes import OUTPUTS, decide, main  # noqa: E402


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
        self.assertEqual(on(["native/src/capture_engine.rs"]), {"rust"})
        self.assertEqual(on(["native/src/sys/studio_pipe.rs"]), {"rust", "hooks"})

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
        self.assertEqual(on(["goldsrc-hooks/ui/Commands.txt"]), {"rust", "hooks"})

    def test_hd_scripts_run_the_hd_tools_job(self):
        # Their tests need numpy, Pillow and SciPy, so they have a job of their
        # own (#1797); every .py also runs the Python job's compile step. Rust
        # too: tests in native/src/hd/ read them and the app ships them (#1798).
        self.assertEqual(on(["goldsrc-hooks/tools/hd/models_hd.py"]), {"rust", "web_python", "hd_tools"})
        self.assertIn("hd_tools", on(["goldsrc-hooks/tools/hd/requirements.txt"]))

    def test_the_apps_wheel_list_runs_the_hd_tools_job(self):
        # The job installs the versions python.rs downloads (hd_tools_pins.py).
        self.assertEqual(on(["native/src/hd/python.rs"]), {"rust", "hd_tools"})
        self.assertNotIn("hd_tools", on(["native/src/hd/build.rs"]))

    def test_windows_separators_are_normalised(self):
        self.assertEqual(on(["studio\\src\\main.js"]), {"frontend", "web_python"})


class RustReadsTests(unittest.TestCase):
    """A Rust file that compiles in one of the hook's Python tools must have its
    job run when that tool changes, so an exclusion can't outlive its reason (#1798)."""

    INCLUDE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+\.py)"')

    def test_every_script_a_rust_file_includes_runs_its_job(self):
        root = Path(__file__).resolve().parents[2]
        seen = 0
        for crate, area in (("native", "rust"), ("studio/src-tauri", "rust"), ("goldsrc-hooks", "hooks")):
            for source in (root / crate).rglob("*.rs"):
                for name in self.INCLUDE.findall(source.read_text(encoding="utf-8")):
                    script = (source.parent / name).resolve().relative_to(root).as_posix()
                    with self.subTest(source=source.name, script=script):
                        self.assertIn(area, on([script]))
                    seen += 1
        self.assertGreater(seen, 0, "found no include of a script: has the pattern gone stale?")


class LogLineTests(unittest.TestCase):
    def log_line(self, paths):
        with tempfile.TemporaryDirectory() as tmp:
            files = Path(tmp) / "changed.txt"
            files.write_text("".join(p + "\n" for p in paths), encoding="utf-8")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                self.assertEqual(main(["--event", "pull_request", "--base", "dev", "--files", str(files)]), 0)
        return err.getvalue().strip()

    def test_a_docs_only_pr_logs_none(self):
        self.assertEqual(self.log_line(["docs/README.md"]), "1 changed files: none")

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


if __name__ == "__main__":
    unittest.main()
