#!/usr/bin/env python3
"""Checks the engine facts `spec_xray/defer.rs` rests on (#1603), per build.

The module holds each x-rayed player back from the solid-entity pass and
draws him from `HUD_DrawNormalTriangles` with the engine's `currententity`
set to him. Nothing in it is a per-build address (it reads `currententity`'s
address out of `GetCurrentEntity` at run time and refuses any other bytes),
so this checks the claims its docs make, on each `hw.dll`:

  1. `GetCurrentEntity` (GETTER) is `mov eax, [currententity]; ret`, the
     shape `getter_global` accepts; its address is slot 6 of exactly one
     `engine_studio_api_t` in `.data` (recognised by slots 9 and 18, whose
     code is `mov eax, imm; ret` and `xor eax, eax; ret` on every build);
     and `currententity` itself is in a writable section of `hw.dll`.
  2. The solid-entity pass (ENTITY_LOOP) stores that same `currententity`
     before it draws, reads the entity's render mode (`+0x2f8`) before its
     first draw (only render mode 0 is drawn there), and calls
     `StudioDrawPlayer` through the studio interface's third field
     (`call [reg + 8]` / `mov eax, [eax + 8]`), `reg` loaded from one global
     (the interface pointer) every time. A called pass (PRE, 7561) has
     exactly one caller.
  3. R_RenderScene calls (DRAW_NORMAL_CALL) a function that reads
     `cldll_func_t` + 0x58, `HUD_DrawNormalTriangles`' slot (22), where
     `cldll_func_t` is the table `ClientDLL_HUD_Redraw` (REDRAW_READ) reads
     at + 0x0c (slot 3); that wrapper has one caller; the call comes after
     the entity pass; fog is switched off around it (`push 0; call F` before,
     `push 1; call F` after, F switching `GL_FOG`); and the transparent list
     (whose function holds the only call to the `HUD_DrawTransparentTriangles`
     wrapper, slot 23) is drawn after it.

Usage:
    python -I goldsrc-hooks/tools/verify_xray_draw_order.py [--build-7561 <folder>] [--allow-missing]

Checks both movie installs, and the 2017 build 7561 from a tester's DLLs when
`--build-7561` (or `DODSTUDIO_BUILD_7561`) names them (`build_7561.py`).
Exits non-zero when a check fails or when an install is missing; with
`--allow-missing` a missing install is named in the last line ("OK (not
checked: post)") instead, but nothing found at all still fails.
Needs `pip install pefile capstone`.
"""

import struct
import sys
from pathlib import Path

try:
    import capstone
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_7561  # noqa: E402

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")

# RVAs the docs cite: GetCurrentEntity, the entity loop (start, end), the call
# to the DrawNormalTriangles wrapper, and the `mov eax, [cl_funcs + 0x0c]` in
# ClientDLL_HUD_Redraw. `called`: whether the loop is its own function (PRE,
# 7561) or inlined into R_RenderScene (POST).
BUILDS = {
    "pre": {
        "dll": STEAM / "Half-Life - PRE-Anniversary for Movies" / "hw.dll",
        "GETTER": 0x87D60,
        "ENTITY_LOOP": (0x44860, 0x449EC),
        "called": True,
        "DRAW_NORMAL_CALL": 0x463CC,
        "REDRAW_READ": 0xBEAC,
    },
    "post": {
        "dll": STEAM / "Half-Life - POST-Anniversary for Movies" / "hw.dll",
        "GETTER": 0x1F3840,
        "ENTITY_LOOP": (0x244354, 0x244492),
        "called": False,
        "DRAW_NORMAL_CALL": 0x244590,
        "REDRAW_READ": 0x196F3C,
    },
}
BUILD_7561 = {
    "GETTER": 0x864E0,
    "ENTITY_LOOP": (0x43750, 0x438DC),
    "called": True,
    "DRAW_NORMAL_CALL": 0x4526C,
    "REDRAW_READ": 0xBDDC,
}
SLOT_HUD_REDRAW = 3
SLOT_DRAW_NORMAL_TRIANGLES = 22
SLOT_DRAW_TRANSPARENT_TRIANGLES = 23
# engine_studio_api_t: GetCurrentEntity's slot, and two others whose code has
# a fixed shape on every build (`mov eax, imm; ret`, `xor eax, eax; ret`).
SLOT_GET_CURRENT_ENTITY = 6
SLOT_SHAPED_MOV = 9
SLOT_SHAPED_XOR = 18
# cl_entity_t::curstate.rendermode.
RENDERMODE = 0x2F8
GL_FOG = 0xB60
# How far a function R_RenderScene calls is searched for the slot-23 call.
CALLEE_SPAN = 0x800


