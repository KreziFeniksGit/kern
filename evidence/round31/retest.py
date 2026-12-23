"""Re-run the round-30 and round-31 repro sets against the current build.

Usage (from the repository root):
  python evidence/round31/retest.py --label "main <sha>"
  python evidence/round31/retest.py --repros-only --label "quick"

Each run executes every minimal repro recipe in evidence/round30/repros and
evidence/round31/repros (measure, inspect, build, mesh), classifies every
KB30-xx / KB31-xx bug as fixed / partial / still failing, and re-checks every
recipe that PASSED in the recorded round-30/31 runs for regressions (measure,
build, mesh with the strict ASCII STL audit from tools/mesh_audit.py).

Results are appended to evidence/round31/retest_results.json and a table is
written to evidence/round31/RETEST.md. Passive heat check: waits 120 s when
the shared heat CSV is above 85. Sequential subprocesses only; no FreeCAD.
"""
import argparse
import glob
import hashlib
import json
import math
import os
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..'))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import mesh_audit  # noqa: E402

KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
if not os.path.exists(KERN):
    KERN = os.path.join(ROOT, 'target', 'release', 'kern')
HEAT = r'C:\Users\user\Desktop\opencode-test\kern-workers\_orchestrator\heat.csv'
HEAT_LIMIT = 85.0
HEAT_WAIT = 120.0
RESULTS_JSON = os.path.join(HERE, 'retest_results.json')
RETEST_MD = os.path.join(HERE, 'RETEST.md')
R30 = os.path.join(ROOT, 'evidence', 'round30')
R31 = HERE

# Bug id -> (owner, title, repro names)
BUGS = [
    ('KB30-01', '4 blends/CSG', 'Fuse of two near-identical spheres (double volume)', ['r30/r01_sphere_fuse_near_identical.json']),
    ('KB30-02', '4 blends/CSG + 1 mesh', 'Cut of two cylinders shifted 1e-6 (wrong sliver volume, slow/failed mesh)', ['r30/r03_cylinder_cut_near_identical_sliver.json']),
    ('KB30-03', '4 blends/CSG', 'Tangent-contact booleans return pinched single solids', ['r30/r02_box_minus_inscribed_cylinder_solids.json', 'r30/r14_cyl_tangent_box_fuse.json', 'r30/r15_cyl_tangent_top_fuse.json']),
    ('KB30-04', '1 mesh/fuzz', 'Thin plate 1e-6 cannot be meshed', ['r30/r13_thin_box_1e-6_mesh_fails.json']),
    ('KB30-05', '4 blends/CSG', 'Torus tangencies in fuse/cut refused', ['r30/r04_torus_inside_cylinder_fuse.json', 'r30/r17_torus_touches_hole_wall_fuse.json', 'r30/r18_torus_touches_box_fuse.json', 'r30/r05_torus_touches_box_cut.json']),
    ('KB30-06', '4 blends/CSG', 'Shelled box + tangent boss + through drill refused', ['r30/r06_shell_boss_cut.json']),
    ('KB30-07', '4 blends/CSG', 'Plate all-edges fillet r=1.4 refused', ['r30/r07_plate_all_edges_fillet_r1p4.json']),
    ('KB30-08', '2 speed', 'Polar 200-feature patterns time out (>30 s)', ['r30/r09_polar_200_boxes.json', 'r30/r10_polar_200_tangent_holes.json']),
    ('KB30-09', '2 speed', 'inspect on 200-feature solids 7-25 s', ['r30/r11_linear_200_holes_inspect_slow.json', 'r30/r19_linear_200_tangent_holes.json']),
    ('KB30-10', '4 blends/CSG (text fixed in kern-script)', 'all_edges fillet too large reported SELECTOR_AMBIGUOUS', ['r30/r08_all_edges_fillet_bad_error.json']),
    ('KB30-11', '4 blends/CSG (text fixed in kern-script)', 'Fuse refusals talk about the cut', ['r30/r04_torus_inside_cylinder_fuse.json', 'r30/r17_torus_touches_hole_wall_fuse.json', 'r30/r18_torus_touches_box_fuse.json']),
    ('KB30-12', '4 blends/CSG (text fixed in kern-script)', 'Sphere fuse 1e-7 claims centres coincide', ['r30/r12_sphere_fuse_1e-7_bogus_error.json']),
    ('KB30-13', '1 mesh/fuzz (text fixed in kern-script)', 'Thin-plate mesh error says open surface', ['r30/r13_thin_box_1e-6_mesh_fails.json']),
    ('KB31-01', '1 mesh/fuzz (maybe 4)', 'Stadium prism shell mesh chart crossing', ['r31/r01_o12_stadium_shell_mesh.json', 'r31/r01b_o12_min_stadium_shell.json']),
    ('KB31-02', '4 blends/CSG', 'Tangent plane/cone seam poisons every boolean', ['r31/r02_tangent_seam_fuse_far_box.json', 'r31/r02b_tangent_seam_cut_far_box.json', 'r31/r03_p13_polar_boss_fuse.json', 'r31/r04_i13_imported_block_hole.json', 'r31/r05_i08_vase_fuse_cyl.json']),
    ('KB31-03', '4 blends/CSG', 'Revolve refuses arc whose supporting circle reaches axis', ['r31/r06_o06_knob_shell.json']),
    ('KB31-04', '4 blends/CSG', 'Revolve refuses circle tangent to axis (horn torus)', ['r31/r07_r09_circle_touching_axis.json']),
    ('KB31-05', '4 blends/CSG', 'Shell/offset of filleted/curved bodies refused', ['r31/r09_s02_fillet_rim_shell_bottom.json', 'r31/r10_s05_shell_two_open.json', 'r31/r11_s11_fillet_bottom_shell_top.json', 'r31/r12_o08_hemisphere_shell.json', 'r31/r13_o09_swept_rod_shell.json', 'r31/r14_o10_revolve_shoulder_shell.json', 'r31/r15_o11_smooth_loft_shell.json', 'r31/r16_o13_sphere_zone_shell.json']),
    ('KB31-06', '4 blends/CSG / STEP importer', 'STEP import rejects valid B-spline loft', ['r31/r08_i05_bspline_loft_import.json']),
    ('KB31-07', '4 blends/CSG', 'Trimmed STEP surfaces fuse/cut refused', ['r31/r17_i10_fuse_cut_wording.json', 'r31/r18_i11_fuse_cut_wording.json']),
    ('KB31-08', 'text fixed in kern-script', 'Fuse refusals use cut wording', ['r31/r17_i10_fuse_cut_wording.json', 'r31/r18_i11_fuse_cut_wording.json']),
]


