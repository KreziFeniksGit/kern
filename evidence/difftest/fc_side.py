"""FreeCAD side of the differential tester. Runs inside freecadcmd.

Reuses oracle/occt_side.py (apply_op, measure, sample_points, classify) without editing it,
and adds one thing: selectors written as {"auto": n, "seed": s} are resolved here, on the
OCCT shape, into ordinary {"near": [x, y, z]} points (edge midpoints, or a point inside a
planar face), so both kernels get the same concrete recipe.
"""
import json
import os
import random
import traceback

ORACLE = os.environ["DIFF_ORACLE_DIR"]
_src = open(os.path.join(ORACLE, "occt_side.py")).read()
_src = _src[: _src.rstrip().rfind("main()")]
exec(compile(_src, "occt_side.py", "exec"))  # noqa: S102  defines apply_op, measure, ...


def unique_points(items, point_of):
    pts = []
    for it in items:
        try:
            p = point_of(it)
        except Exception:
            continue
        if p is None:
            continue
        v = Part.Vertex(p)
        ranked = sorted(other.distToShape(v)[0] for other in items)
        if ranked[0] < 1e-7 and (len(ranked) < 2 or ranked[1] > 1e-4):
            pts.append([round(p.x, 9), round(p.y, 9), round(p.z, 9)])
    return pts


def edge_mid(e):
    a, b = e.ParameterRange
    return e.valueAt(0.5 * (a + b))


def face_point(f):
    if type(f.Surface).__name__ != "Plane":
        return None
    c = f.CenterOfMass
    if f.distToShape(Part.Vertex(c))[0] < 1e-7:
        return c
    u0, u1, v0, v1 = f.ParameterRange
    rng = random.Random(1)
    for _ in range(50):
        u, v = rng.uniform(u0, u1), rng.uniform(v0, v1)
        if f.isPartOfDomain(u, v):
            return f.valueAt(u, v)
    return None


def real_edges(shape):
    """Edges of the boundary: a periodic face's seam edge belongs to one face
    alone and is not a geometric edge of the solid."""
    out = []
    for edge in shape.Edges:
        if len(shape.ancestorsOfType(edge, Part.Face)) >= 2:
            out.append(edge)
    return out


def resolve(op, shapes):
    for key, items_of, point_of in (("edges", real_edges, edge_mid),
                                    ("open_faces", lambda s: s.Faces, face_point)):
        sel = op.get(key)
        if isinstance(sel, dict) and "auto" in sel:
            base = shapes[op["base"]]
            pts = unique_points(items_of(base), point_of)
            if not pts:
                raise ValueError("no selectable %s" % key)
            rng = random.Random(sel["seed"])
            n = min(sel["auto"], len(pts))
            op[key] = [{"near": p} for p in rng.sample(pts, n)]


def _apply_copies(base, copies, mode):
    result = base
    for copy in copies:
        if mode == "fuse":
            result = result.fuse(copy)
        else:
            result = result.cut(copy)
    return result


def apply_recipe_op(op, shapes):
    """Extra operations that the shared oracle apply_op does not define."""
    kind = op["op"]
    if kind == "linear":
        base = shapes[op["base"]]
        tool = shapes[op["tool"]]
        step = vec(op["step"])
        copies = []
        for i in range(int(op["count"])):
            copy = tool.copy()
            copy.translate(V(step.x * i, step.y * i, step.z * i))
            copies.append(copy)
        return _apply_copies(base, copies, op.get("mode", "cut"))
    if kind == "polar":
        base = shapes[op["base"]]
        tool = shapes[op["tool"]]
        count = int(op["count"])
        angle = float(op.get("angle_deg", 360.0))
        full = abs(abs(angle) - 360.0) < 1e-9
        divisor = count if full else max(count - 1, 1)
        step = angle / divisor
        origin = vec(op.get("at", [0, 0, 0]))
        axis = vec(op.get("dir", [0, 0, 1]))
        axis.normalize()
        copies = []
        for i in range(count):
            copy = tool.copy()
            copy.rotate(origin, axis, step * i)
            copies.append(copy)
        return _apply_copies(base, copies, op.get("mode", "cut"))
    if kind == "mirror":
        base = shapes[op["base"]]
        origin = vec(op.get("at", [0, 0, 0]))
        normal = vec(op["normal"])
        normal.normalize()
        if op.get("tool") is None:
            return base.copy().mirror(origin, normal)
        tool = shapes[op["tool"]]
        reflected = tool.copy().mirror(origin, normal)
        return _apply_copies(base, [tool, reflected], op.get("mode", "cut"))
    if kind == "scale":
        base = shapes[op["base"]]
        factor = float(op["factor"])
        at = vec(op.get("at", [0, 0, 0]))
        scaled = base.copy()
        scaled.translate(V(-at.x, -at.y, -at.z))
        scaled.scale(factor)
        scaled.translate(at)
        return scaled
    if kind == "import":
        shape = Part.Shape()
        shape.read(op["path"])
        if shape.isNull() or not shape.Faces:
            raise ValueError("could not read a shape from %s" % op["path"])
        return shape
    if kind == "shell":
        base = shapes[op["base"]]
        out = apply_op(op, shapes)
        # FreeCAD's makeThickness silently returns the input shape when
        # OpenCASCADE's offset fails (for example a wall thicker than a
        # fillet radius on the profile).  That is not a reference answer.
        if (abs(out.Volume - base.Volume)
                <= 1e-9 * max(1.0, abs(base.Volume))
                and len(out.Faces) == len(base.Faces)):
            raise ValueError("OpenCASCADE makeThickness returned the input unchanged")
        return out
    return apply_op(op, shapes)


def build_resolving(recipe):
    shapes = {}
    for op in recipe["ops"]:
        try:
            resolve(op, shapes)
            shape = apply_recipe_op(op, shapes)
            if shape.isNull() or not shape.isValid():
                raise ValueError("OpenCASCADE produced an invalid shape")
        except Exception as ex:
            return None, {"op": op["id"], "message": str(ex)[:300]}
        shapes[op["id"]] = shape
    return shapes[recipe["result"]], None


def run(task):
    if task["type"] == "build":
        rec = task["recipe"]
        shape, err = build_resolving(rec)
        out = {"recipe": rec}
        if err:
            out.update(status="error", error=err)
            return out
        if not shape.Solids:
            out["status"] = "empty"
            return out
        out["status"] = "ok"
        out["direct"] = measure(shape)
        out["points"] = sample_points(shape, 1, 120)
        out["inside"] = classify(shape, out["points"])
        shape.exportStep(task["export"])
        return out
    if task["type"] == "measure":
        shape = Part.Shape()
        try:
            shape.read(task["step"])
        except Exception as ex:
            return {"status": "unreadable", "message": str(ex)[:300]}
        if shape.isNull() or not shape.Faces:
            return {"status": "unreadable", "message": "no faces"}
        return {"status": "ok", "values": measure(shape), "inside": classify(shape, task.get("points", []))}
    raise ValueError(task["type"])


def fc_main():
    result = {}
    try:
        with open(os.environ["ORACLE_JOB"]) as fh:
            job = json.load(fh)
        for task in job["tasks"]:
            try:
                result[task["key"]] = run(task)
            except Exception:
                result[task["key"]] = {"status": "error", "error": {"message": traceback.format_exc()[-300:]}}
    except Exception:
        result = {"fatal": traceback.format_exc()}
    out = os.environ["ORACLE_OUT"]
    with open(out + ".part", "w") as fh:
        json.dump(result, fh)
    os.replace(out + ".part", out)


fc_main()
