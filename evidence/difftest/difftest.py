"""Differential tester: random realistic recipes, built in kern and in OCCT, compared.

    python evidence/difftest/difftest.py --kern target/release/kern.exe --n 200 --seed 1
    python evidence/difftest/difftest.py --kern ... --replay FILE.json   (one recipe, concrete selectors)

OCCT is run in two FreeCAD processes per batch: one builds every recipe (and resolves the
random edge/face picks into concrete points), one measures every STEP file (OCCT's and
kern's, so both go through the same STEP round trip). Comparison reuses oracle.compare.

Classes per recipe:
  OK        same shape (oracle tolerance 1e-6, or within 1e-4 when the only differences are
            small numeric ones)
  WRONG     kern exit 0 but the shape differs (solid count, validity, volume, area, centre
            of mass, bbox, inside points)  <- the bugs we are hunting
  CRASH     panic / bad exit / timeout
  REFUSED   kern exit 1 (clean refusal) while OCCT built it: not a bug for this tester
  KERN_ONLY OCCT failed, kern wrote a shape: only validity is checked
Findings are written to evidence/difftest/findings/.
"""
import argparse
import concurrent.futures as cf
import json
import math
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
ORACLE_DIR = os.path.join(ROOT, "oracle")
sys.path.insert(0, ORACLE_DIR)
import oracle  # noqa: E402

FINDINGS = os.path.join(HERE, "findings")


# ---------------------------------------------------------------- generator

def r(x, q=0.5):
    """Snap to a grid often (coincident faces), otherwise 3 decimals."""
    return round(x / q) * q if random_state.random() < 0.6 else round(x, 3)


random_state = random.Random(0)

AXES = [[0, 0, 1], [1, 0, 0], [0, 1, 0]]


def rnd_axis(rng):
    if rng.random() < 0.75:
        a = rng.choice(AXES)
        return list(a) if rng.random() < 0.8 else [-c for c in a]
    v = [rng.uniform(-1, 1) for _ in range(3)]
    n = math.sqrt(sum(c * c for c in v)) or 1
    return [round(c / n, 4) for c in v]


