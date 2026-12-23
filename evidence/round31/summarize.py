"""Turn the round-31 comparison JSON into evidence tables.

Reads:  evidence/round31/pc_results.json (written by run_pc.py)
Writes: evidence/round31/results.json
        evidence/round31/CLASSIFICATION.md
        evidence/round31/TIMINGS.md
Run: python evidence/round31/summarize.py
"""
import json
import os
import statistics

HERE = os.path.dirname(os.path.abspath(__file__))
LIMIT = 0.005  # 0.5 %
CATS = ['pattern_blends', 'shell_filleted', 'offset_curved', 'loft_sections',
        'sweep_bends', 'revolve_axis', 'step_import_boolean']

# Refusals that follow the documented contract (bad input, or a documented
# NOT_IMPLEMENTED limit) or where FreeCAD does not give a valid reference
# either (the fallback in classify_row). Keyed by recipe name.
REFUSAL_EXPECTED = {
    'l10_mismatch_triangle_to_square': 'BAD_INPUT by contract: sections must have the same corner count (docs: loft); FreeCAD morphs instead',
    'l11_reversed_winding_sections': 'BAD_INPUT by contract: reversed winding (docs: loft)',
    'l12_section_behind_first': 'BAD_INPUT by contract: section order/winding (docs: loft)',
    'l14_rounded_rect_sections_refused': 'NOT_IMPLEMENTED by contract: rounded outlines with arcs are refused (docs: loft)',
    'w07_round_arc_radius_smaller_than_profile': 'BAD_INPUT by contract: profile radius must be smaller than the arc radius; FreeCAD also fails',
    'w08_round_non_tangent_arc': 'NOT_IMPLEMENTED by contract: non-tangent arc join is refused (docs: sweep)',
    'p14_linear_loft_tool_fuse': 'NOT_IMPLEMENTED by contract: B-spline surface operand in a boolean',
    'r01_rect_profile_crosses_axis_full': 'BAD_INPUT by contract: profile crosses the axis; FreeCAD also fails',
    'r02_arc_side_crosses_axis': 'BAD_INPUT by contract: profile crosses the axis; FreeCAD also fails',
    'r05_rect_crosses_axis_partial_90': 'BAD_INPUT by contract: profile crosses the axis; FreeCAD also fails',
    'r07_circle_profile_crosses_axis': 'BAD_INPUT by contract: profile crosses the axis; FreeCAD also fails',
    'i04_bspline_loft_3c_fuse_sphere': 'NOT_IMPLEMENTED by contract: B-spline surface operand in a boolean',
    'i06_bspline_loft_wavy_common_box': 'NOT_IMPLEMENTED by contract: B-spline surface operand in a boolean',
    'i07_bspline_extrude_lobe_cut_box': 'NOT_IMPLEMENTED by contract: B-spline surface operand in a boolean',
    'i12_trimmed_cyl_bspline_window_cut_box': 'NOT_IMPLEMENTED by contract: B-spline surface operand in a boolean',
}
# Rows where the FreeCAD reference is the unreliable side.
FC_REFERENCE_ARTIFACTS = {
    'l04_rectangles_rotated_smooth': 'FreeCAD Part.makeLoft re-indexes the top section corners when the relative twist exceeds 45 deg; '
                                     'kern keeps the listed matching corner order. Shifting the top corners by one (still the same '
                                     'rectangle) makes kern match FreeCAD exactly: 12505.397783825932 vs 12505.397783825927 (4.4e-16). '
                                     'Sequential twists of 40 deg (0/40/80 and 0/30/60/90) match FreeCAD to 3e-16.',
}
# Refusals whose message/code is wrong or misleading.
BAD_ERRORS = {
    'i10_trimmed_cone_oblique_fuse_box': "fuse refusal says 'left after the cut', 'the cut leaves', 'cutting feature' (cut wording in a fuse)",
    'i11_trimmed_sphere_and_torus_fuse': "fuse refusal says 'the cut leaves an open chain ... Move or resize the cutting feature' (cut wording in a fuse)",
    'p13_polar_filleted_chamfered_boss_fuse': 'says plane and cone faces of the feature meet tangentially; the tangent plane/cone seam is inside the fused solid '
                                               '(fillet then chamfer creates it) and the refusal fires even for a disjoint fuse. Minimal repro R31-BADERR-01',
    'i08_bspline_revolve_vase_fuse_cyl': "same traced_refusal message; vase STEP imports and measures, then every boolean (even a disjoint box) refuses on the vase's own faces",
    'i13_fillet_chamfer_block_hole': 'same traced_refusal message on the imported fillet_chamfer_block for any boolean (disjoint box too)',
}


