r"""A throwaway Studio for live tests: its own ports, its own settings folder, started and
stopped by PID, never the user's Studio or the user's settings.

    studio_live.py patch <worktree>
        Makes the worktree's Studio read its settings folder from DS_LIVE_APPDATA,
        and its local app data from DS_LIVE_APPDATA\local (native/src/shared/paths.rs),
        and marks that file skip-worktree so the change is never committed. Setting
        APPDATA does not move Studio's settings: `dirs::config_dir()` asks Windows directly.
    studio_live.py build <worktree> --vite-port 5222 [--target-dir DIR]
        A debug build whose page loads from that Vite port.
    studio_live.py seed <live-dir> [--install pre|post] [--hooks-dll DLL] [--set key=<json>]...
        <live-dir>\dod-studio\settings.json from the user's settings (only read),
        with nothing that touches the user's folders: captures go to
        <live-dir>\captures and renders to <live-dir>\renders, Render While
        Capturing, Finish Clips and take deletion off, no demo folders, file
        dialog folders or recent projects, the hook DLL override cleared (or
        `--hooks-dll`), update checks and the setup prompt off, the game kept
        behind, and the chosen install's hl.exe; refused when that would be the
        stock install. Prints the game, DLL and folders it chose. `--set` can
        turn any of them back on for a test.
        Open only a copy of a project, in the live folder: a rescan or save
        writes to the project file.
        A game the throwaway Studio starts uses <live-dir>\dod-studio from the
        hook too (window layout, Demos tab state, analyzer cache, players
        table, frame times, the hook log unless DOD_STUDIO_LOG_DIR is set):
        Studio passes the hook its own data folder in DOD_STUDIO_DATA_DIR at
        launch (#1923). A hook DLL from before #1923 ignores it and uses the
        user's %APPDATA%\dod-studio; its log has no "data folder:" line.
    studio_live.py start <worktree> <live-dir> --vite-port 5222 --cdp-port 9322 [--exe EXE] [--fresh]
                         [--desktop NAME]
        Starts Vite and the Studio exe with CDP on that port; PIDs and the
        user's settings.json hash go in <live-dir>\state.json. `--fresh` starts
        it with no settings file at all, as a new install's first run, in a
        folder it makes if missing. Nothing is seeded, so none of seed's safety
        settings apply: update checks run, the Setup prompt shows and the game
        would come to the front. Never launch the game from a --fresh Studio;
        for a game test, `seed` with the values under test set instead. (Seeding
        only the safety settings would not help: a file without `decal_flush`
        loads it on, as an older install's does, so it is no longer a first run.)
        `--desktop dod-test` puts Studio on a Windows desktop of its own by that
        name, where the user never sees it, with the page kept awake as if it
        showed. If its window opens on the user's desktop all the same, before
        `start` returns, Studio is ended and `start` fails (exit 1; `stop` still
        ends Vite). studio.log is not written then. Drive it over CDP; a native
        file dialog is out of dlg.ps1's reach there. Only Studio is hidden: don't
        count on a game it starts landing on that desktop too.
    studio_live.py stop <live-dir>
        Closes Studio (WM_CLOSE on its own windows, then its PID), stops Vite's
        PID tree, and fails loudly (exit 3) if the user's settings.json changed.
        A Studio started with `--desktop` is ended by its PID at once: a
        WM_CLOSE doesn't reach another desktop.
    studio_live.py status <live-dir>

Then drive it with `node cdp.cjs --port 9322 -e "return document.title"` and
answer native file dialogs with `dlg.ps1`.

Nothing starts at import time. Windows only past argument parsing.
"""
import argparse
import hashlib
import json
import os
import re
import socket
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import hidden_desktop  # noqa: E402
import kit_paths  # noqa: E402
from mouse_guard import refuse_desktop  # noqa: E402

