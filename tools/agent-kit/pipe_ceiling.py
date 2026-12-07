r"""How fast an encoder takes frames through HLAE's `mirv_movie_ffmpeg` pipe, without the game.

    pipe_ceiling.py <video> [--frames 450] [--timeout 300] [--ffmpeg PATH] [--encoder "label=ffmpeg output options"]...

Decodes the first N frames of <video> (a Ut Video take, say) to raw bgr24 held in RAM, then for each
encoder starts FFmpeg with the input arguments HLAE's GoldSrc hook passes (`-f rawvideo -pixel_format
bgr24 -loglevel repeat+level+warning -framerate 300 -video_size WxH -i pipe:0 -vf setsar=sar=1/1,vflip`,
from AfxHookGoldSrc.dll), writes the frames to its stdin as HLAE does, and prints the frames per second
it took. That is the ceiling the encoder puts on a capture: the game cannot record faster than the pipe
drains (#1863 measured hevc_nvenc -preset p6 at about 90 fps at 2560x1440 on an RTX 3070 Ti, p4 at
about 195).

The time runs from FFmpeg's start to its end, so its start-up and the encoder's set-up (a few tenths
of a second) are included: on a 2-5 s run the fps reads a few percent low. More --frames weigh it less.

Output goes to NUL; nothing is written. Each encoder's options end before the output, so give the
muxer with -f (e.g. "-c:v hevc_nvenc -preset p4 -rc constqp -qp 15 -pix_fmt yuv420p -f mp4").
A spec whose text before the first `=` starts with `-` has no label (`-vf scale=1280:720 -f null`).
Without --encoder it runs Ut Video (Studio's capture default), hevc_nvenc p6 and p4 at qp 15, and a
null sink (the pipe alone).
RAM: frames x width x height x 3 bytes, held once: the default 450 frames at 2560x1440 is 5.0 GB,
printed before decoding. Lower --frames next to a running game or VEGAS.
Every FFmpeg and ffprobe it starts is killed after --timeout seconds, and when the tool stops early.
FFmpeg: --ffmpeg, DS_FFMPEG, PATH, then Studio's ffmpeg_path setting.
"""
import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from kit_paths import studio_appdata  # noqa: E402

NO_WINDOW = 0x08000000 if os.name == "nt" else 0

DEFAULT_ENCODERS = [
    "utvideo=-c:v utvideo -pix_fmt gbrp -f avi",
    "hevc_nvenc p6 qp15=-c:v hevc_nvenc -preset p6 -tune hq -rc constqp -qp 15 -pix_fmt yuv420p -f mp4",
    "hevc_nvenc p4 qp15=-c:v hevc_nvenc -preset p4 -tune hq -rc constqp -qp 15 -pix_fmt yuv420p -f mp4",
    "pipe only=-f null",
]


def hlae_input_args(width, height, fps=300):
    """The input half of the command line HLAE's GoldSrc hook starts FFmpeg with."""
    return ["-f", "rawvideo", "-pixel_format", "bgr24", "-loglevel", "repeat+level+warning", "-framerate", str(fps),
            "-video_size", f"{width}x{height}", "-i", "pipe:0", "-vf", "setsar=sar=1/1,vflip"]


def parse_encoder(spec):
    """`label=options` into (label, [options]). Without a label the spec is its own label: no `=`, or
    the text before the first `=` starts with `-`, since that `=` belongs to an option (`-vf scale=...`)."""
    label, sep, opts = spec.partition("=")
    if not sep or label.strip().startswith("-"):
        return spec.strip(), shlex.split(spec, posix=True)
    return label.strip(), shlex.split(opts, posix=True)


def ram_note(frames, width, height):
    """What holding the frames costs, said before the decode allocates it."""
    return f"{frames} frames of {width}x{height} = {frames * width * height * 3 / 1e9:.1f} GB in RAM"


def find_ffmpeg(given):
    for c in (given, os.environ.get("DS_FFMPEG"), shutil.which("ffmpeg")):
        if c and os.path.isfile(c):
            return c
    settings = studio_appdata() / "settings.json"
    try:
        path = json.loads(settings.read_text(encoding="utf-8")).get("ffmpeg_path")
    except (OSError, ValueError):
        path = None
    if path and os.path.isfile(path):
        return path
    sys.exit("no FFmpeg found: pass --ffmpeg or set DS_FFMPEG")


