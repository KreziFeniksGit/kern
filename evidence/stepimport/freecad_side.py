"""OpenCASCADE side of the STEP-import corpus. Runs INSIDE FreeCAD (freecadcmd).

Input:  env CORPUS_JOB = JSON file {"tasks": [...]}
Output: env CORPUS_OUT = JSON file with one result per task key.

The build/measure/sample functions come from oracle/occt_side.py (loaded without
running its main), so the numbers are exactly the judge's. On top of that a
reference also records the face count, because an imported B-rep must keep the
same faces, not just the same volume.

Tasks:
  {"type": "recipe", "recipe": ..., "export": path}   build a recipe, write STEP
                                                      (env CORPUS_UNIT = M or INCH if set)
  {"type": "extra", "name": ..., "export": path}      build a named Part shape, write STEP
  {"type": "assembly", "name": ..., "export": path}   build a multi-object document and
                                                      export it with FreeCAD's own exporter
  {"type": "reference", "step": path}                 measure + sample points
  {"type": "measure", "step": path, "points": [...]}  measure a candidate
  {"type": "modify", "step": path, "ops": [...]}      apply cut/fuse/common to the STEP
                                                      shape, measure the result
"""
import json
import math
import os
import traceback

import FreeCAD

# OCCT's write.step.unit is read when Part loads, so a unit is set before the import
# (for this process only; the old values are put back before FreeCAD saves them).
UNIT_GROUPS = [FreeCAD.ParamGet("User parameter:BaseApp/Preferences/Mod/" + g)
               for g in ("Import", "Part/STEP", "Import/hSTEP")]
OLD_UNITS = [g.GetInt("Unit", 0) for g in UNIT_GROUPS]
if os.environ.get("CORPUS_UNIT"):
    for group in UNIT_GROUPS:
        group.SetInt("Unit", {"MM": 0, "M": 1, "INCH": 2}[os.environ["CORPUS_UNIT"]])

import Part  # noqa: E402

V = FreeCAD.Vector

ORACLE = os.environ["CORPUS_ORACLE"]
with open(os.path.join(ORACLE, "occt_side.py")) as fh:
    source = fh.read()
source = source[: source.rindex("\nmain()")]
occt = {"__name__": "occt_side"}
exec(compile(source, "occt_side.py", "exec"), occt)


def write_step(shape, path):
    shape.exportStep(path)


def values_of(shape):
    """The judge's measurement plus the face count."""
    values = occt["measure"](shape)
    values["faces"] = len(shape.Faces)
    return values


