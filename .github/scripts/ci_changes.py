#!/usr/bin/env python3
"""Which of CI's expensive jobs a pull request needs, from the files it changes.

ci.yml's `changes` job runs this first; each expensive job then runs only when
its area changed. A job skipped by its `if:` reports "skipped", which the
rulesets count as passing, and the two aggregator checks (`Rust workspace
tests`, `Frontend e2e tests`) accept a skip only when this job succeeded and
said the area was untouched. Anything this can't decide runs everything.

Everything runs when:
- the event is not a pull request (the push to dev, whose run also saves the
  Rust caches), or the pull request goes into main (a release);
- a file in ALWAYS_ALL changes: the build's own inputs (Cargo manifests and
  lock, npm manifests and lock, toolchain, `.cargo/`), CI itself (`.github/`)
  and the shared test demos.

Usage (CI):

    git diff --name-only --no-renames HEAD^1 HEAD > changed.txt
    python3 .github/scripts/ci_changes.py --event pull_request --base dev \
        --files changed.txt >> "$GITHUB_OUTPUT"

Prints `name=true|false` lines, one per output in OUTPUTS.
"""
import argparse
import fnmatch
import sys

# A path matches a pattern when the pattern ends in `/` and the path starts with
# it, or when the whole path (or, for patterns without a `/`, its file name, so
# `Cargo.toml` is every crate's manifest) matches the glob. In a pattern with a
# `/`, `*` stays inside one folder: `tools/*.py` is not `tools/hd/a.py`.
ALWAYS_ALL = [
    "Cargo.toml", "Cargo.lock",
    "package.json", "package-lock.json",
    "rust-toolchain", "rust-toolchain.toml",
    ".cargo/", ".github/", "test-fixtures/",
]

# Every crate in the workspace, plus what their builds and tests read from
# outside their own folder: `localizations/` (analysis's build script),
# `blender/` and `vegas/` (bundled by tauri.conf.json, which tauri-build checks),
# rustfmt/clippy config, and the frontend files a Rust test reads to
# check a mirrored constant (scan_version.js, agr_rate.js, covered_demos.js,
# watch_in_game_logic.js), and the two pages
# that read the scan event's `scan_id` field (queue_scan.js, rescan_recent.js),
# and the Clear Queue refusals' words the Render tab matches
# (render_clear_refusals.js). A new Rust test that reads a file outside the
# crates adds that path here.
RUST = [
    "*.rs",
    "analysis/", "benchmark/", "dem-patch/", "dod/", "goldsrc-hooks/", "hl-demo-auditor/", "lock-recover/",
    "native/", "source-checks/", "studio/src-tauri/", "web-analyzer/",
    "localizations/", "blender/", "vegas/",
    "rustfmt.toml", "clippy.toml",
    "studio/src/scan_version.js", "studio/src/agr_rate.js", "studio/src/covered_demos.js",
    "studio/src/queue_scan.js", "studio/src/rescan_recent.js",
    "studio/src/render_clear_refusals.js",
    "studio/src/watch_in_game_logic.js",
]
# The hook's own Python tools build into nothing, and only source-checks, which
# runs on every PR, reads any (hook_tool_reads.rs there holds that, #1798). Not
# tools/hd/: tests in native/src/hd/ read its scripts, and the app ships them.
RUST_EXCLUDE = ["goldsrc-hooks/tools/*.py"]

# Hooks 32-bit: the hook crate, the crates it depends on, and the native files
# its tests read (native/src/sys/: the pipe and review-request tables). No Python:
# nothing in the crate reads its tools' scripts, tools/hd/ included (#1798).
HOOKS = [
    "goldsrc-hooks/", "analysis/", "dod/", "dem-patch/", "lock-recover/", "localizations/", "native/src/sys/",
    "rustfmt.toml", "clippy.toml",
]
HOOKS_EXCLUDE = ["goldsrc-hooks/tools/*.py", "goldsrc-hooks/tools/hd/*.py"]

