r"""Test-only: picks a few highlights of a movie project, and the settings it was captured with (#1863).

Not part of DoD Studio. It only reads the project, Studio's settings, the demos and the finished
renders. It writes in --out alone: copies of the picked demos, clips.json and movie.json, for
`direct_nvenc.py record --plan movie`.

    movie_clips.py --find mymovie --out DIR [--ffmpeg FFMPEG] [--count 4]
    movie_clips.py --project X.dodstudio --out DIR ...

A command that holds a password is left out, and no command is printed whole: only its name.

The settings come, each from the first place that has it, from what the project's takes recorded,
from the finished renders themselves (size and rate), and from Studio's settings as they are now.
"source" in what is printed says which. Recorders' own demos (POV) only.
"""
import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import demo_find  # noqa: E402
import kit_paths  # noqa: E402

NO_WINDOW = 0x08000000 if os.name == "nt" else 0
CAPTURE = {"utvideo": "-c:v utvideo -pix_fmt gbrp", "ffv1": "-c:v ffv1 -level 3 -pix_fmt bgr0",
           "x264_lossless": "-c:v libx264rgb -qp 0 -pix_fmt bgr24", "rawvideo": "-c:v rawvideo -pix_fmt bgr24"}


def prores(profile, pix_fmt="yuv422p10le"):
    return ["-c:v", "prores_aw", "-profile:v", profile, "-pix_fmt", pix_fmt]


# The renders that go in a .mov, as native/src/hlcr/renderer/ffmpeg_args.rs writes them.
RENDER = {"prores": prores("3"), "prores_422": prores("2"), "prores_lt": prores("1"), "prores_4444": prores("4", "yuv444p10le"),
          "dnxhr": ["-c:v", "dnxhd", "-profile:v", "dnxhr_hq", "-pix_fmt", "yuv422p"]}
# The recording owns these, or they would end the pass, load something else or change the player's keys.
OWNED = {"mirv_recordmovie_start", "mirv_recordmovie_stop", "mirv_movie_ffmpeg", "mirv_movie_filename", "mirv_movie_fps",
         "host_framerate", "r_norefresh", "r_drawentities", "cl_lw", "ds_capture_batch", "ds_capture_schedule", "ds_demo_seek_to",
         "quit", "exit", "_restart", "disconnect", "connect", "retry", "reconnect", "map", "changelevel", "record", "stop", "playdemo",
         "viewdemo", "mirv_movie_export_sound", "mirv_movie_simulate", "mirv_movie_stereomode", "mirv_movie_depthdump",
         "ds_player_spray", "ds_debug_hang_test", "startmovie", "endmovie", "bind", "unbind", "unbindall", "writecfg", "host_writeconfig"}
LAYERS = {"mirv_movie_separate_hud": "separate HUD", "mirv_movie_splitstreams": "splitstream"}
PRE_ENTITY_LIMIT = 256
# Bytes on disk next to raw 24-bit frames, on the high side of what entries 1 and 2 of #1863 measured.
SIZE = {"utvideo": 0.5, "ffv1": 0.45, "x264_lossless": 0.45, "rawvideo": 1.0,
        "prores": 0.26, "prores_422": 0.19, "prores_lt": 0.11, "prores_4444": 0.35, "dnxhr": 0.25}


# ---- Commands -----------------------------------------------------------------------


def is_secret(line):
    """Whether a line may hold a password: any word of it that is a password's name, or a `setinfo`, whose keys can be anything."""
    for word in re.findall(r"[a-z0-9_]+", line.lower()):
        if "password" in word or "passwd" in word or "secret" in word or "rcon" in word or word == "setinfo":
            return True
        if any(re.fullmatch(r"(pw|pwd|pass|key|token)\d*", part) for part in word.split("_")):
            return True
    return False


def words_of(line):
    """The first word of each command on a line, an alias's body included."""
    return [m.group(1).lower() for part in re.split(r'[;"]', line) if (m := re.match(r"\s*(\w+)", part))]


def sort_commands(lines):
    """(kept, left out for a password, left out because the recording owns them, layers asked for)."""
    kept, secret, owned, layers = [], [], [], set()
    for line in lines:
        line = " ".join(str(line).split())
        if not line:
            continue
        words = words_of(line)
        for word, value in re.findall(r"(mirv_movie_\w+)\s+\"?(\d+)", line.lower()):
            if word in LAYERS and int(value):
                layers.add(LAYERS[word])
        if is_secret(line):
            secret.append(words[0] if words and not is_secret(words[0]) else "a password")
        elif any(w in OWNED or w in LAYERS for w in words):
            owned.append(next(w for w in words if w in OWNED or w in LAYERS))
        else:
            kept.append(line)
    return kept, secret, owned, layers


