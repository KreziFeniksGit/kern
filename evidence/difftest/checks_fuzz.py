"""Fuzz `kern check` against what OCCT says about the same part.

Each OK row of a difftest run gets one rules file with many rules whose
verdict is known: bounds just inside and just outside the exact volume, the
OCCT bounding box and the OCCT solid count, and holes declared by the recipe's
own cut tools (a cut cylinder of diameter `2r` on its axis must be found, a
wrong diameter or an axis 10 diameters away must not). Every rule is compared
with that expected verdict; a rule that passes when the reference says it must
fail is a check bug, because a caller would ship a part the drawing rejects.

Distance rules are fuzzed on a sample: `kern inspect` names the faces, then the
same face measures zero (a positive minimum must fail), an unknown name must
fail, and any pair must be at least zero.

    python evidence/difftest/checks_fuzz.py --kern target/release/kern.exe \
        --seed 60 --tag _print --jobs 4
"""
import argparse
import concurrent.futures as cf
import json
import math
import os
import re
import subprocess
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
FINDINGS = os.path.join(HERE, "findings")
RUNS = os.path.join(HERE, "runs")
FAIL = re.compile(r"^FAIL rule (\d+) \(([^)]+)\)", re.MULTILINE)


def axis_point(tool):
    at = tool.get("at", [0, 0, 0])
    direction = tool.get("dir", [0, 0, 1])
    length = math.sqrt(sum(c * c for c in direction)) or 1.0
    return [at[0], at[1], at[2]], [c / length for c in direction]


def perpendicular(direction):
    """A unit vector at right angles to `direction`."""
    other = (0.0, 0.0, 1.0) if abs(direction[2]) < 0.9 else (1.0, 0.0, 0.0)
    cross = (direction[1] * other[2] - direction[2] * other[1],
             direction[2] * other[0] - direction[0] * other[2],
             direction[0] * other[1] - direction[1] * other[0])
    length = math.sqrt(sum(c * c for c in cross))
    return [c / length for c in cross]


def cut_cylinders(recipe):
    """Every cylinder that some cut operation subtracts, in recipe order."""
    made = {}
    for op in recipe["ops"]:
        if op.get("op") == "cylinder":
            made[op["id"]] = op
    out = []
    for op in recipe["ops"]:
        if op.get("op") != "cut":
            continue
        for name in op.get("tools", []):
            tool = made.get(name)
            if tool is not None:
                out.append(tool)
    return out


