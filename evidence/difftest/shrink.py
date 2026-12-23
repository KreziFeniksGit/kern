"""Shrink a differential finding to a small recipe that still fails.

    python evidence/difftest/shrink.py --kern target/release/kern.exe \
        evidence/difftest/findings/p21_00123.json

The predicate is differential, not the closed-form volume: a candidate still
fails when kern and OpenCASCADE disagree on the candidate in the same way the
original finding did. That keeps the shrink valid after a hole or a tool is
removed, which a stored expected volume would not be.

Each round proposes many one-step simplifications (drop a tool, drop an unused
operation, round a number), judges them in one OCCT batch and a few kern runs,
and keeps the smallest that still fails. The result is written next to the
finding as `<name>_min.json` and `<name>_min.md`.
"""
import argparse
import copy
import json
import math
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
import difftest  # noqa: E402
import oracle  # noqa: E402

BAD = ("WRONG", "CRASH", "HANG", "ROUNDTRIP")


def refs(op):
    out = []
    if "base" in op:
        out.append(op["base"])
    out.extend(op.get("tools", []))
    return out


def reachable(rec):
    """Drop operations the result does not read."""
    have = {op["id"]: op for op in rec["ops"]}
    keep, todo = set(), [rec["result"]]
    while todo:
        name = todo.pop()
        if name in keep or name not in have:
            continue
        keep.add(name)
        todo.extend(refs(have[name]))
    rec["ops"] = [op for op in rec["ops"] if op["id"] in keep]
    for line, op in enumerate(rec["ops"], 1):
        op["line"] = line
    return rec


def problems_kind(problems):
    kinds = set()
    for p in problems:
        if p.startswith("volume"):
            kinds.add("volume")
        elif p.startswith("area"):
            kinds.add("area")
        elif p.startswith("bbox") or p.startswith("bounding"):
            kinds.add("bbox")
        elif p.startswith("centre"):
            kinds.add("centre")
        elif p.startswith("moments"):
            kinds.add("inertia")
        elif "wrong side" in p:
            kinds.add("points")
        elif p.startswith("OpenCASCADE") or p.startswith("not a closed"):
            kinds.add("valid")
        else:
            kinds.add(p.split()[0])
    return kinds


def judge(kern, recipes, kind_wanted, kind_problems, timeout, workroot, jobs):
    """Return for each recipe whether it still fails the same way."""
    if not recipes:
        return []
    if kind_wanted in ("CRASH", "HANG"):
        out = []
        for i, rec in enumerate(recipes):
            folder = os.path.join(workroot, "c%d" % i)
            os.makedirs(folder, exist_ok=True)
            kind, info = _push(kern, rec, folder, timeout)
            wide = kind == "crash" and (kind_wanted == "CRASH" or
                                        (isinstance(info, str) and "no answer" in info))
            out.append(wide)
        return out
    if kind_wanted == "ROUNDTRIP":
        out = []
        for i, rec in enumerate(recipes):
            folder = os.path.join(workroot, "r%d" % i)
            os.makedirs(folder, exist_ok=True)
            out.append(not _reads_back(kern, rec, folder, timeout))
        return out
    tasks = [{"key": str(i), "type": "build", "recipe": rec,
              "export": os.path.join(workroot, "%d_occt.step" % i)}
             for i, rec in enumerate(recipes)]
    built = difftest.occt_job(tasks)
    pushed = {}
    for i, rec in enumerate(recipes):
        folder = os.path.join(workroot, "k%d" % i)
        os.makedirs(folder, exist_ok=True)
        pushed[i] = _push(kern, rec, folder, timeout)
    mtasks = []
    for i, rec in enumerate(recipes):
        if built[str(i)]["status"] == "ok":
            mtasks.append({"key": str(i) + "o", "type": "measure",
                           "step": os.path.join(workroot, "%d_occt.step" % i),
                           "points": built[str(i)].get("points", [])})
        if pushed[i][0] == "step":
            mtasks.append({"key": str(i) + "k", "type": "measure",
                           "step": pushed[i][1],
                           "points": built[str(i)].get("points", []) if built[str(i)]["status"] == "ok" else []})
    measured = difftest.occt_job(mtasks) if mtasks else {}
    out = []
    for i, rec in enumerate(recipes):
        if pushed[i][0] == "crash":
            out.append(False)
            continue
        if pushed[i][0] == "error":
            out.append(False)
            continue
        if built[str(i)]["status"] != "ok":
            # A feature OpenCASCADE refuses can still be answered by kern with a
            # STEP that OpenCASCADE then calls invalid. That is the bug worth
            # keeping when the original finding was flagged for validity.
            km = measured.get(str(i) + "k")
            bad = bool(km and km["status"] == "ok"
                       and oracle.validity_problems(km["values"]))
            out.append(bool(bad and "valid" in kind_problems))
            continue
        km = measured.get(str(i) + "k")
        om = measured.get(str(i) + "o")
        if not km or km["status"] != "ok" or not om or om["status"] != "ok":
            out.append(False)
            continue
        ref = {"values": om["values"], "inside": om["inside"]}
        problems = oracle.compare(ref, km)
        same = difftest.classify_problems(problems, ref, km) in BAD
        if kind_problems:
            same = same and bool(kind_problems & problems_kind(problems))
        out.append(same)
    return out


