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
  5. Nothing else writes `g_iUser3`: three stores in all, the one in (3)
     and the director's two (`DirectorMessage`, `SetModes`).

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


def stores_to(code, address):
    """Offsets of every `mov [address], reg` or `mov [address], imm32`."""
    wanted = struct.pack("<I", address)
    out = []
    at = code.find(wanted)
    while at >= 0:
        modrm = code[at - 1]
        if modrm == 0xA3:
            out.append(at - 1)
        elif code[at - 2] in (0x89, 0xC7) and modrm & 0xC7 == 0x05:
            out.append(at - 2)
        at = code.find(wanted, at + 1)
    return out


def main():
    dll = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_DLL
    src = (SRC / "spectator_stuck_pitch.rs").read_text(encoding="utf-8")
    target_src = (SRC / "spectator_target.rs").read_text(encoding="utf-8")
    pe = pefile.PE(str(dll))
    base = pe.OPTIONAL_HEADER.ImageBase
    text = next(s for s in pe.sections if s.Name.rstrip(b"\0") == b".text")
    code, rva0 = text.get_data(), text.VirtualAddress
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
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

    stores = [rva0 + s for s in stores_to(code, value)]
    homes = {"HUD_ProcessPlayerState": PROCESS_PLAYER_STATE, "DirectorMessage": DIRECTOR_MESSAGE,
             "SetModes": SET_MODES}
    for name, (start, end) in homes.items():
        inside = [s for s in stores if start <= s < end]
        if len(inside) != 1:
            failures.append(f"{name} stores g_iUser3 {len(inside)} times, expected once")
    if len(stores) != len(homes):
        failures.append(f"{len(stores)} stores of g_iUser3, expected {len(homes)}: {[hex(s) for s in stores]}")

    if failures:
        print("FAIL\n" + "\n".join(failures))
        return 1
    print(f"OK: {dll}\n  g_iUser3 +{value - base:#x}, mortar check +{rva0 + mortar:#x} "
          f"(called from V_CalcNormalRefdef at {', '.join(f'+{i.address:#x}' for i in calls)}), "
          f"director's store +{rva0 + director:#x}, second target at this+{second:#x}, "
          f"stores {', '.join(f'+{s:#x}' for s in stores)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
