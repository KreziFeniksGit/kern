"""Mesh every recipe in the repository with two kern builds and compare.

usage: python evidence/threads/compare.py OLD_EXE NEW_EXE OUT.json [--cap SECONDS]

Reports parts whose outcome, triangle count or time changed; the new STL is
checked by `bench.check_stl`. Threaded recipes are left to bench.py.
"""
import glob
import json
import os
import sys

from bench import ROOT, check_stl, option, run


def main():
    old, new, out = sys.argv[1:4]
    cap = float(option("--cap", "30"))
    names = []
    for pattern in ("examples/**/*.json", "evidence/round2[0-9]/recipes/*.json",
                    "evidence/round31/recipes/*.json", "evidence/ai_usability_round2/recipes/*.json"):
        names += glob.glob(os.path.join(ROOT, *pattern.split("/")), recursive=True)
    rows, same = [], 0
    totals = [0.0, 0.0]
    for path in sorted(set(names)):
        with open(path, encoding="utf8") as handle:
            text = handle.read()
        if '"ops"' not in text or '"thread"' in text:
            continue
        cells = []
        for k, exe in enumerate((old, new)):
            if os.path.exists("cmp.stl"):
                os.remove("cmp.stl")
            seconds, code, reply = run([exe, "mesh", path, "--out", "cmp.stl"], cap)
            totals[k] += seconds
            cell = {"s": round(seconds, 2), "ok": code == 0}
            if code == 0:
                cell.update(check_stl("cmp.stl"))
            else:
                cell["message"] = reply[:200]
            cells.append(cell)
        a, b = cells
        faster = abs(a["s"] - b["s"]) > max(0.5, 0.3 * a["s"])
        bad = b["ok"] and (b["open_edges"] or b["degenerate"])
        if bad or faster or a["ok"] != b["ok"] or a.get("triangles") != b.get("triangles"):
            row = {"part": os.path.relpath(path, ROOT).replace("\\", "/"), "old": a, "new": b}
            rows.append(row)
            print(json.dumps(row), flush=True)
        else:
            same += 1
    summary = {"same": same, "changed": len(rows), "old_s": round(totals[0], 1), "new_s": round(totals[1], 1)}
    print(json.dumps(summary))
    with open(out, "w", newline="\n") as handle:
        json.dump({"summary": summary, "changed": rows}, handle, indent=1)
        handle.write("\n")


if __name__ == "__main__":
    main()
