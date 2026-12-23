"""Whole printable parts, modelled the way a designer models them for FDM.

Every family here is a complete part with a purpose, not a random primitive:
enclosures with lids and screw posts, brackets with ribs and gussets, gears and
sprockets with polygonal teeth and bores, hinges, pipe fittings, knobs with
knurls, heat sinks, cable clips and phone stands. Each family draws three to
six random parameters (wall thickness, tooth count, fin height, ...), keeps the
features apart by construction, and often finishes with a fillet or chamfer on
a named edge.

Volume conventions
------------------
`make_part` returns `(recipe, expected_volume, family)`, and the difftest
checks `expected_volume` against both kernels. A closed form is used only when
it is exact by construction: bosses stand on a plate, holes are strictly inside
the material, tools never overlap each other, and the only subtractions are
whole cylinders or prisms. Families whose boolean overlap is not a simple
count (an elbow of two intersecting cylinders, a hinge barrel half buried in a
leaf, a clamp ear merged into a ring) leave the volume `None`; OCCT is the
reference there, exactly like `feature_after_boolean` in `parts.py`.

A blend drops the closed form too: a fillet on a fused body changes the volume
by an amount that depends on which faces meet, and guessing it would only
create BOTH_WRONG noise. What still matters is that both kernels agree after
the blend.

Geometry conventions
--------------------
- Parts are built with their base on `z = 0`, ready to print, unless the vector
  is explicitly something else (a bore through a wall, a bent pipe).
- Polygons are given in world coordinates. `prism` extrudes along its `vector`;
  `_orient` flips the winding when the Newell normal points against the vector
  so that the reference side, which extrudes in polygon order, also gets a
  positive solid.
- A cut tool that pierces a plate starts one millimetre below it and ends one
  millimetre above it. A blind hole starts at the surface it opens on.
- A blend is named by a point that lies on exactly one edge: a box corner at
  mid-height, the middle of a top edge, or a circle rim away from a seam.
"""
import math

import parts

TAU = 2.0 * math.pi
snap = parts.snap


# ---------------------------------------------------------------- helpers

def cyl(name, radius, height, at, direction=(0, 0, 1)):
    return parts.cylinder(name, radius, height, at, direction)


def blaze(name, base, kind, size, edges):
    key = "radius" if kind == "fillet" else "distance"
    return {"id": name, "op": kind, "base": base, key: size, "edges": edges}


def auto(name, base, kind, size, rng, count=1):
    return blaze(name, base, kind, size,
                 {"auto": count, "seed": rng.randrange(10 ** 6)})


def near(x, y, z):
    return {"near": [round(x, 9), round(y, 9), round(z, 9)]}


def orient(points, vector):
    """Reverse a polygon so its Newell normal points with `vector`."""
    nx = ny = nz = 0.0
    count = len(points)
    for i in range(count):
        x1, y1, z1 = points[i]
        x2, y2, z2 = points[(i + 1) % count]
        nx += (y1 - y2) * (z1 + z2)
        ny += (z1 - z2) * (x1 + x2)
        nz += (x1 - x2) * (y1 + y2)
    if nx * vector[0] + ny * vector[1] + nz * vector[2] < 0.0:
        return list(reversed(points))
    return list(points)


def prism_x(pts_yz, x0, depth):
    """A polygon in the plane x = x0, extruded along +X."""
    points = [[x0, y, z] for y, z in pts_yz]
    return orient(points, [depth, 0, 0])


def prism_y(pts_xz, y0, depth):
    """A polygon in the plane y = y0, extruded along +Y."""
    points = [[x, y0, z] for x, z in pts_xz]
    return orient(points, [0, depth, 0])


def shoelace(points):
    total = 0.0
    count = len(points)
    for i in range(count):
        x1, y1 = points[i][0], points[i][1]
        x2, y2 = points[(i + 1) % count][0], points[(i + 1) % count][1]
        total += x1 * y2 - x2 * y1
    return abs(total) * 0.5


def revolve_volume(profile):
    """Solid of revolution of an (x, z) polygon about the Z axis, by Pappus.

    Every triangle of the fan from the origin contributes its signed area times
    the x of its centroid; the fan is valid for any simple polygon with x >= 0
    that does not cross the axis.
    """
    total = 0.0
    count = len(profile)
    for i in range(count):
        x1, z1 = profile[i]
        x2, z2 = profile[(i + 1) % count]
        area = 0.5 * (x1 * z2 - x2 * z1)
        total += area * (x1 + x2) / 3.0
    return abs(TAU * total)


def rim_chamfer(radius, cut):
    """Volume removed by chamfering an outer circular rim, by Pappus."""
    return math.pi * (radius - cut / 3.0) * cut * cut


def hole_chamfer(radius, cut):
    """Volume removed by chamfering the rim of a bore, by Pappus."""
    return math.pi * (radius + cut / 3.0) * cut * cut


def disc(radius, depth):
    return math.pi * radius * radius * depth


def hex_area(circumradius):
    return 1.5 * math.sqrt(3.0) * circumradius * circumradius


# ---------------------------------------------------------------- enclosures

def enclosure_case(rng):
    """A box with a lid seat, four screw posts and blind screw holes."""
    w = snap(rng.uniform(56, 110), 2)
    d = snap(rng.uniform(40, 80), 2)
    h = snap(rng.uniform(24, 50), 2)
    t = snap(rng.uniform(1.6, 2.8), 0.2)
    rp = snap(rng.uniform(2.8, 4.5), 0.5)
    inset = t + rp + 1.5
    if inset * 2 + 2 > min(w, d) or 3 * t > h:
        return None
    hp = snap(h * rng.uniform(0.45, 0.8), 1)
    if hp < 6 or hp > h - t - 2:
        return None
    rh = snap(rp * rng.uniform(0.32, 0.45), 0.5)
    if rh < 1 or rh > rp - 1.2:
        return None
    depth = snap(rng.uniform(3, min(hp - 2, 8)), 0.5)
    if depth < 2:
        return None
    ops = [parts.box("outer", [w, d, h], [-w / 2, -d / 2, 0]),
           {"id": "body", "op": "shell", "base": "outer", "thickness": t,
            "open_faces": [near(0, 0, h)]}]
    posts = []
    centres = []
    for i, sx in enumerate((-1, 1)):
        for j, sy in enumerate((-1, 1)):
            x = sx * (w / 2 - inset)
            y = sy * (d / 2 - inset)
            name = "p%d%d" % (i, j)
            ops.append(cyl(name, rp, hp, [x, y, t]))
            posts.append(name)
            centres.append((x, y))
    ops.append(parts.fuse("posted", "body", posts))
    tools = []
    for index, (x, y) in enumerate(centres):
        name = "h%d" % index
        ops.append(cyl(name, rh, depth + 1, [x, y, t + hp - depth]))
        tools.append(name)
    ops.append(parts.cut("part", "posted", tools))
    shell = w * d * h - (w - 2 * t) * (d - 2 * t) * (h - t)
    expected = shell + 4 * (disc(rp, hp) - disc(rh, depth))
    return parts.finish(ops, "enclosure_case"), expected, "enclosure_case"


def enclosure_lid(rng):
    """The matching lid: a cap with a top plate drilled for the posts."""
    w = snap(rng.uniform(56, 110), 2)
    d = snap(rng.uniform(40, 80), 2)
    h = snap(rng.uniform(6, 11), 1)
    t = snap(rng.uniform(1.6, 2.6), 0.2)
    rp = snap(rng.uniform(3.2, 4.5), 0.5)
    if 3 * t > h or w < 30 or d < 30:
        return None
    inset = t + rp + 1.5
    if inset * 2 + 4 > min(w, d):
        return None
    rh = snap(rp * rng.uniform(0.3, 0.42), 0.5)
    rb = rh + snap(rng.uniform(0.8, 1.6), 0.5)
    cb = snap(rng.uniform(0.6, 1.2), 0.2)
    if 2 * cb >= t or rb >= rp - 0.8:
        return None
    ops = [parts.box("outer", [w, d, h], [-w / 2, -d / 2, 0]),
           {"id": "body", "op": "shell", "base": "outer", "thickness": t,
            "open_faces": [near(0, 0, 0)]}]
    tools = []
    centres = []
    for i, sx in enumerate((-1, 1)):
        for j, sy in enumerate((-1, 1)):
            x = sx * (w / 2 - inset)
            y = sy * (d / 2 - inset)
            centres.append((x, y))
            tools.append("h%d%d" % (i, j))
            ops.append(cyl(tools[-1], rh, t + 2, [x, y, h - t - 1]))
    for index, (x, y) in enumerate(centres):
        name = "c%d" % index
        ops.append(cyl(name, rb, cb + 1, [x, y, h - cb]))
        tools.append(name)
    ops.append(parts.cut("drilled", "body", tools[:4]))
    ops.append(parts.cut("part", "drilled", tools[4:]))
    expected = (w * d * h - (w - 2 * t) * (d - 2 * t) * (h - t)
                - 4 * disc(rh, t) - 4 * (disc(rb, cb) - disc(rh, cb)))
    return parts.finish(ops, "enclosure_lid"), expected, "enclosure_lid"


