r"""The issues a PR body closes with GitHub's closing keywords, for close_issues_on_dev.yml.

    gh pr view N --json body -q .body | python -I tools/agent-kit/closing_keywords.py --repo ccoventry/dod-studio

GitHub reads `Closes #12` in a PR body only for a PR into the default branch (`main`), and every PR
here goes into `dev`, so the workflow reads the body itself. Prints each issue number the body
closes, one per line, smallest first; nothing when it closes none.

What counts: a keyword (`close`, `closes`, `closed`, `fix`, `fixes`, `fixed`, `resolve`, `resolves`,
`resolved`, any case) that starts a line, a sentence or a clause, then a space or a colon on the
same line, then one issue of this repo: `#12`, `<this repo>#12` or
`https://github.com/<this repo>/issues/12`. A line may open with spaces, list markers (`- `, `1. `),
a task-list box (`[ ] `, `[x] `) and `**` before the keyword; a sentence starts after `.`, `!`,
`?`, `;` or `:` and a space (not after `e.g.`, `i.e.`, `vs.` or `cf.`), or straight after `(` or
`[`. A clause starts after `,` and a space, or after a dash (`—`, `–` or ` - `) and a space, but
there only `closes`, `fixes` and `resolves` count: a clause there as often tells of a fix
(`The crash, fixed #12 last week, came back`). So `Closes #12`, `- Fixes #12`, `- [x] Fixes #12`,
`Done. Fixed #12`, `Closes #11, closes #12`, `Toast — closes #12` and `(Closes #12)` close #12, but
a keyword mid-sentence does not (`This doesn't fix #12 yet`, `the crash fix #12`,
`a "Fixes #12" line`, `Tested, e.g. fixes #12`, `x, resolved: #12`, `Toast — fixed #12`, or a
heading `### Fixed` above a line `#12 ...`), nor does an issue's possessive (`Fixes #12's crash`).
GitHub reads a keyword anywhere; this repo's bodies talk about fixes at length, so here a close has
to read as one. One keyword closes one issue: `Closes #12, #13` closes #12 only, as on GitHub.
`Part of #12` closes nothing, nor does an issue of another repo (`other/repo#12`, a link into
another repo).

What does not count, since it quotes or shows a keyword rather than using it: an HTML comment
(`<!-- Closes #12 -->`, the PR template's hints), a fenced code block, an inline code span
(`` `Closes #12` ``), a block quote with the lines that run on from it, up to a blank line, a
list item or a heading, a table row (a line that starts with `|`: `| 3 | crash, fixes #12 |`),
and the HTML elements `<code>`, `<pre>` and `<blockquote>`.
An unclosed comment, fence, `<pre>` or `<blockquote>` runs to the end of the body, so a broken one
closes less, never more; an unclosed `<code>` runs to the end of its paragraph, as GitHub shows it.
Indented code is not stripped: a four-space indent is just as often a list item's own line.

The body is someone's text on a public repo: the workflow pipes it from `gh` to stdin, never
inside the script, and this prints only numbers. Standard library only.
"""
import argparse
import re
import sys

HTML_COMMENT = re.compile(r"<!--.*?(?:-->|\Z)", re.DOTALL)
# A fence opens with three or more backticks or tildes after at most three spaces; a backtick fence's
# info string holds no backtick. It closes with the same character, at least as many, and nothing after.
FENCE_OPEN = re.compile(r"^ {0,3}(`{3,}(?!.*`)|~{3,})")
# A quote's `>` may sit inside a list item (`- > Closes #12`).
BLOCK_QUOTE = re.compile(r"^\s*(?:(?:[-*+]|\d+[.)])\s+)*>")
# A list item or a heading starts a block of its own, so it ends a quote's run-on lines.
NEW_BLOCK = re.compile(r"^ {0,3}(?:[-*+]\s|\d+[.)]\s|#{1,6}\s)")
# A table row: its cells are a list of facts, not sentences, so nothing in one closes.
TABLE_ROW = re.compile(r"^\s*\|")
# A run of backticks up to the next run of the same length, inside one paragraph.
CODE_SPAN = re.compile(r"(?<!`)(`+)(?!`).*?(?<!`)\1(?!`)", re.DOTALL)
# An opening or closing <code>, <pre> or <blockquote> tag, any case, with or without attributes.
HTML_TAG = re.compile(r"<(/?)(code|pre|blockquote)(?=[\s>/])[^>]*>", re.IGNORECASE)
# A blank line, which ends a paragraph.
PARAGRAPH_BREAK = re.compile(r"\n[^\S\n]*\n")
# The repo the agent kit lives in, for the audit tools that read PR bodies (issue_status.py,
# pr_board.py); the workflow passes --repo.
THIS_REPO = "ccoventry/dod-studio"
KEYWORD = r"(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)"
# After a comma or a dash a clause as often describes a fix as makes one (`The crash, fixed #12 last
# week, came back`), so only these forms close there.
CLAUSE_KEYWORD = r"(?:closes|fixes|resolves)"
REPO_NAME = r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+"
# Where a keyword may stand: at a line's start (after spaces, list markers, a task-list box and
# `**`), or at a sentence's start: after `.`, `!`, `?`, `;` or `:` and a space (not the `.` of
# `e.g.`, `i.e.`, `vs.` or `cf.`), or straight after `(` or `[`. Any KEYWORD form closes there.
SPACE = r"[^\S\n]"
NOT_AN_ABBREVIATION = "".join(rf"(?<!\b{word}{comma})" for word in (r"e\.g\.", r"i\.e\.", r"vs\.", r"cf\.")
                              for comma in ("", ","))
