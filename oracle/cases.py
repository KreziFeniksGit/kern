"""Shapes the checker knows about.

CASES: fixed shapes with stored answers. FUZZ: random shapes checked live.
"phase" matches the phase numbers in docs/4-plan.md.

Rules for the implementing AI: you may ADD cases and templates. Never edit or delete
an existing one, and never change a tolerance.
"""
import math


def box(name, size, at=(0, 0, 0)):
    return {"id": name, "op": "box", "size": list(size), "at": list(at)}


def cyl(name, radius, height, at=(0, 0, 0), direction=(0, 0, 1)):
    return {"id": name, "op": "cylinder", "radius": radius, "height": height,
            "at": list(at), "dir": list(direction)}


def boolean(op, name, base, *tools):
    return {"id": name, "op": op, "base": base, "tools": list(tools)}


def edge_op(op, name, base, size_key, size, *midpoints):
    return {"id": name, "op": op, "base": base, size_key: size,
            "edges": [{"near": list(p)} for p in midpoints]}


def recipe(ops, result=None):
    for line, op in enumerate(ops, start=1):
        op["line"] = line
    return {"ops": ops, "result": result or ops[-1]["id"]}


def case(name, phase, ops, expect="ok", volume=None, fails_at=None, note="", tol=None):
    return {"id": name, "phase": phase, "expect": expect, "analytic_volume": volume,
            "fails_at": fails_at, "note": note, "recipe": recipe(ops), "tol": tol}


def sphere(name, radius, at=(0, 0, 0)):
    return {"id": name, "op": "sphere", "radius": radius, "at": list(at)}


def torus(name, radius1, radius2):
    return {"id": name, "op": "torus", "radius1": radius1, "radius2": radius2}


def skew_overlap(a, b, offset, n=200000):
    """Volume shared by a z cylinder (radius b) and an x cylinder (radius a) whose axis is
    at y = offset. Midpoint rule after y = offset + a sin t, which removes the endpoint roots."""
    total = 0.0
    for i in range(n):
        t = -math.pi / 2 + (i + 0.5) * math.pi / n
        y = offset + a * math.sin(t)
        total += 4 * math.sqrt(b * b - y * y) * (a * math.cos(t)) ** 2
    return total * math.pi / n


HOLES = [(5, 5), (35, 5), (35, 25), (5, 25)]


def plate_ops(holes=HOLES, radius=1.7):
    ops = [box("plate", (40, 30, 3))]
    for i, (x, y) in enumerate(holes, start=1):
        ops.append(cyl("h%d" % i, radius, 9, (x, y, -3)))
    ops.append(boolean("cut", "part", "plate", *["h%d" % i for i in range(1, len(holes) + 1)]))
    return ops


HOLE_AREA_4 = 4 * math.pi * 1.7 ** 2 * 3
CORNER = (1 - math.pi / 4) * 1.5 ** 2 * 3

