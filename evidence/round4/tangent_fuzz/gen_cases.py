"""Generate 385 deterministic tangent/touching fuzz recipes (worker 2, job 4 item 2).

Families:
  a  holes tangent to box sides (through, blind, corner, horizontal, slot)
  b  chains of 3+ cuts touching (cylinders, slots, boxes, sequential cuts, mixed)
  c  near-tangent offsets 1e-4 .. 1e-9 (gap and overlap, sides, corners, pairs, slots)
  d  cylinders / slots tangent to rounded-profile corner arcs (internal, two arcs,
     enclosing, slot cap)

Usage: python gen_cases.py [out_dir]
Writes cases.json (name, family, description, expected) and <name>.json recipes.
"""
import json
import math
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "cases")
os.makedirs(OUT, exist_ok=True)


def r3(x):
    return round(x, 3)


def r6(x):
    return round(x, 6)


def r9(x):
    return round(x, 9)


def rounded_rect(W, D, r):
    q = r * (1.0 - math.sqrt(0.5))
    return [
        [r, 0, 0],
        [W - r, 0, 0],
        {"arc_through": [W - q, q, 0]},
        [W, r, 0],
        [W, D - r, 0],
        {"arc_through": [W - q, D - q, 0]},
        [W - r, D, 0],
        [r, D, 0],
        {"arc_through": [q, D - q, 0]},
        [0, D - r, 0],
        [0, r, 0],
        {"arc_through": [q, q, 0]},
    ]


def cut_ops(base_id, tool_ids, out_id="out"):
    return {"id": out_id, "op": "cut", "base": base_id, "tools": tool_ids}


def cyl(id_, rad, height, at, dir_=(0, 0, 1)):
    return {"id": id_, "op": "cylinder", "radius": r9(rad), "height": r9(height),
            "at": [r9(v) for v in at], "dir": list(dir_)}


def box(id_, size, at=(0, 0, 0)):
    return {"id": id_, "op": "box", "size": [r6(v) for v in size],
            "at": [r6(v) for v in at]}


def slot(id_, base, a, b, width, ztop=None):
    o = {"id": id_, "op": "slot", "base": base,
         "from": [r9(v) for v in a], "to": [r9(v) for v in b], "width": r9(width)}
    return o


def finish(name, family, desc, ops, expected, extra=None):
    for i, op in enumerate(ops):
        op.setdefault("line", i + 1)
    case = {"name": name, "family": family, "description": desc,
            "expected": expected, "recipe": {"ops": ops, "result": ops[-1]["id"]}}
    if extra:
        case.update(extra)
    return case


def through(base_id, W, D, H, tools):
    ops = [box(base_id, (W, D, H))]
    ids = []
    for i, t in enumerate(tools):
        c = dict(t)
        c["id"] = "t%d" % (i + 1)
        ops.append(c)
        ids.append(c["id"])
    ops.append(cut_ops(base_id, ids))
    return ops


