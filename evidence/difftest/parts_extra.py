"""Families nobody covered yet: scale, degenerate input, placement, patterns, revolve/sweep.

`make_part(rng, groups)` picks one of the named groups and then one family in it.
`parts.make_part` only calls this module when a group list is given, so every
existing seed keeps its exact case stream and stays resumable.

The recipe language has no transform, sweep or loft operation. A part is placed
by its `at`/`dir` and by polygon coordinates, so:

- placement is tested by rotating or mirroring a whole recipe into the world
  frame (a box becomes a prism, since a turned box is an oblique extrusion) and
  by building a plate and its bosses directly on an arbitrary orthonormal
  frame;
- a sweep along a line is a `prism`; a sweep along an arc and a loft cannot be
  written in this language at all, so they are not tested here.

Expected volumes are closed forms wherever one is cheap; the rest leave OCCT as
the reference, exactly like `feature_after_boolean`.
"""
import copy
import math

import parts

TAU = 2.0 * math.pi


# ---------------------------------------------------------------- vectors

def vadd(a, b):
    return [a[0] + b[0], a[1] + b[1], a[2] + b[2]]


def vsub(a, b):
    return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]


def vmul(a, k):
    return [a[0] * k, a[1] * k, a[2] * k]


def vdot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def vcross(a, b):
    return [a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0]]


def vnorm(a):
    return math.sqrt(vdot(a, a))


def vunit(a):
    n = vnorm(a)
    return [c / n for c in a]


def mat_vec(m, v):
    return [m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2]]


def mat_mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)]
            for i in range(3)]


def det(m):
    return (m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]))


def rotation(axis, degrees):
    """Rodrigues rotation about `axis` (any nonzero vector)."""
    x, y, z = vunit(axis)
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    C = 1.0 - c
    return [[c + x * x * C, x * y * C - z * s, x * z * C + y * s],
            [y * x * C + z * s, c + y * y * C, y * z * C - x * s],
            [z * x * C - y * s, z * y * C + x * s, c + z * z * C]]


def reflection(normal):
    """Householder reflection in the plane through the origin with `normal`."""
    x, y, z = vunit(normal)
    return [[1 - 2 * x * x, -2 * x * y, -2 * x * z],
            [-2 * x * y, 1 - 2 * y * y, -2 * y * z],
            [-2 * x * z, -2 * y * z, 1 - 2 * z * z]]


def frame(rng):
    """A random right-handed orthonormal frame `(u, v, n)`."""
    while True:
        n = [rng.uniform(-1, 1) for _ in range(3)]
        if 0.2 < vnorm(n) < 1.0:
            break
    n = vunit(n)
    helper = [0.0, 0.0, 1.0] if abs(n[2]) < 0.9 else [1.0, 0.0, 0.0]
    u = vunit(vcross(helper, n))
    v = vcross(n, u)
    return u, v, n


# ---------------------------------------------------------------- polygons

def _polygon_pairs(entries):
    """`[(corner, arc leaving that corner), ...]`; a leading arc closes the loop."""
    pairs = []
    leading = None
    for entry in entries:
        if isinstance(entry, dict):
            if pairs:
                pairs[-1] = (pairs[-1][0], entry["arc_through"])
            else:
                leading = entry["arc_through"]
        else:
            pairs.append((list(entry), None))
    if leading is not None and pairs:
        pairs[-1] = (pairs[-1][0], leading)
    return pairs


def _pairs_entries(pairs):
    entries = []
    for corner, arc in pairs:
        entries.append(corner)
        if arc is not None:
            entries.append({"arc_through": arc})
    return entries


def _reversed_pairs(pairs):
    """The same loop walked the other way, with every arc kept on its segment."""
    n = len(pairs)
    return [(pairs[(n - j) % n][0], pairs[(n - 1 - j) % n][1]) for j in range(n)]


def map_polygon(points, fn, reverse):
    pairs = _polygon_pairs(points)
    pairs = [(fn(corner), fn(arc) if arc is not None else None)
             for corner, arc in pairs]
    if reverse:
        pairs = _reversed_pairs(pairs)
    return _pairs_entries(pairs)


# ---------------------------------------------------------------- transform

def transform_recipe(recipe, matrix, offset=(0.0, 0.0, 0.0)):
    """The same solid after a rotation or reflection plus a translation.

    A box becomes a prism: a turned box is the extrusion of its turned base
    rectangle along its turned height. A reflected polygon is walked the other
    way (and a reflected revolve turns the other way) so the solid keeps its
    outward side. Volumes do not change under an isometry, so a closed form
    stays the closed form.
    """

    def point(p):
        return vadd(mat_vec(matrix, p), list(offset))

    def direction(p):
        return mat_vec(matrix, p)

    flip = det(matrix) < 0
    ops = []
    for op in copy.deepcopy(recipe["ops"]):
        kind = op["op"]
        if kind == "box":
            size = op["size"]
            at = op.get("at", [0, 0, 0])
            corners = [[at[0], at[1], at[2]],
                       [at[0] + size[0], at[1], at[2]],
                       [at[0] + size[0], at[1] + size[1], at[2]],
                       [at[0], at[1] + size[1], at[2]]]
            polygon = [point(c) for c in corners]
            if flip:
                polygon.reverse()
            op = {"id": op["id"], "line": op.get("line"), "op": "prism",
                  "polygon": polygon, "vector": direction([0, 0, size[2]])}
        elif kind in ("cylinder", "cone", "torus"):
            op["at"] = point(op.get("at", [0, 0, 0]))
            op["dir"] = vunit(direction(op.get("dir", [0, 0, 1])))
        elif kind == "sphere":
            op["at"] = point(op.get("at", [0, 0, 0]))
        elif kind == "prism":
            op["polygon"] = map_polygon(op["polygon"], point, flip)
            op["vector"] = direction(op["vector"])
        elif kind == "revolve":
            op["polygon"] = map_polygon(op["polygon"], point, flip)
            op["at"] = point(op.get("at", [0, 0, 0]))
            op["dir"] = vunit(direction(op.get("dir", [0, 0, 1])))
            if flip:
                op["angle_deg"] = -op["angle_deg"]
        elif kind in ("fillet", "chamfer"):
            op["edges"] = [sel if "near" not in sel else {"near": point(sel["near"])}
                           for sel in op["edges"]]
        elif kind == "shell":
            op["open_faces"] = [
                sel if "near" not in sel else {"near": point(sel["near"])}
                for sel in op["open_faces"]]
        ops.append(op)
    return {"ops": ops, "result": recipe["result"]}