PATHS_RS = Path("native/src/shared/paths.rs")
LIVE_ENV = "DS_LIVE_APPDATA"
# Each patched function, and the folder under DS_LIVE_APPDATA it returns ("" = the folder
# itself). Both bases move: `%LOCALAPPDATA%\dod-studio` holds hook DLL and demo copies that
# Studio prunes, so sharing it would let a throwaway Studio remove the user's Studio's copies.
PATCHED_FNS = (
    ("appdata_base", ""),
    ("local_appdata_base", "local"),
)
CREATE_NO_WINDOW = 0x08000000
WM_CLOSE = 0x0010
# The class of a 16x16 helper window of tao, Tauri's window library. It counts as visible, and after a
# WM_CLOSE to it Studio can't close any more ("failed to send message to the webview").
EVENT_LOOP_WINDOW = "Tao Thread Event Target"
EXIT_SETTINGS_CHANGED = 3
# Chromium, which WebView2 is, slows down a page whose window it takes for covered or hidden.
KEEP_PAGE_AWAKE = ("--disable-backgrounding-occluded-windows --disable-background-timer-throttling "
                   "--disable-renderer-backgrounding")
# How long after its page answers a hidden Studio's window could still show on the user's desktop.
HIDDEN_SETTLE_S = 2
# Seeded into every throwaway Studio: nothing that reaches out, nothing that pops up over
# the page the test drives, the game stays behind the user's windows, and nothing writes
# to, deletes from or scans the user's own folders (output folders are set per live dir
# in `seeded_settings`). A test that needs one of these on uses `--set`.
SEED_OVERRIDES = {
    "recent_projects": [],
    "auto_check_updates": False,
    "setup_dismissed": True,
    "keep_game_behind": True,
    # A copied setting would start a render inside every test capture.
    "render_while_capturing": False,
    # A copied setting would queue a render of every take after every test batch.
    "finish_clips_after_batch": False,
    # Copied "delete, only when space is needed" permanently deletes the oldest finished
    # takes in the capture folders when a job is short of room.
    "take_after_finish": "keep",
    "take_delete_only_when_space_needed": False,
    # The user's last test DLL is not the build under test; `--hooks-dll` sets one.
    "goldsrc_hooks_dll_path": None,
    # The user's demo libraries (cloud folders among them) are not the test's.
    "pinned_folders": [],
    "pinned_folders_reviewed": True,
    "demo_folder_history": [],
    "scan_folders_for_demos": False,
    # File dialogs would open in the user's project folders.
    "pick_folders": {},
}
# Under <live-dir>: the user's capture and export folders are their editing project's.
SEED_CAPTURE_SUBDIR = "captures"
SEED_EXPORT_SUBDIR = "renders"
# The stock install the user plays on VAC servers with: never a test's game.
STOCK_INSTALL_FOLDER = "half-life"


class Refused(Exception):
    pass


# ── Pure parts ───────────────────────────────────────────────────────────────

def patched_paths_source(text):
    """paths.rs with each of PATCHED_FNS reading DS_LIVE_APPDATA first; a function
    already patched is left alone. Raises Refused when a function is not where it was."""
    for name, sub in PATCHED_FNS:
        match = re.search(rf"fn {name}\(\) -> PathBuf \{{(\r?\n)", text)
        if not match:
            raise Refused(f"{PATHS_RS}: `fn {name}() -> PathBuf {{` not found; patch it by hand")
        nl = match.group(1)
        if text[match.end():].lstrip().startswith("// tools/agent-kit/studio_live"):
            continue
        ret = "PathBuf::from(dir)" + (f".join(\"{sub}\")" if sub else "")
        insert = (f"    // tools/agent-kit/studio_live: a throwaway Studio's own folder. Never committed.{nl}"
                  f"    if let Some(dir) = std::env::var_os(\"{LIVE_ENV}\") {{{nl}"
                  f"        return {ret};{nl}"
                  f"    }}{nl}")
        text = text[:match.end()] + insert + text[match.end():]
    return text


def is_stock_install(hl_path):
    """Whether `hl_path` is hl.exe in the stock `Half-Life` folder."""
    return bool(hl_path) and Path(str(hl_path)).parent.name.lower() == STOCK_INSTALL_FOLDER


