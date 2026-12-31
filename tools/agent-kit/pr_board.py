r"""Open PRs, oldest first, as one table: what each is waiting on.

    pr_board.py [--limit 200] [--json] [--repo OWNER/NAME]

Per PR: number, age, draft, CI (pass / FAIL / running / none / quick only: a draft
that still owes its full tests, docs/pr_rules.md), whether it is behind
dev or has conflicts, a stacked base (any base other than dev, main or a release
branch: no CI runs on it), whether a test DLL folder `local\test-<n>*\` with a .dll exists in the main
checkout (for the PR's own number or any issue its title or closing references
name, or its body closes with a closing keyword), and the PR body's "Test done" first
line plus any line that says the user is needed. Needs `gh`, signed in. Only reads.
"""
import argparse
import json
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import closing_keywords  # noqa: E402
import gh_util  # noqa: E402
import kit_paths  # noqa: E402

FIELDS = ("number,title,createdAt,isDraft,baseRefName,headRefName,mergeStateStatus,mergeable,"
          "statusCheckRollup,closingIssuesReferences,body")
NEEDS_USER = re.compile(r"needs? the user|for the user|user to (test|run|check|decide)|not tested|untested", re.I)
ISSUE_REF = re.compile(r"#(\d+)")
PASSING = {"SUCCESS", "NEUTRAL", "SKIPPED"}
FAILING = {"FAILURE", "ERROR", "CANCELLED", "TIMED_OUT", "ACTION_REQUIRED", "STARTUP_FAILURE"}


# The end of the names ci.yml's two summary jobs carry while a draft owes the
# Windows tests; the required name of each is then missing.
WAITS = "wait until ready for review"
SUMMARY_CHECKS = ("Rust workspace tests", "Frontend e2e tests")


# ── Pure parts ───────────────────────────────────────────────────────────────

def check_result(check):
    """One rollup entry (a CheckRun or a StatusContext) as pass / fail / running."""
    if check.get("__typename") == "StatusContext":
        state = check.get("state") or ""
        return "pass" if state == "SUCCESS" else "fail" if state in FAILING | {"FAILURE"} else "running"
    if check.get("status") != "COMPLETED":
        return "running"
    conclusion = check.get("conclusion") or ""
    return "pass" if conclusion in PASSING else "fail" if conclusion in FAILING else "running"


def newest_checks(rollup):
    """{name: its newest entry}. GitHub lists every run of the commit, so a run that was
    cancelled when the PR was marked ready stands beside the full one."""
    newest = {}
    for check in rollup or []:
        name = check.get("name") or check.get("context")
        # Not started yet has no time (gh prints year 1 for none): newer than any that has.
        when = check.get("startedAt") or "9999"
        if when.startswith("0001"):
            when = "9999"
        if name not in newest or when >= newest[name][0]:
            newest[name] = (when, check)
    return {name: check for name, (_when, check) in newest.items()}


def owes_full_tests(checks):
    """Whether a "wait until ready for review" check stands without its required one."""
    waiting = any(str(name).endswith(WAITS) for name in checks)
    return waiting and any(name not in checks for name in SUMMARY_CHECKS)


def ci_state(rollup):
    """The PR's CI in one word: FAIL beats running beats quick only beats pass; none
    without checks."""
    checks = newest_checks(rollup)
    if (all(name in checks for name in SUMMARY_CHECKS)
            or "running" in map(check_result, checks.values())):
        # The full run is there or going. A quick run cancelled for it leaves its own names red.
        checks = {name: c for name, c in checks.items() if not str(name).endswith(WAITS)}
    if not checks:
        return "none"
    results = {name: check_result(c) for name, c in checks.items()}
    failed = [name for name, result in results.items() if result == "fail"]
    if failed:
        return "FAIL(" + ",".join(failed)[:40] + ")"
    if "running" in results.values():
        return "running"
    return "quick only" if owes_full_tests(checks) else "pass"


def merge_flags(pr):
    """behind / conflicts / stacked-on-<base>, as GitHub reports them."""
    flags = []
    if pr.get("mergeStateStatus") == "BEHIND":
        flags.append("behind")
    if pr.get("mergeable") == "CONFLICTING" or pr.get("mergeStateStatus") == "DIRTY":
        flags.append("conflicts")
    if not gh_util.is_trunk(pr.get("baseRefName")):
        flags.append(f"stacked on {pr.get('baseRefName')}")
    return flags


