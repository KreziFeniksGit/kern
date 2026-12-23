"""Scale invariance probe: the same part at five sizes.

For ten recipes from the difftest generators, builds the part at each of
0.001x, 0.01x, 1x, 100x and 10000x and checks that the in-memory volume
scales by exactly factor**3 (relative 1e-9), against the 1x volume and the
closed form.  With --occt it also builds and measures every scaled recipe in
OpenCASCADE and compares it with kern.

    python evidence/difftest/scale_invariance.py --kern target/release/kern.exe
    python evidence/difftest/scale_invariance.py --kern ... --occt
"""
import argparse
import json
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import parts  # noqa: E402
import parts_extra  # noqa: E402
import difftest  # noqa: E402

FACTORS = [0.001, 0.01, 1.0, 100.0, 10000.0]
RELTOL = 1e-9

BASES = [
    ("plate_holes", parts.plate_holes),
    ("plate_bosses", parts.plate_bosses),
    ("slot_plate", parts.slot_plate),
    ("ribbed_bracket", parts.ribbed_bracket),
    ("shelled_box", parts.shelled_box),
    ("shelled_cylinder", parts.shelled_cylinder),
    ("filleted_plate", parts.filleted_plate),
    ("stacked_chain", parts.stacked_chain),
    ("mirrored_pair", parts.mirrored_pair),
    ("rotated_plate", parts.rotated_plate),
]


def make_base(name, fn):
    for seed in range(1, 60):
        made = fn(random.Random(seed))
        if made is None:
            continue
        recipe, expected, family = made
        if expected is None or expected <= 0.0:
            continue
        return recipe, expected
    raise SystemExit("generator %s made no part" % name)


def kern_measure(kern, recipe, folder):
    path = os.path.join(folder, "recipe.json")
    with open(path, "w") as fh:
        json.dump(recipe, fh)
    try:
        proc = subprocess.run([kern, "measure", path], capture_output=True,
                              text=True, errors="replace", timeout=600)
    except subprocess.TimeoutExpired:
        return None, "no answer after 600 s"
    if proc.returncode == 0:
        for line in reversed(proc.stdout.splitlines()):
            try:
                reply = json.loads(line)
            except ValueError:
                continue
            if isinstance(reply, dict) and reply.get("ok"):
                return reply["volume"], None
        return None, "exit 0 without a JSON result"
    for line in reversed(proc.stdout.splitlines()):
        try:
            reply = json.loads(line)
        except ValueError:
            continue
        if isinstance(reply, dict) and reply.get("ok") is False:
            err = reply["error"]
            return None, "%s: %s" % (err.get("code"), err.get("message", "")[:160])
    return None, "exit %d: %s" % (proc.returncode, proc.stderr.strip()[-200:])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kern", required=True)
    ap.add_argument("--occt", action="store_true")
    ap.add_argument("--out", default=None)
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)

    bases = []
    for name, fn in BASES:
        recipe, expected = make_base(name, fn)
        bases.append((name, recipe, expected))
    print("bases: " + ", ".join(b[0] for b in bases))

    with tempfile.TemporaryDirectory() as tmp:
        rows = []
        for name, recipe, expected in bases:
            base = {"volume": None}
            for factor in FACTORS:
                scaled = parts_extra.scaled_recipe(recipe, factor)
                folder = os.path.join(tmp, "%s_%g" % (name, factor))
                os.makedirs(folder, exist_ok=True)
                volume, problem = kern_measure(kern, scaled, folder)
                row = {"name": name, "factor": factor, "expected": expected * factor ** 3,
                       "kern": volume, "problem": problem}
                rows.append(row)
                status = "REFUSED/CRASH" if problem else "ok"
                print("%-18s x%-8g %s" % (name, factor, status))
                if problem:
                    print("    " + problem)
        if args.occt:
            tasks = []
            for name, recipe, expected in bases:
                for factor in FACTORS:
                    scaled = parts_extra.scaled_recipe(recipe, factor)
                    key = "%s_%g" % (name, factor)
                    tasks.append({"key": key, "type": "build", "recipe": scaled,
                                  "export": os.path.join(tmp, key + "_occt.step")})
            built = difftest.occt_job(tasks)
            mtasks = []
            for row in rows:
                key = "%s_%g" % (row["name"], row["factor"])
                b = built[key]
                row["occt_status"] = b["status"]
                if b["status"] == "ok":
                    mtasks.append({"key": key, "type": "measure",
                                   "step": os.path.join(tmp, key + "_occt.step")})
            measured = difftest.occt_job(mtasks) if mtasks else {}
            for row in rows:
                key = "%s_%g" % (row["name"], row["factor"])
                m = measured.get(key)
                row["occt"] = (m or {}).get("values", {}).get("volume")
                row["occt_problem"] = None if (m or {}).get("status") == "ok" else \
                    (m or {}).get("message", built[key].get("error", "no build"))

    failures = 0
    print("\n%-18s %-9s %-16s %-16s %-9s %-9s" %
          ("part", "factor", "kern", "closed form", "kern-err", "occt-err"))
    for name, recipe, expected in bases:
        group = [r for r in rows if r["name"] == name]
        base = next((r["kern"] for r in group if r["factor"] == 1.0 and r["kern"]), None)
        for row in group:
            factor = row["factor"]
            want = expected * factor ** 3
            kern_err = occt_err = None
            bad = []
            if row["problem"]:
                bad.append(row["problem"])
            else:
                ref = want if expected > 0 else (base * factor ** 3 if base else want)
                kern_err = abs(row["kern"] - ref) / ref
                if kern_err > RELTOL:
                    bad.append("kern off closed form by %.2e" % kern_err)
                if base:
                    scaled_err = abs(row["kern"] - base * factor ** 3) / (base * factor ** 3)
                    if scaled_err > RELTOL:
                        bad.append("kern off 1x*scale^3 by %.2e" % scaled_err)
            if args.occt:
                if row.get("occt_problem"):
                    bad.append("OCCT: " + str(row["occt_problem"])[:120])
                elif row.get("occt") and not row["problem"]:
                    occt_err = abs(row["kern"] - row["occt"]) / row["occt"]
                    if occt_err > 1e-6:
                        bad.append("kern vs OCCT %.2e" % occt_err)
            if bad:
                failures += 1
            print("%-18s %-9g %-16s %-16s %-9s %-9s %s" % (
                name, factor,
                "-" if row["kern"] is None else "%.9g" % row["kern"],
                "%.9g" % want,
                "-" if kern_err is None else "%.1e" % kern_err,
                "-" if occt_err is None else "%.1e" % occt_err,
                "FAIL " + "; ".join(bad) if bad else "PASS"))
    if args.out:
        with open(args.out, "w") as fh:
            json.dump(rows, fh, indent=1)
    print("\n%d rows, %d failures" % (len(rows), failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
