"""Reference checker: compares a Rust kernel with OpenCASCADE (through FreeCAD).

  python oracle.py selftest                      check the checker itself
  python oracle.py run  [--phase N] [--case ID] -- KERNEL COMMAND...
  python oracle.py fuzz [--phase N] [--n 20] [--seed S] -- KERNEL COMMAND...
  python oracle.py check CASE_ID FILE.step       check one STEP file
  python oracle.py gen --force                   rebuild the stored answers (owner only)

The kernel is called as:  KERNEL COMMAND... run RECIPE.json --out FILE.step
  exit 0: FILE.step was written
  exit 1: the operation cannot be done; one JSON line on stdout, no STEP file:
          {"ok": false, "error": {"op": "f", "line": 2, "code": "...", "message": "..."}}
  anything else (panic = 101, timeout): a crash, always a failure.

Exit code of this script: 0 all passed, 1 something failed, 2 the checker could not run.
"""
import argparse
import glob
import json
import math
import os
import random
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import cases  # noqa: E402

GOLDEN = os.path.join(HERE, "golden", "shapes.json")
MATH = os.path.join(HERE, "golden", "math.json")
FAILURES = os.path.join(HERE, "failures")
TOL = 1e-6  # relative; see compare()


def die(message):
    print("CHECKER ERROR: " + message)
    sys.exit(2)


def find_freecad():
    found = [os.environ.get("FREECADCMD")]
    found += sorted(glob.glob(r"C:\Program Files\FreeCAD*\bin\freecadcmd.exe"), reverse=True)
    found += [shutil.which("freecadcmd"), shutil.which("FreeCADCmd"),
              "/Applications/FreeCAD.app/Contents/Resources/bin/freecadcmd"]
    for path in found:
        if path and os.path.isfile(path):
            return path
    die("FreeCAD not found. Set FREECADCMD to the full path of freecadcmd.")


def occt(tasks):
    """Run tasks inside FreeCAD. Trusts only the result file, never the exit code."""
    with tempfile.TemporaryDirectory() as tmp:
        job, out = os.path.join(tmp, "job.json"), os.path.join(tmp, "out.json")
        with open(job, "w") as fh:
            json.dump({"tasks": tasks}, fh)
        env = dict(os.environ, ORACLE_JOB=job, ORACLE_OUT=out)
        proc = subprocess.run([find_freecad(), os.path.join(HERE, "occt_side.py")], env=env, cwd=tmp,
                              capture_output=True, text=True, errors="replace", timeout=1800)
        if not os.path.exists(out):
            die("FreeCAD wrote no result:\n" + (proc.stdout + proc.stderr)[-2000:])
        with open(out) as fh:
            result = json.load(fh)
    if "fatal" in result:
        die(result["fatal"])
    return result


def load_golden():
    if not os.path.exists(GOLDEN):
        die("no stored answers. Run: python oracle.py gen --force")
    with open(GOLDEN) as fh:
        return json.load(fh)["cases"]


# ---------------------------------------------------------------- judging

def validity_problems(values, expect_bop_ok=True):
    bad = []
    if not values["valid"]:
        bad.append("OpenCASCADE says the shape is not valid")
    if not values["closed"]:
        bad.append("not a closed solid (there is a gap, or no solid at all)")
    if values["free_faces"]:
        bad.append("%d face(s) belong to no solid" % values["free_faces"])
    if expect_bop_ok and not values["bop_ok"]:
        bad.append("self-check failed: " + values.get("bop_message", ""))
    return bad


def compare(gold, got):
    """gold and got are {"values": ..., "inside": ...}. Returns a list of problems."""
    want, have = gold["values"], got["values"]
    bad = validity_problems(have, want["bop_ok"])
    if have["solids"] != want["solids"]:
        bad.append("%d solid(s), expected %d" % (have["solids"], want["solids"]))
    spline = {"BSplineSurface", "BezierSurface"}
    extra = sorted((set(have["surfaces"]) & spline) - set(want["surfaces"]))
    if extra:
        bad.append("uses %s where OpenCASCADE has an exact surface" % ", ".join(extra))
    box = want["bbox"]
    diag = math.dist(box[:3], box[3:])
    tol = gold.get("tol") or TOL
    for name in ("volume", "area"):
        error = abs(have[name] - want[name]) / max(abs(want[name]), 1e-9)
        if error > tol:
            bad.append("%s %.9g, expected %.9g (off by %.1e, allowed %.0e)"
                       % (name, have[name], want[name], error, tol))
    if "com" in have and "com" in want:
        shift = math.dist(have["com"], want["com"])
        if shift > TOL * diag:
            bad.append("centre of mass is off by %.3g" % shift)
        scale = max(abs(x) for x in want["inertia"])
        worst = max(abs(a - b) for a, b in zip(have["inertia"], want["inertia"]))
        if worst > 10 * TOL * scale:
            bad.append("moments of inertia differ by %.1e (relative): material is in the wrong place"
                       % (worst / scale))
    if "bbox" not in have or max(abs(a - b) for a, b in zip(have["bbox"], box)) > max(1e-5, TOL * diag):
        bad.append("bounding box %s, expected %s" % (have.get("bbox"), box))
    if got["inside"] != gold["inside"]:
        wrong = sum(a != b for a, b in zip(got["inside"], gold["inside"]))
        bad.append("%d of %d test points are on the wrong side of the surface"
                   % (wrong, len(gold["inside"])))
    return bad


