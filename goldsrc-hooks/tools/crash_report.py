"""A readable summary of every game crash on record.

Reads the hook DLL's logs (%APPDATA%\\dod-studio\\logs\\dodstudio_goldsrc_hooks_*.log,
kept 30 days) for the crash recorder's `CRASH:` blocks and `PANIC:` lines, the hang
reporter's `HANG:` blocks (a freeze: listed by the first frame outside Windows' own
modules, with whether the game came back and the dump's path), and the movie
install's qconsole.log for the engine's own fatal errors. Groups crashes by
where they happened (`module+offset`, which is the same every run), newest
first, with what was happening just before, and marks the ones already known.
A crash inside one of Windows' own modules (the C runtime's included) is
grouped by the module and its known note's issue when it has one, else by its
first frame outside them, else by the module alone, since their offsets move
with every update; where it stopped is still printed with it.

usage: python crash_report.py [--game DIR] [--context N] [--all]
  --game     the Half-Life folder DoD Studio launches, for qconsole.log (else
             read from DoD Studio's settings)
  --context  how many log lines before each crash to show (default 8)
  --all      every occurrence, not just the newest of each crash

The crash recorder sees a fault before the game does. A fault the game then
handles itself would also be logged, but the ones that matter end the
session: check that nothing but the crash follows it in that day's log.
"""
import argparse, collections, glob, json, os, re

# Crashes already understood: `module+offset` -> what it is.
# #374: DoD writes into a temp entity the engine could not allocate (NULL).
# One entry per unchecked call site, at the first write after each; every one
# is guarded by src/tempent_fix.rs, so seeing one means the fix did not install
# (the log's "tempent_fix:" lines say why).
TEMPENT = "#374: DoD writes into a NULL temp entity ({}) -- tempent_fix guards this; check its log line"
UNLOADED_SPRITE = ("#2480: the HUD drew a sprite the game had already unloaded, most likely an objective icon as a "
                   "demo loaded; not the map's fault -- hud_sprite_guard guards this; check its log line")
