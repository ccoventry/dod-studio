#!/usr/bin/env python3
"""Checks `map_model_guard.rs`'s detour against real `client.dll` files.

`map_model_guard.rs` writes a jump into DoD's loop over a map's own models,
right after the engine's `Mod_Extradata`, and skips a model without a header
(issue #1495). The unit tests run the stub in a copy of the loop; only the
binaries can prove:

  1. `PATTERN` matches exactly once, and holds `STOLEN` at `DETOUR_AT`.
  2. The call before the jump is the engine's `Mod_Extradata`: slot 4 of the
     table `HUD_GetStudioModelInterface` copies.
  3. `NEXT` is at `NEXT_AT`, and the loop itself jumps there for a model out
     of sight, with the stack where it was at the loop's top. At the jump one
     argument is still on it, which is the `add esp, 4` of the stub.
     Before its top, the loop puts `esi` `NAME_BACK` past the first model's
     start and the number of models in `ebx`, which `AddEnvModel` keeps to
     the `MAX_MODELS` the stub's list has room for.
  4. Nothing branches into the bytes the jump replaces, and no relocated
     address points into them.

Constants are read out of `map_model_guard.rs` and `env_models.rs` rather than
restated.

Usage:
    python -I goldsrc-hooks/tools/verify_map_model_guard.py [client.dll ...]

Defaults to both movie installs. Needs `pip install pefile capstone`.
"""

import re
import struct
import sys
from pathlib import Path

try:
    import capstone
    import pefile
    from capstone import x86
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_DLLS = [
    STEAM / "Half-Life - PRE-Anniversary for Movies" / "dod" / "cl_dlls" / "client.dll",
    STEAM / "Half-Life - POST-Anniversary for Movies" / "dod" / "cl_dlls" / "client.dll",
]
RUST = Path(__file__).resolve().parent.parent / "src" / "map_model_guard.rs"

# HUD_GetStudioModelInterface's copy of the engine's table: mov edi, <table>;
# ... mov ecx, 0x2e; rep movsd. Mod_Extradata is its fifth function.
STUDIO_TABLE = re.compile(rb"\xbf(.{4})\xc7\x01.{4}\x8b\x74\x24.\xb9\x2e\x00\x00\x00\xf3\xa5", re.S)
MOD_EXTRADATA = 4 * 4
# AddEnvModel: mov eax, [ebx + count]; cmp eax, <limit>; jl.
ADD_LIMIT = re.compile(rb"\x83\xec\x50\x53\x8b\xd9\x8b\x83\x18\x84\x00\x00\x3d(.{4})\x7c", re.S)


def constants():
    text = RUST.read_text(encoding="utf-8")
    out = {}
    for name in ("DETOUR_AT", "NEXT_AT", "NAME_BACK"):
        m = re.search(rf"const {name}: usize = (0x[0-9a-f]+);", text)
        if not m:
            sys.exit(f"{name} not found in {RUST}")
        out[name] = int(m.group(1), 16)
    m = re.search(r"const MAX_MODELS: i32 = (\d+);", (RUST.parent / "env_models.rs").read_text(encoding="utf-8"))
    if not m:
        sys.exit("MAX_MODELS not found in env_models.rs")
    out["MAX_MODELS"] = int(m.group(1))
    m = re.search(r'const PATTERN: &str =\s*"([0-9A-F? ]+)";', text)
    if not m:
        sys.exit(f"PATTERN not found in {RUST}")
    out["PATTERN"] = m.group(1).split()
    for name in ("STOLEN", "NEXT"):
        m = re.search(rf"const {name}: \[u8; (\d+)\] = \[(.*?)\];", text, re.S)
        if not m:
            sys.exit(f"{name} not found in {RUST}")
        out[name] = bytes(int(b, 16) for b in re.findall(r"0x([0-9a-f]{2})", m.group(2)))
        if len(out[name]) != int(m.group(1)):
            sys.exit(f"{name} in {RUST} has {len(out[name])} bytes this script can read")
    return out


def disassembler():
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    md.detail = True
    md.skipdata = True
    return md


def branches(code, start):
    """{target: [source]} for every direct branch in `code`, by address."""
    found = {}
    for ins in disassembler().disasm(code, start):
        if ins.id and {x86.X86_GRP_JUMP, x86.X86_GRP_CALL} & set(ins.groups):
            for op in ins.operands:
                if op.type == x86.X86_OP_IMM:
                    found.setdefault(op.imm, []).append(ins.address)
    return found


