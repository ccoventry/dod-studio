r"""Address-space summary of a running 32-bit process (the game): free, committed and
reserved totals, the largest free gaps, and the biggest allocations by owner.

    vmmap.py <pid> [--top-gb 2|4]

For a game that runs out of memory (HD textures, many maps in one run): a 32-bit
`hl.exe` has 2 GB of address space (4 GB when large-address-aware, see
below), and a big texture upload fails once no free
gap is large enough, even with plenty free in total. Only reads the process
(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ). Windows only; run it with 64-bit
Python (it reads a 32-bit game fine from there).

Which `--top-gb`: check the game's large-address-aware bit (PE `Characteristics`
0x20, e.g. `pefile`).

- PRE-Anniversary `hl.exe` (32-bit, not large-address-aware): 2 GB. Use the
  default. `--top-gb 4` leaves the free total and gaps unchanged but adds the 2
  GB above the limit as one 2048 MB private reserve (a row in the span list),
  so reserved jumps by 2 GB.
- POST-Anniversary `hl.exe` (32-bit, large-address-aware): up to 4 GB on
  64-bit Windows. Use `--top-gb 4`: the default view cuts off everything above
  2 GB (free gaps, mapped files, reserves), so it understates the free space.

Measured 2026-12-07 as a rough guide, not a limit: demo `solifotw-baush1` (map
dod_solitude2) playing about 15 s after the level loaded, hook DLL and HLAE
loaded, HD textures indexed.

    install  view   free (largest gap)  private committed  PrivateMemorySize64
    PRE      2 GB   702 MB (164 MB)     331 MB             469 MB
    PRE      4 GB   702 MB (164 MB)     332 MB
    POST     2 GB   300 MB (32 MB)      352 MB             508 MB
    POST     4 GB   2295 MB (1990 MB)   352 MB

PrivateMemorySize64 (PowerShell, read at the same moment) runs 117 to 156 MB
above the private committed figure here; the gap is not explained.
"""
import collections
import sys

MB = 1024 * 1024
LOW, TOP = 0x10000, 0x80000000
MEM_COMMIT, MEM_FREE, MEM_RESERVE = 0x1000, 0x10000, 0x2000
MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE = 0x1000000, 0x40000, 0x20000
KINDS = {MEM_IMAGE: "image", MEM_MAPPED: "mapped", MEM_PRIVATE: "private"}


# ── Pure parts ───────────────────────────────────────────────────────────────

def summarize(regions, top=TOP):
    """Totals from regions as dicts with base, alloc_base, size, state, type and,
    for mapped regions, name (the mapped file's name, or None)."""
    free, commit, reserve = [], collections.Counter(), 0
    by_alloc = collections.Counter()
    mapped = collections.Counter()
    spans = collections.defaultdict(lambda: [0, 0])
    for r in regions:
        if r["base"] >= top:
            continue
        size = min(r["size"], top - r["base"])
        if r["state"] == MEM_FREE:
            free.append(size)
            continue
        if r["type"] == MEM_PRIVATE:
            span = spans[r["alloc_base"]]
            span[0] += size
            if r["state"] == MEM_COMMIT:
                span[1] += size
        if r["state"] == MEM_RESERVE:
            reserve += size
            continue
        kind = KINDS.get(r["type"], "?")
        commit[kind] += size
        if kind == "private":
            by_alloc[r["alloc_base"]] += size
        elif kind == "mapped":
            mapped[r.get("name") or "(anonymous)"] += size
    free.sort(reverse=True)
    return {"free": free, "commit": commit, "reserve": reserve,
            "by_alloc": by_alloc, "mapped": mapped, "spans": dict(spans)}


