r"""Keeps a hidden test game off the mouse of the desktop in use: a safety net for game tests.

    mouse_guard.py --desktop <name of the test's desktop> --log FILE [--strict]
                   [--after SECONDS] [--minutes N]

A game on a Windows desktop of its own can still lock the mouse of the desktop in use into a
box (`ClipCursor` belongs to the window station, which every desktop shares), and the lock
outlives a game that is ended or crashes. The hook DLL refuses such calls
(`goldsrc-hooks/src/other_desktop.rs`); this catches what gets past it, or an older DLL.

Start it on the desktop in use, never on the hidden one, BEFORE the game. Every 50 ms it reads
the area the mouse may move in. When a game of the test narrowed it, it frees the mouse, ends
that game, and frees the mouse again once the game has gone.

What counts as the test's:
- a game to end is an `hl.exe` with a window on the desktop named by `--desktop`, so never one
  on the user's own desktop. `Default`, where the user's programs run, is refused as a name.
- a lock is the test's when it lies inside a window such a game has, or had half a second ago.
  Any other (a game the user plays, a drawing program) is logged once and left alone.

`--strict` is for a test run while nobody is at the PC: every lock counts as the test's, and so
does a change of Windows' mouse acceleration, which is put back. It also logs every move of the
pointer, which it cannot tell from a nudged desk, so a move alone is no failure.

It ends `--after` seconds (default 60) after the last game on that desktop has gone, or after
`--minutes` (default 120). The log holds every change and, last, how many samples it took and
the longest gap between two. Exit code: 0 no game took the mouse; 1 one did; 2 it could not
tell (refused to start, or no game showed up).
"""
import argparse
import os
import sys
import time
from collections import namedtuple
from datetime import datetime
from pathlib import Path

SAMPLE_S = 0.05
LOOK_FOR_GAMES_S = 0.5
END_WAIT_MS = 5000
# A window's edge and a lock made from it can differ by a rounded pixel under display scaling.
SLACK_PX = 2
GAME = "hl.exe"
# Where the user's own programs run, and Windows' sign-in and permission screens.
NOT_A_TEST_DESKTOP = {"default", "winlogon", "screen-saver"}
OK, TOOK_THE_MOUSE, CANNOT_TELL = 0, 1, 2

Rect = namedtuple("Rect", "left top right bottom")
GameWindow = namedtuple("GameWindow", "pid rect")


class Refused(Exception):
    pass


# ── Decisions (pure) ─────────────────────────────────────────────────────────

def narrows(clip, screen):
    """Whether `clip` keeps the mouse off some part of the whole desktop `screen`."""
    return (clip.left > screen.left or clip.top > screen.top
            or clip.right < screen.right or clip.bottom < screen.bottom)


def inside(clip, window, slack=SLACK_PX):
    """Whether `clip` lies in `window`: a game confines the mouse to its own window or less."""
    return (clip.left >= window.left - slack and clip.top >= window.top - slack
            and clip.right <= window.right + slack and clip.bottom <= window.bottom + slack)


def refuse_desktop(name, own):
    """Why the desktop `name` can't be the test's, or None. `own` is the guard's desktop."""
    if not name.strip():
        return "no desktop named"
    if name.casefold() in NOT_A_TEST_DESKTOP:
        return f'"{name}" is not a test\'s desktop: the games on it may be the user\'s'
    if name.casefold() == own.casefold():
        return f'the guard itself runs on "{name}": start it on the desktop in use'
    return None


# ── The watch ────────────────────────────────────────────────────────────────