def case_window(rng):
    """A case wall with a connector window and three vent slots cut through."""
    w = snap(rng.uniform(50, 100), 2)
    d = snap(rng.uniform(40, 70), 2)
    h = snap(rng.uniform(26, 45), 2)
    t = snap(rng.uniform(1.8, 3), 0.2)
    win_w = snap(rng.uniform(12, min(24, w / 3)), 1)
    win_h = snap(rng.uniform(7, min(14, h / 3)), 1)
    z0 = snap(rng.uniform(t + 2, h - win_h - 3), 1)
    slot_w = snap(rng.uniform(3, 6), 0.5)
    slot_h = snap(rng.uniform(1.5, 2.5), 0.5)
    gap = snap(rng.uniform(2, 5), 0.5)
    if z0 < t + 1.5 or z0 + win_h > h - 2:
        return None
    if win_w + 2 * slot_w + 2 * gap > w - 8:
        return None
    ops = [parts.box("outer", [w, d, h], [-w / 2, -d / 2, 0]),
           {"id": "body", "op": "shell", "base": "outer", "thickness": t,
            "open_faces": [near(0, 0, h)]},
           parts.box("window", [win_w, t + 2, win_h],
                     [-win_w / 2, -d / 2 - 1, z0])]
    tools = ["window"]
    removed = win_w * t * win_h
    for index in range(3):
        x = -win_w / 2 - gap - slot_w * (index + 1) - gap * index
        if x - slot_w / 2 < -w / 2 + 3:
            return None
        name = "v%d" % index
        ops.append(parts.box(name, [slot_w, t + 2, slot_h],
                             [x, -d / 2 - 1, z0 + win_h / 2 - slot_h / 2]))
        tools.append(name)
        removed += slot_w * t * slot_h
    ops.append(parts.cut("part", "body", tools))
    expected = (w * d * h - (w - 2 * t) * (d - 2 * t) * (h - t) - removed)
    return parts.finish(ops, "case_window"), expected, "case_window"


def vented_case(rng):
    """A case whose wall is a vent grille, with the outer corners rounded."""
    w = snap(rng.uniform(55, 100), 2)
    d = snap(rng.uniform(40, 75), 2)
    h = snap(rng.uniform(26, 48), 2)
    t = snap(rng.uniform(1.8, 2.6), 0.2)
    slot_w = snap(rng.uniform(2.2, 4), 0.2)
    slot_h = snap(rng.uniform(8, min(18, h - 2 * t - 6)), 1)
    count = rng.choice([5, 6, 7])
    span = rng.uniform(0.5, 0.75) * (w - 10)
    step = span / (count - 1)
    if step < slot_w + 3 or slot_h < 4:
        return None
    z0 = snap((h - slot_h) / 2, 1)
    if z0 < t + 2:
        return None
    ops = [parts.box("outer", [w, d, h], [-w / 2, -d / 2, 0]),
           {"id": "body", "op": "shell", "base": "outer", "thickness": t,
            "open_faces": [near(0, 0, h)]}]
    tools = []
    for index in range(count):
        x = -span / 2 + index * step
        name = "v%d" % index
        ops.append(parts.box(name, [slot_w, t + 2, slot_h],
                             [x - slot_w / 2, -d / 2 - 1, z0]))
        tools.append(name)
    ops.append(parts.cut("vented", "body", tools))
    r = snap(min(0.6 * t, 2.0), 0.1)
    edges = [near(-w / 2, -d / 2, h / 2), near(w / 2, -d / 2, h / 2),
             near(w / 2, d / 2, h / 2), near(-w / 2, d / 2, h / 2)]
    ops.append(blaze("part", "vented", "fillet", r, edges))
    return parts.finish(ops, "vented_case"), None, "vented_case"


def standoff_plate(rng):
    """A mounting plate with four standoffs, a centre hole and chamfered edges."""
    w = snap(rng.uniform(60, 120), 5)
    d = snap(rng.uniform(45, 90), 5)
    t = snap(rng.uniform(4, 7), 0.5)
    rp = snap(rng.uniform(3, 5.5), 0.5)
    hp = snap(rng.uniform(5, 16), 1)
    rh = snap(rp * rng.uniform(0.3, 0.45), 0.5)
    inset = rp + 6
    if inset * 2 + 4 > min(w, d) or rh < 1:
        return None
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    posts = []
    centres = []
    for i, sx in enumerate((-1, 1)):
        for j, sy in enumerate((-1, 1)):
            x = sx * (w / 2 - inset)
            y = sy * (d / 2 - inset)
            name = "p%d%d" % (i, j)
            ops.append(cyl(name, rp, hp, [x, y, t]))
            posts.append(name)
            centres.append((x, y))
    ops.append(parts.fuse("posted", "plate", posts))
    tools = []
    for index, (x, y) in enumerate(centres):
        name = "h%d" % index
        ops.append(cyl(name, rh, t + hp + 2, [x, y, -1]))
        tools.append(name)
    ops.append(cyl("centre", snap(rng.uniform(3, 6), 0.5), t + 2, [0, 0, -1]))
    tools.append("centre")
    ops.append(parts.cut("drilled", "posted", tools))
    c = snap(rng.uniform(0.4, 0.9), 0.1)
    ops.append(blaze("part", "drilled", "chamfer", c,
                     [near(0, -d / 2, t), near(0, d / 2, t)]))
    return parts.finish(ops, "standoff_plate"), None, "standoff_plate"


def motor_mount(rng):
    """A NEMA-style motor plate: bore, four slots, four standoffs."""
    w = snap(rng.uniform(65, 100), 5)
    d = w
    t = snap(rng.uniform(4, 6), 0.5)
    rp = snap(rng.uniform(2.6, 4), 0.5)
    hp = snap(rng.uniform(4, 10), 1)
    rb = snap(rng.uniform(9, 14), 0.5)
    slot_l = snap(rng.uniform(5, 8), 0.5)
    slot_w = snap(rng.uniform(2.4, 4), 0.2)
    offset = rb + 5 + slot_l / 2
    inset = rp + 6
    if offset + slot_l / 2 + 3 > w / 2 - inset or 3 * rp > w / 2 - 8:
        return None
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    posts = []
    for i, sx in enumerate((-1, 1)):
        for j, sy in enumerate((-1, 1)):
            name = "p%d%d" % (i, j)
            ops.append(cyl(name, rp, hp, [sx * (w / 2 - inset),
                                          sy * (d / 2 - inset), t]))
            posts.append(name)
    ops.append(parts.fuse("posted", "plate", posts))
    ops.append(cyl("bore", rb, t + 2, [0, 0, -1]))
    tools = ["bore"]
    for index, (cx, cy) in enumerate(((offset, 0), (-offset, 0),
                                      (0, offset), (0, -offset))):
        name = "s%d" % index
        if index < 2:
            size = [slot_l, slot_w]
        else:
            size = [slot_w, slot_l]
        ops.append(parts.box(name, [size[0], size[1], t + 2],
                             [cx - size[0] / 2, cy - size[1] / 2, -1]))
        tools.append(name)
    ops.append(parts.cut("part", "posted", tools))
    expected = (w * d * t + 4 * disc(rp, hp) - disc(rb, t)
                - 4 * slot_l * slot_w * t)
    return parts.finish(ops, "motor_mount"), expected, "motor_mount"


# ---------------------------------------------------------------- brackets

def l_bracket(rng):
    """An L bracket with a triangular gusset and four mounting holes."""
    w = snap(rng.uniform(50, 100), 5)
    d = snap(rng.uniform(35, 70), 5)
    tb = snap(rng.uniform(4, 7), 0.5)
    tw = snap(rng.uniform(4, 7), 0.5)
    hw = snap(rng.uniform(25, 60), 5)
    gl = snap(rng.uniform(10, min(22, d - tw - 8)), 0.5)
    gh = snap(rng.uniform(10, min(24, hw - 8)), 0.5)
    gt = snap(rng.uniform(2.5, 4), 0.5)
    rh = snap(rng.uniform(1.6, 2.6), 0.2)
    rw = snap(rng.uniform(1.6, 2.4), 0.2)
    if gl < 5 or gh < 5 or gt + 4 > w:
        return None
    if d / 2 < rh + 4 or w / 4 < rh + 4:
        return None
    ops = [parts.box("plate", [w, d, tb], [-w / 2, -d / 2, 0]),
           parts.box("wall", [w, tw, hw], [-w / 2, -d / 2, tb]),
           {"id": "gusset", "op": "prism",
            "polygon": prism_x([(-d / 2 + tw, tb),
                                (-d / 2 + tw + gl, tb),
                                (-d / 2 + tw, tb + gh)], -gt / 2, gt),
            "vector": [gt, 0, 0]}]
    ops.append(parts.fuse("body", "plate", ["wall", "gusset"]))
    tools = []
    for index, sx in enumerate((-1, 1)):
        name = "b%d" % index
        ops.append(cyl(name, rh, tb + 2, [sx * w / 4, d / 4, -1]))
        tools.append(name)
        name = "w%d" % index
        ops.append(cyl(name, rw, tw + 2,
                       [sx * w / 4, -d / 2 - 1, tb + hw - rw - 3],
                       [0, 1, 0]))
        tools.append(name)
    ops.append(parts.cut("part", "body", tools))
    expected = (w * d * tb + w * tw * hw + 0.5 * gl * gh * gt
                - 2 * disc(rh, tb) - 2 * disc(rw, tw))
    return parts.finish(ops, "l_bracket"), expected, "l_bracket"


