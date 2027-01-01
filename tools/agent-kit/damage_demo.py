r"""Makes a damaged copy of a demo, to test what Studio and the game do with one.

    damage_demo.py cut <demo> <copy>    the copy ends where the directory began and names none:
                                        a recording that never finished
    damage_demo.py zero <demo> <copy>   the whole file, but the header no longer says where the
                                        directory is
    damage_demo.py show <demo>          only prints where the header says the directory is

The demo itself is only read. The copy's name has to start with `dstest_`, as every demo a test
makes (docs/pr_rules.md), and an existing file is never written over. Exit 0 done, 2 refused.
"""
import argparse
import struct
import sys
from pathlib import Path

MAGIC = b"HLDEMO"
HEADER_SIZE = 544
# The header's last four bytes: where the directory starts, 0 in a recording that never finished.
DIRECTORY_OFFSET_POS = 540
TEST_PREFIX = "dstest_"


class Refused(Exception):
    pass


def directory_offset(data):
    """Where the demo's header says its directory starts."""
    if len(data) < HEADER_SIZE or not data.startswith(MAGIC):
        raise Refused("not a GoldSrc demo (no HLDEMO header)")
    return struct.unpack_from("<i", data, DIRECTORY_OFFSET_POS)[0]


def without_offset(data):
    """The demo with its directory offset zeroed."""
    directory_offset(data)
    return data[:DIRECTORY_OFFSET_POS] + bytes(HEADER_SIZE - DIRECTORY_OFFSET_POS) + data[HEADER_SIZE:]


def cut_at_directory(data):
    """The demo as it was before its directory was written."""
    offset = directory_offset(data)
    if not HEADER_SIZE <= offset < len(data):
        raise Refused(f"its directory offset {offset} is not inside the file ({len(data)} bytes): nothing to cut")
    return without_offset(data[:offset])


def write_copy(data, copy):
    """Writes a test's demo, never over a file that is there."""
    if not copy.name.startswith(TEST_PREFIX):
        raise Refused(f"name the copy {TEST_PREFIX}..., not {copy.name}")
    try:
        with open(copy, "xb") as out:
            out.write(data)
    except FileExistsError:
        raise Refused(f"{copy} is already there") from None


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="action", required=True)
    for name in ("cut", "zero"):
        s = sub.add_parser(name)
        s.add_argument("demo", type=Path)
        s.add_argument("copy", type=Path)
    sub.add_parser("show").add_argument("demo", type=Path)
    args = p.parse_args(argv)
    try:
        data = args.demo.read_bytes()
        print(f"{args.demo}: {len(data)} bytes, directory offset {directory_offset(data)}")
        if args.action != "show":
            damaged = cut_at_directory(data) if args.action == "cut" else without_offset(data)
            write_copy(damaged, args.copy)
            print(f"{args.copy}: {len(damaged)} bytes, directory offset 0")
    except (Refused, OSError) as why:
        print(f"REFUSED: {why}")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
