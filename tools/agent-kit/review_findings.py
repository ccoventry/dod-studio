"""Reads a PR's `## Review findings` comment and says what is missing from it (docs/pr_rules.md,
"Every review finding gets an outcome before merge"). Used by merge_train.py and merge_batch.py; pure, no `gh`.

The comment's first line is exactly `## Review findings`. What follows is either the single
word `none` and nothing else, or one table holding every finding, with notes before it if
you like and only plain notes after it (no second table, stray row, list or code block):

    | # | Finding | Severity | Outcome |
    |---|---|---|---|
    | 1 | Newest comment picked wrong | high | Fixed in 1a2b3c4: sorts by time, test test_newest |
    | 2 | The release script's date is wrong (unrelated, since #1500) | low | Filed #2273 (1 line) |
    | 3 | A typo in the review report | nit | No effect: the typo is in the report, not the repo |

Every cell is filled, and every Outcome is one of `Fixed in <commit>: <what>, test <name>` or
`Fixed in <commit>: <what>, no test: <reason>` (several commits as `Fixed in <a>, <b>: ...`; each
must be one of the PR's commits when the caller passes them; the test clause is checked only in a
comment posted at or after FIXED_IN_TEST_SINCE, and must end the cell only in one posted at or after
TEST_CLAUSE_ENDS_CELL_SINCE), `Filed #<n>` or `No effect: <reason of three
words or more>`. `Filed #1909` and a `No effect:` that says the step has not run yet are refused: a step still to run
is `Waiting: ...`, which is no outcome. A severity or
placeholder word ("low", "nit", "owner's call", "TBD") is not an outcome, nor a reason.
Only issue comments count (review bodies never: GitHub does not say whether a review is
hidden), by the repo's owner, members and collaborators, and never hidden (minimized) ones.
Of those, the newest comment that has a findings heading of any shape is read: a newer one
whose first line is not exactly the heading stops the check rather than being skipped.
"""
import re
from dataclasses import dataclass
from datetime import datetime, timezone

HEADING = "## Review findings"
HEADER = ("#", "finding", "severity", "outcome")
# GitHub's authorAssociation values for people who can push to the repo.
COUNTED_ASSOCIATIONS = frozenset({"OWNER", "MEMBER", "COLLABORATOR"})
HASH = r"`?[0-9a-f]{7,40}`?"
FIXED = re.compile(rf"fixed in ({HASH}(?:\s*(?:,|and)\s*{HASH})*)\s*:\s*\S", re.IGNORECASE)
# `(?!\w|,\d)`: `Filed #2,273` is not `Filed #2`; a comma before more words is fine.
FILED = re.compile(r"filed #[1-9]\d*(?!\w|,\d)", re.IGNORECASE)
NO_EFFECT = re.compile(r"no effect:\s*(.*)$", re.IGNORECASE)
HEX = re.compile(r"[0-9a-f]{7,40}", re.IGNORECASE)
# A reason that only restates a severity or puts off the answer says nothing.
PLACEHOLDER_REASONS = frozenset({"nit", "low", "medium", "high", "tbd", "todo", "owner's call", "owners call",
                                 "n/a", "none", "-", "later", "see above", "wording"})
MIN_REASON_WORDS = 3
# A test step put on #1909 or still waiting is not run, so it is no outcome (docs/pr_rules.md, "Test steps run before merge").
FILED_CHECKLIST = re.compile(r"filed #1909(?!\d)", re.IGNORECASE)
# Only a reason that STARTS by saying the step has not run: a finished row may use these words
# later ("the bar no longer waits at 0%"). Plain cases only; a passing row is no proof the step ran,
# and the session merging still reads every row.
WAITING_REASON = re.compile(
    r"^(waiting|waits|awaiting|pending|not (yet )?run|not run yet|still open|to be run|deferred|owner will run|on #1909)\b",
    re.IGNORECASE)
