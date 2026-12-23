# Writes the touching/coincident-geometry variant recipes next to this script.
# usage: python make_variants.py
import json, os
HERE = os.path.dirname(os.path.abspath(__file__))

def box(i, size, at): return {"id": i, "op": "box", "size": size, "at": at}
def rect(i, x0, y0, x1, y1, z0=0, h=5):
    return {"id": i, "op": "prism", "polygon": [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]], "vector": [0, 0, h]}
def poly(i, pts, z0=0, h=5):
    return {"id": i, "op": "prism", "polygon": [[x, y, z0] for x, y in pts], "vector": [0, 0, h]}
def op(i, kind, base, tools): return {"id": i, "op": kind, "base": base, "tools": tools}
PLATE = box("plate", [40, 24, 5], [-20, -12, 0])

V = {}
# shared full side face, both tools through the plate
V["v02_cut_shared_face"] = [PLATE, rect("a", -10, -5, -5, 5), rect("b", -5, -5, 0, 5), op("part", "cut", "plate", ["a", "b"])]
# shared face partially
V["v03_cut_partial_face"] = [PLATE, rect("a", -10, -5, -5, 5), rect("b", -5, 0, 0, 8), op("part", "cut", "plate", ["a", "b"])]
# corner touch (one shared vertical edge)
V["v04_cut_corner_touch"] = [PLATE, rect("a", -10, -5, -5, 5), rect("b", -5, 5, 0, 9), op("part", "cut", "plate", ["a", "b"])]
# overlapping tools with coplanar side faces
V["v05_cut_overlap_coplanar"] = [PLATE, rect("a", -10, -6, -5, 6), rect("b", -7, -6, -2, 6), op("part", "cut", "plate", ["a", "b"])]
# slanted strokes sharing their bottom edge (the repro shape, but V-shaped)
V["v06_cut_v_strokes"] = [PLATE, poly("a", [(-2, -6), (0, -6), (-6, 6), (-8, 6)]), poly("b", [(-2, -6), (0, -6), (6, 6), (4, 6)]), op("part", "cut", "plate", ["a", "b"])]
# fuse of two prisms sharing a partial face
V["v07_fuse_partial_face"] = [rect("a", -10, -5, -5, 5), rect("b", -5, 0, 0, 8), op("part", "fuse", "a", ["b"])]
# fuse of the repro strokes
V["v08_fuse_repro_strokes"] = [poly("a", [(-8.2, -6), (-5.8, -6), (-6.2, 6), (-8.6, 6)]), poly("b", [(-8.2, -6), (-5.8, -6), (-5.4, 6), (-7.8, 6)]), op("part", "fuse", "a", ["b"])]
# raised letter T on a plate: strokes sit on the plate top and touch each other
V["v09_fuse_letter_T"] = [PLATE, rect("h", -6, 4, 6, 6, 5, 2), rect("v", -1, -6, 1, 4, 5, 2), op("part", "fuse", "plate", ["h", "v"])]
# rib touching a wall: wall and rib both on the plate, rib ends on the wall face
V["v10_fuse_rib_wall"] = [PLATE, rect("wall", -20, 8, 20, 12, 5, 10), poly("rib", [(-1, -10), (1, -10), (1, 8), (-1, 8)], 5, 6), op("part", "fuse", "plate", ["wall", "rib"])]
# sequential cuts of the repro strokes
V["v11_cut_sequential_repro"] = [PLATE, poly("a", [(-8.2, -6), (-5.8, -6), (-6.2, 6), (-8.6, 6)]), poly("b", [(-8.2, -6), (-5.8, -6), (-5.4, 6), (-7.8, 6)]), op("p1", "cut", "plate", ["a"]), op("part", "cut", "p1", ["b"])]
# letter A strokes engraved halfway, sharing apex edge and crossbar touching
V["v12_cut_letter_A_pocket"] = [PLATE, poly("l", [(-6, -6), (-4, -6), (1, 6), (-1, 6)], 2, 3), poly("r", [(4, -6), (6, -6), (1, 6), (-1, 6)], 2, 3), rect("bar", -4, -1, 4, 1, 2, 3), op("part", "cut", "plate", ["l", "r", "bar"])]
# corner touch fuse of two prisms (two solids sharing an edge)
V["v13_fuse_corner_touch"] = [rect("a", -10, -5, -5, 5), rect("b", -5, 5, 0, 9), op("part", "fuse", "a", ["b"])]
# tool whose top is coplanar with plate top and side coplanar with plate side (notch at edge) + second notch sharing face
V["v14_cut_edge_notches"] = [PLATE, poly("a", [(-20, -12), (-15, -12), (-14, -6), (-20, -6)]), poly("b", [(-15, -12), (-10, -12), (-10, -6), (-14, -6)]), op("part", "cut", "plate", ["a", "b"])]
# --- second batch ---
def cyl(i, r, h, at): return {"id": i, "op": "cylinder", "radius": r, "height": h, "at": at}
REPRO_A = [(-8.2, -6), (-5.8, -6), (-6.2, 6), (-8.6, 6)]
REPRO_B = [(-8.2, -6), (-5.8, -6), (-5.4, 6), (-7.8, 6)]
# tool order swapped
V["v15_cut_repro_swapped"] = [PLATE, poly("a", REPRO_A), poly("b", REPRO_B), op("part", "cut", "plate", ["b", "a"])]
# corner touch between two tilted parallelograms: four different side planes meet at one edge
V["v16_fuse_tip_touch"] = [poly("a", [(0, 0), (-10, 3), (-10, -2)]), poly("b", [(0, 0), (8, -4), (9, 5)]), op("part", "fuse", "a", ["b"])]
V["v17_cut_tip_touch"] = [PLATE, poly("a", [(0, 0), (-10, 3), (-10, -2)]), poly("b", [(0, 0), (8, -4), (9, 5)]), op("part", "cut", "plate", ["a", "b"])]
# obtuse tips: the empty wedges are thinner than the solid ones
V["v18_fuse_obtuse_tips"] = [poly("a", [(0, 0), (-3, 10), (-12, 0), (-3, -10)]), poly("b", [(0, 0), (3, -10), (12, 0), (3, 10)]), op("part", "fuse", "a", ["b"])]
V["v19_cut_obtuse_tips"] = [box("plate", [40, 24, 5], [-20, -12, 0]), poly("a", [(0, 0), (-3, 10), (-12, 0), (-3, -10)]), poly("b", [(0, 0), (3, -10), (12, 0), (3, 10)]), op("part", "cut", "plate", ["a", "b"])]
# shared edge over part of its length only (different heights)
V["v20_fuse_corner_heights"] = [rect("a", -10, -5, -5, 5, 0, 5), rect("b", -5, 5, 0, 9, 3, 5), op("part", "fuse", "a", ["b"])]
V["v21_cut_corner_depths"] = [box("plate", [40, 24, 10], [-20, -12, 0]), rect("a", -10, -5, -5, 5, 0, 6), rect("b", -5, 5, 0, 9, 3, 7), op("part", "cut", "plate", ["a", "b"])]
# touching at one point only
V["v22_fuse_point_touch"] = [box("a", [5, 5, 5], [0, 0, 0]), box("b", [5, 5, 5], [5, 5, 5]), op("part", "fuse", "a", ["b"])]
V["v23_cut_point_touch"] = [box("p", [30, 30, 30], [-10, -10, -10]), box("a", [5, 5, 5], [0, 0, 0]), box("b", [5, 5, 5], [5, 5, 5]), op("part", "cut", "p", ["a", "b"])]
# checkerboard: four corner touches round one square
V["v24_fuse_checkerboard"] = [rect("a", 0, 0, 5, 5), rect("b", 5, 5, 10, 10), rect("c", 10, 0, 15, 5), rect("d", 5, -5, 10, 0), op("part", "fuse", "a", ["b", "c", "d"])]
V["v25_cut_checkerboard"] = [PLATE, rect("a", -5, -5, 0, 0), rect("b", 0, 0, 5, 5), rect("c", 5, -5, 10, 0), rect("d", 0, -10, 5, -5), op("part", "cut", "plate", ["a", "b", "c", "d"])]
# very shallow fan of three strokes from one shared edge
V["v26_cut_shallow_fan"] = [PLATE, poly("a", [(-1, -6), (1, -6), (0.8, 6), (-1.2, 6)]), poly("b", [(-1, -6), (1, -6), (1.05, 6), (-0.95, 6)]), poly("c", [(-1, -6), (1, -6), (1.6, 6), (-0.4, 6)]), op("part", "cut", "plate", ["a", "b", "c"])]
V["v27_fuse_shallow_fan"] = V["v26_cut_shallow_fan"][1:4] + [op("part", "fuse", "a", ["b", "c"])]
# strokes sharing one edge line only at the apex, blind pockets
V["v28_cut_letter_V_pocket"] = [PLATE, poly("l", [(-1, -6), (1, -6), (-5, 6), (-7, 6)], 3, 2), poly("r", [(-1, -6), (1, -6), (7, 6), (5, 6)], 3, 2), op("part", "cut", "plate", ["l", "r"])]
# boxes stacked with their edges touching along x (horizontal shared edge)
V["v29_fuse_stair_edge"] = [box("a", [10, 5, 5], [0, 0, 0]), box("b", [10, 5, 5], [0, 5, 5]), op("part", "fuse", "a", ["b"])]
V["v30_fuse_stair_edge_partial"] = [box("a", [10, 5, 5], [0, 0, 0]), box("b", [10, 5, 5], [4, 5, 5]), op("part", "fuse", "a", ["b"])]
# tool corner on an outer edge of the plate and on an outer face
V["v31_cut_tip_on_side"] = [PLATE, poly("a", [(20, 0), (10, 5), (10, -5)]), op("part", "cut", "plate", ["a"])]
V["v32_cut_corner_on_corner"] = [PLATE, poly("a", [(20, 12), (10, 8), (14, 2)]), op("part", "cut", "plate", ["a"])]
# base cut by the cylinder whose wall edge touches a box corner
V["v33_cut_hole_corner"] = [PLATE, cyl("a", 5, 5, [-5, 0, 0]), rect("b", 0, 0, 6, 6), op("part", "cut", "plate", ["a", "b"])]
V["v34_common_corner_overlap"] = [poly("a", REPRO_A), poly("b", REPRO_B), op("part", "common", "a", ["b"])]
# overlapping strokes sharing a tilted edge plane pair at 45 degrees off the axes
V["v35_cut_repro_rotated"] = [PLATE] + [poly(i, [(0.6 * x - 0.8 * y, 0.8 * x + 0.6 * y) for x, y in pts]) for i, pts in (("a", REPRO_A), ("b", REPRO_B))] + [op("part", "cut", "plate", ["a", "b"])]
V["v36_fuse_partial_both"] = [box("a", [10, 10, 10], [0, 0, 0]), box("b", [10, 10, 10], [10, 4, 3]), op("part", "fuse", "a", ["b"])]
# --- third batch: other solids, sequences and orientations ---
def obox(i, size, at): return box(i, size, at)
def yprism(i, pts, y0, h): return {"id": i, "op": "prism", "polygon": [[x, y0, z] for x, z in pts], "vector": [0, h, 0]}
# strokes engraved into a side face, swept along y
V["v37_cut_strokes_along_y"] = [box("plate", [40, 24, 20], [-20, -12, -10])] + [yprism(i, pts, -12, 4) for i, pts in (("a", REPRO_A), ("b", REPRO_B))] + [op("part", "cut", "plate", ["a", "b"])]
# corner-touching blind pockets of different depth
V["v38_cut_corner_pockets"] = [PLATE, rect("a", -10, -5, -5, 5, 3, 2), rect("b", -5, 5, 0, 9, 1, 4), op("part", "cut", "plate", ["a", "b"])]
# corner-touching bosses on a plate
V["v39_fuse_corner_bosses"] = [PLATE, rect("a", -10, -5, -5, 5, 5, 3), rect("b", -5, 5, 0, 9, 5, 4), op("part", "fuse", "plate", ["a", "b"])]
# a sequence: two corner bosses fused first, then the pair used as a tool and as a base
V["v40_cut_with_two_solid_tool"] = [PLATE, rect("a", -10, -5, -5, 5), rect("b", -5, 5, 0, 9), op("t", "fuse", "a", ["b"]), op("part", "cut", "plate", ["t"])]
V["v41_bridge_two_solids"] = [rect("a", -10, -5, -5, 5), rect("b", -5, 5, 0, 9), op("t", "fuse", "a", ["b"]), rect("c", -7, 3, -3, 7), op("part", "fuse", "t", ["c"])]
# common of a plate with two corner-touching solids
V["v42_common_corner_pair"] = [box("plate", [40, 24, 3], [-20, -12, 1]), rect("a", -10, -5, -5, 5), rect("b", -5, 5, 0, 9), op("t", "fuse", "a", ["b"]), op("part", "common", "plate", ["t"])]
# half cylinder sectors: wall r=5 with a sector inside and one outside that touch at one edge
V["v43_fuse_cyl_in_out"] = [cyl("c1", 5, 5, [0, 0, 0]), rect("q1", 0, 0, 9, 9), op("a", "common", "c1", ["q1"]), rect("q2", -9, 0, 0, 9), cyl("c2", 5, 5, [0, 0, 0]), op("b", "cut", "q2", ["c2"]), op("part", "fuse", "a", ["b"])]
# cylinder cut whose rim touches the corner of a square pocket, other quadrant
V["v44_cut_cyl_tip_touch"] = [PLATE, cyl("a", 5, 5, [-5, 0, 0]), poly("b", [(0, 0), (6, -3), (6, 3)]), op("part", "cut", "plate", ["a", "b"])]
V["v45_fuse_cyl_tip_touch"] = [cyl("a", 5, 5, [-5, 0, 0]), poly("b", [(0, 0), (6, -3), (6, 3)]), op("part", "fuse", "a", ["b"])]
# shared edge with a barely open wedge: half a degree and a twentieth of a degree
V["v46_cut_half_degree"] = [PLATE, poly("a", [(-1, -6), (1, -6), (1, 6), (-1, 6)]), poly("b", [(-1, -6), (1, -6), (1.1, 6), (-0.9, 6)]), op("part", "cut", "plate", ["a", "b"])]
V["v47_cut_twentieth_degree"] = [PLATE, poly("a", [(-1, -6), (1, -6), (1, 6), (-1, 6)]), poly("b", [(-1, -6), (1, -6), (1.01, 6), (-0.99, 6)]), op("part", "cut", "plate", ["a", "b"])]
V["v48_cut_five_thousandth_degree"] = [PLATE, poly("a", [(-1, -6), (1, -6), (1, 6), (-1, 6)]), poly("b", [(-1, -6), (1, -6), (1.001, 6), (-0.999, 6)]), op("part", "cut", "plate", ["a", "b"])]
# star of six blades from one shared axis edge
import math as _m
V["v49_fuse_star_axis"] = [poly("t%d" % k, [(0, 0), (10 * _m.cos(k * _m.pi / 3 - 0.2), 10 * _m.sin(k * _m.pi / 3 - 0.2)), (10 * _m.cos(k * _m.pi / 3 + 0.2), 10 * _m.sin(k * _m.pi / 3 + 0.2))]) for k in range(6)] + [op("part", "fuse", "t0", ["t%d" % k for k in range(1, 6)])]
V["v50_cut_star_axis"] = [PLATE] + V["v49_fuse_star_axis"][:6] + [op("part", "cut", "plate", ["t%d" % k for k in range(6)])]
# large and far from the origin
V["v51_cut_repro_far"] = [box("plate", [40, 24, 5], [980, 1988, 0])] + [poly(i, [(x + 1000, y + 2000) for x, y in pts]) for i, pts in (("a", REPRO_A), ("b", REPRO_B))] + [op("part", "cut", "plate", ["a", "b"])]
V["v52_cut_repro_small"] = [box("plate", [0.4, 0.24, 0.05], [-0.2, -0.12, 0])] + [poly(i, [(x / 100, y / 100) for x, y in pts], 0, 0.05) for i, pts in (("a", REPRO_A), ("b", REPRO_B))] + [op("part", "cut", "plate", ["a", "b"])]
V["v53_cut_repro_large"] = [box("plate", [4000, 2400, 500], [-2000, -1200, 0])] + [poly(i, [(x * 100, y * 100) for x, y in pts], 0, 500) for i, pts in (("a", REPRO_A), ("b", REPRO_B))] + [op("part", "cut", "plate", ["a", "b"])]
# pocket corner meets a hole through the same plate along a slanted wall
V["v54_cut_slanted_shared_edge"] = [box("plate", [40, 24, 20], [-20, -12, 0]), {"id": "a", "op": "prism", "polygon": [[-8, -5, 0], [0, -5, 0], [0, 0, 0], [-8, 0, 0]], "vector": [3, 0, 20]}, {"id": "b", "op": "prism", "polygon": [[0, 0, 0], [8, 0, 0], [8, 5, 0], [0, 5, 0]], "vector": [3, 0, 20]}, op("part", "cut", "plate", ["a", "b"])]
# common of two prisms sharing a partial face (touching only -> empty or refused is fine); skip
for name, ops in V.items():
    with open(os.path.join(HERE, name + ".json"), "w") as f:
        json.dump({"ops": ops, "result": "part"}, f, indent=1)
print(len(V), "variants")