def judge(case, outcome, measured):
    kind, info = outcome
    expect = case["expect"]
    if kind == "crash":
        return ["CRASH: " + info]
    if kind == "error":
        if expect == "ok":
            return ["the kernel gave up: %s" % info.get("message")]
        if case.get("fails_at"):
            line = next(o["line"] for o in case["recipe"]["ops"] if o["id"] == case["fails_at"])
            if info.get("op") != case["fails_at"] or info.get("line") != line:
                return ["error blames op %r line %r, should be op %r line %d"
                        % (info.get("op"), info.get("line"), case["fails_at"], line)]
        return [] if info.get("message") else ["the error has no message"]
    if expect == "error":
        return ["wrote a shape although the operation must fail"]
    if measured["status"] != "ok":
        return ["OpenCASCADE cannot read the STEP file: " + measured.get("message", "")]
    if expect == "either":
        return validity_problems(measured["values"])
    return compare(case, measured)


# ---------------------------------------------------------------- running a kernel

def run_kernel(command, recipe, folder, timeout):
    recipe_path, step_path = os.path.join(folder, "recipe.json"), os.path.join(folder, "out.step")
    with open(recipe_path, "w") as fh:
        json.dump(recipe, fh, indent=1)
    try:
        proc = subprocess.run(command + ["run", recipe_path, "--out", step_path],
                              capture_output=True, text=True, errors="replace", timeout=timeout)
    except subprocess.TimeoutExpired:
        return "crash", "no answer after %d s" % timeout
    except OSError as ex:
        die("cannot start the kernel command: %s" % ex)
    if proc.returncode == 0:
        if not os.path.exists(step_path):
            return "crash", "exit code 0 but no STEP file"
        return "step", step_path
    if proc.returncode == 1:
        for line in reversed(proc.stdout.splitlines()):
            try:
                reply = json.loads(line)
            except ValueError:
                continue
            if isinstance(reply, dict) and reply.get("ok") is False and isinstance(reply.get("error"), dict):
                if os.path.exists(step_path):
                    return "crash", "reported an error but still wrote a STEP file"
                return "error", reply["error"]
        return "crash", "exit code 1 without a JSON error line"
    return "crash", "exit code %d: %s" % (proc.returncode, proc.stderr.strip()[-400:])


def evaluate(todo, command, timeout):
    """todo: list of cases. Runs the kernel on each and judges them. Returns failures."""
    failed = []
    with tempfile.TemporaryDirectory() as tmp:
        outcomes, tasks = {}, []
        for i, case in enumerate(todo):
            folder = os.path.join(tmp, str(i))
            os.mkdir(folder)
            outcomes[i] = run_kernel(command, case["recipe"], folder, timeout)
            if outcomes[i][0] == "step":
                tasks.append({"key": str(i), "type": "measure", "step": outcomes[i][1],
                              "points": case.get("points", [])})
        measured = occt(tasks) if tasks else {}
    for i, case in enumerate(todo):
        problems = judge(case, outcomes[i], measured.get(str(i)))
        print(("FAIL " if problems else "PASS ") + case["id"])
        for problem in problems:
            print("     " + problem)
        if problems:
            failed.append(case)
    return failed


def save_failures(failed):
    if not failed:
        return
    os.makedirs(FAILURES, exist_ok=True)
    for case in failed:
        with open(os.path.join(FAILURES, case["id"] + ".json"), "w") as fh:
            json.dump(case["recipe"], fh, indent=1)
    print("recipes of the failures are in " + FAILURES)


def kernel_command(words):
    words = words[1:] if words[:1] == ["--"] else words
    if not words:
        die("give the kernel command after --")
    return words


