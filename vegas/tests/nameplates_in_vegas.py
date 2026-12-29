r"""Tests the nameplate script inside VEGAS, with nobody clicking (#1404).

Makes short clips, a nameplate picture per player and a clip list, starts a VEGAS of its own with
copies of the script (nothing changed but the settings and where the script's box goes) and
NameplatesInVegas.cs, which builds timelines and runs the copies on them, and then measures where each
nameplate is in the pictures VEGAS shows.

usage: python -I nameplates_in_vegas.py <new folder> --ffmpeg <ffmpeg.exe>
           [--kit <folder of kill_markers_in_vegas.py>] [--vegas <VEGAS's folder>] [--only make|check]

--only make stops before VEGAS, --only check reads an earlier run again. Everything is written in the
new folder, whose path can't have a space.

VEGAS is started and closed with the kill marker test's code, kill_markers_in_vegas.py, which comes with
the kill marker script (#2384). It is looked for beside this file unless --kit names another folder. It won't start while a VEGAS is open or a project
waits to be recovered, never answers a window and never ends VEGAS by force. Nothing is saved and
nothing is rendered in VEGAS. Exits non-zero when a check fails.
"""
import argparse
import importlib.util
import json
import struct
import subprocess
import sys
import time
from pathlib import Path
from typing import NamedTuple

HERE = Path(__file__).resolve().parent
SCRIPT = HERE.parent / "[DoD Studio] Nameplates.cs"
FPS = 60
# A nameplate is red on its left quarter, and shown at a fifth of the frame's height, a 25th from its edges.
PLATE_W, PLATE_H, RED = 400, 100, 100
HEIGHT, MARGIN, MOVE = 0.2, 0.04, 0.25


class Frame(NamedTuple):
    """A project's frame, and the shape of its pixels."""
    width: int
    height: int
    pixel_aspect: float


class Scene(NamedTuple):
    """The settings one copy of the script gets, and the timeline (a method of
    NameplatesInVegas.cs) it runs on."""
    name: str
    come: str
    go: str
    corner: str
    timeline: str
    frame: Frame = Frame(640, 360, 1)


TALL, WIDE_PIXELS, WIDER_PIXELS = Frame(576, 640, 1), Frame(480, 360, 1.3333), Frame(360, 288, 1.4568)
SCENES = [
    Scene("as shipped", "Fade", "Fade", "BottomLeft", "Usual"),
    Scene("cut", "Cut", "Cut", "BottomLeft", "Usual"),
    Scene("slide bottom left", "Slide", "Slide", "BottomLeft", "Usual"),
    Scene("slide top right", "Slide", "Slide", "TopRight", "Usual"),
    Scene("slide in fade out", "Slide", "Fade", "BottomRight", "Usual"),
    Scene("fade in slide out", "Fade", "Slide", "TopLeft", "Usual"),
    Scene("tall bottom left", "Slide", "Slide", "BottomLeft", "One", TALL),
    Scene("tall top right", "Slide", "Slide", "TopRight", "One", TALL),
    Scene("wide pixels bottom left", "Slide", "Slide", "BottomLeft", "One", WIDE_PIXELS),
    Scene("wide pixels top right", "Slide", "Slide", "TopRight", "One", WIDE_PIXELS),
    Scene("wider pixels bottom left", "Slide", "Slide", "BottomLeft", "One", WIDER_PIXELS),
    Scene("wider pixels top right", "Slide", "Slide", "TopRight", "One", WIDER_PIXELS),
    Scene("tiny clips", "Slide", "Slide", "BottomLeft", "Tiny"),
    Scene("overlap, fade", "Fade", "Fade", "BottomLeft", "Overlap"),
    Scene("overlap, cut", "Cut", "Cut", "BottomLeft", "Overlap"),
    Scene("overlap, slide", "Slide", "Slide", "BottomLeft", "Overlap"),
    Scene("changed afterwards", "Slide", "Slide", "BottomLeft", "Changed"),
    Scene("typos", "Slied", "Fade", "BottomRigth", "One"),
]


