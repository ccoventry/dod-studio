r"""Counts the uncommented `let _ =` discards for docs/housekeeping.md section 7's code-trend row.

    python -I tools/agent-kit/let_discards.py            # the count, for the row
    python -I tools/agent-kit/let_discards.py --list     # and each one as file:line
    python -I tools/agent-kit/let_discards.py --root D   # another checkout

The rule (docs/coding_standards.md section 5, "Don't swallow an error"): every `let _ =` in a `.rs`
file's non-test code, less the two kinds that need no comment, counted when no comment with text
sits on the statement's first line, on its last line (the `;`'s) or on a comment-only line straight
above it; a comment on a line inside its brackets (in a spawned closure's body, say) is not the
discard's. The two kinds are a send or emit, the forms the standards name (a channel's `send(` or
`try_send(`; `emit(`, `emit_to(`, `emit_all(`, `emit_filter(`), and a removal (`remove_file(`,
`remove_dir(`, `remove_dir_all(`), read from the statement's own call chain, not from what its
brackets hold (a spawned closure that sends is not a send). Any other call named for a send
(`.send_to(` on a socket, `send_when_ready(`) is a write whose result is an outcome, so it is
counted. A statement runs from `let _ =` to its `;`, so a call split over lines is read whole. The script cannot tell our own file from the user's, so every removal is dropped; the review
of each PR judges that. `let _ = x;` with nothing called (a warning silencer, section 7 of the
standards) is counted, and the total of those is printed too.

Non-test code is what source-checks' `non_test_line_numbers` keeps (source-checks/tests/source_tree):
no `tests.rs`, `*_tests.rs` or file under a `tests/` or `examples/` folder, and no top-level module
under `#[cfg(test)]` or `#[cfg(all(test, ..))]`; one step further than that rule, the file of such a
module declared out of line (`#[cfg(test)] mod test_support;`) and everything under its folder are
test code too. Files are found the way that module's `rust_files` walks the tree (no dot folders,
`target`, `target-*`, `node_modules`, `local`, `dist` or `pkg`).
Comments and string contents are blanked first, so a `let _ =` in a string or a comment is not
counted. Standard library only; only reads.
"""
import argparse
import bisect
import functools
import re
import sys
from pathlib import Path

SKIP_DIRS = frozenset({"target", "node_modules", "local", "dist", "pkg"})
LET_DISCARD = re.compile(r"\blet\s+_\s*=")
# The two kinds docs/coding_standards.md section 5 lets go without a comment.
# A send to a receiver that may be gone, in the forms the standards name (`tx.send(`, `try_send(`,
# `app.emit(`, `emit_to(`, `emit_all(`, `emit_filter(`), not every call whose name starts so
# (`socket.send_to(` is a write); only the statement's own call chain is read (`top_level`).
SEND_OR_EMIT = re.compile(r"\b(?:(?:try_)?send|emit(?:_to|_all|_filter)?)\s*\(")
REMOVAL = re.compile(r"\bremove_(?:file|dir|dir_all)\s*\(")
# `if let _ = x {` and `while let _ = x {` test a pattern; they discard nothing.
CONDITION_BEFORE = re.compile(r"\b(?:if|while)\s*$")
CALL = re.compile(r"[\w>)\]]\s*\(|!\s*[(\[{]")
COMMENT_TEXT = re.compile(r"\w")
NOT_NEWLINE = re.compile(r"[^\n]")


def repo_root():
    """The checkout this script sits in (tools/agent-kit/ is two levels down)."""
    return Path(__file__).resolve().parents[2]


def rust_files(root):
    """Every `.rs` file under `root`, sorted, skipping the folders source_tree's walk skips."""
    found = []
    stack = [Path(root)]
    while stack:
        folder = stack.pop()
        try:
            entries = list(folder.iterdir())
        except OSError:
            continue
        for entry in entries:
            name = entry.name
            if entry.is_dir():
                if not (name.startswith(".") or name in SKIP_DIRS or name.startswith("target-")):
                    stack.append(entry)
            elif entry.suffix == ".rs":
                found.append(entry)
    return sorted(found)


def is_test_file(rel):
    """`tests.rs`, `*_tests.rs`, or anything under a `tests/` or `examples/` folder (`rel` has
    forward slashes; a leading slash is added so a top-level folder matches too)."""
    rel = "/" + rel
    name = rel.rsplit("/", 1)[-1]
    return name == "tests.rs" or name.endswith("_tests.rs") or "/tests/" in rel or "/examples/" in rel


def _ident(c):
    return c.isalnum() or c == "_"