def cmd_run(args):
    todo = [dict(c, id=name) for name, c in load_golden().items()
            if (args.case is None or name in args.case) and c["phase"] <= args.phase]
    if not todo:
        die("no cases selected")
    failed = evaluate(todo, kernel_command(args.kernel), args.timeout)
    save_failures(failed)
    print("%d passed, %d failed" % (len(todo) - len(failed), len(failed)))
    return 1 if failed else 0


def cmd_fuzz(args):
    seed = args.seed if args.seed is not None else random.randrange(10 ** 6)
    templates = [t for t in cases.FUZZ if t[0] <= args.phase]
    if not templates:
        die("there are no random shapes before phase %d" % min(t[0] for t in cases.FUZZ))
    print("seed %d" % seed)
    rng = random.Random(seed)
    recipes = []
    for i in range(args.n):
        _, name, make = templates[i % len(templates)]
        recipes.append(("fuzz_%s_%d_%d" % (name, seed, i), make(rng)))
    with tempfile.TemporaryDirectory() as tmp:
        answers = reference(recipes, seed, tmp)
    todo, skipped = [], 0
    for name, rec in recipes:
        ref = answers[name]
        if ref["status"] != "ok":
            skipped += 1  # no trustworthy answer to compare with
            continue
        todo.append(dict(ref, id=name, recipe=rec, expect="ok"))
    if not todo:
        die("OpenCASCADE could not build any of the random shapes")
    failed = evaluate(todo, kernel_command(args.kernel), args.timeout)
    save_failures(failed)
    print("%d passed, %d failed, %d skipped (OpenCASCADE itself failed), seed %d"
          % (len(todo) - len(failed), len(failed), skipped, seed))
    return 1 if failed else 0


def cmd_check(args):
    golden = load_golden()
    if args.case_id not in golden:
        die("unknown case; known: " + ", ".join(golden))
    case = golden[args.case_id]
    measured = occt([{"key": "x", "type": "measure", "step": os.path.abspath(args.step),
                      "points": case.get("points", [])}])["x"]
    problems = judge(case, ("step", args.step), measured)
    print(("FAIL " if problems else "PASS ") + args.case_id)
    for problem in problems:
        print("     " + problem)
    return 1 if problems else 0


def reference(named_recipes, seed, folder):
    """OpenCASCADE's own answers, measured the way a candidate is: after a STEP round trip.
    (Saving to STEP loses some accuracy data, so a direct measurement would be unfair.)"""
    files = {name: os.path.join(folder, name + ".step") for name, _ in named_recipes}
    built = occt([{"key": n, "type": "build", "recipe": r, "sample_seed": seed, "export": files[n]}
                  for n, r in named_recipes])
    made = [n for n, _ in named_recipes if built[n]["status"] == "ok"]
    again = occt([{"key": n, "type": "measure", "step": files[n], "points": built[n]["points"]}
                  for n in made]) if made else {}
    for n in made:
        if again[n]["status"] != "ok":
            built[n] = {"status": "error", "error": again[n]}
        else:
            built[n].update(values=again[n]["values"], inside=again[n]["inside"])
    return built


# ---------------------------------------------------------------- golden data and self-test

def write_lines(path, header, sections):
    """One entry per line, so that git diff shows exactly which answers changed."""
    def line(value):
        return json.dumps(value, separators=(",", ":"))

    parts = ["%s:%s" % (line(key), line(value)) for key, value in header.items()]
    for name, items in sections.items():
        if isinstance(items, dict):
            body = ",\n".join("%s:%s" % (line(key), line(value)) for key, value in items.items())
            parts.append("%s:{\n%s\n}" % (line(name), body))
        else:
            parts.append("%s:[\n%s\n]" % (line(name), ",\n".join(line(item) for item in items)))
    with open(path, "w", newline="\n") as fh:
        fh.write("{" + ",\n".join(parts) + "}\n")


def cmd_gen(args):
    if os.path.exists(GOLDEN) and not args.force:
        die("stored answers already exist; use --force only if you are the owner")
    version = occt([{"key": "v", "type": "version"}])["v"]
    with tempfile.TemporaryDirectory() as tmp:
        built = reference([(c["id"], c["recipe"]) for c in cases.CASES], 1, tmp)
    stored = {}
    for c in cases.CASES:
        ref = built[c["id"]]
        entry = {k: c[k] for k in ("phase", "expect", "fails_at", "note", "recipe", "analytic_volume", "tol")}
        entry["occt_status"] = ref["status"]
        if c["expect"] == "ok":
            if ref["status"] != "ok":
                die("OpenCASCADE failed on %s: %s" % (c["id"], ref))
            if c["analytic_volume"] is not None:
                error = abs(ref["values"]["volume"] - c["analytic_volume"]) / c["analytic_volume"]
                if error > TOL:
                    die("OpenCASCADE disagrees with the formula on %s by %.1e" % (c["id"], error))
            entry.update(values=ref["values"], points=ref["points"], inside=ref["inside"])
        stored[c["id"]] = entry
    os.makedirs(os.path.dirname(GOLDEN), exist_ok=True)
    write_lines(GOLDEN, {"made_with": version, "tolerance": TOL}, {"cases": stored})
    data = occt([{"key": "m", "type": "math", "seed": 1, "curves": 40, "surfaces": 24}])["m"]
    write_lines(MATH, {"made_with": version}, {"curves": data["curves"], "surfaces": data["surfaces"]})
    print("stored %d shape cases, %d curves, %d surfaces (FreeCAD %s, OCCT %s)"
          % (len(stored), len(data["curves"]), len(data["surfaces"]), version["freecad"], version["occt"]))
    return 0


