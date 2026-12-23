"""Generate the 60 round-22 recipes and prompts.json.

Round 22 focuses on features hobbyists use that earlier rounds hit less:
sweep along a path, loft, revolve with arcs, linear/polar patterns of holes
and bosses, mirrored parts, threads, chamfer+fillet together, and shells.
Recipes are authored from docs/for-ai.md and docs/limits.md only.
"""
import json
import math
import os

HERE = os.path.dirname(os.path.abspath(__file__))
RECIPES = os.path.join(HERE, 'recipes')

SQ2 = math.sqrt(2.0)


def op(i, kind, **kw):
    d = {'id': kw.pop('id'), 'line': i, 'op': kind}
    d.update(kw)
    return d


def write(name, title, category, prompt, ops):
    rec = {'ops': ops, 'result': ops[-1]['id']}
    with open(os.path.join(RECIPES, name + '.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(rec, f, indent=1)
        f.write('\n')
    return {'name': name, 'title': title, 'category': category, 'prompt': prompt}


def circ_xy(r, z, cx=0.0, cy=0.0):
    return [[cx - r, cy, z], {'arc_through': [cx, cy - r, z]},
            [cx + r, cy, z], {'arc_through': [cx, cy + r, z]}]


def rsq(h, z, cx=0.0, cy=0.0):
    return [[cx - h, cy - h, z], [cx + h, cy - h, z],
            [cx + h, cy + h, z], [cx - h, cy + h, z]]


def rot_sq(h, z, deg, cx=0.0, cy=0.0):
    a = math.radians(deg)
    c, s = math.cos(a), math.sin(a)
    out = []
    for x, y in [(-h, -h), (h, -h), (h, h), (-h, h)]:
        out.append([cx + x * c - y * s, cy + x * s + y * c, z])
    return out


def ngon(n, r, z, rot_deg=0.0):
    out = []
    for k in range(n):
        a = math.radians(rot_deg) + 2 * math.pi * k / n
        out.append([r * math.cos(a), r * math.sin(a), z])
    return out


def circle_profile(r):
    return [[-r, 0, 0], {'arc_through': [0, -r, 0]},
            [r, 0, 0], {'arc_through': [0, r, 0]}]


def full_circle_path_xz(R):
    return [[R, 0, 0], {'arc_through': [0, 0, R]},
            [-R, 0, 0], {'arc_through': [0, 0, -R]}, [R, 0, 0]]


def build_all():
    os.makedirs(RECIPES, exist_ok=True)
    out = []

    # ---------------- sweep (10) ----------------
    out.append(write(
        'w22_exhaust_pipe_mitred_elbow',
        'Exhaust pipe elbow: hollow round pipe with a 90 degree mitred bend',
        'sweep',
        'Hollow pipe elbow, outer radius 8 mm and 2 mm wall, rising 50 mm then turning 90 degrees along +X for 40 mm with a sharp mitred elbow.',
        [op(1, 'sweep', id='elbow', profile=circle_profile(8),
            holes=[circle_profile(6)],
            path=[[0, 0, 0], [0, 0, 50], [40, 0, 50]])]))
    out.append(write(
        'w22_twin_bend_pipe',
        'Twin-bend pipe: round pipe with two square mitred bends',
        'sweep',
        'Solid round pipe radius 4 mm with two sharp 90 degree bends: up 30, right 25, up 25.',
        [op(1, 'sweep', id='pipe', profile=circle_profile(4),
            path=[[0, 0, 0], [0, 0, 30], [25, 0, 30], [25, 0, 60]])]))
    out.append(write(
        'w22_handle_s_bend',
        'S-bend grab handle: round bar with two tangent quarter arcs',
        'sweep',
        'Round bar radius 3 mm bent into an S: straight up 20 mm, a quarter arc curving toward +X with 10 mm centre-line radius, an opposite quarter arc, then straight up 30 mm.',
        [op(1, 'sweep', id='handle', profile=circle_profile(3),
            path=[[0, 0, 0], [0, 0, 20],
                  {'arc_through': [10 - 10 / SQ2, 0, 20 + 10 / SQ2]},
                  [10, 0, 30],
                  {'arc_through': [10 + 10 / SQ2, 0, 40 - 10 / SQ2]},
                  [20, 0, 40], [20, 0, 70]])]))
    out.append(write(
        'w22_quarter_arc_hollow_spout',
        'Quarter-arc hollow spout: bent tube with a tangent circular arc',
        'sweep',
        'Hollow tube with outer radius 6 mm and 2 mm wall following a quarter circle of 15 mm centre-line radius in the XZ plane.',
        [op(1, 'sweep', id='spout', profile=circle_profile(6),
            holes=[circle_profile(4)],
            path=[[0, 0, 0],
                  {'arc_through': [15 - 15 / SQ2, 0, 15 / SQ2]},
                  [15, 0, 15]])]))
    out.append(write(
        'w22_rectangular_loop_pull',
        'Rectangular loop drawer pull: closed round bar ring with mitred corners',
        'sweep',
        'Closed rectangular loop of 4 mm diameter round bar, 40 mm wide and 30 mm tall in the XZ plane, with sharp mitred corners and no end caps.',
        [op(1, 'sweep', id='pull', profile=circle_profile(2),
            path=[[0, 0, 0], [0, 0, 30], [40, 0, 30], [40, 0, 0], [0, 0, 0]])]))
    out.append(write(
        'w22_wall_coat_hook_arc',
        'Wall coat hook: straight shank, quarter arc, straight arm',
        'sweep',
        'Wall hook made of 5 mm diameter round bar: rises 15 mm, bends through a tangent quarter arc of 8 mm radius toward +X, then runs straight 15 mm horizontally.',
        [op(1, 'sweep', id='hook', profile=circle_profile(2.5),
            path=[[0, 0, 0], [0, 0, 15],
                  {'arc_through': [8 - 8 / SQ2, 0, 15 + 8 / SQ2]},
                  [8, 0, 23], [23, 0, 23]])]))
    out.append(write(
        'w22_twisted_handle_bar',
        'Twisted handle bar: rectangular bar swept with a 90 degree twist',
        'sweep',
        'Rectangular bar 8 by 4 mm, 40 mm long, extruded straight along +Z with a linear 90 degree twist.',
        [op(1, 'sweep', id='bar',
            profile=[[-4, -2, 0], [4, -2, 0], [4, 2, 0], [-4, 2, 0]],
            path=[[0, 0, 0], [0, 0, 40]], twist_deg=90)]))
    out.append(write(
        'w22_torus_ring_handle',
        'Ring handle: rectangular profile swept round a full-circle path',
        'sweep',
        'Drawer ring handle: a 4 by 4 mm rectangular section swept once around a full circle of 20 mm radius in the XZ plane, giving a 40 mm outside diameter ring 4 mm thick.',
        [op(1, 'sweep', id='ring',
            profile=[[18, -2, 0], [22, -2, 0], [22, 2, 0], [18, 2, 0]],
            path=full_circle_path_xz(20))]))
    out.append(write(
        'w22_mitred_hex_drain_spout',
        'Hexagonal drain spout: hexagonal profile along a mitred polyline',
        'sweep',
        'Hexagonal spout with 10 mm circumradius, extruded 30 mm along +Z and then mitred 90 degrees along +X for 20 mm.',
        [op(1, 'sweep', id='spout',
            profile=ngon(6, 10, 0),
            path=[[0, 0, 0], [0, 0, 30], [20, 0, 30]])]))
    out.append(write(
        'w22_twisted_hex_lamp_stem',
        'Twisted hexagonal lamp stem: hexagonal bar with a 60 degree twist',
        'sweep',
        'Hexagonal bar with 8 mm circumradius and 30 mm length along +Z with a linear 60 degree twist.',
        [op(1, 'sweep', id='stem', profile=ngon(6, 8, 0),
            path=[[0, 0, 0], [0, 0, 30]], twist_deg=60)]))

    # ---------------- loft (10) ----------------
    out.append(write(
        'w22_square_to_round_duct',
        'Square-to-round duct adapter: loft from a square to a circle',
        'loft',
        'Adapter lofting from a 40 mm square at z=0 to a 30 mm diameter circle centred over it at z=40.',
        [op(1, 'loft', id='duct', ruled=True,
            sections=[rsq(20, 0), circ_xy(15, 40)])]))
    out.append(write(
        'w22_round_to_square_adapter',
        'Round-to-square adapter: circle at the bottom, square at the top',
        'loft',
        'Adapter lofting from a 36 mm diameter circle at z=0 to a 30 mm square at z=30.',
        [op(1, 'loft', id='adapter', ruled=True,
            sections=[circ_xy(18, 0), rsq(15, 30)])]))
    out.append(write(
        'w22_solid_funnel_blank',
        'Funnel blank: ruled loft through three coaxial circles',
        'loft',
        'Solid funnel-shaped blank: 50 mm diameter at z=0, 16 mm at z=35, 12 mm at z=50, ruled bands.',
        [op(1, 'loft', id='funnel', ruled=True,
            sections=[circ_xy(25, 0), circ_xy(8, 35), circ_xy(6, 50)])]))
    out.append(write(
        'w22_vase_smooth_round_loft',
        'Smooth round vase: four-circle smooth loft',
        'loft',
        'Solid vase profile lofted smoothly through circles: radius 20 at z=0, 28 at z=20, 14 at z=55, and 18 at z=80.',
        [op(1, 'loft', id='vase', ruled=False,
            sections=[circ_xy(20, 0), circ_xy(28, 20), circ_xy(14, 55), circ_xy(18, 80)])]))
    out.append(write(
        'w22_pendant_lamp_smooth_square',
        'Pendant lamp shade: smooth loft through four square sections',
        'loft',
        'Smooth lofted square lamp shade: 30 mm square at z=0, 45 mm at z=15, 20 mm at z=45, and 35 mm at z=70.',
        [op(1, 'loft', id='shade', ruled=False,
            sections=[rsq(15, 0), rsq(22.5, 15), rsq(10, 45), rsq(17.5, 70)])]))
    out.append(write(
        'w22_offset_circle_transition_loft',
        'Offset transition duct: shifted circles in a ruled loft',
        'loft',
        'Transition duct lofted through three circles: radius 12 centred at (0,0,0), radius 8 centred at (10,5,25), radius 6 centred at (10,5,50).',
        [op(1, 'loft', id='duct', ruled=True,
            sections=[circ_xy(12, 0, 0, 0), circ_xy(8, 25, 10, 5), circ_xy(6, 50, 10, 5)])]))
    out.append(write(
        'w22_square_twist_loft',
        'Twisted square column: loft through three rotated squares',
        'loft',
        '20 mm square column lofted ruled through a square at z=0, the same square turned 30 degrees at z=20, and turned 60 degrees at z=40.',
        [op(1, 'loft', id='column', ruled=True,
            sections=[rot_sq(10, 0, 0), rot_sq(10, 20, 30), rot_sq(10, 40, 60)])]))
    out.append(write(
        'w22_rectangular_hopper_loft',
        'Rectangular hopper: ruled loft through three shrinking rectangles',
        'loft',
        'Hopper lofted through three rectangles: 60x40 at z=0, 50x30 shifted to centre (5,0) at z=20, and 40x20 centred at (5,0) at z=40.',
        [op(1, 'loft', id='hopper', ruled=True,
            sections=[[[0, 0, 0], [60, 0, 0], [60, 40, 0], [0, 40, 0]],
                      [[5, 5, 20], [55, 5, 20], [55, 35, 20], [5, 35, 20]],
                      [[5, 10, 40], [45, 10, 40], [45, 30, 40], [5, 30, 40]]])]))
    out.append(write(
        'w22_stepped_post_loft',
        'Stepped round post: coaxial circle loft with a cone and a cylinder band',
        'loft',
        'Solid post: 24 mm diameter at z=0 tapering to 18 mm at z=15, then straight at 18 mm to z=30.',
        [op(1, 'loft', id='post', ruled=True,
            sections=[circ_xy(12, 0), circ_xy(9, 15), circ_xy(9, 30)])]))
    out.append(write(
        'w22_hex_tower_smooth_loft',
        'Hexagonal tower: smooth loft through three hexagonal sections',
        'loft',
        'Smooth lofted hexagonal tower: 20 mm circumradius at z=0, 12 mm at z=30, and 15 mm at z=50.',
        [op(1, 'loft', id='tower', ruled=False,
            sections=[ngon(6, 20, 0), ngon(6, 12, 30), ngon(6, 15, 50)])]))

    # ---------------- revolve with arcs (8) ----------------
    out.append(write(
        'w22_arc_dome_cover',
        'Arc dome cover: revolved profile with a circular-arc dome',
        'revolve_arc',
        'Dome cover: 40 mm diameter base, a straight 6 mm wall, then a quarter-circle dome of radius 20 to the axis at height 26.',
        [op(1, 'revolve', id='cover', angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[0, 0, 0], [20, 0, 0], [20, 0, 6],
                     {'arc_through': [20 / SQ2, 0, 6 + 20 / SQ2]},
                     [0, 0, 26]])]))
    out.append(write(
        'w22_arc_bowl_thick_wall',
        'Arc bowl: revolved bowl with circular-arc outer and inner walls',
        'revolve_arc',
        'Thick-walled bowl 56 mm across and 20 mm high: 40 mm foot, an arc outer wall, a 3 mm rim, and an arc inner wall down to a 4 mm floor.',
        [op(1, 'revolve', id='bowl', angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[0, 0, 0], [20, 0, 0], [20, 0, 4],
                     {'arc_through': [26, 0, 8]}, [28, 0, 18], [28, 0, 20],
                     [25, 0, 20], {'arc_through': [20, 0, 12]}, [18, 0, 4], [0, 0, 4]])]))
    out.append(write(
        'w22_arc_bulge_lamp_base',
        'Bulged lamp base: revolved profile with a convex arc side',
        'revolve_arc',
        'Lamp base: 44 mm diameter flat foot with a straight 12 mm wall, an arc bulge then taper to 16 mm diameter at height 45, and a 20 mm top collar 5 mm tall.',
        [op(1, 'revolve', id='base', angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[0, 0, 0], [22, 0, 0], [22, 0, 12],
                     {'arc_through': [24, 0, 17]}, [18, 0, 26], [8, 0, 45],
                     [10, 0, 45], [10, 0, 50], [0, 0, 50]])]))
    out.append(write(
        'w22_partial_revolve_arc_handle',
        'Half-ring handle: 180 degree revolve of a rounded ring section',
        'revolve_arc',
        'Half ring handle: a section from radius 20 to 30 mm, 8 mm tall with a bulging circular outer side, revolved 180 degrees about the Z axis.',
        [op(1, 'revolve', id='handle', angle_deg=180, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[20, 0, 0], [30, 0, 0],
                     {'arc_through': [32, 0, 4]}, [30, 0, 8], [20, 0, 8]])]))
    out.append(write(
        'w22_revolve_arc_knob_grip',
        'Arc-profile knob: revolved knob with a flared arc grip',
        'revolve_arc',
        'Knob: 32 mm diameter flat base 5 mm tall, an arc bulge swelling to 38 mm and back to 32 mm diameter at height 15, and a hemispherical dome of radius 16 to the axis at height 31.',
        [op(1, 'revolve', id='knob', angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[0, 0, 0], [16, 0, 0], [16, 0, 5],
                     {'arc_through': [19, 0, 10]}, [16, 0, 15],
                     {'arc_through': [16 / SQ2, 0, 15 + 16 / SQ2]}, [0, 0, 31]])]))
    out.append(write(
        'w22_revolve_arc_pulley_groove',
        'Semicircular-groove pulley: revolved profile with an arc belt groove and bore',
        'revolve_arc',
        'Pulley 60 mm diameter and 28 mm tall with a 16 mm central bore and a semicircular belt groove of radius 6 mm cut around the middle of the rim at radius 24 mm.',
        [op(1, 'revolve', id='blank', angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[0, 0, 0], [30, 0, 0], [30, 0, 8],
                     {'arc_through': [24, 0, 14]}, [30, 0, 20], [30, 0, 28], [0, 0, 28]]),
         op(2, 'cylinder', id='bore', radius=8, height=40, at=[0, 0, -1]),
         op(3, 'cut', id='pulley', base='blank', tools=['bore'])]))
    out.append(write(
        'w22_revolve_arc_spun_cup',
        'Spun cup: revolved thick cup with arc outer and inner walls',
        'revolve_arc',
        'Thick cup 48 mm across and 34 mm tall: a rounded outer bottom arc, straight 2 mm wall, a flared rounded lip arc to 48 mm, and a 4 mm floor.',
        [op(1, 'revolve', id='cup', angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[0, 0, 0], [14, 0, 0],
                     {'arc_through': [14 + 6 / SQ2, 0, 6 - 6 / SQ2]},
                     [20, 0, 6], [20, 0, 30],
                     {'arc_through': [20 + 4 / SQ2, 0, 34 - 4 / SQ2]},
                     [24, 0, 34], [18, 0, 34], [18, 0, 4], [0, 0, 4]])]))
    out.append(write(
        'w22_revolve_arc_finial',
        'Decorative finial: revolved lamp finial with stacked arcs',
        'revolve_arc',
        'Lamp finial: 20 mm diameter base 4 mm tall, an arc swelling to 26 mm and narrowing back to 20 mm at height 12, then a hemispherical cap of radius 10 to the axis at height 22.',
        [op(1, 'revolve', id='finial', angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1],
            polygon=[[0, 0, 0], [10, 0, 0], [10, 0, 4],
                     {'arc_through': [13, 0, 8]}, [10, 0, 12],
                     {'arc_through': [10 / SQ2, 0, 12 + 10 / SQ2]}, [0, 0, 22]])]))

    # ---------------- patterns (10) ----------------
    out.append(write(
        'w22_vent_grille_linear_holes',
        'Vent grille strip: linear pattern of eight through holes',
        'pattern',
        'Vent strip 90x40x6 mm with eight 5 mm through holes in a row at y=20, from x=10 to x=80 in 10 mm steps.',
        [op(1, 'box', id='plate', size=[90, 40, 6]),
         op(2, 'cylinder', id='hole', radius=2.5, height=8, at=[10, 20, -1]),
         op(3, 'linear', id='grille', base='plate', tool='hole', count=8,
            step=[10, 0, 0], mode='cut')]))
    out.append(write(
        'w22_boss_row_linear_fuse',
        'Standoff rail: linear pattern of six fused cylindrical bosses',
        'pattern',
        'Rail 80x30x5 mm with six 7 mm diameter bosses 7 mm tall in a row at y=15, from x=10 to x=70 in 12 mm steps.',
        [op(1, 'box', id='rail', size=[80, 30, 5]),
         op(2, 'cylinder', id='boss', radius=3.5, height=7, at=[10, 15, 5]),
         op(3, 'linear', id='rail_bosses', base='rail', tool='boss', count=6,
            step=[12, 0, 0], mode='fuse')]))
    out.append(write(
        'w22_polar_holes_flange',
        'Bolt-circle flange: polar pattern of six through holes',
        'pattern',
        'Flange disc 80 mm diameter and 8 mm thick with six 6 mm through holes on a 56 mm bolt circle, equally spaced all the way round.',
        [op(1, 'cylinder', id='disc', radius=40, height=8),
         op(2, 'cylinder', id='hole', radius=3, height=10, at=[28, 0, -1]),
         op(3, 'polar', id='flange', base='disc', tool='hole', count=6,
            angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1], mode='cut')]))
    out.append(write(
        'w22_polar_bosses_hub',
        'Clutch hub: polar pattern of eight fused bosses on a disc',
        'pattern',
        'Clutch plate 70 mm diameter and 8 mm thick with eight 8 mm diameter bosses 10 mm tall on a 50 mm bolt circle, equally spaced all the way round.',
        [op(1, 'cylinder', id='disc', radius=35, height=8),
         op(2, 'cylinder', id='boss', radius=4, height=10, at=[25, 0, 8]),
         op(3, 'polar', id='hub', base='disc', tool='boss', count=8,
            angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1], mode='fuse')]))
    out.append(write(
        'w22_polar_partial_arc_levers',
        'Indexing plate: polar pattern of five holes over 180 degrees',
        'pattern',
        'Indexing plate 60 mm diameter and 5 mm thick with five 5 mm through holes on a 40 mm bolt circle over a 180 degree arc, including both ends.',
        [op(1, 'cylinder', id='disc', radius=30, height=5),
         op(2, 'cylinder', id='hole', radius=2.5, height=8, at=[20, 0, -1]),
         op(3, 'polar', id='plate', base='disc', tool='hole', count=5,
            angle_deg=180, at=[0, 0, 0], dir=[0, 0, 1], mode='cut')]))
    out.append(write(
        'w22_dual_pattern_filter_plate',
        'Dual-pattern filter plate: linear centre holes and a polar outer ring',
        'pattern',
        'Filter plate 80 mm diameter and 6 mm thick with three 8 mm centre holes at x=-10, 0, 10 and six 4 mm holes on a 56 mm bolt circle equally spaced all the way round.',
        [op(1, 'cylinder', id='disc', radius=40, height=6),
         op(2, 'cylinder', id='centre_hole', radius=4, height=8, at=[-10, 0, -1]),
         op(3, 'linear', id='centre_row', base='disc', tool='centre_hole', count=3,
            step=[10, 0, 0], mode='cut'),
         op(4, 'cylinder', id='ring_hole', radius=2, height=8, at=[28, 0, -1]),
         op(5, 'polar', id='plate', base='centre_row', tool='ring_hole', count=6,
            angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1], mode='cut')]))
    out.append(write(
        'w22_linear_square_pockets',
        'Cable raceway cover: linear pattern of six square through pockets',
        'pattern',
        'Cover plate 100x30x10 mm with six 8x14 mm rectangular through openings at y=8 to 22, starting at x=8 and stepping 15 mm along X.',
        [op(1, 'box', id='plate', size=[100, 30, 10]),
         op(2, 'box', id='pocket', size=[8, 14, 12], at=[8, 8, -1]),
         op(3, 'linear', id='cover', base='plate', tool='pocket', count=6,
            step=[15, 0, 0], mode='cut')]))
    out.append(write(
        'w22_polar_radial_ribs_vase',
        'Ribbed grip sleeve: polar pattern of twelve radial box ribs',
        'pattern',
        'Grip sleeve: a 56 mm diameter cylinder 40 mm tall with twelve 3 mm wide ribs 6 mm out from radius 25 mm, equally spaced all the way round.',
        [op(1, 'cylinder', id='core', radius=28, height=40),
         op(2, 'box', id='rib', size=[6, 3, 40], at=[25, -1.5, 0]),
         op(3, 'polar', id='sleeve', base='core', tool='rib', count=12,
            angle_deg=360, at=[0, 0, 0], dir=[0, 0, 1], mode='fuse')]))
    out.append(write(
        'w22_linear_prism_fins_heatsink',
        'Heat sink: linear pattern of trapezoidal prism fins',
        'pattern',
        'Heat sink base 90x40x5 mm with six trapezoidal fins 2 mm thick, 12 mm apart, rising from z=5 to z=20 and tapering from 36 mm to 30 mm wide.',
        [op(1, 'box', id='base', size=[90, 40, 5]),
         op(2, 'prism', id='fin', vector=[2, 0, 0],
            polygon=[[8, 2, 5], [8, 38, 5], [8, 35, 20], [8, 5, 20]]),
         op(3, 'linear', id='heatsink', base='base', tool='fin', count=6,
            step=[12, 0, 0], mode='fuse')]))
    out.append(write(
        'w22_linear_countersunk_strip',
        'Countersunk rail: linear patterns of pilot holes and conical countersinks',
        'pattern',
        'Rail 100x30x8 mm with six 4 mm through holes every 14 mm from x=12, each with a 8 mm diameter 90 degree countersink from the top face.',
        [op(1, 'box', id='rail', size=[100, 30, 8]),
         op(2, 'cylinder', id='pilot', radius=2, height=10, at=[12, 15, -1]),
         op(3, 'linear', id='pilots', base='rail', tool='pilot', count=6,
            step=[14, 0, 0], mode='cut'),
         op(4, 'cone', id='sink', radius1=0, radius2=4, height=4, at=[12, 15, 4]),
         op(5, 'linear', id='strip', base='pilots', tool='sink', count=6,
            step=[14, 0, 0], mode='cut')]))

    # ---------------- mirror (6) ----------------
    out.append(write(
        'w22_mirror_left_bracket_hand',
        'Left-hand L bracket: mirrored whole shape',
        'mirror',
        'L bracket 30 mm wide: a 5x20x30 upright, a 20x20x5 foot at its base, mirrored across the YZ plane to make the opposite hand.',
        [op(1, 'box', id='upright', size=[5, 20, 30]),
         op(2, 'box', id='foot', size=[20, 20, 5], at=[0, 0, 0]),
         op(3, 'fuse', id='right', base='upright', tools=['foot']),
         op(4, 'mirror', id='left', base='right', at=[0, 0, 0], normal=[1, 0, 0])]))
    out.append(write(
        'w22_mirror_tool_bosses_dual',
        'Dual-post plate: mirrored pair of fused bosses',
        'mirror',
        'Plate 100x40x6 mm with two 10 mm diameter bosses 10 mm tall at y=20, mirrored across the plane x=50 so they sit at x=20 and x=80.',
        [op(1, 'box', id='plate', size=[100, 40, 6]),
         op(2, 'cylinder', id='boss', radius=5, height=10, at=[20, 20, 6]),
         op(3, 'mirror', id='dual', base='plate', tool='boss', at=[50, 0, 0],
            normal=[1, 0, 0], mode='fuse')]))
    out.append(write(
        'w22_mirror_angled_gusset',
        'Angle gusset: whole-shape mirror across the XZ plane',
        'mirror',
        'Angle bracket: a 24x8x6 horizontal leg and a 6x8x18 upright at its end, mirrored across the plane y=0 to make the left-hand version.',
        [op(1, 'box', id='leg', size=[24, 8, 6]),
         op(2, 'box', id='web', size=[6, 8, 18], at=[0, 0, 6]),
         op(3, 'fuse', id='right', base='leg', tools=['web']),
         op(4, 'mirror', id='left', base='right', at=[0, 0, 0], normal=[0, 1, 0])]))
    out.append(write(
        'w22_mirror_v_notch_bar',
        'Twin V-notch bar: mirrored pair of prism cuts',
        'mirror',
        'Bar 90x30x8 mm with two V notches 10 mm wide and 6 mm deep in its top face at x=25 and x=65.',
        [op(1, 'box', id='bar', size=[90, 30, 8]),
         op(2, 'prism', id='notch', vector=[0, 30, 0],
            polygon=[[20, 0, 10], [30, 0, 10], [25, 0, 2]]),
         op(3, 'mirror', id='notched', base='bar', tool='notch',
            at=[45, 0, 0], normal=[1, 0, 0], mode='cut')]))
    out.append(write(
        'w22_mirror_hinge_leaf_holes',
        'Hinge leaf: mirrored pair of mounting holes',
        'mirror',
        'Hinge leaf plate 40x60x5 mm with two 6 mm mounting holes at x=20, y=5 and y=15, mirrored across y=10.',
        [op(1, 'box', id='plate', size=[40, 60, 5]),
         op(2, 'cylinder', id='hole', radius=3, height=7, at=[20, 15, -1]),
         op(3, 'mirror', id='leaf', base='plate', tool='hole',
            at=[0, 10, 0], normal=[0, 1, 0], mode='cut')]))
    out.append(write(
        'w22_mirror_tool_box_pockets',
        'Paired pocket block: mirrored pair of rectangular cuts',
        'mirror',
        'Block 80x40x10 mm with two 10x10 mm square through pockets at x=10 to 20 and x=60 to 70, y=15 to 25.',
        [op(1, 'box', id='block', size=[80, 40, 10]),
         op(2, 'box', id='pocket', size=[10, 10, 12], at=[10, 15, -1]),
         op(3, 'mirror', id='part', base='block', tool='pocket',
            at=[40, 0, 0], normal=[1, 0, 0], mode='cut')]))

    # ---------------- thread (6) ----------------
    out.append(write(
        'w22_thread_m10_bolt_shaft',
        'M10 bolt shaft: 25 mm plain cylinder with an ISO V thread',
        'thread',
        'Plain 10 mm diameter cylinder 25 mm tall, threaded over its full height with a 1.5 mm pitch ISO 60 degree V thread 0.92 mm deep.',
        [op(1, 'cylinder', id='blank', radius=5, height=25),
         op(2, 'thread', id='shaft', base='blank', pitch=1.5, depth=0.92,
            profile='iso', hand='right')]))
    out.append(write(
        'w22_thread_square_lead_screw',
        'Square-thread lead screw: 12 mm shaft with a square helical groove',
        'thread',
        'Plain 12 mm diameter cylinder 40 mm tall with a square-profile thread, 4 mm pitch and 1.2 mm deep.',
        [op(1, 'cylinder', id='blank', radius=6, height=40),
         op(2, 'thread', id='screw', base='blank', pitch=4, depth=1.2,
            profile='square')]))
    out.append(write(
        'w22_thread_left_hand_spindle',
        'Left-hand spindle: 8 mm shaft with a left-hand ISO thread',
        'thread',
        'Plain 8 mm diameter cylinder 20 mm tall with a left-hand ISO 60 degree V thread, 1 mm pitch and 0.54 mm deep.',
        [op(1, 'cylinder', id='blank', radius=4, height=20),
         op(2, 'thread', id='spindle', base='blank', pitch=1.0, depth=0.54,
            hand='left', profile='iso')]))
    out.append(write(
        'w22_thread_internal_nut_sleeve',
        'Threaded nut sleeve: internal ISO thread in a 20 mm tube bore',
        'thread',
        'Tube 20 mm outside diameter, 12 mm tall and 12 mm bore diameter, with an internal ISO 60 degree thread of 1.25 mm pitch and 0.7 mm depth.',
        [op(1, 'cylinder', id='blank', radius=10, height=12),
         op(2, 'cylinder', id='bore', radius=6, height=14, at=[0, 0, -1]),
         op(3, 'cut', id='sleeve', base='blank', tools=['bore']),
         op(4, 'thread', id='nut', base='sleeve', pitch=1.25, depth=0.7,
            internal=True, profile='iso')]))
    out.append(write(
        'w22_thread_partial_length_shoulder',
        'Shouldered stud: 18 mm of ISO thread on a 30 mm plain shaft',
        'thread',
        'Plain 10 mm diameter cylinder 30 mm tall, threaded from the low end over the first 18 mm only, with 1.25 mm pitch and 0.72 mm depth ISO 60 degree V thread.',
        [op(1, 'cylinder', id='blank', radius=5, height=30),
         op(2, 'thread', id='stud', base='blank', pitch=1.25, depth=0.72,
            length=18, profile='iso')]))
    out.append(write(
        'w22_thread_internal_coupling_long',
        'Long threaded coupling: internal thread through a 28 mm tube',
        'thread',
        'Coupling 28 mm outside diameter, 25 mm tall and 16 mm bore diameter, with an internal ISO 60 degree thread of 1.75 mm pitch and 0.95 mm depth over its full height.',
        [op(1, 'cylinder', id='blank', radius=14, height=25),
         op(2, 'cylinder', id='bore', radius=8, height=27, at=[0, 0, -1]),
         op(3, 'cut', id='tube', base='blank', tools=['bore']),
         op(4, 'thread', id='coupling', base='tube', pitch=1.75, depth=0.95,
            internal=True, profile='iso')]))

    # ---------------- chamfer + fillet together (5) ----------------
    out.append(write(
        'w22_blend_rounded_box_chamfer_rim',
        'Rounded box with a chamfered top rim: fillet vertical edges then chamfer',
        'blend',
        'Block 40x30x20 mm with its four vertical edges rounded at 4 mm and then every edge of the top face chamfered 2 mm.',
        [op(1, 'box', id='block', size=[40, 30, 20]),
         op(2, 'fillet', id='rounded', base='block', radius=4,
            edges=[{'near': [0, 0, 10]}, {'near': [40, 0, 10]},
                   {'near': [40, 30, 10]}, {'near': [0, 30, 10]}]),
         op(3, 'chamfer', id='part', base='rounded', distance=2,
            edges=[{'face': [20, 15, 20]}])]))
    out.append(write(
        'w22_blend_base_fillet_top_chamfer_plate',
        'Plate with a filleted base and chamfered top edge',
        'blend',
        'Plate 60x40x12 mm with all four bottom edges rounded at 5 mm and all four top edges chamfered 1.5 mm.',
        [op(1, 'box', id='plate', size=[60, 40, 12]),
         op(2, 'fillet', id='base_round', base='plate', radius=5,
            edges=[{'face': [30, 20, 0]}]),
         op(3, 'chamfer', id='part', base='base_round', distance=1.5,
            edges=[{'face': [30, 20, 12]}])]))
    out.append(write(
        'w22_blend_stepped_shaft_fillet_chamfer',
        'Stepped shaft: filleted neck and chamfered top rim',
        'blend',
        'Stepped shaft: a 20 mm diameter, 20 mm long lower cylinder with a coaxial 12 mm diameter, 30 mm long upper cylinder; fillet the concave neck circle at radius 2 mm and chamfer the top rim 1 mm.',
        [op(1, 'cylinder', id='lower', radius=10, height=20),
         op(2, 'cylinder', id='upper', radius=6, height=30, at=[0, 0, 20]),
         op(3, 'fuse', id='blank', base='lower', tools=['upper']),
         op(4, 'fillet', id='neck', base='blank', radius=2,
            edges=[{'near': [6, 0, 20]}]),
         op(5, 'chamfer', id='shaft', base='neck', distance=1,
            edges=[{'near': [6, 0, 50]}])]))
    out.append(write(
        'w22_blend_hex_prism_fillet_chamfer',
        'Hexagonal post: filleted vertical edges and chamfered top rim',
        'blend',
        'Hexagonal prism 24 mm across corners and 15 mm tall with all six vertical edges rounded at 1.5 mm and then the whole top rim chamfered 1 mm.',
        [op(1, 'prism', id='hex', vector=[0, 0, 15], polygon=ngon(6, 12, 0)),
         op(2, 'fillet', id='rounded', base='hex', radius=1.5,
            edges=[{'near': [12, 0, 7.5]}, {'near': [6, 6 * math.sqrt(3), 7.5]},
                   {'near': [-6, 6 * math.sqrt(3), 7.5]}, {'near': [-12, 0, 7.5]},
                   {'near': [-6, -6 * math.sqrt(3), 7.5]}, {'near': [6, -6 * math.sqrt(3), 7.5]}]),
         op(3, 'chamfer', id='part', base='rounded', distance=1,
            edges=[{'face': [0, 0, 15]}])]))
    out.append(write(
        'w22_blend_l_bracket_fillet_chamfer',
        'L bracket: filleted inside corner and chamfered upright top',
        'blend',
        'L bracket with a 40x30x6 mm base and a 6x30x35 mm upright at one end, its inside concave corner rounded at 3 mm and every edge of the upright top chamfered 1 mm.',
        [op(1, 'box', id='base', size=[40, 30, 6]),
         op(2, 'box', id='upright', size=[6, 30, 35], at=[0, 0, 6]),
         op(3, 'fuse', id='blank', base='base', tools=['upright']),
         op(4, 'fillet', id='inside', base='blank', radius=3,
            edges=[{'near': [6, 15, 6]}]),
         op(5, 'chamfer', id='bracket', base='inside', distance=1,
            edges=[{'face': [3, 15, 41]}])]))

    # ---------------- shell (5) ----------------
    out.append(write(
        'w22_shell_open_tray',
        'Open-top tray: shelled box with the top face open',
        'shell',
        'Open-top tray 60x40x20 mm with 2 mm walls and floor.',
        [op(1, 'box', id='block', size=[60, 40, 20]),
         op(2, 'shell', id='tray', base='block', thickness=2,
            open_faces=[{'near': [30, 20, 20]}])]))
    out.append(write(
        'w22_shell_cylindrical_cup',
        'Cylindrical cup: shelled cylinder with the top open',
        'shell',
        'Cup 50 mm diameter and 50 mm tall with 2.5 mm walls and a solid floor.',
        [op(1, 'cylinder', id='block', radius=25, height=50),
         op(2, 'shell', id='cup', base='block', thickness=2.5,
            open_faces=[{'near': [0, 0, 50]}])]))
    out.append(write(
        'w22_shell_cone_funnel_cup',
        'Conical funnel cup: shelled cone with the top open',
        'shell',
        'Conical cup 60 mm diameter at the bottom, 24 mm at the top and 40 mm tall, with 2 mm walls and a closed bottom.',
        [op(1, 'cone', id='block', radius1=30, radius2=12, height=40),
         op(2, 'shell', id='cup', base='block', thickness=2,
            open_faces=[{'near': [0, 0, 40]}])]))
    rounded_rect = [
        [10, 0, 0], [40, 0, 0],
        {'arc_through': [40 + 10 / SQ2, 10 - 10 / SQ2, 0]}, [50, 10, 0],
        [50, 20, 0],
        {'arc_through': [40 + 10 / SQ2, 20 + 10 / SQ2, 0]}, [40, 30, 0],
        [10, 30, 0],
        {'arc_through': [10 - 10 / SQ2, 20 + 10 / SQ2, 0]}, [0, 20, 0],
        [0, 10, 0],
        {'arc_through': [10 - 10 / SQ2, 10 - 10 / SQ2, 0]},
    ]
    out.append(write(
        'w22_shell_rounded_tray',
        'Rounded-corner tray: shelled arc-outline prism',
        'shell',
        'Open-top tray 50x30x18 mm with 10 mm rounded corners and 2 mm walls.',
        [op(1, 'prism', id='block', vector=[0, 0, 18], polygon=rounded_rect),
         op(2, 'shell', id='tray', base='block', thickness=2,
            open_faces=[{'near': [25, 15, 18]}])]))
    out.append(write(
        'w22_shell_prism_boss_hole',
        'Bossed mounting tray: shelled prism with a through-hole boss',
        'shell',
        'Open-top mounting tray 60x40x25 mm with 2 mm walls and a 10 mm through-hole at (30,20) that keeps a 2 mm round boss through the cavity.',
        [op(1, 'prism', id='block', vector=[0, 0, 25],
            polygon=[[0, 0, 0], [60, 0, 0], [60, 40, 0], [0, 40, 0]]),
         op(2, 'hole', id='drilled', base='block', diameter=10, at=[30, 20, 25]),
         op(3, 'shell', id='tray', base='drilled', thickness=2,
            open_faces=[{'near': [15, 20, 25]}])]))

    assert len(out) == 60, len(out)
    with open(os.path.join(HERE, 'prompts.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump({'round': 22, 'recipes': out}, f, indent=1)
        f.write('\n')
    from collections import Counter
    print('wrote', len(out), 'recipes; categories', dict(Counter(r['category'] for r in out)))


if __name__ == '__main__':
    build_all()
