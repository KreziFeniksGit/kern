"""OpenCASCADE side of the reference checker. Runs INSIDE FreeCAD, never in plain Python:

    freecadcmd occt_side.py      (oracle.py does this for you)

Input:  env ORACLE_JOB = JSON file {"tasks": [...]}
Output: env ORACLE_OUT = JSON file with one result per task key.

freecadcmd exits with code 0 even when a script crashes, so the caller must trust
only the result file, never the exit code.
"""
import json
import math
import os
import random
import traceback

import FreeCAD
import Part

V = FreeCAD.Vector


def vec(a):
    return V(float(a[0]), float(a[1]), float(a[2]))


def xyz(v):
    return [v.x, v.y, v.z]


# ---------------------------------------------------------------- recipes

def pick(items, selectors, what):
    """Return the edges or faces that contain each selector point. Exactly one each."""
    chosen = []
    for sel in selectors:
        point = Part.Vertex(vec(sel["near"]))
        ranked = sorted((item.distToShape(point)[0], i) for i, item in enumerate(items))
        if not ranked or ranked[0][0] > 1e-6:
            raise ValueError("no %s at %s" % (what, sel["near"]))
        if len(ranked) > 1 and ranked[1][0] - ranked[0][0] < 1e-6:
            raise ValueError("%s selector %s matches more than one" % (what, sel["near"]))
        chosen.append(items[ranked[0][1]])
    return chosen


def closed_face(points):
    pts = [vec(p) for p in points]
    return Part.Face(Part.makePolygon(pts + [pts[0]]))


def apply_op(op, shapes):
    kind = op["op"]
    at = vec(op.get("at", [0, 0, 0]))
    axis = vec(op.get("dir", [0, 0, 1]))
    if kind == "box":
        return Part.makeBox(op["size"][0], op["size"][1], op["size"][2], at)
    if kind == "cylinder":
        return Part.makeCylinder(op["radius"], op["height"], at, axis)
    if kind == "sphere":
        return Part.makeSphere(op["radius"], at)
    if kind == "cone":
        return Part.makeCone(op["radius1"], op["radius2"], op["height"], at, axis)
    if kind == "torus":
        return Part.makeTorus(op["radius1"], op["radius2"], at, axis)
    if kind == "prism":
        return closed_face(op["polygon"]).extrude(vec(op["vector"]))
    if kind == "revolve":
        return closed_face(op["polygon"]).revolve(at, axis, op["angle_deg"])
    if kind in ("cut", "fuse", "common"):
        result = shapes[op["base"]]
        for name in op["tools"]:
            result = getattr(result, kind)(shapes[name])
        return result
    base = shapes[op["base"]]
    if kind == "fillet":
        return base.makeFillet(op["radius"], pick(base.Edges, op["edges"], "edge"))
    if kind == "chamfer":
        return base.makeChamfer(op["distance"], pick(base.Edges, op["edges"], "edge"))
    if kind == "shell":
        return base.makeThickness(pick(base.Faces, op["open_faces"], "face"), -op["thickness"], 1e-4)
    if kind == "to_splines":  # only used by the checker's self-test
        return base.toNurbs()
    if kind == "drop_face":  # only used by the checker's self-test
        gone = pick(base.Faces, op["faces"], "face")[0]
        return Part.Shell([f for f in base.Faces if not f.isSame(gone)])
    raise ValueError("unknown operation %r" % kind)


def build(recipe):
    """Return (shape, None) or (None, error)."""
    shapes = {}
    for op in recipe["ops"]:
        try:
            shape = apply_op(op, shapes)
            if op["op"] != "drop_face" and (shape.isNull() or not shape.isValid()):
                raise ValueError("OpenCASCADE produced an invalid shape")
        except Exception as ex:
            return None, {"op": op["id"], "line": op.get("line"), "message": str(ex)[:300]}
        shapes[op["id"]] = shape
    return shapes[recipe["result"]], None


# ---------------------------------------------------------------- measuring

def classify(shape, points):
    solids = shape.Solids
    return "".join(
        "1" if any(s.isInside(vec(p), 1e-7, False) for s in solids) else "0"
        for p in points)


