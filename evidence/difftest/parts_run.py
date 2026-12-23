"""Differential hunt for wrong answers on printable parts.

Runs the generators in `parts.py` against kern and against OpenCASCADE, with a
fixed seed and a per-case timeout, and records every disagreement. Each case is
independent of every other (its own `random.Random`), so a run resumes by case
number and a finding replays alone.

    python evidence/difftest/parts_run.py --kern target/release/kern.exe \
        --seed 11 --n 400 --jobs 3
    python evidence/difftest/parts_run.py --kern ... \
        --replay evidence/difftest/findings/p21_00123.json

Per case it asks OCCT to build and measure the recipe, asks kern to build it,
then asks kern to read its own STEP back and OCCT to measure that too. A case
where the closed-form volume is known is also checked against it: if OCCT
disagrees and kern agrees, that is a proved OCCT bug, not a kern one.
"""
import argparse
import concurrent.futures as cf
import copy
import json
import math
import os
import random
import subprocess
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
import difftest  # noqa: E402
import parts  # noqa: E402
import oracle  # noqa: E402

FINDINGS = os.path.join(HERE, "findings")
RUNS = os.path.join(HERE, "runs")
REL = 1e-5  # a closed form and a B-rep volume should agree far closer than this


def case_name(seed, i):
    return "p%d_%05d" % (seed, i)


def make(seed, i, groups=None):
    """The recipe for one case, regenerated from its number alone."""
    for attempt in range(8):
        rng = random.Random(seed * 1000003 + i * 97 + attempt)
        made = parts.make_part(rng, groups)
        if made is not None:
            return made
    return None


def kern_push(kern, recipe, folder, timeout):
    """Build with kern, then read the result back with kern. Returns (kind, info, rt)."""
    step2 = os.path.join(folder, "reread.step")
    kind, info = oracle.run_kernel([kern], recipe, folder, timeout)
    if kind != "step":
        return kind, info, None
    step1 = info
    try:
        proc = subprocess.run([kern, "read", step1, "--out", step2],
                              capture_output=True, text=True, errors="replace",
                              timeout=timeout)
    except subprocess.TimeoutExpired:
        return kind, info, ("crash", "kern read did not answer in %d s" % timeout)
    if proc.returncode != 0:
        message = proc.stdout.strip().splitlines()[-1:] or ["no output"]
        return kind, info, ("crash", "kern read exited %d: %s"
                            % (proc.returncode, message[0][:300]))
    if not os.path.exists(step2):
        return kind, info, ("crash", "kern read exited 0 but wrote no STEP")
    return kind, info, ("step", step2)


