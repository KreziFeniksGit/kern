"""Build the minimal round-31 repro recipes from the suite recipes.

Run from the repository root:  python evidence/round31/repros/make_repros.py
Suite recipes that already are the minimal repro are copied; a few smaller
hand-written recipes are added for the bugs that were minimized by probing.
"""
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
RECIPES = os.path.join(HERE, '..', 'recipes')


def write(name, obj):
    with open(os.path.join(HERE, name), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(obj, f, indent=1)
        f.write('\n')


def copy(name, source):
    with open(os.path.join(RECIPES, source), encoding='utf-8') as f:
        obj = json.load(f)
    write(name, obj)


# A. Wrong result: shelled stadium prism whose rounded chart crosses itself in
# the mesher (the suite row o12, plus a smaller variant).
copy('r01_o12_stadium_shell_mesh.json', 'o12_stadium_prism_shell_top_open.json')
L, r, h, t, d = 8.0, 5.0, 10.0, 1.0, 3.5355339
poly = [[-L, -r, 0], [L, -r, 0], {'arc_through': [L + d, -d, 0]}, [L + r, 0, 0],
        {'arc_through': [L + d, d, 0]}, [L, r, 0], [-L, r, 0],
        {'arc_through': [-L - d, d, 0]}, [-L - r, 0, 0],
        {'arc_through': [-L - d, -d, 0]}]
write('r01b_o12_min_stadium_shell.json', {
    'ops': [
        {'id': 'body', 'op': 'prism', 'polygon': poly, 'vector': [0, 0, h]},
        {'id': 'part', 'op': 'shell', 'base': 'body', 'thickness': t,
         'open_faces': [{'near': [0, 0, h]}]},
    ],
    'result': 'part',
})

# B. Bad diagnostic / unexpected refusal: a fillet followed by a chamfer on the
# top edges creates a tangent plane/cone seam inside the solid; a fuse with a
# completely disjoint box is refused and the message blames a feature.
tool_ops = [
    {'id': 'b', 'op': 'box', 'size': [10, 10, 12]},
    {'id': 'bf', 'op': 'fillet', 'base': 'b', 'radius': 2,
     'edges': [{'near': [0, 0, 6.0]}, {'near': [10, 0, 6.0]},
               {'near': [10, 10, 6.0]}, {'near': [0, 10, 6.0]}]},
    {'id': 'bc', 'op': 'chamfer', 'base': 'bf', 'distance': 1.0,
     'edges': [{'near': [5, 0, 12]}, {'near': [5, 10, 12]},
               {'near': [0, 5, 12]}, {'near': [10, 5, 12]}]},
]
far = {'id': 't', 'op': 'box', 'size': [4, 4, 4], 'at': [100, 0, 0]}
write('r02_tangent_seam_fuse_far_box.json', {
    'ops': tool_ops + [far, {'id': 'part', 'op': 'fuse', 'base': 'bc', 'tools': ['t']}],
    'result': 'part',
})
write('r02b_tangent_seam_cut_far_box.json', {
    'ops': tool_ops + [far, {'id': 'part', 'op': 'cut', 'base': 'bc', 'tools': ['t']}],
    'result': 'part',
})

# The suite rows sharing this root cause.
copy('r03_p13_polar_boss_fuse.json', 'p13_polar_filleted_chamfered_boss_fuse.json')
copy('r04_i13_imported_block_hole.json', 'i13_fillet_chamfer_block_hole.json')
copy('r05_i08_vase_fuse_cyl.json', 'i08_bspline_revolve_vase_fuse_cyl.json')

# C. Unexpected refusals.
copy('r06_o06_knob_shell.json', 'o06_revolve_knob_shell_bottom_open.json')
copy('r07_r09_circle_touching_axis.json', 'r09_circle_touching_axis_sphere.json')
copy('r08_i05_bspline_loft_import.json', 'i05_bspline_loft_5ell_cut_cylinder.json')
copy('r09_s02_fillet_rim_shell_bottom.json', 's02_fillet_top_rim_shell_bottom_open.json')
copy('r10_s05_shell_two_open.json', 's05_fillet_vertical_shell_two_open.json')
copy('r11_s11_fillet_bottom_shell_top.json', 's11_fillet_vertical_and_bottom_shell_top.json')
copy('r12_o08_hemisphere_shell.json', 'o08_hemisphere_shell_flat_open.json')
copy('r13_o09_swept_rod_shell.json', 'o09_swept_arc_rod_shell_end_open.json')
copy('r14_o10_revolve_shoulder_shell.json', 'o10_revolve_rounded_shoulder_shell_top_open.json')
copy('r15_o11_smooth_loft_shell.json', 'o11_smooth_loft_shell_bottom_open.json')
copy('r16_o13_sphere_zone_shell.json', 'o13_sphere_zone_shell_top_open.json')

# D. Bad diagnostic: fuse refusals using cut wording.
copy('r17_i10_fuse_cut_wording.json', 'i10_trimmed_cone_oblique_fuse_box.json')
copy('r18_i11_fuse_cut_wording.json', 'i11_trimmed_sphere_and_torus_fuse.json')

# Reference artifacts kept for checking (not kernel bugs).
copy('x01_l04_fc_reindex.json', 'l04_rectangles_rotated_smooth.json')
print('wrote repro recipes')
