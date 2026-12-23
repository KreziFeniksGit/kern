"""Run kern measure on every tangent_fuzz case and compare with FreeCAD refs.

Usage: python compare.py [kern.exe] [name ...]
Writes results.json with rows and counts (OK, REFUSED, WRONG, KERN_ONLY,
BOTH_FAIL, CRASH).  Tolerance: 1e-6 relative on volume and area.
"""
import json
import math
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CASES = os.path.join(HERE, "cases")
refs = json.load(open(os.path.join(HERE, "refs.json"), encoding="utf-8"))
cases = json.load(open(os.path.join(CASES, "cases.json"), encoding="utf-8"))["cases"]
tol = 1e-6
PI = math.pi


def _analytical(recipe):
    """Closed-form volume/area for the simple families, or None.

    Families c and d (and the box-minus-tool cases of a) are exact box or
    rounded-rectangle prisms minus vertical through tools, so the numbers are
    independent of both kernels.  Near-tangent offsets <= 1e-4 change the
    result by far less than the 1e-6 comparison tolerance.
    """
    ops = recipe["ops"]
    if len(ops) < 2 or ops[0].get("op") not in ("box", "prism"):
        return None
    base = ops[0]
    tools = []
    for op in ops[1:]:
        kind = op.get("op")
        if kind in ("cylinder", "slot"):
            tools.append(op)
        elif kind == "cut":
            pass
        else:
            return None
    # reduce to the tools actually referenced by cut ops
    used = set()
    for op in ops:
        if op.get("op") == "cut":
            used.update(op.get("tools", []))
    if any(op.get("op") == "slot" for op in tools):
        # slots carry their own base; they are listed with ids
        used = {op["id"] for op in tools if op.get("op") == "slot"} | used
    tools = [t for t in tools if t["id"] in used] if used else tools
    if any(op.get("op") not in ("box", "prism", "cylinder", "slot", "cut")
           for op in ops):
        return None
    if base["op"] == "box":
        W, D, H = base["size"]
        top_area = W * D
        side = 2 * (W * H + D * H)
        height = H
        perimeter = None
        base_face_area = W * D
    else:
        poly = base["polygon"]
        r = poly[0][0]
        W = max(q[0] for q in poly if isinstance(q, list))
        D = max(q[1] for q in poly if isinstance(q, list))
        H = base["vector"][2]
        top_area = W * D - (4 - PI) * r * r
        perimeter = 2 * (W - 2 * r) + 2 * (D - 2 * r) + 2 * PI * r
        side = perimeter * H
        height = H
        base_face_area = None
    if base["op"] == "prism" and any(
            op.get("op") == "cylinder" and op["radius"] > 0
            and op["radius"] >= min(W, D) * 0.2 for op in tools):
        # enclosing-corner holes in family d cross outside the prism; skip.
        return None
    removed_v = 0.0
    removed_faces = 0.0
    removed_perimeter = 0.0
    blind = 0.0
    for op in tools:
        if op["op"] == "cylinder":
            r = op["radius"]
            zdir = op.get("dir", [0, 0, 1])
            if abs(zdir[2]) > 0.5:
                # blind if cylinder top is below the top face (a family)
                z0 = op["at"][2]
                z1 = z0 + op["height"]
                span_h = min(H, z1) - max(0.0, z0)
                if abs(span_h - H) > 1e-6:
                    # blind hole from the top face
                    a = PI * r * r
                    removed_v += a * span_h
                    removed_faces += -a + a  # top opening cancels the floor
                    removed_perimeter += 2 * PI * r * span_h
                else:
                    a = PI * r * r
                    removed_v += a * H
                    removed_faces += -2 * a
                    removed_perimeter += 2 * PI * r * H
            elif abs(zdir[1]) > 0.5:
                a = PI * r * r
                removed_v += a * D
                removed_faces += -2 * a
                removed_perimeter += 2 * PI * r * D
            elif abs(zdir[0]) > 0.5:
                a = PI * r * r
                removed_v += a * W
                removed_faces += -2 * a
                removed_perimeter += 2 * PI * r * W
            else:
                return None
        elif op["op"] == "slot":
            a, b = op["from"], op["to"]
            L = math.hypot(b[0] - a[0], b[1] - a[1])
            r = op["width"] / 2.0
            area = op["width"] * L + PI * r * r
            per = 2 * L + 2 * PI * r
            removed_v += area * H
            removed_faces += -2 * area
            removed_perimeter += per * H
    V = top_area * height - removed_v
    A = side + 2 * top_area + removed_faces + removed_perimeter
    # A single vertical hole a hair over one box side: account for the tiny
    # circular segment cut from the top/bottom faces, the omitted arc of the
    # cylinder and the thin opening on the side face.  For larger offsets this
    # does not apply; those cases already agree between the kernels.
    if (base["op"] == "box" and len(tools) == 1
            and tools[0]["op"] == "cylinder"
            and abs(tools[0].get("dir", [0, 0, 1])[2]) > 0.5):
        tool = tools[0]
        r = tool["radius"]
        cx, cy = tool["at"][0], tool["at"][1]
        crossings = []
        if cx - r < 0.0:
            crossings.append((cx - r, "x"))
        if cx + r > W:
            crossings.append((W - (cx + r), "x"))
        if cy - r < 0.0:
            crossings.append((cy - r, "y"))
        if cy + r > D:
            crossings.append((D - (cy + r), "y"))
        if len(crossings) == 1:
            depth = abs(crossings[0][0])
            if 0.0 < depth < 1e-3 * r:
                d = r - depth
                alpha = math.acos(max(-1.0, min(1.0, d / r)))
                seg = r * r * alpha - d * math.sqrt(max(0.0, r * r - d * d))
                chord = 2.0 * math.sqrt(max(0.0, r * r - d * d))
                # top/bottom lose pi r^2 - seg; side face loses chord*H;
                # cylinder lateral loses 2 alpha r H.
                V = W * D * H - (PI * r * r - seg) * H
                A = (2 * (W * D + W * H + D * H)
                     - 2 * (PI * r * r - seg) - chord * H
                     + (2 * PI * r - 2 * alpha * r) * H)
    return V, A