def run_named(kern, named, timeout, workroot, jobs, tag):
    if not named:
        return []
    work = os.path.join(workroot, tag)
    os.makedirs(work, exist_ok=True)
    named_all = list(named)
    original = {n: rec for n, rec, _, _, _ in named}
    source_paths = {}
    source_failures = {}
    concrete_named = []
    for item in named:
        n, rec, expected, family, i = item
        if "import_source" in rec:
            folder = os.path.join(work, n + "_source")
            os.makedirs(folder, exist_ok=True)
            kind, info = oracle.run_kernel([kern], rec["import_source"], folder, timeout)
            if kind != "step":
                source_failures[n] = (kind, info)
                continue
            source_paths[n] = os.path.abspath(info)
            placed = copy.deepcopy(rec)
            for op in placed["ops"]:
                if op.get("op") == "import" and op.get("path") == "@SOURCE@":
                    op["path"] = source_paths[n]
            concrete_named.append((n, placed, expected, family, i))
        else:
            concrete_named.append(item)
    named = concrete_named
    tasks = [{"key": n, "type": "build", "recipe": rec,
              "export": os.path.join(work, n + "_occt.step")}
             for n, rec, _, _, _ in named]
    built = difftest.occt_job(tasks) if tasks else {}

    for n, _, _, _, _ in named:
        if built[n]["status"] == "error":
            # OCCT could not build: kern answering is KERN_ONLY, kern refusing BOTH_FAIL.
            pass

    def go(item):
        n, rec, _, _, _ = item
        folder = os.path.join(work, n)
        os.makedirs(folder, exist_ok=True)
        concrete = built[n].get("recipe", rec)
        start = time.monotonic()
        out = kern_push(kern, difftest.kern_recipe(concrete), folder, timeout)
        return n, out, time.monotonic() - start

    pushed = {}
    seconds = {}
    with cf.ThreadPoolExecutor(max_workers=jobs) as pool:
        for n, out, took in pool.map(go, named):
            pushed[n] = out
            seconds[n] = took

    mtasks = []
    for n, rec, expected, family, i in named:
        b = built[n]
        if b["status"] == "ok":
            mtasks.append({"key": n + "#occt",
                           "type": "measure",
                           "step": os.path.join(work, n + "_occt.step"),
                           "points": b.get("points", [])})
        kind, info, rt = pushed[n]
        if kind == "step":
            mtasks.append({"key": n + "#kern", "type": "measure",
                           "step": info,
                           "points": b.get("points", []) if b["status"] == "ok" else []})
        if rt and rt[0] == "step":
            mtasks.append({"key": n + "#rt", "type": "measure", "step": rt[1],
                           "points": b.get("points", []) if b["status"] == "ok" else []})
    measured = difftest.occt_job(mtasks) if mtasks else {}

    out = []
    for n, rec, expected, family, i in named:
        b = built[n]
        kind, info, rt = pushed[n]
        saved_recipe = difftest.kern_recipe(b.get("recipe", rec))
        orig = original.get(n, rec)
        if "import_source" in orig:
            path = source_paths.get(n)
            if path is not None:
                for op in saved_recipe["ops"]:
                    if op.get("op") == "import" and op.get("path") == path:
                        op["path"] = "@SOURCE@"
            saved_recipe["import_source"] = copy.deepcopy(orig["import_source"])
        r = {"name": n, "case": i, "family": family,
             "recipe": saved_recipe,
             "expected_volume": expected, "occt": b["status"], "kern": kind,
             "kern_seconds": round(seconds[n], 3)}
        if kind == "crash":
            if isinstance(info, str) and "no answer after" in info:
                r["class"], r["problems"] = "HANG", [info]
            else:
                r["class"], r["problems"] = "CRASH", [info]
            out.append(r)
            continue
        if kind == "error":
            r["class"] = "REFUSED" if b["status"] == "ok" else "BOTH_FAIL"
            r["problems"] = [str(info.get("code", "")) + ": "
                             + str(info.get("message", ""))[:300]]
            out.append(r)
            continue
        km = measured.get(n + "#kern", {"status": "unreadable"})
        r["kern_volume"] = km.get("values", {}).get("volume")
        if km["status"] != "ok":
            r["class"] = "WRONG"
            r["problems"] = ["OCCT cannot read kern's STEP: "
                             + str(km.get("message", "no answer"))[:200]]
            out.append(r)
            continue
        if b["status"] != "ok":
            bad = oracle.validity_problems(km["values"])
            r["class"] = "WRONG" if bad else "KERN_ONLY"
            r["problems"] = bad + ["OCCT: " + str(b.get("error", b["status"]))[:200]]
            out.append(r)
            continue
        om = measured[n + "#occt"]
        r["occt_volume"] = om["values"]["volume"]
        r["occt_bbox"] = om["values"].get("bbox")
        r["occt_solids"] = om["values"].get("solids")
        ref = {"values": om["values"], "inside": om["inside"]}
        closed = None
        if expected is not None and expected > 0:
            have = km["values"]["volume"]
            occt_off = abs(om["values"]["volume"] - expected) / expected
            kern_off = abs(have - expected) / expected
            r["closed_form_off"] = [kern_off, occt_off]
            if occt_off > REL:
                closed = "OCCT_WRONG" if kern_off <= REL else "BOTH_WRONG"
        rt_problems = []
        rtm = measured.get(n + "#rt")
        if rt is None:
            rt_problems = ["kern wrote a STEP but did not read it back"]
        elif rt[0] != "step":
            rt_problems = [rt[1]]
        elif not rtm or rtm["status"] != "ok":
            rt_problems = ["OCCT cannot read the STEP kern read back: "
                           + str((rtm or {}).get("message", "no answer"))[:200]]
        else:
            rt_problems = [p for p in oracle.compare(
                {"values": km["values"], "inside": km.get("inside", [])}, rtm)
                if p.startswith(("volume", "area", "centre", "moments", "bbox"))]
        if closed:
            r["class"] = closed
            r["problems"] = (["closed form %.9g, kern %.9g (off %.1e), OCCT %.9g (off %.1e)"
                              % (expected, km["values"]["volume"],
                                 abs(km["values"]["volume"] - expected) / expected,
                                 om["values"]["volume"],
                                 abs(om["values"]["volume"] - expected) / expected)])
        else:
            problems = oracle.compare(ref, km)
            r["class"] = difftest.classify_problems(problems, ref, km)
            r["problems"] = problems + (["STEP round trip: " + p for p in rt_problems]
                                        if rt_problems else [])
            if r["class"] == "OK" and rt_problems:
                r["class"] = "ROUNDTRIP"
                r["problems"] = rt_problems
        out.append(r)
    for n, rec, expected, family, i in named_all:
        if n not in source_failures:
            continue
        kind, info = source_failures[n]
        if kind == "error":
            rclass = "SKIP"
            message = "source part was refused by kern: %s: %s" % (
                info.get("code", ""), str(info.get("message", ""))[:300])
        elif isinstance(info, str) and "no answer after" in info:
            rclass, message = "HANG", "source part: " + info
        else:
            rclass, message = "CRASH", "source part: " + str(info)[:300]
        saved = difftest.kern_recipe(rec)
        if "import_source" in rec:
            saved["import_source"] = copy.deepcopy(rec["import_source"])
        out.append({"name": n, "case": i, "family": family,
                    "recipe": saved, "expected_volume": expected,
                    "occt": "not_run", "kern": kind, "kern_seconds": 0.0,
                    "class": rclass, "problems": [message]})
    return out


