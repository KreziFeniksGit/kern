#!/usr/bin/env python3
"""Seeded blend fuzzer for fillet and chamfer operations.

Generates `count` reproducible recipes from one seed.  Each recipe starts from
an elementary solid (box, cylinder, cone, sphere or torus), applies 1-3 fuse /
cut booleans with other elementary solids, then applies 1-3 fillet / chamfer
operations.  Edge selectors are real near points from `kern-mcp inspect`,
`all_edges`, or a face selector on an axis-aligned planar face ("by
direction": all edges around a face whose normal points along X, Y or Z).

Modes:
  gen      generate cases.json with the seeded generator (uses kern-mcp)
  fc       run FreeCAD/OCCT on cases.json and write refs.json (spawns freecadcmd)
  fc-run   same, when already running inside FreeCAD's Python (after --)
  compare  run every case through `kern measure --json` and classify
  run      gen + fc + compare in one go

Classifications: OK, REFUSED (kern cleanly refuses; ref_ok records whether
FreeCAD built the same recipe), WRONG, INVALID, HANG, CRASH.  A case where
FreeCAD refuses but kern builds is verified with the independent fallback
checker in `fallback_verify` when possible, otherwise listed as KERN_ONLY so
it is visible rather than silently counted OK.

Volume and area are compared at a relative tolerance of 1e-4, the same
tolerance the release gate uses against FreeCAD: FreeCAD's curved booleans and
some non-planar chamfers are BSpline approximations, while the kernel keeps
exact analytic surfaces.  The worst relative errors are printed and stored on
every row so a near-tolerance case stays visible.
"""

import argparse
import json
import math
import os
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter, defaultdict

DEFAULT_MCP_TIMEOUT = 15.0


class McpTimeout(Exception):
    """A kern-mcp request did not answer within its time budget."""

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
DEFAULT_TOL = 1e-4
FREE_CAD_CANDIDATES = []


def r6(value):
    return round(float(value), 6)


def default_kern():
    for name in ("kern.exe", "kern"):
        path = os.path.join(ROOT, "target", "release", name)
        if os.path.exists(path):
            return path
    return os.path.join(ROOT, "target", "release", "kern.exe")


def default_mcp(kern=None):
    kern = kern or default_kern()
    folder = os.path.dirname(kern)
    for name in ("kern-mcp.exe", "kern-mcp"):
        path = os.path.join(folder, name)
        if os.path.exists(path):
            return path
    return os.path.join(folder, "kern-mcp.exe")


def find_freecad():
    env = os.environ.get("FREECADCMD")
    if env and os.path.exists(env):
        return env
    candidates = []
    roots = [r"C:\Program Files", r"C:\Program Files (x86)"]
    for root in roots:
        try:
            for entry in sorted(os.listdir(root), reverse=True):
                if entry.lower().startswith("freecad"):
                    candidates.append(os.path.join(root, entry, "bin", "freecadcmd.exe"))
                    candidates.append(os.path.join(root, entry, "bin", "FreeCADCmd.exe"))
        except OSError:
            pass
    found = shutil.which("freecadcmd") or shutil.which("FreeCADCmd")
    if found:
        candidates.append(found)
    for path in candidates:
        if os.path.exists(path):
            return path
    return None


# --------------------------------------------------------------------------
# Minimal JSON-RPC client for kern-mcp (used only by the generator)
# --------------------------------------------------------------------------
class McpClient:
    def __init__(self, path):
        self.path = path
        self.proc = subprocess.Popen(
            [path],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
        )
        self.next_id = 1
        self.timeout = DEFAULT_MCP_TIMEOUT

    def request(self, method, params, timeout=None):
        rid = self.next_id
        self.next_id += 1
        message = {"jsonrpc": "2.0", "id": rid, "method": method, "params": params}
        if self.proc is None or self.proc.stdin is None or self.proc.stdout is None:
            raise RuntimeError("kern-mcp pipes are not open")
        self.proc.stdin.write(json.dumps(message) + "\n")
        self.proc.stdin.flush()
        box = {}

        def reader():
            try:
                box["line"] = self.proc.stdout.readline()
            except Exception as exc:  # pragma: no cover - defensive
                box["error"] = exc

        thread = threading.Thread(target=reader, daemon=True)
        thread.start()
        budget = self.timeout if timeout is None else timeout
        thread.join(budget)
        if thread.is_alive():
            # The worker is stuck inside this recipe; kill it so the generator
            # can record the offending recipe and start a fresh server.
            try:
                self.proc.kill()
            except Exception:
                pass
            raise McpTimeout("no reply within %.1f s" % budget)
        if "error" in box:
            raise RuntimeError("kern-mcp read failed: %s" % box["error"])
        line = box.get("line", "")
        if not line:
            err = ""
            try:
                err = self.proc.stderr.read()[:300]
            except Exception:
                pass
            raise RuntimeError("kern-mcp closed the connection: " + err)
        reply = json.loads(line)
        if "error" in reply:
            raise RuntimeError("kern-mcp error: %s" % reply["error"])
        return reply.get("result", {})

    def call(self, name, arguments):
        result = self.request("tools/call", {"name": name, "arguments": arguments})
        content = result.get("content") or []
        text = ""
        if content and isinstance(content[0], dict):
            text = content[0].get("text", "")
        inner = None
        try:
            inner = json.loads(text)
        except Exception:
            pass
        is_error = bool(result.get("isError")) or (
            isinstance(inner, dict) and inner.get("ok") is False
        )
        return inner, is_error, text

    def inspect(self, recipe, what="all"):
        inner, is_error, text = self.call("inspect", {"recipe": recipe, "what": what})
        if is_error or not isinstance(inner, dict) or not inner.get("ok"):
            return None, inner if isinstance(inner, dict) else {"message": text[:300]}
        return inner, None

    def close(self):
        try:
            if self.proc.stdin:
                self.proc.stdin.close()
            self.proc.wait(timeout=5)
        except Exception:
            try:
                self.proc.kill()
            except Exception:
                pass


# --------------------------------------------------------------------------
# Seeded recipe generator
# --------------------------------------------------------------------------
BASE_SHAPES_BASIC = ["box", "cylinder", "cone", "sphere", "torus"]
BASE_SHAPES_EXTENDED = [
    "box",
    "cylinder",
    "cone",
    "sphere",
    "torus",
    "cylinder_holes",
    "box_pockets",
]


