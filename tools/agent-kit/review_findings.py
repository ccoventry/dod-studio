"""Reads a PR's `## Review findings` comment and says what is missing from it (CLAUDE.md,
"Every review finding gets an outcome before merge"). Used by merge_train.py; pure, no `gh`.

The comment's first line is exactly `## Review findings`. What follows is either the single
word `none`, or a table (text before it is fine):

    | # | Finding | Severity | Outcome |
    |---|---|---|---|
    | 1 | Newest comment picked wrong | high | Fixed in 1a2b3c4: sorts by time, test test_newest |
    | 2 | Bot comments count | low | Filed #1700 |
    | 3 | Typo in a comment | nit | No effect: comment text only, fixed in the next docs PR |

Every cell is filled, and every Outcome starts with one of `Fixed in <commit>`, `Filed #<n>`
or `No effect: <reason>`. A severity word ("low", "nit", "owner's call") is not an outcome.
Only comments and review bodies by the repo's owner, members and collaborators count, hidden
(minimized) ones never, and of those the newest by time is the one that is read.
"""
import re
from dataclasses import dataclass
from datetime import datetime

HEADING = "## Review findings"
HEADER = ("#", "finding", "severity", "outcome")
# GitHub's authorAssociation values for people who can push to the repo.
COUNTED_ASSOCIATIONS = frozenset({"OWNER", "MEMBER", "COLLABORATOR"})
OUTCOME_FORMS = (
    re.compile(r"fixed in `?[0-9a-f]{7,40}`?(?![0-9a-z])", re.IGNORECASE),
    re.compile(r"filed #\d+(?!\w)", re.IGNORECASE),
    # The reason has to say something: at least one word of three letters.
    re.compile(r"no effect:.*[a-z]{3}", re.IGNORECASE),
)
OUTCOME_HELP = "`Fixed in <commit>`, `Filed #<n>` or `No effect: <reason>`"
# A heading someone meant as this one: any level, any case, any spacing.
LOOSE_HEADING = re.compile(r"^\s*#{1,6}\s*review findings\b", re.IGNORECASE | re.MULTILINE)
SEPARATOR_CELL = re.compile(r"^:?-+:?$")
FENCE = re.compile(r"^\s*(```|~~~)")
UNESCAPED_PIPE = re.compile(r"(?<!\\)\|")


@dataclass(frozen=True)
class Comment:
    time: datetime
    body: str
    association: str = "OWNER"
    minimized: bool = False


def _when(stamp):
    return datetime.fromisoformat(stamp.replace("Z", "+00:00"))


def comments_from_view(data):
    """`gh pr view --json comments,reviews` as Comments, oldest first. Issue comments carry
    `createdAt`, reviews `submittedAt`; a review not yet submitted (no time) is left out."""
    found = []
    for item, stamp in [(c, c.get("createdAt")) for c in data.get("comments") or []] + \
                       [(r, r.get("submittedAt")) for r in data.get("reviews") or []]:
        if not stamp:
            continue
        found.append(Comment(_when(stamp), item.get("body") or "", item.get("authorAssociation") or "",
                             bool(item.get("isMinimized"))))
    return sorted(found, key=lambda c: c.time)


def counted(comments):
    """The comments the check reads: by someone who can push, and not hidden."""
    return [c for c in comments if c.association in COUNTED_ASSOCIATIONS and not c.minimized]


def is_findings(body):
    lines = (body or "").lstrip("﻿").splitlines()
    return bool(lines) and lines[0].strip() == HEADING


def newest_findings(comments):
    """The newest counted comment whose first line is the heading, or None."""
    found = [c for c in counted(sorted(comments, key=lambda c: c.time)) if is_findings(c.body)]
    return found[-1] if found else None


def unfenced_lines(text):
    """The lines of `text` outside ``` / ~~~ code blocks."""
    lines, fenced = [], False
    for line in text.splitlines():
        if FENCE.match(line):
            fenced = not fenced
            continue
        if not fenced:
            lines.append(line)
    return lines


def first_table(lines):
    """The first run of consecutive lines starting with a pipe, stripped."""
    rows = []
    for line in lines:
        if line.strip().startswith("|"):
            rows.append(line.strip())
        elif rows:
            break
    return rows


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


def is_outcome(cell):
    return any(form.match(cell) for form in OUTCOME_FORMS)


def row_problem(row):
    """What is wrong with one finding row, or None."""
    parts = cells(row)
    if len(parts) != len(HEADER):
        return f"row has {len(parts)} cells, not {len(HEADER)}: {row[:80]}"
    empty = [name for name, cell in zip(HEADER, parts) if not cell]
    if empty:
        return f"row has an empty {empty[0].capitalize()} cell: {row[:80]}"
    if not is_outcome(parts[-1]):
        return f"row's Outcome is not {OUTCOME_HELP}: {row[:80]}"
    return None


def body_problem(body):
    """What is wrong with a findings comment's text (heading line included), or None."""
    lines = unfenced_lines(body.lstrip("﻿"))[1:]
    content = [line.strip() for line in lines if line.strip()]
    if len(content) == 1 and content[0].rstrip(".").lower() == "none":
        return None
    rows = first_table(lines)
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
        problem = row_problem(row)
        if problem:
            return f"`{HEADING}` {problem}"
    return None


def findings_problem(comments):
    """Why the PR's comments don't carry a finished review-findings comment, or None."""
    newest = newest_findings(comments)
    if newest is None:
        hint = ""
        if any(LOOSE_HEADING.search(c.body or "") for c in counted(comments)):
            hint = f" (one has a findings heading, but its first line is not exactly `{HEADING}`)"
        return f"has no comment whose first line is `{HEADING}`{hint}"
    return body_problem(newest.body)
