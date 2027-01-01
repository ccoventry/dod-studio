#!/usr/bin/env python3
"""Checks `demo_seek/body_clock.rs`'s facts against each install's `client.dll`.

A stepped seek gives each dead body the age playing in would have given it
(#1601). It writes the fields `client.dll` keeps a body's clock in, so this
checks that they are the ones the game reads:

  1. `CALLBACK_PATTERN` matches one place, and the speed that callback sinks a
     body by is `SINK_SPEED`.
  2. The code that makes a body hands the effect that callback, sets
     `curstate.fuser2` to the HUD's clock plus `SETTLE_SECONDS`, and `die` to
     that plus `cl_corpsestay` plus `SINK_SECONDS`. The callback and the maker
     read the same cvar pointer.
  3. One loop clears the game's table of `MAX_BODIES` bodies, by a `die` of 0
     in each, which `ended_by_the_game` looks for. What calls it is not checked.
  4. `HUD_TempEntUpdate` marks an effect it frees with a `die` of -1, as
     `free_effect` in `demo_seek/bodies.rs` does.
  5. `F` writes slot `SLOT_HUD_TEMP_ENT_UPDATE` of `cldll_func_t` with the
     address of the export named `HUD_TempEntUpdate`.

The numbers checked come out of the Rust sources rather than being restated
here. The addresses and lengths of the game's own functions are restated, and so
are the offsets `DIE`, `CALLBACK` and `FUSER2`, which `engine/sdk.rs` asserts too
when it compiles.

Usage:
    python goldsrc-hooks/tools/verify_body_offsets.py [game-folder ...]

A game folder is the one holding `hl.exe` (default: both movie installs).
Needs `pip install pefile`.
"""

import re
import struct
import sys
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent / "src"
BODY_CLOCK = SRC / "demo_seek" / "body_clock.rs"
CLIENT_EXPORTS = SRC / "engine" / "client_exports.rs"
STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_GAMES = [
    STEAM / "Half-Life - PRE-Anniversary for Movies",
    STEAM / "Half-Life - POST-Anniversary for Movies",
]
# `F`'s own RVA, as `verify_forcehltv_camera.py` takes it.
F_RVA = 0x2A700
# `tempent_s` (`common/r_efx.h`) and its entity's `curstate`.
DIE = 0x04
CALLBACK = 0x28
FUSER2 = 0x40C


def rust_number(path: Path, name: str) -> float:
    match = re.search(rf"const {name}: (?:f32|usize) = ([\d.]+);", path.read_text(encoding="utf-8"))
    if not match:
        raise SystemExit(f"could not find `const {name}` in {path.name}")
    return float(match.group(1))


def rust_pattern(path: Path, name: str) -> str:
    match = re.search(rf'const {name}: &str = "([^"]*)";', path.read_text(encoding="utf-8"))
    if not match:
        raise SystemExit(f"could not find `const {name}` in {path.name}")
    return match.group(1).replace("\\", " ")


def code_regex(pattern: str) -> re.Pattern:
    """A hook pattern as a regex, each run of four wildcards a captured address."""
    tokens = pattern.split()
    out, i = b"", 0
    while i < len(tokens):
        if tokens[i:i + 4] == ["??"] * 4:
            out, i = out + b"(.{4})", i + 4
        else:
            out, i = out + re.escape(bytes.fromhex(tokens[i])), i + 1
    return re.compile(out, re.DOTALL)


def address(raw: bytes) -> int:
    return struct.unpack("<I", raw)[0]


