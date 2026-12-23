"""Round 31 category B: shells of filleted and chamfered bodies."""
from gen_lib import (add, box, cyl, cone, prism, cut, fillet, chamfer, shell,
                     hole, near, face, all_edges, v_edges, rounded_rect_sec)


def build():
    C = 'shell_filleted'

    # 1. rounded vertical corners, open top
    f = fillet('rounded', 'block', 6, v_edges(0, 0, 0, 50, 40, 20))
    add('s01_fillet_vertical_shell_top_open', C,
        'Shell of a box with rounded vertical corners, open top',
        'Classic rounded-corner enclosure: fillet the four vertical edges, then hollow.',
        'Thin-walled rounded tray; exact match to FreeCAD.',
        [box('block', 50, 40, 20), f,
         shell('part', 'rounded', 2, [near(25, 20, 20)])])

    # 2. rounded top rim, open bottom
    f = fillet('rounded', 'block', 5, [face(25, 20, 20)])
    add('s02_fillet_top_rim_shell_bottom_open', C,
        'Shell of a box with a rounded top rim, open bottom',
        'Fillet the four top edges, then hollow through the bottom.',
        'Rounded-rim tray open at the bottom; exact match to FreeCAD.',
        [box('block', 50, 40, 20), f,
         shell('part', 'rounded', 2, [near(25, 20, 0)])])

    # 3. rounded top rim, open top (the rim itself is removed)
    f = fillet('rounded', 'block', 4, [face(25, 20, 20)])
    add('s03_fillet_top_rim_shell_top_open', C,
        'Shell of a box with a rounded top rim, open at that top face',
        'Shell after a rounded rim: the opening removes the planar top face and offsets the blend.',
        'Rounded outer top edge with an offset inner wall; matches FreeCAD or refuses by name.',
        [box('block', 50, 40, 20), f,
         shell('part', 'rounded', 2, [near(25, 20, 20)])])

    # 4. rounded vertical corners plus rounded top rim, open top
    f1 = fillet('rounded', 'block', 8, v_edges(0, 0, 0, 60, 40, 18))
    f2 = fillet('rim', 'rounded', 3, [face(30, 20, 18)])
    add('s04_fillet_vertical_and_top_shell_top', C,
        'Shell of a box with rounded vertical corners and a rounded top rim',
        'Two-stage fillets (vertical corners, then the top face boundary) followed by a shell.',
        'Thin-walled enclosure with a fully rounded top rim; matches FreeCAD or refuses by name.',
        [box('block', 60, 40, 18), f1, f2,
         shell('part', 'rim', 2, [near(30, 20, 18)])])

    # 5. rounded vertical corners, two faces open
    f = fillet('rounded', 'block', 5, v_edges(0, 0, 0, 60, 40, 15))
    add('s05_fillet_vertical_shell_two_open', C,
        'Shell of a rounded-corner box with the top and one side open',
        'Two open faces on a rounded prism; checks which opening combinations are supported.',
        'Open-top open-side rounded tray; matches FreeCAD or refuses by name.',
        [box('block', 60, 40, 15), f,
         shell('part', 'rounded', 2.5, [near(30, 20, 15), near(60, 20, 7.5)])])

    # 6. chamfered vertical corners, open top
    c = chamfer('cham', 'block', 3, v_edges(0, 0, 0, 50, 40, 16))
    add('s06_chamfer_vertical_shell_top_open', C,
        'Shell of a box with chamfered vertical corners, open top',
        'Chamfer, not fillet: the vertical corners are flat 45-degree faces.',
        'Chamfered-corner tray; exact match to FreeCAD.',
        [box('block', 50, 40, 16), c,
         shell('part', 'cham', 2, [near(25, 20, 16)])])

    # 7. rounded-corner prism (arc corners) shelled open top
    poly = rounded_rect_sec(60, 40, 8, 0.0)
    add('s07_rounded_prism_shell_top_open', C,
        'Shell of a rounded-corner prism written with arc corners',
        'A prism whose vertical corners are arc_through arcs, hollowed from the top.',
        'Rounded prism tray; exact match to FreeCAD.',
        [prism('block', poly, [0, 0, 15]),
         shell('part', 'block', 2, [near(0, 0, 15)])])

    # 8. drilled rounded-corner prism shelled open top
    poly = rounded_rect_sec(60, 40, 8, 0.0)
    add('s08_rounded_drilled_prism_shell_top', C,
        'Shell of a drilled rounded-corner prism',
        'A rounded prism with a through bore, then shelled from the top face around the hole.',
        'Rounded tray with a floor hole; exact match to FreeCAD.',
        [prism('block', poly, [0, 0, 15]),
         cyl('bore', 8, 17, 0, 0, -1),
         cut('drilled', 'block', ['bore']),
         shell('part', 'drilled', 2, [near(20, 10, 15)])])

    # 9. cylinder with rounded bottom rim, open top
    f = fillet('rounded', 'cup', 3, [near(20, 0, 0)])
    add('s09_cylinder_bottom_rim_fillet_shell_top_open', C,
        'Shell of a cylinder with a rounded bottom rim, open top',
        'The fillet is at the kept closed end; the open end stays circular.',
        'Cup with a rounded foot; exact match to FreeCAD.',
        [cyl('cup', 20, 25), f,
         shell('part', 'rounded', 2, [near(0, 0, 25)])])

    # 10. cylinder with rounded top rim, open top (fillet at the opening)
    f = fillet('rim', 'cup', 3, [near(20, 0, 25)])
    add('s10_cylinder_top_rim_fillet_shell_top_open', C,
        'Shell of a cylinder whose top rim is rounded, open at that rounded rim',
        'Fillet the rim that is then removed by the opening; the torus band must offset.',
        'Cup with a rounded outer mouth; matches FreeCAD or refuses by name.',
        [cyl('cup', 20, 25), f,
         shell('part', 'rim', 2, [near(0, 0, 25)])])

    # 11. two fillets (vertical corners then bottom rim), open top
    f1 = fillet('rounded', 'block', 6, v_edges(0, 0, 0, 44, 34, 14))
    f2 = fillet('foot', 'rounded', 2, [face(22, 17, 0)])
    add('s11_fillet_vertical_and_bottom_shell_top', C,
        'Shell of a box with rounded corners and a rounded bottom rim',
        'Vertical fillets r=6 then a bottom-face boundary fillet r=2, hollowed from the top.',
        'Box with a rounded foot and rounded corners; matches FreeCAD or refuses by name.',
        [box('block', 44, 34, 14, 0, 0, 0), f1, f2,
         shell('part', 'foot', 1, [near(22, 17, 14)])])

    # 12. rounded-corner box shelled then drilled through the floor
    f = fillet('rounded', 'block', 5, v_edges(0, 0, 0, 50, 40, 16))
    sh = shell('cup', 'rounded', 2, [near(25, 20, 16)])
    add('s12_fillet_shell_then_floor_holes', C,
        'Shell of a rounded-corner box, then four holes in the floor',
        'Cutting after the shell (documented order) keeps the floor holes clean.',
        'Rounded tray with four floor holes; exact match to FreeCAD.',
        [box('block', 50, 40, 16), f, sh,
         hole('part', 'cup', 5, positions=[[10, 10, 0], [40, 10, 0], [10, 30, 0], [40, 30, 0]])])

    # 13. fully filleted box (all 12 edges), open top
    f = fillet('rounded', 'block', 3, [all_edges()])
    add('s13_all_edges_filleted_box_shell_top', C,
        'Shell of a fully rounded box (all 12 edges filleted)',
        'The top face boundary is filleted and then opened; offsets a toroidal rim.',
        'Rounded box tray; matches FreeCAD or refuses by name.',
        [box('block', 40, 30, 15), f,
         shell('part', 'rounded', 2, [near(20, 15, 15)])])

    # 14. cone with rounded bottom rim, open top
    f = fillet('foot', 'funnel', 3, [near(25, 0, 0)])
    add('s14_cone_bottom_rim_fillet_shell_top_open', C,
        'Shell of a cone with a rounded bottom rim, open top',
        'A truncated cone with a torus foot, hollowed from the top.',
        'Conical cup with a rounded foot; exact match to FreeCAD.',
        [cone('funnel', 25, 15, 30), f,
         shell('part', 'foot', 2, [near(0, 0, 30)])])