def make_base(rng, name, shapes="basic"):
    choices = BASE_SHAPES_BASIC if shapes == "basic" else BASE_SHAPES_EXTENDED
    kind = rng.choice(choices)
    if kind == "cylinder_holes":
        # A cylinder with one or two axial through-holes: a top/bottom planar
        # rim, outer circular rims and concave hole rims (circle and straight
        # edges around booleans already trimmed by the holes).
        radius = rng.uniform(14, 26)
        height = rng.uniform(24, 50)
        ops = [{
            "id": name,
            "op": "cylinder",
            "radius": r6(radius),
            "height": r6(height),
            "at": [0, 0, 0],
            "dir": [0, 0, 1],
        }]
        bbox = (-radius, radius, -radius, radius, 0.0, height)
        current = name
        hole_count = rng.randint(1, 2)
        base_angle = rng.uniform(0.0, 2.0 * math.pi)
        for h in range(hole_count):
            hole_radius = rng.uniform(0.13, 0.22) * radius
            distance = rng.uniform(0.38, 0.55) * radius
            angle = base_angle + (math.pi if h == 1 else 0.0)
            cx = distance * math.cos(angle)
            cy = distance * math.sin(angle)
            tool_id = "%s_hole%d" % (name, h + 1)
            cut_id = "%s_cut%d" % (name, h + 1)
            ops.append({
                "id": tool_id,
                "op": "cylinder",
                "radius": r6(hole_radius),
                "height": r6(height + 4.0),
                "at": [r6(cx), r6(cy), -2.0],
                "dir": [0, 0, 1],
            })
            ops.append({
                "id": cut_id,
                "op": "cut",
                "base": current,
                "tools": [tool_id],
            })
            current = cut_id
        return ops, current, bbox, kind
    if kind == "box_pockets":
        # A box with one or two pockets cut down from the top face, each a
        # rectangular pocket or a round blind pocket.
        w, l, h = rng.uniform(28, 56), rng.uniform(28, 56), rng.uniform(16, 34)
        ops = [{
            "id": name,
            "op": "box",
            "size": [r6(w), r6(l), r6(h)],
            "at": [0, 0, 0],
        }]
        bbox = (0.0, w, 0.0, l, 0.0, h)
        current = name
        wall = 3.0
        pocket_count = rng.randint(1, 2)
        placed = []
        for p in range(pocket_count):
            for _attempt in range(30):
                round_pocket = rng.random() < 0.45
                depth = rng.uniform(0.30, 0.60) * h
                if round_pocket:
                    pr = rng.uniform(0.10, 0.20) * min(w, l)
                    if 2.0 * pr + 2.0 * wall >= min(w, l):
                        continue
                    cx = rng.uniform(pr + wall, w - pr - wall)
                    cy = rng.uniform(pr + wall, l - pr - wall)
                    extent = (pr, pr, pr)
                    shape = {
                        "op": "cylinder",
                        "radius": r6(pr),
                        "height": r6(depth + 3.0),
                        "at": [r6(cx), r6(cy), r6(h - depth)],
                        "dir": [0, 0, 1],
                    }
                    placed.append((cx, cy, pr, pr))
                else:
                    sx = rng.uniform(0.22, 0.42) * w
                    sy = rng.uniform(0.22, 0.42) * l
                    if sx + 2.0 * wall >= w or sy + 2.0 * wall >= l:
                        continue
                    cx = rng.uniform(sx / 2.0 + wall, w - sx / 2.0 - wall)
                    cy = rng.uniform(sy / 2.0 + wall, l - sy / 2.0 - wall)
                    extent = (sx, sy, depth)
                    shape = {
                        "op": "box",
                        "size": [r6(sx), r6(sy), r6(depth + 3.0)],
                        "at": [r6(cx - sx / 2.0), r6(cy - sy / 2.0), r6(h - depth)],
                    }
                    placed.append((cx, cy, sx, sy))
                if len(placed) > 1:
                    ox, oy, ow, ol = placed[-2]
                    if abs(cx - ox) < 0.5 * (extent[0] + ow) + wall and \
                            abs(cy - oy) < 0.5 * (extent[1] + ol) + wall:
                        placed.pop()
                        continue
                tool_id = "%s_pocket%d" % (name, p + 1)
                cut_id = "%s_cut%d" % (name, p + 1)
                shape["id"] = tool_id
                ops.append(shape)
                ops.append({
                    "id": cut_id,
                    "op": "cut",
                    "base": current,
                    "tools": [tool_id],
                })
                current = cut_id
                break
        return ops, current, bbox, kind
    if kind == "box":
        w, l, h = rng.uniform(24, 56), rng.uniform(24, 56), rng.uniform(12, 34)
        op = {"id": name, "op": "box", "size": [r6(w), r6(l), r6(h)], "at": [0, 0, 0]}
        bbox = (0.0, w, 0.0, l, 0.0, h)
    elif kind == "cylinder":
        radius, height = rng.uniform(10, 24), rng.uniform(20, 50)
        op = {
            "id": name,
            "op": "cylinder",
            "radius": r6(radius),
            "height": r6(height),
            "at": [0, 0, 0],
            "dir": [0, 0, 1],
        }
        bbox = (-radius, radius, -radius, radius, 0.0, height)
    elif kind == "cone":
        r1 = rng.uniform(12, 24)
        r2 = rng.uniform(1.5, 0.85 * r1)
        height = rng.uniform(20, 50)
        op = {
            "id": name,
            "op": "cone",
            "radius1": r6(r1),
            "radius2": r6(r2),
            "height": r6(height),
            "at": [0, 0, 0],
            "dir": [0, 0, 1],
        }
        rr = max(r1, r2)
        bbox = (-rr, rr, -rr, rr, 0.0, height)
    elif kind == "sphere":
        radius = rng.uniform(12, 24)
        op = {
            "id": name,
            "op": "sphere",
            "radius": r6(radius),
            "at": [0, 0, 0],
        }
        bbox = (-radius, radius, -radius, radius, -radius, radius)
    else:
        major = rng.uniform(12, 24)
        tube = rng.uniform(3.5, min(8.0, 0.42 * major))
        op = {
            "id": name,
            "op": "torus",
            "radius1": r6(major),
            "radius2": r6(tube),
            "at": [0, 0, 0],
            "dir": [0, 0, 1],
        }
        rr = major + tube
        bbox = (-rr, rr, -rr, rr, -tube, tube)
    return [op], name, bbox, kind


def bbox_dims(bbox):
    xmin, xmax, ymin, ymax, zmin, zmax = bbox
    return abs(xmax - xmin), abs(ymax - ymin), abs(zmax - zmin)


def inner_point(rng, bbox, frac=0.3):
    xmin, xmax, ymin, ymax, _, _ = bbox
    w, l, _ = bbox_dims(bbox)
    cx = rng.uniform(xmin + frac * w, xmax - frac * w)
    cy = rng.uniform(ymin + frac * l, ymax - frac * l)
    return cx, cy


