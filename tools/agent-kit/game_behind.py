r"""Works a game a test started while it stays behind the user's windows: it posts messages to the
game's window, with no focus call and no real mouse or keyboard input.

    game_behind.py grab <pid> <out.png>       a picture of the game's window
    game_behind.py click <pid> <x> <y> [2]    a left click, in the same pixels as a grab; 2 double-clicks
    game_behind.py key <pid> <name>           one key: enter, esc, tab, backspace, up, down, home, end, or a
                                              letter, digit or sign
    game_behind.py type <pid> <text...>       each character of the text
    game_behind.py cmd <pid> <command...>     a console command, over the hook DLL's remote pipe
    game_behind.py front                      which window is in front, to check that the user's still is

The pid is that of an hl.exe your own test started (game_probe.py, play_through.py), never the
user's game. `game_probe.py`'s own `key`, `click` and `grab` steps are the real thing, but bring the
game to the front; these leave it where it is. `grab`, `type` and `key` (enter, esc, backspace,
down, home, end) work on the pre-Anniversary and the 25th Anniversary build, in the menu, the
console and a playing demo; `up` and `tab` have not been seen to do anything on either. `click` and
`cmd` work on the pre-Anniversary build and are untested on the other.

The picture comes from Windows' PrintWindow, menus and console included; when it is one flat colour
the game drew nothing, and the tool says so. With the PC's screen off the picture is wrong (a white
block on black, whatever the game shows) and the tool doesn't notice; clicks and typing still work.
For a frame of a demo use game_probe's `shot` step, which HLAE records.

Two things the pre-Anniversary game does by itself (measured, #2602):
- It can move the user's real pointer: when `key esc` opens the menu in a playing demo after a
  `click`, the game puts the pointer where that click was. So don't mix the two while someone is
  using the PC.
- In a freshly started game the main menu's DoD Studio item takes no click until Options has been
  clicked once.

Exit 0 done (a posted click or key is sent, not confirmed: look with `grab`), 1 it failed, 2
refused. `grab` needs Pillow. Windows only.
"""
import argparse
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import kit_paths  # noqa: E402

sys.path.insert(0, str(kit_paths.REPO / "goldsrc-hooks" / "tools"))
import game_probe  # noqa: E402

GAME = "hl.exe"
WM_KEYDOWN, WM_KEYUP, WM_CHAR = 0x100, 0x101, 0x102
WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP = 0x200, 0x201, 0x202
MK_LBUTTON = 1
VIRTUAL_KEYS = {"enter": 0x0D, "esc": 0x1B, "tab": 0x09, "backspace": 0x08,
                "up": 0x26, "down": 0x28, "home": 0x24, "end": 0x23}
# Without the extended flag Windows takes these for the numeric keypad's.
EXTENDED_KEYS = {"up", "down", "home", "end"}
# PrintWindow: only the inside of the window, and what the graphics card drew in it.
PW_CLIENTONLY, PW_RENDERFULLCONTENT = 1, 2
BETWEEN_MESSAGES_S = 0.05


class Refused(Exception):
    pass


class Failed(Exception):
    pass


# ── What to post (pure) ──────────────────────────────────────────────────────

def point_lparam(x, y):
    """A point of the window as mouse messages carry it."""
    return (y << 16) | (x & 0xFFFF)


def click_messages(x, y, count):
    """The (message, wparam, lparam) of a click; `count` 2 is a double-click. That is two plain clicks:
    the game makes a double-click of them itself, and takes no notice of Windows' message for one."""
    at = point_lparam(x, y)
    return [(WM_MOUSEMOVE, 0, at), (WM_LBUTTONDOWN, MK_LBUTTON, at), (WM_LBUTTONUP, 0, at)] * count


def text_messages(text):
    return [(WM_CHAR, ord(char), 1) for char in text]