def scaled_recipe(recipe, factor):
    """The same solid at `factor` times every length; angles and ids stay."""

    def scale_point(p):
        return [c * factor for c in p]

    ops = []
    for op in copy.deepcopy(recipe["ops"]):
        kind = op["op"]
        if kind == "box":
            op["size"] = scale_point(op["size"])
            op["at"] = scale_point(op.get("at", [0, 0, 0]))
        elif kind in ("cylinder", "cone", "torus"):
            op["radius" if kind == "cylinder" else "radius1"] *= factor
            if kind == "cylinder":
                op["height"] *= factor
            elif kind == "cone":
                op["radius2"] *= factor
                op["height"] *= factor
            else:
                op["radius2"] *= factor
            op["at"] = scale_point(op.get("at", [0, 0, 0]))
        elif kind == "sphere":
            op["radius"] *= factor
            op["at"] = scale_point(op.get("at", [0, 0, 0]))
        elif kind == "prism":
            op["polygon"] = map_polygon(op["polygon"], scale_point, False)
            op["vector"] = scale_point(op["vector"])
        elif kind == "revolve":
            op["polygon"] = map_polygon(op["polygon"], scale_point, False)
            op["at"] = scale_point(op.get("at", [0, 0, 0]))
        elif kind == "fillet":
            op["radius"] *= factor
            op["edges"] = [sel if "near" not in sel else {"near": scale_point(sel["near"])}
                           for sel in op["edges"]]
        elif kind == "chamfer":
            op["distance"] *= factor
            op["edges"] = [sel if "near" not in sel else {"near": scale_point(sel["near"])}
                           for sel in op["edges"]]
        elif kind == "shell":
            op["thickness"] *= factor
            op["open_faces"] = [
                sel if "near" not in sel else {"near": scale_point(sel["near"])}
                for sel in op["open_faces"]]
        ops.append(op)
    return {"ops": ops, "result": recipe["result"]}


def rename(recipe, suffix):
    """A copy of a recipe with fresh ids, for putting two copies in one recipe."""
    new = copy.deepcopy(recipe)
    for op in new["ops"]:
        op["id"] = op["id"] + suffix
        for key in ("base",):
            if key in op:
                op[key] = op[key] + suffix
        for key in ("tools",):
            if key in op:
                op[key] = [tool + suffix for tool in op[key]]
    new["result"] = new["result"] + suffix
    return new


# ---------------------------------------------------------------- scale

SCALE_BASES = [
    (parts.plate_holes, 30),
    (parts.plate_bosses, 22),
    (parts.filleted_plate, 18),
    (parts.rotated_plate, 15),
    (parts.shelled_box, 10),
    (parts.slot_plate, 10),
]

SCALE_FACTORS = [0.01, 0.1, 1.0, 100.0, 10000.0]


def scale_case(rng):
    bases = [fn for fn, _ in SCALE_BASES]
    weights = [w for _, w in SCALE_BASES]
    fn = rng.choices(bases, weights=weights)[0]
    made = fn(rng)
    if made is None:
        return None
    recipe, expected, family = made
    factor = rng.choice(SCALE_FACTORS)
    recipe = scaled_recipe(recipe, factor)
    if expected is None:
        return None
    return (parts.finish(recipe["ops"], "scale"),
            expected * factor ** 3, "scale_%g_%s" % (factor, family))


# ---------------------------------------------------------------- degenerate

def _degenerate(family, ops, result=None, expected=None):
    if result is None:
        result = ops[-1].get("id", "a") if ops else "a"
    return {"ops": ops, "result": result}, expected, family


def _plain_box(name="a", size=(10, 10, 10), at=(0, 0, 0)):
    return {"id": name, "op": "box", "size": list(size), "at": list(at)}


def deg_box_size(rng):
    value = rng.choice([0.0, -1.0, -10.0, 1e-320, 0.0])
    return _degenerate("deg_box_size", [{"id": "a", "op": "box",
                                         "size": [value, 10, 10]}])


def deg_box_huge(rng):
    value = rng.choice([1e100, 1e150, 1e200, 1e300])
    return _degenerate("deg_box_huge", [{"id": "a", "op": "box",
                                         "size": [value, 10, 10]}])


def deg_box_fields(rng):
    bad = rng.choice([
        {"id": "a", "op": "box"},
        {"id": "a", "op": "box", "size": [10, 10]},
        {"id": "a", "op": "box", "size": "ten"},
        {"id": "a", "op": "box", "size": None},
        {"id": "a", "op": "box", "size": [10, 10, 10], "at": None},
        {"id": "a", "op": "box", "size": [10, 10, 10], "at": [0, 0]},
        {"id": 7, "op": "box", "size": [10, 10, 10]},
        {"id": "a", "op": "box", "size": [10, 10, 10], "at": [0, 0, "x"]},
    ])
    return _degenerate("deg_box_fields", [bad])