def prim(rng, name, centre, scale):
    """A random primitive roughly centred on centre with size ~scale."""
    kind = rng.choice(["box", "box", "cylinder", "cylinder", "cone", "sphere", "torus", "prism", "revolve"])
    cx, cy, cz = centre
    s = scale
    if kind == "box":
        size = [r(rng.uniform(0.3, 1.2) * s) or 1 for _ in range(3)]
        at = [r(c - sz / 2) for c, sz in zip(centre, size)]
        return {"id": name, "op": "box", "size": size, "at": at}
    if kind in ("cylinder", "cone"):
        ax = rnd_axis(rng)
        h = r(rng.uniform(0.4, 1.5) * s) or 1
        at = [r(c - 0.5 * h * a) for c, a in zip(centre, ax)]
        if kind == "cylinder":
            return {"id": name, "op": "cylinder", "radius": r(rng.uniform(0.15, 0.5) * s) or 0.5,
                    "height": h, "at": at, "dir": ax}
        r1 = r(rng.uniform(0.15, 0.6) * s)
        r2 = r(rng.uniform(0.0, 0.6) * s) if rng.random() < 0.7 else 0
        if r1 == r2:
            r2 = r1 / 2
        return {"id": name, "op": "cone", "radius1": r1 or 0.5, "radius2": r2, "height": h, "at": at, "dir": ax}
    if kind == "sphere":
        return {"id": name, "op": "sphere", "radius": r(rng.uniform(0.2, 0.6) * s) or 0.5, "at": [r(c) for c in centre]}
    if kind == "torus":
        R = r(rng.uniform(0.25, 0.5) * s) or 1
        rr = r(rng.uniform(0.08, 0.9) * R) or 0.25
        if rr >= R:
            rr = round(R * 0.5, 3)
        return {"id": name, "op": "torus", "radius1": R, "radius2": rr, "at": [r(c) for c in centre],
                "dir": rnd_axis(rng)}
    if kind == "prism":
        # L-shape, triangle or convex quad in XY / XZ / YZ plane, extruded along the normal
        w, hgt = r(rng.uniform(0.4, 1.2) * s) or 1, r(rng.uniform(0.4, 1.2) * s) or 1
        shape = rng.choice(["L", "tri", "quad", "T"])
        if shape == "L":
            t = r(rng.uniform(0.2, 0.6) * min(w, hgt)) or 0.5
            pts2 = [(0, 0), (w, 0), (w, t), (t, t), (t, hgt), (0, hgt)]
        elif shape == "tri":
            pts2 = [(0, 0), (w, 0), (r(rng.uniform(0, w)), hgt)]
        elif shape == "T":
            t = r(rng.uniform(0.2, 0.4) * w) or 0.5
            pts2 = [(0, hgt - t), (w, hgt - t), (w, hgt), (0, hgt)]
            m = w / 2
            pts2 = [(0, hgt - t), (m - t / 2, hgt - t), (m - t / 2, 0), (m + t / 2, 0), (m + t / 2, hgt - t),
                    (w, hgt - t), (w, hgt), (0, hgt)]
        else:
            pts2 = [(0, 0), (w, r(rng.uniform(-0.3, 0.3) * hgt)), (r(rng.uniform(0.6, 1.2) * w), hgt), (0, hgt)]
        d = r(rng.uniform(0.3, 1.2) * s) or 1
        plane = rng.choice(["xy", "xz", "yz"])
        ox, oy = cx - w / 2, cy - hgt / 2
        if plane == "xy":
            poly = [[round(ox + a, 4), round(oy + b, 4), r(cz - d / 2)] for a, b in pts2]
            vec = [0, 0, d]
        elif plane == "xz":
            poly = [[round(cx - w / 2 + a, 4), r(cy - d / 2), round(cz - hgt / 2 + b, 4)] for a, b in pts2]
            vec = [0, d, 0]
        else:
            poly = [[r(cx - d / 2), round(cy - w / 2 + a, 4), round(cz - hgt / 2 + b, 4)] for a, b in pts2]
            vec = [d, 0, 0]
        if rng.random() < 0.5:
            k = [abs(v) for v in vec].index(d)
            for p in poly:
                p[k] = round(p[k] + d, 4)
            vec = [-v for v in vec]
        return {"id": name, "op": "prism", "polygon": poly, "vector": vec}
    # revolve: polygon in the XZ half plane x>0 around the z axis through centre
    r0 = r(rng.uniform(0.0, 0.3) * s)
    r1 = r0 + (r(rng.uniform(0.15, 0.4) * s) or 0.5)
    z0, z1 = r(-rng.uniform(0.2, 0.6) * s), r(rng.uniform(0.2, 0.6) * s) or 0.5
    if rng.random() < 0.5:
        prof = [[r0, z0], [r1, z0], [r1, z1], [r0, z1]]
    else:
        prof = [[r0, z0], [r1, z0], [r0 + (r1 - r0) / 2, z1], [r0, z1]]
    poly = [[round(cx + a, 4), cy, round(cz + b, 4)] for a, b in prof]
    angle = rng.choice([360, 360, 90, 180, 270, round(rng.uniform(30, 300), 1)])
    return {"id": name, "op": "revolve", "polygon": poly, "at": [cx, cy, cz], "dir": [0, 0, 1], "angle_deg": angle}


def placement(rng, s):
    """Where the second body goes relative to the first (centred at origin)."""
    mode = rng.choice(["overlap", "overlap", "overlap", "touch", "inside", "apart", "same_centre", "edge"])
    if mode == "overlap":
        return [r(rng.uniform(-0.5, 0.5) * s) for _ in range(3)], 1.0
    if mode == "touch":
        c = [0.0, 0.0, 0.0]
        c[rng.randrange(3)] = rng.choice([-1, 1]) * s * rng.choice([0.5, 0.6, 1.0])
        return c, 1.0
    if mode == "inside":
        return [r(rng.uniform(-0.1, 0.1) * s) for _ in range(3)], 0.3
    if mode == "apart":
        return [rng.choice([-1, 1]) * 3 * s, 0, 0], 1.0
    if mode == "same_centre":
        return [0, 0, 0], rng.choice([0.5, 1.0, 1.5])
    return [rng.choice([-1, 1]) * s * 0.5, rng.choice([-1, 1]) * s * 0.5, 0], 0.7


def feature(rng, name, base, plan=None):
    kind = plan or rng.choice(["fillet", "fillet", "chamfer", "shell"])
    if kind == "fillet":
        return {"id": name, "op": "fillet", "base": base, "radius": r(rng.uniform(0.3, 3), 0.25) or 0.5,
                "edges": {"auto": rng.choice([1, 1, 2, 3, 4]), "seed": rng.randrange(10 ** 6)}}
    if kind == "chamfer":
        return {"id": name, "op": "chamfer", "base": base, "distance": r(rng.uniform(0.3, 3), 0.25) or 0.5,
                "edges": {"auto": rng.choice([1, 1, 2, 3]), "seed": rng.randrange(10 ** 6)}}
    return {"id": name, "op": "shell", "base": base, "thickness": r(rng.uniform(0.3, 2), 0.25) or 0.5,
            "open_faces": {"auto": rng.choice([1, 1, 2]), "seed": rng.randrange(10 ** 6)}}


