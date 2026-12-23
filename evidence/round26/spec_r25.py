from spec_lib import P, V, D, L, S, multi

PARTS = [
    {
        'round': 25, 'name': 'w25_rpi_case_base',
        'params': [
            # body width: open face stays centred, right-hand bosses and pilot holes stay 6 from edge
            P('body_w', 92, [8, 20, 45, 70, 92, 120, 170, 260],
              V('body', 'size.0'), L('tray', 'open_faces.0.near.0', 0.5),
              D('b2', 'at.0'), D('b4', 'at.0'),
              D('part', 'positions.1.0'), D('part', 'positions.3.0')),
            # body depth: open face centred, rear bosses/holes 6 from back, rear ports 5 from back
            P('body_d', 64, [8, 16, 30, 50, 64, 90, 130, 200],
              V('body', 'size.1'), L('tray', 'open_faces.0.near.1', 0.5),
              D('b3', 'at.1'), D('b4', 'at.1'),
              D('part', 'positions.2.1'), D('part', 'positions.3.1'),
              D('usb', 'at.1'), D('eth', 'at.1')),
            P('body_h', 25, [1, 2, 4, 8, 15, 25, 40, 70],
              V('body', 'size.2'), D('tray', 'open_faces.0.near.2')),
            P('wall_t', 2.5, [0.1, 0.3, 0.8, 1.5, 2.5, 4, 7, 12],
              V('tray', 'thickness')),
            # boss radius: 3.5 is tangent to both inner shell walls (boss centre is 6,6; wall 2.5)
            P('boss_r', 3, [0.1, 0.5, 1.5, 2.5, 3, 3.5, 6, 10],
              *multi(('b1', 'b2', 'b3', 'b4'), 'radius', 'value')),
            P('pilot_d', 2.5, [0.1, 0.5, 1.5, 2.5, 4, 6, 8, 12],
              V('part', 'diameter')),
        ],
    },
    {
        'round': 25, 'name': 'w25_bike_handlebar_mount',
        'params': [
            P('ring_r', 14, [1, 4, 8, 12, 14, 18, 26, 40],
              V('ring', 'radius')),
            P('ring_h', 20, [1, 4, 10, 16, 20, 28, 40, 65],
              V('ring', 'height')),
            # bore radius: 14 equals the ring outer radius; 18 cuts through both lugs as well
            P('bore_r', 11.2, [0.1, 1, 4, 8, 11.2, 13, 14, 18],
              V('bore', 'radius')),
            P('split_w', 4, [0.1, 0.5, 1, 2.5, 4, 6, 10, 18],
              V('split', 'size.1'), L('split', 'at.1', -0.5)),
            P('bolt_d', 5, [0.1, 0.5, 1.5, 3, 5, 8, 12, 20],
              V('bolt', 'diameter')),
            # plate hole radius: 5 is tangent to the 13 mm plate edge (hole at y = +-8)
            P('hole_d', 3.2, [0.1, 0.5, 1, 2, 3.2, 5, 8, 12],
              V('part', 'diameter')),
        ],
    },
    {
        'round': 25, 'name': 'w25_planter_pot_round',
        'params': [
            # outer bottom radius: cavity bottom radius is fixed at 25 (wall vanishes at 25)
            P('bottom_r', 28, [0.5, 3, 10, 20, 25, 28, 40, 70],
              V('pot', 'polygon.1.0')),
            # outer top radius at z=60; cavity radius there is ~31.545
            P('top_r', 36, [1, 5, 15, 25, 31.5, 36, 50, 80],
              V('pot', 'polygon.2.0')),
            P('rim_r', 40, [1, 5, 15, 31.5, 36, 40, 60, 90],
              V('pot', 'polygon.3.0'), V('pot', 'polygon.4.0')),
            # pot height: rim top is H+6, cavity top stays 12 above H
            P('pot_h', 60, [1, 4, 10, 25, 60, 100, 160, 260],
              V('pot', 'polygon.2.2'), V('pot', 'polygon.3.2'),
              D('pot', 'polygon.4.2'), D('pot', 'polygon.5.2'),
              D('cavity', 'polygon.2.2'), D('cavity', 'polygon.3.2')),
            # floor thickness: cavity floor, drain hole entries and drain depths move together
            P('floor_t', 6, [0.1, 0.5, 1, 3, 6, 10, 20, 40],
              D('cavity', 'polygon.0.2'), D('cavity', 'polygon.1.2'),
              V('part', 'depth'),
              D('part', 'positions.0.2'), D('part', 'positions.1.2'),
              D('part', 'positions.2.2'), D('part', 'positions.3.2'),
              D('part', 'positions.4.2')),
            P('drain_d', 4, [0.1, 0.5, 1, 2.5, 4, 7, 14, 20],
              V('part', 'diameter')),
        ],
    },
    {
        'round': 25, 'name': 'w25_drawer_knob_round',
        'params': [
            P('base_r', 14, [0.5, 2, 6, 10, 13, 14, 20, 32],
              V('knob', 'polygon.1.0'), V('knob', 'polygon.2.0')),
            P('stem_r', 6, [0.1, 0.5, 1.5, 4, 6, 9, 13, 20],
              V('knob', 'polygon.3.0'), V('knob', 'polygon.4.0')),
            # head radius: peak radius, the 3 mm neck stays 3 below it (z12 and z22 rims)
            P('head_r', 16, [4, 6, 8, 10, 13, 16, 22, 34],
              D('knob', 'polygon.5.0'), D('knob', 'polygon.6.0'),
              D('knob', 'polygon.7.0'), D('knob', 'polygon.8.0')),
            # knob height: every z coordinate and the torus groove z scale together
            P('knob_h', 22, [0.5, 2, 5, 10, 16, 22, 35, 55],
              *[S('knob', 'polygon.%d.2' % i) for i in range(10)],
              S('groove', 'at.2')),
            P('groove_major_r', 16, [1, 3, 8, 13, 15, 16, 17, 22],
              V('groove', 'radius1')),
            P('bore_d', 4.2, [0.1, 0.5, 1.5, 3, 4.2, 6, 8, 12],
              V('part', 'diameter')),
        ],
    },
    {
        'round': 25, 'name': 'w25_spur_gear_20t',
        'params': [
            P('module', 1.5, [0.1, 0.3, 0.6, 1.0, 1.5, 2.5, 4.0, 7.0],
              V('gear', 'module')),
            P('teeth', 20, [1, 2, 3, 5, 8, 12, 20, 35],
              V('gear', 'teeth')),
            P('thickness', 12, [0.1, 0.5, 2, 6, 12, 20, 36, 60],
              V('gear', 'thickness')),
            P('pressure_angle', 20, [5, 8, 12, 14.5, 20, 25, 32, 45],
              V('gear', 'pressure_angle_deg')),
            P('hub_r', 10, [0.1, 1, 4, 8, 10, 14, 16.5, 25],
              V('hub', 'radius')),
            P('bore_r', 3, [0.1, 0.5, 1.5, 3, 5, 8, 10, 15],
              V('bore', 'radius')),
        ],
    },
]