def deg_cylinder(rng):
    radius, height, direction = rng.choice([
        (0.0, 5.0, [0, 0, 1]),
        (-2.0, 5.0, [0, 0, 1]),
        (2.0, 0.0, [0, 0, 1]),
        (2.0, -5.0, [0, 0, 1]),
        (2.0, 5.0, [0, 0, 0]),
        (2.0, 5.0, [1e-320, 0, 0]),
        (2.0, 5.0, [5, 0, 0]),
        (2.0, 5.0, [0, 0, -1]),
        (1e-320, 5.0, [0, 0, 1]),
    ])
    return _degenerate("deg_cylinder", [{
        "id": "a", "op": "cylinder", "radius": radius, "height": height,
        "at": [0, 0, 0], "dir": direction}])


def deg_sphere(rng):
    radius = rng.choice([0.0, -1.0, 1e-320])
    return _degenerate("deg_sphere", [{"id": "a", "op": "sphere", "radius": radius}])


def deg_cone(rng):
    r1, r2, h = rng.choice([(0.0, 0.0, 5.0), (3.0, 3.0, 0.0), (3.0, 3.0, -2.0),
                            (-1.0, 3.0, 5.0), (5.0, -1.0, 5.0), (0.0, 5.0, 0.0),
                            (5.0, 0.0, 5.0)])
    return _degenerate("deg_cone", [{"id": "a", "op": "cone", "radius1": r1,
                                     "radius2": r2, "height": h}])


def deg_torus(rng):
    r1, r2 = rng.choice([(5.0, 5.0), (5.0, 6.0), (5.0, 0.0), (0.0, 5.0),
                         (-5.0, 2.0), (5.0, -2.0)])
    return _degenerate("deg_torus", [{"id": "a", "op": "torus", "radius1": r1,
                                      "radius2": r2}])


def deg_band_profile(rng):
    ri = rng.choice([0.0, 1.0, 4.0])
    ro = ri + rng.choice([0.0, 3.0])
    z0, z1 = -2.0, 3.0
    polygon = [[ri, 0, z0], [ro, 0, z0], [ro, 0, z1], [ri, 0, z1]]
    return polygon


def deg_revolve_angle(rng):
    angle = rng.choice([0.0, -30.0, 400.0, 720.0, 1e6])
    return _degenerate("deg_revolve_angle", [{
        "id": "a", "op": "revolve", "angle_deg": angle,
        "polygon": deg_band_profile(rng), "at": [0, 0, 0], "dir": [0, 0, 1]}])


def deg_revolve_profile(rng):
    polygon = rng.choice([
        [[5.0, 0, 0], [8.0, 0, 0]],
        [[5.0, 0, 0], [8.0, 0, 0], [8.0, 0, 0], [5.0, 0, 2]],
        [[-1.0, 0, 0], [3.0, 0, 0], [3.0, 0, 2], [-1.0, 0, 2]],
        [[5.0, 0, 0], [8.0, 0, 0], [5.0, 0, 2], [8.0, 0, 2]],
        [[5.0, 0, 0], {"arc_through": [6.5, 0, 0]}, [8.0, 0, 0],
         [8.0, 0, 2], [5.0, 0, 2]],
        [[5.0, 0, 0], {"arc_through": [5.0, 0, 1]}, [5.0, 0, 2], [8.0, 0, 2]],
    ])
    return _degenerate("deg_revolve_profile", [{
        "id": "a", "op": "revolve", "angle_deg": 180.0, "polygon": polygon,
        "at": [0, 0, 0], "dir": [0, 0, 1]}])


def deg_prism_polygon(rng):
    polygon = rng.choice([
        [[0, 0, 0], [10, 0, 0]],
        [[0, 0, 0], [10, 0, 0], [10, 0, 0], [0, 10, 0]],
        [[0, 0, 0], [5, 0, 0], [10, 0, 0]],
        [[0, 0, 0], [10, 0, 0], [0, 10, 0], [10, 10, 0]],
        [[0, 0, 0], {"arc_through": [5, 0, 0]}, [10, 0, 0], [10, 5, 0]],
        [[0, 0, 0], {"arc_through": [5, 5, 0]}, [10, 0, 0], [5, 5, 0]],
        [[0, 0, 0], [10, 0, 0], {"arc_through": [10, 0, 5]}, [10, 0, 5]],
        [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0],
         {"arc_through": [5, 5, 0]}],
    ])
    return _degenerate("deg_prism_polygon", [{
        "id": "a", "op": "prism", "polygon": polygon, "vector": [0, 0, 5]}])


def deg_plate_hole(rng):
    radius = rng.choice([10.0, 10.000001, 10.5, 20.0])
    ops = [{"id": "a", "op": "box", "size": [20, 20, 5], "at": [-10, -10, 0]},
           {"id": "h", "op": "cylinder", "radius": radius, "height": 7,
            "at": [0, 0, -1]},
           {"id": "c", "op": "cut", "base": "a", "tools": ["h"]}]
    return _degenerate("deg_plate_hole", ops)


def deg_tangent(rng):
    mode = rng.choice(["cut_edge", "cut_corner", "fuse_face", "cut_face"])
    plate = {"id": "a", "op": "box", "size": [20, 20, 5], "at": [-10, -10, 0]}
    if mode == "cut_edge":
        tool = {"id": "b", "op": "cylinder", "radius": 3, "height": 7,
                "at": [10, 0, -1]}
    elif mode == "cut_corner":
        tool = {"id": "b", "op": "cylinder", "radius": 3, "height": 7,
                "at": [10, 10, -1]}
    elif mode == "fuse_face":
        tool = {"id": "b", "op": "box", "size": [20, 20, 5], "at": [-10, -10, 5]}
    else:
        tool = {"id": "b", "op": "box", "size": [20, 20, 5], "at": [10, -10, 0]}
    kind = "fuse" if mode == "fuse_face" else "cut"
    ops = [plate, tool, {"id": "c", "op": kind, "base": "a", "tools": ["b"]}]
    return _degenerate("deg_tangent_" + mode, ops)


