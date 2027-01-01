r"""One game at a time for agents that share the PC: an exclusive lock plus the safety checks.

    game_lock.py acquire <owner> [--wait MINUTES]   exit 0 = you hold it; go
    game_lock.py release <owner> [--force]
    game_lock.py status

`acquire` refuses (exit 2, REFUSED) unless Steam is signed into the one account
in-game tests may use, read from the same local file game_probe.py reads
(%APPDATA%\dod-studio\game_probe.json, kept out of the repo). It is BUSY (exit 1)
while another owner holds the lock or any hl.exe runs, including one the caller
started itself: a helper that re-acquires while its own game still runs is how
two games overlapped on 11-03. `--wait` retries every 30 s for that long.

`release` refuses while hl.exe runs (release only after your game has exited),
unless `--force`, and never releases another owner's lock.

The lock file is plain text holding the owner's name. Default:
%LOCALAPPDATA%\dod-studio-agents\game.lock, outside every checkout so all
worktrees share it; `--lock FILE` or env DS_GAME_LOCK points elsewhere (point it
at an older lock file to share the game with agents still using that one).
Run `acquire` again right before every launch: the account can change.

Queue (#1669): every BUSY acquire leaves a ticket in `<lock file>.queue`
stamped with the owner's FIRST ask and refreshed on each retry. When the game is
free only the oldest ticket among owners that asked in the last 3 minutes gets
it; the others get BUSY ("WAITING: X is ahead"). A ticket not refreshed for 3
minutes is skipped (it keeps its place if the owner asks again within the hour),
one older than an hour is dropped, and a ticket goes when its owner gets the lock.
Retry about once a minute or at least every 3 minutes, or you lose your turn:
keep `--wait` running rather than wandering off (the head of the queue that goes
away leaves a free game idle for everyone).

One owner name per agent, never shared: two processes with the same name are one
owner to the lock, so the second gets OK while the first one's game is starting
(play_through.py builds `play-through-<pid>`).

A long-running caller may pass its pid (`acquire --pid N`; play_through does, and
should be the only one): the pid and the process start time go on the lock's
second and third lines, and a lock whose process is gone, with no hl.exe running
and the lock at least 60 s old (a game takes up to 45 s to show), counts as free.
The pid must be a Windows process that stays alive for the whole game: never a
shell's (in Git Bash `$$` is not a Windows pid); a pid that is not running is
refused. The CLI's own pid is never recorded (it exits at once), and a caller that
launches must do so straight after acquiring. A lock left by a gone agent
otherwise stays until `release <owner>` (the BUSY message names the command and
the lock's age); `release <owner> --force` also clears a lock file that names
nobody; `status` shows the recorded pid and whether it is alive.

What the lock can and cannot guarantee: it keeps cooperating agents apart and
checks hl.exe twice, 2 s apart, around writing the lock and on a holder's
re-acquire. A failing `tasklist` counts as a game running and the message says
so. Measured 12-04 with play_through on PRE and POST: hl.exe showed 1-3 s after
the lock was taken, once 10 s after HLAE started, so a starting game can still be
missed; a just-released holder's game or a Studio it started through WMI is the
same case. It cannot stop a launch by something that does not call `acquire` (the
user, a tool that skips it). Every launcher should look at hl.exe itself right
before it starts one.
"""
import argparse
import json
import math
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import kit_paths  # noqa: E402

OK, BUSY, REFUSED = 0, 1, 2
RETRY_S = 30
LIVE_S = 180        # a ticket asked within this long is in the queue
DROP_S = 3600       # a ticket not refreshed for this long is deleted
QUEUE_TRIES = 5      # attempts at reading or replacing the queue file
QUEUE_RETRY_S = 0.05
SKEW_S = 60          # a clock stepping back this far does not discard tickets
STALE_AGE_S = 60     # a dead-pid lock must be this old before it is taken over
SETTLE_S = 2        # gap between the two hl.exe checks around taking the lock


