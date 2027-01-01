"""The pip pins CI's HD texture tools tests install (#1797): the numpy, Pillow
and SciPy versions of the wheels the app downloads for its own copy of Python
(`WHEELS` in native/src/hd/python.rs), so CI tests the scripts with what ships
and a bump there is tested the same day. Read from the wheel URLs rather than
kept in a second list, which would drift.

usage: python hd_tools_pins.py [--source native/src/hd/python.rs]

Prints one `name==version` per package, space-separated, for `pip install`.
"""

import argparse
import re
import sys
from pathlib import Path

# A wheel file name is `{name}-{version}-{python tag}-...whl` (PEP 427).
WHEEL = re.compile(r"/([A-Za-z0-9_]+)-([0-9][0-9A-Za-z.]*)-cp\d+-[^\"/]*\.whl\"")

# What the HD scripts import, by its name on PyPI.
PACKAGES = ("numpy", "pillow", "scipy")


def pins(text):
    """`name==version` for each of PACKAGES, from python.rs's wheel URLs.

    Raises ValueError unless each package has exactly one wheel there.
    """
    found = {}
    for name, version in WHEEL.findall(text):
        found.setdefault(name.lower(), []).append(version)
    out = []
    for name in PACKAGES:
        versions = found.get(name, [])
        if len(versions) != 1:
            raise ValueError(f"expected one {name} wheel URL, found {len(versions)}")
        out.append(f"{name}=={versions[0]}")
    return out


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--source", default="native/src/hd/python.rs", type=Path)
    args = parser.parse_args(argv)
    try:
        print(" ".join(pins(args.source.read_text(encoding="utf-8"))))
    except (OSError, ValueError) as e:
        sys.exit(f"{args.source}: {e}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