CASES = [
    # phase 3: primitives
    case("box", 3, [box("a", (40, 30, 3))], volume=3600.0),
    case("cylinder", 3, [cyl("a", 5, 10, (1, 2, 3))], volume=math.pi * 25 * 10),
    case("sphere", 3, [{"id": "a", "op": "sphere", "radius": 5, "at": [1, 2, 3]}],
         volume=4 / 3 * math.pi * 125),
    case("cone", 3, [{"id": "a", "op": "cone", "radius1": 5, "radius2": 2, "height": 10}],
         volume=math.pi * 10 * (25 + 10 + 4) / 3),
    case("torus", 3, [{"id": "a", "op": "torus", "radius1": 10, "radius2": 2}],
         volume=2 * math.pi ** 2 * 10 * 4),
    # phase 4: sweeps
    case("prism_l", 4, [{"id": "a", "op": "prism", "vector": [0, 0, 4],
                         "polygon": [[0, 0, 0], [20, 0, 0], [20, 5, 0], [8, 5, 0], [8, 15, 0], [0, 15, 0]]}],
         volume=720.0),
    case("revolve_ring", 4, [{"id": "a", "op": "revolve", "angle_deg": 360, "dir": [0, 0, 1],
                              "polygon": [[3, 0, 0], [5, 0, 0], [5, 0, 2], [3, 0, 2]]}],
         volume=math.pi * (25 - 9) * 2),
    # phase 6: booleans, easy to nasty
    case("plate_4_holes", 6, plate_ops(), volume=3600 - HOLE_AREA_4),
    case("union_overlap", 6, [box("a", (10, 10, 10)), box("b", (10, 10, 10), (5, 5, 5)),
                              boolean("fuse", "u", "a", "b")], volume=1875.0),
    case("union_touching", 6, [box("a", (10, 10, 10)), box("b", (10, 10, 10), (10, 0, 0)),
                               boolean("fuse", "u", "a", "b")], volume=2000.0,
         note="shared face: must become ONE solid"),
    case("union_apart", 6, [box("a", (10, 10, 10)), box("b", (10, 10, 10), (20, 0, 0)),
                            boolean("fuse", "u", "a", "b")], volume=2000.0,
         note="two separate solids; the script layer should also warn"),
    case("common_sphere_corner", 6, [box("a", (10, 10, 10)), {"id": "s", "op": "sphere", "radius": 5},
                                     boolean("common", "c", "a", "s")], volume=4 / 3 * math.pi * 125 / 8),
    case("hole_touching_face", 6, [box("a", (10, 10, 10)), cyl("h", 2, 12, (2, 5, -1)),
                                   boolean("cut", "c", "a", "h")], volume=1000 - 40 * math.pi,
         note="the hole is tangent to the side face"),
    case("refill_hole", 6, [box("a", (10, 10, 10)), cyl("h", 2, 10, (5, 5, 0)),
                            boolean("cut", "c", "a", "h"), cyl("plug", 2, 10, (5, 5, 0)),
                            boolean("fuse", "u", "c", "plug")], volume=1000.0,
         note="coincident cylinder faces"),
    case("cross_holes_equal", 6, [box("a", (10, 10, 10), (-5, -5, -5)),
                                  cyl("x", 2, 20, (-10, 0, 0), (1, 0, 0)), cyl("z", 2, 20, (0, 0, -10)),
                                  boolean("cut", "c", "a", "x", "z")],
         volume=1000 - (2 * math.pi * 4 * 10 - 16 * 8 / 3),
         note="two equal cylinders cross: ellipses that meet at a point"),
    case("cross_holes_unequal", 6, [box("a", (10, 10, 10), (-5, -5, -5)),
                                    cyl("x", 1.5, 20, (-10, 0, 0), (1, 0, 0)), cyl("z", 2, 20, (0, 0, -10)),
                                    boolean("cut", "c", "a", "x", "z")],
         note="intersection is a 4th-degree space curve. OCCT's own volume and area for this shape are "
              "about 1.6e-6 and 2.5e-6 too low (exact: volume 829.7636248, area 733.5609966, computed by "
              "quadrature in two independent programs), so this one case allows 5e-6.",
         tol=5e-6),
    case("cut_everything", 6, [box("a", (10, 10, 10)), box("b", (20, 20, 20), (-5, -5, -5)),
                               boolean("cut", "c", "a", "b")], expect="error", fails_at="c",
         note="we differ from OpenCASCADE on purpose: an empty result is an error"),
    # phase 10: the numeric intersector (cones, tori, spheres, skew cylinders)
    case("cone_hole", 10, [box("a", (20, 20, 10)),
                           {"id": "k", "op": "cone", "radius1": 2, "radius2": 5, "height": 12, "at": [10, 10, -1]},
                           boolean("cut", "c", "a", "k")],
         volume=4000 - math.pi * 10 / 3 * (2.25 ** 2 + 2.25 * 4.75 + 4.75 ** 2),
         note="plane/cone: a tapered hole through a plate"),
    case("torus_half", 10, [torus("t", 10, 3), box("b", (40, 40, 20), (-20, -20, 0)),
                            boolean("common", "c", "t", "b")],
         volume=math.pi ** 2 * 90, note="plane/torus through the middle of the tube"),
    case("torus_groove", 10, [cyl("a", 10, 20, (0, 0, -10)), torus("t", 10, 2),
                              boolean("cut", "c", "a", "t")],
         volume=2000 * math.pi - 4 * math.pi ** 2 * (10 - 8 / (3 * math.pi)),
         note="cylinder/torus: a round groove in a shaft"),
    case("cross_holes_skew", 10, [box("a", (10, 10, 10), (-5, -5, -5)),
                                  cyl("x", 1.5, 20, (-10, 0.8, 0), (1, 0, 0)), cyl("z", 2.5, 20, (0, 0, -10)),
                                  boolean("cut", "c", "a", "x", "z")],
         volume=1000 - 10 * math.pi * (1.5 ** 2 + 2.5 ** 2) + skew_overlap(1.5, 2.5, 0.8),
         note="skew axes. OCCT's own area for this shape is about 1.3e-6 too high (exact: 742.7994302, "
              "computed by quadrature in two independent programs), so this case allows 3e-6.",
         tol=3e-6),
    case("cylinder_minus_sphere", 10, [cyl("a", 3, 10), sphere("s", 4, (0, 0, 5)),
                                       boolean("cut", "c", "a", "s")],
         volume=90 * math.pi - (18 * math.sqrt(7) * math.pi
                                + 2 * math.pi * (4 - math.sqrt(7)) ** 2 * (12 - (4 - math.sqrt(7))) / 3),
         note="cylinder/sphere circles; the result is two separate solids"),
    case("union_two_spheres", 10, [sphere("a", 5), sphere("b", 3, (6, 0, 0)),
                                   boolean("fuse", "u", "a", "b")],
         volume=4 / 3 * math.pi * 152 - 20 * math.pi / 3,
         note="sphere/sphere; most of each sphere is kept (the complement of the chart loop)"),
    case("torus_near_tangent", 10, [box("a", (40, 40, 10.9), (-20, -20, -8)), torus("t", 10, 3),
                                    boolean("cut", "c", "a", "t")],
         volume=40 * 40 * 10.9 - (180 * math.pi ** 2
                                  - 20 * math.pi * (9 * math.acos(2.9 / 3) - 2.9 * math.sqrt(9 - 2.9 ** 2))),
         note="the top face passes 0.1 below the top of the tube: nearly tangent, leaves a narrow slot"),
    # phase 7: fillet, chamfer, shell
    case("fillet_edge", 7, [box("a", (40, 30, 3)), edge_op("fillet", "f", "a", "radius", 1.5, (40, 0, 1.5))],
         volume=3600 - CORNER),
    case("plate_holes_fillet", 7,
         plate_ops() + [edge_op("fillet", "f", "part", "radius", 1.5, (40, 0, 1.5))],
         volume=3600 - HOLE_AREA_4 - CORNER),
    case("chamfer_edge", 7, [box("a", (40, 30, 3)), edge_op("chamfer", "f", "a", "distance", 1.5, (40, 0, 1.5))],
         volume=3600 - 0.5 * 1.5 ** 2 * 3),
    case("shell_box", 7, [box("a", (20, 20, 10)),
                          {"id": "s", "op": "shell", "base": "a", "thickness": 1.0,
                           "open_faces": [{"near": [10, 10, 10]}]}], volume=4000 - 18 * 18 * 9),
    case("fillet_exact_width", 7, [box("a", (40, 30, 3)), edge_op("fillet", "f", "a", "radius", 30, (40, 0, 1.5))],
         expect="either", note="OpenCASCADE fails here; succeeding with a valid shape is fine too"),
    case("fillet_too_big", 7, [box("a", (40, 30, 3)), edge_op("fillet", "f", "a", "radius", 100, (40, 0, 1.5))],
         expect="error", fails_at="f", note="must fail loudly and blame line 2"),
]