def section_of(pe, rva):
    for s in pe.sections:
        if s.VirtualAddress <= rva < s.VirtualAddress + max(s.Misc_VirtualSize, s.SizeOfRawData):
            return s
    return None


def callers(pe, img, target):
    """Every `call rel32` in `.text` that lands on `target`."""
    text = next(s for s in pe.sections if s.Name.startswith(b".text"))
    lo, hi = text.VirtualAddress, text.VirtualAddress + text.Misc_VirtualSize
    found = []
    at = img.find(b"\xe8", lo, hi)
    while 0 <= at < hi - 5:
        if at + 5 + struct.unpack_from("<i", img, at + 1)[0] == target:
            found.append(at)
        at = img.find(b"\xe8", at + 1, hi)
    return found


def call_target(img, at):
    """Where the `call rel32` at `at` goes, or None if it isn't one."""
    if img[at] != 0xE8:
        return None
    return at + 5 + struct.unpack_from("<i", img, at + 1)[0]


def studio_tables(pe, img, base, getter):
    """The `engine_studio_api_t`s in `.data` holding `getter` at its slot."""
    tables = []
    packed = struct.pack("<I", base + getter)
    at = img.find(packed)
    while at >= 0:
        section = section_of(pe, at)
        start = at - SLOT_GET_CURRENT_ENTITY * 4
        mov = struct.unpack_from("<I", img, start + SLOT_SHAPED_MOV * 4)[0] - base
        xor = struct.unpack_from("<I", img, start + SLOT_SHAPED_XOR * 4)[0] - base
        if (
            section is not None
            and section.Name.startswith(b".data")
            and 0 <= mov < len(img) - 6
            and 0 <= xor < len(img) - 3
            and img[mov] == 0xB8
            and img[mov + 5] == 0xC3
            and img[xor : xor + 3] in (b"\x33\xc0\xc3", b"\x31\xc0\xc3")
        ):
            tables.append(start)
        at = img.find(packed, at + 1)
    return tables


def nonzero_render_mode_path(md, img, base, at):
    """Where the pass goes for a non-zero render mode read at `at`: the
    branch of the first `je`/`jne` after the read, or None if there is none."""
    for ins in md.disasm(img[at : at + 0x14], base + at):
        if ins.mnemonic in ("je", "jne"):
            target = int(ins.op_str, 16) - base
            fallthrough = ins.address - base + ins.size
            return fallthrough if ins.mnemonic == "je" else target
    return None


def leaves_the_draw(md, img, base, at):
    """Whether the code at `at` hands the entity on (a call: AddTEntity) and
    jumps away before any `StudioDrawPlayer` (`+ 8]`) or brush draw."""
    called = False
    for ins in md.disasm(img[at : at + 0x20], base + at):
        if ins.op_str.endswith(" + 8]"):
            return False
        if ins.mnemonic == "call":
            called = True
        elif ins.mnemonic == "jmp":
            return called
    return False


