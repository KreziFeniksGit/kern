"""Write 60 round-23 hobbyist 3D-print recipes written like a beginner would.

Outputs evidence/round23/recipes/<name>.json and evidence/round23/prompts.json.
Categories (10 x 6): enclosure, stand, cable, hinge, pulley_knob, bearing,
bin, pegboard, planter, household.
Run: python evidence/round23/make_recipes.py
"""
import json
import math
import os

HERE = os.path.dirname(os.path.abspath(__file__))
REC = os.path.join(HERE, 'recipes')
os.makedirs(REC, exist_ok=True)

PARTS = []


def op(id, kind, **kw):
    d = {'id': id, 'op': kind}
    d.update(kw)
    return d


def add(name, category, title, ops):
    PARTS.append({'name': name, 'category': category, 'title': title, 'ops': ops})


def hexpts(af, z=0.0):
    r = af / math.sqrt(3.0)
    return [[round(r * math.cos(math.radians(60 * k)), 6),
             round(r * math.sin(math.radians(60 * k)), 6), z] for k in range(6)]


def polar_pts(radius, n, start_deg=0.0, z=0.0):
    return [[round(radius * math.cos(math.radians(start_deg + 360.0 * k / n)), 6),
             round(radius * math.sin(math.radians(start_deg + 360.0 * k / n)), 6), z]
            for k in range(n)]


# ---------------- enclosures ----------------
add('w23_enclosure_posts_base', 'enclosure', 'Open enclosure box with four screw posts and pilot holes',
    [op('body', 'box', size=[90, 65, 32]),
     op('cavity', 'box', size=[84, 59, 31], at=[3, 3, 3]),
     op('hollow', 'cut', base='body', tools=['cavity']),
     op('p1', 'cylinder', radius=4, height=30, at=[9, 9, 2]),
     op('p2', 'cylinder', radius=4, height=30, at=[81, 9, 2]),
     op('p3', 'cylinder', radius=4, height=30, at=[9, 56, 2]),
     op('p4', 'cylinder', radius=4, height=30, at=[81, 56, 2]),
     op('posted', 'fuse', base='hollow', tools=['p1', 'p2', 'p3', 'p4']),
     op('pilots', 'hole', base='posted', diameter=2.8, depth=12,
        positions=[[9, 9, 32], [81, 9, 32], [9, 56, 32], [81, 56, 32]])])

add('w23_enclosure_lid_plate', 'enclosure', 'Flat enclosure lid with four counterbored screw holes',
    [op('lid', 'box', size=[90, 65, 4]),
     op('screws', 'hole', base='lid', diameter=3, depth=4,
        positions=[[9, 9, 4], [81, 9, 4], [9, 56, 4], [81, 56, 4]],
        counterbore={'diameter': 6, 'depth': 2})])

add('w23_enclosure_stepped_lid', 'enclosure', 'Lid with a raised plug lip and four through screws',
    [op('plate', 'box', size=[90, 65, 6]),
     op('plug', 'box', size=[84, 59, 3], at=[3, 3, 6]),
     op('lid', 'fuse', base='plate', tools=['plug']),
     op('screws', 'hole', base='lid', diameter=3, depth=9,
        positions=[[9, 9, 9], [81, 9, 9], [9, 56, 9], [81, 56, 9]])])

add('w23_enclosure_hinge_pocket', 'enclosure', 'Small box with top pocket and two hinge barrels',
    [op('body', 'box', size=[70, 50, 18]),
     op('pocket', 'box', size=[62, 42, 12], at=[4, 4, 8]),
     op('hollow', 'cut', base='body', tools=['pocket']),
     op('h1', 'cylinder', radius=4, height=16, at=[6, 50, 10], dir=[1, 0, 0]),
     op('h2', 'cylinder', radius=4, height=16, at=[48, 50, 10], dir=[1, 0, 0]),
     op('boxed', 'fuse', base='hollow', tools=['h1', 'h2']),
     op('hinge_bore', 'cylinder', radius=2, height=72, at=[-1, 50, 10], dir=[1, 0, 0]),
     op('drilled', 'cut', base='boxed', tools=['hinge_bore']),
     op('front_holes', 'hole', base='drilled', diameter=4, depth=4,
        positions=[[20, 0, 4], [50, 0, 4]], dir=[0, 1, 0])])

add('w23_enclosure_vent_lid', 'enclosure', 'Ventilated lid with a 3 by 5 grid of vent holes',
    [op('lid', 'box', size=[80, 60, 4]),
     op('vents', 'hole', base='lid', diameter=4, depth=4,
        positions=[[x, y, 4] for y in (12, 30, 48) for x in (16, 28, 40, 52, 64)])])