KNOWN = {
    "client.dll+0x225cc": TEMPENT.format("hit puff dust"),
    "client.dll+0x226a4": TEMPENT.format("hit puff blood"),
    "client.dll+0xb23e": TEMPENT.format("blood stream dust"),
    "client.dll+0xb2e2": TEMPENT.format("blood stream blood"),
    "client.dll+0x31574": TEMPENT.format("shell casing, player model"),
    "client.dll+0x316ad": TEMPENT.format("shell casing, viewmodel"),
    # #375 triage: Server::ParseDeltaPacketEntities (core.dll+0x13320) clears
    # entnum * 340 bytes of a 256-entity array without stopping after its own
    # "entnum>MAX_PACKET_ENTITIES" error, so 257+ entities also zero the
    # m_Instream pointer stored just past the array, and the next ReadByte
    # reads through NULL.
    # The crash record names no demo; only an entity count over 256 reaches
    # this, and every HLTV demo in the movie install that has one is on
    # dod_lennon2 and has it from the first frame (packet_entity_probe).
    "core.dll+0x16d6": "#207: an HLTV demo with more than 256 entities in one packet (so far always dod_lennon2); "
                       "the pre-Anniversary HLTV demo player can't hold them. The Anniversary build's limit is 1024",
    # #384: PM_RecursiveHullCheck (hw.dll+0x6c830) walking a previous map's
    # clip hull after `playdemo` of an HLTV demo on some maps (anzio,
    # harrington): a loop until the stack runs out, or a garbage plane read.
    # Guarded by src/hull_trace_guard.rs, so seeing one means the guard did
    # not install (the log's "hull_trace_guard:" line says why).
    "hw.dll+0x6c839": "#384: the engine's hull trace walked a previous map's collision data and ran out of stack "
                      "-- hull_trace_guard guards this; check its log line",
    "hw.dll+0x6c8d1": "#384: the engine's hull trace read a garbage plane from a previous map's collision data "
                      "-- hull_trace_guard guards this; check its log line",
    # The same plane read in the 25th Anniversary hw.dll's PM_RecursiveHullCheck
    # (+0x1e2540), found offline; its stack-overflow site isn't listed because
    # that build's frame is written at several places before the first push.
    "hw.dll+0x1e2612": "#384 (25th Anniversary build): the engine's hull trace read a garbage plane from a previous "
                       "map's collision data -- hull_trace_guard guards this; check its log line",
    # #1394: a DoD user-message handler, dispatched by hw.dll+0x285ef, uses an
    # engine call's result unchecked; reached right after `End of demo.` of
    # ktps8w11sf-gorilla_gskill_m2_armory_h2 under playdemo, PRE 3 of 3 and POST 1 of 1,
    # also with the hook's demo_damage module off.
    "client.dll+0x2c59b": "DoD's client reads through a bad pointer in a message handler at the end of some demos "
                          "under playdemo (ktps8w11sf-gorilla_gskill_m2_armory_h2, PRE and POST); not caused by the hook DLL",
    # Part of #1392: ObjectDictionary::AddToDictionary's shift loop in the 25th
    # Anniversary DemoPlayer.dll, walking from a garbage insert index that a
    # stale lookup cache gave after the event array grew. Guarded by
    # src/demoplayer_dict_cache.rs. Often a silent exit instead of this line.
    "demoplayer.dll+0x48e0": "#1392 (25th Anniversary build): the demo player's event list read a freed array "
                             "on a second viewdemo -- demoplayer_dict_cache guards this; check its log line",
    # #1495: DoD's loop over the map's own models reads the header of one that
    # isn't loaded. Guarded by src/map_model_guard.rs.
    "client.dll+0x4a3f0": "#1495: the map places a model that isn't loaded (the demo doesn't name it, or its file is "
                          "missing), and DoD's client read its header -- map_model_guard guards this; check its log line",
    # #1965: client.dll's spectator panel asks for the map's name and hands it
    # to COM_FileBase (+0x22040), which never checks for an empty one, so with
    # no map loaded (a demo the engine ended, or the menu) strncpy can write
    # past the stack.
    "client.dll+0x888a9": "#1965: DoD's spectator panel asked for the map's name with no map loaded and wrote past "
                          "the stack; not the map's fault -- map_name_guard guards this; check its log line, and "
                          "the last demo_damage line, which says why the demo ended",
    # #2480: SPR_Set reads the model of a sprite the engine has unloaded; seen
    # as CHudDodIcons::Draw's carried item (client.dll+0x2dd2b) when a demo
    # loads over another. The first is the pre-Anniversary build's.
    "hw.dll+0x11938": UNLOADED_SPRITE,
    "hw.dll+0x19d0d1": UNLOADED_SPRITE,
}
# The hook DLL's own offsets move with every build, so its known crashes are
# matched by the address they read instead: `reading 0x...` -> what it most
# likely is. An address alone can't name the bug for certain, so each note
# says how to tell.
# #1783: the engine's GetLocalPlayer() before the first level of a session is
# exactly 0xbb8 (a null entity array plus one 3000-byte entity), which the DLL
# read after only a null check; engine::local_player refuses it since PR #1785.
KNOWN_HOOK_READS = {
    "0xbb8": "most likely #1783: the hook DLL read the local player before the first level was loaded "
             "(dem_forcehltv typed before the first demo), fixed by PR #1785. If this DLL was built after "
             "PR #1785, it is a new unguarded read of the same value: worth an issue",
}
HOOK_DLL = "dodstudio_goldsrc_hooks.dll+"
READING = re.compile(r"reading (0x[0-9a-f]+)")

# #1851: hw.dll's SystemWrapper::DPrintf hands its formatted text to
# Con_DPrintf as the format, so a `%s` in a demo's text (with developer on)
# reads a stack value. It stops inside the C runtime, whose offsets move with
# Windows updates, so it is matched by what does not move: a read of a small
# address from ucrtbase.dll, with a stack word inside DPrintf's 8 KB text
# buffer (the format reader's place in it). The buffer's start per build:
DPRINTF_BUFFERS = {
    0x6c3ad8: "pre-Anniversary",
    0x53b8d0: "25th Anniversary",
    0x6c05f8: "pre-Anniversary 2017 (7561)",
}
DPRINTF_BUFFER_BYTES = 0x2000
# Reads below this are a small integer taken for a pointer, not a freed block.
SMALL_ADDRESS = 0x10000
HLTV_PRINT_NOTE = ("#1851: a demo's server text holding a % (usually 'Unknown command: %s') printed with "
                   "developer on; the {build} engine uses that text as a printf format -- hltv_print_fix "
                   "guards this; check its log line")


