"""Round 31 category A: linear, circular and mirror patterns of blended features."""
from gen_lib import (add, op, box, cyl, sphere, cone, prism, loft, sweep, cut,
                     fuse, common, hole, fillet, chamfer, shell, linear, polar,
                     mirror, near, face, v_edges, circle_sec)


def build():
    C = 'pattern_blends'

    # 1. linear pattern of rounded-corner pockets cut into a plate
    tool = box('tool', 10, 10, 14, 9, 10, 4)
    tf = fillet('tool_f', 'tool', 3, v_edges(9, 10, 4, 10, 10, 14))
    add('p01_linear_filleted_pocket_cut', C,
        'Linear pattern of rounded-corner pockets cut into a plate',
        'Filleted box tool repeated 5 times and cut from a plate.',
        'Five clean rounded pockets; exact match to FreeCAD.',
        [box('plate', 100, 30, 10), tool, tf,
         linear('part', 'plate', 'tool_f', 5, [18, 0, 0], 'cut')])

    # 2. linear pattern of filleted bosses fused on a plate
    tool = box('tool', 10, 10, 12, 9, 10, 2)
    tf = fillet('tool_f', 'tool', 3, v_edges(9, 10, 2, 10, 10, 12))
    add('p02_linear_filleted_boss_fuse', C,
        'Linear pattern of rounded-corner bosses fused onto a plate',
        'Filleted box bosses repeated 5 times and fused onto a plate.',
        'Five rounded bosses; exact match to FreeCAD.',
        [box('plate', 100, 30, 6), tool, tf,
         linear('part', 'plate', 'tool_f', 5, [18, 0, 0], 'fuse')])

    # 3. linear pattern of chamfered ribs
    tool = box('tool', 6, 20, 10, 8, 5, 3)
    tc = chamfer('tool_c', 'tool', 1.5, v_edges(8, 5, 3, 6, 20, 10))
    add('p03_linear_chamfered_rib_fuse', C,
        'Linear pattern of chamfered ribs fused onto a plate',
        'Box ribs with chamfered vertical corners repeated 4 times.',
        'Four chamfered ribs; exact match to FreeCAD.',
        [box('plate', 80, 30, 5), tool, tc,
         linear('part', 'plate', 'tool_c', 4, [18, 0, 0], 'fuse')])

    # 4. linear pattern of cylinder bosses with rounded top rims
    tool = cyl('tool', 5, 10, 10, 15, 3)
    tf = fillet('tool_f', 'tool', 2, [near(15, 15, 13)])
    add('p04_linear_cylinder_rim_fillet_fuse', C,
        'Linear pattern of cylinder bosses with rounded top rims',
        'Cylinders with a top-rim fillet repeated 5 times and fused.',
        'Five rounded-rim bosses; exact match to FreeCAD.',
        [box('plate', 100, 30, 5), tool, tf,
         linear('part', 'plate', 'tool_f', 5, [18, 0, 0], 'fuse')])

    # 5. polar pattern of rounded bosses fused onto a disc
    tool = box('tool', 10, 10, 10, 28, -5, 3)
    tf = fillet('tool_f', 'tool', 2.5, v_edges(28, -5, 3, 10, 10, 10))
    add('p05_polar_filleted_boss_fuse', C,
        'Polar pattern of rounded-corner bosses fused onto a disc',
        'Filleted boxes (a turned box becomes an exact prism) repeated around Z.',
        'Six rounded bosses on a disc; exact match to FreeCAD.',
        [cyl('disc', 50, 5), tool, tf,
         polar('part', 'disc', 'tool_f', 6, at=[0, 0, 0], dir=[0, 0, 1], mode='fuse')])

    # 6. polar pattern of rounded pockets cut into a disc
    tool = box('tool', 14, 10, 8, 24, -5, 8)
    tf = fillet('tool_f', 'tool', 3, v_edges(24, -5, 8, 14, 10, 8))
    add('p06_polar_rounded_pocket_cut', C,
        'Polar pattern of rounded-corner pockets cut into a disc',
        'Filleted box cutter rotated six times and cut into the top of a disc.',
        'Six rounded pockets; exact match to FreeCAD.',
        [cyl('disc', 45, 12), tool, tf,
         polar('part', 'disc', 'tool_f', 6, at=[0, 0, 0], dir=[0, 0, 1], mode='cut')])

    # 7. polar pattern of cylinder bosses with rounded rims
    tool = cyl('tool', 4, 12, 30, 0, 4)
    tf = fillet('tool_f', 'tool', 1.5, [near(34, 0, 16)])
    add('p07_polar_rim_fillet_cylinder_boss', C,
        'Polar pattern of cylinder bosses with rounded top rims',
        'Rim-filleted cylinders repeated 8 times around a disc.',
        'Eight rounded-rim bosses; exact match to FreeCAD.',
        [cyl('disc', 45, 6), tool, tf,
         polar('part', 'disc', 'tool_f', 8, at=[0, 0, 0], dir=[0, 0, 1], mode='fuse')])

    # 8. polar pattern over a partial arc of rounded slots
    tool = box('tool', 12, 8, 14, 28, -4, 4)
    tf = fillet('tool_f', 'tool', 2.5, v_edges(28, -4, 4, 12, 8, 14))
    add('p08_polar_partial_filleted_slots', C,
        'Partial polar pattern (180 deg) of rounded pockets in a disc',
        'Polar pattern over a partial arc uses count-1 spacing.',
        'Five rounded pockets over a half turn; exact match to FreeCAD.',
        [cyl('disc', 50, 10), tool, tf,
         polar('part', 'disc', 'tool_f', 5, at=[0, 0, 0], dir=[0, 0, 1],
               angle_deg=180, mode='cut')])

    # 9. mirror pattern of rounded bosses fused on a bar
    tool = box('tool', 8, 12, 10, 22, -6, 4)
    tf = fillet('tool_f', 'tool', 2.5, v_edges(22, -6, 4, 8, 12, 10))
    add('p09_mirror_filleted_lugs_fuse', C,
        'Mirror pattern of rounded bosses fused onto a bar',
        'Tool and its reflection across x=0 fused onto a centered bar.',
        'Two rounded lugs mirrored on a bar; exact match to FreeCAD.',
        [box('bar', 60, 30, 6, -30, -15, 0), tool, tf,
         mirror('part', 'bar', [1, 0, 0], at=[0, 0, 0], tool='tool_f', mode='fuse')])

    # 10. mirror pattern of chamfered pockets cut into a plate
    tool = box('tool', 12, 10, 8, 26, 7, 8)
    tc = chamfer('tool_c', 'tool', 2, v_edges(26, 7, 8, 12, 10, 8))
    add('p10_mirror_chamfered_pocket_cut', C,
        'Mirror pattern of chamfered pockets cut into a plate',
        'Chamfered box tool and its reflection across x=0 cut into a plate.',
        'Two chamfered mirror pockets; exact match to FreeCAD.',
        [box('plate', 80, 40, 10, -40, -20, 0), tool, tc,
         mirror('part', 'plate', [1, 0, 0], at=[0, 0, 0], tool='tool_c', mode='cut')])

    # 11. mirrored filleted body (no tool)
    body = fillet('rounded', 'block', 4,
                  v_edges(6, -10, 0, 30, 20, 10))
    top = fillet('rounded_top', 'rounded', 1.5, [face(21, 0, 10)])
    add('p11_mirror_filleted_body', C,
        'Mirror image of a filleted box body',
        'A box with rounded vertical corners and a rounded top rim, mirrored across x=0.',
        'Mirrored filleted body; exact match to FreeCAD.',
        [box('block', 30, 20, 10, 6, -10, 0), body, top,
         mirror('part', 'rounded_top', [1, 0, 0], at=[0, 0, 0])])

    # 12. linear pattern of shelled rounded bosses fused on a plate
    tool = box('tool', 12, 12, 12, 8, 9, 2)
    tf = fillet('tool_f', 'tool', 3, v_edges(8, 9, 2, 12, 12, 12))
    ts = shell('tool_s', 'tool_f', 1.5, [near(14, 15, 14)])
    add('p12_linear_shelled_filleted_boss_fuse', C,
        'Linear pattern of shelled, filleted hollow bosses fused on a plate',
        'Open-top rounded cups repeated along the plate; fusing adds the whole tool solid.',
        'Four hollow rounded bosses; exact match to FreeCAD.',
        [box('plate', 100, 30, 5), tool, tf, ts,
         linear('part', 'plate', 'tool_s', 4, [20, 0, 0], 'fuse')])

    # 13. polar pattern of filleted + top-chamfered bosses
    tool = box('tool', 10, 10, 12, 28, -5, 2)
    tf = fillet('tool_f', 'tool', 2, v_edges(28, -5, 2, 10, 10, 12))
    tc = chamfer('tool_c', 'tool_f', 1.0,
                 [near(33, -5, 14), near(33, 5, 14), near(28, 0, 14), near(38, 0, 14)])
    add('p13_polar_filleted_chamfered_boss_fuse', C,
        'Polar pattern of bosses with rounded corners and chamfered top edges',
        'A fillet followed by a chamfer on the remaining straight top edges, patterned 6 times.',
        'Six bosses with rounded corners and chamfered rims; exact match to FreeCAD.',
        [cyl('disc', 48, 4), tool, tf, tc,
         polar('part', 'disc', 'tool_c', 6, at=[0, 0, 0], dir=[0, 0, 1], mode='fuse')])

    # 14. linear pattern of a loft tool (circle-to-square B-spline sides)
    sec0 = [[10, 8, 2], [18, 8, 2], [18, 16, 2], [10, 16, 2]]
    sec1 = circle_sec(14, 12, 14, 4)
    add('p14_linear_loft_tool_fuse', C,
        'Linear pattern of a circle-to-square loft tool fused onto a plate',
        'Pattern repeats a loft with B-spline lateral faces (not a primitive).',
        'Four fused lofted bosses; matches FreeCAD or refuses the smooth-face fuse cleanly.',
        [box('plate', 100, 24, 4), loft('tool', [sec0, sec1]),
         linear('part', 'plate', 'tool', 4, [22, 0, 0], 'fuse')])

    # 15. mirror pattern of an exact cone tool
    tool = cone('tool', 6, 3, 10, 24, 0, 4)
    add('p15_mirror_cone_tool_fuse', C,
        'Mirror pattern of conical bosses fused onto a plate',
        'Exact cone tool and its reflection across x=0 fused into a plate.',
        'Two mirrored cone bosses; exact match to FreeCAD.',
        [box('plate', 90, 30, 6, -45, -15, 0), tool,
         mirror('part', 'plate', [1, 0, 0], at=[0, 0, 0], tool='tool', mode='fuse')])

    # 16. linear pattern of rim-filleted hollow cutters
    tool = cyl('tool', 6, 16, 10, 15, 2)
    tf = fillet('tool_f', 'tool', 1.5, [near(16, 15, 18)])
    th = hole('tool_h', 'tool_f', 5, at=[10, 15, 18])
    add('p16_linear_filleted_hollow_tool_cut', C,
        'Linear pattern of rim-filleted hollow ring cutters sunk into a plate',
        'An annular cutter (bore in a rim-filleted cylinder) repeated 4 times; each leaves a ring groove round a central pin.',
        'Four ring grooves with rounded outer mouths; exact match to FreeCAD.',
        [box('plate', 90, 30, 8), tool, tf, th,
         linear('part', 'plate', 'tool_h', 4, [22, 0, 0], 'cut')])
