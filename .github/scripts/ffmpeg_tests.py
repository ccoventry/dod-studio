#!/usr/bin/env python3
"""The Rust tests that need a real FFmpeg, for CI's FFmpeg tests job (#1687).

Every other job runs without an FFmpeg: there these tests are ignored, or
print a skip line and pass, so a green check says nothing about them. The job
runs them by name with one, and then checks that each of them ran.

usage: python ffmpeg_tests.py list               their names, one per line
       python ffmpeg_tests.py check <test log>   fails unless each one passed

The names come from the sources, so a new test needs no edit here:
- one that calls `test_ffmpeg()` (native/src/test_support.rs), which skips it
  without an FFmpeg;
- one ignored with a reason that starts as in FFMPEG_REASONS. A test that also
  needs a graphics card or real takes says so instead, and is left out.
"""
import argparse
import re
import sys
from pathlib import Path

NATIVE = Path(__file__).resolve().parents[2] / "native"
SOURCES = [NATIVE / "src", NATIVE / "tests"]

FFMPEG_REASONS = ("needs FFmpeg: DODSTUDIO_TEST_FFMPEG", "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG")

# A test's attributes and doc comments up to its `fn`, then its body up to the
# closing brace in the column of its `#[test]`, as rustfmt puts it.
TEST = re.compile(
    r"^(?P<indent> *)#\[(?:tokio::)?test(?:\([^)\n]*\))?\]\n"
    r"(?P<attributes>(?:(?P=indent)(?:#\[|///?).*\n)*)"
    r"(?P=indent)(?:async )?fn (?P<name>\w+)\(.*\n"
    r"(?P<body>(?:(?!(?P=indent)\}).*\n)*)",
    re.MULTILINE,
)
IGNORED = re.compile(r'#\[ignore(?: = "(?P<reason>[^"]*)")?\]')


def tests_in(source):
    """The names of the FFmpeg tests in one Rust file's text."""
    names = []
    for test in TEST.finditer(source):
        ignored = IGNORED.search(test["attributes"])
        if ignored:
            wanted = (ignored["reason"] or "").startswith(FFMPEG_REASONS)
        else:
            wanted = re.search(r"\btest_ffmpeg\(\)", test["body"]) is not None
        if wanted:
            names.append(test["name"])
    return names


def source_texts():
    """The text of every Rust file in the crate's sources and tests."""
    return [path.read_text(encoding="utf-8") for folder in SOURCES for path in sorted(folder.rglob("*.rs"))]


def all_tests():
    """Every FFmpeg test's name in the crate, sorted."""
    return sorted(name for text in source_texts() for name in tests_in(text))


def not_passed(names, log):
    """The names with no `test path::name ... ok` line in a cargo test log."""
    passed = {m[1].rsplit("::", 1)[-1] for m in re.finditer(r"(?m)^test (\S+) \.\.\. ok\r?$", log)}
    return [name for name in names if name not in passed]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("list")
    commands.add_parser("check").add_argument("log", type=Path)
    args = parser.parse_args(argv)
    names = all_tests()
    if not names:
        sys.exit(f"no FFmpeg tests found under {NATIVE}")
    if args.command == "list":
        print("\n".join(names))
        return 0
    missing = not_passed(names, args.log.read_text(encoding="utf-8", errors="replace"))
    if missing:
        sys.exit("these FFmpeg tests did not run and pass: " + ", ".join(missing))
    print(f"all {len(names)} FFmpeg tests ran and passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
