"""Build every tangent_fuzz recipe in FreeCAD 1.1.4 / OCCT 7.8.1 and save refs.json.

Run: freecadcmd.exe fc_cases.py  (from this directory or any cwd; paths are
derived from this file).  Uses worker 6's recipe builder (fc2.py build()).
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CASES = os.path.join(HERE, "cases")
OUT = os.path.join(HERE, "refs.json")

src = open(r"C:/Users/user/Desktop/opencode-test/kern-workers/w6/code/tools/fc2.py",
           encoding="utf-8").read()
src = src[:src.index("import time, tempfile")]
ns = {}
exec(src, ns)
build = ns["build"]

cases = json.load(open(os.path.join(CASES, "cases.json"), encoding="utf-8"))["cases"]
res = {}
for i, case in enumerate(cases):
    name = case["name"]
    try:
        recipe = json.load(open(os.path.join(CASES, name + ".json"), encoding="utf-8"))
        shape = build(recipe)
        solids = shape.Solids
        entry = {
            "ok": True,
            "volume": shape.Volume,
            "area": shape.Area,
            "solids": len(solids),
            "valid": shape.isValid(),
            "faces": len(shape.Faces),
        }
        if len(solids) == 1:
            entry["volume_solid"] = solids[0].Volume
            entry["valid_solid"] = solids[0].isValid()
    except Exception as exc:  # noqa: BLE001 - record every OCCT/FreeCAD failure
        entry = {"ok": False, "error": "%s: %s" % (type(exc).__name__, exc)}
    res[name] = entry
    if (i + 1) % 25 == 0:
        print("built %d / %d" % (i + 1, len(cases)), flush=True)
        with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
            json.dump(res, fh, indent=1)
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    json.dump(res, fh, indent=1)
print("built %d of %d" % (sum(1 for v in res.values() if v["ok"]), len(res)))
