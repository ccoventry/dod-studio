#!/usr/bin/env python3
"""Writes the game's setting defaults that Show Setting Values compares with
(#1980): `native/src/game_config/cvar_defaults/engine.tsv` and `client.tsv`.

    engine.tsv   the engine's own, one column per build, read from each
                 install's `hw.dll`: every static `cvar_t` (name, default
                 string, flags, value, next) handed to `Cvar_RegisterVariable`.
    client.tsv   Day of Defeat's, read from `client.dll` (the same file in
                 both installs): its `pfnRegisterVariable(name, default,
                 flags)` calls.

DoD Studio's own (`goldsrc-hooks/cvar_defaults.tsv`) are not written here: `goldsrc-hooks`'
registration tests hold that file to what `install` registers.

A default is what a game started with no config files has. That is the string
in the DLL except for the few the engine sets itself while starting
(`AT_START`), and some it takes from Steam or its own build have no fixed
default at all (`NOT_FIXED`). `--check-pre` / `--check-post` hold the result to
such a game: each takes a JSON list of [name, flags, value], the lines of the
hook's cvars pipe (`goldsrc-hooks/src/cvar_list.rs`). How to get one without
touching an install's configs is in docs/goldsrc_dod_quirks.md ("Setting
defaults").

Usage:
    python goldsrc-hooks/tools/cvar_defaults.py --pre <install> --post <install>
        [--check-pre <dump.json>] [--check-post <dump.json>]
"""

import argparse
import collections
import json
import re
import struct
from pathlib import Path

from console_names import REPO, calls_with_args, cstr

OUT = REPO / "native" / "src" / "game_config" / "cvar_defaults"
NAME = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
# The most a default string is read; the longest is under 40.
MAX_DEFAULT = 128
# `cvar_t`: name, string, flags, value, next.
CVAR = struct.Struct("<IIIfI")
FCVAR_PROTECTED = 1 << 5

# What the engine sets while it starts; the same on both builds, read from the
# code and seen in a game with no configs. A config, which runs later, can set
# the first two; the `room_` ones are set again after it (`SET_BY_GAME` in
# `native/src/game_config/cvar_defaults.rs`).
AT_START = {
    "gl_overbright": "0",  # cleared when the card has multitexture: every card since 2000
    "sv_lan": "1",  # 0 only for a dedicated server
    # Room type 0's reverb, loaded over the registered values.
    "room_dlylp": "2",
    "room_feedback": "0",
    "room_refl": "0",
}
# Registered, with no fixed default: name to the builds it goes for.
NOT_FIXED = {
    "rate": ("pre", "post"),  # Steam's own Rate, from the registry
    "sv_version": ("pre", "post"),  # the engine's build, filled in at start-up
    "name": ("post",),  # the player's Steam name
}


def busiest(groups):
    """The call target that registers the most names, and those names."""
    if not groups:
        raise SystemExit("no registration calls found")
    return max(groups.values(), key=len)


def engine_defaults(hw_dll):
    """{name: default} of every static `cvar_t` `hw.dll` registers."""
    data, base, secs, calls = calls_with_args(hw_dll)
    lo, hi = secs[".data"]
    groups = collections.defaultdict(dict)
    for target, args in calls:
        # `add esp` can come after several calls, so only the first argument
        # (the last push) is this call's.
        if not args or args[0] is None or not lo <= args[0] - base < hi - CVAR.size:
            continue
        name_va, default_va, _flags, _value, following = CVAR.unpack_from(data, args[0] - base)
        name, default = cstr(data, base, name_va), cstr(data, base, default_va, MAX_DEFAULT)
        if following == 0 and name and NAME.match(name) and default is not None:
            add(groups[target], name, default)
    return busiest(groups)