# A `Fixed in` row names the test that covers the fix, or says why there is none (#2036): a clause
# `test <name>` (or `tests <a>, <b>`, `e2e test <name>`) or `no test: <reason>` that starts the
# <what> or follows a comma in it, and ends the cell (the names or the reason run to the cell's end).
# A match ends where the names start.
TEST_CLAUSE = re.compile(r"(?:^|,)\s*(?:e2e\s+)?tests?\s+(?=[`\"'\u2018\u201c]?\w)", re.IGNORECASE)
# Words after `test` that say what happened to tests rather than name one ("test added", "tests
# pass", "test step 5 now passes"): such a clause names no test. `(?![\w-])`, not `\b`, so a
# hyphenated name that starts with one (`test pass-through-check`) is still a name.
NOT_A_TEST_NAME = re.compile(
    r"(?:^|,)\s*(?:e2e\s+)?tests?\s+(?:added|updated|pass|passes|passed|green|run|ran|step|steps|still|now"
    r"|covers|covered|ok|fixed|written|included)(?![\w-])",
    re.IGNORECASE)
# What may follow `test`: names to the cell's end, joined by commas or `and`, so `test foo, sorted
# by time` is refused: its clause does not end the cell. A name is one word (`test_newest`,
# `pass-through-check`, `module::name`) or quoted (a name with spaces: `e2e test "keeps order"`), a
# quoted one may follow its file or job (`y.test.js "keeps order"`), and any may end with
# `in <file or job>` (`` test `x` in Source checks ``; also `test in y.test.js`), quoted or at most
# three unquoted words, so a sentence after a one-word name is not read as its place, and a note in
# brackets, which may hold brackets of its own.
QUOTED_NAME = r"""(?:"[^"]+"|'[^']+'|\u2018[^\u2019]+\u2019|\u201c[^\u201d]+\u201d|`[^`]+`)"""
TEST_WORD = r"""[^\s,"'`\u2018\u201c]+"""
TEST_NOTE = r"(?:\s*\((?:[^()]|\([^()]*\))*\))?"
PLACE_WORD = r"""[^\s,;()"'`\u2018\u201c]+"""
TEST_PLACE = rf"(?:{QUOTED_NAME}|{PLACE_WORD}(?:\s+(?!and\b){PLACE_WORD}){{0,2}})"
TEST_NAME = (rf"(?:in\s+{TEST_PLACE}|(?:{TEST_WORD}\s+)?{QUOTED_NAME}|{TEST_WORD})"
             rf"{TEST_NOTE}(?:\s+in\s+{TEST_PLACE}{TEST_NOTE})?")
TEST_NAMES_TO_END = re.compile(rf"{TEST_NAME}(?:\s*(?:,|\band\b)\s*{TEST_NAME})*\s*\.?\s*$")
NO_TEST_CLAUSE = re.compile(r"(?:^|,)\s*no test:\s*(.*)$", re.IGNORECASE)
# A findings comment posted before the test-clause rule merged followed the rule then in force,
# which let a `Fixed in` row name no test, so it is not checked against the new one (the open PRs'
# comments stay valid; the owner sweeps the old rows separately). The cut-over is never before the
# merge, since comments posted before it were written to the old rule; a gap after the merge where
# the new rule is not checked yet is safe.
# The cut-over (#2036): a findings comment posted at or after this UTC midnight needs every
# Fixed in row to name its test; an older one keeps the form it was posted under. docs/pr_rules.md
# and tools/agent-kit/README.md quote the same date (test_the_docs_quote_the_cut_overs_date).
FIXED_IN_TEST_SINCE = datetime(2026, 12, 26, tzinfo=timezone.utc)
# The second cut-over (#2422): a findings comment posted at or after this UTC midnight also needs
# the test clause to end the cell (only test names after `test`, TEST_NAMES_TO_END). One posted
# before it was written to the rule then in force, under which a named test anywhere after a comma
# passed, so it keeps that check. Set to the first 00:00 UTC after #2422 merges, for the same reason
# as FIXED_IN_TEST_SINCE; the docs quote it too (test_the_docs_quote_the_cut_overs_date).
TEST_CLAUSE_ENDS_CELL_SINCE = datetime(2026, 12, 28, tzinfo=timezone.utc)
OUTCOME_HELP = ("`Fixed in <commit>: <what>, test <name>`, `Fixed in <commit>: <what>, no test: <reason>`,"
                " `Filed #<n>` or `No effect: <reason>`")
