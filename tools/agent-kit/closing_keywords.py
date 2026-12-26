r"""The issues a PR body closes with GitHub's closing keywords, for close_issues_on_dev.yml.

    printf '%s' "$PR_BODY" | python -I tools/agent-kit/closing_keywords.py --repo ccoventry/dod-studio

GitHub reads `Closes #12` in a PR body only for a PR into the default branch (`main`), and every PR
here goes into `dev`, so the workflow reads the body itself. Prints each issue number the body
closes, one per line, smallest first; nothing when it closes none.

What counts, as GitHub reads it: a keyword (`close`, `closes`, `closed`, `fix`, `fixes`, `fixed`,
`resolve`, `resolves`, `resolved`, any case) as a word of its own, then a space or a colon, then one
issue of this repo: `#12`, `<this repo>#12` or `https://github.com/<this repo>/issues/12`. One
keyword closes one issue: `Closes #12, #13` closes #12 only, as on GitHub. `Part of #12` closes
nothing, nor does an issue of another repo (`other/repo#12`, a link into another repo).

What does not count, since it quotes or shows a keyword rather than using it: an HTML comment
(`<!-- Closes #12 -->`, the PR template's hints), a fenced code block, an inline code span
(`` `Closes #12` ``), and a block quote with the lines that run on from it, up to a blank line, a
list item or a heading.
An unclosed comment or fence runs to the end of the body, so a broken one closes less, never more.
Indented code is not stripped: a four-space indent is just as often a list item's own line.

The body is someone's text on a public repo: the workflow passes it through an env var on stdin,
never inside the script, and this prints only numbers. Standard library only.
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
# A run of backticks up to the next run of the same length, inside one paragraph.
CODE_SPAN = re.compile(r"(?<!`)(`+)(?!`).*?(?<!`)\1(?!`)", re.DOTALL)
KEYWORD = r"(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)"
REPO_NAME = r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+"
# `(?![\w-]|,\d)` after a number: `#12abc` is no issue, and `#2,273` is not `#2`.
CLOSING = re.compile(
    rf"(?<![\w/#.-]){KEYWORD}(?:\s*:\s*|\s+)"
    rf"(?:(?P<repo>{REPO_NAME})?#(?P<num>[1-9]\d*)"
    rf"|https?://github\.com/(?P<url_repo>{REPO_NAME})/issues/(?P<url_num>[1-9]\d*))"
    r"(?![\w-]|,\d)",
    re.IGNORECASE)


def fence_closes(line, fence):
    stripped = line.strip()
    return (len(line) - len(line.lstrip(" ")) <= 3 and stripped.startswith(fence)
            and set(stripped) == {fence[0]})


def prose(body):
    """The body with HTML comments, fenced code blocks, block quotes and inline code taken out:
    what GitHub shows as the PR's own words."""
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
        kept.append(line)
    paragraphs = re.split(r"\n\s*\n", "\n".join(kept))
    return "\n\n".join(CODE_SPAN.sub(" ", paragraph) for paragraph in paragraphs)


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
