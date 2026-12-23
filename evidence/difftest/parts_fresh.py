"""The freshest kernel code: inside fillets, countersinks and cones.

Worker 2's concave (inside) fillet and the cone/hyperbola boolean code are the
least exercised parts of the tree, so this generator builds the shapes that use
them and, wherever the construction allows it, knows the exact volume:

* `inside_fillet` -- L, T and U shaped prism brackets with a mix of convex
  (outside) and reflex (inside) roundings on their long edges, plus a box with
  a rectangular pocket whose floor rim is filleted inward. Every rounding is
  kept more than two radii from its neighbours, so each one adds or removes the
  quarter square `(1 - pi/4) r^2` over the edge's exact length.
* `countersink` -- a plate cut by a cone: a frustum through the thickness, a
  blind countersink, or a wide cone that breaks out through a side wall. The
  first two have a closed form; the breakout is compared with OpenCASCADE.
* `cone_axis` -- a box cut or fused with a cone along X, Y or Z (closed form),
  or cut by a tilted cone so the wall section is an ellipse/hyperbola
  (OpenCASCADE is the reference).

The parts are turned about the cut axis at random angles, so every winding and
seam orientation is exercised. A family returns `(recipe, expected, family)`
exactly like the other generators.
"""
import math

import parts

PI = math.pi
SNAP = parts.snap


def snap(x, q=0.5):
    return SNAP(x, q)


# ---------------------------------------------------------------- polygons

def area_2d(points):
    total = 0.0
    for (x1, y1), (x2, y2) in zip(points, points[1:] + points[:1]):
        total += x1 * y2 - x2 * y1
    return 0.5 * total


def ccw(points):
    return points if area_2d(points) > 0.0 else list(reversed(points))


def turns(points):
    """`(convex, reflex)` per vertex of a counter-clockwise polygon."""
    points = ccw(points)
    out = []
    n = len(points)
    for i, point in enumerate(points):
        before = points[i - 1]
        after = points[(i + 1) % n]
        ax, ay = point[0] - before[0], point[1] - before[1]
        bx, by = after[0] - point[0], after[1] - point[1]
        out.append(ax * by - ay * bx > 0.0)
    return points, out


def edge_lengths(points):
    n = len(points)
    return [math.dist(points[i], points[(i + 1) % n]) for i in range(n)]


def l_shape(rng):
    w = snap(rng.uniform(30, 60), 5)
    d = snap(rng.uniform(25, 50), 5)
    foot = snap(rng.uniform(6, 12))
    wall = snap(rng.uniform(6, 12))
    if foot >= w - 4 or wall >= d - 4:
        return None
    return [[0, 0], [w, 0], [w, wall], [foot, wall], [foot, d], [0, d]]


def t_shape(rng):
    w = snap(rng.uniform(32, 60), 5)
    d = snap(rng.uniform(24, 48), 5)
    bar = snap(rng.uniform(6, 12))
    stem = snap(rng.uniform(8, 16))
    if bar >= d - 4 or stem >= w - 6:
        return None
    return [[0, 0], [w, 0], [w, bar], [(w + stem) / 2, bar],
            [(w + stem) / 2, d], [(w - stem) / 2, d], [(w - stem) / 2, bar],
            [0, bar]]


def u_shape(rng):
    w = snap(rng.uniform(32, 60), 5)
    d = snap(rng.uniform(24, 48), 5)
    wall = snap(rng.uniform(6, 12))
    floor = snap(rng.uniform(6, 14))
    if 2 * wall >= w - 6 or floor >= d - 4:
        return None
    return [[0, 0], [w, 0], [w, d], [w - wall, d], [w - wall, floor],
            [wall, floor], [wall, d], [0, d]]


def rect_shape(rng):
    w = snap(rng.uniform(24, 55), 5)
    d = snap(rng.uniform(24, 55), 5)
    return [[0, 0], [w, 0], [w, d], [0, d]]


def turn2(x, y, degrees):
    a = math.radians(degrees)
    c, s = math.cos(a), math.sin(a)
    return x * c - y * s, x * s + y * c


