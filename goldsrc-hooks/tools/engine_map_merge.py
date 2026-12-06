"""Merging `name_hw_dll.py`'s per-`.so` maps and checking a merged map against `KNOWN`.

Kept apart from `name_hw_dll.py` because it needs only the standard library:
the matcher there imports pefile and capstone, which CI's Python job does not
install, and these are the parts its unit tests cover (#1780).
"""

import re

# The Linux build's name for a `KNOWN` function that has another there: the hand name
# `PM_PlayerTraceEx` is `_PM_PlayerTrace`, and `CL_CheckGameDirectory` is inlined into the
# function that builds the map-cycle hints (its strings sit in that one body).
LINUX_NAME = {"PM_PlayerTraceEx": "_PM_PlayerTrace", "CL_CheckGameDirectory": "CL_BuildMapCycleListHints"}


def base_name(name):
    """`name` without GCC's clone suffixes (`.part.3`, `.constprop.1`, `.isra.0`)."""
    return re.sub(r"(\.(part|constprop|isra|cold)\.\d+)+$", "", name)


def merge_maps(maps):
    """Combine per-`.so` maps `{rva: name}`, the first listed winning.

    Returns (merged `{rva: (name, index of the map it came from)}`, disagreements
    `[(rva, [name per map that names it])]` where two maps name one rva differently).
    """
    merged, disagreements = {}, []
    for rva in sorted({r for m in maps for r in m}):
        given = [(i, m[rva]) for i, m in enumerate(maps) if rva in m]
        merged[rva] = (given[0][1], given[0][0])
        if len({base_name(n) for _i, n in given}) > 1:
            disagreements.append((rva, [n for _i, n in given]))
    return merged, disagreements


def check_merged(merged, known):
    """[(name, known rva, verdict)] for a merged map: `hit`, `wrong` or `unnamed`.

    `wrong`: the known rva carries another name, or the name sits on another rva.
    """
    by_name = {}
    for rva, (name, _i) in merged.items():
        by_name.setdefault(base_name(name), []).append(rva)
    out = []
    for name, rva in sorted(known.items(), key=lambda kv: kv[1]):
        name = LINUX_NAME.get(name, name)
        if rva in merged and base_name(merged[rva][0]) == name:
            out.append((name, rva, "hit"))
        elif rva in merged or name in by_name:
            out.append((name, rva, "wrong"))
        else:
            out.append((name, rva, "unnamed"))
    return out