def deg_coincident(rng):
    plate = {"id": "a", "op": "box", "size": [20, 20, 5], "at": [-10, -10, 0]}
    mode = rng.choice(["fuse", "cut", "common", "common_apart"])
    if mode == "common_apart":
        other = {"id": "b", "op": "box", "size": [20, 20, 5], "at": [30, 0, 0]}
        kind = "common"
    elif mode == "cut":
        other = {"id": "b", "op": "box", "size": [20, 20, 5], "at": [-10, -10, 0]}
        kind = "cut"
    else:
        other = {"id": "b", "op": "box", "size": [20, 20, 5], "at": [-10, -10, 0]}
        kind = mode
    ops = [plate, other, {"id": "c", "op": kind, "base": "a", "tools": ["b"]}]
    return _degenerate("deg_coincident_" + mode, ops)


def deg_empty_selection(rng):
    kind = rng.choice(["fillet", "chamfer"])
    feature = {"id": "f", "op": kind, "base": "a", "edges": []}
    feature["radius" if kind == "fillet" else "distance"] = 1.0
    return _degenerate("deg_empty_edges", [_plain_box(), feature])


def deg_empty_shell(rng):
    ops = [_plain_box(), {"id": "f", "op": "shell", "base": "a",
                          "thickness": 1.0, "open_faces": []}]
    return _degenerate("deg_empty_shell", ops)


def deg_feature_size(rng):
    kind = rng.choice(["fillet", "chamfer", "shell"])
    size = rng.choice([0.0, -1.0, 1e6])
    if kind == "shell":
        ops = [_plain_box(), {"id": "f", "op": "shell", "base": "a",
                              "thickness": size, "open_faces": [{"near": [5, 5, 10]}]}]
    else:
        ops = [_plain_box(), {"id": "f", "op": kind, "base": "a",
                              ("radius" if kind == "fillet" else "distance"): size,
                              "edges": [{"near": [5, 0, 5]}]}]
    return _degenerate("deg_feature_" + kind, ops)


def deg_selector(rng):
    near, what = rng.choice([
        ([1e6, 1e6, 1e6], "far"),
        ([0, 0, 0], "corner_edge"),
        ([5, 5, 5], "inside"),
        ([5, 5, 10], "face_centre_edge"),
        ([10, 10, 10], "corner_face"),
    ])
    if what == "corner_face":
        ops = [_plain_box(), {"id": "f", "op": "shell", "base": "a",
                              "thickness": 1.0, "open_faces": [{"near": near}]}]
    else:
        ops = [_plain_box(), {"id": "f", "op": "fillet", "base": "a",
                              "radius": 1.0, "edges": [{"near": near}]}]
    return _degenerate("deg_selector_" + what, ops)


def deg_structure(rng):
    """Recipes whose envelope is odd but still comparable with OpenCASCADE.

    A recipe missing `ops`, missing `result`, or naming a result that does not
    exist cannot be built by the reference side either (the harness batches all
    cases through one FreeCAD process, so one such recipe would take down the
    batch); those are covered by the MCP robustness fuzz instead. What stays
    here is the shape of a badly written recipe whose operations each still
    answer with an error of their own.
    """
    mode = rng.choice(["unknown_op", "duplicate", "missing_ref", "forward_ref",
                       "default_result"])
    if mode == "unknown_op":
        return _degenerate("deg_structure_unknown", [{"id": "a", "op": "bend",
                                                      "radius": 1}])
    if mode == "duplicate":
        return _degenerate("deg_structure_duplicate",
                           [_plain_box("a"), _plain_box("a", at=(20, 0, 0))])
    if mode == "missing_ref":
        return _degenerate("deg_structure_missing_ref",
                           [{"id": "c", "op": "cut", "base": "nope", "tools": []}])
    if mode == "forward_ref":
        return _degenerate("deg_structure_forward_ref",
                           [{"id": "c", "op": "cut", "base": "a", "tools": []},
                            _plain_box("a")])
    return _degenerate("deg_structure_default_result", [_plain_box()])


def deg_thin(rng):
    thickness = rng.choice([1e-9, 1e-6, 1e-3, 0.01])
    radius = thickness * rng.choice([0.1, 0.5, 1.0, 2.0])
    ops = [{"id": "a", "op": "box", "size": [100, 100, thickness], "at": [-50, -50, 0]},
           {"id": "h", "op": "cylinder", "radius": radius,
            "height": thickness + 2, "at": [0, 0, -1]},
           {"id": "c", "op": "cut", "base": "a", "tools": ["h"]}]
    if rng.random() < 0.5:
        ops.append({"id": "f", "op": "fillet", "base": "c", "radius": thickness * 0.25,
                    "edges": [{"near": [50, 0, thickness / 2]}]})
        return _degenerate("deg_thin_fillet", ops)
    return _degenerate("deg_thin", ops)


def deg_scale_edge(rng):
    """A plate whose feature size sits right on the absolute tolerance."""
    s = rng.choice([1e-7, 1e-6, 1e-5, 1e-4])
    ops = [{"id": "a", "op": "box", "size": [100, 100, 2], "at": [-50, -50, 0]},
           {"id": "b", "op": "cylinder", "radius": 1.0, "height": 4,
            "at": [0, 0, -1]}]
    if s < 1e-5:
        ops.append({"id": "c", "op": "cut", "base": "a", "tools": ["b"]})
        return _degenerate("deg_scale_edge", ops)
    ops.append({"id": "c", "op": "cut", "base": "a", "tools": ["b"]})
    ops.append({"id": "f", "op": "fillet", "base": "c", "radius": 0.9,
                "edges": [{"near": [50, 0, 1]}]})
    return _degenerate("deg_scale_edge_fillet", ops)