def default_lock_file(env=os.environ):
    """DS_GAME_LOCK, else a file under %LOCALAPPDATA% that every worktree shares."""
    if env.get("DS_GAME_LOCK"):
        return Path(env["DS_GAME_LOCK"])
    base = env.get("LOCALAPPDATA") or str(Path.home())
    return Path(base) / "dod-studio-agents" / "game.lock"


# ── Decisions (pure) ─────────────────────────────────────────────────────────

def hl_note(hl_running):
    """Why the hl.exe answer is what it is: `hl_running` is a bool, or a string when tasklist failed."""
    return f"cannot tell whether a game runs: {hl_running}" if isinstance(hl_running, str) else None


def decide_acquire(holder, owner, hl_running, account_problem, lock_age_s=None):
    """(exit code, message) for `acquire`. `account_problem` is None when the
    allowed account is signed in, else why not. `hl_running` is a bool, or the
    reason tasklist failed (counts as running)."""
    if account_problem:
        return REFUSED, f"REFUSED: {account_problem}. Do not launch; report it."
    if holder and holder != owner:
        age = f" for {int(lock_age_s)} s" if lock_age_s is not None else ""
        return BUSY, (f"BUSY: held by {holder}{age}. If that agent is gone and no game runs: "
                      f"python -I tools/agent-kit/game_lock.py release {holder}")
    if hl_running:
        note = hl_note(hl_running)
        if note:
            return BUSY, f"BUSY: {note}. Wait and retry."
        whose = "your own earlier game" if holder == owner else "a game nobody here holds (maybe the user's)"
        return BUSY, f"BUSY: hl.exe is running ({whose}). Wait for it to exit."
    return OK, f"OK: {owner} holds the game lock"


def decide_release(holder, owner, hl_running, force, lock_exists=False):
    """(exit code, message) for `release`; code OK means delete the lock file. A lock
    that names nobody is cleared by --force."""
    if holder is None and force and lock_exists:
        return OK, "released (the lock file named no owner)"
    if holder != owner:
        return BUSY, f"not yours (holder={holder}); nothing released"
    if hl_running and not force:
        note = hl_note(hl_running)
        return BUSY, (f"{note}: release again, or --force if no game of yours runs" if note else
                      "hl.exe is still running: release after your game exits (or --force if it is not yours)")
    return OK, "released"


def lock_is_stale(holder, pid, pid_alive, hl_running, age_s=None):
    """A lock whose recorded process is gone, with no game running, is nobody's once it
    is old enough that a game it started would be visible by now."""
    return (bool(holder) and pid is not None and not pid_alive and not hl_running
            and age_s is not None and age_s >= STALE_AGE_S)


def decide_queue(tickets, owner, now):
    """(ahead, tickets): `tickets` maps owner -> {"first": t, "last": t}. Drops
    tickets idle for DROP_S, stamps `owner`'s ticket (keeping its first ask) and
    returns who is ahead of `owner` (None when `owner` is the oldest live ask)."""
    kept = {o: dict(t) for o, t in tickets.items() if -SKEW_S <= now - t["last"] <= DROP_S}
    mine = kept.get(owner)
    kept[owner] = {"first": mine["first"] if mine else now, "last": now}
    live = [(t["first"], o) for o, t in kept.items() if -SKEW_S <= now - t["last"] <= LIVE_S]
    head = min(live)[1]
    return (None if head == owner else head), kept


def queue_lines(tickets, now):
    """The `status` lines: oldest first ask first, tickets idle over an hour left out."""
    waiting = sorted((t["first"], o, now - t["last"]) for o, t in tickets.items() if -SKEW_S <= now - t["last"] <= DROP_S)
    return [f"  queue {n}: {o} (last asked {int(idle)} s ago"
            f"{'' if idle <= LIVE_S else ', not counted until it asks again'})"
            for n, (_, o, idle) in enumerate(waiting, 1)]