def extra(name):
    """Shapes the recipe language cannot express, written by OCCT itself."""
    def box(l, w, h, at=(0, 0, 0), rot=None):
        shape = Part.makeBox(l, w, h)
        if at != (0, 0, 0) or rot is not None:
            shape.Placement = FreeCAD.Placement(V(*at), rot or FreeCAD.Rotation())
        return shape

    def rot(axis, degrees):
        return FreeCAD.Rotation(V(*axis), degrees)

    if name == "x_compound_two_boxes":
        return Part.makeCompound([Part.makeBox(10, 10, 10), Part.makeBox(5, 5, 5, V(20, 0, 0))])
    if name == "x_box_with_void":
        return Part.makeBox(20, 20, 20).cut(Part.makeSphere(4, V(10, 10, 10)))
    if name == "x_box_with_rectangular_void":
        return Part.makeBox(20, 20, 20).cut(Part.makeBox(8, 8, 8, V(6, 6, 6)))
    if name == "x_box_two_voids":
        shape = Part.makeBox(20, 20, 20)
        return shape.cut(Part.makeSphere(3, V(5, 10, 10))).cut(
            Part.makeSphere(3, V(15, 10, 10))
        )
    if name == "x_cylinder_with_void":
        return Part.makeCylinder(10, 20).cut(Part.makeSphere(4, V(0, 0, 10)))
    if name == "x_located_box":
        return box(10, 20, 30, (5, 6, 7), rot((1, 1, 0), 30))
    if name == "x_box_tilted_z":
        return box(12, 8, 5, (3, -2, 1), rot((0, 0, 1), 25))
    if name == "x_box_tilted_xy":
        return box(12, 8, 5, (-4, 2, 3), FreeCAD.Rotation(V(0, 0, 1), 25).multiply(rot((1, 0, 0), 15)))
    if name == "x_cylinder_skew":
        return Part.makeCylinder(4, 20, V(1, 2, 3), V(1, 1, 0.3))
    if name == "x_cone_skew":
        return Part.makeCone(5, 2, 14, V(-2, 1, 2), V(0.4, 1, 0.5))
    if name == "x_torus_tilted":
        torus = Part.makeTorus(9, 2.5)
        torus.Placement = FreeCAD.Placement(V(1, 2, 3), rot((1, 2, 0), 35))
        return torus
    if name == "x_sphere_offset":
        return Part.makeSphere(7, V(3, -4, 5))
    if name == "x_two_boxes_union":
        return Part.makeBox(20, 10, 10).fuse(Part.makeBox(10, 20, 10, V(5, -5, 0)))
    if name == "x_box_cylinder_cut":
        return Part.makeBox(20, 20, 10).cut(Part.makeCylinder(6, 14, V(10, 10, -2)))
    if name == "x_sphere_box_common":
        return Part.makeSphere(8).common(Part.makeBox(20, 20, 20, V(-10, -10, 0)))
    if name == "x_plate_two_holes":
        return (Part.makeBox(40, 20, 4)
                .cut(Part.makeCylinder(3, 8, V(10, 10, -2)))
                .cut(Part.makeCylinder(3, 8, V(30, 10, -2))))
    if name == "x_torus_cylinder_cut":
        # Radius 3 (the tube radius) made the cylinder tangent to the tube;
        # OCCT then reported BOP errors and a volume larger than the torus.
        # A smaller drill leaves a valid torus with one hole.
        return Part.makeTorus(10, 3).cut(Part.makeCylinder(1.5, 20, V(10, 0, -10)))
    if name == "x_drilled_sphere":
        return Part.makeSphere(10).cut(Part.makeCylinder(2.5, 24, V(0, 0, -12)))
    if name == "x_box_all_fillets":
        shape = Part.makeBox(20, 15, 10)
        return shape.makeFillet(2, shape.Edges)
    if name == "x_box_one_fillet":
        shape = Part.makeBox(20, 15, 10)
        edge = [e for e in shape.Edges if abs(e.CenterOfMass.z) < 1e-9 and abs(e.CenterOfMass.y) < 1e-9
                and e.CenterOfMass.x > 1][:1]
        return shape.makeFillet(3, edge)
    if name == "x_cylinder_top_fillet":
        shape = Part.makeCylinder(8, 10)
        top = [e for e in shape.Edges if abs(e.CenterOfMass.z - 10) < 1e-9]
        return shape.makeFillet(1.5, top)
    if name == "x_plate_vertical_fillets":
        shape = Part.makeBox(30, 20, 6)
        edges = [e for e in shape.Edges if abs(e.CenterOfMass.z - 3) < 1e-9]
        return shape.makeFillet(2, edges)
    if name == "x_box_chamfer_one":
        shape = Part.makeBox(20, 15, 10)
        edge = [e for e in shape.Edges if abs(e.CenterOfMass.z) < 1e-9 and abs(e.CenterOfMass.y) < 1e-9
                and e.CenterOfMass.x > 1][:1]
        return shape.makeChamfer(2, edge)
    if name == "x_cylinder_chamfer_top":
        shape = Part.makeCylinder(8, 10)
        top = [e for e in shape.Edges if abs(e.CenterOfMass.z - 10) < 1e-9]
        return shape.makeChamfer(1, top)
    if name == "x_box_all_chamfers":
        shape = Part.makeBox(20, 15, 10)
        return shape.makeChamfer(1, shape.Edges)
    if name == "x_shell_box_open_top":
        shape = Part.makeBox(20, 20, 10)
        top = [f for f in shape.Faces if f.CenterOfMass.z > 9.9]
        return shape.makeThickness(top, -1.5, 1e-4)
    if name == "x_shell_cylinder_open_top":
        shape = Part.makeCylinder(10, 16)
        top = [f for f in shape.Faces if f.CenterOfMass.z > 15.9]
        return shape.makeThickness(top, -1.5, 1e-4)
    if name == "x_shell_box_side":
        shape = Part.makeBox(20, 20, 10)
        side = [f for f in shape.Faces if abs(f.CenterOfMass.y - 20) < 1e-9]
        return shape.makeThickness(side, -2.0, 1e-4)
    if name == "x_revolved_arc_profile":
        wire = Part.Wire([Part.LineSegment(V(0, 0, 0), V(10, 0, 0)).toShape(),
                          Part.Arc(V(10, 0, 0), V(12, 0, 5), V(10, 0, 10)).toShape(),
                          Part.LineSegment(V(10, 0, 10), V(0, 0, 10)).toShape(),
                          Part.LineSegment(V(0, 0, 10), V(0, 0, 0)).toShape()])
        return Part.Face(wire).revolve(V(0, 0, 0), V(0, 0, 1), 360)
    if name == "x_revolved_stepped_profile":
        wire = Part.Wire([Part.LineSegment(V(0, 0, 0), V(8, 0, 0)).toShape(),
                          Part.LineSegment(V(8, 0, 0), V(8, 0, 3)).toShape(),
                          Part.LineSegment(V(8, 0, 3), V(5, 0, 3)).toShape(),
                          Part.LineSegment(V(5, 0, 3), V(5, 0, 9)).toShape(),
                          Part.LineSegment(V(5, 0, 9), V(0, 0, 9)).toShape(),
                          Part.LineSegment(V(0, 0, 9), V(0, 0, 0)).toShape()])
        return Part.Face(wire).revolve(V(0, 0, 0), V(0, 0, 1), 360)
    if name == "x_revolved_quarter":
        wire = Part.Wire([Part.LineSegment(V(2, 0, 0), V(10, 0, 0)).toShape(),
                          Part.LineSegment(V(10, 0, 0), V(10, 0, 8)).toShape(),
                          Part.LineSegment(V(10, 0, 8), V(2, 0, 8)).toShape(),
                          Part.LineSegment(V(2, 0, 8), V(2, 0, 0)).toShape()])
        return Part.Face(wire).revolve(V(0, 0, 0), V(0, 0, 1), 90)
    if name == "x_spline_extrude":
        spline = Part.BSplineCurve()
        spline.interpolate([V(10, 0, 0), V(13, 0, 3), V(12, 0, 7), V(10, 0, 10)])
        wire = Part.Wire([Part.LineSegment(V(0, 0, 0), V(10, 0, 0)).toShape(),
                          spline.toShape(),
                          Part.LineSegment(V(10, 0, 10), V(0, 0, 10)).toShape(),
                          Part.LineSegment(V(0, 0, 10), V(0, 0, 0)).toShape()])
        return Part.Face(wire).extrude(V(0, 0, 4))
    if name == "x_spline_revolve":
        spline = Part.BSplineCurve()
        spline.interpolate([V(10, 0, 0), V(13, 0, 3), V(12, 0, 7), V(10, 0, 10)])
        wire = Part.Wire([Part.LineSegment(V(0, 0, 0), V(10, 0, 0)).toShape(),
                          spline.toShape(),
                          Part.LineSegment(V(10, 0, 10), V(0, 0, 10)).toShape(),
                          Part.LineSegment(V(0, 0, 10), V(0, 0, 0)).toShape()])
        return Part.Face(wire).revolve(V(0, 0, 0), V(0, 0, 1), 360)
    if name == "x_loft_circle_square":
        circle = Part.Wire(Part.makeCircle(5))
        square = Part.makePolygon([V(-4, -4, 10), V(4, -4, 10), V(4, 4, 10), V(-4, 4, 10),
                                   V(-4, -4, 10)])
        return Part.makeLoft([circle, square], True)
    if name == "x_partial_sphere":
        return Part.makeSphere(10, V(0, 0, 0), V(0, 0, 1), -30, 60, 270)
    if name == "x_partial_torus":
        return Part.makeTorus(10, 3, V(0, 0, 0), V(0, 0, 1), 0, 360, 200)
    if name == "x_cone_apex":
        return Part.makeCone(5, 0, 10)
    if name == "x_ellipse_prism":
        return Part.Face(Part.Wire(Part.Ellipse(V(0, 0, 0), 8, 3).toShape())).extrude(V(0, 0, 4))
    if name == "x_box_two_fillets":
        shape = Part.makeBox(20, 15, 10)
        edges = [e for e in shape.Edges if abs(e.CenterOfMass.z) < 1e-9 and abs(e.CenterOfMass.y) < 1e-9
                 and e.CenterOfMass.x > 1][:1]
        edges += [e for e in shape.Edges if abs(e.CenterOfMass.z - 10) < 1e-9
                  and abs(e.CenterOfMass.x - 20) < 1e-9]
        return shape.makeFillet(2, edges[:2])
    if name == "x_cylinder_side_hole":
        return (Part.makeCylinder(8, 16)
                .cut(Part.makeCylinder(2, 30, V(-10, 0, 8), V(1, 0, 0))))
    if name == "x_cone_cylinder_cut":
        return Part.makeCone(9, 4, 12).cut(Part.makeCylinder(2, 20, V(0, 0, -4)))
    if name == "x_sphere_offcenter_cut":
        return Part.makeSphere(10).cut(Part.makeBox(12, 12, 12, V(6, -6, -6)))
    if name == "x_plate_rounded_corners":
        shape = Part.makeBox(30, 20, 5)
        # The four vertical corner edges, not the horizontal top and bottom
        # rims: filleting those with radius 4 made a self-intersecting shell
        # that OCCT itself measured as free faces with volume zero.
        edges = [e for e in shape.Edges
                 if abs(e.firstVertex().Point.x - e.lastVertex().Point.x) < 1e-9
                 and abs(e.firstVertex().Point.y - e.lastVertex().Point.y) < 1e-9]
        return shape.makeFillet(4, edges)
    if name == "x_box_shell_bottom_open":
        shape = Part.makeBox(20, 20, 10)
        bottom = [f for f in shape.Faces if f.CenterOfMass.z < 0.1]
        return shape.makeThickness(bottom, -2.0, 1e-4)
    if name == "x_cylinder_chamfer_bottom":
        shape = Part.makeCylinder(8, 10)
        bottom = [e for e in shape.Edges if abs(e.CenterOfMass.z) < 1e-9]
        return shape.makeChamfer(1, bottom)
    if name == "x_revolved_torus_profile":
        # A half-round ring: a semicircular profile offset from the axis,
        # revolved. Revolving the whole circle (radius 3 centred at x = 10) as
        # before made a flat washer: a profile in the plane z = 0 stays in that
        # plane under a rotation about z, so OCCT reported one face, zero
        # volume and a bbox of zero height.
        arc = Part.Arc(V(10, 0, 0), V(13, 0, 3), V(10, 0, 6)).toShape()
        line = Part.LineSegment(V(10, 0, 6), V(10, 0, 0)).toShape()
        return Part.Face(Part.Wire([arc, line])).revolve(V(0, 0, 0), V(0, 0, 1), 360)
    if name == "x_cone_apex_tilted":
        cone = Part.makeCone(5, 0, 10)
        cone.Placement = FreeCAD.Placement(V(2, -1, 4), rot((1, 1, 0), 40))
        return cone
    if name == "x_ellipse_prism_tilted":
        shape = Part.Face(Part.Wire(Part.Ellipse(V(0, 0, 0), 8, 3).toShape())).extrude(V(0, 0, 4))
        shape.Placement = FreeCAD.Placement(V(3, 2, 1), rot((0, 1, 0), 30))
        return shape
    if name == "x_two_spheres_fuse":
        return Part.makeSphere(6).fuse(Part.makeSphere(6, V(8, 0, 0)))
    if name == "x_hexagon_prism":
        points = [V(6 * math.cos(k * math.pi / 3), 6 * math.sin(k * math.pi / 3), 0) for k in range(6)]
        return Part.Face(Part.Wire(Part.makePolygon(points + [points[0]]))).extrude(V(0, 0, 5))
    raise ValueError("unknown extra " + name)