def check_bodies(image: bytes, base: int, check) -> None:
    """Facts 1 to 4, on `client.dll` as it is mapped."""

    def number_at(raw):
        at = address(raw) - base
        return struct.unpack_from("<f", image, at)[0] if 0 <= at <= len(image) - 4 else None

    found = list(code_regex(rust_pattern(BODY_CLOCK, "CALLBACK_PATTERN")).finditer(image))
    check(len(found) == 1, f"CALLBACK_PATTERN matches {[hex(m.start()) for m in found]}, one place")
    if len(found) != 1:
        return
    callback = found[0].start()
    stay, _none, speed = found[0].groups()
    want = rust_number(BODY_CLOCK, "SINK_SPEED")
    check(number_at(speed) == want, f"a body sinks {number_at(speed)} units a second, SINK_SPEED {want}")

    # fld [m_flTime]; fadd [settle]; fst [ecx + fuser2]; mov eax, [cl_corpsestay]
    # ... mov [ecx + callback], imm32 ... fadd [sink]; xor esi, esi; fstp [ecx + die]
    maker = re.compile(
        rb"\xd9\x05.{4}\xd8\x05(.{4})\xd9\x91" + re.escape(struct.pack("<I", FUSER2))
        + rb"\xa1(.{4}).{1,32}?\xc7\x41" + re.escape(bytes([CALLBACK])) + re.escape(struct.pack("<I", base + callback))
        + rb".{1,24}?\xd8\x05(.{4})\x33\xf6\xd9\x59" + bytes([DIE]),
        re.DOTALL,
    )
    makers = list(maker.finditer(image))
    check(len(makers) == 1, f"one place makes a body with the callback at +{callback:#x}: "
                            f"{[hex(m.start()) for m in makers]}")
    if len(makers) != 1:
        return
    settle, made_with, sink = makers[0].groups()
    want = rust_number(BODY_CLOCK, "SETTLE_SECONDS")
    check(number_at(settle) == want, f"fuser2 is the HUD's clock plus {number_at(settle)}, SETTLE_SECONDS {want}")
    want = rust_number(BODY_CLOCK, "SINK_SECONDS")
    check(number_at(sink) == want, f"die is fuser2 plus the cvar plus {number_at(sink)}, SINK_SECONDS {want}")
    check(made_with == stay, "the maker and the callback read the same cvar")

    # mov eax, table; mov ecx, [eax]; test ecx, ecx; je; mov [ecx + die], 0;
    # mov [eax], 0; add eax, 4; cmp eax, end; jl
    clears = list(re.finditer(
        rb"\xb8(.{4})\x8b\x08\x85\xc9\x74.\xc7\x41" + bytes([DIE])
        + rb"\0{4}\xc7\x00\0{4}\x83\xc0\x04\x3d(.{4})\x7c", image, re.DOTALL))
    # The maker's loop reads the same table: mov edx, [esi * 4 + table].
    tables = [m for m in clears if b"\x8b\x14\xb5" + m.group(1) in image]
    check(len(tables) == 1, f"one loop clears the game's table of bodies: {[hex(m.start()) for m in tables]}")
    if len(tables) != 1:
        return
    size = (address(tables[0].group(2)) - address(tables[0].group(1))) // 4
    want = rust_number(BODY_CLOCK, "MAX_BODIES")
    check(size == want, f"the table holds {size} bodies, MAX_BODIES {want:.0f}")


def check_update(image: bytes, update: int, check) -> None:
    """Fact 4, in the function at `update`."""
    # mov [esi + die], -1.0
    freed = image.find(b"\xc7\x46" + bytes([DIE]) + struct.pack("<f", -1.0), update, update + 0xA65)
    check(freed >= 0, f"HUD_TempEntUpdate sets a freed effect's die to -1, at {freed >= 0 and hex(freed)}")


def slots_of(image: bytes, base: int) -> dict:
    """What `F` writes where: `mov dword ptr [esp + 8 + slot * 4], imm32`."""
    slots = {}
    code = image[F_RVA:F_RVA + 0x400]
    for m in re.finditer(rb"\xc7(?:\x44\x24(.)|\x84\x24(.{4}))(.{4})", code, re.DOTALL):
        at = m.group(1)[0] if m.group(1) else address(m.group(2))
        slots.setdefault((at - 8) // 4, address(m.group(3)) - base)
    return slots


def verify(game: Path) -> bool:
    import pefile  # here, so the checks above can be read and tested without it

    dll = game / "dod" / "cl_dlls" / "client.dll"
    print(f"\n==== {dll} ====")
    pe = pefile.PE(str(dll))
    image, base = bytes(pe.get_memory_mapped_image()), pe.OPTIONAL_HEADER.ImageBase
    ok = True

    def check(passed, message):
        nonlocal ok
        ok &= bool(passed)
        print(("OK   " if passed else "FAIL ") + message)

    check_bodies(image, base, check)
    exports = {e.address: e.name.decode() for e in pe.DIRECTORY_ENTRY_EXPORT.symbols if e.name}
    slot = int(rust_number(CLIENT_EXPORTS, "SLOT_HUD_TEMP_ENT_UPDATE"))
    func = slots_of(image, base).get(slot, 0)
    check(exports.get(func) == "HUD_TempEntUpdate",
          f"F writes slot {slot} = {func:#x}, the export {exports.get(func)!r}")
    check_update(image, func, check)
    return ok


def main() -> int:
    games = [Path(a) for a in sys.argv[1:]] or [g for g in DEFAULT_GAMES if g.is_dir()]
    if not games:
        print("no game folder found; name one")
        return 1
    ok = all([verify(g) for g in games])
    print("\nVERIFIED" if ok else "\nMISMATCH -- do not ship")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