class Guard:
    """One watch. `system` is what it reads and does (`Windows`, or a test's stand-in);
    `log` takes one line."""

    def __init__(self, system, log, strict=False):
        self.system = system
        self.log = log
        self.strict = strict
        self.games = []
        self.games_before = []
        self.game_seen = False
        self.locks = 0
        self.setting_changes = 0
        self.pointer_moves = 0
        self.clip = system.clip()
        self.mouse = system.mouse_settings()
        self.pointer = system.pointer()
        self.not_ours = None

    def look_for_games(self):
        """Reads which games the test has now. Returns whether there is one."""
        games = self.system.game_windows()
        for window in games:
            if window.pid not in {g.pid for g in self.games}:
                self.log(f"game {window.pid} is up, window {tuple(window.rect)}")
        for pid in {g.pid for g in self.games} - {g.pid for g in games}:
            self.log(f"game {pid} has gone")
        # The look before counts too: a game can lock the mouse and be gone before the next one.
        self.games_before, self.games = self.games, games
        self.game_seen = self.game_seen or bool(games)
        return bool(games)

    def sample(self):
        """One look at the mouse, and what follows from it."""
        clip = self.system.clip()
        if clip is None:
            return
        if clip != self.clip:
            self.log(f"the mouse area changed from {tuple(self.clip)} to {tuple(clip)}")
            self.clip = clip
        if narrows(clip, self.system.screen()):
            self.locked(clip)
        else:
            self.not_ours = None
        if self.strict:
            self.sample_strictly()

    def sample_strictly(self):
        mouse = self.system.mouse_settings()
        if mouse != self.mouse:
            self.setting_changes += 1
            self.log(f"the mouse acceleration changed from {self.mouse} to {mouse}")
            self.end_games()
            self.system.set_mouse_settings(self.mouse)
            self.log(f"the mouse acceleration is {self.system.mouse_settings()} again")
        pointer = self.system.pointer()
        if pointer != self.pointer:
            self.pointer_moves += 1
            self.log(f"the pointer moved from {self.pointer} to {pointer}")
            self.pointer = pointer

    def locked(self, clip):
        """The mouse is confined to `clip`: frees it and ends the test's games if they did it."""
        self.look_for_games()
        if not self.strict and not self.is_the_tests(clip):
            if clip != self.not_ours:
                self.log(f"{tuple(clip)} is no window of the test's: left alone")
                self.not_ours = clip
            return
        self.locks += 1
        self.free()
        self.end_games()
        # A game may have taken it again before it ended, and a dead one never lets go.
        clip = self.system.clip()
        if clip and narrows(clip, self.system.screen()):
            self.free()

    def is_the_tests(self, clip):
        return any(inside(clip, window.rect) for window in self.games + self.games_before)

    def free(self):
        self.system.free_mouse()
        self.clip = self.system.clip() or self.clip
        self.log(f"freed the mouse: its area is {tuple(self.clip)}")

    def end_games(self):
        for pid in sorted({g.pid for g in self.games}):
            self.log(f"ended game {pid}: {self.system.end_game(pid)}")

    def verdict(self):
        """(exit code, the line that says it)."""
        if self.locks or self.setting_changes:
            return TOOK_THE_MOUSE, (f"FAIL: locks of the mouse: {self.locks}, "
                                    f"changes of its settings: {self.setting_changes}")
        if not self.game_seen:
            return CANNOT_TELL, "NO GAME: none showed up on that desktop, so this proves nothing"
        moves = f"; moves of the pointer: {self.pointer_moves}" if self.strict else ""
        return OK, f"PASS: no game took the mouse{moves}"


def watch(guard, after_s, limit_s, clock=time.monotonic, sleep=time.sleep):
    """Samples until `after_s` after the last game has gone, or `limit_s` in all.
    Returns (samples, the longest gap between two in seconds)."""
    started = last = clock()
    next_look = started
    gone_at = None
    samples, longest = 0, 0.0
    while True:
        now = clock()
        if samples:
            longest = max(longest, now - last)
        last = now
        guard.sample()
        samples += 1
        if now >= next_look:
            next_look = now + LOOK_FOR_GAMES_S
            if guard.look_for_games():
                gone_at = None
            elif guard.game_seen and gone_at is None:
                gone_at = now
        if (gone_at is not None and now - gone_at >= after_s) or now - started >= limit_s:
            return samples, longest
        sleep(max(0.0, SAMPLE_S - (clock() - now)))


