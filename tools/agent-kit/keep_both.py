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

FN = re.compile(r"\s*(pub(\([^)]*\))?\s+)?(async\s+)?fn\s+(\w+)")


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
        while i < len(lines) and not lines[i].startswith("======="):
            ours.append(lines[i])
            i += 1
        i += 1
        while i < len(lines) and not lines[i].startswith(">>>>>>> "):
            theirs.append(lines[i])
            i += 1
        if i >= len(lines):
            raise ValueError("unterminated conflict block")
        i += 1
        opens = sum(part.count("{") for part in ours)
        closes = sum(part.count("}") for part in ours)
        if opens > closes and ours:
            indent = re.match(r"\s*", ours[0]).group(0)
            ours = ours + [indent + "}"] * (opens - closes)
        for kept in theirs:
            if not kept.strip():
                continue
            match = FN.match(kept)
            previous = next((p for p in reversed(out + ours) if p.strip()), "")
            if match and not previous.strip().startswith("#["):
                bare.append(match.group(4))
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