def section(body, heading):
    """The lines under a `## <heading>` (any level), up to the next heading."""
    lines, inside = [], False
    for line in (body or "").splitlines():
        if re.match(r"^#{1,6}\s", line):
            if inside:
                break
            inside = line.lstrip("#").strip().lower().startswith(heading.lower())
            continue
        if inside and line.strip():
            lines.append(line.strip())
    return lines


def body_notes(body):
    """(first "Test done" line, lines that say the user is needed)."""
    test_done = section(body, "Test done")
    needs = []
    for line in (body or "").splitlines():
        if not NEEDS_USER.search(line):
            continue
        heading = re.match(r"^#{1,6}\s+(.*)", line)
        if heading:
            # A "## For the user" heading: its first line says what.
            under = section(body, heading.group(1).strip())
            if under:
                needs.append(under[0])
        else:
            needs.append(line.strip())
    return (test_done[0] if test_done else None), needs[:3]


def related_numbers(pr, repo=closing_keywords.THIS_REPO):
    """The PR's number and every issue its title or closing references name, or its body
    closes with a closing keyword (closing_keywords.py)."""
    numbers = {pr["number"]}
    numbers.update(int(n) for n in ISSUE_REF.findall(pr.get("title", "")))
    numbers.update(ref["number"] for ref in pr.get("closingIssuesReferences") or [])
    numbers.update(closing_keywords.closed_issues(pr.get("body"), repo))
    return numbers


def test_dll_folders(numbers, local_dir):
    """Folders `local\\test-<n>` or `test-<n>-*` holding a .dll, for any of `numbers`."""
    found = []
    for folder in sorted(Path(local_dir).glob("test-*")):
        m = re.match(r"test-(\d+)(?:\D|$)", folder.name)
        if m and int(m.group(1)) in numbers and any(folder.glob("*.dll")):
            found.append(folder.name)
    return found


def age_days(created_at, now=None):
    now = now or datetime.now(timezone.utc)
    return (now - datetime.fromisoformat(created_at.replace("Z", "+00:00"))).days


def board_row(pr, local_dir, now=None, repo=closing_keywords.THIS_REPO):
    """Everything the table shows for one PR."""
    test_done, needs = body_notes(pr.get("body"))
    return {
        "number": pr["number"], "title": pr["title"], "age_days": age_days(pr["createdAt"], now),
        "draft": pr.get("isDraft", False), "ci": ci_state(pr.get("statusCheckRollup")),
        "flags": merge_flags(pr), "test_dlls": test_dll_folders(related_numbers(pr, repo), local_dir),
        "test_done": test_done, "needs_user": needs,
    }


def format_row(row):
    head = (f"#{row['number']:<5} {row['age_days']:>3}d {'draft ' if row['draft'] else ''}{row['ci']:<10} "
            f"{' '.join(row['flags']):<14} dll:{','.join(row['test_dlls']) or '-':<12} {row['title'][:80]}")
    lines = [head]
    if row["test_done"]:
        lines.append(f"        test done: {row['test_done'][:140]}")
    lines += [f"        user: {line[:140]}" for line in row["needs_user"]]
    return "\n".join(lines)


# ── Command ──────────────────────────────────────────────────────────────────

def fetch(limit, repo=None):
    cmd = ["gh", "pr", "list", "--state", "open", "--limit", str(limit), "--json", FIELDS]
    if repo:
        cmd += ["--repo", repo]
    out = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8",
                         cwd=str(kit_paths.REPO), check=True).stdout
    return sorted(json.loads(out), key=lambda pr: pr["createdAt"])


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--limit", type=int, default=200)
    p.add_argument("--repo")
    p.add_argument("--json", action="store_true")
    args = p.parse_args(argv)
    local_dir = kit_paths.main_checkout() / "local"
    rows = [board_row(pr, local_dir, repo=args.repo or closing_keywords.THIS_REPO)
            for pr in fetch(args.limit, args.repo)]
    if args.json:
        print(json.dumps(rows, indent=1))
    else:
        print(f"{len(rows)} open PR(s), oldest first")
        for row in rows:
            print(format_row(row))
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
