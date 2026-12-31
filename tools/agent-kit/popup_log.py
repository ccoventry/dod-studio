r"""Logs what pops up on the desktop while a test runs: every window that appears, and every new
taskkill, OpenConsole or Windows Terminal process, whether or not it shows a window.

    popup_log.py <seconds> <log file>

To catch a console window that flashes for a moment, or a test's window that should have stayed
hidden (`focus_log.ps1` is for which window is in front). It looks for new windows about every
10 ms, and for new processes as fast as `tasklist` answers: about 0.4 s (measured), so a process that
lives shorter, as taskkill does, is often missed. conhost isn't among them: every console program gets
one, `tasklist` itself included.

It only looks. It sees the desktop it runs on, so not what shows on a hidden one. The log holds
the titles of the user's own windows that open meanwhile: keep it in the test's folder and quote
only the test's lines. Exit 0 done, 2 refused. Windows only.
"""
import argparse
import csv
import os
import subprocess
import sys
import threading
import time
from collections import namedtuple
from datetime import datetime
from pathlib import Path

WINDOW_POLL_S = 0.01
PROCESS_POLL_S = 0.05
CREATE_NO_WINDOW = 0x08000000
TASKLIST_TIMEOUT_S = 10
NO_ANSWER = "NO ANSWER from tasklist: new processes are not logged"
CONSOLE_PROGRAMS = {"taskkill.exe", "openconsole.exe", "windowsterminal.exe"}

WindowInfo = namedtuple("WindowInfo", "kind title pid")


def console_programs(tasklist_csv):
    """The (name, pid) of each console program in `tasklist /FO CSV /NH`'s answer. Not the whole
    line: its last column is the memory in use, which changes while a program runs."""
    rows = csv.reader(tasklist_csv.splitlines())
    return {(row[0], row[1]) for row in rows if len(row) > 1 and row[0].lower() in CONSOLE_PROGRAMS}


def window_lines(before, now):
    """A line for each window of `now` (handle -> WindowInfo) that wasn't there `before`."""
    return [f"NEW WINDOW {handle:#x} class {w.kind!r} title {w.title!r} pid {w.pid}"
            for handle, w in now.items() if handle not in before]


def program_lines(before, now):
    return [f"NEW PROCESS {name} pid {pid}" for name, pid in sorted(now - before)]


def watch(before, look, lines, log, until, poll_s):
    """Calls `look` until `until()` and logs what `lines` says is new since the last look, the first
    time since `before`. None, there too, is a look that had no answer: when the answers stop or come
    back is logged once, and what is new is told from the last answer there was."""
    answering = before is not None
    while not until():
        time.sleep(poll_s)
        now = look()
        if (now is not None) != answering:
            answering = not answering
            log("tasklist answers again" if answering else NO_ANSWER)
        if now is None:
            continue
        for line in lines(before, now) if before is not None else ():
            log(line)
        before = now


# ── The machine ──────────────────────────────────────────────────────────────

def running_console_programs():
    """The console programs running now, or None when `tasklist` fails."""
    try:
        answer = subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True, errors="replace",
                                creationflags=CREATE_NO_WINDOW, timeout=TASKLIST_TIMEOUT_S)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return console_programs(answer.stdout) if answer.returncode == 0 else None


class Desktop:
    """The windows on this desktop, through Win32."""

    def __init__(self):
        import ctypes
        from ctypes import wintypes
        self.ct, self.wt = ctypes, wintypes
        self.user = ctypes.WinDLL("user32")
        self.callback = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    def visible_windows(self):
        """Every visible top-level window: handle -> WindowInfo."""
        found = {}

        def note(handle, _):
            window = self.wt.HWND(handle)
            if self.user.IsWindowVisible(window):
                found[handle] = self.describe(window)
            return True

        self.user.EnumWindows(self.callback(note), 0)
        return found

    def describe(self, window):
        kind, title = self.ct.create_unicode_buffer(256), self.ct.create_unicode_buffer(256)
        pid = self.wt.DWORD()
        self.user.GetClassNameW(window, kind, len(kind))
        # Reads the title without asking the window's program, which may be busy.
        self.user.InternalGetWindowText(window, title, len(title))
        self.user.GetWindowThreadProcessId(window, self.ct.byref(pid))
        return WindowInfo(kind.value, title.value, pid.value)


def log_to(out):
    """A log that writes each line to `out` at once, stamped with the time."""
    lock = threading.Lock()

    def log(line):
        with lock:
            out.write(f"{datetime.now():%H:%M:%S.%f}"[:-3] + f"  {line}\n")
            out.flush()
    return log


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("seconds", type=float)
    p.add_argument("log", type=Path)
    args = p.parse_args(argv)
    if os.name != "nt":
        print("REFUSED: popup_log reads the windows through Win32 and only runs on Windows")
        return 2
    args.log.parent.mkdir(parents=True, exist_ok=True)
    with open(args.log, "a", encoding="utf-8") as out:
        log = log_to(out)
        end = time.monotonic() + args.seconds

        def over():
            return time.monotonic() >= end

        desktop = Desktop()
        programs, windows = running_console_programs(), desktop.visible_windows()
        # Only now: what a test does after this line is new.
        log(f"start: {len(windows)} windows and {len(programs or ())} console programs are there already")
        if programs is None:
            log(NO_ANSWER)
        # A daemon, so that Ctrl+C ends the run at once.
        process_watch = threading.Thread(daemon=True, target=watch, args=(
            programs, running_console_programs, program_lines, log, over, PROCESS_POLL_S))
        process_watch.start()
        watch(windows, desktop.visible_windows, window_lines, log, over, WINDOW_POLL_S)
        process_watch.join()
        log("end")
    print(f"done: {args.log}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