add('w23_enclosure_wall_box', 'enclosure', 'Wall-mount enclosure with two side mounting ears',
    [op('body', 'box', size=[60, 40, 26]),
     op('cavity', 'box', size=[54, 34, 25], at=[3, 3, 3]),
     op('hollow', 'cut', base='body', tools=['cavity']),
     op('ear1', 'box', size=[8, 30, 20], at=[-8, 5, 3]),
     op('ear2', 'box', size=[8, 30, 20], at=[60, 5, 3]),
     op('boxed', 'fuse', base='hollow', tools=['ear1', 'ear2']),
     op('mounts', 'hole', base='boxed', diameter=4.5, depth=6,
        positions=[[-4, 20, 23], [64, 20, 23]])])

# ---------------- phone and tablet stands ----------------
add('w23_phone_stand_wedge', 'stand', 'Wedge phone stand with a front lip',
    [op('wedge', 'prism', polygon=[[0, 0, 0], [80, 0, 0], [80, 0, 55],
                                   [68, 0, 55], [0, 0, 14]], vector=[0, 60, 0]),
     op('lip', 'box', size=[12, 60, 10], at=[0, 0, 14]),
     op('stand', 'fuse', base='wedge', tools=['lip'])])

add('w23_tablet_stand_u', 'stand', 'Tablet stand with base, back and front lip',
    [op('base', 'box', size=[110, 80, 6]),
     op('back', 'box', size=[110, 6, 50], at=[0, 74, 6]),
     op('lip', 'box', size=[110, 8, 10], at=[0, 0, 6]),
     op('stand', 'fuse', base='base', tools=['back', 'lip']),
     op('slot', 'slot', base='stand', **{'from': [25, 20, 6], 'to': [85, 20, 6]},
        width=8, depth=6, dir=[0, 0, -1])])

add('w23_phone_stand_angled', 'stand', 'Angled phone rest with a tall front lip',
    [op('body', 'prism', polygon=[[0, 0, 0], [60, 0, 0], [60, 0, 45],
                                  [52, 0, 45], [0, 0, 8]], vector=[0, 90, 0]),
     op('lip', 'box', size=[10, 90, 10], at=[0, 0, 8]),
     op('stand', 'fuse', base='body', tools=['lip'])])

add('w23_phone_stand_dock', 'stand', 'Phone dock block with a slot and a cable hole',
    [op('base', 'box', size=[70, 90, 14]),
     op('slot_tool', 'box', size=[64, 12, 12], at=[3, 30, 5]),
     op('slotted', 'cut', base='base', tools=['slot_tool']),
     op('cable', 'hole', base='slotted', diameter=8, depth=48,
        positions=[[35, 90, 7]], dir=[0, -1, 0])])

add('w23_recipe_card_holder', 'stand', 'Recipe card holder with back plate, rails and lip',
    [op('base', 'box', size=[90, 60, 6]),
     op('back', 'box', size=[90, 5, 40], at=[0, 55, 6]),
     op('lip', 'box', size=[90, 8, 12], at=[0, 0, 6]),
     op('rail1', 'box', size=[5, 47, 10], at=[0, 8, 6]),
     op('rail2', 'box', size=[5, 47, 10], at=[85, 8, 6]),
     op('holder', 'fuse', base='base', tools=['back', 'lip', 'rail1', 'rail2']),
     op('card_slot', 'slot', base='holder', **{'from': [22, 30, 6], 'to': [68, 30, 6]},
        width=4, depth=4)])

add('w23_phone_stand_cable_slot', 'stand', 'Phone stand wedge with a bottom cable slot',
    [op('body', 'prism', polygon=[[0, 0, 0], [70, 0, 0], [70, 0, 50],
                                  [60, 0, 50], [0, 0, 10]], vector=[0, 80, 0]),
     op('lip', 'box', size=[10, 80, 10], at=[0, 0, 10]),
     op('stand', 'fuse', base='body', tools=['lip']),
     op('cable_cut', 'box', size=[16, 12, 14], at=[27, 34, 0]),
     op('cabled', 'cut', base='stand', tools=['cable_cut'])])

# ---------------- cable management ----------------
add('w23_cable_clip_gap', 'cable', 'Adhesive cable clip with a four millimetre snap gap',
    [op('base', 'box', size=[20, 14, 2]),
     op('jaw1', 'box', size=[4, 14, 13], at=[1, 0, 1]),
     op('jaw2', 'box', size=[4, 14, 13], at=[15, 0, 1]),
     op('lip1', 'box', size=[4, 14, 3], at=[4, 0, 11]),
     op('lip2', 'box', size=[4, 14, 3], at=[12, 0, 11]),
     op('clip', 'fuse', base='base', tools=['jaw1', 'jaw2', 'lip1', 'lip2'])])