def _prev_is_ident(text, i):
    """Whether the `r` at `i` continues an identifier; a `b` or `c` just before it is a string
    prefix (`br#".."#`), not part of one."""
    if i == 0:
        return False
    if i == 1:
        return _ident(text[0]) and text[0] not in "bc"
    return _ident(text[i - 1]) and not (text[i - 1] in "bc" and not _ident(text[i - 2]))


@functools.lru_cache(maxsize=None)
def blank(src):
    """(code, comment_lines): `src` with every comment and the inside of every string or char
    literal replaced by spaces (newlines kept, so line numbers match), and the 0-based numbers of
    the lines that hold comment text (a word character inside a comment). The same reading as
    source_tree's `blank_comments_and_strings`. Cached, since count() reads each file twice."""
    out = list(src)
    comment_lines = set()
    newlines = [k for k, c in enumerate(src) if c == "\n"]

    def wipe(start, end, comment=False):
        end = min(end, len(out))
        if start >= end:
            return
        piece = src[start:end]
        if comment:
            line = bisect.bisect_left(newlines, start)
            for offset, part in enumerate(piece.split("\n")):
                if COMMENT_TEXT.search(part):
                    comment_lines.add(line + offset)
        out[start:end] = NOT_NEWLINE.sub(" ", piece)

    i, n = 0, len(src)
    while i < n:
        c = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            end = src.find("\n", i)
            end = n if end < 0 else end
            wipe(i, end, comment=True)
            i = end
        elif c == "/" and nxt == "*":
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif src.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            wipe(i, j, comment=True)
            i = j
        elif c == "r" and nxt in ('"', "#") and not _prev_is_ident(src, i):
            j, hashes = i + 1, 0
            while j < n and src[j] == "#":
                hashes, j = hashes + 1, j + 1
            if j >= n or src[j] != '"':
                i += 1
                continue
            close = '"' + "#" * hashes
            end = src.find(close, j + 1)
            end = n if end < 0 else end + len(close)
            wipe(i + 1, end)
            i = end
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            end = min(j + 1, n)
            wipe(i + 1, max(end - 1, i + 1))
            i = end
        elif c == "'":
            if nxt == "\\":
                j = i + 2
                while j < n and src[j] != "'":
                    j += 1
                wipe(i + 1, j)
                i = j + 1
            elif i + 2 < n and src[i + 2] == "'":
                wipe(i + 1, i + 2)
                i += 3
            else:
                i += 1
        else:
            i += 1
    return "".join(out), frozenset(comment_lines)


def is_test_cfg(line):
    """`#[cfg(test)]`, or `#[cfg(all(test, ..))]` with no `not(`; `any(.., test)` is shipped code."""
    compact = "".join(line.split())
    if not (compact.startswith("#[cfg(") and compact.endswith(")]")):
        return False
    inner = compact[len("#[cfg("):-len(")]")]
    if inner == "test":
        return True
    if inner.startswith("all(") and inner.endswith(")"):
        items = inner[len("all("):-1]
        return "not(" not in items and "test" in items.split(",")
    return False


def declares_mod(line):
    """`mod x;` or `mod x {`, with or without a visibility (`pub(crate) mod x`)."""
    rest = line
    if rest.startswith("pub"):
        rest = rest[3:]
        if rest.startswith("("):
            rest = rest.split(")", 1)[1] if ")" in rest else ""
    return rest.lstrip().startswith("mod ")


def _module_end(lines, item):
    depth = 0
    for at in range(item, len(lines)):
        for c in lines[at]:
            if c == ";" and depth == 0:
                return at
            if c == "{":
                depth += 1
            elif c == "}":
                depth = max(depth - 1, 0)
                if depth == 0:
                    return at
    return len(lines) - 1


def test_modules(code):
    """(kept, out_of_line): the 0-based numbers of the lines of blanked `code` outside its top-level
    test modules, and the line numbers of each test module declared out of line (`mod x;`) with the
    attribute lines above it, so its own file can be left out too."""
    lines = code.split("\n")
    kept, out_of_line, at = [], [], 0
    while at < len(lines):
        if lines[at][:1] not in (" ", "\t") and is_test_cfg(lines[at]):
            item = next((k for k in range(at + 1, len(lines)) if not lines[k].startswith("#[")), None)
            if item is not None and declares_mod(lines[item]):
                end = _module_end(lines, item)
                if lines[end].rstrip().endswith(";") and "{" not in "".join(lines[item:end + 1]):
                    out_of_line.append((at, item))
                at = end + 1
                continue
        kept.append(at)
        at += 1
    return kept, out_of_line


def kept_lines(code):
    """0-based numbers of the lines of blanked `code` outside its top-level test modules."""
    return test_modules(code)[0]


