"""Round 31 category C: offset/thicken of curved faces (shells of curved solids)."""
from gen_lib import (add, box, cyl, cone, sphere, torus, prism, revolve, loft,
                     sweep, cut, shell, near, face, circle_sec, circle2d)


def knob_profile():
    # bottom disk r=16, cylindrical band z 0..8, quarter-torus shoulder to r=6,
    # flat top disk z=18; arc centre (6, 8) radius 10.
    return [[0, 0, 0], [16, 0, 0], [16, 0, 8],
            {'arc_through': [13.0710678, 0, 15.0710678]}, [6, 0, 18], [0, 0, 18]]


def build():
    C = 'offset_curved'

    # 1. cylinder open top
    add('o01_cylinder_shell_open_top', C,
        'Shell of a cylinder, open top',
        'Inward offset of the lateral cylindrical face with the top removed.',
        'Exact cylindrical cup; matches FreeCAD.',
        [cyl('body', 20, 30), shell('part', 'body', 3, [near(0, 0, 30)])])

    # 2. cylinder open both ends
    add('o02_cylinder_shell_both_open', C,
        'Shell of a cylinder, both ends open',
        'Tube with a wall offset inward from the curved face and two annular rims.',
        'Exact cylindrical tube; matches FreeCAD.',
        [cyl('body', 18, 40), shell('part', 'body', 2.5, [near(0, 0, 0), near(0, 0, 40)])])

    # 3. thick cylinder wall
    add('o03_cylinder_shell_thick_wall', C,
        'Shell of a short thick-walled cylinder',
        'Wall 12 mm on a radius-30 cylinder: large inward offset of a curved face.',
        'Exact thick-walled cup; matches FreeCAD.',
        [cyl('body', 30, 20), shell('part', 'body', 12, [near(0, 0, 20)])])

    # 4. cone open top
    add('o04_cone_shell_open_top', C,
        'Shell of a truncated cone, open at the small top',
        'Offset of a conical lateral face; both radii shrink by t/sin(half angle).',
        'Exact conical cup; matches FreeCAD.',
        [cone('body', 25, 10, 35), shell('part', 'body', 2, [near(0, 0, 35)])])

    # 5. cone open both ends
    add('o05_cone_shell_both_open', C,
        'Shell of a truncated cone, both ends open',
        'Conical tube with two annular rims; offset of the cone and both circular edges.',
        'Exact conical tube; matches FreeCAD.',
        [cone('body', 25, 10, 35), shell('part', 'body', 1.5, [near(0, 0, 0), near(0, 0, 35)])])

    # 6. revolved knob with torus shoulder, open bottom
    add('o06_revolve_knob_shell_bottom_open', C,
        'Shell of a revolved knob with a torus shoulder, open bottom',
        'Revolved solid of cylinder and torus bands; inward offset from the bottom face.',
        'Hollow knob with an offset torus shoulder; matches FreeCAD.',
        [revolve('body', knob_profile()), shell('part', 'body', 2, [near(8, 0, 0)])])

    # 7. revolved vase with cone and cylinder bands, open top
    prof = [[0, 0, 0], [22, 0, 0], [22, 0, 4], [18, 0, 6], [13, 0, 22], [0, 0, 22]]
    add('o07_revolve_vase_shell_top_open', C,
        'Shell of a revolved vase with cylinder and cone bands, open top',
        'Coaxial plane, cylinder and cone faces offset inward from the top disk.',
        'Hollow vase; exact match to FreeCAD.',
        [revolve('body', prof), shell('part', 'body', 2, [near(6, 0, 22)])])

    # 8. hemisphere with flat face shelled
    add('o08_hemisphere_shell_flat_open', C,
        'Shell of a hemisphere, open at the flat face',
        'Inward offset of a trimmed spherical face.',
        'Hollow hemispherical bowl; matches FreeCAD or refuses a free-form offset by name.',
        [sphere('ball', 15), box('cutbox', 60, 60, 20, -30, -30, 0),
         cut('body', 'ball', ['cutbox']),
         shell('part', 'body', 2, [near(0, 0, 0)])])

    # 9. swept quarter-arc rod shelled at one end
    prof_c = circle2d(5)
    path_q = [[0, 0, 0], {'arc_through': [3.5147186, 0, 8.4852814]}, [12, 0, 12]]
    add('o09_swept_arc_rod_shell_end_open', C,
        'Shell of a round rod swept along a quarter arc, open at one end',
        'Offset of a torus piece and its planar end cap; free-form pipe wall.',
        'Hollow curved pipe; matches FreeCAD or refuses a free-form offset by name.',
        [sweep('body', prof_c, path_q), shell('part', 'body', 1.5, [near(0, 0, 0)])])

    # 10. revolved bowl with cylinder, torus shoulder and cone bands, open top
    bowl = [[0, 0, 0], [18, 0, 0], [18, 0, 6],
            {'arc_through': [16.2426407, 0, 10.2426407]}, [12, 0, 12],
            [20, 0, 30], [0, 0, 30]]
    add('o10_revolve_rounded_shoulder_shell_top_open', C,
        'Shell of a revolved bowl with cylinder, torus-shoulder and cone bands, open top',
        'Three curved bands (cylinder, quarter torus, cone) offset inward from the top disk.',
        'Hollow flared bowl; exact match to FreeCAD.',
        [revolve('body', bowl), shell('part', 'body', 2, [near(0, 0, 30)])])

    # 11. smooth B-spline loft shelled
    add('o11_smooth_loft_shell_bottom_open', C,
        'Shell of a smooth three-circle B-spline loft, open bottom',
        'A B-spline lateral face offset inward: the general free-form offset case.',
        'Hollow B-spline vessel; matches FreeCAD or refuses a free-form offset by name.',
        [loft('body', [circle_sec(0, 0, 0, 20), circle_sec(2, 0, 15, 26),
                       circle_sec(0, 0, 30, 18)], ruled=False),
         shell('part', 'body', 2, [near(0, 0, 0)])])

    # 12. stadium prism shelled
    k = 7.0710678
    stadium = [[-20, -10, 0], [20, -10, 0], {'arc_through': [20 + k, -k, 0]},
               [30, 0, 0], {'arc_through': [20 + k, k, 0]}, [20, 10, 0],
               [-20, 10, 0], {'arc_through': [-20 - k, k, 0]}, [-30, 0, 0],
               {'arc_through': [-20 - k, -k, 0]}]
    add('o12_stadium_prism_shell_top_open', C,
        'Shell of a stadium-outline prism, open top',
        'Offset of two semicircular end faces and two planar straights.',
        'Stadium tray; exact match to FreeCAD.',
        [prism('body', stadium, [0, 0, 16]),
         shell('part', 'body', 2, [near(0, 0, 16)])])

    # 13. spherical zone (band between two parallel cuts) shelled at top disk
    add('o13_sphere_zone_shell_top_open', C,
        'Shell of a sphere zone (band cut by two parallel planes), open at the top disk',
        'Offset of a trimmed spherical face between two planar disks; top disk opened.',
        'Hollow spherical band; matches FreeCAD or refuses a free-form offset by name.',
        [sphere('ball', 15),
         box('cut_top', 60, 60, 30, -30, -30, 6),
         box('cut_bot', 60, 60, 30, -30, -30, -36),
         cut('body', 'ball', ['cut_top', 'cut_bot']),
         shell('part', 'body', 2, [near(0, 0, 6)])])

    # 14. revolved knob open at the flat top
    add('o14_revolve_knob_shell_top_open', C,
        'Shell of a revolved torus-shouldered knob, open at the flat top',
        'Same revolved solid as o06 but opened at the top disk: the torus band offsets the other way.',
        'Hollow knob open at the top; matches FreeCAD.',
        [revolve('body', knob_profile()), shell('part', 'body', 2, [near(0, 0, 18)])])
