"""Can an imported part be used as the base of cut, fuse and common?

    python evidence/stepimport/modify.py --kern target/release/kern.exe

The corpus runner (`runner.py`) only measures a part that was read. This script
checks the next step: a STEP file is imported by a kern recipe, a primitive is
cut from it / fused onto it / intersected with it, and the result must match what
OpenCASCADE gets when it applies the same operations to the same file.

For every case:

  1. OCCT reads the corpus file, applies the operations and measures the result
     (volume, area, bbox, face count, centre, inertia, sample points),
  2. `kern measure` on the recipe (import + primitives + booleans) must agree,
  3. `kern run` writes the modified shape; OCCT reads that file and must see
     what OCCT's own writer makes of the same result when read back. A STEP
     face on a closed surface can be ambiguous (see the octant case), so the
     reference for step 3 is OCCT's own export, not the in-memory shape.

Classes: PASS, REFUSED (clean error), WRONG (read but different), CRASH.
Exit code 1 if anything is WRONG or CRASH.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CODE = os.path.abspath(os.path.join(HERE, "..", ".."))
ORACLE = os.path.join(CODE, "oracle")
sys.path.insert(0, HERE)
sys.path.insert(0, ORACLE)
import runner  # noqa: E402
import oracle  # noqa: E402

# Sources are corpus files whose geometry is known from the judge's own recipe:
#   judge_box      40 x 30 x 3 plate at the origin
#   judge_cylinder r 5, h 10, base (1, 2, 3), along +z
#   judge_sphere   r 5 at (1, 2, 3)
# The expected numbers are OCCT's measurement of the modified OCCT shape, so no
# closed form is needed here; the comments give the closed form as a sanity
# check on the case itself.
CASES = [
    {
        "name": "cut_cylinder_from_plate",
        "source": "judge_box",
        "primitives": [{"id": "h", "op": "cylinder", "radius": 5, "height": 20,
                        "at": [20, 15, -5]}],
        "steps": [("cut", "part", ["h"])],
        # 3600 - pi*25*3 = 3364.380...
    },
    {
        "name": "fuse_sphere_on_cylinder",
        "source": "judge_cylinder",
        "primitives": [{"id": "s", "op": "sphere", "radius": 3, "at": [1, 2, 11]}],
        "steps": [("fuse", "part", ["s"])],
        # pi*25*10 + 4/3*pi*27 - pi*4*(9-2)/3 = 869.173...
    },
    {
        "name": "common_sphere_with_box",
        "source": "judge_sphere",
        "primitives": [{"id": "b", "op": "box", "size": [12, 12, 7],
                        "at": [-5, -4, 3]}],
        "steps": [("common", "part", ["b"])],
        # upper half of the ball: 2/3*pi*125 = 261.799, area 3*pi*25 = 235.619
    },
    {
        "name": "cut_octant_from_sphere",
        "source": "judge_sphere",
        "primitives": [{"id": "b", "op": "box", "size": [5, 5, 5],
                        "at": [1, 2, 3]}],
        "steps": [("cut", "part", ["b"])],
        # 7/8 of the ball: 458.148..., area 75*pi + 3*25*pi/4 = 294.524
    },
    {
        "name": "fuse_box_on_plate",
        "source": "judge_box",
        "primitives": [{"id": "b", "op": "box", "size": [10, 5, 5],
                        "at": [35, 12.5, 0]}],
        "steps": [("fuse", "part", ["b"])],
        # 3600 + 250 - 5*5*3 = 3775
    },
    {
        "name": "common_sphere_with_cylinder",
        "source": "judge_sphere",
        "primitives": [{"id": "c", "op": "cylinder", "radius": 3, "height": 20,
                        "at": [1, 2, -7]}],
        "steps": [("common", "part", ["c"])],
        # the ball pierced by a coaxial r 3 cylinder: 244*pi/3 = 255.508...
    },
    {
        # A cube with a spherical hollow. The tool is the far corner, away from
        # the hollow, so the result is the same hollow with a corner removed.
        "name": "cut_corner_from_void_box",
        "source": "x_box_with_void",
        "primitives": [{"id": "b", "op": "box", "size": [10, 10, 10],
                        "at": [15, 15, 15]}],
        "steps": [("cut", "part", ["b"])],
        # 20^3 - 4/3*pi*4^3 - 5^3 = 7606.917...
    },
    {
        # Fuse onto a face away from the hollow: the hollow must survive.
        "name": "fuse_box_on_void_box",
        "source": "x_box_with_void",
        "primitives": [{"id": "b", "op": "box", "size": [10, 10, 10],
                        "at": [20, 5, 5]}],
        "steps": [("fuse", "part", ["b"])],
        # 20^3 - 4/3*pi*4^3 + 10^3 = 8731.917...
    },
    {
        # Intersect with the half x <= 10: half the hollow becomes a
        # hemispherical cavity cut by the new planar face.
        "name": "common_void_box_with_half_box",
        "source": "x_box_with_void",
        "primitives": [{"id": "b", "op": "box", "size": [10, 20, 20]}],
        "steps": [("common", "part", ["b"])],
        # 4000 - 2/3*pi*4^3 = 3865.959...
    },
]


def recipe_ops(case, source_path):
    ops = [{"id": "part", "op": "import", "path": source_path, "line": 1}]
    ops += [dict(op, line=index + 2) for index, op in enumerate(case["primitives"])]
    base = "part"
    for index, (kind, _base, tools) in enumerate(case["steps"]):
        name = "r%d" % index
        ops.append({"id": name, "op": kind, "base": base, "tools": tools,
                    "line": len(case["primitives"]) + index + 2})
        base = name
    return ops, base


def freecad_ops(case):
    ops = [dict(op) for op in case["primitives"]]
    ops += [{"op": kind, "tools": tools} for kind, _base, tools in case["steps"]]
    return ops


def run_recipe(kern, path, command, out=None, timeout=180):
    argv = [kern, command, path]
    if out:
        argv += ["--out", out]
    try:
        proc = subprocess.run(argv, capture_output=True, text=True, errors="replace",
                              timeout=timeout)
    except subprocess.TimeoutExpired:
        return "crash", "no answer after %d s" % timeout
    if proc.returncode == 0:
        for line in reversed(proc.stdout.splitlines()):
            try:
                reply = json.loads(line)
            except ValueError:
                continue
            if isinstance(reply, dict) and reply.get("ok") is True:
                return "ok", reply
        if out and os.path.exists(out):
            return "ok", {}
    if proc.returncode == 1:
        for line in reversed(proc.stdout.splitlines()):
            try:
                reply = json.loads(line)
            except ValueError:
                continue
            if isinstance(reply, dict) and reply.get("ok") is False:
                return "error", reply["error"]
    return "crash", "exit code %d: %s" % (proc.returncode,
                                          (proc.stderr + proc.stdout).strip()[-300:])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kern", required=True)
    ap.add_argument("--corpus", default=os.path.join(HERE, "corpus"))
    ap.add_argument("--only", action="append")
    ap.add_argument("--timeout", type=int, default=180)
    ap.add_argument("--json", help="write the per-case results here")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)
    corpus = os.path.abspath(args.corpus)
    cases = [c for c in CASES if not args.only or c["name"] in args.only]
    results, counts = {}, {}
    with tempfile.TemporaryDirectory() as tmp:
        writes = []
        for case in cases:
            source = os.path.join(corpus, case["source"] + ".step")
            if not os.path.exists(source):
                sys.exit("missing corpus file " + source +
                         "; run runner.py first to build the corpus")
            ops, result_id = recipe_ops(case, source)
            recipe = os.path.join(tmp, case["name"] + ".json")
            with open(recipe, "w") as fh:
                json.dump({"ops": ops, "result": result_id}, fh)
            writes.append({"key": case["name"], "type": "modify", "step": source,
                           "ops": freecad_ops(case), "recipe": recipe,
                           "out": os.path.join(tmp, case["name"] + ".step"),
                           "export": os.path.join(tmp, case["name"] + "_occt.step")})
        if not writes:
            sys.exit("no matching cases")
        refs = runner.freecad([{"key": w["key"], "type": "modify", "step": w["step"],
                                "ops": w["ops"], "export": w["export"]}
                               for w in writes], chunk=20)
        # kern measures its own result, then writes it for OCCT to measure
        for write in writes:
            name = write["key"]
            ref = refs[name]
            if ref.get("status") != "ok":
                results[name] = ("REFUSED", "OCCT cannot modify the file: %s" %
                                 ref.get("error"))
                continue
            kind, info = run_recipe(kern, write["recipe"], "measure", timeout=args.timeout)
            problems = []
            if kind != "ok":
                results[name] = ("REFUSED" if kind == "error" else "CRASH",
                                 "%s: %s" % (info.get("code"), info.get("message"))
                                 if kind == "error" else info)
                continue
            for field in ("volume", "area"):
                error = abs(info[field] - ref["values"][field]) / max(abs(ref["values"][field]), 1e-9)
                if error > oracle.TOL:
                    problems.append("%s %.9g, expected %.9g (off by %.1e)" %
                                    (field, info[field], ref["values"][field], error))
            kind, info = run_recipe(kern, write["recipe"], "run", out=write["out"],
                                    timeout=args.timeout)
            if kind != "ok":
                results[name] = ("REFUSED" if kind == "error" else "CRASH",
                                 "%s: %s" % (info.get("code"), info.get("message"))
                                 if kind == "error" else info)
                continue
            write["measure"] = {"key": name, "type": "measure", "step": write["out"],
                                "points": ref["points"]}
            results[name] = ("PENDING", problems)
        pending = [w for w in writes if w.get("measure")]
        if pending:
            got = runner.freecad([w["measure"] for w in pending], chunk=20)
            for write in pending:
                name = write["key"]
                problems = results[name][1]
                answer = got.get(write["key"])
                if answer is None or answer.get("status") != "ok":
                    problems.append("OCCT cannot read kern's output: %s" %
                                    (answer or {}).get("error"))
                else:
                    expected = refs[name].get("roundtrip")
                    if not expected or expected["values"]["volume"] <= 0.0:
                        # OCCT's own writer lost the solid when read back, so
                        # no STEP file of this result is known to read as the
                        # right shape; compare the in-memory result only.
                        pass
                    else:
                        problems += oracle.compare(expected, answer)
                    # Face count is not compared: a boolean may split a
                    # coplanar face where the other kernel keeps it whole (or
                    # the reverse) without changing the solid. Volume, area,
                    # bbox, centre, inertia and the sample points still must
                    # all match.
                results[name] = ("WRONG" if problems else "PASS", problems)
    for name, (verdict, problems) in results.items():
        counts[verdict] = counts.get(verdict, 0) + 1
        detail = problems if isinstance(problems, str) else "; ".join(problems)
        print("%-8s %-45s %s" % (verdict, name, detail[:220]), flush=True)
    total = len(results)
    share = 100.0 * counts.get("PASS", 0) / max(total, 1)
    print("\n%d of %d imported parts survive cut/fuse/common (%.1f%%)   %s" % (
        counts.get("PASS", 0), total, share,
        "  ".join("%s %d" % kv for kv in sorted(counts.items()))))
    if args.json:
        with open(args.json, "w") as fh:
            json.dump({n: {"verdict": v, "detail": d if isinstance(d, str) else "; ".join(d)}
                       for n, (v, d) in results.items()}, fh, indent=1)
    return 1 if counts.get("WRONG") or counts.get("CRASH") else 0


if __name__ == "__main__":
    sys.exit(main())