# The Playwright suite: the frontend, its harness and its config. Vitest is not
# here; it reads Rust and web-analyzer files, so it runs on every PR (in
# Frontend lint). tauri.conf.json holds the content security policy the suite
# serves the app shell with (tests/e2e/fixtures.js, #2157).
FRONTEND = ["studio/"]
FRONTEND_EXCLUDE = ["studio/src-tauri/"]
FRONTEND_ALSO = ["studio/src-tauri/tauri.conf.json"]

# Web analyzer and Python: the wasm build's crates, the web analyzer's page and
# tests, and every Python file CI compiles or tests. The page is bundled with
# Studio's report modules and stylesheets (#238); all of studio/src/ rather than
# today's list of them, so a new import needs no edit here. The wiki's pages and
# the two lists build_wiki.py reads are here for test_build_wiki.py.
WEB_AND_PYTHON = [
    "*.py", "web-analyzer/", "analysis/", "dod/", "dem-patch/", "lock-recover/", "localizations/",
    "studio/src/", "studio/tests/web/", "studio/vite.config.web.js", "studio/playwright.config.web.js",
    "docs/wiki/", "goldsrc-hooks/ui/Commands.txt", "goldsrc-hooks/src/old_names.rs",
]

# HD texture tools tests (#1797): the scripts and their tests, and the file
# whose wheel URLs give the versions the job installs (hd_tools_pins.py).
HD_TOOLS = ["goldsrc-hooks/tools/hd/", "native/src/hd/python.rs"]

# FFmpeg tests (#1687): three Windows jobs, so only for the crate that has them.
# What its other crates do can't change an FFmpeg command line.
FFMPEG = ["native/"]

OUTPUTS = ["everything", "rust", "hooks", "frontend", "web_python", "hd_tools", "ffmpeg"]


def matches(path, pattern):
    if pattern.endswith("/"):
        return path.startswith(pattern)
    if "/" in pattern:
        names, globs = path.split("/"), pattern.split("/")
        return len(names) == len(globs) and all(map(fnmatch.fnmatchcase, names, globs))
    return fnmatch.fnmatchcase(path.rsplit("/", 1)[-1], pattern)


def any_match(paths, patterns, exclude=()):
    return any(
        any(matches(p, pat) for pat in patterns) and not any(matches(p, ex) for ex in exclude)
        for p in paths
    )


def decide(event, base, paths):
    """{output name: bool} for these changed paths."""
    paths = [p.strip().replace("\\", "/") for p in paths if p.strip()]
    everything = event != "pull_request" or base != "dev" or not paths or any_match(paths, ALWAYS_ALL)
    if everything:
        return {name: True for name in OUTPUTS}
    areas = {
        "rust": any_match(paths, RUST, RUST_EXCLUDE),
        "hooks": any_match(paths, HOOKS, HOOKS_EXCLUDE),
        "frontend": any_match(paths, FRONTEND, FRONTEND_EXCLUDE) or any_match(paths, FRONTEND_ALSO),
        "web_python": any_match(paths, WEB_AND_PYTHON),
        "hd_tools": any_match(paths, HD_TOOLS),
        "ffmpeg": any_match(paths, FFMPEG),
    }
    return {"everything": False, **areas}


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--event", required=True, help="github.event_name")
    ap.add_argument("--base", default="", help="the pull request's base branch")
    ap.add_argument("--files", required=True, help="file with one changed path per line")
    args = ap.parse_args(argv)
    with open(args.files, encoding="utf-8") as f:
        paths = f.readlines()
    result = decide(args.event, args.base, paths)
    for name in OUTPUTS:
        print(f"{name}={'true' if result[name] else 'false'}")
    # "none" so a docs-only PR's line doesn't end in nothing (#2175).
    areas = ", ".join(n for n in OUTPUTS if result[n]) or "none"
    print(f"{len([p for p in paths if p.strip()])} changed files: {areas}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
