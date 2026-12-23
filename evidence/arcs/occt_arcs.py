"""OCCT side of the arc-profile check. Runs inside FreeCAD (freecadcmd), never plain Python.

Input:  env ARCS_JOB = JSON {"cases": [{"name", "recipe", "step"}]}
Output: env ARCS_OUT = JSON {name: {...numbers for OCCT and for kern's STEP...}}

The reference is built the way OCCT users build it: Part.Arc through three points,
Part.LineSegment, a wire, a face, then extrude or revolve, then the booleans.
"""
import json
import os
import random
import traceback

import FreeCAD
import Part

V = FreeCAD.Vector


def vec(a):
    return V(float(a[0]), float(a[1]), float(a[2]))


def profile_face(polygon):
    corners, through, leading = [], [], None
    for entry in polygon:
        if isinstance(entry, dict):
            if through:
                through[-1] = entry["arc_through"]
            else:
                leading = entry["arc_through"]
        else:
            corners.append(entry)
            through.append(None)
    if leading is not None:
        through[-1] = leading
    edges = []
    n = len(corners)
    for i in range(n):
        a, b = vec(corners[i]), vec(corners[(i + 1) % n])
        if through[i] is None:
            edges.append(Part.LineSegment(a, b).toShape())
        else:
            edges.append(Part.Arc(a, vec(through[i]), b).toShape())
    return Part.Face(Part.Wire(edges))


def build(recipe):
    shapes = {}
    for op in recipe["ops"]:
        kind = op["op"]
        at = vec(op.get("at", [0, 0, 0]))
        axis = vec(op.get("dir", [0, 0, 1]))
        if kind == "prism":
            s = profile_face(op["polygon"]).extrude(vec(op["vector"]))
        elif kind == "revolve":
            s = profile_face(op["polygon"]).revolve(at, axis, op["angle_deg"])
        elif kind == "cylinder":
            s = Part.makeCylinder(op["radius"], op["height"], at, axis)
        elif kind == "box":
            s = Part.makeBox(op["size"][0], op["size"][1], op["size"][2], at)
        elif kind in ("cut", "fuse", "common"):
            s = shapes[op["base"]]
            for t in op["tools"]:
                s = getattr(s, kind)(shapes[t])
        else:
            raise ValueError(kind)
        shapes[op["id"]] = s
    return shapes[recipe.get("result", recipe["ops"][-1]["id"])]


def numbers(shape):
    solids = shape.Solids
    vol = sum(s.Volume for s in solids)
    com = V(0, 0, 0)
    for s in solids:
        com = com + s.CenterOfMass * s.Volume
    com = com * (1.0 / vol) if vol else com
    bb = shape.optimalBoundingBox(True, False)
    kinds = sorted(set(type(f.Surface).__name__ for f in shape.Faces))
    return {
        "valid": shape.isValid(),
        "solids": len(solids),
        "volume": vol,
        "area": shape.Area,
        "com": [com.x, com.y, com.z],
        "bbox": [bb.XMin, bb.YMin, bb.ZMin, bb.XMax, bb.YMax, bb.ZMax],
        "surfaces": kinds,
    }


def inside_mismatch(ref, got, seed=1, count=300):
    rng = random.Random(seed)
    bb = ref.BoundBox
    bad = 0
    for _ in range(count):
        p = V(rng.uniform(bb.XMin, bb.XMax), rng.uniform(bb.YMin, bb.YMax), rng.uniform(bb.ZMin, bb.ZMax))
        if ref.distToShape(Part.Vertex(p))[0] < 1e-4 * bb.DiagonalLength:
            pass
        a = any(s.isInside(p, 1e-7, False) for s in ref.Solids)
        b = any(s.isInside(p, 1e-7, False) for s in got.Solids)
        if a != b:
            # Ignore points on the skin.
            if ref.Shells[0].distToShape(Part.Vertex(p))[0] > 1e-5 * bb.DiagonalLength:
                bad += 1
    return bad


def main():
    with open(os.environ["ARCS_JOB"]) as fh:
        job = json.load(fh)
    out = {}
    for case in job["cases"]:
        name = case["name"]
        try:
            ref = build(case["recipe"])
            entry = {"occt": numbers(ref)}
            if case.get("step") and os.path.exists(case["step"]):
                got = Part.read(case["step"])
                entry["kern"] = numbers(got)
                entry["inside_mismatch"] = inside_mismatch(ref, got)
            out[name] = entry
        except Exception:
            out[name] = {"error": traceback.format_exc()[-1500:]}
    with open(os.environ["ARCS_OUT"], "w") as fh:
        json.dump(out, fh)


try:
    main()
except Exception:
    with open(os.environ["ARCS_OUT"], "w") as fh:
        json.dump({"fatal": traceback.format_exc()}, fh)
