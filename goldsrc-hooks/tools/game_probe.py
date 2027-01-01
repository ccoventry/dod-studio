#!/usr/bin/env python3
r"""Runs one scripted in-game test and writes a report: launch, steps, verdict.

Launches Day of Defeat the way DoD Studio does (HLAE + the goldsrc-hooks DLL,
windowed, `-condebug`), optionally plays a demo, then runs a list of steps:
console commands over the hook's remote pipe (#413), waits, screenshots of the
game window, and checks against the game's console log and the hook log. It
always ends the game it started, and only that one.

## Refuses to run unless

- Steam is signed into the one account in-game tests may use, named in a
  local file outside the repo: %APPDATA%\dod-studio\game_probe.json,
  `{"allowed_steam_account_id": <32-bit account id>, "label": "<any name>"}`.
  No file, no test. Checked from the registry right before launch; the
  account id is SteamID64 minus 76561197960265728.
- no `hl.exe` is running already (the user's own game is never touched);
- the install is one of the two movie installs (PRE or POST-Anniversary for
  Movies), never the stock Half-Life one.

## Steps (`--step`, repeatable, run in order)

    wait <seconds>              sleep, but stop early if the game exits
    waitfor <regex> [seconds]   wait until the regex appears in the console or
                                hook log since launch (default 60 s)
    cmd <console command>       send it over the remote pipe
    shot <name>                 a frame recorded by HLAE, saved as <run>/<name>.png
    window                      note the game window's size, minimised and foreground state,
                                which window holds the mouse capture, and the cursor clip
                                when it's narrower than the screen
    clip <name> [secs] [fps]    record HLAE frames for a few seconds into <run>/<name>/
                                and a contact sheet <run>/<name>.png (default 2 s, 30 fps);
                                demo seconds while a demo plays
    grab <name> [keep]          screen capture of the game window (VGUI panels included);
                                needs focus first. Closes the console window first
                                (`hideconsole`), unless `keep` or --keep-console
    focus                       bring the game window to the front (25th Anniversary
                                frames are black while it's behind other windows)
    key <name>                  press and release one key in the game window: esc,
                                enter, tab, space, backquote, backspace, up, down,
                                left, right, alt, f1..f12, or a letter
                                or digit. Focuses the game first, and refuses unless
                                the game's window really is in front
    click <x> <y> [2]           left-click at a point in the game window, in the same
                                pixels as a `grab` image (client area, top left 0 0);
                                a trailing 2 double-clicks. Same focus check as `key`
    rawclick <x> <y> [2]        like `click`, but as a user's hand does it: no focus call,
                                no Alt press, the pointer moved there as real motion
                                first. Clicks whatever is at that screen point, game in
                                front or not (#788: a first click the game eats);
                                a trailing 0 only moves the pointer there
    rawkey <name>               like `key`, without the focus call and its synthetic Alt;
                                refuses unless the game is already in front
    unfocus                     give the foreground to the taskbar, as when the game
                                starts behind Studio or the user alt-tabs away
    move <x> <y>                put the mouse over a point (hover), same pixels
    drag <x1> <y1> <x2> <y2>    hold the left button at one point and release it at
                                another (moving or resizing a window), same pixels
    expect <regex>              check the regex appears in either log (or in
                                the events pipe's lines, once listening)
    expect_not <regex>          check it doesn't
    listen_events               read the game's events pipe from here on, as
                                Studio does during a batch (#434)
    expect_exit <seconds>       check the game exits on its own within the
                                time; only expect/expect_not may follow
    ffwd <demo seconds> [secs]  fast-forward the demo to that demo time, then
                                back to normal speed (gives up after `secs`, default 300)
    spectate <index> [tries]    step the in-eye camera (+attack) to the player
                                with that entity index; reads the animation fix's
                                log, so it sets ds_spec_match_pov 1 first (off by
                                default since #1770); set it back after if needed

`waitfor`, `expect` and `expect_not` read the hook log too, and the hook's start-up
line ("demo_damage: watching Host_EndGame (+0x...) and Host_Error (+0x...)") names
both engine functions within a second of launch. To match the engine's own end or
error, write `Host_EndGame:` / `Host_Error:` with the colon, as play_through.py's
END_WAIT does (#2069).

Examples:

    python goldsrc-hooks/tools/game_probe.py --install pre --demo ktps8w1-m00cat_soul_lenn_h2 ^
        --step "waitfor Playing demo from ktps8w1-m00cat" --step "wait 8" ^
        --step "cmd ds_hud_deathmsg players" --step "wait 1" ^
        --step "expect STEAM_0:" --step "shot kill-feed"

    # A first-demo crash: start the demo at launch, as a batch without the hook DLL once did (#546),
    # with a hook DLL built elsewhere.
    python goldsrc-hooks/tools/game_probe.py --install pre --at-launch ^
        --demo ktps8w1-stealth_soul_lenn_h1 --dll <path to dodstudio_goldsrc_hooks.dll> ^
        --step "waitfor Playing demo from dstest_probe" --step "wait 20" --step "shot after"

    python goldsrc-hooks/tools/game_probe.py --check     # only the refusal checks

A demo started from the menu goes through the remote pipe, since the engine
cuts its launch command line at every '-'; `--at-launch` plays a copy named
dstest_probe.dem instead, deleted afterwards. The prefix is every test-made
demo's (docs/pr_rules.md), so one a crash left behind is plain to see.

`--quiet` turns the game's own volume and its menu music off over the pipe, before the demo starts,
and ends the run when the game doesn't confirm it: for a game the user must not hear, such as one
on a hidden desktop. `+volume 0` on the launch line doesn't hold, since config.cfg sets it again.
The sound is off about four seconds in; a game that isn't in front sent nothing to the speakers
before that either (measured on both builds, #2517). For a test that needs no sound at all,
`--launch-args=-nosound` keeps it off from the start. Never record with it: HLAE crashes the game
as a recording starts (AfxHookGoldSrc.dll+0x11d86, both builds), so `shot` and `clip` steps do too.
A game that quits by itself saves its volume in config.cfg: once it has gone, the probe puts those
two lines back as they were before the launch, and the report says so. The run's folder keeps a
copy of the file from before the launch.

The report (report.md + report.json) and screenshots go to
<test folder>/game-probe/<timestamp>/, where the test folder is
the DS_TEST_OUT environment variable, else the system temp
folder's dodstudio-tests. The game gets <that folder>\dod-studio as the hook's
data folder (DOD_STUDIO_DATA_DIR: its log, players table, analyzer cache,
window layout and Studio's settings it reads), so a probe never reads or
writes the user's own (an open Studio asked for a demo's highlights still saves
them in its own cache); `--owner-data`, or DOD_STUDIO_DATA_DIR already set
to a full path, keeps that (#2038). Exit code 0 when every expect passed and the
game neither crashed nor exited early; 1 otherwise; 2 when it refused to run.
Needs Pillow for screenshots.
"""