def u_bracket(rng):
    """A U channel: a base with two walls and a cross hole through both."""
    w = snap(rng.uniform(50, 100), 5)
    d = snap(rng.uniform(40, 80), 5)
    tb = snap(rng.uniform(4, 7), 0.5)
    tw = snap(rng.uniform(4, 7), 0.5)
    hw = snap(rng.uniform(20, 45), 5)
    rh = snap(rng.uniform(1.8, 3), 0.2)
    rb = snap(rng.uniform(1.8, 2.8), 0.2)
    if 2 * tw + 4 * rh + 8 > d or hw < 2 * rb + 6:
        return None
    ops = [parts.box("base", [w, d, tb], [-w / 2, -d / 2, 0]),
           parts.box("wall0", [w, tw, hw], [-w / 2, -d / 2, tb]),
           parts.box("wall1", [w, tw, hw], [-w / 2, d / 2 - tw, tb]),
           parts.fuse("body", "base", ["wall0", "wall1"])]
    tools = []
    for index, sx in enumerate((-1, 1)):
        name = "b%d" % index
        ops.append(cyl(name, rh, tb + 2, [sx * w / 4, 0, -1]))
        tools.append(name)
    ops.append(cyl("x", rb, d + 2, [0, -d / 2 - 1, tb + hw / 2], [0, 1, 0]))
    tools.append("x")
    ops.append(parts.cut("part", "body", tools))
    expected = (w * d * tb + 2 * w * tw * hw
                - 2 * disc(rh, tb) - 2 * disc(rb, tw))
    return parts.finish(ops, "u_bracket"), expected, "u_bracket"


def z_bracket(rng):
    """A Z bracket swept from a single profile, with four mounting holes."""
    w = snap(rng.uniform(45, 90), 5)
    t = snap(rng.uniform(4, 6), 0.5)
    d1 = snap(rng.uniform(25, 45), 5)
    d2 = snap(rng.uniform(20, 40), 5)
    h = snap(rng.uniform(35, 80), 5)
    rh = snap(rng.uniform(1.6, 2.4), 0.2)
    if d1 < 3 * rh + 6 or d2 < 3 * rh + 6 or h < 3 * t + 6:
        return None
    profile = [(-t / 2, 0), (d1, 0), (d1, t), (t / 2, t), (t / 2, h),
               (-d2, h), (-d2, h - t), (-t / 2, h - t)]
    ops = [{"id": "body", "op": "prism",
            "polygon": prism_x(profile, -w / 2, w), "vector": [w, 0, 0]}]
    tools = []
    for index, sx in enumerate((-1, 1)):
        name = "b%d" % index
        ops.append(cyl(name, rh, t + 2, [sx * w / 4, d1 * 0.62, -1]))
        tools.append(name)
        name = "t%d" % index
        ops.append(cyl(name, rh, t + 2,
                       [sx * w / 4, -d2 * 0.62, h - t - 1]))
        tools.append(name)
    ops.append(parts.cut("part", "body", tools))
    area = t * (d1 + d2 + h - t)
    expected = area * w - 4 * disc(rh, t)
    return parts.finish(ops, "z_bracket"), expected, "z_bracket"


def ribbed_mount(rng):
    """A plate with a back wall, three triangular ribs and a chamfered wall top."""
    w = snap(rng.uniform(60, 110), 5)
    d = snap(rng.uniform(45, 80), 5)
    t = snap(rng.uniform(4, 7), 0.5)
    tw = snap(rng.uniform(3, 5), 0.5)
    hw = snap(rng.uniform(22, 48), 2)
    count = rng.choice([2, 3, 4])
    rib_t = snap(rng.uniform(2, 3.5), 0.5)
    depth = snap(rng.uniform(10, min(26, d - tw - 10)), 1)
    height = snap(hw * rng.uniform(0.55, 0.85), 1)
    rh = snap(rng.uniform(1.6, 2.4), 0.2)
    span = (w - 16) / count
    if depth < 6 or height < 6 or 2 * rh + 6 > span:
        return None
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0]),
           parts.box("wall", [w, tw, hw], [-w / 2, -d / 2, t])]
    ribs = []
    for index in range(count):
        x = -w / 2 + 8 + index * span
        name = "r%d" % index
        triangle = prism_x([(-d / 2 + tw, t), (-d / 2 + tw + depth, t),
                            (-d / 2 + tw, t + height)], x - rib_t / 2, rib_t)
        ops.append({"id": name, "op": "prism", "polygon": triangle,
                    "vector": [rib_t, 0, 0]})
        ribs.append(name)
    ops.append(parts.fuse("body", "plate", ["wall"] + ribs))
    tools = []
    for index, sx in enumerate((-1, 1)):
        name = "h%d" % index
        ops.append(cyl(name, rh, t + 2, [sx * w / 4, d / 4, -1]))
        tools.append(name)
    ops.append(parts.cut("drilled", "body", tools))
    c = snap(rng.uniform(0.4, 0.8), 0.1)
    ops.append(blaze("part", "drilled", "chamfer", c,
                     [near(0, -d / 2, t + hw), near(0, -d / 2 + tw, t + hw)]))
    return parts.finish(ops, "ribbed_mount"), None, "ribbed_mount"


def corner_gusset(rng):
    """A corner bracket with one gusset, a lightening slot and two holes."""
    w = snap(rng.uniform(50, 90), 5)
    d = snap(rng.uniform(40, 70), 5)
    t = snap(rng.uniform(4, 7), 0.5)
    tw = snap(rng.uniform(4, 6), 0.5)
    hw = snap(rng.uniform(28, 55), 2)
    gl = snap(rng.uniform(12, min(24, d - tw - 10)), 1)
    gh = snap(rng.uniform(12, min(26, hw - 10)), 1)
    gt = snap(rng.uniform(3, 5), 0.5)
    slot_w = snap(rng.uniform(4, 7), 0.5)
    # The upper bound can fall below 10, and uniform(10, small) would then
    # return values above the plate edge; clamp so the slot stays on the plate.
    slot_max = d - tw - gl - 8
    slot_l = min(snap(rng.uniform(10, min(20, slot_max)), 1), slot_max)
    rh = snap(rng.uniform(1.6, 2.4), 0.2)
    if gl < 6 or gh < 6 or slot_l < 5:
        return None
    slot_x = w / 4
    if slot_x + slot_w / 2 > w / 2 - 5:
        return None
    # The slot and the mounting hole on the same side must stay apart; the
    # closed form subtracts both in full, so an overlap would be counted twice.
    if slot_x + slot_w / 2 + rh + 1 > w / 2 - 8:
        return None
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0]),
           parts.box("wall", [w, tw, hw], [-w / 2, -d / 2, t]),
           {"id": "gusset", "op": "prism",
            "polygon": prism_x([(-d / 2 + tw, t),
                                (-d / 2 + tw + gl, t),
                                (-d / 2 + tw, t + gh)], -gt / 2, gt),
            "vector": [gt, 0, 0]}]
    ops.append(parts.fuse("body", "plate", ["wall", "gusset"]))
    slot_y0 = -d / 2 + tw + gl + 4
    ops.append(parts.box("slot", [slot_w, slot_l, t + 2],
                         [slot_x - slot_w / 2, slot_y0, -1]))
    tools = ["slot"]
    for index, (x, y) in enumerate(((-w / 2 + 8, d / 2 - 8),
                                    (w / 2 - 8, d / 2 - 8))):
        name = "h%d" % index
        ops.append(cyl(name, rh, t + 2, [x, y, -1]))
        tools.append(name)
    ops.append(parts.cut("part", "body", tools))
    expected = (w * d * t + w * tw * hw + 0.5 * gl * gh * gt
                - slot_w * slot_l * t - 2 * disc(rh, t))
    return parts.finish(ops, "corner_gusset"), expected, "corner_gusset"


# ---------------------------------------------------------------- gears

def _tooth_polygon(count, root, tip, gap, tip_gap, phase=0.0):
    points = []
    step = TAU / count
    for index in range(count):
        a = phase + index * step
        points.append([root * math.cos(a - gap), root * math.sin(a - gap), 0])
        points.append([tip * math.cos(a - tip_gap), tip * math.sin(a - tip_gap), 0])
        points.append([tip * math.cos(a + tip_gap), tip * math.sin(a + tip_gap), 0])
        points.append([root * math.cos(a + gap), root * math.sin(a + gap), 0])
    return points


def spur_gear(rng):
    """A spur gear cut from a polygonal tooth outline, with a central bore."""
    teeth = rng.choice([10, 11, 12, 14, 16, 18])
    tip = snap(rng.uniform(14, 30), 0.5)
    tooth_h = snap(rng.uniform(3, 5.5), 0.5)
    root = tip - tooth_h
    t = snap(rng.uniform(5, 12), 0.5)
    bore = snap(rng.uniform(3, 6), 0.5)
    step = TAU / teeth
    gap = 0.5 * step * rng.uniform(0.52, 0.62)
    tip_gap = 0.5 * step * rng.uniform(0.22, 0.32)
    if root - bore < 3.5 or tip - root < 2:
        return None
    polygon = _tooth_polygon(teeth, root, tip, gap, tip_gap,
                             phase=rng.uniform(0, step))
    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": [0, 0, t]},
           cyl("bore", bore, t + 2, [0, 0, -1]),
           parts.cut("part", "body", ["bore"])]
    expected = shoelace(polygon) * t - disc(bore, t)
    return parts.finish(ops, "spur_gear"), expected, "spur_gear"


