from spec_lib import P, V, D, L, S, multi

PARAMS_CHAIN = []

PARTS = [
    {
        'round': 24, 'name': 'w24_angled_wedge_cbore_normal',
        'params': [
            P('wedge_len', 60, [2, 10, 25, 45, 60, 90, 140, 220],
              D('wedge', 'polygon.1.0'), D('wedge', 'polygon.2.0'),
              L('part', 'at.0', 0.5)),
            # left end height: the hole entry stays at the middle of the slanted face
            P('wedge_h_left', 10, [0.1, 1, 5, 8, 10, 15, 25, 40],
              D('wedge', 'polygon.3.2'), L('part', 'at.2', 0.5)),
            P('wedge_h_right', 30, [0.1, 2, 10, 20, 30, 45, 70, 110],
              D('wedge', 'polygon.2.2'), L('part', 'at.2', 0.5)),
            P('hole_d', 6, [0.2, 1, 2.5, 5, 6, 10, 14, 20],
              V('part', 'diameter')),
            P('cbore_d', 10, [0.2, 1, 4, 6, 8, 10, 14, 22],
              V('part', 'counterbore.diameter')),
            P('cbore_depth', 3, [0.05, 0.2, 0.5, 1.5, 3, 6, 12,16],
              V('part', 'counterbore.depth')),
        ],
    },
    {
        'round': 24, 'name': 'w24_curved_collar_cross_holes',
        'params': [
            # outer radius: both radial hole entry points stay on the outer curved face
            P('outer_r', 15, [1, 3, 6, 10, 14, 15, 20, 30],
              V('bar', 'radius'), D('part', 'positions.0.0'),
              L('part', 'positions.1.0', -1.0)),
            P('bore_r', 8, [0.1, 1, 3, 6, 7.5, 8, 11, 15],
              V('bore', 'radius')),
            P('height', 20, [0.5, 1, 3, 8, 12, 20, 35, 60],
              V('bar', 'height'), D('bore', 'height'),
              L('part', 'positions.0.2', 0.5), L('part', 'positions.1.2', 0.5)),
            P('hole_d', 4, [0.2, 0.5, 1, 2, 4, 8, 14, 20],
              V('part', 'diameter')),
            P('hole_depth', 7.5, [0.1, 0.5, 2, 4, 7, 7.5, 10, 16],
              V('part', 'depth')),
            P('hole_z', 10, [0.5, 2, 5, 8, 10, 14, 18, 20],
              D('part', 'positions.0.2'), D('part', 'positions.1.2')),
        ],
    },
    {
        'round': 24, 'name': 'w24_slot_fillet_top_channel',
        'params': [
            # plate width: fillet selector points and slot ends stay centred on the plate
            P('plate_w', 60, [4, 10, 20, 40, 60, 90, 140, 220],
              V('plate', 'size.0'),
              L('rounded', 'edges.0.near.0', 0.5), L('rounded', 'edges.1.near.0', 0.5),
              L('part', 'from.0', 0.5), L('part', 'to.0', 0.5)),
            # plate depth: far fillet selector follows y = depth (at 6 mm the two radii touch)
            P('plate_y', 40, [1, 3, 6, 12, 20, 40, 70, 120],
              V('plate', 'size.1'),
              D('rounded', 'edges.1.near.1')),
            P('plate_t', 8, [0.5, 1.5, 3, 6, 8, 12, 20, 35],
              V('plate', 'size.2'),
              D('rounded', 'edges.0.near.2'), D('rounded', 'edges.1.near.2'),
              D('part', 'from.2'), D('part', 'to.2')),
            P('fillet_r', 3, [0.05, 0.2, 0.5, 1, 2, 3, 4, 8],
              V('rounded', 'radius')),
            P('slot_w', 6, [0.1, 0.5, 1, 3, 6, 6.4, 12, 20],
              V('part', 'width')),
            P('slot_depth', 4, [0.05, 0.2, 0.5, 1, 2, 4, 8, 12],
              V('part', 'depth')),
        ],
    },
    {
        'round': 24, 'name': 'w24_chain_tab_tray',
        'params': [
            # body length: tab starts at the right edge, selectors follow, slot/opening stay centred
            P('body_l', 66, [10, 25, 45, 60, 66, 85, 120, 180],
              V('body', 'size.0'), D('tab', 'at.0'),
              D('rounded', 'edges.1.near.0'), D('rounded', 'edges.2.near.0'),
              D('rounded', 'edges.3.near.0'), D('rounded', 'edges.4.near.0'),
              L('hollowed', 'open_faces.0.near.0', 0.5),
              L('rim', 'at.0', 0.5)),
            # body depth: tab, holes, opening and mirror plane stay centred on depth/2
            P('body_d', 44, [4, 10, 20, 34, 44, 60, 90, 130],
              V('body', 'size.1'), L('tab', 'at.1', 0.5),
              *multi(('rounded',), 'edges.0.near.1', 'lin', 0.0),
              *multi(('rounded',), 'edges.1.near.1', 'lin', 0.0),
              L('rounded', 'edges.2.near.1', 0.5), L('rounded', 'edges.3.near.1', 0.5),
              D('rounded', 'edges.4.near.1'), D('rounded', 'edges.5.near.1'),
              L('hole_tool', 'at.1', 0.5),
              L('hollowed', 'open_faces.0.near.1', 0.5),
              L('part', 'at.1', 0.5)),
            # body height: fillet selectors stay at mid height, holes run through, rim cuts upper half
            P('body_h', 16, [1, 3, 6, 10, 16, 24, 40, 65],
              V('body', 'size.2'), V('tab', 'size.2'), D('hole_tool', 'height'),
              *multi(('rounded',), 'edges.0.near.2', 'lin', 0.5),
              *multi(('rounded',), 'edges.1.near.2', 'lin', 0.5),
              *multi(('rounded',), 'edges.2.near.2', 'lin', 0.5),
              *multi(('rounded',), 'edges.3.near.2', 'lin', 0.5),
              *multi(('rounded',), 'edges.4.near.2', 'lin', 0.5),
              *multi(('rounded',), 'edges.5.near.2', 'lin', 0.5),
              D('hollowed', 'open_faces.0.near.2'),
              L('rim', 'at.2', 0.5), L('rim', 'size.2', 0.5)),
            P('fillet_r', 3, [0.05, 0.2, 0.5, 1, 2, 3, 6, 10],
              V('rounded', 'radius')),
            P('wall_t', 2, [0.1, 0.3, 0.6, 1, 1.5, 2, 3, 5],
              V('hollowed', 'thickness')),
            # hole radius: pitch along Y is 10, so r = 5 makes neighbouring holes touch
            P('hole_r', 2.2, [0.1, 0.5, 1, 1.8, 2.2, 3, 5, 8],
              V('hole_tool', 'radius')),
        ],
    },
    {
        'round': 24, 'name': 'w24_label_power_toggle',
        'params': [
            # plate thickness: tool z follows the top face (ring groove 1.5 deep, inner disc 3 tall)
            P('plate_t', 6, [0.5, 1, 2, 4, 6, 10, 16, 28],
              V('plate', 'size.2'), L('ring_out', 'at.2', 1.0),
              L('ring_in', 'at.2', 1.0), L('bar', 'at.2', 1.0)),
            # plate height: icon stays centred on depth/2 and the bar starts 2 mm above centre
            P('plate_y', 30, [2, 6, 12, 20, 30, 45, 70, 110],
              V('plate', 'size.1'), L('ring_out', 'at.1', 0.5),
              L('ring_in', 'at.1', 0.5), L('bar', 'at.1', 0.5)),
            # icon x position: both rings and the bar move together
            P('icon_x', 20, [-10, 0, 5, 12, 20, 30, 45, 70],
              D('ring_out', 'at.0'), D('ring_in', 'at.0'), D('bar', 'at.0')),
            P('ring_out_r', 8, [0.2, 2, 5, 6.5, 7.5, 8, 12, 18],
              V('ring_out', 'radius')),
            P('ring_in_r', 6.5, [0.1, 1, 3, 5, 6, 6.5, 8, 12],
              V('ring_in', 'radius')),
            P('bar_w', 2.4, [0.1, 0.5, 1, 2.4, 4, 8, 12, 20],
              V('bar', 'size.0'), L('bar', 'at.0', -0.5)),
        ],
    },
]
