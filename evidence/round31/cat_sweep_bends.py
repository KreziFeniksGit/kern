"""Round 31 category E: sweeps with tight bends."""
from gen_lib import add, sweep, circle2d


def build():
    C = 'sweep_bends'

    sq4 = [[-4, -4, 0], [4, -4, 0], [4, 4, 0], [-4, 4, 0]]
    add('w01_square_mitre_90_tight', C,
        'Square profile swept round a tight 90-degree mitre with 12 mm legs',
        'Legs only 1.5 profile widths long; mitre planes come close to the end caps.',
        'Mitred square elbow; exact match to FreeCAD.',
        [sweep('part', sq4, [[0, 0, 0], [0, 0, 12], [12, 0, 12]])])

    rect = [[-3, -2, 0], [3, -2, 0], [3, 2, 0], [-3, 2, 0]]
    add('w02_rect_mitre_two_bends_short_run', C,
        'Rectangular profile swept through two 90-degree bends with a short middle run',
        'Two mitres share a 7 mm middle run for a 6 x 4 profile.',
        'Double mitred crank; exact match to FreeCAD.',
        [sweep('part', rect, [[0, 0, 0], [0, 0, 9], [7, 0, 9], [7, 0, 18]])])

    sq25 = [[-2.5, -2.5, 0], [2.5, -2.5, 0], [2.5, 2.5, 0], [-2.5, 2.5, 0]]
    add('w03_polygon_two_out_of_plane_bends', C,
        'Square profile swept through two out-of-plane 90-degree bends',
        '3D mitre planes at two perpendicular turns; every face must stay planar.',
        '3D mitred crank; exact match to FreeCAD.',
        [sweep('part', sq25, [[0, 0, 0], [0, 0, 12], [10, 0, 12], [10, 10, 12]])])

    add('w04_round_mitre_90_tight', C,
        'Round profile swept round a 90-degree mitred elbow with 10 mm legs',
        'Round tube elbow: mitre cuts are ellipses on the two cylinders.',
        'Mitred round elbow; exact match to FreeCAD.',
        [sweep('part', circle2d(4), [[0, 0, 0], [0, 0, 10], [10, 0, 10]])])

    k = 4.5 - 4.5 / 2 ** 0.5
    add('w05_round_tight_arc_radius', C,
        'Round profile r=4 swept along a quarter arc of radius 4.5',
        'Arc radius only 0.5 mm larger than the tube: inner torus radius 0.5.',
        'Tight torus quarter bend; exact match to FreeCAD.',
        [sweep('part', circle2d(4),
               [[0, 0, 0], {'arc_through': [k, 0, 4.5 / 2 ** 0.5]}, [4.5, 0, 4.5]])])

    add('w06_round_tight_s_bend', C,
        'Round profile r=3 swept along a tight S-bend of two tangent R=5 arcs',
        'Two opposite tangent arcs; the tube touches itself across the shared tangent point.',
        'S-shaped rod; exact match to FreeCAD.',
        [sweep('part', circle2d(3),
               [[0, 0, 0], {'arc_through': [1.4644661, 0, 3.5355339]}, [5, 0, 5],
                {'arc_through': [8.5355339, 0, 6.4644661]}, [10, 0, 10]])])

    k2 = 3.5 - 3.5 / 2 ** 0.5
    add('w07_round_arc_radius_smaller_than_profile', C,
        'Round profile r=4 swept along a quarter arc of radius 3.5',
        'Arc radius is smaller than the profile radius; must be a named BAD_INPUT.',
        'Named BAD_INPUT refusal (documented contract).',
        [sweep('part', circle2d(4),
               [[0, 0, 0], {'arc_through': [k2, 0, 3.5 / 2 ** 0.5]}, [3.5, 0, 3.5]])])

    add('w08_round_non_tangent_arc', C,
        'Round profile swept from a straight run into a non-tangent arc',
        'Join between the straight run and the arc is not tangent; must be NOT_IMPLEMENTED.',
        'Named NOT_IMPLEMENTED refusal (documented contract).',
        [sweep('part', circle2d(2),
               [[0, 0, 0], [0, 0, 10], {'arc_through': [4, 0, 11]}, [8, 0, 10]])])

    add('w09_hollow_round_mitre_elbow', C,
        'Hollow round tube (r=6, bore r=4) swept round a 90-degree mitred elbow',
        'Tube with a through bore bent at a sharp mitre; caps become annuli.',
        'Hollow mitred elbow; exact match to FreeCAD.',
        [sweep('part', circle2d(6), [[0, 0, 0], [0, 0, 20], [20, 0, 20]],
               holes=[circle2d(4)])])

    ring_prof = [[18, -2, 0], [22, -2, 0], [22, 2, 0], [18, 2, 0]]
    ring_path = [[20, 0, 0], {'arc_through': [0, 0, 20]}, [-20, 0, 0],
                 {'arc_through': [0, 0, -20]}, [20, 0, 0]]
    add('w10_closed_full_circle_path_ring', C,
        'Rectangular profile swept along a closed full-circle path (ring)',
        'Full-circle path revolves the planar profile about the circle axis; no end caps.',
        'Rectangular-section ring around Y; exact match to FreeCAD.',
        [sweep('part', ring_prof, ring_path)])

    add('w11_twisted_square_straight_sweep', C,
        'Square profile twisted 45 degrees along a straight sweep',
        'Twisted straight sweep: exact bilinear ruled sides and a rotated top cap.',
        'Twisted square column; matches FreeCAD.',
        [sweep('part', sq4, [[0, 0, 0], [0, 0, 30]], twist_deg=45)])

    add('w12_closed_square_mitre_loop_round', C,
        'Round profile swept round a closed square mitre loop',
        'Closed mitred ring of four cylinders with no end caps.',
        'Closed mitred tube ring; exact match to FreeCAD.',
        [sweep('part', circle2d(2),
               [[0, 0, 0], [0, 0, 20], [20, 0, 20], [20, 0, 0], [0, 0, 0]])])