def sprocket(rng):
    """A chain sprocket: coarse teeth, a bore and four lightening holes."""
    teeth = rng.choice([8, 9, 10, 11, 12])
    tip = snap(rng.uniform(18, 30), 0.5)
    root = tip - snap(rng.uniform(4, 7), 0.5)
    t = snap(rng.uniform(4, 8), 0.5)
    bore = snap(rng.uniform(4, 7), 0.5)
    ring = snap((bore + root) / 2, 0.5)
    hole = snap(rng.uniform(1.8, 3), 0.2)
    step = TAU / teeth
    gap = 0.5 * step * rng.uniform(0.5, 0.58)
    tip_gap = 0.5 * step * rng.uniform(0.3, 0.4)
    if ring - bore < hole + 2.5 or root - ring < hole + 2.5:
        return None
    if 2 * ring * math.sin(math.pi / 4) < 2 * hole + 2:
        return None
    polygon = _tooth_polygon(teeth, root, tip, gap, tip_gap,
                             phase=rng.uniform(0, step))
    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": [0, 0, t]},
           cyl("bore", bore, t + 2, [0, 0, -1])]
    tools = ["bore"]
    for index in range(4):
        angle = TAU * index / 4 + math.pi / 4
        name = "l%d" % index
        ops.append(cyl(name, hole, t + 2,
                       [ring * math.cos(angle), ring * math.sin(angle), -1]))
        tools.append(name)
    ops.append(parts.cut("part", "body", tools))
    expected = (shoelace(polygon) * t - disc(bore, t)
                - 4 * disc(hole, t))
    return parts.finish(ops, "sprocket"), expected, "sprocket"


def ratchet_wheel(rng):
    """A ratchet wheel with slanted teeth, a bore and a chamfered bore rim."""
    teeth = rng.choice([10, 12, 14])
    tip = snap(rng.uniform(16, 28), 0.5)
    root = tip - snap(rng.uniform(3, 5), 0.5)
    t = snap(rng.uniform(5, 10), 0.5)
    bore = snap(rng.uniform(3.5, 6), 0.5)
    lean = rng.uniform(0.55, 0.8)
    step = TAU / teeth
    if root - bore < 3.5:
        return None
    polygon = []
    for index in range(teeth):
        a = index * step
        polygon.append([root * math.cos(a), root * math.sin(a), 0])
        polygon.append([tip * math.cos(a + lean * step),
                        tip * math.sin(a + lean * step), 0])
    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": [0, 0, t]},
           cyl("bore", bore, t + 2, [0, 0, -1]),
           parts.cut("drilled", "body", ["bore"])]
    c = snap(rng.uniform(0.4, 0.7), 0.1)
    ops.append(blaze("part", "drilled", "chamfer", c, [near(0, bore, t)]))
    return parts.finish(ops, "ratchet_wheel"), None, "ratchet_wheel"


def gear_blank(rng):
    """A gear blank: a disc, a hub, a bore and lightening holes."""
    radius = snap(rng.uniform(18, 32), 0.5)
    t = snap(rng.uniform(5, 9), 0.5)
    hub = snap(rng.uniform(6, 10), 0.5)
    hub_h = snap(rng.uniform(5, 12), 0.5)
    bore = snap(rng.uniform(3, 5), 0.5)
    hole = snap(rng.uniform(2, 3.5), 0.2)
    ring = snap((hub + radius) / 2, 0.5)
    count = rng.choice([0, 3, 3, 4])
    if hub <= bore + 2 or ring - hub < hole + 2 or radius - ring < hole + 2:
        return None
    if count and 2 * ring * math.sin(math.pi / count) < 2 * hole + 2:
        count = 0
    ops = [cyl("body", radius, t, [0, 0, 0]),
           cyl("hub", hub, hub_h, [0, 0, t])]
    ops.append(parts.fuse("blank", "body", ["hub"]))
    ops.append(cyl("bore", bore, t + hub_h + 2, [0, 0, -1]))
    tools = ["bore"]
    for index in range(count):
        angle = TAU * index / count
        name = "l%d" % index
        ops.append(cyl(name, hole, t + 2,
                       [ring * math.cos(angle), ring * math.sin(angle), -1]))
        tools.append(name)
    ops.append(parts.cut("part", "blank", tools))
    expected = (disc(radius, t) + disc(hub, hub_h)
                - disc(bore, t + hub_h) - count * disc(hole, t))
    return parts.finish(ops, "gear_blank"), expected, "gear_blank"


def timing_pulley(rng):
    """A flanged pulley with a bore and a radial set-screw hole."""
    body = snap(rng.uniform(12, 22), 0.5)
    flange = body + snap(rng.uniform(2, 4), 0.5)
    t = snap(rng.uniform(5, 10), 0.5)
    height = snap(rng.uniform(16, 30), 0.5)
    bore = snap(rng.uniform(3, 5.5), 0.5)
    set_r = snap(rng.uniform(1, 1.8), 0.1)
    if height < 2 * t + 5 or bore + 1.5 > body or body - bore < set_r + 2.5:
        return None
    if 2 * set_r > height - 2 * t - 3:
        return None
    ops = [cyl("bottom", flange, t, [0, 0, 0]),
           cyl("band", body, height - 2 * t, [0, 0, t]),
           cyl("top", flange, t, [0, 0, height - t]),
           parts.fuse("blank", "bottom", ["band", "top"]),
           cyl("bore", bore, height + 2, [0, 0, -1])]
    ops.append(parts.cut("drilled", "blank", ["bore"]))
    ops.append(cyl("set", set_r, body - bore + 2,
                   [body + 1, 0, height / 2], [-1, 0, 0]))
    ops.append(parts.cut("part", "drilled", ["set"]))
    return parts.finish(ops, "timing_pulley"), None, "timing_pulley"


# ---------------------------------------------------------------- knobs

def _star(count, tip, valley, phase=0.0):
    """A simple star polygon: `count` tips alternating with `count` valleys."""
    points = []
    step = TAU / count
    for index in range(count):
        angle = phase + index * step
        points.append([tip * math.cos(angle), tip * math.sin(angle), 0.0])
        middle = angle + 0.5 * step
        points.append([valley * math.cos(middle), valley * math.sin(middle), 0.0])
    return points


def knurled_knob(rng):
    """A knob whose knurls are the lobes of a star prism, with a bore."""
    radius = snap(rng.uniform(12, 22), 0.5)
    height = snap(rng.uniform(12, 22), 0.5)
    bore = snap(rng.uniform(3, 6), 0.5)
    depth = snap(rng.uniform(0.8, 1.6), 0.1)
    count = rng.choice([18, 22, 26, 30])
    valley = radius - depth
    if radius - bore < 3 or depth >= radius - bore - 2:
        return None
    polygon = _star(count, radius, valley, phase=rng.uniform(0, TAU / count))
    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": [0, 0, height]},
           cyl("hole", bore, height + 2, [0, 0, -1]),
           parts.cut("part", "body", ["hole"])]
    expected = shoelace(polygon) * height - disc(bore, height)
    return parts.finish(ops, "knurled_knob"), expected, "knurled_knob"


def fluted_knob(rng):
    """A deeply fluted knob, with a chamfer on the top bore rim."""
    radius = snap(rng.uniform(14, 24), 0.5)
    height = snap(rng.uniform(10, 18), 0.5)
    bore = snap(rng.uniform(3, 6), 0.5)
    depth = snap(rng.uniform(1.5, 2.6), 0.1)
    count = rng.choice([6, 8, 10])
    c = snap(rng.uniform(0.4, 0.8), 0.1)
    valley = radius - depth
    if radius - bore < 4 or depth >= radius - bore - 2 or c >= 0.5 * height:
        return None
    polygon = _star(count, radius, valley, phase=rng.uniform(0, TAU / count))
    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": [0, 0, height]},
           cyl("hole", bore, height + 2, [0, 0, -1]),
           parts.cut("drilled", "body", ["hole"])]
    ops.append(blaze("part", "drilled", "chamfer", c, [near(0, bore, height)]))
    expected = (shoelace(polygon) * height - disc(bore, height)
                - hole_chamfer(bore, c))
    return parts.finish(ops, "fluted_knob"), expected, "fluted_knob"


# ---------------------------------------------------------------- heat sinks

def heat_sink(rng):
    """A plate with 18 to 22 straight fins, the classic extruded sink."""
    w = snap(rng.uniform(55, 100), 2)
    d = snap(rng.uniform(40, 80), 2)
    tb = snap(rng.uniform(3, 6), 0.5)
    tf = snap(rng.uniform(0.8, 1.6), 0.2)
    hf = snap(rng.uniform(10, 32), 1)
    count = rng.choice([18, 20, 22])
    margin = snap(rng.uniform(3, 6), 1)
    usable = d - 2 * margin
    step = (usable - tf) / (count - 1)
    if step - tf < 0.9 or usable < count * tf:
        return None
    length = w - 8
    ops = [parts.box("base", [w, d, tb], [-w / 2, -d / 2, 0])]
    fins = []
    for index in range(count):
        y = -d / 2 + margin + tf / 2 + index * step
        name = "f%d" % index
        ops.append(parts.box(name, [length, tf, hf], [-length / 2, y - tf / 2, tb]))
        fins.append(name)
    ops.append(parts.fuse("part", "base", fins))
    expected = w * d * tb + count * length * tf * hf
    return parts.finish(ops, "heat_sink"), expected, "heat_sink"