def tasklist_says_running(stdout, returncode):
    """True when hl.exe is listed; False when tasklist answered without it; a string
    (truthy: counts as running) when tasklist failed, since no answer is not "no game"."""
    if returncode != 0:
        return f"tasklist failed (exit {returncode})"
    if not stdout.strip():
        return "tasklist failed (no output)"
    return '"hl.exe"' in stdout.lower()


def decide_commit(hl_before, hl_after):
    """(exit code, message) once the lock is taken: both hl.exe checks must be clear."""
    if hl_before or hl_after:
        note = hl_note(hl_before) or hl_note(hl_after)
        if note:
            return BUSY, f"BUSY: {note}. Wait and retry."
        return BUSY, "BUSY: hl.exe appeared while taking the lock (another game was starting). Wait and retry."
    return OK, ""


# ── The machine ──────────────────────────────────────────────────────────────

def hl_running():
    try:
        done = subprocess.run(["tasklist", "/FI", "IMAGENAME eq hl.exe", "/FO", "CSV", "/NH"],
                              capture_output=True, text=True)
    except OSError as why:
        return f"tasklist could not run ({why})"
    return tasklist_says_running(done.stdout, done.returncode)


def _kernel32():
    import ctypes
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    return ctypes, wintypes, kernel


def process_start(pid):
    """The process's creation time (FILETIME ticks), or None when it cannot be read."""
    try:
        ctypes, wintypes, kernel = _kernel32()
        handle = kernel.OpenProcess(0x1000, False, int(pid))  # PROCESS_QUERY_LIMITED_INFORMATION
        if not handle:
            return None
        try:
            times = [wintypes.FILETIME() for _ in range(4)]
            if not kernel.GetProcessTimes(handle, *[ctypes.byref(t) for t in times]):
                return None
            return (times[0].dwHighDateTime << 32) | times[0].dwLowDateTime
        finally:
            kernel.CloseHandle(handle)
    except Exception:
        return None


def pid_alive(pid, start=None):
    """False only when the process is known to be gone: no such pid (error 87), an exit code
    other than STILL_ACTIVE, or a different creation time than `start` (the pid was reused).
    Everything else, including every failure, counts as alive: a guess never frees a lock."""
    try:
        ctypes, wintypes, kernel = _kernel32()
        pid = int(pid)
        if pid <= 0 or pid > 0xFFFFFFFF:
            return True
        handle = kernel.OpenProcess(0x1000, False, pid)
        if not handle:
            return ctypes.get_last_error() != 87  # ERROR_INVALID_PARAMETER: no such process
        try:
            code = wintypes.DWORD()
            if kernel.GetExitCodeProcess(handle, ctypes.byref(code)) and code.value != 259:  # STILL_ACTIVE
                return False
        finally:
            kernel.CloseHandle(handle)
        now_start = process_start(pid) if start is not None else None
        return now_start is None or now_start == start
    except Exception:
        return True


def pid_problem(pid):
    """Why `pid` cannot go on a lock, or None."""
    if pid is None:
        return None
    if pid <= 0 or not pid_alive(pid):
        return (f"--pid {pid} is not a running process: pass the pid of a process that stays alive "
                "for the whole game, never a shell's (in Git Bash $$ is not a Windows pid)")
    return None


def account_problem():
    """None when Steam is signed into the allowed test account, else why not (game_probe's check)."""
    sys.path.insert(0, str(kit_paths.REPO / "goldsrc-hooks" / "tools"))
    import game_probe
    try:
        game_probe.check_account()
    except game_probe.Refused as why:
        return str(why)
    return None


def read_lock(lock):
    """(holder, pid, start) from one read of the lock file; None for what is missing or unreadable."""
    try:
        lines = lock.read_text(encoding="utf-8").strip().splitlines()
    except OSError:
        return None, None, None

    def number(i):
        try:
            return int(lines[i])
        except (IndexError, ValueError):
            return None

    return (lines[0] or None) if lines else None, number(1), number(2)


def read_holder(lock):
    return read_lock(lock)[0]


