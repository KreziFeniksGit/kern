"""Round 31 category G: FreeCAD-exported odd STEP imports followed by booleans."""
from gen_lib import (add, box, cyl, sphere, imp, cut, fuse, common, hole,
                     linear, translate)


def build():
    C = 'step_import_boolean'

    # 1. sewn planar box, drilled
    add('i01_sewn_box_hole', C,
        'Hole drilled through a STEP box whose six faces were sewn back together',
        'Sewn faces with independent edge copies; then a kern hole through the top.',
        'Box with a central through hole; exact match to FreeCAD.',
        [imp('body', 'sewn_box'), hole('part', 'body', 8, at=[0, 0, 20])])

    # 2. sewn L bracket, hole in the low step
    add('i02_sewn_l_bracket_hole', C,
        'Hole drilled into the low step of a STEP L-bracket with sewn faces',
        'Sewn L-shaped prism; planar face selection for the hole on the imported body.',
        'L-bracket with a through hole in its low step; exact match to FreeCAD.',
        [imp('body', 'sewn_l_bracket'), hole('part', 'body', 5, at=[5, 7, 8])])

    # 3. sewn tube, windows cut through both walls
    add('i03_sewn_tube_windows_cut', C,
        'Rectangular windows cut through a STEP tube with sewn cylinder faces',
        'Sewn cylindrical faces and annuli; a kern box cuts both sides of the tube.',
        'Tube with two opposed windows; exact match to FreeCAD.',
        [imp('body', 'sewn_tube'), box('cutter', 30, 6, 6, -15, -3, 10),
         cut('part', 'body', ['cutter'])])

    # 4. B-spline loft through three circles, sphere fused
    add('i04_bspline_loft_3c_fuse_sphere', C,
        'Sphere fused onto a STEP smooth loft through three circles',
        'Imported B-spline lateral faces joined to a kern sphere.',
        'Lofted blob with a fused sphere; matches FreeCAD or refuses the smooth-face fuse cleanly.',
        [imp('body', 'bspline_loft_3c'), sphere('ball', 5, 12, 10, 12),
         fuse('part', 'body', ['ball'])])

    # 5. five-ellipse smooth loft (fails import in kern), cylinder cut
    add('i05_bspline_loft_5ell_cut_cylinder', C,
        'Cylinder cut through a STEP smooth loft of five rotated ellipses',
        'B-spline-heavy smooth loft: FreeCAD builds a valid solid; kern import must agree.',
        'Elliptical loft with a vertical bore; matches FreeCAD.',
        [imp('body', 'bspline_loft_5ell'), cyl('drill', 4, 40, 0, 0, -4),
         cut('part', 'body', ['drill'])])

    # 6. ruled wavy B-spline loft, common with a box
    add('i06_bspline_loft_wavy_common_box', C,
        'Box intersected with a STEP ruled loft between two wavy B-spline outlines',
        'B-spline ruled lateral faces with planar caps; kern common with a box.',
        'Quarter sector of the wavy column; matches FreeCAD.',
        [imp('body', 'bspline_loft_wavy'), box('cutter', 12, 12, 30, 0, 0, 0),
         common('part', 'body', ['cutter'])])

    # 7. extruded B-spline lobe, box cut
    add('i07_bspline_extrude_lobe_cut_box', C,
        'Box cut from a STEP extrusion of a closed B-spline lobe profile',
        'B-spline side faces capped by planes; checks the imported lobe volume before and after the cut.',
        'Truncated lobe; matches FreeCAD.',
        [imp('body', 'bspline_extrude_lobe'), box('cutter', 10, 30, 20, 6, -15, -2),
         cut('part', 'body', ['cutter'])])

    # 8. revolved B-spline vase, cylinder fused on top
    add('i08_bspline_revolve_vase_fuse_cyl', C,
        'Cylinder fused on the top of a STEP vase revolved from a B-spline profile',
        'B-spline surface of revolution; kern fuse adds a coaxial boss.',
        'Vase with a cylindrical neck plug; matches FreeCAD.',
        [imp('body', 'bspline_revolve_vase'), cyl('plug', 6, 20, 0, 0, 18),
         fuse('part', 'body', ['plug'])])

    # 9. obliquely trimmed cylinder, radial hole cut
    add('i09_trimmed_cyl_oblique_cut_radial_cyl', C,
        'Radial cylinder cut through a STEP cylinder trimmed by an oblique plane',
        'Trimmed cylindrical face with an elliptical top rim; kern cuts a cross bore.',
        'Oblique cylinder with a horizontal cross hole; matches FreeCAD.',
        [imp('body', 'trimmed_cyl_oblique'), cyl('drill', 3, 30, -15, 0, 8, dir=[1, 0, 0]),
         cut('part', 'body', ['drill'])])

    # 10. obliquely trimmed cone, side box fused
    add('i10_trimmed_cone_oblique_fuse_box', C,
        'Box fused onto the side of a STEP cone trimmed by an oblique plane',
        'Trimmed conical face with an oblique top; kern adds a rectangular boss.',
        'Trimmed cone with a side block; matches FreeCAD.',
        [imp('body', 'trimmed_cone_oblique'), box('boss', 10, 12, 8, 8, -6, 0),
         fuse('part', 'body', ['boss'])])

    # 11. bitten sphere fused with a partial torus
    add('i11_trimmed_sphere_and_torus_fuse', C,
        'STEP sphere with a flat bite and a cross hole, fused with a trimmed partial torus',
        'Two imported trimmed-surface solids (sphere + torus charts) combined by a kern fuse.',
        'Sphere with a partial torus collar; matches FreeCAD.',
        [imp('ball', 'trimmed_sphere_bite'), imp('ring', 'trimmed_torus_sector'),
         fuse('part', 'ball', ['ring'])])

    # 12. cylinder with a B-spline window, box cut
    add('i12_trimmed_cyl_bspline_window_cut_box', C,
        'Box cut from a STEP cylinder with a window trimmed by a B-spline extrusion',
        'B-spline trim curves on a cylindrical chart; kern cuts across them.',
        'Half-windowed cylinder; matches FreeCAD.',
        [imp('body', 'trimmed_cyl_bspline_window'), box('cutter', 8, 30, 40, 6, -15, -5),
         cut('part', 'body', ['cutter'])])

    # 13. filleted and chamfered STEP block, hole drilled
    add('i13_fillet_chamfer_block_hole', C,
        'Hole drilled in a STEP block with filleted vertical corners and chamfered top edges',
        'Imported fillet/chamfer blend faces (B-splines) plus planar chamfers; kern hole in the top.',
        'Rounded, chamfered block with a central bore; matches FreeCAD.',
        [imp('body', 'fillet_chamfer_block'), hole('part', 'body', 6, at=[0, 0, 20])])

    # 14. shelled rounded STEP tray, fully filleted STEP block fused inside
    add('i14_shell_tray_fuse_filleted_block', C,
        'Fully rounded STEP block fused onto the floor of a shelled rounded STEP tray',
        'Imported shell with toroidal/cylindrical offsets joined to an imported all-edges fillet block.',
        'Tray with a rounded block standing on its floor; matches FreeCAD.',
        [imp('tray', 'shell_rounded_box'), imp('block', 'fillet_box_all_edges'),
         translate('block_up', 'block', [0, 0, 1.5]),
         fuse('part', 'tray', ['block_up'])])

    # 15. multi-solid STEP compound, bridge box fused
    add('i15_multisolid_import_fuse_bridge', C,
        'Box fused as a bridge between the two solids of a STEP compound',
        'Multi-solid STEP import: the box overlaps both solids and must merge them into one.',
        'One bridged solid; matches FreeCAD.',
        [imp('body', 'multisolid_two_blocks'), box('bridge', 26, 12, 8, -3, -6, 2),
         fuse('part', 'body', ['bridge'])])

    # 16. linear pattern of an imported sewn peg cutting a plate
    add('i16_linear_pattern_imported_sewn_peg', C,
        'Linear pattern of an imported sewn STEP peg cutting five holes in a plate',
        'Pattern repeats an imported solid as the cutting tool.',
        'Plate with five square through holes; exact match to FreeCAD.',
        [box('plate', 100, 30, 8, -5, -10, 0), imp('peg', 'sewn_peg'),
         linear('part', 'plate', 'peg', 5, [18, 0, 0], 'cut')])
