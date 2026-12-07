r"""How fast an encoder takes frames through HLAE's `mirv_movie_ffmpeg` pipe, without the game.

    pipe_ceiling.py <video> [--frames 450] [--ffmpeg PATH] [--encoder "label=ffmpeg output options"]...

Decodes the first N frames of <video> (a Ut Video take, say) to raw bgr24 held in RAM, then for each
encoder starts FFmpeg with the input arguments HLAE's GoldSrc hook passes (`-f rawvideo -pixel_format
bgr24 -framerate 300 -video_size WxH -i pipe:0 -vf setsar=sar=1/1,vflip`, from AfxHookGoldSrc.dll),
writes the frames to its stdin as HLAE does, and prints the frames per second it took. That is the
ceiling the encoder puts on a capture: the game cannot record faster than the pipe drains (#1863
measured hevc_nvenc -preset p6 at about 90 fps at 2560x1440 on an RTX 3070 Ti, p4 at about 195).

Output goes to NUL; nothing is written. Each encoder's options end before the output, so give the
muxer with -f (e.g. "-c:v hevc_nvenc -preset p4 -rc constqp -qp 15 -pix_fmt yuv420p -f mp4").
Without --encoder it runs Ut Video (Studio's capture default), hevc_nvenc p6 and p4 at qp 15, and a
null sink (the pipe alone). RAM: width x height x 3 bytes per frame (11 MB at 1440p).
FFmpeg: --ffmpeg, DS_FFMPEG, PATH, then Studio's ffmpeg_path setting.
"""
import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
import time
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
    return ["-f", "rawvideo", "-pixel_format", "bgr24", "-loglevel", "warning", "-framerate", str(fps),
            "-video_size", f"{width}x{height}", "-i", "pipe:0", "-vf", "setsar=sar=1/1,vflip"]


def parse_encoder(spec):
    """`label=options` into (label, [options]); a spec without `=` is its own label."""
    label, sep, opts = spec.partition("=")
    if not sep:
        opts = label
    return label.strip(), shlex.split(opts, posix=True)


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


def video_size(ffmpeg, src):
    probe = os.path.join(os.path.dirname(ffmpeg), "ffprobe" + (".exe" if os.name == "nt" else ""))
    out = subprocess.run([probe, "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
                          "-of", "csv=p=0", src], capture_output=True, text=True, creationflags=NO_WINDOW).stdout
    w, h = out.strip().split(",")[:2]
    return int(w), int(h)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("video")
    p.add_argument("--frames", type=int, default=450)
    p.add_argument("--ffmpeg")
    p.add_argument("--encoder", action="append", help='"label=ffmpeg output options", repeatable')
    a = p.parse_args()
    ffmpeg = find_ffmpeg(a.ffmpeg)
    w, h = video_size(ffmpeg, a.video)
    raw = subprocess.run([ffmpeg, "-v", "error", "-i", a.video, "-frames:v", str(a.frames), "-vf", "vflip",
                          "-f", "rawvideo", "-pix_fmt", "bgr24", "-"], capture_output=True,
                         creationflags=NO_WINDOW).stdout
    size = w * h * 3
    n = len(raw) // size
    print(f"{n} frames of {w}x{h} in RAM")
    for spec in a.encoder or DEFAULT_ENCODERS:
        label, opts = parse_encoder(spec)
        proc = subprocess.Popen([ffmpeg, "-y", *hlae_input_args(w, h), *opts, os.devnull if os.name != "nt" else "NUL"],
                                stdin=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=NO_WINDOW)
        t0 = time.time()
        try:
            for i in range(n):
                proc.stdin.write(raw[i * size:(i + 1) * size])
            proc.stdin.close()
        except OSError:
            pass
        err = proc.stderr.read().decode("utf-8", "replace")
        proc.wait()
        wall = time.time() - t0
        if proc.returncode != 0:
            print(f"{label}: FFmpeg failed ({proc.returncode}): {err.strip()[-300:]}")
            continue
        print(f"{label}: {n / wall:.1f} fps ({wall:.1f} s for {n} frames)")


if __name__ == "__main__":
    main()