def report(s, top=TOP):
    """The summary as printable lines."""
    free, by_alloc, spans = s["free"], s["by_alloc"], s["spans"]
    big_private = [v for v in by_alloc.values() if v > 8 * MB]
    lines = [
        "address space top: %d MB" % (top // MB),
        "free total %d MB in %d gaps; largest: %s MB"
        % (sum(free) // MB, len(free), [round(f / MB, 1) for f in free[:8]]),
        "committed: " + ", ".join("%s %d MB" % (k, v // MB) for k, v in s["commit"].items())
        + "; reserved %d MB" % (s["reserve"] // MB),
        "biggest private allocations (MB): %s" % [round(v / MB, 1) for _, v in by_alloc.most_common(12)],
        "private allocations over 8 MB: %d, totalling %d MB" % (len(big_private), sum(big_private) // MB),
        "mapped files (MB): %s" % [(n, round(v / MB, 1)) for n, v in s["mapped"].most_common(6)],
        "",
        "largest private allocations: span MB / committed MB",
    ]
    for base, (span, com) in sorted(spans.items(), key=lambda kv: -kv[1][0])[:16]:
        lines.append("  %#010x  %7.1f / %7.1f" % (base, span / MB, com / MB))
    sizes = collections.Counter(round(v[0] / MB, 1) for v in spans.values() if v[0] > 4 * MB)
    lines.append("private spans over 4 MB by size: %s" % sorted(sizes.items(), key=lambda kv: -kv[0]))
    lines.append("private reserved total %d MB, committed %d MB"
                 % (sum(v[0] for v in spans.values()) // MB, sum(v[1] for v in spans.values()) // MB))
    return lines


# ── Windows parts ────────────────────────────────────────────────────────────

def query_regions(pid, top=TOP):
    """Every region from LOW to `top` of process `pid`, via VirtualQueryEx, and
    the address where the walk stopped early with its error (None when it didn't)."""
    import ctypes
    import ctypes.wintypes as W

    if ctypes.sizeof(ctypes.c_void_p) != 8:
        raise SystemExit("vmmap.py needs 64-bit Python (its MEMORY_BASIC_INFORMATION layout is the 64-bit one)")
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi")

    class MBI(ctypes.Structure):
        _fields_ = [("BaseAddress", ctypes.c_uint64), ("AllocationBase", ctypes.c_uint64),
                    ("AllocationProtect", W.DWORD), ("_a1", W.DWORD), ("RegionSize", ctypes.c_uint64),
                    ("State", W.DWORD), ("Protect", W.DWORD), ("Type", W.DWORD), ("_a2", W.DWORD)]

    k32.OpenProcess.restype = W.HANDLE
    k32.CloseHandle.argtypes = [W.HANDLE]
    k32.VirtualQueryEx.argtypes = [W.HANDLE, ctypes.c_void_p, ctypes.POINTER(MBI), ctypes.c_size_t]
    k32.VirtualQueryEx.restype = ctypes.c_size_t
    psapi.GetMappedFileNameW.argtypes = [W.HANDLE, ctypes.c_void_p, W.LPWSTR, W.DWORD]
    handle = k32.OpenProcess(0x400 | 0x10, False, pid)
    if not handle:
        raise SystemExit("OpenProcess failed for pid %d: error %d" % (pid, ctypes.get_last_error()))
    regions, addr, stopped = [], LOW, None
    try:
        while addr < top:
            m = MBI()
            if not k32.VirtualQueryEx(handle, ctypes.c_void_p(addr), ctypes.byref(m), ctypes.sizeof(m)):
                stopped = (addr, ctypes.get_last_error())
                break
            name = None
            if m.State == MEM_COMMIT and m.Type == MEM_MAPPED:
                buf = ctypes.create_unicode_buffer(512)
                if psapi.GetMappedFileNameW(handle, ctypes.c_void_p(m.BaseAddress), buf, 512):
                    name = buf.value.replace("\\", "/").split("/")[-1]
            regions.append({"base": m.BaseAddress, "alloc_base": m.AllocationBase, "size": m.RegionSize,
                            "state": m.State, "type": m.Type, "name": name})
            addr = m.BaseAddress + m.RegionSize
    finally:
        k32.CloseHandle(handle)
    return regions, stopped


def main(argv=None):
    import argparse
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("pid", type=int)
    parser.add_argument("--top-gb", type=int, choices=(2, 3, 4), default=2,
                        help="size of the process's address space: 2 for a plain 32-bit game, "
                             "4 for a large-address-aware one on 64-bit Windows")
    args = parser.parse_args(argv)
    top = args.top_gb * 1024 * MB
    regions, stopped = query_regions(args.pid, top)
    print("\n".join(report(summarize(regions, top), top)))
    if stopped:
        print("INCOMPLETE: VirtualQueryEx stopped at %#010x (error %d); totals above cover only the part below it"
              % stopped)


if __name__ == "__main__":
    main()
