r"""Test-only: records clips today's way and straight to HEVC NVENC, and compares them (#1863).

Not part of DoD Studio. Nothing in the app uses it and it changes no setting. It writes only
in the folders it is given, and deletes only recordings it made itself, in --rec.

    direct_nvenc.py bars   --out DIR                     no game: colours, option strings, right way up
    direct_nvenc.py record --out DIR --rec DIR --install pre --dll DLL --clips clips.json --plan PLAN
    direct_nvenc.py check  --out DIR                     no game: reads what `record` made

PLAN is one of:
    plain   five clips, four passes (today, direct, direct, today), a 60 s clip each way,
            and one short clip with the BT.709 options
    split   HLAE's split streams (world + entity): today, direct, direct, today with a green matte,
            then one short pass each way with the alpha matte
    hud     separate HUD: today (all Ut Video), then the mix (picture to NVENC, HUD to Ut Video,
            the HUD rendered to ProRes 4444 with alpha), twice
    movie   a movie project's own clips and settings, from movie_clips.py: today, direct, direct, today.
            Needs --movie; its size, rate, codecs, commands and renders at once replace the ones here

"Today" is what Studio's Render While Capturing does: HLAE records Ut Video, and every take is
rendered to ProRes 422 with Studio's own FFmpeg arguments while the next clips record. "Direct"
records HEVC NVENC -preset p4 through the same HLAE pipe and then only adds the sound (-c copy).
Before the timed passes comes a short one that loads every demo once. A pass is timed from its first START_RECORD to its last finished clip.

clips.json: [{"name": "ryanemo", "demo": "D:/copy/x.dem", "start": 605.0, "length": 15}, ...];
start is the demo player's clock in seconds. {"use": "long"} marks the 60 s clip.

Needs Windows, numpy, FFmpeg with hevc_nvenc and libvmaf, and goldsrc-hooks/tools/game_probe.py,
which starts and ends the game and refuses any Steam account but the allowed one.
"""
import argparse
import ctypes
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import wave
from pathlib import Path

import numpy as np

REPO = Path(__file__).resolve().parents[2]
PROBE = REPO / "goldsrc-hooks" / "tools" / "game_probe.py"
NO_WINDOW = 0x08000000 if os.name == "nt" else 0
FPS = 300
W, H = 2560, 1440
FFMPEG = "ffmpeg"
MOVIE = None


def hlae_in():
    """What HLAE puts in front of the options (AfxHookGoldSrc, `mirv_movie_ffmpeg ... options`)."""
    return ["-f", "rawvideo", "-pixel_format", "bgr24", "-framerate", str(FPS), "-video_size", f"{W}x{H}",
            "-i", "pipe:0", "-vf", "setsar=sar=1/1,vflip"]


def use_movie(path):
    """A movie's own settings in place of the ones above."""
    global MOVIE, W, H, FPS, UT, PRORES
    MOVIE = json.loads(Path(path).read_text(encoding="utf-8"))
    W, H, FPS = MOVIE["width"], MOVIE["height"], MOVIE["fps"]
    UT, PRORES = MOVIE["capture_args"], MOVIE["render_args"]


UT = "-c:v utvideo -pix_fmt gbrp"
NVENC = "-c:v hevc_nvenc -preset p4 -tune hq -rc constqp -qp 15"
P4 = f"{NVENC} -pix_fmt yuv420p -tag:v hvc1"
P4_EXACT = f"{NVENC} -sws_flags accurate_rnd+full_chroma_int -pix_fmt yuv420p -tag:v hvc1"
P4_G30 = f"{NVENC} -g 30 -pix_fmt yuv420p -tag:v hvc1"
# A second -vf replaces HLAE's, so its vflip and setsar have to be in here again: without them
# the picture would be upside down.
TO_709 = ("scale=out_color_matrix=bt709:out_range=tv,"
          "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv")
P4_709 = f"{NVENC} -vf setsar=sar=1/1,vflip,{TO_709} -pix_fmt yuv420p -tag:v hvc1"
PRORES = ["-c:v", "prores_aw", "-profile:v", "2", "-pix_fmt", "yuv422p10le"]
HUD_RENDER = ["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"]
HUD_MERGE = "[1:v]format=gbrp,extractplanes=r[alpha];[0:v][alpha]alphamerge[hud]"


def run(args, **kw):
    r = subprocess.run([str(a) for a in args], capture_output=True, creationflags=NO_WINDOW, **kw)
    if r.returncode:
        raise RuntimeError(f"{Path(str(args[0])).name} failed ({r.returncode}): {r.stderr.decode('utf-8', 'replace')[-600:]}")
    return r


def ffprobe(path, entries, extra=()):
    exe = str(Path(FFMPEG).with_name("ffprobe" + Path(FFMPEG).suffix)) if os.path.dirname(FFMPEG) else "ffprobe"
    r = run([exe, "-v", "error", "-select_streams", "v:0", *extra, "-show_entries", entries, "-of", "json", path])
    got = json.loads(r.stdout)
    return got["streams"][0] if got.get("streams") else {}


def frame_total(path, count=False):
    """The frames in a file: from its header, or counted packet by packet."""
    if count:
        return int(ffprobe(path, "stream=nb_read_packets", ["-count_packets"])["nb_read_packets"])
    return int(ffprobe(path, "stream=nb_frames").get("nb_frames") or 0)


def save(out, name, data):
    (Path(out) / name).write_text(json.dumps(data, indent=1), encoding="utf-8")


# ---- Pictures as numbers ------------------------------------------------------------


def seek_to(frame):
    """A quarter of a frame early: at half a frame, an AVI's coarse clock rounds to the frame before."""
    return ["-ss", f"{(frame - 0.25) / FPS:.6f}"] if frame > 0 else []


def seek_is_exact(path, frame=300):
    """Whether `seek_to` lands on the frame it names, told from a decode that never seeks."""
    whole, jumped = grey(path, 0, frame + 3)[frame - 3:], grey(path, frame, 1)[0]
    return int(np.argmin([np.mean((f - jumped) ** 2) for f in whole])) == 3