add('w23_cable_clip_screw_tab', 'cable', 'Screw-mount cable clip with a side mounting tab',
    [op('base', 'box', size=[36, 16, 3]),
     op('jaw1', 'box', size=[4, 16, 14], at=[1, 0, 2]),
     op('jaw2', 'box', size=[4, 16, 14], at=[31, 0, 2]),
     op('lip1', 'box', size=[10, 16, 3], at=[5, 0, 13]),
     op('lip2', 'box', size=[10, 16, 3], at=[21, 0, 13]),
     op('tab', 'box', size=[16, 16, 3], at=[36, 0, 0]),
     op('clip', 'fuse', base='base', tools=['jaw1', 'jaw2', 'lip1', 'lip2', 'tab']),
     op('mount', 'hole', base='clip', diameter=4, depth=3,
        positions=[[44, 8, 3]])])

add('w23_cable_comb_six', 'cable', 'Six-channel cable comb block with two mounting holes',
    [op('block', 'box', size=[120, 22, 12]),
     op('c1', 'cylinder', radius=3.5, height=24, at=[15, -1, 6], dir=[0, 1, 0]),
     op('c2', 'cylinder', radius=3.5, height=24, at=[33, -1, 6], dir=[0, 1, 0]),
     op('c3', 'cylinder', radius=3.5, height=24, at=[51, -1, 6], dir=[0, 1, 0]),
     op('c4', 'cylinder', radius=3.5, height=24, at=[69, -1, 6], dir=[0, 1, 0]),
     op('c5', 'cylinder', radius=3.5, height=24, at=[87, -1, 6], dir=[0, 1, 0]),
     op('c6', 'cylinder', radius=3.5, height=24, at=[105, -1, 6], dir=[0, 1, 0]),
     op('combed', 'cut', base='block', tools=['c1', 'c2', 'c3', 'c4', 'c5', 'c6']),
     op('mounts', 'hole', base='combed', diameter=3.2, depth=12,
        positions=[[6, 17, 12], [114, 17, 12]])])

add('w23_cable_grommet_lip', 'cable', 'Revolved desk cable grommet with a raised lip',
    [op('grommet', 'revolve', angle_deg=360,
        polygon=[[10, 0, 0], [16, 0, 0], [16, 0, 2], [13, 0, 4],
                 [13, 0, 10], [10, 0, 10]])])

add('w23_cable_tie_anchor', 'cable', 'Cable tie anchor pad with two parallel tie slots',
    [op('pad', 'box', size=[30, 20, 6]),
     op('s1', 'slot', base='pad', **{'from': [7, 4, 6], 'to': [23, 4, 6]},
        width=3.5, depth=6),
     op('s2', 'slot', base='s1', **{'from': [7, 10, 6], 'to': [23, 10, 6]},
        width=3.5, depth=6)])

add('w23_cable_desk_clamp', 'cable', 'C-shaped desk edge cable clamp with a threaded hole',
    [op('spine', 'box', size=[8, 30, 36]),
     op('bottom', 'box', size=[32, 30, 6], at=[0, 0, 0]),
     op('top', 'box', size=[32, 30, 6], at=[0, 0, 30]),
     op('clamp', 'fuse', base='spine', tools=['bottom', 'top']),
     op('screw', 'hole', base='clamp', diameter=6, depth=6,
        positions=[[24, 15, 36]])])

# ---------------- hinges ----------------
add('w23_hinge_flat_leaf', 'hinge', 'Flat hinge leaf with two knuckles, pin bore and three sunk holes',
    [op('plate', 'box', size=[70, 32, 3]),
     op('k1', 'cylinder', radius=5, height=14, at=[4, 32, 1.5], dir=[1, 0, 0]),
     op('k2', 'cylinder', radius=5, height=14, at=[52, 32, 1.5], dir=[1, 0, 0]),
     op('body', 'fuse', base='plate', tools=['k1', 'k2']),
     op('bore', 'cylinder', radius=2.2, height=72, at=[-1, 32, 1.5], dir=[1, 0, 0]),
     op('hinged', 'cut', base='body', tools=['bore']),
     op('holes', 'hole', base='hinged', diameter=4.5, depth=3,
        positions=[[22, 16, 3], [42, 16, 3], [62, 16, 3]],
        countersink={'diameter': 8, 'angle_deg': 90})])

add('w23_hinge_l_leaf', 'hinge', 'L-shaped hinge leaf with two knuckles and pin bore',
    [op('flat', 'box', size=[50, 30, 3]),
     op('upright', 'box', size=[50, 3, 38], at=[0, 27, 0]),
     op('k1', 'cylinder', radius=5, height=14, at=[3, 30, 1.5], dir=[1, 0, 0]),
     op('k2', 'cylinder', radius=5, height=14, at=[33, 30, 1.5], dir=[1, 0, 0]),
     op('body', 'fuse', base='flat', tools=['upright', 'k1', 'k2']),
     op('bore', 'cylinder', radius=2, height=52, at=[-1, 30, 1.5], dir=[1, 0, 0]),
     op('hinged', 'cut', base='body', tools=['bore']),
     op('holes', 'hole', base='hinged', diameter=4, depth=3,
        positions=[[15, 14, 3], [35, 14, 3]])])

