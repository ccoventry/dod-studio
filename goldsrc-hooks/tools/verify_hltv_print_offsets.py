#!/usr/bin/env python3
"""Checks `hltv_print_fix.rs` (#1851) against real `hw.dll`s.

For each `hw.dll`:

  1. Exactly one of its `BUILDS` matches, exactly once.
  2. The match starts a function in slot 4 of `SystemWrapper`'s vtable: the
     dword before slot 0 is a complete-object locator whose type descriptor
     is `.?AVSystemWrapper@@`. Slot 4 is the one `Core.dll` prints a
     `TextMsg` through (`call [edx+0x10]`).
  3. The patched call takes one argument: the `push <buffer>` before it pushes
     the same buffer the function's `vsnprintf` call formatted into.
  4. The call goes to `Con_DPrintf`: a function that takes a format at
     `[ebp+8]` and its arguments from `[ebp+0xc]` (`lea eax, [ebp+0xc]`), and
     reads the `developer` cvar's value first.
  5. `add esp, N` follows the call: the caller pops the argument, so a cdecl
     function of one argument (`dprintf_text`) fits.
  6. Slot 3 (`Printf`) already prints its buffer through `"%s"`: it needs no
     fix.

Every pattern is read out of the Rust rather than restated.

Usage:
    python goldsrc-hooks/tools/verify_hltv_print_offsets.py [--pre | --anniversary | --hw PATH ...] [--build-7561 <folder>]

With no install named it checks both movie installs' `hw.dll`, each against its
own build's signature; `--pre` or `--anniversary` checks one, `--hw` any file.
The 2017 build (7561) is checked the same way when its folder is given (see
`build_7561.py`). Any other argument is refused. Requires `pefile` and
`capstone`.
"""

import re
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_7561  # noqa: E402

try:
    import capstone
    import pefile
except ImportError:  # pragma: no cover - developer tooling
    sys.exit("needs `pip install pefile capstone`")

STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
DEFAULT_HW = [
    STEAM / "Half-Life - PRE-Anniversary for Movies" / "hw.dll",
    STEAM / "Half-Life - POST-Anniversary for Movies" / "hw.dll",
]
SRC = Path(__file__).resolve().parent.parent / "src" / "hltv_print_fix.rs"
DPRINTF_SLOT = 4
PRINTF_SLOT = 3


def rust_builds(path: Path):
    """[(name, pattern, at)] from `const BUILDS: [Build; N]` in `path`."""
    src = path.read_text(encoding="utf-8")
    table = re.search(r"const BUILDS: \[Build; \d+\] = \[(.*?)\n\];", src, re.S)
    if not table:
        sys.exit(f"could not find `const BUILDS` in {path.name}")
    builds = []
    for name, raw, at in re.findall(
        r'name: "([^"]+)",\s*pattern: "(.*?)",\s*at: (\d+)', table.group(1), re.S
    ):
        pattern = " ".join(re.sub(r"\\\s*\n\s*", " ", raw).split())
        builds.append((name, pattern, int(at)))
    if not builds:
        sys.exit(f"`BUILDS` in {path.name} has no entries this script can read")
    return builds


class Image:
    def __init__(self, path: Path):
        self.pe = pefile.PE(str(path), fast_load=True)
        self.img = bytes(self.pe.get_memory_mapped_image())
        self.base = self.pe.OPTIONAL_HEADER.ImageBase
        self.code = [
            (s.VirtualAddress, s.VirtualAddress + s.Misc_VirtualSize)
            for s in self.pe.sections
            if s.Characteristics & 0x20000000  # IMAGE_SCN_MEM_EXECUTE
        ]
        self.md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)

    def find_all(self, pattern: str):
        rx = re.compile(
            b"".join(b"." if t == "??" else re.escape(bytes([int(t, 16)])) for t in pattern.split()),
            re.S,
        )
        out = []
        for lo, hi in self.code:
            out += [m.start() for m in rx.finditer(self.img, lo, hi)]
        return out

    def dis(self, rva, count=40):
        out = []
        for ins in self.md.disasm(self.img[rva:rva + count * 16], self.base + rva):
            out.append(ins)
            if len(out) >= count:
                break
        return out

    def u32(self, rva):
        return struct.unpack_from("<I", self.img, rva)[0]

    def cstr(self, va):
        rva = va - self.base
        if not 0 <= rva < len(self.img):
            return None
        end = self.img.find(b"\0", rva, rva + 256)
        return self.img[rva:end] if end >= 0 else None

    def call_target(self, rva):
        return rva + 5 + struct.unpack_from("<i", self.img, rva + 1)[0]

    def pointers_to(self, rva):
        want = struct.pack("<I", self.base + rva)
        out, i = [], self.img.find(want)
        while i >= 0:
            out.append(i)
            i = self.img.find(want, i + 1)
        return out

    def type_name_at_locator(self, locator_va):
        """The RTTI type name a complete-object locator names, or None."""
        loc = locator_va - self.base
        if not 0 <= loc < len(self.img) - 16:
            return None
        return self.cstr(self.u32(loc + 12) + 8)

    def cvar_name(self, value_va):
        """The name of the cvar_t whose `value` field (+0xc) is at `value_va`."""
        return self.cstr(self.u32(value_va - 0xC - self.base))


