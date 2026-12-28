#!/usr/bin/env python3
"""Checks `demo_old_updates.rs`'s detours against a real `Core.dll`.

`demo_old_updates.rs` writes a jump over the store of `seqNr` in
`Server::ProcessMessage` and hands the server's packet table to the hook
before the packet is read, so an update that names a packet the server no
longer had is built on the one it really used (part of #2297). A second jump,
over the start of the same function's `World::AddFrame` call, lowers the
packet's entity count to the entities it holds. The unit tests prove the stubs
assemble as documented; only the binary can prove what they rely on:

  0. Exactly one of the builds in `BUILDS` matches this `Core.dll`, exactly
     once.
  1. The stolen bytes are at the build's `site` and are one
     `mov [esi+0x18d4], <sequence>`, position-independent, touching no flag.
  2. Nothing branches into the span, and no relocated dword points into it.
  3. The instruction after it is the `je` that reads the flags the stub
     saves, set by a compare of `[esi+0x1794]` before the span.
  4. `esi` is the server (`mov esi, ecx` at the function's start) and the
     sequence register holds the function's argument.
  5. After the packet, the function stores the demo player's number for it at
     `[esi + (seqNr & 0xff)*4 + table]`, and tests the byte at `is_hltv`.
  6. The table is read by a name's byte in exactly two places, both
     `[esi + eax*4 + table]` (the entity updates and the client data).
  7. `is_hltv` is set to 1 for a demo's `svc_hltv`.
  8. No SSE or x87 instruction runs between the function's start and the span,
     so none of the hook's own can disturb a live value.
  9. The table is cleared, all 0x400 bytes of it, somewhere (`Server::Reset`):
     the next demo of a session starts with none of the last one's packets.
 10. The `AddFrame` call is in the function exactly once and branches land on
     its first byte or nowhere; `esi` is still the server there.
 11. Both entity updates set the frame's entity pointer, size (the count times
     0x154) and count at the offsets `Frame` gives them.

Every build's facts come out of `demo_old_updates.rs` rather than being
restated here, for the reason in `verify_deathmsg_offsets.py`.

Usage:
    python goldsrc-hooks/tools/verify_demo_old_updates_offsets.py [path-to-Core.dll]
    python goldsrc-hooks/tools/verify_demo_old_updates_offsets.py --anniversary

Defaults to the pre-Anniversary movies install; `--anniversary` is the
25th Anniversary movies install. Needs `pip install pefile capstone`.
"""

import hashlib
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_7561  # noqa: E402
from verify_fast_load_offsets import (  # noqa: E402
    branch_targets,
    relocated_pointers,
    signature_matches,
    text,
)

try:
    import pefile
    import capstone
    from capstone import x86
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_DLL = STEAM / "Half-Life - PRE-Anniversary for Movies" / "Core.dll"
ANNIVERSARY_DLL = STEAM / "Half-Life - POST-Anniversary for Movies" / "Core.dll"
RUST = Path(__file__).resolve().parent.parent / "src" / "demo_old_updates.rs"

# How each build loads the function's argument, after its own pushes.
ARGUMENT = {
    "pre-Anniversary": "mov ebp, dword ptr [esp + 0xc]",
    "25th Anniversary": "mov ebx, dword ptr [ebp + 8]",
}
# The farthest the function's start is before the span, in either build.
START_WINDOW = 0x40


def rust_facts(src: str):
    """(function rest, AddFrame's bytes, [(name, pattern, site, stolen, register, table, is_hltv)])."""
    rest = re.search(r"const FUNCTION_REST: usize = (0x[0-9a-f]+);", src)
    add_frame = re.search(r"const ADD_FRAME: \[u8; 21\] = \[(.*?)\];", src, re.S)
    table = re.search(r"const BUILDS: \[Build; \d+\] = \[(.*?)\n\];", src, re.S)
    if not rest or not add_frame or not table:
        raise SystemExit("could not find `FUNCTION_REST`, `ADD_FRAME` or `BUILDS` in demo_old_updates.rs")
    builds = []
    for name, pattern, site, stolen, register, packets, is_hltv in re.findall(
        r'name: "([^"]+)",.*?pattern: "(.*?)",\s*site: (\d+),\s*stolen: \[([^\]]*)\],'
        r"\s*sequence: Reg::(\w+),\s*table: (0x[0-9a-f]+),\s*is_hltv: (0x[0-9a-f]+),",
        table.group(1),
        re.S,
    ):
        pattern = " ".join(pattern.replace(chr(92), " ").split())
        as_bytes = bytes(int(b, 16) for b in re.findall(r"0x([0-9a-f]{2})", stolen))
        builds.append((name, pattern, int(site), as_bytes, register.lower(), int(packets, 16), int(is_hltv, 16)))
    if not builds:
        raise SystemExit("`BUILDS` in demo_old_updates.rs has no entries this script can read")
    call = bytes(int(b, 16) for b in re.findall(r"0x([0-9a-f]{2})", add_frame.group(1)))
    return int(rest.group(1), 16), call, builds