def run_batch(kern, seed, offsets, timeout, workroot, jobs, groups=None):
    named, skipped = [], []
    for i in offsets:
        made = make(seed, i, groups)
        if made is None:
            skipped.append({"name": case_name(seed, i), "class": "SKIP",
                            "problems": ["the generator produced no part"]})
            continue
        recipe, expected, family = made
        named.append((case_name(seed, i), recipe, expected, family, i))
    results = run_named(kern, named, timeout, workroot, jobs,
                        "b%d_%d" % (seed, offsets[0]) if offsets else "b")
    for r in results:
        r["seed"] = seed
    return results + skipped


def note_for(r):
    if r["class"] == "CRASH":
        return ("kern crashed instead of answering. The recipe was accepted by "
                "OpenCASCADE, so this is a panic and never should reach a user.")
    if r["class"] == "HANG":
        return ("kern did not answer within the per-case timeout while "
                "OpenCASCADE built the same recipe quickly. A printable part "
                "must not hang the caller.")
    if r["class"] == "WRONG":
        return ("kern wrote a shape that disagrees with OpenCASCADE. A STEP file "
                "was written, so a user would print the wrong part; the volume "
                "and point checks above say where the material went.")
    if r["class"] == "ROUNDTRIP":
        return ("kern wrote a STEP it cannot read back as the same shape. The "
                "file leaves the kernel correct but comes back different, so a "
                "downstream tool that re-imports it gets another part.")
    if r["class"] == "OCCT_WRONG":
        return ("The closed-form volume agrees with kern and not with OpenCASCADE, "
                "so OpenCASCADE is the wrong side here. Kept as evidence, not a "
                "kern bug.")
    if r["class"] == "BOTH_WRONG":
        return ("Neither kern nor OpenCASCADE matches the closed-form volume. "
                "Either the generator's arithmetic is wrong or both kernels share "
                "the error; this needs a human look before blaming kern.")
    return "A difference worth checking."


