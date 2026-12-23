"""Does a part survive kern write -> kern read -> OCCT read unchanged?

    python evidence/stepimport/roundtrip.py --kern target/release/kern.exe

For each of the 50 recipes in `bench/recipes`:

  1. `kern run` writes `a.step`;
  2. `kern read a.step --out b.step` reads it back and writes it again;
  3. `kern measure` is run on the recipe, on a one-op recipe that imports
     `a.step`, and on one that imports `b.step`;
  4. OCCT measures `a.step` and `b.step`;
  5. volume, area and the bounding box are compared:
       - kern's recipe against kern's own STEP (`a`),
       - kern's read-back (`b`) against OCCT's read of `b`,
       - OCCT's `a` against OCCT's `b`,
       - OCCT's `a` against the benchmark's cached OCCT answer.

Classes: PASS, REFUSED (a clean error), WRONG (a file came back different),
CRASH. Exit code 1 if anything is WRONG or CRASH.

This script never changes a benchmark recipe or reference; it only reads them.
"""
import argparse
import json
import math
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

TOL = 1e-6


def run_kernel(kern, args, timeout):
    try:
        proc = subprocess.run([kern] + args, capture_output=True, text=True,
                              errors="replace", timeout=timeout)
    except subprocess.TimeoutExpired:
        return "crash", "no answer after %d s" % timeout
    return proc


def error_line(proc):
    for line in reversed(proc.stdout.splitlines()):
        try:
            reply = json.loads(line)
        except ValueError:
            continue
        if isinstance(reply, dict) and reply.get("ok") is False:
            return reply["error"]
    return None


def measure_recipe(kern, recipe_path, timeout):
    proc = run_kernel(kern, ["measure", recipe_path], timeout)
    if isinstance(proc, str):
        return "crash", proc
    if proc.returncode == 0:
        for line in reversed(proc.stdout.splitlines()):
            try:
                reply = json.loads(line)
            except ValueError:
                continue
            if isinstance(reply, dict) and reply.get("ok") is True:
                return "ok", reply
    if proc.returncode == 1:
        error = error_line(proc)
        if error:
            return "error", error
    return "crash", "measure exit %d: %s" % (
        proc.returncode, (proc.stderr + proc.stdout).strip()[-300:])