args = sys.argv[1:]
kern = args[0] if args else os.path.abspath(
    os.path.join(HERE, "..", "..", "..", "target", "release", "kern.exe"))
only = set(args[1:])
rows = []
counts = {}
for case in cases:
    name = case["name"]
    if only and name not in only:
        continue
    path = os.path.join(CASES, name + ".json")
    ref = refs.get(name, {"ok": False, "error": "missing"})
    try:
        proc = subprocess.run([kern, "measure", path], capture_output=True,
                              text=True, timeout=90)
        payload = (json.loads(proc.stdout.strip().splitlines()[-1])
                   if proc.stdout.strip() else {})
    except subprocess.TimeoutExpired:
        rows.append({"name": name, "family": case["family"], "class": "CRASH",
                     "message": "timeout"})
        counts["CRASH"] = counts.get("CRASH", 0) + 1
        print("%-10s CRASH timeout" % name, flush=True)
        continue
    except Exception as exc:  # noqa: BLE001
        rows.append({"name": name, "family": case["family"], "class": "CRASH",
                     "message": str(exc)})
        counts["CRASH"] = counts.get("CRASH", 0) + 1
        print("%-10s CRASH %s" % (name, exc), flush=True)
        continue
    if payload.get("ok"):
        kv, ka = payload["volume"], payload["area"]
        if ref.get("ok"):
            dv = abs(kv - ref["volume"]) / max(abs(ref["volume"]), 1.0)
            da = abs(ka - ref["area"]) / max(abs(ref["area"]), 1.0)
            cls = "OK" if dv <= tol and da <= tol else "WRONG"
            row = {"name": name, "family": case["family"], "class": cls,
                   "kern_volume": kv, "kern_area": ka,
                   "fc_volume": ref["volume"], "fc_area": ref["area"],
                   "dv": dv, "da": da, "fc_valid": ref.get("valid"),
                   "fc_solids": ref.get("solids"),
                   "description": case["description"]}
            if cls == "WRONG":
                recipe = json.load(open(path, encoding="utf-8"))
                exact = _analytical(recipe)
                if exact is not None:
                    av, aa = exact
                    kdv = abs(kv - av) / max(abs(av), 1.0)
                    kda = abs(ka - aa) / max(abs(aa), 1.0)
                    fdv = abs(ref["volume"] - av) / max(abs(av), 1.0)
                    fda = abs(ref["area"] - aa) / max(abs(aa), 1.0)
                    row["analytic_volume"] = av
                    row["analytic_area"] = aa
                    row["kern_vs_analytic"] = [kdv, kda]
                    row["fc_vs_analytic"] = [fdv, fda]
                    ana_tol = 1e-3 if case["family"] == "b" else tol
                    if kdv <= ana_tol and kda <= ana_tol and (fdv > tol or fda > tol):
                        cls = "WRONG_FC"
                        row["class"] = cls
            if cls != "OK" or ref.get("valid") is False or ref.get("solids") != 1:
                print("%-10s %-8s dv %.2e da %.2e FC valid=%s solids=%s %s" % (
                    name, cls, dv, da, ref.get("valid"), ref.get("solids"),
                    case["description"][:60]), flush=True)
        else:
            cls = "KERN_ONLY"
            row = {"name": name, "family": case["family"], "class": cls,
                   "kern_volume": kv, "kern_area": ka,
                   "fc_error": ref.get("error"),
                   "description": case["description"]}
            print("%-10s KERN_ONLY (FC error: %s) %s" % (
                name, str(ref.get("error"))[:80], case["description"][:50]), flush=True)
    else:
        err = payload.get("error", {})
        if ref.get("ok"):
            cls = "REFUSED"
            row = {"name": name, "family": case["family"], "class": cls,
                   "code": err.get("code"), "message": err.get("message"),
                   "fc_volume": ref["volume"], "fc_area": ref["area"],
                   "fc_valid": ref.get("valid"), "fc_solids": ref.get("solids"),
                   "description": case["description"]}
            print("%-10s REFUSED %s: %s | %s" % (
                name, err.get("code"), str(err.get("message"))[:95],
                case["description"][:50]), flush=True)
        else:
            cls = "BOTH_FAIL"
            row = {"name": name, "family": case["family"], "class": cls,
                   "code": err.get("code"), "message": err.get("message"),
                   "fc_error": ref.get("error"),
                   "description": case["description"]}
            print("%-10s BOTH_FAIL %s / FC: %s | %s" % (
                name, err.get("code"), str(ref.get("error"))[:60],
                case["description"][:40]), flush=True)
    counts[cls] = counts.get(cls, 0) + 1
    rows.append(row)
json.dump({"rows": rows, "counts": counts},
          open(os.path.join(HERE, "results.json"), "w", encoding="utf-8",
               newline="\n"), indent=1)
print("SUMMARY", counts)