def grey(path, first, count, size=(320, 180)):
    """`count` frames from frame `first` on, small and grey."""
    w, h = size
    r = run([FFMPEG, "-v", "error", *seek_to(first), "-i", path, "-an", "-frames:v", count, "-fps_mode", "passthrough",
             "-vf", f"scale={w}:{h}:flags=area,format=gray", "-f", "rawvideo", "-"])
    a = np.frombuffer(r.stdout, np.uint8)
    return a[:len(a) // (w * h) * w * h].reshape(-1, h, w).astype(np.float32)


def picture_lag(a, b, at, count=240, reach=60, size=(320, 180)):
    """How many frames later than in `a` the same picture comes in `b`, around frame `at`:
    (best, lowest, highest): the last two are the shifts that fit as well (within 5%)."""
    first = max(0, at - reach)
    pa = grey(a, at, count, size)
    pb = grey(b, first, count + 2 * reach, size)
    fits = {}
    for shift in range(-reach, reach + 1):
        lo = at + shift - first
        if lo < 0 or lo + len(pa) > len(pb):
            continue
        fits[shift] = float(np.mean((pa - pb[lo:lo + len(pa)]) ** 2))
    if not fits:
        return None
    least = min(fits.values())
    near = [s for s, v in fits.items() if v <= least * 1.05 + 1e-3]
    return {"best": min(fits, key=fits.get), "from": min(near), "to": max(near), "error": round(least, 2),
            "typical_error": round(float(np.median(list(fits.values()))), 2)}


def sound(path):
    with wave.open(str(path), "rb") as f:
        a = np.frombuffer(f.readframes(f.getnframes()), np.int16).reshape(-1, f.getnchannels())
        return a.mean(axis=1).astype(np.float32), f.getframerate()


def sound_lag(a, b, at, seconds=4.0, reach=0.3):
    """How many ms later than in `a` the same sound comes in `b`, around second `at`, and how well it fits (0 to 1)."""
    (sa, rate), (sb, _) = sound(a), sound(b)
    n, r, i = int(seconds * rate), int(reach * rate), int(at * rate)
    i = max(i, r)
    x, y = sa[i:i + n], sb[i - r:i + n + r]
    if len(x) < n or len(y) < n + 2 * r or not x.any():
        return None
    x = x - x.mean()
    size = 1 << (len(y) + n).bit_length()
    corr = np.fft.irfft(np.fft.rfft(y, size) * np.conj(np.fft.rfft(x, size)), size)[:2 * r + 1]
    power = np.concatenate([[0.0], np.cumsum(y.astype(np.float64) ** 2)])
    norm = np.sqrt((power[n:n + 2 * r + 1] - power[:2 * r + 1]) * float((x ** 2).sum())) + 1e-9
    fit = corr / norm
    k = int(np.argmax(fit))
    return {"ms": round((k - r) * 1000 / rate, 2), "fit": round(float(fit[k]), 3)}


def repeats(path):
    """The frames that are an exact copy of the one before."""
    r = run([FFMPEG, "-v", "error", "-i", path, "-an", "-f", "framemd5", "-"])
    sums = [line.split(b",")[-1].strip() for line in r.stdout.splitlines() if line and not line.startswith(b"#")]
    return [i for i in range(1, len(sums)) if sums[i] == sums[i - 1]], len(sums)


def through_pipe(src, options, dst, frames=None, view=None):
    """`src` through FFmpeg as HLAE would send it: raw bgr24, bottom row first."""
    cut = ["-frames:v", str(frames)] if frames else []
    decode = subprocess.Popen([FFMPEG, "-v", "error", "-i", str(src), *cut, "-an", "-vf", "vflip", "-f", "rawvideo",
                               "-pix_fmt", "bgr24", "-"], stdout=subprocess.PIPE, creationflags=NO_WINDOW)
    r = subprocess.run([FFMPEG, "-y", "-v", "error", *hlae_in(), *options.split(), str(dst)], stdin=decode.stdout,
                       capture_output=True, creationflags=NO_WINDOW)
    decode.stdout.close()
    if decode.wait() or r.returncode:
        raise RuntimeError(f"{Path(dst).name}: {r.stderr.decode('utf-8', 'replace')[-600:]}")


# ---- bars: colours and options, no game ---------------------------------------------


def codes(path, spots):
    """The Y, Cb and Cr a file stores at each spot, with no matrix conversion."""
    r = run([FFMPEG, "-v", "error", "-i", path, "-frames:v", "1", "-vf", "format=yuv444p10le", "-f", "rawvideo", "-"])
    a = np.frombuffer(r.stdout, np.uint16).reshape(3, H, W).astype(np.float32) / 4
    return [[round(float(a[p, y - 8:y + 8, x - 8:x + 8].mean()), 1) for p in range(3)] for x, y in spots]


def bars(a):
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    src = out / "bars.avi"
    run([FFMPEG, "-y", "-v", "error", "-f", "lavfi", "-i", f"smptehdbars=size={W}x{H}:rate={FPS}:duration=1", *UT.split(), src])
    today = out / "bars_today.mov"
    run([FFMPEG, "-y", "-v", "error", "-i", src, *PRORES, today])
    right = out / "bars_today_709.mov"
    run([FFMPEG, "-y", "-v", "error", "-i", src, "-vf", TO_709, *PRORES, right])
    files = {"today (ProRes 422)": today, "ProRes 422, BT.709": right}
    for name, options, file in (("direct", P4, "bars_direct.mp4"), ("direct, exact conversion", P4_EXACT, "bars_direct_exact.mp4"),
                                ("direct, BT.709", P4_709, "bars_direct_709.mp4")):
        through_pipe(src, options, out / file)
        files[name] = out / file
    # The middles of the seven tall bars, and a spot in the bottom band that isn't in the top one.
    spots = [(int(W * (0.125 + 0.75 * (i + 0.5) / 7)), H // 4) for i in range(7)] + [(int(W * 0.3), int(H * 0.9))]
    result = {name: {"codes": codes(path, spots),
                     "tags": ffprobe(path, "stream=color_range,color_space,color_primaries,color_transfer,level,profile"),
                     "frames": frame_total(path, count=True)} for name, path in files.items()}

    def worst(x, y):
        return round(max(abs(p - q) for s, t in zip(result[x]["codes"], result[y]["codes"]) for p, q in zip(s, t)), 1)

    result["largest difference"] = {
        "direct against today": worst("direct", "today (ProRes 422)"),
        "direct, exact conversion against today": worst("direct, exact conversion", "today (ProRes 422)"),
        "direct BT.709 against ProRes BT.709": worst("direct, BT.709", "ProRes 422, BT.709"),
        "today against BT.709 (how big the known shift is)": worst("today (ProRes 422)", "ProRes 422, BT.709"),
    }
    save(out, "bars.json", result)
    print(json.dumps(result["largest difference"], indent=1))
    for name, got in result.items():
        if "tags" in got:
            print(f"{name}: {got['frames']} frames, {got['tags']}")


# ---- record -------------------------------------------------------------------------


class Load:
    """CPU, graphics card and encoder use, once a second, in load.csv."""

    def __init__(self, out):
        self.rows, self.stop = [], threading.Event()
        self.gpu = None
        try:
            self.gpu = subprocess.Popen(["nvidia-smi", "dmon", "-s", "u", "-d", "1"], stdout=subprocess.PIPE, text=True,
                                        creationflags=NO_WINDOW)
            threading.Thread(target=self._gpu, daemon=True).start()
        except OSError:
            pass
        self.last_gpu = (None, None)
        self.out = out
        threading.Thread(target=self._cpu, daemon=True).start()

    def _gpu(self):
        for line in self.gpu.stdout:
            parts = line.split()
            if parts and parts[0].isdigit() and len(parts) >= 4:
                self.last_gpu = (parts[1], parts[3])

    def _cpu(self):
        def times():
            v = [ctypes.c_ulonglong() for _ in range(3)]
            ctypes.windll.kernel32.GetSystemTimes(*(ctypes.byref(x) for x in v))
            return [x.value for x in v]
        before = times()
        while not self.stop.wait(1):
            now = times()
            idle, total = now[0] - before[0], now[1] - before[1] + now[2] - before[2]
            before = now
            self.rows.append((time.time(), round(100 * (1 - idle / total)) if total else 0, *self.last_gpu))

    def mean(self, start, end):
        rows = [r for r in self.rows if start <= r[0] <= end]

        def avg(i):
            got = [float(r[i]) for r in rows if r[i] not in (None, "-")]
            return round(sum(got) / len(got)) if got else None
        return {"cpu": avg(1), "gpu": avg(2), "encoder": avg(3)}

    def close(self):
        self.stop.set()
        if self.gpu:
            self.gpu.kill()
        (self.out / "load.csv").write_text("time,cpu,gpu,encoder\n" + "\n".join(",".join(map(str, r)) for r in self.rows), encoding="utf-8")


class Console:
    """The game's console log from here on, each line with the time it was seen."""

    def __init__(self, path):
        self.path, self.lines, self.buf = path, [], b""
        self.at = path.stat().st_size if path.exists() else 0

    def poll(self):
        if not self.path.exists():
            return
        if self.path.stat().st_size < self.at:
            self.at = 0
        with open(self.path, "rb") as f:
            f.seek(self.at)
            data = f.read()
        self.at += len(data)
        now = time.time()
        self.buf += data
        *whole, self.buf = self.buf.split(b"\n")
        self.lines += [(now, line.decode("utf-8", "replace").strip()) for line in whole]


def streams_of(kind):
    return {"plain": ["all"], "movie": ["all"], "split": ["world", "entity"], "hud": ["all", "hudcolor", "hudalpha"]}[kind]


def option_lines(p):
    """The console lines that set HLAE up for a pass."""
    def line(stream, options, file):
        return f'mirv_movie_ffmpeg {stream} options "{options} {{QUOTE}}{{AFX_STREAM_PATH}}\\{file}{{QUOTE}}"'
    lines = [f"mirv_movie_fps {FPS}", "ds_capture_run_in_background 1", "ds_capture_stay_behind 1",
             f"mirv_movie_splitstreams {3 if p['streams'] == 'split' else 0}",
             f"mirv_movie_separate_hud {1 if p['streams'] == 'hud' else 0}", "mirv_movie_ffmpeg all enabled 1"]
    lines += p.get("commands", [])
    # The movie's own come first, so none can undo what the recording needs.
    if MOVIE:
        lines = MOVIE["lines"] + lines + ["mirv_movie_export_sound 1"]
    if p["way"] == "today":
        return lines + [line("all", UT, "video.avi")]
    lines.append(line("all", p.get("options", P4), "video.mp4"))
    if p["streams"] == "hud":
        # HLAE keeps the options per stream, so the HUD's two can differ from the picture's.
        lines += [line("hudColor", UT, "video.avi"), line("hudAlpha", UT, "video.avi")]
    return lines


def batch_file(p, rec):
    """The pass as a `ds_capture_batch` file (goldsrc-hooks/src/batch.rs)."""
    rows = ["dodstudio-batch 1"]
    timed = MOVIE["timed"] if MOVIE else []
    # The seek lands before the first timed command, and the demo plays on past the last.
    # A kill's line in the feed has to go before the recording starts, as it does in Studio.
    settle = 8 if MOVIE else 5
    for i, c in enumerate(p["clips"]):
        s, e = c["start"], c["start"] + c["length"]
        rows.append(f"demo\t{c['demo']}")
        rows += [f"init\t{x}" for x in option_lines(p)]
        rows.append(f'init\tmirv_movie_filename "{rec / p["name"] / c["name"]}"')
        # Studio counts them from the first and the last kill, not from the clip's ends.
        at = [(c["last_kill"] + t["offset"] if t["after"] else c["first_kill"] - t["offset"], t["command"]) for t in timed]
        rows += [f"at\t{when:.3f}\t{command}" for when, command in at]
        rows += [f"seek\t0.000\t{min([s - settle] + [when - 1 for when, _ in at]):.3f}",
                 f'at\t0.000\techo "[dod-studio] DEMO_START {i + 1} {len(p["clips"])} 1"',
                 f'at\t0.000\techo "[dod-studio] NEXT_CLIP {i + 1} {len(p["clips"])} 1 1"',
                 f"at\t{s - 1:.3f}\tstopsound",
                 f"at\t{s:.3f}\tmirv_recordmovie_start", f"at\t{s:.3f}\tstopsound",
                 f'at\t{s:.3f}\techo "[dod-studio] START_RECORD - Tick {i + 1}"',
                 f"at\t{e:.3f}\tmirv_recordmovie_stop", f'at\t{e:.3f}\techo "[dod-studio] STOP_RECORD - Tick {i + 1}"',
                 f"next\t{max([e + 1] + [when + 0.5 for when, _ in at]):.3f}"]
    # Studio ends the game after the last clip, so the demo mustn't play on beside the last renders.
    rows.append("end\tdisconnect")
    rows.append(f"end\techo DIRECT_NVENC_PASS_DONE_{p['name']}")
    return "\n".join(rows) + "\n"


def closed(path):
    """Whether HLAE's FFmpeg has let go of `path` (Windows refuses the rename until then)."""
    try:
        os.rename(path, path)
        return path.stat().st_size > 0
    except OSError:
        return False


def finish_jobs(p, clip, rec, done, threads):
    """(label, command, output, recordings it replaces) for each file a recorded clip becomes."""
    take = rec / p["name"] / clip["name"] / "take0000"
    wav, base = take / "sound.wav", done / f"{p['name']}-{clip['name']}"
    jobs = []

    def prores(stream):
        src, dst = take / stream / "video.avi", Path(f"{base}-{stream}.mov")
        return (stream, [FFMPEG, "-y", "-v", "error", "-i", src, "-i", wav, *PRORES, "-threads", threads, "-c:a", "pcm_s16le",
                         "-shortest", dst], dst, [src])

    def mux(stream):
        src, dst = take / stream / "video.mp4", Path(f"{base}-{stream}.mov")
        return (stream, [FFMPEG, "-y", "-v", "error", "-i", src, "-i", wav, "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-tag:v", "hvc1",
                         "-c:a", "copy", dst], dst, [src])

    def hud():
        colour, alpha = take / "hudcolor" / "video.avi", take / "hudalpha" / "video.avi"
        dst = Path(f"{base}-hud.mov")
        return ("hud", [FFMPEG, "-y", "-v", "error", "-i", colour, "-i", alpha, "-i", wav, "-filter_complex", HUD_MERGE, "-map", "[hud]",
                        "-map", "2:a", *HUD_RENDER, "-threads", threads, "-c:a", "pcm_s16le", "-shortest", dst], dst, [colour, alpha])

    for stream in streams_of(p["streams"]):
        if stream == "hudcolor":
            jobs.append(hud())
        elif stream != "hudalpha":
            jobs.append(prores(stream) if p["way"] == "today" else mux(stream))
    return jobs


def make_plan(name, clips, renders, beside):
    short = [c for c in clips if c.get("use") != "long"]
    long = [c for c in clips if c.get("use") == "long"]

    def p(label, way, streams, some, **more):
        return {"name": label, "way": way, "streams": streams, "clips": some, "renders": renders, "beside": beside, **more}

    # Loads every demo and map once, so the first timed pass isn't the only one that waits for the disk.
    streams = name
    warm = p("warmup", "direct", "plain" if name == "movie" else streams, [{**c, "length": 2} for c in short])
    if name == "plain":
        plan = [warm, p("today1", "today", "plain", short), p("direct1", "direct", "plain", short),
                p("direct2", "direct", "plain", short), p("today2", "today", "plain", short),
                p("long-direct", "direct", "plain", long, keep=True), p("long-today", "today", "plain", long, keep=True, no_finish=True),
                p("colour709", "direct", "plain", [{**short[0], "length": 3}], options=P4_709, keep=True)]
        # One lossless clip stays for the picture check.
        plan[1]["keep_clip"] = short[0]["name"]
        return plan
    if name == "movie":
        # The first pass each way stays on disk for the picture check.
        return [warm, p("today1", "today", "plain", short, keep=True, keep_renders=True), p("direct1", "direct", "plain", short, keep=True),
                p("direct2", "direct", "plain", short), p("today2", "today", "plain", short)]
    if name == "split":
        green = ["mirv_matte_method 1", "mirv_matte_setcolor 0 255 0"]
        alpha = ["mirv_matte_method 2"]
        return [warm, p("today1", "today", "split", short, commands=green, keep_clip=short[0]["name"]),
                p("direct1", "direct", "split", short, commands=green), p("direct2", "direct", "split", short, commands=green),
                p("today2", "today", "split", short, commands=green),
                p("alpha-today", "today", "split", short[:1], commands=alpha, keep=True),
                p("alpha-direct", "direct", "split", short[:1], commands=alpha, keep=True)]
    return [warm, p("today1", "today", "hud", short, keep_clip=short[0]["name"]), p("direct1", "direct", "hud", short, keep=True),
            p("direct2", "direct", "hud", short), p("today2", "today", "hud", short)]


def record_pass(p, a, probe, pid, console, load):
    # On the same fast drive as the recordings, for both ways.
    rec, done = Path(a.rec), Path(a.rec) / "finished"
    done.mkdir(parents=True, exist_ok=True)
    text = Path(a.out) / f"batch-{p['name']}.txt"
    text.write_text(batch_file(p, rec), encoding="utf-8")
    waiting, clips, turn = [], {}, threading.Condition()
    state = {"running": 0, "recording": True, "over": False}

    def share():
        """Renders at once and threads each, as Studio sets them: fewer beside a capture, and once
        nothing records, all the machine's threads between the renders that run (render_slots.rs, thread_share.rs)."""
        cpus = os.cpu_count() or 2
        if state["recording"]:
            return p["beside"], max(1, cpus // p["renders"])
        return p["renders"], max(1, cpus // max(1, min(p["renders"], state["running"] + len(waiting))))

    def work():
        while True:
            with turn:
                while not state["over"] and not (waiting and state["running"] < share()[0]):
                    turn.wait(0.2)
                if not waiting:
                    return
                threads = share()[1]
                clip, label = waiting.pop(0)
                state["running"] += 1
            entry = {"queued": clips[clip["name"]]["stop"], "threads": threads}
            try:
                _, cmd, dst, sources = next(x for x in finish_jobs(p, clip, rec, done, threads) if x[0] == label)
                entry["file"] = str(dst)
                end = time.time() + 120
                while not all(closed(s) for s in sources):
                    if time.time() > end:
                        raise RuntimeError(f"{sources} never finished writing")
                    time.sleep(0.1)
                entry["recorded_bytes"] = sum(s.stat().st_size for s in sources)
                entry["recorded_frames"] = [frame_total(s) for s in sources]
                entry["started"] = time.time()
                run(cmd)
                entry["ended"] = time.time()
                entry["frames"], entry["bytes"] = frame_total(dst), dst.stat().st_size
                keep = p.get("keep") or p.get("keep_clip") == clip["name"]
                # `-shortest` may end a render a frame early with the sound, as in Studio.
                if not keep and entry["frames"] >= entry["recorded_frames"][0] - 2:
                    for s in sources:
                        assert rec in s.parents
                        s.unlink()
            except Exception as why:  # noqa: BLE001 - it goes in the results, and the test goes on
                entry["error"] = str(why)
            with turn:
                clips[clip["name"]]["files"][label] = entry
                state["running"] -= 1
                turn.notify_all()

    workers = [threading.Thread(target=work, daemon=True) for _ in range(p["renders"])]
    for t in workers:
        t.start()
    seen, sent = len(console.lines), time.time()
    err = probe.send_commands(pid, [f'ds_capture_batch start "{text}"'])
    if err:
        return {"name": p["name"], "error": err}
    footage = sum(c["length"] for c in p["clips"])
    deadline, finished, problem, looked = sent + 420 + footage * 25, False, None, sent
    jobs = [x[0] for x in finish_jobs(p, p["clips"][0], rec, done, 1)]
    while not finished and not problem:
        time.sleep(0.02)
        console.poll()
        for at, line in console.lines[seen:]:
            for mark in ("START_RECORD", "STOP_RECORD"):
                m = re.search(rf"\[dod-studio\] {mark} - Tick (\d+)", line)
                if m:
                    clip = p["clips"][int(m.group(1)) - 1]
                    if mark == "START_RECORD":
                        clips[clip["name"]] = {"start": at, "length": clip["length"], "files": {}}
                    else:
                        clips[clip["name"]]["stop"] = at
                        with turn:
                            state["recording"] = clip is not p["clips"][-1]
                            if not p.get("no_finish"):
                                waiting.extend((clip, label) for label in jobs)
                            turn.notify_all()
            if f"DIRECT_NVENC_PASS_DONE_{p['name']}" in line:
                finished = True
        seen = len(console.lines)
        # Asking whether the game runs starts a program, so not on every turn.
        if time.time() - looked > 5:
            looked = time.time()
            if not probe.alive(pid):
                problem = "the game has gone"
        if time.time() > deadline:
            problem = "the pass took too long"
    recorded = time.time()
    with turn:
        state.update(recording=False, over=True)
        turn.notify_all()
    for t in workers:
        t.join()
    if not problem and sum("stop" in c for c in clips.values()) < len(p["clips"]):
        problem = "not every clip was recorded (a demo didn't load, or ended early)"
    # A clip that never got finished would make the pass look fast.
    failed = [f["error"] for c in clips.values() for f in c["files"].values() if "error" in f]
    if failed and not problem:
        problem = f"a clip was not finished: {failed[0][:300]}"
    result = {"name": p["name"], "way": p["way"], "streams": p["streams"], "footage": footage, "problem": problem,
              "options": option_lines(p)[len(MOVIE["lines"]) if MOVIE else 0:], "clips": clips}
    whole = [c for c in clips.values() if "stop" in c]
    for c in whole:
        c["seconds"] = round(c["stop"] - c["start"], 2)
        c["load"] = load.mean(c["start"], c["stop"])
    ends = [f["ended"] for c in whole for f in c["files"].values() if "ended" in f]
    if whole:
        first = min(c["start"] for c in whole)
        result["capture_seconds"] = round(sum(c["seconds"] for c in whole), 1)
        result["recording_done_after"] = round(max(c["stop"] for c in whole) - first, 1)
        result["everything_done_after"] = round(max(ends) - first, 1) if ends else None
        order = sorted(whole, key=lambda c: c["start"])
        result["between_clips"] = round(sum(b["start"] - a["stop"] for a, b in zip(order, order[1:])), 1)
    look_and_count(p, clips, Path(a.out))
    print(f"{p['name']}: {len(whole)} of {len(p['clips'])} clips, recording {result.get('capture_seconds')} s for {footage} s, "
          f"all finished after {result.get('everything_done_after')} s, {problem or 'ok'} (wall {recorded - sent:.0f} s)", flush=True)
    return result


def note_pid(out, what, pid):
    """For whoever has to end this run from outside."""
    with open(Path(out) / "pids.txt", "a", encoding="utf-8") as f:
        f.write(f"{pid} {what}\n")
    print(f"PID {pid} {what}", flush=True)


def look_and_count(p, clips, out):
    """Between passes, untimed: a picture from the middle of every finished clip, how bright it is and
    whether it moves, its frames counted packet by packet, and today's big renders deleted after that."""
    (out / "look").mkdir(exist_ok=True)
    for name, c in clips.items():
        for label, f in c["files"].items():
            if "error" in f:
                continue
            path = Path(f["file"])
            try:
                f["counted"] = frame_total(path, count=True)
                middle = f["counted"] // 2
                run([FFMPEG, "-y", "-v", "error", *seek_to(middle), "-i", path, "-an", "-frames:v", "1", "-vf", "scale=960:-2",
                     out / "look" / f"{name}-{label}-{p['name']}.png"])
                seen = grey(path, max(0, middle - 60), 120)
                f["bright"], f["moves"] = round(float(seen.mean()), 1), round(float(np.abs(np.diff(seen[::10], axis=0)).mean()), 2)
                if p["way"] == "today" and label != "hud" and not p.get("keep_renders"):
                    path.unlink()
            except Exception as why:  # noqa: BLE001
                f["error"] = str(why)


def record(a):
    sys.path.insert(0, str(PROBE.parent))
    import game_probe as probe
    out, rec = Path(a.out).resolve(), Path(a.rec).resolve()
    if " " in str(out) or " " in str(rec):
        sys.exit("--out and --rec can't have a space in their path")
    if rec.exists() and any(rec.iterdir()):
        sys.exit(f"{rec} isn't empty: name a new folder")
    if (out / "record.json").exists() or (out / "probe").exists():
        # An earlier try's hook log would be read as this one's.
        sys.exit(f"{out} holds an earlier run: name a new --out too")
    out.mkdir(parents=True, exist_ok=True)
    rec.mkdir(parents=True, exist_ok=True)
    a.out, a.rec = str(out), str(rec)
    clips = json.loads(Path(a.clips).read_text(encoding="utf-8"))
    if MOVIE:
        a.install, a.renders, a.while_capturing = MOVIE["install"], MOVIE["renders"], MOVIE["while_capturing"]
    plan = make_plan(a.plan, clips, a.renders, min(a.renders, a.while_capturing))
    if a.only:
        plan = [p for p in plan if p["name"] in a.only.split(",")]
    for p in plan:
        for c in p["clips"]:
            if not Path(c["demo"]).is_file():
                sys.exit(f"demo not found: {c['demo']}")
    if MOVIE and shutil.disk_usage(rec).free < MOVIE["needs_gb"] * 1e9:
        sys.exit(f"the recordings need about {MOVIE['needs_gb']} GB free on that drive")
    before = set(probe.pids_named("hl.exe"))
    if before:
        sys.exit("a game is running already: nothing was started")
    console = Console(probe.INSTALLS[a.install] / "qconsole.log")
    log = open(out / "probe.log", "wb")
    env = {k: v for k, v in os.environ.items() if k not in ("DOD_STUDIO_LOG_DIR", "DOD_STUDIO_DATA_DIR")}
    # With `developer` on, FFmpeg's own warnings show in the picture.
    more = ["--game", MOVIE["game_folder"]] if MOVIE else []
    developer = "" if MOVIE else " +developer 1"
    game = subprocess.Popen([sys.executable, "-I", str(PROBE), "--install", a.install, "--dll", a.dll, *more, "--addons", "--demoedit",
                             "--width", str(W), "--height", str(H), "--out", str(out / "probe"),
                             "--launch-args", "-dodstudio_start_behind +ds_capture_run_in_background 1 +ds_capture_stay_behind 1" + developer,
                             "--step", "wait 10", "--step", "listen_events", "--step", "cmd ds_capture_batch away",
                             "--step", "cmd echo DIRECT_NVENC_READY",
                             "--step", f"waitfor DIRECT_NVENC_ALL_DONE {a.limit * 60}"],
                            stdout=log, stderr=subprocess.STDOUT, env=env, creationflags=NO_WINDOW)
    note_pid(out, "game_probe.py", game.pid)
    results, load = {"install": a.install, "size": [W, H, FPS], "plan": a.plan, "renders": a.renders, "while_capturing": a.while_capturing, "cpus": os.cpu_count(), "passes": []}, Load(out)
    pid = None
    try:
        end = time.time() + 180
        while time.time() < end and game.poll() is None:
            time.sleep(0.5)
            console.poll()
            if any("DIRECT_NVENC_READY" in line for _, line in console.lines):
                break
            # Only a game that game_probe.py has started: it says so by still running (it stops at once
            # when a game was there already).
            if pid is None and game.poll() is None and (new := set(probe.pids_named("hl.exe"))) and len(new) == 1:
                pid = new.pop()
                note_pid(out, "hl.exe", pid)
        if pid is None or game.poll() is not None or not any("DIRECT_NVENC_READY" in line for _, line in console.lines):
            sys.exit(f"the game didn't get ready: see {out / 'probe.log'}")
        for p in plan:
            results["passes"].append(record_pass(p, a, probe, pid, console, load))
            save(out, "record.json", results)
            if results["passes"][-1].get("problem") or results["passes"][-1].get("error"):
                print("stopped early", flush=True)
                break
    finally:
        if pid is not None and probe.alive(pid):
            probe.send_commands(pid, ["echo DIRECT_NVENC_ALL_DONE"])
        try:
            game.wait(60)
        except subprocess.TimeoutExpired:
            print("game_probe is still running: end it and the game by their PIDs", flush=True)
        load.close()
        log.close()
    results["clip_summaries"] = clip_summaries(out)
    save(out, "record.json", results)
    speed(results)


def clip_summaries(out):
    """The hook's own frame count for every clip, in the order they were recorded."""
    found = []
    for path in sorted(Path(out).glob("probe/dod-studio/logs/dodstudio_goldsrc_hooks_*.log")):
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            if "CLIP_SUMMARY" in line:
                found.append({k: v for k, _, v in (part.partition("=") for part in line.split("\t")[1:])})
    return found


def speed(results):
    """The two ways side by side: how long until every clip is ready for VEGAS."""
    by = {}
    for p in results["passes"]:
        if p.get("everything_done_after") and not p.get("problem") and p["name"].rstrip("12") in ("today", "direct"):
            by.setdefault(p["way"], []).append(p)
    if len(by) < 2:
        print("speed: not both ways ran")
        return None
    got = {}
    for way, ps in by.items():
        got[way] = {"finished_x": [round(p["everything_done_after"] / p["footage"], 2) for p in ps],
                    "recording_x": [round(p["capture_seconds"] / p["footage"], 2) for p in ps]}
    a, b = got["today"], got["direct"]
    got["finished: direct / today"] = round(np.mean(b["finished_x"]) / np.mean(a["finished_x"]), 2)
    # The same with the seconds between clips (loading the next demo) taken out of both.
    bare = {way: np.mean([(p["everything_done_after"] - p["between_clips"]) / p["footage"] for p in ps]) for way, ps in by.items()}
    got["the same without the time between clips"] = round(bare["direct"] / bare["today"], 2)
    got["worst pair"] = round(max(b["finished_x"]) / min(a["finished_x"]), 2)
    names = [n for n in by["today"][0]["clips"]]
    got["recording per clip: direct / today"] = {
        n: round(np.mean([p["clips"][n]["seconds"] for p in by["direct"] if "seconds" in p["clips"].get(n, {})])
                 / np.mean([p["clips"][n]["seconds"] for p in by["today"] if "seconds" in p["clips"].get(n, {})]), 2) for n in names}
    results["speed"] = got
    print(json.dumps(got, indent=1), flush=True)
    return got


# ---- check --------------------------------------------------------------------------


def clip_at(p, clip, stream, rec):
    ext = "avi" if p["way"] == "today" or stream.startswith("hud") else "mp4"
    return rec / p["name"] / clip / "take0000" / stream / f"video.{ext}"


def vmaf(test, ref, folder, frames=900):
    # The log's path is relative: a drive letter's colon would end the option.
    graph = (f"[0:v]trim=end_frame={frames},format=yuv444p10le,settb=1/{FPS},setpts=N[d];[1:v]trim=end_frame={frames},format=yuv444p10le,"
             f"settb=1/{FPS},setpts=N[r];[d][r]libvmaf=log_fmt=json:log_path=vmaf.json:n_subsample=2:n_threads=8:feature=name=float_ssim|name=psnr")
    run([FFMPEG, "-v", "error", "-i", test, "-i", ref, "-lavfi", graph, "-f", "null", "-"], cwd=folder)
    m = json.loads((Path(folder) / "vmaf.json").read_text())["pooled_metrics"]
    return {"vmaf": round(m["vmaf"]["mean"], 2), "ssim": round(m["float_ssim"]["mean"], 5), "psnr_y": round(m["psnr_y"]["mean"], 2)}


def cut(src, dst, frames=900, first=0):
    run([FFMPEG, "-y", "-v", "error", *seek_to(first), "-i", src, "-an", "-c", "copy", "-frames:v", frames, dst])
    return dst


def matte(frames, green):
    """0 (cut away) to 1 (kept): how far a pixel is from the matte's green, or how bright it is."""
    f = frames.astype(np.float32)
    if not green:
        return f.mean(axis=-1) / 255
    return 1 - np.clip((f[..., 1] - np.maximum(f[..., 0], f[..., 2])) / 255, 0, 1)


def matte_check(lossless, out, green):
    """A mask made from the lossless entity stream against one from today's render and from direct NVENC, same frames."""
    src = cut(lossless, out / f"matte-src{'' if green else '-alpha'}.avi", 300)
    today, direct = out / "matte-today.mov", out / "matte-direct.mp4"
    run([FFMPEG, "-y", "-v", "error", "-i", src, *PRORES, today])
    through_pipe(src, P4, direct)
    got, total = {}, {}
    for i in range(10):
        ref = matte(rgb_frame(src, i * 30), green)
        # Within two pixels of an edge: where the mask isn't the same as its neighbours'.
        hard = ref > 0.5
        edge = np.zeros_like(hard)
        for dy, dx in ((0, 1), (1, 0), (0, 2), (2, 0)):
            d = hard ^ np.roll(hard, (dy, dx), (0, 1))
            edge |= d | np.roll(d, (-dy, -dx), (0, 1))
        total["edge"] = total.get("edge", 0) + int(edge.sum())
        for name, path in (("today", today), ("direct", direct)):
            off = np.abs(matte(rgb_frame(path, i * 30), green) - ref)
            g = got.setdefault(name, {"sum": 0.0, "wrong": 0, "flat": 0.0})
            g["sum"] += float(off[edge].sum())
            g["wrong"] += int((off[edge] > 0.25).sum())
            g["flat"] = max(g["flat"], float(np.percentile(off[~edge], 99.9)))
    if not total["edge"]:
        return {"error": "nothing but matte in these frames: pick a moment with players in view"}
    r = {n: {"mean error at edges": round(g["sum"] / total["edge"], 4), "edge pixels off by a quarter or more": round(g["wrong"] / total["edge"], 4),
             "away from edges (99.9% are within)": round(g["flat"], 3)} for n, g in got.items()}
    r["direct / today at edges"] = round(got["direct"]["sum"] / max(got["today"]["sum"], 1e-9), 2)
    # A picture to look at: the busiest edge spot, today's file on the left, direct on the right.
    box = f"crop=480:360:{W // 2 - 240}:{H // 2 - 180},scale=iw*2:ih*2:flags=neighbor"
    run([FFMPEG, "-y", "-v", "error", "-i", today, "-i", direct, "-lavfi", f"[0:v]{box},format=rgb24[a];[1:v]{box},format=rgb24[b];[a][b]hstack",
         "-frames:v", "1", out / f"matte-{'green' if green else 'alpha'}-today-left-direct-right.png"])
    return r


def label(text, folder):
    """A drawtext filter with `text`, or nothing where FFmpeg or Windows has no font for it."""
    font = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts" / "arial.ttf"
    if not font.is_file() or b" drawtext " not in run([FFMPEG, "-hide_banner", "-filters"]).stdout:
        return "null"
    # A path with a drive letter's colon would end the option, so the font lies beside the pictures.
    if not (Path(folder) / "font.ttf").exists():
        (Path(folder) / "font.ttf").write_bytes(font.read_bytes())
    return f"drawtext=fontfile=font.ttf:text='{text}':x=12:y=12:fontsize=30:fontcolor=white:box=1:boxcolor=black@0.7:boxborderw=8"


def side_by_side(shots, folder, dst, box=None, zoom=1, stack="hstack", size=None):
    """One picture of [(what it says, file, frame)], whole or the part `box` = (x, y, w, h)."""
    inputs, graph = [], []
    for i, (text, path, n) in enumerate(shots):
        inputs += [*seek_to(n), "-i", path]
        part = f"crop={box[2]}:{box[3]}:{box[0]}:{box[1]},scale=iw*{zoom}:ih*{zoom}:flags=neighbor," if box else ""
        part += f"scale={size}:flags=lanczos," if size else ""
        graph.append(f"[{i}:v]{part}format=rgb24,{label(text, folder)},trim=end_frame=1[s{i}]")
    graph.append("".join(f"[s{i}]" for i in range(len(shots))) + f"{stack}={len(shots)}")
    run([FFMPEG, "-y", "-v", "error", *inputs, "-filter_complex", ";".join(graph), "-frames:v", "1", dst], cwd=folder)


def worst_spot(source, others, n, size=(480, 270)):
    """Where in frame `n` the copies differ most from the lossless recording."""
    ref = rgb_frame(source, n).astype(np.int16)
    off = sum(np.abs(rgb_frame(o, n).astype(np.int16) - ref).sum(axis=2) for o in others).astype(np.int64)
    w, h = size
    total = np.pad(off.cumsum(0).cumsum(1), ((1, 0), (1, 0)))
    xs, ys = np.arange(0, W - w + 1, 20), np.arange(0, H - h + 1, 20)
    block = total[ys + h][:, xs + w] - total[ys][:, xs + w] - total[ys + h][:, xs] + total[ys][:, xs]
    y, x = np.unravel_index(int(block.argmax()), block.shape)
    return int(xs[x]), int(ys[y]), w, h


def same_moment(path, picture, fps):
    """The frame of a finished video that looks most like `picture`, and how well it fits."""
    seen, best = [], None
    w, h = 320, 180
    p = subprocess.Popen([str(FFMPEG), "-v", "error", "-i", str(path), "-an", "-vf", f"scale={w}:{h}:flags=area,format=gray", "-fps_mode", "passthrough",
                          "-f", "rawvideo", "-"], stdout=subprocess.PIPE, creationflags=NO_WINDOW)
    while len(frame := p.stdout.read(w * h)) == w * h:
        seen.append(float(np.mean((np.frombuffer(frame, np.uint8).reshape(h, w).astype(np.float32) - picture) ** 2)))
    if p.wait() or not seen:
        raise RuntimeError(f"{Path(path).name} couldn't be read")
    best = int(np.argmin(seen))
    typical = float(np.median(seen))
    return {"frame": best, "at_seconds": round(best / fps, 2), "error": round(seen[best], 1), "typical_error": round(typical, 1),
            "same moment": seen[best] < typical / 2}


def rgb_frame(path, n):
    r = run([FFMPEG, "-v", "error", *seek_to(n), "-i", path, "-an", "-frames:v", "1", "-f", "rawvideo",
             "-pix_fmt", "rgb24", "-"])
    return np.frombuffer(r.stdout, np.uint8).reshape(H, W, 3)


def check(a):
    out = Path(a.out).resolve()
    results = json.loads((out / "record.json").read_text(encoding="utf-8"))
    rec = Path(a.rec).resolve()
    checks = {"install": results["install"], "plan": results["plan"], "speed": speed(results)}
    passes = {p["name"]: p for p in results["passes"]}

    def part(name, step):
        try:
            checks[name] = step()
        except Exception as why:  # noqa: BLE001 - one check that breaks mustn't hide the others
            checks[name] = {"error": str(why)}
        print(f"{name}: {json.dumps(checks[name])}", flush=True)
        save(out, "check.json", checks)

    def frames():
        """Every finished file's frames, counted, against what the hook counted while it recorded."""
        rows, summaries = [], iter(results.get("clip_summaries") or clip_summaries(out))
        for p in results["passes"]:
            for name, c in p["clips"].items():
                hook = int(next(summaries, {}).get("frames") or -1)
                for label, f in c["files"].items():
                    if "error" in f:
                        rows.append({"clip": f"{p['name']} {name} {label}", "error": f["error"]})
                        continue
                    n = f["counted"]
                    # Today's render may end a frame early with the sound (`-shortest`).
                    rows.append({"clip": f"{p['name']} {name} {label}", "file": n, "hook": hook, "ok": n == hook or (label == "hud" or p["way"] == "today") and abs(n - hook) <= 1})
        return {"wrong": [r for r in rows if not r.get("ok")], "files": len(rows)}

    part("frames", frames)

    def looks():
        got = {f"{name} {label} {p['name']}": [f.get("bright"), f.get("moves")] for p in results["passes"] for name, c in p["clips"].items() for label, f in c["files"].items()}
        dark = [k for k, (bright, moves) in got.items() if bright is None or bright < 8 and "entity" not in k and "hud" not in k or moves < 0.05]
        return {"black or still": dark, "brightness and movement": got}

    part("pictures (look at them too, in the look folder)", looks)

    def sizes():
        got = {}
        for p in results["passes"]:
            total = sum(f.get("recorded_bytes", 0) for c in p["clips"].values() for f in c["files"].values())
            ready = sum(f.get("bytes", 0) for c in p["clips"].values() for f in c["files"].values())
            got[p["name"]] = {"recorded_gb_per_minute": round(total / 1e9 / p["footage"] * 60, 1), "finished_gb_per_minute": round(ready / 1e9 / p["footage"] * 60, 1)}
        return got

    part("sizes", sizes)

    def together(pa, pb, clip, streams, starts, size=(320, 180)):
        """Picture and sound of `pb`'s recording against `pa`'s: the same shift everywhere means nothing drifts."""
        a_wav, b_wav = (rec / x["name"] / clip / "take0000" / "sound.wav" for x in (pa, pb))
        got = {}
        for s in starts:
            row = {f"picture {x}": picture_lag(clip_at(pa, clip, x, rec), clip_at(pb, clip, x, rec), int(s * FPS), size=size) for x in streams}
            row["sound"] = sound_lag(a_wav, b_wav, s)
            got[f"{s} s"] = row
        return got

    if results["plan"] == "plain" and {"long-direct", "long-today"} <= passes.keys():
        ld, lt = passes["long-direct"], passes["long-today"]
        long = next(iter(ld["clips"]))
        end = int(ld["footage"])
        part("seeking lands on the right frame", lambda: {p["name"]: seek_is_exact(clip_at(p, long, "all", rec)) for p in (lt, ld)})
        part("60 s clip, direct against today", lambda: together(lt, ld, long, ["all"], (1, end // 2, end - 5)))

        def same_length():
            got = {}
            for p in (lt, ld):
                samples, rate = sound(rec / p["name"] / long / "take0000" / "sound.wav")
                n = frame_total(clip_at(p, long, "all", rec), count=True)
                got[p["name"]] = {"frames": n, "sound_minus_picture_ms": round((len(samples) / rate - n / FPS) * 1000, 1)}
            return got

        part("60 s clip, sound as long as picture", same_length)

        def still():
            (rd, nd), (rt, nt) = (repeats(clip_at(p, long, "all", rec)) for p in (ld, lt))
            shift = checks["60 s clip, direct against today"]["1 s"]["picture all"]["best"]
            alone = [f for f in rd if not any(f - shift + k in rt for k in (-1, 0, 1))]
            return {"direct": len(rd), "today": len(rt), "shift": shift, "in direct with no match in today": alone[:50], "how many": len(alone), "frames": [nd, nt]}

        part("60 s clip, repeated frames", still)

    if results["plan"] == "plain":
        def quality():
            clip = next(iter(passes["today1"]["clips"]))
            folder = out / "quality"
            folder.mkdir(exist_ok=True)
            src = cut(clip_at(passes["today1"], clip, "all", rec), folder / "source.avi")
            today = folder / "today.mov"
            run([FFMPEG, "-y", "-v", "error", "-i", src, *PRORES, today])
            got = {"today (ProRes 422)": {**vmaf(today, src, folder), "gb_per_minute": round(today.stat().st_size / 1e9 / 3 * 60, 2)}}
            for name, options in (("direct p4", P4), ("direct p4, exact conversion", P4_EXACT), ("direct p4, a key frame every 30", P4_G30)):
                dst = folder / (re.sub(r"\W+", "-", name) + ".mp4")
                through_pipe(src, options, dst)
                got[name] = {**vmaf(dst, src, folder), "gb_per_minute": round(dst.stat().st_size / 1e9 / 3 * 60, 2)}
            return got

        part("picture, same frames", quality)

        def right_way_up():
            p = passes["colour709"]
            clip = next(iter(p["clips"]))
            mine, other = clip_at(p, clip, "all", rec), clip_at(passes["today1"], clip, "all", rec)
            x, y = grey(mine, 300, 1)[0], grey(other, 300, 1)[0]
            return {"right way up": bool(np.mean((x - y) ** 2) < np.mean((x[::-1] - y) ** 2)), "frames": frame_total(mine, count=True),
                    "tags": ffprobe(mine, "stream=color_range,color_space,color_primaries,color_transfer")}

        part("BT.709 options in the game", right_way_up)

    if results["plan"] == "movie":
        t1, d1 = passes["today1"], passes["direct1"]
        clips = {c["name"]: c for c in json.loads(Path(a.clips).read_text(encoding="utf-8"))}
        folder = out / "pictures"
        folder.mkdir(exist_ok=True)

        def held_back():
            return {p["name"]: {n: {"times its length": round(c["seconds"] / c["length"], 2), **c["load"]} for n, c in p["clips"].items() if "seconds" in c}
                    for p in results["passes"]}

        part("what held it back, per clip", held_back)
        three = 3 * FPS
        for name, c in clips.items():
            source, direct = clip_at(t1, name, "all", rec), clip_at(d1, name, "all", rec)
            whole = int(c["length"] * FPS)
            middle = whole // 2

            part(f"{name}: sound and picture, direct against today",
                 lambda: together(t1, d1, name, ["all"], (1, round(c["length"] / 2, 1), round(c["length"] - 5, 1))))

            def scores():
                """Three seconds from the middle of the lossless recording, made into both formats: the same frames."""
                src = cut(source, folder / f"{name}-source.avi", three, middle - three // 2)
                today, new = folder / f"{name}-today.mov", folder / f"{name}-direct.mp4"
                run([FFMPEG, "-y", "-v", "error", "-i", src, *PRORES, today])
                through_pipe(src, P4, new)
                got = {}
                for what, path in ((f"today ({MOVIE['render_codec']})", today), ("direct", new)):
                    got[what] = {**vmaf(path, src, folder, three), "gb_per_minute": round(path.stat().st_size / 1e9 / 3 * 60, 2)}
                return got

            part(f"{name}: picture, same frames", scores)

            def stills():
                src, today, new = (folder / f"{name}-{x}" for x in ("source.avi", "today.mov", "direct.mp4"))
                n = three // 2
                side_by_side([("Today", today, n), ("NVENC", new, n)], folder, folder / f"{name}-whole.png")
                box = worst_spot(src, (today, new), n)
                side_by_side([("Lossless", src, n), ("Today", today, n), ("NVENC", new, n)], folder, folder / f"{name}-worst-spot.png", box, 3)
                return {"worst spot (x, y, width, height)": box}

            part(f"{name}: stills", stills)

            def old():
                got = c.get("old")
                if not got:
                    return "no finished video of this clip on disk"
                found = same_moment(got["path"], grey(source, middle, 1)[0], got.get("fps") or FPS)
                size = Path(got["path"]).stat().st_size
                found.update(codec=got.get("codec"), size=[got.get("width"), got.get("height"), got.get("fps")],
                             gb_per_minute=round(size / 1e9 / got["seconds"] * 60, 1) if got.get("seconds") else None)
                if found["same moment"]:
                    # Its frames are counted at its own rate; the two test recordings follow at theirs.
                    picture = folder / f"{name}-old.png"
                    at = max(0, (found["frame"] - 0.25) / (got.get("fps") or FPS))
                    run([FFMPEG, "-y", "-v", "error", "-ss", f"{at:.6f}", "-i", got["path"], "-an", "-frames:v", "1", picture])
                    side_by_side([("Your finished clip", picture, 0), ("Today", t1["clips"][name]["files"]["all"]["file"], middle), ("NVENC", direct, middle)],
                                 folder, folder / f"{name}-with-old.png", stack="vstack", size="1280:-2")
                return found

            part(f"{name}: against the finished video in the movie", old)

    if results["plan"] in ("split", "hud"):
        streams = streams_of(results["plan"])

        def same_frames():
            """All streams of a take have one length, and none starts later than the others."""
            return {f"{p['name']} {n}": [x for f in c["files"].values() for x in f.get("recorded_frames", [])] for p in results["passes"] for n, c in p["clips"].items()}

        part("frames per stream (each list should hold one number)", same_frames)

    if results["plan"] == "split" and "today1" in passes:
        first = next(iter(passes["today1"]["clips"]))
        part("mask edges, green matte", lambda: matte_check(clip_at(passes["today1"], first, "entity", rec), out, True))

    if {"alpha-today", "alpha-direct"} <= passes.keys():
        clip = next(iter(passes["alpha-today"]["clips"]))
        length = passes["alpha-today"]["footage"]
        part("mask edges, alpha matte", lambda: matte_check(clip_at(passes["alpha-today"], clip, "entity", rec), out, False))
        part("layers line up, direct against today", lambda: together(passes["alpha-today"], passes["alpha-direct"], clip, streams, (0.5, max(0.5, length - 5))))

    if results["plan"] == "hud" and {"today1", "direct1"} <= passes.keys():
        clip = next(iter(passes["today1"]["clips"]))
        tail = passes["today1"]["clips"][clip]["length"] - 5
        part("layers line up, mix against today", lambda: together(passes["today1"], passes["direct1"], clip, ["all", "hudcolor"], (0.5, tail), size=(640, 360)))

        def alpha():
            f = passes["direct1"]["clips"][clip]["files"]["hud"]["file"]
            r = run([FFMPEG, "-v", "error", "-ss", "1", "-i", f, "-frames:v", "1", "-vf", "alphaextract,format=gray", "-f", "rawvideo", "-"])
            v = np.frombuffer(r.stdout, np.uint8)
            return {"lowest": int(v.min()), "highest": int(v.max()), "part that shows": round(float((v > 128).mean()), 4)}

        part("HUD file has see-through parts", alpha)
    print(f"written: {out / 'check.json'}")


def main():
    global FFMPEG
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("what", choices=["bars", "record", "check"])
    p.add_argument("--out", required=True, help="results folder")
    p.add_argument("--rec", help="new, empty folder on a fast drive for the recordings")
    p.add_argument("--install", choices=["pre", "post"])
    p.add_argument("--dll", help="the hook DLL built from this worktree")
    p.add_argument("--clips", help="clips.json")
    p.add_argument("--plan", choices=["plain", "split", "hud", "movie"])
    p.add_argument("--movie", help="movie.json from movie_clips.py, for --plan movie")
    p.add_argument("--only", help="only these passes, comma separated")
    p.add_argument("--renders", type=int, default=2, help="Studio's render_max_concurrent: renders at once when nothing records")
    p.add_argument("--while-capturing", type=int, default=1, help="Studio's renders_while_capturing: renders at once beside a recording")
    p.add_argument("--limit", type=int, default=100, help="minutes the game may stay open")
    p.add_argument("--ffmpeg", default="ffmpeg")
    a = p.parse_args()
    FFMPEG = a.ffmpeg
    if a.movie:
        use_movie(a.movie)
        a.install, a.plan = MOVIE["install"], "movie"
    elif a.plan == "movie":
        p.error("--plan movie needs --movie")
    needs = {"record": ("rec", "install", "dll", "clips", "plan"), "check": ("rec", "clips") if a.movie else ("rec",)}.get(a.what, ())
    missing = [n for n in needs if not getattr(a, n)]
    if missing:
        p.error("needs " + ", ".join("--" + n for n in missing))
    {"bars": bars, "record": record, "check": check}[a.what](a)


if __name__ == "__main__":
    main()
