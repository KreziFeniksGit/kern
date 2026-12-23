"""Hunt 5: straight roundings beside a cylinder, operation order, holes/slots.

The new code on main rounds a straight edge with a cylindrical face beside it
(the top edge of a groove, the base of a half-round ridge) and its neighbours
in the blend engine. This generator builds randomized parts around those:

* `cylround` -- a cylindrical groove cut into a plate, a half-round ridge
  fused on a plate, and a round boss whose base or top rim is rounded. The
  straight plane/cylinder edges are named one at a time, both in one call, and
  one after the other in two calls.
* `order` -- the same feature built cut-then-fillet and fillet-then-cut: a
  through hole or pocket with an outer edge rounded in either order, a groove
  with a plate rim rounded before or after the cut, and a pocket floor and
  outer rim rounded in either order.
* `holefillet` -- fillets next to holes and slots: a drilled hole rim, a
  counterbore floor and top rim, a rectangular slot's top rim and vertical
  corner, and outer edges rounded while a hole or slot sits close by.

Most cases have no closed form and are judged against OpenCASCADE (through
kern's STEP file, as in the other hunts). The round boss base rim is kept to
the exact Pappus value. A family returns `(recipe, expected, family)`.
"""
import math

import parts

PI = math.pi
SNAP = parts.snap


def snap(x, q=0.5):
    return SNAP(x, q)


def recipe(ops, name):
    return parts.finish(ops, name)


# ------------------------------------------------------- straight edges & cylinders

def groove_edge(rng):
    rg = snap(rng.uniform(3.0, 8.0), 0.5)
    if rg < 2.5:
        return None
    off = snap(rng.uniform(-0.6 * rg, 0.6 * rg), 0.25)
    if abs(off) < 0.75:
        off = 0.75 if rng.random() < 0.5 else -0.75
    if abs(off) >= 0.85 * rg:
        return None
    half = math.sqrt(rg * rg - off * off)
    w = snap(rng.uniform(24.0, 50.0), 5.0)
    d = snap(2.0 * rg + 4.0 * half + rng.uniform(3.0, 8.0), 1.0)
    if d < 2.0 * rg + 10.0:
        return None
    t = snap(rng.uniform(max(8.0, rg + 3.0), 18.0), 0.5)
    rf_max = min(0.3 * rg, 0.35 * t - 1.0, 0.35 * (half + 0.4 * rg) - 0.5)
    if rf_max < 0.6:
        return None
    rf = snap(rng.uniform(0.6, min(2.5, rf_max)), 0.25)
    if rf < 0.4:
        return None
    yc = d / 2.0
    zc = t + off
    along_x = rng.random() < 0.5
    if along_x:
        length = w + 2.0
        base = {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
        tool = {"id": "groove", "op": "cylinder", "radius": rg, "height": length,
                "at": [-1.0, yc, zc], "dir": [1, 0, 0]}
        mid = [w / 2.0, yc - half, t]
        other = [w / 2.0, yc + half, t]
    else:
        length = d + 2.0
        base = {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
        tool = {"id": "groove", "op": "cylinder", "radius": rg, "height": length,
                "at": [w / 2.0, -1.0, zc], "dir": [0, 1, 0]}
        mid = [w / 2.0 - half, d / 2.0, t]
        other = [w / 2.0 + half, d / 2.0, t]
    ops = [base, tool, {"id": "cut", "op": "cut", "base": "plate", "tools": ["groove"]}]
    style = rng.choice(["one", "both", "two_calls"])
    if style == "one":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": rf,
                    "edges": [{"near": mid}]})
    elif style == "both":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": rf,
                    "edges": [{"near": mid}, {"near": other}]})
    else:
        ops.append({"id": "first", "op": "fillet", "base": "cut", "radius": rf,
                    "edges": [{"near": mid}]})
        ops.append({"id": "part", "op": "fillet", "base": "first", "radius": rf,
                    "edges": [{"near": other}]})
    return recipe(ops, "cylround_groove"), None, "cylround_groove"


