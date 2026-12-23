"""Round 31 category D: lofts between very different sections."""
from gen_lib import (add, loft, circle_sec, rect_sec, ngon_sec, rounded_rect_sec)


def build():
    C = 'loft_sections'

    # 1. square to circle, ruled
    sq = [[-15, -15, 0], [15, -15, 0], [15, 15, 0], [-15, 15, 0]]
    add('l01_square_to_circle_ruled', C,
        'Ruled loft from a square to a circle',
        'Mixed polygon/circle sections joined by B-spline lateral faces and circular arc rims.',
        'Square-to-round transition; matches FreeCAD.',
        [loft('part', [sq, circle_sec(0, 0, 25, 12)])])

    # 2. circle-square-circle smooth
    add('l02_circle_square_circle_smooth', C,
        'Smooth three-section loft: circle, square, circle',
        'Smooth B-spline loft alternating a full circle and a polygon.',
        'Bulged vase with square waist; matches FreeCAD.',
        [loft('part', [circle_sec(0, 0, 0, 18),
                       rect_sec(0, 0, 15, 12, 12),
                       circle_sec(0, 0, 35, 10)], ruled=False)])

    # 3. square to small rotated square, ruled
    top = rect_sec(0, 0, 20, 3, 3, 45)
    add('l03_square_to_rotated_square_ruled', C,
        'Ruled loft from a square to a much smaller square rotated 45 degrees',
        'Twisted ruled bands become exact bilinear B-spline faces; 5:1 size change.',
        'Twisted square pyramid frustum; matches FreeCAD.',
        [loft('part', [rect_sec(0, 0, 0, 15, 15), top])])

    # 4. three rotated rectangles smooth
    add('l04_rectangles_rotated_smooth', C,
        'Smooth loft through three offset, rotated rectangles',
        'Smooth polygon loft with rotating and shrinking rectangular sections.',
        'Smooth twisted rectangular column; matches FreeCAD.',
        [loft('part', [rect_sec(0, 0, 0, 16, 8),
                       rect_sec(0, 0, 12, 10, 14, 25),
                       rect_sec(2, -1, 28, 4, 6, -30)], ruled=False)])

    # 5. shifted circles, large shrink, smooth
    add('l05_smooth_circles_shifted_large_shrink', C,
        'Smooth loft through three shifted circles shrinking 10:1',
        'Smooth loft of non-coaxial circles: B-spline lateral faces between circular rims.',
        'Eccentric tapering horn; matches FreeCAD.',
        [loft('part', [circle_sec(0, 0, 0, 20),
                       circle_sec(3, 0, 12, 14),
                       circle_sec(8, 0, 30, 2)], ruled=False)])

    # 6. three coaxial circles ruled (exact cone bands)
    add('l06_coaxial_circles_three_ruled', C,
        'Ruled loft through three coaxial circles: narrow waist then flare',
        'Co-axial circles in ruled mode must make exact cone/cylinder bands.',
        'Double-cone spindle; exact match to FreeCAD.',
        [loft('part', [circle_sec(0, 0, 0, 20),
                       circle_sec(0, 0, 20, 8),
                       circle_sec(0, 0, 35, 15)])])

    # 7. two equal circles offset
    add('l07_two_equal_circles_offset_ruled', C,
        'Ruled loft between two equal circles offset by 10 mm',
        'Shifted equal circles: cylinder-like oblique B-spline tube.',
        'Oblique tube; matches FreeCAD.',
        [loft('part', [circle_sec(0, 0, 0, 15), circle_sec(10, 0, 25, 15)])])

    # 8. hexagons twisting and shrinking, smooth
    add('l08_hexagons_twist_smooth', C,
        'Smooth loft through three rotated hexagons shrinking 3:1',
        'Smooth loft through rotated polygons; checks seam twist between sections.',
        'Twisted hexagonal baluster; matches FreeCAD.',
        [loft('part', [ngon_sec(0, 0, 0, 18, 6, 0),
                       ngon_sec(0, 0, 10, 6, 6, 30),
                       ngon_sec(0, 0, 25, 14, 6, 60)], ruled=False)])

    # 9. square to needle rectangle
    add('l09_square_to_needle_rect_ruled', C,
        'Ruled loft from a 40x40 square to a 40x1.5 needle section',
        'Huge aspect-ratio change in one ruled band; two faces almost coincide at the top.',
        'Flat wedge/blade transition; matches FreeCAD.',
        [loft('part', [rect_sec(0, 0, 0, 20, 20), rect_sec(0, 0, 20, 20, 0.75)])])

    # 10. mismatched corner counts (spec refusal)
    tri = [[-12, -8, 0], [12, -8, 0], [0, 12, 0]]
    add('l10_mismatch_triangle_to_square', C,
        'Loft with mismatched corner counts: triangle to square',
        'Recipe contract requires matching corner counts; must be a named BAD_INPUT refusal.',
        'Named BAD_INPUT refusal (documented contract).',
        [loft('part', [tri, rect_sec(0, 0, 15, 8, 8)])])

    # 11. reversed winding (spec refusal)
    ccw = [[-12, -12, 0], [12, -12, 0], [12, 12, 0], [-12, 12, 0]]
    cw = [[-8, 8, 20], [8, 8, 20], [8, -8, 20], [-8, -8, 20]]
    add('l11_reversed_winding_sections', C,
        'Loft whose second section is wound clockwise (reversed)',
        'Sections must be listed in the same direction; reversed winding must be BAD_INPUT.',
        'Named BAD_INPUT refusal (documented contract).',
        [loft('part', [ccw, cw])])

    # 12. section not ahead of the first (spec refusal)
    add('l12_section_behind_first', C,
        'Loft whose second section lies behind the first',
        'Each section must be strictly ahead of the one before; behind is BAD_INPUT.',
        'Named BAD_INPUT refusal (documented contract).',
        [loft('part', [rect_sec(0, 0, 20, 8, 8), rect_sec(0, 0, 10, 5, 5)])])

    # 13. tilted section (documented NOT_IMPLEMENTED)
    tilted = [[-10, -10, 17], [10, -10, 17], [10, 10, 23], [-10, 10, 23]]
    add('l13_tilted_section_refused', C,
        'Loft with a tilted (non-horizontal) top section',
        'Tilted sections are documented NOT_IMPLEMENTED.',
        'Named NOT_IMPLEMENTED refusal (documented limit).',
        [loft('part', [rect_sec(0, 0, 0, 12, 12), tilted])])

    # 14. rounded-rectangle sections (documented NOT_IMPLEMENTED)
    add('l14_rounded_rect_sections_refused', C,
        'Loft between two rounded-rectangle outlines (partial arcs)',
        'Outlines whose arcs are not full circles are documented NOT_IMPLEMENTED.',
        'Named NOT_IMPLEMENTED refusal (documented limit).',
        [loft('part', [rounded_rect_sec(30, 20, 5, 0),
                       rounded_rect_sec(12, 8, 2, 18)])])

    # 15. four alternating square/circle sections, ruled
    sq0 = rect_sec(0, 0, 0, 13, 13)
    sq1 = rect_sec(0, 0, 16, 4, 4, 45)
    add('l15_alternating_square_circle_4_sections', C,
        'Four-section ruled loft alternating square, circle, square, circle',
        'Polygon/circle/polygon/circle: each band is a mixed B-spline surface with circular rims.',
        'Alternating square-round column; matches FreeCAD.',
        [loft('part', [sq0, circle_sec(0, 0, 8, 14), sq1, circle_sec(0, 0, 26, 4)])])

    # 16. pentagons shifted, twisted, smooth
    add('l16_pentagons_shifted_smooth', C,
        'Smooth loft through two shifted, rotated pentagons (25:5 size change)',
        'Smooth loft through rotated pentagons with an eccentric 5:1 taper.',
        'Eccentric smooth pentagonal horn; matches FreeCAD.',
        [loft('part', [ngon_sec(0, 0, 0, 25, 5, 0),
                       ngon_sec(12, 5, 30, 5, 5, 36)], ruled=False)])
