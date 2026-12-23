#!/usr/bin/env python3
"""Smoke-test a built kern release zip without touching the repository tree.

The zip is extracted into a fresh temporary directory. The script checks
`kern --version`, `kern ops --json`, that kern-mcp is present, and measures five
recipes from the extracted examples/v0.1/ against the volumes stored in its
expected_volumes.json. The temporary directory is removed afterwards.

Usage:
  python tools/release_smoke.py
  python tools/release_smoke.py --zip dist/kern-v0.1.0-windows-x64.zip
  python tools/release_smoke.py --zip ... --recipes mounting_plate,enclosure,knob,o_ring_boss,pulley
"""
from __future__ import annotations

import argparse
import glob
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
# Optional thermal guard for the machine that runs the tests: point
# KERN_HEAT_CSV at a CSV whose last row's second field is a temperature.
# Without it (the normal clean-checkout case) the smoke test just runs.
HEAT = os.environ.get("KERN_HEAT_CSV", "")
HEAT_LIMIT = 85.0
HEAT_WAIT = 120.0
DEFAULT_RECIPES = ["mounting_plate", "enclosure", "knob", "o_ring_boss", "pulley"]
TIMEOUT = 60.0


def heat_now():
    if not HEAT:
        return None
    try:
        with open(HEAT, encoding="utf-8", errors="replace") as f:
            vals = []
            for line in f:
                parts = line.strip().split(",")
                if len(parts) >= 2:
                    try:
                        vals.append(float(parts[1]))
                    except ValueError:
                        pass
            return vals[-1] if vals else None
    except OSError:
        return None


def wait_cool():
    while True:
        t = heat_now()
        if t is None or t <= HEAT_LIMIT:
            return t
        time.sleep(HEAT_WAIT)


def run(cmd, cwd, timeout=TIMEOUT):
    wait_cool()
    started = time.monotonic()
    try:
        p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True,
                           encoding="utf-8", errors="replace", timeout=timeout)
        return {"rc": p.returncode, "out": p.stdout or "", "err": p.stderr or "",
                "s": time.monotonic() - started, "timeout": False}
    except subprocess.TimeoutExpired:
        return {"rc": None, "out": "", "err": "timeout",
                "s": time.monotonic() - started, "timeout": True}


def safe_zip_members(zf: zipfile.ZipFile):
    names = zf.namelist()
    if not names:
        raise SystemExit("release zip is empty")
    for name in names:
        if name.startswith(("/", "\\")) or ".." in name.replace("\\", "/").split("/"):
            raise SystemExit(f"unsafe zip entry {name!r}")
        if ":" in name.split("/")[0]:
            raise SystemExit(f"absolute zip entry {name!r}")
    return names