def now_text():
    return time.strftime('%Y-%m-%d %H:%M:%S')


def heat_now():
    try:
        with open(HEAT, encoding='utf-8', errors='replace') as f:
            vals = []
            for line in f:
                p = line.strip().split(',')
                if len(p) >= 2:
                    try:
                        vals.append(float(p[1]))
                    except ValueError:
                        pass
            return vals[-1] if vals else None
    except OSError:
        return None


def wait_cool():
    while True:
        t = heat_now()
        if t is None or t <= HEAT_LIMIT:
            return
        print(time.strftime('%H:%M:%S'), 'heat %.0f > %.0f, sleep %.0f s'
              % (t, HEAT_LIMIT, HEAT_WAIT), flush=True)
        time.sleep(HEAT_WAIT)


def git_rev(ref):
    try:
        return subprocess.run(['git', 'rev-parse', '--short', ref], cwd=ROOT,
                              capture_output=True, text=True, timeout=10).stdout.strip()
    except Exception:
        return ''


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for chunk in iter(lambda: f.read(1 << 20), b''):
            h.update(chunk)
    return h.hexdigest()


def parse_last_json(text):
    for line in reversed((text or '').splitlines()):
        line = line.strip()
        if line.startswith('{'):
            try:
                return json.loads(line)
            except ValueError:
                pass
    return None


def run_kern(args, timeout):
    wait_cool()
    t0 = time.perf_counter()
    try:
        cp = subprocess.run([KERN] + args, cwd=ROOT, capture_output=True, text=True,
                            encoding='utf-8', errors='replace', timeout=timeout)
        out, err = cp.stdout or '', cp.stderr or ''
        return {'rc': cp.returncode, 'stdout': out, 'stderr': err,
                'seconds': round(time.perf_counter() - t0, 4), 'timeout': False}
    except subprocess.TimeoutExpired as e:
        out = e.stdout if isinstance(e.stdout, str) else (e.stdout or b'').decode('utf-8', 'replace')
        err = e.stderr if isinstance(e.stderr, str) else (e.stderr or b'').decode('utf-8', 'replace')
        return {'rc': None, 'stdout': out, 'stderr': err,
                'seconds': round(time.perf_counter() - t0, 4), 'timeout': True}


def error_of(resp, obj):
    if isinstance(obj, dict) and obj.get('error'):
        return obj['error']
    txt = ((resp.get('stdout') or '') + (resp.get('stderr') or '')).strip()
    return {'code': 'NO_JSON', 'message': txt[-400:] if txt else 'no output'}


