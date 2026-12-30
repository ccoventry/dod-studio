#!/usr/bin/env python3
"""Whether a commit already had its full tests, from its check runs on stdin.

A session gets a draft's full tests by marking the PR ready for review and then
back to draft (docs/pr_rules.md). When the PR is marked ready for good, its
commit has not changed, so ci.yml's `changes` job asks this first and does not
run the Windows jobs a second time.

    gh api "repos/$REPO/commits/$SHA/check-runs?per_page=100" | python3 .github/scripts/full_run_done.py

Prints `true` only when every check in FULL_RUN has a result, the newest result
of each that ran passed, and no FFmpeg test is red. Anything else, unreadable
input included, prints `false`, and the tests run.
"""
import json
import sys

# The two aggregators report under these names only in a run that did not wait
# (ci.yml), so their presence is what tells a full run from a draft's quick one.
FULL_RUN = {"Rust workspace tests", "Frontend e2e tests", "Clippy", "Hooks 32-bit"}
ALSO_NOT_RED = "FFmpeg tests"
ACTIONS = "github-actions"
PASSED = {"success", "skipped"}


def newest(check_runs):
    """{name: its newest GitHub Actions check run}. One that ran counts before a
    newer skipped one: a draft's quick run skips Clippy, and must not hide that
    the full run before it left Clippy red."""
    def rank(run):
        return run["conclusion"] != "skipped", run["id"]

    found = {}
    for run in check_runs:
        if (run.get("app") or {}).get("slug") != ACTIONS:
            continue
        name = run["name"]
        if "${{" in name:  # a matrix job cancelled before it split: a run that splits it reports under other names
            continue
        if name not in found or rank(run) > rank(found[name]):
            found[name] = run
    return found


def full_run_done(data):
    runs = data["check_runs"]
    # More than one page: a newer red result could be on the one not read.
    if data["total_count"] > len(runs):
        return False
    results = {name: run["conclusion"] for name, run in newest(runs).items()}
    asked = FULL_RUN | {name for name in results if name.startswith(ALSO_NOT_RED)}
    return all(results.get(name) in PASSED for name in asked)


def main():
    try:
        done = full_run_done(json.load(sys.stdin))
    except (ValueError, KeyError, TypeError) as e:
        print(f"the commit's check runs can't be read ({e!r}): running the full tests", file=sys.stderr)
        done = False
    print("true" if done else "false")
    return 0


if __name__ == "__main__":
    sys.exit(main())
