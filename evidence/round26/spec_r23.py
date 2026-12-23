from spec_lib import P, V, D, L, S, multi

PARTS = [
    {
        'round': 23, 'name': 'w23_enclosure_posts_base',
        'params': [
            # body width: cavity and right-hand posts/holes keep their 3 mm / 9 mm insets
            P('body_w', 90, [20, 30, 45, 70, 90, 130, 200, 320],
              V('body', 'size.0'), D('cavity', 'size.0'),
              D('p2', 'at.0'), D('p4', 'at.0'),
              D('pilots', 'positions.1.0'), D('pilots', 'positions.3.0')),
            P('body_d', 65, [16, 25, 40, 58, 65, 90, 140, 220],
              V('body', 'size.1'), D('cavity', 'size.1'),
              D('p3', 'at.1'), D('p4', 'at.1'),
              D('pilots', 'positions.2.1'), D('pilots', 'positions.3.1')),
            # body height: cavity stays H-1 above its z=3 floor, posts H-2 tall, pilot entries at H
            P('body_h', 32, [3, 5, 10, 20, 32, 50, 80, 120],
              V('body', 'size.2'), D('cavity', 'size.2'),
              *multi(('p1', 'p2', 'p3', 'p4'), 'height', 'delta'),
              *multi(('pilots',), 'positions.0.2', 'delta'),
              *multi(('pilots',), 'positions.1.2', 'delta'),
              *multi(('pilots',), 'positions.2.2', 'delta'),
              *multi(('pilots',), 'positions.3.2', 'delta')),
            # wall thickness: cavity shrinks by 2T in X/Y and by T in height; floor is T thick
            P('wall_t', 3, [0.1, 0.5, 1, 2, 3, 5, 8, 12],
              L('cavity', 'size.0', -2.0), L('cavity', 'size.1', -2.0),
              D('cavity', 'at.0'), D('cavity', 'at.1'), D('cavity', 'at.2'),
              L('cavity', 'size.2', -1.0)),
            P('post_r', 4, [0.2, 1, 2.5, 3.5, 4, 5.5, 8, 12],
              *multi(('p1', 'p2', 'p3', 'p4'), 'radius', 'value')),
            P('pilot_d', 2.8, [0.1, 0.5, 1.5, 2.5, 2.8, 4, 6, 8],
              V('pilots', 'diameter')),
        ],
    },
    {
        'round': 23, 'name': 'w23_planter_pot_drain',
        'params': [
            P('outer_r1', 22, [1, 8, 15, 18, 22, 30, 45, 70],
              V('outer', 'radius1')),
            P('outer_r2', 30, [1, 10, 18, 24, 26, 30, 45, 70],
              V('outer', 'radius2')),
            # pot height: inner cone height grows with it, floor offset stays 4
            P('height', 60, [1, 4, 10, 25, 60, 100, 160, 250],
              V('outer', 'height'), D('inner', 'height')),
            # floor thickness: inner cone bottom moves up, its top stays 6 mm above the pot rim
            P('floor_t', 4, [0.1, 0.5, 1, 2, 4, 6, 10, 18],
              D('inner', 'at.2'), L('inner', 'height', -1.0)),
            P('drain_d', 4, [0.1, 0.5, 1.5, 3, 4, 6, 9, 14],
              V('drains', 'diameter')),
            # radius of the four outer drain holes (0 puts all four on the centre hole)
            P('drain_ring', 12, [0, 2, 6, 10, 12, 16, 22, 28],
              D('drains', 'positions.1.0'), L('drains', 'positions.2.0', -1.0),
              D('drains', 'positions.3.1'), L('drains', 'positions.4.1', -1.0)),
        ],
    },
    {
        'round': 23, 'name': 'w23_knob_star_five',
        'params': [
            # hub radius: grip cylinder centre rides the hub surface (x = R)
            P('hub_r', 12, [0.5, 2, 5, 9, 12, 18, 28, 45],
              V('hub', 'radius'), D('grip', 'at.0')),
            P('hub_h', 16, [0.5, 2, 5, 10, 16, 25, 40, 65],
              V('hub', 'height'), V('grip', 'height'), V('bore', 'depth'),
              D('bore', 'positions.0.2')),
            P('grip_r', 5.5, [0.2, 1, 2.5, 4, 5.5, 8, 12, 18],
              V('grip', 'radius')),
            P('grip_offset', 12, [0, 2, 5, 8, 12, 16, 22, 30],
              V('grip', 'at.0')),
            P('bore_d', 8, [0.1, 1, 3, 6, 8, 12, 18, 24],
              V('bore', 'diameter')),
            P('lobe_count', 5, [1, 2, 3, 4, 5, 7, 10, 16],
              V('star', 'count')),
        ],
    },
    {
        'round': 23, 'name': 'w23_pulley_flanged',
        'params': [
            P('drum_r', 18, [1, 4, 10, 15, 18, 24, 34, 50],
              V('drum', 'radius')),
            # drum height: top flange stays 2 from the top, bore gets 2 mm beyond each end,
            # torus groove stays at mid height
            P('drum_h', 14, [1, 2, 5, 10, 14, 20, 30, 48],
              V('drum', 'height'), D('flange2', 'at.2'), D('bore', 'height'),
              L('groove', 'at.2', 0.5)),
            P('flange_r', 22, [0.5, 2, 8, 16, 18, 22, 30, 45],
              V('flange1', 'radius'), V('flange2', 'radius')),
            # flange thickness: top flange moves down, so at 7 mm both flanges touch at mid height
            P('flange_t', 2, [0.1, 0.5, 1, 1.5, 2, 4, 7, 12],
              V('flange1', 'height'), V('flange2', 'height'),
              L('flange2', 'at.2', -1.0)),
            P('bore_r', 4.5, [0.1, 0.5, 2, 3.5, 4.5, 7, 11, 18],
              V('bore', 'radius')),
            P('groove_major_r', 16.5, [0.5, 5, 10, 13, 15.5, 16.5, 18, 20],
              V('groove', 'radius1')),
        ],
    },
    {
        'round': 23, 'name': 'w23_card_holder_block',
        'params': [
            # slots stay centred as the block width changes
            P('block_w', 60, [20, 30, 45, 60, 80, 120, 180, 260],
              V('block', 'size.0'),
              *multi(('s1', 's2', 's3', 's4'), 'from.0', 'lin', 0.5),
              *multi(('s1', 's2', 's3', 's4'), 'to.0', 'lin', 0.5)),
            # slot length spans the middle half of the block depth
            P('block_d', 40, [4, 10, 20, 32, 40, 55, 80, 120],
              V('block', 'size.1'),
              *multi(('s1', 's2', 's3', 's4'), 'from.1', 'lin', 0.25),
              *multi(('s1', 's2', 's3', 's4'), 'to.1', 'lin', 0.75)),
            P('block_h', 10, [0.5, 1, 2, 5, 10, 15, 25, 40],
              V('block', 'size.2'),
              *multi(('s1', 's2', 's3', 's4'), 'from.2', 'delta'),
              *multi(('s1', 's2', 's3', 's4'), 'to.2', 'delta')),
            P('slot_w', 2, [0.1, 0.5, 1, 2, 4, 8, 12, 16],
              *multi(('s1', 's2', 's3', 's4'), 'width', 'value')),
            P('slot_d', 8, [0.1, 0.5, 1, 3, 6, 8, 10, 14],
              *multi(('s1', 's2', 's3', 's4'), 'depth', 'value')),
            P('slot_spacing', 12, [0.5, 2, 5, 9, 11, 12, 16, 30],
              *multi(('s1',), 'from.0', 'lin', -1.5),
              *multi(('s1',), 'to.0', 'lin', -1.5),
              *multi(('s2',), 'from.0', 'lin', -0.5),
              *multi(('s2',), 'to.0', 'lin', -0.5),
              *multi(('s3',), 'from.0', 'lin', 0.5),
              *multi(('s3',), 'to.0', 'lin', 0.5),
              *multi(('s4',), 'from.0', 'lin', 1.5),
              *multi(('s4',), 'to.0', 'lin', 1.5)),
        ],
    },
]
