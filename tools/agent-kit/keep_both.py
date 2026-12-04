r"""Resolves merge-conflict blocks by keeping both sides, ours first.

    keep_both.py <file>...

For conflicts where both sides added something (two tests, two match arms, two
list entries). When ours opens more braces than it closes (an `if let ... {`
block whose `}` is shared context below), a closing brace at ours' indent is
added so both blocks stay whole.

It also names every function that follows a kept block without an attribute
line right above it: when `#[test]` was shared context, keeping both sides
leaves the second function without one, and that test silently stops running
(CLAUDE.md, #743). Check each one it names. Always read the result and build
it: this is a text tool, not a merge.
"""
import re
import sys

FN = re.compile(r"\s*(pub(\([^)]*\))?\s+)?((async|const|unsafe|extern(\s+\"[^\"]*\")?)\s+)*fn\s+(?P<name>\w+)")
# String and char literals and line comments, so their braces are not counted.
NOT_CODE = re.compile(r"\"(\\.|[^\"\\])*\"|'(\\.|[^'\\])'|//.*")


def unmatched_opens(lines):
    """Braces opened in `lines` and still open at the end, counted from the
    lowest depth reached: `}` then `fn new() {` leaves one open, not zero."""
    depth = lowest = 0
    for line in lines:
        for ch in NOT_CODE.sub("", line):
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                lowest = min(lowest, depth)
    return depth - lowest


def resolve(text):
    """(resolved text, blocks resolved, names of functions left without an attribute)."""
    out, bare = [], []
    lines = text.split("\n")
    i = blocks = 0
    while i < len(lines):
        line = lines[i]
        if not line.startswith("<<<<<<< "):
            out.append(line)
            i += 1
            continue
        ours, theirs = [], []
        i += 1
        while i < len(lines) and not lines[i].startswith(("=======", "|||||||")):
            ours.append(lines[i])
            i += 1
        # diff3 / zdiff3: the base section between ||||||| and ======= is dropped.
        while i < len(lines) and not lines[i].startswith("======="):
            i += 1
        i += 1
        while i < len(lines) and not lines[i].startswith(">>>>>>> "):
            theirs.append(lines[i])
            i += 1
        if i >= len(lines):
            raise ValueError("unterminated conflict block")
        i += 1
        missing = unmatched_opens(ours)
        if missing and ours:
            indent = re.match(r"\s*", ours[0]).group(0)
            eol = "\r" if ours[0].endswith("\r") else ""
            ours = ours + [indent + "}" + eol] * missing
        for kept in theirs:
            if not kept.strip() or kept.strip().startswith("//"):
                continue
            match = FN.match(kept)
            previous = next((p for p in reversed(out + ours) if p.strip()), "")
            if match and not previous.strip().startswith("#["):
                bare.append(match.group("name"))
            break
        out.extend(ours)
        out.extend(theirs)
        blocks += 1
    return "\n".join(out), blocks, bare


def main(argv=None):
    paths = sys.argv[1:] if argv is None else argv
    if not paths:
        raise SystemExit("usage: keep_both.py <file>...")
    for path in paths:
        with open(path, encoding="utf-8", newline="") as f:
            text = f.read()
        new, blocks, bare = resolve(text)
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(new)
        print(f"{path}: {blocks} blocks")
        for name in bare:
            print(f"  check: fn {name} follows a kept block with no attribute above it (a lost #[test]?)")


if __name__ == "__main__":
    main()