def make_tool(rng, tool_id, bbox, kind, boolean_kind):
    bw, bl, bz = bbox_dims(bbox)
    min_xy = max(1.0, min(bw, bl))
    xmin, xmax, ymin, ymax, zmin, zmax = bbox
    tool_kind = kind
    cx, cy = inner_point(rng, bbox, 0.28)
    if tool_kind == "cylinder":
        radius = rng.uniform(0.11, 0.28) * min_xy
        if boolean_kind == "cut":
            if rng.random() < 0.6:
                z0 = zmin - 2.0
                height = bz + 4.0
            else:
                depth = rng.uniform(0.25, 0.65) * bz
                z0 = zmax - depth
                height = depth + 2.5
        else:
            height = rng.uniform(0.3, 0.85) * bz
            z0 = zmax - 0.22 * height
        return {
            "id": tool_id,
            "op": "cylinder",
            "radius": r6(radius),
            "height": r6(height),
            "at": [r6(cx), r6(cy), r6(z0)],
            "dir": [0, 0, 1],
        }
    if tool_kind == "box":
        sx = rng.uniform(0.22, 0.5) * bw
        sy = rng.uniform(0.22, 0.5) * bl
        if boolean_kind == "cut":
            sz = rng.uniform(0.3, 0.68) * bz
            z0 = zmax - 0.7 * sz
        else:
            sz = rng.uniform(0.24, 0.58) * bz
            z0 = zmax - 0.32 * sz
        return {
            "id": tool_id,
            "op": "box",
            "size": [r6(sx), r6(sy), r6(sz)],
            "at": [r6(cx - 0.5 * sx), r6(cy - 0.5 * sy), r6(z0)],
        }
    if tool_kind == "sphere":
        radius = rng.uniform(0.16, 0.35) * min_xy
        if boolean_kind == "cut":
            zc = zmax - rng.uniform(0.05, 0.28) * radius
        else:
            zc = zmax - rng.uniform(0.1, 0.3) * radius
        return {
            "id": tool_id,
            "op": "sphere",
            "radius": r6(radius),
            "at": [r6(cx), r6(cy), r6(zc)],
        }
    if tool_kind == "cone":
        r_big = rng.uniform(0.14, 0.3) * min_xy
        if boolean_kind == "cut":
            r_bot = r_big * rng.uniform(0.45, 0.8)
            depth = rng.uniform(0.25, 0.62) * bz
            return {
                "id": tool_id,
                "op": "cone",
                "radius1": r6(r_bot),
                "radius2": r6(r_big),
                "height": r6(depth + 2.0),
                "at": [r6(cx), r6(cy), r6(zmax - depth)],
                "dir": [0, 0, 1],
            }
        r_top = r_big * rng.uniform(0.0, 0.7)
        height = rng.uniform(0.32, 0.85) * bz
        return {
            "id": tool_id,
            "op": "cone",
            "radius1": r6(r_big),
            "radius2": r6(r_top),
            "height": r6(height),
            "at": [r6(cx), r6(cy), r6(zmax - 0.2 * height)],
            "dir": [0, 0, 1],
        }
    major = rng.uniform(0.16, 0.34) * min_xy
    tube = rng.uniform(0.2, 0.42) * major
    if boolean_kind == "cut":
        zc = zmax - rng.uniform(-0.05, 0.18) * tube
    else:
        zc = zmax - rng.uniform(0.0, 0.25) * tube
    return {
        "id": tool_id,
        "op": "torus",
        "radius1": r6(major),
        "radius2": r6(tube),
        "at": [r6(cx), r6(cy), r6(zc)],
        "dir": [0, 0, 1],
    }


def blend_size(rng, plan, min_len, min_dim):
    mode = plan["mode"]
    tiny = rng.random() < 0.32
    if tiny:
        size = 10.0 ** rng.uniform(math.log10(0.03), math.log10(0.35))
        if plan["kind"] == "fillet":
            size = min(size, max(0.025, 0.35 * min_len))
        else:
            size = min(size, max(0.025, 0.45 * min_len))
    else:
        if mode == "all_edges":
            cap = min(0.75, 0.045 * min_dim)
        elif mode == "direction":
            cap = min(2.5, 0.32 * min_len, 0.14 * min_dim)
        else:
            cap = min(3.2, 0.42 * min_len, 0.16 * min_dim)
        cap = max(cap, 0.06)
        size = cap * rng.uniform(0.22, 0.98)
    size = max(0.02, min(size, 0.42 * min_dim))
    return r6(size)


class HangCase(Exception):
    """Raised when kern-mcp hangs while building a generated case."""

    def __init__(self, case):
        super().__init__(case.get("generation_timeout", "timeout"))
        self.case = case


