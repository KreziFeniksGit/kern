# Builds every variant recipe with FreeCAD and writes freecad_reference.json.
# usage: freecadcmd.exe -c "exec(open(r'evidence/touching/freecad_reference.py').read())"
#        (run from the repository root). With KERN_STEPS set to a directory it
#        also reads <variant>.step from there and compares it with the reference.
import glob, json, os
import Part
from FreeCAD import Vector as V

HERE = os.path.abspath("evidence/touching")
steps = os.environ.get("KERN_STEPS")
out = {}
for path in sorted(glob.glob(os.path.join(HERE, "v*.json"))):
    name = os.path.basename(path)
    recipe = json.load(open(path))
    s = {}
    for o in recipe["ops"]:
        if o["op"] == "box":
            r = Part.makeBox(*o["size"], V(*o["at"]))
        elif o["op"] == "cylinder":
            r = Part.makeCylinder(o["radius"], o["height"], V(*o["at"]))
        elif o["op"] == "prism":
            p = [V(*q) for q in o["polygon"]]
            r = Part.Face(Part.makePolygon(p + p[:1])).extrude(V(*o["vector"]))
        else:
            tools = [s[t] for t in o["tools"]]
            r = getattr(s[o["base"]], o["op"])(tools)
        s[o["id"]] = r
    r = s[recipe["result"]]
    ref = {"volume": abs(r.Volume), "area": r.Area, "solids": len(r.Solids), "valid": r.isValid()}
    out[name] = ref
    if steps:
        step = os.path.join(steps, name[:-5] + ".step")
        if not os.path.exists(step):
            print(name, "NO STEP", ref)
            continue
        k = Part.read(step)
        ok = (abs(k.Volume - ref["volume"]) <= 1e-6 * ref["volume"]
              and abs(k.Area - ref["area"]) <= 1e-6 * ref["area"] and k.isValid())
        print(name, "OK" if ok and len(k.Solids) == ref["solids"] else "SOLIDS" if ok else "BAD",
              k.Volume, k.Area, len(k.Solids), k.isValid(), "ref", ref)
json.dump(out, open(os.path.join(HERE, "freecad_reference.json"), "w"), indent=1)