STARTS = (rf"(?:^{SPACE}*(?:(?:[-*+]|\d+[.)]){SPACE}+(?:\[[ xX]\]{SPACE}+)?)*"
          rf"|(?<=[.!?;:]){NOT_AN_ABBREVIATION}{SPACE}+"
          rf"|(?<=[(\[]){SPACE}*)(?:\*\*)?")
# Or at a clause's start: after `,` and a space (nor a comma right after an abbreviation), or after
# a dash (`—`, `–` or ` - `) and a space. Only a CLAUSE_KEYWORD closes there.
CLAUSE_STARTS = (rf"(?:(?<=,){NOT_AN_ABBREVIATION}{SPACE}+"
                 rf"|(?<=[\u2014\u2013]){SPACE}+"
                 rf"|(?<={SPACE}-){SPACE}+)(?:\*\*)?")
# Between the keyword and the issue, a space or a colon, never a line break: a heading and the next
# paragraph are not one phrase. `(?![\w-]|,\d|['\u2019]s\b)` after a number: `#12abc` is no issue,
# `#2,273` is not `#2`, and `#12's crash` talks about #12 rather than closing it.
CLOSING = re.compile(
    rf"(?:{STARTS}(?<![\w/#.-]){KEYWORD}|{CLAUSE_STARTS}(?<![\w/#.-]){CLAUSE_KEYWORD})"
    rf"(?:{SPACE}*:{SPACE}*|{SPACE}+)"
    rf"(?:(?P<repo>{REPO_NAME})?#(?P<num>[1-9]\d*)"
    rf"|https?://github\.com/(?P<url_repo>{REPO_NAME})/issues/(?P<url_num>[1-9]\d*))"
    r"(?![\w-]|,\d|['\u2019]s\b)",
    re.IGNORECASE | re.MULTILINE)


def fence_closes(line, fence):
    stripped = line.strip()
    return (len(line) - len(line.lstrip(" ")) <= 3 and stripped.startswith(fence)
            and set(stripped) == {fence[0]})


def strip_html_elements(text):
    """`text` with each `<code>`, `<pre>` and `<blockquote>` element (nested ones included) put as
    one space. An element with no closing tag runs to the end, except `<code>`, which GitHub shows
    as code only to the end of its paragraph: an unclosed one ends at the next blank line."""
    out, pos = [], 0
    while True:
        opening = next((tag for tag in HTML_TAG.finditer(text, pos) if not tag.group(1)), None)
        if opening is None:
            out.append(text[pos:])
            return "".join(out)
        out.append(text[pos:opening.start()] + " ")
        pos = element_end(text, opening)


def element_end(text, opening):
    """Where the element that `opening` (an HTML_TAG match) opens ends in `text`."""
    name, depth = opening.group(2).lower(), 1
    for tag in HTML_TAG.finditer(text, opening.end()):
        if tag.group(2).lower() == name:
            depth += -1 if tag.group(1) else 1
            if depth == 0:
                return tag.end()
    blank = PARAGRAPH_BREAK.search(text, opening.end()) if name == "code" else None
    return blank.start() if blank else len(text)


def prose(body):
    """The body with HTML comments, fenced code blocks, block quotes, table rows, inline code and
    `<code>`, `<pre>` and `<blockquote>` elements taken out: the PR's own sentences."""
    text = HTML_COMMENT.sub(" ", (body or "").replace("\r\n", "\n").replace("\r", "\n"))
    kept, fence, quoted = [], None, False
    for line in text.split("\n"):
        if fence:
            if fence_closes(line, fence):
                fence = None
            kept.append("")
            continue
        opened = FENCE_OPEN.match(line)
        if opened:
            fence, quoted = opened.group(1), False
            kept.append("")
            continue
        if not line.strip():
            quoted = False
            kept.append("")
            continue
        if BLOCK_QUOTE.match(line) or (quoted and not NEW_BLOCK.match(line)):
            quoted = True
            kept.append("")
            continue
        quoted = False
        if TABLE_ROW.match(line):
            kept.append("")
            continue
        kept.append(line)
    paragraphs = re.split(r"\n\s*\n", "\n".join(kept))
    # After code is out, so a `<pre>` written as inline code opens no element.
    return strip_html_elements("\n\n".join(CODE_SPAN.sub(" ", paragraph) for paragraph in paragraphs))


def closed_issues(body, repo):
    """The issue numbers of `repo` (`owner/name`) that `body` closes, smallest first."""
    numbers = set()
    for match in CLOSING.finditer(prose(body)):
        other = match.group("repo") or match.group("url_repo")
        if other and other.lower() != repo.lower():
            continue
        numbers.add(int(match.group("num") or match.group("url_num")))
    return sorted(numbers)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--repo", required=True, help="this repo, owner/name (GITHUB_REPOSITORY)")
    args = parser.parse_args(argv)
    if not re.fullmatch(REPO_NAME, args.repo):
        parser.error(f"--repo {args.repo!r} is not owner/name")
    sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    for number in closed_issues(sys.stdin.read(), args.repo):
        print(number)
    return 0


if __name__ == "__main__":
    sys.exit(main())