DEGENERATE = [
    deg_box_size, deg_box_size, deg_box_huge, deg_box_fields,
    deg_cylinder, deg_cylinder, deg_sphere, deg_cone, deg_cone, deg_torus,
    deg_revolve_angle, deg_revolve_profile, deg_prism_polygon,
    deg_plate_hole, deg_plate_hole, deg_tangent, deg_coincident,
    deg_empty_selection, deg_empty_shell, deg_feature_size, deg_selector,
    deg_structure, deg_thin, deg_scale_edge,
]


def degenerate_case(rng):
    return rng.choice(DEGENERATE)(rng)


# ---------------------------------------------------------------- placement

PLACEMENT_BASES = [
    (parts.plate_holes, 26),
    (parts.plate_bosses, 24),
    (parts.filleted_plate, 16),
    (parts.rotated_plate, 14),
    (parts.slot_plate, 10),
    (parts.ribbed_bracket, 10),
]


def _base(rng, table):
    fn = rng.choices([f for f, _ in table], weights=[w for _, w in table])[0]
    made = fn(rng)
    for _ in range(6):
        if made is not None:
            break
        fn = rng.choices([f for f, _ in table], weights=[w for _, w in table])[0]
        made = fn(rng)
    return made


def _rotation(rng):
    axes = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 1, 0], [1, 0, 1],
            [0, 1, 1], [1, 1, 1], [1, 2, 3], [2, -1, 3]]
    axis = rng.choice(axes)
    degrees = rng.choice([30.0, 45.0, 60.0, 90.0, 120.0, 180.0, 250.0,
                          round(rng.uniform(0, 360), 3)])
    return rotation(axis, degrees)


def placed_rotate(rng):
    made = _base(rng, PLACEMENT_BASES)
    if made is None:
        return None
    recipe, expected, family = made
    matrix = _rotation(rng)
    offset = [round(rng.uniform(-500, 500), 3) for _ in range(3)]
    recipe = transform_recipe(recipe, matrix, offset)
    return (parts.finish(recipe["ops"], "placed_rotate"), expected,
            "placed_rotate_" + family)


def placed_mirror(rng):
    made = _base(rng, PLACEMENT_BASES)
    if made is None:
        return None
    recipe, expected, family = made
    normal = rng.choice([[1, 0, 0], [0, 1, 0], [1, 1, 0], [1, 1, 1], [2, -1, 1]])
    matrix = reflection(normal)
    offset = [round(rng.uniform(-100, 100), 3) for _ in range(3)]
    recipe = transform_recipe(recipe, matrix, offset)
    return (parts.finish(recipe["ops"], "placed_mirror"), expected,
            "placed_mirror_" + family)


def placed_then_boolean(rng):
    made = _base(rng, PLACEMENT_BASES[:3])
    if made is None:
        return None
    recipe, expected, family = made
    matrix = _rotation(rng)
    recipe = transform_recipe(recipe, matrix)
    ops = list(recipe["ops"])
    base = recipe["result"]
    box_size = [20.0, 20.0, 30.0]
    ops.append({"id": "tool", "op": "box", "size": box_size,
                "at": [round(rng.uniform(-40, 40), 2) for _ in range(3)]})
    kind = rng.choice(["cut", "fuse"])
    ops.append({"id": "after", "op": kind, "base": base, "tools": ["tool"]})
    if rng.random() < 0.5:
        feature = rng.choice(["fillet", "chamfer"])
        op = {"id": "featured", "op": feature, "base": "after",
              "edges": {"auto": rng.choice([1, 2]), "seed": rng.randrange(10 ** 6)}}
        op["radius" if feature == "fillet" else "distance"] = 0.5
        ops.append(op)
    return (parts.finish(ops, "placed_then_boolean"), None,
            "placed_then_boolean_" + family)


def placed_pair(rng):
    made = _base(rng, PLACEMENT_BASES)
    if made is None:
        return None
    recipe, expected, family = made
    matrix = _rotation(rng)
    second_offset = [0.0, 1000.0, 0.0]
    first = transform_recipe(recipe, matrix)
    second = transform_recipe(recipe, matrix, second_offset)
    second = rename(second, "_b")
    if expected is None:
        return None
    ops = first["ops"] + second["ops"] + [
        {"id": "both", "op": "fuse", "base": first["result"],
         "tools": [second["result"]]}]
    return (parts.finish(ops, "placed_pair"), expected * 2.0,
            "placed_pair_" + family)


