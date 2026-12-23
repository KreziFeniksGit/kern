"""Generate 30 deterministic random pattern + chamfer/fillet recipes.

Base shapes cover box, cylinder, cone and sphere; the repeated tool is a
cylinder, box (linear on a box only) or sphere (dome/dimple on a planar top
face); the final operation is a chamfer or a fillet on selected edges, a face
or all edges.  The same seed always produces the same files.
"""

import json
import math
import os
import random

SEED = 20261220
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "random_recipes")
MANIFEST = os.path.join(HERE, "random_manifest.json")

MARGIN = 3.5
SPHERE_FOOT = math.sqrt(1.0 - 0.3 * 0.3)


def rnd(value, digits=9):
    return round(float(value), digits)


def pt(x, y, z):
    return [rnd(x), rnd(y), rnd(z)]


def circle_point(cx, cy, radius, angle, z):
    return (cx + radius * math.cos(angle), cy + radius * math.sin(angle), z)


def tool_point(center, radius, angle, z):
    return pt(
        center[0] + radius * math.cos(angle),
        center[1] + radius * math.sin(angle),
        z,
    )


def choose_gap(rng):
    return rng.uniform(3.2, 4.6)


def choose_linear_circle(rng, span, candidates=(2, 3, 4, 5), min_radius=1.4, max_radius=3.0):
    """Pick count, radius and spacing for a row of circles inside `span`."""
    counts = list(candidates)
    rng.shuffle(counts)
    for count in counts:
        if count > 2 and rng.random() < 0.35:
            continue
        gap = choose_gap(rng)
        upper = (span - (count - 1) * gap) / (2.0 * count)
        if upper >= min_radius:
            radius = rng.uniform(min_radius, min(upper, max_radius))
            step = 2.0 * radius + gap
            return count, rnd(radius, 4), rnd(step, 4), gap
    count = 2
    gap = choose_gap(rng)
    upper = (span - gap) / 4.0
    radius = max(0.9, min(min_radius, upper))
    step = 2.0 * radius + gap
    return count, rnd(radius, 4), rnd(step, 4), gap


def choose_polar_circle(rng, reach, candidates=(3, 4, 5, 6, 7, 8), min_radius=1.4, max_radius=3.0):
    """Pick count, radius and pitch radius for a ring of circles.

    `reach` is the largest allowed distance from the ring centre to the
    outermost point of a tool footprint, so the wall margin is kept.
    """
    counts = list(candidates)
    rng.shuffle(counts)
    for count in counts:
        if count > 3 and rng.random() < 0.35:
            continue
        gap = choose_gap(rng)
        for _ in range(8):
            radius = rng.uniform(min_radius, max_radius)
            dmax = reach - radius
            dmin = (radius + 0.5 * gap) / math.sin(math.pi / count)
            if dmin <= dmax:
                d = rng.uniform(dmin, dmax)
                return count, rnd(radius, 4), rnd(d, 4), gap
    count = 3
    gap = choose_gap(rng)
    radius = min(min_radius, max(0.8, reach * 0.2))
    dmax = reach - radius
    dmin = (radius + 0.5 * gap) / math.sin(math.pi / count)
    d = min(dmax, max(dmin, 0.5 * (dmax + dmin)))
    return count, rnd(radius, 4), rnd(d, 4), gap


def choose_linear_box(rng, span, across_span, candidates=(2, 3, 4)):
    counts = list(candidates)
    rng.shuffle(counts)
    for count in counts:
        gap = choose_gap(rng)
        upper = (span - (count - 1) * gap) / count
        if upper >= 3.5:
            along = rng.uniform(3.5, min(upper, 8.0))
            across = rng.uniform(3.5, min(across_span, 9.0))
            step = along + gap
            return count, rnd(along, 4), rnd(across, 4), rnd(step, 4), gap
    count = 2
    gap = choose_gap(rng)
    along = max(2.5, min(4.0, (span - gap) / 2.0))
    across = max(2.5, min(5.0, across_span))
    return count, rnd(along, 4), rnd(across, 4), rnd(along + gap, 4), gap


