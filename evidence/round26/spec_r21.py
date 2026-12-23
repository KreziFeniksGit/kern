from spec_lib import P, V, D, L, S, multi

PARTS = [
    {
        'round': 21, 'name': 'w21_wall_hook_plate',
        'params': [
            # plate width; arm, ball and screw holes follow the centre / quarters
            P('plate_w', 40, [4, 10, 20, 33, 40, 60, 100, 160],
              V('plate', 'size.0'), L('arm', 'at.0', 0.5), L('ball', 'at.0', 0.5),
              L('holes', 'positions.0.0', 0.25), L('holes', 'positions.1.0', 0.75)),
            # plate height; arm/ball z follows the same 25/60 ratio, holes stay 10 below top
            P('plate_h', 60, [8, 20, 40, 55, 60, 80, 120, 200],
              V('plate', 'size.2'), L('arm', 'at.2', 25.0 / 60.0),
              L('ball', 'at.2', 25.0 / 60.0),
              D('holes', 'positions.0.2'), D('holes', 'positions.1.2')),
            # plate thickness; arm starts 1 mm inside, ball rides the arm tip, holes go through
            P('plate_t', 5, [0.2, 1.0, 2.5, 4.0, 5.0, 8.0, 14.0, 25.0],
              V('plate', 'size.1'), D('arm', 'at.1'), D('ball', 'at.1'),
              V('holes', 'depth')),
            P('arm_r', 4, [0.2, 0.5, 1.5, 2.5, 4, 6, 10, 14],
              V('arm', 'radius')),
            P('arm_len', 29, [0.5, 2, 8, 15, 29, 50, 90, 160],
              V('arm', 'height'), D('ball', 'at.1')),
            P('ball_r', 6, [0.2, 1, 3, 4, 6, 10, 16, 24],
              V('ball', 'radius')),
        ],
    },
    {
        'round': 21, 'name': 'w21_l_bracket_slots',
        'params': [
            # bracket length X: slots and both side holes keep their fractional positions
            P('bracket_len', 70, [12, 30, 50, 65, 70, 90, 120, 180],
              V('bracket', 'vector.0'),
              *multi(('slot1', 'slot2'), 'from.0', 'lin', 15.0 / 70.0),
              *multi(('slot1', 'slot2'), 'to.0', 'lin', 55.0 / 70.0),
              L('holes', 'positions.0.0', 20.0 / 70.0),
              L('holes', 'positions.1.0', 50.0 / 70.0)),
            # bracket depth Y: the 8 mm upright wall is 16 % of the depth, slots follow Y
            P('bracket_depth', 50, [10, 18, 28, 42, 50, 65, 90, 130],
              L('bracket', 'polygon.1.1', 1.0), L('bracket', 'polygon.2.1', 1.0),
              L('bracket', 'polygon.3.1', 0.84), L('bracket', 'polygon.4.1', 0.84),
              L('holes', 'positions.0.1', 0.84), L('holes', 'positions.1.1', 0.84),
              L('holes', 'depth', 0.16),
              L('slot1', 'from.1', 0.24), L('slot1', 'to.1', 0.24),
              L('slot2', 'from.1', 0.6), L('slot2', 'to.1', 0.6)),
            # base plate thickness: top face, slot z and slot depth all move together
            P('base_t', 8, [0.5, 1.5, 3, 6, 8, 12, 18, 30],
              V('bracket', 'polygon.4.2'), V('bracket', 'polygon.5.2'),
              V('slot1', 'from.2'), V('slot1', 'to.2'),
              V('slot2', 'from.2'), V('slot2', 'to.2'),
              V('slot1', 'depth'), V('slot2', 'depth')),
            P('slot_width', 6, [0.2, 1, 3, 5.5, 6, 9, 14, 20],
              V('slot1', 'width'), V('slot2', 'width')),
            P('side_hole_d', 5, [0.2, 1, 2.5, 4, 5, 7, 10, 14],
              V('holes', 'diameter')),
            P('cbore_d', 9, [0.2, 2, 4, 5, 7, 9, 12, 18],
              V('holes', 'counterbore.diameter')),
        ],
    },
    {
        'round': 21, 'name': 'w21_bearing_608_pillow',
        'params': [
            # base length: housing and bore stay centred (base 30 of 60), far bolt stays 10 from end
            P('base_len', 60, [20, 35, 50, 58, 60, 75, 100, 140],
              V('base', 'size.0'), L('housing', 'at.0', 0.5), L('bore', 'at.0', 0.5),
              D('bolts', 'positions.1.0')),
            P('base_w', 26, [4, 8, 14, 22, 26, 34, 50, 80],
              V('base', 'size.1'),
              L('bolts', 'positions.0.1', 0.5), L('bolts', 'positions.1.1', 0.5)),
            # base height: housing keeps a 1 mm overlap with the base top, bolts go through
            P('base_h', 10, [0.5, 1.5, 4, 8, 10, 14, 20, 30],
              V('base', 'size.2'), D('housing', 'at.2'), D('bore', 'at.2'),
              L('bolts', 'positions.0.2', 1.0), L('bolts', 'positions.1.2', 1.0),
              V('bolts', 'depth')),
            P('housing_r', 18, [3, 10, 16, 17, 18, 24, 32, 45],
              V('housing', 'radius')),
            P('bore_r', 11, [0.5, 2, 5, 8, 11, 14, 17, 18],
              V('bore', 'radius')),
            P('bolt_d', 6, [0.2, 1, 3, 5, 6, 9, 14, 20],
              V('bolts', 'diameter')),
        ],
    },
    {
        'round': 21, 'name': 'w21_hex_bolt_flange',
        'params': [
            # across-flats size: all 12 polygon coordinates scale by AF/16
            P('head_af', 16, [2, 4, 8, 13, 16, 22, 30, 44],
              *[S('head0', 'polygon.%d.%d' % (i, k))
                for i in range(6) for k in (0, 1)]),
            # head height: chamfer face, flange and shank z follow the stack
            P('head_h', 7, [0.5, 1.5, 3, 5.5, 7, 10, 15, 24],
              V('head0', 'vector.2'), L('head', 'edges.0.face.2', 1.0),
              D('flange', 'at.2'), D('shank', 'at.2')),
            P('chamfer_d', 0.8, [0.05, 0.2, 0.5, 0.8, 1.5, 3, 5, 9],
              V('head', 'distance')),
            P('flange_r', 12, [2, 5, 8, 9.2376, 12, 16, 22, 30],
              V('flange', 'radius')),
            P('flange_h', 3, [0.1, 0.5, 1.5, 2.5, 3, 5, 8, 12],
              V('flange', 'height'), D('shank', 'at.2')),
            P('shank_r', 4, [0.2, 1, 2.5, 4, 6, 9, 12, 18],
              V('shank', 'radius')),
        ],
    },
    {
        'round': 21, 'name': 'w21_cable_block_closed',
        'params': [
            # block length: channels stay centred on nominal 26 pitch, far screw stays 5 from end
            P('block_len', 110, [10, 30, 60, 90, 110, 150, 220, 320],
              V('block', 'size.0'),
              *multi(('c1', 'c2', 'c3', 'c4'), 'at.0', 'lin', 0.5),
              D('mounts', 'positions.1.0')),
            # block width Y: channel boring length grows by the same amount, screw row centred
            P('block_w', 24, [2, 5, 10, 18, 24, 32, 48, 70],
              V('block', 'size.1'),
              *multi(('c1', 'c2', 'c3', 'c4'), 'height', 'delta'),
              L('mounts', 'positions.0.1', 0.5), L('mounts', 'positions.1.1', 0.5)),
            # block height Z: channel axis moves to Z/2, mounting holes move to the top face
            P('block_h', 14, [0.5, 1, 2, 5, 10, 14, 25, 40],
              V('block', 'size.2'),
              *multi(('c1', 'c2', 'c3', 'c4'), 'at.2', 'lin', 0.5),
              L('mounts', 'positions.0.2', 1.0), L('mounts', 'positions.1.2', 1.0),
              V('mounts', 'depth')),
            P('channel_r', 4, [0.1, 0.5, 1.5, 3, 4, 5.5, 7, 9],
              *multi(('c1', 'c2', 'c3', 'c4'), 'radius', 'value')),
            P('channel_spacing', 26, [0.5, 2, 6, 10, 20, 26, 36, 55],
              L('c1', 'at.0', -1.5), L('c2', 'at.0', -0.5),
              L('c3', 'at.0', 0.5), L('c4', 'at.0', 1.5)),
            P('hole_d', 3.5, [0.2, 1, 2, 3, 3.5, 5, 8, 12],
              V('mounts', 'diameter')),
        ],
    },
]
