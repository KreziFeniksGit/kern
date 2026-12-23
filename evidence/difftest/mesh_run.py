"""Check that `kern mesh` writes a watertight STL whose volume matches the part.

Runs over the OK rows of a difftest run, meshes each recipe at a fixed
deflection, re-parses the ASCII STL independently of the kernel, and checks

  * every undirected edge is used exactly twice (a closed, printable surface),
  * every directed edge is used exactly once (consistent outward orientation),
  * the divergence-theorem volume is within 0.1 % of the exact volume, where
    exact is the closed form when the generator has one, else the OCCT volume.

Deflection 0.002 mm leaves about 3e-4 relative volume error on an r3 hole and
less on every larger feature, so any margin over 0.1 % is a real mesher error
and not chord error.

    python evidence/difftest/mesh_run.py --kern target/release/kern.exe \
        --seed 60 --tag _print --deflection 0.002 --jobs 4
"""
import argparse
import concurrent.futures as cf
import json
import math
import os
import subprocess
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
FINDINGS = os.path.join(HERE, "findings")
RUNS = os.path.join(HERE, "runs")

REL_VOLUME = 1e-3


def parse_ascii_stl(path):
    """Return (vertices, triangles) from an ASCII STL written by kern."""
    points = []
    index = {}
    triangles = []
    tri = []
    with open(path) as fh:
        for line in fh:
            word = line.split()
            if not word:
                continue
            if word[0] == "vertex" and len(word) >= 4:
                xyz = (float(word[1]), float(word[2]), float(word[3]))
                key = (round(xyz[0], 6), round(xyz[1], 6), round(xyz[2], 6))
                if key not in index:
                    index[key] = len(points)
                    points.append(xyz)
                tri.append(index[key])
            elif word[0] == "endfacet":
                if len(tri) != 3:
                    raise ValueError("a facet has %d vertices" % len(tri))
                triangles.append(tuple(tri))
                tri = []
    if tri:
        raise ValueError("the STL ends in the middle of a facet")
    return points, triangles


def check_mesh(path):
    """Watertightness and volume of one STL. Returns (problems, facts)."""
    points, triangles = parse_ascii_stl(path)
    problems = []
    facts = {"vertices": len(points), "triangles": len(triangles)}
    if not triangles:
        return ["the STL has no triangles"], facts
    undirected = {}
    directed = {}
    degenerate = 0
    volume6 = 0.0
    for a, b, c in triangles:
        if a == b or b == c or c == a:
            degenerate += 1
            continue
        x, y, z = points[a], points[b], points[c]
        volume6 += (x[0] * (y[1] * z[2] - y[2] * z[1])
                    - x[1] * (y[0] * z[2] - y[2] * z[0])
                    + x[2] * (y[0] * z[1] - y[1] * z[0]))
        for u, v in ((a, b), (b, c), (c, a)):
            directed[(u, v)] = directed.get((u, v), 0) + 1
            key = (u, v) if u < v else (v, u)
            undirected[key] = undirected.get(key, 0) + 1
    open_edges = [e for e, n in undirected.items() if n != 2]
    bad_direction = [e for e, n in directed.items() if n != 1]
    facts["open_edges"] = len(open_edges)
    facts["bad_direction"] = len(bad_direction)
    facts["degenerate"] = degenerate
    facts["volume"] = abs(volume6) / 6.0
    facts["signed_volume"] = volume6 / 6.0
    if degenerate:
        problems.append("%d triangles have repeated vertices" % degenerate)
    if open_edges:
        problems.append("%d edges are not shared by exactly two triangles"
                        % len(open_edges))
    if bad_direction:
        problems.append("%d directed edges are not used exactly once"
                        % len(bad_direction))
    if volume6 <= 0.0:
        problems.append("the surface is not outward oriented (signed volume %.6g)"
                        % (volume6 / 6.0))
    return problems, facts


def mesh_one(kern, recipe, folder, deflection, timeout):
    """Run `kern mesh` on one recipe. Returns (problems, facts, seconds, error)."""
    os.makedirs(folder, exist_ok=True)
    src = os.path.join(folder, "recipe.json")
    stl = os.path.join(folder, "part.stl")
    with open(src, "w") as fh:
        json.dump(recipe, fh)
    start = time.monotonic()
    try:
        proc = subprocess.run([kern, "mesh", src, "--out", stl,
                               "--deflection", "%.9g" % deflection],
                              capture_output=True, text=True, errors="replace",
                              timeout=timeout)
    except subprocess.TimeoutExpired:
        return (["kern mesh did not answer in %d s" % timeout], {},
                time.monotonic() - start, "timeout")
    took = time.monotonic() - start
    if proc.returncode != 0:
        line = (proc.stdout.strip().splitlines()
                or proc.stderr.strip().splitlines() or ["no output"])[-1]
        try:
            data = json.loads(line)
            message = data.get("error", {}).get("message", line)
        except ValueError:
            message = line
        return ([message[:400]], {"returncode": proc.returncode}, took, "refused")
    if not os.path.exists(stl):
        return (["kern mesh exited 0 but wrote no STL"], {}, took, "refused")
    try:
        problems, facts = check_mesh(stl)
    except (OSError, ValueError) as error:
        return (["cannot parse the STL: %s" % error], {}, took, "bad_stl")
    return problems, facts, took, None