def client_defaults(client_dll):
    """{name: default} of every `pfnRegisterVariable` call in `client.dll`."""
    data, base, _secs, calls = calls_with_args(client_dll)
    groups = collections.defaultdict(dict)
    for target, args in calls:
        # The engine's function table: only calls through a fixed address.
        if target[0] != "mem" or not re.fullmatch(r"dword ptr \[0x[0-9a-f]+\]", target[1]):
            continue
        if len(args) < 3 or args[0] is None or args[1] is None:
            continue
        name, default = cstr(data, base, args[0]), cstr(data, base, args[1], MAX_DEFAULT)
        if name and NAME.match(name) and default is not None:
            add(groups[target], name, default)
    return busiest(groups)


def add(found, name, default):
    """Notes a default, refusing two different ones for a name."""
    name = name.lower()
    if found.setdefault(name, default) != default:
        raise SystemExit(f"{name} is registered with {found[name]!r} and {default!r}")


def at_start(defaults, build):
    """`defaults` as a game of `build` has them once started: None for one
    that is not fixed."""
    return {name: None if build in NOT_FIXED.get(name, ()) else AT_START.get(name, default)
            for name, default in defaults.items()}


def field(defaults, name):
    """A default as the files hold it: `=` then the text, `?` for a setting
    with no fixed one, `-` for a setting the build doesn't have."""
    if name not in defaults:
        return "-"
    return "?" if defaults[name] is None else f"={defaults[name]}"


def write(name, header, rows):
    text = "".join(f"# {line}\n" for line in header) + "".join("\t".join(row) + "\n" for row in rows)
    (OUT / name).write_text(text, encoding="utf-8", newline="\n")
    print(f"{OUT / name}: {len(rows)} settings")


def same(a, b):
    """As `cfg_scan::same_value` compares them."""
    try:
        return float(a) == float(b)
    except ValueError:
        return a.lower() == b.lower()


def check(build, defaults, dump):
    """Whether a game with no configs has `defaults`; prints each difference."""
    game = {name.lower(): (int(flags), value) for name, flags, value in json.loads(Path(dump).read_text())}
    compared = [n for n in defaults if defaults[n] is not None and n in game and not game[n][0] & FCVAR_PROTECTED]
    wrong = [n for n in compared if not same(defaults[n], game[n][1])]
    others = sorted(n for n in game if n not in defaults and not n.lstrip("_").startswith(("ds_", "mirv_")))
    print(f"{build}: {len(compared) - len(wrong)} of {len(compared)} defaults are the game's")
    for name in wrong:
        print(f"  {name}: {defaults[name]!r} here, {game[name][1]!r} in the game")
    print(f"  in the game with no default here: {', '.join(others) or 'none'}")
    print(f"  not in the game: {', '.join(sorted(set(defaults) - set(game))) or 'none'}")
    return not wrong


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pre", required=True, type=Path, help="the pre-Anniversary Half-Life folder")
    ap.add_argument("--post", required=True, type=Path, help="the 25th Anniversary Half-Life folder")
    ap.add_argument("--check-pre", help="what a pre-Anniversary game with no configs has")
    ap.add_argument("--check-post", help="what a 25th Anniversary game with no configs has")
    args = ap.parse_args()

    client_dlls = [install / "dod" / "cl_dlls" / "client.dll" for install in (args.pre, args.post)]
    if client_dlls[0].read_bytes() != client_dlls[1].read_bytes():
        raise SystemExit("the installs' client.dll differ: client.tsv holds one column for both")
    pre, post = (at_start(engine_defaults(install / "hw.dll"), build)
                 for install, build in ((args.pre, "pre"), (args.post, "post")))
    client = client_defaults(client_dlls[0])

    OUT.mkdir(exist_ok=True)
    generated = "GENERATED by goldsrc-hooks/tools/cvar_defaults.py. Do not edit by hand."
    write("engine.tsv", [generated, "name, pre-Anniversary default, 25th Anniversary default; `?`: not fixed, `-`: not in that build"],
          [(n, field(pre, n), field(post, n)) for n in sorted(pre.keys() | post.keys())])
    write("client.tsv", [generated, "name, default (client.dll is the same file in both installs)"],
          [(n, field(client, n)) for n in sorted(client)])

    ok = True
    for build, engine, dump in (("pre", pre, args.check_pre), ("post", post, args.check_post)):
        if dump:
            ok &= check(build, {**client, **engine}, dump)
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