def make_recipe(rng):
    global random_state
    random_state = rng
    s = rng.choice([10, 20, 20, 40])
    family = rng.choice(["bool", "bool", "bool", "bool2", "multi", "feat_box", "feat_bool", "feat_chain",
                         "bool_feat_bool"])
    ops = []
    if family == "feat_box":
        size = [r(rng.uniform(0.4, 1.5) * s) or 2 for _ in range(3)]
        ops.append({"id": "a", "op": "box", "size": size, "at": [0, 0, 0]})
        ops.append(feature(rng, "f", "a"))
        if rng.random() < 0.4:
            ops.append(feature(rng, "g", "f"))
    else:
        ops.append(prim(rng, "a", [0, 0, 0], s))
        c, k = placement(rng, s)
        ops.append(prim(rng, "b", c, s * k))
        ops.append({"id": "u", "op": rng.choice(["cut", "cut", "fuse", "common"]), "base": "a", "tools": ["b"]})
        if family in ("bool2", "multi", "bool_feat_bool"):
            c, k = placement(rng, s)
            ops.append(prim(rng, "c", c, s * k))
            if family == "multi":
                ops[-2]["tools"] = ["b", "c"]
                ops.pop()  # the multi-tool op must come after c
                ops.append(prim(rng, "c", c, s * k))
                ops.append({"id": "v", "op": rng.choice(["cut", "fuse"]), "base": "a", "tools": ["b", "c"]})
            elif family == "bool_feat_bool":
                ops.append(feature(rng, "f", "u", rng.choice(["fillet", "chamfer"])))
                ops.append({"id": "v", "op": rng.choice(["cut", "fuse"]), "base": "f", "tools": ["c"]})
            else:
                ops.append({"id": "v", "op": rng.choice(["cut", "fuse", "common"]), "base": "u", "tools": ["c"]})
        if family in ("feat_bool", "feat_chain"):
            ops.append(feature(rng, "f", "u"))
            if family == "feat_chain":
                ops.append(feature(rng, "g", "f"))
    for line, op in enumerate(ops, 1):
        op["line"] = line
    return {"ops": ops, "result": ops[-1]["id"], "family": family}


# ---------------------------------------------------------------- running

def occt_job(tasks):
    with tempfile.TemporaryDirectory() as tmp:
        job, out = os.path.join(tmp, "job.json"), os.path.join(tmp, "out.json")
        with open(job, "w") as fh:
            json.dump({"tasks": tasks}, fh)
        env = dict(os.environ, ORACLE_JOB=job, ORACLE_OUT=out, DIFF_ORACLE_DIR=ORACLE_DIR)
        proc = subprocess.run([oracle.find_freecad(), os.path.join(HERE, "fc_side.py")], env=env, cwd=tmp,
                              capture_output=True, text=True, errors="replace", timeout=3600)
        if not os.path.exists(out):
            raise SystemExit("FreeCAD wrote no result:\n" + (proc.stdout + proc.stderr)[-2000:])
        with open(out) as fh:
            res = json.load(fh)
    if "fatal" in res:
        raise SystemExit(res["fatal"])
    return res


def kern_recipe(rec):
    return {"ops": rec["ops"], "result": rec["result"]}


def classify_problems(problems, ref, have):
    if not problems:
        return "OK"
    small = True
    for p in problems:
        if p.startswith(("volume", "area")):
            off = float(p.split("off by ")[1].split(",")[0])
            if off > 1e-4:
                small = False
        elif p.startswith("centre of mass"):
            diag = math.dist(ref["values"]["bbox"][:3], ref["values"]["bbox"][3:])
            if float(p.split("off by ")[1]) > 1e-4 * diag:
                small = False
        elif p.startswith("moments"):
            if float(p.split("differ by ")[1].split(" ")[0]) > 1e-3:
                small = False
        else:
            small = False
    return "MINOR" if small else "WRONG"