def ridge_edge(rng):
    rr = snap(rng.uniform(2.5, 6.0), 0.5)
    if rr < 2.0:
        return None
    sink = snap(rng.uniform(0.3 * rr, 0.65 * rr), 0.25)
    if sink >= rr - 0.5:
        return None
    width = math.sqrt(rr * rr - sink * sink)
    t = snap(rr + sink + rng.uniform(2.0, 6.0), 0.5)
    rf_max = min(0.3 * rr, 0.3 * width - 0.4)
    if rf_max < 0.6:
        return None
    rf = snap(rng.uniform(0.6, min(2.0, rf_max)), 0.25)
    if rf < 0.4:
        return None
    w = snap(rng.uniform(24.0, 46.0), 5.0)
    d = snap(max(2.0 * rr + 5.0, 2.0 * width + 4.0 * rf + 5.0) + rng.uniform(0.0, 5.0), 1.0)
    if d < 2.0 * rr + 3.0:
        return None
    yc = d / 2.0
    zc = t - sink
    along_x = rng.random() < 0.5
    if along_x:
        plate = {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
        ridge = {"id": "ridge", "op": "cylinder", "radius": rr, "height": w + 2.0,
                 "at": [-1.0, yc, zc], "dir": [1, 0, 0]}
        mid = [w / 2.0, yc - width, t]
        other = [w / 2.0, yc + width, t]
    else:
        plate = {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
        ridge = {"id": "ridge", "op": "cylinder", "radius": rr, "height": d + 2.0,
                 "at": [w / 2.0, -1.0, zc], "dir": [0, 1, 0]}
        mid = [w / 2.0 - width, d / 2.0, t]
        other = [w / 2.0 + width, d / 2.0, t]
    ops = [plate, ridge, {"id": "fused", "op": "fuse", "base": "plate", "tools": ["ridge"]}]
    style = rng.choice(["one", "both", "two_calls"])
    if style == "one":
        ops.append({"id": "part", "op": "fillet", "base": "fused", "radius": rf,
                    "edges": [{"near": mid}]})
    elif style == "both":
        ops.append({"id": "part", "op": "fillet", "base": "fused", "radius": rf,
                    "edges": [{"near": mid}, {"near": other}]})
    else:
        ops.append({"id": "first", "op": "fillet", "base": "fused", "radius": rf,
                    "edges": [{"near": mid}]})
        ops.append({"id": "part", "op": "fillet", "base": "first", "radius": rf,
                    "edges": [{"near": other}]})
    return recipe(ops, "cylround_ridge"), None, "cylround_ridge"


def boss_base_rim(rng):
    w = snap(rng.uniform(28.0, 55.0), 5.0)
    d = snap(rng.uniform(24.0, 50.0), 5.0)
    t = snap(rng.uniform(7.0, 16.0), 0.5)
    margin = 0.3 * min(w, d)
    rb = snap(rng.uniform(2.5, min(8.0, margin - 2.0)), 0.5)
    hb = snap(rng.uniform(3.0, 12.0), 0.5)
    if rb < 2.0 or hb < 2.0:
        return None
    r_max = min(0.45 * rb, 0.4 * hb - 0.3, 1.8)
    if r_max < 0.5:
        return None
    r = snap(rng.uniform(0.5, r_max), 0.25)
    if r < 0.4:
        return None
    xc = snap(rng.uniform(0.4 * w, 0.6 * w), 0.5)
    yc = snap(rng.uniform(0.4 * d, 0.6 * d), 0.5)
    # Keep the boss and its rounding comfortably inside the plate.
    if xc - rb - r < 2.0 or w - xc - rb - r < 2.0:
        return None
    if yc - rb - r < 2.0 or d - yc - rb - r < 2.0:
        return None
    ops = [
        {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]},
        {"id": "boss", "op": "cylinder", "radius": rb, "height": hb,
         "at": [xc, yc, t], "dir": [0, 0, 1]},
        {"id": "body", "op": "fuse", "base": "plate", "tools": ["boss"]},
        {"id": "part", "op": "fillet", "base": "body", "radius": r,
         "edges": [{"near": [xc, yc + rb, t]}]},
    ]
    square = r * r
    disc = PI * r * r / 4.0
    centroid = r * (5.0 / 6.0 - PI / 4.0) / (1.0 - PI / 4.0)
    expected = (w * d * t + PI * rb * rb * hb
                + 2.0 * PI * (rb + centroid) * (square - disc))
    return recipe(ops, "cylround_boss_base"), expected, "cylround_boss_base"


def boss_top_rim(rng):
    w = snap(rng.uniform(28.0, 55.0), 5.0)
    d = snap(rng.uniform(24.0, 50.0), 5.0)
    t = snap(rng.uniform(7.0, 16.0), 0.5)
    margin = 0.3 * min(w, d)
    rb = snap(rng.uniform(2.5, min(8.0, margin - 2.0)), 0.5)
    hb = snap(rng.uniform(3.0, 14.0), 0.5)
    if rb < 2.0 or hb < 3.0:
        return None
    r_max = min(0.45 * rb, 0.5 * hb - 0.3, 1.8)
    if r_max < 0.5:
        return None
    r = snap(rng.uniform(0.5, r_max), 0.25)
    if r < 0.4:
        return None
    xc = snap(rng.uniform(0.4 * w, 0.6 * w), 0.5)
    yc = snap(rng.uniform(0.4 * d, 0.6 * d), 0.5)
    if xc - rb - r < 2.0 or w - xc - rb - r < 2.0:
        return None
    if yc - rb - r < 2.0 or d - yc - rb - r < 2.0:
        return None
    ops = [
        {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]},
        {"id": "boss", "op": "cylinder", "radius": rb, "height": hb,
         "at": [xc, yc, t], "dir": [0, 0, 1]},
        {"id": "body", "op": "fuse", "base": "plate", "tools": ["boss"]},
        {"id": "part", "op": "fillet", "base": "body", "radius": r,
         "edges": [{"near": [xc, yc + rb, t + hb]}]},
    ]
    return recipe(ops, "cylround_boss_top"), None, "cylround_boss_top"