def placed_frame(rng):
    """A plate and one to three drilled bosses on a random orthonormal frame."""
    u, v, n = frame(rng)
    w = parts.snap(rng.uniform(40, 80), 5)
    d = parts.snap(rng.uniform(30, 60), 5)
    t = parts.snap(rng.uniform(4, 8))
    rb = parts.snap(rng.uniform(4, 6), 0.5)
    hb = parts.snap(rng.uniform(6, 14))
    rh = parts.snap(rb * rng.uniform(0.3, 0.45), 0.5)
    if rb - rh < 1.5:
        return None
    offsets = [(0.0, 0.0)]
    if w > 50 and d > 40:
        offsets.append((w / 4, d / 4))
    offsets = offsets[:rng.randint(1, len(offsets))]

    def on_frame(x, y, z):
        return [u[i] * x + v[i] * y + n[i] * z for i in range(3)]

    polygon = [on_frame(-w / 2, -d / 2, 0), on_frame(w / 2, -d / 2, 0),
               on_frame(w / 2, d / 2, 0), on_frame(-w / 2, d / 2, 0)]
    ops = [{"id": "plate", "op": "prism", "polygon": polygon,
            "vector": vmul(n, t)}]
    bosses = []
    for index, (x, y) in enumerate(offsets):
        name = "b%d" % index
        ops.append({"id": name, "op": "cylinder", "radius": rb, "height": hb,
                    "at": on_frame(x, y, t), "dir": n})
        bosses.append(name)
    ops.append({"id": "body", "op": "fuse", "base": "plate", "tools": bosses})
    tools = []
    for index, (x, y) in enumerate(offsets):
        name = "h%d" % index
        ops.append({"id": name, "op": "cylinder", "radius": rh,
                    "height": t + hb + 2, "at": on_frame(x, y, -1), "dir": n})
        tools.append(name)
    ops.append({"id": "part", "op": "cut", "base": "body", "tools": tools})
    expected = w * d * t + len(offsets) * (
        parts.disc_removed(rb, hb) - parts.disc_removed(rh, t + hb))
    return (parts.finish(ops, "placed_frame"), expected, "placed_frame")


PLACEMENT = [placed_rotate, placed_rotate, placed_rotate, placed_mirror,
             placed_mirror, placed_then_boolean, placed_then_boolean,
             placed_pair, placed_frame]


def placement_case(rng):
    return rng.choice(PLACEMENT)(rng)


# ---------------------------------------------------------------- patterns

def pattern_line_holes(rng):
    n = rng.choice([10, 12, 16])
    r = parts.snap(rng.uniform(1.5, 3.0), 0.5)
    spacing = 3.0 * r
    t = parts.snap(rng.uniform(4, 8))
    margin = r + 5.0
    w = (n - 1) * spacing + 2 * margin
    d = 2 * margin
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    tools = []
    for i in range(n):
        x = -w / 2 + margin + i * spacing
        name = "h%d" % i
        ops.append(parts.cylinder(name, r, t + 2, [x, 0, -1]))
        tools.append(name)
    ops.append(parts.cut("part", "plate", tools))
    expected = w * d * t - n * parts.disc_removed(r, t)
    return (parts.finish(ops, "pattern_line_holes"), expected, "pattern_line_holes")


def pattern_circle_holes(rng):
    n = rng.choice([10, 12, 16, 20])
    r = parts.snap(rng.uniform(1.5, 3.0), 0.5)
    ring = parts.snap(rng.uniform(15, 30))
    t = parts.snap(rng.uniform(4, 8))
    if 2 * ring * math.sin(math.pi / n) <= 2 * r + 1:
        return None
    plate_r = ring + r + 4
    ops = [parts.cylinder("plate", plate_r, t, [0, 0, 0])]
    tools = []
    for i in range(n):
        angle = TAU * i / n
        x, y = ring * math.cos(angle), ring * math.sin(angle)
        name = "h%d" % i
        ops.append(parts.cylinder(name, r, t + 2, [x, y, -1]))
        tools.append(name)
    ops.append(parts.cut("part", "plate", tools))
    expected = (math.pi * (plate_r ** 2 - n * r ** 2) * t)
    return (parts.finish(ops, "pattern_circle_holes"), expected, "pattern_circle_holes")


def pattern_line_bosses(rng):
    n = rng.choice([10, 12, 14])
    rb = parts.snap(rng.uniform(3, 5), 0.5)
    hb = parts.snap(rng.uniform(5, 14))
    spacing = 2.6 * rb
    t = parts.snap(rng.uniform(4, 7))
    margin = rb + 5.0
    w = (n - 1) * spacing + 2 * margin
    d = 2 * margin
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    bosses = []
    for i in range(n):
        x = -w / 2 + margin + i * spacing
        name = "b%d" % i
        ops.append(parts.cylinder(name, rb, hb, [x, 0, t]))
        bosses.append(name)
    ops.append(parts.fuse("body", "plate", bosses))
    expected = w * d * t + n * parts.disc_removed(rb, hb)
    if rng.random() < 0.5:
        rh = parts.snap(rb * rng.uniform(0.3, 0.45), 0.5)
        if rb - rh >= 1.5:
            tools = []
            for i in range(n):
                x = -w / 2 + margin + i * spacing
                name = "h%d" % i
                ops.append(parts.cylinder(name, rh, t + hb + 2, [x, 0, -1]))
                tools.append(name)
                expected -= parts.disc_removed(rh, t + hb)
            ops.append(parts.cut("part", "body", tools))
    return (parts.finish(ops, "pattern_line_bosses"), expected,
            "pattern_line_bosses")


def pattern_circle_bosses(rng):
    n = rng.choice([10, 12, 14])
    rb = parts.snap(rng.uniform(3, 5), 0.5)
    hb = parts.snap(rng.uniform(5, 12))
    ring = parts.snap(rng.uniform(20, 40))
    if 2 * ring * math.sin(math.pi / n) <= 2 * rb + 1:
        return None
    half = ring + rb + 5
    t = parts.snap(rng.uniform(4, 7))
    ops = [parts.box("plate", [2 * half, 2 * half, t], [-half, -half, 0])]
    bosses = []
    for i in range(n):
        angle = TAU * i / n
        x, y = ring * math.cos(angle), ring * math.sin(angle)
        name = "b%d" % i
        ops.append(parts.cylinder(name, rb, hb, [x, y, t]))
        bosses.append(name)
    ops.append(parts.fuse("part", "plate", bosses))
    expected = (2 * half) ** 2 * t + n * parts.disc_removed(rb, hb)
    return (parts.finish(ops, "pattern_circle_bosses"), expected,
            "pattern_circle_bosses")