# ── The machine ──────────────────────────────────────────────────────────────

class Windows:
    """The mouse, and the games on the desktop called `desktop`, through Win32."""

    def __init__(self, desktop):
        import ctypes
        from ctypes import wintypes
        self.ct, self.wt, self.desktop = ctypes, wintypes, desktop
        self.user = ctypes.WinDLL("user32", use_last_error=True)
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        self.user.OpenDesktopW.restype = wintypes.HANDLE
        self.user.OpenDesktopW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        self.user.CloseDesktop.argtypes = [wintypes.HANDLE]
        self.user.GetThreadDesktop.restype = wintypes.HANDLE
        self.user.GetUserObjectInformationW.argtypes = [
            wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
        self.callback = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        self.user.EnumDesktopWindows.argtypes = [wintypes.HANDLE, self.callback, wintypes.LPARAM]
        self.kernel.OpenProcess.restype = wintypes.HANDLE
        self.kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        self.kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        self.kernel.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
        self.kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
        self.kernel.QueryFullProcessImageNameW.argtypes = [
            wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
        # Real pixels everywhere: without this Windows scales some of these answers and not others.
        self.user.SetProcessDPIAware()

    def own_desktop(self):
        """(name, whether it is the desktop in use) for the guard's own desktop."""
        handle = self.user.GetThreadDesktop(self.kernel.GetCurrentThreadId())
        needed = self.wt.DWORD()
        name = self.ct.create_unicode_buffer(256)
        in_use = self.wt.BOOL()
        if not self.user.GetUserObjectInformationW(  # UOI_NAME
                handle, 2, name, self.ct.sizeof(name), self.ct.byref(needed)):
            raise Refused("Windows does not say which desktop this runs on")
        self.user.GetUserObjectInformationW(  # UOI_IO
            handle, 6, self.ct.byref(in_use), self.ct.sizeof(in_use), self.ct.byref(needed))
        return name.value, bool(in_use.value)

    def clip(self):
        """The area the mouse may move in, or None while Windows won't say."""
        rect = self.wt.RECT()
        if not self.user.GetClipCursor(self.ct.byref(rect)):
            return None
        return Rect(rect.left, rect.top, rect.right, rect.bottom)

    def screen(self):
        left, top, width, height = (self.user.GetSystemMetrics(i) for i in (76, 77, 78, 79))
        return Rect(left, top, left + width, top + height)

    def free_mouse(self):
        self.user.ClipCursor(None)

    def pointer(self):
        """Where the pointer is, or None while Windows won't say (a locked screen)."""
        point = self.wt.POINT()
        return (point.x, point.y) if self.user.GetCursorPos(self.ct.byref(point)) else None

    def mouse_settings(self):
        values = (self.ct.c_int * 3)()
        self.user.SystemParametersInfoW(0x3, 0, values, 0)  # SPI_GETMOUSE
        return tuple(values)

    def set_mouse_settings(self, settings):
        # SPI_SETMOUSE for this session only: nothing is written to the user's profile.
        self.user.SystemParametersInfoW(0x4, 0, (self.ct.c_int * 3)(*settings), 0)

    def game_windows(self):
        """Every visible window of a game on the test's desktop. Empty while the desktop
        does not exist (yet)."""
        desktop = self.user.OpenDesktopW(self.desktop, 0, False, 0x41)  # READOBJECTS | ENUMERATE
        if not desktop:
            return []
        found = []

        def note(hwnd, _):
            pid = self.wt.DWORD()
            self.user.GetWindowThreadProcessId(self.wt.HWND(hwnd), self.ct.byref(pid))
            rect = self.wt.RECT()
            if (self.user.IsWindowVisible(self.wt.HWND(hwnd))
                    and self.user.GetWindowRect(self.wt.HWND(hwnd), self.ct.byref(rect))):
                found.append((pid.value, Rect(rect.left, rect.top, rect.right, rect.bottom)))
            return True

        try:
            self.user.EnumDesktopWindows(desktop, self.callback(note), 0)
        finally:
            self.user.CloseDesktop(desktop)
        games = {pid for pid in {pid for pid, _ in found} if self.is_game(pid)}
        return [GameWindow(pid, rect) for pid, rect in found if pid in games]

    def open_process(self, pid, access):
        return self.kernel.OpenProcess(access, False, pid)

    def image_name(self, process):
        path = self.ct.create_unicode_buffer(1024)
        size = self.wt.DWORD(len(path))
        if not self.kernel.QueryFullProcessImageNameW(process, 0, path, self.ct.byref(size)):
            return ""
        return path.value.rsplit("\\", 1)[-1].lower()

    def is_game(self, pid):
        process = self.open_process(pid, 0x1000)  # QUERY_LIMITED_INFORMATION
        if not process:
            return False
        try:
            return self.image_name(process) == GAME
        finally:
            self.kernel.CloseHandle(process)

    def end_game(self, pid):
        """Ends the game and waits for it. Returns what happened, for the log."""
        process = self.open_process(pid, 0x101001)  # SYNCHRONIZE | QUERY_LIMITED | TERMINATE
        if not process:
            return "already gone"
        try:
            # The number may have passed to another program since it was read.
            if self.image_name(process) != GAME:
                return "already gone"
            if not self.kernel.TerminateProcess(process, 1):
                return f"Windows refused ({self.ct.get_last_error()})"
            waited = self.kernel.WaitForSingleObject(process, END_WAIT_MS)
            return "gone" if waited == 0 else f"still there after {END_WAIT_MS // 1000} s"
        finally:
            self.kernel.CloseHandle(process)


def start(system, desktop, strict):
    """Refuses a watch that could end the user's game or see nothing."""
    own, in_use = system.own_desktop()
    why = refuse_desktop(desktop, own)
    if why:
        raise Refused(why)
    if not in_use:
        raise Refused(f'"{own}" is not the desktop in use: start the guard there, not on the hidden one')
    clip = system.clip()
    if clip is None:
        raise Refused("Windows does not say where the mouse may move")
    if strict and narrows(clip, system.screen()):
        raise Refused(f"the mouse is already locked into {tuple(clip)}, before any test")


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--desktop", required=True, help="the hidden desktop the test's game runs on")
    p.add_argument("--log", required=True, type=Path)
    p.add_argument("--strict", action="store_true", help="nobody is at the PC: every change is the test's")
    p.add_argument("--after", type=float, default=60, help="seconds to go on after the last game has gone")
    p.add_argument("--minutes", type=float, default=120, help="the longest it runs")
    args = p.parse_args(argv)
    if os.name != "nt":
        print("REFUSED: mouse_guard reads the mouse through Win32 and only runs on Windows")
        return CANNOT_TELL
    system = Windows(args.desktop)
    try:
        start(system, args.desktop, args.strict)
    except Refused as why:
        print(f"REFUSED: {why}")
        return CANNOT_TELL
    args.log.parent.mkdir(parents=True, exist_ok=True)
    with open(args.log, "a", encoding="utf-8", buffering=1) as out:
        def log(line):
            out.write(f"{datetime.now():%H:%M:%S.%f}"[:-3] + f"  {line}\n")

        guard = Guard(system, log, args.strict)
        log(f'watching for games on "{args.desktop}"; mouse area {tuple(guard.clip)}, '
            f"acceleration {guard.mouse}{', strict' if args.strict else ''}")
        print("watching", flush=True)
        try:
            samples, longest = watch(guard, args.after, args.minutes * 60)
            log(f"{samples} samples, longest gap {longest * 1000:.0f} ms")
        except KeyboardInterrupt:
            log("stopped by hand")
        code, line = guard.verdict()
        log(line)
    print(line)
    return code


if __name__ == "__main__":
    sys.exit(main())