def cylround_case(rng):
    return rng.choice([groove_edge, groove_edge, ridge_edge, ridge_edge,
                       boss_base_rim, boss_top_rim])(rng)


# ------------------------------------------------------- cut-then-fillet vs fillet-then-cut

def order_hole_vertical(rng):
    w = snap(rng.uniform(26.0, 50.0), 5.0)
    d = snap(rng.uniform(22.0, 45.0), 5.0)
    t = snap(rng.uniform(6.0, 14.0), 0.5)
    rh = snap(rng.uniform(1.5, min(4.0, 0.15 * min(w, d))), 0.5)
    if rh < 1.0:
        return None
    rv_max = min(0.35 * min(w, d), 3.0)
    if rv_max < 0.6:
        return None
    rv = snap(rng.uniform(0.6, rv_max), 0.25)
    if rv < 0.4:
        return None
    near_corner = rng.random() < 0.5
    if near_corner:
        hx = snap(rng.uniform(rh + 1.5, min(w * 0.4, rv + 2.0 * rh + 1.0)), 0.5)
        hy = snap(rng.uniform(rh + 1.5, min(d * 0.4, rv + 2.0 * rh + 1.0)), 0.5)
    else:
        hx = snap(rng.uniform(0.35 * w, 0.7 * w), 0.5)
        hy = snap(rng.uniform(0.35 * d, 0.7 * d), 0.5)
    if hx <= rh + 0.5 or hx >= w - rh - 0.5 or hy <= rh + 0.5 or hy >= d - rh - 0.5:
        return None
    plate = {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
    hole = {"id": "hole", "op": "cylinder", "radius": rh, "height": t + 2.0,
            "at": [hx, hy, -1.0], "dir": [0, 0, 1]}
    order = rng.choice(["cut_fillet", "fillet_cut"])
    if order == "cut_fillet":
        ops = [plate, hole,
               {"id": "cut", "op": "cut", "base": "plate", "tools": ["hole"]},
               {"id": "part", "op": "fillet", "base": "cut", "radius": rv,
                "edges": [{"near": [0, 0, t / 2.0]}]}]
    else:
        ops = [plate,
               {"id": "rounded", "op": "fillet", "base": "plate", "radius": rv,
                "edges": [{"near": [0, 0, t / 2.0]}]},
               hole,
               {"id": "part", "op": "cut", "base": "rounded", "tools": ["hole"]}]
    return recipe(ops, "order_hole_vertical"), None, "order_hole_vertical"


def order_hole_top(rng):
    w = snap(rng.uniform(26.0, 50.0), 5.0)
    d = snap(rng.uniform(22.0, 45.0), 5.0)
    t = snap(rng.uniform(6.0, 14.0), 0.5)
    rh = snap(rng.uniform(1.5, min(4.0, 0.15 * min(w, d))), 0.5)
    if rh < 1.0:
        return None
    rv_max = min(0.3 * min(w, d), 0.45 * t, 2.5)
    if rv_max < 0.6:
        return None
    rv = snap(rng.uniform(0.6, rv_max), 0.25)
    if rv < 0.4:
        return None
    # Put the hole toward +y so the -y top edge is the one rounded.
    hx = snap(rng.uniform(0.3 * w, 0.7 * w), 0.5)
    low = max(rh + 1.0, d / 2.0)
    hy = snap(rng.uniform(low, d - rh - 1.0), 0.5)
    if hx <= rh + 0.5 or hx >= w - rh - 0.5 or hy <= rh + 0.5 or hy >= d - rh - 0.5:
        return None
    plate = {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
    hole = {"id": "hole", "op": "cylinder", "radius": rh, "height": t + 2.0,
            "at": [hx, hy, -1.0], "dir": [0, 0, 1]}
    edge_y = [w / 2.0, 0.0, t]
    order = rng.choice(["cut_fillet", "fillet_cut"])
    if order == "cut_fillet":
        ops = [plate, hole,
               {"id": "cut", "op": "cut", "base": "plate", "tools": ["hole"]},
               {"id": "part", "op": "fillet", "base": "cut", "radius": rv,
                "edges": [{"near": edge_y}]}]
    else:
        ops = [plate,
               {"id": "rounded", "op": "fillet", "base": "plate", "radius": rv,
                "edges": [{"near": edge_y}]},
               hole,
               {"id": "part", "op": "cut", "base": "rounded", "tools": ["hole"]}]
    return recipe(ops, "order_hole_top"), None, "order_hole_top"


def order_groove_rim(rng):
    w = snap(rng.uniform(28.0, 50.0), 5.0)
    rg = snap(rng.uniform(3.0, 6.0), 0.5)
    t = snap(rng.uniform(max(8.0, rg + 3.0), 16.0), 0.5)
    off = snap(rng.uniform(0.25 * rg, 0.55 * rg), 0.25)
    if off < 0.5:
        return None
    half = math.sqrt(rg * rg - off * off)
    d = snap(2.0 * rg + 8.0, 1.0)
    yc = d / 2.0
    rv_max = min(0.3 * t, 0.35 * half, 1.8)
    if rv_max < 0.6:
        return None
    rv = snap(rng.uniform(0.6, rv_max), 0.25)
    if rv < 0.4:
        return None
    plate = {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
    groove = {"id": "groove", "op": "cylinder", "radius": rg, "height": w + 2.0,
              "at": [-1.0, yc, t + off], "dir": [1, 0, 0]}
    rim = [w / 2.0, 0.0, t]
    order = rng.choice(["cut_fillet", "fillet_cut"])
    if order == "cut_fillet":
        ops = [plate, groove,
               {"id": "cut", "op": "cut", "base": "plate", "tools": ["groove"]},
               {"id": "part", "op": "fillet", "base": "cut", "radius": rv,
                "edges": [{"near": rim}]}]
    else:
        ops = [plate,
               {"id": "rounded", "op": "fillet", "base": "plate", "radius": rv,
                "edges": [{"near": rim}]},
               groove,
               {"id": "part", "op": "cut", "base": "rounded", "tools": ["groove"]}]
    return recipe(ops, "order_groove_rim"), None, "order_groove_rim"


def order_pocket_rim(rng):
    w = snap(rng.uniform(28.0, 55.0), 5.0)
    d = snap(rng.uniform(28.0, 55.0), 5.0)
    t = snap(rng.uniform(8.0, 18.0), 0.5)
    mx = snap(rng.uniform(5.0, 8.0), 0.5)
    my = snap(rng.uniform(5.0, 8.0), 0.5)
    pw = snap(min(rng.uniform(10.0, w - 2.0 * mx - 2.0), w - 2.0 * mx), 0.5)
    pd = snap(min(rng.uniform(10.0, d - 2.0 * my - 2.0), d - 2.0 * my), 0.5)
    if pw < 8.0 or pd < 8.0:
        return None
    floor = snap(rng.uniform(2.0, t - 3.0), 0.5)
    if floor < 1.5:
        return None
    r_max = min(0.3 * min(pw, pd), 0.4 * floor, 2.0)
    if r_max < 0.6:
        return None
    r = snap(rng.uniform(0.6, r_max), 0.25)
    if r < 0.4:
        return None
    x0 = (w - pw) / 2.0
    y0 = (d - pd) / 2.0
    block = {"id": "block", "op": "box", "size": [w, d, t], "at": [0, 0, 0]}
    cavity = {"id": "cavity", "op": "box", "size": [pw, pd, t - floor + 2.0],
              "at": [x0, y0, floor]}
    outer = [0.0, 0.0, t / 2.0]
    inner = [x0 + pw / 2.0, y0, floor]
    order = rng.choice(["cut_fillet", "fillet_cut"])
    if order == "cut_fillet":
        ops = [block, cavity,
               {"id": "pocket", "op": "cut", "base": "block", "tools": ["cavity"]},
               {"id": "part", "op": "fillet", "base": "pocket", "radius": r,
                "edges": [{"near": inner}]}]
        # Occasionally also round the outer vertical edge in the same pass.
        if rng.random() < 0.4:
            ops[-1] = {"id": "part", "op": "fillet", "base": "pocket", "radius": r,
                       "edges": [{"near": inner}, {"near": outer}]}
            if outer[0] + outer[1] == 0.0:
                pass
    else:
        ops = [block,
               {"id": "rounded", "op": "fillet", "base": "block", "radius": r,
                "edges": [{"near": outer}]},
               cavity,
               {"id": "pocket", "op": "cut", "base": "rounded", "tools": ["cavity"]},
               {"id": "part", "op": "fillet", "base": "pocket", "radius": r,
                "edges": [{"near": inner}]}]
    return recipe(ops, "order_pocket_rim"), None, "order_pocket_rim"


def order_case(rng):
    return rng.choice([order_hole_vertical, order_hole_top,
                       order_groove_rim, order_pocket_rim])(rng)


# ------------------------------------------------------- fillets next to holes and slots

def hole_rim_fillet(rng):
    w = snap(rng.uniform(26.0, 50.0), 5.0)
    d = snap(rng.uniform(22.0, 45.0), 5.0)
    t = snap(rng.uniform(6.0, 14.0), 0.5)
    rh = snap(rng.uniform(1.5, min(4.5, 0.2 * min(w, d))), 0.5)
    if rh < 1.0:
        return None
    r_max = min(0.35 * rh, 0.45 * t, 1.8)
    if r_max < 0.6:
        return None
    r = snap(rng.uniform(0.6, r_max), 0.25)
    if r < 0.4:
        return None
    hx = snap(rng.uniform(0.35 * w, 0.65 * w), 0.5)
    hy = snap(rng.uniform(0.35 * d, 0.65 * d), 0.5)
    if hx <= rh + r + 1.0 or hx >= w - rh - r - 1.0:
        return None
    if hy <= rh + r + 1.0 or hy >= d - rh - r - 1.0:
        return None
    ops = [
        {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]},
        {"id": "hole", "op": "cylinder", "radius": rh, "height": t + 2.0,
         "at": [hx, hy, -1.0], "dir": [0, 0, 1]},
        {"id": "cut", "op": "cut", "base": "plate", "tools": ["hole"]},
    ]
    style = rng.choice(["top", "both", "top_and_bottom_call"])
    top_rim = [hx, hy + rh, t]
    bottom_rim = [hx, hy + rh, 0.0]
    if style == "top":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_rim}]})
    elif style == "both":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_rim}, {"near": bottom_rim}]})
    else:
        ops.append({"id": "top", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_rim}]})
        ops.append({"id": "part", "op": "fillet", "base": "top", "radius": r,
                    "edges": [{"near": bottom_rim}]})
    return recipe(ops, "holefillet_rim"), None, "holefillet_rim"


