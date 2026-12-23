"""Build and export the odd FreeCAD STEP fixtures used by round 31.

Run with FreeCAD's bundled Python:
  $env:PYTHONPATH='C:\\Program Files\\FreeCAD 1.1\\bin;C:\\Program Files\\FreeCAD 1.1\\lib'
  & 'C:\\Program Files\\FreeCAD 1.1\\bin\\python.exe' -u evidence/round31/make_step_fixtures.py

Fixtures under evidence/round31/step/:
  sewn_box.step, sewn_peg.step, sewn_l_bracket.step, sewn_tube.step
      solids whose faces were exploded, copied independently and re-sewn with
      BRepBuilderAPI_Sewing (Part.makeShell / sewShape), so the STEP file has
      separate edges/wires per face that the reader must sew back together;
  bspline_loft_3c.step, bspline_loft_5ell.step, bspline_loft_wavy.step
      smooth/ruled lofts through circles, rotated ellipses and wavy periodic
      B-spline outlines: B-spline lateral faces with planar or spline trims;
  bspline_extrude_lobe.step, bspline_revolve_vase.step
      linear extrusion and revolution of a B-spline profile;
  trimmed_cyl_oblique.step, trimmed_cone_oblique.step, trimmed_sphere_bite.step,
  trimmed_torus_sector.step, trimmed_cyl_bspline_window.step
      trimmed cylinders, cone, sphere, torus and a cylinder windowed by a
      B-spline extrusion (B-spline trim curves on cylindrical charts);
  fillet_chamfer_block.step, fillet_box_all_edges.step, shell_rounded_box.step
      fillet/chamfer blends and a shelled rounded box;
  multisolid_two_blocks.step
      a compound of two disjoint solids (one rotated).
"""
import json
import math
import os
import traceback

import FreeCAD
import Part
from FreeCAD import Vector as V

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'step')
os.makedirs(OUT, exist_ok=True)


def export(name, shape):
    path = os.path.join(OUT, name + '.step')
    shape.exportStep(path)
    bb = shape.optimalBoundingBox(False, False) if len(shape.Solids) else shape.BoundBox
    row = {
        'name': name, 'bytes': os.path.getsize(path),
        'solids': len(shape.Solids), 'shells': len(shape.Shells),
        'faces': len(shape.Faces), 'valid': bool(shape.isValid()),
        'volume': float(shape.Volume), 'area': float(shape.Area),
        'bbox': [float(bb.XMin), float(bb.YMin), float(bb.ZMin),
                 float(bb.XMax), float(bb.YMax), float(bb.ZMax)],
    }
    print('%-28s %7d bytes solids %d faces %3d valid %s vol %.3f'
          % (name, row['bytes'], row['solids'], row['faces'], row['valid'],
             row['volume']), flush=True)
    return row


def sewn(name, shape):
    """Explode the faces, sew them back into one shell and a solid."""
    faces = [f.copy() for f in shape.Faces]
    shell = Part.makeShell(faces)
    solid = Part.makeSolid(shell)
    return export(name, solid)


def circle_wire(r, z, cx=0.0, cy=0.0):
    p = [V(cx - r, cy, z), V(cx, cy - r, z), V(cx + r, cy, z), V(cx, cy + r, z)]
    return Part.Wire([Part.Arc(p[0], p[1], p[2]).toShape(),
                      Part.Arc(p[2], p[3], p[0]).toShape()])


def ellipse_wire(a, b, z, cx=0.0, cy=0.0, rot_deg=0.0):
    e = Part.Ellipse(V(cx, cy, z), max(a, b), min(a, b)).toShape()
    if rot_deg or a < b:
        e = e.rotated(V(cx, cy, z), V(0, 0, 1), rot_deg + (90.0 if a < b else 0.0))
    return Part.Wire([e])


def bspline_closed_wire(pts):
    bs = Part.BSplineCurve()
    bs.interpolate([V(*p) for p in pts], PeriodicFlag=True)
    return Part.Wire([bs.toShape()])