def layers_in_configs(folder):
    """The layers a config of the game asks for: config name and layer, never a line."""
    found = set()
    for path in sorted(Path(folder).glob("*.cfg")):
        if path.name.lower().startswith("dodstudio_"):
            continue
        text = "\n".join(line.split("//")[0] for line in path.read_text(encoding="latin-1").splitlines())
        found |= {f"{layer} in {path.name}" for layer in sort_commands(text.splitlines())[3]}
    return sorted(found)


# ---- The project --------------------------------------------------------------------


def find_project(name, settings):
    """The newest project file with `name` in its own name, from Studio's recent list and the folders it names."""
    recent = [Path(p) for p in settings.get("recent_projects") or []]
    folders = {p.parent for p in recent} | {Path.home() / "Documents" / "dod-studio" / "projects"}
    files = {p for p in recent} | {p for f in folders if f.is_dir() for ext in ("*.dodstudio", "*.json") for p in f.glob(ext)}
    hits = [p for p in files if name.lower() in p.name.lower() and ".before-v" not in p.name and p.is_file()]
    return sorted(hits, key=lambda p: p.stat().st_mtime, reverse=True)


def uid_of(demo, row):
    kills = row.get("kills") or [[row.get("start_tick")], [row.get("end_tick")]]
    return f"{demo['path']}#{row.get('player_index')}#{kills[0][0]}#{kills[-1][0]}"


def takes_by_uid(project):
    found = {}
    for key, uids in (project.get("takeIndex") or {}).items():
        for uid in uids:
            found.setdefault(uid, []).append(key)
    return found


def renders_of(project, keys):
    """The finished videos of these takes that are still on disk, newest first."""
    got = [r for key in keys for r in (project.get("takeRenders") or {}).get(key, [])
           if r.get("stream", "all") == "all" and not r.get("forgotten") and r.get("output_path")]
    return [r for r in sorted(got, key=lambda r: r.get("started_unix_ms", 0), reverse=True) if Path(r["output_path"]).is_file()]


def times_by_cache(demo, row, cached):
    """A row's kills on the demo player's clock, for a project saved before it kept them: the recorder's kills
    in Studio's analyzer cache with the same gaps between them. None when no one place fits."""
    kills = [k[1] for k in row.get("kills") or []]
    entry = cached.get(str(demo["path"]).replace("/", "\\").lower())
    if len(kills) < 2 or not entry:
        return None
    mine = [k for k in entry["kills"] if k["killer"] == entry["recorder_id"] and not k["teamkill"]]
    fits = [mine[i:i + len(kills)] for i in range(len(mine) - len(kills) + 1)
            if all(abs((mine[i + n]["viewdemo"] - mine[i]["viewdemo"]) - (kills[n] - kills[0])) < 0.15 for n in range(len(kills)))]
    return [k["viewdemo"] for k in fits[0]] if len(fits) == 1 else None


def protocol(path):
    """The demo's network protocol, or None when it isn't a demo."""
    with open(path, "rb") as f:
        head = f.read(16)
    return struct.unpack("<i", head[12:16])[0] if head[:6] == b"HLDEMO" and len(head) == 16 else None


def seconds_left(row, last):
    """From the last kill to the demo's end, or None when the project doesn't say."""
    if not row.get("total_demo_frames"):
        return None
    try:
        return (row["total_demo_frames"] - row["kills"][last][0]) / row["demo_fps"]
    except (KeyError, IndexError, TypeError, ZeroDivisionError):
        return None