def dprintf_buffer_build(frames):
    """The build whose DPrintf text buffer a stack word in `frames` points into."""
    for frame in frames:
        module, _, offset = frame.partition("+")
        if module.lower() != "hw.dll":
            continue
        rva = int(offset, 16)
        for start, build in DPRINTF_BUFFERS.items():
            if start <= rva < start + DPRINTF_BUFFER_BYTES:
                return build
    return None


def known(where, detail, frames=()):
    """What a crash at `where` (with the recorder's `detail` and the stack's
    module `frames`) is, if understood."""
    if where in KNOWN:
        return KNOWN[where]
    read = READING.search(detail or "")
    if read and where.startswith(HOOK_DLL) and read.group(1) in KNOWN_HOOK_READS:
        return KNOWN_HOOK_READS[read.group(1)]
    if read and where.lower().startswith("ucrtbase.dll+") and int(read.group(1), 16) < SMALL_ADDRESS:
        build = dprintf_buffer_build(frames)
        if build:
            return HLTV_PRINT_NOTE.format(build=build)
    return "NOT KNOWN YET: worth an issue"


# Engine fatal errors already understood: a substring of the message -> what it is.
KNOWN_ERRORS = {
    "entnum>MAX_PACKET_ENTITIES": "#207: an HLTV demo with more than 256 entities (so far always dod_lennon2); "
                                  "the demo is fine, the pre-Anniversary engine can't play it",
    "Cannot continue without model": "a demo needs a file that is missing from the game folder; "
                                     "check whether it is there now",
    "Illegible server message - svc_bad": "expected for recovered/spliced demos from the demo-salvage R&D; "
                                          "anywhere else it is a damaged demo",
    "COM_LoadFile: not enough space": "#1232: the game ran out of address space after many map loads (DoD's client "
                                      "leaks each map's .bsp); map_file_leak frees them, so check its log line",
}
# Log lines that are only noise when reading what led up to a crash.
NOISE = re.compile(r"texture_hires: (world|model|sprite) \"|texture_hires: detail gfx|still cached from|"
                   r"texture_hires: sky gfx|client.dll ClientCmd")

LOGS = os.path.join(os.environ.get("APPDATA", ""), "dod-studio", "logs")
HEADER = re.compile(r"^\[(?P<time>[\d:.]+)\](?: \[demo +(?P<demo>[\d.]+)\])? \[dodstudio_goldsrc_hooks\] (?P<msg>.*)$")
CRASH = re.compile(r"CRASH: (?P<what>.+?) at (?P<where>[^\s+]+\+0x[0-9a-f]+|0x[0-9a-f]+ \(no module\))(?: \(0x[0-9a-f]+\))?(?: -- (?P<detail>.*))?$")
# A panic in the DLL (panic_log.rs): the abort that follows skips crash.rs.
PANIC = re.compile(r"PANIC: (?P<what>.+) at (?P<where>\S+:\d+:\d+) \(thread [^)]*\)$")
FRAME = re.compile(r"CRASH:\s+\[esp\+0x[0-9a-f]+\] (?P<frame>[^\s+]+\+0x[0-9a-f]+)")
# A freeze (src/hang.rs): the engine thread drew no frame for the threshold.
# The head line says where it was stopped; the block holds the `ebp` chain,
# the stack scan and the dump's path; a later `HANG-END:` says it came back.
# An address in a function the hook's table names (#1406) ends ` in <name>+0x..`.
HANG = re.compile(r"HANG: (?P<what>no frame for [\d.]+ s)[^)]*\)(?: at (?P<where>[\w.]+\+0x[0-9a-f]+))?"
                  r"(?: \(0x[0-9a-f]+\))?(?: in (?P<name>\S+))?")
HANG_FRAME = re.compile(r"HANG:\s+\[(?:ebp#\d+|esp\+0x[0-9a-f]+)\] (?P<frame>[\w.]+\+0x[0-9a-f]+)"
                        r"(?: in (?P<name>\S+))?")
