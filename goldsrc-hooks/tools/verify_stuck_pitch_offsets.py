#!/usr/bin/env python3
"""Checks `spectator_stuck_pitch.rs` against a real DoD `client.dll` (#1958).

The module writes `g_iUser3` in an HLTV view. A wrong address would write an
int into some other variable: compiled fine, wrong in game. Every constant is
read out of the Rust.

  1. `MORTAR_PATTERN` and `DIRECTOR_PATTERN` match once each in `.text`, and
     name the same address, four bytes after `spectator_target.rs`'s target.
  2. `V_CalcNormalRefdef` still calls the mortar check (the fault itself).
  3. `HUD_ProcessPlayerState` stores the local player's `iuser3` there.
  4. `CHudSpectator::InitHUDData` zeroes the spectator HUD's copy of the
     director's second target, and not `g_iUser3`: what a load clears and what
     it leaves.
  5. Nothing else writes `g_iUser3`: every relocation that names it is decoded,
     and each is a plain read or one of three stores, the one in (3) and the
     director's two (`DirectorMessage`, `SetModes`). Its address is never taken.
  6. `EASING_PATTERN` matches once, in `V_CalcNormalRefdef`; its first call is
     the mortar check, its second the function that reads the noted clock; and
     `HUD_ProcessPlayerState` calls the two functions that write that clock.

Usage:
    python goldsrc-hooks/tools/verify_stuck_pitch_offsets.py [path-to-client.dll]

Defaults to the pre-Anniversary movies install; `client.dll` is the same file
in the 25th Anniversary one (run it on both). Requires `pefile` and `capstone`.
"""

import re
import struct
import sys
from pathlib import Path

try:
    import capstone
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

DEFAULT_DLL = Path(
    r"C:\Program Files (x86)\Steam\steamapps\common"
    r"\Half-Life - PRE-Anniversary for Movies\dod\cl_dlls\client.dll"
)
SRC = Path(__file__).resolve().parent.parent / "src"

# Where the functions are in the one client.dll checked.
CALC_NORMAL_REFDEF = (0x4F430, 0x50120)
PROCESS_PLAYER_STATE = (0x30DC0, 0x3120D)
INIT_HUD_DATA = (0x3A120, 0x3A1C6)
DIRECTOR_MESSAGE = (0x38030, 0x38370)
SET_MODES = (0x38850, 0x38A54)


def rust_string(src, name):
    m = re.search(rf"const {name}: &str\s*=\s*(.*?);", src, re.S)
    if not m:
        sys.exit(f"could not find {name}")
    body = re.sub(r"\\\s*\n\s*", "", m.group(1))
    return " ".join(p.strip() for p in re.findall(r'"([^"]*)"', body)).strip()


def rust_int(src, name):
    m = re.search(rf"const {name}:\s*usize\s*=\s*(\w+);", src)
    if not m:
        sys.exit(f"could not find {name}")
    return int(m.group(1).replace("_", ""), 0)


def find_all(code, pattern):
    want = [None if t == "??" else int(t, 16) for t in pattern.split()]
    return [i for i in range(len(code) - len(want) + 1)
            if code[i] == want[0] and all(w is None or code[i + k] == w for k, w in enumerate(want))]


def uses_of(pe, md, code, rva0, address):
    """Every instruction that names `address`, as (rva, "read" | "store" | what
    else it is), from the base relocations. Each relocation is decoded from the
    start of its instruction, which is up to 7 bytes before it."""
    out = []
    for block in pe.DIRECTORY_ENTRY_BASERELOC:
        for entry in block.entries:
            if entry.type != 3 or struct.unpack("<I", pe.get_data(entry.rva, 4))[0] != address:
                continue
            at = entry.rva - rva0
            if not 0 <= at < len(code):
                out.append((entry.rva, "a pointer outside .text"))
                continue
            out.append(use_at(md, code, rva0, at, address))
    return out


def use_at(md, code, rva0, at, address):
    """What the instruction whose 4 address bytes sit at `at` does with them."""
    start = instruction_start(md, code, rva0, at)
    if start is None:
        return rva0 + at, "an instruction that could not be decoded"
    insn = next(md.disasm(code[start:start + 16], rva0 + start))
    memory = [(n, o) for n, o in enumerate(insn.operands)
              if o.type == capstone.x86.X86_OP_MEM and o.mem.disp & 0xFFFFFFFF == address]
    if len(memory) != 1 or memory[0][1].mem.base or memory[0][1].mem.index or insn.mnemonic == "lea":
        return insn.address, f"`{insn.mnemonic} {insn.op_str}` (the address itself)"
    if insn.mnemonic == "mov":
        return insn.address, "store" if memory[0][0] == 0 else "read"
    if insn.mnemonic in ("cmp", "test", "push", "fild"):
        return insn.address, "read"
    # Two-operand arithmetic with the value as its source only reads it.
    if memory[0][0] == 1 and insn.mnemonic in ("add", "sub", "and", "or", "xor", "imul", "movsx", "movzx"):
        return insn.address, "read"
    return insn.address, f"`{insn.mnemonic} {insn.op_str}`"


def instruction_start(md, code, rva0, at):
    """Where the instruction holding `at` starts: a linear decode from each of
    the bytes before it runs back in step within a few instructions, so the
    start most of them agree on is the real one."""
    votes = {}
    for back in range(8, 72):
        for insn in md.disasm(code[max(at - back, 0):at + 12], max(at - back, 0)):
            if insn.address <= at < insn.address + insn.size:
                votes[insn.address] = votes.get(insn.address, 0) + 1
                break
    return max(votes, key=votes.get) if votes else None