def place(points, axis, angle, depth):
    """A 2D polygon in the plane normal to `axis`, turned by `angle`.

    Returns `(3d polygon, extrusion vector)`. The polygon is wound so that the
    Newell normal points along the extrusion vector; `prism` builds the solid on
    the reference side of that order.
    """
    out = []
    for x, y in points:
        x, y = turn2(x, y, angle)
        if axis == "z":
            out.append([x, y, 0.0])
        elif axis == "x":
            out.append([0.0, x, y])
        else:
            out.append([x, 0.0, y])
    vector = {"z": [0, 0, depth], "x": [depth, 0, 0],
              "y": [0, depth, 0]}[axis]
    nx = ny = nz = 0.0
    for one, other in zip(out, out[1:] + out[:1]):
        nx += (one[1] - other[1]) * (one[2] + other[2])
        ny += (one[2] - other[2]) * (one[0] + other[0])
        nz += (one[0] - other[0]) * (one[1] + other[1])
    if nx * vector[0] + ny * vector[1] + nz * vector[2] < 0.0:
        out.reverse()
    return out, vector


def corner_point(x, y, axis, angle, depth):
    x, y = turn2(x, y, angle)
    half = depth / 2.0
    if axis == "z":
        return [x, y, half]
    if axis == "x":
        return [half, x, y]
    return [x, half, y]


# ---------------------------------------------------------------- inside fillets

def prism_bracket(rng):
    """An L, T, U or rectangular prism with mixed inside/outside roundings."""
    shape = rng.choice([l_shape, t_shape, u_shape, rect_shape])(rng)
    if shape is None:
        return None
    depth = snap(rng.uniform(10, 30))
    axis = rng.choice(["z", "x", "y"])
    angle = rng.choice([0, 15, 30, 45, 60, 75, 90, 120, 135, 150, 180,
                        210, 225, 240, 270, 300, 315, 330])
    polygon, vector = place(shape, axis, angle, depth)
    points, convex = turns(shape)
    lengths = edge_lengths(points)
    shortest = min(lengths)
    room = min(3.0, 0.35 * shortest - 0.5)
    if room < 0.5:
        return None
    radius = snap(rng.uniform(0.5, room))
    if radius <= 0.0:
        return None
    usable = [i for i in range(len(points))
              if 2.0 * radius + 1.5 < lengths[i - 1]
              and 2.0 * radius + 1.5 < lengths[i]]
    if not usable:
        return None
    reflex = [i for i in usable if not convex[i]]
    outer = [i for i in usable if convex[i]]
    chosen = []
    if reflex and outer and rng.random() < 0.8:
        chosen.append(rng.choice(reflex))
        chosen.append(rng.choice(outer))
    else:
        chosen.append(rng.choice(usable))
    for index in usable:
        if len(chosen) >= 3:
            break
        if index not in chosen and rng.random() < 0.35:
            chosen.append(index)

    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": vector, "line": 1}]
    delta = 0.0
    for i in chosen:
        # A counter-clockwise polygon turns left at a reflex vertex, so the
        # quarter square is added there and removed at an outside corner.
        delta += (1.0 - PI / 4.0) * radius * radius * depth * (
            1.0 if not convex[i] else -1.0)
    ops.append({"id": "part", "op": "fillet", "base": "body",
                "radius": radius,
                "edges": [{"near": corner_point(points[i][0], points[i][1],
                                                axis, angle, depth)}
                          for i in chosen], "line": 2})
    expected = abs(area_2d(points)) * depth + delta
    return parts.finish(ops, "inside_prism_bracket"), expected, \
        "inside_prism_bracket"


