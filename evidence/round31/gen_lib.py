"""Shared helpers for the round-31 feature-combination recipe suite (100 recipes).

Seven themes: patterned blended features, shells of filleted bodies, shells of
curved bodies (offset/thicken), lofts between very different sections, sweeps
with tight bends, revolves whose profile meets or crosses the axis, and
FreeCAD-exported STEP imports followed by booleans.
"""
import math

PARTS = []


def op(id, kind, **kw):
    d = {'id': id, 'op': kind}
    d.update(kw)
    return d


def add(name, category, title, why, expected, ops, deflection=None, angular=None):
    PARTS.append({
        'name': name, 'category': category, 'title': title,
        'why': why, 'expected': expected, 'ops': ops,
        'deflection': deflection, 'angular': angular,
    })


def box(id, sx, sy, sz, x=0.0, y=0.0, z=0.0):
    return op(id, 'box', size=[sx, sy, sz], at=[x, y, z])


def cyl(id, r, h, x=0.0, y=0.0, z=0.0, **kw):
    return op(id, 'cylinder', radius=r, height=h, at=[x, y, z], **kw)


def sphere(id, r, x=0.0, y=0.0, z=0.0):
    return op(id, 'sphere', radius=r, at=[x, y, z])


def torus(id, R, r, x=0.0, y=0.0, z=0.0, **kw):
    return op(id, 'torus', radius1=R, radius2=r, at=[x, y, z], **kw)


def cone(id, r1, r2, h, x=0.0, y=0.0, z=0.0, **kw):
    return op(id, 'cone', radius1=r1, radius2=r2, height=h, at=[x, y, z], **kw)


def prism(id, poly, vector):
    return op(id, 'prism', polygon=poly, vector=vector)


def revolve(id, poly, angle=360.0, **kw):
    d = {'id': id, 'op': 'revolve', 'angle_deg': angle, 'polygon': poly}
    d.update(kw)
    return d


def loft(id, sections, ruled=None):
    d = {'id': id, 'op': 'loft', 'sections': sections}
    if ruled is not None:
        d['ruled'] = ruled
    return d


def sweep(id, profile, path, **kw):
    d = {'id': id, 'op': 'sweep', 'profile': profile, 'path': path}
    d.update(kw)
    return d


def imp(id, name):
    return op(id, 'import', path='evidence/round31/step/' + name + '.step')


def cut(id, base, tools, **kw):
    d = {'id': id, 'op': 'cut', 'base': base, 'tools': tools}
    d.update(kw)
    return d


def fuse(id, base, tools, **kw):
    d = {'id': id, 'op': 'fuse', 'base': base, 'tools': tools}
    d.update(kw)
    return d


def common(id, base, tools, **kw):
    d = {'id': id, 'op': 'common', 'base': base, 'tools': tools}
    d.update(kw)
    return d


def hole(id, base, diameter, **kw):
    d = {'id': id, 'op': 'hole', 'base': base, 'diameter': diameter}
    d.update(kw)
    return d


def slot(id, base, p0, p1, width, **kw):
    d = {'id': id, 'op': 'slot', 'base': base, 'from': p0, 'to': p1, 'width': width}
    d.update(kw)
    return d


def fillet(id, base, radius, edges):
    return op(id, 'fillet', base=base, radius=radius, edges=edges)


def chamfer(id, base, distance, edges):
    return op(id, 'chamfer', base=base, distance=distance, edges=edges)


def shell(id, base, thickness, open_faces):
    return op(id, 'shell', base=base, thickness=thickness, open_faces=open_faces)


def draft(id, base, angle_deg, faces, neutral_at, neutral_normal, **kw):
    d = {'id': id, 'op': 'draft', 'base': base, 'angle_deg': angle_deg,
         'faces': faces, 'neutral_at': neutral_at, 'neutral_normal': neutral_normal}
    d.update(kw)
    return d


def linear(id, base, tool, count, step, mode='cut'):
    return op(id, 'linear', base=base, tool=tool, count=count, step=step, mode=mode)


def polar(id, base, tool, count, **kw):
    d = {'id': id, 'op': 'polar', 'base': base, 'tool': tool, 'count': count}
    d.update(kw)
    return d


def mirror(id, base, normal, **kw):
    d = {'id': id, 'op': 'mirror', 'base': base, 'normal': normal}
    d.update(kw)
    return d


def translate(id, base, offset):
    return op(id, 'translate', base=base, offset=offset)


def near(*p):
    return {'near': list(p)}


def face(*p):
    return {'face': list(p)}


def all_edges():
    return {'all_edges': True}


# ---- geometry helpers ----------------------------------------------------

def v_edges(x0, y0, z0, sx, sy, sz):
    """Selectors for the four vertical edges of an axis-aligned box."""
    zm = z0 + sz / 2.0
    return [near(x0, y0, zm), near(x0 + sx, y0, zm),
            near(x0 + sx, y0 + sy, zm), near(x0, y0 + sy, zm)]


def circle_sec(cx, cy, z, r):
    """Full-circle loft section written as two half arcs."""
    return [[cx - r, cy, z], {'arc_through': [cx, cy - r, z]},
            [cx + r, cy, z], {'arc_through': [cx, cy + r, z]}]


def circle2d(r, z=0.0, cx=0.0, cy=0.0):
    return [[cx - r, cy, z], {'arc_through': [cx, cy - r, z]},
            [cx + r, cy, z], {'arc_through': [cx, cy + r, z]}]


def rect_sec(cx, cy, z, hx, hy, rot_deg=0.0):
    """Rectangle corners in matching CCW order around (cx, cy) at height z."""
    a = math.radians(rot_deg)
    c, s = math.cos(a), math.sin(a)
    pts = []
    for qx, qy in [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)]:
        pts.append([cx + qx * c - qy * s, cy + qx * s + qy * c, z])
    return pts


def ngon_sec(cx, cy, z, r, n, start_deg=0.0):
    pts = []
    for i in range(n):
        a = math.radians(start_deg) + 2 * math.pi * i / n
        pts.append([cx + r * math.cos(a), cy + r * math.sin(a), z])
    return pts


def arc_through_quarter(r, axis='x'):
    """Mid point of a quarter arc from the origin to (r, 0, r) about (r, 0, 0)."""
    k = r - r / math.sqrt(2.0)
    return [k, 0.0, r / math.sqrt(2.0)]


def rounded_rect_sec(w, h, r, z, cx=0.0, cy=0.0):
    """CCW rounded rectangle (w x h, corner radius r) as a polygon with arcs."""
    hw, hh = w / 2.0, h / 2.0
    k = r / math.sqrt(2.0)
    return [
        [cx - hw + r, cy - hh, z],
        [cx + hw - r, cy - hh, z],
        {'arc_through': [cx + hw - r + k, cy - hh + r - k, z]},
        [cx + hw, cy - hh + r, z],
        [cx + hw, cy + hh - r, z],
        {'arc_through': [cx + hw - r + k, cy + hh - r + k, z]},
        [cx + hw - r, cy + hh, z],
        [cx - hw + r, cy + hh, z],
        {'arc_through': [cx - hw + r - k, cy + hh - r + k, z]},
        [cx - hw, cy + hh - r, z],
        [cx - hw, cy - hh + r, z],
        {'arc_through': [cx - hw + r - k, cy - hh + r - k, z]},
    ]
