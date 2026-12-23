#!/usr/bin/env python3
"""Does every STL kern writes actually print?

    python evidence/printable/check.py --kern target/release/kern
    (on Windows the binary is target/release/kern.exe)

For every part the repository has -- `examples/parts/*/*.json`, the benchmark
recipes (a path argument) and every STEP file in the OCCT corpus -- the script

  1. asks `kern measure` for the exact volume and area of the built shape,
  2. asks `kern mesh` for an STL at a chord tolerance (`--deflection`, default
     0.05 mm, the same default the command line uses),
  3. reads the STL back the way a slicer does: corners rounded to single
     precision and welded by position,

and then checks what a slicer will complain about:

  * triangles, not none;
  * no degenerate triangle (two welded corners equal, or zero area);
  * every undirected edge shared by exactly two triangles, one in each
    direction (watertight, consistently wound, no non-manifold or duplicated
    walls);
  * no duplicate triangle;
  * every stored facet normal is a unit vector along the winding (outward);
  * the signed volume is positive (outward), within `area * deflection` of the
    exact volume the kernel reports, and within `--max-volume-error` of it
    (0.1% by default); the chord tolerance has to be fine enough for that, so
    run the shipped examples with `--deflection 0.005`.

A part that cannot be meshed must be refused with a reason and no file; a
refusal is printed with its reason. The command fails only if a broken STL is
written, or if an example/benchmark part that builds is refused (those are
kern's own parts and should print); an unreadable corpus file is a skip.

`--json FILE` writes the same table as JSON. `--only NAME` (repeatable) keeps
only parts whose name contains NAME.
"""

import argparse
import glob
import json
import math
import os
import struct
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
CODE = os.path.dirname(os.path.dirname(HERE))
CORPUS = os.path.join(CODE, "evidence", "stepimport", "corpus")


def f32(value):
    """A coordinate as the single precision an STL reader keeps."""
    value = struct.unpack("<f", struct.pack("<f", value))[0]
    # Adding zero turns -0.0 into 0.0, so the two weld.
    return value + 0.0


def key_of(point):
    return b"".join(struct.pack("<f", f32(value)) for value in point)


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def cross(a, b):
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def norm(a):
    return math.sqrt(dot(a, a))


def read_ascii_stl(path):
    """Return [(normal, (a, b, c))] with every coordinate in single precision."""
    facets = []
    normal = None
    corners = []
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            words = line.split()
            if not words:
                continue
            if words[0] == "facet" and len(words) == 5 and words[1] == "normal":
                normal = tuple(f32(float(word)) for word in words[2:5])
                corners = []
            elif words[0] == "vertex" and len(words) == 4:
                corners.append(tuple(f32(float(word)) for word in words[1:4]))
            elif words[0] == "endfacet":
                if normal is None or len(corners) != 3:
                    raise ValueError("a facet without a normal and three vertices")
                facets.append((normal, tuple(corners)))
                normal = None
                corners = []
    return facets


