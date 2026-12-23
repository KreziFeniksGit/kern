import json, math, os

out = os.path.dirname(os.path.abspath(__file__))
refused_dir = os.path.join(out, "refused")
os.makedirs(refused_dir, exist_ok=True)


def n(x):
    return round(x, 9)


def add(cases, name, ops):
    cases[name] = {"ops": ops, "result": ops[-1]["id"]}


def sph(r=10, at=(0, 0, 0), line=1):
    return {"id": "s", "op": "sphere", "radius": r, "at": list(at), "line": line}


def cyl(radius, height, at, direction, id="c", line=2):
    return {"id": id, "op": "cylinder", "radius": radius, "height": height,
            "at": list(at), "dir": list(direction), "line": line}


def cone(r1, r2, h, at=(0, 0, 0), direction=(0, 0, 1), line=1):
    return {"id": "k", "op": "cone", "radius1": r1, "radius2": r2, "height": h,
            "at": list(at), "dir": list(direction), "line": line}


z = math.sqrt(100 - 4)
cases = {}

# --- sphere holes and filleted rims (10 accepted) ---
add(cases, "s_through_z_fillet", [
    sph(),
    cyl(2, 24, (0, 0, -12), (0, 0, 1)),
    {"id": "u", "op": "cut", "base": "s", "tools": ["c"], "line": 3},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.5,
     "edges": [{"near": [2, 0, n(z)]}], "line": 4},
])
add(cases, "s_z_both_fillet", [
    sph(),
    cyl(2, 24, (0, 0, -12), (0, 0, 1)),
    {"id": "u", "op": "cut", "base": "s", "tools": ["c"], "line": 3},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.5,
     "edges": [{"near": [2, 0, n(z)]}, {"near": [2, 0, n(-z)]}], "line": 4},
])
add(cases, "s_blind_top_fillet", [
    sph(),
    cyl(2, 10, (0, 0, 5), (0, 0, 1)),
    {"id": "u", "op": "cut", "base": "s", "tools": ["c"], "line": 3},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.5,
     "edges": [{"near": [2, 0, n(z)]}], "line": 4},
])
add(cases, "s_stepped_hole_fillet", [
    sph(),
    cyl(2, 24, (0, 0, -12), (0, 0, 1), "h1"),
    {"id": "u1", "op": "cut", "base": "s", "tools": ["h1"], "line": 3},
    cyl(3.5, 6, (0, 0, 4), (0, 0, 1), "h2", 4),
    {"id": "u2", "op": "cut", "base": "u1", "tools": ["h2"], "line": 5},
    {"id": "f", "op": "fillet", "base": "u2", "radius": 0.4,
     "edges": [{"near": [3.5, 0, 9.367497]}, {"near": [2, 0, n(-z)]}], "line": 6},
])
add(cases, "s_hemi_x_hole", [
    sph(),
    {"id": "b", "op": "box", "size": [30, 30, 15], "at": [-15, -15, 0], "line": 2},
    {"id": "h", "op": "cut", "base": "s", "tools": ["b"], "line": 3},
    cyl(2, 24, (-12, 0, 0), (1, 0, 0), "hx", 4),
    {"id": "u", "op": "cut", "base": "h", "tools": ["hx"], "line": 5},
])
add(cases, "s_hemi_rimfillet_x_hole", [
    sph(),
    {"id": "b", "op": "box", "size": [30, 30, 15], "at": [-15, -15, 0], "line": 2},
    {"id": "h", "op": "cut", "base": "s", "tools": ["b"], "line": 3},
    {"id": "f", "op": "fillet", "base": "h", "radius": 1,
     "edges": [{"near": [0, 10, 0]}], "line": 4},
    cyl(0.8, 15, (3, 0, 0), (1, 0, 0), "hx", 5),
    {"id": "u", "op": "cut", "base": "f", "tools": ["hx"], "line": 6},
])
add(cases, "s_hemi_rimfillet_z_pole_hole", [
    sph(),
    {"id": "b", "op": "box", "size": [30, 30, 15], "at": [-15, -15, 0], "line": 2},
    {"id": "h", "op": "cut", "base": "s", "tools": ["b"], "line": 3},
    {"id": "f", "op": "fillet", "base": "h", "radius": 1,
     "edges": [{"near": [0, 10, 0]}], "line": 4},
    cyl(2, 24, (0, 0, -12), (0, 0, 1), "hz", 5),
    {"id": "u", "op": "cut", "base": "f", "tools": ["hz"], "line": 6},
])
add(cases, "s_hemi_rimfillet_z_pole_hole_polefillet", [
    sph(),
    {"id": "b", "op": "box", "size": [30, 30, 15], "at": [-15, -15, 0], "line": 2},
    {"id": "h", "op": "cut", "base": "s", "tools": ["b"], "line": 3},
    {"id": "f", "op": "fillet", "base": "h", "radius": 1,
     "edges": [{"near": [0, 10, 0]}], "line": 4},
    cyl(2, 24, (0, 0, -12), (0, 0, 1), "hz", 5),
    {"id": "u", "op": "cut", "base": "f", "tools": ["hz"], "line": 6},
    {"id": "f2", "op": "fillet", "base": "u", "radius": 0.4,
     "edges": [{"near": [2, 0, n(-z)]}], "line": 7},
])
add(cases, "s_cap_rimfillet_axialhole_holefillet", [
    sph(),
    {"id": "b", "op": "box", "size": [30, 30, 20], "at": [-15, -15, 5], "line": 2},
    {"id": "h", "op": "cut", "base": "s", "tools": ["b"], "line": 3},
    {"id": "f", "op": "fillet", "base": "h", "radius": 1,
     "edges": [{"near": [0, n(math.sqrt(75)), 5]}], "line": 4},
    cyl(1.5, 24, (0, 0, -12), (0, 0, 1), "hz", 5),
    {"id": "u", "op": "cut", "base": "f", "tools": ["hz"], "line": 6},
    {"id": "f2", "op": "fillet", "base": "u", "radius": 0.4,
     "edges": [{"near": [1.5, 0, 5]}, {"near": [1.5, 0, -9.886859967]}], "line": 7},
])
add(cases, "s_cross_holes_z_rims_fillet", [
    sph(),
    cyl(2, 24, (0, 0, -12), (0, 0, 1), "cz"),
    cyl(2, 24, (-12, 0, 0), (1, 0, 0), "cx"),
    {"id": "u", "op": "cut", "base": "s", "tools": ["cz", "cx"], "line": 4},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.4,
     "edges": [{"near": [2, 0, n(z)]}, {"near": [2, 0, n(-z)]}], "line": 5},
])

