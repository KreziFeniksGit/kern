# usage: python evidence/touching/check_variants.py path/to/kern(.exe)
# Measures every variant recipe with kern and compares with freecad_reference.json.
import json, os, subprocess, sys
HERE = os.path.dirname(os.path.abspath(__file__))
kern = sys.argv[1]
ref = json.load(open(os.path.join(HERE, "freecad_reference.json")))
bad = 0
for name in sorted(ref):
    r = ref[name]
    p = subprocess.run([kern, "measure", os.path.join(HERE, name), "--json"], capture_output=True, text=True, timeout=300)
    try:
        d = json.loads(p.stdout)
    except Exception:
        d = {"ok": False, "error": {"message": p.stdout + p.stderr}}
    if not d.get("ok"):
        bad += 1
        print("REFUSED", name, d.get("error", {}).get("code"), d.get("error", {}).get("message", "")[:160])
        continue
    m = d.get("measure", d)
    vol = m.get("volume"); area = m.get("area")
    ok = abs(vol - r["volume"]) <= 1e-6 * abs(r["volume"]) and abs(area - r["area"]) <= 1e-6 * abs(r["area"])
    bad += not ok
    print("OK     " if ok else "WRONG  ", name, "vol", vol, "ref", r["volume"], "area", area, "ref", r["area"], "solids", m.get("solids"), "ref", r["solids"])
print("bad", bad)