def pin_fin_sink(rng):
    """A plate with a 4 by 4 field of round pin fins."""
    w = snap(rng.uniform(45, 75), 2)
    d = snap(rng.uniform(45, 75), 2)
    tb = snap(rng.uniform(3, 5), 0.5)
    radius = snap(rng.uniform(1.6, 2.6), 0.1)
    height = snap(rng.uniform(8, 20), 1)
    margin = radius + snap(rng.uniform(3, 6), 0.5)
    step = (min(w, d) - 2 * margin) / 3
    if step < 2 * radius + 1.5 or margin * 2 + 3 * step > min(w, d):
        return None
    ops = [parts.box("base", [w, d, tb], [-w / 2, -d / 2, 0])]
    pins = []
    for i in range(4):
        for j in range(4):
            x = -1.5 * step + i * step
            y = -1.5 * step + j * step
            name = "p%d%d" % (i, j)
            ops.append(cyl(name, radius, height, [x, y, tb]))
            pins.append(name)
    ops.append(parts.fuse("part", "base", pins))
    expected = w * d * tb + 16 * disc(radius, height)
    return parts.finish(ops, "pin_fin_sink"), expected, "pin_fin_sink"


def radial_sink(rng):
    """A round sink with twelve radial plate fins."""
    radius = snap(rng.uniform(18, 32), 1)
    tb = snap(rng.uniform(3, 6), 0.5)
    tw = snap(rng.uniform(1.2, 2.2), 0.2)
    hf = snap(rng.uniform(8, 22), 1)
    reach = snap(rng.uniform(3, 8), 0.5)
    r0 = 0.4 * radius
    r1 = radius + reach
    count = 12
    if r1 - r0 < 8:
        return None
    ops = [cyl("base", radius, tb, [0, 0, 0])]
    fins = []
    for index in range(count):
        angle = TAU * index / count
        c, s = math.cos(angle), math.sin(angle)
        corners = [(r0, -tw / 2), (r1, -tw / 2), (r1, tw / 2), (r0, tw / 2)]
        polygon = [[x * c - y * s, x * s + y * c, tb] for x, y in corners]
        name = "f%d" % index
        ops.append({"id": name, "op": "prism", "polygon": polygon,
                    "vector": [0, 0, hf]})
        fins.append(name)
    ops.append(parts.fuse("part", "base", fins))
    expected = disc(radius, tb) + count * (r1 - r0) * tw * hf
    return parts.finish(ops, "radial_sink"), expected, "radial_sink"


def angled_fin_sink(rng):
    """A sink whose ten fins rise in a slant, swept from a trapezoid."""
    w = snap(rng.uniform(60, 100), 2)
    d = snap(rng.uniform(40, 70), 2)
    tb = snap(rng.uniform(3, 5), 0.5)
    tf = snap(rng.uniform(1, 1.8), 0.2)
    h0 = snap(rng.uniform(8, 16), 1)
    h1 = h0 + snap(rng.uniform(4, 14), 1)
    count = 10
    span = w - 16
    step = span / (count - 1)
    if step - tf < 1 or span < 20:
        return None
    length = d - 8
    ops = [parts.box("base", [w, d, tb], [-w / 2, -d / 2, 0])]
    fins = []
    for index in range(count):
        x = -span / 2 + index * step - tf / 2
        polygon = prism_y([(x, tb), (x + tf, tb), (x + tf, tb + h1),
                           (x, tb + h0)], -length / 2, length)
        name = "f%d" % index
        ops.append({"id": name, "op": "prism", "polygon": polygon,
                    "vector": [0, length, 0]})
        fins.append(name)
    ops.append(parts.fuse("part", "base", fins))
    expected = w * d * tb + count * tf * 0.5 * (h0 + h1) * length
    return parts.finish(ops, "angled_fin_sink"), expected, "angled_fin_sink"


# ---------------------------------------------------------------- cable parts

def cable_clip(rng):
    """A cable clip: a plate with an open U slot and a screw hole."""
    w = snap(rng.uniform(30, 55), 2)
    d = snap(rng.uniform(22, 40), 2)
    t = snap(rng.uniform(4, 7), 0.5)
    sw = snap(rng.uniform(8, min(16, w - 12)), 1)
    sl = snap(rng.uniform(10, min(d - 12, 0.55 * d)), 1)
    rh = snap(rng.uniform(1.6, 2.4), 0.2)
    if sl < 5 or d - sl < 2 * rh + 5 or sw > w - 6:
        return None
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0]),
           parts.box("slot", [sw, sl, t + 2], [-sw / 2, d / 2 - sl, -1]),
           cyl("hole", rh, t + 2, [0, -d / 2 + sl / 2 + 1, -1])]
    ops.append(parts.cut("part", "plate", ["slot", "hole"]))
    expected = w * d * t - sw * sl * t - disc(rh, t)
    return parts.finish(ops, "cable_clip"), expected, "cable_clip"


def cable_tie_mount(rng):
    """A saddle for a cable tie: two posts, a bridge and a slot underneath."""
    w = snap(rng.uniform(40, 70), 2)
    d = snap(rng.uniform(26, 45), 2)
    t = snap(rng.uniform(3, 6), 0.5)
    pw = snap(rng.uniform(4, 6), 0.5)
    ph = snap(rng.uniform(8, 14), 1)
    bw = snap(rng.uniform(3, 5), 0.5)
    bh = snap(rng.uniform(3, 5), 0.5)
    sw = snap(rng.uniform(6, 12), 1)
    rh = snap(rng.uniform(1.4, 2.2), 0.2)
    px = w / 4
    bridge = 2 * px - pw
    if bridge < 6 or ph < bh + 2 or d < 2 * rh + 8:
        return None
    if w / 4 - 5 - pw / 2 < rh + 1.5:
        return None
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, 0]),
           parts.box("p0", [pw, pw, ph], [-px - pw / 2, -pw / 2, t]),
           parts.box("p1", [pw, pw, ph], [px - pw / 2, -pw / 2, t]),
           parts.box("bridge", [bridge, bw, bh],
                     [-bridge / 2, -bw / 2, t + ph - bh])]
    ops.append(parts.fuse("body", "plate", ["p0", "p1", "bridge"]))
    ops.append(parts.box("slot", [bridge, sw, t + 2], [-bridge / 2, -sw / 2, -1]))
    tools = ["slot"]
    for index, sx in enumerate((-1, 1)):
        name = "h%d" % index
        ops.append(cyl(name, rh, t + 2, [sx * (w / 2 - 5), -d / 4, -1]))
        tools.append(name)
    ops.append(parts.cut("part", "body", tools))
    expected = (w * d * t + 2 * pw * pw * ph + bridge * bw * bh
                - bridge * sw * t - 2 * disc(rh, t))
    return parts.finish(ops, "cable_tie_mount"), expected, "cable_tie_mount"


def cable_comb(rng):
    """A comb of eight cable separators on a base with a mounting tab."""
    w = snap(rng.uniform(55, 85), 5)
    d = snap(rng.uniform(30, 55), 5)
    t = snap(rng.uniform(4, 6), 0.5)
    ww = snap(rng.uniform(1.2, 2.2), 0.2)
    hh = snap(rng.uniform(8, 22), 1)
    count = 8
    margin = snap(rng.uniform(3, 6), 1)
    tab = 14.0
    c = snap(rng.uniform(0.3, 0.6), 0.1)
    rh = snap(rng.uniform(1.3, 2), 0.1)
    step = (w - 8) / (count - 1)
    if step - ww < 1.5 or d - 2 * margin < 10 or c >= 0.4 * t:
        return None
    if 2 * rh + 6 > d or tab < 2 * rh + 6:
        return None
    ops = [parts.box("base", [w + tab, d, t], [-w / 2, -d / 2, 0])]
    walls = []
    for index in range(count):
        x = -w / 2 + 4 + index * step
        name = "w%d" % index
        ops.append(parts.box(name, [ww, d - 2 * margin, hh],
                             [x - ww / 2, -d / 2 + margin, t]))
        walls.append(name)
    ops.append(parts.fuse("combed", "base", walls))
    tools = []
    for index, sy in enumerate((-1, 1)):
        name = "h%d" % index
        ops.append(cyl(name, rh, t + 2, [w / 2 + tab / 2, sy * d / 4, -1]))
        tools.append(name)
    ops.append(parts.cut("drilled", "combed", tools))
    ops.append(blaze("part", "drilled", "chamfer", c,
                     [near(w / 2 + tab / 2, -d / 2, t),
                      near(w / 2 + tab / 2, d / 2, t)]))
    expected = ((w + tab) * d * t + count * ww * (d - 2 * margin) * hh
                - 2 * disc(rh, t) - c * c * (w + tab))
    return parts.finish(ops, "cable_comb"), expected, "cable_comb"


# ---------------------------------------------------------------- stands

def phone_stand(rng):
    """A phone stand: a base, a leaning back rest, a front lip and a cable slot."""
    w = snap(rng.uniform(75, 110), 5)
    d = snap(rng.uniform(55, 85), 5)
    t = snap(rng.uniform(4, 6), 0.5)
    bw = snap(0.55 * w, 5)
    hb = snap(rng.uniform(55, 95), 5)
    bt = snap(rng.uniform(4, 7), 0.5)
    lean = snap(rng.uniform(8, 20), 1)
    lt = snap(rng.uniform(4, 7), 0.5)
    lh = snap(rng.uniform(8, 16), 1)
    sw = snap(rng.uniform(8, 14), 1)
    if hb < 30 or lean + 2 > w / 2 - 8 or bw < 20:
        return None
    x0 = -w / 2 + 6 + lean
    back = prism_y([(x0, t), (x0 + bt, t), (x0 + bt - lean, t + hb),
                    (x0 - lean, t + hb)], -bw / 2, bw)
    ops = [parts.box("base", [w, d, t], [-w / 2, -d / 2, 0]),
           {"id": "back", "op": "prism", "polygon": back,
            "vector": [0, bw, 0]},
           parts.box("lip", [lt, bw, lh], [w / 2 - lt, -bw / 2, t])]
    ops.append(parts.fuse("body", "base", ["back", "lip"]))
    ops.append(parts.box("slot", [lt + 2, sw, t + 2],
                         [w / 2 - lt - 1, -sw / 2, -1]))
    ops.append(parts.cut("part", "body", ["slot"]))
    return parts.finish(ops, "phone_stand"), None, "phone_stand"