def pocket_with_inside_fillet(rng):
    """A box with a pocket: the floor rim is filleted inward, one outside edge out.

    The pocket floor meets its walls at four reflex edges. One rim edge is
    rounded: it adds `(1 - pi/4) r^2` over the pocket's side, and the end walls
    cut the rounding square, so the volume is exact. A second, independent
    fillet on one outer vertical edge removes the same quarter square over the
    box height.
    """
    w = snap(rng.uniform(28, 55), 5)
    d = snap(rng.uniform(28, 55), 5)
    t = snap(rng.uniform(8, 20))
    mx = snap(rng.uniform(5, 8))
    my = snap(rng.uniform(5, 8))
    pw = snap(min(rng.uniform(10, w - 2 * mx - 2), w - 2 * mx))
    pd = snap(min(rng.uniform(10, d - 2 * my - 2), d - 2 * my))
    if pw < 8 or pd < 8:
        return None
    floor = snap(rng.uniform(2, t - 3))
    if floor < 2:
        return None
    room = min(3.0, 0.35 * min(pw, pd) - 0.5, 0.45 * floor)
    if room < 0.5:
        return None
    inside = snap(rng.uniform(0.5, room))
    outside = snap(rng.uniform(0.5, min(3.0, 0.45 * min(w, d) - 0.5)))
    angle = rng.choice([0, 0, 15, 30, 45, 60, 90, 120, 135, 180, 225, 270,
                        315])
    # The pocket is cut down from above, then the whole part is turned about Z.
    ops = [
        {"id": "block", "op": "box", "size": [w, d, t], "at": [0, 0, 0],
         "line": 1},
        {"id": "cavity", "op": "box", "size": [pw, pd, t - floor + 2],
         "at": [(w - pw) / 2, (d - pd) / 2, floor], "line": 2},
        {"id": "pocket", "op": "cut", "base": "block", "tools": ["cavity"],
         "line": 3},
    ]
    # The rim edge along +x at the pocket's `-y` wall.
    rim = [(w - pw) / 2 + pw / 2, (d - pd) / 2, floor]
    ops.append({"id": "inner", "op": "fillet", "base": "pocket",
                "radius": inside, "edges": [{"near": rim}], "line": 4})
    # One outer vertical edge, at the corner nearest the origin.
    ops.append({"id": "part", "op": "fillet", "base": "inner",
                "radius": outside, "edges": [{"near": [0, 0, t / 2]}],
                "line": 5})
    expected = (w * d * t - pw * pd * (t - floor)
                + (1.0 - PI / 4.0) * inside * inside * pw
                - (1.0 - PI / 4.0) * outside * outside * t)
    if angle:
        matrix = ((math.cos(math.radians(angle)), -math.sin(math.radians(angle)), 0.0),
                  (math.sin(math.radians(angle)), math.cos(math.radians(angle)), 0.0),
                  (0.0, 0.0, 1.0))
        import parts_extra
        recipe = parts_extra.transform_recipe(
            {"ops": ops, "result": "part"}, matrix)
    else:
        recipe = {"ops": ops, "result": "part"}
    return recipe, expected, "pocket_inside_fillet"


def inside_fillet_case(rng):
    return rng.choice([prism_bracket, prism_bracket, pocket_with_inside_fillet])(rng)


# ---------------------------------------------------------------- countersinks

def cone_tool(name, at, direction, r_start, r_end, height):
    return {"id": name, "op": "cone", "radius1": r_start, "radius2": r_end,
            "height": height, "at": at, "dir": direction}


def axis_frustum_cone(rng):
    """A cone through a plate along X, Y or Z, every end inside the plate."""
    w = snap(rng.uniform(22, 45), 5)
    d = snap(rng.uniform(22, 45), 5)
    t = snap(rng.uniform(5, 14))
    axis = rng.choice(["x", "y", "z"])
    length = {"x": w, "y": d, "z": t}[axis]
    perpendicular = {"x": (d, t), "y": (w, t), "z": (w, d)}[axis]
    margin = 0.35 * min(perpendicular)
    if margin < 2.0:
        return None
    r_small = snap(rng.uniform(1, min(3.0, margin - 1.0)))
    r_big = snap(rng.uniform(r_small + 0.5, min(4.5, margin)))
    if r_big <= r_small:
        return None
    # The tool runs one millimetre past each face, so the cut through the
    # plate is a clean frustum.
    slope = (r_big - r_small) / length
    r0 = r_small - slope
    r1 = r_big + slope
    if r0 <= 0.2 or r1 <= 0.2:
        return None
    if axis == "x":
        at = [-1.0, d / 2, t / 2]
        height, direction = w + 2.0, [1, 0, 0]
    elif axis == "y":
        at = [w / 2, -1.0, t / 2]
        height, direction = d + 2.0, [0, 1, 0]
    else:
        at = [w / 2, d / 2, -1.0]
        height, direction = t + 2.0, [0, 0, 1]
    ops = [{"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0],
            "line": 1},
           cone_tool("hole", at, direction, r0, r1, height),
           {"id": "part", "op": "cut", "base": "plate", "tools": ["hole"],
            "line": 3}]
    removed = PI * length / 3.0 * (r_small * r_small
                                   + r_small * r_big + r_big * r_big)
    expected = w * d * t - removed
    return {"ops": ops, "result": "part"}, expected, "cone_through_frustum"


