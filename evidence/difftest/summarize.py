"""Summarise the printable-parts hunt: counts and one line per bad finding.

    python evidence/difftest/summarize.py
    python evidence/difftest/summarize.py --seed 21 --seed 22

Reads `runs/parts_seed*.jsonl` (the resumable logs) and groups the failing
cases by class, family and the kind of problem, so a hundred copies of one bug
do not hide the second bug.
"""
import argparse
import glob
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))


def signature(r):
    kinds = []
    for p in r.get("problems", []):
        head = re.split(r"[ :(]", p, maxsplit=1)[0]
        kinds.append(head)
    return (r["class"], r.get("family"), tuple(sorted(set(kinds))))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--seed", type=int, action="append")
    ap.add_argument("--log", action="append")
    args = ap.parse_args()
    paths = args.log or sorted(glob.glob(os.path.join(HERE, "runs", "parts_seed*.jsonl")))
    if args.seed:
        paths = [p for p in paths
                 if any(("parts_seed%d" % s) in os.path.basename(p) for s in args.seed)]
    total, counts = 0, {}
    groups = {}
    for path in paths:
        with open(path) as fh:
            for line in fh:
                try:
                    r = json.loads(line)
                except ValueError:
                    continue
                total += 1
                counts[r["class"]] = counts.get(r["class"], 0) + 1
                if r["class"] in ("WRONG", "CRASH", "HANG", "ROUNDTRIP",
                                  "BOTH_WRONG", "OCCT_WRONG", "MINOR"):
                    groups.setdefault(signature(r), []).append(r)
    print("logs:", ", ".join(os.path.basename(p) for p in paths))
    print("cases:", total, counts)
    print()
    for key, items in sorted(groups.items(), key=lambda kv: (kv[0][0], -len(kv[1]))):
        cls, family, kinds = key
        first = items[0]
        print("%-10s %-18s x%-4d %s" % (cls, family, len(items), ", ".join(kinds)))
        print("    first %s: %s" % (first["name"], " | ".join(first["problems"])[:220]))
        if len(items) > 1:
            print("    others: " + ", ".join(r["name"] for r in items[1:8]))


if __name__ == "__main__":
    main()
