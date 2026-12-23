"""Re-check the documented open defects and closed round-24 defects on the merged release binary.

Run from the repository root (plain Python, no FreeCAD needed):
  python evidence/round26/verify_merged_binary.py
Writes evidence/round26/merged_repro_verification.json and prints one line per
probe plus a checked summary.  Parts that the docs call WRONG or refused must
still reproduce that behaviour here; the closed round-24 defects (rising-ridge
countersink, rounded-corner prism shell, slot-fillet shells, twisted sweep
mesh) must build and match the values in evidence/round24_fixes/NOTES.md.  The
closed-form volumes for the oversized chamfer come from
evidence/round26/analytic_checks.json.
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
if not os.path.exists(KERN):
    KERN = os.path.join(ROOT, 'target', 'release', 'kern')

RECIPES = [
    # (label, recipe path, expectation)
    ('chamfer_d7', 'evidence/round26/repros/min_chamfer_distance_exceeds_radius_cyl_r6_d7.json', 'wrong_funnel'),
    ('chamfer_d8', 'evidence/round26/repros/min_chamfer_distance_exceeds_radius_cyl_r6_d8.json', 'wrong_funnel'),
    ('chamfer_d9', 'evidence/round26/repros/min_chamfer_distance_exceeds_radius_cyl_r6_d9.json', 'wrong_funnel'),
    ('w22_chamfer_d8', 'evidence/round26/repros/min_wrong_analytic_w22_blend_stepped_shaft_fillet_chamfer.json', 'wrong_funnel'),
    ('w24_angled_edge_breakout', 'evidence/round24/repro_angled_edge_breakout.json', 'fixed_builds'),
    ('w24_shell_rrect', 'evidence/round24/repro_shell_rrect.json', 'fixed_builds'),
    ('w24_curved_ball_cbore_offcenter', 'evidence/round24/repro_curved_ball_cbore_offcenter.json', 'refused_NOT_IMPLEMENTED'),
    ('w24_curved_tube_radial_cbore', 'evidence/round24/repro_curved_tube_radial_cbore.json', 'refused_NOT_IMPLEMENTED'),
    ('w24_slot_shell_side_repro', 'evidence/round24/repro_slot_shell_side.json', 'fixed_builds'),
    ('w24_slot_fillet_shell_side', 'evidence/round24/recipes/w24_slot_fillet_shell_side.json', 'fixed_builds'),
    ('w24_slot_fillet_shell_vertical_corner', 'evidence/round24/recipes/w24_slot_fillet_shell_vertical_corner.json', 'fixed_builds'),
    ('w22_twisted_sweep', 'evidence/round22/min_twisted_sweep.json', 'measure_ok_mesh_ok'),
    ('w22_smooth_loft_bbox', 'evidence/round22/min_smooth_loft_bbox.json', 'builds_bbox_low'),
    ('w25_tangent_boss_cut', 'evidence/round25/repro_tangent_boss_cut.json', 'refused_NOT_IMPLEMENTED'),
    ('w25_tangent_boss_hole', 'evidence/round25/repro_tangent_boss_hole.json', 'refused_NOT_IMPLEMENTED'),
]

# Values recorded by worker 4 in evidence/round24_fixes/NOTES.md.
FIXED_VALUES = {
    'w24_angled_edge_breakout': (12664.295018558143, 3702.737673933445),
    'w24_shell_rrect': (5360.265440915712, 5623.097295090281),
    'w24_slot_fillet_shell_side': (10629.096426452621, 11291.138885217197),
    'w24_slot_fillet_shell_vertical_corner': (7773.037947474894, 8300.20642014054),
}


def parse(text):
    for line in reversed((text or '').splitlines()):
        line = line.strip()
        if line.startswith('{'):
            try:
                return json.loads(line)
            except ValueError:
                pass
    return {}


def run(args, timeout=60):
    cp = subprocess.run([KERN] + args, cwd=ROOT, capture_output=True, text=True,
                        encoding='utf-8', errors='replace', timeout=timeout)
    return cp.returncode, parse(cp.stdout), (cp.stdout or '') + (cp.stderr or '')


def rel(a, b):
    return abs(float(a) - float(b)) / max(abs(float(b)), 1e-12)


def check(row, rc, obj):
    """Return (met, note): whether the probe matches its documented expectation."""
    expect = row['expect']
    ok = rc == 0 and obj.get('ok') is True
    if expect == 'fixed_builds':
        if not ok:
            return False, 'expected the fixed build, got rc=%s error=%s' % (rc, row.get('error'))
        if row['label'] not in FIXED_VALUES:
            return True, 'builds (repro; no recorded value in NOTES.md)'
        ev, ea = FIXED_VALUES[row['label']]
        dv, da = rel(row['volume'], ev), rel(row['area'], ea)
        row['recorded_volume'], row['recorded_area'] = ev, ea
        row['recorded_rel_v'] = dv
        row['recorded_rel_a'] = da
        return (dv <= 1e-6 and da <= 1e-6), 'recorded rel vol %.2e area %.2e' % (dv, da)
    if expect == 'refused_NOT_IMPLEMENTED':
        code = (row.get('error') or {}).get('code')
        return (rc == 1 and code == 'NOT_IMPLEMENTED'), 'code %s' % code
    if expect == 'wrong_funnel':
        if not ok:
            return False, 'expected the known wrong build to still reproduce, got rc=%s' % rc
        return abs(row['volume_rel_vs_exact']) > 0.01, 'wrong by %+.3f%%' % (100.0 * row['volume_rel_vs_exact'])
    if expect == 'measure_ok_mesh_ok':
        met = row.get('measure_ok') is True and row.get('mesh_ok') is True
        return met, 'measure_ok=%s mesh_ok=%s' % (row.get('measure_ok'), row.get('mesh_ok'))
    if expect == 'builds_bbox_low':
        if not ok:
            return False, 'expected the known bbox under-report to still reproduce, got rc=%s' % rc
        bbox = row.get('bbox') or {}
        ymax = (bbox.get('max') or [None, None])[1]
        row['bbox_ymax'] = ymax
        return ymax is not None and ymax < 28.1, 'bbox y max %.6f' % ymax
    return False, 'unknown expectation %s' % expect


def main():
    analytic = json.load(open(os.path.join(HERE, 'analytic_checks.json'), encoding='utf-8'))
    exact_cyl = {r['d']: r['exact_volume'] for r in analytic['cylinder_probes']}
    exact_shaft = analytic['shaft']['8']['exact_volume']
    tmp_stl = os.path.join(os.environ.get('TEMP', '.'), 'kern_merged_probe.stl')
    rows = []
    failed = 0
    for label, rel_path, expect in RECIPES:
        path = os.path.join(ROOT, rel_path)
        row = {'label': label, 'recipe': rel_path, 'expect': expect}
        if expect == 'measure_ok_mesh_ok':
            rc, obj, _ = run(['measure', rel_path, '--json'])
            row['measure_rc'] = rc
            row['measure_ok'] = rc == 0 and obj.get('ok') is True
            row['volume'] = obj.get('volume')
            row['area'] = obj.get('area')
            rc, obj, _ = run(['mesh', rel_path, '--out', tmp_stl, '--json'])
            row['mesh_rc'] = rc
            row['mesh_ok'] = rc == 0 and obj.get('ok') is True
            row['mesh_triangles'] = obj.get('triangles')
            row['mesh_bytes'] = obj.get('bytes')
            row['mesh_error'] = obj.get('error')
        else:
            rc, obj, _ = run(['measure', rel_path, '--json'])
            row['returncode'] = rc
            row['ok'] = rc == 0 and obj.get('ok') is True
            row['volume'] = obj.get('volume')
            row['area'] = obj.get('area')
            row['error'] = obj.get('error')
        if label.startswith('chamfer_d'):
            exact = exact_cyl[int(label[-1])]
            row['exact_volume'] = exact
            row['volume_rel_vs_exact'] = (row['volume'] - exact) / exact if row.get('volume') else None
        elif label == 'w22_chamfer_d8':
            row['exact_volume'] = exact_shaft
            row['volume_rel_vs_exact'] = (row['volume'] - exact_shaft) / exact_shaft if row.get('volume') else None
        elif label == 'w22_smooth_loft_bbox':
            row['bbox'] = obj.get('bbox')
        met, note = check(row, rc, obj)
        row['expected_behaviour_met'] = bool(met)
        row['check_note'] = note
        if not met:
            failed += 1
        rows.append(row)
        summary = 'rc=%s ok=%s' % (row.get('returncode', row.get('measure_rc')), row.get('ok', row.get('measure_ok')))
        if row.get('volume') is not None:
            summary += ' vol=%.6f' % row['volume']
        if row.get('volume_rel_vs_exact') is not None:
            summary += ' rel=%+.4f%%' % (100.0 * row['volume_rel_vs_exact'])
        if row.get('error'):
            summary += ' %s: %s' % (row['error'].get('code'), row['error'].get('message', '')[:70])
        if row.get('mesh_error'):
            summary += ' mesh %s: %s' % (row['mesh_error'].get('code'), row['mesh_error'].get('message', '')[:70])
        print('%-32s %-4s %-24s %s' % (label, 'MET' if met else 'MISS', note, summary))
    out = {'kernel': os.path.relpath(KERN, ROOT), 'probes_checked': len(rows),
           'probes_met': len(rows) - failed, 'probes_missed': failed, 'probes': rows}
    dest = os.path.join(HERE, 'merged_repro_verification.json')
    with open(dest, 'w', encoding='utf-8', newline='\n') as fh:
        json.dump(out, fh, indent=1)
        fh.write('\n')
    print('wrote %s; %d/%d probes met their documented expectation' % (
        os.path.relpath(dest, ROOT), len(rows) - failed, len(rows)))
    return 0 if failed == 0 else 1


if __name__ == '__main__':
    sys.exit(main())