# The hook marks the head line of a freeze `ds_debug_hang_test` makes on purpose (#1406).
HANG_TEST_MARK = "made on purpose by ds_debug_hang_test"
HANG_TEST_WHERE = "ds_debug_hang_test (a freeze made on purpose)"
KNOWN[HANG_TEST_WHERE] = "a test of the hang reporter, not a bug: ds_debug_hang_test stopped the game"
HANG_DUMP = re.compile(r"HANG:\s+dump (?P<path>.+) \([\d.]+ MB\)$")
# The first crash of a session gets a minidump too (crash_dump.rs); the line
# ends with the fault the dump is of, which may not be the block's above it.
CRASH_DUMP = re.compile(r"CRASH:\s+dump (?P<path>.+?) \([\d.]+ MB\)(?:; fault .*)?$")
# A fault on the engine's thread is dumped where it is first seen; if the
# game then went on, the dump is deleted and this line, a frame later and
# so maybe after other lines, says so.
WENT_ON = re.compile(r"the game went on after this fault, so its dump (?P<path>.+) was deleted$")
HANG_END = re.compile(r"HANG-END: frames resumed after (?P<secs>[\d.]+) s")
# A stall where the engine kept loading textures (#1557): one line, no stack.
# Listed only when the session ended inside it: a SLOW-LOAD-END says it came
# back, and a HANG block after it is listed as that hang.
SLOW_LOAD = re.compile(r"SLOW-LOAD: (?P<what>no frame for [\d.]+ s)[^(]*\((?P<detail>[^)]*)\)")
SLOW_LOAD_END = "SLOW-LOAD-END:"
SLOW_LOAD_WHERE = "slow load (no stack: still loading textures)"
KNOWN[SLOW_LOAD_WHERE] = ("#1557: a long map load (usually the first map with HD textures) that was still "
                          "loading when the game was closed or killed; not a hang")
# A thread stuck in a wait or a sleep stops inside Windows; the frame that
# says whose wait it is is the first one outside Windows' own modules. A crash
# inside one is grouped the same way, since those modules' offsets move with
# every Windows update (#1997); the C runtime, OpenGL, sound and network DLLs
# the game loads are Windows' too, not the game's or the hook's.
SYSTEM_MODULES = {"ntdll.dll", "kernelbase.dll", "kernel32.dll", "win32u.dll", "user32.dll",
                  "gdi32.dll", "gdi32full.dll", "ucrtbase.dll", "msvcrt.dll", "combase.dll",
                  "vcruntime140.dll", "msvcp140.dll", "opengl32.dll", "dsound.dll", "winmm.dll",
                  "ws2_32.dll"}


# How many distinct named functions a freeze's line lists, innermost first.
MAX_NAMED = 6


def first_own_frame(where, frames):
    """The first frame (where it stopped, then its callers) not in a Windows module.
    The stack is a scan, not an unwind, so a word inside hw.dll's DPrintf text
    buffer is skipped: it is data the scan read, not a return address (#1851, #1997)."""
    for frame in ([where] if where else []) + frames:
        if frame.split("+")[0].lower() not in SYSTEM_MODULES and not dprintf_buffer_build([frame]):
            return frame
    return where or "(stack not read)"


def crash_group(where, detail, frames):
    """The key a crash is grouped under: where it stopped, or for a crash inside
    a Windows module its first frame outside them (#1997). A Windows module's
    crash with a known note groups as the module and the note's issue, never
    the module's offset, which moves with every Windows update, nor a stack
    word, which for #1851's crash is whatever data the scan read. With no note
    and no frame of ours it is the module alone."""
    module = where.split("+")[0]
    if module.lower() in SYSTEM_MODULES:
        issue = re.match(r"#\d+", known(where, detail, frames))
        if issue:
            return f"{module} ({issue.group(0)})"
    own = first_own_frame(where, frames)
    if own != where or module.lower() not in SYSTEM_MODULES:
        return own
    return f"{module} (no frame of ours on the stack)"


def hang_outcome(lines, start):
    """How the freeze whose block ends at `start` ended: 'came back after N s' when a
    HANG-END follows before the next session or freeze, else that it never did."""
    for line in lines[start:]:
        m = HEADER.match(line)
        msg = m.group("msg") if m else ""
        end = HANG_END.match(msg)
        if end:
            return f"came back after {end.group('secs')} s"
        if msg.startswith("goldsrc-hooks worker thread started") or HANG.match(msg):
            break
    return "never came back: the game was closed or killed while frozen"