# ---------------------------------------------------------------- random shapes

def r3(value):
    return round(value, 3)


def fuzz_holes(rng):
    length, width, thick = r3(rng.uniform(30, 80)), r3(rng.uniform(20, 60)), r3(rng.uniform(2, 10))
    wanted, holes = rng.randint(1, 4), []
    for _ in range(200):
        radius = r3(rng.uniform(1, 3))
        x = r3(rng.uniform(radius + 0.5, length - radius - 0.5))
        y = r3(rng.uniform(radius + 0.5, width - radius - 0.5))
        if len(holes) < wanted and all(math.hypot(x - a, y - b) > radius + c + 0.5 for a, b, c in holes):
            holes.append((x, y, radius))
    ops = [box("plate", (length, width, thick))]
    for i, (x, y, radius) in enumerate(holes):
        ops.append(cyl("h%d" % i, radius, thick + 4, (x, y, -2)))
    ops.append(boolean("cut", "out", "plate", *["h%d" % i for i in range(len(holes))]))
    return recipe(ops)


def fuzz_boxes(rng):
    size_a = [r3(rng.uniform(10, 30)) for _ in range(3)]
    size_b = [r3(rng.uniform(5, 20)) for _ in range(3)]
    at_b = [r3(rng.uniform(0.2, 0.9) * s) for s in size_a]
    return recipe([box("a", size_a), box("b", size_b, at_b),
                   boolean(rng.choice(["cut", "fuse", "common"]), "out", "a", "b")])


def fuzz_touching(rng):
    size_a = [r3(rng.uniform(10, 30)) for _ in range(3)]
    size_b = [r3(rng.uniform(5, 20)) for _ in range(3)]
    at_b = [size_a[0], r3(rng.uniform(-0.5, 0.5) * size_b[1]), rng.choice([0, r3(size_a[2] * 0.3)])]
    return recipe([box("a", size_a), box("b", size_b, at_b), boolean("fuse", "out", "a", "b")])


def fuzz_tilted_hole(rng):
    side = 20
    axis = [r3(rng.uniform(-0.6, 0.6)), r3(rng.uniform(-0.6, 0.6)), 1.0]
    middle = [r3(rng.uniform(7, 13)), r3(rng.uniform(7, 13)), 10.0]
    start = [r3(m - 30 * a) for m, a in zip(middle, axis)]
    return recipe([box("a", (side, side, side)), cyl("h", r3(rng.uniform(0.5, 3)), 80, start, axis),
                   boolean("cut", "out", "a", "h")])


def fuzz_fillet(rng):
    length, width, thick = r3(rng.uniform(20, 60)), r3(rng.uniform(20, 60)), r3(rng.uniform(2, 10))
    radius = r3(rng.uniform(0.3, 0.8 * min(length, width)))
    return recipe([box("a", (length, width, thick)),
                   edge_op("fillet", "out", "a", "radius", radius, (length, 0, thick / 2))])


FUZZ = [(6, "holes", fuzz_holes), (6, "boxes", fuzz_boxes), (6, "touching", fuzz_touching),
        (6, "tilted_hole", fuzz_tilted_hole), (7, "fillet", fuzz_fillet)]