def save_finding(row, kind, problems, facts, exact):
    os.makedirs(FINDINGS, exist_ok=True)
    name = "mesh_" + row["name"]
    r = {"name": row["name"], "family": row["family"], "kind": kind,
         "problems": problems, "facts": facts, "exact_volume": exact,
         "recipe": row["recipe"]}
    if facts.get("volume") is not None and exact:
        r["rel_volume"] = abs(facts["volume"] - exact) / exact
    with open(os.path.join(FINDINGS, name + ".json"), "w") as fh:
        json.dump(r, fh, indent=1)
    with open(os.path.join(FINDINGS, name + ".md"), "w") as fh:
        fh.write("# %s (%s): %s\n\n" % (row["name"], row["family"], kind))
        fh.write("`kern mesh` was asked for a watertight STL of this part at "
                 "deflection 0.002 mm.\n\nProblems:\n\n")
        for p in problems:
            fh.write("- %s\n" % p)
        fh.write("\nFacts: `%s`\n\nExact volume: %s\n\n```json\n%s\n```\n" % (
            json.dumps(facts, sort_keys=True), exact,
            json.dumps(row["recipe"], indent=1)))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--kern", required=True)
    ap.add_argument("--seed", type=int, default=60)
    ap.add_argument("--tag", default="_print")
    ap.add_argument("--deflection", type=float, default=0.002)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--timeout", type=int, default=180)
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--names", default="",
                    help="comma-separated case names to mesh; empty is every OK row")
    args = ap.parse_args()
    kern = os.path.abspath(args.kern)
    source = os.path.join(RUNS, "parts_seed%d%s.jsonl" % (args.seed, args.tag))
    rows = []
    with open(source) as fh:
        for line in fh:
            try:
                r = json.loads(line)
            except ValueError:
                continue
            if r.get("class") != "OK":
                continue
            rows.append(r)
    wanted = {n.strip() for n in args.names.split(",") if n.strip()}
    if wanted:
        rows = [r for r in rows if r["name"] in wanted]
    rows.sort(key=lambda r: r["name"])
    if args.limit:
        rows = rows[:args.limit]
    log = os.path.join(RUNS, "mesh_seed%d%s.jsonl" % (args.seed, args.tag))
    done = set()
    if os.path.exists(log):
        with open(log) as fh:
            for line in fh:
                try:
                    done.add(json.loads(line)["name"])
                except (ValueError, KeyError):
                    continue
    rows = [r for r in rows if r["name"] not in done]
    print("meshing %d parts" % len(rows), flush=True)

    def one(row):
        return row, mesh_one(kern, row["recipe"], os.path.join(work, row["name"]),
                             args.deflection, args.timeout)

    counts = {}
    with tempfile.TemporaryDirectory() as work, open(log, "a") as fh:
        with cf.ThreadPoolExecutor(max_workers=args.jobs) as pool:
            for row, (problems, facts, took, error) in pool.map(
                    one, rows, chunksize=1):
                exact = row.get("expected_volume")
                if not exact:
                    exact = row.get("occt_volume")
                if error:
                    kind = {"timeout": "MESH_HANG", "refused": "MESH_REFUSED",
                            "bad_stl": "MESH_BAD_STL"}[error]
                elif problems:
                    kind = ("MESH_OPEN" if "edges" in " ".join(problems)
                            or "orientation" in " ".join(problems)
                            else "MESH_BAD_STL")
                else:
                    rel = (abs(facts["volume"] - exact) / exact) if exact else 0.0
                    if exact and rel > REL_VOLUME:
                        kind = "MESH_VOLUME"
                        problems = ["the mesh volume is off by %.3g relative"
                                    % rel]
                    else:
                        kind = "OK"
                out = {"name": row["name"], "family": row["family"],
                       "kind": kind, "problems": problems, "facts": facts,
                       "exact_volume": exact, "seconds": round(took, 3),
                       "deflection": args.deflection}
                if exact and facts.get("volume") is not None:
                    out["rel_volume"] = abs(facts["volume"] - exact) / exact
                counts[kind] = counts.get(kind, 0) + 1
                fh.write(json.dumps(out) + "\n")
                fh.flush()
                if kind != "OK":
                    save_finding(row, kind, problems, facts, exact)
                    print("%-14s %s %s" % (kind, row["name"],
                                           " | ".join(problems)[:220]),
                          flush=True)
                elif took > 30.0:
                    print("SLOW_MESH      %s %.1f s" % (row["name"], took),
                          flush=True)
    print("TOTAL", counts)


if __name__ == "__main__":
    main()