def build_rules(row):
    """Rules whose verdict follows from the reference measurements."""
    rules = []
    expect = []
    notes = []
    where = []

    def add(rule, want, note, scope="build"):
        rules.append(rule)
        expect.append(want)
        notes.append(note)
        where.append(scope)

    add({"type": "valid"}, True, "the recipe built in both kernels")

    volume = row.get("expected_volume")
    source = "closed form"
    if not volume:
        volume = row.get("occt_volume")
        source = "OCCT"
    if volume:
        add({"type": "volume", "min": volume * 1.005}, False,
            "%s volume is below the tight minimum" % source)
        add({"type": "volume", "min": volume * 0.995}, True,
            "%s volume is above the loose minimum" % source)
        add({"type": "volume", "max": volume * 1.005}, True,
            "%s volume is below the loose maximum" % source)
        add({"type": "volume", "max": volume * 0.995}, False,
            "%s volume is above the tight maximum" % source)
        add({"type": "volume", "min": volume * 1.05, "max": volume * 0.95},
            False, "the two volume bounds contradict each other")
        add({"type": "volume", "min": volume * 0.5, "max": volume * 1.5},
            True, "a very loose volume window")

    box = row.get("occt_bbox")
    if box and len(box) == 6:
        extents = [box[3] - box[0], box[4] - box[1], box[5] - box[2]]
        for axis, extent in zip(("x", "y", "z"), extents):
            add({"type": "size", "axis": axis, "min": extent * 0.98}, True,
                "OCCT %s extent is above the loose minimum" % axis)
            add({"type": "size", "axis": axis, "min": extent * 1.02}, False,
                "OCCT %s extent is below the tight minimum" % axis)
            add({"type": "size", "axis": axis, "max": extent * 1.02}, True,
                "OCCT %s extent is below the loose maximum" % axis)
            add({"type": "size", "axis": axis, "max": extent * 0.98}, False,
                "OCCT %s extent is above the tight maximum" % axis)
        largest = max(extents)
        add({"type": "size", "min": largest * 0.98}, True,
            "OCCT largest extent is above the loose bound")
        add({"type": "size", "max": largest * 0.98}, False,
            "OCCT largest extent is above the tight bound")
        add({"type": "size", "min": largest * 0.5, "max": largest * 1.5}, True,
            "a very loose size window")

    solids = row.get("occt_solids")
    if isinstance(solids, int):
        add({"type": "solids", "count": solids}, True,
            "OCCT found %d solid(s)" % solids)
        add({"type": "solids", "count": solids + 1}, False,
            "OCCT did not find %d solid(s)" % (solids + 1))
        add({"type": "solids", "min": solids + 1}, False,
            "OCCT found fewer than %d solid(s)" % (solids + 1))
        add({"type": "solids", "max": max(solids - 1, 0)}, False,
            "OCCT found more than %d solid(s)" % max(solids - 1, 0))
        add({"type": "solids", "min": solids}, True,
            "OCCT found at least %d solid(s)" % solids)

    tools = cut_cylinders(row["recipe"])
    if tools:
        diameters = [2.0 * tool["radius"] for tool in tools]
        bad = max(diameters) + 0.37
        while any(abs(bad - d) < 1e-6 for d in diameters):
            bad += 0.123

        def axis_distance(point, tool):
            start, direction = axis_point(tool)
            delta = [point[i] - start[i] for i in range(3)]
            along = sum(delta[i] * direction[i] for i in range(3))
            return math.sqrt(sum((delta[i] - along * direction[i]) ** 2
                                 for i in range(3)))

        for tool in tools[:3]:
            point, direction = axis_point(tool)
            diameter = 2.0 * tool["radius"]
            add({"type": "hole", "diameter": diameter, "at": point}, True,
                "the cut cylinder at (%g, %g, %g) makes this hole"
                % tuple(point))
            add({"type": "hole", "diameter": diameter,
                 "at": [point[i] + 2 * diameter * direction[i]
                        for i in range(3)]}, True,
                "the point is still on the same hole axis")
            normal = perpendicular(direction)
            binormal = [direction[1] * normal[2] - direction[2] * normal[1],
                        direction[2] * normal[0] - direction[0] * normal[2],
                        direction[0] * normal[1] - direction[1] * normal[0]]
            # Walk 10 diameters sideways, but not onto another hole's axis: a
            # grid of identical screw holes is only 10 diameters apart, and the
            # rule for the neighbouring hole would then pass for a good reason.
            others = [other for other in tools if other is not tool]
            probe = None
            for base in (normal, binormal):
                for sign in (1.0, -1.0):
                    candidate = [point[i] + sign * 10 * diameter * base[i]
                                 for i in range(3)]
                    if all(axis_distance(candidate, other) > diameter
                           for other in others):
                        probe = candidate
                        break
                if probe is not None:
                    break
            if probe is None:
                probe = [point[i] + 10 * diameter * normal[i]
                         for i in range(3)]
            add({"type": "hole", "diameter": diameter, "at": probe}, False,
                "the point is 10 diameters off the hole axis")
            add({"type": "hole", "diameter": bad, "at": point}, False,
                "no cut tool has diameter %.9g" % bad)
        add({"type": "hole", "diameter": diameters[0],
             "count": len(tools) + 50}, False,
            "there are only %d cut cylinders" % len(tools))
        add({"type": "hole", "diameter": bad}, False,
            "no hole has diameter %.9g" % bad)

    add({"type": "distance", "from": "__no_such_face__",
         "to": "__no_such_face__", "min": 0}, False,
        "an unknown face name must fail")
    return rules, expect, notes, where