def load_kit(folder):
    path = Path(folder) / "kill_markers_in_vegas.py"
    if not path.exists():
        sys.exit(f"{path} isn't there: it comes with the kill marker script (#2384). Pass --kit with the folder it is in.")
    spec = importlib.util.spec_from_file_location("kill_markers_in_vegas", path)
    kit = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(kit)
    close = kit.close

    def close_when_idle(process):
        # VEGAS asks before it closes while it is still busy.
        time.sleep(10)
        close(process)

    kit.close = close_when_idle
    return kit


# ---- Making the clips and the script ----------------------------------------


def make(folder, ff):
    def run(*args):
        subprocess.run([ff, "-y", "-v", "error", *args], check=True)

    (folder / "pictures").mkdir(parents=True)
    for name, seconds in (("long.mp4", 5), ("short.mp4", 1), ("unlisted.mp4", 1)):
        run("-f", "lavfi", "-i", f"color=c=0x000030:s=640x360:r={FPS}:d={seconds}", "-c:v", "libx264", "-pix_fmt", "yuv420p", str(folder / name))
    clips = []
    # Yellow beside white, to tell the two players' nameplates apart by eye.
    for number, (name, colour) in enumerate((("long.mp4", "white"), ("short.mp4", "yellow"))):
        plate, player = folder / f"plate{number}.png", f"player{number}"
        run("-f", "lavfi", "-i", f"color=c={colour}:s={PLATE_W}x{PLATE_H},drawbox=w={RED}:c=red:t=fill", "-frames:v", "1", str(plate))
        clips.append({"name": name, "path": str(folder / name), "seconds": 1, "nameplate": str(plate),
                      "player": {"steam_id": str(76561197960265729 + number), "name": player, "in_game_name": player}})
    (folder / "clips.dodstudio.json").write_text(json.dumps({"format": "dodstudio-clip-manifest", "version": 1, "edl": "clips.txt", "clips": clips}, indent=1), encoding="utf-8")
    script = folder / "NameplatesInVegas.cs"
    script.write_text(joined_script(folder, SCRIPT.read_text(encoding="utf-8")), encoding="utf-8")
    return script


def joined_script(folder, source):
    """The script's `using` lines once, a copy of its class per scene, and the runner."""
    head, body = source.split("public class EntryPoint", 1)
    copies, calls = "", []
    for number, scene in enumerate(SCENES):
        copy = replaced(body, "MessageBox.Show(text, TITLE, MessageBoxButtons.OK, MessageBoxIcon.Information);", "EntryPoint.Said(text);")
        for setting, value in (("IN_STYLE", scene.come), ("OUT_STYLE", scene.go), ("CORNER", scene.corner)):
            shipped = "BottomLeft" if setting == "CORNER" else "Fade"
            copy = replaced(copy, f'const string {setting} = "{shipped}";', f'const string {setting} = "{value}";')
        copies += f"public class Script{number}{copy}\n"
        calls.append(f'        Scene("{scene.name}", {scene.frame.width}, {scene.frame.height}, {scene.frame.pixel_aspect}, delegate {{ {scene.timeline}(delegate {{ new Script{number}().FromVegas(vegas); }}); }});')
    runner = (HERE / "NameplatesInVegas.cs").read_text(encoding="utf-8")
    return head + copies + replaced(replaced(runner, "%FOLDER%", str(folder)), "%SCENES%", "\n".join(calls))


def replaced(text, old, new):
    if text.count(old) != 1:
        sys.exit(f"The script has {text.count(old)} of this line, not one: {old}")
    return text.replace(old, new)


# ---- Reading the pictures -----------------------------------------------------


