"""Independent analytic checks for the random pattern + blend recipes.

1. Base volume and area against closed forms.
2. Pattern-stage volume and area against closed forms where the tool meets a
   planar top face away from the walls (through holes, bosses, spherical caps).
3. For blends that only name outer edges, the same final solid is built with
   the blend applied to the base before the pattern; volume and area must match.
"""

import json
import math
import os
import subprocess
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
KERN = os.path.join(ROOT, "target", "release", "kern.exe")
OUT = os.path.join(HERE, "random_verify.json")
PI = math.pi


def measure_ops(ops, result, tmpdir, tag):
    path = os.path.join(tmpdir, tag + ".json")
    with open(path, "w", encoding="utf-8") as handle:
        json.dump({"ops": ops, "result": result}, handle)
    proc = subprocess.run(
        [KERN, "measure", path, "--json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    line = proc.stdout.strip().splitlines()[-1] if proc.stdout.strip() else ""
    return json.loads(line)


def base_formula(ops):
    """Return (kind, top_height, volume, area) for the base ops."""
    by_id = {op["id"]: op for op in ops}
    base = by_id["base"]
    if base["op"] == "box":
        L, W, H = base["size"]
        return "planar", H, L * W * H, 2 * (L * W + L * H + W * H)
    if base["op"] == "cylinder":
        R, H = base["radius"], base["height"]
        return "planar", H, PI * R * R * H, 2 * PI * R * R + 2 * PI * R * H
    if base["op"] == "cone":
        R1, R2, H = base["radius1"], base["radius2"], base["height"]
        slant = math.hypot(R1 - R2, H)
        volume = PI * H * (R1 * R1 + R1 * R2 + R2 * R2) / 3.0
        area = PI * (R1 + R2) * slant + PI * R1 * R1 + PI * R2 * R2
        return "planar", H, volume, area
    if base["op"] == "fuse":
        # sphere + coaxial cylinder tower
        ball = by_id[base["base"]]
        neck = by_id[base["tools"][0]]
        R = ball["radius"]
        rn = neck["radius"]
        top = neck["height"]
        z0 = math.sqrt(R * R - rn * rn)
        cap_h = R - z0
        cap_volume = PI * cap_h * cap_h * (R - cap_h / 3.0)
        volume = 4.0 / 3.0 * PI * R ** 3 + PI * rn * rn * (top - z0) - cap_volume
        area = (
            4.0 * PI * R * R
            - 2.0 * PI * R * cap_h
            + 2.0 * PI * rn * (top - z0)
            + PI * rn * rn
        )
        return "planar", top, volume, area
    if base["op"] == "common":
        # sphere intersected with a coaxial cylinder (capsule)
        ball = by_id[base["base"]]
        trim = by_id[base["tools"][0]]
        R = ball["radius"]
        rn = trim["radius"]
        z0 = math.sqrt(R * R - rn * rn)
        cap_h = R - z0
        cap_volume = PI * cap_h * cap_h * (R - cap_h / 3.0)
        volume = 2.0 * PI * rn * rn * z0 + 2.0 * cap_volume
        area = 4.0 * PI * rn * z0 + 4.0 * PI * R * cap_h
        return "capsule", None, volume, area
    raise ValueError(base["op"])


def pattern_formula(ops, base_kind, base_top, base_volume, base_area):
    by_id = {op["id"]: op for op in ops}
    pattern = next(op for op in ops if op["op"] in ("linear", "polar"))
    tool = by_id[pattern["tool"]]
    count = pattern["count"]
    cut = pattern["mode"] == "cut"
    dv = 0.0
    da = 0.0
    if base_kind == "capsule":
        return None
    if tool["op"] == "cylinder":
        r = tool["radius"]
        if cut:
            # only planar-top/planar-bottom bases are evaluated here (tower's
            # bottom is spherical and is handled separately)
            if ops[0]["op"] in ("box", "cylinder", "cone"):
                H = base_top
                dv = -count * PI * r * r * H
                da = count * (-2.0 * PI * r * r + 2.0 * PI * r * H)
            else:
                return None
        else:
            above = tool["height"] - 1.5
            dv = count * PI * r * r * above
            da = count * 2.0 * PI * r * above
    elif tool["op"] == "sphere":
        rs = tool["radius"]
        zc = tool["at"][2]
        dz = abs(zc - base_top)
        h = rs - dz
        rc = math.sqrt(max(0.0, rs * rs - dz * dz))
        cap_volume = PI * h * h * (rs - h / 3.0)
        cap_area = 2.0 * PI * rs * h
        dv = (-1.0 if cut else 1.0) * count * cap_volume
        da = count * (-PI * rc * rc + cap_area)
    elif tool["op"] == "box":
        sx, sy, height = tool["size"]
        if cut:
            H = base_top
            dv = -count * sx * sy * H
            da = count * (-2.0 * sx * sy + 2.0 * (sx + sy) * H)
        else:
            above = height - 1.5
            dv = count * sx * sy * above
            da = count * 2.0 * (sx + sy) * above
    else:
        return None
    return base_volume + dv, base_area + da


def rel(measured, expected):
    return abs(measured - expected) / max(1.0, abs(expected))


def main():
    manifest = json.load(open(os.path.join(HERE, "random_manifest.json"), encoding="utf-8"))
    results = {
        e["index"]: e
        for e in json.load(open(os.path.join(HERE, "random_results.json"), encoding="utf-8"))["entries"]
    }
    tmpdir = tempfile.mkdtemp(prefix="w5verify_")
    report = []
    worst = {"base_v": (0.0, None), "base_a": (0.0, None), "pat_v": (0.0, None), "pat_a": (0.0, None),
             "commute_v": (0.0, None), "commute_a": (0.0, None)}
    for rec in manifest["recipes"]:
        recipe = json.load(open(os.path.join(HERE, "random_recipes", rec["file"]), encoding="utf-8"))
        ops = recipe["ops"]
        pattern_index = next(i for i, op in enumerate(ops) if op["op"] in ("linear", "polar"))
        base_end = pattern_index - 1  # tool sits just before the pattern
        base_ops = ops[:base_end]
        base_id = base_ops[-1]["id"]
        kind, base_top, base_v, base_a = base_formula(base_ops)
        entry = {"index": rec["index"], "file": rec["file"], "base_kind": kind, "problems": []}

        got = measure_ops(base_ops, base_id, tmpdir, "b%02d" % rec["index"])
        if not got.get("ok"):
            entry["problems"].append("base refused: %s" % got.get("error"))
        else:
            rv, ra = rel(got["volume"], base_v), rel(got["area"], base_a)
            entry["base_rel_v"], entry["base_rel_a"] = rv, ra
            if rv > worst["base_v"][0]:
                worst["base_v"] = (rv, rec["index"])
            if ra > worst["base_a"][0]:
                worst["base_a"] = (ra, rec["index"])
            if rv > 1e-8 or ra > 1e-8:
                entry["problems"].append("base mismatch v=%.3e a=%.3e" % (rv, ra))

        pat_ops = ops[: pattern_index + 1]
        got_pat = measure_ops(pat_ops, "pattern", tmpdir, "p%02d" % rec["index"])
        if not got_pat.get("ok"):
            entry["problems"].append("pattern refused: %s" % got_pat.get("error"))
        expected = pattern_formula(pat_ops, kind, base_top, base_v, base_a)
        if expected is not None and got_pat.get("ok"):
            pv, pa = rel(got_pat["volume"], expected[0]), rel(got_pat["area"], expected[1])
            entry["pattern_rel_v"], entry["pattern_rel_a"] = pv, pa
            if pv > worst["pat_v"][0]:
                worst["pat_v"] = (pv, rec["index"])
            if pa > worst["pat_a"][0]:
                worst["pat_a"] = (pa, rec["index"])
            if pv > 1e-8 or pa > 1e-8:
                entry["problems"].append("pattern mismatch v=%.3e a=%.3e" % (pv, pa))

        final = results[rec["index"]]
        entry["final_ok"] = bool(final["reply"].get("ok"))
        if final["reply"].get("ok"):
            if not got_pat.get("ok"):
                pass
            elif rec["blend_intent"] in ("near_outer_top", "near_outer_bottom", "near_vertical"):
                # Apply the blend to the base, then the pattern, and compare.
                finish = ops[-1]
                finish2 = dict(finish)
                finish2["base"] = base_id
                pattern2 = dict(ops[pattern_index])
                pattern2["base"] = finish["id"]
                commuted = ops[:pattern_index] + [finish2, pattern2]
                got_c = measure_ops(commuted, pattern2["id"], tmpdir, "c%02d" % rec["index"])
                if not got_c.get("ok"):
                    entry["commute_refused"] = got_c.get("error")
                else:
                    cv = rel(final["reply"]["volume"], got_c["volume"])
                    ca = rel(final["reply"]["area"], got_c["area"])
                    entry["commute_rel_v"], entry["commute_rel_a"] = cv, ca
                    if cv > worst["commute_v"][0]:
                        worst["commute_v"] = (cv, rec["index"])
                    if ca > worst["commute_a"][0]:
                        worst["commute_a"] = (ca, rec["index"])
                    if cv > 1e-8 or ca > 1e-8:
                        entry["problems"].append("commute mismatch v=%.3e a=%.3e" % (cv, ca))
            # Closed-form blend delta on primitive outer rims where the
            # blended edge is away from every pattern feature.
            if final["reply"].get("ok") and got_pat.get("ok") and expected is not None:
                blend = ops[-1]
                size = blend.get("distance", blend.get("radius"))
                intent = rec["blend_intent"]
                base_op = ops[0]
                delta = None
                if base_op["op"] == "box" and blend["op"] == "chamfer":
                    L, W, H = base_op["size"]
                    d = size
                    if intent in ("near_outer_top", "near_outer_bottom"):
                        dv = -((L + W) * d * d - 4.0 / 3.0 * d ** 3)
                        area_final = (
                            L * W
                            + (L - 2 * d) * (W - 2 * d)
                            + 2 * (L + W) * (H - d)
                            + 2 * (L + W - 2 * d) * d * math.sqrt(2.0)
                        )
                        delta = (dv, area_final - base_a)
                    elif intent == "near_vertical":
                        dv = -2.0 * d * d * H
                        area_final = (
                            2 * L * W
                            + 2 * H * (L + W - 4 * d)
                            + 4 * math.sqrt(2.0) * d * H
                        )
                        delta = (dv, area_final - base_a)
                elif base_op["op"] == "cylinder":
                    R, H = base_op["radius"], base_op["height"]
                    if intent in ("near_outer_top", "near_outer_bottom"):
                        if blend["op"] == "chamfer":
                            d = size
                            dv = -2.0 * PI * ((R - d) * d * d / 2.0 + d ** 3 / 3.0)
                            area_final = (
                                2.0 * PI * R * R
                                + 2.0 * PI * R * H
                                - PI * (R * R - (R - d) ** 2)
                                - 2.0 * PI * R * d
                                + PI * (2 * R - d) * d * math.sqrt(2.0)
                            )
                            delta = (dv, area_final - base_a)
                        else:
                            r = size
                            dv = -2.0 * PI * ((R - r) * r * r * (1.0 - PI / 4.0) + r ** 3 / 6.0)
                            torus_arc = 2.0 * PI * r * ((R - r) * PI / 2.0 + r)
                            area_final = (
                                2.0 * PI * R * R
                                + 2.0 * PI * R * H
                                - PI * (R * R - (R - r) ** 2)
                                - 2.0 * PI * R * r
                                + torus_arc
                            )
                            delta = (dv, area_final - base_a)
                if delta is not None:
                    exp_v = expected[0] + delta[0]
                    exp_a = expected[1] + delta[1]
                    fv = rel(final["reply"]["volume"], exp_v)
                    fa = rel(final["reply"]["area"], exp_a)
                    entry["final_rel_v"], entry["final_rel_a"] = fv, fa
                    if fv > 1e-8 or fa > 1e-8:
                        entry["problems"].append("final analytic mismatch v=%.3e a=%.3e" % (fv, fa))
            # Simple directional check for hole/simple convex blends: a fillet
            # or chamfer on whole bottom/top rims and on tool rims of cut holes
            # removes material, so volume must not grow.
            if (
                final["reply"].get("ok")
                and got_pat.get("ok")
                and "cut" in rec["pattern_mode"]
                and rec["base"] != "sphere"
                and rec["blend_intent"] in ("near_outer_top", "near_outer_bottom", "near_tool_one", "near_tool_all", "near_vertical")
            ):
                if final["reply"]["volume"] > got_pat["volume"] + 1e-6:
                    entry["problems"].append("cut blend grew volume")
        report.append(entry)

    with open(OUT, "w", encoding="utf-8", newline="\n") as handle:
        json.dump({"worst": worst, "entries": report}, handle, indent=1)
        handle.write("\n")
    print("worst:", worst)
    for entry in report:
        if entry["problems"]:
            print(entry["index"], entry["file"], entry["problems"])


if __name__ == "__main__":
    main()