def key_messages(name, scan_code):
    """The messages of one key press. `scan_code` gives a virtual key's scan code."""
    if name not in VIRTUAL_KEYS:
        if len(name) != 1:
            raise Refused(f"unknown key {name!r}: one of {', '.join(VIRTUAL_KEYS)}, or a single character")
        return text_messages(name)
    key = VIRTUAL_KEYS[name]
    held = 1 | (scan_code(key) << 16)
    extended = (1 << 24) if name in EXTENDED_KEYS else 0
    down = [(WM_KEYDOWN, key, held | extended)]
    if name == "backspace":
        down.append((WM_CHAR, key, held))  # a text field erases on the character, not on the key
    return down + [(WM_KEYUP, key, held | extended | 0xC0000000)]


def is_flat(extrema):
    """Whether a picture is one colour throughout, from Pillow's `getextrema()`."""
    return all(low == high for low, high in extrema)


# ── The game's window ────────────────────────────────────────────────────────

class Window:
    """The window of the game with that pid, through Win32."""

    def __init__(self, pid):
        import ctypes
        from ctypes import wintypes
        self.ct, self.wt = ctypes, wintypes
        refuse_other_programs(pid)
        self.hwnd = game_probe.game_hwnd(pid)
        if not self.hwnd:
            raise Failed(f"game {pid} has no visible window on this desktop")
        self.user = ctypes.WinDLL("user32", use_last_error=True)
        self.user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]

    def scan_code(self, key):
        return self.user.MapVirtualKeyW(key, 0)

    def post(self, messages):
        for message, wparam, lparam in messages:
            if not self.user.PostMessageW(self.hwnd, message, wparam, lparam):
                raise Failed(f"Windows refused message {message:#x} ({self.ct.get_last_error()})")
            time.sleep(BETWEEN_MESSAGES_S)

    def size(self):
        rect = self.wt.RECT()
        self.user.GetClientRect(self.wt.HWND(self.hwnd), self.ct.byref(rect))
        return rect.right, rect.bottom

    def picture(self):
        """The window's inside as a Pillow image."""
        from PIL import Image
        width, height = self.size()
        if not (width and height):
            raise Failed("the window has no size (minimised?)")
        return Image.frombuffer("RGB", (width, height), self.pixels(width, height), "raw", "BGRX", 0, 1)

    def pixels(self, width, height):
        """The window's inside, four bytes a pixel, the top row first."""
        wt, ct, user = self.wt, self.ct, self.user
        gdi = ct.WinDLL("gdi32", use_last_error=True)
        user.GetDC.argtypes, user.GetDC.restype = [wt.HWND], wt.HDC
        user.ReleaseDC.argtypes = [wt.HWND, wt.HDC]
        user.PrintWindow.argtypes = [wt.HWND, wt.HDC, wt.UINT]
        gdi.CreateCompatibleDC.argtypes, gdi.CreateCompatibleDC.restype = [wt.HDC], wt.HDC
        gdi.CreateCompatibleBitmap.argtypes = [wt.HDC, ct.c_int, ct.c_int]
        gdi.CreateCompatibleBitmap.restype = wt.HBITMAP
        gdi.SelectObject.argtypes, gdi.SelectObject.restype = [wt.HDC, wt.HGDIOBJ], wt.HGDIOBJ
        gdi.GetDIBits.argtypes = [wt.HDC, wt.HBITMAP, wt.UINT, wt.UINT, ct.c_void_p, ct.c_void_p, wt.UINT]
        gdi.DeleteObject.argtypes, gdi.DeleteDC.argtypes = [wt.HGDIOBJ], [wt.HDC]

        class Header(ct.Structure):  # BITMAPINFOHEADER
            _fields_ = [("size", wt.DWORD), ("width", ct.c_long), ("height", ct.c_long),
                        ("planes", wt.WORD), ("bits", wt.WORD), ("compression", wt.DWORD),
                        ("image_size", wt.DWORD), ("x_per_metre", ct.c_long), ("y_per_metre", ct.c_long),
                        ("colours_used", wt.DWORD), ("colours_important", wt.DWORD)]

        # A negative height asks for the top row first.
        header = Header(size=ct.sizeof(Header), width=width, height=-height, planes=1, bits=32)
        buffer = ct.create_string_buffer(width * height * 4)
        window = user.GetDC(self.hwnd)
        memory = gdi.CreateCompatibleDC(window)
        bitmap = gdi.CreateCompatibleBitmap(window, width, height)
        before = gdi.SelectObject(memory, bitmap)
        try:
            drawn = user.PrintWindow(self.hwnd, memory, PW_CLIENTONLY | PW_RENDERFULLCONTENT)
            gdi.SelectObject(memory, before)  # GetDIBits wants the bitmap free
            rows = gdi.GetDIBits(memory, bitmap, 0, height, buffer, ct.byref(header), 0)
        finally:
            gdi.DeleteDC(memory)
            gdi.DeleteObject(bitmap)
            user.ReleaseDC(self.hwnd, window)
        if not drawn or rows != height:
            raise Failed(f"Windows gave no picture (PrintWindow {drawn}, {rows} of {height} rows)")
        return buffer