def pattern_slot_row(rng):
    n = rng.choice([8, 10, 12])
    length = parts.snap(rng.uniform(10, 16))
    width = parts.snap(rng.uniform(4, 7))
    t = parts.snap(rng.uniform(4, 7))
    pitch = length + width + 3
    margin = width + 4
    w = (n - 1) * pitch + 2 * margin
    d = 2 * (width + 4)
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    tools = []
    for i in range(n):
        x = -w / 2 + margin + i * pitch
        name = "s%d" % i
        ops.append(parts.prism(name, [[x - length / 2, -width / 2, -1],
                                      [x + length / 2, -width / 2, -1],
                                      [x + length / 2, width / 2, -1],
                                      [x - length / 2, width / 2, -1]],
                               [0, 0, t + 2]))
        tools.append(name)
    ops.append(parts.cut("part", "plate", tools))
    expected = w * d * t - n * length * width * t
    return (parts.finish(ops, "pattern_slot_row"), expected, "pattern_slot_row")


def pattern_grid_bosses(rng):
    rb = parts.snap(rng.uniform(2, 3.5), 0.5)
    hb = parts.snap(rng.uniform(4, 10))
    spacing = 3.0 * rb
    t = parts.snap(rng.uniform(4, 6))
    half = 1.5 * spacing + rb + 5
    angle = rng.choice([0.0, 45.0, 30.0])
    ops = [parts.box("plate", [2 * half, 2 * half, t], [-half, -half, 0])]
    bosses = []
    expected = (2 * half) ** 2 * t
    for i in range(-2, 2):
        for j in range(-2, 2):
            x, y = parts.rotate(i * spacing, j * spacing, angle)
            name = "b%d_%d" % (i, j)
            ops.append(parts.cylinder(name, rb, hb, [x, y, t]))
            bosses.append(name)
            expected += parts.disc_removed(rb, hb)
    ops.append(parts.fuse("part", "plate", bosses))
    return (parts.finish(ops, "pattern_grid_bosses"), expected,
            "pattern_grid_bosses")


PATTERN = [pattern_line_holes, pattern_circle_holes, pattern_line_bosses,
           pattern_circle_bosses, pattern_slot_row, pattern_grid_bosses]


def pattern_case(rng):
    return rng.choice(PATTERN)(rng)


# ---------------------------------------------------------------- revolve and sweep

def _band(ri, ro, z0, z1):
    return [[ri, 0, z0], [ro, 0, z0], [ro, 0, z1], [ri, 0, z1]]


def revolve_band(rng):
    ri = parts.snap(rng.uniform(2, 8), 0.5)
    ro = ri + parts.snap(rng.uniform(3, 8), 0.5)
    z0 = -parts.snap(rng.uniform(0, 4))
    z1 = z0 + parts.snap(rng.uniform(5, 15))
    angle = rng.choice([30.0, 60.0, 90.0, 110.0, 135.0, 180.0, 200.0, 270.0,
                        300.0, 350.0, 360.0])
    ops = [{"id": "part", "op": "revolve", "angle_deg": angle,
            "polygon": _band(ri, ro, z0, z1), "at": [0, 0, 0], "dir": [0, 0, 1]}]
    theta = math.radians(angle)
    expected = 0.5 * theta * (ro * ro - ri * ri) * (z1 - z0)
    return (parts.finish(ops, "revolve_band"), expected, "revolve_band")


def revolve_rim_blend(rng):
    """A full-turn band with a fillet or chamfer on its rim circle.

    A partial turn cannot blend the rim (the arc edge is refused), and the
    automatic selector may land on a seam edge, so the two rim circles of a full
    band are named by points on them. A point on the seam (`x = ro, y = 0`)
    touches two edges; 90 degrees round the circle touches one.
    """
    ri = parts.snap(rng.uniform(3, 7), 0.5)
    ro = ri + parts.snap(rng.uniform(5, 9), 0.5)
    z0, z1 = 0.0, parts.snap(rng.uniform(8, 18))
    kind = rng.choice(["fillet", "chamfer"])
    edges = [{"near": [0.0, ro, z1]}]
    if rng.random() < 0.4:
        edges.append({"near": [0.0, ro, z0]})
    op = {"id": "part", "op": kind, "base": "body", "edges": edges}
    op["radius" if kind == "fillet" else "distance"] = 0.5
    ops = [{"id": "body", "op": "revolve", "angle_deg": 360.0,
            "polygon": _band(ri, ro, z0, z1), "at": [0, 0, 0], "dir": [0, 0, 1]},
           op]
    return (parts.finish(ops, "revolve_rim_" + kind), None,
            "revolve_rim_" + kind)


def revolve_hole(rng):
    ri = parts.snap(rng.uniform(3, 6), 0.5)
    ro = ri + parts.snap(rng.uniform(4, 8), 0.5)
    z0, z1 = 0.0, parts.snap(rng.uniform(8, 18))
    angle = rng.choice([135.0, 200.0, 270.0, 300.0, 350.0])
    zc = (z0 + z1) / 2
    rh = parts.snap(rng.uniform(1, min(2, (z1 - z0) / 4)), 0.5)
    ops = [{"id": "body", "op": "revolve", "angle_deg": angle,
            "polygon": _band(ri, ro, z0, z1), "at": [0, 0, 0], "dir": [0, 0, 1]},
           {"id": "hole", "op": "cylinder", "radius": rh, "height": ro + 2,
            "at": [-1, 0, zc], "dir": [1, 0, 0]},
           {"id": "part", "op": "cut", "base": "body", "tools": ["hole"]}]
    # The hole lies in the meridian plane where the revolve starts, so only the
    # half of it that sweeps forward is inside the solid (every angle is < 360).
    expected = (0.5 * math.radians(angle) * (ro * ro - ri * ri) * (z1 - z0)
                - 0.5 * math.pi * rh * rh * (ro - ri))
    return (parts.finish(ops, "revolve_hole"), expected, "revolve_hole")