MOD_NAME = re.compile(r"\bmod\s+(r#)?(\w+)\s*;")
PATH_ATTR = re.compile(r'^#\[\s*path\s*=\s*"([^"]+)"\s*\]')


def test_module_files(path, src):
    """The files and folders holding the out-of-line test modules `path` declares (`#[cfg(test)]
    mod x;` makes x.rs or x/mod.rs, and anything under x/, test code), as Rust finds them: beside a
    lib.rs, main.rs or mod.rs, else in the folder named after the file; a `#[path = ".."]` above the
    declaration is read from the file's own folder."""
    src = src.replace("\r\n", "\n")
    code, _comments = blank(src)
    original = src.split("\n")
    lines = code.split("\n")
    path = Path(path)
    base = path.parent if path.name in ("lib.rs", "main.rs", "mod.rs") else path.parent / path.stem
    found = []
    for cfg, item in test_modules(code)[1]:
        name = MOD_NAME.search(lines[item])
        if not name:
            continue
        attrs = [PATH_ATTR.match(original[k].strip()) for k in range(cfg + 1, item)]
        given = next((a.group(1) for a in attrs if a), None)
        if given:
            found.append(path.parent / given)
        else:
            found += [base / f"{name.group(2)}.rs", base / name.group(2)]
    return found


def statement_end(code, start):
    """The index of the `;` that ends the statement starting at `start` in blanked code (brackets
    counted, so a `;` inside a closure's block is skipped), or the end of the text."""
    depth = 0
    for k in range(start, len(code)):
        c = code[k]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                return k
            depth -= 1
        elif c == ";" and depth == 0:
            return k
    return len(code)


def top_level(statement):
    """`statement` with what sits inside its brackets left out (`tx.send(x)` stays `tx.send()`), so
    a send inside a closure that is spawned does not make the spawn a send."""
    out, depth = [], 0
    for c in statement:
        if c in ")]}":
            depth = max(depth - 1, 0)
        if depth == 0:
            out.append(c)
        if c in "([{":
            depth += 1
    return "".join(out)


def discards(src):
    """[(line, bare)] for each uncommented `let _ =` in the non-test code of one file's text: the
    1-based line it starts on, and whether it calls nothing (`let _ = x;`)."""
    src = src.replace("\r\n", "\n")
    code, comment_lines = blank(src)
    keep = set(kept_lines(code))
    lines = code.split("\n")
    found = []
    for match in LET_DISCARD.finditer(code):
        first = code.count("\n", 0, match.start())
        if first not in keep or CONDITION_BEFORE.search(code[max(0, match.start() - 40):match.start()]):
            continue
        end = statement_end(code, match.end())
        last = code.count("\n", 0, end)
        statement = code[match.end():end]
        outer = top_level(statement)
        if SEND_OR_EMIT.search(outer) or REMOVAL.search(outer):
            continue
        above = first - 1
        # Only the statement's own first and last lines, or a comment-only line straight above:
        # a comment nested in its brackets (a closure's body) says nothing about the discard.
        commented = first in comment_lines or last in comment_lines or (
            above >= 0 and above in comment_lines and not lines[above].strip())
        if commented:
            continue
        found.append((first + 1, not CALL.search(statement)))
    return found


def count(root):
    """[(relative path, line, bare)] for every uncommented `let _ =` under `root`."""
    root = Path(root)
    texts = {}
    for path in rust_files(root):
        try:
            texts[path] = path.read_text(encoding="utf-8", errors="replace")
        except OSError as e:
            raise SystemExit(f"reading {path.relative_to(root).as_posix()}: {e}")
    test_places = set()
    for path, text in texts.items():
        if "cfg(" in text and not is_test_file(path.relative_to(root).as_posix()):
            test_places.update(test_module_files(path, text))

    def in_test_module(path):
        return path in test_places or any(parent in test_places for parent in path.parents)

    rows = []
    for path, text in texts.items():
        rel = path.relative_to(root).as_posix()
        if is_test_file(rel) or in_test_module(path):
            continue
        rows.extend((rel, line, bare) for line, bare in discards(text))
    blank.cache_clear()
    return rows


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--root", type=Path, default=repo_root(), help="checkout to count (default: this one)")
    parser.add_argument("--list", action="store_true", help="also print each one as file:line")
    args = parser.parse_args(argv)
    if not args.root.is_dir():
        parser.error(f"{args.root} is not a folder")
    rows = count(args.root)
    if args.list:
        for rel, line, bare in rows:
            print(f"{rel}:{line}{'  (bare)' if bare else ''}")
    bare = sum(1 for _r, _l, b in rows if b)
    print(f"Uncommented `let _ =`: {len(rows)} ({bare} of them bare `let _ = x;` silencers)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