def tablet_stand(rng):
    """A tablet stand with two side supports, a crossbar and a cable slot."""
    w = snap(rng.uniform(90, 130), 5)
    d = snap(rng.uniform(60, 90), 5)
    t = snap(rng.uniform(5, 7), 0.5)
    sw = snap(rng.uniform(55, 75), 5)
    hb = snap(rng.uniform(65, 100), 5)
    bt = snap(rng.uniform(4, 6), 0.5)
    lean = snap(rng.uniform(10, 20), 1)
    cb = snap(rng.uniform(3, 5), 0.5)
    gap = snap(rng.uniform(10, 16), 1)
    if hb < 40 or sw > w - 16 or lean + 2 > w / 2 - 10:
        return None
    x0 = -w / 2 + 8 + lean
    ops = [parts.box("base", [w, d, t], [-w / 2, -d / 2, 0])]
    sides = []
    for index, sy in enumerate((-1, 1)):
        y0 = sy * sw / 2 - (bt if sy > 0 else 0)
        polygon = prism_y([(x0, t), (x0 + bt, t), (x0 + bt - lean, t + hb),
                           (x0 - lean, t + hb)], y0, bt)
        name = "s%d" % index
        ops.append({"id": name, "op": "prism", "polygon": polygon,
                    "vector": [0, bt, 0]})
        sides.append(name)
    rib = parts.box("rib", [2 * bt, bt, hb * 0.55 + 1],
                    [x0 - lean * 0.35 - bt, -bt / 2, t - 1])
    ops.append(rib)
    ops.append(parts.fuse("body", "base", sides + ["rib"]))
    ops.append(parts.box("slot", [gap, gap, t + 2],
                         [-gap / 2, d / 2 - 2 * gap, -1]))
    ops.append(parts.cut("part", "body", ["slot"]))
    return parts.finish(ops, "tablet_stand"), None, "tablet_stand"


def phone_dock(rng):
    """A dock: a base, a back block, two cheeks and a charging slot."""
    w = snap(rng.uniform(50, 80), 2)
    d = snap(rng.uniform(35, 60), 2)
    t = snap(rng.uniform(4, 6), 0.5)
    bt = snap(rng.uniform(6, 10), 0.5)
    bh = snap(rng.uniform(20, 45), 1)
    cw = snap(rng.uniform(4, 7), 0.5)
    ch = snap(rng.uniform(12, 28), 1)
    cd = snap(rng.uniform(15, 25), 1)
    sw = snap(rng.uniform(7, 11), 1)
    sl = snap(rng.uniform(10, 16), 1)
    if bh < ch + 4 or w - 2 * cw < sw + 4 or d - bt - sl < 6:
        return None
    ops = [parts.box("base", [w, d, t], [-w / 2, -d / 2, 0]),
           parts.box("back", [w, bt, bh], [-w / 2, d / 2 - bt, t])]
    cheeks = ["back"]
    for index, sx in enumerate((-1, 1)):
        name = "c%d" % index
        ops.append(parts.box(name, [cw, cd, ch],
                             [sx * w / 2 - (cw if sx > 0 else 0),
                              d / 2 - bt - cd, t]))
        cheeks.append(name)
    ops.append(parts.fuse("body", "base", cheeks))
    ops.append(parts.box("slot", [sw, sl, t + 2],
                         [-sw / 2, d / 2 - bt - sl - 2, -1]))
    ops.append(parts.cut("part", "body", ["slot"]))
    expected = (w * d * t + w * bt * bh + 2 * cw * cd * ch - sw * sl * t)
    return parts.finish(ops, "phone_dock"), expected, "phone_dock"


# ---------------------------------------------------------------- hinges

def hinge_leaf(rng):
    """A hinge leaf: a plate with three knuckles on one edge and a pin bore."""
    w = snap(rng.uniform(35, 65), 5)
    d = snap(rng.uniform(25, 45), 5)
    t = snap(rng.uniform(3, 5), 0.5)
    rk = snap(0.6 * t, 0.1)
    rb = snap(0.45 * rk, 0.05)
    kl = snap(d * rng.uniform(0.18, 0.26), 1)
    if kl < 2 * rb + 4 or 3 * kl > d - 4:
        return None
    z0 = rk - t / 2
    # The barrel axis sits a little outside the leaf face. On the face itself
    # the knuckle and pin surfaces meet it tangentially, which the boolean
    # builder refuses; a quarter-radius out, every intersection is transverse.
    axis = -w / 2 - 0.25 * rk
    ops = [parts.box("plate", [w, d, t], [-w / 2, -d / 2, z0])]
    knuckles = []
    for index in range(3):
        y = -d / 2 + index * (d - kl) / 2
        name = "k%d" % index
        ops.append(cyl(name, rk, kl, [axis, y, rk], [0, 1, 0]))
        knuckles.append(name)
    ops.append(parts.fuse("body", "plate", knuckles))
    ops.append(cyl("pin", rb, d + 2, [axis, -d / 2 - 1, rk], [0, 1, 0]))
    ops.append(parts.cut("part", "body", ["pin"]))
    return parts.finish(ops, "hinge_leaf"), None, "hinge_leaf"


def hinge_knuckle(rng):
    """Two leaves on a barrel with a pin bore, one printed piece."""
    length = snap(rng.uniform(30, 50), 5)
    rk = snap(rng.uniform(6, 10), 0.5)
    leaf = snap(rng.uniform(22, 40), 5)
    t = snap(rng.uniform(3, 5), 0.5)
    rb = snap(rk - rng.uniform(2, 3), 0.5)
    if rb < 2 or leaf < 15:
        return None
    ops = [cyl("barrel", rk, length, [0, -length / 2, rk], [0, 1, 0])]
    leaves = []
    for index, sx in enumerate((-1, 1)):
        name = "l%d" % index
        ops.append(parts.box(name, [leaf, length, t],
                             [sx * (rk - 1) - (leaf if sx < 0 else 0),
                              -length / 2, rk - t / 2]))
        leaves.append(name)
    ops.append(parts.fuse("body", "barrel", leaves))
    ops.append(cyl("pin", rb, length + 2, [0, -length / 2 - 1, rk], [0, 1, 0]))
    ops.append(parts.cut("part", "body", ["pin"]))
    return parts.finish(ops, "hinge_knuckle"), None, "hinge_knuckle"


# ---------------------------------------------------------------- pipe fittings

def pipe_flange(rng):
    """A bolted pipe flange: a disc, a hub, a bore and four bolt holes."""
    flange = snap(rng.uniform(20, 38), 1)
    tf = snap(rng.uniform(5, 10), 0.5)
    hub = flange - snap(rng.uniform(6, 12), 0.5)
    hh = snap(rng.uniform(8, 22), 1)
    bore = snap(rng.uniform(5, 10), 0.5)
    bolt = snap(rng.uniform(1.5, 2.5), 0.1)
    ring = snap((hub + flange) / 2, 0.5)
    count = rng.choice([4, 4, 6])
    if hub < bore + 3 or ring - bolt < hub + 1.5 or ring + bolt > flange - 2:
        return None
    if count == 6 and 2 * ring * math.sin(math.pi / 6) < 2 * bolt + 2:
        count = 4
    if 2 * ring * math.sin(math.pi / count) < 2 * bolt + 2:
        return None
    ops = [cyl("flange", flange, tf, [0, 0, 0]),
           cyl("hub", hub, hh, [0, 0, tf]),
           parts.fuse("body", "flange", ["hub"]),
           cyl("bore", bore, tf + hh + 2, [0, 0, -1])]
    tools = ["bore"]
    for index in range(count):
        angle = TAU * index / count + math.pi / count
        name = "b%d" % index
        ops.append(cyl(name, bolt, tf + 2,
                       [ring * math.cos(angle), ring * math.sin(angle), -1]))
        tools.append(name)
    ops.append(parts.cut("drilled", "body", tools))
    expected = (disc(flange, tf) + disc(hub, hh) - disc(bore, tf + hh)
                - count * disc(bolt, tf))
    if rng.random() < 0.5:
        c = snap(rng.uniform(0.4, 0.8), 0.1)
        if hub - bore > 2 * c + 1 and c < hh / 3:
            ops.append(blaze("part", "drilled", "chamfer", c,
                             [near(0, hub, tf + hh)]))
            expected -= rim_chamfer(hub, c)
            return parts.finish(ops, "pipe_flange"), expected, "pipe_flange"
    ops[-1]["id"] = "part"
    return parts.finish(ops, "pipe_flange"), expected, "pipe_flange"