add('w23_hinge_overlay_plate', 'hinge', 'Overlay cabinet hinge plate with a window and three holes',
    [op('plate', 'box', size=[60, 40, 4]),
     op('win', 'box', size=[30, 14, 4], at=[15, 13, 0]),
     op('cutout', 'cut', base='plate', tools=['win']),
     op('holes', 'hole', base='cutout', diameter=4, depth=4,
        positions=[[8, 8, 4], [52, 8, 4], [30, 34, 4]])])

add('w23_hinge_knuckle_pair', 'hinge', 'Leaf with two large centered knuckles and sunk holes',
    [op('plate', 'box', size=[64, 34, 4]),
     op('k1', 'cylinder', radius=7, height=16, at=[6, 34, 2], dir=[1, 0, 0]),
     op('k2', 'cylinder', radius=7, height=16, at=[42, 34, 2], dir=[1, 0, 0]),
     op('body', 'fuse', base='plate', tools=['k1', 'k2']),
     op('bore', 'cylinder', radius=2.8, height=66, at=[-1, 34, 2], dir=[1, 0, 0]),
     op('hinged', 'cut', base='body', tools=['bore']),
     op('holes', 'hole', base='hinged', diameter=5, depth=4,
        positions=[[20, 17, 4], [44, 17, 4]],
        counterbore={'diameter': 8, 'depth': 2})])

add('w23_hinge_gate_strap', 'hinge', 'Gate strap hinge leaf with four knuckles and four screw holes',
    [op('plate', 'box', size=[140, 34, 4]),
     op('k1', 'cylinder', radius=5, height=26, at=[2, 34, 2], dir=[1, 0, 0]),
     op('k2', 'cylinder', radius=5, height=26, at=[36, 34, 2], dir=[1, 0, 0]),
     op('k3', 'cylinder', radius=5, height=26, at=[70, 34, 2], dir=[1, 0, 0]),
     op('k4', 'cylinder', radius=5, height=26, at=[104, 34, 2], dir=[1, 0, 0]),
     op('body', 'fuse', base='plate', tools=['k1', 'k2', 'k3', 'k4']),
     op('bore', 'cylinder', radius=2.5, height=142, at=[-1, 34, 2], dir=[1, 0, 0]),
     op('hinged', 'cut', base='body', tools=['bore']),
     op('holes', 'hole', base='hinged', diameter=5, depth=4,
        positions=[[20, 17, 4], [60, 17, 4], [88, 17, 4], [125, 17, 4]])])

add('w23_hinge_pin_head', 'hinge', 'Hinge pin with a round head and chamfer-free shaft',
    [op('shaft', 'cylinder', radius=2.5, height=42, at=[4, 0, 0], dir=[1, 0, 0]),
     op('head', 'cylinder', radius=5, height=4, at=[0, 0, 0], dir=[1, 0, 0]),
     op('pin', 'fuse', base='shaft', tools=['head'])])

# ---------------- pulleys and knobs ----------------
add('w23_pulley_single_belt', 'pulley_knob', 'Single belt pulley with a rounded groove and bore',
    [op('disc', 'cylinder', radius=24, height=16),
     op('bore', 'cylinder', radius=5, height=20, at=[0, 0, -2]),
     op('groove', 'torus', radius1=22, radius2=3, at=[0, 0, 8]),
     op('pulley', 'cut', base='disc', tools=['bore', 'groove'])])

add('w23_pulley_flanged', 'pulley_knob', 'Flanged pulley with two rims and a V groove',
    [op('drum', 'cylinder', radius=18, height=14),
     op('flange1', 'cylinder', radius=22, height=2, at=[0, 0, 0]),
     op('flange2', 'cylinder', radius=22, height=2, at=[0, 0, 12]),
     op('blank', 'fuse', base='drum', tools=['flange1', 'flange2']),
     op('bore', 'cylinder', radius=4.5, height=18, at=[0, 0, -2]),
     op('groove', 'torus', radius1=16.5, radius2=2.5, at=[0, 0, 7]),
     op('pulley', 'cut', base='blank', tools=['bore', 'groove'])])

add('w23_knob_star_five', 'pulley_knob', 'Five-lobe star knob with a central shaft bore',
    [op('hub', 'cylinder', radius=12, height=16),
     op('grip', 'cylinder', radius=5.5, height=16, at=[12, 0, 0]),
     op('star', 'polar', base='hub', tool='grip', count=5, angle_deg=360,
        at=[0, 0, 0], dir=[0, 0, 1], mode='fuse'),
     op('bore', 'hole', base='star', diameter=8, depth=16, positions=[[0, 0, 16]])])