def seeded_settings(user_settings, hl_exe=None, extra=None, live_dir=None, hooks_dll=None):
    """The throwaway Studio's settings: the user's, with SEED_OVERRIDES, capture and render
    output in `live_dir` (none at all without one), the chosen hl.exe and hook DLL, and
    `extra` on top. Refused when the game would be the stock install."""
    settings = dict(user_settings)
    settings.update(SEED_OVERRIDES)
    settings["target_drives"] = [str(Path(live_dir) / SEED_CAPTURE_SUBDIR)] if live_dir else []
    settings["render_export_dirs"] = [str(Path(live_dir) / SEED_EXPORT_SUBDIR)] if live_dir else []
    if hl_exe:
        settings["hl_path"] = str(hl_exe)
    if hooks_dll:
        settings["goldsrc_hooks_dll_path"] = str(hooks_dll)
    settings.update(extra or {})
    if is_stock_install(settings.get("hl_path")):
        raise Refused(f"the seeded game would be the stock install ({settings['hl_path']}); pass --install pre|post")
    return settings


def parse_set(pairs):
    """`key=<json>` pairs into a dict; a value that isn't JSON is taken as a string."""
    out = {}
    for pair in pairs:
        key, sep, value = pair.partition("=")
        if not sep or not key:
            raise Refused(f"--set wants key=<json>, got {pair!r}")
        try:
            out[key] = json.loads(value)
        except ValueError:
            out[key] = value
    return out


def check_live_dir(live_dir, user_appdata):
    """Refuses a live folder that is, or holds, the user's own settings folder."""
    live = Path(live_dir).resolve()
    user = Path(user_appdata).resolve()
    if live == user or live == user.parent or user.is_relative_to(live) or live.is_relative_to(user):
        raise Refused(f"{live} overlaps the user's settings folder {user}; pick a scratch folder")
    return live


def file_hash(path):
    """sha256 of a file, or None when it does not exist."""
    try:
        return hashlib.sha256(Path(path).read_bytes()).hexdigest()
    except FileNotFoundError:
        return None


# ── Windows and processes ────────────────────────────────────────────────────

def port_free(port):
    with socket.socket() as s:
        return s.connect_ex(("127.0.0.1", port)) != 0


def wait_for_url(url, timeout_s):
    end = time.time() + timeout_s
    while time.time() < end:
        try:
            with urllib.request.urlopen(url, timeout=2):
                return True
        except OSError:
            time.sleep(0.5)
    return False


def pid_alive(pid):
    out = subprocess.run(["tasklist", "/FI", f"PID eq {pid}", "/FO", "CSV", "/NH"],
                         capture_output=True, text=True).stdout
    return f'"{pid}"' in out


def close_windows_of(pid):
    """Posts WM_CLOSE to every top-level window `pid` owns (the title bar's X) but its event loop's."""
    import ctypes
    from ctypes import wintypes
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    proc = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    found = []

    def visit(hwnd, _):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            kind = ctypes.create_unicode_buffer(256)
            user32.GetClassNameW(hwnd, kind, len(kind))
            if kind.value != EVENT_LOOP_WINDOW:
                found.append(hwnd)
        return True

    user32.EnumWindows(proc(visit), 0)
    for hwnd in found:
        user32.PostMessageW(hwnd, WM_CLOSE, 0, 0)
    return len(found)


def kill_tree(pid):
    """Stops `pid` and its children: only a process this kit started."""
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(pid)], capture_output=True)


def spawn(args, cwd, env, log):
    """Starts a process with no console window, output to `log`."""
    with open(log, "ab") as out:
        return subprocess.Popen(args, cwd=str(cwd), env=env, stdout=out, stderr=subprocess.STDOUT,
                                stdin=subprocess.DEVNULL, creationflags=CREATE_NO_WINDOW).pid


# ── Commands ─────────────────────────────────────────────────────────────────

def cmd_patch(args):
    path = Path(args.worktree) / PATHS_RS
    text = path.read_text(encoding="utf-8")
    new = patched_paths_source(text)
    if new != text:
        path.write_bytes(new.encode("utf-8"))
    subprocess.run(["git", "-C", str(args.worktree), "update-index", "--skip-worktree", str(PATHS_RS)], check=True)
    print(f"{path} reads {LIVE_ENV} (skip-worktree set: it will not be committed)")


def cmd_build(args):
    env = {**os.environ, "TAURI_CONFIG": json.dumps({"build": {"devUrl": f"http://localhost:{args.vite_port}"}})}
    if args.target_dir:
        env["CARGO_TARGET_DIR"] = args.target_dir
    if LIVE_ENV not in (Path(args.worktree) / PATHS_RS).read_text(encoding="utf-8"):
        raise Refused(f"run `patch {args.worktree}` first: this build would use the user's settings")
    started = time.time()
    code = subprocess.run(["cargo", "build", "-p", "desktop-studio"], cwd=args.worktree, env=env).returncode
    print(f"build exit {code} after {time.time() - started:.0f} s")
    return code