def revolve_fillet(rng):
    ri = parts.snap(rng.uniform(3, 7), 0.5)
    ro = ri + parts.snap(rng.uniform(5, 9), 0.5)
    z0, z1 = 0.0, parts.snap(rng.uniform(8, 18))
    angle = rng.choice([180.0, 270.0, 300.0, 360.0])
    kind = rng.choice(["fillet", "chamfer"])
    feature = {"id": "part", "op": kind, "base": "body",
               "edges": {"auto": rng.choice([1, 2]),
                         "seed": rng.randrange(10 ** 6)}}
    feature["radius" if kind == "fillet" else "distance"] = 0.5
    ops = [{"id": "body", "op": "revolve", "angle_deg": angle,
            "polygon": _band(ri, ro, z0, z1), "at": [0, 0, 0], "dir": [0, 0, 1]},
           feature]
    return (parts.finish(ops, "revolve_" + kind), None, "revolve_" + kind)


def prism_oblique_sweep(rng):
    """A square prism swept at a slant, with a vertical hole through it.

    Cavalieri: the volume is the profile area times the height along Z, and a
    hole that stays inside every shifted slice removes `pi r^2 * height`.
    """
    s = parts.snap(rng.uniform(6, 12), 0.5)
    rise = parts.snap(rng.uniform(10, 25))
    shift = rng.choice([0.05, 0.1, 0.15, 0.2])
    if shift * rise > 0.4 * s:
        shift = 0.0
    vector = [shift * rise, shift * rise, rise]
    rh = max(0.5, parts.snap(s - shift * rise - rng.uniform(1.5, 3.0), 0.5))
    if rh >= s - shift * rise:
        return None
    ops = [{"id": "body", "op": "prism",
            "polygon": [[-s, -s, 0], [s, -s, 0], [s, s, 0], [-s, s, 0]],
            "vector": vector},
           {"id": "hole", "op": "cylinder", "radius": rh, "height": rise + 4,
            "at": [0, 0, -2]},
           {"id": "part", "op": "cut", "base": "body", "tools": ["hole"]}]
    expected = (2 * s) ** 2 * rise - math.pi * rh * rh * rise
    return (parts.finish(ops, "prism_oblique_sweep"), expected,
            "prism_oblique_sweep")


def prism_polygon_slab(rng):
    """A many-sided slab swept from a polygonal profile, drilled on a ring.

    The recipe's polygon can carry arcs, but the reference side's `prism` is a
    straight polygon: a whole-circle profile fails there with an empty error and
    makes every such case incomparable. A 12/16/24-gon is the round slab that
    both sides can build, and its area has a closed form.
    """
    sides = rng.choice([12, 16, 24])
    r = parts.snap(rng.uniform(10, 20), 0.5)
    t = parts.snap(rng.uniform(5, 12))
    rh = parts.snap(rng.uniform(1, 2.5), 0.5)
    count = rng.choice([3, 4, 5])
    ring = parts.snap(r * rng.uniform(0.35, 0.55), 0.5)
    polygon = [[r * math.cos(TAU * i / sides), r * math.sin(TAU * i / sides), 0]
               for i in range(sides)]
    ops = [{"id": "body", "op": "prism", "polygon": polygon, "vector": [0, 0, t]}]
    tools = []
    for index in range(count):
        angle = TAU * index / count
        x, y = ring * math.cos(angle), ring * math.sin(angle)
        name = "h%d" % index
        ops.append({"id": name, "op": "cylinder", "radius": rh, "height": t + 4,
                    "at": [x, y, -2]})
        tools.append(name)
    ops.append({"id": "part", "op": "cut", "base": "body", "tools": tools})
    area = 0.5 * sides * r * r * math.sin(TAU / sides)
    expected = area * t - count * parts.disc_removed(rh, t)
    return (parts.finish(ops, "prism_polygon_slab"), expected,
            "prism_polygon_slab")


REVOLVE = [revolve_band, revolve_band, revolve_band, revolve_rim_blend,
           revolve_rim_blend, revolve_rim_blend, revolve_fillet, revolve_hole,
           prism_oblique_sweep, prism_oblique_sweep, prism_polygon_slab,
           prism_polygon_slab]


def revolve_case(rng):
    return rng.choice(REVOLVE)(rng)


# ---------------------------------------------------------------- registry

GROUPS = {
    "scale": scale_case,
    "degenerate": degenerate_case,
    "placement": placement_case,
    "pattern": pattern_case,
    "revolve": revolve_case,
    "print": lambda rng: __import__("parts_print").print_case(rng),
    "blend": lambda rng: __import__("parts_fresh").inside_fillet_case(rng),
    "csk": lambda rng: __import__("parts_fresh").countersink_case(rng),
    "coneaxis": lambda rng: __import__("parts_fresh").axis_cone_case(rng),
    "cylround": lambda rng: __import__("parts_hunt5").cylround_case(rng),
    "order": lambda rng: __import__("parts_hunt5").order_case(rng),
    "holefillet": lambda rng: __import__("parts_hunt5").holefillet_case(rng),
    "h6_shell": lambda rng: __import__("parts_hunt6").case(rng, "h6_shell"),
    "h6_pattern": lambda rng: __import__("parts_hunt6").case(rng, "h6_pattern"),
    "h6_scale": lambda rng: __import__("parts_hunt6").case(rng, "h6_scale"),
    "h6_import": lambda rng: __import__("parts_hunt6").case(rng, "h6_import"),
}


def make_part(rng, groups):
    for _ in range(12):
        group = rng.choice(groups)
        made = GROUPS[group](rng)
        if made is not None:
            return made
    return None