def distance_rules(faces):
    rules, expect, notes, where = [], [], [], []
    if not faces:
        return rules, expect, notes, where

    def add(rule, want, note):
        rules.append(rule)
        expect.append(want)
        notes.append(note)
        where.append("distance")

    first = faces[0]
    add({"type": "distance", "from": first, "to": first, "min": 1e-3}, False,
        "a face has zero distance to itself, so 1e-3 must fail")
    add({"type": "distance", "from": first, "to": first, "min": 0}, True,
        "a face is zero away from itself")
    add({"type": "distance", "from": first, "to": first, "min": -1}, True,
        "a negative minimum is always met")
    add({"type": "distance", "from": first, "to": "__no_such_face__", "min": 0},
        False, "an unknown face name must fail")
    add({"type": "distance", "from": "__no_such_face__", "to": first, "min": 0},
        False, "an unknown face name must fail")
    add({"type": "distance", "from": first, "to": first, "min": 1e9}, False,
        "an absurd minimum must fail")
    if len(faces) > 1:
        second = faces[-1]
        add({"type": "distance", "from": first, "to": second, "min": 0}, True,
            "two faces are never a negative distance apart")
        add({"type": "distance", "from": first, "to": second, "min": 1e9}, False,
            "an absurd minimum must fail")
    return rules, expect, notes, where


