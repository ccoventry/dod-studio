"""Picks rule kills to look at in game, without saying what the map made of them.

    python pick_samples.py HLTV.csv known-demos.txt picks.csv key.csv

`HLTV.csv` comes from `wallshot_check --all --csv`. Kills are drawn from ten
demos that are not in `known-demos.txt`, alike from each class. `picks.csv` is
for whoever judges them; `key.csv` holds the answers and stays shut until then.
"""

import collections
import csv
import random
import sys
from pathlib import Path

DEMOS = 10
WANTED = {"wall, near its edge": 7, "wall": 7, "corner": 12, "see-through": 6}
SHOWN = ["pick", "demo", "time", "killer", "victim", "weapon", "distance"]
SHOWN += ["killer eyes", "victim at"]


def group(row):
    if row["class"] == "wall" and int(row["gap"]) <= 16:
        return "wall, near its edge"
    return row["class"]


def main():
    table, known, picks_path, key_path = sys.argv[1:]
    text = Path(known).read_text(encoding="utf-8-sig").splitlines()
    known = {Path(line.strip().replace("\\", "/")).stem.lower() for line in text}
    with open(table, encoding="utf-8") as file:
        rows = [r for r in csv.DictReader(file) if r["class"] in ("wall", "corner", "see-through")]
    rows = [r for r in rows if r["type"] == "HLTV" and r["demo"] not in known]
    chance = random.Random(621)
    demos = sorted({r["demo"] for r in rows})
    demos = set(chance.sample(demos, min(DEMOS, len(demos))))
    groups = collections.defaultdict(list)
    for row in rows:
        if row["demo"] in demos:
            groups[group(row)].append(row)
    picks = []
    for name, wanted in WANTED.items():
        picks += chance.sample(groups[name], min(wanted, len(groups[name])))
    picks.sort(key=lambda r: (r["demo"], float(r["time"])))
    for number, row in enumerate(picks, 1):
        row["pick"] = number
    for path, columns in [(picks_path, SHOWN), (key_path, [*SHOWN, "class", "gap", "shown", "holes"])]:
        with open(path, "w", encoding="utf-8", newline="") as file:
            writer = csv.DictWriter(file, columns, extrasaction="ignore")
            writer.writeheader()
            writer.writerows(picks)
    print(len(picks), "picks from", len({r["demo"] for r in picks}), "demos")


if __name__ == "__main__":
    main()
