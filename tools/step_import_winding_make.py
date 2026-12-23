"""Write the winding-loop STEP fixtures with FreeCAD 1.1.

    "C:/Program Files/FreeCAD 1.1/bin/freecadcmd.exe" tools/step_import_winding_make.py

(or with FreeCAD's python.exe and PYTHONPATH pointing at its bin/lib).
Each shape is a cylinder, pipe or torus cut by a plane so a periodic chart
gets a full-turn boundary loop or a strip that wraps a periodic parameter:
the oblique cylinder/pipe cuts, the half and flat-cut tori, a tilted plane
through the torus (whole torus), parallel-axis slabs of the torus at
x >= 3 and x >= 15, and a cylinder between two parallel oblique planes whose
FreeCAD seam line is split out so the side face reaches the kernel as two
raw winding loops with no seam closure.  The files land in
evidence/step_import/winding/ and the FreeCAD read-back numbers are written
to evidence/step_import/winding/freecad.json.
"""
import json
import os
import re
import sys
import math

import FreeCAD
import Part

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "evidence", "step_import", "winding")


def save(name, shape):
    path = os.path.join(OUT, name + ".step")
    shape.exportStep(path)
    print(name, "valid", shape.isValid(), "solids", len(shape.Solids),
          "vol", shape.Volume, "area", shape.Area, "faces", len(shape.Faces),
          flush=True)