add('w23_knob_tapered', 'pulley_knob', 'Tapered knob with a flat skirt, pointer and bore',
    [op('base', 'cylinder', radius=12, height=8),
     op('skirt', 'cone', radius1=14, radius2=8, height=10, at=[0, 0, 8]),
     op('body', 'fuse', base='base', tools=['skirt']),
     op('pointer', 'box', size=[3, 16, 4], at=[-1.5, -16, 8]),
     op('knob', 'fuse', base='body', tools=['pointer']),
     op('bore', 'hole', base='knob', diameter=8, depth=10, positions=[[0, 0, 0]],
        dir=[0, 0, 1])])

add('w23_knob_wing', 'pulley_knob', 'Wing knob with two long wings and a blind shaft bore',
    [op('hub', 'cylinder', radius=10, height=14),
     op('wing', 'box', size=[34, 5, 12], at=[-17, -2.5, 2]),
     op('knob', 'fuse', base='hub', tools=['wing']),
     op('bore', 'hole', base='knob', diameter=7, depth=12, positions=[[0, 0, 0]],
        dir=[0, 0, 1])])

add('w23_knob_dial_skirt', 'pulley_knob', 'Dial knob with a wide skirt, marker notch and bore',
    [op('flange', 'cylinder', radius=18, height=6),
     op('hub', 'cylinder', radius=13, height=12, at=[0, 0, 6]),
     op('body', 'fuse', base='flange', tools=['hub']),
     op('marker', 'box', size=[2, 10, 3], at=[-1, 0, 18]),
     op('marked', 'cut', base='body', tools=['marker']),
     op('bore', 'hole', base='marked', diameter=8, depth=10, positions=[[0, 0, 0]],
        dir=[0, 0, 1])])

# ---------------- bearings, bushings and spacers ----------------
add('w23_bearing_pillow_block', 'bearing', 'Pillow block with a through bearing bore and four base holes',
    [op('base', 'box', size=[70, 34, 6]),
     op('tower', 'box', size=[50, 24, 24], at=[10, 5, 0]),
     op('body', 'fuse', base='base', tools=['tower']),
     op('bore', 'cylinder', radius=11, height=80, at=[-1, 17, 14], dir=[1, 0, 0]),
     op('block', 'cut', base='body', tools=['bore']),
     op('mounts', 'hole', base='block', diameter=5, depth=6,
        positions=[[6, 6, 6], [64, 6, 6], [6, 28, 6], [64, 28, 6]])])

add('w23_bearing_flange_round', 'bearing', 'Round flanged bearing housing with a raised boss and four holes',
    [op('flange', 'cylinder', radius=30, height=8),
     op('boss', 'cylinder', radius=16, height=6, at=[0, 0, 8]),
     op('body', 'fuse', base='flange', tools=['boss']),
     op('bore', 'cylinder', radius=11, height=20, at=[0, 0, -2]),
     op('housing', 'cut', base='body', tools=['bore']),
     op('mounts', 'hole', base='housing', diameter=5, depth=8,
        positions=[[24, 0, 8], [-24, 0, 8], [0, 24, 8], [0, -24, 8]])])

add('w23_bushing_flanged', 'bearing', 'Flanged bushing made as a revolved ring profile',
    [op('bushing', 'revolve', angle_deg=360,
        polygon=[[8, 0, 0], [14, 0, 0], [14, 0, 3], [10, 0, 3],
                 [10, 0, 20], [8, 0, 20]])])

add('w23_standoff_hex', 'bearing', 'Hex standoff with a through screw bore',
    [op('hex', 'prism', polygon=hexpts(10), vector=[0, 0, 12]),
     op('bore', 'hole', base='hex', diameter=2.6, depth=12, positions=[[0, 0, 12]])])

add('w23_washer_flat', 'bearing', 'Flat washer with a chamfered-looking raised rim',
    [op('disc', 'cylinder', radius=10, height=2.5),
     op('rim', 'cylinder', radius=10, height=1, at=[0, 0, 2.5]),
     op('blank', 'fuse', base='disc', tools=['rim']),
     op('bore', 'cylinder', radius=4.2, height=8, at=[0, 0, -1]),
     op('washer', 'cut', base='blank', tools=['bore'])])

add('w23_collar_split_clamp', 'bearing', 'Split shaft collar with a clamp slot and bore',
    [op('collar', 'cylinder', radius=12, height=10),
     op('bore', 'cylinder', radius=6, height=14, at=[0, 0, -2]),
     op('slot', 'box', size=[4, 20, 12], at=[-2, 0, -1]),
     op('clamped', 'cut', base='collar', tools=['bore', 'slot'])])