def elbow_flange(rng):
    """A right-angle pipe elbow with a flange at the foot."""
    flange = snap(rng.uniform(20, 34), 1)
    tf = snap(rng.uniform(5, 9), 0.5)
    pipe = flange - snap(rng.uniform(8, 14), 0.5)
    rise = snap(rng.uniform(20, 45), 1)
    reach = snap(rng.uniform(20, 45), 1)
    bore = pipe - snap(rng.uniform(2, 4), 0.5)
    arm = pipe - snap(rng.uniform(1.0, 2.0), 0.5)
    branch = arm - snap(rng.uniform(1.5, 2.5), 0.5)
    # The two bore tools are crossing cylinders. Once the branch tool is wider
    # than the main bore, its flat end (at x = -2) pokes through the main
    # bore's wall and the cut refuses with UnsupportedSolid
    # (findings/print_cross_bore_cut.md). A reducing elbow has a smaller
    # branch; widening the main bore just enough to hold the branch tool's end
    # wholly inside the hole (2^2 + branch^2 < bore^2) fixes the configuration
    # and leaves a wall of more than 2 mm.
    if bore * bore < branch * branch + 4.5:
        bore = (branch * branch + 4.5) ** 0.5
    zarm = tf + rise - arm - 0.5
    if pipe < bore + 2 or rise < 2 * pipe or reach < 2 * pipe or arm < 3.5:
        return None
    ops = [cyl("foot", flange, tf, [0, 0, 0]),
           cyl("riser", pipe, rise, [0, 0, tf]),
           cyl("arm", arm, reach, [-1, 0, zarm], [1, 0, 0]),
           parts.fuse("body", "foot", ["riser", "arm"]),
           cyl("bore0", bore, tf + rise + 2, [0, 0, -1]),
           cyl("bore1", branch, reach + 2,
               [-2, 0, zarm], [1, 0, 0])]
    ops.append(parts.cut("drilled", "body", ["bore0", "bore1"]))
    ops[-1]["id"] = "part"
    return parts.finish(ops, "elbow_flange"), None, "elbow_flange"


def reducing_bushing(rng):
    """A reducing bushing: a cone and a straight section around one bore."""
    r1 = snap(rng.uniform(12, 22), 0.5)
    r2 = r1 - snap(rng.uniform(4, 9), 0.5)
    h1 = snap(rng.uniform(10, 22), 1)
    h2 = snap(rng.uniform(6, 16), 1)
    bore = snap(rng.uniform(4, r2 - 2), 0.5)
    if r2 < 6 or bore < 3:
        return None
    ops = [{"id": "cone", "op": "cone", "radius1": r1, "radius2": r2,
            "height": h1, "at": [0, 0, 0]},
           cyl("neck", r2, h2, [0, 0, h1]),
           parts.fuse("body", "cone", ["neck"]),
           cyl("bore", bore, h1 + h2 + 2, [0, 0, -1]),
           parts.cut("part", "body", ["bore"])]
    cone = math.pi * h1 * (r1 * r1 + r1 * r2 + r2 * r2) / 3.0
    expected = cone + disc(r2, h2) - disc(bore, h1 + h2)
    return parts.finish(ops, "reducing_bushing"), expected, "reducing_bushing"


def hex_nut(rng):
    """A hex nut with a chamfer on both bore rims."""
    radius = snap(rng.uniform(8, 16), 0.5)
    t = snap(rng.uniform(4, 10), 0.5)
    bore = snap(rng.uniform(4, radius * 0.75), 0.5)
    c = snap(rng.uniform(0.3, 0.7), 0.1)
    if bore + c + 1 > radius * math.cos(math.pi / 6) or c >= t / 3:
        return None
    polygon = [[radius * math.cos(TAU * i / 6 + math.pi / 6),
                radius * math.sin(TAU * i / 6 + math.pi / 6), 0] for i in range(6)]
    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": [0, 0, t]},
           cyl("bore", bore, t + 2, [0, 0, -1]),
           parts.cut("drilled", "body", ["bore"])]
    ops.append(blaze("part", "drilled", "chamfer", c,
                     [near(0, bore, 0), near(0, bore, t)]))
    expected = (hex_area(radius) * t - disc(bore, t)
                - 2 * hole_chamfer(bore, c))
    return parts.finish(ops, "hex_nut"), expected, "hex_nut"


def washer(rng):
    """A washer with chamfered outer rims."""
    outer = snap(rng.uniform(10, 25), 0.5)
    inner = snap(rng.uniform(4, outer - 4), 0.5)
    t = snap(rng.uniform(2, 6), 0.5)
    c = snap(rng.uniform(0.3, 0.6), 0.1)
    if inner < 2 or c >= min(t / 3, (outer - inner) / 4):
        return None
    ops = [cyl("outer", outer, t, [0, 0, 0]),
           cyl("bore", inner, t + 2, [0, 0, -1]),
           parts.cut("drilled", "outer", ["bore"])]
    ops.append(blaze("part", "drilled", "chamfer", c,
                     [near(0, outer, t), near(0, outer, 0)]))
    expected = (disc(outer, t) - disc(inner, t)
                - 2 * rim_chamfer(outer, c))
    return parts.finish(ops, "washer"), expected, "washer"


def spacer_tube(rng):
    """A flanged spacer: a foot disc and a tube on one bore."""
    flange = snap(rng.uniform(10, 18), 0.5)
    tube = snap(rng.uniform(5, flange - 3), 0.5)
    tf = snap(rng.uniform(3, 6), 0.5)
    height = snap(rng.uniform(8, 30), 1)
    bore = snap(rng.uniform(2, tube - 2), 0.5)
    if bore < 1.5 or tube < 4:
        return None
    ops = [cyl("foot", flange, tf, [0, 0, 0]),
           cyl("tube", tube, height, [0, 0, tf]),
           parts.fuse("body", "foot", ["tube"]),
           cyl("bore", bore, tf + height + 2, [0, 0, -1]),
           parts.cut("part", "body", ["bore"])]
    expected = (disc(flange, tf) + disc(tube, height)
                - disc(bore, tf + height))
    return parts.finish(ops, "spacer_tube"), expected, "spacer_tube"


def end_cap(rng):
    """A pipe cap: a cup closed at the top, with a centre hole in the top."""
    radius = snap(rng.uniform(10, 26), 0.5)
    height = snap(rng.uniform(10, 30), 1)
    t = snap(rng.uniform(1.8, 3.2), 0.2)
    hole = snap(rng.uniform(2, radius - t - 2), 0.5)
    if t >= radius / 3 or t >= height / 3 or hole < 1.5:
        return None
    ops = [cyl("outer", radius, height, [0, 0, 0]),
           {"id": "body", "op": "shell", "base": "outer", "thickness": t,
            "open_faces": [near(0, 0, 0)]},
           cyl("hole", hole, t + 2, [0, 0, height - t - 1]),
           parts.cut("part", "body", ["hole"])]
    expected = (disc(radius, height) - disc(radius - t, height - t)
                - disc(hole, t))
    return parts.finish(ops, "end_cap"), expected, "end_cap"


def pipe_clamp(rng):
    """A shaft clamp: a split ring with two bolted ears."""
    outer = snap(rng.uniform(15, 28), 0.5)
    inner = outer - snap(rng.uniform(4, 8), 0.5)
    t = snap(rng.uniform(6, 12), 0.5)
    ear_l = snap(rng.uniform(8, 14), 0.5)
    ear_w = snap(rng.uniform(6, 10), 0.5)
    bolt = snap(rng.uniform(1.5, 2.2), 0.1)
    sides = 24
    if inner < 8 or ear_l < 2 * bolt + 3 or ear_w < 2 * bolt + 2:
        return None
    polygon = [[outer * math.cos(TAU * i / sides),
                outer * math.sin(TAU * i / sides), 0] for i in range(sides)]
    ops = [{"id": "ring", "op": "prism", "polygon": polygon,
            "vector": [0, 0, t]},
           cyl("inner", inner, t + 2, [0, 0, -1]),
           parts.box("e0", [ear_l, ear_w, t], [outer - 1, -ear_w - 1, 0]),
           parts.box("e1", [ear_l, ear_w, t], [outer - 1, 1, 0])]
    ops.append(parts.cut("holed", "ring", ["inner"]))
    ops.append(parts.fuse("body", "holed", ["e0", "e1"]))
    ops.append(cyl("bolt", bolt, 2 * ear_w + 4,
                   [outer - 1 + ear_l * 0.62, -ear_w - 2, t / 2], [0, 1, 0]))
    ops.append(parts.cut("part", "body", ["bolt"]))
    return parts.finish(ops, "pipe_clamp"), None, "pipe_clamp"


# ---------------------------------------------------------------- turnings

def bowl(rng):
    """A bowl turned from a profile, with a chamfered rim."""
    radius = snap(rng.uniform(25, 50), 1)
    height = snap(rng.uniform(18, 40), 1)
    t = snap(rng.uniform(2, 4), 0.2)
    c = snap(rng.uniform(0.3, 0.7), 0.1)
    if t >= radius / 3 or t >= height / 3 or c >= t / 2:
        return None
    profile = [(0, 0), (radius, 0), (radius, height),
               (radius - t, height), (radius - t, t), (0, t)]
    ops = [{"id": "body", "op": "revolve", "angle_deg": 360.0,
            "polygon": [[x, 0, z] for x, z in profile],
            "at": [0, 0, 0], "dir": [0, 0, 1]}]
    expected = revolve_volume(profile)
    if rng.random() < 0.6:
        # A point on the rim circle away from the revolve seam, so the
        # selector names one edge instead of the seam plus the rim.
        ops.append(blaze("part", "body", "chamfer", c,
                         [near(radius * math.cos(0.37),
                               radius * math.sin(0.37), height)]))
        return parts.finish(ops, "bowl"), None, "bowl"
    ops[-1]["id"] = "part"
    return parts.finish(ops, "bowl"), expected, "bowl"