def read_pid(lock):
    """The pid on the lock's second line, if the owner recorded one."""
    return read_lock(lock)[1]


def lock_age(lock):
    try:
        return time.time() - lock.stat().st_mtime
    except OSError:
        return None


def remove_lock(lock):
    """Deletes the lock file, retrying while another agent has it open (Windows refuses then);
    never raises. True when it is gone."""
    for attempt in range(QUEUE_TRIES):
        try:
            lock.unlink(missing_ok=True)
            return True
        except OSError:
            time.sleep(QUEUE_RETRY_S)
    return False


def take_lock(lock, owner, pid=None):
    """Creates the lock file exclusively; False when someone else made it first."""
    lock.parent.mkdir(parents=True, exist_ok=True)
    try:
        fd = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
    except FileExistsError:
        return False
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        start = None if pid is None else process_start(pid)
        f.write(owner if pid is None else f"{owner}\n{pid}" + ("" if start is None else f"\n{start}"))
    return True


def queue_file(lock):
    return lock.with_name(lock.name + ".queue")


def read_queue(lock):
    """The tickets; {} when there is no file or it is corrupt; None when it cannot be
    read right now (mid-replace by another agent), so nobody writes it back as empty."""
    for attempt in range(QUEUE_TRIES):
        try:
            text = queue_file(lock).read_text(encoding="utf-8")
        except FileNotFoundError:
            return {}
        except OSError:
            time.sleep(QUEUE_RETRY_S)
            continue
        try:
            data = json.loads(text)
            tickets = {o: {"first": float(t["first"]), "last": float(t["last"])} for o, t in data.items()}
        except (ValueError, KeyError, TypeError, AttributeError):
            return {}
        return {o: t for o, t in tickets.items() if math.isfinite(t["first"]) and math.isfinite(t["last"])}
    return None


def write_queue(lock, tickets):
    """Best effort: the queue is advisory, so this retries and never raises. True when written."""
    path = queue_file(lock)
    tmp = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp.write_text(json.dumps(tickets), encoding="utf-8")
        for attempt in range(QUEUE_TRIES):
            try:
                os.replace(tmp, path)
                return True
            except OSError:
                time.sleep(QUEUE_RETRY_S)
    except OSError:
        pass
    try:
        tmp.unlink(missing_ok=True)
    except OSError:
        pass
    return False


def drop_ticket(lock, owner):
    """Removes `owner`'s queue ticket (best effort)."""
    tickets = read_queue(lock)
    if tickets and tickets.pop(owner, None) is not None:
        write_queue(lock, tickets)


def commit_lock(lock, owner, took):
    """Second look for a starting game after the lock is ours, then the ticket clean-up.
    Returns (code, message); until it returns OK (an exception or Ctrl-C included) a lock
    this call created is removed."""
    code, why = BUSY, "BUSY: interrupted while taking the lock"
    try:
        before = hl_running()
        time.sleep(SETTLE_S)
        result = decide_commit(before, hl_running())
        if result[0] == OK and read_holder(lock) != owner:
            result = BUSY, "BUSY: the lock was taken from under you while settling. Retry."
        if result[0] == OK:
            drop_ticket(lock, owner)
        code, why = result
    finally:
        if code != OK and took and read_holder(lock) == owner:
            remove_lock(lock)
    return code, why


def clear_stale_lock(lock, running):
    """Removes a lock whose recorded process is gone (see lock_is_stale); returns the holder
    that remains. The file is read again just before the delete so a lock another agent took
    in between is never removed."""
    seen = read_lock(lock)
    holder, pid, start = seen
    age = lock_age(lock)
    if pid is None or not lock_is_stale(holder, pid, pid_alive(pid, start), running, age):
        return holder
    if read_lock(lock) != seen:
        return read_holder(lock)
    remove_lock(lock)
    return read_holder(lock)


