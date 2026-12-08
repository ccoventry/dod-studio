#!/usr/bin/env python3
"""Checks `chat_position.rs`'s signature against real DoD `client.dll`s (#266).

`chat_position.rs` points one `call` at a function of its own while
`ds_hud_chat_move_up` is not 0: the call that works out where the chat's
first line goes, whose result the game stores and `CHudSayText::Draw` starts
from. Every constant below is read out of `chat_position.rs` rather than
restated.

Checks, per client.dll:

  1. The signature matches exactly once in `.text`, with the call's five bytes
     left open (what the DLL scans for, so it also finds its own function),
     and the pinned call matches there.
  2. The callee's first `ret` is a plain `ret` (no stack arguments, as the
     `thiscall` with only `this` in the Rust says), and the callee reads the
     dword after the stored y (the chat's line height).
  3. The stored y (`Y_AT`'s operand) has exactly one writer in `.text`, the
     `mov [y], eax` in the signature, and `CHudSayText::Draw` reads it.
     Each reference is decoded as the instruction that holds it, walking back
     from the operand and keeping only a decode that ends where the operand
     does, so an operand is never mistaken for an instruction.
  4. No `call`/`jmp rel32`, near conditional jump or nearby short jump lands
     inside the five patched bytes.

With two paths (PRE and POST by default), also says whether the files are
byte-identical, which is why one pattern covers both engine builds.

Usage:
    python goldsrc-hooks/tools/verify_chat_position_offsets.py [client.dll ...]

Requires `pefile` and `capstone` (analysis-only, not build dependencies).
"""

import hashlib
import re
import struct
import sys
from pathlib import Path

try:
    import capstone
    from capstone import x86
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_DLLS = [
    STEAM / "Half-Life - PRE-Anniversary for Movies" / "dod" / "cl_dlls" / "client.dll",
    STEAM / "Half-Life - POST-Anniversary for Movies" / "dod" / "cl_dlls" / "client.dll",
]
RUST = Path(__file__).resolve().parent.parent / "src" / "chat_position.rs"
CALL_LEN = 5
# `CHudSayText::Draw`, from its vftable (`docs/goldsrc_client_dll_survey.md`).
DRAW = (0x459E0, 0x45CA0)


def rust_str(src: str, name: str) -> str:
    """`const NAME: &str = "...";`, joining `\\<newline>` continuations."""
    m = re.search(rf"const {name}:\s*&str\s*=\s*(.*?);", src, re.S)
    if not m:
        sys.exit(f"could not find {name} in chat_position.rs")
    body = re.sub(r"\\\s*\n\s*", "", m.group(1))
    return " ".join(p.strip() for p in re.findall(r'"([^"]*)"', body)).strip()


def rust_usize(src: str, name: str) -> int:
    m = re.search(rf"const {name}:\s*usize\s*=\s*([0-9a-fx_]+);", src)
    if not m:
        sys.exit(f"could not find {name} in chat_position.rs")
    return int(m.group(1).replace("_", ""), 0)


def parse_pattern(text: str):
    return [None if t == "??" else int(t, 16) for t in text.split()]


def find_all(code: bytes, pattern) -> list[int]:
    first = pattern[0]
    hits = []
    i = code.find(bytes([first]))
    while 0 <= i <= len(code) - len(pattern):
        if all(w is None or code[i + k] == w for k, w in enumerate(pattern)):
            hits.append(i)
        i = code.find(bytes([first]), i + 1)
    return hits


def holder(md, image, base, rva):
    """The instruction whose memory operand is the dword at `rva`: decoded
    from up to 6 bytes back, kept only when it ends at the operand's end and
    its displacement is that dword."""
    target = struct.unpack_from("<I", image, rva)[0]
    for back in range(1, 7):
        start = rva - back
        ins = next(md.disasm(image[start : start + 16], base + start), None)
        if ins is None or ins.address + ins.size != base + rva + 4:
            continue
        for op in ins.operands:
            if op.type == x86.X86_OP_MEM and op.mem.disp & 0xFFFFFFFF == target and op.mem.base == 0:
                return ins, op
    return None, None