def make_pattern(rng, base_kind, dims):
    """Build the base, tool and pattern ops; return selector geometry."""
    ops = []
    line = 1
    base_kind = base_kind

    polar = rng.random() < 0.5
    mode = rng.choice(["cut", "fuse"])
    pattern_name = "polar" if polar else "linear"

    if base_kind == "box":
        L, W, H = dims
        ops.append({"id": "base", "op": "box", "size": [rnd(L), rnd(W), rnd(H)], "at": [0, 0, 0], "line": line})
        line += 1
        center = (L / 2.0, W / 2.0)
        top_outer = [pt(L / 2, 0, H), pt(L, W / 2, H), pt(L / 2, W, H), pt(0, W / 2, H)]
        bottom_outer = [pt(L / 2, 0, 0), pt(L, W / 2, 0), pt(L / 2, W, 0), pt(0, W / 2, 0)]
        vertical_outer = [pt(0, 0, H / 2), pt(L, 0, H / 2), pt(L, W, H / 2), pt(0, W, H / 2)]
        side_face = pt(0, W / 2, H / 2)
        if polar or mode == "cut" or True:
            pass
    elif base_kind == "cylinder":
        R, H = dims
        ops.append({"id": "base", "op": "cylinder", "radius": rnd(R), "height": rnd(H), "at": [0, 0, 0], "line": line})
        line += 1
        center = (0.0, 0.0)
        radius_top = R
        top_outer = [tool_point(center, R, 0.73, H)]
        bottom_outer = [tool_point(center, R, 0.73, 0)]
        vertical_outer = []
        side_face = None
    elif base_kind == "cone":
        R1, R2, H = dims
        ops.append({
            "id": "base", "op": "cone", "radius1": rnd(R1), "radius2": rnd(R2),
            "height": rnd(H), "at": [0, 0, 0], "dir": [0, 0, 1], "line": line,
        })
        line += 1
        center = (0.0, 0.0)
        radius_top = R2
        top_outer = [tool_point(center, R2, 0.73, H)]
        bottom_outer = [tool_point(center, R1, 0.73, 0)]
        vertical_outer = []
        side_face = None
    else:
        raise ValueError(base_kind)

    # Tool choice.
    if base_kind == "box":
        tool_kind = rng.choice(["cylinder", "cylinder", "box", "sphere"])
    else:
        tool_kind = rng.choice(["cylinder", "cylinder", "sphere"])
    if polar and tool_kind == "box":
        tool_kind = "cylinder"
    if not polar and base_kind != "box" and tool_kind == "box":
        tool_kind = "cylinder"

    if base_kind == "box":
        span_along = max(L, W) if not polar else 0.0
        across_span = min(L, W) - 2.0 * MARGIN
        half_min = min(L, W) / 2.0
        if polar:
            dmax_base = half_min - MARGIN
        else:
            axis = rng.choice(["x", "y"])
            along_dim = L if axis == "x" else W
            across_dim = W if axis == "x" else L
            span = along_dim - 2.0 * MARGIN
            across_span = across_dim - 2.0 * MARGIN
            dmax_base = 0.0
    else:
        span = 2.0 * (radius_top - MARGIN)
        across_span = span
        half_min = radius_top
        dmax_base = radius_top - MARGIN
        if not polar:
            axis = "x"

    # The sphere dome/dimple footprint is smaller than the tool radius.
    if tool_kind == "sphere":
        min_tool_foot = 1.8
        max_tool_foot = 3.4
    elif tool_kind == "cylinder":
        min_tool_foot = 1.4
        max_tool_foot = 3.0
    else:
        min_tool_foot = 2.0
        max_tool_foot = 2.5

    if polar:
        if tool_kind == "sphere":
            count, foot, d, gap = choose_polar_circle(
                rng, dmax_base, min_radius=min_tool_foot, max_radius=max_tool_foot
            )
            rs = foot / SPHERE_FOOT
            tool_radius = rs
            tool_foot = foot
        else:
            count, tool_radius, d, gap = choose_polar_circle(
                rng, dmax_base, min_radius=min_tool_foot, max_radius=max_tool_foot
            )
            tool_foot = tool_radius
        a0 = rng.uniform(0.0, 2.0 * math.pi)
        centers = []
        for i in range(count):
            angle = a0 + 2.0 * math.pi * i / count
            centers.append((center[0] + d * math.cos(angle), center[1] + d * math.sin(angle), angle))
        positions = [(cx, cy) for cx, cy, _ in centers]
        angles = [angle for _, _, angle in centers]
        pattern = {
            "id": "pattern", "op": "polar", "base": "base", "tool": "tool",
            "count": count, "at": [rnd(center[0]), rnd(center[1]), 0], "dir": [0, 0, 1],
            "angle_deg": 360, "mode": mode, "line": line,
        }
        line += 1
        top_face_point = pt(center[0], center[1], H) if base_kind != "cone" else pt(0, 0, H)
    else:
        if tool_kind == "box":
            count, tool_len, tool_wid, step, gap = choose_linear_box(rng, span, across_span)
            tool_radius = None
            tool_foot = max(tool_len, tool_wid) * 0.5
            along_size = tool_len
        elif tool_kind == "sphere":
            count, foot, step, gap = choose_linear_circle(
                rng, span, min_radius=min_tool_foot, max_radius=max_tool_foot
            )
            tool_radius = foot / SPHERE_FOOT
            tool_foot = foot
            along_size = 2.0 * foot
        else:
            count, tool_radius, step, gap = choose_linear_circle(
                rng, span, min_radius=min_tool_foot, max_radius=max_tool_foot
            )
            tool_foot = tool_radius
            along_size = 2.0 * tool_radius
        positions = []
        for i in range(count):
            offset = (i - (count - 1) / 2.0) * step
            if base_kind == "box":
                px = L / 2.0 + offset if axis == "x" else L / 2.0
                py = W / 2.0 if axis == "x" else W / 2.0 + offset
            else:
                px = offset if axis == "x" else 0.0
                py = 0.0 if axis == "x" else offset
            positions.append((px, py))
        angles = [0.0] * count
        step_vec = [rnd(step), 0, 0] if axis == "x" else [0, rnd(step), 0]
        pattern = {
            "id": "pattern", "op": "linear", "base": "base", "tool": "tool",
            "count": count, "step": step_vec, "mode": mode, "line": line,
        }
        line += 1
        if base_kind == "box":
            if axis == "x":
                top_face_point = pt(L / 2.0, W * 0.18, H)
            else:
                top_face_point = pt(L * 0.18, W / 2.0, H)
        else:
            # The row runs through the axis, so a point beside the row is
            # safely on the top face whatever the hole count is.
            top_face_point = pt(0, 0.45 * radius_top, H)

    # Tool geometry and selector points.
    tool_top_rims = []
    tool_seams = []
    tool_tops = []
    boss_h = rng.uniform(4.5, 8.0)
    if tool_kind == "cylinder":
        if mode == "cut":
            tool = {"id": "tool", "op": "cylinder", "radius": rnd(tool_radius), "height": rnd(H + 4.0),
                    "at": [rnd(positions[0][0]), rnd(positions[0][1]), -2], "line": line}
            line += 1
            top_z = H
            rim_z = H
        else:
            start_z = H - 1.5
            top_z = H + boss_h
            tool = {"id": "tool", "op": "cylinder", "radius": rnd(tool_radius),
                    "height": rnd(boss_h + 1.5),
                    "at": [rnd(positions[0][0]), rnd(positions[0][1]), rnd(start_z)], "line": line}
            line += 1
            rim_z = top_z
        for idx, ((cx, cy), ang) in enumerate(zip(positions, angles)):
            theta = 0.63 + 0.17 * idx
            tool_top_rims.append(tool_point((cx, cy), tool_radius, theta, rim_z))
            if mode == "fuse":
                tool_seams.append(tool_point((cx, cy), tool_radius, theta, H))
    elif tool_kind == "box":
        if mode == "cut":
            top_z = H
            start_z = -2.0
            height = H + 4.0
        else:
            start_z = H - 1.5
            top_z = H + boss_h
            height = boss_h + 1.5
        if axis == "x":
            size = [rnd(tool_len), rnd(tool_wid), rnd(height)]
        else:
            size = [rnd(tool_wid), rnd(tool_len), rnd(height)]
        tool = {"id": "tool", "op": "box", "size": size,
                "at": [rnd(positions[0][0] - size[0] / 2.0), rnd(positions[0][1] - size[1] / 2.0), rnd(start_z)],
                "line": line}
        line += 1
        for idx, (cx, cy) in enumerate(positions):
            sx, sy = size[0], size[1]
            # midpoint of the lower side and left side of the tool's top rectangle
            tool_top_rims.append(pt(cx, cy - sy / 2.0, top_z))
            tool_tops.append(pt(cx, cy, top_z))
            if mode == "fuse":
                tool_seams.append(pt(cx, cy - sy / 2.0, H))
    else:  # sphere dome or dimple on a planar top face
        start_sign = 1.0 if mode == "cut" else -1.0
        tool = {"id": "tool", "op": "sphere", "radius": rnd(tool_radius),
                "at": [rnd(positions[0][0]), rnd(positions[0][1]), rnd(H + 0.3 * start_sign * tool_radius)],
                "line": line}
        line += 1
        for idx, ((cx, cy), ang) in enumerate(zip(positions, angles)):
            theta = 0.51 + 0.13 * idx
            tool_top_rims.append(tool_point((cx, cy), tool_foot, theta, H))
            tool_seams.append(tool_point((cx, cy), tool_foot, theta, H))

    ops.append(tool)
    ops.append(pattern)

    # Root op id is named "pattern"; the result is the final blend.
    return {
        "ops": ops,
        "line": line,
        "base_kind": base_kind,
        "pattern": pattern_name,
        "mode": mode,
        "tool_kind": tool_kind,
        "count": pattern["count"],
        "top_outer": top_outer,
        "bottom_outer": bottom_outer,
        "vertical_outer": vertical_outer,
        "top_face_point": top_face_point,
        "side_face": side_face,
        "tool_top_rims": tool_top_rims,
        "tool_seams": tool_seams,
        "tool_tops": tool_tops,
        "gap": gap,
        "margin": MARGIN,
        "tool_foot": tool_foot,
        "tool_radius": tool_radius,
        "top_z": H,
        "cone_radius": radius_top if base_kind == "cone" else None,
    }