def slow_load_ended(lines, start):
    """Whether the slow load logged just before `start` ended in this session:
    frames came back (SLOW-LOAD-END) or it became a hang (listed by itself).
    A hang with a debugger attached logs no HANG block, only its HANG-END."""
    for line in lines[start:]:
        m = HEADER.match(line)
        msg = m.group("msg") if m else ""
        if msg.startswith(SLOW_LOAD_END) or HANG.match(msg) or HANG_END.match(msg):
            return True
        if msg.startswith("goldsrc-hooks worker thread started"):
            break
    return False


def game_dir(arg):
    if arg:
        return arg
    try:
        cfg = json.load(open(os.path.join(LOGS, "..", "settings.json"), encoding="utf-8"))
        return os.path.dirname(cfg.get("hl_path") or "") or None
    except (OSError, ValueError):
        return None


def hook_crashes(context):
    """[(date, time, demo time, where, what, detail, frames, lines before, level, session start)]"""
    out = []
    for path in sorted(glob.glob(os.path.join(LOGS, "dodstudio_goldsrc_hooks_*.log"))):
        date = re.search(r"_(\d{8})\.log$", path).group(1)
        date = f"{date[:4]}-{date[4:6]}-{date[6:]}"
        lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
        out += log_crashes(lines, date, context)
    return out


def log_crashes(lines, date, context):
    """hook_crashes' tuples for one day's log."""
    out = []
    level, session = None, None
    before = collections.deque(maxlen=context)
    deleted = {g.group("path") for g in (WENT_ON.search(line) for line in lines) if g}
    i = 0
    while i < len(lines):
        m = HEADER.match(lines[i])
        msg = m.group("msg") if m else lines[i]
        if m and msg.startswith("goldsrc-hooks worker thread started"):
            level, session = None, m.group("time")
            before.clear()
        if m and msg.startswith("level: "):
            level = msg[len("level: "):]
        c = CRASH.match(msg) if m else None
        if c and not msg.startswith("CRASH:   "):
            frames, dump = [], None
            j = i + 1
            while j < len(lines) and "CRASH:   " in lines[j]:
                f = FRAME.search(lines[j])
                if f:
                    frames.append(f.group("frame"))
                d = CRASH_DUMP.search(lines[j])
                if d and d.group("path") not in deleted:
                    dump = d.group("path")
                j += 1
            detail = c.group("detail")
            if dump:
                detail = f"{detail}; dump {dump}" if detail else f"dump {dump}"
            out.append((date, m.group("time"), m.group("demo"), c.group("where"), c.group("what"),
                        detail, frames, list(before), level, session))
            i = j
            continue
        h = HANG.match(msg) if m else None
        if h:
            frames, dump = [], None
            named = [h.group("name")] if h.group("name") else []
            j = i + 1
            while j < len(lines) and "HANG:   " in lines[j]:
                f = HANG_FRAME.search(lines[j])
                if f:
                    frames.append(f.group("frame"))
                    if f.group("name"):
                        named.append(f.group("name"))
                d = HANG_DUMP.search(lines[j])
                if d:
                    dump = d.group("path")
                j += 1
            stopped = h.group("where")
            detail = hang_outcome(lines, j)
            if stopped:
                detail += f"; stopped at {stopped}"
                if h.group("name"):
                    detail += f" in {h.group('name')}"
            if named:
                functions = list(dict.fromkeys(n.split("+")[0] for n in named))
                detail += f"; in named functions: {' <- '.join(functions[:MAX_NAMED])}"
            if dump:
                detail += f"; dump {dump}"
            where = HANG_TEST_WHERE if HANG_TEST_MARK in msg else first_own_frame(stopped, frames)
            out.append((date, m.group("time"), m.group("demo"), where,
                        "freeze: " + h.group("what"), detail, frames, list(before), level, session))
            i = j
            continue
        s = SLOW_LOAD.match(msg) if m else None
        if s and not slow_load_ended(lines, i + 1):
            detail = ("never came back: the game was closed or killed during a slow load "
                      f"(still loading textures: {s.group('detail')})")
            out.append((date, m.group("time"), m.group("demo"), SLOW_LOAD_WHERE,
                        "freeze: " + s.group("what"), detail, [], list(before), level, session))
            i += 1
            continue
        p = PANIC.match(msg) if m else None
        if p:
            out.append((date, m.group("time"), m.group("demo"), "panic at " + p.group("where"),
                        p.group("what"), None, [], list(before), level, session))
            i += 1
            continue
        if lines[i].strip() and not NOISE.search(lines[i]) and "CRASH:" not in lines[i] \
                and "HANG" not in lines[i] and "SLOW-LOAD" not in lines[i]:
            before.append(lines[i])
        i += 1
    return out