def vase(rng):
    """A stepped vase turned from a three-radius profile."""
    base = snap(rng.uniform(16, 26), 1)
    waist = base + snap(rng.uniform(2, 10), 1)
    mouth = waist + snap(rng.uniform(-6, 8), 1)
    h1 = snap(rng.uniform(15, 30), 1)
    h2 = h1 + snap(rng.uniform(15, 35), 1)
    t = snap(rng.uniform(2, 3.5), 0.2)
    if mouth < base + 2 or t >= base / 3 or t >= h1 / 2:
        return None
    profile = [(0, 0), (base, 0), (waist, h1), (mouth, h2),
               (mouth - t, h2), (waist - t, h1), (base - t, t), (0, t)]
    ops = [{"id": "part", "op": "revolve", "angle_deg": 360.0,
            "polygon": [[x, 0, z] for x, z in profile],
            "at": [0, 0, 0], "dir": [0, 0, 1]}]
    return parts.finish(ops, "vase"), revolve_volume(profile), "vase"


def funnel(rng):
    """A funnel with a through spout and a wide mouth."""
    spout = snap(rng.uniform(4, 8), 0.5)
    mouth = snap(rng.uniform(25, 45), 1)
    height = snap(rng.uniform(25, 50), 1)
    t = snap(rng.uniform(1.6, 2.6), 0.2)
    bore = snap(spout * rng.uniform(0.45, 0.6), 0.5)
    if mouth < spout + 10 or t >= spout / 2 or bore < 1.5 or bore > spout - 1.5:
        return None
    profile = [(bore, 0), (spout, 0), (mouth, height), (mouth - t, height)]
    ops = [{"id": "part", "op": "revolve", "angle_deg": 360.0,
            "polygon": [[x, 0, z] for x, z in profile],
            "at": [0, 0, 0], "dir": [0, 0, 1]}]
    return parts.finish(ops, "funnel"), revolve_volume(profile), "funnel"


def revolve_knob(rng):
    """A mushroom knob turned from a profile, no booleans at all."""
    stem = snap(rng.uniform(4, 8), 0.5)
    head = stem + snap(rng.uniform(6, 14), 1)
    stem_h = snap(rng.uniform(6, 14), 1)
    height = stem_h + snap(rng.uniform(6, 16), 1)
    profile = [(0, 0), (stem, 0), (stem, stem_h), (head, stem_h),
               (head, height), (0, height)]
    if head < stem + 4:
        return None
    ops = [{"id": "part", "op": "revolve", "angle_deg": 360.0,
            "polygon": [[x, 0, z] for x, z in profile],
            "at": [0, 0, 0], "dir": [0, 0, 1]}]
    return parts.finish(ops, "revolve_knob"), revolve_volume(profile), \
        "revolve_knob"


def filament_spool(rng):
    """A spool: two flanges, a hub between them and a bore through all."""
    flange = snap(rng.uniform(20, 35), 0.5)
    tf = snap(rng.uniform(3, 6), 0.5)
    hub = snap(rng.uniform(10, 16), 0.5)
    hh = snap(rng.uniform(10, 25), 1)
    bore = snap(rng.uniform(3, 6), 0.5)
    if hub < bore + 3 or hub > flange - 3:
        return None
    ops = [cyl("bottom", flange, tf, [0, 0, 0]),
           cyl("hub", hub, hh, [0, 0, tf]),
           cyl("top", flange, tf, [0, 0, tf + hh]),
           parts.fuse("body", "bottom", ["hub", "top"]),
           cyl("bore", bore, 2 * tf + hh + 2, [0, 0, -1]),
           parts.cut("part", "body", ["bore"])]
    expected = (2 * disc(flange, tf) + disc(hub, hh)
                - disc(bore, 2 * tf + hh))
    return parts.finish(ops, "filament_spool"), expected, "filament_spool"


def bearing_block(rng):
    """A bearing block: a base, an upright wall and a cross bore."""
    w = snap(rng.uniform(45, 85), 5)
    d = snap(rng.uniform(35, 65), 5)
    tb = snap(rng.uniform(5, 8), 0.5)
    tu = snap(rng.uniform(8, 12), 0.5)
    h = snap(rng.uniform(25, 55), 5)
    bore = snap(rng.uniform(5, 12), 0.5)
    rh = snap(rng.uniform(1.8, 2.8), 0.2)
    if 2 * bore + 4 > h or d / 3 < rh + 4 or w / 3 < rh + 4:
        return None
    ops = [parts.box("base", [w, d, tb], [-w / 2, -d / 2, 0]),
           parts.box("wall", [w, tu, h], [-w / 2, -d / 2, tb]),
           parts.fuse("body", "base", ["wall"]),
           cyl("bore", bore, tu + 2, [0, -d / 2 - 1, tb + h / 2], [0, 1, 0])]
    tools = ["bore"]
    for index, sx in enumerate((-1, 1)):
        name = "h%d" % index
        ops.append(cyl(name, rh, tb + 2, [sx * w / 3, d / 3, -1]))
        tools.append(name)
    ops.append(parts.cut("drilled", "body", tools))
    if rng.random() < 0.4:
        radius = snap(rng.uniform(0.6, 1.4), 0.2)
        # An `auto` selector is resolved on the OCCT shape; OCCT keeps the
        # coplanar base/wall faces apart, so it can name a seam edge that
        # kern's fuse has merged away (p61_00268). Pick an explicit edge that
        # exists in both shapes instead, using the draw the old auto() spent on
        # its seed so the case stream does not move. The wall's vertical corner
        # at y = -d/2 is left out: it refuses in kern (a features.rs finding).
        pick = rng.randrange(10 ** 6)
        edges = [[w / 2, d / 2, tb / 2], [-w / 2, d / 2, tb / 2],
                 [0, d / 2, tb], [0, d / 2, 0], [0, -d / 2, tb + h]]
        point = edges[pick % len(edges)]
        ops.append(blaze("part", "drilled", "fillet", radius,
                         [near(point[0], point[1], point[2])]))
        return parts.finish(ops, "bearing_block"), None, "bearing_block"
    ops[-1]["id"] = "part"
    expected = (w * d * tb + w * tu * h - disc(bore, tu)
                - 2 * disc(rh, tb))
    return parts.finish(ops, "bearing_block"), expected, "bearing_block"


def shaft_collar(rng):
    """A shaft collar with a radial set hole and chamfered rims."""
    radius = snap(rng.uniform(10, 18), 0.5)
    height = snap(rng.uniform(8, 20), 0.5)
    bore = snap(rng.uniform(4, radius - 3), 0.5)
    set_r = snap(rng.uniform(1, 1.8), 0.1)
    c = snap(rng.uniform(0.3, 0.7), 0.1)
    if bore < 3 or c >= min(height / 4, (radius - bore) / 4):
        return None
    ops = [cyl("body", radius, height, [0, 0, 0]),
           cyl("bore", bore, height + 2, [0, 0, -1]),
           parts.cut("drilled", "body", ["bore"]),
           cyl("set", set_r, radius - bore + 2,
               [radius + 1, 0, height / 2], [-1, 0, 0]),
           parts.cut("holed", "drilled", ["set"])]
    ops.append(blaze("part", "holed", "chamfer", c,
                     [near(0, radius, 0), near(0, radius, height)]))
    return parts.finish(ops, "shaft_collar"), None, "shaft_collar"


# ---------------------------------------------------------------- registry

PRINT = [
    (enclosure_case, 1.0),
    (enclosure_lid, 1.0),
    (case_window, 1.0),
    (vented_case, 1.0),
    (standoff_plate, 1.0),
    (motor_mount, 1.0),
    (l_bracket, 1.0),
    (u_bracket, 1.0),
    (z_bracket, 1.0),
    (ribbed_mount, 1.0),
    (corner_gusset, 1.0),
    (spur_gear, 1.0),
    (sprocket, 1.0),
    (ratchet_wheel, 1.0),
    (gear_blank, 1.0),
    (timing_pulley, 1.0),
    (knurled_knob, 1.0),
    (fluted_knob, 1.0),
    (heat_sink, 0.6),
    (pin_fin_sink, 0.5),
    (radial_sink, 0.8),
    (angled_fin_sink, 0.8),
    (cable_clip, 1.0),
    (cable_tie_mount, 1.0),
    (cable_comb, 0.8),
    (phone_stand, 0.8),
    (tablet_stand, 0.6),
    (phone_dock, 1.0),
    (hinge_leaf, 0.8),
    (hinge_knuckle, 0.8),
    (pipe_flange, 1.0),
    (elbow_flange, 0.8),
    (reducing_bushing, 1.0),
    (hex_nut, 1.0),
    (washer, 1.0),
    (spacer_tube, 1.0),
    (end_cap, 1.0),
    (pipe_clamp, 0.8),
    (bowl, 0.8),
    (vase, 0.7),
    (funnel, 0.7),
    (revolve_knob, 0.8),
    (filament_spool, 0.8),
    (bearing_block, 1.0),
    (shaft_collar, 1.0),
]


def print_case(rng):
    """One whole printable part, or None when the draw cannot be built."""
    fn = rng.choices([f for f, _ in PRINT],
                     weights=[w for _, w in PRINT])[0]
    return fn(rng)