def sample_points(shape, seed, count):
    """Points well away from the surface: random ones, plus pairs just off every face."""
    rng = random.Random(seed)
    box = shape.BoundBox
    diag = box.DiagonalLength
    clear = 1e-3 * diag
    skin = Part.Compound(shape.Faces)
    points = []

    def keep(p):
        if skin.distToShape(Part.Vertex(p))[0] > clear:
            points.append([round(p.x, 9), round(p.y, 9), round(p.z, 9)])

    pad = 0.05 * diag
    for _ in range(count):
        keep(V(rng.uniform(box.XMin - pad, box.XMax + pad),
               rng.uniform(box.YMin - pad, box.YMax + pad),
               rng.uniform(box.ZMin - pad, box.ZMax + pad)))
    for face in shape.Faces:
        u0, u1, v0, v1 = face.ParameterRange
        found = 0
        for _ in range(60):
            u, v = rng.uniform(u0, u1), rng.uniform(v0, v1)
            if not face.isPartOfDomain(u, v):
                continue
            p, n = face.valueAt(u, v), face.normalAt(u, v)
            keep(p + n * (2.5 * clear))
            keep(p - n * (2.5 * clear))
            found += 1
            if found == 5:
                break
    return points


def measure(shape):
    solids = shape.Solids
    out = {
        "solids": len(solids),
        "valid": bool(shape.isValid()),
        "free_faces": len(shape.Faces) - sum(len(s.Faces) for s in solids),
        "closed": bool(solids) and all(sh.isClosed() for sh in shape.Shells),
        "volume": sum(s.Volume for s in solids),
        "area": sum(f.Area for f in shape.Faces),
        "bop_ok": True,
        "surfaces": sorted({type(f.Surface).__name__ for f in shape.Faces}),
    }
    try:
        shape.check(True)
    except Exception as ex:
        out["bop_ok"] = False
        out["bop_message"] = str(ex)[:300]
    if shape.Faces:
        bb = shape.optimalBoundingBox(False, False)
        out["bbox"] = [bb.XMin, bb.YMin, bb.ZMin, bb.XMax, bb.YMax, bb.ZMax]
    volume = out["volume"]
    if solids and abs(volume) > 1e-12:
        com = V(0, 0, 0)
        for s in solids:
            com = com + s.CenterOfMass * s.Volume
        com = com * (1.0 / volume)
        total = [0.0] * 6  # xx yy zz xy xz yz, about the common centre of mass
        for s in solids:
            m, d, w = s.MatrixOfInertia, s.CenterOfMass - com, s.Volume
            total[0] += m.A11 + w * (d.y * d.y + d.z * d.z)
            total[1] += m.A22 + w * (d.x * d.x + d.z * d.z)
            total[2] += m.A33 + w * (d.x * d.x + d.y * d.y)
            total[3] += m.A12 - w * d.x * d.y
            total[4] += m.A13 - w * d.x * d.z
            total[5] += m.A23 - w * d.y * d.z
        out["com"] = xyz(com)
        out["inertia"] = total
    return out


# ---------------------------------------------------------------- math data

def clamped_knots(rng, n_poles, degree):
    inner = []
    while len(inner) < n_poles - degree - 1:
        k = round(rng.uniform(0.05, 0.95), 6)
        if all(abs(k - other) > 0.02 for other in inner):
            inner.append(k)
    inner.sort()
    mults = [1] * len(inner)
    if degree >= 3 and len(inner) >= 2 and rng.random() < 0.3:
        inner.pop(1)          # make the first inner knot a double knot
        mults.pop(1)
        mults[0] = 2
    return [0.0] + inner + [1.0], [degree + 1] + mults + [degree + 1]


def away_from(rng, knots):
    while True:
        t = round(rng.uniform(0.0, 1.0), 9)
        if all(abs(t - k) > 1e-3 for k in knots):
            return t


def rnd_point(rng):
    return [round(rng.uniform(-10, 10), 6) for _ in range(3)]


