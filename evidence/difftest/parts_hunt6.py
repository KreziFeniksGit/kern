"""Hunt 6: shell/pattern/scale of blended parts, and imported STEP followed by features.

Four families not covered by the earlier hunts:

* ``h6_shell``   -- shell (hollowing) of filleted or chamfered boxes, prisms,
                    cylinders and drilled plates;
* ``h6_pattern`` -- linear, polar and mirror patterns whose base is already
                    filleted/chamfered, plus mirrors of the blended body itself;
* ``h6_scale``   -- uniform scaling of filleted/chamfered solids after the blend,
                    about the origin, the part centre and an off-centre point;
* ``h6_import``  -- a part built and exported by kern, imported again through
                    the ``import`` op, and then cut/fused/blended.

Every generator is a pure function of its ``random.Random`` and returns
``(recipe, expected_volume, family)`` with ``expected_volume = None``: every
number comes from OpenCASCADE.  The import family carries ``import_source``
and a ``@SOURCE@`` path placeholder that the runner materialises by asking
kern to write its own STEP file first.
"""
import math

import parts

PI = math.pi
SNAP = parts.snap


def snap(x, q=0.5):
    return SNAP(x, q)


# ---------------------------------------------------------------- helpers

def rect_corners(w, d, z):
    return [[0.0, 0.0, z], [w, 0.0, z], [w, d, z], [0.0, d, z]]


def rect_top_mids(w, d, z):
    return [[w / 2, 0.0, z], [w, d / 2, z], [w / 2, d, z], [0.0, d / 2, z]]


def rect_bottom_mids(w, d, z):
    return [[w / 2, 0.0, z], [w, d / 2, z], [w / 2, d, z], [0.0, d / 2, z]]


def blend_op(rng, base, near_points, radius, force=None):
    kind = force or rng.choice(["fillet", "fillet", "chamfer"])
    op = {"id": "blended", "op": kind, "base": base,
          "edges": [{"near": p} for p in near_points]}
    op["radius" if kind == "fillet" else "distance"] = radius
    return op


def choose_vertical_edges(rng, w, d, h):
    corners = rect_corners(w, d, h / 2)
    mode = rng.random()
    if mode < 0.55:
        return corners
    if mode < 0.75:
        return rng.sample(corners, 3)
    if mode < 0.9:
        return rng.sample(corners, 2)
    return [rng.choice(corners)]


def choose_rim_edges(rng, w, d, h):
    top = rect_top_mids(w, d, h)
    bottom = rect_top_mids(w, d, 0.0)
    mode = rng.random()
    if mode < 0.4:
        return top
    if mode < 0.6:
        return rng.sample(top, 2)
    if mode < 0.8:
        return bottom
    return top + rng.sample(bottom, 2)


def turn2(x, y, degrees):
    a = math.radians(degrees)
    c, s = math.cos(a), math.sin(a)
    return x * c - y * s, x * s + y * c


def l_profile(rng):
    w = snap(rng.uniform(35, 65), 5)
    d = snap(rng.uniform(30, 55), 5)
    foot = snap(rng.uniform(7, 14))
    wall = snap(rng.uniform(7, 14))
    if foot >= w - 5 or wall >= d - 5:
        return None
    return [[0, 0], [w, 0], [w, wall], [foot, wall], [foot, d], [0, d]]


def u_profile(rng):
    w = snap(rng.uniform(36, 65), 5)
    d = snap(rng.uniform(28, 55), 5)
    wall = snap(rng.uniform(7, 13))
    floor = snap(rng.uniform(7, 15))
    if 2 * wall >= w - 8 or floor >= d - 5:
        return None
    return [[0, 0], [w, 0], [w, d], [w - wall, d], [w - wall, floor],
            [wall, floor], [wall, d], [0, d]]


def t_profile(rng):
    w = snap(rng.uniform(36, 65), 5)
    d = snap(rng.uniform(28, 55), 5)
    bar = snap(rng.uniform(7, 13))
    stem = snap(rng.uniform(8, 18))
    if bar >= d - 5 or stem >= w - 10:
        return None
    return [[0, 0], [w, 0], [w, bar], [(w + stem) / 2, bar],
            [(w + stem) / 2, d], [(w - stem) / 2, d], [(w - stem) / 2, bar],
            [0, bar]]


def ccw(points):
    area = 0.0
    for (x1, y1), (x2, y2) in zip(points, points[1:] + points[:1]):
        area += x1 * y2 - x2 * y1
    return points if area > 0 else list(reversed(points))


def interior_point(polygon, margin):
    """A point of a simple polygon at least `margin` from every edge."""
    def inside(x, y):
        hit = False
        n = len(polygon)
        for i in range(n):
            x1, y1 = polygon[i]
            x2, y2 = polygon[(i + 1) % n]
            if (y1 > y) != (y2 > y):
                xc = x1 + (y - y1) * (x2 - x1) / (y2 - y1)
                if x < xc:
                    hit = not hit
        return hit

    def dist(x, y):
        best = 1.0e18
        n = len(polygon)
        for i in range(n):
            x1, y1 = polygon[i]
            x2, y2 = polygon[(i + 1) % n]
            dx, dy = x2 - x1, y2 - y1
            l2 = dx * dx + dy * dy
            t = 0.0 if l2 == 0 else max(0.0, min(1.0,
                ((x - x1) * dx + (y - y1) * dy) / l2))
            best = min(best, math.hypot(x - (x1 + t * dx), y - (y1 + t * dy)))
        return best

    xs = [p[0] for p in polygon]
    ys = [p[1] for p in polygon]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    best, best_d = None, -1.0
    for i in range(1, 40):
        x = x0 + (x1 - x0) * i / 40.0
        for j in range(1, 40):
            y = y0 + (y1 - y0) * j / 40.0
            if not inside(x, y):
                continue
            d = dist(x, y)
            if d > best_d:
                best, best_d = (x, y), d
    if best is None or best_d < margin:
        return None
    return best


