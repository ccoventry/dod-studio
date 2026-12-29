#!/usr/bin/env python3
"""Checks `map_name_guard.rs`'s addresses against real `client.dll` files.

`map_name_guard.rs` puts its own function in the table entry through which
DoD's spectator panel calls the client's `COM_FileBase` (issue #1965). The
unit tests prove the module's checks refuse another build; only the binaries
can prove:

  1. The entry holds the jump, the jump goes to `COM_FileBase`, and
     `COM_FileBase` starts with the bytes the module expects.
  2. `COM_FileBase` is cdecl with two arguments: it reads both from the stack
     and ends in a plain `ret`.
  3. The spectator panel calls the entry through the table's register
     (`call [reg+0x58]`, returning to the address the crashes logged), after
     the entry that gives the level's name.
  4. Nothing else calls `COM_FileBase` but the jump and one function that
     tests for an empty name first.

Constants are read out of `map_name_guard.rs` rather than restated.

Usage:
    python -I goldsrc-hooks/tools/verify_map_name_guard.py [client.dll ...]

Defaults to both movie installs. Needs `pip install pefile`.
"""

import re
import struct
import sys
from pathlib import Path

try:
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile`")

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_DLLS = [
    STEAM / "Half-Life - PRE-Anniversary for Movies" / "dod" / "cl_dlls" / "client.dll",
    STEAM / "Half-Life - POST-Anniversary for Movies" / "dod" / "cl_dlls" / "client.dll",
]
RUST = Path(__file__).resolve().parent.parent / "src" / "map_name_guard.rs"
TABLE = 0xC1AA0
LEVEL_NAME_ENTRY = 0x44
PANEL_RETURNS_TO = 0x7F8EA
OTHER_CALL = 0x220DB


def constants():
    text = RUST.read_text(encoding="utf-8")
    out = {}
    for name in ("SLOT_RVA", "THUNK_RVA", "FILE_BASE_RVA"):
        m = re.search(rf"const {name}: usize = (0x[0-9a-f_]+);", text)
        if not m:
            sys.exit(f"{name} not found in {RUST}")
        out[name] = int(m.group(1).replace("_", ""), 16)
    m = re.search(r"const FILE_BASE_BYTES: \[u8; \d+\] = \[(.*?)\];", text, re.S)
    out["BYTES"] = bytes(int(b, 16) for b in re.findall(r"0x([0-9a-f]{2})", m.group(1)))
    return out


def check(path, c):
    pe = pefile.PE(str(path))
    base = pe.OPTIONAL_HEADER.ImageBase
    img = pe.get_memory_mapped_image()
    slot, thunk, start = c["SLOT_RVA"], c["THUNK_RVA"], c["FILE_BASE_RVA"]
    word = lambda at: struct.unpack_from("<I", img, at)[0]
    target = lambda at: at + 5 + struct.unpack_from("<i", img, at + 1)[0]
    problems = []
    if word(slot) != base + thunk:
        problems.append(f"the entry at +{slot:#x} holds {word(slot):#x}, not the jump at +{thunk:#x}")
    if img[thunk] != 0xE9 or target(thunk) != start:
        problems.append(f"+{thunk:#x} is not a jump to +{start:#x}")
    if img[start : start + len(c["BYTES"])] != c["BYTES"]:
        problems.append("COM_FileBase does not start with FILE_BASE_BYTES")
    # `push edi; push ecx; push esi; call strncpy; add esp, 0xc; mov byte [edi+esi], 0; pop edi; pop esi; ret`
    end = img.find(b"\x57\x51\x56\xe8", start, start + 0x100)
    if end < 0 or img[end + 8 : end + 18] != bytes.fromhex("83c40cc6043700") + b"\x5f\x5e\xc3":
        problems.append("COM_FileBase does not end in strncpy, the closing 0 and a plain ret")
    if b"\x8b\x74\x24\x10" not in img[start:end]:
        problems.append("COM_FileBase does not read its second argument from the stack")
    call = img[PANEL_RETURNS_TO - 3 : PANEL_RETURNS_TO]
    if call[0] != 0xFF or call[1] & 0xF8 != 0x50 or TABLE + call[2] != slot:
        problems.append(f"no call through the entry just before +{PANEL_RETURNS_TO:#x} ({call.hex(' ')})")
    before = img[PANEL_RETURNS_TO - 0x60 : PANEL_RETURNS_TO - 3]
    if not re.search(rb"\xff[\x50-\x57]" + re.escape(bytes([LEVEL_NAME_ENTRY])), before):
        problems.append("the panel does not ask for the level's name just before")
    sites = []
    for s in pe.sections:
        if not s.Characteristics & 0x20000000:
            continue
        for at in range(s.VirtualAddress, s.VirtualAddress + s.Misc_VirtualSize - 5):
            if img[at] in (0xE8, 0xE9) and target(at) == start:
                sites.append(at)
    if sites != [thunk, OTHER_CALL]:
        problems.append("COM_FileBase is also reached from " + ", ".join(f"+{s:#x}" for s in sites))
    if b"\x80\x38\x00\x74" not in img[OTHER_CALL - 0x18 : OTHER_CALL]:
        problems.append("the other caller does not test for an empty name first")
    return problems


def main():
    c = constants()
    dlls = [Path(p) for p in sys.argv[1:]] or DEFAULT_DLLS
    bad = 0
    for dll in dlls:
        print(dll)
        problems = check(dll, c) if dll.exists() else ["missing"]
        for p in problems:
            print("  PROBLEM:", p)
        print("  MAP NAME GUARD VERIFIED" if not problems else "  FAILED")
        bad += bool(problems)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
