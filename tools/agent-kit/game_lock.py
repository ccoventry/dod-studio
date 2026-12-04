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
Retry about once a minute or at least every 3 minutes, or you lose your turn.

What the lock can and cannot guarantee: it keeps cooperating agents apart and
checks hl.exe twice, 2 s apart, around writing the lock (a just-released holder's
game, or a Studio it started through WMI, may still be starting; a game that
appears later than that is not seen). It cannot stop a launch by something that
does not call `acquire` (the user, a tool that skips it). Every launcher should
look at hl.exe itself right before it starts one.
"""
import argparse
import json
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
SETTLE_S = 2        # gap between the two hl.exe checks around taking the lock


def default_lock_file(env=os.environ):
    """DS_GAME_LOCK, else a file under %LOCALAPPDATA% that every worktree shares."""
    if env.get("DS_GAME_LOCK"):
        return Path(env["DS_GAME_LOCK"])
    base = env.get("LOCALAPPDATA") or str(Path.home())
    return Path(base) / "dod-studio-agents" / "game.lock"


# ── Decisions (pure) ─────────────────────────────────────────────────────────

def decide_acquire(holder, owner, hl_running, account_problem):
    """(exit code, message) for `acquire`. `account_problem` is None when the
    allowed account is signed in, else why not."""
    if account_problem:
        return REFUSED, f"REFUSED: {account_problem}. Do not launch; report it."
    if holder and holder != owner:
        return BUSY, f"BUSY: held by {holder}. Wait and retry."
    if hl_running:
        whose = "your own earlier game" if holder == owner else "a game nobody here holds (maybe the user's)"
        return BUSY, f"BUSY: hl.exe is running ({whose}). Wait for it to exit."
    return OK, f"OK: {owner} holds the game lock"


def decide_release(holder, owner, hl_running, force):
    """(exit code, message) for `release`; code OK means delete the lock file."""
    if holder != owner:
        return BUSY, f"not yours (holder={holder}); nothing released"
    if hl_running and not force:
        return BUSY, "hl.exe is still running: release after your game exits (or --force if it is not yours)"
    return OK, "released"


def decide_queue(tickets, owner, now):
    """(ahead, tickets): `tickets` maps owner -> {"first": t, "last": t}. Drops
    tickets idle for DROP_S, stamps `owner`'s ticket (keeping its first ask) and
    returns who is ahead of `owner` (None when `owner` is the oldest live ask)."""
    kept = {o: dict(t) for o, t in tickets.items() if now - t["last"] <= DROP_S}
    mine = kept.get(owner)
    kept[owner] = {"first": mine["first"] if mine else now, "last": now}
    live = [(t["first"], o) for o, t in kept.items() if now - t["last"] <= LIVE_S]
    head = min(live)[1]
    return (None if head == owner else head), kept


def decide_commit(hl_before, hl_after):
    """(exit code, message) once the lock is taken: both hl.exe checks must be clear."""
    if hl_before or hl_after:
        return BUSY, "BUSY: hl.exe appeared while taking the lock (another game was starting). Wait and retry."
    return OK, ""


# ── The machine ──────────────────────────────────────────────────────────────

def hl_running():
    out = subprocess.run(["tasklist", "/FI", "IMAGENAME eq hl.exe", "/FO", "CSV", "/NH"],
                         capture_output=True, text=True).stdout
    return '"hl.exe"' in out.lower()


def account_problem():
    """None when Steam is signed into the allowed test account, else why not (game_probe's check)."""
    sys.path.insert(0, str(kit_paths.REPO / "goldsrc-hooks" / "tools"))
    import game_probe
    try:
        game_probe.check_account()
    except game_probe.Refused as why:
        return str(why)
    return None


def read_holder(lock):
    try:
        return lock.read_text(encoding="utf-8").strip().splitlines()[0] or None
    except (OSError, IndexError):
        return None


def take_lock(lock, owner):
    """Creates the lock file exclusively; False when someone else made it first."""
    lock.parent.mkdir(parents=True, exist_ok=True)
    try:
        fd = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
    except FileExistsError:
        return False
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        f.write(owner)
    return True


def queue_file(lock):
    return lock.with_name(lock.name + ".queue")


def read_queue(lock):
    try:
        data = json.loads(queue_file(lock).read_text(encoding="utf-8"))
        return {o: {"first": float(t["first"]), "last": float(t["last"])} for o, t in data.items()}
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return {}


def write_queue(lock, tickets):
    path = queue_file(lock)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    tmp.write_text(json.dumps(tickets), encoding="utf-8")
    os.replace(tmp, path)


def try_acquire(lock, owner):
    holder = read_holder(lock)
    code, message = decide_acquire(holder, owner, hl_running(), account_problem())
    if code == REFUSED:
        return code, message
    if holder != owner:
        # Asking at all earns a ticket; only the oldest live one may take a free game.
        ahead, tickets = decide_queue(read_queue(lock), owner, time.time())
        write_queue(lock, tickets)
        if code == OK and ahead:
            return BUSY, f"BUSY: WAITING: {ahead} asked first and is ahead of you. Retry in about a minute."
    if code != OK:
        return code, message
    if holder is None:
        if not take_lock(lock, owner):
            return BUSY, f"BUSY: held by {read_holder(lock)}"
        before = hl_running()
        time.sleep(SETTLE_S)
        code, why = decide_commit(before, hl_running())
        if code != OK:
            lock.unlink(missing_ok=True)  # ours: we just created it
            return code, why
    tickets = read_queue(lock)
    if tickets.pop(owner, None) is not None:
        write_queue(lock, tickets)
    return OK, message + f" ({time.strftime('%H:%M:%S')}, {lock})"


def acquire(lock, owner, wait_min=0):
    """Takes the lock for `owner`, retrying for `wait_min` minutes while BUSY. Returns (code, message)."""
    end = time.time() + wait_min * 60
    while True:
        code, message = try_acquire(lock, owner)
        if code != BUSY or time.time() + RETRY_S > end:
            return code, message
        time.sleep(RETRY_S)


def release(lock, owner, force=False):
    code, message = decide_release(read_holder(lock), owner, hl_running(), force)
    if code == OK:
        lock.unlink(missing_ok=True)
    return code, message


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--lock", type=Path, default=None, help="lock file (default: DS_GAME_LOCK or %%LOCALAPPDATA%%)")
    sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("acquire")
    s.add_argument("owner")
    s.add_argument("--wait", type=float, default=0, metavar="MINUTES")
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
        now = time.time()
        waiting = sorted((t["first"], o, now - t["last"]) for o, t in read_queue(lock).items() if now - t["last"] <= DROP_S)
        for n, (_, o, idle) in enumerate(waiting, 1):
            print(f"  queue {n}: {o} (last asked {int(idle)} s ago{'' if idle <= LIVE_S else ', not counted until it asks again'})")
        return OK
    if args.cmd == "acquire":
        code, message = acquire(lock, args.owner, args.wait)
    else:
        code, message = release(lock, args.owner, args.force)
    print(message)
    return code


if __name__ == "__main__":
    sys.exit(main())
