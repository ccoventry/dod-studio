#!/usr/bin/env python3
"""Checks #1746's `hw.dll` call patches (`anim_fix/demo_weapon_anim.rs`)
against real binaries. Two calls replay a demo's weapon animation frame, one
per way a demo is played; for each `hw.dll` and each call's table:

  1. Exactly one of the table's builds matches, exactly once.
  2. The patched call goes to the function in the engine's own
     `cl_enginefunc_t` slot 66 (`pfnWeaponAnim`): the one function whose
     address that table holds, found by the table's relocated pointer to it.
  3. That function stores its first argument into a global and zeroes the
     next one (`mov [seq], eax` then `mov dword [start], 0`): it is the
     weapon animation, and a call to it restarts the sequence.
  4. The call is the one that replays the frame:
     - `READER_BUILDS` (playdemo): it sits in the demo reader's frame-type 7
       branch, a `cmp al, 7` within 0x60 bytes before it (pre-Anniversary:
       the branch calls the function holding the call, so the compare is
       found at the branch's own call site instead).
     - `PLAYER_BUILDS` (viewdemo): the pattern is a whole function, starting
       at its `push ebp; mov ebp, esp`, and a vtable holds its address.
  5. The caller pops the arguments after the call (`add esp, 0x30` for the
     reader, `add esp, 8` for the player), so a cdecl `fn(i32, i32)` stands
     in for it.

Every pattern and offset is read out of the Rust rather than restated.

Usage:
    python goldsrc-hooks/tools/verify_demo_weapon_anim_offsets.py [--hw PATH]... [--build-7561 <folder>]

Defaults to both movie installs' `hw.dll`; `--build-7561` (`build_7561.py`) adds
a tester's 2017 build. Requires `pefile`.
"""

import re
import struct
import sys
from pathlib import Path

