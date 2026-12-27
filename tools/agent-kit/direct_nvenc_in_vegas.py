r"""Test-only: does VEGAS take a clip that went straight to HEVC NVENC as well as today's ProRes? (#1863)

Not part of DoD Studio. Makes test clips whose every frame shows its own number, starts a VEGAS
of its own with DirectNvencInVegas.cs, which puts them in the empty project it starts with, and
compares what VEGAS shows for each with what it shows for today's ProRes 422 clip.

    direct_nvenc_in_vegas.py <new folder> --ffmpeg <ffmpeg.exe>
                             [--real <folder of finished clips from `direct_nvenc.py record`>]

VEGAS is started and closed with kill_markers_in_vegas.py's code (a copy from branch feat/vegas-kill-markers-2067 lies beside this),
which won't start while a VEGAS is open or a project waits to be recovered, never answers a window
and never ends VEGAS by force. Nothing is saved and nothing is rendered in VEGAS. No sound is judged.
"""
import argparse
import importlib.util
import os
import statistics
import sys
import time
import wave
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import direct_nvenc as clips  # noqa: E402

SECONDS = 20


def load_kit(folder):
    path = os.path.join(folder, "kill_markers_in_vegas.py")
    if not os.path.exists(path):
        sys.exit(f"{path} isn't there: pass --kit with the folder it is in.")
    spec = importlib.util.spec_from_file_location("kill_markers_in_vegas", path)
    kit = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(kit)
    close = kit.close

    def close_when_idle(process):
        # VEGAS may still be drawing the clips' sound, and asks about that when it is closed.
        time.sleep(10)
        close(process)

    kit.close = close_when_idle
    return kit


def make_clips(kit, folder, seconds=SECONDS):
    ff, size = clips.FFMPEG, f"{clips.W}:{clips.H}"
    source, wav = folder / "source.avi", folder / "sound.wav"
    moving = f"testsrc2=size={clips.W}x{clips.H}:rate={clips.FPS}:duration={seconds}"
    # The rows that hold the frame's number, over a moving picture, so the files are as heavy to decode as footage.
    numbers = f"color=black:s={kit.WIDTH}x{kit.HEIGHT}:r={clips.FPS}:d={seconds},{kit.number_filter()},scale={size}:flags=neighbor"
    zoom, rows = clips.H // kit.HEIGHT, (kit.BIT_ROW, kit.NOT_ROW, kit.SCALE_ROW)
    graph = "[1:v]format=gbrp,split=3[a0][a1][a2];" + "".join(f"[a{i}]crop=iw:{kit.ROW_HEIGHT * zoom}:0:{y * zoom}[b{i}];" for i, y in enumerate(rows))
    graph += "[0:v]format=gbrp[c0];" + ";".join(f"[c{i}][b{i}]overlay=0:{y * zoom}:format=gbrp[c{i + 1}]" for i, y in enumerate(rows))
    clips.run([ff, "-y", "-v", "error", "-f", "lavfi", "-i", moving, "-f", "lavfi", "-i", numbers, "-filter_complex", graph, "-map", "[c3]",
               *clips.UT.split(), source])
    with wave.open(str(wav), "wb") as f:
        f.setnchannels(2)
        f.setsampwidth(2)
        f.setframerate(22050)
        tone = (np.sin(np.arange(22050 * seconds) * 2 * np.pi * 440 / 22050) * 8000).astype("<i2")
        f.writeframes(np.repeat(tone[:, None], 2, 1).tobytes())
    clips.run([ff, "-y", "-v", "error", "-i", source, "-i", wav, *clips.PRORES, "-c:a", "pcm_s16le", "-shortest", folder / "today.mov"])
    clips.run([ff, "-y", "-v", "error", "-i", source, "-i", wav, "-vf", "format=gbrap", *clips.HUD_RENDER, "-c:a", "pcm_s16le", "-shortest", folder / "hud.mov"])
    for name, options in (("direct", clips.P4), ("direct_g30", clips.P4_G30)):
        raw = folder / f"{name}_raw.mp4"
        clips.through_pipe(source, options, raw)
        clips.run([ff, "-y", "-v", "error", "-i", raw, "-i", wav, "-map", "0:v", "-map", "1:a", "-c", "copy", "-tag:v", "hvc1", folder / f"{name}.mov"])
        if name == "direct":
            clips.run([ff, "-y", "-v", "error", "-i", raw, "-i", wav, "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-tag:v", "hvc1",
                       "-c:a", "aac", "-b:a", "192k", folder / "direct.mp4"])
    source.unlink()


def make_script(kit, folder, real):
    text = (HERE / "DirectNvencInVegas.cs").read_text(encoding="utf-8")
    names = "\n".join(str(p) for p in real)
    (folder / "real.txt").write_text(names, encoding="utf-8")
    (folder / "pictures").mkdir()
    path = folder / "DirectNvencInVegas.cs"
    kit.write(str(path), text.replace("%FOLDER%", str(folder)).replace("%SECONDS%", str(SECONDS)))
    return str(path)