def blind_countersink(rng):
    """A conical countersink that stops inside the plate."""
    w = snap(rng.uniform(22, 45), 5)
    d = snap(rng.uniform(22, 45), 5)
    t = snap(rng.uniform(6, 14))
    depth = snap(rng.uniform(2, t - 2))
    if depth < 1.5:
        return None
    margin = 0.35 * min(w, d)
    r_bottom = snap(rng.uniform(1, min(3.0, margin - 2)))
    slope = rng.uniform(0.25, 0.9)
    r_top = r_bottom + slope * depth
    if r_top > margin - 1:
        return None
    x = snap(rng.uniform(0.4 * w, 0.6 * w))
    y = snap(rng.uniform(0.4 * d, 0.6 * d))
    z0 = t - depth
    # The tool reaches past the top face; only the part below z = t cuts.
    height = depth + 1.0
    r_start = r_bottom
    r_end = r_bottom + slope * height
    ops = [{"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0],
            "line": 1},
           cone_tool("sink", [x, y, z0], [0, 0, 1], r_start, r_end, height),
           {"id": "part", "op": "cut", "base": "plate", "tools": ["sink"],
            "line": 3}]
    removed = PI * depth / 3.0 * (r_bottom * r_bottom
                                  + r_bottom * r_top + r_top * r_top)
    expected = w * d * t - removed
    return {"ops": ops, "result": "part"}, expected, "cone_blind_countersink"


def cone_breaks_wall(rng):
    """A cone wide enough to break out of a side wall: OCCT is the reference."""
    w = snap(rng.uniform(20, 40), 5)
    d = snap(rng.uniform(20, 40), 5)
    t = snap(rng.uniform(6, 14))
    margin = snap(rng.uniform(2.0, 4.0), 0.5)
    r_bottom = snap(rng.uniform(1, 3))
    axis = rng.choice(["z", "x", "y"])
    if axis == "z":
        # A countersink near a wall, its top radius past the wall.
        slope = rng.uniform(0.7, 1.6)
        r_top = r_bottom + slope * (t + 1.0)
        if r_top <= margin:
            r_top = margin + 1.0
        x = margin
        y = snap(rng.uniform(0.35 * d, 0.65 * d))
        at, direction, height = [x, y, -1.0], [0, 0, 1], t + 2.0
        r_start = r_bottom
        r_end = r_bottom + (r_top - r_bottom) * (height / (t + 1.0))
    elif axis == "x":
        # A tapered bore along X, off centre so its wide end leaves through +z.
        z = t - margin
        y = snap(rng.uniform(0.35 * d, 0.65 * d))
        at, direction, height = [-1.0, y, z], [1, 0, 0], w + 2.0
        r_start = snap(rng.uniform(1, 3))
        r_end = r_start + snap(rng.uniform(2, 5))
        if z + r_end <= t - 0.5:
            return None
    else:
        x = w - margin
        z = snap(rng.uniform(0.4 * t, 0.6 * t))
        at, direction, height = [x, -1.0, z], [0, 1, 0], d + 2.0
        r_start = snap(rng.uniform(1, 3))
        r_end = r_start + snap(rng.uniform(2, 5))
        if x + r_end <= w - 0.5:
            return None
    ops = [{"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0],
            "line": 1},
           cone_tool("hole", at, direction, r_start, r_end, height),
           {"id": "part", "op": "cut", "base": "plate", "tools": ["hole"],
            "line": 3}]
    angle = rng.choice([0, 30, 45, 60, 90, 120, 135, 150, 180, 210, 225,
                        240, 270, 300, 315, 330])
    if angle:
        matrix = ((math.cos(math.radians(angle)), -math.sin(math.radians(angle)), 0.0),
                  (math.sin(math.radians(angle)), math.cos(math.radians(angle)), 0.0),
                  (0.0, 0.0, 1.0))
        import parts_extra
        recipe = parts_extra.transform_recipe({"ops": ops, "result": "part"},
                                              matrix)
    else:
        recipe = {"ops": ops, "result": "part"}
    return recipe, None, "cone_wall_breakout"