def engine_errors(game):
    """{message: [demo, ...]} for qconsole.log's fatal errors."""
    found = collections.defaultdict(list)
    if not game:
        return found
    path = os.path.join(game, "qconsole.log")
    if not os.path.exists(path):
        return found
    demo = None
    lines = open(path, encoding="latin1").read().replace("\r", "").splitlines()
    for n, line in enumerate(lines):
        if line.startswith("Playing demo from "):
            demo = line[len("Playing demo from "):].rstrip(".")
        elif line.startswith("Host_Error:") or line.startswith("Sys_Error"):
            found[line.strip()].append(demo)
        elif "***** FATAL ERROR *****" in line and n + 1 < len(lines):
            found["FATAL ERROR: " + lines[n + 1].strip()].append(demo)
        elif "Cannot continue without model" in line:
            found[line.strip()].append(demo)
    return found


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--game")
    ap.add_argument("--context", type=int, default=8)
    ap.add_argument("--all", action="store_true")
    args = ap.parse_args()

    crashes = hook_crashes(args.context)
    by_where = collections.defaultdict(list)
    for c in crashes:
        # A freeze's place is already its first frame outside Windows (log_crashes).
        # A crash and a freeze at one place are two things, so each has its own group.
        froze = c[4].startswith("freeze: ")
        by_where[c[3] if froze else crash_group(c[3], c[5], c[6]), froze].append(c)
    groups = sorted(by_where.items(), key=lambda kv: max((c[0], c[1]) for c in kv[1]), reverse=True)

    print(f"== Crashes and freezes recorded by the hook DLL ({LOGS}) ==")
    if not groups:
        print("none")
    for (where, froze), occ in groups:
        occ.sort(key=lambda c: (c[0], c[1]), reverse=True)
        first = occ[0]
        # The stack is a scan, not an unwind, so a group taken from it may be a data word (#1997).
        from_stack = not froze and where != first[3] and where in first[6]
        label = " (first word of ours on the stack)" if from_stack else ""
        print(f"\n{where}{label}  x{len(occ)}  ({first[4]}{', ' + first[5] if first[5] else ''})")
        # Where it stopped, not the group: a note can name a Windows module's crash (#1851).
        print(f"  {known(first[3], first[5], first[6])}")
        modules = list(dict.fromkeys(f.split("+")[0] for f in first[6]))
        print(f"  call stack runs through: {' <- '.join(modules) or '(none recorded)'}")
        for date, time, demo, stopped, _, _, frames, before, level, session in (occ if args.all else occ[:1]):
            when = f"{date} {time}" + (f", {float(demo):.0f} s of playback into the session" if demo else "")
            if stopped != where:
                when += f", stopped inside {stopped}"
            print(f"  -- {when}" + (f", last level loaded: {level}" if level else "") + (f" (session started {session})" if session else ""))
            for line in before:
                m = HEADER.match(line)
                print(f"       {m.group('msg') if m else line}"[:200])
        if not args.all and len(occ) > 1:
            print(f"  (also {', '.join(f'{c[0]} {c[1]}' for c in occ[1:])}; --all shows each)")

    game = game_dir(args.game)
    errors = engine_errors(game)
    print(f"\n== Engine fatal errors ({os.path.join(game, 'qconsole.log') if game else 'no game folder found; use --game'}) ==")
    if not errors:
        print("none")
    for msg, demos in sorted(errors.items(), key=lambda kv: -len(kv[1])):
        named = collections.Counter(d or "(demo unknown)" for d in demos)
        print(f"\n{msg}  x{len(demos)}")
        notes = [note for key, note in KNOWN_ERRORS.items() if key in msg]
        if notes:
            print(f"  ({notes[0]})")
        for d, n in named.most_common(5):
            print(f"  {d}" + (f" x{n}" if n > 1 else ""))


if __name__ == "__main__":
    main()