def generate_case(rng, index, mcp, shapes="basic"):
    """Build one case incrementally, using kern-mcp inspect for real edges."""
    ops = []
    base_name = "base"
    base_ops, base_id, bbox, base_kind = make_base(rng, base_name, shapes)
    ops.extend(base_ops)
    base_name = base_id
    recipe = {"ops": ops, "result": base_name}

    def timed_case(recipe, current_id, stage, boolean_info, blend_info, plan=None):
        if plan is not None:
            plan = dict(plan)
            plan["applied"] = False
            plan["refusal"] = "GENERATION_TIMEOUT"
            plan["refusal_message"] = "kern-mcp did not answer within %.1f s" % mcp.timeout
            blend_info = blend_info + [plan]
        return {
            "name": "blend_%04d" % index,
            "base": base_kind,
            "booleans": boolean_info,
            "blends": blend_info,
            "blend_ops": len(blend_info),
            "generation_timeout": stage,
            "recipe": recipe,
        }

    try:
        data, err = mcp.inspect(recipe, "all")
    except McpTimeout:
        raise HangCase(timed_case(recipe, base_name, "base", [], []))
    if err or data is None or data.get("solids") != 1:
        return None
    volume = float(data.get("volume") or 0.0)
    if volume <= 1e-9:
        return None
    current = base_name
    n_boolean = rng.randint(1, 3)
    boolean_info = []
    for j in range(1, n_boolean + 1):
        boolean_kind = rng.choice(["fuse", "cut"])
        tool_kind = rng.choice(["box", "cylinder", "cone", "sphere", "torus"])
        tool_id = "t%d" % j
        tool_op = make_tool(rng, tool_id, bbox, tool_kind, boolean_kind)
        body_id = "body%d" % j
        ops.append(tool_op)
        ops.append(
            {
                "id": body_id,
                "op": boolean_kind,
                "base": current,
                "tools": [tool_id],
            }
        )
        recipe = {"ops": ops, "result": body_id}
        try:
            new_data, new_err = mcp.inspect(recipe, "all")
        except McpTimeout:
            info = boolean_info + [{"op": boolean_kind, "tool": tool_kind, "timeout": True}]
            raise HangCase(timed_case(recipe, body_id, "boolean%d" % j, info, []))
        if new_err or new_data is None:
            return None
        if new_data.get("solids") != 1 or not new_data.get("valid", False):
            return None
        new_volume = float(new_data.get("volume") or 0.0)
        if new_volume <= 1e-9 or abs(new_volume - volume) <= 1e-6:
            return None
        volume = new_volume
        current = body_id
        raw_bbox = new_data.get("bbox") or {}
        try:
            mn, mx = raw_bbox["min"], raw_bbox["max"]
            bbox = (mn[0], mx[0], mn[1], mx[1], mn[2], mx[2])
        except Exception:
            pass
        boolean_info.append(
            {"op": boolean_kind, "tool": tool_kind, "volume": new_volume}
        )

    # Number the lines for readable error messages.
    for line, op in enumerate(ops, 1):
        op["line"] = line

    n_blend_want = rng.randint(1, 3)
    blend_info = []
    blend_ops = 0
    for k in range(1, n_blend_want + 1):
        try:
            data, err = mcp.inspect({"ops": ops, "result": current}, "all")
        except McpTimeout:
            raise HangCase(
                timed_case(
                    {"ops": ops, "result": current},
                    current,
                    "blend_edge_list%d" % k,
                    boolean_info,
                    blend_info,
                )
            )
        if err or data is None:
            break
        edge_list = [
            edge
            for edge in (data.get("edge_list") or [])
            if not edge.get("seam") and float(edge.get("length") or 0.0) > 1e-5
        ]
        face_list = data.get("face_list") or []
        if not edge_list:
            break
        min_dim = min(bbox_dims(bbox))
        mode_roll = rng.random()
        plan = {"selector_mode": None}
        selectors = []
        if mode_roll < 0.58:
            plan["mode"] = "near"
            want_several = rng.random() >= 0.58
            count = (
                rng.randint(2, min(3, len(edge_list)))
                if want_several and len(edge_list) > 1
                else 1
            )
            chosen = rng.sample(edge_list, count)
            selectors = [{"near": [r6(v) for v in e["near"]]} for e in chosen]
            min_len = min(float(e.get("length") or 0.0) for e in chosen)
            plan["selector_mode"] = "near"
            plan["edge_count"] = count
            plan["edges"] = [e.get("name") for e in chosen]
        elif mode_roll < 0.83:
            eligible = []
            for face in face_list:
                if face.get("kind") != "plane":
                    continue
                outward = face.get("outward") or face.get("geometry", {}).get("normal") or []
                if len(outward) != 3:
                    continue
                axis = max(range(3), key=lambda a: abs(outward[a]))
                if abs(abs(outward[axis]) - 1.0) <= 1e-5:
                    eligible.append((face, "xyz"[axis], outward[axis] > 0))
            if eligible:
                face, axis_name, positive = rng.choice(eligible)
                face_name = face.get("name")
                fedges = [
                    e
                    for e in edge_list
                    if face_name in (e.get("faces") or [])
                ]
                if fedges:
                    selectors = [{"face": [r6(v) for v in face["near"]]}]
                    min_len = min(float(e.get("length") or 0.0) for e in fedges)
                    plan["mode"] = "direction"
                    plan["selector_mode"] = "direction"
                    plan["direction"] = ("+" if positive else "-") + axis_name
                    plan["edge_count"] = len(fedges)
                    plan["edges"] = [e.get("name") for e in fedges]
                    plan["face"] = face_name
            if not selectors:
                # no axis-normal planar face: fall back to one near edge
                edge = rng.choice(edge_list)
                selectors = [{"near": [r6(v) for v in edge["near"]]}]
                min_len = float(edge.get("length") or 0.0)
                plan["mode"] = "near"
                plan["selector_mode"] = "near"
                plan["edge_count"] = 1
                plan["edges"] = [edge.get("name")]
        else:
            plan["mode"] = "all_edges"
            selectors = [{"all_edges": True}]
            lengths = [float(e.get("length") or 0.0) for e in edge_list]
            min_len = min(lengths) if lengths else min_dim * 2.0
            plan["selector_mode"] = "all_edges"
            plan["edge_count"] = len(edge_list)
        kind = "fillet" if rng.random() < 0.52 else "chamfer"
        plan["kind"] = kind
        size = blend_size(rng, plan, min_len, min_dim)
        blend_id = "blend%d" % k
        op = {
            "id": blend_id,
            "op": kind,
            "base": current,
            "edges": selectors,
            "line": len(ops) + 1,
        }
        if kind == "fillet":
            op["radius"] = size
        else:
            op["distance"] = size
        ops.append(op)
        blend_ops += 1
        plan.update({"name": blend_id, "size": size, "applied": False})
        next_recipe = {"ops": ops, "result": blend_id}
        try:
            next_data, next_err = mcp.inspect(next_recipe, "all")
        except McpTimeout:
            raise HangCase(
                timed_case(
                    next_recipe,
                    blend_id,
                    "blend_build%d" % k,
                    boolean_info,
                    blend_info,
                    plan=plan,
                )
            )
        if next_err or next_data is None:
            detail = (next_err or {}).get("error") or next_err or {}
            plan["refusal"] = detail.get("code", "UNKNOWN")
            plan["refusal_message"] = detail.get("message", "")
            blend_info.append(plan)
            current = blend_id
            break
        plan["applied"] = True
        blend_info.append(plan)
        current = blend_id
        raw_bbox = next_data.get("bbox") or {}
        try:
            mn, mx = raw_bbox["min"], raw_bbox["max"]
            bbox = (mn[0], mx[0], mn[1], mx[1], mn[2], mx[2])
        except Exception:
            pass

    case = {
        "name": "blend_%04d" % index,
        "base": base_kind,
        "booleans": boolean_info,
        "blends": blend_info,
        "blend_ops": blend_ops,
        "recipe": {"ops": ops, "result": current},
    }
    return case


def generate_cases(
    seed,
    count,
    mcp_path,
    log=print,
    checkpoint=None,
    mcp_timeout=DEFAULT_MCP_TIMEOUT,
    resume=False,
    shapes="basic",
):
    rng = random.Random(seed)
    client = McpClient(mcp_path)
    client.timeout = mcp_timeout
    cases = []
    attempts = 0
    timeouts = 0
    if resume and checkpoint and os.path.exists(checkpoint):
        with open(checkpoint, encoding="utf-8") as handle:
            payload = json.load(handle)
        if payload.get("seed") == seed and payload.get("cases"):
            cases = list(payload["cases"])
            state = payload.get("rng_state")
            if state:
                rng.setstate((state[0], tuple(state[1]), state[2]))
            attempts = int(payload.get("attempts") or len(cases))
            log("resuming with %d cases (%d attempts)" % (len(cases), attempts))

    def save():
        if not checkpoint:
            return
        tmp = checkpoint + ".tmp"
        with open(tmp, "w", encoding="utf-8") as handle:
            json.dump(
                {
                    "seed": seed,
                    "count": len(cases),
                    "attempts": attempts,
                    "rng_state": rng.getstate(),
                    "cases": cases,
                },
                handle,
            )
        os.replace(tmp, checkpoint)

    try:
        while len(cases) < count:
            attempts += 1
            if attempts > count * 40:
                raise RuntimeError("generator could not produce enough valid bases (%d of %d)" % (len(cases), count))
            try:
                case = generate_case(rng, len(cases) + 1, client, shapes)
            except HangCase as hang:
                case = hang.case
                timeouts += 1
                log(
                    "kern-mcp timeout on %s stage %s (%d total)"
                    % (case["name"], case.get("generation_timeout"), timeouts)
                )
                client.close()
                client = McpClient(mcp_path)
                client.timeout = mcp_timeout
            if case is None:
                continue
            cases.append(case)
            if len(cases) % 10 == 0 or len(cases) == count:
                save()
            if len(cases) % 50 == 0:
                log("generated %d / %d cases (%d attempts)" % (len(cases), count, attempts))
    finally:
        client.close()
    save()
    log("generated %d cases in %d attempts (%d timeouts)" % (len(cases), attempts, timeouts))
    return {"seed": seed, "count": len(cases), "cases": cases}


# --------------------------------------------------------------------------
# FreeCAD/OCCT reference builder (runs inside freecadcmd Python)
# --------------------------------------------------------------------------
def fc_arguments():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    if argv and argv[0] in ("fc-run", "fc_refs"):
        argv = argv[1:]
    cases = out = None
    index = 0
    while index < len(argv):
        if argv[index] == "--cases":
            cases = argv[index + 1]
            index += 2
        elif argv[index] == "--out":
            out = argv[index + 1]
            index += 2
        else:
            index += 1
    if not cases or not out:
        raise SystemExit("usage: fc-run --cases cases.json --out refs.json")
    return cases, out


