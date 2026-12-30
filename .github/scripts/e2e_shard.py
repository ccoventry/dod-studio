#!/usr/bin/env python3
"""The page tests one CI job runs: every Nth of the whole list.

Playwright's own `--shard` cuts the list into equal runs of neighbours, and the
slow tests are neighbours: nearly all the new look's `new-*.spec.js` files fell to one
shard, which took 12 minutes on 2026-12-29 while the others took 7. Dealt out
one by one, each job gets its share of every file, with no list of timings to
keep. From `studio/`, in Git Bash:

    npx playwright test --list > all.txt
    python ../.github/scripts/e2e_shard.py all.txt 2/5 > mine.txt
    npx playwright test --test-list mine.txt --list > found.txt
    python ../.github/scripts/e2e_shard.py --check mine.txt found.txt
    npx playwright test --test-list mine.txt

No test is left out quietly: it fails when the list holds another number of
tests than its last line says, and `--check` fails when Playwright doesn't find
one of them. Playwright looks a listed test up by its title and says nothing of
one it can't find, or of the extra ones it takes when a group has the title of
a test, so the check compares the tests and not how many there are.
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


def lost(mine, found):
    """The tests of a shard that Playwright doesn't find by the shard's list."""
    return [test for test in mine if test not in set(found)]


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def check(mine_path, found_path):
    """1, naming them, when Playwright would leave tests of the shard out."""
    missing = lost(read(mine_path).splitlines(), tests(read(found_path)))
    for test in missing:
        print(f"::error::Playwright can't find this test by its title: {test.strip()}")
    if missing:
        print("A title can't hold a \u203a, or start or end with a space (studio/tests/e2e/README.md).")
    return 1 if missing else 0


def main(argv=None):
    # Test names hold characters the Windows console's own encoding lacks.
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    args = sys.argv[1:] if argv is None else argv
    if args[0] == "--check":
        return check(*args[1:])
    path, shard = args
    found = tests(read(path))
    number, of = (int(n) for n in shard.split("/"))
    mine = share(found, number, of)
    print("\n".join(mine))
    print(f"shard {shard}: {len(mine)} of {len(found)} tests", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