# The standing lists, never closed and never a new issue: a low or nit unrelated find is filed on
# the noticed list #2273 (docs/pr_rules.md, "Where an unrelated finding goes").
STANDING_LISTS = frozenset({1909, 1936, 2273})
# An issue opened before the noticed-list rule merged (#2268) followed the rule then in force,
# which let any `Filed` row open a new issue, so merge_train.py does not refuse a row filed on one.
NOTICED_LIST_SINCE = datetime(2026, 12, 22, 4, 16, 58, tzinfo=timezone.utc)
# Severity words of a find that goes on the noticed list when the PR did not cause it; a cell that
# also says medium or high is not small.
SMALL_SEVERITIES = frozenset({"low", "nit", "standards", "wording"})
LARGE_SEVERITIES = frozenset({"medium", "high"})
FILED_NUMBERS = re.compile(r"filed (#[1-9]\d*(?:\s*(?:,|and)\s*#[1-9]\d*)*)(?!\w|,\d)", re.IGNORECASE)
ISSUE_NUMBER = re.compile(r"#([1-9]\d*)")
SEVERITY_WORD = re.compile(r"[a-z]+")
# A heading someone meant as this one: any level, any case, any spacing, on any line.
LOOSE_HEADING = re.compile(r"^\s*#{1,6}\s*review findings\b", re.IGNORECASE | re.MULTILINE)
SEPARATOR_CELL = re.compile(r"^:?-+:?$")
FENCE = re.compile(r"^\s*(```|~~~)")
LIST_ITEM = re.compile(r"^\s*([-*+]|\d+[.)])\s+\S")
UNESCAPED_PIPE = re.compile(r"(?<!\\)\|")


@dataclass(frozen=True)
class Comment:
    time: datetime
    body: str
    association: str = "OWNER"
    minimized: bool = False


def parse_time(stamp):
    """A GitHub time (ISO 8601, `Z` or an offset, fractional seconds allowed) as an aware datetime."""
    return datetime.fromisoformat(stamp.replace("Z", "+00:00"))


def comments_from_view(data):
    """`gh pr view --json comments` as Comments, oldest first. Review bodies are not read.
    A comment with no `isMinimized` key counts as hidden, so a gh that stops sending it
    fails closed (the PR is refused) rather than counting hidden comments."""
    found = []
    for item in data.get("comments") or []:
        stamp = item.get("createdAt")
        if not stamp:
            continue
        found.append(Comment(parse_time(stamp), item.get("body") or "", item.get("authorAssociation") or "",
                             bool(item.get("isMinimized", True))))
    return sorted(found, key=lambda c: c.time)


def counted(comments):
    """The comments the check reads: by someone who can push, and not hidden."""
    return [c for c in comments if c.association in COUNTED_ASSOCIATIONS and not c.minimized]


def is_findings(body):
    lines = (body or "").lstrip("﻿").splitlines()
    return bool(lines) and lines[0].strip() == HEADING


def looks_like_findings(body):
    return is_findings(body) or bool(LOOSE_HEADING.search((body or "").lstrip("﻿")))


def newest_findings(comments):
    """Every counted comment with a findings heading of any shape at the newest such time
    (usually one; two posted in the same second are both returned), or []."""
    found = [c for c in counted(comments) if looks_like_findings(c.body)]
    if not found:
        return []
    newest = max(c.time for c in found)
    return [c for c in found if c.time == newest]


def unfenced_lines(text):
    """(line, fenced) for each line of `text`; fence markers count as fenced."""
    lines, fenced = [], False
    for line in text.splitlines():
        if FENCE.match(line):
            lines.append((line, True))
            fenced = not fenced
            continue
        lines.append((line, fenced))
    return lines


