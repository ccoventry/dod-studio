r"""Checks on a 3-column comparison video (BEFORE | AFTER | POV, side by side).

    compare_columns.py lag <video> [--a after] [--b pov] [--max-seconds 3]
        How many frames column B is off from column A over the whole clip: the
        lag with the smallest mean squared difference wins. Meant for two
        first-person columns from the same player's eyes, which match frame for
        frame once lined up. JSON out.
    compare_columns.py drift <video> [--a after] [--b pov] [--window 0.5]
        The best lag per window, to see whether the offset changes through a clip.
    compare_columns.py scope <video>
        When each column is scoped in (the scope's black vignette fills the
        column's corners): the scope-in and scope-out frames per column.

The top tenth (labels) and bottom fifth (viewmodel, HUD) of each column are left
out of the lag. Frames are shrunk 8x, greyed and held as bytes (a 30 s 60 fps clip
of a 5760 px wide video is about 200 MB). Needs numpy and FFmpeg
(--ffmpeg, DS_FFMPEG, PATH, then Studio's ffmpeg_path setting; ffprobe beside
it). The stopwatch for these videos: `frames.py clock`.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import frames  # noqa: E402

COLUMNS = {"before": 0, "after": 1, "pov": 2}
SCALE = 8
SCOPED_BELOW = 12  # mean corner brightness under a scope's vignette


# ── Pure parts ───────────────────────────────────────────────────────────────

def lag_spans(n, max_lag, min_overlap):
    """(lag, start in A, start in B, length) for every lag whose overlap is long enough."""
    spans = []
    for lag in range(-max_lag, max_lag + 1):
        a0, b0 = max(0, -lag), max(0, lag)
        length = min(n - a0, n - b0)
        if length >= min_overlap:
            spans.append((lag, a0, b0, length))
    return spans


def window_starts(n, window, max_lag):
    """Window starts that leave room for every lag on both sides."""
    return list(range(max_lag, n - window - max_lag + 1, window))


def pick_best(errs):
    """The (error, lag) with the smallest error; a tie goes to the lag nearest 0,
    so a still scene reads as in step rather than as the largest lag tried."""
    if not errs:
        raise SystemExit("too few frames to compare")
    return min(errs, key=lambda e: (e[0], abs(e[1])))


def toggles(mask):
    """(frame, "in" | "out") wherever a per-frame scoped flag changes."""
    return [(i, "in" if mask[i] else "out") for i in range(1, len(mask)) if mask[i] != mask[i - 1]]


def ffprobe_beside(ffmpeg):
    """ffprobe in the same folder as ffmpeg, else the name alone (PATH)."""
    path = Path(ffmpeg)
    probe = path.with_name("ffprobe" + path.suffix)
    return str(probe) if path.parent != Path(".") and probe.exists() else "ffprobe"


# ── Video parts ──────────────────────────────────────────────────────────────

def probe(ffprobe, video):
    out = subprocess.run([ffprobe, "-v", "error", "-select_streams", "v:0", "-show_entries",
                          "stream=width,height,r_frame_rate", "-of", "json", str(video)],
                         capture_output=True, text=True, check=True).stdout
    stream = json.loads(out)["streams"][0]
    num, den = stream["r_frame_rate"].split("/")
    return stream["width"], stream["height"], float(num) / float(den)


def grey_frames(ffmpeg, video, width, height):
    import numpy as np
    sw, sh = width // SCALE, height // SCALE
    raw = subprocess.run([ffmpeg, "-v", "error", "-i", str(video), "-vf", f"scale={sw}:{sh},format=gray",
                          "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.uint8).reshape(-1, sh, sw)


def column(f, name):
    sh, sw = f.shape[1], f.shape[2]
    col = sw // 3
    k = COLUMNS[name]
    return f[:, sh // 10:sh - sh // 5, k * col:(k + 1) * col]


def mse(a, b):
    import numpy as np
    return float(np.mean((a.astype(np.float32) - b.astype(np.float32)) ** 2))


def best_lag(a, b, max_lag):
    n = len(a)
    errs = [(mse(a[a0:a0 + m], b[b0:b0 + m]), lag) for lag, a0, b0, m in lag_spans(n, max_lag, max(1, n // 3))]
    return pick_best(errs)


def scoped_mask(f, k):
    import numpy as np
    sh, sw = f.shape[1], f.shape[2]
    col = sw // 3
    c0, c1 = k * col, (k + 1) * col
    h0, h1 = sh // 6, sh - sh // 12
    cw, ch = (c1 - c0) // 8, (h1 - h0) // 6
    corners = np.concatenate([f[:, y:y + ch, x:x + cw].reshape(len(f), -1)
                              for y in (h0, h1 - ch) for x in (c0, c1 - cw)], axis=1)
    return corners.mean(axis=1) < SCOPED_BELOW


def load(args):
    ffmpeg = frames.ffmpeg_path(args.ffmpeg)
    width, height, fps = probe(ffprobe_beside(ffmpeg), args.video)
    return grey_frames(ffmpeg, args.video, width, height), width, height, fps


def cmd_lag(args):
    f, width, height, fps = load(args)
    a, b = column(f, args.a), column(f, args.b)
    err, lag = best_lag(a, b, int(fps * args.max_seconds))
    print(json.dumps({"file": str(args.video), "width": width, "height": height, "fps": fps,
                      "frames": len(f), "columns": [args.a, args.b], "lag_frames": lag,
                      "lag_seconds": lag / fps, "err_at_lag": err, "err_at_zero": mse(a, b)}))


def cmd_drift(args):
    f, _, _, fps = load(args)
    a, b = column(f, args.a), column(f, args.b)
    window = max(1, int(fps * args.window))
    max_lag = window
    for start in window_starts(len(f), window, max_lag):
        seg = a[start:start + window]
        errs = [(mse(seg, b[start + lag:start + lag + window]), lag) for lag in range(-max_lag, max_lag + 1)]
        err, lag = pick_best(errs)
        zero = next(e for e, l in errs if l == 0)
        print(f"t={start / fps:6.2f}s  best lag {lag:+4d} frames ({lag / fps:+.3f} s)  err {err:7.1f}  at 0: {zero:7.1f}")


def cmd_scope(args):
    f, _, _, fps = load(args)
    print(f"{args.video}: {len(f)} frames at {fps:g} fps")
    for name, k in COLUMNS.items():
        mask = scoped_mask(f, k)
        events = ", ".join(f"{kind} @ {i} ({i / fps:.3f} s)" for i, kind in toggles(mask))
        print(f"  {name.upper():6s} starts {'scoped' if mask[0] else 'unscoped'}; {events or 'no change'}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name, fn in (("lag", cmd_lag), ("drift", cmd_drift), ("scope", cmd_scope)):
        p = sub.add_parser(name)
        p.add_argument("video", type=Path)
        p.add_argument("--ffmpeg")
        if name != "scope":
            p.add_argument("--a", choices=COLUMNS, default="after")
            p.add_argument("--b", choices=COLUMNS, default="pov")
        if name == "lag":
            p.add_argument("--max-seconds", type=float, default=3.0)
        if name == "drift":
            p.add_argument("--window", type=float, default=0.5, help="seconds")
        p.set_defaults(fn=fn)
    args = parser.parse_args(argv)
    args.fn(args)


if __name__ == "__main__":
    main()