import argparse
import threading
import ctypes
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from datetime import datetime
from pathlib import Path, PureWindowsPath

# The probe drives the game through Win32 and only runs on Windows; these are
# kept behind the check so its unit tests import on CI's Linux runner (#1780).
WINDOWS = os.name == "nt"
if WINDOWS:
    import winreg
    from ctypes import wintypes


STEAM = Path(r"C:\Program Files (x86)\Steam\steamapps\common")
INSTALLS = {
    "pre": STEAM / "Half-Life - PRE-Anniversary for Movies",
    "post": STEAM / "Half-Life - POST-Anniversary for Movies",
}
APPDATA = Path(os.environ.get("APPDATA", "")) / "dod-studio"
# Names the one Steam account in-game tests may run on. Kept out of the repo
# on purpose: which account runs hooked sessions is nobody else's business.
ACCOUNT_FILE = APPDATA / "game_probe.json"
REPO = Path(__file__).resolve().parents[2]


class Refused(Exception):
    pass


# ── Refusal checks ───────────────────────────────────────────────────────────

def steam_account_id():
    """Steam's signed-in account id, 0 when nobody is, None when Steam never ran."""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Valve\Steam\ActiveProcess") as key:
            value, _ = winreg.QueryValueEx(key, "ActiveUser")
            return int(value)
    except OSError:
        return None


def allowed_account():
    """(account id, label) from the local account file; refuses without it."""
    try:
        data = json.loads(ACCOUNT_FILE.read_text(encoding="utf-8"))
        account = int(data["allowed_steam_account_id"])
    except (OSError, ValueError, KeyError, TypeError):
        raise Refused(
            f"no allowed test account: create {ACCOUNT_FILE} with "
            '{"allowed_steam_account_id": <id>, "label": "<name>"}'
        ) from None
    if account <= 0:
        raise Refused(f"{ACCOUNT_FILE}: allowed_steam_account_id must be a positive account id")
    return account, str(data.get("label") or "the allowed test account")


def check_account():
    """Refuses unless Steam is signed into the allowed account. Returns its label."""
    allowed, label = allowed_account()
    account = steam_account_id()
    if account != allowed:
        who = {None: "Steam has never run", 0: "nobody is signed into Steam"}.get(
            account, "another Steam account is signed in"
        )
        raise Refused(f"in-game tests run only on {label}; {who}")
    return label


def pids_named(name):
    out = subprocess.run(
        ["tasklist", "/FI", f"IMAGENAME eq {name}", "/FO", "CSV", "/NH"],
        capture_output=True, text=True,
    ).stdout
    return {int(line.split('","')[1]) for line in out.splitlines() if line.startswith('"')}