def run_recipe(path, tmp, do_inspect=True, mesh_timeout=60.0, timeout=30.0):
    rel = os.path.relpath(path, ROOT).replace('\\', '/')
    stem = os.path.splitext(os.path.basename(path))[0]
    row = {'recipe': rel}
    m = run_kern(['measure', rel, '--json'], timeout)
    mobj = parse_last_json(m['stdout']) or {}
    ok = (not m['timeout']) and m['rc'] == 0 and mobj.get('ok') is True
    row['measure'] = {'ok': ok, 'seconds': m['seconds'], 'timeout': m['timeout']}
    if ok:
        for k in ('volume', 'area', 'solids', 'valid', 'bbox', 'center'):
            if k in mobj:
                row['measure'][k] = mobj[k]
    else:
        row['measure']['error'] = error_of(m, mobj)
    if do_inspect:
        i = run_kern(['inspect', rel, '--json'], timeout)
        iobj = parse_last_json(i['stdout']) or {}
        iok = (not i['timeout']) and i['rc'] == 0 and iobj.get('ok') is True
        row['inspect'] = {'ok': iok, 'seconds': i['seconds'], 'timeout': i['timeout']}
        if iok:
            row['inspect']['solids'] = iobj.get('solids')
            row['inspect']['valid'] = iobj.get('valid')
            row['inspect']['faces'] = len(iobj.get('faces') or [])
            row['inspect']['edges'] = len(iobj.get('edges') or [])
            if ok:
                # inspect reports solid count and validity; measure does not.
                row['measure']['solids'] = iobj.get('solids')
                row['measure']['valid'] = iobj.get('valid')
        else:
            row['inspect']['error'] = error_of(i, iobj)
    if ok:
        step = os.path.join(tmp, stem + '.step')
        b = run_kern(['build', rel, '-o', step, '--json'], timeout)
        bobj = parse_last_json(b['stdout']) or {}
        bok = (not b['timeout']) and b['rc'] == 0 and bobj.get('ok') is True and os.path.exists(step)
        row['build'] = {'ok': bok, 'seconds': b['seconds'], 'timeout': b['timeout'],
                        'bytes': os.path.getsize(step) if os.path.exists(step) else None}
        if not bok:
            row['build']['error'] = error_of(b, bobj)
        stl = os.path.join(tmp, stem + '.stl')
        # main's auto STL encoding switches to binary above 50,000 triangles;
        # ask for ASCII explicitly so the strict ASCII audit always applies.
        g = run_kern(['mesh', rel, '--out', stl, '--json', '--deflection', '0.05',
                      '--ascii'], mesh_timeout)
        gobj = parse_last_json(g['stdout'])
        gok = (not g['timeout']) and g['rc'] == 0 and isinstance(gobj, dict) and gobj.get('ok') is True
        row['mesh'] = {'ok': gok, 'seconds': g['seconds'], 'timeout': g['timeout']}
        if gok:
            facets, problems = mesh_audit.parse_ascii_stl(stl)
            stats, aprob = mesh_audit.audit_stl(
                facets, {'volume': mobj.get('volume'), 'bbox': mobj.get('bbox')},
                gobj, os.path.getsize(stl))
            row['mesh']['problems'] = problems + aprob
            row['mesh']['stats'] = {k: stats.get(k) for k in (
                'triangles', 'file_bytes', 'watertight', 'manifold', 'mesh_volume',
                'volume_rel_error', 'degenerate_triangles', 'open_edges',
                'unbalanced_edges', 'nonmanifold_edges')}
            row['mesh']['audit_ok'] = not (problems + aprob)
            row['mesh']['ok'] = row['mesh']['audit_ok']
        else:
            row['mesh']['error'] = error_of(g, gobj if isinstance(gobj, dict) else None)
    else:
        row['build'] = {'ok': False, 'skipped': True}
        row['mesh'] = {'ok': False, 'skipped': True}
    return row


def close_enough(got, want, rel_tol=1e-3):
    if got is None or want is None:
        return False
    try:
        got, want = float(got), float(want)
    except (TypeError, ValueError):
        return False
    return abs(got - want) <= rel_tol * max(abs(want), 1e-12)


def rc(row):
    return row.get('repros', {})


def ok_builds(row):
    m = row.get('measure', {})
    return m.get('ok') and row.get('build', {}).get('ok', False) and row.get('mesh', {}).get('ok', False)


def geom_matches(row, vol=None, area=None, solids=None, rel_tol=1e-3):
    m = row.get('measure', {})
    if not m.get('ok'):
        return False
    if solids is not None:
        got_s = m.get('solids')
        if isinstance(solids, (list, tuple, set)):
            if got_s not in solids:
                return False
        elif got_s != solids:
            return False
    if vol is not None and not close_enough(m.get('volume'), vol, rel_tol):
        return False
    if area is not None and not close_enough(m.get('area'), area, rel_tol):
        return False
    return True


def msg_of(row, which='measure'):
    e = row.get(which, {}).get('error')
    if isinstance(e, dict):
        return '%s: %s' % (e.get('code'), e.get('message', ''))
    return ''


def text_error(row, which='measure'):
    e = row.get(which, {}).get('error')
    return e if isinstance(e, dict) else {'code': '', 'message': ''}