# ---------------------------------------------------------------- family a
def gen_a(index):
    rng = random.Random(500_000 + index)
    name = "tf_a_%03d" % index
    W = r3(rng.uniform(34, 76))
    D = r3(rng.uniform(28, 64))
    H = r3(rng.uniform(6, 16))
    kind = index % 7
    t = {}
    desc = ""
    if kind == 0:
        # one vertical through hole tangent to one side
        side = rng.choice(["left", "right", "bottom", "top"])
        rad = r3(rng.uniform(1.2, min(W, D) * 0.22))
        if side in ("left", "right"):
            x = rad if side == "left" else W - rad
            y = r3(rng.uniform(rad + 2.0, D - rad - 2.0))
            if y < rad + 1.0:
                y = r3(rad + 2.0)
        else:
            y = rad if side == "bottom" else D - rad
            x = r3(rng.uniform(rad + 2.0, W - rad - 2.0))
        t = cyl("c", rad, H + 2, (x, y, -1))
        desc = "through hole r=%.3f tangent to %s side" % (rad, side)
    elif kind == 1:
        # hole tangent to two adjacent sides (corner pocket)
        corner = rng.choice(["bl", "br", "tr", "tl"])
        rad = r3(rng.uniform(1.0, min(W, D) * 0.2))
        x = rad if corner in ("bl", "tl") else W - rad
        y = rad if corner in ("bl", "br") else D - rad
        t = cyl("c", rad, H + 2, (x, y, -1))
        desc = "through hole r=%.3f tangent to two sides at %s" % (rad, corner)
    elif kind == 2:
        # blind hole tangent to a side
        side = rng.choice(["left", "right", "bottom", "top"])
        rad = r3(rng.uniform(1.0, min(W, D) * 0.2))
        depth = r3(rng.uniform(1.5, H - 1.5))
        if side in ("left", "right"):
            x = rad if side == "left" else W - rad
            y = r3(rng.uniform(rad + 2.0, D - rad - 2.0))
        else:
            y = rad if side == "bottom" else D - rad
            x = r3(rng.uniform(rad + 2.0, W - rad - 2.0))
        t = cyl("c", rad, depth + 1.2, (x, y, H - depth))
        desc = "blind hole r=%.3f depth %.3f tangent to %s side" % (rad, depth, side)
    elif kind == 3:
        # horizontal hole along y tangent to top or bottom face
        side = rng.choice(["top", "bottom"])
        rad = r3(rng.uniform(1.0, min(H * 0.4, 3.5)))
        x = r3(rng.uniform(rad + 2.0, W - rad - 2.0))
        z = H - rad if side == "top" else rad
        t = cyl("c", rad, D + 2, (x, -1, z), (0, 1, 0))
        desc = "horizontal through hole r=%.3f along y tangent to %s face" % (rad, side)
    elif kind == 4:
        # horizontal hole along x tangent to a vertical side? tangent to top/bottom face
        side = rng.choice(["top", "bottom"])
        rad = r3(rng.uniform(1.0, min(H * 0.4, 3.5)))
        y = r3(rng.uniform(rad + 2.0, D - rad - 2.0))
        z = H - rad if side == "top" else rad
        t = cyl("c", rad, W + 2, (-1, y, z), (1, 0, 0))
        desc = "horizontal through hole r=%.3f along x tangent to %s face" % (rad, side)
    elif kind == 5:
        # two holes, each tangent to a different side
        r1 = r3(rng.uniform(1.0, min(W, D) * 0.16))
        r2 = r3(rng.uniform(1.0, min(W, D) * 0.16))
        side1 = rng.choice(["left", "right"])
        side2 = rng.choice(["bottom", "top"])
        x1 = r1 if side1 == "left" else W - r1
        y1 = r3(rng.uniform(r1 + 2.0, D - r1 - 2.0))
        x2 = r3(rng.uniform(r2 + 2.0, W - r2 - 2.0))
        y2 = r2 if side2 == "bottom" else D - r2
        if math.hypot(x1 - x2, y1 - y2) < r1 + r2 + 0.5:
            x2 = W - x2
        ops = [box("b", (W, D, H)),
               cyl("c1", r1, H + 2, (x1, y1, -1)),
               cyl("c2", r2, H + 2, (x2, y2, -1)),
               cut_ops("b", ["c1", "c2"])]
        return finish(name, "a", "two through holes tangent to sides", ops,
                      "cyl standards: %.4f %.4f %s %s" % (r1, r2, side1, side2))
    else:
        # vertical slot (capsule) tangent to a side: use two tangent circles + slot op
        rad = r3(rng.uniform(1.0, min(W, D) * 0.16))
        side = rng.choice(["bottom", "top", "left", "right"])
        length = r3(rng.uniform(6.0, 18.0))
        if side in ("bottom", "top"):
            y = rad if side == "bottom" else D - rad
            x0 = r3(rng.uniform(rad + 2.0, W - rad - length - 2.0))
            a = (x0, y, H)
            b = (x0 + length, y, H)
            desc = "through slot w=%.3f tangent to %s side" % (2 * rad, side)
        else:
            x = rad if side == "left" else W - rad
            y0 = r3(rng.uniform(rad + 2.0, D - rad - length - 2.0))
            a = (x, y0, H)
            b = (x, y0 + length, H)
            desc = "through slot w=%.3f tangent to %s side" % (2 * rad, side)
        # The slot op cuts the base and returns the new solid.
        ops = [box("b", (W, D, H)),
               slot("s", "b", a, b, 2 * rad)]
        return finish(name, "a", desc, ops, "slot tangent to %s side" % side)
    ops = [box("b", (W, D, H)), t, cut_ops("b", ["c"])]
    return finish(name, "a", desc, ops, desc)