def assembly(name, path):
    """A multi-object document written by FreeCAD's own STEP exporter (an assembly
    with placements, the way FreeCAD users share files)."""
    import Import
    doc = FreeCAD.newDocument(name)
    one = doc.addObject("Part::Feature", "plate")
    one.Shape = Part.makeBox(30, 20, 4)
    two = doc.addObject("Part::Feature", "pin")
    two.Shape = Part.makeCylinder(3, 12)
    two.Placement = FreeCAD.Placement(V(10, 10, 4), FreeCAD.Rotation(V(1, 0, 0), 20))
    objects = [one, two]
    if name == "x_assembly_shared":
        three = doc.addObject("App::Link", "pin_copy")
        three.LinkedObject = two
        three.Placement = FreeCAD.Placement(V(40, 0, 0), FreeCAD.Rotation(V(0, 0, 1), 90))
        objects.append(three)
    if name == "x_assembly_three_parts":
        three = doc.addObject("Part::Feature", "boss")
        three.Shape = Part.makeCone(4, 2, 8)
        three.Placement = FreeCAD.Placement(V(-12, 5, 2), FreeCAD.Rotation(V(0, 1, 0), -35))
        objects.append(three)
    doc.recompute()
    Import.export(objects, path)
    FreeCAD.closeDocument(doc.Name)


