"""Realistic, printable parts with a closed-form volume where one is known.

`make_part(rng)` returns `(recipe, expected_volume, family)`. The recipes are
built from the operations an FDM part actually uses: plates with hole arrays,
counterbores, bosses, slots, ribs, shells, and fillets or chamfers on a shape
that has already been through a boolean. Patterns are placed rotated and
mirrored, so a placement bug cannot hide behind an axis-aligned grid.

Every tool is its own operation and booleans name their inputs by id, which is
the recipe language's form. Expected volumes are counted from the construction:
holes and slots stay apart and inside the plate, bosses stand on the plate
without overlapping each other, ribs touch the wall and the plate without
overlapping, and the shell formula is the outer box or cylinder minus its
cavity. Only the auto-selected feature cases have no expected volume; there
OCCT is the reference. A wrong closed form would show up as both kernels
disagreeing with it, which the tester reports as BOTH_WRONG instead of blaming
one side.

The generator is a pure function of its `random.Random`, so one case number can
be regenerated alone and a long run can resume.
"""
import math

TAU = 2.0 * math.pi


def snap(x, q=0.5):
    return round(x / q) * q


def snap_down(x, q=0.5):
    """The largest multiple of `q` that does not exceed `x`."""
    return math.floor(x / q + 1e-9) * q


def box(name, size, at):
    return {"id": name, "op": "box", "size": list(size), "at": list(at)}


def cylinder(name, radius, height, at, direction=(0, 0, 1)):
    return {"id": name, "op": "cylinder", "radius": radius, "height": height,
            "at": list(at), "dir": list(direction)}


def cut(name, base, tools):
    return {"id": name, "op": "cut", "base": base, "tools": list(tools)}


def fuse(name, base, tools):
    return {"id": name, "op": "fuse", "base": base, "tools": list(tools)}


def prism(name, polygon, vector):
    return {"id": name, "op": "prism", "polygon": [list(p) for p in polygon],
            "vector": list(vector)}


def finish(ops, family):
    for line, op in enumerate(ops, 1):
        op["line"] = line
    return {"ops": ops, "result": ops[-1]["id"], "family": family}


def rotate(x, y, degrees):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return x * c - y * s, x * s + y * c


def pattern(nx, ny, spacing, angle, mirror):
    """Grid of `(2nx+1) x (2ny+1)` centres, rotated and optionally mirrored.

    The mirror is applied before the rotation: a grid is mirrored about its own
    axis, which is the symmetry the plates are sized for. Mirroring the already
    rotated grid would reflect it about the world Y axis, pushing the corner
    cells of a turned plate past its edge (p31_00207), so a hole there would be
    clipped and the closed form would no longer be the sum of whole cylinders.
    """
    points = []
    for i in range(-nx, nx + 1):
        for j in range(-ny, ny + 1):
            x, y = i * spacing, j * spacing
            if mirror:
                x = -x
            x, y = rotate(x, y, angle)
            points.append((round(x, 6), round(y, 6)))
    return sorted(set(points))


def disc_removed(radius, depth):
    return math.pi * radius * radius * depth


def fits(points, half_x, half_y):
    return all(abs(x) < half_x and abs(y) < half_y for x, y in points)


# ---------------------------------------------------------------- families