def save_finding(r):
    os.makedirs(FINDINGS, exist_ok=True)
    path = os.path.join(FINDINGS, r["name"] + ".json")
    r = dict(r)
    r["note"] = note_for(r)
    with open(path, "w") as fh:
        json.dump(r, fh, indent=1)
    with open(os.path.join(FINDINGS, r["name"] + ".md"), "w") as fh:
        fh.write("# %s (%s)\n\n%s\n\n%s\n\nProblems:\n\n" % (
            r["name"], r["family"], note_for(r),
            "The smallest recipe is in `%s.json`." % r["name"]))
        for p in r["problems"]:
            fh.write("- %s\n" % p)
        if r.get("expected_volume") is not None:
            fh.write("\nclosed form %.9g, kern %s, OCCT %s\n" % (
                r["expected_volume"], r.get("kern_volume"), r.get("occt_volume")))
        fh.write("\n```json\n%s\n```\n" % json.dumps(r["recipe"], indent=1))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--kern", required=True)
    ap.add_argument("--seed", type=int, default=11)
    ap.add_argument("--n", type=int, default=200)
    ap.add_argument("--start", type=int, default=0)
    ap.add_argument("--jobs", type=int, default=3)
    ap.add_argument("--timeout", type=int, default=20)
    ap.add_argument("--batch", type=int, default=25)
    ap.add_argument("--tag", default="")
    ap.add_argument("--groups", default="",
                    help="comma-separated new generator groups (scale, degenerate, "
                         "placement, pattern, revolve, print); empty keeps the old "
                         "families")
    ap.add_argument("--no-resume", action="store_true")
    ap.add_argument("--replay", action="append", metavar="FILE",
                    help="run the recipe in a finding (or recipe) file as is")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)
    groups = [g.strip() for g in args.groups.split(",") if g.strip()]
    if args.replay:
        named = []
        for path in args.replay:
            with open(path) as fh:
                data = json.load(fh)
            named.append((os.path.splitext(os.path.basename(path))[0],
                          data.get("recipe", data), data.get("expected_volume"),
                          data.get("family", "replay"), data.get("case")))
        with tempfile.TemporaryDirectory() as workroot:
            results = run_named(kern, named, args.timeout, workroot, args.jobs,
                                "replay")
        for r in results:
            print("%-10s %s %s" % (r["class"], r["name"],
                                   " | ".join(r["problems"])[:300]))
        return
    os.makedirs(RUNS, exist_ok=True)
    log = os.path.join(RUNS, "parts_seed%d%s.jsonl" % (args.seed, args.tag))
    done = set()
    if os.path.exists(log) and not args.no_resume:
        with open(log) as fh:
            for line in fh:
                try:
                    done.add(json.loads(line)["name"])
                except (ValueError, KeyError):
                    continue
    offsets = [i for i in range(args.start, args.start + args.n)
               if case_name(args.seed, i) not in done]
    print("resuming with %d of %d cases left" % (len(offsets), args.n))
    counts = {}
    with tempfile.TemporaryDirectory() as workroot, open(log, "a") as fh:
        for at in range(0, len(offsets), args.batch):
            chunk = offsets[at:at + args.batch]
            print("batch %d..%d" % (chunk[0], chunk[-1]), flush=True)
            try:
                results = run_batch(kern, args.seed, chunk, args.timeout,
                                    workroot, args.jobs, groups)
            except (SystemExit, Exception) as error:  # a FreeCAD batch died
                results = [{"name": case_name(args.seed, i), "seed": args.seed,
                            "case": i, "class": "BATCH_FAIL",
                            "problems": ["the OCCT batch died: " + str(error)[-300:]],
                            "recipe": (make(args.seed, i, groups) or (None,))[0]}
                           for i in chunk]
            for r in results:
                counts[r["class"]] = counts.get(r["class"], 0) + 1
                fh.write(json.dumps(r) + "\n")
                if r["class"] in ("WRONG", "CRASH", "HANG", "ROUNDTRIP",
                                  "OCCT_WRONG", "BOTH_WRONG"):
                    save_finding(r)
                    print("%-10s %s %s" % (r["class"], r["name"],
                                           " | ".join(r["problems"])[:260]))
                elif r["class"] == "MINOR":
                    print("%-10s %s %s" % (r["class"], r["name"],
                                           " | ".join(r["problems"])[:260]))
            fh.flush()
            print("  running totals", counts, flush=True)
    print("TOTAL", sum(counts.values()), counts)


if __name__ == "__main__":
    main()