def check_facets(facets, exact_volume, exact_area, deflection, max_volume_error):
    """Return (triangles, vertices, volume, [problems])."""
    ids = {}
    points = []
    triangles = []
    for _, corners in facets:
        triangle = []
        for corner in corners:
            key = key_of(corner)
            if key not in ids:
                ids[key] = len(points)
                points.append(corner)
            triangle.append(ids[key])
        triangles.append(triangle)

    problems = []
    if not triangles:
        return 0, 0, 0.0, ["the file has no triangles"]

    degenerate = 0
    for a, b, c in triangles:
        if a == b or b == c or c == a:
            degenerate += 1
        else:
            pa, pb, pc = points[a], points[b], points[c]
            if norm(cross(sub(pb, pa), sub(pc, pa))) == 0.0:
                degenerate += 1
    if degenerate:
        problems.append(f"{degenerate} degenerate triangle(s)")

    edges = {}
    for a, b, c in triangles:
        for u, v in ((a, b), (b, c), (c, a)):
            forward, backward = edges.get((min(u, v), max(u, v)), (0, 0))
            if u < v:
                forward += 1
            else:
                backward += 1
            edges[(min(u, v), max(u, v))] = (forward, backward)
    open_edges = sum(1 for forward, backward in edges.values() if forward + backward == 1)
    nonmanifold = sum(1 for forward, backward in edges.values() if forward + backward > 2)
    same_way = sum(
        1
        for forward, backward in edges.values()
        if forward + backward == 2 and (forward != 1 or backward != 1)
    )
    if open_edges:
        problems.append(f"{open_edges} open edge(s)")
    if nonmanifold:
        problems.append(f"{nonmanifold} edge(s) shared by more than two triangles")
    if same_way:
        problems.append(f"{same_way} edge(s) wound the same way twice")

    seen = set()
    duplicate = 0
    for triangle in triangles:
        key = tuple(sorted(triangle))
        if key in seen:
            duplicate += 1
        else:
            seen.add(key)
    if duplicate:
        problems.append(f"{duplicate} duplicate triangle(s)")

    bad_normal = 0
    for normal, (a, b, c) in zip((facet[0] for facet in facets), triangles):
        pa, pb, pc = points[a], points[b], points[c]
        wound = cross(sub(pb, pa), sub(pc, pa))
        length = norm(wound)
        if length == 0.0:
            continue  # already counted as degenerate
        if abs(norm(normal) - 1.0) > 1e-3 or dot(normal, wound) / length < 0.999:
            bad_normal += 1
    if bad_normal:
        problems.append(f"{bad_normal} facet normal(s) disagree with the winding")

    volume = 0.0
    for a, b, c in triangles:
        volume += dot(points[a], cross(points[b], points[c]))
    volume /= 6.0
    if volume <= 0.0:
        problems.append(f"the mesh is inside out (signed volume {volume:.6g})")
    else:
        allowed = exact_area * deflection + 1e-9 * abs(exact_volume)
        error = abs(volume - exact_volume)
        if error > allowed:
            problems.append(
                f"volume {volume:.9g} is {error:.6g} from the exact {exact_volume:.9g}"
                f" (allowed {allowed:.6g})"
            )
        quality = max_volume_error * abs(exact_volume)
        if error > quality:
            problems.append(
                f"volume {volume:.9g} is {100.0 * error / abs(exact_volume):.3f}% from the"
                f" exact {exact_volume:.9g}; the bar is {100.0 * max_volume_error:.3f}%"
                f" (mesh finer with --deflection)"
            )
    return len(triangles), len(points), volume, problems


def error_of(stdout):
    """The code and message of a refusal line, or a generic pair."""
    for line in reversed(stdout.splitlines()):
        line = line.strip()
        if not line:
            continue
        try:
            reply = json.loads(line)
        except ValueError:
            continue
        error = reply.get("error") if isinstance(reply, dict) else None
        if isinstance(error, dict):
            return error.get("code", "?"), error.get("message", line)
    return "?", stdout.strip().splitlines()[-1] if stdout.strip() else "no output"