def strip_cylinder_seam(path):
    """Rewrite every cylinder side-face loop as two winding bounds, no seam.

    FreeCAD writes a cylinder side between two oblique cuts as one wire: an
    up/down copy of the chart seam line plus two closed winding ellipse
    edges.  A writer that omits the chart seam instead gives two FACE_BOUND
    loops, one per ellipse, with no seam edge.  Split each such face that way
    so the fixture exercises the raw winding mass integral.
    """
    text = open(path, encoding="utf-8").read()
    entities = {
        int(match.group(1)): match.group(2)
        for match in re.finditer(r"#(\d+)\s*=\s*(.*?);", text, re.S)
    }
    def refs(body):
        return [int(x) for x in re.findall(r"#(\d+)", body)]
    faces = [
        (ident, body)
        for ident, body in sorted(entities.items())
        if body.startswith("ADVANCED_FACE")
    ]
    next_id = max(entities) + 1
    replaced = 0
    for face_id, face_body in faces:
        if not entities[refs(face_body)[1]].startswith("CYLINDRICAL_SURFACE"):
            continue
        face_bounds = refs(face_body)
        if len(face_bounds) < 2:
            continue
        bounds = face_bounds[0]
        surface = face_bounds[1]
        bound_body = entities[bounds]
        loop = refs(bound_body)[0]
        oriented = refs(entities[loop])
        closed = []
        for item in oriented:
            edge_body = entities[refs(entities[item])[0]]
            edge_refs = refs(edge_body)
            if edge_body.startswith("EDGE_CURVE") and edge_refs[0] == edge_refs[1]:
                closed.append(item)
        if len(closed) != 2:
            continue
        orientation = ".T." if ".T.)" in face_body else ".F."
        bound_orientation = ".T." if ".T.)" in bound_body else ".F."
        new_bound = next_id
        new_loop = next_id + 1
        next_id += 2
        text = text.replace(
            f"#{face_id} = {face_body};",
            f"#{face_id} = ADVANCED_FACE('',(#{bounds},#{new_bound}),"
            f"#{surface},{orientation});",
        )
        old_loop = entities[loop]
        text = text.replace(
            f"#{loop} = {old_loop};",
            f"#{loop} = EDGE_LOOP('',(#{closed[0]}));\n"
            f"#{new_bound} = FACE_BOUND('',#{new_loop},{bound_orientation});\n"
            f"#{new_loop} = EDGE_LOOP('',(#{closed[1]}));",
        )
        replaced += 1
    if replaced == 0:
        raise RuntimeError("expected a cylinder side with two closed winding edges")
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def main():
    os.makedirs(OUT, exist_ok=True)
    # 1. Oblique-top cylinder: a tilted plane cuts the top of the cylinder.
    cyl = Part.makeCylinder(10, 20)
    box = Part.makeBox(100, 100, 100, FreeCAD.Vector(-50, -50, 14))
    box.rotate(FreeCAD.Vector(0, 0, 0), FreeCAD.Vector(1, 0, 0), 20)
    save("cyl_oblique_top", cyl.cut(box))

    # 2. Cylinder cut by a tilted plane through its side.
    box2 = Part.makeBox(100, 100, 100, FreeCAD.Vector(-50, -50, 10))
    box2.rotate(FreeCAD.Vector(10, 0, 10), FreeCAD.Vector(1, 0, 0), 35)
    save("cyl_slant_cut", cyl.cut(box2))

    # 3. Torus cut by the horizontal plane z = 0 (two identical halves).
    tor = Part.makeTorus(20, 6)
    plus = tor.common(Part.makeBox(200, 200, 100, FreeCAD.Vector(-100, -100, 0)))
    save("torus_half_z", plus)
    minus = tor.common(Part.makeBox(200, 200, 100, FreeCAD.Vector(-100, -100, -100)))
    save("torus_top_flat", minus)

    # 4. Torus cut by the parallel-axis plane x = 3.
    slab = tor.common(Part.makeBox(100, 200, 200, FreeCAD.Vector(3, -100, -100)))
    save("torus_x_ge_3", slab)

    # 5. Torus cut by the parallel-axis plane x = 15 (one smaller oval cap).
    slab15 = tor.common(Part.makeBox(100, 200, 200, FreeCAD.Vector(15, -100, -100)))
    save("torus_x_ge_15", slab15)

    # 6. Torus intersected with a big rotated box (the whole torus; exercises
    # the winding chart of the complete periodic torus face).
    inf = Part.makeBox(400, 400, 400, FreeCAD.Vector(-200, -200, -200))
    inf.rotate(FreeCAD.Vector(0, 0, 0), FreeCAD.Vector(1, 1, 0), 35)
    half2 = tor.common(inf)
    save("torus_tilted_half", half2)

    # 7. Hollow pipe cut by the oblique plane.
    pipe = Part.makeCylinder(10, 20).cut(
        Part.makeCylinder(6, 20, FreeCAD.Vector(0, 0, -1)))
    save("pipe_oblique_top", pipe.cut(box))

    # 8. Cylinder between two parallel 20 degree oblique planes, written as
    # two raw winding loops on the side face with no seam line.
    slope = math.tan(math.radians(20.0))
    def halfspace(point, normal, above=True):
        direction = FreeCAD.Vector(*normal)
        direction.normalize()
        if not above:
            direction = direction * -1
        block = Part.makeBox(400, 400, 200, FreeCAD.Vector(-200, -200, 0))
        block.Placement = FreeCAD.Placement(
            FreeCAD.Vector(*point),
            FreeCAD.Rotation(FreeCAD.Vector(0, 0, 1), direction),
        )
        return block
    sheared = cyl.common(halfspace((0, 0, 15), (slope, 0, 1), above=False))
    sheared = sheared.common(halfspace((0, 0, 5), (-slope, 0, 1), above=True))
    save("cyl_two_oblique_noseam", sheared)
    strip_cylinder_seam(os.path.join(OUT, "cyl_two_oblique_noseam.step"))

    # 9. The same two oblique cuts through a hollow pipe: both the outer and
    # the inner cylinder side face arrive as raw winding loops without seams.
    hollow = pipe.common(halfspace((0, 0, 15), (slope, 0, 1), above=False))
    hollow = hollow.common(halfspace((0, 0, 5), (-slope, 0, 1), above=True))
    save("pipe_two_oblique_noseam", hollow)
    strip_cylinder_seam(os.path.join(OUT, "pipe_two_oblique_noseam.step"))

    # Read every file back in FreeCAD and record the reference numbers.
    refs = {}
    for name in sorted(os.listdir(OUT)):
        if not name.endswith(".step"):
            continue
        sh = Part.Shape()
        sh.read(os.path.join(OUT, name))
        refs[name[:-5]] = {
            "valid": bool(sh.isValid()),
            "solids": len(sh.Solids),
            "faces": len(sh.Faces),
            "volume": float(sh.Volume),
            "area": float(sh.Area),
        }
        print("reread", name, sh.isValid(), len(sh.Solids), sh.Volume,
              sh.Area, len(sh.Faces), flush=True)
    with open(os.path.join(OUT, "freecad.json"), "w", encoding="utf-8") as fh:
        json.dump(refs, fh, indent=2, sort_keys=True)
        fh.write("\n")


if __name__ == "__main__":
    main()
