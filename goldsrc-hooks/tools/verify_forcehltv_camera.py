#!/usr/bin/env python3
"""Checks `forcehltv_camera.rs`'s facts against each install's `client.dll`.

The fix takes `cldll_func_t` slot `SLOT_HUD_PROCESS_PLAYER_STATE` of the
table `F` builds (`engine/client_exports.rs`) and puts `g_iUser1`/`g_iUser2`
(`spectator_target.rs`'s `MODE_RVA`/`TARGET_RVA`) back after it. Nothing at
runtime can prove the slot, so this does (`check_slot` re-reads the two
stores in the game before trusting them):

  1. `F` writes that slot with the address of the export named
     `HUD_ProcessPlayerState`.
  2. That function calls `GetLocalPlayer` and compares the entity's number,
     and then stores into `MODE_RVA` and `TARGET_RVA`: the copy of the local
     player's `iuser1`/`iuser2` the fix undoes under `dem_forcehltv 1`.
  3. The two stores sit at `MODE_STORE_AT`/`TARGET_STORE_AT` from the
     function's start, with the opcodes `check_slot` reads at run time.

Every constant comes out of the Rust sources rather than being restated here.

Usage:
    python goldsrc-hooks/tools/verify_forcehltv_camera.py [game-folder ...]

A game folder is the one holding `hl.exe` (default: both movie installs).
Needs `pip install pefile capstone`.
"""

import re
import sys
from pathlib import Path

try:
    import pefile
    import capstone  # noqa: F401
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

sys.path.insert(0, str(Path(__file__).resolve().parent))
from survey_client_dll import Image  # noqa: E402

SRC = Path(__file__).resolve().parent.parent / "src"
STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_GAMES = [
    STEAM / "Half-Life - PRE-Anniversary for Movies",
    STEAM / "Half-Life - POST-Anniversary for Movies",
]
# `F`'s own RVA, as `verify_hide_sprite_slot.py` takes it.
F_RVA = 0x2A700


def rust_const(path: Path, name: str) -> int:
    match = re.search(rf"const {name}: usize = (0x[0-9a-f_]+|\d+);", path.read_text(encoding="utf-8"))
    if not match:
        raise SystemExit(f"could not find `const {name}` in {path.name}")
    return int(match.group(1).replace("_", ""), 0)


def verify(game: Path) -> bool:
    slot = rust_const(SRC / "engine" / "client_exports.rs", "SLOT_HUD_PROCESS_PLAYER_STATE")
    mode = rust_const(SRC / "spectator_target.rs", "MODE_RVA")
    target = rust_const(SRC / "spectator_target.rs", "TARGET_RVA")
    dll = game / "dod" / "cl_dlls" / "client.dll"
    print(f"\n==== {dll} ====")
    img = Image(dll)
    ok = True

    def check(passed, message):
        nonlocal ok
        ok &= bool(passed)
        print(("OK   " if passed else "FAIL ") + message)

    slots = {}
    for ins in img.disasm(F_RVA, F_RVA + 0x400):
        m = re.fullmatch(r"dword ptr \[esp \+ (0x[0-9a-f]+)\], (0x[0-9a-f]+)", ins.op_str)
        if ins.mnemonic == "mov" and m and int(m.group(1), 16) >= 8:
            slots[(int(m.group(1), 16) - 8) // 4] = int(m.group(2), 16)
    pe = pefile.PE(str(dll))
    pe.parse_data_directories()
    exports = {e.address: e.name.decode() for e in pe.DIRECTORY_ENTRY_EXPORT.symbols if e.name}
    func = slots.get(slot, img.base) - img.base
    check(exports.get(func) == "HUD_ProcessPlayerState",
          f"F writes slot {slot} = {func:#x}, the export {exports.get(func)!r}")

    body = [(i.address - img.base, i.mnemonic, i.op_str) for i in img.disasm(func, func + 0x460)]

    def store_to(rva):
        text = hex(img.base + rva)
        return next((a for a, mn, op in body if mn == "mov" and op.startswith(f"dword ptr [{text}], ")), None)

    mode_at, target_at = store_to(mode), store_to(target)
    check(mode_at and target_at, f"it stores g_iUser1 (client+{mode:#x}) at {mode_at and hex(mode_at)} "
                                 f"and g_iUser2 (client+{target:#x}) at {target_at and hex(target_at)}")
    if not mode_at or not target_at:
        return False
    # The run-time check (`check_slot`) reads the two stores at fixed
    # distances from the function's start.
    camera_rs = SRC / "forcehltv_camera.rs"
    mode_store = rust_const(camera_rs, "MODE_STORE_AT")
    target_store = rust_const(camera_rs, "TARGET_STORE_AT")
    image = pe.get_memory_mapped_image()
    check(mode_at - func == mode_store and image[mode_at:mode_at + 2] == b"\x89\x15",
          f"MODE_STORE_AT {mode_store:#x}: the `mov [g_iUser1], edx` (89 15) at +{mode_at - func:#x}")
    check(target_at - func == target_store and image[target_at:target_at + 1] == b"\xa3",
          f"TARGET_STORE_AT {target_store:#x}: the `mov [g_iUser2], eax` (a3) at +{target_at - func:#x}")
    # The gate before the stores: `GetLocalPlayer()` through `gEngfuncs`,
    # then a compare of `dst->number` (`[reg + 4]`) and a `jne` past them.
    before = [(a, mn, op) for a, mn, op in body if a < mode_at]
    gate = next(((a, op) for a, mn, op in reversed(before) if mn == "cmp"), None)
    call = next((a for a, mn, op in reversed(before)
                 if mn == "call" and op.startswith("dword ptr [") and gate and a < gate[0]), None)
    number = gate and any(re.fullmatch(r"mov e\w\w, dword ptr \[e\w\w \+ 4\]", f"{mn} {op}")
                          for a, mn, op in before if call and call < a < gate[0])
    check(call and gate and gate[0] - call < 0x20 and number,
          f"only for the local player: GetLocalPlayer at {call and hex(call)}, "
          f"the entity number compared at {gate and hex(gate[0])}")
    return ok


def main() -> int:
    games = [Path(a) for a in sys.argv[1:]] or [g for g in DEFAULT_GAMES if g.is_dir()]
    ok = all([verify(g) for g in games])
    print("\nVERIFIED" if ok else "\nMISMATCH -- do not ship")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