def main():
    dll = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_DLL
    src = (SRC / "spectator_stuck_pitch.rs").read_text(encoding="utf-8")
    target_src = (SRC / "spectator_target.rs").read_text(encoding="utf-8")
    pe = pefile.PE(str(dll))
    base = pe.OPTIONAL_HEADER.ImageBase
    text = next(s for s in pe.sections if s.Name.rstrip(b"\0") == b".text")
    code, rva0 = text.get_data(), text.VirtualAddress
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    md.detail = True
    failures = []

    def body(span):
        start, end = span
        return list(md.disasm(code[start - rva0:end - rva0], start))

    def u32(at):
        return struct.unpack_from("<I", code, at)[0]

    hits = {name: find_all(code, rust_string(src, name)) for name in ("MORTAR_PATTERN", "DIRECTOR_PATTERN")}
    for name, found in hits.items():
        if len(found) != 1:
            failures.append(f"{name} matches {len(found)} times")
    if failures:
        print("FAIL\n" + "\n".join(failures))
        return 1
    mortar, director = hits["MORTAR_PATTERN"][0], hits["DIRECTOR_PATTERN"][0]
    value = u32(mortar + rust_int(src, "MORTAR_VALUE_AT"))
    written = u32(director + rust_int(src, "DIRECTOR_VALUE_AT"))
    second = u32(director + rust_int(src, "SECOND_OFFSET_AT"))
    target = base + rust_int(target_src, "TARGET_RVA")
    if not value == written == target + 4:
        failures.append(f"the mortar check reads {value:#x}, the director writes {written:#x}, "
                        f"the target is at {target:#x}")

    calls = [i for i in body(CALC_NORMAL_REFDEF) if i.mnemonic == "call" and i.op_str == hex(rva0 + mortar)]
    if not calls:
        failures.append("V_CalcNormalRefdef does not call the mortar check")

    init = body(INIT_HUD_DATA)
    if not any(i.mnemonic == "mov" and i.op_str == f"dword ptr [esi + {second:#x}], ebx" for i in init):
        failures.append(f"InitHUDData does not zero the second target at +{second:#x}")
    ebx = [f"{i.mnemonic} {i.op_str}" for i in init
           if i.op_str.split(",")[0] == "ebx" and i.mnemonic not in ("push", "pop", "cmp", "test")]
    if ebx != ["xor ebx, ebx"]:
        failures.append(f"InitHUDData's ebx is not 0 throughout: {ebx}")

    uses = uses_of(pe, md, code, rva0, value)
    stores = [at for at, kind in uses if kind == "store"]
    reads = [at for at, kind in uses if kind == "read"]
    failures += [f"g_iUser3 at +{at:#x}: {kind}" for at, kind in uses if kind not in ("read", "store")]
    homes = {"HUD_ProcessPlayerState": PROCESS_PLAYER_STATE, "DirectorMessage": DIRECTOR_MESSAGE,
             "SetModes": SET_MODES}
    for name, (start, end) in homes.items():
        inside = [s for s in stores if start <= s < end]
        if len(inside) != 1:
            failures.append(f"{name} stores g_iUser3 {len(inside)} times, expected once")
    if len(stores) != len(homes):
        failures.append(f"{len(stores)} stores of g_iUser3, expected {len(homes)}: {[hex(s) for s in stores]}")

    noted = None
    easing = find_all(code, rust_string(src, "EASING_PATTERN"))
    if len(easing) != 1 or not CALC_NORMAL_REFDEF[0] <= rva0 + easing[0] < CALC_NORMAL_REFDEF[1]:
        failures.append(f"EASING_PATTERN matches at {[hex(rva0 + e) for e in easing]}")
    else:
        def target(name):
            at = easing[0] + rust_int(src, name)
            return at + 4 + struct.unpack_from("<i", code, at)[0]
        if target("EASING_MORTAR_REL_AT") != mortar:
            failures.append("EASING_PATTERN's first call is not the mortar check")
        reader = target("EASING_NOTED_REL_AT")
        if code[reader:reader + 2] != b"\xd9\x81" or code[reader + 6] != 0xC3:
            failures.append(f"+{rva0 + reader:#x} does not read the noted clock")
        offset = u32(reader + rust_int(src, "NOTED_OFFSET_AT"))
        noted = u32(easing[0] + rust_int(src, "EASING_HUD_AT")) + offset - base
        stamps = [i for i in body(PROCESS_PLAYER_STATE) if i.mnemonic == "call" and i.op_str.startswith("0x")
                  and any(s.mnemonic == "fstp" and s.op_str == f"dword ptr [esi + {offset:#x}]"
                          for s in list(md.disasm(code[int(i.op_str, 16) - rva0:][:24], 0))[:4])]
        if len(stamps) != 2:
            failures.append(f"HUD_ProcessPlayerState notes the clock {len(stamps)} times, expected twice")

    if failures:
        print("FAIL\n" + "\n".join(failures))
        return 1
    print(f"OK: {dll}\n  g_iUser3 +{value - base:#x}, mortar check +{rva0 + mortar:#x} "
          f"(called from V_CalcNormalRefdef at {', '.join(f'+{i.address:#x}' for i in calls)}), "
          f"director's store +{rva0 + director:#x}, second target at this+{second:#x}, "
          f"stores {', '.join(f'+{s:#x}' for s in stores)}, {len(reads)} reads, "
          f"noted clock +{noted:#x}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
