"""Compare face areas of the direct OCCT solid and kern's STEP file."""
import sys

import FreeCAD
import Part

D = r"C:\Users\user\AppData\Local\Temp\opencode\cone_repro"

shape = Part.Shape()
shape.read(D + r"\prism_unrot.step")
print("step faces", len(shape.Faces), "solids", len(shape.Solids))

box = Part.makeBox(30, 30, 13.5)
cone = Part.makeCone(2.0, 5.5, 32.0, FreeCAD.Vector(26.5, -1.0, 6.0),
                     FreeCAD.Vector(0.0, 1.0, 0.0))
cut = box.cut(cone)
print("direct faces", len(cut.Faces), "solids", len(cut.Solids))
print("step volume", shape.Volume, "direct volume", cut.Volume)


def rows(s):
    rows = []
    for i, f in enumerate(s.Faces):
        rows.append((f.Area, type(f.Surface).__name__, f.CenterOfMass))
    return sorted(rows, key=lambda r: -r[0])


print("\nSTEP faces:")
for a, t, c in rows(shape):
    print(f"  {t:20s} area {a:.6f}  c ({c.x:.2f},{c.y:.2f},{c.z:.2f})")
print("\nDIRECT faces:")
for a, t, c in rows(cut):
    print(f"  {t:20s} area {a:.6f}  c ({c.x:.2f},{c.y:.2f},{c.z:.2f})")