def curve_case(rng, index):
    degree = 1 + index % 5
    n = degree + 1 + rng.randint(0, 5)
    rational = index % 2 == 1
    poles = [rnd_point(rng) for _ in range(n)]
    weights = [round(rng.uniform(0.3, 3.0), 6) for _ in range(n)] if rational else None
    knots, mults = clamped_knots(rng, n, degree)
    curve = Part.BSplineCurve()
    args = [[vec(p) for p in poles], mults, knots, False, degree]
    if rational:
        args += [weights, False]
    curve.buildFromPolesMultsKnots(*args)
    samples = []
    for t in [0.0, 1.0] + [away_from(rng, knots) for _ in range(8)]:
        p, d1, d2 = curve.getD2(t)
        samples.append({"t": t, "point": xyz(p), "d1": xyz(d1), "d2": xyz(d2)})
    edge = curve.toShape()
    dense = [curve.value(i / 2000.0) for i in range(2001)]
    distances = []
    for _ in range(4):
        q = rnd_point(rng)
        d = Part.Vertex(vec(q)).distToShape(edge)[0]
        if d <= min((pt - vec(q)).Length for pt in dense) + 1e-9:
            distances.append({"point": q, "distance": d})
    return {"degree": degree, "knots": knots, "mults": mults, "poles": poles,
            "weights": weights, "samples": samples, "distances": distances}


def surface_case(rng, index):
    du, dv = 1 + rng.randint(0, 2), 1 + rng.randint(0, 2)
    nu, nv = du + 1 + rng.randint(0, 3), dv + 1 + rng.randint(0, 2)
    rational = index % 2 == 1
    poles = [[rnd_point(rng) for _ in range(nv)] for _ in range(nu)]
    weights = [[round(rng.uniform(0.3, 3.0), 6) for _ in range(nv)] for _ in range(nu)] if rational else None
    uknots, umults = clamped_knots(rng, nu, du)
    vknots, vmults = clamped_knots(rng, nv, dv)
    surf = Part.BSplineSurface()
    args = [[[vec(p) for p in row] for row in poles], umults, vmults, uknots, vknots, False, False, du, dv]
    if rational:
        args.append(weights)
    surf.buildFromPolesMultsKnots(*args)
    samples = []
    for _ in range(10):
        u, v = away_from(rng, uknots), away_from(rng, vknots)
        samples.append({"u": u, "v": v, "point": xyz(surf.value(u, v)),
                        "du": xyz(surf.getDN(u, v, 1, 0)), "dv": xyz(surf.getDN(u, v, 0, 1)),
                        "duv": xyz(surf.getDN(u, v, 1, 1))})
    return {"degree_u": du, "degree_v": dv, "knots_u": uknots, "mults_u": umults,
            "knots_v": vknots, "mults_v": vmults, "poles": poles, "weights": weights,
            "samples": samples}


# ---------------------------------------------------------------- tasks

def run_task(task):
    kind = task["type"]
    if kind == "version":
        return {"freecad": ".".join(FreeCAD.Version()[:3]), "occt": Part.OCC_VERSION}
    if kind == "math":
        rng = random.Random(task["seed"])
        return {"curves": [curve_case(rng, i) for i in range(task["curves"])],
                "surfaces": [surface_case(rng, i) for i in range(task["surfaces"])]}
    if kind == "build":
        shape, error = build(task["recipe"])
        if error:
            return {"status": "error", "error": error}
        out = {"status": "ok" if shape.Solids or task["recipe"].get("raw") else "empty"}
        out["values"] = measure(shape)
        if "sample_seed" in task and shape.Solids:
            out["points"] = sample_points(shape, task["sample_seed"], 150)
            out["inside"] = classify(shape, out["points"])
        if task.get("export") and out["status"] == "ok":
            shape.exportStep(task["export"])
        return out
    if kind == "measure":
        shape = Part.Shape()
        try:
            shape.read(task["step"])
        except Exception as ex:
            return {"status": "unreadable", "message": str(ex)[:300]}
        if shape.isNull() or not shape.Faces:
            return {"status": "unreadable", "message": "the file holds no faces"}
        return {"status": "ok", "values": measure(shape),
                "inside": classify(shape, task.get("points", []))}
    raise ValueError("unknown task " + kind)


def main():
    out_path = os.environ["ORACLE_OUT"]
    result = {}
    try:
        with open(os.environ["ORACLE_JOB"]) as fh:
            job = json.load(fh)
        for task in job["tasks"]:
            result[task["key"]] = run_task(task)
    except Exception:
        result = {"fatal": traceback.format_exc()}
    with open(out_path + ".part", "w") as fh:
        json.dump(result, fh)
    os.replace(out_path + ".part", out_path)


main()
