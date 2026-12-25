"""Checks the symbols a release build made, and uploads them to Sentry (#2147).

A crash report holds addresses. Sentry turns them into function names and lines
with the symbols of the very build that crashed: the `.pdb` files, and the
64-bit exe itself, which says how to walk its stack. They exist only on the
machine that built the release, so the release workflows upload them right
after publishing. Nothing here goes in the app.

`SENTRY_AUTH_TOKEN` is an organization token from Sentry (docs/versioning_and_releases.md,
"Symbols for crash reports"); it names its own organization. Without it nothing is
uploaded and the workflow keeps the files as an artifact instead.

usage: python upload_symbols.py --cli PATH [--root DIR] --check
       python upload_symbols.py --cli PATH [--root DIR] --upload
"""

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

PROJECT = "dod-studio"

# What a release build leaves: each program, its symbols, and source files of
# ours that the symbols name when the build kept line numbers. Without them a
# `.pdb` still has functions, and the lines of Rust's own library. Two of each,
# since a `.pdb` is in pieces and a name can be cut by the end of one.
BUILT = (
    ("target/release/dod-studio.exe", "target/release/desktop_studio.pdb", ("panic_log.rs", "report_send_cmd.rs")),
    (
        "target/i686-pc-windows-msvc/release/dodstudio_goldsrc_hooks.dll",
        "target/i686-pc-windows-msvc/release/dodstudio_goldsrc_hooks.pdb",
        ("panic_log.rs", "crash_dump.rs"),
    ),
)

# The release is out by the time the upload runs, and its files can't be made
# again, so a dropped connection gets another try.
TRIES = 3
SECONDS_PER_TRY = 180


class BadSymbols(Exception):
    """The build's symbols are missing or wouldn't work. The text says why."""


def describe(cli, path):
    """What `sentry-cli` reads in `path`, as its JSON."""
    if not path.is_file():
        raise BadSymbols(f"{path} is missing")
    done = subprocess.run(
        [str(cli), "debug-files", "check", "--json", str(path)], capture_output=True, text=True, encoding="utf-8"
    )
    try:
        return json.loads(done.stdout)
    except ValueError:
        raise BadSymbols(f"sentry-cli can't read {path}: {done.stderr.strip()}") from None


def debug_ids(found):
    return sorted(variant["debug_id"] for variant in found["variants"])


def check(cli, root):
    """The files to upload. Raises BadSymbols unless each program has symbols
    of its own build, with the lines of the source in them."""
    files = []
    for program, symbols, sources in BUILT:
        program, symbols = root / program, root / symbols
        theirs, ours = describe(cli, program), describe(cli, symbols)
        named = symbols.read_bytes()
        if not any(source.encode() in named for source in sources):
            raise BadSymbols(f"{symbols} has no line numbers: was CARGO_PROFILE_RELEASE_DEBUG set for the build?")
        if debug_ids(theirs) != debug_ids(ours):
            raise BadSymbols(f"{symbols} is not of the build that made {program}")
        for path, found in ((program, theirs), (symbols, ours)):
            if not found["is_usable"]:
                raise BadSymbols(f"Sentry can't use {path}: {found['problem']}")
        print(f"{program.name}: symbols in {symbols.name}, {symbols.stat().st_size / 1024 / 1024:.1f} MB")
        files += [program, symbols]
    return files


def upload(cli, files):
    """Whether `files` are at Sentry, after at most TRIES tries."""
    command = [str(cli), "debug-files", "upload", "--project", PROJECT, *map(str, files)]
    for attempt in range(1, TRIES + 1):
        try:
            if subprocess.run(command, timeout=SECONDS_PER_TRY).returncode == 0:
                return True
        except subprocess.TimeoutExpired:
            print(f"No answer in {SECONDS_PER_TRY} s", flush=True)
        print(f"Try {attempt} of {TRIES} failed", flush=True)
    return False


def set_output(name, value):
    """An output of the workflow's step, when this runs in one."""
    if path := os.environ.get("GITHUB_OUTPUT"):
        with open(path, "a", encoding="utf-8") as out:
            out.write(f"{name}={value}\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--cli", required=True, type=Path, help="sentry-cli")
    parser.add_argument("--root", default=".", type=Path, help="the folder that holds target/")
    what = parser.add_mutually_exclusive_group(required=True)
    what.add_argument("--check", action="store_true", help="only check that the symbols would work")
    what.add_argument("--upload", action="store_true", help="check them, then upload them")
    args = parser.parse_args(argv)
    try:
        files = check(args.cli, args.root)
    except BadSymbols as why:
        sys.exit(f"::error::{why}")
    if args.check:
        return
    if not os.environ.get("SENTRY_AUTH_TOKEN"):
        print("::warning::No SENTRY_AUTH_TOKEN secret, so this build's symbols were not uploaded to Sentry. "
              "They are kept as an artifact of this run.")
        return
    if not upload(args.cli, files):
        sys.exit("::error::The symbols were not uploaded to Sentry, so crash reports from this build show "
                 "addresses only. They are kept as an artifact of this run.")
    set_output("uploaded", "true")


if __name__ == "__main__":
    main()