def _push(kern, rec, folder, timeout):
    recipe_path = os.path.join(folder, "recipe.json")
    with open(recipe_path, "w") as fh:
        json.dump(rec, fh)
    return oracle.run_kernel([kern], rec, folder, timeout)


def _reads_back(kern, rec, folder, timeout):
    """True when kern can read the STEP it just wrote for `rec`."""
    kind, info = _push(kern, rec, folder, timeout)
    if kind != "step":
        return True  # a refusal is not this bug
    step2 = os.path.join(folder, "reread.step")
    try:
        proc = subprocess.run([kern, "read", info, "--out", step2],
                              capture_output=True, text=True, errors="replace",
                              timeout=timeout)
    except subprocess.TimeoutExpired:
        return False
    return proc.returncode == 0 and os.path.exists(step2)


def candidates(rec):
    """Small recipes one step away from rec, best simplifications first."""
    out = []
    # Drop one tool from one boolean.
    for i, op in enumerate(rec["ops"]):
        for j in range(len(op.get("tools", []))):
            cand = copy.deepcopy(rec)
            del cand["ops"][i]["tools"][j]
            out.append(cand)
    # Drop a whole tool operation (and every use of it), never the result.
    have = {op["id"]: op for op in rec["ops"]}
    users = {}
    for op in rec["ops"]:
        for name in refs(op):
            users.setdefault(name, []).append(op["id"])
    for op in rec["ops"]:
        name = op["id"]
        if name == rec["result"] or op.get("op") in ("fillet", "chamfer", "shell"):
            continue
        if any(u == rec["result"] for u in users.get(name, [])):
            continue
        cand = copy.deepcopy(rec)
        cand["ops"] = [o for o in cand["ops"] if o["id"] != name]
        ok = True
        for o in cand["ops"]:
            if "base" in o and o["base"] == name:
                ok = False
            if name in o.get("tools", []):
                o["tools"] = [t for t in o["tools"] if t != name]
            if "tools" in o and not o["tools"]:
                ok = False
        if ok:
            cand = reachable(cand)
            out.append(cand)
    # Round numbers down to coarser grids.
    for at, op in enumerate(rec["ops"]):
        for key, value in op.items():
            if isinstance(value, (int, float)) and not isinstance(value, bool) and key != "line":
                for q in (5, 1):
                    rounded = round(value / q) * q
                    if 0 < abs(rounded) < abs(value):
                        cand = copy.deepcopy(rec)
                        cand["ops"][at][key] = rounded
                        out.append(cand)
            elif isinstance(value, list) and value and all(
                    isinstance(v, (int, float)) and not isinstance(v, bool) for v in value):
                for k, v in enumerate(value):
                    for q in (5, 1):
                        rounded = round(v / q) * q
                        if 0 < abs(rounded) < abs(v):
                            cand = copy.deepcopy(rec)
                            cand["ops"][at][key][k] = rounded
                            out.append(cand)
    # Deduplicate by canonical text.
    seen, unique = set(), []
    for cand in out:
        key = json.dumps(cand, sort_keys=True)
        if key not in seen:
            seen.add(key)
            unique.append(cand)
    return unique


def size(rec):
    return (len(rec["ops"]), sum(len(op.get("tools", [])) for op in rec["ops"]))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("finding")
    ap.add_argument("--kern", required=True)
    ap.add_argument("--timeout", type=int, default=20)
    ap.add_argument("--jobs", type=int, default=2)
    ap.add_argument("--rounds", type=int, default=30)
    ap.add_argument("--max-candidates", type=int, default=60)
    ap.add_argument("--out", help="write the minimised recipe here (default <finding>_min.json)")
    ap.add_argument("--class", dest="class_name",
                    help="class of a bare recipe file (default: the finding's class)")
    ap.add_argument("--problem-kind", action="append",
                    help="problem kind of a bare recipe file, e.g. valid")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)
    with open(args.finding) as fh:
        finding = json.load(fh)
    recipe = finding.get("recipe", finding)
    rec = reachable(copy.deepcopy(recipe))
    kind_wanted = args.class_name or finding.get("class", "WRONG")
    kind_problems = set(args.problem_kind or []) or problems_kind(
        finding.get("problems", []))
    with tempfile.TemporaryDirectory() as tmp:
        def fails(recs):
            return judge(kern, recs, kind_wanted, kind_problems,
                         args.timeout, tmp, args.jobs)
        if not fails([rec])[0]:
            print("the original recipe no longer fails; nothing to shrink")
            sys.exit(1)
        for round_no in range(args.rounds):
            cands = candidates(rec)[:args.max_candidates]
            if not cands:
                break
            good = [c for c, bad in zip(cands, fails(cands)) if bad]
            if not good:
                break
            rec = min(good, key=size)
            print("round %d: %s" % (round_no + 1, size(rec)), flush=True)
    base = os.path.splitext(os.path.basename(args.finding))[0]
    out = args.out or os.path.join(os.path.dirname(args.finding), base + "_min.json")
    with open(out, "w") as fh:
        json.dump(rec, fh, indent=1)
    with open(os.path.splitext(out)[0] + ".md", "w") as fh:
        fh.write("# %s, shrunk\n\nFrom %d operations to %d.\n\n```json\n%s\n```\n"
                 % (base, len(recipe["ops"]), len(rec["ops"]),
                    json.dumps(rec, indent=1)))
    print("wrote", out)


if __name__ == "__main__":
    main()
