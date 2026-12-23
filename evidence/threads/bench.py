"""Time `kern mesh` on every threaded recipe and check the STL it writes.

usage: python evidence/threads/bench.py KERN_EXE OUT.json [--cap SECONDS] [--only TEXT] [--stl-only]

Each part is meshed as STL (default options), STL (0.2 mm / 15 deg) and 3MF.
The STL is welded at single precision and checked here, independently of kern:
every directed edge once with its reverse once, and its volume against
`kern measure`. Every run is wall-clock, capped, one at a time.
"""
import glob
import json
import os
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


def option(name, default):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


def recipes():
    names = glob.glob(os.path.join(HERE, "recipes", "*.json"))
    names += glob.glob(os.path.join(ROOT, "evidence", "round22", "recipes", "w22_thread_*.json"))
    names += [
        os.path.join(ROOT, "evidence", "ai_usability_round2", "recipes", "ai2_threaded_rod.json"),
        os.path.join(ROOT, "evidence", "round20", "recipes_first", "r20_bottle_neck_thread.json"),
        os.path.join(ROOT, "evidence", "round20", "recipes_first", "r20_bottle_cap_thread_sleeve.json"),
    ]
    return sorted(names)


def run(args, cap):
    start = time.perf_counter()
    try:
        done = subprocess.run(args, capture_output=True, text=True, timeout=cap)
        text = (done.stdout + done.stderr).strip()
        return time.perf_counter() - start, done.returncode, text
    except subprocess.TimeoutExpired:
        return time.perf_counter() - start, None, "TIMEOUT"


def corners_of(path):
    """Every triangle corner at single precision, from binary or ASCII STL."""
    with open(path, "rb") as handle:
        data = handle.read()
    count = struct.unpack_from("<I", data, 80)[0] if len(data) >= 84 else -1
    if len(data) == 84 + 50 * count:
        for triangle in range(count):
            for corner in range(3):
                x, y, z = struct.unpack_from("<3f", data, 96 + 50 * triangle + 12 * corner)
                yield (x + 0.0, y + 0.0, z + 0.0)
        return
    for line in data.decode("utf8").splitlines():
        words = line.split()
        if words and words[0] == "vertex":
            yield tuple(struct.unpack("f", struct.pack("f", float(w)))[0] + 0.0 for w in words[1:4])


def check_stl(path):
    ids, triangles, corner = {}, 0, []
    edges, six = {}, 0.0
    bad = 0
    for p in corners_of(path):
        corner.append(p)
        if len(corner) < 3:
            continue
        a, b, c = corner
        corner = []
        triangles += 1
        six += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
        i, j, k = (ids.setdefault(q, len(ids)) for q in (a, b, c))
        if i == j or j == k or k == i:
            bad += 1
        for edge in ((i, j), (j, k), (k, i)):
            edges[edge] = edges.get(edge, 0) + 1
    open_edges = sum(1 for (i, j), n in edges.items() if n != 1 or edges.get((j, i)) != 1)
    return {"triangles": triangles, "volume": six / 6.0, "open_edges": open_edges, "degenerate": bad}


def main():
    kern, out = sys.argv[1], sys.argv[2]
    cap, only = float(option("--cap", "60")), option("--only", "")
    rows = []
    for recipe in recipes():
        name = os.path.splitext(os.path.basename(recipe))[0]
        if only not in name:
            continue
        row = {"part": name}
        seconds, code, text = run([kern, "measure", recipe, "--json"], cap)
        row["measure_s"] = round(seconds, 3)
        try:
            reply = json.loads(text)
            exact = reply.get("volume") or reply.get("result", {}).get("volume")
        except ValueError:
            exact = None
        row["exact_volume"] = exact
        if code != 0:
            row["error"] = text[:400]
        runs = (
            ("stl", ".stl", []),
            ("stl_coarse", ".stl", ["--deflection", "0.2", "--angle", "15"]),
            ("3mf", ".3mf", []),
        )
        for label, suffix, extra in runs[: 1 if "--stl-only" in sys.argv else 3]:
            target = "thread_bench_out" + suffix
            if os.path.exists(target):
                os.remove(target)
            seconds, code, text = run([kern, "mesh", recipe, "--out", target, *extra], cap)
            cell = {"s": round(seconds, 3), "ok": code == 0}
            if code != 0:
                cell["message"] = text[:400]
            elif suffix == ".stl":
                cell.update(check_stl(target))
                if exact:
                    cell["volume_error"] = abs(cell["volume"] - exact) / exact
            row[label] = cell
            if os.path.exists(target):
                os.remove(target)
        rows.append(row)
        print(json.dumps(row), flush=True)
    with open(out, "w", newline="\n") as handle:
        json.dump(rows, handle, indent=1)
        handle.write("\n")


if __name__ == "__main__":
    main()
