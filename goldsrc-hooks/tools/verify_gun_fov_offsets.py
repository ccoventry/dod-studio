#!/usr/bin/env python3
"""Checks `gun_fov.rs` (`ds_view_gun_fov`, #1407) against real `hw.dll`s.

For each `hw.dll`:

  1. Exactly one of its `BUILDS` matches, exactly once, and it is the build
     that install is.
  2. The patched call goes to `R_DrawViewModel`: a function that reads the
     `r_drawviewmodel` cvar's value near its start.
  3. It is the only `call` to that function in the module, so every gun draw
     passes the patched one.
  4. The call sits behind `jne +0x0a`, which skips exactly it and the call
     after it (`R_PolyBlend`): the `r_refdef.onlyClientDraws` test.

Every pattern is read out of the Rust rather than restated.

Usage:
    python goldsrc-hooks/tools/verify_gun_fov_offsets.py [--pre | --anniversary | --hw PATH ...] [--build-7561 <folder>]

With no install named it checks both movie installs' `hw.dll`, each against its
own build's signature; `--pre` or `--anniversary` checks one, `--hw` any file.
The 2017 build (7561) is checked the same way when its folder is given (see
`build_7561.py`). Requires `pefile` and `capstone`.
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
SRC = Path(__file__).resolve().parent.parent / "src" / "gun_fov.rs"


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
        return (rva + 5 + struct.unpack_from("<i", self.img, rva + 1)[0]) & 0xFFFFFFFF

    def calls_to(self, target):
        """Every `E8 rel32` in the code sections that lands on `target`."""
        out = []
        for lo, hi in self.code:
            at = self.img.find(b"\xe8", lo, hi)
            while 0 <= at < hi - 5:
                if self.call_target(at) == target:
                    out.append(at)
                at = self.img.find(b"\xe8", at + 1, hi)
        return out

    def cvar_name(self, value_va):
        """The name of the cvar_t whose `value` field (+0xc) is at `value_va`."""
        rva = value_va - 0xC - self.base
        if not 0 <= rva < len(self.img) - 4:
            return None
        return self.cstr(self.u32(rva))


def check(label, ok, failures):
    print(f"  {'ok ' if ok else 'FAIL'} {label}")
    if not ok:
        failures.append(label)


def reads_cvar(image, func, name):
    """Whether one of `func`'s first 40 instructions loads `name`'s value."""
    for ins in image.dis(func, 40):
        for addr in re.findall(r"dword ptr \[(0x[0-9a-f]+)\]", ins.op_str):
            if image.cvar_name(int(addr, 16)) == name:
                return True
    return False


def verify(path: Path, builds, expected, failures):
    print(f"{path}")
    image = Image(path)
    hits = [(name, pattern, at, found) for name, pattern, at in builds for found in image.find_all(pattern)]
    check(f"exactly one signature matches once ({[h[0] for h in hits]})", len(hits) == 1, failures)
    if len(hits) != 1:
        return
    if expected is not None:
        check(f"it is the {expected} signature", hits[0][0] == expected, failures)
    name, _pattern, at, found = hits[0]
    call = found + at
    target = image.call_target(call)
    print(f"  {name}: the call at +{call:#x} goes to +{target:#x}")
    check("the call goes to R_DrawViewModel (reads r_drawviewmodel)",
          reads_cvar(image, target, b"r_drawviewmodel"), failures)
    callers = image.calls_to(target)
    check(f"it is the only call to it ({[hex(c) for c in callers]})", callers == [call], failures)
    guard = image.dis(call - 2, 1)[0]
    check(f"jne +0x0a before it skips it and the next call ({guard.mnemonic} {guard.op_str})",
          guard.mnemonic == "jne" and int(guard.op_str, 16) == image.base + call + 10
          and image.img[call + 5] == 0xE8, failures)


USAGE = ("usage: verify_gun_fov_offsets.py [--pre | --anniversary | --hw PATH ...] "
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