# ---------------- gridfinity-style bins ----------------
add('w23_bin_plain_open', 'bin', 'Plain open storage tray with three millimetre walls',
    [op('body', 'box', size=[60, 40, 20]),
     op('cavity', 'box', size=[54, 34, 18], at=[3, 3, 2]),
     op('bin', 'cut', base='body', tools=['cavity'])])

add('w23_bin_label_recess', 'bin', 'Open bin with a label recess in the front wall',
    [op('body', 'box', size=[80, 50, 30]),
     op('cavity', 'box', size=[74, 44, 28], at=[3, 3, 2]),
     op('label', 'box', size=[40, 2, 10], at=[20, -0.5, 16]),
     op('bin', 'cut', base='body', tools=['cavity', 'label'])])

add('w23_bin_two_sections', 'bin', 'Open bin divided into two sections',
    [op('body', 'box', size=[100, 60, 25]),
     op('cavity1', 'box', size=[46, 54, 23], at=[3, 3, 2]),
     op('cavity2', 'box', size=[46, 54, 23], at=[51, 3, 2]),
     op('bin', 'cut', base='body', tools=['cavity1', 'cavity2'])])

add('w23_bin_four_sections', 'bin', 'Open bin divided into four sections',
    [op('body', 'box', size=[100, 80, 30]),
     op('c1', 'box', size=[46, 36, 28], at=[3, 3, 2]),
     op('c2', 'box', size=[46, 36, 28], at=[51, 3, 2]),
     op('c3', 'box', size=[46, 36, 28], at=[3, 41, 2]),
     op('c4', 'box', size=[46, 36, 28], at=[51, 41, 2]),
     op('bin', 'cut', base='body', tools=['c1', 'c2', 'c3', 'c4'])])

add('w23_bin_grid_flange', 'bin', 'Storage bin with a wide bottom flange',
    [op('body', 'box', size=[80, 60, 24]),
     op('flange', 'box', size=[88, 68, 4], at=[-4, -4, 0]),
     op('blank', 'fuse', base='body', tools=['flange']),
     op('cavity', 'box', size=[74, 54, 22], at=[3, 3, 2]),
     op('bin', 'cut', base='blank', tools=['cavity'])])

add('w23_bin_vent_front', 'bin', 'Open bin with four round finger holes in the front wall',
    [op('body', 'box', size=[90, 50, 26]),
     op('cavity', 'box', size=[84, 44, 24], at=[3, 3, 2]),
     op('hollow', 'cut', base='body', tools=['cavity']),
     op('holes', 'hole', base='hollow', diameter=6, depth=6,
        positions=[[15, 0, 12], [35, 0, 12], [55, 0, 12], [75, 0, 12]], dir=[0, 1, 0])])

# ---------------- pegboard accessories ----------------
add('w23_peg_hook_ball', 'pegboard', 'Pegboard hook with one long peg and a ball tip',
    [op('plate', 'box', size=[36, 4, 36]),
     op('arm', 'cylinder', radius=4, height=34, at=[18, 3, 22], dir=[0, 1, 0]),
     op('ball', 'sphere', radius=5, at=[18, 36, 22]),
     op('body', 'fuse', base='plate', tools=['arm', 'ball']),
     op('screws', 'hole', base='body', diameter=4, depth=4,
        positions=[[9, 0, 8], [27, 0, 8]], dir=[0, 1, 0])])

add('w23_peg_hook_two_pegs', 'pegboard', 'Pegboard double peg hook with two round-tipped arms',
    [op('plate', 'box', size=[50, 4, 20]),
     op('a1', 'cylinder', radius=3, height=28, at=[15, 3, 10], dir=[0, 1, 0]),
     op('a2', 'cylinder', radius=3, height=28, at=[35, 3, 10], dir=[0, 1, 0]),
     op('t1', 'sphere', radius=4, at=[15, 30, 10]),
     op('t2', 'sphere', radius=4, at=[35, 30, 10]),
     op('body', 'fuse', base='plate', tools=['a1', 'a2', 't1', 't2']),
     op('screws', 'hole', base='body', diameter=3.5, depth=4,
        positions=[[8, 0, 15], [42, 0, 15]], dir=[0, 1, 0])])

add('w23_peg_shelf_plain', 'pegboard', 'Pegboard shelf with a flat shelf and back plate',
    [op('shelf', 'box', size=[50, 40, 4]),
     op('back', 'box', size=[50, 4, 30], at=[0, 0, 4]),
     op('brace', 'prism', polygon=[[0, 4, 4], [0, 30, 4], [0, 4, 20]],
        vector=[50, 0, 0]),
     op('body', 'fuse', base='shelf', tools=['back', 'brace']),
     op('holes', 'hole', base='body', diameter=4, depth=4,
        positions=[[10, 0, 26], [40, 0, 26]], dir=[0, 1, 0])])

