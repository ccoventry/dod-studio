"""Starts a program on a Windows desktop of its own, where the user doesn't see it.

For studio_live.py's `start --desktop NAME`. Python's subprocess can't do this: its STARTUPINFO
has no desktop. Not a Task View desktop but one of `CreateDesktop`'s, which exists as long as a
program on it runs, or this process.

The program is watched while this process lives: when it opens a window on the user's desktop all
the same, it is ended, and `Program.kept_hidden` says so. Only its own windows count, not those of
programs it starts. Loads on any system; the rest is Windows only.
"""
import subprocess
import threading
import time

USERS_DESKTOP = "Default"
WATCH_S = 0.02
# taskkill answers a few milliseconds before the program has really gone.
END_WAIT_MS = 5000
GENERIC_ALL = 0x10000000
READ_AND_ENUMERATE = 0x41
CREATE_UNICODE_ENVIRONMENT = 0x400
CREATE_NO_WINDOW = 0x08000000


def environment_block(env):
    """`env` as CreateProcess wants it: sorted `name=value` strings, each ended by a null. The
    caller's buffer adds the null that ends the block."""
    return "".join(f"{name}={env[name]}\0" for name in sorted(env, key=str.upper))


class _Win32:
    """The calls and structures used here, loaded on first use."""

    def __init__(self):
        import ctypes
        from ctypes import wintypes as wt
        self.ct, self.wt = ctypes, wt
        self.user = ctypes.WinDLL("user32", use_last_error=True)
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        self.callback = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
        self.user.CreateDesktopW.restype = wt.HANDLE
        self.user.CreateDesktopW.argtypes = [
            wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
        self.user.OpenDesktopW.restype = wt.HANDLE
        self.user.OpenDesktopW.argtypes = [wt.LPCWSTR, wt.DWORD, wt.BOOL, wt.DWORD]
        self.user.EnumDesktopWindows.argtypes = [wt.HANDLE, self.callback, wt.LPARAM]
        self.kernel.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
        self.kernel.CloseHandle.argtypes = [wt.HANDLE]

        class StartupInfo(ctypes.Structure):  # STARTUPINFOW
            _fields_ = [("size", wt.DWORD), ("reserved", wt.LPWSTR), ("desktop", wt.LPWSTR), ("title", wt.LPWSTR),
                        *[(name, wt.DWORD) for name in ("x", "y", "width", "height", "columns", "rows",
                                                        "fill", "flags")],
                        ("show", wt.WORD), ("reserved_size", wt.WORD), ("reserved_bytes", ctypes.c_void_p),
                        ("stdin", wt.HANDLE), ("stdout", wt.HANDLE), ("stderr", wt.HANDLE)]

        class ProcessInfo(ctypes.Structure):  # PROCESS_INFORMATION
            _fields_ = [("process", wt.HANDLE), ("thread", wt.HANDLE), ("pid", wt.DWORD), ("thread_id", wt.DWORD)]

        self.StartupInfo, self.ProcessInfo = StartupInfo, ProcessInfo

    def failure(self, what):
        code = self.ct.get_last_error()
        return OSError(code, f"{what}: {self.ct.FormatError(code).strip()}")

    def windows_of(self, desktop, pid):
        """The windows of `pid` on an open desktop, hidden ones too."""
        found = []

        def note(handle, _):
            owner = self.wt.DWORD()
            self.user.GetWindowThreadProcessId(self.wt.HWND(handle), self.ct.byref(owner))
            if owner.value == pid:
                found.append(handle)
            return True

        self.user.EnumDesktopWindows(desktop, self.callback(note), 0)
        return found


class Program:
    """A program running on the desktop `desktop`, which is made when it isn't there."""

    def __init__(self, args, cwd, env, desktop):
        self.win = win = _Win32()
        self.shown = False
        # Both before the start: a program that can't be watched is not started.
        self.users_desktop = win.user.OpenDesktopW(USERS_DESKTOP, 0, False, READ_AND_ENUMERATE)
        if not self.users_desktop:
            raise win.failure("the user's desktop can't be watched")
        # Kept open for as long as this process lives, or the desktop would go before the program is on it.
        self.desktop = win.user.CreateDesktopW(desktop, None, None, 0, GENERIC_ALL, None)
        if not self.desktop:
            raise win.failure(f'no desktop "{desktop}"')
        startup = win.StartupInfo(size=win.ct.sizeof(win.StartupInfo), desktop=f"WinSta0\\{desktop}")
        process = win.ProcessInfo()
        command = win.ct.create_unicode_buffer(subprocess.list2cmdline([str(a) for a in args]))
        block = win.ct.create_unicode_buffer(environment_block(env))
        if not win.kernel.CreateProcessW(
                None, command, None, None, False, CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                block, str(cwd), win.ct.byref(startup), win.ct.byref(process)):
            raise win.failure(f"{args[0]} did not start")
        win.kernel.CloseHandle(process.thread)
        self.pid, self.process = process.pid, process.process
        self.watcher = threading.Thread(target=self.watch, daemon=True)
        self.watcher.start()

    def running(self):
        return self.win.kernel.WaitForSingleObject(self.process, 0) != 0

    def kept_hidden(self):
        """Whether no window of it has shown on the user's desktop. When one has, the program is gone
        by the time this answers."""
        shown = self.shown
        if shown:
            self.watcher.join()
            self.win.kernel.WaitForSingleObject(self.process, END_WAIT_MS)
        return not shown

    def watch(self):
        """Ends the program once it has a window on the user's desktop."""
        while self.running():
            if self.win.windows_of(self.users_desktop, self.pid):
                self.shown = True
                subprocess.run(["taskkill", "/PID", str(self.pid), "/T", "/F"], capture_output=True,
                               creationflags=CREATE_NO_WINDOW)
                return
            time.sleep(WATCH_S)