def cmd_seed(args):
    user_file = kit_paths.studio_appdata() / "settings.json"
    live = check_live_dir(args.live_dir, kit_paths.studio_appdata())
    user = json.loads(user_file.read_text(encoding="utf-8"))
    hl_exe = kit_paths.install_dir(args.install) / "hl.exe" if args.install else None
    target = live / "dod-studio" / "settings.json"
    settings = seeded_settings(user, hl_exe, parse_set(args.set), live, args.hooks_dll)
    target.parent.mkdir(parents=True, exist_ok=True)
    for sub in (SEED_CAPTURE_SUBDIR, SEED_EXPORT_SUBDIR):
        (live / sub).mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(settings, indent=2), encoding="utf-8")
    print(f"seeded {target} (user settings sha256 {file_hash(user_file)[:16]}, only read)")
    print(f"  game {settings.get('hl_path')}; hook DLL {settings.get('goldsrc_hooks_dll_path') or 'the build default'}")
    print(f"  captures {settings['target_drives']}; renders {settings['render_export_dirs']}")


def browser_arguments(cdp_port, desktop=None):
    """What WebView2 is started with; on a hidden `desktop` its page is kept awake."""
    return f"--remote-debugging-port={cdp_port}" + (f" {KEEP_PAGE_AWAKE}" if desktop else "")


def default_exe(worktree):
    target = Path(os.environ.get("CARGO_TARGET_DIR") or Path(worktree) / "target")
    return target / "debug" / "desktop-studio.exe"


def prepare_fresh(live):
    """A live folder for `start --fresh`: made when missing, refused when it already
    holds settings, since then Studio would not start as a new install."""
    if (live / "dod-studio" / "settings.json").is_file():
        raise Refused(f"--fresh, but {live} already has settings: pick an empty live folder")
    live.mkdir(parents=True, exist_ok=True)


def cmd_start(args):
    if args.desktop is not None and (why := refuse_desktop(args.desktop, hidden_desktop.USERS_DESKTOP)):
        raise Refused(why)
    user_file = kit_paths.studio_appdata() / "settings.json"
    live = check_live_dir(args.live_dir, kit_paths.studio_appdata())
    worktree = Path(args.worktree)
    exe = Path(args.exe) if args.exe else default_exe(worktree)
    if LIVE_ENV not in (worktree / PATHS_RS).read_text(encoding="utf-8"):
        raise Refused(f"{worktree / PATHS_RS} does not read {LIVE_ENV}: run `patch` and rebuild")
    if not exe.is_file():
        raise Refused(f"no Studio build at {exe}: run `build` (or pass --exe)")
    if args.fresh:
        prepare_fresh(live)
    elif not (live / "dod-studio" / "settings.json").is_file():
        raise Refused(f"no settings in {live}: run `seed {live}` first (or pass --fresh for a first run)")
    for port in (args.vite_port, args.cdp_port):
        if not port_free(port):
            raise Refused(f"port {port} is in use; pick another")
    state = {"user_settings_sha256": file_hash(user_file), "vite_port": args.vite_port,
             "cdp_port": args.cdp_port, "exe": str(exe), "started": time.strftime("%Y-%m-%d %H:%M:%S")}
    npx = "npx.cmd" if os.name == "nt" else "npx"
    state["vite_pid"] = spawn([npx, "vite", "--port", str(args.vite_port), "--strictPort"],
                              worktree / "studio", os.environ.copy(), live / "vite.log")
    if not wait_for_url(f"http://localhost:{args.vite_port}/", 60):
        kill_tree(state["vite_pid"])
        raise Refused(f"Vite never answered on {args.vite_port}; see {live / 'vite.log'}")
    env = {**os.environ, LIVE_ENV: str(live),
           "WEBVIEW2_USER_DATA_FOLDER": str(live / "webview"),
           "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": browser_arguments(args.cdp_port, args.desktop)}
    cwd = worktree / "studio" / "src-tauri"
    hidden = None
    if args.desktop:
        try:
            hidden = hidden_desktop.Program([exe], cwd, env, args.desktop)
        except OSError as why:
            kill_tree(state["vite_pid"])
            raise Refused(f"no hidden Studio: {why}") from why
        state["studio_pid"], state["desktop"] = hidden.pid, args.desktop
    else:
        state["studio_pid"] = spawn([str(exe)], cwd, env, live / "studio.log")
    (live / "state.json").write_text(json.dumps(state, indent=2), encoding="utf-8")
    cdp_up = wait_for_url(f"http://127.0.0.1:{args.cdp_port}/json/version", 90)
    print(f"Studio PID {state['studio_pid']}, Vite PID {state['vite_pid']}, CDP "
          f"{'up' if cdp_up else 'NOT up'} on {args.cdp_port}; state in {live / 'state.json'}")
    if hidden and not stayed_hidden(hidden, args.desktop):
        return 1
    return 0 if cdp_up else 1