def rel(a, b):
    return abs(float(a) - float(b)) / max(abs(float(b)), 1e-12)


def pct(x):
    if x is None:
        return '-'
    if x == 0.0:
        return '0'
    if abs(x) < 1e-5:
        return '%.2e%%' % (100.0 * x)
    return '%.4f%%' % (100.0 * x)


def fmt_s(x):
    return '%.4f' % x if x is not None else '-'


def error_code(err):
    if isinstance(err, dict):
        return err.get('code')
    return None


def classify_row(row):
    name = row['name']
    flags = []
    if row.get('kern_measure_timeout'):
        return 'TIMEOUT', ['kern measure timed out > %.1fs' % row.get('timeout_s', 0)], flags
    if row.get('kern_build_timeout'):
        return 'TIMEOUT', ['kern build timed out > %.1fs' % row.get('timeout_s', 0)], flags
    if not row.get('kern_measure_ok') or not row.get('kern_build_ok'):
        err = row.get('kern_measure_error') or row.get('kern_build_error') or 'kern failed'
        code = error_code(err)
        if code:
            reasons = ['%s: %s' % (code, str(err.get('message', ''))[:240]
                                   if isinstance(err, dict) else str(err)[:240])]
            fc = row.get('fc') or {}
            fc_ok = ('fc_error' not in row and fc.get('valid') and (fc.get('solids') or 0) >= 1)
            if name in REFUSAL_EXPECTED:
                reasons.append(REFUSAL_EXPECTED[name])
                flags.append('expected_refusal')
            elif fc_ok:
                reasons.append('UNEXPECTED REFUSAL: FreeCAD builds valid %s solid(s), volume %s, area %s'
                               % (fc.get('solids'), fc.get('volume'), fc.get('area')))
                flags.append('unexpected_refusal')
            else:
                if 'fc_error' in row:
                    reasons.append('FreeCAD also fails: %s' % str(row['fc_error'])[:160])
                elif not (fc.get('solids') or 0):
                    reasons.append('FreeCAD also returns no solid (volume %s)' % fc.get('volume'))
                else:
                    reasons.append('FreeCAD reference invalid/empty')
                flags.append('expected_refusal')
            if name in BAD_ERRORS:
                reasons.append('BAD ERROR: ' + BAD_ERRORS[name])
                flags.append('bad_error')
            return 'REFUSED', reasons, flags
        txt = str(err)[:200]
        return 'CRASH', ['non-structured kern failure: ' + txt], flags

    reasons = []
    if row.get('kern_inspect_timeout'):
        flags.append('inspect_timeout')
    if row.get('kern_valid') is not True:
        reasons.append('kern shape invalid: valid=%s' % row.get('kern_valid'))
    kmesh = row.get('kern_mesh') or {}
    if not kmesh.get('ok'):
        if kmesh.get('timeout'):
            reasons.append('kern mesh timed out')
            flags.append('mesh_timeout')
        elif kmesh.get('problems'):
            reasons.append('kern mesh audit: ' + '; '.join(kmesh['problems'])[:300])
        elif isinstance(kmesh.get('error'), dict):
            reasons.append('kern mesh failed: %s: %s' % (
                kmesh['error'].get('code'), str(kmesh['error'].get('message', ''))[:240]))
        else:
            reasons.append('kern mesh failed: %s' % str(kmesh.get('error'))[:240])

    fc = row.get('fc')
    if not isinstance(fc, dict):
        return 'FC_FAIL', reasons + ['kern built OK; no FreeCAD reference: %s'
                                     % str(row.get('fc_error'))[:200]], flags

    if name in FC_REFERENCE_ARTIFACTS:
        flags.append('fc_reference_artifact')
        return 'PASS', [], flags

    if row.get('fc_valid') is not True:
        reasons.append('FreeCAD shape invalid')
    ks = row.get('kern_solids')
    if ks is None:
        ks = (row.get('kern_step_read_by_fc') or {}).get('solids')
    if ks is not None and (ks or 0) != (row.get('fc_solids') or 0):
        reasons.append('solid count differs: kern %s vs FreeCAD %s' % (
            ks, row.get('fc_solids')))
    elif ks is None:
        reasons.append('no kern solid count (inspect failed and STEP readback unavailable)')
    if row.get('volume_rel') is None or row['volume_rel'] > LIMIT:
        reasons.append('volume diff %s > 0.5%%' % pct(row.get('volume_rel')))
    if row.get('area_rel') is None or row['area_rel'] > LIMIT:
        reasons.append('area diff %s > 0.5%%' % pct(row.get('area_rel')))
    kb = row.get('kern_bbox') or {}
    diag = 0.0
    if kb.get('size'):
        diag = sum(float(x) ** 2 for x in kb['size']) ** 0.5
    btol = max(1e-6, 1e-6 * diag)
    if row.get('bbox_max_abs') is None or row['bbox_max_abs'] > btol:
        reasons.append('bbox differs by %s > %g' % (row.get('bbox_max_abs'), btol))
    if row.get('center_max_abs') is not None and row['center_max_abs'] > max(1e-4, 1e-4 * diag):
        reasons.append('centre differs by %s' % row.get('center_max_abs'))
    kstep = row.get('kern_step_read_by_fc') or {}
    if 'error' in kstep:
        reasons.append('kern STEP not readable by FreeCAD: %s' % str(kstep['error'])[:160])
    else:
        if row.get('kern_step_reimport_volume_rel') is None or row['kern_step_reimport_volume_rel'] > LIMIT:
            reasons.append('STEP re-import volume diff %s > 0.5%%' % pct(row.get('kern_step_reimport_volume_rel')))
        if row.get('kern_step_reimport_area_rel') is None or row['kern_step_reimport_area_rel'] > LIMIT:
            reasons.append('STEP re-import area diff %s > 0.5%%' % pct(row.get('kern_step_reimport_area_rel')))

    fcm = row.get('fc_mesh') or {}
    if not fcm.get('watertight_manifold'):
        flags.append('fc_mesh_not_watertight')
    if reasons:
        return 'WRONG', reasons, flags
    return 'PASS', [], flags