def make_sphere(rng, template, forced=None):
    ops = []
    line = 1
    if template == "tower":
        R = float(rng.randrange(20, 30, 2))
        rn = rnd(R * rng.uniform(0.62, 0.72), 4)
        top_z = rnd(R + rng.uniform(3.0, 6.0), 4)
        ops.append({"id": "ball", "op": "sphere", "radius": rnd(R), "at": [0, 0, 0], "line": line})
        line += 1
        ops.append({"id": "neck", "op": "cylinder", "radius": rn, "height": top_z, "at": [0, 0, 0], "line": line})
        line += 1
        ops.append({"id": "base", "op": "fuse", "base": "ball", "tools": ["neck"], "line": line})
        line += 1
        seam_z = math.sqrt(R * R - rn * rn)
        outer_top = [tool_point((0, 0), rn, 0.73, top_z)]
        outer_bottom = [tool_point((0, 0), rn, 0.73, seam_z)]
        seam_pts = [tool_point((0, 0), rn, 1.11, seam_z)]
        top_face_candidates = True
        region_radius = rn
        hole_bottom = -R - 2.0
        hole_height = top_z - hole_bottom + 2.0
        base_top = top_z
        side_face = None
    else:  # capsule: sphere common coaxial cylinder
        R = float(rng.randrange(18, 28, 2))
        rn = rnd(R * rng.uniform(0.60, 0.70), 4)
        ops.append({"id": "ball", "op": "sphere", "radius": rnd(R), "at": [0, 0, 0], "line": line})
        line += 1
        ops.append({"id": "trim", "op": "cylinder", "radius": rn, "height": rnd(2.0 * R), "at": [0, 0, rnd(-R)], "line": line})
        line += 1
        ops.append({"id": "base", "op": "common", "base": "ball", "tools": ["trim"], "line": line})
        line += 1
        seam_z = math.sqrt(R * R - rn * rn)
        outer_top = [tool_point((0, 0), rn, 0.73, seam_z)]
        outer_bottom = [tool_point((0, 0), rn, 0.73, -seam_z)]
        seam_pts = []
        top_face_candidates = False
        region_radius = rn
        hole_bottom = -R - 2.0
        hole_height = 2.0 * R + 4.0
        base_top = None
        side_face = None

    polar = rng.random() < 0.5
    mode = rng.choice(["cut", "fuse"])
    if forced is not None:
        pattern_forced, mode = forced
        polar = pattern_forced == "polar"
    if template == "capsule" and mode == "fuse":
        # A ring keeps every boss at the same height on the spherical cap;
        # a row would copy the first boss's top height onto other positions.
        polar = True
    pattern_name = "polar" if polar else "linear"
    tool_kind = "cylinder" if template == "capsule" else rng.choice(["cylinder", "cylinder", "sphere"])
    span = 2.0 * (region_radius - MARGIN)
    dmax_base = region_radius - MARGIN

    if tool_kind == "cylinder":
        min_foot, max_foot = 1.4, 2.8
    elif tool_kind == "sphere":
        min_foot, max_foot = 1.8, 3.2
    else:
        min_foot, max_foot = 1.4, 2.8

    if polar:
        count, foot, d, gap = choose_polar_circle(rng, dmax_base, min_radius=min_foot, max_radius=max_foot)
        if tool_kind == "sphere":
            tool_radius = foot / SPHERE_FOOT
            tool_foot = foot
        else:
            tool_radius = foot
            tool_foot = foot
        a0 = rng.uniform(0.0, 2.0 * math.pi)
        positions = []
        angles = []
        for i in range(count):
            angle = a0 + 2.0 * math.pi * i / count
            positions.append((d * math.cos(angle), d * math.sin(angle)))
            angles.append(angle)
        pattern = {
            "id": "pattern", "op": "polar", "base": "base", "tool": "tool",
            "count": count, "at": [0, 0, 0], "dir": [0, 0, 1], "angle_deg": 360,
            "mode": mode, "line": line,
        }
        line += 1
    else:
        count, foot, step, gap = choose_linear_circle(rng, span, min_radius=min_foot, max_radius=max_foot)
        if tool_kind == "sphere":
            tool_radius = foot / SPHERE_FOOT
            tool_foot = foot
        else:
            tool_radius = foot
            tool_foot = foot
        positions = []
        angles = []
        for i in range(count):
            offset = (i - (count - 1) / 2.0) * step
            positions.append((offset, 0.0))
            angles.append(0.0)
        pattern = {
            "id": "pattern", "op": "linear", "base": "base", "tool": "tool",
            "count": count, "step": [rnd(step), 0, 0], "mode": mode, "line": line,
        }
        line += 1

    tool_top_rims = []
    tool_seams = []
    tool_tops = []
    boss_h = rng.uniform(4.0, 7.0)
    if tool_kind == "cylinder" and mode == "cut":
        tool = {"id": "tool", "op": "cylinder", "radius": rnd(tool_radius), "height": rnd(hole_height),
                "at": [rnd(positions[0][0]), rnd(positions[0][1]), rnd(hole_bottom)], "line": line}
        line += 1
        if template == "tower":
            for idx, (cx, cy) in enumerate(positions):
                tool_top_rims.append(tool_point((cx, cy), tool_radius, 0.63 + 0.17 * idx, top_z))
        else:
            for idx, (cx, cy) in enumerate(positions):
                theta = 0.63 + 0.17 * idx
                px = cx + tool_radius * math.cos(theta)
                py = cy + tool_radius * math.sin(theta)
                z = math.sqrt(max(0.0, R * R - px * px - py * py))
                tool_top_rims.append(pt(px, py, z))
    elif tool_kind == "cylinder" and mode == "fuse":
        # Boss: a vertical cylinder sticking out of the top surface.
        if template == "tower":
            z_surface = top_z
            start_z = top_z - 1.5
            top_z_boss = top_z + boss_h
            hole_span = boss_h + 1.5
            shell_z = top_z
        else:
            d_here = math.hypot(positions[0][0], positions[0][1])
            z_surface = math.sqrt(max(0.0, R * R - d_here * d_here))
            start_z = z_surface - 5.0
            top_z_boss = z_surface + boss_h
            hole_span = top_z_boss - start_z
            shell_z = top_z_boss
        tool = {"id": "tool", "op": "cylinder", "radius": rnd(tool_radius), "height": rnd(hole_span),
                "at": [rnd(positions[0][0]), rnd(positions[0][1]), rnd(start_z)], "line": line}
        line += 1
        for idx, (cx, cy) in enumerate(positions):
            theta = 0.63 + 0.17 * idx
            if template == "tower":
                zz = top_z_boss
            else:
                d_here = math.hypot(cx, cy)
                zz = math.sqrt(max(0.0, R * R - d_here * d_here)) + boss_h
            tool_top_rims.append(tool_point((cx, cy), tool_radius, theta, zz))
            tool_tops.append(pt(cx, cy, zz))
    else:  # sphere tool on tower top plane
        start_sign = 1.0 if mode == "cut" else -1.0
        tool = {"id": "tool", "op": "sphere", "radius": rnd(tool_radius),
                "at": [rnd(positions[0][0]), rnd(positions[0][1]), rnd(top_z + 0.3 * start_sign * tool_radius)],
                "line": line}
        line += 1
        for idx, (cx, cy) in enumerate(positions):
            tool_top_rims.append(tool_point((cx, cy), tool_foot, 0.51 + 0.13 * idx, top_z))
            tool_seams.append(tool_point((cx, cy), tool_foot, 0.51 + 0.13 * idx, top_z))

    ops.append(tool)
    ops.append(pattern)

    if template == "tower":
        if polar:
            top_face_point = pt(0, 0, top_z)
        else:
            top_face_point = pt(0, 0.5 * region_radius, top_z)
    else:
        top_face_point = None
        if tool_kind == "sphere":
            # not used for capsule
            top_face_point = None
        if mode == "fuse" and tool_tops:
            top_face_point = None  # boss top faces are selected by near points
    return {
        "ops": ops,
        "line": line,
        "base_kind": "sphere",
        "pattern": pattern_name,
        "mode": mode,
        "tool_kind": tool_kind,
        "count": pattern["count"],
        "top_outer": outer_top,
        "bottom_outer": outer_bottom,
        "vertical_outer": [],
        "top_face_point": top_face_point,
        "side_face": side_face,
        "tool_top_rims": tool_top_rims,
        "tool_seams": tool_seams,
        "tool_tops": tool_tops,
        "gap": gap,
        "margin": MARGIN,
        "tool_foot": tool_foot,
        "tool_radius": tool_radius,
        "top_z": top_z if template == "tower" else None,
        "cone_radius": None,
        "sphere_template": template,
        "sphere_radius": R,
        "tower_radius": rn,
        "seam_points": seam_pts,
    }