def read(path):
    shape = Part.Shape()
    shape.read(path)
    if shape.isNull() or not shape.Faces:
        raise ValueError("the file holds no faces")
    return shape


def modify(shape, ops):
    """Apply the same cut/fuse/common operations the kern recipe will apply."""
    primitives = {}
    for op in ops:
        kind = op["op"]
        if kind in ("cut", "fuse", "common"):
            continue
        if kind == "box":
            shape_op = Part.makeBox(*op["size"], V(*op.get("at", (0, 0, 0))))
        elif kind == "cylinder":
            shape_op = Part.makeCylinder(op["radius"], op["height"], V(*op.get("at", (0, 0, 0))),
                                         V(*op.get("dir", (0, 0, 1))))
        elif kind == "sphere":
            shape_op = Part.makeSphere(op["radius"], V(*op.get("at", (0, 0, 0))))
        else:
            raise ValueError("unknown modify primitive " + kind)
        primitives[op["id"]] = shape_op
    for op in ops:
        if op["op"] not in ("cut", "fuse", "common"):
            continue
        tools = [primitives[t] for t in op["tools"]]
        if op["op"] == "cut":
            shape = shape.cut(tools[0]) if len(tools) == 1 else shape.cut(Part.makeCompound(tools))
        elif op["op"] == "fuse":
            shape = shape.fuse(tools[0]) if len(tools) == 1 else shape.fuse(Part.makeCompound(tools))
        else:
            shape = shape.common(tools[0]) if len(tools) == 1 else shape.common(Part.makeCompound(tools))
    return shape