def fail(problems, message):
    problems.append(message)
    print("FAIL: " + message)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--zip", default=None, help="release zip to test (default: newest dist/*.zip)")
    parser.add_argument("--recipes", default=",".join(DEFAULT_RECIPES),
                        help="comma-separated recipe names from examples/v0.1/")
    parser.add_argument("--keep", action="store_true", help="keep the temp extraction folder")
    args = parser.parse_args()

    zip_path = args.zip
    if not zip_path:
        found = sorted(glob.glob(os.path.join(ROOT, "dist", "kern-*.zip")))
        if not found:
            raise SystemExit("no dist/kern-*.zip; run tools/make_release_zip.py first")
        zip_path = found[-1]
    zip_path = os.path.abspath(zip_path)
    if not os.path.isfile(zip_path):
        raise SystemExit(f"no such zip: {zip_path}")
    recipe_names = [x.strip() for x in args.recipes.split(",") if x.strip()]
    if len(recipe_names) != 5:
        raise SystemExit("the smoke test runs exactly 5 recipes; pass 5 names")

    tmp = tempfile.mkdtemp(prefix="kern_release_smoke_")
    problems = []
    try:
        with zipfile.ZipFile(zip_path) as zf:
            safe_zip_members(zf)
            zf.extractall(tmp)
        tops = [d for d in os.listdir(tmp) if os.path.isdir(os.path.join(tmp, d))]
        if len(tops) != 1 or not tops[0].startswith("kern-"):
            raise SystemExit(f"expected one kern-<version>/ folder in zip, found {tops}")
        root = os.path.join(tmp, tops[0])
        kern_name = "kern.exe" if os.name == "nt" else "kern"
        mcp_name = "kern-mcp.exe" if os.name == "nt" else "kern-mcp"
        kern = os.path.join(root, kern_name)
        mcp = os.path.join(root, mcp_name)
        if not os.path.isfile(kern):
            raise SystemExit(f"zip has no {kern_name} at {root}")
        if not os.path.isfile(mcp) or os.path.getsize(mcp) == 0:
            fail(problems, f"{mcp_name} is missing or empty")
        for rel in ("README.md", "CHANGELOG.md", "LICENSE_LGPL_21.txt",
                    "OCCT_LGPL_EXCEPTION.txt", "docs/limits.md",
                    "examples/v0.1/expected_volumes.json"):
            if not os.path.isfile(os.path.join(root, rel)):
                fail(problems, f"release file missing: {rel}")

        version_expected = None
        try:
            version_expected = json.loads(
                open(os.path.join(root, "examples", "v0.1", "expected_volumes.json"),
                     encoding="utf-8").read())["version"]
        except Exception as error:
            fail(problems, f"cannot read expected_volumes.json: {error}")

        res = run([kern, "--version"], root)
        got_version = res["out"].strip()
        want_version = f"kern {version_expected}" if version_expected else None
        if res["rc"] != 0 or got_version != want_version:
            fail(problems, f"--version: rc={res['rc']} out={got_version!r} want={want_version!r}")
        else:
            print(f"version: {got_version}")

        res = run([kern, "ops", "--json"], root)
        try:
            ops = json.loads(res["out"])
            ok = (res["rc"] == 0 and ops.get("ok") is True and ops.get("build") == 27
                  and ops.get("refused") == 1 and ops.get("total") == 28
                  and len(ops.get("ops", [])) == 28)
            if not ok:
                fail(problems, f"kern ops --json unexpected: rc={res['rc']} keys={sorted(ops)}")
            else:
                print("ops: 27 building + 1 named refusal (28 total)")
        except Exception as error:
            fail(problems, f"kern ops --json did not return JSON: {error}; out={res['out'][:120]!r}")

        expected_path = os.path.join(root, "examples", "v0.1", "expected_volumes.json")
        expected = json.loads(open(expected_path, encoding="utf-8").read())
        toll = float(expected.get("tolerance_rel", 1e-6))
        rows = {r["name"]: r for r in expected["recipes"]}
        passed = 0
        for name in recipe_names:
            row = rows.get(name)
            if row is None:
                fail(problems, f"{name}: not listed in expected_volumes.json")
                continue
            recipe = os.path.join(root, "examples", "v0.1", row["file"])
            if not os.path.isfile(recipe):
                fail(problems, f"{name}: recipe missing at examples/v0.1/{row['file']}")
                continue
            res = run([kern, "measure", recipe, "--json"], root)
            try:
                obj = json.loads(res["out"].strip().splitlines()[-1])
            except Exception as error:
                fail(problems, f"{name}: measure did not return JSON ({error}); "
                               f"rc={res['rc']} err={res['err'][:100]!r}")
                continue
            volume = obj.get("volume")
            want = float(row["volume"])
            if res["rc"] != 0 or obj.get("ok") is not True or not isinstance(volume, (int, float)):
                fail(problems, f"{name}: measure refused or failed: {res['out'][:160]!r}")
                continue
            rel = abs(volume - want) / max(abs(want), 1e-12)
            if rel > toll:
                fail(problems, f"{name}: volume {volume:.9f} differs from expected "
                               f"{want:.9f} by {rel:.3e} (limit {toll:.1e})")
                continue
            passed += 1
            print(f"recipe {name}: volume {volume:.6f} mm^3, expected {want:.6f}, "
                  f"rel {rel:.2e} PASS ({res['s']:.3f} s)")
        print(f"release smoke: {'PASS' if not problems else 'FAIL'} "
              f"({passed}/{len(recipe_names)} recipes, {len(problems)} problem(s))")
        return 1 if problems else 0
    finally:
        if args.keep:
            print(f"kept extracted release at {tmp}")
        else:
            shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