add('w23_peg_tool_cup', 'pegboard', 'Pegboard tool cup with a back plate and open top',
    [op('cup', 'cylinder', radius=18, height=45, at=[20, 20, 0]),
     op('back', 'box', size=[40, 4, 30], at=[0, 0, 8]),
     op('body', 'fuse', base='cup', tools=['back']),
     op('hollow', 'cylinder', radius=15, height=45, at=[20, 20, 3]),
     op('cupped', 'cut', base='body', tools=['hollow']),
     op('holes', 'hole', base='cupped', diameter=4, depth=4,
        positions=[[10, 0, 30], [30, 0, 30]], dir=[0, 1, 0])])

add('w23_peg_bracket_l', 'pegboard', 'Pegboard L bracket with horizontal and vertical plates',
    [op('body', 'prism',
        polygon=[[0, 0, 0], [40, 0, 0], [40, 0, 4], [4, 0, 4], [4, 0, 34], [0, 0, 34]],
        vector=[0, 30, 0]),
     op('holes', 'hole', base='body', diameter=4, depth=4,
        positions=[[10, 15, 4], [32, 15, 4]])])

add('w23_peg_hook_ring', 'pegboard', 'Pegboard hook plate with a round hanging ring',
    [op('plate', 'box', size=[36, 4, 24]),
     op('ring', 'torus', radius1=9, radius2=2.5, at=[18, 4, 12], dir=[0, 1, 0]),
     op('body', 'fuse', base='plate', tools=['ring']),
     op('hole', 'hole', base='body', diameter=4, depth=4,
        positions=[[6, 0, 19]], dir=[0, 1, 0])])

# ---------------- planters ----------------
add('w23_planter_pot_drain', 'planter', 'Round plant pot with a hollow cone body and five drain holes',
    [op('outer', 'cone', radius1=22, radius2=30, height=60),
     op('inner', 'cone', radius1=18, radius2=26, height=62, at=[0, 0, 4]),
     op('hollow', 'cut', base='outer', tools=['inner']),
     op('drains', 'hole', base='hollow', diameter=4, depth=4,
        positions=[[0, 0, 0], [12, 0, 0], [-12, 0, 0], [0, 12, 0], [0, -12, 0]],
        dir=[0, 0, 1])])

add('w23_planter_saucer_round', 'planter', 'Round plant saucer with a low rim',
    [op('outer', 'cone', radius1=26, radius2=30, height=8),
     op('inner', 'cone', radius1=23, radius2=27, height=10, at=[0, 0, 2]),
     op('saucer', 'cut', base='outer', tools=['inner'])])

add('w23_planter_square_rim', 'planter', 'Square planter with a wide rim and four drain holes',
    [op('body', 'box', size=[70, 70, 55]),
     op('rim', 'box', size=[76, 76, 4], at=[-3, -3, 51]),
     op('blank', 'fuse', base='body', tools=['rim']),
     op('cavity', 'box', size=[64, 64, 60], at=[3, 3, 3]),
     op('hollow', 'cut', base='blank', tools=['cavity']),
     op('drains', 'hole', base='hollow', diameter=5, depth=3,
        positions=[[20, 20, 0], [50, 20, 0], [20, 50, 0], [50, 50, 0]],
        dir=[0, 0, 1])])

add('w23_planter_wall_trough', 'planter', 'Wall planter trough with two hanging holes',
    [op('body', 'box', size=[80, 26, 40]),
     op('cavity', 'box', size=[74, 20, 38], at=[3, 3, 2]),
     op('hollow', 'cut', base='body', tools=['cavity']),
     op('hangers', 'hole', base='hollow', diameter=5, depth=4,
        positions=[[15, 0, 32], [65, 0, 32]], dir=[0, 1, 0])])

add('w23_planter_rect_long', 'planter', 'Long rectangular planter trough with four drain holes',
    [op('body', 'box', size=[120, 36, 34]),
     op('cavity', 'box', size=[114, 30, 32], at=[3, 3, 2]),
     op('hollow', 'cut', base='body', tools=['cavity']),
     op('drains', 'hole', base='hollow', diameter=5, depth=2,
        positions=[[20, 18, 0], [45, 18, 0], [75, 18, 0], [100, 18, 0]],
        dir=[0, 0, 1])])

add('w23_planter_pot_rim', 'planter', 'Round plant pot with a thick rim and one drain hole',
    [op('body', 'cylinder', radius=26, height=50),
     op('rim', 'cylinder', radius=29, height=6, at=[0, 0, 44]),
     op('blank', 'fuse', base='body', tools=['rim']),
     op('inner', 'cylinder', radius=22, height=48, at=[0, 0, 4]),
     op('hollow', 'cut', base='blank', tools=['inner']),
     op('drain', 'hole', base='hollow', diameter=5, depth=4,
        positions=[[0, 0, 0]], dir=[0, 0, 1])])