def counterbore_rims(rng):
    w = snap(rng.uniform(26.0, 50.0), 5.0)
    d = snap(rng.uniform(24.0, 45.0), 5.0)
    t = snap(rng.uniform(8.0, 16.0), 0.5)
    rh = snap(rng.uniform(1.5, 3.0), 0.5)
    rb = snap(rh + rng.uniform(1.5, 3.5), 0.5)
    depth = snap(rng.uniform(2.5, max(2.5, t - 3.0)), 0.5)
    if depth >= t - 1.0:
        return None
    floor = t - depth
    r_max = min(0.35 * rh, 0.35 * (rb - rh), 0.6 * depth, 1.5)
    if r_max < 0.5:
        return None
    r = snap(rng.uniform(0.5, r_max), 0.25)
    if r < 0.3:
        return None
    xc = snap(rng.uniform(0.4 * w, 0.6 * w), 0.5)
    yc = snap(rng.uniform(0.4 * d, 0.6 * d), 0.5)
    if xc - rb - r < 2.0 or w - xc - rb - r < 2.0:
        return None
    if yc - rb - r < 2.0 or d - yc - rb - r < 2.0:
        return None
    ops = [
        {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]},
        {"id": "hole", "op": "cylinder", "radius": rh, "height": t + 2.0,
         "at": [xc, yc, -1.0], "dir": [0, 0, 1]},
        {"id": "drilled", "op": "cut", "base": "plate", "tools": ["hole"]},
        {"id": "bore", "op": "cylinder", "radius": rb, "height": depth + 1.0,
         "at": [xc, yc, floor], "dir": [0, 0, 1]},
        {"id": "cut", "op": "cut", "base": "drilled", "tools": ["bore"]},
    ]
    which = rng.choice(["floor", "top", "both_calls"])
    floor_rim = [xc, yc + rb, floor]
    top_rim = [xc, yc + rb, t]
    if which == "floor":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": floor_rim}]})
    elif which == "top":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_rim}]})
    else:
        ops.append({"id": "floor_fillet", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": floor_rim}]})
        ops.append({"id": "part", "op": "fillet", "base": "floor_fillet", "radius": r,
                    "edges": [{"near": top_rim}]})
    return recipe(ops, "holefillet_counterbore"), None, "holefillet_counterbore"


def slot_fillet(rng):
    w = snap(rng.uniform(30.0, 55.0), 5.0)
    d = snap(rng.uniform(26.0, 48.0), 5.0)
    t = snap(rng.uniform(7.0, 16.0), 0.5)
    sl = snap(rng.uniform(8.0, 0.4 * w), 0.5)
    sw = snap(rng.uniform(5.0, 0.35 * d), 0.5)
    x0 = snap((w - sl) / 2.0 + rng.uniform(-2.0, 2.0), 0.5)
    y0 = snap((d - sw) / 2.0 + rng.uniform(-2.0, 2.0), 0.5)
    if x0 < 4.0 or y0 < 4.0 or x0 + sl > w - 4.0 or y0 + sw > d - 4.0:
        return None
    blind = rng.random() < 0.5
    if blind:
        floor = snap(rng.uniform(2.5, max(2.5, t - 3.0)), 0.5)
        if floor >= t - 1.0:
            return None
        cavity = {"id": "cavity", "op": "box", "size": [sl, sw, t - floor + 2.0],
                  "at": [x0, y0, floor]}
    else:
        floor = 0.0
        cavity = {"id": "cavity", "op": "box", "size": [sl, sw, t + 2.0],
                  "at": [x0, y0, -1.0]}
    r_max = min(0.3 * sw, 0.3 * sl, 0.4 * t, 1.8)
    if blind:
        r_max = min(r_max, 0.4 * floor)
    if r_max < 0.6:
        return None
    r = snap(rng.uniform(0.6, r_max), 0.25)
    if r < 0.4:
        return None
    ops = [
        {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]},
        cavity,
        {"id": "cut", "op": "cut", "base": "plate", "tools": ["cavity"]},
    ]
    which = rng.choice(["rim", "rim_pair", "corner", "floor", "rim_then_corner"])
    top_outer = [x0 + sl / 2.0, y0, t]
    top_opposite = [x0 + sl / 2.0, y0 + sw, t]
    corner_z = 0.5 * (floor + t)
    corner = [x0, y0, corner_z]
    floor_rim = [x0 + sl / 2.0, y0, floor]
    if which == "rim":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_outer}]})
    elif which == "rim_pair":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_outer}, {"near": top_opposite}]})
    elif which == "corner":
        # The vertical corner where two slot walls meet is concave: the
        # rounding fills it. The point must be on that edge, away from the top.
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": corner}]})
    elif which == "floor":
        if not blind:
            return None
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": floor_rim}]})
    else:
        ops.append({"id": "top", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_outer}]})
        ops.append({"id": "part", "op": "fillet", "base": "top", "radius": r,
                    "edges": [{"near": corner}]})
    return recipe(ops, "holefillet_slot"), None, "holefillet_slot"


