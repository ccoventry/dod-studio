"""Does an HLTV demo show the same wallshots as the players' own demos (#621)?

    python compare_hltv.py POV.csv HLTV.csv

Both files come from `wallshot_check --all --csv`. The WSOD25 matches were
recorded both ways (`wsod25_grp4_h2_element` and `wsod25_grp4_h2_hltv`), so
each of a recorder's own kills is looked up in its match's HLTV demo by killer,
victim and gun, at that pair's usual time difference.
"""

import collections
import csv
import re
import statistics
import sys

SAME_SECS = 0.6


def read(path):
    with open(path, encoding="utf-8") as file:
        return list(csv.DictReader(file))


def match_of(demo):
    found = re.match(r"wsod25_(grp\d_h\d|ply\d_m\d_h\d)", demo)
    return found and found[1]


def names(row):
    return row["killer"], row["victim"], row["weapon"]


def main():
    hltv = collections.defaultdict(list)
    for row in read(sys.argv[2]):
        if row["type"] == "HLTV" and match_of(row["demo"]):
            hltv[match_of(row["demo"])].append(row)
    demos = collections.defaultdict(list)
    for row in read(sys.argv[1]):
        if row["type"] == "POV" and row["whose"] == "recorder's":
            demos[row["demo"]].append(row)

    tables = collections.defaultdict(collections.Counter)
    for demo, kills in demos.items():
        others = hltv.get(match_of(demo), [])
        gaps = [
            float(o["time"]) - float(k["time"])
            for k in kills
            for o in others
            if names(o) == names(k)
        ]
        if not gaps:
            tables["no HLTV demo or no shared kill"]["demos"] += 1
            continue
        close = {g: sum(abs(g - x) <= SAME_SECS for x in gaps) for g in gaps}
        usual = max(gaps, key=close.get)
        gap = statistics.median(x for x in gaps if abs(x - usual) <= SAME_SECS)
        for kill in kills:
            there = [
                o
                for o in others
                if names(o) == names(kill)
                and abs(float(o["time"]) - float(kill["time"]) - gap) <= SAME_SECS
            ]
            said = there[0]["rule"] if there else "kill not found"
            tables["all kills"][f"POV {kill['rule']}, HLTV {said}"] += 1
            if kill["known answer"] == "yes":
                tables["noted wall kills"][f"POV {kill['rule']}, HLTV {said}"] += 1
            if kill["rule"] == "true" and said == "false":
                tables["lost in HLTV because"][there[0]["why not"]] += 1
            if kill["rule"] == "false" and said == "true":
                tables["only in HLTV, the POV demo has"][kill["why not"]] += 1
                print("only in HLTV:", demo, kill["time"], *names(kill), kill["seen"])
    for name, table in tables.items():
        print(f"\n{name}:")
        for what, count in table.most_common():
            print(f"  {what}: {count}")


main()
