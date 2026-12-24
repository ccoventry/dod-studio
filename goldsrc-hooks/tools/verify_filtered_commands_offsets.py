#!/usr/bin/env python3
"""Checks `filtered_commands.rs`'s `Cbuf_Execute` patterns against real `hw.dll` files.

`filtered_commands.rs` empties `filteredcmd_text` by finding `Cbuf_Execute`
and reading the buffer address it passes. The unit test proves each pattern's
offset lines up with its own tokens; only the binaries can prove:

  1. Each build's pattern matches exactly once in its own `hw.dll`, and not at
     all in the other build's.
  2. The address it reads is the buffer `Cbuf_Init` names "filteredcmd_text"
     (`push 0x4000; push <buffer>; push "filteredcmd_text"`), and the other
     buffer in the pattern is the one it names "cmd_text".
  3. The filtered buffer's executor is called with a line limit of 1 (`push 1;
     push 0; push <buffer>`), the reason a long seek's commands linger.

The 2017 build (7561, `--build-7561 <folder>`) has neither pattern: it has
one command buffer, which its `Cbuf_Execute` runs whole every frame. For
its `hw.dll` this checks `ONE_BUFFER` matches once (and in no other build),
that Cbuf_Init names no "filteredcmd_text", and that the function loops
back while `cmd_text` holds anything (its only stop is a `wait`).

Patterns and offsets are read out of `filtered_commands.rs` rather than
restated.

Usage:
    python goldsrc-hooks/tools/verify_filtered_commands_offsets.py [hw.dll ...] [--build-7561 <folder>]

Defaults to both movie installs. Needs `pip install pefile`.
"""

import re
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_7561  # noqa: E402

try:
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile`")

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_DLLS = [
    STEAM / "Half-Life - PRE-Anniversary for Movies" / "hw.dll",
    STEAM / "Half-Life - POST-Anniversary for Movies" / "hw.dll",
]
RUST = Path(__file__).resolve().parent.parent / "src" / "filtered_commands.rs"


def sites():
    text = RUST.read_text(encoding="utf-8")
    out = [(m.group(1), m.group(2), int(m.group(3))) for m in re.finditer(
        r'build: "([^"]+)".*?pattern: "([^"]+)".*?buffer_at: (\d+)', text, re.S)]
    if len(out) != 2:
        sys.exit(f"expected 2 sites in {RUST}, found {len(out)}")
    return out


def one_buffer():
    text = RUST.read_text(encoding="utf-8")
    m = re.search(r'const ONE_BUFFER: \(&str, &str\) = \(\s*"([^"]+)",\s*"(.*?)",\s*\);', text, re.S)
    if not m:
        sys.exit(f"could not find `const ONE_BUFFER` in {RUST}")
    return m.group(1), " ".join(m.group(2).replace("\\", " ").split())


def compile_pattern(pattern):
    return re.compile(b"".join(b"." if t == "??" else re.escape(bytes([int(t, 16)]))
                               for t in pattern.split()), re.S)


def named_buffer(image, base, name):
    """The buffer Cbuf_Init allocates under `name`, or None."""
    # Every place the name ends, "cmd_text" inside "filteredcmd_text" too:
    # only the one Cbuf_Init pushes can match below.
    for m in re.finditer(re.escape(name + b"\0"), image):
        string = base + m.start()
        found = re.search(b"\x68\x00\x40\x00\x00\x68(.{4})\x68" + re.escape(struct.pack("<I", string)),
                          image, re.S)
        if found:
            return struct.unpack("<I", found.group(1))[0]
    return None


def check(path, all_sites):
    pe = pefile.PE(str(path), fast_load=True)
    image = pe.get_memory_mapped_image()
    base = pe.OPTIONAL_HEADER.ImageBase
    filtered = named_buffer(image, base, b"filteredcmd_text")
    plain = named_buffer(image, base, b"cmd_text")
    ok = True
    matched = []
    for build, pattern, buffer_at in all_sites:
        hits = [m.start() for m in compile_pattern(pattern).finditer(image)]
        if not hits:
            continue
        if len(hits) > 1:
            print(f"  FAIL {build}: {len(hits)} matches, expected one")
            ok = False
            continue
        start = hits[0]
        read = struct.unpack("<I", image[start + buffer_at:start + buffer_at + 4])[0]
        first = struct.unpack("<I", image[start + buffer_at - 14:start + buffer_at - 10])[0]
        if read != filtered:
            print(f"  FAIL {build}: reads {read:#x}, but Cbuf_Init's filteredcmd_text is "
                  f"{filtered if filtered is None else hex(filtered)}")
            ok = False
            continue
        if first != plain:
            print(f"  FAIL {build}: the first buffer is {first:#x}, not cmd_text "
                  f"({plain if plain is None else hex(plain)})")
            ok = False
            continue
        if image[start + buffer_at - 5:start + buffer_at - 1] != b"\x6a\x01\x6a\x00":
            print(f"  FAIL {build}: the filtered executor's line limit isn't `push 1`")
            ok = False
            continue
        print(f"  ok   {build}: Cbuf_Execute at +{start:#x} runs filteredcmd_text "
              f"(+{read - base:#x}) one line a frame")
        matched.append(build)
    name, pattern = one_buffer()
    single = [m.start() for m in compile_pattern(pattern).finditer(image)]
    if single and (matched or len(single) > 1 or filtered is not None):
        print(f"  FAIL {name}: ONE_BUFFER matches {len(single)} time(s) in a build with "
              f"{'a filtered buffer' if filtered is not None else 'its own pattern'}")
        ok = False
    elif single:
        start = single[0]
        # The loop's tail: `mov edx, [cursize]; test edx, edx; jne <top>`,
        # back to the line scan, so it runs the whole buffer.
        cursize = image[start + 11:start + 15]
        tail = re.search(b"\x8b\x15" + re.escape(cursize) + b"\x85\xd2\x0f\x85(.{4})", image[start:start + 0x100], re.S)
        back = tail and start + tail.end() + struct.unpack("<i", tail.group(1))[0]
        loops = bool(tail) and start < back < start + tail.start()
        has_overflow = b"Cbuf_AddText: overflow\n\0" in image and b"Cbuf_AddTextToBuffer" not in image
        if not (loops and has_overflow):
            print(f"  FAIL {name}: Cbuf_Execute at +{start:#x} doesn't loop over one whole buffer "
                  f"(loops back: {loops}, single-buffer strings: {has_overflow})")
            ok = False
        else:
            print(f"  ok   {name}: Cbuf_Execute at +{start:#x} runs its one buffer (cursize "
                  f"{struct.unpack('<I', cursize)[0]:#x}) whole each frame, no filteredcmd_text: nothing to drop")
        matched.append(name)
    if len(matched) != 1:
        print(f"  FAIL: {len(matched)} builds matched, expected exactly one")
        ok = False
    return ok


def main():
    extra = build_7561.take()
    dlls = [Path(p) for p in sys.argv[1:]] or DEFAULT_DLLS
    if extra:
        dlls = dlls + [build_7561.dll(extra, "hw.dll")]
    else:
        build_7561.skipped()
    all_sites = sites()
    ok = True
    for path in dlls:
        print(path)
        ok &= check(path, all_sites)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