def settings():
    try:
        return json.loads((APPDATA / "settings.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def resolve_paths(args):
    install = INSTALLS[args.install]
    hl = install / "hl.exe"
    s = settings()
    hlae = Path(args.hlae or s.get("hlae_path") or "")
    dll = Path(args.dll or s.get("goldsrc_hooks_dll_path") or
               REPO / "target/i686-pc-windows-msvc/release/dodstudio_goldsrc_hooks.dll")
    for label, path in (("hl.exe", hl), ("HLAE", hlae), ("hook DLL", dll)):
        if not path.is_file():
            raise Refused(f"{label} not found: {path}")
    afx = hlae.parent / "AfxHookGoldSrc.dll"
    if not afx.is_file():
        raise Refused(f"AfxHookGoldSrc.dll not found beside HLAE: {afx}")
    return install, hl, hlae, afx, dll


def preflight(args):
    # Off Windows the module still imports (for its unit tests), so refuse here
    # rather than fail later on a name the Windows-only setup never made.
    if not WINDOWS:
        raise Refused("game_probe drives the game through Win32 and only runs on Windows")
    if args.quiet and args.at_launch:
        raise Refused("--quiet can't go with --at-launch: that demo starts before the sound can be turned off")
    args.account_label = check_account()
    if pids_named("hl.exe"):
        raise Refused("hl.exe is already running; the probe never touches a game it didn't start")
    return resolve_paths(args)


# ── Logs ─────────────────────────────────────────────────────────────────────

class Tail:
    """Reads what a log gained since the probe started."""

    def __init__(self, path):
        self.path = path
        self.start = path.stat().st_size if path.exists() else 0

    def text(self):
        if not self.path.exists():
            return ""
        with open(self.path, "rb") as f:
            size = f.seek(0, 2)
            f.seek(self.start if size >= self.start else 0)
            return f.read().decode("utf-8", "replace")


def hook_data_dir(env=os.environ):
    """The hook's data folder, as `goldsrc-hooks/src/data_folder.rs` resolves it:
    `DOD_STUDIO_DATA_DIR` when it is a full Windows path (#1923), else
    %APPDATA%\\dod-studio."""
    passed = env.get("DOD_STUDIO_DATA_DIR")
    if passed and PureWindowsPath(passed).is_absolute():
        return Path(passed)
    return APPDATA


def missing_hook_log(path, gained, owner_data):
    """What to say when the game wrote nothing to the hook log at `path` (`gained`:
    what the log got during the run), so its lines and crashes went unread, or None
    when it did. A hook DLL from before #1923
    ignores DOD_STUDIO_DATA_DIR and logs in %APPDATA% as before."""
    if gained:
        return None
    older = "" if owner_data else ("; a hook DLL from before #1923 logs elsewhere: pass --owner-data"
                                   " or set DOD_STUDIO_LOG_DIR")
    return f"the game wrote no hook log at {path}, so no crash or hook line was seen{older}"


def hook_log_path(env=os.environ):
    """The hook's log for today, for a game launched with `env`. `DOD_STUDIO_LOG_DIR`
    moves it (and the hang reporter's dumps) out of the user's own logs folder, as
    `goldsrc-hooks/src/debug.rs` does, so a test run's output stays in its test folder.
    Without it the log is in the hook's data folder (`hook_data_dir`)."""
    redirected = env.get("DOD_STUDIO_LOG_DIR")
    folder = Path(redirected) if redirected else hook_data_dir(env) / "logs"
    return folder / f"dodstudio_goldsrc_hooks_{datetime.now():%Y%m%d}.log"


def game_env(out, *, owner_data, env=os.environ):
    """The environment the game is launched with: `env`, plus SteamAppId (without it
    the game fails Steam's authentication at start-up, as Studio's launch knows) and,
    unless `owner_data` is set or `env` already names a full path, `DOD_STUDIO_DATA_DIR`
    as `<out>\\dod-studio`, so the hook's files go to the run's folder rather than the
    user's (#2038). `out` is the run's absolute output folder."""
    game = {**env, "SteamAppId": "30"}
    if owner_data:
        return game
    inherited = env.get("DOD_STUDIO_DATA_DIR")
    if inherited and PureWindowsPath(inherited).is_absolute():
        return game
    game["DOD_STUDIO_DATA_DIR"] = str(Path(out) / "dod-studio")
    if inherited:
        # The hook refuses a relative value and falls back to %APPDATA%, the user's folder.
        print(f"DOD_STUDIO_DATA_DIR={inherited} is not a full path, so the hook would use the user's "
              f"own folder: using {game['DOD_STUDIO_DATA_DIR']} instead")
    return game


# ── The game ─────────────────────────────────────────────────────────────────

def play_command(play, demo):
    """`playdemo "<demo>"`: quoted, because the console splits an unquoted name at
    every space (a `../Half-Life - POST.../x` path played nothing, #1671)."""
    return f'{play} "{demo}"'


def send_commands(pid, commands, timeout=30):
    """Writes console commands to the hook's remote pipe, retrying while the
    game is still starting (the pipe opens once the engine is ready)."""
    name = rf"\\.\pipe\dodstudio-hl-{pid}"
    deadline = time.time() + timeout
    while True:
        try:
            with open(name, "wb", buffering=0) as pipe:
                pipe.write(("\n".join(commands) + "\n").encode("utf-8"))
            return None
        except OSError as e:
            if time.time() > deadline:
                return f"could not open {name}: {e}"
            time.sleep(0.5)


# The game's sounds and its menu music, off, then asked for: the console answers `"volume" is "0"`.
QUIET = ["volume 0", "MP3Volume 0", "volume", "MP3Volume"]
QUIET_ANSWERS = [re.compile(rf'"{name}" is "([^"]*)"', re.IGNORECASE) for name in ("volume", "mp3volume")]


def is_quiet(console_text):
    """Whether the game's last two answers for each volume are both 0: it held for a second."""
    for answer in QUIET_ANSWERS:
        last = answer.findall(console_text)[-2:]
        if len(last) < 2 or not all(re.fullmatch(r"0(\.0*)?", value) for value in last):
            return False
    return True


# The run folder's copy of config.cfg from before a quiet run.
CONFIG_COPY = "config-before.cfg"
VOLUME_LINE = re.compile(rb"^[ \t]*(volume|mp3volume)[ \t][^\r\n]*(?:\r?\n|\Z)", re.IGNORECASE | re.MULTILINE)


def with_volumes_of(before, after):
    """The config.cfg `after`, with the volume lines it had `before`: one that is new goes,
    one that is missing comes back at the end. Everything else stays as the game saved it,
    line ends included."""
    old = {m[1].lower(): m[0].rstrip(b"\r\n") for m in VOLUME_LINE.finditer(before)}

    def as_before(match):
        line = old.pop(match[1].lower(), None)
        return b"" if line is None else line + match[0][len(match[0].rstrip(b"\r\n")):]

    text = VOLUME_LINE.sub(as_before, after)
    if old and text and not text.endswith(b"\n"):
        text += b"\r\n"
    return text + b"".join(line + b"\r\n" for line in old.values())


def put_volumes_back(config, before):
    """Undoes what a quiet game that quit by itself saved in `config`, whose bytes were
    `before` (none when there was no file). Written beside it first, so the file is never
    half there. Returns a line for the report, or None when there was nothing to undo."""
    # The file itself where config.cfg is a link: a link must stay one.
    config = config.resolve()
    beside = config.with_name(config.name + ".probe")
    try:
        after = config.read_bytes() if config.is_file() else before
        restored = with_volumes_of(before, after)
        if after == before or restored == after:
            return None
        try:
            beside.write_bytes(restored)
            os.replace(beside, config)
        finally:
            beside.unlink(missing_ok=True)
    except OSError as why:
        return f"the game's volume is off in {config.name} and could not be put back: {why}; the run's folder has the file from before as {CONFIG_COPY}"
    return f"the game saved its volume as off; put back in {config.name} (the file from before: {CONFIG_COPY} in the run's folder)"


def silence(pid, console, timeout=60, clock=time.time, sleep=time.sleep):
    """Turns the game's own volume off and waits until its console confirms it. Sent
    again every second: config.cfg, which sets the volume too, may still be to come.
    Returns an error or None."""
    err = send_commands(pid, QUIET, timeout=timeout)
    deadline = clock() + 15
    while err is None and clock() < deadline:
        sleep(1)
        if is_quiet(console.text()):
            return None
        err = send_commands(pid, QUIET, timeout=5)
    return f"could not turn the game's sound off: {err or 'its console never confirmed it'}"


DEMO_TIME = re.compile(r"\[demo\s+(\d+\.\d+)\]")
SPECTATING = re.compile(r"now spectating idx (\d+)")
# What `spectate` reads is logged only while this is on.
SPECTATE_NEEDS = "ds_spec_match_pov 1"


def demo_time(pid, hooklog):
    """The demo's clock now. The hook stamps its log lines with it and logs
    every pipe command, so any command asks the question; `wait` does nothing
    else."""
    if send_commands(pid, ["wait"], timeout=5):
        return None
    time.sleep(0.1)
    stamps = DEMO_TIME.findall(hooklog.text()[-4000:])
    return float(stamps[-1]) if stamps else None


def fast_forward(pid, hooklog, target, timeout):
    """Runs the demo at `host_framerate 0.05` until its clock reaches
    `target`, then back to real time. Returns an error or None."""
    err = send_commands(pid, ["host_framerate 0.05"])
    if err:
        return err
    end = time.time() + timeout
    try:
        while time.time() < end and alive(pid):
            now = demo_time(pid, hooklog)
            if now is not None and now >= target:
                return None
        return f"the demo never reached {target}s"
    finally:
        send_commands(pid, ["host_framerate 0"], timeout=5)


def wait_for_new_spectating_line(hooklog, seen_before, polls=20):
    """Waits up to about 2 s for a "now spectating" line past the first
    `seen_before`. The fix logs only when the watched player changes, so a
    camera still on the player it last logged writes nothing new: the wait
    then ends and the last line already in the log stands."""
    for _ in range(polls):
        if len(SPECTATING.findall(hooklog.text())) > seen_before:
            return
        time.sleep(0.1)


def spectate(pid, hooklog, index, tries):
    """Steps the spectator camera with +attack until the animation fix logs
    that it is in-eye on `index`. Returns an error or None.

    The animation fix logs only while `ds_spec_match_pov` is on, which is off
    by default since #1770, so this turns it on first; without it every try
    would read "last seen: none", which looks like a camera problem.

    The fix logs on a later game frame than the one the cvar lands on, so
    this waits for that line before the first step; reading the log at once
    would find nothing and step a camera already on `index` off it."""
    seen_before = len(SPECTATING.findall(hooklog.text()))
    err = send_commands(pid, [SPECTATE_NEEDS], timeout=5)
    if err:
        return f"could not set `{SPECTATE_NEEDS}`, which `spectate` needs: {err}"
    wait_for_new_spectating_line(hooklog, seen_before)
    for _ in range(tries):
        seen_now = SPECTATING.findall(hooklog.text())
        if seen_now and int(seen_now[-1]) == index:
            return None
        send_commands(pid, ["+attack"], timeout=5)
        time.sleep(0.1)
        send_commands(pid, ["-attack"], timeout=5)
        time.sleep(0.5)
    seen_now = SPECTATING.findall(hooklog.text())
    return f"never reached player {index} (last seen: {seen_now[-1] if seen_now else 'none'})"


if WINDOWS:
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)


def screenshot(pid, path, timeout=15):
    """A frame as HLAE records it, saved to `path` as a PNG.

    Records a fraction of a second with HLAE's own movie recording -- the path
    a capture batch uses, which works with the game behind other windows --
    and keeps the last frame. The engine's `snapshot` read back all black
    here, and copying the window from outside reads an OpenGL window as
    garbage."""
    try:
        from PIL import Image
    except ImportError:
        return "Pillow is not installed"
    rec = path.parent / f"_rec_{path.stem}"
    err = send_commands(pid, [f'mirv_movie_filename "{rec}"', "mirv_recordmovie_start"])
    if err:
        return err
    time.sleep(0.6)
    err = send_commands(pid, ["mirv_recordmovie_stop"])
    if err:
        return err
    deadline = time.time() + timeout
    frames = []
    while time.time() < deadline:
        frames = sorted(rec.glob("take*/**/*.bmp")) + sorted(rec.glob("take*/**/*.tga"))
        if frames:
            time.sleep(1.0)  # let the last frames finish writing
            frames = sorted(rec.glob("take*/**/*.bmp")) + sorted(rec.glob("take*/**/*.tga"))
            break
        time.sleep(0.25)
    if not frames:
        return "HLAE recorded no frames"
    try:
        Image.open(frames[-1]).convert("RGB").save(path)
    except OSError as e:
        return f"could not read {frames[-1].name}: {e}"
    import shutil
    shutil.rmtree(rec, ignore_errors=True)
    return None


def dialogs(pid):
    """The text of every message box the game has open ("Fatal Error", asserts)."""
    texts = []

    def text_of(hwnd):
        n = user32.GetWindowTextLengthW(hwnd)
        buf = ctypes.create_unicode_buffer(n + 1)
        user32.GetWindowTextW(hwnd, buf, n + 1)
        return buf.value

    def child(hwnd, parts):
        t = text_of(hwnd)
        if t and t not in ("OK", "Cancel", "&Abort", "&Retry", "&Ignore"):
            parts.append(t)
        return True

    def top(hwnd, _):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        cls = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(hwnd, cls, 64)
        if owner.value == pid and cls.value == "#32770" and user32.IsWindowVisible(hwnd):
            parts = [text_of(hwnd)]
            cb = WNDENUMPROC(lambda h, _: child(h, parts))
            user32.EnumChildWindows(hwnd, cb, 0)
            texts.append(": ".join(p for p in parts if p))
        return True

    user32.EnumWindows(WNDENUMPROC(top), 0)
    return texts


def game_hwnd(pid):
    best = None

    def cb(hwnd, _):
        nonlocal best
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            rect = wintypes.RECT()
            user32.GetClientRect(hwnd, ctypes.byref(rect))
            if best is None or rect.right * rect.bottom > best[0]:
                best = (rect.right * rect.bottom, hwnd)
        return True

    user32.EnumWindows(WNDENUMPROC(cb), 0)
    return best[1] if best else None


def focus_window(pid):
    """Brings the game's window to the front. Only the game's own window, and
    only on request: the 25th Anniversary build draws nothing into its frames
    while it's in the background."""
    hwnd = game_hwnd(pid)
    if not hwnd:
        return "no visible window"
    # Already in front: no Alt press, which the game would see. In a POV demo
    # an Alt press opens the console without the hook's fix (#894).
    if user32.GetForegroundWindow() == hwnd:
        return "foreground"
    # Windows only hands the foreground to the process that has input; a
    # synthetic Alt press satisfies that rule (the usual workaround).
    user32.keybd_event(0x12, 0, 0, 0)
    user32.SetForegroundWindow(hwnd)
    user32.keybd_event(0x12, 0, 2, 0)
    time.sleep(0.5)
    fg = user32.GetForegroundWindow()
    return "foreground" if fg == hwnd else f"not foreground (the foreground window is {fg:#x})"


# Virtual-key codes for the `key` step. Letters and digits map to themselves.
KEYS = {"esc": 0x1B, "enter": 0x0D, "tab": 0x09, "space": 0x20, "backquote": 0xC0,
        "backspace": 0x08, "up": 0x26, "down": 0x28, "left": 0x25, "right": 0x27,
        "alt": 0x12,
        **{f"f{n}": 0x6F + n for n in range(1, 13)}}


# Closes the console window before a grab. A menu the console came up with
# stays: no engine command closes only that, and `toggleconsole` closes
# neither reliably when sent from here.
CLOSE_CONSOLE = ["hideconsole"]


def press_key(pid, name, focus=True):
    """Presses one key in the game's window. The key goes wherever the
    foreground is, so this refuses unless that is the game's own window.
    Without `focus` it skips the focus call (and its synthetic Alt) and only
    checks the game is already in front."""
    name = name.strip().lower()
    vk = KEYS.get(name) or (ord(name.upper()) if len(name) == 1 and name.isalnum() else None)
    if vk is None:
        return f"unknown key {name!r}"
    if focus:
        state = focus_window(pid)
    else:
        fg = user32.GetForegroundWindow()
        state = "foreground" if fg == game_hwnd(pid) else f"not foreground (the foreground window is {fg:#x})"
    if not state.startswith("foreground"):
        return f"not pressed: {state}"
    scan = user32.MapVirtualKeyW(vk, 0)
    # The arrow keys are extended keys: without the flag Windows reports the
    # numeric keypad's 8/2/4/6 scan codes, and the game may read those.
    extended = 1 if vk in (0x25, 0x26, 0x27, 0x28) else 0
    user32.keybd_event(vk, scan, extended, 0)
    time.sleep(0.05)
    user32.keybd_event(vk, scan, extended | 2, 0)
    return None


def click(pid, x, y, count=1):
    """Left-clicks at client-area point (x, y) of the game's window, the
    same pixels a `grab` image has. Refuses unless the game is in front, and
    unless the point is inside its window."""
    state = focus_window(pid)
    if not state.startswith("foreground"):
        return f"not clicked: {state}"
    hwnd = game_hwnd(pid)
    rect = wintypes.RECT()
    user32.GetClientRect(hwnd, ctypes.byref(rect))
    if not (0 <= x < rect.right and 0 <= y < rect.bottom):
        return f"({x}, {y}) is outside the {rect.right}x{rect.bottom} window"
    point = wintypes.POINT(x, y)
    user32.ClientToScreen(hwnd, ctypes.byref(point))
    user32.SetCursorPos(point.x, point.y)
    time.sleep(0.1)
    for _ in range(count):
        user32.mouse_event(0x0002, 0, 0, 0, 0)  # left down
        time.sleep(0.05)
        user32.mouse_event(0x0004, 0, 0, 0, 0)  # left up
        time.sleep(0.08)
    return None


def raw_click(pid, x, y, count=1):
    """Left-clicks at client-area point (x, y) without touching the focus:
    no SetForegroundWindow and no synthetic Alt, which `click` sends and which
    can use up whatever a user's first click runs into (#788). The pointer
    travels there as real motion, in steps, the way a hand moves it."""
    hwnd = game_hwnd(pid)
    if not hwnd:
        return "no visible window"
    point = wintypes.POINT(x, y)
    user32.ClientToScreen(hwnd, ctypes.byref(point))
    # Absolute coordinates over the whole virtual desktop, 0..65535.
    vx, vy = user32.GetSystemMetrics(76), user32.GetSystemMetrics(77)
    vw, vh = user32.GetSystemMetrics(78), user32.GetSystemMetrics(79)

    def to_abs(px, py):
        return ((px - vx) * 65535 // max(vw - 1, 1), (py - vy) * 65535 // max(vh - 1, 1))

    start = wintypes.POINT()
    user32.GetCursorPos(ctypes.byref(start))
    flags = 0x0001 | 0x8000 | 0x4000  # MOVE | ABSOLUTE | VIRTUALDESK
    steps = 10
    for i in range(1, steps + 1):
        ax, ay = to_abs(start.x + (point.x - start.x) * i // steps,
                        start.y + (point.y - start.y) * i // steps)
        user32.mouse_event(flags, ax, ay, 0, 0)
        time.sleep(0.02)
    time.sleep(0.1)
    for _ in range(count):
        user32.mouse_event(0x0002, 0, 0, 0, 0)  # left down
        # A hand holds the button ~0.1 s: long enough for the game to act on
        # the press (a double-click loads a demo on it) before the release.
        time.sleep(0.12)
        user32.mouse_event(0x0004, 0, 0, 0, 0)  # left up
        time.sleep(0.08)
    return None


def unfocus():
    """Hands the foreground to the taskbar, so the game is no longer in front."""
    tray = user32.FindWindowW("Shell_TrayWnd", None)
    if not tray:
        return "no taskbar window"
    user32.keybd_event(0x12, 0, 0, 0)
    user32.SetForegroundWindow(tray)
    user32.keybd_event(0x12, 0, 2, 0)
    time.sleep(0.5)
    fg = user32.GetForegroundWindow()
    return "taskbar in front" if fg == tray else f"the foreground window is {fg:#x}"


def move_cursor(pid, x, y):
    """Puts the mouse over a point in the game window (hover, for tooltips)."""
    state = focus_window(pid)
    if not state.startswith("foreground"):
        return f"not moved: {state}"
    hwnd = game_hwnd(pid)
    point = wintypes.POINT(x, y)
    user32.ClientToScreen(hwnd, ctypes.byref(point))
    user32.SetCursorPos(point.x - 3, point.y - 3)
    # Real motion, in small steps: SetCursorPos alone does not count as the
    # mouse moving for every input path.
    for _ in range(3):
        time.sleep(0.03)
        user32.mouse_event(0x0001, 1, 1, 0, 0)  # MOUSEEVENTF_MOVE
    return None


def drag(pid, x1, y1, x2, y2):
    """Presses the left button at (x1, y1) and releases it at (x2, y2), in
    steps, so vgui2 sees the cursor move while the button is down."""
    state = focus_window(pid)
    if not state.startswith("foreground"):
        return f"not dragged: {state}"
    hwnd = game_hwnd(pid)
    rect = wintypes.RECT()
    user32.GetClientRect(hwnd, ctypes.byref(rect))
    for x, y in ((x1, y1), (x2, y2)):
        if not (0 <= x < rect.right and 0 <= y < rect.bottom):
            return f"({x}, {y}) is outside the {rect.right}x{rect.bottom} window"

    def move(x, y):
        point = wintypes.POINT(x, y)
        user32.ClientToScreen(hwnd, ctypes.byref(point))
        user32.SetCursorPos(point.x, point.y)

    move(x1, y1)
    time.sleep(0.1)
    user32.mouse_event(0x0002, 0, 0, 0, 0)  # left down
    steps = 20
    for i in range(1, steps + 1):
        time.sleep(0.02)
        move(x1 + (x2 - x1) * i // steps, y1 + (y2 - y1) * i // steps)
    time.sleep(0.1)
    user32.mouse_event(0x0004, 0, 0, 0, 0)  # left up
    return None


def record_clip(pid, folder, seconds, fps, hooklog=None):
    """Records `seconds` of HLAE frames at `fps` into `folder/` (PNGs) and
    writes `folder.png`, a contact sheet of up to 24 evenly spaced frames, for
    checking an animation rather than one instant.

    The seconds are demo seconds when a demo is playing: a recording runs as
    fast as frames can be written, which on a quick machine is several times
    real time, so a wall-clock wait records far more than was asked for."""
    try:
        from PIL import Image
    except ImportError:
        return "Pillow is not installed"
    import shutil
    rec = folder.parent / f"_rec_{folder.name}"
    err = send_commands(pid, [f"mirv_movie_fps {fps}", f'mirv_movie_filename "{rec}"', "mirv_recordmovie_start"])
    if err:
        return err
    started = demo_time(pid, hooklog) if hooklog else None
    if started is None:
        time.sleep(seconds)
    else:
        give_up = time.time() + seconds * 4 + 10
        while time.time() < give_up and alive(pid):
            now = demo_time(pid, hooklog)
            if now is not None and now - started >= seconds:
                break
    err = send_commands(pid, ["mirv_recordmovie_stop", "mirv_movie_fps 30"])
    if err:
        return err
    time.sleep(1.5)
    frames = sorted(rec.glob("take*/**/*.bmp")) + sorted(rec.glob("take*/**/*.tga"))
    if not frames:
        return "HLAE recorded no frames"
    folder.mkdir(parents=True, exist_ok=True)
    images = []
    for i, f in enumerate(frames):
        try:
            im = Image.open(f).convert("RGB")
        except OSError:
            continue
        im.save(folder / f"{i:04d}.png")
        images.append(im)
    shutil.rmtree(rec, ignore_errors=True)
    if not images:
        return "no readable frames"
    picks = images if len(images) <= 24 else [images[int(i * (len(images) - 1) / 23)] for i in range(24)]
    w, h = picks[0].size
    tw = 320
    th = int(h * tw / w)
    cols = 6
    rows = (len(picks) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * tw, rows * th), (40, 40, 40))
    for i, im in enumerate(picks):
        sheet.paste(im.resize((tw, th)), ((i % cols) * tw, (i // cols) * th))
    sheet.save(folder.parent / f"{folder.name}.png")
    return None


def screen_grab(pid, path):
    """A capture of the game window's client area as it is on screen. Unlike
    `shot`, this includes the VGUI panels HLAE leaves out of its frames, and
    it needs the window in front (`focus` first)."""
    try:
        from PIL import ImageGrab
    except ImportError:
        return "Pillow is not installed"
    hwnd = game_hwnd(pid)
    if not hwnd:
        return "no visible window"
    if user32.GetForegroundWindow() != hwnd:
        return "the game window is not in front (use focus first)"
    rect = wintypes.RECT()
    user32.GetClientRect(hwnd, ctypes.byref(rect))
    origin = wintypes.POINT(0, 0)
    user32.ClientToScreen(hwnd, ctypes.byref(origin))
    box = (origin.x, origin.y, origin.x + rect.right, origin.y + rect.bottom)
    ImageGrab.grab(bbox=box).save(path)
    return None


def window_state(pid):
    """The game's biggest window: size, minimised, foreground. For telling a
    black capture from a game that isn't drawing."""
    best = None

    def cb(hwnd, _):
        nonlocal best
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            rect = wintypes.RECT()
            user32.GetClientRect(hwnd, ctypes.byref(rect))
            area = rect.right * rect.bottom
            if best is None or area > best[0]:
                best = (area, hwnd, rect.right, rect.bottom)
        return True

    user32.EnumWindows(WNDENUMPROC(cb), 0)
    if best is None:
        return "no visible window"
    _, hwnd, w, h = best
    return (f"{w}x{h}, minimised={bool(user32.IsIconic(hwnd))}, "
            f"foreground={user32.GetForegroundWindow() == hwnd}, {mouse_capture(hwnd)}")


if WINDOWS:
    class GUITHREADINFO(ctypes.Structure):
        _fields_ = [("cbSize", wintypes.DWORD), ("flags", wintypes.DWORD),
                    ("hwndActive", wintypes.HWND), ("hwndFocus", wintypes.HWND),
                    ("hwndCapture", wintypes.HWND), ("hwndMenuOwner", wintypes.HWND),
                    ("hwndMoveSize", wintypes.HWND), ("hwndCaret", wintypes.HWND),
                    ("rcCaret", wintypes.RECT)]


def mouse_capture(hwnd):
    """Which window of the game's thread holds the Win32 mouse capture
    (SetCapture), if any: while one does, a click anywhere on the screen goes
    to the game (#788). Also the cursor clip, when it's narrower than the screen."""
    info = GUITHREADINFO(cbSize=ctypes.sizeof(GUITHREADINFO))
    tid = user32.GetWindowThreadProcessId(hwnd, None)
    if not user32.GetGUIThreadInfo(tid, ctypes.byref(info)):
        return "capture=?"
    cap = info.hwndCapture or 0
    who = "none" if not cap else ("game window" if cap == hwnd else f"{cap:#x}")
    clip = wintypes.RECT()
    user32.GetClipCursor(ctypes.byref(clip))
    vw, vh = user32.GetSystemMetrics(78), user32.GetSystemMetrics(79)
    clipped = not (clip.left <= user32.GetSystemMetrics(76) and clip.right - clip.left >= vw
                   and clip.bottom - clip.top >= vh)
    return (f"capture={who}" + (f", clip=({clip.left},{clip.top})-({clip.right},{clip.bottom})"
                                if clipped else ""))


def alive(pid):
    return pid in pids_named("hl.exe")


def find_new_hl(before, timeout=45):
    deadline = time.time() + timeout
    while time.time() < deadline:
        new = pids_named("hl.exe") - before
        if new:
            return min(new)
        time.sleep(0.5)
    return None


def default_test_out():
    # Outside the repo so a probe's screenshots never land in a checkout.
    env = os.environ.get("DS_TEST_OUT")
    return (Path(env) if env else Path(tempfile.gettempdir()) / "dodstudio-tests").resolve()


# ── Run ──────────────────────────────────────────────────────────────────────

def run(args):
    install, hl, hlae, afx, dll = preflight(args)
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    # Absolute: the game resolves mirv_movie_filename against its own folder, Python against its cwd.
    out = Path(args.out or default_test_out() / "game-probe" / stamp).resolve()
    out.mkdir(parents=True, exist_ok=True)

    console = Tail(install / "qconsole.log")
    env = game_env(out, owner_data=args.owner_data)
    hooklog = Tail(hook_log_path(env))
    # The same line Studio builds (native::patch::types::build_hlae_process).
    mode = "-full" if args.fullscreen else "-windowed"
    game_cmd = (f"-game {args.game} -insecure {mode} -w {args.width} -h {args.height} "
                "-afxForceAlpha8 1 -condebug"
                + (" -addons" if args.addons else "")
                + (" -demoedit" if args.demoedit else "")
                + (f" {args.launch_args}" if args.launch_args else ""))
    probe_copy = None
    if args.demo and args.at_launch:
        # `+playdemo` at launch, as a batch without the hook DLL starts its primer: the demo
        # loads during engine start-up, not from the menu. The engine cuts its
        # command line at '-', so a copy with a safe name is played instead.
        source = install / args.game / f"{args.demo}.dem"
        if not source.is_file():
            raise Refused(f"demo not found: {source}")
        probe_copy = install / args.game / "dstest_probe.dem"
        # The copy is deleted after the run, so it can't be the demo asked for.
        if probe_copy.exists() and probe_copy.samefile(source):
            raise Refused(f"{source.name} is the name --at-launch gives its own copy; rename that demo first")
        game_cmd += f" +{args.play} dstest_probe"
    config = install / args.game / "config.cfg"
    config_before = None
    if args.quiet:
        config_before = config.read_bytes() if config.is_file() else b""
        (out / CONFIG_COPY).write_bytes(config_before)
    before = pids_named("hl.exe")
    # Checked again at the last moment: the account can change while a run is set up.
    check_account()
    # SteamAppId (in `env`) and HLAE's own folder as the working directory, as
    # Studio does: without them the game fails Steam's authentication at start-up.
    try:
        # Made only now, so a run refused above leaves no copy in the game's folder.
        if probe_copy:
            import shutil
            shutil.copyfile(source, probe_copy)
        launcher = subprocess.Popen([
            str(hlae), "-customLoader", "-noGui", "-autoStart",
            "-hookDllPath", str(afx), "-hookDllPath", str(dll),
            "-programPath", str(hl), "-cmdLine", game_cmd,
        ], cwd=str(hlae.parent), env=env)
    except BaseException:  # Ctrl+C while it copies too
        if probe_copy:
            probe_copy.unlink(missing_ok=True)
        raise
    report = {
        "started": stamp, "install": args.install, "demo": args.demo, "dll": str(dll),
        "account": args.account_label, "steps": [], "shots": [],
        "data_dir": str(hook_data_dir(env)),
    }
    pid = None
    try:
        pid = find_new_hl(before)
        report["pid"] = pid
        if pid is None:
            report["error"] = "hl.exe never started"
            return report, out
        events = []
        launched_at = time.time()

        def seen(rx):
            return bool(rx.search(console.text()) or rx.search(hooklog.text())
                        or rx.search("\n".join(events)))

        if args.quiet:
            err = silence(pid, console)
            if err:
                report["error"] = err
                return report, out
            report["quiet"] = True
        if args.demo and not args.at_launch:
            # Through the pipe, not `+playdemo` on the command line: the engine
            # splits its command line at every '-', which cuts most demo names.
            err = send_commands(pid, [play_command(args.play, args.demo)], timeout=60)
            if err:
                report["error"] = f"could not start the demo: {err}"
                return report, out
        for step in args.step:
            kind, _, rest = step.partition(" ")
            result = {"step": step, "at_s": round(time.time() - launched_at, 1)}
            if kind == "expect_exit":
                end = time.time() + float(rest or 10)
                while time.time() < end and alive(pid):
                    time.sleep(0.25)
                result["ok"] = not alive(pid)
                report["expected_exit"] = result["ok"]
                report["steps"].append(result)
                continue
            if report.get("expected_exit") and kind in ("expect", "expect_not"):
                # Checks of the logs still work after the game has gone.
                time.sleep(0.5)
                hit = seen(re.compile(rest))
                result["ok"] = hit if kind == "expect" else not hit
                report["steps"].append(result)
                continue
            if not alive(pid):
                result["ok"] = False
                result["note"] = "game had already exited"
                report["steps"].append(result)
                break
            boxes = dialogs(pid)
            if boxes:
                result["ok"] = False
                result["note"] = "message box open: " + " | ".join(boxes)
                report["steps"].append(result)
                break
            if kind == "wait":
                end = time.time() + float(rest)
                while time.time() < end and alive(pid):
                    time.sleep(0.25)
                result["ok"] = alive(pid)
            elif kind == "waitfor":
                pattern, _, secs = rest.rpartition(" ")
                if not pattern or not re.fullmatch(r"\d+(\.\d+)?", secs):
                    pattern, secs = rest, "60"
                end = time.time() + float(secs)
                rx = re.compile(pattern)
                while time.time() < end and alive(pid):
                    if seen(rx):
                        result["ok"] = True
                        break
                    time.sleep(0.5)
                else:
                    result["ok"] = False
            elif kind == "ffwd":
                parts = rest.split()
                err = fast_forward(pid, hooklog, float(parts[0]),
                                   float(parts[1]) if len(parts) > 1 else 300)
                result["ok"] = err is None
                if err:
                    result["note"] = err
            elif kind == "spectate":
                parts = rest.split()
                err = spectate(pid, hooklog, int(parts[0]),
                               int(parts[1]) if len(parts) > 1 else 40)
                result["ok"] = err is None
                if err:
                    result["note"] = err
            elif kind == "clip":
                parts = rest.split()
                name = parts[0] if parts else "clip"
                seconds = float(parts[1]) if len(parts) > 1 else 2.0
                fps = int(parts[2]) if len(parts) > 2 else 30
                err = record_clip(pid, out / name, seconds, fps, hooklog)
                result["ok"] = err is None
                result["note"] = err or str(out / f"{name}.png")
                if err is None:
                    report["shots"].append(str(out / f"{name}.png"))
            elif kind == "grab":
                name, _, keep = rest.partition(" ")
                path = out / f"{name}.png"
                # A console left open by a stray key would cover what the
                # grab is for (#894); `--keep-console` or `keep` grabs it as it is.
                keep = args.keep_console or keep.strip() == "keep"
                # A short timeout: with no pipe (GOLDSRC_HOOKS_REMOTE=0) the
                # grab goes ahead after 5 s instead of the default 30.
                if not keep and not send_commands(pid, CLOSE_CONSOLE, timeout=5):
                    time.sleep(0.3)
                result["note"] = screen_grab(pid, path)
                result["ok"] = result["note"] is None
                if result["note"] is None:
                    result["note"] = str(path)
                    report["shots"].append(str(path))
            elif kind == "focus":
                result["note"] = focus_window(pid)
                result["ok"] = result["note"].startswith("foreground")
            elif kind == "click":
                parts = rest.split()
                err = click(pid, int(parts[0]), int(parts[1]),
                            int(parts[2]) if len(parts) > 2 else 1)
                result["ok"] = err is None
                if err:
                    result["note"] = err
            elif kind == "rawclick":
                parts = rest.split()
                err = raw_click(pid, int(parts[0]), int(parts[1]),
                                int(parts[2]) if len(parts) > 2 else 1)
                result["ok"] = err is None
                result["note"] = err or window_state(pid)
            elif kind == "unfocus":
                result["note"] = unfocus()
                result["ok"] = result["note"] == "taskbar in front"
            elif kind == "move":
                x, y = (int(v) for v in rest.split())
                err = move_cursor(pid, x, y)
                result["ok"] = err is None
                if err:
                    result["note"] = err
            elif kind == "drag":
                x1, y1, x2, y2 = (int(v) for v in rest.split())
                err = drag(pid, x1, y1, x2, y2)
                result["ok"] = err is None
                if err:
                    result["note"] = err
            elif kind in ("key", "rawkey"):
                err = press_key(pid, rest, focus=kind == "key")
                result["ok"] = err is None
                if err:
                    result["note"] = err
            elif kind == "window":
                result["note"] = window_state(pid)
                result["ok"] = True
            elif kind == "listen_events":
                name = rf"\\.\pipe\dodstudio-hl-{pid}-events"

                def read_events():
                    deadline = time.time() + 30
                    while time.time() < deadline:
                        try:
                            with open(name, "rb", buffering=0) as pipe:
                                buf = b""
                                while chunk := pipe.read(4096):
                                    buf += chunk
                                    *lines, buf = buf.split(b"\n")
                                    events.extend(l.decode("utf-8", "replace").rstrip("\r") for l in lines)
                            return
                        except OSError:
                            time.sleep(0.5)

                threading.Thread(target=read_events, daemon=True).start()
                # The hook's hello line says the connection is up.
                end = time.time() + 30
                while time.time() < end and not events:
                    time.sleep(0.25)
                result["ok"] = bool(events)
                result["note"] = events[0] if events else "no hello from the events pipe"
            elif kind == "cmd":
                err = send_commands(pid, [rest])
                result["ok"] = err is None
                if err:
                    result["note"] = err
            elif kind == "shot":
                path = out / f"{rest}.png"
                err = screenshot(pid, path)
                result["ok"] = err is None
                result["note"] = err or str(path)
                if path.exists():
                    report["shots"].append(str(path))
            elif kind in ("expect", "expect_not"):
                rx = re.compile(rest)
                hit = seen(rx)
                result["ok"] = hit if kind == "expect" else not hit
            else:
                result["ok"] = False
                result["note"] = "unknown step"
            report["steps"].append(result)
        report["events"] = events
        report["alive_at_end"] = alive(pid)
        report["dialogs"] = dialogs(pid) if report["alive_at_end"] else []
    finally:
        # Only what this run started.
        if pid and alive(pid):
            subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        if launcher.poll() is None:
            launcher.kill()
        time.sleep(1)
        if config_before is not None:
            report["volume_put_back"] = put_volumes_back(config, config_before)
        if probe_copy:
            probe_copy.unlink(missing_ok=True)
        report["console_log"] = console.text()[-20000:]
        report["hook_log"] = hooklog.text()[-20000:]
        report["no_hook_log"] = missing_hook_log(hooklog.path, report["hook_log"], args.owner_data)
        report["crashes"] = [l for l in report["hook_log"].splitlines() if "CRASH:" in l]
    return report, out


def verdict(report):
    if report.get("error"):
        return False
    steps_ok = all(s.get("ok") for s in report["steps"])
    running_as_expected = report.get("expected_exit") or report.get("alive_at_end", False)
    return steps_ok and not report["crashes"] and not report.get("dialogs") and running_as_expected


def write_report(report, out):
    ok = verdict(report)
    (out / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    lines = [
        f"# Game probe {report['started']}: {'PASS' if ok else 'FAIL'}",
        "",
        f"- install: {report['install']}, demo: {report['demo'] or '(none)'}",
        f"- hook DLL: `{report['dll']}`",
        f"- account: {report['account']}",
        f"- hl.exe pid: {report.get('pid')}, still running at the end: {report.get('alive_at_end')}",
    ]
    if report.get("error"):
        lines.append(f"- error: {report['error']}")
    if report.get("quiet"):
        lines.append("- quiet: the game's own volume was off")
    if report.get("volume_put_back"):
        lines.append(f"- {report['volume_put_back']}")
    if report.get("no_hook_log"):
        lines.append(f"- **{report['no_hook_log']}**")
    for d in report.get("dialogs", []):
        lines.append(f"- **message box open:** {d}")
    lines += ["", "## Steps", ""]
    lines += [f"- {'ok ' if s.get('ok') else 'FAIL'} [{s.get('at_s', '?')} s] `{s['step']}`" + (f" -- {s['note']}" if s.get("note") else "")
              for s in report["steps"]]
    lines += ["", "## Crashes", ""] + ([f"    {c}" for c in report["crashes"]] or ["none"])
    lines += ["", "## Hook log (tail)", "", "```", *report["hook_log"].splitlines()[-40:], "```"]
    lines += ["", "## Console log (tail)", "", "```", *report["console_log"].splitlines()[-40:], "```"]
    (out / "report.md").write_text("\n".join(lines), encoding="utf-8")
    return ok


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--install", choices=sorted(INSTALLS), default="pre")
    p.add_argument("--demo", help="demo name as the game takes it (relative to dod/, no .dem)")
    p.add_argument("--play", choices=["playdemo", "viewdemo"], default="playdemo")
    p.add_argument("--at-launch", action="store_true",
                   help="start the demo from the launch command line (as a batch without the hook DLL once did), not from the menu")
    p.add_argument("--step", action="append", default=[])
    p.add_argument("--dll", help="hook DLL (default: Studio's setting, then the repo's release build)")
    p.add_argument("--hlae", help="HLAE.exe (default: Studio's setting)")
    p.add_argument("--game", default="dod",
                   help="the -game folder beside hl.exe (default dod; a copy such as dod_movies, #402)")
    p.add_argument("--addons", action="store_true",
                   help="add -addons, so dod_addon is read (as Studio does since #412)")
    p.add_argument("--keep-console", action="store_true",
                   help="leave the console as it is before each grab (default: hideconsole first, #894)")
    p.add_argument("--demoedit", action="store_true",
                   help="add -demoedit, as Studio's launch line does")
    p.add_argument("--fullscreen", action="store_true",
                   help="-full instead of -windowed (Studio always launches windowed)")
    p.add_argument("--launch-args", default="",
                   help="appended to the game's command line as given, e.g. Studio's "
                        "-dodstudio_start_behind and +ds_capture_stay_behind 1 (#1059). One that "
                        "starts with - on its own needs an =: --launch-args=-nosound")
    p.add_argument("--quiet", action="store_true",
                   help="turn the game's own sound off before the demo starts (see above)")
    p.add_argument("--width", type=int, default=1280)
    p.add_argument("--height", type=int, default=720)
    p.add_argument("--owner-data", action="store_true",
                   help="let the hook use the user's own data folder (%%APPDATA%%\\dod-studio: their "
                        "players table, analyzer cache, settings and log) instead of <out>\\dod-studio (#2038)")
    p.add_argument("--out", help="report folder (default: $DS_TEST_OUT/game-probe/<timestamp>, else <system temp>/dodstudio-tests/game-probe/<timestamp>)")
    p.add_argument("--check", action="store_true", help="only run the refusal checks")
    args = p.parse_args()
    try:
        if args.check:
            install, hl, hlae, afx, dll = preflight(args)
            print(f"OK to run: {args.account_label} signed in, no hl.exe running, {hl}, {dll}")
            return 0
        report, out = run(args)
    except Refused as why:
        print(f"REFUSED: {why}")
        return 2
    ok = write_report(report, out)
    if report.get("no_hook_log"):
        print(f"WARNING: {report['no_hook_log']}")
    print(f"{'PASS' if ok else 'FAIL'} -- report: {out / 'report.md'}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