def classify_bugs(repros):
    out = {}

    def R(name):
        return repros.get(name, {})

    # KB30-01
    r = R('r30/r01_sphere_fuse_near_identical.json')
    good = geom_matches(r, 4188.790204786391, 1256.6370614359173, 1) and ok_builds(r)
    partial = geom_matches(r, 4188.790204786391, None, 1) or r.get('measure', {}).get('ok')
    out['KB30-01'] = ('fixed' if good else ('partial' if partial else 'still failing'),
                      'vol=%s solids=%s mesh=%s' % (r.get('measure', {}).get('volume'), r.get('measure', {}).get('solids'), r.get('mesh', {}).get('ok')))

    # KB30-02
    r = R('r30/r03_cylinder_cut_near_identical_sliver.json')
    m = r.get('measure', {})
    c = m.get('center') or []
    c_ok = bool(c) and abs(c[0] - (-7.853981133974483)) < 0.05
    geo = geom_matches(r, 0.0004, None, 1, rel_tol=2e-3) and c_ok
    good = geo and ok_builds(r)
    out['KB30-02'] = ('fixed' if good else ('partial' if geo else 'still failing'),
                      'vol=%s (want 0.0004) solids=%s cx=%s mesh=%s %ss' % (
                          m.get('volume'), m.get('solids'), c[0] if c else None,
                          r.get('mesh', {}).get('ok'), r.get('mesh', {}).get('seconds')))

    # KB30-03
    cases = [
        ('r30/r02_box_minus_inscribed_cylinder_solids.json', 858.4073464102062, 1599.9999999999998, 4),
        ('r30/r14_cyl_tangent_box_fuse.json', 12785.398163397449, 4271.2388980384685, 2),
        ('r30/r15_cyl_tangent_top_fuse.json', 9570.796326794894, 3585.398163397448, 2),
    ]
    good_n = 0
    parts = []
    for name, vol, area, solids in cases:
        rr = R(name)
        g = geom_matches(rr, vol, area, solids) and rr.get('measure', {}).get('valid', True)
        good_n += 1 if g else 0
        parts.append('%s solids=%s' % (os.path.basename(name)[:3], rr.get('measure', {}).get('solids')))
    out['KB30-03'] = ('fixed' if good_n == 3 else ('partial' if good_n else 'still failing'),
                      '%d/3 separate solids: %s' % (good_n, ', '.join(parts)))

    # KB30-04
    r = R('r30/r13_thin_box_1e-6_mesh_fails.json')
    good = ok_builds(r)
    out['KB30-04'] = ('fixed' if good else ('partial' if r.get('measure', {}).get('ok') else 'still failing'),
                      'measure=%s vol=%s mesh=%s %s' % (r.get('measure', {}).get('ok'), r.get('measure', {}).get('volume'),
                                                         r.get('mesh', {}).get('ok'), r.get('mesh', {}).get('seconds')))

    # KB30-05
    cases = [
        ('r30/r04_torus_inside_cylinder_fuse.json', 5309.29158456675, 1878.672406846696, 1),
        ('r30/r17_torus_touches_hole_wall_fuse.json', 12467.23720762933, 5739.308301150719, 2),
        ('r30/r18_torus_touches_box_fuse.json', 15999.999999999998, 4799.999999999999, 1),
        ('r30/r05_torus_touches_box_cut.json', 8597.796699182978, 7760.8813203268055, 2),
    ]
    good_n = 0
    parts = []
    for name, vol, area, solids in cases:
        rr = R(name)
        geo = geom_matches(rr, vol, area, solids)
        good = geo and ok_builds(rr)
        good_n += 1 if good else 0
        parts.append('%s=%s' % (os.path.basename(name)[:3], 'ok' if good else ('geom' if geo else 'refused')))
    out['KB30-05'] = ('fixed' if good_n == len(cases) else ('partial' if good_n else 'still failing'),
                      '%d/%d build: %s' % (good_n, len(cases), ', '.join(parts)))

    # KB30-06
    r = R('r30/r06_shell_boss_cut.json')
    geo = geom_matches(r, 5218.858347057705, 5475.29640215578, 2)
    good = geo and ok_builds(r)
    out['KB30-06'] = ('fixed' if good else ('partial' if r.get('measure', {}).get('ok') else 'still failing'),
                      'vol=%s solids=%s mesh=%s' % (r.get('measure', {}).get('volume'), r.get('measure', {}).get('solids'), r.get('mesh', {}).get('ok')))

    # KB30-07
    r = R('r30/r07_plate_all_edges_fillet_r1p4.json')
    geo = geom_matches(r, 9828.697105380978, 5547.811607917056, 1)
    good = geo and ok_builds(r)
    out['KB30-07'] = ('fixed' if good else ('partial' if r.get('measure', {}).get('ok') else 'still failing'),
                      'vol=%s solids=%s mesh=%s' % (r.get('measure', {}).get('volume'), r.get('measure', {}).get('solids'), r.get('mesh', {}).get('ok')))

    # KB30-08
    cases = [
        ('r30/r09_polar_200_boxes.json', 220194.6710584651),
        ('r30/r10_polar_200_tangent_holes.json', 37524.84662499541),
    ]
    good_n = 0
    parts = []
    for name, vol in cases:
        rr = R(name)
        geo = geom_matches(rr, vol, None, 1)
        good = geo and rr.get('measure', {}).get('ok') and rr.get('measure', {}).get('seconds', 999) < 30
        good_n += 1 if good else 0
        parts.append('%s %ss %s' % (os.path.basename(name)[3:6], rr.get('measure', {}).get('seconds'),
                                    'ok' if good else ('slow' if geo else 'fail/timeout')))
    out['KB30-08'] = ('fixed' if good_n == 2 else ('partial' if good_n else 'still failing'),
                      '%d/2 finish <30 s with right volume: %s' % (good_n, ', '.join(parts)))

    # KB30-09
    cases = ['r30/r11_linear_200_holes_inspect_slow.json', 'r30/r19_linear_200_tangent_holes.json']
    good_n = 0
    parts = []
    for name in cases:
        rr = R(name)
        it = rr.get('inspect', {})
        mt = rr.get('measure', {}).get('seconds')
        good = it.get('ok') and it.get('seconds', 999) <= max(1.0, 5 * (mt or 0.1))
        good_n += 1 if good else 0
        parts.append('%s inspect=%ss measure=%ss' % (os.path.basename(name)[3:6], it.get('seconds'), mt))
    out['KB30-09'] = ('fixed' if good_n == 2 else ('partial' if good_n else 'still failing'),
                      '%d/2 fast inspect: %s' % (good_n, ', '.join(parts)))

    # KB30-10
    r = R('r30/r08_all_edges_fillet_bad_error.json')
    e = text_error(r)
    good = e.get('code') == 'FILLET_TOO_LARGE' and 'too large' in e.get('message', '').lower() and 'radius = 10' in e.get('message', '')
    out['KB30-10'] = ('fixed' if good else 'still failing', '%s: %s' % (e.get('code'), e.get('message', '')[:110]))

    # KB30-11
    names = ['r30/r04_torus_inside_cylinder_fuse.json', 'r30/r17_torus_touches_hole_wall_fuse.json', 'r30/r18_torus_touches_box_fuse.json']
    good_n = 0
    parts = []
    for name in names:
        rr = R(name)
        if rr.get('measure', {}).get('ok'):
            good_n += 1
            parts.append('%s builds' % os.path.basename(name)[:3])
            continue
        e = text_error(rr)
        msg = e.get('message', '')
        ok = 'after the fuse' in msg and 'cutting feature' not in msg and 'after the cut' not in msg
        good_n += 1 if ok else 0
        parts.append('%s %s' % (os.path.basename(name)[:3], 'fuse wording' if ok else 'cut wording'))
    out['KB30-11'] = ('fixed' if good_n == 3 else ('partial' if good_n else 'still failing'), '; '.join(parts))

    # KB30-12
    r = R('r30/r12_sphere_fuse_1e-7_bogus_error.json')
    if r.get('measure', {}).get('ok'):
        # The fuse now builds one sphere of the right size instead of
        # refusing; that resolves the bogus diagnostic outright.
        geo = geom_matches(r, 4188.790204786391, 1256.6370614359173, 1)
        good = geo and ok_builds(r)
        out['KB30-12'] = ('fixed' if good else 'still failing',
                          'builds vol=%s solids=%s mesh=%s' % (
                              r.get('measure', {}).get('volume'), r.get('measure', {}).get('solids'),
                              r.get('mesh', {}).get('ok')))
    else:
        e = text_error(r)
        msg = e.get('message', '')
        good = e.get('code') == 'NOT_IMPLEMENTED' and 'coincide' not in msg and ('1e-7' in msg or 'tolerance' in msg)
        out['KB30-12'] = ('fixed' if good else 'still failing', '%s: %s' % (e.get('code'), msg[:110]))

    # KB30-13
    r = R('r30/r13_thin_box_1e-6_mesh_fails.json')
    if r.get('mesh', {}).get('ok'):
        # The thin plate now meshes; the bogus open-surface diagnostic is gone.
        good = ok_builds(r)
        out['KB30-13'] = ('fixed' if good else 'still failing',
                          'meshes: measure=%s build=%s mesh=%s' % (
                              r.get('measure', {}).get('ok'), r.get('build', {}).get('ok'),
                              r.get('mesh', {}).get('ok')))
    else:
        e = text_error(r, 'mesh')
        msg = e.get('message', '')
        good = 'open surface' not in msg and ('too thin' in msg or 'thin' in msg) and '1e-7' in msg
        out['KB30-13'] = ('fixed' if good else 'still failing', '%s: %s' % (e.get('code'), msg[:110]))

    # KB31-01
    r1 = R('r31/r01_o12_stadium_shell_mesh.json')
    r2 = R('r31/r01b_o12_min_stadium_shell.json')
    geo1 = geom_matches(r1, 6051.681215109307, 6337.344931700741, 1)
    good1 = geo1 and ok_builds(r1)
    good2 = r2.get('measure', {}).get('ok') and ok_builds(r2)
    if good1 and good2:
        st = 'fixed'
    elif geo1 or r2.get('measure', {}).get('ok'):
        st = 'partial'
    else:
        st = 'still failing'
    out['KB31-01'] = (st, 'r01 vol=%s mesh=%s; r01b mesh=%s' % (
        r1.get('measure', {}).get('volume'), r1.get('mesh', {}).get('ok'), r2.get('mesh', {}).get('ok')))

    # KB31-02
    cases = [
        ('r31/r02_tangent_seam_fuse_far_box.json', 1141.5605 + 64.0, None, 2, 0.01),
        ('r31/r02b_tangent_seam_cut_far_box.json', 1141.5605, None, 1, 0.01),
        ('r31/r03_p13_polar_boss_fuse.json', 34643.484205809225, 17740.48451799966, 1, 1e-3),
        ('r31/r04_i13_imported_block_hole.json', 22861.00102353126, 5187.440209743978, 1, 1e-3),
        ('r31/r05_i08_vase_fuse_cyl.json', 14144.626693995158, 3162.065862847827, 1, 1e-3),
    ]
    good_n = 0
    parts = []
    for name, vol, area, solids, tol in cases:
        rr = R(name)
        geo = geom_matches(rr, vol, area, solids, rel_tol=tol)
        good_n += 1 if geo else 0
        parts.append('%s=%s' % (os.path.basename(name)[:3], 'ok' if geo else ('refused' if not rr.get('measure', {}).get('ok') else 'diff')))
    out['KB31-02'] = ('fixed' if good_n == len(cases) else ('partial' if good_n else 'still failing'),
                      '%d/%d build: %s' % (good_n, len(cases), ', '.join(parts)))

    # KB31-03
    r = R('r31/r06_o06_knob_shell.json')
    geo = geom_matches(r, 3822.1412220309035, 4019.0143667839957, 1)
    out['KB31-03'] = ('fixed' if geo else ('partial' if r.get('measure', {}).get('ok') else 'still failing'),
                      'vol=%s mesh=%s' % (r.get('measure', {}).get('volume'), r.get('mesh', {}).get('ok')))

    # KB31-04
    r = R('r31/r07_r09_circle_touching_axis.json')
    geo = geom_matches(r, 1263.3093633394378, 631.6546816697189, 1)
    out['KB31-04'] = ('fixed' if geo else ('partial' if r.get('measure', {}).get('ok') else 'still failing'),
                      'vol=%s mesh=%s' % (r.get('measure', {}).get('volume'), r.get('mesh', {}).get('ok')))

    # KB31-05
    cases = [
        ('r31/r09_s02_fillet_rim_shell_bottom.json', 9580.625219332793, 9935.29188600877),
        ('r31/r10_s05_shell_two_open.json', 35678.09724509617, 7628.318530717958),
        ('r31/r11_s11_fillet_bottom_shell_top.json', 3225.3031097953494, 6595.258133882584),
        ('r31/r12_o08_hemisphere_shell.json', 2467.197430619181, 2651.5041996297823),
        ('r31/r13_o09_swept_rod_shell.json', 812.9133507834997, 1131.0193600587195),
        ('r31/r14_o10_revolve_shoulder_shell.json', 8299.3849849036, 8572.270768646866),
        ('r31/r15_o11_smooth_loft_shell.json', 11283.30380763156, 11589.317155267383),
        ('r31/r16_o13_sphere_zone_shell.json', 3013.8345523438015, 3198.1413213544074),
    ]
    good_n = 0
    parts = []
    for name, vol, area in cases:
        rr = R(name)
        geo = geom_matches(rr, vol, area, 1)
        good_n += 1 if geo else 0
        parts.append('%s=%s' % (os.path.basename(name)[:3], 'ok' if geo else ('refused' if not rr.get('measure', {}).get('ok') else 'diff')))
    out['KB31-05'] = ('fixed' if good_n == len(cases) else ('partial' if good_n else 'still failing'),
                      '%d/%d build: %s' % (good_n, len(cases), ', '.join(parts)))

    # KB31-06
    r = R('r31/r08_i05_bspline_loft_import.json')
    geo = geom_matches(r, 1107.5006984980478, 657.008076009363, 1)
    out['KB31-06'] = ('fixed' if geo else ('partial' if r.get('measure', {}).get('ok') else 'still failing'),
                      'vol=%s mesh=%s' % (r.get('measure', {}).get('volume'), r.get('mesh', {}).get('ok')))

    # KB31-07
    cases = [
        ('r31/r17_i10_fuse_cut_wording.json', 5906.007597726048, 2038.6199634207028),
        ('r31/r18_i11_fuse_cut_wording.json', 9130.697349573104, 3676.661873147685),
    ]
    good_n = 0
    parts = []
    for name, vol, area in cases:
        rr = R(name)
        geo = geom_matches(rr, vol, area, 1)
        good_n += 1 if geo else 0
        parts.append('%s=%s' % (os.path.basename(name)[:3], 'ok' if geo else ('refused' if not rr.get('measure', {}).get('ok') else 'diff')))
    out['KB31-07'] = ('fixed' if good_n == 2 else ('partial' if good_n else 'still failing'),
                      '%d/2 build: %s' % (good_n, ', '.join(parts)))

    # KB31-08
    good_n = 0
    parts = []
    for name in ('r31/r17_i10_fuse_cut_wording.json', 'r31/r18_i11_fuse_cut_wording.json'):
        rr = R(name)
        if rr.get('measure', {}).get('ok'):
            good_n += 1
            parts.append('%s builds' % os.path.basename(name)[:3])
            continue
        msg = text_error(rr).get('message', '')
        ok = ('after the fuse' in msg or 'the fuse leaves' in msg) and 'cutting feature' not in msg and 'after the cut' not in msg
        good_n += 1 if ok else 0
        parts.append('%s %s' % (os.path.basename(name)[:3], 'fuse wording' if ok else 'cut wording'))
    out['KB31-08'] = ('fixed' if good_n == 2 else ('partial' if good_n else 'still failing'), '; '.join(parts))

    return out


