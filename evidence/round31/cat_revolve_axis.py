"""Round 31 category F: revolves whose profile meets or crosses the axis."""
from gen_lib import add, revolve, near


def build():
    C = 'revolve_axis'

    # 1. rectangle crossing the axis, full turn (spec refusal)
    add('r01_rect_profile_crosses_axis_full', C,
        'Full revolve of a rectangle whose profile crosses the axis by 2 mm',
        'Every corner must stay on one side of the axis; crossing is a named BAD_INPUT.',
        'Named BAD_INPUT refusal (documented contract).',
        [revolve('part', [[-2, 0, 0], [10, 0, 0], [10, 0, 8], [-2, 0,8]])])

    # 2. arc side crossing the axis (spec refusal)
    poly2 = [[10, 0, 0], [14, 0, 0], [14, 0, 12], [10, 0, 12],
             {'arc_through': [-1, 0, 6]}]
    add('r02_arc_side_crosses_axis', C,
        'Revolve whose arc side bulges 1 mm past the axis',
        'The arc crosses the axis even though its corners stay on one side.',
        'Named BAD_INPUT refusal (documented contract).',
        [revolve('part', poly2)])

    # 3. stepped profile touching the axis
    poly3 = [[0, 0, 0], [14, 0, 0], [14, 0, 4], [8, 0, 8], [8, 0, 16], [0, 0, 16]]
    add('r03_stepped_profile_touches_axis', C,
        'Full revolve of a stepped profile with one edge on the axis',
        'Profile on the axis makes a solid stepped shaft of cylinder and cone bands.',
        'Stepped solid of revolution; exact match to FreeCAD.',
        [revolve('part', poly3)])

    # 4. triangle touching the axis
    add('r04_triangle_touches_axis_cone', C,
        'Full revolve of a right triangle with two corners on the axis',
        'Triangle (0,0), (10,0), (0,10) revolved makes an exact cone.',
        'Exact cone r=10 h=10; matches FreeCAD.',
        [revolve('part', [[0, 0, 0], [10, 0, 0], [0, 0, 10]])])

    # 5. partial 90-degree revolve crossing the axis (spec refusal)
    add('r05_rect_crosses_axis_partial_90', C,
        '90-degree revolve of a rectangle crossing the axis by 1 mm',
        'The one-side-of-axis rule applies to partial turns too.',
        'Named BAD_INPUT refusal (documented contract).',
        [revolve('part', [[-1, 0, 0], [8, 0, 0], [8, 0, 6], [-1, 0, 6]], angle=90)])

    # 6. partial 90-degree revolve touching the axis
    add('r06_rect_touches_axis_partial_90', C,
        '90-degree revolve of a rectangle with one edge on the axis',
        'Quarter cylinder with two planar sector end faces and a planar bottom.',
        'Quarter cylinder; exact match to FreeCAD.',
        [revolve('part', [[0, 0, 0], [10, 0, 0], [10, 0, 6], [0, 0, 6]], angle=90)])

    # 7. circular profile centred on the axis (crosses both sides)
    lens = [[6, 0, 8], {'arc_through': [0, 0, 2]}, [-6, 0, 8], {'arc_through': [0, 0, 14]}]
    add('r07_circle_profile_crosses_axis', C,
        'Full revolve of a circular profile centred on the axis',
        'Both extreme corners are 6 mm past the axis; must be BAD_INPUT.',
        'Named BAD_INPUT refusal (documented contract).',
        [revolve('part', lens)])

    # 8. torus from an offset circle
    circ = [[19, 0, 10], {'arc_through': [15, 0, 14]}, [11, 0, 10],
            {'arc_through': [15, 0, 6]}]
    add('r08_circle_profile_makes_torus', C,
        'Full revolve of a circle centred 15 mm from the axis',
        'Torus with R=15, r=4 centred at z=10; exact torus surface.',
        'Exact torus; matches FreeCAD.',
        [revolve('part', circ)])

    # 9. sphere from a circle touching the axis
    ball = [[8, 0, 4], {'arc_through': [4, 0, 8]}, [0, 0, 4], {'arc_through': [4, 0, 0]}]
    add('r09_circle_touching_axis_sphere', C,
        'Full revolve of a circle that touches the axis at one corner',
        'A circle radius 4 centred 4 mm from the axis makes an exact sphere r=4.',
        'Exact sphere; matches FreeCAD.',
        [revolve('part', ball)])

    # 10. partial ring, 270 degrees
    ring = [[10, 0, 0], [16, 0, 0], [16, 0, 6], [10, 0, 6]]
    add('r10_ring_partial_270', C,
        '270-degree revolve of an offset rectangular ring profile',
        'Partial torus-like ring with two planar sector end faces.',
        'Three-quarter annular ring; exact match to FreeCAD.',
        [revolve('part', ring, angle=270)])

    # 11. multi-band profile with a torus bump
    multi = [[0, 0, 0], [12, 0, 0], [12, 0, 5], {'arc_through': [15, 0, 8]},
             [12, 0, 11], [12, 0, 16], [0, 0, 16]]
    add('r11_multiband_profile_with_torus_bump', C,
        'Full revolve of an axis-touching profile with an arc bulge (torus band)',
        'Plane, cylinder, torus and plane bands in one solid of revolution.',
        'Grooved solid of revolution; exact match to FreeCAD.',
        [revolve('part', multi)])

    # 12. oblique axis through the origin
    s2 = 2 ** 0.5
    ob = [[5 / s2, -5 / s2, 0], [12 / s2, -12 / s2, 0],
          [(10 + 12) / s2, (10 - 12) / s2, 0], [(10 + 5) / s2, (10 - 5) / s2, 0]]
    add('r12_revolve_oblique_axis', C,
        'Full revolve of a planar profile about the oblique axis [1, 1, 0]',
        'Axis through the origin along [1,1,0]; the profile plane XY contains the axis.',
        'Oblique thick-walled tube; exact match to FreeCAD.',
        [revolve('part', ob, at=[0, 0, 0], dir=[1, 1, 0])])