def candidates(project, movie, cached, shortest, longest):
    """Every highlight that can be used, best first, and why the others can't."""
    install, lead, trail = movie["install"], movie["lead"], movie["trail"]
    # The demo has to play on past the last command, too.
    settle = max([lead + 10] + [t["offset"] + 2 for t in movie["timed"] if not t["after"]])
    needs_after = max([trail + 1] + [t["offset"] + 1 for t in movie["timed"] if t["after"]])
    takes, good, out = takes_by_uid(project), [], Counter()
    for demo in project.get("demos") or []:
        rows = demo.get("streaks") or []
        path = Path(demo["path"])
        why = None
        if not demo.get("is_pov"):
            why = "not a POV demo"
        elif demo.get("no_camera_data"):
            why = "no camera data"
        elif not path.is_file():
            why = "the demo isn't there"
        elif protocol(path) != 48:
            why = "an old demo that Studio converts first"
        elif install == "pre" and (demo.get("peak_packet_entities") or 0) > PRE_ENTITY_LIMIT:
            why = "too many entities for the PRE install"
        if why:
            out[why] += len(rows)
            continue
        for row in rows:
            keys = takes.get(uid_of(demo, row), [])
            renders = renders_of(project, keys)
            if row.get("spectated") or row.get("player_index") != demo.get("local_player_index"):
                out["another player's kills"] += 1
            elif row.get("curation") == "Skip":
                out["marked Skip"] += 1
            elif not (row.get("curation") == "Keep" or keys):
                out["not kept or captured"] += 1
            else:
                times = row.get("viewdemo_times") or times_by_cache(demo, row, cached)
                if not times:
                    out["no time on the demo player's clock"] += 1
                    continue
                last = min(row.get("end_index", len(times) - 1), len(times) - 1)
                first = min(row.get("start_index", 0), last)
                # The demo player's clock can start far from zero, so the recording's own start counts too.
                into = row["kills"][first][0] / row["demo_fps"] if row.get("demo_fps") else None
                if into is not None and into < settle:
                    out["too early in the demo"] += 1
                    continue
                start, end = times[first] - lead, times[last] + trail
                left = seconds_left(row, last)
                if left is not None and left < needs_after:
                    out["the demo ends too soon after it"] += 1
                    continue
                if start < 60 or not shortest <= end - start <= longest:
                    out["too early in the demo" if start < 60 else "too short or too long"] += 1
                    continue
                good.append({"demo": str(path), "map": demo.get("map_name") or "", "recorder": demo.get("recorder_id") or demo.get("recorder_name") or str(path),
                             "start": round(start, 3), "length": round(end - start, 3),
                             "first_kill": round(times[first], 3), "last_kill": round(times[last], 3), "kills": last - first + 1, "takes": keys,
                             "old": renders[0] if renders else None})
    good.sort(key=lambda c: (c["old"] is None, not c["takes"], -c["kills"], c["length"]))
    return good, out


def pick(good, count, total):
    """From different demos, then maps, then recorders, as far as that goes, and no longer than `total` seconds together."""
    chosen = []
    for same in (("demo", "map", "recorder"), ("demo", "map"), ("demo",)):
        for c in good:
            if len(chosen) == count:
                return chosen
            if c not in chosen and all(c[k] != x[k] for x in chosen for k in same) and sum(x["length"] for x in chosen) + c["length"] <= total:
                chosen.append(c)
    return chosen


# ---- The settings -------------------------------------------------------------------


def recorded_settings(project):
    """What the project's takes say they were captured with: (settings, how many takes, of how many that say)."""
    said = [c["settings"] for c in (project.get("takeCaptures") or {}).values() if c.get("settings")]
    if not said:
        return None, 0, 0
    most, count = Counter(s.get("hash") for s in said).most_common(1)[0]
    return next(s for s in reversed(said) if s.get("hash") == most), count, len(said)


def older_record(project, key):
    """The most common `capture_fps` or `capture_mode` of takes from before they recorded everything else."""
    said = [c[key] for c in (project.get("takeCaptures") or {}).values() if c.get(key)]
    return Counter(said).most_common(1)[0] + (len(said),) if said else None


def look_at(path, ffmpeg):
    """A finished video's size, rate and codec."""
    exe = Path(ffmpeg).with_name("ffprobe" + Path(ffmpeg).suffix) if os.path.dirname(ffmpeg) else "ffprobe"
    r = subprocess.run([str(exe), "-v", "error", "-select_streams", "v:0", "-show_entries",
                        "stream=width,height,r_frame_rate,codec_name,profile,pix_fmt,duration:stream_tags=encoder", "-of", "json", str(path)],
                       capture_output=True, creationflags=NO_WINDOW)
    streams = json.loads(r.stdout or b"{}").get("streams") if r.returncode == 0 else None
    if not streams:
        return None
    s = streams[0]
    top, bottom = (int(x) for x in s["r_frame_rate"].split("/"))
    return {"width": s["width"], "height": s["height"], "fps": round(top / bottom) if bottom else 0, "codec": s.get("codec_name"),
            "profile": s.get("profile"), "pixels": s.get("pix_fmt"), "seconds": round(float(s.get("duration") or 0), 2),
            "encoder": (s.get("tags") or {}).get("encoder")}