INTENTS = (
    ["all_edges"] * 5
    + ["face_top"] * 7
    + ["face_side"] * 2
    + ["near_outer_top"] * 4
    + ["near_outer_bottom"] * 2
    + ["near_vertical"] * 2
    + ["near_tool_one"] * 3
    + ["near_tool_all"] * 3
    + ["near_mix"] * 2
)


def blend_for(rng, spec, intent, blend_type, asymmetric):
    gap = spec["gap"]
    base_kind = spec["base_kind"]

    if intent == "all_edges":
        size = rng.uniform(0.45, 0.8)
        selectors = [{"all_edges": True}]
    elif intent in ("face_top", "face_side"):
        size = rng.uniform(0.5, 0.9)
        if intent == "face_side" and spec["side_face"] is not None:
            selectors = [{"face": pt(*spec["side_face"])}]
        else:
            selectors = [{"face": pt(*spec["top_face_point"])}]
    elif intent == "near_outer_top":
        size = rng.uniform(0.7, 1.5)
        selectors = [{"near": pt(*p)} for p in spec["top_outer"]]
    elif intent == "near_outer_bottom":
        size = rng.uniform(0.7, 1.5)
        selectors = [{"near": pt(*p)} for p in spec["bottom_outer"]]
    elif intent == "near_vertical":
        if spec["vertical_outer"]:
            size = rng.uniform(0.7, 1.6)
            selectors = [{"near": pt(*p)} for p in spec["vertical_outer"]]
        else:
            size = rng.uniform(0.6, 1.2)
            selectors = [{"near": pt(*p)} for p in spec["bottom_outer"]]
    elif intent == "near_tool_one":
        size = rng.uniform(0.4, 0.85)
        selectors = [{"near": pt(*spec["tool_top_rims"][0])}]
    elif intent == "near_tool_all":
        size = rng.uniform(0.4, 0.8)
        selectors = [{"near": pt(*p)} for p in spec["tool_top_rims"]]
    elif intent == "near_mix":
        size = rng.uniform(0.4, 0.8)
        pool = spec["top_outer"] + spec["tool_top_rims"][:2]
        selectors = [{"near": pt(*p)} for p in pool]
    else:
        raise ValueError(intent)

    # Keep the blend small enough for the narrowest strip between tools and
    # for the faces beside the selected edges.
    size = min(size, max(0.28, (gap - 1.2) / 2.0))
    size = rnd(size, 3)

    blend_id = "finish"
    if blend_type == "fillet":
        op = {"id": blend_id, "op": "fillet", "base": "pattern", "radius": size,
              "edges": selectors, "line": spec["line"] + 1}
        line_used = spec["line"] + 1
    else:
        op = {"id": blend_id, "op": "chamfer", "base": "pattern", "distance": size,
              "edges": selectors, "line": spec["line"] + 1}
        line_used = spec["line"] + 1
        if asymmetric:
            # Two-distance chamfer needs a face on every selector; only use it
            # on face selectors, where the reference face is implicit.
            if any("face" in selector for selector in selectors) and not any(
                "near" in selector for selector in selectors
            ):
                second = rnd(min(1.6, max(0.25, size * rng.uniform(0.5, 1.5))), 3)
                op["distance2"] = second
            elif all("near" in selector for selector in selectors):
                # Give the reference face point for a two-distance chamfer on
                # outer/top edges.
                reference = spec["top_face_point"] if intent in ("near_outer_top", "near_mix") else None
                if reference is not None:
                    for selector in selectors:
                        selector["reference"] = pt(*reference)
                    second = rnd(min(1.6, max(0.25, size * rng.uniform(0.5, 1.5))), 3)
                    op["distance2"] = second
    return op, intent, size, line_used