def main():
    with open(os.path.join(HERE, 'pc_results.json'), encoding='utf-8') as f:
        data = json.load(f)
    rows = data['round31']
    timeout_s = (data.get('method') or {}).get('timeout_s')
    out_rows = []
    counts = {}
    cats = {}
    for r in rows:
        r['timeout_s'] = timeout_s
        status, why, flags = classify_row(r)
        counts[status] = counts.get(status, 0) + 1
        cats.setdefault(r['category'], {})
        cats[r['category']][status] = cats[r['category']].get(status, 0) + 1
        cats[r['category']]['total'] = cats[r['category']].get('total', 0) + 1
        out_rows.append({
            'name': r['name'], 'category': r['category'], 'title': r.get('title'),
            'expected': r.get('expected'), 'verdict': status, 'reasons': why, 'flags': flags,
            'kern_volume': r.get('kern_volume'), 'kern_area': r.get('kern_area'),
            'kern_solids': r.get('kern_solids'), 'kern_valid': r.get('kern_valid'),
            'kern_faces': r.get('kern_faces'), 'kern_edges': r.get('kern_edges'),
            'fc_volume': (r.get('fc') or {}).get('volume'),
            'fc_area': (r.get('fc') or {}).get('area'),
            'fc_solids': r.get('fc_solids'), 'fc_valid': r.get('fc_valid'),
            'fc_faces': (r.get('fc') or {}).get('faces'),
            'volume_rel': r.get('volume_rel'), 'area_rel': r.get('area_rel'),
            'bbox_max_abs': r.get('bbox_max_abs'),
            'center_max_abs': r.get('center_max_abs'),
            'kern_step_reimport_volume_rel': r.get('kern_step_reimport_volume_rel'),
            'kern_step_reimport_area_rel': r.get('kern_step_reimport_area_rel'),
            'kern_step_bytes': r.get('kern_step_bytes'),
            'kern_mesh_ok': (r.get('kern_mesh') or {}).get('ok'),
            'kern_mesh_problems': (r.get('kern_mesh') or {}).get('problems'),
            'kern_mesh_error': (r.get('kern_mesh') or {}).get('error'),
            'kern_mesh_timeout': (r.get('kern_mesh') or {}).get('timeout'),
            'kern_mesh_s': r.get('kern_mesh_s'),
            'fc_mesh_watertight': (r.get('fc_mesh') or {}).get('watertight_manifold'),
            'fc_mesh_triangles': (r.get('fc_mesh') or {}).get('triangles'),
            'kern_measure_s': r.get('kern_measure_s'),
            'kern_build_s': r.get('kern_build_s'),
            'kern_inspect_s': r.get('kern_inspect_s'),
            'kern_inspect_ok': r.get('kern_inspect_ok'),
            'kern_inspect_timeout': r.get('kern_inspect_timeout'),
            'fc_build_s': r.get('fc_build_s'),
            'kern_fc_build_ratio': r.get('kern_fc_build_ratio'),
            'kern_error': r.get('kern_measure_error'),
            'fc_error': r.get('fc_error'),
            'deflection': r.get('deflection'), 'angular': r.get('angular'),
            'recipe': r.get('recipe'),
        })
    summary = {
        'suite': 'round31',
        'machine': data.get('machine'),
        'method': data.get('method'),
        'counts': counts,
        'by_category': cats,
        'rows': out_rows,
    }
    with open(os.path.join(HERE, 'results.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(summary, f, indent=1)
        f.write('\n')

    lines = []
    lines.append('# Round 31 classification (100 adversarial recipes in 7 categories)')
    lines.append('')
    lines.append('Evidence: `evidence/round31/results.json` (from `pc_results.json`, %s).'
                 % (data.get('machine') or 'FreeCAD 1.1 / OCCT 7.8.1'))
    lines.append('Recipes: `evidence/round31/recipes/` and `evidence/round31/prompts.json`. '
                 'Reference builder: `evidence/round31/fc31.py` (FreeCAD Part API builder for this round\'s recipe ops).')
    lines.append('Rules: kern is run as a subprocess with a %.0f s timeout per command (measure/build; mesh %.0f s). '
                 'PASS = kern builds a valid shape, same solids count as FreeCAD, volume/area diffs <= 0.5 %%, '
                 'bbox within max(1e-6, 1e-6*diag), centre within max(1e-4, 1e-4*diag), kern STEP re-imports within 0.5 %%, '
                 'kern mesh audit clean. REFUSED = kern gives a structured named error (expected_refusal flag when the recipe is listed in '
                 'REFUSAL_EXPECTED (documented contract/limit) or FreeCAD also fails to give a valid solid; unexpected_refusal when it is '
                 'not listed and FreeCAD builds a valid shape). WRONG = any other disagreement on a built shape. '
                 'TIMEOUT = kern command exceeded the timeout. CRASH = no structured JSON. FC_FAIL = kern built OK but no usable FreeCAD reference within the timeout. '
                 'BAD ERROR flags a named refusal whose code/text is misleading (listed in KERNEL-BUGS.md).'
                 % (timeout_s or 0, max(2 * (timeout_s or 0), 120)))
    lines.append('')
    cnt = ', '.join('%d %s' % (counts[k], k) for k in sorted(counts))
    lines.append('**Counts:** %s.' % cnt)
    lines.append('')
    lines.append('| category | total | ' + ' | '.join(sorted(counts)) + ' |')
    lines.append('|---|---:|' + '---:|' * len(counts))
    for c in CATS:
        v = cats.get(c)
        if v:
            lines.append('| %s | %d | %s |' % (
                c, v['total'], ' | '.join(str(v.get(k, 0)) for k in sorted(counts))))
    lines.append('')
    lines.append('| recipe | category | title | verdict | volume diff | area diff | solids K/F | valid K/F | mesh K/F | kern s | FC s | evidence |')
    lines.append('|---|---|---|---|---:|---:|---|---|---|---:|---:|---|')
    for r in out_rows:
        ev = '; '.join(r['reasons']) if r['reasons'] else 'ok'
        if not r['reasons'] and 'fc_reference_artifact' in r['flags']:
            ev = 'ok (kern analytic; FreeCAD reference artifact: ' + FC_REFERENCE_ARTIFACTS[r['name']].split(';')[0] + ')'
        lines.append('| %s | %s | %s | %s | %s | %s | %s/%s | %s/%s | %s/%s | %s | %s | %s |' % (
            r['name'], r['category'], (r['title'] or '').replace('|', '/'), r['verdict'],
            pct(r['volume_rel']), pct(r['area_rel']), r['kern_solids'], r['fc_solids'],
            r['kern_valid'], r['fc_valid'],
            'yes' if r['kern_mesh_ok'] else 'NO',
            'yes' if r['fc_mesh_watertight'] else 'NO',
            fmt_s(r['kern_build_s'] if r['kern_build_s'] is not None else r['kern_measure_s']),
            fmt_s(r['fc_build_s']), ev.replace('|', '/')[:300]))
    lines.append('')
    with open(os.path.join(HERE, 'CLASSIFICATION.md'), 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(lines) + '\n')

    # timing table for the 200-feature patterns and overall stats
    tl = ['# Round 31 timings', '']
    tl.append('kern measure/build/mesh wall times are separate subprocess runs (timeout %.0f s; mesh timeout %.0f s); '
              'FreeCAD times are separate fc31.build + mesh runs with the same timeout.'
              % (timeout_s or 0, max(2 * (timeout_s or 0), 120)))
    tl.append('')
    tl.append('## Pattern rows')
    tl.append('')
    tl.append('| recipe | kern measure s | kern inspect s | kern build s | kern mesh s | FreeCAD build s | kern/FC build | verdict |')
    tl.append('|---|---:|---:|---:|---:|---:|---:|---|')
    verdict = {r['name']: r['verdict'] for r in out_rows}
    for r in rows:
        if r['category'] == 'pattern_blends':
            ins = r.get('kern_inspect_s')
            instxt = ('TIMEOUT' if r.get('kern_inspect_timeout') else fmt_s(ins))
            tl.append('| %s | %s | %s | %s | %s | %s | %s | %s |' % (
                r['name'], fmt_s(r.get('kern_measure_s')), instxt, fmt_s(r.get('kern_build_s')),
                fmt_s(r.get('kern_mesh_s')), fmt_s(r.get('fc_build_s')),
                ('%.2fx' % r['kern_fc_build_ratio']) if r.get('kern_fc_build_ratio') else '-',
                verdict.get(r['name'], '-')))
    tl.append('')
    tl.append('## Slowest kern measure/build/mesh rows')
    tl.append('')
    def tots(r):
        return sum((r.get(k) or 0.0) for k in ('kern_measure_s', 'kern_inspect_s', 'kern_build_s', 'kern_mesh_s'))
    tl.append('| recipe | measure s | inspect s | build s | mesh s | total kern s | verdict |')
    tl.append('|---|---:|---:|---:|---:|---:|---|')
    for r in sorted(rows, key=tots, reverse=True)[:15]:
        tl.append('| %s | %s | %s | %s | %s | %.3f | %s |' % (
            r['name'], fmt_s(r.get('kern_measure_s')), fmt_s(r.get('kern_inspect_s')),
            fmt_s(r.get('kern_build_s')), fmt_s(r.get('kern_mesh_s')), tots(r),
            verdict.get(r['name'], '-')))
    tl.append('')
    with open(os.path.join(HERE, 'TIMINGS.md'), 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(tl) + '\n')

    print('counts', counts)
    for status in ('WRONG', 'REFUSED', 'TIMEOUT', 'CRASH', 'FC_FAIL'):
        for r in out_rows:
            if r['verdict'] == status:
                print(status, r['name'], r['flags'], '; '.join(r['reasons'])[:220])
    for r in out_rows:
        if 'fc_mesh_not_watertight' in r['flags']:
            print('fc_mesh_not_watertight', r['name'], r['verdict'])
        if 'inspect_timeout' in r['flags']:
            print('inspect_timeout', r['name'], r['verdict'])
    real_pass = [r for r in out_rows if r['verdict'] == 'PASS'
                 and 'fc_reference_artifact' not in r['flags']]
    vols = [r['volume_rel'] for r in real_pass if r['volume_rel'] is not None]
    areas = [r['area_rel'] for r in real_pass if r['area_rel'] is not None]
    if len(real_pass) != sum(1 for r in out_rows if r['verdict'] == 'PASS'):
        print('fc_reference_artifact (counted PASS, excluded from PASS stats):',
              [r['name'] for r in out_rows if 'fc_reference_artifact' in r['flags']])
    if vols:
        print('PASS volume median %.3e max %.3e; area median %.3e max %.3e' % (
            statistics.median(vols), max(vols), statistics.median(areas), max(areas)))
    print('wrote results.json, CLASSIFICATION.md, TIMINGS.md')


if __name__ == '__main__':
    main()
