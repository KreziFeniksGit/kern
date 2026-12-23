"""Check prism and revolve profiles with arcs against OpenCASCADE.

    python evidence/arcs/check_arcs.py target/release/kern.exe

For every case: kern builds the recipe and writes STEP; FreeCAD (OCCT 7.8.1)
builds the same profile with Part.Arc / Part.LineSegment and reads kern's STEP
back. Volume, area, centre of mass, bounding box, validity, solid count,
surface types and inside/outside of random points are compared. Cases that
must be refused are checked for exit code 1 and the error code.
"""
import glob
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
def find_freecad():
    """FREECADCMD, then PATH, then the usual Windows and macOS installs."""
    found = [os.environ.get("FREECADCMD")]
    found += sorted(glob.glob(r"C:\Program Files\FreeCAD*\bin\freecadcmd.exe"), reverse=True)
    found += [shutil.which("freecadcmd"), shutil.which("FreeCADCmd"),
              "/Applications/FreeCAD.app/Contents/Resources/bin/freecadcmd"]
    for path in found:
        if path and os.path.isfile(path):
            return path
    sys.exit("FreeCAD not found: set FREECADCMD or put freecadcmd on PATH")


FREECAD = find_freecad()

S45 = math.sqrt(0.5)


def A(p):
    return {"arc_through": p}


def prism(polygon, vector):
    return {"ops": [{"id": "p", "line": 1, "op": "prism", "vector": vector, "polygon": polygon}], "result": "p"}


def revolve(polygon, at=(0, 0, 0), axis=(0, 0, 1)):
    return {"ops": [{"id": "r", "line": 1, "op": "revolve", "angle_deg": 360, "polygon": polygon,
                     "at": list(at), "dir": list(axis)}], "result": "r"}


def with_cut(recipe, radius, at, axis, height):
    ops = list(recipe["ops"])
    base = recipe["result"]
    ops.append({"id": "hole", "line": 2, "op": "cylinder", "radius": radius, "height": height,
                "at": at, "dir": axis})
    ops.append({"id": "cut", "line": 3, "op": "cut", "base": base, "tools": ["hole"]})
    return {"ops": ops, "result": "cut"}


SLOT = [[0, 0, 0], [20, 0, 0], A([25, 5, 0]), [20, 10, 0], [0, 10, 0], A([-5, 5, 0])]
D_SHAPE = [[-5, 0, 0], [5, 0, 0], A([0, 5, 0])]
R = 3.0
ROUNDED = [[3, 0, 0], [27, 0, 0], A([27 + R * S45, 3 - R * S45, 0]), [30, 3, 0], [30, 17, 0],
           A([27 + R * S45, 17 + R * S45, 0]), [27, 20, 0], [3, 20, 0], A([3 - R * S45, 17 + R * S45, 0]),
           [0, 17, 0], [0, 3, 0], A([3 - R * S45, 3 - R * S45, 0])]
CONCAVE = [[0, 0, 0], [20, 0, 0], [20, 10, 0], A([10, 6, 0]), [0, 10, 0]]
CIRCLE = [[-5, 0, 0], A([0, -5, 0]), [5, 0, 0], A([0, 5, 0])]
MAJOR_ARC = [[-2, 0, 0], [2, 0, 0], [2, 3, 0], A([0, 5 + math.sqrt(8), 0]), [-2, 3, 0]]
# The slot drawn clockwise in the XZ plane, extruded along -Y.
SLOT_XZ = [[0, 0, 10], [20, 0, 10], A([25, 0, 5]), [20, 0, 0], [0, 0, 0], A([-5, 0, 5])]

GROOVE = [[5, 0, 0], [10, 0, 0], [10, 0, 3], A([8, 0, 5]), [10, 0, 7], [10, 0, 10], [5, 0, 10]]
BEAD = [[5, 0, 0], [10, 0, 0], A([15, 0, 5]), [10, 0, 10], [5, 0, 10]]
# A shallow bulge: its circle reaches past the axis (a spindle torus), not built yet.
BARREL = [[5, 0, 0], [10, 0, 0], A([12, 0, 5]), [10, 0, 10], [5, 0, 10]]
BALL = [[0, 0, -5], A([5, 0, 0]), [0, 0, 5]]
DOME = [[0, 0, 0], [5, 0, 0], A([5 * S45, 0, 5 * S45]), [0, 0, 5]]
CAPSULE = [[0, 0, 0], [5, 0, 0], [5, 0, 10], A([5 * S45, 0, 10 + 5 * S45]), [0, 0, 15]]
TORUS = [[8, 0, 0], A([10, 0, -2]), [12, 0, 0], A([10, 0, 2])]
INNER_BOWL = [[0, 0, 0], [6, 0, 0], [6, 0, 8], [5, 0, 8], A([5 * S45, 0, 8 - 5 * S45]), [0, 0, 3]]
# Tilted axis: the groove profile about an axis along X through (0, 0, 1).
GROOVE_X = [[0, 5, 1], [0, 10, 1], [3, 10, 1], A([5, 8, 1]), [7, 10, 1], [10, 10, 1], [10, 5, 1]]

