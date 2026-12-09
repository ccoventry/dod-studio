"""Kill-feed pictures for video editors: one transparent PNG per kill.

Reads the kills `killfeed_dump` prints (analysis/examples/killfeed_dump.rs),
keeps one player's kills in a time range, and draws the kill feed as the game
lays it out (killer, gap, weapon icon, victim, right-aligned, newest at the
bottom), scaled to any resolution. Each new kill gets a new picture holding
every kill so far, plus timeline.csv saying when each picture starts.

    python -I tools/killfeed_png.py kills.tsv out_dir --player m00cat
        --from 25:57 --to 27:17 --height 2160

Weapon icons come from the game's own sprites (hud.txt + weapons*.spr), so
the game folder is needed (--game).
"""

import argparse
import csv
import os
import struct
import sys

from PIL import Image, ImageDraw, ImageFont

PRE = "C:/Program Files (x86)/Steam/steamapps/common/Half-Life - PRE-Anniversary for Movies/dod"

# DoD's weapon-sprite table, indexed by the DeathMsg weapon byte
# (goldsrc-hooks/src/deathmsg.rs WEAPON_SPRITES).
WEAPON_SPRITES = [
    "", "d_amerknife", "d_gerknife", "d_colt",
    "d_luger", "d_garand", "d_scopedkar", "d_thompson",
    "d_mp44", "d_spring", "d_kar", "d_bar",
    "d_mp40", "d_grenade", "d_stick", "d_stick",
    "d_grenade", "d_mg42", "d_30cal", "d_spade",
    "d_m1carbine", "d_mg34", "d_greasegun", "d_fg42",
    "d_k43", "d_enfield", "d_sten", "d_bren",
    "d_webley", "d_bazooka", "d_pschreck", "d_piat",
    "d_mortar", "d_binoculars", "d_satchel", "d_scopedfg42",
    "d_fcarbine", "d_bayonet", "d_scopedenfield", "d_britgrenade",
    "d_britknife", "d_mortar", "d_garandbutt", "d_enfbayonet",
]

# The game's name colours (docs/goldsrc_death_notices.md, backdrop.rs):
# Allies (0.3, 0.4, 0.3), Axis (1.0, 0.25, 0.25).
TEAM_COLOURS = {"allies": (77, 102, 77), "axis": (255, 64, 64), "-": (255, 255, 255)}

# Layout in the game's 480-line units: the feed starts 20 down, the killer's
# name ends 5 before the icon, the line is as tall as its icon.
TOP = 20
GAP = 5
FONT_TALL = 12


def parse_colour(text):
    t = text.lstrip("#")
    if len(t) == 3:
        t = "".join(c * 2 for c in t)
    if len(t) != 6:
        raise argparse.ArgumentTypeError(f"colour {text!r}: use #rrggbb")
    return tuple(int(t[i:i + 2], 16) for i in (0, 2, 4))


def parse_time(text):
    """m:ss, m:ss.cc, m:ss:cc (viewdemo) or plain seconds."""
    parts = text.split(":")
    if len(parts) == 1:
        return float(parts[0])
    if len(parts) == 3:
        return int(parts[0]) * 60 + int(parts[1]) + int(parts[2]) / 100
    return int(parts[0]) * 60 + float(parts[1])


def viewdemo_time(seconds):
    m, s = divmod(seconds, 60)
    return f"{int(m)}:{int(s):02d}:{int(round((s % 1) * 100)) % 100:02d}"


def read_sprite(path):
    """First frame of a GoldSrc .spr (version 2), index 255 transparent."""
    with open(path, "rb") as f:
        data = f.read()
    if data[:4] != b"IDSP":
        raise ValueError(f"{path}: not a sprite")
    off = 40
    (count,) = struct.unpack_from("<h", data, off)
    off += 2
    palette = data[off:off + count * 3]
    off += count * 3
    _group, _ox, _oy, w, h = struct.unpack_from("<iiiii", data, off)
    off += 20
    pixels = data[off:off + w * h]
    img = Image.new("RGBA", (w, h))
    out = []
    for i in pixels:
        if i == 255:
            out.append((0, 0, 0, 0))
        else:
            out.append((palette[i * 3], palette[i * 3 + 1], palette[i * 3 + 2], 255))
    img.putdata(out)
    return img


def load_icons(game):
    """d_* name -> RGBA icon cut from the 640 sprite sheets."""
    sheets, icons = {}, {}
    with open(os.path.join(game, "sprites", "hud.txt"), encoding="latin-1") as f:
        for line in f:
            p = line.split()
            if len(p) != 7 or not p[0].startswith("d_") or p[1] != "640":
                continue
            name, _, sheet, x, y, w, h = p
            if sheet not in sheets:
                sheets[sheet] = read_sprite(os.path.join(game, "sprites", sheet + ".spr"))
            x, y, w, h = int(x), int(y), int(w), int(h)
            icons[name.lower()] = sheets[sheet].crop((x, y, x + w, y + h))
    return icons


def read_kills(path, player, t0, t1):
    kills = []
    with open(path, encoding="utf-8") as f:
        for row in csv.reader(f, delimiter="\t"):
            if len(row) < 7:
                continue
            t = float(row[0])
            if not (t0 <= t <= t1):
                continue
            if player and player.lower() not in row[1].lower():
                continue
            kills.append({
                "time": t, "killer": row[1], "killer_team": row[2],
                "victim": row[3], "victim_team": row[4],
                "weapon": int(row[5]), "headshot": row[6] == "Yes",
            })
    return kills