def fc_run(cases_path, out_path):
    # Imported only when this script is executed by FreeCAD's Python.
    import FreeCAD  # noqa: F401
    from FreeCAD import Part, Vector

    def vec(point):
        return Vector(point[0], point[1], point[2])

    def solid_of(shape):
        if shape.ShapeType == "Compound":
            solids = shape.Solids
            if len(solids) == 1:
                return solids[0]
            if len(solids) == 0:
                raise ValueError("compound has no solids")
        return shape

    def primitive(op):
        kind = op["op"]
        at = op.get("at", [0, 0, 0])
        if kind == "box":
            return Part.makeBox(op["size"][0], op["size"][1], op["size"][2], vec(at))
        if kind == "cylinder":
            return Part.makeCylinder(
                op["radius"], op["height"], vec(at), vec(op.get("dir", [0, 0, 1]))
            )
        if kind == "sphere":
            return Part.makeSphere(op["radius"], vec(at))
        if kind == "cone":
            return Part.makeCone(
                op["radius1"],
                op["radius2"],
                op["height"],
                vec(at),
                vec(op.get("dir", [0, 0, 1])),
            )
        if kind == "torus":
            return Part.makeTorus(
                op["radius1"],
                op["radius2"],
                vec(at),
                vec(op.get("dir", [0, 0, 1])),
            )
        raise ValueError("unknown primitive %r" % kind)

    def nearest_edge(shape, near):
        target = Part.Vertex(vec(near))
        scored = []
        for edge in shape.Edges:
            try:
                distance = float(edge.distToShape(target)[0])
            except Exception:
                continue
            if not math.isfinite(distance):
                continue
            # A seam edge is used by one face; a real rim edge is shared by
            # two. When a near point lands where a FreeCAD seam crosses the rim
            # (the seam's angular origin can differ from kern's), prefer the
            # shared edge instead of the seam, which a blend ignores.
            support = 0
            for face in shape.Faces:
                if any(edge.isSame(other) for other in face.Edges):
                    support += 1
            scored.append((distance, -support, edge))
        if not scored:
            return None, None
        nearest = min(item[0] for item in scored)
        tied = [item for item in scored if item[0] <= nearest + 1e-6]
        best = min(tied, key=lambda item: (item[1], item[0]))
        return best[2], best[0]

    def nearest_face(shape, near):
        target = Part.Vertex(vec(near))
        best, best_d = None, None
        for face in shape.Faces:
            try:
                distance = face.distToShape(target)[0]
            except Exception:
                continue
            if best_d is None or distance < best_d:
                best, best_d = face, distance
        return best, best_d

    def unique_edges(edges):
        result = []
        for edge in edges:
            if not any(edge.isSame(other) for other in result):
                result.append(edge)
        return result

    def resolve_edges(shape, selector, max_near):
        if selector.get("all_edges"):
            return list(shape.Edges), max_near
        if "near" in selector:
            edge, distance = nearest_edge(shape, selector["near"])
            if edge is None or distance is None or distance > 0.25:
                raise ValueError(
                    "near %r matched no edge (closest %s)" % (selector["near"], distance)
                )
            return [edge], max(max_near, distance)
        if "face" in selector:
            face, distance = nearest_face(shape, selector["face"])
            if face is None or distance is None or distance > 0.25:
                raise ValueError(
                    "face %r matched no face (closest %s)" % (selector["face"], distance)
                )
            edges = unique_edges(face.Edges)
            if not edges:
                raise ValueError("face %r has no edges" % (selector["face"],))
            return edges, max(max_near, distance)
        raise ValueError("empty or unsupported selector %r" % (selector,))

    def run_case(case):
        objects = {}
        max_near = 0.0
        for op in case["recipe"]["ops"]:
            kind = op["op"]
            if kind in ("box", "cylinder", "sphere", "cone", "torus"):
                objects[op["id"]] = primitive(op)
                continue
            if kind in ("cut", "fuse"):
                base = objects[op["base"]]
                for tool_id in op["tools"]:
                    tool = objects[tool_id]
                    base = base.cut(tool) if kind == "cut" else base.fuse(tool)
                objects[op["id"]] = solid_of(base)
                continue
            if kind in ("fillet", "chamfer"):
                base = objects[op["base"]]
                edges = []
                for selector in op["edges"]:
                    resolved, max_near = resolve_edges(base, selector, max_near)
                    for edge in resolved:
                        if not any(edge.isSame(other) for other in edges):
                            edges.append(edge)
                if not edges:
                    raise ValueError("selector matched no edges")
                if kind == "fillet":
                    result = base.makeFillet(op["radius"], edges)
                else:
                    result = base.makeChamfer(op["distance"], edges)
                objects[op["id"]] = solid_of(result)
                continue
            raise ValueError("unknown op %r" % kind)
        shape = solid_of(objects[case["recipe"]["result"]])
        if shape.ShapeType != "Solid":
            raise ValueError("result is %s" % shape.ShapeType)
        if len(shape.Solids) != 1:
            raise ValueError("%d solids" % len(shape.Solids))
        valid = bool(shape.isValid())
        if not valid:
            raise ValueError("FreeCAD result is not valid")
        center = shape.CenterOfMass
        return {
            "ok": True,
            "volume": shape.Volume,
            "area": shape.Area,
            "center": [center.x, center.y, center.z],
            "faces": len(shape.Faces),
            "edges": len(shape.Edges),
            "solids": len(shape.Solids),
            "valid": valid,
            "max_near": max_near,
            "surfaces": sorted(set(face.Surface.TypeId for face in shape.Faces)),
        }

    payload = json.load(open(cases_path, encoding="utf-8"))
    refs = {}
    built = 0
    for index, case in enumerate(payload["cases"], 1):
        try:
            result = run_case(case)
            built += 1
            refs[case["name"]] = result
        except Exception as exc:
            refs[case["name"]] = {
                "ok": False,
                "error": "%s: %s" % (type(exc).__name__, exc),
            }
        if index % 50 == 0:
            print("FreeCAD %d / %d (%d built)" % (index, len(payload["cases"]), built), flush=True)
    with open(out_path, "w", encoding="utf-8") as handle:
        json.dump(refs, handle, indent=1)
    print("FreeCAD built %d of %d cases" % (built, len(refs)), flush=True)


def run_freecad(cases_path, refs_path, freecad=None):
    freecad = freecad or find_freecad()
    if not freecad:
        raise SystemExit("FreeCAD not found: set FREECADCMD or install FreeCAD 1.x")
    # Run the FreeCAD-side code with FreeCAD's bundled Python: freecadcmd would
    # treat the .json arguments as documents to open.
    python = os.path.join(os.path.dirname(freecad), "python.exe")
    if not os.path.exists(python):
        python = os.path.join(os.path.dirname(freecad), "python")
    fc_dir = os.path.dirname(os.path.dirname(freecad))
    env = dict(os.environ)
    env["PYTHONPATH"] = os.pathsep.join(
        [os.path.join(fc_dir, "bin"), os.path.join(fc_dir, "lib"), env.get("PYTHONPATH", "")]
    )
    cmd = [
        python,
        os.path.abspath(__file__),
        "fc-run",
        "--cases",
        cases_path,
        "--out",
        refs_path,
    ]
    print("running FreeCAD: %s" % " ".join(cmd), flush=True)
    proc = subprocess.run(cmd, cwd=ROOT, text=True, env=env)
    if proc.returncode != 0:
        raise SystemExit("FreeCAD failed with exit code %s" % proc.returncode)
    if not os.path.exists(refs_path):
        raise SystemExit("FreeCAD did not write %s" % refs_path)


