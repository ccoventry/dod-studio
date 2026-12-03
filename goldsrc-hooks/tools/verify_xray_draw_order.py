#!/usr/bin/env python3
"""Checks the engine facts `spec_xray/defer.rs` rests on (#1603), per build.

The module holds each glowing player back from the solid-entity pass and
draws him from `HUD_DrawNormalTriangles` with the engine's `currententity`
set to him. Nothing in it is a per-build address (it reads `currententity`'s
address out of `GetCurrentEntity` at run time and refuses any other bytes),
so this checks the claims its docs make, on each `hw.dll`:

  1. `GetCurrentEntity` (GETTER) is `mov eax, [currententity]; ret`, the
     shape `getter_global` accepts, and its address sits in a data table
     (the engine's `engine_studio_api_t`, slot 0).
  2. The solid-entity pass (ENTITY_LOOP) stores that same `currententity`
     before it draws, and calls `StudioDrawPlayer` through the studio
     interface's third field (`call [reg + 8]` / `mov eax, [eax + 8]`).
  3. R_RenderScene calls (DRAW_NORMAL_CALL) a function that reads
     `cldll_func_t` + 0x58, `HUD_DrawNormalTriangles`' slot (22), where
     `cldll_func_t` is the table `ClientDLL_HUD_Redraw` (REDRAW_READ) reads
     at + 0x0c (slot 3) -- and that call comes after the entity loop.

Usage:
    python -I goldsrc-hooks/tools/verify_xray_draw_order.py

Checks both movie installs. Needs `pip install pefile capstone`.
"""

import struct
import sys
from pathlib import Path

try:
    import capstone
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")

# RVAs the docs cite: GetCurrentEntity, the entity loop's first
# `currententity` store, the call to the DrawNormalTriangles wrapper, and the
# `mov eax, [cl_funcs + 0x0c]` in ClientDLL_HUD_Redraw.
BUILDS = {
    "pre": {
        "game": STEAM / "Half-Life - PRE-Anniversary for Movies",
        "GETTER": 0x87D60,
        "ENTITY_LOOP": (0x44860, 0x449EC),
        "DRAW_NORMAL_CALL": 0x463CC,
        "REDRAW_READ": 0xBEAC,
    },
    "post": {
        "game": STEAM / "Half-Life - POST-Anniversary for Movies",
        "GETTER": 0x1F3840,
        "ENTITY_LOOP": (0x244354, 0x244492),
        "DRAW_NORMAL_CALL": 0x244590,
        "REDRAW_READ": 0x196F3C,
    },
}
SLOT_HUD_REDRAW = 3
SLOT_DRAW_NORMAL_TRIANGLES = 22


def check(name, build):
    pe = pefile.PE(str(build["game"] / "hw.dll"), fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    img = pe.get_memory_mapped_image()
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    ok = True

    def fail(why):
        nonlocal ok
        ok = False
        print(f"  FAIL {why}")

    # 1. The getter.
    g = build["GETTER"]
    code = img[g : g + 6]
    if code[0] != 0xA1 or code[5] != 0xC3:
        fail(f"GetCurrentEntity at {g:#x} is {code.hex()}, not mov eax, [imm]; ret")
        return False
    current = struct.unpack_from("<I", code, 1)[0]
    if img.find(struct.pack("<I", base + g)) < 0:
        fail("no table holds GetCurrentEntity's address")
    print(f"  GetCurrentEntity {g:#x} reads currententity {current - base:#x}")

    # 2. The entity loop stores it and calls StudioDrawPlayer (+8).
    start, end = build["ENTITY_LOOP"]
    stores = draws = 0
    for ins in md.disasm(img[start:end], base + start):
        text = f"{ins.mnemonic} {ins.op_str}"
        if ins.mnemonic == "mov" and text.startswith(f"mov dword ptr [{current:#x}],"):
            stores += 1
        if text in ("call dword ptr [ecx + 8]", "mov eax, dword ptr [eax + 8]"):
            draws += 1
    if not stores:
        fail("the entity loop never stores currententity")
    if not draws:
        fail("the entity loop has no StudioDrawPlayer call (+8)")
    print(f"  entity loop: {stores} currententity store(s), {draws} StudioDrawPlayer call(s)")

    # 3. The DrawNormalTriangles call after it.
    redraw = next(md.disasm(img[build["REDRAW_READ"] : build["REDRAW_READ"] + 8], 0))
    if redraw.bytes[0] != 0xA1:
        fail(f"ClientDLL_HUD_Redraw's read is {redraw.mnemonic} {redraw.op_str}")
        return False
    cl_funcs = struct.unpack_from("<I", redraw.bytes, 1)[0] - SLOT_HUD_REDRAW * 4
    slot = cl_funcs + SLOT_DRAW_NORMAL_TRIANGLES * 4
    c = build["DRAW_NORMAL_CALL"]
    if img[c] != 0xE8:
        fail(f"no call at {c:#x}")
        return False
    target = c + 5 + struct.unpack_from("<i", img, c + 1)[0]
    reads = any(
        ins.op_str == f"eax, dword ptr [{slot:#x}]"
        for ins in md.disasm(img[target : target + 16], base + target)
    )
    if not reads:
        fail(f"the call at {c:#x} ({target:#x}) doesn't read cldll_func_t slot 22 ({slot:#x})")
    # PRE calls the entity pass (`R_DrawEntitiesOnList`) a few instructions
    # before; POST has it inlined just above.
    called_before = any(
        img[i] == 0xE8 and i + 5 + struct.unpack_from("<i", img, i + 1)[0] == start
        for i in range(c - 0x30, c)
    )
    if not (called_before or end <= c < end + 0x200):
        fail("the DrawNormalTriangles call doesn't follow the entity pass")
    print(f"  {c:#x} calls {target:#x}, which reads HUD_DrawNormalTriangles' slot")
    return ok


def main():
    good = True
    for name, build in BUILDS.items():
        print(name)
        if not (build["game"] / "hw.dll").is_file():
            print("  skipped: no hw.dll")
            continue
        good &= check(name, build)
    print("OK" if good else "FAILED")
    sys.exit(0 if good else 1)


if __name__ == "__main__":
    main()
