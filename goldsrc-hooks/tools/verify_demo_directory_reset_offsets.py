#!/usr/bin/env python3
"""Checks `demo_directory_reset.rs`'s two patches against a real `Core.dll`.

`demo_directory_reset.rs` writes a jump over `lea esi, [this+0xb68]` in
`DemoFile::LoadDemo` and zeroes the directory's entry count after it, so a
demo cut off before its end (no directory) loads after another demo as it
does first in a session (#1983), and raises the section count that the path
for such a demo writes, so a second section mark in a row doesn't end it
(#2273). The unit tests prove the stub assembles as documented; only the binary
can prove what the patches rely on:

  0. Exactly one of the builds in `BUILDS` matches this `Core.dll`, exactly
     once.
  1. The stolen bytes are at the build's `site` and are
     `lea esi, [<reg> + COUNT_OFFSET]`, position-independent, reading no flag.
  2. Nothing branches into the span's interior, and no relocated dword points
     into it.
  3. Before the span, the file is seeked (`call [... + 0x30]`) to
     `[<reg> + 0x8e8]`, the header's directory offset; after it, `esi` is left
     alone until a read (`call [eax + 0x54]`) of 4 bytes (`push 4`) into `esi`
     (`push esi`), the count.
  4. The count is then read from `[esi]` and checked against 1 .. 0x400, and
     the "bogus number of directory entries" warning, the path a count of 0
     takes, follows and stores 2 to `[esi]`.
  5. That store is `bogus_count` past the stolen bytes, is `BOGUS_COUNT` byte
     for byte, stores into the count (nothing on the way there writes `esi`),
     and nothing branches or points into it. Every other place that reads the
     count is listed, for a look by eye: a demo ends where the section it is in
     reaches it.

Every build's facts come out of `demo_directory_reset.rs` rather than being
restated here, for the reason in `verify_deathmsg_offsets.py`.

Usage:
    python goldsrc-hooks/tools/verify_demo_directory_reset_offsets.py [path-to-Core.dll]
    python goldsrc-hooks/tools/verify_demo_directory_reset_offsets.py --anniversary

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
RUST = Path(__file__).resolve().parent.parent / "src" / "demo_directory_reset.rs"

BOGUS = b"WARNING! Demo had bogus number of directory entries!"


def rust_facts(src: str):
    """(count offset, the bogus path's store, [(name, pattern, site, stolen,
    bogus_count)]) from demo_directory_reset.rs."""
    offset = re.search(r"const COUNT_OFFSET: u32 = (0x[0-9a-f]+);", src)
    store = re.search(r"const BOGUS_COUNT: \[u8; 6\] = \[([^\]]*)\];", src)
    table = re.search(r"const BUILDS: \[Build; \d+\] = \[(.*?)\n\];", src, re.S)
    if not offset or not store or not table:
        raise SystemExit("could not find `COUNT_OFFSET`, `BOGUS_COUNT` or `BUILDS` in demo_directory_reset.rs")

    def as_bytes(text):
        return bytes(int(b, 16) for b in re.findall(r"0x([0-9a-f]{2})", text))

    builds = []
    for name, pattern, site, stolen, bogus in re.findall(
        r'name: "([^"]+)",.*?pattern: "(.*?)",\s*site: (\d+),\s*stolen: \[([^\]]*)\],'
        r"\s*bogus_count: (0x[0-9a-f]+)",
        table.group(1),
        re.S,
    ):
        pattern = " ".join(pattern.replace(chr(92), " ").split())
        builds.append((name, pattern, int(site), as_bytes(stolen), int(bogus, 16)))
    if not builds:
        raise SystemExit("`BUILDS` in demo_directory_reset.rs has no entries this script can read")
    return int(offset.group(1), 16), as_bytes(store.group(1)), builds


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

    count_offset, store, builds = rust_facts(RUST.read_text(encoding="utf-8"))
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
    name, pattern, site, stolen, bogus_count = matching[0]
    target = hits[name][0] + site
    end = target + len(stolen)
    check(True, f"this is the {name} Core.dll; the signature matches once")

    # -- 1. the span ---------------------------------------------------------
    print("\n== the span ==")
    check(image[target:end] == stolen, f"+{target:#x}: the stolen bytes {stolen.hex(' ')}")
    spelled = [i for i in md.disasm(stolen, 0)]
    lea = re.fullmatch(r"lea esi, \[(e[a-z]{2}) \+ (0x[0-9a-f]+)\]", text(spelled[0])) if spelled else None
    check(len(spelled) == 1 and lea and int(lea.group(2), 16) == count_offset,
          f"the span is one `lea esi, [reg + {count_offset:#x}]`: {[text(i) for i in spelled]}")
    this = lea.group(1) if lea else "?"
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

    # -- 3. seek before, read after ---------------------------------------------
    print("\n== the read ==")
    before = list(md.disasm(image[target - 0x30 : target], base + target - 0x30))
    seek = [i for i in before if text(i).startswith("call dword ptr [") and text(i).endswith("+ 0x30]")]
    offset_push = [i for i in before if text(i) in (f"push dword ptr [{this} + 0x8e8]", "mov edx, dword ptr [ebp + 0x8e8]")]
    check(seek and offset_push, f"the file is seeked to [{this} + 0x8e8] before the span"
          + "".join(f" (+{i.address - base:#x} `{text(i)}`)" for i in seek + offset_push))
    after = []
    for ins in md.disasm(image[end : end + 0x20], base + end):
        after.append(ins)
        if ins.mnemonic == "call":
            break
    call = after[-1] if after else None
    spelled_after = [text(i) for i in after]
    check(call is not None and text(call) == "call dword ptr [eax + 0x54]",
          f"the next call reads: {spelled_after}")
    check("push 4" in spelled_after and "push esi" in spelled_after,
          "it reads 4 bytes into esi (`push 4`, `push esi`)")
    touches_esi = [t for t in spelled_after[:-1] if re.match(r"\w+ esi\b", t) and not t.startswith("push esi")]
    check(not touches_esi, f"nothing writes esi between the span and the read {touches_esi}")

    # -- 4. the count and the bogus path ------------------------------------
    print("\n== the count ==")
    rest = list(md.disasm(image[call.address - base + call.size : call.address - base + 0x100], call.address + call.size)) if call else []
    spelled_rest = [text(i) for i in rest]
    check(spelled_rest and re.fullmatch(r"mov e[a-z]x, dword ptr \[esi\]", spelled_rest[0]),
          f"the count is read from [esi] at once: `{spelled_rest[0] if spelled_rest else '?'}`")
    bounds = ("cmp eax, 1" in spelled_rest and "cmp eax, 0x400" in spelled_rest) or (
        "lea eax, [ecx - 1]" in spelled_rest and "cmp eax, 0x3ff" in spelled_rest)
    check(bounds, "and checked against 1 .. 0x400")
    string = image.find(BOGUS)
    pushes = [i for i in rest if i.mnemonic == "push" and i.op_str == hex(base + string)]
    check(string >= 0 and pushes, f"the bogus-count warning follows (+{string:#x})"
          + "".join(f" (+{i.address - base:#x})" for i in pushes))
    check("mov dword ptr [esi], 2" in spelled_rest, "and the bogus path stores 2 to [esi]")

    # -- 5. the store the hook changes ----------------------------------------
    print("\n== the section count ==")
    at = target + bogus_count
    check(image[at : at + len(store)] == store, f"+{at:#x}: {store.hex(' ')}")
    stores = [i for i in rest if text(i) == "mov dword ptr [esi], 2"]
    check([i.address - base for i in stores] == [at],
          "it is the bogus path's one store" + "".join(f" (+{i.address - base:#x})" for i in stores))
    # The way there: from the read to its first branch, and from the bogus
    # path's start, behind the last jump or return before the warning (what is
    # between belongs to a count that passed).
    branch = next((i.address for i in rest if x86.X86_GRP_JUMP in i.groups), 0)
    warned = pushes[0].address if pushes else 0
    starts = max((i.address for i in rest if i.mnemonic in ("jmp", "ret") and i.address < warned), default=branch)
    way = [i for i in rest if i.address <= branch or starts < i.address < base + at]
    writes = [text(i) for i in way if "esi" in map(i.reg_name, i.regs_access()[1])]
    check(branch and warned and not writes, f"nothing writes esi on the way there {writes}")
    interior = range(at + 1, at + len(store))
    inbound = [(s, t) for t in interior for s, _ in targets.get(t, ())]
    inbound += [(s, t) for t in interior for s in pointers.get(t, ())]
    check(not inbound, "no branch or relocated dword points inside it"
          + "".join(f"\n       +{s:#x} -> +{t:#x}" for s, t in inbound))
    print("     every instruction that names the count, to read by eye:")
    for section in pe.sections:
        if not section.Characteristics & 0x20000000:  # IMAGE_SCN_MEM_EXECUTE
            continue
        start = section.VirtualAddress
        for ins in md.disasm(image[start : start + section.Misc_VirtualSize], base + start):
            if f"+ {count_offset:#x}]" in ins.op_str:
                print(f"       +{ins.address - base:#x} `{text(ins)}`")

    print("\nPATCHES VERIFIED" if ok else "\nMISMATCH -- do not ship")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