# ---------------- household helpers ----------------
add('w23_coaster_round_recess', 'household', 'Round coaster with a recessed glass seat',
    [op('disc', 'cylinder', radius=45, height=6),
     op('recess', 'cylinder', radius=38, height=3, at=[0, 0, 4]),
     op('coaster', 'cut', base='disc', tools=['recess'])])

add('w23_soap_dish_drain', 'household', 'Soap dish with a recess and four drain slots',
    [op('body', 'box', size=[100, 60, 14]),
     op('recess', 'box', size=[90, 50, 11], at=[5, 5, 4]),
     op('dish', 'cut', base='body', tools=['recess']),
     op('s1', 'slot', base='dish', **{'from': [20, 30, 4], 'to': [20, 48, 4]}, width=4, depth=4),
     op('s2', 'slot', base='s1', **{'from': [50, 30, 4], 'to': [50, 48, 4]}, width=4, depth=4),
     op('s3', 'slot', base='s2', **{'from': [80, 30, 4], 'to': [80, 48, 4]}, width=4, depth=4)])

add('w23_sponge_holder_drain', 'household', 'Sponge holder tray with six drain holes and a front cutout',
    [op('body', 'box', size=[80, 50, 16]),
     op('cavity', 'box', size=[74, 44, 14], at=[3, 5, 2]),
     op('hollow', 'cut', base='body', tools=['cavity']),
     op('drains', 'hole', base='hollow', diameter=4, depth=2,
        positions=[[20, 15, 2], [35, 15, 2], [50, 15, 2], [65, 15, 2],
                   [20, 35, 2], [35, 35, 2], [50, 35, 2], [65, 35, 2]],
        dir=[0, 0, -1]),
     op('front_cut', 'box', size=[50, 8, 10], at=[15, 0, 8]),
     op('holder', 'cut', base='drains', tools=['front_cut'])])

add('w23_wall_hook_ball_double', 'household', 'Wall plate with two ball-ended pegs and two screw holes',
    [op('plate', 'box', size=[40, 4, 40]),
     op('p1', 'cylinder', radius=3.5, height=21, at=[12, 3, 30], dir=[0, 1, 0]),
     op('p2', 'cylinder', radius=3.5, height=21, at=[28, 3, 30], dir=[0, 1, 0]),
     op('b1', 'sphere', radius=4.5, at=[12, 25, 30]),
     op('b2', 'sphere', radius=4.5, at=[28, 25, 30]),
     op('body', 'fuse', base='plate', tools=['p1', 'p2', 'b1', 'b2']),
     op('screws', 'hole', base='body', diameter=4, depth=4,
        positions=[[10, 0, 10], [30, 0, 10]], dir=[0, 1, 0])])

add('w23_lid_gripper_cup', 'household', 'Jar lid gripper cup with a thin wall and floor',
    [op('outer', 'cylinder', radius=34, height=16),
     op('inner', 'cylinder', radius=30, height=20, at=[0, 0, 4]),
     op('cup', 'cut', base='outer', tools=['inner'])])

add('w23_card_holder_block', 'household', 'Card holder block with four thin vertical slots',
    [op('block', 'box', size=[60, 40, 10]),
     op('s1', 'slot', base='block', **{'from': [12, 10, 10], 'to': [12, 30, 10]}, width=2, depth=8),
     op('s2', 'slot', base='s1', **{'from': [24, 10, 10], 'to': [24, 30, 10]}, width=2, depth=8),
     op('s3', 'slot', base='s2', **{'from': [36, 10, 10], 'to': [36, 30, 10]}, width=2, depth=8),
     op('s4', 'slot', base='s3', **{'from': [48, 10, 10], 'to': [48, 30, 10]}, width=2, depth=8)])


def main():
    assert len(PARTS) == 60, len(PARTS)
    prompts = []
    for p in PARTS:
        ops = [dict(o) for o in p['ops']]
        for i, o in enumerate(ops, 1):
            o['line'] = i
        path = os.path.join(REC, p['name'] + '.json')
        with open(path, 'w', encoding='utf-8', newline='\n') as f:
            json.dump({'ops': ops, 'result': ops[-1]['id']}, f, indent=1)
            f.write('\n')
        prompts.append({'name': p['name'], 'category': p['category'], 'title': p['title']})
    with open(os.path.join(HERE, 'prompts.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump({'recipes': prompts}, f, indent=1)
        f.write('\n')
    counts = {}
    for p in prompts:
        counts[p['category']] = counts.get(p['category'], 0) + 1
    print('wrote %d recipes' % len(prompts), json.dumps(counts, sort_keys=True))


if __name__ == '__main__':
    main()