def prism_bracket(rng, with_hole=False):
    profile = rng.choice([l_profile, u_profile, t_profile])(rng)
    if profile is None:
        return None
    profile = ccw(profile)
    depth = snap(rng.uniform(14, 32))
    angle = rng.choice([0, 0, 15, 30, 45, 90, 180, 270])
    polygon = []
    for x, y in profile:
        rx, ry = turn2(x, y, angle)
        polygon.append([round(rx, 9), round(ry, 9), 0.0])
    ops = [{"id": "body", "op": "prism", "polygon": polygon,
            "vector": [0.0, 0.0, depth]}]
    lengths = [math.dist(profile[i], profile[(i + 1) % len(profile)])
               for i in range(len(profile))]
    shortest = min(lengths)
    room = min(4.0, 0.35 * shortest - 0.5)
    if room < 0.5:
        return None
    r = snap(rng.uniform(0.5, room))
    if r <= 0.0:
        return None
    turns = []
    n = len(profile)
    for i in range(n):
        before = profile[i - 1]
        here = profile[i]
        after = profile[(i + 1) % n]
        ax, ay = here[0] - before[0], here[1] - before[1]
        bx, by = after[0] - here[0], after[1] - here[1]
        turns.append(ax * by - ay * bx > 0.0)
    usable = [i for i in range(n)
              if 2 * r + 1.5 < lengths[i - 1] and 2 * r + 1.5 < lengths[i]]
    if not usable:
        return None
    chosen = rng.sample(usable, min(len(usable), rng.randint(1, 3)))
    pts = []
    for i in chosen:
        rx, ry = turn2(profile[i][0], profile[i][1], angle)
        pts.append([rx, ry, depth / 2])
    kind = rng.choice(["fillet", "fillet", "chamfer"])
    op = {"id": "blended", "op": kind, "base": "body",
          "edges": [{"near": p} for p in pts]}
    op["radius" if kind == "fillet" else "distance"] = r
    ops.append(op)
    base = "blended"
    if with_hole:
        # A round hole in the thickest straight region; only when it fits.
        best = max(range(n - 1), key=lambda i: lengths[i])
        a, b = profile[best], profile[(best + 1) % n]
        cx, cy = (a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0
        span = min(lengths[best], min(w for w in [max(p[0] for p in profile)
                                                  - min(p[0] for p in profile)]))
        hr = snap(min(4.0, 0.25 * lengths[best], 0.4 * depth), 0.5)
        if hr >= 1.0 and lengths[best] > 2 * hr + 2 * r + 2:
            hx, hy = turn2(cx, cy, angle)
            ops.append({"id": "hole", "op": "cylinder", "radius": hr,
                        "height": depth + 2, "at": [hx, hy, -1]})
            ops.append({"id": "drilled", "op": "cut", "base": base,
                        "tools": ["hole"]})
            base = "drilled"
    # A point of the top face well clear of every edge and every blend, so
    # selecting the open face cannot land on a blend.
    spot = interior_point(profile, r + 1.5)
    if spot is None:
        return None
    rx, ry = turn2(spot[0], spot[1], angle)
    return ops, base, [rx, ry, depth], depth


def face_point(w, d, z, r_used, hole):
    """A point well inside the top or bottom face, clear of blends and a hole."""
    margin = r_used + 2.0
    best, best_clear = None, -1.0e9
    for i in range(1, 24):
        for j in range(1, 24):
            x, y = w * i / 24.0, d * j / 24.0
            if not (margin <= x <= w - margin and margin <= y <= d - margin):
                continue
            clear = min(x - margin, w - margin - x,
                        y - margin, d - margin - y)
            if hole is not None:
                clear = min(clear, math.hypot(x - hole[0], y - hole[1])
                            - hole[2] - 1.0)
            if clear > best_clear:
                best, best_clear = (round(x, 9), round(y, 9), z), clear
    if best is None or best_clear < 0.25:
        return [w / 2, d / 2, z]
    return [best[0], best[1], best[2]]


# ---------------------------------------------------------------- shell family

def shell_rounded_box(rng):
    w = snap(rng.uniform(45, 110), 5)
    d = snap(rng.uniform(35, 85), 5)
    h = snap(rng.uniform(22, 65), 5)
    rmax = min(7.0, 0.18 * min(w, d), 0.3 * h)
    if rmax < 1.0:
        return None
    r = snap(rng.uniform(1.0, rmax))
    tmax = min(3.5, 0.7 * r, 0.18 * min(w, d), 0.3 * h)
    if tmax < 0.5:
        return None
    t = snap(rng.uniform(0.5, tmax), 0.25)
    if t <= 0.0:
        return None
    ops = [parts.box("body", [w, d, h], [0, 0, 0])]
    if rng.random() < 0.78:
        edges = choose_vertical_edges(rng, w, d, h)
        r_used = r
        ops.append(blend_op(rng, "body", edges, r_used))
        base = "blended"
    else:
        # Rim blends are the documented hard case for shelling.
        edges = choose_rim_edges(rng, w, d, h)
        r_used = snap(min(r, 0.8 * h / 4), 0.25)
        if r_used < 0.5:
            return None
        ops.append(blend_op(rng, "body", edges, r_used))
        base = "blended"
    hole = None
    if rng.random() < 0.28:
        # A through-hole in the floor, drilled before shelling.
        hr = snap(rng.uniform(2.0, min(6.0, 0.2 * min(w, d))), 0.5)
        cx = snap(rng.uniform(w * 0.35, w * 0.65))
        cy = snap(rng.uniform(d * 0.35, d * 0.65))
        margin = max(r, r_used)
        if (cx - margin - t > hr and w - cx - margin - t > hr
                and cy - margin - t > hr and d - cy - margin - t > hr):
            ops.append({"id": "hole", "op": "cylinder", "radius": hr,
                        "height": h + 2, "at": [cx, cy, -1]})
            ops.append({"id": "drilled", "op": "cut", "base": base,
                        "tools": ["hole"]})
            base = "drilled"
            hole = (cx, cy, hr)
    open_choice = rng.random()
    if open_choice < 0.6:
        opens = [face_point(w, d, h, r_used, hole)]
    elif open_choice < 0.75:
        opens = [face_point(w, d, 0.0, r_used, hole)]
    elif open_choice < 0.85:
        opens = [face_point(w, d, h, r_used, hole),
                 face_point(w, d, 0.0, r_used, hole)]
    elif open_choice < 0.93:
        opens = [[w / 2, 0, h / 2]]
    else:
        opens = [face_point(w, d, h, r_used, hole),
                 face_point(w, d, 0.0, r_used, hole),
                 [0, d / 2, h / 2], [w, d / 2, h / 2]]
    ops.append({"id": "part", "op": "shell", "base": base, "thickness": t,
                "open_faces": [{"near": p} for p in opens]})
    return (parts.finish(ops, "h6_shell_box"), None, "h6_shell_box")


def shell_prism(rng):
    made = prism_bracket(rng, with_hole=False)
    if made is None:
        return None
    ops, base, top, depth = made
    w = max(p[0] for p in ops[0]["polygon"]) - min(p[0] for p in ops[0]["polygon"])
    d = max(p[1] for p in ops[0]["polygon"]) - min(p[1] for p in ops[0]["polygon"])
    tmax = min(3.0, 0.16 * max(8.0, min(w, d)), 0.25 * depth)
    blend = ops[1]
    r_used = blend.get("radius", blend.get("distance"))
    if blend["op"] == "fillet":
        # OpenCASCADE cannot offset a convex fillet arc when the wall is
        # thicker than the radius; keep most cases comparable, with a few
        # thicker walls left as KERN_ONLY validity checks.
        if rng.random() < 0.85:
            tmax = min(tmax, r_used - 0.25)
    if tmax < 0.5:
        return None
    t = snap(rng.uniform(0.5, tmax), 0.25)
    if t <= 0:
        return None
    ops.append({"id": "part", "op": "shell", "base": base, "thickness": t,
                "open_faces": [{"near": top}]})
    return (parts.finish(ops, "h6_shell_prism"), None, "h6_shell_prism")


def shell_cylinder(rng):
    radius = snap(rng.uniform(18, 45), 1.0)
    height = snap(rng.uniform(18, 50))
    r = snap(rng.uniform(1.0, min(6.0, radius * 0.22, height * 0.18)))
    if r < 0.5:
        return None
    ops = [parts.cylinder("body", radius, height, [0, 0, 0])]
    kind = rng.choice(["fillet", "fillet", "chamfer"])
    which = rng.choice(["top", "bottom", "both"])
    pts = []
    if which in ("top", "both"):
        pts.append([0.0, radius, height])
    if which in ("bottom", "both"):
        pts.append([0.0, radius, 0.0])
    op = {"id": "blended", "op": kind, "base": "body",
          "edges": [{"near": p} for p in pts]}
    op["radius" if kind == "fillet" else "distance"] = r
    ops.append(op)
    tmax = min(3.5, 0.2 * radius, 0.25 * height, max(0.6, 0.7 * r))
    if tmax < 0.5:
        return None
    t = snap(rng.uniform(0.5, tmax), 0.25)
    if t <= 0.0:
        return None
    if rng.random() < 0.8:
        # Open the end away from a single-end blend so OpenCASCADE has a
        # reference; both-ended blends can still be checked for validity.
        if which == "top":
            opens = [[0, 0, 0]]
        elif which == "bottom":
            opens = [[0, 0, height]]
        else:
            opens = rng.choice([[[0, 0, height]], [[0, 0, 0]],
                                [[0, 0, height], [0, 0, 0]]])
    else:
        opens = [[0, 0, height]]
        if rng.random() < 0.3:
            opens = [[0, 0, 0]]
        elif rng.random() < 0.15:
            opens = [[0, 0, height], [0, 0, 0]]
    ops.append({"id": "part", "op": "shell", "base": "blended",
                "thickness": t,
                "open_faces": [{"near": p} for p in opens]})
    return (parts.finish(ops, "h6_shell_cyl"), None, "h6_shell_cyl")


def shell_case(rng):
    pick = rng.random()
    if pick < 0.5:
        return shell_rounded_box(rng)
    if pick < 0.78:
        return shell_prism(rng)
    return shell_cylinder(rng)


# ---------------------------------------------------------------- pattern family

def blended_plate(rng):
    w = snap(rng.uniform(60, 145), 5)
    d = snap(rng.uniform(45, 105), 5)
    t = snap(rng.uniform(7, 16))
    rmax = min(7.0, 0.2 * min(w, d))
    r = snap(rng.uniform(1.0, rmax))
    ops = [parts.box("plate", [w, d, t], [0, 0, 0])]
    if rng.random() < 0.7:
        pts = rect_corners(w, d, t / 2)
    else:
        pts = rng.sample(rect_corners(w, d, t / 2), 2)
    ops.append(blend_op(rng, "plate", pts, r))
    return ops, w, d, t, r


def linear_pattern(rng):
    made = blended_plate(rng)
    if made is None:
        return None
    ops, w, d, t, r = made
    tool_kind = rng.choice(["cylinder", "cylinder", "cylinder", "box"])
    mode = "cut" if rng.random() < 0.7 else "fuse"
    if tool_kind == "cylinder":
        tr = snap(rng.uniform(2.0, 5.0))
        count = rng.randint(3, 6)
        spacing = snap(2.0 * tr + rng.uniform(3.0, 8.0))
        margin_x = r + tr + 4.0
        margin_y = r + tr + 4.0
        max_span_x = w - 2 * margin_x
        max_span_y = d - 2 * margin_y
        if max_span_x < spacing or max_span_y < spacing:
            return None
        along = rng.choice(["x", "y", "diag"])
        if along == "x":
            if spacing * (count - 1) > max_span_x:
                count = int(max_span_x // spacing) + 1
            if count < 2:
                return None
            sx, sy = spacing, 0.0
            y0 = snap(rng.uniform(margin_y, d - margin_y))
            x0 = margin_x + snap(rng.uniform(0, max(0.0, max_span_x - spacing * (count - 1))))
        elif along == "y":
            if spacing * (count - 1) > max_span_y:
                count = int(max_span_y // spacing) + 1
            if count < 2:
                return None
            sx, sy = 0.0, spacing
            x0 = snap(rng.uniform(margin_x, w - margin_x))
            y0 = margin_y + snap(rng.uniform(0, max(0.0, max_span_y - spacing * (count - 1))))
        else:
            step = spacing / math.sqrt(2.0)
            if step * (count - 1) > min(max_span_x, max_span_y):
                count = int(min(max_span_x, max_span_y) // step) + 1
            if count < 2:
                return None
            sx, sy = step, step
            x0 = margin_x + snap(rng.uniform(0, max(0.0, max_span_x - step * (count - 1))))
            y0 = margin_y + snap(rng.uniform(0, max(0.0, max_span_y - step * (count - 1))))
        height = t + 2.0 if mode == "cut" else snap(rng.uniform(5, 15))
        z0 = -1.0 if mode == "cut" else t - 1.0
        ops.append({"id": "tool", "op": "cylinder", "radius": tr,
                    "height": height, "at": [x0, y0, z0]})
        step = [sx, sy, 0.0]
    else:
        count = rng.randint(2, 5)
        lx = snap(rng.uniform(8, 18))
        ly = snap(rng.uniform(6, 14))
        spacing = lx + rng.uniform(3.0, 8.0)
        margin = r + 4.0
        if spacing * (count - 1) + lx > w - 2 * margin or ly > d - 2 * margin:
            return None
        x0 = margin + snap(rng.uniform(0, max(0.0, w - 2 * margin - lx - spacing * (count - 1))))
        y0 = snap(rng.uniform(margin, d - margin - ly))
        height = t + 2.0 if mode == "cut" else snap(rng.uniform(5, 13))
        z0 = -1.0 if mode == "cut" else t - 1.0
        ops.append({"id": "tool", "op": "box", "size": [lx, ly, height],
                    "at": [x0, y0, z0]})
        step = [spacing, 0.0, 0.0]
    ops.append({"id": "part", "op": "linear", "base": "blended",
                "tool": "tool", "count": count, "step": step, "mode": mode})
    return (parts.finish(ops, "h6_pattern_linear"), None, "h6_pattern_linear")


def polar_pattern(rng):
    kind_base = rng.random()
    if kind_base < 0.6:
        made = blended_plate(rng)
        if made is None:
            return None
        ops, w, d, t, r = made
        cx, cy = w / 2.0, d / 2.0
        inner = min(w / 2.0 - r, d / 2.0 - r) - 3.0
        base = "blended"
        top_z = t
    else:
        radius = snap(rng.uniform(22, 48), 1.0)
        height = snap(rng.uniform(12, 28))
        if radius < 12:
            return None
        ops = [parts.cylinder("body", radius, height, [0, 0, 0])]
        br = snap(rng.uniform(1.0, min(4.0, radius * 0.15, height * 0.2)))
        bkind = rng.choice(["fillet", "chamfer"])
        bop = {"id": "blended", "op": bkind, "base": "body",
               "edges": [{"near": [0.0, radius, height]}]}
        bop["radius" if bkind == "fillet" else "distance"] = br
        ops.append(bop)
        cx, cy = 0.0, 0.0
        inner = radius - br - 3.0
        base = "blended"
        top_z = height
        t = height
    tr = snap(rng.uniform(2.0, 4.5))
    if inner - tr < 4.0:
        return None
    ring = snap(rng.uniform(tr + 3.0, inner - tr), 0.5)
    if ring <= tr + 2.0:
        return None
    count = rng.randint(4, 8)
    if 2 * ring * math.sin(PI / count) <= 2 * tr + 1.0:
        return None
    full = rng.random() < 0.6
    angle = 360.0 if full else rng.choice([120.0, 180.0, 240.0, 270.0])
    divisor = count if full else count - 1
    sep = angle / divisor
    if 2.0 * ring * math.sin(math.radians(sep) / 2.0) <= 2.0 * tr + 1.0:
        return None
    mode = "cut" if rng.random() < 0.7 else "fuse"
    height = t + 2.0 if mode == "cut" else snap(rng.uniform(5, 13))
    z0 = -1.0 if mode == "cut" else top_z - 1.0
    ops.append({"id": "tool", "op": "cylinder", "radius": tr,
                "height": height, "at": [cx + ring, cy, z0]})
    ops.append({"id": "part", "op": "polar", "base": base, "tool": "tool",
                "count": count, "at": [cx, cy, 0.0], "dir": [0.0, 0.0, 1.0],
                "angle_deg": angle, "mode": mode})
    return (parts.finish(ops, "h6_pattern_polar"), None, "h6_pattern_polar")


def mirror_pattern(rng):
    if rng.random() < 0.4:
        # Mirror the blended body itself (no tool).
        if rng.random() < 0.55:
            made = blended_plate(rng)
            if made is None:
                return None
            ops, w, d, t, r = made
            if rng.random() < 0.5:
                # Cut a hole off-centre before mirroring, so the body is chiral.
                hr = snap(rng.uniform(2.0, 4.5))
                hx = snap(rng.uniform(1.5 * r + hr + 3.0, w * 0.35))
                hy = snap(rng.uniform(1.5 * r + hr + 3.0, d * 0.4))
                ops.append({"id": "hole", "op": "cylinder", "radius": hr,
                            "height": t + 2, "at": [hx, hy, -1]})
                ops.append({"id": "drilled", "op": "cut", "base": "blended",
                            "tools": ["hole"]})
                base = "drilled"
            else:
                base = "blended"
            normal = rng.choice([[1, 0, 0], [0, 1, 0], [1, 1, 0],
                                 [1, -1, 0], [0, 0, 1]])
            origin = [w / 2, d / 2, t / 2]
            if rng.random() < 0.3:
                origin = [0, 0, 0]
            ops.append({"id": "part", "op": "mirror", "base": base,
                        "at": origin, "normal": normal})
            return (parts.finish(ops, "h6_pattern_mirror_body"), None,
                    "h6_pattern_mirror_body")
        made = prism_source(rng)
        if made is None:
            return None
        ops, base, w, d, h = made
        normal = rng.choice([[1, 0, 0], [0, 1, 0], [1, 1, 0]])
        origin = rng.choice([[0, 0, 0], [w / 2, d / 2, 0]])
        ops.append({"id": "part", "op": "mirror", "base": base,
                    "at": origin, "normal": normal})
        return (parts.finish(ops, "h6_pattern_mirror_prism"), None,
                "h6_pattern_mirror_prism")
    made = blended_plate(rng)
    if made is None:
        return None
    ops, w, d, t, r = made
    tr = snap(rng.uniform(2.0, 5.0))
    mode = "cut" if rng.random() < 0.65 else "fuse"
    plane_x = rng.choice([w / 2.0, w / 2.0, w * 0.45, w * 0.55])
    plane_y = rng.choice([d / 2.0, d / 2.0, d * 0.45, d * 0.55])
    plane_normal = rng.choice([[1, 0, 0], [1, 0, 0], [0, 1, 0], [0, 1, 0],
                               [1, 1, 0], [1, -1, 0]])
    margin_x = r + tr + 3.0
    margin_y = r + tr + 3.0
    if plane_normal == [1, 0, 0]:
        dmax = min(plane_x - margin_x, w - margin_x - plane_x)
        if dmax <= tr + 1.5:
            return None
        off = snap(rng.uniform(tr + 1.5, dmax))
        tx = plane_x + off
        ty = snap(rng.uniform(margin_y, d - margin_y))
        origin = [plane_x, 0, 0]
        mirror_x, mirror_y = plane_x - off, ty
    elif plane_normal == [0, 1, 0]:
        dmax = min(plane_y - margin_y, d - margin_y - plane_y)
        if dmax <= tr + 1.5:
            return None
        off = snap(rng.uniform(tr + 1.5, dmax))
        ty = plane_y + off
        tx = snap(rng.uniform(margin_x, w - margin_x))
        origin = [0, plane_y, 0]
        mirror_x, mirror_y = tx, plane_y - off
    else:
        # Diagonal mirror through the plate centre.
        origin = [w / 2, d / 2, 0]
        max_dx = min(w / 2.0 - margin_x, d / 2.0 - margin_y)
        if max_dx <= 2.0:
            return None
        dx = snap(rng.uniform(0.35 * max_dx, 0.8 * max_dx))
        dy = snap(rng.uniform(0.35 * max_dx, 0.8 * max_dx)) * (0.75 if d < w else 1.0)
        if abs(dx) < 1.0 or abs(dy) < 1.0:
            return None
        if plane_normal == [1, 1, 0]:
            sweep = math.sqrt(dx * dx + dy * dy)
            if sweep > max_dx:
                scale = 0.8 * max_dx / sweep
                dx, dy = dx * scale, dy * scale
            tx, ty = w / 2 + dx, d / 2 + dy
            mirror_x, mirror_y = w / 2 - dy, d / 2 - dx
        else:
            if math.hypot(dx - dy, dy - dx) <= 2 * tr + 2.0:
                return None
            tx, ty = w / 2 + dx, d / 2 + dy
            mirror_x, mirror_y = w / 2 + dy, d / 2 + dx
    for x in (tx, mirror_x):
        if x < margin_x - 1e-9 or x > w - margin_x + 1e-9:
            return None
    for y in (ty, mirror_y):
        if y < margin_y - 1e-9 or y > d - margin_y + 1e-9:
            return None
    if math.hypot(tx - mirror_x, ty - mirror_y) <= 2 * tr + 2.0:
        return None
    height = t + 2.0 if mode == "cut" else snap(rng.uniform(5, 13))
    z0 = -1.0 if mode == "cut" else t - 1.0
    ops.append({"id": "tool", "op": "cylinder", "radius": tr,
                "height": height, "at": [tx, ty, z0]})
    ops.append({"id": "part", "op": "mirror", "base": "blended",
                "tool": "tool", "at": origin,
                "normal": plane_normal, "mode": mode})
    return (parts.finish(ops, "h6_pattern_mirror_tool"), None,
            "h6_pattern_mirror_tool")


def pattern_case(rng):
    pick = rng.random()
    if pick < 0.38:
        return linear_pattern(rng)
    if pick < 0.72:
        return polar_pattern(rng)
    return mirror_pattern(rng)


# ---------------------------------------------------------------- scale family

def blend_source(rng):
    """A small filleted/chamfered solid and its bounding centre."""
    pick = rng.random()
    if pick < 0.45:
        w = snap(rng.uniform(30, 80), 5)
        d = snap(rng.uniform(25, 65), 5)
        h = snap(rng.uniform(12, 35))
        rmax = min(6.0, 0.2 * min(w, d), 0.25 * h)
        if rmax < 1.0:
            return None
        r = snap(rng.uniform(1.0, rmax))
        ops = [parts.box("body", [w, d, h], [0, 0, 0])]
        if rng.random() < 0.7:
            pts = rect_corners(w, d, h / 2)
            if rng.random() < 0.35:
                pts = rng.sample(pts, rng.randint(1, 4))
        else:
            pts = choose_rim_edges(rng, w, d, h)
            r = min(r, 0.7 * h / 4)
            if r < 0.5:
                return None
        ops.append(blend_op(rng, "body", pts, r))
        base = "blended"
        if rng.random() < 0.4:
            hr = snap(rng.uniform(1.5, min(4.5, 0.2 * min(w, d))), 0.5)
            if (w - 2.0 * (hr + r + 3.0) > 2.0
                    and d - 2.0 * (hr + r + 3.0) > 2.0):
                hx = snap(rng.uniform(hr + r + 3.0, w - hr - r - 3.0))
                hy = snap(rng.uniform(hr + r + 3.0, d - hr - r - 3.0))
                if hx > hr + r + 1 and hy > hr + r + 1:
                    ops.append({"id": "hole", "op": "cylinder", "radius": hr,
                                "height": h + 2, "at": [hx, hy, -1]})
                    ops.append({"id": "drilled", "op": "cut", "base": base,
                                "tools": ["hole"]})
                    base = "drilled"
        return ops, base, [w / 2, d / 2, h / 2]
    if pick < 0.75:
        radius = snap(rng.uniform(15, 45), 1.0)
        height = snap(rng.uniform(12, 40))
        r = snap(rng.uniform(1.0, min(5.0, radius * 0.2, height * 0.2)))
        if r < 0.5:
            return None
        kind = rng.choice(["fillet", "fillet", "chamfer"])
        which = rng.choice(["top", "bottom", "both"])
        pts = []
        if which in ("top", "both"):
            pts.append([0.0, radius, height])
        if which in ("bottom", "both"):
            pts.append([0.0, radius, 0.0])
        ops = [parts.cylinder("body", radius, height, [0, 0, 0])]
        op = {"id": "blended", "op": kind, "base": "body",
              "edges": [{"near": p} for p in pts]}
        op["radius" if kind == "fillet" else "distance"] = r
        ops.append(op)
        return ops, "blended", [0.0, 0.0, height / 2]
    made = prism_source(rng, small=True)
    if made is None:
        return None
    ops, base, w, d, h = made
    return ops, base, [w / 2, d / 2, h / 2]


def prism_source(rng, small=False):
    profile = rng.choice([l_profile, u_profile, t_profile])(rng)
    if profile is None:
        return None
    profile = ccw(profile)
    depth = snap(rng.uniform(12, 30) if not small else rng.uniform(10, 22))
    ops = [{"id": "body", "op": "prism",
            "polygon": [[x, y, 0.0] for x, y in profile],
            "vector": [0.0, 0.0, depth]}]
    lengths = [math.dist(profile[i], profile[(i + 1) % len(profile)])
               for i in range(len(profile))]
    shortest = min(lengths)
    room = min(4.0, 0.35 * shortest - 0.5)
    if room < 0.5:
        return None
    r = snap(rng.uniform(0.5, room))
    if r <= 0:
        return None
    turns = []
    n = len(profile)
    for i in range(n):
        before, here, after = profile[i - 1], profile[i], profile[(i + 1) % n]
        ax, ay = here[0] - before[0], here[1] - before[1]
        bx, by = after[0] - here[0], after[1] - here[1]
        turns.append(ax * by - ay * bx > 0.0)
    usable = [i for i in range(n)
              if 2 * r + 1.5 < lengths[i - 1] and 2 * r + 1.5 < lengths[i]]
    if not usable:
        return None
    chosen = rng.sample(usable, min(len(usable), rng.randint(1, 4)))
    kind = rng.choice(["fillet", "fillet", "chamfer"])
    op = {"id": "blended", "op": kind, "base": "body",
          "edges": [{"near": [profile[i][0], profile[i][1], depth / 2]}
                    for i in chosen]}
    op["radius" if kind == "fillet" else "distance"] = r
    ops.append(op)
    w = max(p[0] for p in profile) - min(p[0] for p in profile)
    d = max(p[1] for p in profile) - min(p[1] for p in profile)
    return ops, "blended", w, d, depth


def scale_case(rng):
    made = blend_source(rng)
    if made is None:
        return None
    ops, base, centre = made
    factor = rng.choice([0.05, 0.1, 0.25, 0.5, 1.5, 2.0, 2.5, 4.0,
                         10.0, 25.0, 100.0])
    where = rng.choice(["origin", "centre", "offset", "centre"])
    if where == "origin":
        at = [0.0, 0.0, 0.0]
    elif where == "centre":
        at = centre
    else:
        at = [centre[0] + snap(rng.uniform(-10, 10)),
              centre[1] + snap(rng.uniform(-10, 10)),
              centre[2] + snap(rng.uniform(-6, 6))]
    ops.append({"id": "part", "op": "scale", "base": base,
                "factor": factor, "at": at})
    return (parts.finish(ops, "h6_scale_%g" % factor), None,
            "h6_scale_%g" % factor)


# ---------------------------------------------------------------- import family

def import_source(rng):
    """A source part with a known simple geometry, deterministic on the kern side."""
    pick = rng.random()
    if pick < 0.55:
        w = snap(rng.uniform(36, 70), 5)
        d = snap(rng.uniform(28, 55), 5)
        t = snap(rng.uniform(10, 22))
        rmax = min(5.0, 0.2 * min(w, d), 0.25 * t)
        if rmax < 1.0:
            return None
        r = snap(rng.uniform(1.0, rmax))
        ops = [parts.box("body", [w, d, t], [0, 0, 0])]
        pts = rng.sample(rect_corners(w, d, t / 2),
                         rng.choice([2, 4, 4]))
        ops.append(blend_op(rng, "body", pts, r))
        base = "blended"
        if rng.random() < 0.5:
            hr = snap(rng.uniform(2.0, min(5.0, 0.18 * min(w, d))), 0.5)
            if (w - 2.0 * (hr + r + 3.0) > 2.0
                    and d - 2.0 * (hr + r + 3.0) > 2.0):
                hx = snap(rng.uniform(hr + r + 3.0, w - hr - r - 3.0))
                hy = snap(rng.uniform(hr + r + 3.0, d - hr - r - 3.0))
                if hx > hr + r + 1 and hy > hr + r + 1:
                    ops.append({"id": "hole", "op": "cylinder", "radius": hr,
                                "height": t + 2, "at": [hx, hy, -1]})
                    ops.append({"id": "drilled", "op": "cut", "base": base,
                                "tools": ["hole"]})
                    base = "drilled"
        return points_recipe(ops, base), {
            "w": w, "d": d, "t": t, "r": r, "kind": "box"}
    if pick < 0.8:
        radius = snap(rng.uniform(16, 34), 1.0)
        height = snap(rng.uniform(14, 32))
        r = snap(rng.uniform(1.0, min(4.0, radius * 0.18, height * 0.18)))
        if r < 0.5:
            return None
        kind = rng.choice(["fillet", "fillet", "chamfer"])
        which = rng.choice(["top", "bottom", "both"])
        pts = []
        if which in ("top", "both"):
            pts.append([0.0, radius, height])
        if which in ("bottom", "both"):
            pts.append([0.0, radius, 0.0])
        ops = [parts.cylinder("body", radius, height, [0, 0, 0])]
        op = {"id": "blended", "op": kind, "base": "body",
              "edges": [{"near": p} for p in pts]}
        op["radius" if kind == "fillet" else "distance"] = r
        ops.append(op)
        return points_recipe(ops, "blended"), {
            "radius": radius, "height": height, "r": r, "kind": "cylinder"}
    made = prism_source(rng)
    if made is None:
        return None
    ops, base, w, d, h = made
    return points_recipe(ops, base), {"w": w, "d": d, "t": h, "r": 2.0,
                                      "kind": "prism"}


def points_recipe(ops, result):
    return parts.finish(ops, "h6_import_source")


def finish_import(ops, source):
    recipe = parts.finish(ops, "h6_import_feature")
    # Only ops and result: the recipe parser rejects any other top-level key.
    recipe["import_source"] = {"ops": source["ops"], "result": source["result"]}
    return recipe


def import_case(rng):
    made = import_source(rng)
    if made is None:
        return None
    source, meta = made
    ops = [{"id": "raw", "op": "import", "path": "@SOURCE@"}]
    base = "raw"
    kind = meta.get("kind")
    if kind == "cylinder":
        radius = meta["radius"]
        height = meta["height"]
        if rng.random() < 0.55:
            hr = snap(rng.uniform(1.5, min(4.5, radius * 0.25)))
            hx = snap(rng.uniform(-radius * 0.45, radius * 0.45))
            hy = snap(rng.uniform(-radius * 0.45, radius * 0.45))
            ops.append({"id": "tool1", "op": "cylinder", "radius": hr,
                        "height": height + 4, "at": [hx, hy, -2]})
            ops.append({"id": "cut1", "op": "cut", "base": base,
                        "tools": ["tool1"]})
        else:
            bx = snap(rng.uniform(radius * 0.35, radius * 0.7))
            by = snap(rng.uniform(radius * 0.35, radius * 0.7))
            bz = snap(rng.uniform(height * 0.45, height * 0.8))
            ops.append({"id": "tool1", "op": "box",
                        "size": [bx, by, bz],
                        "at": [radius * 0.35, radius * 0.35, height - bz * 0.6]})
            ops.append({"id": "cut1", "op": "cut", "base": base,
                        "tools": ["tool1"]})
        base = "cut1"
        blend_kind = rng.choice(["fillet", "fillet", "chamfer"])
        blend_r = snap(rng.uniform(0.5, 1.5))
        bl = {"id": "part", "op": blend_kind, "base": base,
              "edges": {"auto": rng.choice([1, 1, 2]),
                        "seed": rng.randrange(10 ** 6)}}
        bl["radius" if blend_kind == "fillet" else "distance"] = blend_r
        ops.append(bl)
        return (finish_import(ops, source), None, "h6_import_feature")

    w = meta.get("w", 40.0)
    d = meta.get("d", 40.0)
    t = meta.get("t", 14.0)
    if kind == "prism":
        blend_kind = rng.choice(["fillet", "fillet", "chamfer"])
        blend_r = snap(rng.uniform(0.5, 1.5))
        bl = {"id": "part", "op": blend_kind, "base": base,
              "edges": {"auto": rng.choice([1, 1, 2]),
                        "seed": rng.randrange(10 ** 6)}}
        bl["radius" if blend_kind == "fillet" else "distance"] = blend_r
        ops.append(bl)
        return (finish_import(ops, source), None, "h6_import_feature")
    blend_before = rng.random() < 0.33
    if blend_before:
        blend_kind = rng.choice(["fillet", "chamfer"])
        blend_r = snap(rng.uniform(0.5, min(1.5, 0.12 * min(w, d, t))), 0.5)
        if blend_r < 0.5:
            blend_r = 0.5
        bl = {"id": "blend0", "op": blend_kind, "base": base,
              "edges": {"auto": rng.choice([1, 1, 2]),
                        "seed": rng.randrange(10 ** 6)}}
        bl["radius" if blend_kind == "fillet" else "distance"] = blend_r
        ops.append(bl)
        base = "blend0"

    tool_style = rng.random()
    fuse = False
    if tool_style < 0.42:
        bx = snap(rng.uniform(w * 0.25, w * 0.45))
        by = snap(rng.uniform(d * 0.25, d * 0.45))
        bz = snap(rng.uniform(t * 0.45, t * 0.85))
        ops.append({"id": "tool1", "op": "box",
                    "size": [bx, by, bz],
                    "at": [w - bx * 0.6, d - by * 0.6, t - bz * 0.55]})
    elif tool_style < 0.8:
        hr = snap(rng.uniform(2.0, min(5.0, 0.18 * min(w, d))))
        hx = snap(rng.uniform(hr + 5.0, max(hr + 5.1, w - hr - 5.0)))
        hy = snap(rng.uniform(hr + 5.0, max(hr + 5.1, d - hr - 5.0)))
        ops.append({"id": "tool1", "op": "cylinder", "radius": hr,
                    "height": t + 4, "at": [hx, hy, -2]})
    else:
        fuse = True
        hr = snap(rng.uniform(2.5, min(5.0, 0.18 * min(w, d))))
        if w - 2.0 * (hr + 6.0) <= 1.0 or d - 2.0 * (hr + 6.0) <= 1.0:
            return None
        hx = snap(rng.uniform(hr + 6.0, w - hr - 6.0))
        hy = snap(rng.uniform(hr + 6.0, d - hr - 6.0))
        bh = snap(rng.uniform(5.0, 11.0))
        ops.append({"id": "tool1", "op": "cylinder", "radius": hr,
                    "height": bh, "at": [hx, hy, t - 1.0]})
    if fuse:
        ops.append({"id": "fused", "op": "fuse", "base": base,
                    "tools": ["tool1"]})
        base = "fused"
    else:
        ops.append({"id": "cut1", "op": "cut", "base": base,
                    "tools": ["tool1"]})
        base = "cut1"
    if not blend_before:
        blend_kind = rng.choice(["fillet", "fillet", "chamfer"])
        blend_r = snap(rng.uniform(0.5, min(1.5, 0.1 * min(w, d, t))), 0.5)
        if blend_r < 0.5:
            blend_r = 0.5
        bl = {"id": "blended", "op": blend_kind, "base": base,
              "edges": {"auto": rng.choice([1, 1, 2]),
                        "seed": rng.randrange(10 ** 6)}}
        bl["radius" if blend_kind == "fillet" else "distance"] = blend_r
        ops.append(bl)
        base = "blended"
        if rng.random() < 0.25:
            hr = snap(rng.uniform(1.5, 3.0))
            ops.append({"id": "tool2", "op": "cylinder", "radius": hr,
                        "height": t + 4, "at": [snap(w * 0.25), snap(d * 0.25), -2]})
            ops.append({"id": "part", "op": "cut", "base": base,
                        "tools": ["tool2"]})
    return (finish_import(ops, source), None, "h6_import_feature")

def case(rng, family):
    if family == "h6_shell":
        return shell_case(rng)
    if family == "h6_pattern":
        return pattern_case(rng)
    if family == "h6_scale":
        return scale_case(rng)
    if family == "h6_import":
        return import_case(rng)
    raise ValueError(family)