def run_task(task):
    kind = task["type"]
    try:
        if kind == "recipe":
            shape, error = occt["build"](task["recipe"])
            if error or not shape.Solids:
                return {"status": "error", "error": error}
            write_step(shape, task["export"])
            return {"status": "ok"}
        if kind == "extra":
            write_step(extra(task["name"]), task["export"])
            return {"status": "ok"}
        if kind == "assembly":
            assembly(task["name"], task["export"])
            return {"status": "ok"}
        if kind == "reference":
            shape = read(task["step"])
            points = occt["sample_points"](shape, 1, 150) if shape.Solids else []
            return {"status": "ok", "values": values_of(shape), "points": points,
                    "inside": occt["classify"](shape, points)}
        if kind == "measure":
            shape = read(task["step"])
            return {"status": "ok", "values": values_of(shape),
                    "inside": occt["classify"](shape, task.get("points", []))}
        if kind == "modify":
            shape = read(task["step"])
            result = modify(shape, task["ops"])
            if not result.Solids:
                return {"status": "error", "error": {"message": "the operations leave no solid"}}
            points = occt["sample_points"](result, 1, 150) if result.Solids else []
            answer = {"status": "ok", "values": values_of(result), "points": points,
                      "inside": occt["classify"](result, points)}
            if task.get("export"):
                # A STEP file can be ambiguous where a face on a closed surface
                # is the complement of its wire. Export the same result with
                # OCCT's own writer and read it back, so the caller can compare
                # kern's written file with the best OCCT can write, not with an
                # in-memory shape that no STEP file may be able to carry.
                write_step(result, task["export"])
                back = read(task["export"])
                answer["roundtrip"] = {"values": values_of(back),
                                       "inside": occt["classify"](back, points)}
            return answer
    except Exception as ex:
        return {"status": "error", "error": {"message": str(ex)[:300]}}
    raise ValueError("unknown task " + kind)


def main():
    out_path = os.environ["CORPUS_OUT"]
    result = {}
    try:
        with open(os.environ["CORPUS_JOB"]) as fh:
            job = json.load(fh)
        for task in job["tasks"]:
            result[task["key"]] = run_task(task)
    except Exception:
        result = {"fatal": traceback.format_exc()}
    finally:
        for group, value in zip(UNIT_GROUPS, OLD_UNITS):
            group.SetInt("Unit", value)
    with open(out_path + ".part", "w") as fh:
        json.dump(result, fh)
    os.replace(out_path + ".part", out_path)


main()