def video_size(ffmpeg, src, timeout=60):
    """The first video stream's width and height from the ffprobe beside `ffmpeg`; exits with ffprobe's
    error and both paths when it cannot say."""
    probe = os.path.join(os.path.dirname(ffmpeg), "ffprobe" + (".exe" if os.name == "nt" else ""))
    try:
        r = subprocess.run([probe, "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
                            "-of", "csv=p=0", src], capture_output=True, text=True, timeout=timeout,
                           stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
    except (OSError, subprocess.TimeoutExpired) as e:
        sys.exit(f"ffprobe ({probe}) could not read {src}: {e}")
    parts = r.stdout.strip().split(",")[:2]
    if r.returncode != 0 or len(parts) != 2 or not all(p.isdigit() for p in parts):
        sys.exit(f"ffprobe ({probe}) found no video size in {src}: {r.stderr.strip()[-300:] or 'no video stream'}")
    return int(parts[0]), int(parts[1])


def _end(proc):
    """Kills a child that is still running, so none outlives the tool (an exception, Ctrl+C, a timeout)."""
    if proc.poll() is None:
        proc.kill()
        proc.wait()


def _watchdog(proc, timeout, fired):
    """A timer that kills `proc` after `timeout` seconds; killing it also breaks a pipe read or write
    blocked on it, so the caller gets an OSError or EOF instead of waiting for good."""
    def kill():
        fired.set()
        proc.kill()
    timer = threading.Timer(timeout, kill)
    timer.daemon = True
    timer.start()
    return timer


@dataclass
class Decoded:
    frames: bytearray
    count: int
    returncode: int
    stderr: str
    timed_out: bool


def read_frames(cmd, frame_bytes, count, timeout):
    """Runs a decoder that writes raw frames to stdout and keeps up to `count` of them in one buffer,
    read straight into place, so the RAM used is what ram_note says, not twice it. Its stderr goes to a
    temporary file, which cannot fill up and stall it the way an unread pipe does."""
    buf = bytearray(frame_bytes * count)
    got = 0
    fired = threading.Event()
    with tempfile.TemporaryFile() as err:
        # No console stdin: FFmpeg reads keys from it, and a typed q would end the decode early.
        proc = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=err,
                                creationflags=NO_WINDOW)
        timer = _watchdog(proc, timeout, fired)
        try:
            with memoryview(buf) as view:
                while got < len(buf):
                    k = proc.stdout.readinto(view[got:])
                    if not k:
                        break
                    got += k
            proc.stdout.close()
            proc.wait()
        finally:
            timer.cancel()
            _end(proc)
        err.seek(0)
        text = err.read().decode("utf-8", "replace").strip()
    return Decoded(buf, got // frame_bytes, proc.returncode, text, fired.is_set())


@dataclass
class EncoderRun:
    sent: int
    count: int
    wall: float
    returncode: int
    stderr: str
    timed_out: bool
    timeout: float

    @property
    def ok(self):
        return not self.timed_out and self.returncode == 0 and self.sent == self.count

    def line(self, label):
        tail = self.stderr[-300:]
        if self.timed_out:
            return (f"{label}: no end after {self.timeout:g} s, FFmpeg killed "
                    f"({self.sent} of {self.count} frames written): {tail}")
        if self.returncode != 0:
            return f"{label}: FFmpeg failed ({self.returncode}): {tail}"
        if self.sent < self.count:
            return f"{label}: FFmpeg ended after taking {self.sent} of {self.count} frames: {tail}"
        return (f"{label}: {self.count / self.wall:.1f} fps ({self.wall:.1f} s for {self.count} frames, "
                f"FFmpeg's start-up included)")


def run_encoder(cmd, frames, frame_bytes, count, timeout):
    """Starts `cmd`, writes `count` frames of `frame_bytes` from `frames` to its stdin as HLAE does, and
    times it from start to end. Its stderr goes to a temporary file: a pipe nobody reads holds about
    4 KB on Windows, and an encoder that writes more than that while frames are still going in would
    leave both sides waiting on each other. A watchdog kills it after `timeout` seconds."""
    sent = 0
    fired = threading.Event()
    with tempfile.TemporaryFile() as err:
        start = time.perf_counter()
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stderr=err, creationflags=NO_WINDOW)
        timer = _watchdog(proc, timeout, fired)
        try:
            with memoryview(frames) as view:
                try:
                    for i in range(count):
                        proc.stdin.write(view[i * frame_bytes:(i + 1) * frame_bytes])
                        sent += 1
                    proc.stdin.close()
                except OSError:
                    pass  # it ended or was killed early: its return code and stderr say why
            proc.wait()
            wall = time.perf_counter() - start
        finally:
            timer.cancel()
            _end(proc)
            try:
                proc.stdin.close()
            except OSError:
                pass  # the unflushed rest of a frame to a child that is gone
        err.seek(0)
        text = err.read().decode("utf-8", "replace").strip()
    return EncoderRun(sent, count, wall, proc.returncode, text, fired.is_set(), timeout)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("video")
    p.add_argument("--frames", type=int, default=450)
    p.add_argument("--timeout", type=float, default=300, help="seconds before an FFmpeg or ffprobe is killed")
    p.add_argument("--ffmpeg")
    p.add_argument("--encoder", action="append", help='"label=ffmpeg output options", repeatable')
    a = p.parse_args()
    ffmpeg = find_ffmpeg(a.ffmpeg)
    w, h = video_size(ffmpeg, a.video, a.timeout)
    size = w * h * 3
    print(ram_note(a.frames, w, h), flush=True)
    d = read_frames([ffmpeg, "-v", "error", "-i", a.video, "-frames:v", str(a.frames), "-vf", "vflip",
                     "-f", "rawvideo", "-pix_fmt", "bgr24", "-"], size, a.frames, a.timeout)
    if d.timed_out or d.returncode != 0 or d.count == 0:
        why = (f"no end after {a.timeout:g} s" if d.timed_out
               else f"FFmpeg {d.returncode}" if d.returncode != 0 else "no frame read")
        sys.exit(f"decoding {a.video} failed ({why}): {d.stderr[-300:]}")
    print(f"{d.count} frames of {w}x{h} decoded", flush=True)
    sink = "NUL" if os.name == "nt" else os.devnull
    for spec in a.encoder or DEFAULT_ENCODERS:
        label, opts = parse_encoder(spec)
        r = run_encoder([ffmpeg, "-y", *hlae_input_args(w, h), *opts, sink], d.frames, size, d.count, a.timeout)
        print(r.line(label), flush=True)


if __name__ == "__main__":
    main()