def check(label, ok, failures):
    print(f"  {'ok ' if ok else 'FAIL'} {label}")
    if not ok:
        failures.append(label)


def vtable_slot(image, func):
    """(slot, vtable start) of the SystemWrapper vtable entry for `func`."""
    for at in image.pointers_to(func):
        for slot in range(0, 16):
            start = at - 4 * slot
            if image.type_name_at_locator(image.u32(start - 4)) == b".?AVSystemWrapper@@":
                return slot, start
    return None, None


def is_con_dprintf(image, target):
    head = image.dis(target, 24)
    reads_developer = any(
        ins.mnemonic in ("movss", "fld") and "dword ptr [0x" in ins.op_str
        and image.cvar_name(int(ins.op_str.split("[")[1].rstrip("]"), 16)) == b"developer"
        for ins in head
    )
    takes_va_args = any(ins.mnemonic == "lea" and ins.op_str.endswith("[ebp + 0xc]") for ins in head)
    return reads_developer and takes_va_args


def prints_with_percent_s(image, func):
    """Whether `func`'s last direct call is made right after `push "%s"`."""
    ins = image.dis(func, 24)
    calls = [a for a, b in zip(ins, ins[1:]) if b.mnemonic == "call" and b.op_str.startswith("0x")]
    if not calls:
        return False
    last = calls[-1]
    return last.mnemonic == "push" and last.op_str.startswith("0x") and image.cstr(int(last.op_str, 16)) == b"%s"


def verify(path: Path, builds, expected, failures):
    print(f"{path}")
    image = Image(path)
    hits = [(name, pattern, at, found) for name, pattern, at in builds for found in image.find_all(pattern)]
    check(f"exactly one signature matches once ({[h[0] for h in hits]})", len(hits) == 1, failures)
    if len(hits) != 1:
        return
    if expected is not None:
        check(f"it is the {expected} signature", hits[0][0] == expected, failures)
    name, pattern, at, func = hits[0]
    call = func + at
    print(f"  {name}: SystemWrapper::DPrintf at +{func:#x}, call at +{call:#x}")
    slot, start = vtable_slot(image, func)
    check(f"it is slot {DPRINTF_SLOT} of SystemWrapper's vtable (found slot {slot})", slot == DPRINTF_SLOT, failures)
    ins = image.dis(func, 24)
    buffers = [int(i.op_str, 16) for i in ins if i.mnemonic == "push" and i.op_str.startswith("0x")]
    before_call = [i for i in ins if i.address - image.base < call][-1]
    check("the call's one argument is the buffer vsnprintf filled",
          before_call.mnemonic == "push" and buffers.count(int(before_call.op_str, 16)) == 2, failures)
    target = image.call_target(call)
    check(f"the call goes to Con_DPrintf (+{target:#x}: reads developer, takes a format and its arguments)",
          is_con_dprintf(image, target), failures)
    after = image.dis(call + 5, 1)[0]
    check(f"the caller pops the argument ({after.mnemonic} {after.op_str})",
          after.mnemonic == "add" and after.op_str.startswith("esp,"), failures)
    if start is not None:
        printf = image.u32(start + 4 * PRINTF_SLOT) - image.base
        check(f"slot {PRINTF_SLOT} (Printf, +{printf:#x}) already prints its buffer through \"%s\"",
              prints_with_percent_s(image, printf), failures)


USAGE = ("usage: verify_hltv_print_offsets.py [--pre | --anniversary | --hw PATH ...] "
         f"[{build_7561.FLAG} <folder>]")


def parse_args(argv):
    """[(hw.dll path, the build name it must match, or None)] from the arguments
    left after `build_7561.take()`; exits with the usage line on anything else."""
    paths, i = [], 0
    while i < len(argv):
        arg = argv[i]
        if arg == "--pre":
            paths.append((DEFAULT_HW[0], "pre-Anniversary"))
        elif arg == "--anniversary":
            paths.append((DEFAULT_HW[1], "25th Anniversary"))
        elif arg == "--hw" and i + 1 < len(argv):
            i += 1
            paths.append((Path(argv[i]), None))
        else:
            sys.exit(f"unknown or incomplete argument {arg!r}\n{USAGE}")
        i += 1
    return paths or [(DEFAULT_HW[0], "pre-Anniversary"), (DEFAULT_HW[1], "25th Anniversary")]


def main():
    folder = build_7561.take()
    targets = parse_args(sys.argv[1:])
    if folder:
        targets.append((Path(build_7561.dll(folder, "hw.dll")), build_7561.NAME))
    else:
        print(f"skipped {build_7561.NAME}: no {build_7561.FLAG} folder given")
    builds = rust_builds(SRC)
    failures = []
    for path, expected in targets:
        if not path.is_file():
            print(path)
            check(f"no hw.dll at {path}", False, failures)
            continue
        verify(path, builds, expected, failures)
    if failures:
        sys.exit(f"{len(failures)} check(s) failed")
    print("all checks passed")


if __name__ == "__main__":
    main()