def refuse_other_programs(pid):
    """Nothing is sent to a program that isn't a game."""
    if pid not in game_probe.pids_named(GAME):
        raise Refused(f"{pid} is not a running {GAME}")


# ── Commands ─────────────────────────────────────────────────────────────────

def cmd_grab(args):
    picture = Window(args.pid).picture()
    args.out.parent.mkdir(parents=True, exist_ok=True)
    picture.save(args.out)
    flat = ": one flat colour, so the game drew nothing in it" if is_flat(picture.getextrema()) else ""
    print(f"{picture.width}x{picture.height} -> {args.out}{flat}")


def cmd_click(args):
    window = Window(args.pid)
    width, height = window.size()
    if not (0 <= args.x < width and 0 <= args.y < height):
        raise Refused(f"({args.x}, {args.y}) is outside the {width}x{height} window")
    window.post(click_messages(args.x, args.y, args.count))
    print(f"clicked {args.x},{args.y}{' twice' if args.count == 2 else ''}")


def cmd_key(args):
    window = Window(args.pid)
    window.post(key_messages(args.name, window.scan_code))
    print(f"pressed {args.name}")


def cmd_type(args):
    text = " ".join(args.words)
    Window(args.pid).post(text_messages(text))
    print(f"typed {text!r}")


def cmd_cmd(args):
    refuse_other_programs(args.pid)
    why = game_probe.send_commands(args.pid, [" ".join(args.words)])
    if why:
        raise Failed(why)
    print("sent")


def cmd_front(_args):
    import ctypes
    from ctypes import wintypes
    user = ctypes.WinDLL("user32")
    user.GetForegroundWindow.restype = wintypes.HWND
    window = wintypes.HWND(user.GetForegroundWindow())
    title = ctypes.create_unicode_buffer(256)
    user.GetWindowTextW(window, title, len(title))
    pid = wintypes.DWORD()
    user.GetWindowThreadProcessId(window, ctypes.byref(pid))
    print(f"in front: {title.value!r}, pid {pid.value}")


def parse(argv):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="action", required=True)

    def action(name, run):
        s = sub.add_parser(name)
        s.set_defaults(run=run)
        return s

    def on_a_game(name, run):
        s = action(name, run)
        s.add_argument("pid", type=int)
        return s

    on_a_game("grab", cmd_grab).add_argument("out", type=Path)
    s = on_a_game("click", cmd_click)
    s.add_argument("x", type=int)
    s.add_argument("y", type=int)
    s.add_argument("count", type=int, nargs="?", choices=(1, 2), default=1)
    on_a_game("key", cmd_key).add_argument("name")
    # Everything after the pid, so that a command such as `-attack` isn't read as an option.
    on_a_game("type", cmd_type).add_argument("words", nargs=argparse.REMAINDER)
    on_a_game("cmd", cmd_cmd).add_argument("words", nargs=argparse.REMAINDER)
    action("front", cmd_front)
    args = p.parse_args(argv)
    if args.action in ("type", "cmd") and not any(args.words):
        p.error(f"{args.action} wants something to send")
    return args


def main(argv=None):
    args = parse(argv)
    # A window title or a typed character may not fit the console's own encoding.
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if os.name != "nt":
        print("REFUSED: game_behind works the game through Win32 and only runs on Windows")
        return 2
    try:
        args.run(args)
    except Refused as why:
        print(f"REFUSED: {why}")
        return 2
    except (Failed, ImportError, OSError) as why:
        print(f"FAILED: {why}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