# Closed-form volumes (numerical quadrature of the exact region) where OCCT's own
# mass properties of its boolean are less accurate than 1e-6 (checked by hand:
# kern matches these to 1e-9; OCCT is 2e-5 off on d_cut_side).
TRUTH = {"d_cut_side": 102.18069875357875, "concave_cut": 794.1498270616881}

CASES = [
    ("slot", prism(SLOT, [0, 0, 4]), None),
    ("d_shape", prism(D_SHAPE, [0, 0, 3]), None),
    ("rounded_rect", prism(ROUNDED, [0, 0, 5]), None),
    ("concave", prism(CONCAVE, [0, 0, 6]), None),
    ("circle", prism(CIRCLE, [0, 0, 7]), None),
    ("major_arc", prism(MAJOR_ARC, [0, 0, 2]), None),
    ("slot_xz_cw", prism(SLOT_XZ, [0, -6, 0]), None),
    ("slot_down", prism(SLOT, [0, 0, -4]), None),
    ("slot_cut", with_cut(prism(SLOT, [0, 0, 4]), 2.5, [21, 5, -1], [0, 0, 1], 6), None),
    ("rounded_cut", with_cut(prism(ROUNDED, [0, 0, 5]), 4, [15, 10, -1], [0, 0, 1], 7), None),
    ("concave_cut", with_cut(prism(CONCAVE, [0, 0, 6]), 2, [10, -1, 3], [0, 1, 0], 12), None),
    ("d_cut_side", with_cut(prism(D_SHAPE, [0, 0, 3]), 1, [0, -1, 1.5], [0, 1, 0], 8), None),
    ("groove", revolve(GROOVE), None),
    ("bead", revolve(BEAD), None),
    ("ball", revolve(BALL), None),
    ("dome", revolve(DOME), None),
    ("capsule", revolve(CAPSULE), None),
    ("torus", revolve(TORUS), None),
    ("inner_bowl", revolve(INNER_BOWL), None),
    ("groove_x_axis", revolve(GROOVE_X, at=(0, 0, 1), axis=(1, 0, 0)), None),
    ("groove_bore", with_cut(revolve(GROOVE), 6, [0, 0, -1], [0, 0, 1], 12), None),
    ("groove_box", {"ops": revolve(GROOVE)["ops"] + [
        {"id": "b", "line": 2, "op": "box", "size": [30, 30, 30], "at": [-15, -15, 6]},
        {"id": "cut", "line": 3, "op": "cut", "base": "r", "tools": ["b"]}], "result": "cut"}, None),
    ("ball_cut", with_cut(revolve(BALL), 1, [2, 0, -6], [0, 0, 1], 12), None),
    ("ball_pocket", with_cut(revolve(BALL), 1, [2, 0, 1], [0, 0, 1], 12), None),
    ("slot_side_cut", with_cut(prism(SLOT, [0, 0, 4]), 1, [10, -1, 2], [0, 1, 0], 12), None),
    # Refusals.
    ("bowtie", prism([[0, 0, 0], [10, 10, 0], [10, 0, 0], A([12, 5, 0]), [0, 10, 0]], [0, 0, 1]), "BAD_INPUT"),
    ("arc_on_line", prism([[0, 0, 0], [10, 0, 0], A([15, 0, 0]), [20, 0, 0], [10, 5, 0]], [0, 0, 1]), "BAD_INPUT"),
    ("arc_hits_edge", prism([[0, 0, 0], [10, 0, 0], [10, 2, 0], A([5, -3, 0]), [0, 2, 0]], [0, 0, 1]), "BAD_INPUT"),
    ("slanted", prism(SLOT, [1, 0, 4]), "NOT_IMPLEMENTED"),
    ("two_arcs_in_row", prism([[0, 0, 0], A([1, 1, 0]), A([2, 1, 0]), [3, 0, 0], [1, -2, 0]], [0, 0, 1]), "BAD_INPUT"),
    ("crosses_axis", revolve([[0, 0, -2], [4, 0, -2], [4, 0, 2], [0, 0, 2], A([-1, 0, 0])]), "BAD_INPUT"),
    ("barrel", revolve(BARREL), "NOT_IMPLEMENTED"),
    # Later cuts the boolean does not build yet: they must fail with an error,
    # never return a shape. (A cylinder tangent to a sphere, a plane tangent to
    # a torus, a torus kept between several latitude circles, a hemisphere's
    # sphere/plane pair with an off-axis hole.)
    ("capsule_cut", with_cut(revolve(CAPSULE), 1, [0, 0, -1], [0, 0, 1], 20), "REFUSED"),
    ("bead_cut_axial", with_cut(revolve(BEAD), 1, [7.5, 0, -1], [0, 0, 1], 12), "REFUSED"),
    ("groove_cut", with_cut(revolve(GROOVE), 8.5, [0, 0, -1], [0, 0, 1], 12), "REFUSED"),
    ("dome_cut", with_cut(revolve(DOME), 1, [2, 0, -1], [0, 0, 1], 10), "REFUSED"),
    ("off_axis_circle", revolve([[1, 0, 2], [6, 0, 2], [6, 0, -2], [1, 0, -2], A([3, 0, 0])]),
     "NOT_IMPLEMENTED"),
]