# --- cone side holes and filleted rims (10 accepted) ---
add(cases, "c_axial_hole_rim_fillet", [
    cone(8, 4, 10),
    cyl(2, 16, (0, 0, -3), (0, 0, 1), "h", 2),
    {"id": "u", "op": "cut", "base": "k", "tools": ["h"], "line": 3},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.4,
     "edges": [{"near": [2, 0, 10]}, {"near": [2, 0, 0]}], "line": 4},
])
add(cases, "c_top_rimfillet_axial_hole", [
    cone(8, 4, 10),
    {"id": "f1", "op": "fillet", "base": "k", "radius": 0.8,
     "edges": [{"near": [0, 4, 10]}], "line": 2},
    cyl(2, 16, (0, 0, -3), (0, 0, 1), "h", 3),
    {"id": "u", "op": "cut", "base": "f1", "tools": ["h"], "line": 4},
])
add(cases, "c_bot_rimfillet_radial_z2", [
    cone(8, 4, 10),
    {"id": "f1", "op": "fillet", "base": "k", "radius": 1,
     "edges": [{"near": [0, 8, 0]}], "line": 2},
    cyl(0.8, 20, (-10, 0, 2), (1, 0, 0), "h", 3),
    {"id": "u", "op": "cut", "base": "f1", "tools": ["h"], "line": 4},
])
add(cases, "c_bot_rimfillet_vertical", [
    cone(8, 4, 10),
    {"id": "f1", "op": "fillet", "base": "k", "radius": 1,
     "edges": [{"near": [0, 8, 0]}], "line": 2},
    cyl(0.8, 20, (7, 0, -2), (0, 0, 1), "h", 3),
    {"id": "u", "op": "cut", "base": "f1", "tools": ["h"], "line": 4},
])
add(cases, "c_both_rimfillet_radial", [
    cone(8, 4, 10),
    {"id": "f1", "op": "fillet", "base": "k", "radius": 0.8,
     "edges": [{"near": [0, 8, 0]}, {"near": [0, 4, 10]}], "line": 2},
    cyl(0.8, 20, (-10, 0, 5), (1, 0, 0), "h", 3),
    {"id": "u", "op": "cut", "base": "f1", "tools": ["h"], "line": 4},
])
add(cases, "c_radial_then_bot_rimfillet", [
    cone(8, 4, 10),
    cyl(1, 20, (-10, 0, 5), (1, 0, 0), "h", 2),
    {"id": "u", "op": "cut", "base": "k", "tools": ["h"], "line": 3},
    {"id": "f1", "op": "fillet", "base": "u", "radius": 1,
     "edges": [{"near": [0, 8, 0]}], "line": 4},
])
add(cases, "c_bot_rimfillet_two_radial", [
    cone(8, 4, 10),
    {"id": "f1", "op": "fillet", "base": "k", "radius": 1,
     "edges": [{"near": [0, 8, 0]}], "line": 2},
    cyl(0.6, 20, (-10, 0, 3), (1, 0, 0), "h1", 3),
    cyl(0.6, 20, (0, -10, 3), (0, 1, 0), "h2", 4),
    {"id": "u", "op": "cut", "base": "f1", "tools": ["h1", "h2"], "line": 5},
])
add(cases, "c_vertical_then_top_rimfillet", [
    cone(8, 4, 10),
    cyl(1.0, 20, (6, 0, 8), (0, 0, 1), "h", 2),
    {"id": "u", "op": "cut", "base": "k", "tools": ["h"], "line": 3},
    {"id": "f1", "op": "fillet", "base": "u", "radius": 0.7,
     "edges": [{"near": [0, 4, 10]}], "line": 4},
])
add(cases, "c_top_rimfillet_vertical", [
    cone(8, 4, 10),
    {"id": "f1", "op": "fillet", "base": "k", "radius": 0.8,
     "edges": [{"near": [0, 4, 10]}], "line": 2},
    cyl(0.8, 20, (3.4, 0, 8), (0, 0, 1), "h", 3),
    {"id": "u", "op": "cut", "base": "f1", "tools": ["h"], "line": 4},
])
add(cases, "c_bot_rimfillet_axial_hole_fillet", [
    cone(8, 4, 10),
    {"id": "f1", "op": "fillet", "base": "k", "radius": 1,
     "edges": [{"near": [0, 8, 0]}], "line": 2},
    cyl(2, 16, (0, 0, -3), (0, 0, 1), "h", 3),
    {"id": "u", "op": "cut", "base": "f1", "tools": ["h"], "line": 4},
    {"id": "f2", "op": "fillet", "base": "u", "radius": 0.4,
     "edges": [{"near": [2, 0, 10]}], "line": 5},
])