def run_all(kern, named, timeout, workdir):
    """named: list of (name, recipe-with-auto-selectors). Returns list of result dicts."""
    tasks = [{"key": n, "type": "build", "recipe": rec, "export": os.path.join(workdir, n + "_occt.step")}
             for n, rec in named]
    built = occt_job(tasks)
    outcomes = {}

    def go(n):
        folder = os.path.join(workdir, n)
        os.makedirs(folder, exist_ok=True)
        return n, oracle.run_kernel([kern], kern_recipe(built[n]["recipe"]), folder, timeout)

    with cf.ThreadPoolExecutor(max_workers=2) as pool:
        for n, out in pool.map(go, [n for n, _ in named]):
            outcomes[n] = out
    mtasks = []
    for n, _ in named:
        b = built[n]
        pts = b.get("points", [])
        if b["status"] == "ok":
            mtasks.append({"key": n + "#occt", "type": "measure", "step": os.path.join(workdir, n + "_occt.step"),
                           "points": pts})
        if outcomes[n][0] == "step":
            mtasks.append({"key": n + "#kern", "type": "measure", "step": outcomes[n][1], "points": pts})
    measured = occt_job(mtasks) if mtasks else {}
    results = []
    for n, _ in named:
        b = built[n]
        kind, info = outcomes[n]
        res = {"name": n, "recipe": kern_recipe(b["recipe"]), "occt": b["status"], "kern": kind}
        if kind == "crash":
            res["class"], res["problems"] = "CRASH", [info]
        elif kind == "error":
            res["class"] = "REFUSED" if b["status"] == "ok" else "BOTH_FAIL"
            res["problems"] = [info.get("code", "") + ": " + str(info.get("message"))[:200]]
        else:
            km = measured.get(n + "#kern", {"status": "unreadable"})
            if km["status"] != "ok":
                res["class"], res["problems"] = "WRONG", ["OCCT cannot read kern's STEP"]
            elif b["status"] != "ok":
                # OCCT has no valid shape here, so there is no reference BOP status.
                # The BOP check runs on a STEP round trip, where a plain conic lying
                # on a cylinder is recomputed by projection; OCCT's own STEP export
                # of a two-blend fillet corner fails that check too (see the note
                # below and PROGRESS.md), so it cannot judge shape validity here.
                bad = oracle.validity_problems(km["values"], expect_bop_ok=False)
                res["class"] = "WRONG" if bad else "KERN_ONLY"
                res["problems"] = bad + ["OCCT: " + str(b.get("error", b["status"]))[:200]]
                if not km["values"]["bop_ok"]:
                    res["problems"].append(
                        "note: the BOP check flags the STEP round trip, which is not judged "
                        "when OCCT has no valid shape to compare against this corner "
                        "(" + str(km["values"].get("bop_message", ""))[:120].replace("\n", " ") + ")")
            else:
                om = measured[n + "#occt"]
                ref = {"values": om["values"], "inside": om["inside"]}
                problems = oracle.compare(ref, km)
                res["class"] = classify_problems(problems, ref, km)
                res["problems"] = problems
                res["kern_volume"], res["occt_volume"] = km["values"]["volume"], om["values"]["volume"]
        results.append(res)
    return results


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kern", required=True)
    ap.add_argument("--n", type=int, default=100)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--timeout", type=int, default=30)
    ap.add_argument("--replay", action="append", help="recipe json file(s) to run as is")
    ap.add_argument("--tag", default="")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)
    if args.replay:
        named = []
        for path in args.replay:
            with open(path) as fh:
                rec = json.load(fh)
            named.append((os.path.splitext(os.path.basename(path))[0], rec.get("recipe", rec)))
    else:
        rng = random.Random(args.seed)
        named = [("s%d_%04d" % (args.seed, i), make_recipe(rng)) for i in range(args.n)]
    with tempfile.TemporaryDirectory() as tmp:
        results = run_all(kern, named, args.timeout, tmp)
    counts = {}
    os.makedirs(FINDINGS, exist_ok=True)
    if not args.replay:
        os.makedirs(os.path.join(HERE, "runs"), exist_ok=True)
        with open(os.path.join(HERE, "runs", "seed%d%s.jsonl" % (args.seed, args.tag)), "w") as fh:
            for res in results:
                fh.write(json.dumps(res) + "\n")
    for res in results:
        counts[res["class"]] = counts.get(res["class"], 0) + 1
        if res["class"] in ("WRONG", "CRASH", "MINOR") or args.replay or (
                res["class"] == "KERN_ONLY" and res["problems"]):
            print("%-8s %s  %s" % (res["class"], res["name"], " | ".join(res["problems"])[:300]))
        if res["class"] in ("WRONG", "CRASH") and not args.replay:
            with open(os.path.join(FINDINGS, res["name"] + ".json"), "w") as fh:
                json.dump(res, fh, indent=1)
    summary = os.path.join(HERE, "runs.jsonl")
    if not args.replay:
        with open(summary, "a") as fh:
            fh.write(json.dumps({"seed": args.seed, "n": args.n, "tag": args.tag, "counts": counts}) + "\n")
    print("TOTAL", len(results), counts)


if __name__ == "__main__":
    main()