def movie_settings(project, settings, videos):
    """The settings both ways record with, where each came from, and what to say about them."""
    take, count, of = recorded_settings(project)
    source, notes = {}, []

    def from_take(name, key, otherwise, older=None):
        value = take.get(key) if take else None
        if value in (None, "", 0) and older and (found := older_record(project, older)):
            source[name] = f"{found[1]} of the {found[2]} takes that say"
            return found[0]
        source[name] = f"{count} of the {of} takes that say" if value not in (None, "", 0) else "Studio's settings now"
        return value if value not in (None, "", 0) else otherwise

    m = {"width": from_take("size", "width", settings.get("resolution_width") or 2560),
         "height": from_take("size", "height", settings.get("resolution_height") or 1440),
         "fps": from_take("rate", "fps", settings.get("capture_fps") or 300, "capture_fps")}
    if videos:
        (w, h, fps), n = Counter((v["width"], v["height"], v["fps"]) for v in videos).most_common(1)[0]
        said = f"{n} of the {len(videos)} finished videos looked at"
        if (w, h, fps) != (m["width"], m["height"], m["fps"]):
            notes.append(f"{said} are {w}x{h} at {fps}")
        if not take:
            m["width"], m["height"], source["size"] = w, h, said
            if not older_record(project, "capture_fps"):
                m["fps"], source["rate"] = fps, said
    mode = from_take("capture mode", "mode", settings.get("capture_mode") or "frame_sequence", "capture_mode")
    codec = from_take("capture codec", "codec", settings.get("ffmpeg_capture_codec") or "utvideo")
    if mode != "direct_to_video" or codec not in CAPTURE:
        notes.append(f"the movie's capture is {mode} {codec if mode == 'direct_to_video' else ''}".strip() + ": today's way is recorded as Ut Video here")
        codec = "utvideo"
    m["capture_codec"], m["capture_args"] = codec, CAPTURE[codec]
    rendered = Counter(r.get("codec") for rs in (project.get("takeRenders") or {}).values() for r in rs if r.get("stream", "all") == "all")
    render = rendered.most_common(1)[0][0] if rendered else settings.get("finish_codec_video")
    if render in (None, "", "render_tab"):
        render = settings.get("render_codec") or "prores_422"
    source["render"] = f"{rendered[render]} of the {sum(rendered.values())} renders the project lists" if rendered else "Studio's settings now"
    if render not in RENDER:
        notes.append(f"the movie's renders are {render}: today's way renders to ProRes 422 here")
        render = "prores_422"
    m["render_codec"], m["render_args"] = render, RENDER[render]
    install = (take or {}).get("install") or Path(settings.get("hl_path") or "").parent.name
    source["install"] = f"{count} of the {of} takes that say" if (take or {}).get("install") else "Studio's settings now"
    named = [k for k, folder in kit_paths.INSTALL_FOLDERS.items() if folder.lower() == install.lower()]
    if not named:
        named = ["post" if "post" in install.lower() else "pre"]
        notes.append(f"the movie's install isn't one of the two movie installs: {named[0].upper()} is used")
    m["install"], m["game_folder"] = named[0], settings.get("game_folder") or "dod"
    lines = (take or {}).get("lines") if take else settings.get("init_commands")
    timed = (take or {}).get("commands") if take else settings.get("custom_commands")
    source["commands"] = f"{count} of the {of} takes that say" if take else "Studio's settings now"
    m["lines"], secret, owned, layers = sort_commands(lines or [])
    m["timed"] = []
    for c in timed or []:
        kept, s, o, more = sort_commands([c.get("command", "")])
        secret, owned, layers = secret + s, owned + o, layers | more
        m["timed"] += [{"command": k, "offset": float(c.get("offset_seconds") or 0), "after": c.get("relation") == "After"} for k in kept]
    # A take's own `before` and `after` are the settle time around the recording, not the recording.
    for name, key in (("lead", "record_start_lead"), ("trail", "record_stop_trail")):
        value = settings.get(key)
        m[name] = float(5 if value is None else value)
    source["seconds before and after the kills"] = "Studio's settings now"
    gaps = (take or settings).get("kill_gaps") or {}
    if "forward" in str(gaps.get("mode", "")).lower():
        notes.append("the movie fast-forwards long gaps between kills: the clips here run at normal speed, both ways")
    m["renders"] = max(1, int(settings.get("render_max_concurrent") or 2))
    m["while_capturing"] = min(m["renders"], max(1, int(settings.get("renders_while_capturing") or 1)))
    if secret:
        notes.append(f"{len(secret)} command(s) that may hold a password left out")
    if owned:
        notes.append(f"left out because the recording sets them: {', '.join(sorted(set(owned)))}")
    layers |= set(layers_in_configs(kit_paths.install_dir(m["install"]) / m["game_folder"]))
    if layers:
        notes.append(f"the movie asks for {', '.join(sorted(layers))}, which direct NVENC would leave to today's way: these clips are recorded as one plain picture, both ways")
    m["source"], m["notes"] = source, notes
    return m


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--project", type=Path)
    p.add_argument("--find", help="part of the project's file name")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--ffmpeg", default="ffmpeg")
    p.add_argument("--count", type=int, default=4)
    p.add_argument("--shortest", type=float, default=8, help="seconds a clip has to last")
    p.add_argument("--longest", type=float, default=22)
    p.add_argument("--total", type=float, default=60, help="seconds of clips, all together")
    a = p.parse_args()
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    settings = json.loads((kit_paths.studio_appdata() / "settings.json").read_text(encoding="utf-8-sig"))
    if not a.project:
        found = find_project(a.find or sys.exit("name --project or --find"), settings)
        for path in found:
            print(f"project file: {path}")
        a.project = found[0] if found else sys.exit("no project file with that in its name: look for it and pass --project")
    print(f"using: {a.project}")
    project = json.loads(a.project.read_text(encoding="utf-8-sig"))
    (a.out / "demos").mkdir(parents=True, exist_ok=False)
    videos = [r for r in renders_of(project, project.get("takeRenders") or {})][:8]
    movie = movie_settings(project, settings, [v for v in (look_at(r["output_path"], a.ffmpeg) for r in videos) if v])
    cached = {}
    if any(row.get("kills") and not row.get("viewdemo_times") for d in project.get("demos") or [] for row in d.get("streaks") or []):
        try:
            known, _ = demo_find.load(demo_find.schema_dir(kit_paths.studio_appdata() / "analyzer_cache"))
        except SystemExit as why:
            print(f"kill times can't be looked up: {why}")
            known = []
        cached = {d["path"].replace("/", "\\").lower(): d for d in known}
    good, out = candidates(project, movie, cached, a.shortest, a.longest)
    chosen = pick(good, a.count, a.total)
    clips = []
    for i, c in enumerate(chosen, 1):
        name = f"m{i}_{re.sub(r'[^a-z0-9]', '', c['map'].lower().removeprefix('dod_'))[:12] or 'map'}"
        copy = a.out / "demos" / f"{name}.dem"
        shutil.copyfile(c["demo"], copy)
        old = c["old"] and {"path": c["old"]["output_path"], "codec": c["old"].get("codec"), **(look_at(c["old"]["output_path"], a.ffmpeg) or {})}
        clips.append({"name": name, "demo": str(copy).replace("\\", "/"), "start": c["start"], "length": c["length"],
                      "first_kill": c["first_kill"], "last_kill": c["last_kill"], "old": old})
        print(f"{name}: {Path(c['demo']).name}, {c['kills']} kills, from {c['start']} s for {c['length']} s, "
              f"{'finished video: ' + Path(old['path']).name if old else 'no finished video on disk'}")
    (a.out / "clips.json").write_text(json.dumps(clips, indent=1), encoding="utf-8")
    # The first lossless pass and its renders stay, and most of the second's are there at once.
    raw = movie["width"] * movie["height"] * 3 * movie["fps"] * sum(c["length"] for c in clips)
    movie["needs_gb"] = round(raw * (SIZE[movie["capture_codec"]] + SIZE[movie["render_codec"]]) * 1.7 / 1e9) + 10
    (a.out / "movie.json").write_text(json.dumps(movie, indent=1), encoding="utf-8")
    show = {k: v for k, v in movie.items() if k not in ("lines", "timed")}
    print(json.dumps(show, indent=1))
    print(f"commands kept: {len(movie['lines'])} at the start ({', '.join(sorted({w for x in movie['lines'] for w in words_of(x)[:1]}))}), {len(movie['timed'])} at set times")
    print(f"highlights that could be used: {len(good)}. Left out: {dict(out)}")
    if len(clips) < 2:
        sys.exit("fewer than two clips: see the numbers above")


if __name__ == "__main__":
    main()