def run(kern, recipe, deflection, max_volume_error, timeout):
    """Measure the shape, mesh it, and read the STL back. Returns a row."""
    with tempfile.TemporaryDirectory(prefix="kern-printable-") as work:
        stl = os.path.join(work, "part.stl")
        started = time.perf_counter()
        measured = subprocess.run(
            [kern, "measure", recipe],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
        if measured.returncode != 0:
            code, message = error_of(measured.stdout)
            return {
                "verdict": "SKIP" if code == "NOT_IMPLEMENTED" else "REFUSED",
                "code": code,
                "reason": message,
                "seconds": time.perf_counter() - started,
            }
        exact = json.loads(measured.stdout.strip().splitlines()[-1])
        meshed = subprocess.run(
            [
                kern,
                "mesh",
                recipe,
                "--out",
                stl,
                "--deflection",
                repr(deflection),
            ],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
        seconds = time.perf_counter() - started
        if meshed.returncode != 0:
            code, message = error_of(meshed.stdout)
            return {
                "verdict": "REFUSED",
                "code": code,
                "reason": message,
                "seconds": seconds,
            }
        if not os.path.exists(stl):
            return {
                "verdict": "FAIL",
                "reason": "the command succeeded but wrote no file",
                "seconds": seconds,
            }
        try:
            facets = read_ascii_stl(stl)
        except (OSError, ValueError) as error:
            return {"verdict": "FAIL", "reason": f"bad STL: {error}", "seconds": seconds}
        triangles, vertices, volume, problems = check_facets(
            facets, exact["volume"], exact["area"], deflection, max_volume_error
        )
        row = {
            "verdict": "FAIL" if problems else "PASS",
            "triangles": triangles,
            "vertices": vertices,
            "volume": volume,
            "exact": exact["volume"],
            "seconds": seconds,
        }
        if problems:
            row["reason"] = "; ".join(problems)
        return row


def parts(args):
    """(kind, name, recipe path, corpus step path or None) for every part."""
    for path in sorted(glob.glob(os.path.join(CODE, "examples", "parts", "*", "*.json"))):
        name = os.path.basename(os.path.dirname(path))
        if os.path.basename(path) == "rules.json":
            continue
        yield "example", name, path, None
    bench = os.path.abspath(args.bench)
    if os.path.isdir(bench):
        for path in sorted(glob.glob(os.path.join(bench, "*.json"))):
            name = os.path.splitext(os.path.basename(path))[0]
            if name != "index":
                yield "bench", name, path, None
    corpus = os.path.abspath(args.corpus)
    if os.path.isdir(corpus):
        for path in sorted(glob.glob(os.path.join(corpus, "*.step"))):
            yield "corpus", os.path.splitext(os.path.basename(path))[0], None, path


def import_recipe(step, work):
    path = os.path.join(work, "import.json")
    with open(path, "w", encoding="utf-8") as handle:
        json.dump(
            {
                "result": "part",
                "ops": [{"id": "part", "line": 1, "op": "import", "path": step}],
            },
            handle,
        )
    return path


def one(kern, kind, name, recipe, step, deflection, max_volume_error, timeout):
    with tempfile.TemporaryDirectory(prefix="kern-printable-recipe-") as work:
        if step is not None:
            recipe = import_recipe(step, work)
        row = run(kern, recipe, deflection, max_volume_error, timeout)
    row.update({"kind": kind, "part": name})
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kern", required=True, help="path of the kern executable")
    parser.add_argument(
        "--bench",
        default=os.path.join(CODE, "..", "bench", "recipes"),
        help="folder of benchmark recipes (default ../bench/recipes)",
    )
    parser.add_argument("--corpus", default=CORPUS, help="folder of OCCT corpus STEP files")
    parser.add_argument(
        "--deflection",
        type=float,
        default=0.05,
        help="chord tolerance in mm (default 0.05, the command line's FDM default)",
    )
    parser.add_argument(
        "--max-volume-error",
        type=float,
        default=0.001,
        help="the mesh volume must be within this fraction of the exact one"
        " (default 0.001, one part in a thousand)",
    )
    parser.add_argument("--jobs", type=int, default=4, help="parts checked at once")
    parser.add_argument("--timeout", type=float, default=300.0, help="seconds per command")
    parser.add_argument("--only", action="append", default=[], help="keep matching names")
    parser.add_argument("--json", help="write the rows to this file as JSON")
    args = parser.parse_args()

    kern = os.path.abspath(args.kern)
    if not os.path.isfile(kern):
        raise SystemExit(f"no kern executable at {kern}")
    todo = [
        part
        for part in parts(args)
        if not args.only or any(word.lower() in part[1].lower() for word in args.only)
    ]
    if not todo:
        raise SystemExit("no parts selected")

    started = time.perf_counter()
    rows = []
    with ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        futures = [
            pool.submit(
                one,
                kern,
                kind,
                name,
                recipe,
                step,
                args.deflection,
                args.max_volume_error,
                args.timeout,
            )
            for kind, name, recipe, step in todo
        ]
        for index, future in enumerate(futures, 1):
            rows.append(future.result())
            print(f"\r{index}/{len(rows)}", end="", file=sys.stderr, flush=True)
    print(file=sys.stderr)
    rows.sort(key=lambda row: (row["kind"], row["part"]))
    seconds = time.perf_counter() - started

    print(f"{'part':38} {'tris':>8} {'verts':>8} {'vol err':>10}  verdict")
    for row in rows:
        error = ""
        if row.get("exact"):
            error = f"{(row['volume'] - row['exact']) / row['exact'] * 100:+.4f}%"
        print(
            f"{row['part'][:38]:38} {row.get('triangles', 0):8d} "
            f"{row.get('vertices', 0):8d} {error:>10}  {row['verdict']}"
        )
    details = [row for row in rows if row.get("reason")]
    if details:
        print("\nreasons:")
        for row in details:
            print(f"  {row['part']}: {row['verdict']}: {row['reason']}")
    print("\nsummary:")
    for kind in ("example", "bench", "corpus"):
        group = [row for row in rows if row["kind"] == kind]
        if not group:
            continue
        counts = {}
        for row in group:
            counts[row["verdict"]] = counts.get(row["verdict"], 0) + 1
        text = ", ".join(f"{count} {verdict}" for verdict, count in sorted(counts.items()))
        print(f"  {kind:8} {len(group):4d} parts: {text}")
    print(f"  {len(rows)} parts in {seconds:.1f} s, deflection {args.deflection:g} mm")

    if args.json:
        with open(args.json, "w", encoding="utf-8") as handle:
            json.dump(rows, handle, indent=1)

    broken = [row for row in rows if row["verdict"] == "FAIL"]
    refused_own = [
        row for row in rows if row["kind"] != "corpus" and row["verdict"] == "REFUSED"
    ]
    if broken or refused_own:
        print(
            f"\n{len(broken)} broken STL(s), {len(refused_own)} own part(s) refused",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