def stack_after(code, start, stop):
    """Bytes pushed from `start` until `stop`, in straight-line code; a callee
    that pops its own arguments is not one of the calls in this loop."""
    pushed = 0
    for ins in disassembler().disasm(code, start):
        if ins.address >= stop:
            return pushed if ins.address == stop else None
        if ins.mnemonic == "push":
            pushed += 4
        elif ins.mnemonic == "pop":
            pushed -= 4
        elif ins.mnemonic in ("add", "sub") and ins.op_str.startswith("esp, "):
            pushed += ins.operands[1].imm * (-1 if ins.mnemonic == "add" else 1)
    return None


def check(path, c):
    pe = pefile.PE(str(path))
    base = pe.OPTIONAL_HEADER.ImageBase
    img = pe.get_memory_mapped_image()
    text = next(s for s in pe.sections if s.Name.startswith(b".text"))
    t0, t1 = text.VirtualAddress, text.VirtualAddress + text.Misc_VirtualSize
    pattern = b"".join(b"." if t == "??" else re.escape(bytes([int(t, 16)])) for t in c["PATTERN"])
    hits = [t0 + m.start() for m in re.finditer(pattern, img[t0:t1], re.S)]
    if len(hits) != 1:
        return [f"PATTERN matches {len(hits)} times"]
    top = hits[0]
    target, resume, nxt = top + c["DETOUR_AT"], top + c["DETOUR_AT"] + len(c["STOLEN"]), top + c["NEXT_AT"]
    problems = []
    if img[target:resume] != c["STOLEN"]:
        problems.append(f"the bytes at +{target:#x} are not STOLEN")
    if img[nxt : nxt + len(c["NEXT"])] != c["NEXT"]:
        problems.append(f"the loop's end is not at +{nxt:#x}")
        return problems

    # lea esi, [ecx + NAME_BACK]; mov ebx, eax
    if img[top - 8 : top] != b"\x8d\xb1" + struct.pack("<I", c["NAME_BACK"]) + b"\x8b\xd8":
        problems.append("the loop does not start with esi at NAME_BACK and the count in ebx")
    limits = [struct.unpack("<I", m.group(1))[0] for m in ADD_LIMIT.finditer(img[t0:t1])]
    if limits != [c["MAX_MODELS"]]:
        problems.append(f"AddEnvModel's limits are {limits}, not MAX_MODELS")
    if img[target - 6 : target - 4] != b"\xff\x15":
        problems.append(f"no call through an address just before +{target:#x}")
    tables = {struct.unpack("<I", m.group(1))[0] for m in STUDIO_TABLE.finditer(img[t0:t1])}
    called = struct.unpack_from("<I", img, target - 4)[0]
    if tables != {called - MOD_EXTRADATA}:
        problems.append("the call before the jump is not the engine's Mod_Extradata")

    into = branches(img[t0:t1], t0)
    own = [s for s in into.get(nxt, []) if resume < s < nxt]
    if len(own) != 1:
        problems.append(f"{len(own)} jumps in the loop go to its end, not 1")
    elif stack_after(img[top:nxt], top, own[0]) != 0:
        problems.append("the loop's own jump to its end does not leave the stack as at its top")
    if stack_after(img[top:nxt], top, target) != 4:
        problems.append("not one argument on the stack at the jump")

    for at in range(target, resume):
        if at in into:
            problems.append(f"+{into[at][0]:#x} branches to +{at:#x}, in the replaced bytes")
    pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_BASERELOC"]])
    for block in getattr(pe, "DIRECTORY_ENTRY_BASERELOC", []):
        for entry in block.entries:
            if entry.type != 3:
                continue
            if target <= struct.unpack_from("<I", img, entry.rva)[0] - base < resume:
                problems.append(f"the address at +{entry.rva:#x} points into the replaced bytes")
            if target - 3 <= entry.rva < resume:
                problems.append(f"the replaced bytes hold a relocated address at +{entry.rva:#x}")
    if not problems:
        print(f"  loop +{top:#x}, jump at +{target:#x}, next model at +{nxt:#x}")
    return problems


def main():
    paths = [Path(p) for p in sys.argv[1:]] or DEFAULT_DLLS
    c = constants()
    failed = False
    for path in paths:
        print(path)
        if not path.is_file():
            print("  MISSING")
            failed = True
            continue
        problems = check(path, c)
        for problem in problems:
            print(f"  PROBLEM: {problem}")
        failed |= bool(problems)
    print("PROBLEMS FOUND" if failed else "MAP MODEL GUARD VERIFIED")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