def ring_points(r_mean, amp, n, phase=0.0, z=0.0, cx=0.0, cy=0.0):
    out = []
    for i in range(n):
        a = 2 * math.pi * i / n
        r = r_mean + amp * math.cos(3 * a + phase)
        out.append((cx + r * math.cos(a), cy + r * math.sin(a), z))
    return out


def build_all():
    rows = []

    def run(name, fn):
        try:
            shape = fn()
            rows.append(export(name, shape))
        except Exception:
            print('FAILED', name, flush=True)
            traceback.print_exc()

    # ---- sewn faces -----------------------------------------------------
    run('sewn_box', lambda: (
        lambda faces: Part.makeSolid(Part.makeShell(faces)))(
        [f.copy() for f in Part.makeBox(40, 30, 20, V(-20, -15, 0)).Faces]))

    run('sewn_peg', lambda: (
        lambda faces: Part.makeSolid(Part.makeShell(faces)))(
        [f.copy() for f in Part.makeBox(8, 8, 16, V(0, 0, -4)).Faces]))

    def l_bracket():
        poly = [(0, 0, 0), (30, 0, 0), (30, 0, 20), (10, 0, 20),
                (10, 0, 8), (0, 0, 8)]
        s = Part.Face(Part.makePolygon([V(*p) for p in poly + [poly[0]]])).extrude(V(0, 14, 0))
        return Part.makeSolid(Part.makeShell([f.copy() for f in s.Faces]))
    run('sewn_l_bracket', l_bracket)

    def sewn_tube():
        outer = Part.makeCylinder(12, 20)
        inner = Part.makeCylinder(6, 22, V(0, 0, -1))
        s = outer.cut(inner).removeSplitter()
        return Part.makeSolid(Part.makeShell([f.copy() for f in s.Faces]))
    run('sewn_tube', sewn_tube)

    # ---- B-spline lofts / extrusions / revolutions ----------------------
    run('bspline_loft_3c', lambda: Part.makeLoft(
        [circle_wire(10, 0), circle_wire(14, 12, 2, 3), circle_wire(6, 25, -3, 1)],
        True, False))

    run('bspline_loft_5ell', lambda: Part.makeLoft([
        ellipse_wire(12, 8, 0, 0, 0, 0),
        ellipse_wire(15, 9, 8, 1, 1, 25),
        ellipse_wire(10, 12, 16, 2, -1, -20),
        ellipse_wire(14, 6, 24, -1, 2, 50),
        ellipse_wire(7, 5, 32, 0, 0, 10),
    ], True, False))

    run('bspline_loft_wavy', lambda: Part.makeLoft([
        bspline_closed_wire(ring_points(14, 2.5, 16, 0.0, 0.0)),
        bspline_closed_wire(ring_points(10, 2.0, 16, 1.2, 18.0, 3.0, -2.0)),
    ], True, True))

    def extrude_lobe():
        w = bspline_closed_wire(ring_points(12, 4.0, 18, 0.5, 0.0, 0.0, 0.0))
        return Part.Face(w).extrude(V(0, 0, 14))
    run('bspline_extrude_lobe', extrude_lobe)

    def revolve_vase():
        pts = [V(0, 0, 0), V(10, 0, 1), V(15, 0, 9), V(13, 0, 17), V(7, 0, 25), V(0, 0, 27)]
        bs = Part.BSplineCurve()
        bs.interpolate(pts[1:5])
        outer = bs.toShape()
        e0 = Part.LineSegment(V(0, 0, 0), V(10, 0, 1)).toShape()
        e1 = Part.LineSegment(V(7, 0, 25), V(0, 0, 27)).toShape()
        e2 = Part.LineSegment(V(0, 0, 27), V(0, 0, 0)).toShape()
        w = Part.Wire([e0, outer, e1, e2])
        return Part.Face(w).revolve(V(0, 0, 0), V(0, 0, 1), 360)
    run('bspline_revolve_vase', revolve_vase)

    # ---- trimmed surfaces ------------------------------------------------
    def cut_above(shape, z0, slope_y, x0=-30.0, y0=-30.0):
        # keep z <= z0 + slope_y * y, remove above it
        poly = [V(x0, y0, z0 + slope_y * y0),
                V(x0, -y0, z0 + slope_y * (-y0)),
                V(x0, -y0, 70.0), V(x0, y0, 70.0)]
        tool = Part.Face(Part.makePolygon(poly + [poly[0]])).extrude(V(2 * abs(x0), 0, 0))
        return shape.cut(tool)
    run('trimmed_cyl_oblique', lambda: cut_above(
        Part.makeCylinder(10, 30), 18.0, 0.6).removeSplitter())

    def trim_cone():
        s = Part.makeCone(12, 6, 26)
        return cut_above(s, 16.0, 0.5).removeSplitter()
    run('trimmed_cone_oblique', trim_cone)

    def trim_sphere():
        s = Part.makeSphere(12, V(0, 0, 0))
        s = s.cut(Part.makeBox(20, 40, 40, V(6, -20, -20)))
        s = s.cut(Part.makeCylinder(3, 40, V(-4, -20, 0), V(0, 1, 0)))
        return s.removeSplitter()
    run('trimmed_sphere_bite', trim_sphere)

    def trim_torus():
        t = Part.makeTorus(15, 4)
        bite = Part.makeBox(20, 20, 14, V(2, 2, -7))
        return t.cut(bite).removeSplitter()
    run('trimmed_torus_sector', trim_torus)

    def trim_cyl_window():
        c = Part.makeCylinder(12, 30)
        prof = bspline_closed_wire(ring_points(5, 1.2, 14, 0.3, 0.0, 0.0, 0.0))
        # profile lies in XY; rotate into XZ plane at x=12, z=15, then extrude along Y
        prof = prof.rotated(V(0, 0, 0), V(1, 0, 0), 90).translated(V(12, -15, 15))
        tool = Part.Face(prof).extrude(V(0, 30, 0))
        return c.cut(tool).removeSplitter()
    run('trimmed_cyl_bspline_window', trim_cyl_window)

    # ---- blends / shells -------------------------------------------------
    def fillet_chamfer():
        b = Part.makeBox(40, 30, 20, V(-20, -15, 0))
        edges = []
        for e in b.Edges:
            bb = e.BoundBox
            if bb.ZLength > 15:
                edges.append(e)
        b = b.makeFillet(5, edges)
        top = [e for e in b.Edges if abs(e.BoundBox.ZMin - 20) < 1e-6
               and abs(e.BoundBox.ZMax - 20) < 1e-6]
        return b.makeChamfer(1.5, top)
    run('fillet_chamfer_block', fillet_chamfer)

    def fillet_all():
        b = Part.makeBox(30, 24, 16, V(-15, -12, 0))
        return b.makeFillet(3, b.Edges)
    run('fillet_box_all_edges', fillet_all)

    def shell_rounded():
        b = Part.makeBox(46, 36, 20, V(-23, -18, 0))
        edges = [e for e in b.Edges if e.BoundBox.ZLength > 15]
        b = b.makeFillet(7, edges)
        top = [f for f in b.Faces if abs(f.BoundBox.ZMin - 20) < 1e-6
               and abs(f.BoundBox.ZMax - 20) < 1e-6]
        return b.makeThickness(top, -2.0, 1e-3)
    run('shell_rounded_box', shell_rounded)

    def multi():
        a = Part.makeBox(20, 20, 10, V(-20, -10, 0))
        b = Part.makeBox(16, 16, 12, V(-8, -8, 0)).rotated(V(0, 0, 0), V(0, 0, 1), 30)
        return Part.makeCompound([a, b.translated(V(24, 0, 0))])
    run('multisolid_two_blocks', multi)

    with open(os.path.join(HERE, 'step', 'fixtures.json'), 'w',
              encoding='utf-8', newline='\n') as f:
        json.dump({'fixtures': rows}, f, indent=1)
        f.write('\n')


if __name__ == '__main__':
    build_all()