def split_table(lines):
    """(table rows, the (line, fenced) pairs after the table) for the first run of
    consecutive pipe lines outside fences; ([], []) when there is none."""
    for start, (line, fenced) in enumerate(lines):
        if not fenced and line.strip().startswith("|"):
            end = start
            while end < len(lines) and not lines[end][1] and lines[end][0].strip().startswith("|"):
                end += 1
            return [line.strip() for line, _f in lines[start:end]], lines[end:]
    return [], []


def cells(row):
    """A table row's cells: one leading and one trailing pipe dropped, split on unescaped pipes."""
    text = row.strip()
    text = text[1:] if text.startswith("|") else text
    if text.endswith("|") and not text.endswith("\\|"):
        text = text[:-1]
    return [cell.strip() for cell in UNESCAPED_PIPE.split(text)]


def is_separator(row):
    parts = cells(row)
    return bool(parts) and all(SEPARATOR_CELL.match(p) for p in parts)


def named_test_problem(what, need_end=True):
    """What is wrong with a `Fixed in` row's <what> (the text after the colon) under the test-clause
    rule, or None: it must hold `test <name>` or `no test: <reason>` at its start or after a comma.
    `need_end`: whether the test clause must also end the cell (False for a comment posted before
    TEST_CLAUSE_ENDS_CELL_SINCE, which any named test passes)."""
    no_test = NO_TEST_CLAUSE.search(what)
    if no_test:
        reason = no_test.group(1).strip().rstrip(".").strip()
        if not reason or reason.lower() in PLACEHOLDER_REASONS:
            return "`Fixed in` row's `no test:` needs a reason (for example `no test: docs wording`), not a placeholder"
        return None
    named = [m for m in TEST_CLAUSE.finditer(what) if not NOT_A_TEST_NAME.match(what, m.start())]
    if named and not need_end:
        return None
    if any(TEST_NAMES_TO_END.match(what, m.end()) for m in named):
        return None
    if named:
        return ("`Fixed in` row's test clause must end the cell: put `, test <name>` last, with only test"
                " names after it, and put a note before it (`sorts by time (re-run on the PC), test x`);"
                " quote a name with spaces (`e2e test \"keeps order\"`), and name its file with `in <file>`")
    return ("`Fixed in` row names no test: end it with `, test <name>` or `, no test: <reason>`"
            " (for example `no test: docs wording`)")


def outcome_problem(cell, commits=None, need_test=True, need_end=True):
    """What is wrong with one Outcome cell, or None. `commits`: the PR's commit hashes, or
    None to skip that check. `need_test`: whether a `Fixed in` row must name its test or say why
    it has none (False for a comment posted before FIXED_IN_TEST_SINCE). `need_end`: as
    named_test_problem's."""
    fixed = FIXED.match(cell)
    if fixed:
        if commits is not None:
            for short in HEX.findall(fixed.group(1)):
                if not any(full.lower().startswith(short.lower()) for full in commits):
                    return f"Outcome names commit {short}, which is not one of this PR's commits"
        if need_test:
            return named_test_problem(cell[cell.index(":", fixed.end(1)) + 1:], need_end)
        return None
    if FILED_CHECKLIST.match(cell):
        return "`Filed #1909` is not an outcome: a test step still to run is `Waiting: ...` and the PR waits"
    if FILED.match(cell):
        return None
    no_effect = NO_EFFECT.match(cell)
    if no_effect:
        reason = no_effect.group(1).strip().rstrip(".").strip()
        if reason.lower() in PLACEHOLDER_REASONS or len(reason.split()) < MIN_REASON_WORDS:
            return f"`No effect:` needs a reason of {MIN_REASON_WORDS} words or more, not a severity or placeholder"
        if WAITING_REASON.match(reason):
            return "`No effect:` cannot start by saying the step has not run yet (waiting, pending, deferred): run it first"
        return None
    return f"Outcome is not {OUTCOME_HELP}"


def row_problem(row, commits=None, need_test=True, need_end=True):
    """What is wrong with one finding row, or None."""
    parts = cells(row)
    if len(parts) != len(HEADER):
        return f"row has {len(parts)} cells, not {len(HEADER)}: {row[:80]}"
    empty = [name for name, cell in zip(HEADER, parts) if not cell]
    if empty:
        return f"row has an empty {empty[0].capitalize()} cell: {row[:80]}"
    problem = outcome_problem(parts[-1], commits, need_test, need_end)
    if problem:
        return f"row's {problem}: {row[:80]}"
    return None