class Seen:
    """What one picture shows of a nameplate, in square pixels: the columns and
    rows it covers, how wide its red part is, and how bright it is (0 to 1,
    and 0 when it shows none)."""

    def __init__(self, ff, path, width, height):
        run = subprocess.run([ff, "-v", "error", "-i", str(path), "-vf", f"scale={width}:{height}", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True, check=True)
        # The clips have next to no red; both parts of a nameplate have it full.
        red, green = run.stdout[0::3], run.stdout[1::3]
        # A project of 8-bit video levels shows black at 16 and white at 235.
        black, brightest = min(red), max(red)
        self.light = (brightest - black) / (255 - black)
        self.left = self.right = self.top = self.bottom = self.red = 0
        if self.light < 0.12:
            self.light = 0
            return
        half = (black + brightest) / 2
        columns = [x for x in range(width) if max(red[x::width]) > half]
        rows = [y for y in range(height) if max(red[y * width:(y + 1) * width]) > half]
        self.left, self.right, self.top, self.bottom = columns[0], columns[-1] + 1, rows[0], rows[-1] + 1
        middle = (self.top + self.bottom) // 2 * width
        self.red = sum(1 for x in columns if green[middle + x] < half)

    def __str__(self):
        return f"columns {self.left} to {self.right}, rows {self.top} to {self.bottom}, {self.red} red, {self.light:.2f} bright" if self.light else "none"


def read_scenes(kit, folder):
    scenes, scene, wrong, previews = {}, None, [], []
    for line in kit.read(str(folder / "results.txt")).splitlines():
        kind, *parts = line.split("\t")
        if kind == "SCENE":
            scene = scenes[parts[0]] = {"boxes": [], "plates": [], "OVERLAP": {}, "MOVED": {}}
        elif kind == "BOX":
            scene["boxes"].append(parts[0].replace("\\n", "\n"))
        elif kind == "PLATE":
            start, length, *fades = map(float, parts)
            scene["plates"].append({"start": start, "length": length, "fades": fades, "keys": [], "pictures": {}})
        elif kind == "KEY":
            scene["plates"][-1]["keys"].append(parts)
        elif kind == "SHOWS":
            scene["plates"][-1]["pictures"][int(parts[0])] = parts[1]
        elif kind in ("OVERLAP", "MOVED"):
            scene[kind][int(parts[0])] = parts[1]
        elif kind in ("ERROR", "STOPPED"):
            wrong.append(line)
        elif kind == "PREVIEW":
            previews.append(parts[0])
        elif kind == "VERSION":
            print("note  VEGAS " + " ".join(parts))
    kit.check("no trouble in VEGAS", not wrong, " / ".join(wrong))
    kit.check("the preview is set as it was", len(previews) == 2 and previews[0] == previews[1], " / ".join(previews))
    return scenes


def check(kit, folder, ff):
    results = read_scenes(kit, folder)
    note_sizes(folder)
    for scene in SCENES:
        result = results.get(scene.name)
        if result is None:
            kit.check(f"{scene.name}: ran", False)
            continue
        look = Look(kit, folder, ff, scene)
        if scene.name == "typos":
            boxes = result["boxes"]
            kit.check("typos: adds nothing", not result["plates"])
            kit.check("typos: says what is wrong", len(boxes) == 1 and 'IN_STYLE is "Slied"' in boxes[0] and 'CORNER is "BottomRigth"' in boxes[0], str(boxes))
        elif scene.timeline in ("Usual", "One"):
            look.at_timeline(result, [(0, 3), (4, 0.3), (6, 2)] if scene.timeline == "Usual" else [(0, 3)])
        elif scene.timeline == "Tiny":
            look.added(result, [(0, round(1 / FPS, 2)), (1, round(2 / FPS, 2))])
        elif scene.timeline == "Overlap":
            look.added(result, [(0, 2), (1.5, 1)])
            sheet(folder, ff, scene.name, result["OVERLAP"])
        else:
            look.at_changes(result)


def note_sizes(folder):
    """VEGAS may still use an earlier preview size when a picture is saved, which makes it softer."""
    sizes = {picture_size(path) for path in (folder / "pictures").glob("*.png")}
    print("note  the pictures are " + ", ".join(f"{w}x{h}" for w, h in sorted(sizes)))


def picture_size(path):
    return struct.unpack(">II", path.read_bytes()[16:24])


def sheet(folder, ff, name, pictures):
    """One picture of the frames of an overlap, for the eye: what is best there isn't the script's to say."""
    files = [folder / "pictures" / file for _, file in sorted(pictures.items()) if file.endswith(".png")]
    if not files:
        return
    inputs = [part for file in files for part in ("-i", str(file))]
    small = "".join(f"[{i}]scale=320:-2[p{i}];" for i in range(len(files))) + "".join(f"[p{i}]" for i in range(len(files)))
    out = folder / f"{name.replace(', ', '_')}.png"
    subprocess.run([ff, "-y", "-v", "error", *inputs, "-filter_complex", f"{small}concat=n={len(files)}:v=1,tile=5x{-(-len(files) // 5)}", "-frames:v", "1", str(out)], check=True)
    print(f"note  {name}: look at {out.name}, frames {min(pictures)} to {max(pictures)}, one in 3; the second nameplate starts at 90 and the first ends at 120")


class Look:
    """Checks one scene's nameplates against its settings."""

    def __init__(self, kit, folder, ff, scene):
        self.kit, self.folder, self.ff = kit, folder, ff
        self.name, self.come, self.go, self.frame = scene.name, scene.come, scene.go, scene.frame
        self.right = scene.corner.endswith("Right")
        self.width, self.height = round(scene.frame.width * scene.frame.pixel_aspect), scene.frame.height
        self.shown = HEIGHT * self.height * PLATE_W / PLATE_H
        margin = MARGIN * self.height
        self.left = self.width - margin - self.shown if self.right else margin
        self.top = margin if scene.corner.startswith("Top") else self.height * (1 - HEIGHT) - margin
        # From the side of the frame to the far edge of a resting nameplate.
        self.whole = margin + self.shown

    def has_shape(self, size):
        """In square pixels, as VEGAS saves them, or in the project's own; a
        smaller preview is a pixel or two off."""
        return any(abs(size[0] * self.height - size[1] * width) <= 3 * self.height for width in (self.width, self.frame.width))

    def seen(self, picture):
        return Seen(self.ff, self.folder / "pictures" / picture, self.width, self.height)

    def added(self, scene, spans):
        boxes = scene["boxes"]
        self.kit.check(f"{self.name}: the first run says {len(spans)} added", bool(boxes) and boxes[0].startswith(f"Added {len(spans)} nameplate"), str(boxes))
        got = [(round(p["start"], 2), round(p["length"], 2)) for p in scene["plates"]]
        self.kit.check(f"{self.name}: a nameplate over each clip", got == spans, f"{got}, wanted {spans}")
        for plate in scene["plates"]:
            for key in plate["keys"]:
                print(f"note  {self.name}, at {plate['start']} s: Pan/Crop at {key[0]} s, {', '.join(key[1:])}")

    def at_timeline(self, scene, spans):
        self.added(scene, spans)
        if len(spans) > 1:
            boxes = scene["boxes"]
            self.kit.check(f"{self.name}: running it again adds none", len(boxes) == 2 and boxes[1].startswith("No nameplates were added"), str(boxes[1:]))
        for plate in scene["plates"]:
            where = f"{self.name}, at {plate['start']:.0f} s"
            move = min(MOVE, plate["length"] / 3)
            wanted = [move if style == "Fade" else 0 for style in (self.come, self.go)]
            # Give or take a frame, in case VEGAS keeps fades in whole ones.
            self.kit.check(f"{where}: fades only where asked", all(abs(a - b) <= 1 / FPS for a, b in zip(plate["fades"], wanted)), f"{plate['fades']}, wanted {wanted}")
            bad = [p for p in plate["pictures"].values() if p != "none" and not p.endswith(".png")]
            self.kit.check(f"{where}: VEGAS gave every picture", not bad, str(bad))
            sizes = {picture_size(self.folder / "pictures" / p) for p in plate["pictures"].values() if p.endswith(".png")}
            odd = [size for size in sizes if not self.has_shape(size)]
            self.kit.check(f"{where}: the pictures have the frame's shape", not odd, f"{odd} for a frame of {self.width}x{self.height}")
            seen = {frame: self.seen(p) for frame, p in plate["pictures"].items() if p.endswith(".png")}
            self.at_plate(where, seen, round(plate["length"] * FPS), move * FPS)

    def at_plate(self, where, seen, frames, moving):
        outside = [f for f in seen if f < 0 or f >= frames]
        self.kit.check(f"{where}: none just before or after", all(not seen[f].light for f in outside), said(seen, outside))
        still = [f for f in seen if moving + 1 <= f <= frames - moving - 1]
        self.kit.check(f"{where}: still in its corner in between", bool(still) and all(self.rests(seen[f]) for f in still), said(seen, still))
        self.at_end(f"{where}: in", self.come, seen, sorted(f for f in seen if 0 <= f <= moving))
        self.at_end(f"{where}: out", self.go, seen, sorted((f for f in seen if frames - moving <= f < frames), reverse=True))

    def at_end(self, where, style, seen, order):
        """`order` goes from the outermost frame inwards. How VEGAS eases a move
        is its own, so only the ends, the order and that it isn't a jump count."""
        kit, shown, detail = self.kit, [seen[f] for f in order], said(seen, order)
        if style == "Cut":
            kit.check(f"{where}: a cut", all(self.rests(s) for s in shown), detail)
            return
        if style == "Fade":
            lights = [s.light for s in shown]
            kit.check(f"{where}: a fade in its corner", lights == sorted(lights) and lights[0] < 0.5 and any(0.12 < x < 0.9 for x in lights) and all(near(s.left, self.left) and near(s.top, self.top) for s in shown if s.light), detail)
            print(f"note  {where}: bright " + " ".join(f"{x:.2f}" for x in lights))
            return
        come_by = [self.come_by(s) for s in shown]
        kit.check(f"{where}: a slide from off the frame", come_by == sorted(come_by) and come_by[0] <= 0.25 * self.whole and any(0.02 * self.whole < c < 0.98 * self.whole for c in come_by), detail)
        inside = [s for s in shown if s.right - s.left > 8]
        level = all(near(s.top, self.top) and near(s.bottom, self.top + HEIGHT * self.height) and s.light > 0.9 and near(s.red, self.red_inside(s), 3) for s in inside)
        kit.check(f"{where}: level, whole and at full strength", bool(inside) and level, detail)
        print(f"note  {where}: share of the way " + " ".join(f"{c / self.whole:.2f}" for c in come_by))

    def rests(self, s):
        return s.light > 0.9 and near(s.left, self.left) and near(s.right, self.left + self.shown) and near(s.top, self.top) and near(s.bottom, self.top + HEIGHT * self.height) and near(s.red, self.shown * RED / PLATE_W, 3)

    def come_by(self, s):
        """How far a nameplate's inner edge is from the side it slides from."""
        if not s.light:
            return 0
        return self.width - s.left if self.right else s.right

    def red_inside(self, s):
        """How much of the red part, on the nameplate's left, is inside the frame."""
        red = self.shown * RED / PLATE_W
        return min(self.come_by(s), red) if self.right else max(0, red - max(0, self.shown - self.come_by(s)))

    def at_changes(self, scene):
        """The docs' two claims about changing a sliding nameplate."""
        self.added(scene, [(0, 2)])
        keys = [float(key[0]) for plate in scene["plates"] for key in plate["keys"]]
        self.kit.check(f"{self.name}: the keyframes stay when the end moves", [round(k, 2) for k in keys] == [0, 0.25, 2.75, 3], str(keys))
        seen = {frame: self.seen(p) for frame, p in scene["MOVED"].items() if p.endswith(".png")}
        sliding = [s for s in seen.values() if s.light and s.right - s.left > 8 and s.right < 100 + self.shown]
        self.kit.check(f"{self.name}: a track moved 100 pixels cuts the slide off there", bool(sliding) and all(near(s.left, 100) for s in sliding), said(seen, sorted(seen)))


def near(a, b, off=2):
    return abs(a - b) <= off


def said(seen, frames):
    return "; ".join(f"frame {f}: {seen[f]}" for f in frames)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("folder")
    p.add_argument("--ffmpeg", default="ffmpeg")
    p.add_argument("--kit", default=str(HERE))
    p.add_argument("--vegas", default=r"C:\Program Files\VEGAS\VEGAS Pro 21.0")
    p.add_argument("--only", choices=["make", "check"])
    a = p.parse_args()
    folder = Path(a.folder).resolve()
    if " " in str(folder):
        sys.exit("The folder's path can't have a space.")
    # Before anything is made, so that a missing one leaves no half-made folder.
    kit = None if a.only == "make" else load_kit(a.kit)
    if a.only != "check":
        if folder.exists():
            sys.exit("Name a new folder.")
        script = make(folder, a.ffmpeg)
        if kit is None:
            return
        kit.run_vegas(str(folder), str(script), a.vegas)
    check(kit, folder, a.ffmpeg)
    print(f"{kit.failures} of {kit.checks} checks failed" if kit.failures else f"All {kit.checks} checks passed")
    sys.exit(1 if kit.failures else 0)


if __name__ == "__main__":
    main()