# ---------------------------------------------------------------- family b
def gen_b(index):
    rng = random.Random(600_000 + index)
    name = "tf_b_%03d" % index
    kind = index % 6
    if kind in (0, 1):
        # chain of 3..6 tangent vertical through cylinders, single cut or sequential
        n = rng.randint(3, 6)
        seq = kind == 1
        radii = [r3(rng.uniform(1.2, 4.2)) for _ in range(n)]
        theta = rng.choice([0.0, math.pi / 2, math.pi / 4, 0.35, 1.1, -0.6, 2.2])
        dx, dy = math.cos(theta), math.sin(theta)
        centers = [(0.0, 0.0)]
        for i in range(1, n):
            step = radii[i - 1] + radii[i]
            centers.append((centers[-1][0] + dx * step, centers[-1][1] + dy * step))
        margin = rng.choice([0.0, rng.uniform(2.0, 6.0)])
        minx = min(c[0] - r for c, r in zip(centers, radii))
        maxx = max(c[0] + r for c, r in zip(centers, radii))
        miny = min(c[1] - r for c, r in zip(centers, radii))
        maxy = max(c[1] + r for c, r in zip(centers, radii))
        shift_x = margin - minx
        shift_y = margin - miny
        W = (maxx - minx) + 2 * margin
        D = (maxy - miny) + 2 * margin
        H = r3(rng.uniform(6, 14))
        centers = [(x + shift_x, y + shift_y) for x, y in centers]
        ops = [box("b", (W, D, H))]
        ids = []
        for i, (r, (x, y)) in enumerate(zip(radii, centers)):
            cid = "c%d" % (i + 1)
            ops.append(cyl(cid, r, H + 2, (x, y, -1)))
            ids.append(cid)
        if seq:
            cur = "b"
            for j, cid in enumerate(ids):
                oid = "u%d" % (j + 1)
                ops.append({"id": oid, "op": "cut", "base": cur, "tools": [cid]})
                cur = oid
            result = cur
        else:
            ops.append(cut_ops("b", ids))
            result = ops[-1]["id"]
        for i, o in enumerate(ops):
            o["line"] = i + 1
        recipe = {"ops": ops, "result": result}
        return {"name": name, "family": "b",
                "description": "chain of %d tangent vertical holes (%s)" %
                               (n, "sequential" if seq else "one cut"),
                "expected": "tangent chain touching", "recipe": recipe,
                "meta": {"n": n, "radii": radii, "theta": theta,
                         "margin": margin, "sequential": seq}}
    if kind == 2:
        # chain of 3..6 boxes touching face to face (or edge to edge)
        n = rng.randint(3, 6)
        W = r3(rng.uniform(40, 80))
        D = r3(rng.uniform(32, 70))
        H = r3(rng.uniform(6, 14))
        ops = [box("b", (W, D, H))]
        ids = []
        x = r3(rng.uniform(1.0, 4.0))
        y = r3(rng.uniform(4.0, 8.0))
        widths = [r3(rng.uniform(2.0, min(7.0, (W - x) / n))) for _ in range(n)]
        height = r3(min(D - y - 2.0, rng.uniform(8.0, 18.0)))
        if rng.random() < 0.5:
            # touch along a vertical face: boxes share x faces
            for i, w in enumerate(widths):
                cid = "x%d" % (i + 1)
                ops.append(box(cid, (w, height, H + 2), (x, y, -1)))
                ids.append(cid)
                x += w
            desc = "chain of %d boxes touching along faces" % n
        else:
            # touch along corners/edges in a staircase: each box shares a vertical edge line
            stepy = r3(max(1.2, height / n))
            for i, w in enumerate(widths):
                cid = "x%d" % (i + 1)
                ops.append(box(cid, (w, height, H + 2), (x, y, -1)))
                ids.append(cid)
                x += w
            desc = "chain of %d boxes touching along full faces" % n
        ops.append(cut_ops("b", ids))
        return finish(name, "b", desc, ops, "touching box cut chain")
    if kind == 3:
        # chain of 3..5 slots (capsules) whose end caps touch: consecutive end circle tangent
        n = rng.randint(3, 5)
        W = r3(rng.uniform(46, 90))
        D = r3(rng.uniform(34, 70))
        H = r3(rng.uniform(6, 14))
        ops = [box("b", (W, D, H))]
        rad = r3(rng.uniform(1.0, 2.6))
        theta = rng.choice([0.0, math.pi / 2, math.pi / 4, 0.5])
        dx, dy = math.cos(theta), math.sin(theta)
        margin = rng.choice([0.0, 5.0])
        # chain centers: each slot from center_i - L/2 to center_i + L/2 with length chosen
        # so that the end cap center of slot i and the start cap of slot i+1 are 2r apart.
        # Simplest: make every slot's cap centers on a line: A0, B0 = A0 + L*u;
        # next A = B0 + 2r*u (tangent cap circles), B = A + L*u. They touch at one point.
        L = r3(rng.uniform(5.0, 10.0))
        # Lay the chain out from (margin, margin), then size the box so every
        # capsule stays inside with the same margin.
        pts = []
        cx, cy = 0.0, 0.0
        for i in range(n):
            ax, ay = cx, cy
            bx, by = cx + dx * L, cy + dy * L
            pts.append(((ax, ay), (bx, by)))
            cx = bx + dx * 2 * rad
            cy = by + dy * 2 * rad
        reach_x = max(max(abs(ax - rad), abs(bx + rad)) for (ax, ay), (bx, by) in pts)
        reach_y = max(max(abs(ay - rad), abs(by + rad)) for (ax, ay), (bx, by) in pts)
        min_x = min(min(ax - rad, bx - rad) for (ax, ay), (bx, by) in pts)
        min_y = min(min(ay - rad, by - rad) for (ax, ay), (bx, by) in pts)
        max_x = max(max(ax + rad, bx + rad) for (ax, ay), (bx, by) in pts)
        max_y = max(max(ay + rad, by + rad) for (ax, ay), (bx, by) in pts)
        shift_x = margin - min_x
        shift_y = margin - min_y
        W = r9(max_x - min_x + 2 * margin)
        D = r9(max_y - min_y + 2 * margin)
        ops2 = [box("b", (W, D, H))]
        prev = "b"
        for i, ((ax, ay), (bx, by)) in enumerate(pts):
            sid = "s%d" % (i + 1)
            ops2.append({"id": sid, "op": "slot", "base": prev,
                         "from": [r9(ax + shift_x), r9(ay + shift_y), H],
                         "to": [r9(bx + shift_x), r9(by + shift_y), H],
                         "width": r9(2 * rad)})
            prev = sid
        return finish(name, "b",
                      "chain of %d slots with touching end caps" % n, ops2,
                      "tangent capsule chain")
    if kind == 4:
        # mixed chain: cylinder, slot, cylinder ... each touching the next
        W = r3(rng.uniform(50, 90))
        D = r3(rng.uniform(34, 70))
        H = r3(rng.uniform(6, 14))
        r1 = r3(rng.uniform(1.5, 3.0))
        r2 = r3(rng.uniform(1.5, 3.0))
        n = rng.randint(3, 5)
        # Alternate cylinder and slot, each tangent to the next one along +x.
        # `cursor` is the rightmost x extent of the last cut so far.
        ops = [box("b", (W, D, H))]
        cur = "b"
        cursor = 6.0
        y = D / 2.0
        for i in range(n):
            if i % 2 == 0:
                cid = "c%d" % (i + 1)
                cx = cursor + r1
                ops.append(cyl(cid, r1, H + 2, (cx, y, -1)))
                nid = "u%d" % (i + 1)
                ops.append({"id": nid, "op": "cut", "base": cur, "tools": [cid]})
                cur = nid
                cursor = cx + r1
            else:
                sid = "s%d" % (i + 1)
                length = r3(rng.uniform(5.0, 10.0))
                ax = cursor + r2
                bx = ax + length
                ops.append({"id": sid, "op": "slot", "base": cur,
                            "from": [r9(ax), r9(y), H], "to": [r9(bx), r9(y), H],
                            "width": r9(2 * r2)})
                cur = sid
                cursor = bx + r2
        if cursor + 6.0 > W:
            ops[0] = box("b", (cursor + 6.0, D, H))
        return finish(name, "b",
                      "mixed chain of %d touching cylinders and slots" % n, ops,
                      "mixed tangent cut chain")
    # kind == 5: chain of horizontal cylinders touching along a line tangent externally
    n = rng.randint(3, 5)
    radii = [r3(rng.uniform(1.2, 3.0)) for _ in range(n)]
    W = r3(rng.uniform(40, 70))
    D = r3(rng.uniform(30, 55))
    H = r3(rng.uniform(8, 16))
    ops = [box("b", (W, D, H))]
    ids = []
    total = sum(2 * r for r in radii)
    x = r3((W - total) / 2.0)
    y = r3(D / 2.0)
    z = r3(H / 2.0)
    for i, rad in enumerate(radii):
        cid = "c%d" % (i + 1)
        # vertical through holes arranged in a horizontal chain
        ops.append(cyl(cid, rad, H + 2, (x + rad, y, -1)))
        ids.append(cid)
        x += 2 * rad
    ops.append(cut_ops("b", ids))
    return finish(name, "b", "chain of %d tangent vertical holes in a row" % n,
                  ops, "tangent row chain")