def check(dll: Path, pattern_text: str, call_at: int, y_at: int) -> bool:
    pe = pefile.PE(str(dll), fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    image = pe.get_memory_mapped_image()
    text = next(s for s in pe.sections if s.Name.rstrip(b"\0") == b".text")
    t0 = text.VirtualAddress
    code = image[t0 : t0 + text.Misc_VirtualSize]
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    md.detail = True
    ok = True
    print(f"client.dll: {dll}")

    pinned = parse_pattern(pattern_text)
    stock_call = bytes(pinned[call_at : call_at + CALL_LEN])
    open_pattern = list(pinned)
    open_pattern[call_at : call_at + CALL_LEN] = [None] * CALL_LEN
    hits = find_all(code, open_pattern)
    if len(hits) != 1:
        print(f"  FAIL the signature (call left open) matches {len(hits)} time(s)")
        return False
    at = t0 + hits[0]
    call = at + call_at
    print(f"  OK   the signature matches once, at +{at:#x} (the call at +{call:#x})")
    if len(find_all(code, pinned)) == 1:
        print(f"  OK   the call there is the pinned {stock_call.hex(' ')}")
    else:
        ok = False
        print("  FAIL the pinned call does not match there")

    y_va = struct.unpack_from("<I", image, at + y_at)[0]
    height_va = y_va + 4
    rel = struct.unpack_from("<i", image, call + 1)[0]
    target = call + CALL_LEN + rel
    ret = None
    reads_height = False
    for ins in md.disasm(image[target : target + 0x200], base + target):
        if any(op.type == x86.X86_OP_MEM and op.mem.base == 0 and op.mem.disp & 0xFFFFFFFF == height_va for op in ins.operands):
            reads_height = True
        if ins.mnemonic == "ret":
            ret = ins
            break
    if ret is not None and ret.op_str == "":
        print(f"  OK   the callee +{target:#x} returns with a plain ret (+{ret.address - base:#x}): no stack arguments")
    else:
        ok = False
        print(f"  FAIL the callee +{target:#x}'s first ret is {ret.op_str if ret else 'missing'}")
    if reads_height:
        print(f"  OK   the callee reads the line height (+{height_va - base:#x}, the dword after the y)")
    else:
        ok = False
        print(f"  FAIL the callee never reads +{height_va - base:#x}")

    writers, readers, unknown = [], [], []
    needle = struct.pack("<I", y_va)
    i = code.find(needle)
    while i >= 0:
        ins, op = holder(md, image, base, t0 + i)
        if ins is None:
            unknown.append(t0 + i)
        elif op.access & capstone.CS_AC_WRITE:
            writers.append(ins)
        else:
            readers.append(ins)
        i = code.find(needle, i + 1)
    names = lambda inss: ", ".join(f"+{x.address - base:#x} {x.mnemonic} {x.op_str}" for x in inss)
    if len(writers) == 1 and writers[0].address == base + at + y_at - 1 and not unknown:
        print(f"  OK   the stored y (+{y_va - base:#x}) has one writer, the signature's: {names(writers)}")
    else:
        ok = False
        print(f"  FAIL the stored y's writers: {names(writers) or 'none'}; undecoded at {[hex(u) for u in unknown]}")
    in_draw = [r for r in readers if DRAW[0] <= r.address - base < DRAW[1]]
    if in_draw:
        print(f"  OK   CHudSayText::Draw reads it: {names(in_draw)}")
    else:
        ok = False
        print(f"  FAIL Draw does not read it; readers: {names(readers)}")

    inside = range(base + call + 1, base + call + CALL_LEN)
    into = []
    for i in range(len(code) - 6):
        op = code[i]
        if op in (0xE8, 0xE9):
            dest = base + t0 + i + 5 + struct.unpack_from("<i", code, i + 1)[0]
            if dest in inside:
                into.append(t0 + i)
        elif op == 0x0F and 0x80 <= code[i + 1] <= 0x8F:
            dest = base + t0 + i + 6 + struct.unpack_from("<i", code, i + 2)[0]
            if dest in inside:
                into.append(t0 + i)
    for i in range(max(0, hits[0] - 130), min(len(code) - 2, hits[0] + 130)):
        if 0x70 <= code[i] <= 0x7F or code[i] == 0xEB:
            dest = base + t0 + i + 2 + struct.unpack_from("<b", code, i + 1)[0]
            if dest in inside:
                into.append(t0 + i)
    if into:
        ok = False
        print("  FAIL something may branch into the call from " + ", ".join(f"+{a:#x}" for a in into))
    else:
        print("  OK   nothing branches into the call's bytes")
    return ok


def main() -> int:
    dlls = [Path(a) for a in sys.argv[1:]] or DEFAULT_DLLS
    src = RUST.read_text(encoding="utf-8")
    pattern = rust_str(src, "PATTERN")
    call_at = rust_usize(src, "CALL_AT")
    y_at = rust_usize(src, "Y_AT")
    print(f"pattern: {pattern}\nCALL_AT {call_at}, Y_AT {y_at}\n")
    ok = True
    digests = []
    for dll in dlls:
        if not dll.is_file():
            print(f"no client.dll at {dll}")
            ok = False
            continue
        ok &= check(dll, pattern, call_at, y_at)
        digests.append(hashlib.sha256(dll.read_bytes()).hexdigest())
        print()
    if len(digests) > 1:
        same = len(set(digests)) == 1
        print(f"{'OK  ' if same else 'NOTE'} the {len(digests)} files are {'byte-identical' if same else 'different builds'}")
    print("\nALL OK" if ok else "\nFAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