def countersink_case(rng):
    return rng.choice([axis_frustum_cone, axis_frustum_cone, blind_countersink,
                       cone_breaks_wall])(rng)


# ---------------------------------------------------------------- cones on axes

def axis_cone_fuse(rng):
    """A cone sunk half a millimetre into a box along X, Y or Z.

    Sinking the base keeps the fuse from being a face-only contact. The overlap
    of the cone's base slice with the box is a frustum, so the union volume is
    still exact: box + cone - that slice.
    """
    w = snap(rng.uniform(20, 45), 5)
    d = snap(rng.uniform(20, 45), 5)
    t = snap(rng.uniform(5, 14))
    axis = rng.choice(["z", "x", "y"])
    height = snap(rng.uniform(4, 15))
    margin = 0.30 * min({"z": (w, d), "x": (d, t), "y": (w, t)}[axis])
    r_big = snap(rng.uniform(1.5, min(5.0, margin)))
    r_small = snap(rng.uniform(0.0, r_big))
    if r_big <= r_small:
        return None
    sink = 0.5
    if axis == "z":
        at = [w / 2, d / 2, t - sink]
        direction = [0, 0, 1]
    elif axis == "x":
        at = [w - sink, d / 2, t / 2]
        direction = [1, 0, 0]
    else:
        at = [w / 2, d - sink, t / 2]
        direction = [0, 1, 0]
    r_slice = r_big + (r_small - r_big) * (sink / height)
    overlap = PI * sink / 3.0 * (r_big * r_big + r_big * r_slice
                                 + r_slice * r_slice)
    ops = [{"id": "body", "op": "box", "size": [w, d, t], "at": [0, 0, 0],
            "line": 1},
           cone_tool("nose", at, direction, r_big, r_small, height),
           {"id": "part", "op": "fuse", "base": "body", "tools": ["nose"],
            "line": 3}]
    expected = w * d * t + PI * height / 3.0 * (
        r_big * r_big + r_big * r_small + r_small * r_small) - overlap
    return {"ops": ops, "result": "part"}, expected, "cone_axis_fuse"


def tilted_cone_cut(rng):
    """A random-direction cone through a box: elliptical and hyperbolic sections."""
    w = snap(rng.uniform(18, 38), 5)
    d = snap(rng.uniform(18, 38), 5)
    t = snap(rng.uniform(5, 14))
    direction = [rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(-1, 1)]
    length = math.sqrt(sum(v * v for v in direction))
    if length < 0.2:
        return None
    direction = [v / length for v in direction]
    centre = [w / 2, d / 2, t / 2]
    span = 2.0 * math.sqrt(w * w + d * d + t * t)
    at = [centre[i] - direction[i] * span / 2 for i in range(3)]
    r_small = snap(rng.uniform(0.5, 1.5))
    r_big = snap(rng.uniform(r_small + 1.0, min(4.0, 0.4 * min(w, d))))
    ops = [{"id": "body", "op": "box", "size": [w, d, t], "at": [0, 0, 0],
            "line": 1},
           cone_tool("hole", at, direction, r_small, r_big, span),
           {"id": "part", "op": "cut", "base": "body", "tools": ["hole"],
            "line": 3}]
    return {"ops": ops, "result": "part"}, None, "cone_tilted_cut"


def axis_cone_case(rng):
    return rng.choice([axis_cone_fuse, axis_cone_fuse, tilted_cone_cut])(rng)