def run_kern(kern, recipe, folder, name):
    path = os.path.join(folder, name + ".json")
    step = os.path.join(folder, name + ".step")
    with open(path, "w") as fh:
        json.dump(recipe, fh)
    proc = subprocess.run([kern, "run", path, "--out", step], capture_output=True, text=True, timeout=300)
    return proc.returncode, (proc.stdout + proc.stderr).strip(), step


def close(a, b, tol):
    return abs(a - b) <= tol


def main():
    kern = os.path.abspath(sys.argv[1])
    folder = tempfile.mkdtemp(prefix="arcs-")
    cases, outcome = [], {}
    for name, recipe, refusal in CASES:
        code, text, step = run_kern(kern, recipe, folder, name)
        outcome[name] = (code, text)
        if refusal is None:
            cases.append({"name": name, "recipe": recipe, "step": step if code == 0 else None})
    job, out = os.path.join(folder, "job.json"), os.path.join(folder, "out.json")
    with open(job, "w") as fh:
        json.dump({"cases": cases}, fh)
    env = dict(os.environ, ARCS_JOB=job, ARCS_OUT=out)
    subprocess.run([FREECAD, os.path.join(HERE, "occt_arcs.py")], env=env, cwd=folder,
                   capture_output=True, text=True, timeout=1800)
    with open(out) as fh:
        result = json.load(fh)
    if "fatal" in result:
        print(result["fatal"])
        return 2
    failures = 0
    for name, recipe, refusal in CASES:
        code, text = outcome[name]
        if refusal is not None:
            ok = code == 1 and '"ok":false' in text and (refusal == "REFUSED" or ('"%s"' % refusal) in text)
            print("%-16s %s  %s" % (name, "PASS" if ok else "FAIL", text[:220]))
            failures += not ok
            continue
        entry = result.get(name, {})
        if code != 0:
            print("%-16s FAIL  kern refused: %s" % (name, text[:300]))
            failures += 1
            continue
        if "error" in entry:
            print("%-16s FAIL  %s" % (name, entry["error"][-400:]))
            failures += 1
            continue
        o, k = entry["occt"], entry["kern"]
        diag = math.dist(o["bbox"][:3], o["bbox"][3:])
        problems = []
        if not k["valid"]:
            problems.append("kern STEP not valid in OCCT")
        if k["solids"] != o["solids"]:
            problems.append("solids %d vs %d" % (k["solids"], o["solids"]))
        if name in TRUTH:
            # OCCT's numbers are only a loose reference here.
            if not close(k["volume"], TRUTH[name], 1e-8 * TRUTH[name]):
                problems.append("volume %.9g vs closed form %.9g" % (k["volume"], TRUTH[name]))
            for key, rel in (("volume", 1e-4), ("area", 1e-4)):
                if not close(k[key], o[key], rel * o[key]):
                    problems.append("%s %.9g vs OCCT %.9g" % (key, k[key], o[key]))
            if math.dist(k["com"], o["com"]) > 1e-4 * diag:
                problems.append("com %s vs %s" % (k["com"], o["com"]))
        else:
            if not close(k["volume"], o["volume"], 1e-6 * o["volume"]):
                problems.append("volume %.9g vs %.9g" % (k["volume"], o["volume"]))
            if not close(k["area"], o["area"], 1e-6 * o["area"]):
                problems.append("area %.9g vs %.9g" % (k["area"], o["area"]))
            if math.dist(k["com"], o["com"]) > 1e-6 * diag:
                problems.append("com %s vs %s" % (k["com"], o["com"]))
        if max(abs(a - b) for a, b in zip(k["bbox"], o["bbox"])) > 1e-3 * diag:
            problems.append("bbox %s vs %s" % (k["bbox"], o["bbox"]))
        if any(s.startswith("BSpline") for s in k["surfaces"]):
            problems.append("spline surfaces %s" % k["surfaces"])
        if entry["inside_mismatch"]:
            problems.append("%d inside/outside points differ" % entry["inside_mismatch"])
        status = "PASS" if not problems else "FAIL"
        failures += bool(problems)
        print("%-16s %s  V=%.6f A=%.6f %s %s" % (name, status, k["volume"], k["area"],
                                                  ",".join(k["surfaces"]), "; ".join(problems)))
    print("%d case(s), %d failure(s)" % (len(CASES), failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
