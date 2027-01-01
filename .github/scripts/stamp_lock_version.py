"""Stamps a workspace package's version into Cargo.lock, as the release
workflows stamp it into its Cargo.toml, so the release still builds with
`--locked` (#2158).

The lock records each workspace member's version. Without this, the stamped
Cargo.toml no longer matches Cargo.lock and any `--locked` cargo command
refuses to build; without `--locked`, cargo may also re-resolve dependencies.

usage: python stamp_lock_version.py --package desktop-studio --version 0.11.0-42 [--lock Cargo.lock]
"""

import argparse
import re
import sys
from pathlib import Path


def stamp(text, package, version):
    """`text` (a Cargo.lock) with `package`'s version set to `version`.

    Raises ValueError unless exactly one `[[package]]` entry has that name.
    """
    pattern = re.compile(
        r'(?m)^(\[\[package\]\]\r?\nname = "' + re.escape(package) + r'"\r?\nversion = ")[^"\r\n]*(")'
    )
    new, count = pattern.subn(lambda m: m.group(1) + version + m.group(2), text)
    if count != 1:
        raise ValueError(f'Cargo.lock has {count} entries named "{package}", expected 1')
    return new


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--package", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--lock", default="Cargo.lock", type=Path)
    args = parser.parse_args(argv)
    if not args.version:
        sys.exit("--version is empty")
    # newline="" both ways keeps the lock's own line endings.
    with open(args.lock, encoding="utf-8", newline="") as f:
        text = f.read()
    try:
        new = stamp(text, args.package, args.version)
    except ValueError as err:
        sys.exit(str(err))
    with open(args.lock, "w", encoding="utf-8", newline="") as f:
        f.write(new)
    print(f"{args.lock}: {args.package} {args.version}")


if __name__ == "__main__":
    main()