def uses(image, base, md, offset):
    """[(rva, text)] of every instruction whose displacement is `offset`."""
    found = []
    for m in re.finditer(re.escape(offset.to_bytes(4, "little")), image):
        # The displacement follows a ModRM byte, or a ModRM and a SIB byte,
        # after one opcode byte or an operand-size prefix and one.
        for start in (m.start() - 3, m.start() - 2):
            ins = next(md.disasm(image[start : start + 16], base + start), None)
            if ins and ins.id and f"+ {offset:#x}]" in ins.op_str:
                found.append((start, text(ins)))
                break
    return found


def main() -> int:
    extra = build_7561.take()
    arg = sys.argv[1] if len(sys.argv) > 1 else None
    dll = ANNIVERSARY_DLL if arg == "--anniversary" else Path(arg) if arg else DEFAULT_DLL
    code = verify(dll)
    if extra:
        print(f"\n==== {build_7561.NAME} ====")
        code = max(code, verify(build_7561.dll(extra, "Core.dll")))
    else:
        build_7561.skipped()
    return code


def verify(dll) -> int:
    if not dll.is_file():
        return print(f"no Core.dll at {dll}") or 2

    function_rest, add_frame, builds = rust_facts(RUST.read_text(encoding="utf-8"))
    raw = dll.read_bytes()
    pe = pefile.PE(str(dll), fast_load=True)
    base = pe.OPTIONAL_HEADER.ImageBase
    image = bytes(pe.get_memory_mapped_image())
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    md.detail = True
    md.skipdata = True
    ok = True

    def check(passed, message):
        nonlocal ok
        ok &= bool(passed)
        print(("OK   " if passed else "FAIL ") + message)

    # -- 0. which build ------------------------------------------------------
    print(f"== {dll} ==")
    print(f"     {len(raw):,} bytes, md5 {hashlib.md5(raw).hexdigest()}, "
          f"timestamp {pe.FILE_HEADER.TimeDateStamp:#x}")
    hits = {b[0]: signature_matches(image, b[1]) for b in builds}
    for name, found in hits.items():
        print(f"     {name} signature: {len(found)} match(es) {[hex(m) for m in found]}")
    matching = [b for b in builds if hits[b[0]]]
    if len(matching) != 1 or len(hits[matching[0][0]]) != 1:
        print("FAIL exactly one build's signature should match, exactly once")
        print("\nMISMATCH -- do not ship")
        return 1
    name, pattern, site, stolen, register, table, is_hltv = matching[0]
    target = hits[name][0] + site
    end = target + len(stolen)
    check(True, f"this is the {name} Core.dll; the signature matches once")

    # -- 1. the span ---------------------------------------------------------
    print("\n== the span ==")
    check(image[target:end] == stolen, f"+{target:#x}: the stolen bytes {stolen.hex(' ')}")
    spelled = list(md.disasm(stolen, 0))
    check(len(spelled) == 1 and text(spelled[0]) == f"mov dword ptr [esi + 0x18d4], {register}",
          f"the span is one store of the sequence: {[text(i) for i in spelled]}")
    for ins in spelled:
        relative = {x86.X86_GRP_JUMP, x86.X86_GRP_CALL, x86.X86_GRP_BRANCH_RELATIVE} & set(ins.groups)
        check(not relative and not ins.eflags, f"stolen `{text(ins)}` is position-independent and touches no flags")

    # -- 2. nothing lands inside it --------------------------------------------
    targets = branch_targets(pe, image, base, md)
    pointers = relocated_pointers(pe, image, base)
    interior = range(target + 1, end)
    inbound = [(s, t) for t in interior for s, _ in targets.get(t, ())]
    inbound += [(s, t) for t in interior for s in pointers.get(t, ())]
    check(not inbound, "no branch or relocated dword points inside the span"
          + "".join(f"\n       +{s:#x} -> +{t:#x}" for s, t in inbound))

    # -- 3, 4 and 8. what is live at the span -----------------------------------
    print("\n== at the span ==")
    after = next(md.disasm(image[end : end + 16], base + end))
    check(after.mnemonic == "je", f"the next instruction is the je that reads the flags: `{text(after)}`")
    # The function starts after padding, on a 16-byte boundary.
    start = next((at for at in range(target & ~0xF, target - START_WINDOW, -0x10)
                  if image[at] == 0x55 and image[at - 1] in (0xCC, 0x90)), None)
    before = list(md.disasm(image[start:target], base + start)) if start else []
    lines = [text(i) for i in before]
    check(before and before[-1].address + before[-1].size == base + target,
          f"the function starts at +{start or 0:#x} and decodes up to the span")
    state = [i for i, line in enumerate(lines) if "[esi + 0x1794]" in line]
    compare = [i for i, line in enumerate(lines) if line in ("cmp eax, 2", "cmp dword ptr [esi + 0x1794], 2")]
    keeps = {"mov", "push", "pop", "lea"}
    check(state and compare and state[0] <= compare[-1]
          and all(i.mnemonic in keeps for i in before[compare[-1] + 1 :]),
          f"the flags are from the state compare, and nothing changes them since: {lines[compare[-1]:] if compare else lines}")
    esi = [line for line in lines if re.match(r"(mov|pop|lea|xor|add|sub) esi\b", line)]
    check(esi == ["mov esi, ecx"], f"esi is the server and stays so: {esi}")
    loads = [line for line in lines if re.match(rf"(mov|pop|lea|xor|add|sub) {register}\b", line)]
    check(loads and loads[-1] == ARGUMENT[name], f"{register} holds the function's argument: {loads}")
    vector = [line for line in lines if re.search(r"\b(xmm|mm|st)\d?\b", line) or line.startswith("f")]
    check(not vector, f"no SSE or x87 instruction runs before the span {vector}")

    # -- 5. the store ----------------------------------------------------------
    print("\n== the table ==")
    table_uses = uses(image, base, md, table)
    for rva, line in table_uses:
        print(f"     +{rva:#x} `{line}`")
    stores = [(rva, line) for rva, line in table_uses if line == f"mov dword ptr [esi + ecx*4 + {table:#x}], eax"]
    check(len(stores) == 1 and end < stores[0][0] < target + function_rest - 7,
          "the packet's number is stored in it once, within FUNCTION_REST of the span")
    # `and ecx, 0xff`, or `movzx ecx, bl`, right before the store.
    masked = stores and image[: stores[0][0]].endswith((bytes.fromhex("81e1ff000000"), bytes.fromhex("0fb6cb")))
    check(masked, "by the low byte of its sequence")

    # -- 9. the clear ----------------------------------------------------------
    def clears(rva):
        near = image[rva - 24 : rva + 24]
        return b"\x68\x00\x04\x00\x00" in near or (b"\xb9\x00\x01\x00\x00" in near and b"\xf3\xab" in near)

    cleared = [rva for rva, line in table_uses if line.startswith("lea ") and clears(rva)]
    check(cleared, f"all 0x400 bytes of it are cleared {[hex(r) for r in cleared]}")

    # -- 6. the lookups --------------------------------------------------------
    lookups = [(rva, line) for rva, line in table_uses if f"[esi + eax*4 + {table:#x}]" in line]
    check(len(lookups) == 2, f"a name's byte is looked up in it in two places ({len(lookups)})")

    # -- 7. the HLTV flag ------------------------------------------------------
    print("\n== the HLTV flag ==")
    flag_uses = uses(image, base, md, is_hltv)
    for rva, line in flag_uses:
        print(f"     +{rva:#x} `{line}`")
    check(any(end < rva < target + function_rest for rva, _ in flag_uses), "ProcessMessage tests it")
    check(any(re.fullmatch(rf"mov (byte|word) ptr \[esi \+ {is_hltv:#x}\], 1", line) for _, line in flag_uses),
          "svc_hltv sets it to 1")

    # -- 10. the AddFrame call --------------------------------------------------
    print("\n== the AddFrame call ==")
    calls = [m.start() for m in re.finditer(re.escape(add_frame), image[target : target + function_rest])]
    check(len(calls) == 1, f"it is in the function once ({len(calls)})")
    if calls:
        call = target + calls[0]
        spelled = [text(i) for i in md.disasm(add_frame, 0)]
        check(spelled == ["mov ecx, dword ptr [esi + 0x140]", "lea eax, [esi + 0x18d0]", "push eax",
                          "mov edx, dword ptr [ecx]", "call dword ptr [edx + 0x114]"],
              f"+{call:#x}: {spelled}")
        landing = range(call + 1, call + len(stolen))
        inbound = [(s, t) for t in landing for s, _ in targets.get(t, ())]
        inbound += [(s, t) for t in landing for s in pointers.get(t, ())]
        check(not inbound, "no branch or relocated dword points inside its first instruction"
              + "".join(f"\n       +{s:#x} -> +{t:#x}" for s, t in inbound))
        between = [text(i) for i in md.disasm(image[end:call], base + end)]
        moved = [line for line in between if re.match(r"(mov|lea|xor|add|sub|pop|xchg|inc|dec) esi\b", line)]
        check(not moved, f"nothing between the span and it changes esi {moved}")
        check(stores and call + len(add_frame) <= stores[0][0] <= call + len(add_frame) + 8,
              "its result is what the table stores")

    # -- 11. the frame -----------------------------------------------------------
    # The size is the count times 0x154: one `imul`, or 17 * 5 * 4 in shifts.
    def is_count_times_entity(near):
        shifts = re.search(rb"\xc1.\x04.*\x8d..*\xc1.\x02", near, re.S)
        return b"\x54\x01\x00\x00" in near or shifts

    parsers = []
    for rva, line in uses(image, base, md, 0x18E0):
        near = image[rva - 0x40 : rva + 0x40]
        if (re.fullmatch(r"mov dword ptr \[e(si|di|bx) \+ 0x18e0\], e\w\w", line)
                and all(o.to_bytes(4, "little") in near for o in (0x18DC, 0x18E4))
                and is_count_times_entity(near)):
            parsers.append(rva)
    check(len(parsers) >= 2,
          f"both entity updates set the frame's count, entities, and size as count * 0x154 {[hex(r) for r in parsers]}")

    print("\nDETOURS VERIFIED" if ok else "\nMISMATCH -- do not ship")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
