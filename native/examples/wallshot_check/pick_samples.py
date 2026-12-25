"""Picks rule kills to look at in game, without saying what the map made of them.

    python pick_samples.py HLTV.csv known-demos.txt picks.csv key.csv [old-picks.csv]

`HLTV.csv` comes from `wallshot_check --all --csv`. Kills are drawn from a
dozen demos that are not in `known-demos.txt`, without those in `old-picks.csv`. `picks.csv` is
for whoever judges them; `key.csv` holds the answers and stays shut until then.
"""

import collections
import csv
import random
import sys
from pathlib import Path

DEMOS = 12
# How many kills from each span of `gap`, so that any limit can be scored.
WANTED = {(4, 8): 6, (12, 16): 9, (20, 32): 9, (48, 99): 8}
SHOWN = ["pick", "demo", "time", "killer", "victim", "weapon", "distance"]
SHOWN += ["killer eyes", "victim at", "hole at"]


def main():
    table, known, picks_path, key_path, *old = sys.argv[1:]
    text = Path(known).read_text(encoding="utf-8-sig").splitlines()
    known = {Path(line.strip().replace("\\", "/")).stem.lower() for line in text}
    with open(table, encoding="utf-8") as file:
        rows = [r for r in csv.DictReader(file) if r["class"] in ("wall", "corner")]
    rows = [r for r in rows if r["type"] == "HLTV" and r["demo"] not in known]
    judged = set()
    for path in old:
        with open(path, encoding="utf-8") as file:
            judged |= {(r["demo"], r["time"]) for r in csv.DictReader(file)}
    rows = [r for r in rows if (r["demo"], r["time"]) not in judged]
    chance = random.Random(621)
    demos = sorted({r["demo"] for r in rows})
    demos = set(chance.sample(demos, min(DEMOS, len(demos))))
    groups = collections.defaultdict(list)
    for row in rows:
        if row["demo"] in demos:
            for span in WANTED:
                if span[0] <= int(row["gap"]) <= span[1]:
                    groups[span].append(row)
    picks = []
    for span, wanted in WANTED.items():
        picks += chance.sample(groups[span], min(wanted, len(groups[span])))
    picks.sort(key=lambda r: (r["demo"], float(r["time"])))
    for number, row in enumerate(picks, 1):
        row["pick"] = number
    for path, columns in [
        (picks_path, SHOWN),
        (key_path, [*SHOWN, "class", "gap", "shown", "holes"]),
    ]:
        with open(path, "w", encoding="utf-8", newline="") as file:
            writer = csv.DictWriter(file, columns, extrasaction="ignore")
            writer.writeheader()
            writer.writerows(picks)
    print(len(picks), "picks from", len({r["demo"] for r in picks}), "demos")


if __name__ == "__main__":
    main()