def text_width(draw, text, font):
    return draw.textlength(text, font=font) if text else 0


def render(lines, args, icons, font, scale):
    W, H = args.width, args.height
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    gap = round(GAP * scale)
    margin = round(args.margin * scale)
    y = args.top if args.top is not None else round(TOP * scale)
    for k in lines:
        name = WEAPON_SPRITES[k["weapon"]] if 0 < k["weapon"] < len(WEAPON_SPRITES) else "d_world"
        icon = icons.get(name) or icons["d_world"]
        iw, ih = round(icon.width * scale), round(icon.height * scale)
        icon = icon.resize((iw, ih), Image.LANCZOS if args.smooth_icons else Image.NEAREST)
        line_h = round(args.line_height * scale) if args.line_height else ih
        vw = text_width(d, k["victim"], font)
        kw = text_width(d, k["killer"], font)
        x_victim = W - margin - vw
        x_icon = x_victim - iw
        x_killer = x_icon - gap - kw
        # Text sits vertically centred on the line, as the icon is.
        asc, desc = font.getmetrics()
        ty = y + (line_h - (asc + desc)) // 2
        iy = y + (line_h - ih) // 2
        kc = args.allies if k["killer_team"] == "allies" else args.axis if k["killer_team"] == "axis" else TEAM_COLOURS["-"]
        vc = args.allies if k["victim_team"] == "allies" else args.axis if k["victim_team"] == "axis" else TEAM_COLOURS["-"]
        stroke = dict(stroke_width=round(args.outline * scale), stroke_fill=(0, 0, 0, 255)) if args.outline else {}
        if k["killer"]:
            d.text((x_killer, ty), k["killer"], font=font, fill=kc + (255,), **stroke)
        img.alpha_composite(icon, (int(x_icon), iy))
        d.text((x_victim, ty), k["victim"], font=font, fill=vc + (255,), **stroke)
        y += line_h + round(args.spacing * scale)
    return img


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("kills", help="TSV from killfeed_dump")
    ap.add_argument("out", help="output folder")
    ap.add_argument("--player", default="", help="keep kills whose killer name contains this")
    ap.add_argument("--from", dest="t0", type=parse_time, default=0.0, help="viewdemo time, m:ss")
    ap.add_argument("--to", dest="t1", type=parse_time, default=1e9)
    ap.add_argument("--width", type=int, default=3840)
    ap.add_argument("--height", type=int, default=2160)
    ap.add_argument("--hud-scale", type=float, default=1.0, help="size on top of the game's own (1 = as the game at this height)")
    ap.add_argument("--top", type=int, help="y of the first line in pixels (default: the game's)")
    ap.add_argument("--margin", type=float, default=4, help="right margin, 480-line units")
    ap.add_argument("--spacing", type=float, default=0, help="extra space between lines, 480-line units")
    ap.add_argument("--line-height", type=float, default=0, help="fixed line height, 480-line units (default: the icon's, as the game)")
    ap.add_argument("--max-lines", type=int, default=0, help="keep only the newest N lines (0 = all)")
    ap.add_argument("--newest-top", action="store_true", help="newest kill on top instead of at the bottom")
    ap.add_argument("--font", default="C:/Windows/Fonts/tahoma.ttf")
    ap.add_argument("--allies", type=parse_colour, default=TEAM_COLOURS["allies"])
    ap.add_argument("--axis", type=parse_colour, default=TEAM_COLOURS["axis"])
    ap.add_argument("--outline", type=float, default=0, help="black outline around names, 480-line units")
    ap.add_argument("--smooth-icons", action="store_true", help="smooth icon scaling instead of crisp pixels")
    ap.add_argument("--game", default=PRE, help="the game's dod folder (for the icons)")
    ap.add_argument("--clip-start", type=parse_time, help="demo time the video clip starts at; adds clip_seconds to timeline.csv")
    ap.add_argument("--preview", action="store_true", help="also write preview_NN.png over grey")
    args = ap.parse_args()

    kills = read_kills(args.kills, args.player, args.t0, args.t1)
    if not kills:
        sys.exit("no kills match that player and time range")
    scale = args.height / 480 * args.hud_scale
    icons = load_icons(args.game)
    font = ImageFont.truetype(args.font, round(FONT_TALL * scale))
    os.makedirs(args.out, exist_ok=True)

    with open(os.path.join(args.out, "timeline.csv"), "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["file", "demo_time", "seconds_after_first", "clip_seconds", "killer", "weapon", "victim", "headshot"])
        for n in range(1, len(kills) + 1):
            shown = kills[:n]
            if args.max_lines:
                shown = shown[-args.max_lines:]
            if args.newest_top:
                shown = list(reversed(shown))
            img = render(shown, args, icons, font, scale)
            name = f"killfeed_{n:02d}.png"
            img.save(os.path.join(args.out, name))
            if args.preview:
                bg = Image.new("RGBA", img.size, (90, 90, 90, 255))
                bg.alpha_composite(img)
                bg.convert("RGB").save(os.path.join(args.out, f"preview_{n:02d}.png"))
            k = kills[n - 1]
            w.writerow([name, viewdemo_time(k["time"]), f"{k['time'] - kills[0]['time']:.2f}",
                        f"{k['time'] - args.clip_start:.2f}" if args.clip_start is not None else "",
                        k["killer"], WEAPON_SPRITES[k["weapon"]][2:], k["victim"], "yes" if k["headshot"] else ""])
    print(f"{len(kills)} pictures in {args.out}")


if __name__ == "__main__":
    main()