def hole_near_outer_edge(rng):
    w = snap(rng.uniform(26.0, 50.0), 5.0)
    d = snap(rng.uniform(24.0, 45.0), 5.0)
    t = snap(rng.uniform(6.0, 14.0), 0.5)
    rh = snap(rng.uniform(1.5, 3.5), 0.5)
    if rh < 1.0:
        return None
    r_max = min(0.3 * t, 0.35 * min(w, d), 2.0)
    if r_max < 0.6:
        return None
    r = snap(rng.uniform(0.6, r_max), 0.25)
    if r < 0.4:
        return None
    # Hole near the -y top edge, with clearance at least a hair; sometimes the
    # hole sits inside the rounding strip's reach.
    hx = snap(rng.uniform(rh + 1.0, w - rh - 1.0), 0.5)
    close = rng.random() < 0.5
    if close:
        hy = snap(rng.uniform(rh + 0.2, rh + r + 1.0), 0.25)
    else:
        hy = snap(rng.uniform(rh + r + 1.5, rh + r + 4.0), 0.5)
    if hy <= rh + 0.1 or hy >= d - rh - 1.0:
        return None
    ops = [
        {"id": "plate", "op": "box", "size": [w, d, t], "at": [0, 0, 0]},
        {"id": "hole", "op": "cylinder", "radius": rh, "height": t + 2.0,
         "at": [hx, hy, -1.0], "dir": [0, 0, 1]},
        {"id": "cut", "op": "cut", "base": "plate", "tools": ["hole"]},
    ]
    which = rng.choice(["top_edge", "vertical_edge", "both"])
    top_edge = [w / 2.0, 0.0, t]
    vertical = [0.0, 0.0, t / 2.0]
    if which == "top_edge":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_edge}]})
    elif which == "vertical_edge":
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": vertical}]})
    else:
        ops.append({"id": "part", "op": "fillet", "base": "cut", "radius": r,
                    "edges": [{"near": top_edge}, {"near": vertical}]})
    return recipe(ops, "holefillet_near_edge"), None, "holefillet_near_edge"


def holefillet_case(rng):
    return rng.choice([hole_rim_fillet, hole_rim_fillet, counterbore_rims,
                       slot_fillet, slot_fillet, hole_near_outer_edge])(rng)