def after_table_problem(rest):
    """Only plain notes may follow the table: no second table or stray row, no list, no code
    block, so no finding sits outside the table unchecked."""
    for line, fenced in rest:
        text = line.strip()
        if fenced:
            return "has a code block after the table (put notes above it, every finding in the table)"
        if text.startswith("|"):
            return "has a second table or a stray row after the table: put every finding in one table"
        if LIST_ITEM.match(line):
            return "has a list after the table: put every finding in the table"
    return None


def body_problem(body, commits=None, need_test=True, need_end=True):
    """What is wrong with a findings comment's text (heading line included), or None.
    `need_test` and `need_end`: as outcome_problem's."""
    lines = unfenced_lines(body.lstrip("﻿"))[1:]
    # "none" means nothing else at all, code blocks included.
    content = [line.strip() for line, _f in lines if line.strip()]
    if len(content) == 1 and content[0].rstrip(".").lower() == "none":
        return None
    rows, rest = split_table(lines)
    if not rows:
        return f"`{HEADING}` has no findings table and is not just the word \"none\""
    if tuple(c.lower() for c in cells(rows[0])) != HEADER:
        return f"`{HEADING}` table's header is not `| # | Finding | Severity | Outcome |`"
    if len(rows) < 2 or not is_separator(rows[1]):
        return f"`{HEADING}` table has no `|---|` separator row under its header"
    data = rows[2:]
    if not data:
        return f"`{HEADING}` table has no finding rows (write just \"none\" if there were none)"
    for row in data:
        problem = row_problem(row, commits, need_test, need_end)
        if problem:
            return f"`{HEADING}` {problem}"
    problem = after_table_problem(rest)
    return f"`{HEADING}` {problem}" if problem else None


def is_small(severity):
    """A Severity cell that names low, nit, standards or wording and not medium or high."""
    words = set(SEVERITY_WORD.findall(severity.lower()))
    return bool(words & SMALL_SEVERITIES) and not words & LARGE_SEVERITIES


def small_filed_numbers(comments):
    """The issue or PR numbers that the newest findings comment's small rows (`is_small`) are
    `Filed` on, every number the row names, the standing lists left out. merge_train.py checks each
    number's age: a small unrelated find goes on the noticed list, never a new issue."""
    numbers = set()
    for comment in newest_findings(comments):
        rows, _rest = split_table(unfenced_lines(comment.body.lstrip("\ufeff"))[1:])
        for row in rows[2:]:
            parts = cells(row)
            if len(parts) != len(HEADER):
                continue
            filed = FILED_NUMBERS.match(parts[3])
            if filed and is_small(parts[2]):
                numbers.update(int(n) for n in ISSUE_NUMBER.findall(filed.group(1)) if int(n) not in STANDING_LISTS)
    return sorted(numbers)


def findings_problem(comments, commits=None):
    """Why the PR's comments don't carry a finished review-findings comment, or None.
    `commits`: the PR's commit hashes, checked against each `Fixed in`; None skips that. A comment
    posted at or after FIXED_IN_TEST_SINCE also needs every `Fixed in` row to name its test, and one
    posted at or after TEST_CLAUSE_ENDS_CELL_SINCE needs that test clause to end the cell."""
    newest = newest_findings(comments)
    if not newest:
        return f"has no comment whose first line is `{HEADING}`"
    for comment in newest:
        if not is_findings(comment.body):
            return (f"the newest comment with a findings heading does not have `{HEADING}` as its exact first"
                    " line (another level, case or suffix, or a blank line or text above it); repost it in the"
                    " exact form")
        problem = body_problem(comment.body, commits, comment.time >= FIXED_IN_TEST_SINCE,
                               comment.time >= TEST_CLAUSE_ENDS_CELL_SINCE)
        if problem:
            return problem
    return None