try:
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile`")

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_7561  # noqa: E402

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_HW = [
    STEAM / "Half-Life - PRE-Anniversary for Movies" / "hw.dll",
    STEAM / "Half-Life - POST-Anniversary for Movies" / "hw.dll",
]
RUST = Path(__file__).resolve().parent.parent / "src" / "anim_fix" / "demo_weapon_anim.rs"
WEAPON_ANIM_SLOT = 66
TABLES = {
    "READER_BUILDS": b"\x83\xc4\x30",
    "PLAYER_BUILDS": b"\x83\xc4\x08",
}


def rust_builds(table):
    text = RUST.read_text(encoding="utf-8")
    m = re.search(table + r":\s*\[Build;\s*\d+\]\s*=\s*\[(.*?)\n\];", text, re.S)
    if not m:
        sys.exit(f"no {table} found in {RUST}")
    out = []
    for b in re.finditer(r'name:\s*"([^"]+)",\s*pattern:\s*"((?:[^"\\]|\\\s*)+)",\s*at:\s*(\d+)', m.group(1)):
        pattern = re.sub(r"\\\s*", " ", b.group(2))
        out.append((b.group(1), pattern.split(), int(b.group(3))))
    if not out:
        sys.exit(f"no builds in {table}")
    return out


def find_all(data, tokens):
    head = next(i for i, t in enumerate(tokens) if t != "??")
    first = bytes([int(tokens[head], 16)])
    hits = []
    start = 0
    while True:
        i = data.find(first, start)
        if i < 0:
            return hits
        base = i - head
        if base >= 0 and all(
            t == "??" or (base + k < len(data) and data[base + k] == int(t, 16))
            for k, t in enumerate(tokens)
        ):
            hits.append(base)
        start = i + 1


def call_target(data, at):
    return at + 5 + struct.unpack_from("<i", data, at + 1)[0]


def pointer_refs(data, address):
    needle = struct.pack("<I", address)
    refs = []
    i = data.find(needle)
    while i >= 0:
        refs.append(i)
        i = data.find(needle, i + 1)
    return refs


def check(data, image_base, table, builds, calls):
    failures = []
    matched = [(name, hits, at) for name, tokens, at in builds for hits in [find_all(data, tokens)] if hits]
    if len(matched) != 1 or len(matched[0][1]) != 1:
        return [f"{table} 1: expected one build matching once, got {[(n, len(h)) for n, h, _ in matched]}"]
    name, hits, at = matched[0]
    call = hits[0] + at
    target = call_target(data, call)
    calls.append((call, target))
    print(f"  {table} {name}: call at +{call:#x} goes to +{target:#x}")

    # 2. The engine's table holds the target; slot 66 of that table.
    in_table = False
    for ref in pointer_refs(data, image_base + target):
        table_at = ref - WEAPON_ANIM_SLOT * 4
        if all(
            image_base <= struct.unpack_from("<I", data, table_at + 4 * k)[0] < image_base + len(data)
            for k in range(0, WEAPON_ANIM_SLOT + 1)
        ):
            in_table = True
            print(f"    engine table at +{table_at:#x}, slot {WEAPON_ANIM_SLOT} holds the target")
    if not in_table:
        failures.append(f"{table} 2: no table holds the target at slot 66")

    # 3. Stores its argument and zeroes the start time.
    body = data[target : target + 0x60]
    if not re.search(rb"\xa3(....)\xc7\x05(....)\x00\x00\x00\x00", body, re.S):
        failures.append(f"{table} 3: the target does not store the sequence and zero the start time")

    # 4. The call that replays the frame.
    if table == "READER_BUILDS":
        window = data[call - 0x60 : call]
        if b"\x3c\x07" in window:
            print("    `cmp al, 7` just before the call")
        else:
            start = call
            while not (data[start] == 0x55 and data[start + 1] == 0x8B and data[start + 2] == 0xEC
                       and data[start - 1] in (0x90, 0xCC, 0xC3)):
                start -= 1
            callers = [i for i in range(len(data) - 5) if data[i] == 0xE8 and call_target(data, i) == start]
            if any(data[c - 4 : c - 2] == b"\x3c\x07" for c in callers):
                print(f"    frame type 7 calls +{start:#x}, which holds the call")
            else:
                failures.append(f"{table} 4: no `cmp al, 7` leads to the call")
    else:
        func = hits[0]
        if data[func : func + 3] != b"\x55\x8b\xec":
            failures.append(f"{table} 4: the pattern does not start a function")
        refs = pointer_refs(data, image_base + func)
        if refs:
            print(f"    a vtable at +{refs[0]:#x} holds the function")
        else:
            failures.append(f"{table} 4: no vtable holds the function")

    # 5. The caller pops.
    if data[call + 5 : call + 8] != TABLES[table]:
        failures.append(f"{table} 5: no `add esp` popping the two arguments after the call")
    return failures


def jump_target(data, at):
    """The target of a `jcc rel32` (`0F 8x`) at `at`."""
    return at + 6 + struct.unpack_from("<i", data, at + 2)[0]


def only_calls(data, text, calls):
    """6. Every direct `call` in `.text` to the patched calls' target is one of
    them, and no `jmp rel32` (`E9`) or `jcc rel32` (`0F 8x`) goes there: a
    tail jump would replay past the patch as surely as a third call."""
    targets = {target for _, target in calls}
    if len(targets) != 1:
        return [f"6: the patched calls go to {len(targets)} functions, not one"]
    (target,) = targets
    start, end = text
    found = [i for i in range(start, end - 5) if data[i] == 0xE8 and call_target(data, i) == target]
    jumps = [i for i in range(start, end - 5) if data[i] == 0xE9 and call_target(data, i) == target]
    jumps += [
        i for i in range(start, end - 6)
        if data[i] == 0x0F and 0x80 <= data[i + 1] <= 0x8F and jump_target(data, i) == target
    ]
    extra = sorted(set(found) - {call for call, _ in calls})
    print(f"  {len(found)} direct call(s) and {len(jumps)} jump(s) to +{target:#x} in .text")
    return [f"6: a direct call at +{i:#x} replays past the patch" for i in extra] + [
        f"6: a jump at +{i:#x} reaches the target past the patch" for i in sorted(jumps)
    ]


def main():
    extra = build_7561.take()
    args = sys.argv[1:]
    paths = [Path(args[i + 1]) for i, a in enumerate(args) if a == "--hw"] or DEFAULT_HW
    if extra:
        paths = paths + [build_7561.dll(extra, "hw.dll")]
    else:
        build_7561.skipped()
    tables = {table: rust_builds(table) for table in TABLES}
    bad = 0
    for path in paths:
        print(path)
        pe = pefile.PE(str(path), fast_load=True)
        data = bytes(pe.get_memory_mapped_image())
        calls = []
        failures = []
        for table, builds in tables.items():
            failures += check(data, pe.OPTIONAL_HEADER.ImageBase, table, builds, calls)
        if len(calls) == len(tables):
            text = next(s for s in pe.sections if s.Name.rstrip(b"\0") == b".text")
            failures += only_calls(data, (text.VirtualAddress, text.VirtualAddress + text.Misc_VirtualSize), calls)
        for f in failures:
            print("  FAIL", f)
        bad += len(failures)
    print("OK" if not bad else f"{bad} failure(s)")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