def try_acquire(lock, owner, pid=None):
    problem = pid_problem(pid)
    if problem:
        return REFUSED, f"REFUSED: {problem}"
    running = hl_running()
    holder = clear_stale_lock(lock, running)
    code, message = decide_acquire(holder, owner, running, account_problem(), lock_age(lock))
    if code == REFUSED:
        return code, message
    if holder != owner:
        # Asking at all earns a ticket; only the oldest live one may take a free game.
        tickets = read_queue(lock)
        if tickets is None:
            return BUSY, "BUSY: the queue file cannot be read right now. Retry in a minute."
        ahead, tickets = decide_queue(tickets, owner, time.time())
        write_queue(lock, tickets)
        if code == OK and ahead:
            return BUSY, f"BUSY: WAITING: {ahead} asked first and is ahead of you. Retry in about a minute."
    if code != OK:
        return code, message
    took = holder is None
    if took and not take_lock(lock, owner, pid):
        now_holder = read_holder(lock)
        if now_holder is None and lock.exists():
            return BUSY, (f"BUSY: the lock file names no owner (a process died while writing it). "
                          f"python -I tools/agent-kit/game_lock.py release {owner} --force")
        return BUSY, f"BUSY: held by {now_holder}"
    code, why = commit_lock(lock, owner, took)
    if code != OK:
        return code, why
    return OK, message + f" ({time.strftime('%H:%M:%S')}, {lock})"


def acquire(lock, owner, wait_min=0, pid=None):
    """Takes the lock for `owner`, retrying for `wait_min` minutes while BUSY. Returns (code, message)."""
    end = time.time() + wait_min * 60
    while True:
        code, message = try_acquire(lock, owner, pid)
        if code != BUSY or time.time() + RETRY_S > end:
            return code, message
        time.sleep(RETRY_S)


def release(lock, owner, force=False):
    code, message = decide_release(read_holder(lock), owner, hl_running(), force, lock.exists())
    if code == OK:
        if not remove_lock(lock):
            return BUSY, "BUSY: could not delete the lock file (another process has it open). Retry."
        drop_ticket(lock, owner)
    return code, message


def lock_lines(lock):
    """The `status` lines about the lock file itself: recorded pid and whether it lives, age."""
    holder, pid, start = read_lock(lock)
    lines = []
    if pid is not None:
        lines.append(f"  pid={pid} ({'alive' if pid_alive(pid, start) else 'gone'})")
    age = lock_age(lock)
    if age is not None:
        lines.append(f"  lock age: {int(age)} s (if an acquire was cut off, run release <owner>)")
    return lines


def positive_int(text):
    value = int(text)
    if value <= 0:
        raise argparse.ArgumentTypeError("must be above 0")
    return value


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--lock", type=Path, default=None, help="lock file (default: DS_GAME_LOCK or %%LOCALAPPDATA%%)")
    sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("acquire")
    s.add_argument("owner")
    s.add_argument("--wait", type=float, default=0, metavar="MINUTES")
    s.add_argument("--pid", type=positive_int, default=None,
                   help="only for a long-running process that outlives the game and launches it straight "
                        "after acquiring: the lock counts as free once it is gone. Never a shell's pid "
                        "(Git Bash's $$ is not a Windows pid)")
    s = sub.add_parser("release")
    s.add_argument("owner")
    s.add_argument("--force", action="store_true")
    sub.add_parser("status")
    args = p.parse_args(argv)
    lock = args.lock or default_lock_file()
    if args.cmd == "status":
        problem = account_problem()
        print(f"holder={read_holder(lock)} hl_running={hl_running()} "
              f"account={'ok' if problem is None else problem} lock={lock}")
        lines = lock_lines(lock) + queue_lines(read_queue(lock) or {}, time.time())
        if lines:
            print("\n".join(lines))
        return OK
    if args.cmd == "acquire":
        code, message = acquire(lock, args.owner, args.wait, args.pid)
    else:
        code, message = release(lock, args.owner, args.force)
    print(message)
    return code


if __name__ == "__main__":
    sys.exit(main())