# --------------------------------------------------------------------------
# kern comparison and classification
# --------------------------------------------------------------------------
def run_kern_measure(kern, recipe, work_dir, name, timeout):
    recipe_path = os.path.join(work_dir, name + ".json")
    with open(recipe_path, "w", encoding="utf-8") as handle:
        json.dump(recipe, handle)
    t0 = time.monotonic()
    try:
        proc = subprocess.run(
            [kern, "measure", recipe_path, "--json"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            cwd=ROOT,
        )
        elapsed = time.monotonic() - t0
    except subprocess.TimeoutExpired:
        return {"kind": "HANG", "elapsed": time.monotonic() - t0, "detail": "timeout after %g s" % timeout}
    except OSError as exc:
        return {"kind": "CRASH", "elapsed": time.monotonic() - t0, "detail": "cannot run kern: %s" % exc}
    payload = None
    for line in (proc.stdout or "").splitlines():
        line = line.strip()
        if line.startswith("{"):
            try:
                payload = json.loads(line)
            except Exception:
                pass
    if payload is None:
        return {
            "kind": "CRASH",
            "elapsed": elapsed,
            "returncode": proc.returncode,
            "stdout": (proc.stdout or "")[-300:],
            "stderr": (proc.stderr or "")[-300:],
        }
    if proc.returncode == 0 and payload.get("ok"):
        return {
            "kind": "BUILT",
            "elapsed": elapsed,
            "volume": payload.get("volume"),
            "area": payload.get("area"),
            "center": payload.get("center"),
            "bbox": payload.get("bbox"),
        }
    error = payload.get("error") or {}
    code = str(error.get("code") or "UNKNOWN")
    return {
        "kind": "REFUSED",
        "elapsed": elapsed,
        "code": code,
        "message": str(error.get("message") or ""),
        "op": error.get("op"),
        "line": error.get("line"),
    }


def fallback_verify(case, kern_result, work_dir):
    """Independent fallback check when FreeCAD refused but kern built.

    Returns (verified: bool, detail: str).  For now only a mesh-volume sanity
    check of a single simple primitive with one blend is supported; cases that
    cannot be independently checked are reported as KERN_ONLY instead of OK.
    """
    recipe = case["recipe"]
    ops = recipe.get("ops") or []
    blends = [op for op in ops if op.get("op") in ("fillet", "chamfer")]
    primitives = [op for op in ops if op.get("op") in ("box", "cylinder", "cone", "sphere", "torus")]
    if len(blends) == 1 and len(primitives) == 1 and len(ops) == 2:
        prim = primitives[0]
        blend = blends[0]
        # A closed-form check is possible for a box with one straight edge.
        if prim.get("op") == "box" and not any(prim.get("at", [0, 0, 0])):
            sx, sy, sz = prim["size"]
            selectors = blend.get("edges") or []
            if len(selectors) == 1 and "near" in selectors[0]:
                near = selectors[0]["near"]
                # Four edges parallel to each axis at the given midpoint.
                deltas = []
                for axis, size in enumerate((sx, sy, sz)):
                    # distance of near point from each of the 4 corners of the
                    # box edge line along this axis
                    if axis == 0:
                        candidates = [(0, 0), (0, sz), (sy, 0), (sy, sz)]
                    elif axis == 1:
                        candidates = [(0, 0), (0, sz), (sx, 0), (sx, sz)]
                    else:
                        candidates = [(0, 0), (0, sy), (sx, 0), (sx, sy)]
                    for a, b in candidates:
                        if axis == 0:
                            p = (near[0], a, b)
                        elif axis == 1:
                            p = (a, near[1], b)
                        else:
                            p = (a, b, near[2])
                        deltas.append((axis, a, b, sum((near[k] - p[k]) ** 2 for k in range(3))))
                axis, a, b, dist2 = min(deltas, key=lambda item: item[3])
                if dist2 < 1e-8:
                    length = (sx, sy, sz)[axis]
                    size = float(blend.get("radius" if blend["op"] == "fillet" else "distance"))
                    if size > 0 and 2.0 * size < min(s for i, s in enumerate((sx, sy, sz)) if i != axis) + 1e-9:
                        base_volume = sx * sy * sz
                        if blend["op"] == "fillet":
                            # removed cross-section per unit length: square r^2 minus quarter circle
                            removed = (size * size - math.pi * size * size / 4.0) * length
                        else:
                            removed = 0.5 * size * size * length
                        expected = base_volume - removed
                        got = float(kern_result["volume"])
                        rel = abs(got - expected) / max(abs(expected), 1.0)
                        if rel <= 1e-6:
                            return True, "closed-form box edge rel %.2e" % rel
                        return False, "closed-form box edge mismatch rel %.2e (kern %.6f expected %.6f)" % (rel, got, expected)
    return False, "no independent fallback for this recipe"


def exact_sphere_chamfer_verify(case, kern_result):
    """Independent closed-form check for one exact family.

    The union of two overlapping spheres followed by one equal-distance
    chamfer on their intersection circle: the chamfer flat is the ruled
    surface between the two offset circles, which is a cone, and the added
    notch wedge is a solid of revolution about the centre line.  OCCT's
    general chamfer builder fits BSpline patches for this edge; for a large
    chamfer its fitted patches can sag well away from the exact cone, so the
    FreeCAD reference itself can disagree with the exact shape.  This check
    is only consulted when kern and FreeCAD disagree; it computes volume and
    area from the primitive parameters and the chamfer distance alone.
    """
    recipe = case.get("recipe") or {}
    ops = recipe.get("ops") or []
    if len(ops) != 4:
        return False, "not a two-sphere union with one chamfer"
    spheres = [op for op in ops if op.get("op") == "sphere"]
    fuses = [op for op in ops if op.get("op") == "fuse"]
    chamfers = [op for op in ops if op.get("op") == "chamfer"]
    if len(spheres) != 2 or len(fuses) != 1 or len(chamfers) != 1:
        return False, "not a two-sphere union with one chamfer"
    chamfer = chamfers[0]
    selectors = chamfer.get("edges") or []
    if len(selectors) != 1 or "near" not in selectors[0] or "distance" not in chamfer:
        return False, "chamfer selector or distance not supported"
    if any(op.get("dir", [0, 0, 1]) != [0, 0, 1] for op in spheres):
        return False, "sphere direction unsupported"
    (x0, y0, z0), r1 = spheres[0].get("at", [0, 0, 0]), float(spheres[0]["radius"])
    (x1, y1, z1), r2 = spheres[1].get("at", [0, 0, 0]), float(spheres[1]["radius"])
    dx, dy, dz = x1 - x0, y1 - y0, z1 - z0
    length = math.sqrt(dx * dx + dy * dy + dz * dz)
    if not (abs(r1 - r2) < length < r1 + r2) or length <= 0.0 or r1 <= 0.0 or r2 <= 0.0:
        return False, "spheres do not overlap in a circle"
    distance = float(chamfer["distance"])
    if not (distance > 0.0 and distance < 2.0 * min(r1, r2)):
        return False, "chamfer distance out of range"
    # Meridian section: sphere 1 centred at (0, 0), sphere 2 at (length, 0),
    # coordinates (z along the centre line, r radial).
    x = (length * length + r1 * r1 - r2 * r2) / (2.0 * length)
    a = math.sqrt(max(r1 * r1 - x * x, 0.0))
    if a <= 0.0:
        return False, "degenerate intersection circle"
    h1 = r1 - x
    h2 = r2 - (length - x)
    if h1 <= 0.0 or h2 <= 0.0:
        return False, "overlap caps are empty"
    overlap = math.pi * h1 * h1 * (r1 - h1 / 3.0) + math.pi * h2 * h2 * (r2 - h2 / 3.0)
    base_volume = 4.0 / 3.0 * math.pi * (r1 ** 3 + r2 ** 3) - overlap
    base_area = (4.0 * math.pi * r1 * r1 - 2.0 * math.pi * r1 * h1) + (
        4.0 * math.pi * r2 * r2 - 2.0 * math.pi * r2 * h2
    )
    phi1 = math.atan2(a, x)
    phi2 = math.atan2(a, x - length)
    delta1 = 2.0 * math.asin(distance / (2.0 * r1))
    delta2 = 2.0 * math.asin(distance / (2.0 * r2))

    def p1(phi):
        return (r1 * math.cos(phi), r1 * math.sin(phi))

    def p2(phi):
        return (length + r2 * math.cos(phi), r2 * math.sin(phi))

    p_start = (x, a)
    p1_end = p1(phi1 + delta1)
    p2_end = p2(phi2 - delta2)
    # The kept union surface is the side of each sphere away from the other
    # centre; the trim points must be on it.
    if math.hypot(p1_end[0] - length, p1_end[1]) < r2 - 1e-9 * r2:
        return False, "first trim is not outside the other sphere"
    if math.hypot(p2_end[0], p2_end[1]) < r1 - 1e-9 * r1:
        return False, "second trim is not outside the other sphere"
    # The wedge is filled only when the old corner is a notch (the union of
    # two overlapping spheres always has a concave corner at the circle).
    near = selectors[0]["near"]
    ux, uy, uz = dx / length, dy / length, dz / length
    rel = (near[0] - x0, near[1] - y0, near[2] - z0)
    axial = rel[0] * ux + rel[1] * uy + rel[2] * uz
    radial = math.sqrt(max(rel[0] ** 2 + rel[1] ** 2 + rel[2] ** 2 - axial ** 2, 0.0))
    if abs(axial - x) > 1e-3 * (1.0 + a) or abs(radial - a) > 1e-3 * (1.0 + a):
        # The near point is not on the intersection circle; do not guess which
        # other edge is meant.
        return False, "chamfer selector is not on the sphere intersection circle"
    steps = 20000
    points = []
    for i in range(steps + 1):
        points.append(p1(phi1 + delta1 * i / steps))
    points.append(p2_end)
    for i in range(1, steps + 1):
        points.append(p2(phi2 - delta2 * (1.0 - i / steps)))
    # Signed area and first radial moment of the meridian wedge by the
    # shoelace rule; the polygon is a very fine approximation of the two
    # circular arcs plus the flat chord.
    area2 = 0.0
    radial_first = 0.0
    count = len(points)
    for i in range(count):
        z_a, r_a = points[i]
        z_b, r_b = points[(i + 1) % count]
        cross = z_a * r_b - z_b * r_a
        area2 += cross
        radial_first += (r_a + r_b) * cross / 6.0
    wedge_area = area2 / 2.0
    if wedge_area < 0.0:
        # Reversing the polygon flips both signs; take the positive area and
        # the corresponding radial moment.
        radial_first = -radial_first
    # Pappus: the wedge volume is 2*pi times its first radial moment.
    wedge_volume = abs(2.0 * math.pi * radial_first)
    band1 = 2.0 * math.pi * r1 * r1 * abs(math.cos(phi1 + delta1) - math.cos(phi1))
    band2 = 2.0 * math.pi * r2 * r2 * abs(math.cos(phi2 - delta2) - math.cos(phi2))
    r1_trim = r1 * math.sin(phi1 + delta1)
    r2_trim = r2 * math.sin(phi2 - delta2)
    slant = math.hypot(p2_end[0] - p1_end[0], p2_end[1] - p1_end[1])
    cone_area = math.pi * (r1_trim + r2_trim) * slant
    expected_volume = base_volume + wedge_volume
    expected_area = base_area - band1 - band2 + cone_area
    got_volume = float(kern_result["volume"])
    got_area = float(kern_result["area"])
    rel_v = abs(got_volume - expected_volume) / max(abs(expected_volume), 1.0)
    rel_a = abs(got_area - expected_area) / max(abs(expected_area), 1.0)
    detail = "exact two-sphere chamfer: volume %.6f area %.6f (rel %.2e / %.2e)" % (
        expected_volume,
        expected_area,
        rel_v,
        rel_a,
    )
    if rel_v <= 1e-5 and rel_a <= 1e-5:
        return True, detail
    return False, detail


def compare_cases(cases_path, refs_path, kern, out_path, work_dir, tol=DEFAULT_TOL, timeout=60.0):
    payload = json.load(open(cases_path, encoding="utf-8"))
    cases = payload["cases"]
    refs = json.load(open(refs_path, encoding="utf-8")) if refs_path and os.path.exists(refs_path) else {}
    os.makedirs(work_dir, exist_ok=True)
    rows = []
    for index, case in enumerate(cases, 1):
        name = case["name"]
        ref = refs.get(name, {"ok": False, "error": "missing reference"})
        result = run_kern_measure(kern, case["recipe"], work_dir, name, timeout)
        row = {
            "name": name,
            "seed": payload.get("seed"),
            "base": case.get("base"),
            "booleans": case.get("booleans"),
            "blends": case.get("blends"),
            "blend_ops": case.get("blend_ops"),
            "kern": result["kind"],
            "ref_ok": bool(ref.get("ok")),
        }
        if result["kind"] == "BUILT":
            row["kern_volume"] = result["volume"]
            row["kern_area"] = result["area"]
            row["kern_elapsed"] = result["elapsed"]
            if ref.get("ok"):
                dv = abs(result["volume"] - ref["volume"]) / max(abs(ref["volume"]), 1.0)
                da = abs(result["area"] - ref["area"]) / max(abs(ref["area"]), 1.0)
                row.update(
                    {
                        "dv": dv,
                        "da": da,
                        "ref_volume": ref["volume"],
                        "ref_area": ref["area"],
                        "ref_valid": ref.get("valid"),
                        "ref_faces": ref.get("faces"),
                        "ref_max_near": ref.get("max_near"),
                    }
                )
                if dv > tol or da > tol:
                    verified, detail = exact_sphere_chamfer_verify(case, result)
                    row["exact_check"] = detail
                    row["class"] = "OK" if verified else "WRONG"
                else:
                    row["class"] = "OK"
            else:
                verified, detail = fallback_verify(case, result, work_dir)
                row["fallback"] = detail
                row["ref_error"] = ref.get("error")
                row["class"] = "OK" if verified else "KERN_ONLY"
        elif result["kind"] == "REFUSED":
            row["kern_code"] = result["code"]
            row["message"] = result["message"]
            row["kern_op"] = result.get("op")
            row["kern_line"] = result.get("line")
            if "INVALID" in result["code"]:
                row["class"] = "INVALID"
            elif ref.get("ok"):
                row["class"] = "REFUSED"
            else:
                row["class"] = "BOTH_REFUSED"
                row["ref_error"] = ref.get("error")
        elif result["kind"] == "HANG":
            row["class"] = "HANG"
            row["detail"] = result.get("detail", "timeout")
            row["ref_error"] = ref.get("error")
        else:
            row["class"] = "CRASH"
            row["detail"] = result.get("detail", "")
            row["returncode"] = result.get("returncode")
            row["stderr"] = result.get("stderr", "")
            row["ref_error"] = ref.get("error")
        rows.append(row)
        if index % 50 == 0:
            print("compared %d / %d" % (index, len(cases)), flush=True)
    classes = Counter(row["class"] for row in rows)
    summary = {
        "seed": payload.get("seed"),
        "count": len(rows),
        "tol": tol,
        "classes": dict(classes),
        "ref_ok": sum(1 for row in rows if row["ref_ok"]),
    }
    with open(out_path, "w", encoding="utf-8") as handle:
        json.dump({"summary": summary, "results": rows}, handle, indent=1)
    print("TOTAL", dict(classes), "ref_ok", summary["ref_ok"])
    by_base = defaultdict(Counter)
    for row in rows:
        by_base[row.get("base") or "?"][row["class"]] += 1
    for base in sorted(by_base):
        print("%-10s %s" % (base, dict(by_base[base])))
    measured = [row for row in rows if "dv" in row]
    if measured:
        worst_v = max(measured, key=lambda r: r["dv"])
        worst_a = max(measured, key=lambda r: r["da"])
        print("worst volume %.3e %s" % (worst_v["dv"], worst_v["name"]))
        print("worst area   %.3e %s" % (worst_a["da"], worst_a["name"]))
    for cls in ("WRONG", "INVALID", "HANG", "CRASH", "KERN_ONLY"):
        subset = [row for row in rows if row["class"] == cls]
        if not subset:
            continue
        print("--- %s (%d)" % (cls, len(subset)))
        for row in subset[:25]:
            print(
                "  %s %s"
                % (
                    row["name"],
                    row.get("detail")
                    or row.get("message")
                    or row.get("ref_error")
                    or "",
                )
            )
    refused = [row for row in rows if row["class"] == "REFUSED"]
    if refused:
        reasons = Counter(
            (row.get("kern_code"), row.get("message", "")[:160]) for row in refused
        )
        print("--- REFUSED classes (%d)" % len(refused))
        for (code, message), count in reasons.most_common(15):
            print("  %4d %-18s %s" % (count, code, message))
    both = [row for row in rows if row["class"] == "BOTH_REFUSED"]
    if both:
        print("BOTH_REFUSED %d" % len(both))
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)

    gen = sub.add_parser("gen", help="generate seeded cases with kern-mcp inspect")
    gen.add_argument("--seed", type=int, default=20261220)
    gen.add_argument("--count", type=int, default=400)
    gen.add_argument("--kern-mcp", default=None)
    gen.add_argument("--mcp-timeout", type=float, default=DEFAULT_MCP_TIMEOUT)
    gen.add_argument("--resume", action="store_true")
    gen.add_argument("--shapes", choices=["basic", "extended"], default="basic")
    gen.add_argument("--out", required=True)

    fc = sub.add_parser("fc", help="measure FreeCAD references")
    fc.add_argument("--cases", required=True)
    fc.add_argument("--refs", required=True)
    fc.add_argument("--freecad", default=None)

    fcrun = sub.add_parser("fc-run", help="FreeCAD-side entry point")
    fcrun.add_argument("--cases", required=True)
    fcrun.add_argument("--out", required=True)

    cmp_ = sub.add_parser("compare", help="run kern and classify against references")
    cmp_.add_argument("--cases", required=True)
    cmp_.add_argument("--refs", default="")
    cmp_.add_argument("--kern", default=None)
    cmp_.add_argument("--out", required=True)
    cmp_.add_argument("--work", default=None)
    cmp_.add_argument("--tol", type=float, default=DEFAULT_TOL)
    cmp_.add_argument("--timeout", type=float, default=60.0)

    run = sub.add_parser("run", help="generate, measure in FreeCAD and compare")
    run.add_argument("--seed", type=int, default=20261220)
    run.add_argument("--count", type=int, default=400)
    run.add_argument("--outdir", required=True)
    run.add_argument("--kern", default=None)
    run.add_argument("--kern-mcp", default=None)
    run.add_argument("--mcp-timeout", type=float, default=DEFAULT_MCP_TIMEOUT)
    run.add_argument("--freecad", default=None)
    run.add_argument("--tol", type=float, default=DEFAULT_TOL)
    run.add_argument("--timeout", type=float, default=60.0)
    run.add_argument("--shapes", choices=["basic", "extended"], default="basic")

    args = parser.parse_args()
    if args.mode == "gen":
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        cases = generate_cases(
            args.seed,
            args.count,
            args.kern_mcp or default_mcp(),
            checkpoint=args.out,
            mcp_timeout=args.mcp_timeout,
            resume=args.resume,
            shapes=args.shapes,
        )
        with open(args.out, "w", encoding="utf-8") as handle:
            json.dump(cases, handle)
    elif args.mode == "fc":
        run_freecad(args.cases, args.refs, args.freecad)
    elif args.mode == "fc-run":
        fc_run(args.cases, args.out)
    elif args.mode == "compare":
        work = args.work or os.path.join(os.path.dirname(os.path.abspath(args.out)), "work")
        compare_cases(
            args.cases,
            args.refs,
            args.kern or default_kern(),
            args.out,
            work,
            tol=args.tol,
            timeout=args.timeout,
        )
    else:
        os.makedirs(args.outdir, exist_ok=True)
        cases_path = os.path.join(args.outdir, "cases.json")
        refs_path = os.path.join(args.outdir, "refs.json")
        results_path = os.path.join(args.outdir, "results.json")
        work_dir = os.path.join(args.outdir, "work")
        kern = args.kern or default_kern()
        cases = generate_cases(
            args.seed,
            args.count,
            args.kern_mcp or default_mcp(kern),
            checkpoint=cases_path,
            mcp_timeout=args.mcp_timeout,
            shapes=args.shapes,
        )
        with open(cases_path, "w", encoding="utf-8") as handle:
            json.dump(cases, handle)
        run_freecad(cases_path, refs_path, args.freecad)
        compare_cases(
            cases_path,
            refs_path,
            kern,
            results_path,
            work_dir,
            tol=args.tol,
            timeout=args.timeout,
        )


if __name__ == "__main__":
    main()
