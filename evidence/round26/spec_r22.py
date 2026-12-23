from spec_lib import P, V, D, L, S, multi

PARTS = [
    {
        'round': 22, 'name': 'w22_vent_grille_linear_holes',
        'params': [
            P('plate_w', 90, [20, 40, 60, 80, 90, 110, 150, 220],
              V('plate', 'size.0')),
            # plate thickness: the cutting cylinder stays 1 mm below and 1 mm above the plate
            P('plate_t', 6, [0.2, 1, 2.5, 4, 6, 10, 16, 30],
              V('plate', 'size.2'), L('hole', 'height', 1.0)),
            P('hole_r', 2.5, [0.1, 0.5, 1.2, 2.5, 4, 6, 10, 14],
              V('hole', 'radius')),
            P('hole_x0', 10, [0, 5, 10, 20, 40, 60, 90, 130],
              V('hole', 'at.0')),
            # hole pitch: 5 mm equals the hole diameter (adjacent holes just touch)
            P('hole_step', 10, [0.2, 1, 2.5, 5, 8.3, 10, 15, 30],
              V('grille', 'step.0')),
            P('hole_count', 8, [1, 2, 3, 4, 6, 8, 12, 20],
              V('grille', 'count')),
        ],
    },
    {
        'round': 22, 'name': 'w22_linear_countersunk_strip',
        'params': [
            P('rail_w', 100, [20, 40, 70, 90, 100, 130, 180, 260],
              V('rail', 'size.0')),
            # rail thickness: pilot runs 1 mm below and above, countersink cone top stays on top face
            P('rail_t', 8, [0.2, 1, 2, 4, 8, 12, 20, 35],
              V('rail', 'size.2'), L('pilot', 'height', 1.0), L('sink', 'at.2', 1.0)),
            P('pilot_r', 2, [0.1, 0.5, 1, 2, 3, 4, 6, 9],
              V('pilot', 'radius')),
            P('csk_r', 4, [0.1, 1, 2, 4, 7, 9, 14, 20],
              V('sink', 'radius2')),
            # countersink depth: cone bottom = rail top - depth
            P('csk_depth', 4, [0.1, 0.5, 1.5, 3, 4, 6, 10, 18],
              V('sink', 'height'), L('sink', 'at.2', -1.0)),
            P('count', 6, [1, 2, 3, 4, 6, 8, 12, 20],
              V('pilots', 'count'), V('strip', 'count')),
        ],
    },
    {
        'round': 22, 'name': 'w22_dual_pattern_filter_plate',
        'params': [
            P('disc_r', 40, [4, 10, 20, 28, 40, 55, 80, 120],
              V('disc', 'radius')),
            P('disc_t', 6, [0.2, 1, 2.5, 4, 6, 10, 16, 30],
              V('disc', 'height'), L('centre_hole', 'height', 1.0),
              L('ring_hole', 'height', 1.0)),
            # centre hole radius; pitch is 10, so r = 5 makes the three holes touch
            P('centre_r', 4, [0.2, 1, 2, 4, 5, 7, 10, 16],
              V('centre_hole', 'radius')),
            P('row_step', 10, [0.5, 2, 4, 8, 10, 14, 20, 30],
              V('centre_row', 'step.0')),
            P('ring_r', 2, [0.2, 0.5, 1, 1.5, 2, 3, 5, 8],
              V('ring_hole', 'radius')),
            P('ring_bcr', 28, [0.5, 5, 10, 16, 22, 28, 34, 44],
              V('ring_hole', 'at.0')),
        ],
    },
    {
        'round': 22, 'name': 'w22_blend_stepped_shaft_fillet_chamfer',
        'params': [
            P('lower_r', 10, [1, 3, 6, 8, 10, 14, 20, 30],
              V('lower', 'radius')),
            # lower height moves the step and both edge selectors, top of shaft stays 30 above
            P('lower_h', 20, [0.5, 2, 6, 12, 20, 30, 45, 70],
              V('lower', 'height'), D('upper', 'at.2'),
              D('neck', 'edges.0.near.2'), D('shaft', 'edges.0.near.2')),
            # upper radius also moves both selector points (at r = 10 the step vanishes)
            P('upper_r', 6, [0.2, 1, 3, 5, 6, 8, 10, 14],
              V('upper', 'radius'), D('neck', 'edges.0.near.0'),
              D('shaft', 'edges.0.near.0')),
            P('upper_h', 30, [0.5, 2, 8, 18, 30, 45, 70, 110],
              V('upper', 'height'), D('shaft', 'edges.0.near.2')),
            P('fillet_r', 2, [0.05, 0.2, 0.5, 1, 2, 3.5, 5, 8],
              V('neck', 'radius')),
            P('chamfer_d', 1, [0.05, 0.2, 0.5, 1, 2, 3.5, 5, 8],
              V('shaft', 'distance')),
        ],
    },
    {
        'round': 22, 'name': 'w22_polar_radial_ribs_vase',
        'params': [
            # core radius; ribs stay centred on the surface (x = R - 3)
            P('core_r', 28, [2, 8, 16, 24, 28, 36, 50, 70],
              V('core', 'radius'), D('rib', 'at.0')),
            P('core_h', 40, [1, 5, 12, 25, 40, 60, 90, 140],
              V('core', 'height')),
            # rib radial depth; rib box is centred on the core surface, box x = 28 - depth/2
            P('rib_depth', 6, [0.2, 1, 2, 4, 6, 10, 16, 24],
              V('rib', 'size.0'), L('rib', 'at.0', -0.5)),
            P('rib_width', 3, [0.1, 0.5, 1, 2, 3, 5, 8, 14],
              V('rib', 'size.1'), L('rib', 'at.1', -0.5)),
            P('rib_count', 12, [1, 2, 3, 5, 8, 12, 18, 30],
              V('sleeve', 'count')),
            P('rib_height', 40, [0.1, 1, 5, 15, 30, 40, 55, 80],
              V('rib', 'size.2')),
        ],
    },
]