def cmd_selftest(_args):
    golden = load_golden()
    wrong = []
    with tempfile.TemporaryDirectory() as tmp:
        good = [name for name, c in golden.items() if c["expect"] == "ok"]

        def altered(name, edit, raw=False):
            rec = json.loads(json.dumps(golden[name]["recipe"]))
            edit(rec)
            rec["raw"] = raw
            return rec

        def move_hole(rec):
            rec["ops"][1]["at"][0] += 0.5  # same volume and area, different place

        def bigger_radius(rec):
            rec["ops"][-1]["radius"] += 0.01

        def open_it(rec):
            rec["ops"].append({"id": "open", "op": "drop_face", "base": "a",
                               "faces": [{"near": [20, 15, 3]}], "line": 2})
            rec["result"] = "open"

        def to_splines(rec):
            rec["ops"].append({"id": "sp", "op": "to_splines", "base": "a", "line": 2})
            rec["result"] = "sp"

        mistakes = [("plate_4_holes", "a hole moved 0.5 mm", altered("plate_4_holes", move_hole)),
                    ("cylinder", "cylinder stored as a spline", altered("cylinder", to_splines, raw=True)),
                    ("fillet_edge", "fillet radius off by 0.01", altered("fillet_edge", bigger_radius)),
                    ("box", "one face missing", altered("box", open_it, raw=True))]
        jobs = [(name, name, golden[name]["recipe"]) for name in good]
        jobs += [("mistake%d" % i, m[0], m[2]) for i, m in enumerate(mistakes)]
        exported = {key: os.path.join(tmp, key + ".step") for key, _, _ in jobs}
        built = occt([{"key": key, "type": "build", "recipe": rec, "export": exported[key]}
                      for key, _, rec in jobs])
        for key, _, _ in jobs:
            if built[key]["status"] == "error":
                die("could not build %s: %s" % (key, built[key]))
        measured = occt([{"key": key, "type": "measure", "step": exported[key],
                          "points": golden[name]["points"]} for key, name, _ in jobs])
    for name in good:
        problems = judge(golden[name], ("step", ""), measured[name])
        if problems:
            wrong.append("correct shape %s was rejected: %s" % (name, "; ".join(problems)))
    for i, (name, label, _) in enumerate(mistakes):
        problems = judge(golden[name], ("step", ""), measured["mistake%d" % i])
        print("mistake '%s': %s" % (label, "caught: " + problems[0] if problems else "NOT CAUGHT"))
        if not problems:
            wrong.append("missed: " + label)
    for line in wrong:
        print("SELFTEST PROBLEM: " + line)
    if not wrong:
        print("selftest PASS: %d correct shapes accepted, %d deliberate mistakes caught"
              % (len(good), len(mistakes)))
    return 1 if wrong else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("selftest").set_defaults(func=cmd_selftest)
    gen = sub.add_parser("gen")
    gen.add_argument("--force", action="store_true")
    gen.set_defaults(func=cmd_gen)
    check = sub.add_parser("check")
    check.add_argument("case_id")
    check.add_argument("step")
    check.set_defaults(func=cmd_check)
    for name, func in (("run", cmd_run), ("fuzz", cmd_fuzz)):
        p = sub.add_parser(name)
        p.add_argument("--phase", type=int, default=99, help="only cases up to this phase")
        p.add_argument("--timeout", type=int, default=60)
        if name == "run":
            p.add_argument("--case", action="append")
        else:
            p.add_argument("--n", type=int, default=20)
            p.add_argument("--seed", type=int)
        p.add_argument("kernel", nargs=argparse.REMAINDER)
        p.set_defaults(func=func)
    args = parser.parse_args()
    sys.exit(args.func(args))


if __name__ == "__main__":
    main()