def plate_holes(_rng):
    """A plate with a rotated or mirrored array of holes and counterbores."""
    w = snap(_rng.uniform(70, 150), 5)
    d = snap(_rng.uniform(45, 110), 5)
    t = snap(_rng.uniform(4, 10))
    radius = snap(_rng.uniform(2, 4), 0.5)
    spacing = snap(_rng.uniform(2.6, 3.4) * radius, 0.5)
    # A rotated grid stays inside the rectangle when its corner circle does.
    room = min(w, d) / 2 - radius - 6
    if room < spacing:
        return None
    nx = _rng.randint(0, min(2, int(room // spacing)))
    ny = _rng.randint(0, min(2, int(room // spacing)))
    if nx == 0 and ny == 0:
        return None
    angle = _rng.choice([0, 0, 90, 180, 45, 30])
    if not fits([rotate(i * spacing, j * spacing, angle)
                 for i in range(-nx, nx + 1) for j in range(-ny, ny + 1)],
                room, room):
        angle = 0
    points = pattern(nx, ny, spacing, angle, _rng.random() < 0.3)
    ops = [box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    tools = []
    removed = 0.0
    for index, (x, y) in enumerate(points):
        name = "h%d" % index
        ops.append(cylinder(name, radius, t + 2, [x, y, -1]))
        tools.append(name)
        removed += disc_removed(radius, t)
        if _rng.random() < 0.4 and spacing - radius > radius + 3:
            # Two counterbores must not overlap each other, or the closed form
            # would have to subtract the overlap twice.
            r = min(radius + snap(_rng.uniform(1.5, 2.5), 0.5), spacing / 2 - 0.5)
            depth = snap(t * _rng.uniform(0.3, 0.55), 0.5)
            if 1 < depth < t - 1 and r > radius + 0.5:
                name = "c%d" % index
                ops.append(cylinder(name, r, depth + 1, [x, y, t - depth]))
                tools.append(name)
                removed += disc_removed(r, depth) - disc_removed(radius, depth)
    ops.append(cut("part", "plate", tools))
    return finish(ops, "plate_holes"), w * d * t - removed, "plate_holes"


def plate_bosses(_rng):
    """A plate with standing bosses, each optionally drilled and counterbored."""
    w = snap(_rng.uniform(70, 140), 5)
    d = snap(_rng.uniform(50, 110), 5)
    t = snap(_rng.uniform(4, 8))
    rb = snap(_rng.uniform(4, 7), 0.5)
    hb = snap(_rng.uniform(6, 20))
    spacing = snap(_rng.uniform(2.4, 3.2) * rb, 0.5)
    room = min(w, d) / 2 - rb - 6
    if room < spacing:
        return None
    nx = _rng.randint(0, min(2, int(room // spacing)))
    ny = _rng.randint(0, min(2, int(room // spacing)))
    if nx == 0 and ny == 0:
        return None
    angle = _rng.choice([0, 90, 180, 45])
    if angle == 45 and not fits([rotate(i * spacing, j * spacing, 45)
                                 for i in range(-nx, nx + 1)
                                 for j in range(-ny, ny + 1)], room, room):
        angle = 0
    points = pattern(nx, ny, spacing, angle, _rng.random() < 0.35)
    ops = [box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    bosses = []
    expected = w * d * t
    for index, (x, y) in enumerate(points):
        name = "b%d" % index
        ops.append(cylinder(name, rb, hb, [x, y, t]))
        bosses.append(name)
        expected += disc_removed(rb, hb)
    ops.append(fuse("body", "plate", bosses))
    tools = []
    for index, (x, y) in enumerate(points):
        if _rng.random() < 0.65:
            rh = snap(rb * _rng.uniform(0.35, 0.55), 0.5)
            name = "h%d" % index
            ops.append(cylinder(name, rh, t + hb + 2, [x, y, -1]))
            tools.append(name)
            expected -= disc_removed(rh, t + hb)
            if _rng.random() < 0.4 and rb - rh > 2:
                r = rh + snap(_rng.uniform(1, rb - rh - 1), 0.5)
                depth = snap(hb * _rng.uniform(0.25, 0.5), 0.5)
                if depth > 1:
                    name = "c%d" % index
                    ops.append(cylinder(name, r, depth + 1, [x, y, t + hb - depth]))
                    tools.append(name)
                    expected -= disc_removed(r, depth) - disc_removed(rh, depth)
    if tools:
        ops.append(cut("part", "body", tools))
    return finish(ops, "plate_bosses"), expected, "plate_bosses"


def slot_plate(_rng):
    """A plate with one to three rounded slots, some rotated and mirrored."""
    w = snap(_rng.uniform(70, 150), 5)
    d = snap(_rng.uniform(50, 110), 5)
    t = snap(_rng.uniform(4, 9))
    ops = [box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    tools = []
    removed = 0.0
    length = snap(_rng.uniform(15, 35))
    width = snap(_rng.uniform(6, 11))
    half_l, half_w = length / 2, width / 2
    reach = math.hypot(half_l + half_w, half_w)
    roomx, roomy = w / 2 - reach - 3, d / 2 - reach - 3
    room = min(roomx, roomy)
    if room < reach + 2:
        return None
    slots = _rng.randint(1, max(1, min(3, int(room // (reach + 2)))))
    angle = _rng.choice([0, 0, 90, 180, 45])
    if angle == 45 and not (roomx >= reach and roomy >= reach):
        angle = 0
    spacing = 2 * room / slots
    for index in range(slots):
        x = -room + spacing * (index + 0.5)
        y = 0.0
        mirror = index % 2 == 1
        corners = [(-half_l, -half_w), (half_l, -half_w),
                   (half_l, half_w), (-half_l, half_w)]
        polygon = []
        for cx, cy in corners:
            rx, ry = rotate(cx, cy, angle)
            if mirror:
                rx = -rx
            polygon.append([rx + x, ry + y, -1])
        name = "s%d" % index
        ops.append(prism(name, polygon, [0, 0, t + 2]))
        tools.append(name)
        for end in (-1, 1):
            ex, ey = rotate(end * half_l, 0, angle)
            if mirror:
                ex = -ex
            name = "e%d_%d" % (index, end)
            ops.append(cylinder(name, half_w, t + 2, [x + ex, ey, -1]))
            tools.append(name)
        removed += (length * width + math.pi * half_w * half_w) * t
    ops.append(cut("part", "plate", tools))
    return finish(ops, "slot_plate"), w * d * t - removed, "slot_plate"


def ribbed_bracket(_rng):
    """A plate with a back wall and triangular ribs, the ribs on the wall."""
    w = snap(_rng.uniform(55, 100), 5)
    d = snap(_rng.uniform(40, 75), 5)
    t = snap(_rng.uniform(5, 8))
    wall_t = snap(_rng.uniform(3, 6))
    wall_h = snap(_rng.uniform(16, 32))
    ops = [box("plate", [w, d, t], [-w / 2, -d / 2, 0]),
           box("wall", [w, wall_t, wall_h], [-w / 2, -d / 2, t])]
    ribs = []
    expected = w * d * t + w * wall_t * wall_h
    count = _rng.randint(1, 4)
    rib_t = snap(_rng.uniform(2, 4), 0.5)
    depth = snap(_rng.uniform(8, min(25, d - wall_t - 8)))
    height = snap(wall_h * _rng.uniform(0.55, 0.85))
    span = (w - 12) / count
    placed = set()
    for index in range(count):
        x = -w / 2 + 6 + index * span
        if _rng.random() < 0.5:
            x = -x
        x = round(x, 6)
        if x in placed:
            continue
        placed.add(x)
        y0 = -d / 2 + wall_t
        triangle = [[x, y0, t], [x, y0 + depth, t], [x, y0, t + height]]
        name = "r%d" % index
        ops.append(prism(name, triangle, [rib_t, 0, 0]))
        ribs.append(name)
        expected += 0.5 * depth * height * rib_t
    ops.append(fuse("part", "plate", ["wall"] + ribs))
    return finish(ops, "ribbed_bracket"), expected, "ribbed_bracket"


def shelled_box(_rng):
    """A box open at the top, with a wall of even thickness."""
    w = snap(_rng.uniform(45, 90), 5)
    d = snap(_rng.uniform(35, 75), 5)
    h = snap(_rng.uniform(20, 50), 5)
    t = snap(_rng.uniform(2, 4), 0.5)
    if t >= min(w, d) / 4 or t >= h / 3:
        return None
    ops = [box("outer", [w, d, h], [-w / 2, -d / 2, 0]),
           {"id": "part", "op": "shell", "base": "outer", "thickness": t,
            "open_faces": [{"near": [0, 0, h]}]}]
    expected = w * d * h - (w - 2 * t) * (d - 2 * t) * (h - t)
    return finish(ops, "shelled_box"), expected, "shelled_box"


def shelled_cylinder(_rng):
    """A cup: a cylinder open at the top, with a wall of even thickness."""
    radius = snap(_rng.uniform(20, 45), 5)
    h = snap(_rng.uniform(20, 50), 5)
    t = snap(_rng.uniform(2, 4), 0.5)
    if t >= radius / 3 or t >= h / 3:
        return None
    ops = [cylinder("outer", radius, h, [0, 0, 0]),
           {"id": "part", "op": "shell", "base": "outer", "thickness": t,
            "open_faces": [{"near": [0, 0, h]}]}]
    expected = (math.pi * radius * radius * h
                - math.pi * (radius - t) ** 2 * (h - t))
    return finish(ops, "shelled_cylinder"), expected, "shelled_cylinder"


def filleted_plate(_rng):
    """A drilled plate whose four vertical corners are rounded or cut."""
    w = snap(_rng.uniform(70, 140), 5)
    d = snap(_rng.uniform(50, 100), 5)
    t = snap(_rng.uniform(6, 12))
    r = snap(_rng.uniform(2, 6), 0.5)
    if r >= min(w, d) / 6:
        return None
    ops = [box("plate", [w, d, t], [-w / 2, -d / 2, 0])]
    tools = []
    removed = 0.0
    radius = snap(_rng.uniform(2, 4), 0.5)
    spacing = 2 * r + 4 * radius + 4
    hx, hy = w / 2 - (r + radius + 4), d / 2 - (r + radius + 4)
    nx, ny = int(2 * hx // spacing), int(2 * hy // spacing)
    count = 0
    for i in range(nx + 1):
        for j in range(ny + 1):
            if count >= 4 or _rng.random() < 0.3:
                continue
            x, y = (i - nx / 2) * spacing, (j - ny / 2) * spacing
            name = "h%d" % count
            ops.append(cylinder(name, radius, t + 2, [x, y, -1]))
            tools.append(name)
            removed += disc_removed(radius, t)
            count += 1
    base = "plate"
    if tools:
        ops.append(cut("holes", "plate", tools))
        base = "holes"
    corners = [{"near": [-w / 2, -d / 2, t / 2]},
               {"near": [w / 2, -d / 2, t / 2]},
               {"near": [w / 2, d / 2, t / 2]},
               {"near": [-w / 2, d / 2, t / 2]}]
    if _rng.random() < 0.5:
        ops.append({"id": "part", "op": "fillet", "base": base, "radius": r,
                    "edges": corners})
        removed += (4 - math.pi) * r * r * t
        family = "filleted_plate"
    else:
        ops.append({"id": "part", "op": "chamfer", "base": base, "distance": r,
                    "edges": corners})
        removed += 2 * r * r * t
        family = "chamfered_plate"
    return finish(ops, family), w * d * t - removed, family


def stacked_chain(_rng):
    """Fuse, cut, fuse, cut: a built-up bracket in the order a shop would use.

    Two bosses are fused onto a plate, a drilled hole and a through slot are
    cut, and a third boss is fused on top afterwards. The last fuse has to see
    the faces the cut left, which is where a boolean chain usually breaks.
    Every feature stays clear of every other by at least 3 mm, so the volume
    is a plain sum and difference of the pieces.
    """
    w = snap(_rng.uniform(90, 150), 5)
    d = snap(_rng.uniform(60, 100), 5)
    t = snap(_rng.uniform(5, 8))
    rb = snap(_rng.uniform(5, 8), 0.5)
    hb = snap(_rng.uniform(8, 18))
    rb2 = snap(_rng.uniform(3, 5), 0.5)
    hb2 = snap(_rng.uniform(5, 12))
    rb3 = snap(_rng.uniform(3, 5), 0.5)
    hb3 = snap(_rng.uniform(5, 10))
    half_l = snap(_rng.uniform(6, 10))
    half_w = snap(_rng.uniform(3, 5))
    rh = snap(rb * _rng.uniform(0.3, 0.45), 0.5)
    if rb - rh < 1.5 or w / 4 + rb > w / 2 - 3 or d / 5 + rb > d / 2 - 3:
        return None
    if w / 4 - half_w < rb3 + 3 or d / 2 - half_l < 3:
        return None
    if 2 * d / 5 < rb + rb2 + 6:
        return None
    plate = box("plate", [w, d, t], [-w / 2, -d / 2, 0])
    b0 = cylinder("b0", rb, hb, [w / 4, d / 5, t])
    b1 = cylinder("b1", rb2, hb2, [w / 4, -d / 5, t])
    ops = [plate, b0, b1,
           fuse("body", "plate", ["b0", "b1"]),
           cylinder("h0", rh, t + hb + 2, [w / 4, d / 5, -1]),
           prism("s0", [[-w / 4 - half_w, -half_l, -1],
                        [-w / 4 + half_w, -half_l, -1],
                        [-w / 4 + half_w, half_l, -1],
                        [-w / 4 - half_w, half_l, -1]], [0, 0, t + 2]),
           cylinder("s1", half_w, t + 2, [-w / 4, -half_l, -1]),
           cylinder("s2", half_w, t + 2, [-w / 4, half_l, -1]),
           cut("part", "body", ["h0", "s0", "s1", "s2"]),
           cylinder("b2", rb3, hb3, [0, -d / 4, t]),
           fuse("done", "part", ["b2"])]
    expected = (w * d * t + disc_removed(rb, hb) + disc_removed(rb2, hb2)
                + disc_removed(rb3, hb3) - disc_removed(rh, t + hb)
                - (2 * half_l * 2 * half_w + math.pi * half_w * half_w) * t)
    return finish(ops, "stacked_chain"), expected, "stacked_chain"


def mirrored_pair(_rng):
    """Two plates placed as a mirror pair, each with its own holes."""
    w = snap(_rng.uniform(40, 70), 5)
    d = snap(_rng.uniform(40, 70), 5)
    t = snap(_rng.uniform(4, 8))
    gap = _rng.choice([0, 10, 20])
    ops = [box("left", [w, d, t], [-w - gap / 2, -d / 2, 0]),
           box("right", [w, d, t], [gap / 2, -d / 2, 0])]
    expected = 2 * w * d * t
    for side, x0 in (("left", -w - gap / 2), ("right", gap / 2)):
        tools = []
        chosen = []
        want = _rng.randint(1, 3)
        for attempt in range(60):
            if len(chosen) >= want:
                break
            x = x0 + snap(_rng.uniform(0.3, 0.7) * w)
            y = snap(_rng.uniform(-0.3, 0.3) * d)
            radius = snap(_rng.uniform(2, min(5, t)), 0.5)
            # Holes must stay inside the plate and clear of each other, or the
            # closed form would remove an overlap twice.
            if not (x0 + radius + 3 < x < x0 + w - radius - 3):
                continue
            if not (-d / 2 + radius + 3 < y < d / 2 - radius - 3):
                continue
            if any(math.hypot(x - px, y - py) < radius + pr + 3
                   for px, py, pr in chosen):
                continue
            chosen.append((x, y, radius))
            name = "%s%d" % (side, len(tools))
            ops.append(cylinder(name, radius, t + 2, [x, y, -1]))
            tools.append(name)
            expected -= disc_removed(radius, t)
        if not tools:
            return None
        ops.append(cut("holed_" + side, side, tools))
    ops.append(fuse("part", "holed_left", ["holed_right"]))
    return finish(ops, "mirrored_pair"), expected, "mirrored_pair"


def rotated_plate(_rng):
    """A rectangular plate turned about Z, with a hole grid turned with it."""
    w = snap(_rng.uniform(60, 120), 5)
    d = snap(_rng.uniform(40, 90), 5)
    t = snap(_rng.uniform(5, 10))
    angle = _rng.choice([0, 30, 45, 90, 180, 270])
    radius = snap(_rng.uniform(2, 4), 0.5)
    spacing = snap(_rng.uniform(2.6, 3.4) * radius, 0.5)
    room = min(w, d) / 2 - radius - 5
    if room < spacing:
        return None
    nx = _rng.randint(0, min(2, int(room // spacing)))
    ny = _rng.randint(0, min(2, int(room // spacing)))
    if nx == 0 and ny == 0:
        return None
    angle = _rng.choice([0, 30, 45, 90, 180, 270])
    mirror = _rng.random() < 0.3
    # The closed form removes a whole cylinder per hole, so a hole that the
    # turned plate clips would make it wrong. The plate turns with the grid, so
    # the grid's own extent is what has to stay inside, with the radius spare.
    if not fits(pattern(nx, ny, spacing, angle, mirror), room, room):
        angle, mirror = 0, False
    corners = [(-w / 2, -d / 2), (w / 2, -d / 2),
               (w / 2, d / 2), (-w / 2, d / 2)]
    polygon = []
    for x, y in corners:
        rx, ry = rotate(x, y, angle)
        polygon.append([round(rx, 6), round(ry, 6), 0])
    ops = [prism("plate", polygon, [0, 0, t])]
    tools = []
    removed = 0.0
    points = pattern(nx, ny, spacing, angle, mirror)
    for index, (x, y) in enumerate(points):
        name = "h%d" % index
        ops.append(cylinder(name, radius, t + 2, [x, y, -1]))
        tools.append(name)
        removed += disc_removed(radius, t)
    ops.append(cut("part", "plate", tools))
    return finish(ops, "rotated_plate"), w * d * t - removed, "rotated_plate"


def feature_room(recipe):
    """How large a fillet, chamfer or shell wall still fits the base.

    A concave fillet or a chamfer on a hole rim widens the opening, a fillet
    at a boss root widens both sides, and a shell wall needs half its thickness
    on each face. The cap is the smallest of those, less half a millimetre of
    clearance: a feature that exactly touches the next wall is not a printable
    part, and both kernels are entitled to refuse it, which would only produce
    noise instead of a finding.
    """
    cyls = {}
    for op in recipe["ops"]:
        if op.get("op") != "cylinder":
            continue
        axis = (round(op["at"][0], 9), round(op["at"][1], 9))
        cyls[axis] = max(cyls.get(axis, 0.0), op["radius"])
    axes = list(cyls)
    gap = float("inf")
    for a, (xa, ya) in enumerate(axes):
        for xb, yb in axes[a + 1:]:
            gap = min(gap, math.hypot(xa - xb, ya - yb) - cyls[(xa, ya)] - cyls[(xb, yb)])
    plate = next(op for op in recipe["ops"] if op.get("op") == "box")
    thickness = plate["size"][2]
    edge = 0.5 * min(plate["size"][0], plate["size"][1])
    room = min(edge, 0.5 * thickness - 0.5,
               0.5 * gap - 0.5 if math.isfinite(gap) else edge)
    return room


def feature_after_boolean(_rng):
    """A boolean result with auto-selected fillet, chamfer or shell."""
    first = _rng.choice([plate_holes, plate_bosses])
    base = first(_rng)
    if base is None:
        base = (plate_bosses if first is plate_holes else plate_holes)(_rng)
    if base is None:
        return None
    recipe, _, _ = base
    ops = list(recipe["ops"])
    base_id = recipe["result"]
    kind = _rng.choice(["fillet", "fillet", "chamfer", "shell"])
    room = feature_room(recipe)
    if room < 0.5:
        return None
    if kind == "shell":
        ops.append({"id": "featured", "op": "shell", "base": base_id,
                    "thickness": snap_down(min(_rng.uniform(0.8, 2.5), room), 0.5),
                    "open_faces": {"auto": _rng.choice([1, 1, 2]),
                                   "seed": _rng.randrange(10 ** 6)}})
    else:
        ops.append({"id": "featured", "op": kind, "base": base_id,
                    ("radius" if kind == "fillet" else "distance"):
                        snap_down(min(_rng.uniform(0.5, 3), room), 0.5),
                    "edges": {"auto": _rng.choice([1, 1, 2, 3]),
                              "seed": _rng.randrange(10 ** 6)}})
    return finish(ops, "feature_after_boolean"), None, "feature_after_boolean"


FAMILIES = [
    (plate_holes, 22),
    (plate_bosses, 18),
    (slot_plate, 13),
    (ribbed_bracket, 10),
    (shelled_box, 8),
    (shelled_cylinder, 6),
    (filleted_plate, 12),
    (mirrored_pair, 6),
    (rotated_plate, 8),
    (stacked_chain, 8),
    (feature_after_boolean, 15),
]


def make_part(rng, groups=None):
    if groups:
        import parts_extra
        return parts_extra.make_part(rng, groups)
    for _ in range(20):
        fn = rng.choices([f for f, _ in FAMILIES],
                         weights=[w for _, w in FAMILIES])[0]
        made = fn(rng)
        if made is not None:
            return made
    return None
