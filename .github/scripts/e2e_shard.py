#!/usr/bin/env python3
"""The page tests one CI job runs: every Nth of the whole list.

Playwright's own `--shard` cuts the list into equal runs of neighbours, and the
slow tests are neighbours: the new look's `new-*.spec.js` files all fell to one
shard, which took 12 minutes on 2026-12-29 while the others took 7. Dealt out
one by one, each job gets its share of every file, with no list of timings to
keep.

    npx playwright test --list > all.txt
    python .github/scripts/e2e_shard.py all.txt 2/5 > mine.txt
    npx playwright test --test-list mine.txt

Fails when the list can't be read or holds another number of tests than its
last line says, so no test is left out quietly.
"""
import re
import sys

TEST = re.compile(r"^  \S.* › ")
TOTAL = re.compile(r"^Total: (\d+) tests? in \d+ files?$")


def tests(listing):
    """The test lines of `playwright test --list`, in its order."""
    lines = listing.splitlines()
    found = [line for line in lines if TEST.match(line)]
    totals = [int(m.group(1)) for m in map(TOTAL.match, lines) if m]
    if not found or totals != [len(found)]:
        raise ValueError(f"read {len(found)} tests, but Playwright's list says {totals or 'no total'}")
    return found


def share(found, number, of):
    """Every `of`-th test, from the `number`-th (counted from 1)."""
    if not 1 <= number <= of:
        raise ValueError(f"shard {number}/{of} doesn't exist")
    return found[number - 1::of]


def main(argv=None):
    path, shard = argv or sys.argv[1:]
    with open(path, encoding="utf-8") as f:
        found = tests(f.read())
    number, of = (int(n) for n in shard.split("/"))
    mine = share(found, number, of)
    # Test names hold characters the Windows console's own encoding lacks.
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    print("\n".join(mine))
    print(f"shard {shard}: {len(mine)} of {len(found)} tests", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