# ---------------------------------------------------------------- family c
OFFSETS = [1e-4, 3e-5, 1e-5, 3e-6, 1e-6, 3e-7, 1e-7, 3e-8, 1e-8, 3e-9, 1e-9]


def gen_c(index):
    rng = random.Random(700_000 + index)
    name = "tf_c_%03d" % index
    cfg = index % 10
    off = OFFSETS[(index // 10) % len(OFFSETS)]
    sign = 1.0 if (index // (10 * len(OFFSETS))) % 2 == 0 else -1.0
    # For gap-like configs sign=+1 means gap (positive clearance); sign=-1 overlap.
    # Alternate sign per configuration block.
    gap = sign > 0
    W = r3(rng.uniform(36, 70))
    D = r3(rng.uniform(30, 58))
    H = r3(rng.uniform(6, 14))
    if cfg == 0:
        # single vertical hole near left side: gap -> x = r + off, overlap -> x = r - off
        rad = r3(rng.uniform(1.5, 4.0))
        x = rad + (off if gap else -off)
        y = r3(rng.uniform(rad + 3.0, D - rad - 3.0))
        ops = [box("b", (W, D, H)), cyl("c", rad, H + 2, (x, y, -1)),
               cut_ops("b", ["c"])]
        desc = "hole near left side (%s %.1e): x = r %+.1e" % (
            "gap" if gap else "overlap", off, off if gap else -off)
        exp = {"kind": "near_side", "offset": off, "gap": gap}
    elif cfg == 1:
        # near right side
        rad = r3(rng.uniform(1.5, 4.0))
        x = W - rad - (off if gap else -off)
        y = r3(rng.uniform(rad + 3.0, D - rad - 3.0))
        ops = [box("b", (W, D, H)), cyl("c", rad, H + 2, (x, y, -1)),
               cut_ops("b", ["c"])]
        desc = "hole near right side (%s %.1e)" % ("gap" if gap else "overlap", off)
        exp = {"kind": "near_side", "offset": off, "gap": gap}
    elif cfg == 2:
        # corner: both adjacent sides offset
        rad = r3(rng.uniform(1.2, 3.5))
        x = rad + (off if gap else -off)
        y = rad + (off if gap else -off)
        ops = [box("b", (W, D, H)), cyl("c", rad, H + 2, (x, y, -1)),
               cut_ops("b", ["c"])]
        desc = "hole near bottom-left corner (%s %.1e)" % (
            "gap" if gap else "overlap", off)
        exp = {"kind": "near_corner", "offset": off, "gap": gap}
    elif cfg == 3:
        # corner mixed: gap on one side, overlap on other
        rad = r3(rng.uniform(1.2, 3.5))
        x = rad + off
        y = rad - off
        ops = [box("b", (W, D, H)), cyl("c", rad, H + 2, (x, y, -1)),
               cut_ops("b", ["c"])]
        desc = "hole near corner with mixed offset %.1e" % off
        exp = {"kind": "near_corner_mixed", "offset": off}
    elif cfg == 4:
        # horizontal hole along y near top face: z = H - r - s*off (gap below top)
        rad = r3(rng.uniform(1.0, min(H * 0.4, 3.2)))
        x = r3(rng.uniform(rad + 3.0, W - rad - 3.0))
        z = H - rad - (off if gap else -off)
        ops = [box("b", (W, D, H)), cyl("c", rad, D + 2, (x, -1, z), (0, 1, 0)),
               cut_ops("b", ["c"])]
        desc = "horizontal hole near top face (%s %.1e)" % (
            "gap" if gap else "overlap", off)
        exp = {"kind": "near_top", "offset": off, "gap": gap}
    elif cfg == 5:
        # horizontal hole along x near bottom face
        rad = r3(rng.uniform(1.0, min(H * 0.4, 3.2)))
        y = r3(rng.uniform(rad + 3.0, D - rad - 3.0))
        z = rad + (off if gap else -off)
        ops = [box("b", (W, D, H)), cyl("c", rad, W + 2, (-1, y, z), (1, 0, 0)),
               cut_ops("b", ["c"])]
        desc = "horizontal hole near bottom face (%s %.1e)" % (
            "gap" if gap else "overlap", off)
        exp = {"kind": "near_bottom", "offset": off, "gap": gap}
    elif cfg == 6:
        # pair of vertical holes near-tangent to each other along x
        r1 = r3(rng.uniform(1.5, 3.5))
        r2 = r3(rng.uniform(1.5, 3.5))
        y = r3(D / 2.0)
        x1 = r3(W / 2.0 - (r1 + r2) / 2.0 - 2.0)
        x2 = x1 + r1 + r2 + (off if gap else -off)
        ops = [box("b", (W, D, H)), cyl("c1", r1, H + 2, (x1, y, -1)),
               cyl("c2", r2, H + 2, (x2, y, -1)),
               cut_ops("b", ["c1", "c2"])]
        desc = "pair of vertical holes near-tangent (%s %.1e)" % (
            "gap" if gap else "overlap", off)
        exp = {"kind": "near_pair", "offset": off, "gap": gap}
    elif cfg == 7:
        # pair of holes near-tangent along diagonal
        r1 = r3(rng.uniform(1.2, 3.0))
        r2 = r3(rng.uniform(1.2, 3.0))
        dist = r1 + r2 + (off if gap else -off)
        x1, y1 = W / 2.0 - dist * 0.5 * math.cos(0.6), D / 2.0 - dist * 0.5 * math.sin(0.6)
        x2, y2 = W / 2.0 + dist * 0.5 * math.cos(0.6), D / 2.0 + dist * 0.5 * math.sin(0.6)
        ops = [box("b", (W, D, H)), cyl("c1", r1, H + 2, (x1, y1, -1)),
               cyl("c2", r2, H + 2, (x2, y2, -1)),
               cut_ops("b", ["c1", "c2"])]
        desc = "diagonal pair near-tangent (%s %.1e)" % (
            "gap" if gap else "overlap", off)
        exp = {"kind": "near_pair_diag", "offset": off, "gap": gap}
    elif cfg == 8:
        # vertical slot parallel to bottom side: lower edge at y = r +/- off
        rad = r3(rng.uniform(1.0, 2.8))
        y = rad + (off if gap else -off)
        length = r3(rng.uniform(6.0, 14.0))
        x0 = r3(rng.uniform(4.0, W - length - 4.0))
        ops = [box("b", (W, D, H)),
               slot("s", "b", (x0, y, H), (x0 + length, y, H), 2 * rad)]
        desc = "slot near bottom side (%s %.1e)" % ("gap" if gap else "overlap", off)
        exp = {"kind": "near_slot", "offset": off, "gap": gap}
    else:
        # vertical slot near left side: left edge x = r +/- off
        rad = r3(rng.uniform(1.0, 2.8))
        x = rad + (off if gap else -off)
        length = r3(rng.uniform(6.0, 14.0))
        y0 = r3(rng.uniform(4.0, D - length - 4.0))
        ops = [box("b", (W, D, H)),
               slot("s", "b", (x, y0, H), (x, y0 + length, H), 2 * rad)]
        desc = "slot near left side (%s %.1e)" % ("gap" if gap else "overlap", off)
        exp = {"kind": "near_slot", "offset": off, "gap": gap}
    return finish(name, "c", desc, ops, exp)


# ---------------------------------------------------------------- family d
def gen_d(index):
    rng = random.Random(800_000 + index)
    name = "tf_d_%03d" % index
    kind = index % 4
    # corner centers and outward directions (toward the corner)
    if kind in (0, 2, 3):
        W = r3(rng.uniform(34, 68))
        D = r3(rng.uniform(30, 58))
        r = r3(rng.uniform(6.0, min(W, D) * 0.3))
        H = r3(rng.uniform(5, 13))
        corners = [
            ((r, r), (-1.0, -1.0)),
            ((W - r, r), (1.0, -1.0)),
            ((W - r, D - r), (1.0, 1.0)),
            ((r, D - r), (-1.0, 1.0)),
        ]
        if kind == 0:
            # single vertical hole internally tangent to one corner arc
            a = r3(rng.uniform(0.9, min(4.0, r - 1.0)))
            (cx, cy), (ox, oy) = corners[index // 4 % 4]
            t = math.radians(rng.uniform(14.0, 76.0))
            px = cx + (r - a) * ox * math.cos(t)
            py = cy + (r - a) * oy * math.sin(t)
            ops = [{"id": "p", "op": "prism", "polygon": rounded_rect(W, D, r),
                    "vector": [0, 0, H]},
                   cyl("c", a, H + 2, (px, py, -1)),
                   cut_ops("p", ["c"])]
            return finish(name, "d",
                          "vertical hole r=%.3f internally tangent to a rounded corner arc "
                          "(R=%.3f, W=%.2f, D=%.2f)" % (a, r, W, D),
                          ops, {"kind": "arc_tangent_single", "radius": a, "arc": r})
        if kind == 2:
            # hole larger than arc radius containing the corner arc (internal tangency
            # with the arc circle inside the hole)
            a = r3(r + rng.uniform(0.6, 2.5))
            (cx, cy), (ox, oy) = corners[index // 4 % 4]
            t = math.radians(rng.uniform(18.0, 72.0))
            # center inward from corner center: P = C - (a - r) * outward
            px = cx - (a - r) * ox * math.cos(t)
            py = cy - (a - r) * oy * math.sin(t)
            # keep the hole center near the corner inside the plate
            ops = [{"id": "p", "op": "prism", "polygon": rounded_rect(W, D, r),
                    "vector": [0, 0, H]},
                   cyl("c", a, H + 2, (px, py, -1)),
                   cut_ops("p", ["c"])]
            return finish(name, "d",
                          "vertical hole r=%.3f containing a rounded corner arc (R=%.3f)"
                          % (a, r), ops,
                          {"kind": "arc_enclose", "radius": a, "arc": r})
        # kind == 3: slot whose cap circle is internally tangent to one corner arc
        a = r3(rng.uniform(0.9, min(3.0, r - 1.0)))
        (cx, cy), (ox, oy) = corners[index // 4 % 4]
        t = math.radians(rng.uniform(18.0, 72.0))
        px = cx + (r - a) * ox * math.cos(t)
        py = cy + (r - a) * oy * math.sin(t)
        # other endpoint deeper into the plate, along a direction away from the corner
        tx, ty = rng.choice([(-ox, 0.0), (0.0, -oy), (-ox * 0.707, -oy * 0.707)])
        length = r3(rng.uniform(6.0, 12.0))
        qx = px + tx * length
        qy = py + ty * length
        ops = [{"id": "p", "op": "prism", "polygon": rounded_rect(W, D, r),
                "vector": [0, 0, H]},
               slot("s", "p", (px, py, H), (qx, qy, H), 2 * a)]
        return finish(name, "d",
                      "slot w=%.3f with cap center internally tangent to rounded corner arc "
                      "(R=%.3f)" % (2 * a, r), ops,
                      {"kind": "arc_tangent_slot", "radius": a, "arc": r})
    # kind == 1: vertical hole internally tangent to two adjacent corner arcs
    a = r3(rng.uniform(1.0, 3.0))
    r = r3(a + rng.uniform(1.5, 4.0))
    s = rng.uniform(0.2, 0.7) * (r - a)
    along = r3(2 * r + 2 * s)
    h = math.sqrt((r - a) ** 2 - s ** 2)
    H = r3(rng.uniform(5, 13))
    if rng.random() < 0.5:
        # between the two bottom corner arcs
        W = along
        D = r3(rng.uniform(30, 50))
        py = r - h
        if py - a < 0.05:
            py = r + h
        px = W / 2.0
    else:
        # between the two left (or right) corner arcs
        D = along
        W = r3(rng.uniform(30, 50))
        px = r - h
        if px - a < 0.05:
            px = r + h
        py = D / 2.0
    ops = [{"id": "p", "op": "prism", "polygon": rounded_rect(W, D, r),
            "vector": [0, 0, H]},
           cyl("c", a, H + 2, (px, py, -1)),
           cut_ops("p", ["c"])]
    return finish(name, "d",
                  "vertical hole r=%.3f internally tangent to two adjacent rounded arcs "
                  "(R=%.3f)" % (a, r), ops,
                  {"kind": "arc_tangent_two", "radius": a, "arc": r})


def main():
    cases = []
    for i in range(90):
        cases.append(gen_a(i))
    for i in range(90):
        cases.append(gen_b(i))
    for i in range(110):
        cases.append(gen_c(i))
    for i in range(95):
        cases.append(gen_d(i))
    index = []
    for case in cases:
        name = case["name"]
        path = os.path.join(OUT, name + ".json")
        with open(path, "w", encoding="utf-8", newline="\n") as fh:
            json.dump(case["recipe"], fh, indent=1)
        index.append({k: v for k, v in case.items() if k != "recipe"})
    with open(os.path.join(OUT, "cases.json"), "w", encoding="utf-8", newline="\n") as fh:
        json.dump({"cases": index}, fh, indent=1)
    counts = {}
    for case in cases:
        counts[case["family"]] = counts.get(case["family"], 0) + 1
    print("generated", len(cases), counts)


if __name__ == "__main__":
    main()