def main():
    rng = random.Random(SEED)
    os.makedirs(OUT, exist_ok=True)
    for name in os.listdir(OUT):
        if name.startswith("random_") and name.endswith(".json"):
            os.remove(os.path.join(OUT, name))

    base_kinds = ["box"] * 8 + ["cylinder"] * 8 + ["cone"] * 7 + ["sphere"] * 7
    rng.shuffle(base_kinds)
    sphere_templates = ["tower"] * 4 + ["capsule"] * 3
    rng.shuffle(sphere_templates)
    capsule_variants = [("polar", "fuse"), ("linear", "cut"), ("polar", "cut")]
    rng.shuffle(capsule_variants)
    intents = list(INTENTS)
    rng.shuffle(intents)
    blend_types = ["fillet"] * 15 + ["chamfer"] * 15
    rng.shuffle(blend_types)
    asym_indices = set(rng.sample(range(30), 3))

    manifest = []
    sphere_index = 0
    for index in range(30):
        base_kind = base_kinds[index]
        if base_kind == "box":
            L = float(rng.randrange(26, 58, 2))
            W = float(rng.randrange(24, 50, 2))
            H = float(rng.randrange(10, 24, 2))
            spec = make_pattern(rng, "box", (L, W, H))
            dims_desc = {"size": [L, W, H]}
        elif base_kind == "cylinder":
            R = float(rng.randrange(18, 36, 2))
            H = float(rng.randrange(10, 26, 2))
            spec = make_pattern(rng, "cylinder", (R, H))
            dims_desc = {"radius": R, "height": H}
        elif base_kind == "cone":
            R2 = float(rng.randrange(12, 20, 2))
            R1 = R2 + float(rng.randrange(6, 14, 2))
            H = float(rng.randrange(10, 26, 2))
            spec = make_pattern(rng, "cone", (R1, R2, H))
            dims_desc = {"radius1": R1, "radius2": R2, "height": H}
        else:
            template = sphere_templates[sphere_index]
            sphere_index += 1
            forced = capsule_variants.pop(0) if template == "capsule" else None
            spec = make_sphere(rng, template, forced)
            dims_desc = {"template": template, "sphere_radius": spec["sphere_radius"],
                         "tower_radius": spec["tower_radius"]}

        intent = intents[index]
        if intent == "face_top" and spec["top_face_point"] is None:
            intent = "near_tool_one"
        if intent == "face_side" and spec["side_face"] is None:
            intent = "face_top" if spec["top_face_point"] is not None else "near_outer_top"
        blend_type = blend_types[index]
        asymmetric = index in asym_indices and blend_type == "chamfer"
        blend_op, used_intent, size, used_line = blend_for(rng, spec, intent, blend_type, asymmetric)
        ops = spec["ops"] + [blend_op]
        for op_index, op in enumerate(ops, start=1):
            op["line"] = op_index
        recipe = {"ops": ops, "result": blend_op["id"]}
        fname = "random_%02d_%s_%s.json" % (index + 1, base_kind, blend_type)
        with open(os.path.join(OUT, fname), "w", encoding="utf-8", newline="\n") as handle:
            json.dump(recipe, handle, indent=1)
            handle.write("\n")
        manifest.append({
            "index": index + 1,
            "file": fname,
            "base": base_kind,
            "base_dims": dims_desc,
            "pattern": spec["pattern"],
            "pattern_mode": spec["mode"],
            "tool": spec["tool_kind"],
            "count": spec["count"],
            "sphere_template": spec.get("sphere_template"),
            "blend": blend_type,
            "blend_intent": used_intent,
            "blend_size": size,
            "asymmetric": bool(asymmetric and blend_op.get("distance2") is not None),
            "distance2": blend_op.get("distance2"),
            "gap": round(spec["gap"], 4),
        })
    with open(MANIFEST, "w", encoding="utf-8", newline="\n") as handle:
        json.dump({"seed": SEED, "count": len(manifest), "recipes": manifest}, handle, indent=1)
        handle.write("\n")
    print("wrote", len(manifest), "recipes to", OUT)


if __name__ == "__main__":
    main()