# --- non-coaxial torus/cone cuts traced by the general surface tracer ---
add(cases, "torus_cone_tilted_torus", [
    cone(8, 4, 10),
    {"id": "t", "op": "torus", "radius1": 5, "radius2": 1,
     "at": [0, 0, 5], "dir": [0, 1, 0], "line": 2},
    {"id": "u", "op": "cut", "base": "k", "tools": ["t"], "line": 3},
])
add(cases, "torus_cone_tilted_cone", [
    {"id": "k", "op": "cone", "radius1": 8, "radius2": 4, "height": 10,
     "at": [0, 0, 0], "dir": [0, 0.3, 1], "line": 1},
    {"id": "t", "op": "torus", "radius1": 5, "radius2": 1,
     "at": [0, 0, 5], "dir": [0, 0, 1], "line": 2},
    {"id": "u", "op": "cut", "base": "k", "tools": ["t"], "line": 3},
])

# --- cases this build refuses, kept for the reasons (see README) ---
refused = {}
add(refused, "s_through_x_fillet", [
    sph(),
    cyl(2, 24, (-12, 0, 0), (1, 0, 0)),
    {"id": "u", "op": "cut", "base": "s", "tools": ["c"], "line": 3},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.5,
     "edges": [{"near": [n(z), 2, 0]}], "line": 4},
])
add(refused, "s_cross_holes_fillet", [
    sph(),
    cyl(2, 24, (0, 0, -12), (0, 0, 1), "cz"),
    cyl(2, 24, (-12, 0, 0), (1, 0, 0), "cx"),
    {"id": "u", "op": "cut", "base": "s", "tools": ["cz", "cx"], "line": 4},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.4,
     "edges": [{"near": [2, 0, n(z)]}, {"near": [n(z), 2, 0]}], "line": 5},
])
add(refused, "s_offcentre_z_fillet", [
    sph(),
    cyl(2, 24, (3, 0, -12), (0, 0, 1)),
    {"id": "u", "op": "cut", "base": "s", "tools": ["c"], "line": 3},
    {"id": "f", "op": "fillet", "base": "u", "radius": 0.3,
     "edges": [{"near": [3, 2, n(math.sqrt(100 - 9 - 4))]}], "line": 4},
])
add(refused, "torus_cone_offset_axis", [
    cone(8, 4, 10),
    {"id": "t", "op": "torus", "radius1": 5, "radius2": 1,
     "at": [2, 0, 0], "dir": [0, 0, 1], "line": 2},
    {"id": "u", "op": "cut", "base": "k", "tools": ["t"], "line": 3},
])

for folder, group in ((out, cases), (refused_dir, refused)):
    for name, rec in group.items():
        with open(os.path.join(folder, name + ".json"), "w") as f:
            json.dump(rec, f)
print(len(cases), "accepted recipes,", len(refused), "refused recipes")