def bars_shown(folder, picture):
    """The colour VEGAS shows in the middle of each of the seven tall bars."""
    r = clips.run([clips.FFMPEG, "-v", "error", "-i", folder / "pictures" / picture, "-vf", "scale=640:360:flags=area", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
    a = np.frombuffer(r.stdout, np.uint8).reshape(360, 640, 3).astype(float)
    return [a[85:95, int(640 * (0.125 + 0.75 * (i + 0.5) / 7)) - 4:][:, :8].mean(axis=(0, 1)) for i in range(7)]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("folder")
    p.add_argument("--kit", default=str(HERE), help="the folder kill_markers_in_vegas.py is in")
    p.add_argument("--ffmpeg", required=True)
    p.add_argument("--vegas", default=r"C:\Program Files\VEGAS\VEGAS Pro 21.0")
    p.add_argument("--real", action="append", default=[], help="a folder of finished clips to import too (3 files from each)")
    a = p.parse_args()
    clips.FFMPEG = a.ffmpeg
    kit, folder = load_kit(a.kit), Path(a.folder).resolve()
    if " " in str(folder) or folder.exists():
        sys.exit("Name a new folder with no space in its path.")
    folder.mkdir(parents=True)
    # The 60 s clip first, then two others of each folder.
    real = [f for r in a.real for f in sorted(Path(r).glob("*direct*.mov"), key=lambda f: ("long" not in f.name, f.name))[:3]]
    make_clips(kit, folder)
    clips.bars(argparse.Namespace(out=str(folder)))
    kit.run_vegas(str(folder), make_script(kit, folder, real), a.vegas)
    report(kit, folder)
    print(f"{kit.failures} of {kit.checks} checks failed" if kit.failures else f"All {kit.checks} checks passed")
    sys.exit(1 if kit.failures else 0)


def report(kit, folder):
    lines = [line.split("\t") for line in kit.read(str(folder / "results.txt")).splitlines()]
    check, of = kit.check, lambda kind: [line[1:] for line in lines if line[0] == kind]
    for why in of("ERROR"):
        check("no trouble in VEGAS", False, " ".join(why))
    length = {name: (float(v), float(s)) for name, v, s in of("LENGTH")}
    shown = {}
    for name, at, picture in of("SHOWS"):
        shown.setdefault(name, []).append((float(at), kit.frame_shown(str(folder), picture, clips.FFMPEG)))
    today = dict(shown.get("today.mov", []))
    check("today.mov shows whole frames", bool(today) and None not in today.values(), str(today))
    for name in ("direct.mov", "direct.mp4", "direct_g30.mov", "hud.mov"):
        got = dict(shown.get(name, []))
        judge = check if name != "direct.mp4" else lambda what, ok, detail="": print(f"note  {what}: {'yes' if ok else 'no, ' + detail}")
        judge(f"{name}: imports with sound", name in length and length[name][1] > 0, str(length.get(name)))
        shifts = {at: None if None in (got.get(at), today[at]) else got[at] - today[at] for at in today}
        steady = len(set(shifts.values())) == 1 and None not in shifts.values()
        same = bool(got) and steady and abs(next(iter(shifts.values()))) <= 1
        # A steady single frame of 300 a second is 3 ms: a note, not a fault.
        said = f"{name}: VEGAS shows the same frame as today's clip, start to end (one steady frame off is fine)"
        if name == "direct.mp4":
            print(f"note  {said}: {'yes' if same else 'no'}, off by {sorted(set(map(str, shifts.values())))}")
        else:
            check(said, same, f"off by, per second: {shifts}")
            if same and any(shifts.values()):
                print(f"note  {name}: steadily {next(iter(shifts.values()))} frame off")
        if name in length and "today.mov" in length:
            judge(f"{name}: as long as today's clip", abs(length[name][0] - length["today.mov"][0]) < 0.004, f"{length[name]} against {length['today.mov']}")
            print(f"note  {name}: picture {length[name][0]:.4f} s, sound {length[name][1]:.4f} s")
    jumps = {}
    for name, ms in of("JUMP"):
        jumps.setdefault(name, []).append(float(ms))
    for name, ms in jumps.items():
        print(f"note  jump to a random frame, {name}: median {statistics.median(ms):.0f} ms, slowest {max(ms):.0f} ms")
    steps = {name: float(ms) for name, ms in of("STEP")}
    print("note  a frame at a time for a second of footage: " + ", ".join(f"{n} {ms:.0f} ms a frame" for n, ms in steps.items()))
    bars = {name: bars_shown(folder, picture) for name, picture in of("BARS")}
    if len(bars) == 4:
        def worst(x, y):
            return max(float(np.abs(p - q).max()) for p, q in zip(bars[x], bars[y]))
        new, right, shift = (worst(*pair) for pair in (("bars_direct.mp4", "bars_today.mov"), ("bars_direct_709.mp4", "bars_today_709.mov"), ("bars_today.mov", "bars_today_709.mov")))
        check("colours: direct looks like today's ProRes (within 5 levels)", new <= 5, f"{new:.1f}")
        check("colours: BT.709 direct looks like BT.709 ProRes (within 5 levels)", right <= 5, f"{right:.1f}")
        print(f"note  colours: direct against today {new:.1f}, BT.709 pair {right:.1f}, the old colours against BT.709 {shift:.1f} levels")
    else:
        check("colours: all four bar clips import", False, str(list(bars)))
    wanted = kit.read(str(folder / "real.txt")).splitlines()
    real = {row[0]: row[1:] for row in of("REAL")}
    for path in wanted:
        short = "/".join(Path(path).parts[-2:])
        row = real.get(path)
        check(f"real clip {short}: imports with sound of the same length and shows pictures", bool(row) and abs(float(row[0]) - float(row[1])) < 0.05 and row[2] == "ok", str(row))
    if not wanted:
        print("note  no recorded clips to import: only the made ones were checked")


if __name__ == "__main__":
    main()