def run_check(kern, recipe, rules, folder, timeout):
    os.makedirs(folder, exist_ok=True)
    src = os.path.join(folder, "recipe.json")
    rule_file = os.path.join(folder, "rules.json")
    with open(src, "w") as fh:
        json.dump(recipe, fh)
    with open(rule_file, "w") as fh:
        json.dump({"rules": rules}, fh)
    start = time.monotonic()
    try:
        proc = subprocess.run([kern, "check", src, "--rules", rule_file],
                              capture_output=True, text=True, errors="replace",
                              timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, None, time.monotonic() - start, "timeout"
    text = proc.stdout + proc.stderr
    if proc.returncode not in (0, 1):
        return None, text, time.monotonic() - start, "refused"
    failed = {int(m.group(1)) for m in FAIL.finditer(text)}
    return failed, text, time.monotonic() - start, None


def inspect_faces(kern, recipe, folder, timeout):
    os.makedirs(folder, exist_ok=True)
    src = os.path.join(folder, "recipe.json")
    with open(src, "w") as fh:
        json.dump(recipe, fh)
    try:
        proc = subprocess.run([kern, "inspect", src], capture_output=True,
                              text=True, errors="replace", timeout=timeout)
    except subprocess.TimeoutExpired:
        return None
    if proc.returncode != 0:
        return None
    names = []
    inside = False
    for line in (proc.stdout + proc.stderr).splitlines():
        if line.strip() == "faces:":
            inside = True
            continue
        if line.strip() == "history:":
            break
        if inside and line.strip():
            names.append(line.strip())
    return names


def verdicts(failed, expect, notes, where):
    wrong = []
    if failed is None:
        return wrong
    for index, (want, note, scope) in enumerate(zip(expect, notes, where), 1):
        passed = index not in failed
        if passed != want:
            wrong.append({"scope": scope, "rule": index, "expected": want,
                          "actual": passed, "note": note})
    return wrong


def save_finding(row, rules, wrong, text):
    os.makedirs(FINDINGS, exist_ok=True)
    name = "check_" + row["name"]
    kind = ("CHECK_FALSE_PASS" if any(not w["expected"] for w in wrong)
            else "CHECK_FALSE_FAIL")
    r = {"name": row["name"], "family": row["family"], "kind": kind,
         "wrong": wrong, "output": (text or "")[-6000:],
         "recipe": row["recipe"], "rules": rules}
    with open(os.path.join(FINDINGS, name + ".json"), "w") as fh:
        json.dump(r, fh, indent=1)
    with open(os.path.join(FINDINGS, name + ".md"), "w") as fh:
        fh.write("# %s (%s): %s\n\n" % (row["name"], row["family"], kind))
        fh.write("`kern check` was given rules whose verdict the reference "
                 "settles. These came back the wrong way:\n\n")
        for w in wrong:
            fh.write("- %s rule %d expected **%s**, got **%s**: %s\n"
                     % (w["scope"], w["rule"],
                        "pass" if w["expected"] else "fail",
                        "pass" if w["actual"] else "fail", w["note"]))
            fh.write("  `%s`\n" % json.dumps(rules[w["rule"] - 1]))
        fh.write("\n## kern output\n\n```\n%s\n```\n" % (text or "")[-6000:])
        fh.write("\n## recipe\n\n```json\n%s\n```\n"
                 % json.dumps(row["recipe"], indent=1))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--kern", required=True)
    ap.add_argument("--seed", type=int, default=60)
    ap.add_argument("--tag", default="_print")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--timeout", type=int, default=180)
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--distance-every", type=int, default=10,
                    help="run the inspect/distance fuzz on every Nth case; 0 stops it")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)
    source = os.path.join(RUNS, "parts_seed%d%s.jsonl" % (args.seed, args.tag))
    rows = []
    with open(source) as fh:
        for line in fh:
            try:
                r = json.loads(line)
            except ValueError:
                continue
            if r.get("class") == "OK" and r.get("occt_bbox") and r.get("occt_volume"):
                rows.append(r)
    rows.sort(key=lambda r: r["name"])
    if args.limit:
        rows = rows[:args.limit]
    log = os.path.join(RUNS, "checks_seed%d%s.jsonl" % (args.seed, args.tag))
    done = set()
    if os.path.exists(log):
        with open(log) as fh:
            for line in fh:
                try:
                    done.add(json.loads(line)["name"])
                except (ValueError, KeyError):
                    continue
    rows = [r for r in rows if r["name"] not in done]
    print("checking %d parts" % len(rows), flush=True)

    def one(row):
        rules, expect, notes, where = build_rules(row)
        folder = os.path.join(work, row["name"])
        failed, text, took, error = run_check(kern, row["recipe"], rules,
                                              folder, args.timeout)
        distance = None
        if args.distance_every and row["case"] % args.distance_every == 0:
            faces = inspect_faces(kern, row["recipe"],
                                  os.path.join(folder, "inspect"), args.timeout)
            drules, dexpect, dnotes, dwhere = distance_rules(faces or [])
            if drules:
                dfailed, dtext, dtook, derror = run_check(
                    kern, row["recipe"], drules,
                    os.path.join(folder, "distance"), args.timeout)
                distance = (drules, dexpect, dnotes, dwhere, dfailed, dtext,
                            derror)
                took += dtook
        return row, rules, expect, notes, where, failed, text, took, error, distance

    counts = {}
    with tempfile.TemporaryDirectory() as work, open(log, "a") as fh:
        with cf.ThreadPoolExecutor(max_workers=args.jobs) as pool:
            for (row, rules, expect, notes, where, failed, text, took, error,
                 distance) in pool.map(one, rows, chunksize=1):
                wrong = verdicts(failed, expect, notes, where)
                problems = ["%s rule %d expected %s, got %s: %s"
                            % (w["scope"], w["rule"],
                               "pass" if w["expected"] else "fail",
                               "pass" if w["actual"] else "fail", w["note"])
                            for w in wrong]
                all_rules = list(rules)
                all_text = text or ""
                if distance:
                    drules, dexpect, dnotes, dwhere, dfailed, dtext, derror = distance
                    if derror:
                        problems.append("distance check: " + derror)
                    else:
                        dwrong = verdicts(dfailed, dexpect, dnotes, dwhere)
                        for w in dwrong:
                            w["rule"] += len(all_rules)
                        wrong.extend(dwrong)
                        problems.extend(
                            "distance rule %d expected %s, got %s: %s"
                            % (w["rule"] - len(all_rules),
                               "pass" if w["expected"] else "fail",
                               "pass" if w["actual"] else "fail", w["note"])
                            for w in dwrong)
                    all_rules.extend(drules)
                    all_text += "\n--- distance ---\n" + (dtext or "")
                if error:
                    kind = "CHECK_HANG" if error == "timeout" else "CHECK_REFUSED"
                elif wrong:
                    kind = ("CHECK_FALSE_PASS"
                            if any(not w["expected"] for w in wrong)
                            else "CHECK_FALSE_FAIL")
                elif "distance check:" in " ".join(problems):
                    kind = "CHECK_REFUSED"
                else:
                    kind = "OK"
                out = {"name": row["name"], "family": row["family"],
                       "kind": kind, "problems": problems,
                       "seconds": round(took, 3), "rules": len(all_rules)}
                counts[kind] = counts.get(kind, 0) + 1
                fh.write(json.dumps(out) + "\n")
                fh.flush()
                if kind != "OK":
                    save_finding(row, all_rules, wrong, all_text)
                    print("%-16s %s %s" % (kind, row["name"],
                                           " | ".join(problems)[:220]),
                          flush=True)
                elif took > 30.0:
                    print("SLOW_CHECK       %s %.1f s" % (row["name"], took),
                          flush=True)
    print("TOTAL", counts)


if __name__ == "__main__":
    main()