def stayed_hidden(program, desktop):
    """Gives a late window the time to show, and says whether Studio runs and kept off the user's
    desktop."""
    time.sleep(HIDDEN_SETTLE_S)
    if not program.kept_hidden():
        print("FAIL: Studio opened a window on the user's desktop and was ended; `stop` ends Vite")
        return False
    if not program.running():
        print("FAIL: Studio has already exited; `stop` ends Vite")
        return False
    print(f'Studio is on the desktop "{desktop}"; no window of it showed on the user\'s')
    return True


def cmd_stop(args):
    live = Path(args.live_dir)
    state = json.loads((live / "state.json").read_text(encoding="utf-8"))
    studio = state.get("studio_pid")
    if studio and pid_alive(studio):
        if not state.get("desktop"):
            close_windows_of(studio)
            end = time.time() + 15
            while time.time() < end and pid_alive(studio):
                time.sleep(0.5)
        if pid_alive(studio):
            kill_tree(studio)
    if state.get("vite_pid"):
        kill_tree(state["vite_pid"])
    before = state.get("user_settings_sha256")
    after = file_hash(kit_paths.studio_appdata() / "settings.json")
    print(f"stopped; user settings.json sha256 before {str(before)[:16]} after {str(after)[:16]}")
    if before != after:
        print("FAIL: the user's settings.json changed while the throwaway Studio ran. Report it; do not "
              "assume it was this Studio (the user's own Studio may have saved), but check.")
        return EXIT_SETTINGS_CHANGED
    return 0


def cmd_status(args):
    state = json.loads((Path(args.live_dir) / "state.json").read_text(encoding="utf-8"))
    for key in ("studio_pid", "vite_pid"):
        pid = state.get(key)
        print(f"{key} {pid}: {'running' if pid and pid_alive(pid) else 'gone'}")
    print(f"CDP port {state['cdp_port']}, Vite port {state['vite_port']}")


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("patch")
    s.add_argument("worktree")
    s = sub.add_parser("build")
    s.add_argument("worktree")
    s.add_argument("--vite-port", type=int, required=True)
    s.add_argument("--target-dir")
    s = sub.add_parser("seed")
    s.add_argument("live_dir")
    s.add_argument("--install", choices=sorted(kit_paths.INSTALL_FOLDERS))
    s.add_argument("--set", action="append", default=[], metavar="KEY=JSON")
    s.add_argument("--hooks-dll", help="the hook DLL under test (absolute path)")
    s = sub.add_parser("start")
    s.add_argument("worktree")
    s.add_argument("live_dir")
    s.add_argument("--vite-port", type=int, required=True)
    s.add_argument("--cdp-port", type=int, required=True)
    s.add_argument("--exe")
    s.add_argument("--fresh", action="store_true")
    s.add_argument("--desktop", metavar="NAME", help="a Windows desktop of its own to hide Studio on")
    s = sub.add_parser("stop")
    s.add_argument("live_dir")
    s = sub.add_parser("status")
    s.add_argument("live_dir")
    args = p.parse_args(argv)
    commands = {"patch": cmd_patch, "build": cmd_build, "seed": cmd_seed, "start": cmd_start,
                "stop": cmd_stop, "status": cmd_status}
    try:
        return commands[args.cmd](args) or 0
    except Refused as why:
        print(f"REFUSED: {why}")
        return 2


if __name__ == "__main__":
    sys.exit(main())