def check(build):
    pe = pefile.PE(str(build["dll"]), fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    img = pe.get_memory_mapped_image()
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    ok = True

    def fail(why):
        nonlocal ok
        ok = False
        print(f"  FAIL {why}")

    # 1. The getter, its table slot, and where currententity lives.
    g = build["GETTER"]
    code = img[g : g + 6]
    if code[0] != 0xA1 or code[5] != 0xC3:
        fail(f"GetCurrentEntity at {g:#x} is {code.hex()}, not mov eax, [imm]; ret")
        return False
    current = struct.unpack_from("<I", code, 1)[0]
    tables = studio_tables(pe, img, base, g)
    if len(tables) != 1:
        fail(f"GetCurrentEntity is slot {SLOT_GET_CURRENT_ENTITY} of {len(tables)} studio tables in .data, not 1")
    holder = section_of(pe, current - base)
    writable = pefile.SECTION_CHARACTERISTICS["IMAGE_SCN_MEM_WRITE"]
    if holder is None or not holder.Characteristics & writable:
        fail(f"currententity {current - base:#x} is not in a writable section of hw.dll")
    holder_name = holder.Name.rstrip(bytes(1)).decode() if holder else "?"
    table = tables[0] if tables else 0
    print(
        f"  GetCurrentEntity {g:#x} (slot {SLOT_GET_CURRENT_ENTITY} of the studio table at {table:#x}) "
        f"reads currententity {current - base:#x} ({holder_name})"
    )

    # 2. The entity loop: stores currententity, reads the render mode, and
    # calls StudioDrawPlayer (+8) through one interface pointer.
    start, end = build["ENTITY_LOOP"]
    stores = 0
    rendermode_read = None
    first_draw = None
    loaded = {}
    interfaces = set()
    draws = 0
    for ins in md.disasm(img[start:end], base + start):
        rva = ins.address - base
        ops = ins.op_str
        if ins.mnemonic == "mov" and ops.startswith(f"dword ptr [{current:#x}],"):
            stores += 1
        if ins.mnemonic in ("mov", "cmp") and f"+ {RENDERMODE:#x}]" in ops and rendermode_read is None:
            rendermode_read = rva
        reg = None
        if ins.mnemonic == "call" and ops.startswith("dword ptr [") and ops.endswith(" + 8]"):
            reg = ops[len("dword ptr [") : -len(" + 8]")]
        elif ins.mnemonic == "mov" and ops.endswith(" + 8]") and ", dword ptr [" in ops:
            reg = ops.split(", dword ptr [")[1][: -len(" + 8]")]
        if reg is not None and reg in loaded:
            draws += 1
            interfaces.add(loaded[reg])
            if first_draw is None:
                first_draw = rva
        # Track which register holds which global: `mov reg, [imm]` loads
        # one, any other write to the register forgets it.
        if "," in ops:
            dest, src = (part.strip() for part in ops.split(",", 1))
            loaded.pop(dest, None)
            if ins.mnemonic == "mov" and src.startswith("dword ptr [0x") and src.endswith("]"):
                loaded[dest] = int(src[len("dword ptr [") : -1], 16)
    if not stores:
        fail("the entity loop never stores currententity")
    if not draws:
        fail("the entity loop has no StudioDrawPlayer call (+8 of a loaded interface pointer)")
    elif len(interfaces) != 1:
        fail(f"the StudioDrawPlayer calls go through {len(interfaces)} globals, not one interface pointer")
    if rendermode_read is None or (first_draw is not None and rendermode_read > first_draw):
        fail("the entity loop doesn't read the render mode before it draws")
    else:
        skip = nonzero_render_mode_path(md, img, base, rendermode_read)
        if skip is None or not leaves_the_draw(md, img, base, skip):
            fail("a non-zero render mode doesn't leave the solid draw (to the transparent list)")
    print(
        f"  entity loop: {stores} currententity store(s), render mode read at {rendermode_read or 0:#x}, "
        f"{draws} StudioDrawPlayer call(s) through {', '.join(f'{i - base:#x}' for i in sorted(interfaces))}"
    )
    if build["called"]:
        pass_callers = callers(pe, img, start)
        if len(pass_callers) != 1:
            fail(f"the entity pass has {len(pass_callers)} callers, not 1")
        else:
            print(f"  entity pass: one caller, {pass_callers[0]:#x}")

    # 3. The DrawNormalTriangles call after it.
    redraw = next(md.disasm(img[build["REDRAW_READ"] : build["REDRAW_READ"] + 8], 0))
    if redraw.bytes[0] != 0xA1:
        fail(f"ClientDLL_HUD_Redraw's read is {redraw.mnemonic} {redraw.op_str}")
        return False
    cl_funcs = struct.unpack_from("<I", redraw.bytes, 1)[0] - SLOT_HUD_REDRAW * 4
    c = build["DRAW_NORMAL_CALL"]
    target = call_target(img, c)
    if target is None:
        fail(f"no call at {c:#x}")
        return False
    normal_slot = cl_funcs + SLOT_DRAW_NORMAL_TRIANGLES * 4
    if not any(
        ins.op_str == f"eax, dword ptr [{normal_slot:#x}]"
        for ins in md.disasm(img[target : target + 16], base + target)
    ):
        fail(f"the call at {c:#x} ({target:#x}) doesn't read cldll_func_t slot 22 ({normal_slot:#x})")
    if len(callers(pe, img, target)) != 1:
        fail(f"the HUD_DrawNormalTriangles wrapper {target:#x} has more than one caller")
    # PRE and 7561 call the entity pass a few instructions before; POST has
    # it inlined just above.
    called_before = any(call_target(img, i) == start for i in range(c - 0x30, c))
    if not (called_before or end <= c < end + 0x200):
        fail("the DrawNormalTriangles call doesn't follow the entity pass")
    print(f"  {c:#x} calls {target:#x} (its only caller), which reads HUD_DrawNormalTriangles' slot")

    # Fog off around it: `push 0; call F` just before, `push 1; call F` just
    # after, F switching GL_FOG.
    def fog_toggle(lo, hi, arg):
        for i in range(lo, hi):
            if img[i : i + 2] == bytes([0x6A, arg]):
                f = call_target(img, i + 2)
                if f is not None and struct.pack("<BI", 0x68, GL_FOG) in img[f : f + 0x20]:
                    return f
        return None

    off = fog_toggle(c - 0x10, c, 0)
    on = fog_toggle(c + 5, c + 0x20, 1)
    if off is None or on is None or off != on:
        fail("fog isn't switched off around the DrawNormalTriangles call (defer.rs turns it back on)")
    else:
        print(f"  fog switched off around it through {off:#x}")

    # The transparent list after it: the slot-23 wrapper's only caller sits in
    # a function R_RenderScene calls after the normal triangles.
    transparent_slot = cl_funcs + SLOT_DRAW_TRANSPARENT_TRIANGLES * 4
    wrapper = img.find(b"\xa1" + struct.pack("<I", transparent_slot))
    wrapper_callers = callers(pe, img, wrapper) if wrapper >= 0 else []
    if len(wrapper_callers) != 1:
        fail(f"the HUD_DrawTransparentTriangles wrapper has {len(wrapper_callers)} callers, not 1")
        return False
    later = [
        f
        for ins in md.disasm(img[c + 5 : c + 0x100], base + c + 5)
        if ins.mnemonic == "call"
        and (f := call_target(img, ins.address - base)) is not None
        and f <= wrapper_callers[0] < f + CALLEE_SPAN
    ]
    if not later:
        fail("the transparent list isn't drawn after the DrawNormalTriangles call")
    else:
        print(f"  the transparent list ({later[0]:#x}, ending in HUD_DrawTransparentTriangles) is drawn after it")
    return ok


def main():
    folder = build_7561.take()
    allow_missing = "--allow-missing" in sys.argv
    builds = dict(BUILDS)
    if folder is not None:
        builds["7561"] = {**BUILD_7561, "dll": build_7561.dll(folder, "hw.dll")}
    good = True
    checked = 0
    missing = []
    for name, build in builds.items():
        print(name)
        if not build["dll"].is_file():
            print(f"  skipped: no {build['dll']}")
            missing.append(name)
            continue
        checked += 1
        good &= check(build)
    if folder is None:
        build_7561.skipped()
    if not checked:
        print("FAILED: nothing checked (no hw.dll found)")
        sys.exit(1)
    if not good:
        print("FAILED")
        sys.exit(1)
    if missing:
        names = ", ".join(missing)
        if not allow_missing:
            print(f"FAILED: not checked: {names} (--allow-missing to accept)")
            sys.exit(1)
        print(f"OK (not checked: {names})")
        sys.exit(0)
    print("OK")
    sys.exit(0)


if __name__ == "__main__":
    main()