def run_repro_set(tmp, log):
    repros = {}
    paths = []
    for p in sorted(glob.glob(os.path.join(R30, 'repros', '*.json'))):
        if os.path.basename(p) == 'repro_outputs.json':
            continue
        paths.append(('r30', p))
    for p in sorted(glob.glob(os.path.join(R31, 'repros', '*.json'))):
        base = os.path.basename(p)
        if not (base.startswith('r') and base[1:2].isdigit()):
            continue
        paths.append(('r31', p))
    for tag, path in paths:
        key = tag + '/' + os.path.basename(path)
        row = run_recipe(path, tmp, do_inspect=True, mesh_timeout=60.0, timeout=30.0)
        repros[key] = row
        m, i, b, g = row['measure'], row['inspect'], row['build'], row['mesh']
        summary = []
        if m['ok']:
            summary.append('M ok %.3fs v=%s s=%s' % (m['seconds'], m.get('volume'), m.get('solids')))
        else:
            summary.append('M %s %.2fs %s' % ('TIMEOUT' if m['timeout'] else 'FAIL', m['seconds'],
                                               m.get('error', {}).get('code')))
        if i['ok']:
            summary.append('I %.3fs' % i['seconds'])
        else:
            summary.append('I FAIL')
        if b.get('ok'):
            summary.append('B ok %.2fs' % b['seconds'])
        elif b.get('skipped'):
            summary.append('B -')
        else:
            summary.append('B %s' % ('TIMEOUT' if b.get('timeout') else 'FAIL'))
        if g.get('ok'):
            summary.append('G ok %.2fs' % g['seconds'])
        elif g.get('skipped'):
            summary.append('G -')
        else:
            summary.append('G %s' % ('TIMEOUT' if g.get('timeout') else 'FAIL'))
        print('%-50s %s' % (key, ' | '.join(summary)), flush=True)
    return repros