def compare_boxes(want, have, diag, out, prefix, with_box=True):
    """Compare volume and area, and the bounding box when both sides carry one.

    `kern measure` answers with volume, area, centre and inertia but no
    bounding box, so the kern-against-kern comparison asks for the box only
    when the caller knows the answer has one.
    """
    for name in ("volume", "area"):
        a, b = have.get(name), want.get(name)
        if a is None or b is None:
            out.append("%s has no %s" % (prefix, name))
            continue
        error = abs(a - b) / max(abs(b), 1e-9)
        if error > TOL:
            out.append("%s %s %.9g, expected %.9g (off by %.1e)"
                       % (prefix, name, a, b, error))
    if not with_box:
        return
    a, b = have.get("bbox"), want.get("bbox")
    if a is None or b is None:
        out.append("%s has no bounding box" % prefix)
    elif max(abs(x - y) for x, y in zip(a, b)) > max(1e-5, 10 * TOL * diag):
        out.append("%s bounding box %s, expected %s" % (prefix, a, b))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kern", required=True)
    ap.add_argument("--bench", default=os.path.join(CODE, "..", "bench"))
    ap.add_argument("--only", action="append")
    ap.add_argument("--timeout", type=int, default=180)
    ap.add_argument("--json", help="write the per-part results here")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)

    with open(os.path.join(args.bench, "recipes", "index.json")) as fh:
        index = json.load(fh)
    with open(os.path.join(args.bench, "occt_reference.json")) as fh:
        refs = json.load(fh)

    results = {}
    with tempfile.TemporaryDirectory() as tmp:
        tasks, pending = [], []
        for meta in index:
            name = meta["name"]
            if args.only and name not in args.only:
                continue
            folder = os.path.join(tmp, name)
            os.makedirs(folder)
            with open(os.path.join(args.bench, "recipes", name + ".json")) as fh:
                recipe = json.load(fh)
            recipe_path = os.path.join(folder, "recipe.json")
            with open(recipe_path, "w") as fh:
                json.dump(recipe, fh)
            a, b = os.path.join(folder, "a.step"), os.path.join(folder, "b.step")

            built = run_kernel(kern, ["run", recipe_path, "--out", a], args.timeout)
            if isinstance(built, str):
                results[name] = {"class": "CRASH", "detail": built}
                continue
            error = error_line(built) if built.returncode != 0 else None
            if error:
                results[name] = {"class": "REFUSED", "detail":
                                 "%s: %s" % (error.get("code"), error.get("message"))}
                continue
            if built.returncode != 0 or not os.path.exists(a):
                results[name] = {"class": "CRASH", "detail":
                                 "run exit %d: %s" % (built.returncode,
                                                      (built.stderr + built.stdout).strip()[-300:])}
                continue

            read = run_kernel(kern, ["read", a, "--out", b], args.timeout)
            if isinstance(read, str):
                results[name] = {"class": "CRASH", "detail": "read: " + read}
                continue
            error = error_line(read) if read.returncode != 0 else None
            if error:
                results[name] = {"class": "WRONG", "detail":
                                 "kern cannot read its own STEP: %s: %s"
                                 % (error.get("code"), error.get("message"))}
                continue
            if read.returncode != 0 or not os.path.exists(b):
                results[name] = {"class": "CRASH", "detail":
                                 "read exit %d: %s" % (read.returncode,
                                                       (read.stderr + read.stdout).strip()[-300:])}
                continue

            import_a = os.path.join(folder, "import_a.json")
            import_b = os.path.join(folder, "import_b.json")
            for path, step in ((import_a, a), (import_b, b)):
                with open(path, "w") as fh:
                    json.dump({"ops": [{"id": "part", "op": "import",
                                        "path": step, "line": 1}],
                               "result": "part"}, fh)

            kinds = {
                "recipe": measure_recipe(kern, recipe_path, args.timeout),
                "a": measure_recipe(kern, import_a, args.timeout),
                "b": measure_recipe(kern, import_b, args.timeout),
            }
            bad = []
            for label, (kind, info) in kinds.items():
                if kind != "ok":
                    bad.append("kern measure %s: %s" % (
                        label, info if kind == "crash" else
                        "%s: %s" % (info.get("code"), info.get("message"))))
            if bad:
                results[name] = {"class": "WRONG", "detail": "; ".join(bad)}
                continue
            tasks.append({"key": name + "#a", "type": "measure", "step": a,
                          "points": []})
            tasks.append({"key": name + "#b", "type": "measure", "step": b,
                          "points": []})
            pending.append(name)
            results[name] = {"kinds": kinds}

        measured = oracle.occt(tasks) if tasks else {}

        for name in pending:
            entry = results[name]
            kinds = entry.pop("kinds")
            a, b = measured.get(name + "#a"), measured.get(name + "#b")
            problems = []
            if not a or a.get("status") != "ok":
                problems.append("OCCT cannot read kern's STEP: "
                                + str((a or {}).get("message", "no answer"))[:300])
            if not b or b.get("status") != "ok":
                problems.append("OCCT cannot read kern's read-back STEP: "
                                + str((b or {}).get("message", "no answer"))[:300])
            if not problems:
                ka, kb = kinds["a"][1], kinds["b"][1]
                va, vb = a["values"], b["values"]
                diag = math.dist(va["bbox"][:3], va["bbox"][3:])
                compare_boxes(kinds["recipe"][1], ka, diag, problems,
                              "kern STEP against the build", with_box=False)
                compare_boxes(vb, kb, diag, problems, "kern read-back against OCCT",
                              with_box=False)
                compare_boxes(va, vb, diag, problems, "OCCT a against OCCT b")
                ref = (refs.get(name) or {}).get("values")
                if ref:
                    compare_boxes(ref, va, diag, problems,
                                  "OCCT a against the reference")
                else:
                    problems.append("the benchmark has no OCCT reference for this part")
            entry["class"] = "WRONG" if problems else "PASS"
            entry["detail"] = "; ".join(problems)

    counts = {}
    for name, result in results.items():
        counts[result["class"]] = counts.get(result["class"], 0) + 1
        print("%-8s %-36s %s" % (result["class"], name, result["detail"][:240]))
    print("\n%d of %d parts survive the STEP round trip   %s" % (
        counts.get("PASS", 0), len(results),
        "  ".join("%s %d" % kv for kv in sorted(counts.items()))))
    if args.json:
        with open(args.json, "w") as fh:
            json.dump(results, fh, indent=1)
    return 1 if counts.get("WRONG") or counts.get("CRASH") else 0


if __name__ == "__main__":
    sys.exit(main())