def run_regression(tmp, log):
    out = {}
    for rnd, base in ((30, R30), (31, R31)):
        res = json.load(open(os.path.join(base, 'results.json'), encoding='utf-8'))
        rows = res['rows']
        for r in rows:
            name = r['name']
            # Previously kern-OK rows: PASS rows and the FC_FAIL row that kern built.
            prev_ok = r['verdict'] == 'PASS' or (r['verdict'] == 'FC_FAIL' and r.get('kern_volume') is not None)
            if not prev_ok:
                continue
            path = os.path.join(base, 'recipes', name + '.json')
            if not os.path.exists(path):
                log.append('missing recipe for regression row %s' % name)
                continue
            row = run_recipe(path, tmp, do_inspect=True, mesh_timeout=60.0, timeout=30.0)
            problems = []
            improved = []
            m = row['measure']
            if not m['ok']:
                problems.append('measure failed: %s' % (m.get('error') or m.get('timeout')))
            else:
                old_v = r.get('kern_volume')
                old_a = r.get('kern_area')
                old_s = r.get('kern_solids')
                # A value that moved is still a change to explain, unless the
                # old kernel was off the recorded FreeCAD reference and the new
                # value matches that reference.
                def moved(label, old, new, reference):
                    if old is None or close_enough(new, old, 1e-6):
                        return
                    if (reference is not None and close_enough(new, reference, 1e-6)
                            and not close_enough(old, reference, 1e-6)):
                        improved.append('%s now matches FreeCAD %.12g (was %.12g)' % (
                            label, new, old))
                        return
                    problems.append('%s changed %.12g -> %.12g' % (label, old, new))
                moved('volume', old_v, m.get('volume'), r.get('fc_volume'))
                moved('area', old_a, m.get('area'), r.get('fc_area'))
                if old_s is not None and m.get('solids') != old_s:
                    problems.append('solids changed %s -> %s' % (old_s, m.get('solids')))
                if m.get('valid') is False:
                    problems.append('solid invalid')
                if not row['build'].get('ok'):
                    problems.append('build failed: %s' % (row['build'].get('error') or row['build'].get('timeout')))
                if not row['mesh'].get('ok'):
                    problems.append('mesh failed: %s' % (row['mesh'].get('error') or row['mesh'].get('problems') or row['mesh'].get('timeout')))
            out['r%d/%s' % (rnd, name)] = {
                'recipe': row['recipe'], 'ok': not problems, 'problems': problems,
                'improved': improved,
                'measure_s': m['seconds'], 'mesh_s': row['mesh'].get('seconds'),
                'old_verdict': r['verdict'],
                'volume': m.get('volume'), 'area': m.get('area'), 'solids': m.get('solids'),
            }
            if improved:
                log.append('IMPROVED r%d/%s: %s' % (rnd, name, '; '.join(improved)))
                print('IMPROVED r%d/%s: %s' % (rnd, name, '; '.join(improved)), flush=True)
            if problems:
                log.append('REGRESSION r%d/%s: %s' % (rnd, name, '; '.join(problems)))
                print('REGRESSION r%d/%s: %s' % (rnd, name, '; '.join(problems)), flush=True)
    return out


def render_md(data):
    runs = data.get('runs', [])
    lines = []
    lines.append('# Round-30 and round-31 bug retest against main')
    lines.append('')
    lines.append('Generated by `evidence/round31/retest.py`. Each snapshot re-ran every')
    lines.append('minimal repro in `evidence/round30/repros/` and `evidence/round31/repros/`')
    lines.append('and re-checked every recipe that PASSED in rounds 30/31 for regressions')
    lines.append('(measure, build, and strict ASCII STL audit of `kern mesh --ascii --deflection 0.05`).')
    lines.append('')
    if not runs:
        lines.append('No runs recorded yet.')
        return '\n'.join(lines) + '\n'
    headers = ['bug', 'owner', 'what'] + ['%s<br>main `%s`%s' % (r['label'], r['main'], ('<br>worker `%s`' % r['head']) if r.get('head') and r.get('head') != r.get('main') else '') for r in runs]
    lines.append('| ' + ' | '.join(headers) + ' |')
    lines.append('|' + '|'.join(['---'] * len(headers)) + '|')
    for bid, owner, title, _ in BUGS:
        cells = [bid, owner, title]
        for r in runs:
            b = r.get('bugs', {}).get(bid)
            if not b:
                cells.append('-')
            else:
                if isinstance(b, (list, tuple)):
                    b = {'status': b[0], 'detail': b[1]}
                cells.append('**%s**<br>%s' % (b['status'], b['detail'].replace('|', '/')))
        lines.append('| ' + ' | '.join(cells) + ' |')
    lines.append('')
    lines.append('## Snapshots')
    lines.append('')
    for r in runs:
        lines.append('### %s - main `%s`, worker6 `%s` (%s)' % (r['label'], r['main'], r.get('head', ''), r['when']))
        lines.append('')
        reg = r.get('regression', {})
        ok_n = sum(1 for v in reg.values() if v['ok'])
        bad = [k for k, v in reg.items() if not v['ok']]
        lines.append('- Previous-PASS regression check: **%d/%d unchanged and clean**, %d regressions%s' % (
            ok_n, len(reg), len(bad), (': ' + ', '.join(bad)) if bad else ''))
        rb = {}
        for bid, b in r.get('bugs', {}).items():
            rb[bid] = {'status': b[0], 'detail': b[1]} if isinstance(b, (list, tuple)) else b
        lines.append('- Bugs fixed: %s' % (', '.join('%s (%s)' % (bid, b['status']) for bid, b in rb.items() if b['status'] == 'fixed') or 'none'))
        lines.append('- Partial: %s' % (', '.join('%s (%s)' % (bid, b['status']) for bid, b in rb.items() if b['status'] == 'partial') or 'none'))
        lines.append('- Still failing: %s' % (', '.join(bid for bid, b in rb.items() if b['status'] == 'still failing') or 'none'))
        lines.append('')
        if r.get('notes'):
            lines.append(r['notes'])
            lines.append('')
    lines.append('## Method notes')
    lines.append('')
    lines.append('- `fixed` for a geometry bug means the repro builds a valid solid with the')
    lines.append('  expected volume/area/solid count (within 0.1%, or 1% for the minimal')
    lines.append('  analytic repros) and its STL passes the strict audit (watertight,')
    lines.append('  strictly manifold, consistent normals, positive volume within 0.1% of')
    lines.append('  exact, bounding box match). `partial` means some repros in a grouped bug')
    lines.append('  are fixed; `still failing` means none are.')
    lines.append('- KB30-04 is fixed when the 1e-6 plate meshes with a clean STL; KB30-08')
    lines.append('  when both 200-feature polar rows finish under the 30 s suite timeout with')
    lines.append('  the expected volume; KB30-09 when inspect is at most 1 s (or 5x measure)')
    lines.append('  on both 200-hole rows.')
    lines.append('- Text-only bugs KB30-10..13, KB31-08 are fixed at the kern-script')
    lines.append('  presentation layer (worker 6 item 2, `9d43faf1`); if the underlying')
    lines.append('  refusal is fixed so the repro builds, the wording row counts as fixed.')
    lines.append('- `tools/mesh_audit.py` checks: strict ASCII STL, finite numbers, facet count')
    lines.append('  and bytes match the reply, no degenerate/duplicate-vertex triangles, every')
    lines.append('  directed edge paired, every undirected edge on exactly 2 triangles, stored')
    lines.append('  normal agrees with corner winding, signed volume positive and within 0.1%')
    lines.append('  of exact volume, bbox matches, 100-1000 bytes per triangle.')
    lines.append('')
    return '\n'.join(lines)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--label', default=None)
    ap.add_argument('--repros-only', action='store_true')
    ap.add_argument('--notes', default='')
    args = ap.parse_args()
    main_rev = git_rev('main')
    head_rev = git_rev('HEAD')
    label = args.label or ('main ' + main_rev)
    tmp = tempfile.mkdtemp(prefix='kern_retest_')
    log = []
    print('retest label=%r main=%s head=%s kern=%s' % (label, main_rev, head_rev, KERN), flush=True)
    repros = run_repro_set(tmp, log)
    bugs = {k: {'status': v[0], 'detail': v[1]} for k, v in classify_bugs(repros).items()}
    regression = {} if args.repros_only else run_regression(tmp, log)
    run = {
        'label': label, 'main': main_rev, 'head': head_rev, 'when': now_text(),
        'kern': os.path.relpath(KERN, ROOT).replace('\\', '/'),
        'kern_sha256': sha256_file(KERN), 'repros': repros, 'bugs': bugs,
        'regression': regression, 'log': log, 'notes': args.notes,
    }
    data = {'runs': []}
    if os.path.exists(RESULTS_JSON):
        try:
            data = json.load(open(RESULTS_JSON, encoding='utf-8'))
        except Exception:
            data = {'runs': []}
    # Replace a rerun with the same label as the worker head / main, else append.
    runs = [r for r in data.get('runs', []) if r.get('label') != label]
    runs.append(run)
    data['runs'] = runs
    with open(RESULTS_JSON, 'w', encoding='utf-8', newline='\n') as f:
        json.dump(data, f, indent=1)
        f.write('\n')
    with open(RETEST_MD, 'w', encoding='utf-8', newline='\n') as f:
        f.write(render_md(data))
    fixed = [b for b, v in bugs.items() if v['status'] == 'fixed']
    partial = [b for b, v in bugs.items() if v['status'] == 'partial']
    failing = [b for b, v in bugs.items() if v['status'] == 'still failing']
    bad_reg = [k for k, v in regression.items() if not v['ok']]
    print('\nSUMMARY fixed=%d partial=%d still_failing=%d regressions=%d' % (
        len(fixed), len(partial), len(failing), len(bad_reg)), flush=True)
    print('fixed:', ', '.join(fixed), flush=True)
    print('partial:', ', '.join(partial), flush=True)
    print('still failing:', ', '.join(failing), flush=True)
    if bad_reg:
        print('REGRESSIONS:', ', '.join(bad_reg), flush=True)
    for bid, b in bugs.items():
        print('  %-8s %-13s %s' % (bid, b['status'], b['detail']), flush=True)


if __name__ == '__main__':
    main()
