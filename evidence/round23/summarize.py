"""Turn the round-23 PC comparison JSON into evidence tables.

Reads:  evidence/round23/pc_results.json (written by run_pc.py on the PC)
Writes: evidence/round23/results.json
        evidence/round23/CLASSIFICATION.md
Run: python evidence/round23/summarize.py
"""
import json
import os
import statistics

HERE = os.path.dirname(os.path.abspath(__file__))
LIMIT = 0.005  # 0.5 %
CATEGORIES = ['enclosure', 'stand', 'cable', 'hinge', 'pulley_knob',
              'bearing', 'bin', 'pegboard', 'planter', 'household']


def rel(a, b):
    return abs(float(a) - float(b)) / max(abs(float(b)), 1e-12)


def pct(x):
    if x is None:
        return '-'
    if x == 0.0:
        return '0'
    if x < 1e-5:
        return '%.2e%%' % (100.0 * x)
    return '%.4f%%' % (100.0 * x)


def fmt_s(x):
    return '%.4f' % x if x is not None else '-'


def classify_row(row):
    if not row.get('kern_measure_ok') or not row.get('kern_build_ok'):
        err = row.get('kern_error') or 'kern build/measure failed'
        return 'REFUSED', [str(err)[:240]]
    if 'fc_error' in row:
        return 'WRONG', ['FreeCAD build failed: %s' % row['fc_error'][:200]]
    reasons = []
    if not row.get('fc_valid') or row.get('fc_solids') != 1:
        reasons.append('FreeCAD shape invalid: valid=%s solids=%s' % (row.get('fc_valid'), row.get('fc_solids')))
    kern_mesh = row.get('kern_mesh') or {}
    if not kern_mesh.get('ok'):
        if kern_mesh.get('problems'):
            reasons.append('kern mesh audit: ' + '; '.join(kern_mesh['problems']))
        elif isinstance(kern_mesh.get('error'), dict):
            reasons.append('kern mesh refused: %s' % str(kern_mesh['error'].get('message', ''))[:200])
        else:
            reasons.append('kern mesh failed: %s' % str(kern_mesh.get('error'))[:200])
    if not (row.get('fc_mesh') or {}).get('watertight_manifold'):
        reasons.append('FreeCAD mesh not watertight/manifold')
    if row.get('volume_rel') is None or row['volume_rel'] > LIMIT:
        reasons.append('volume diff %s > 0.5%%' % pct(row.get('volume_rel')))
    if row.get('area_rel') is None or row['area_rel'] > LIMIT:
        reasons.append('area diff %s > 0.5%%' % pct(row.get('area_rel')))
    kstep = row.get('kern_step_read_by_fc') or {}
    if 'error' in kstep:
        reasons.append('kern STEP not readable by FreeCAD: %s' % str(kstep['error'])[:160])
    else:
        if row.get('kern_step_reimport_volume_rel') is None or row['kern_step_reimport_volume_rel'] > LIMIT:
            reasons.append('STEP re-import volume diff %s > 0.5%%' % pct(row.get('kern_step_reimport_volume_rel')))
        if row.get('kern_step_reimport_area_rel') is None or row['kern_step_reimport_area_rel'] > LIMIT:
            reasons.append('STEP re-import area diff %s > 0.5%%' % pct(row.get('kern_step_reimport_area_rel')))
    if reasons:
        return 'WRONG', reasons
    return 'PASS', []


def main():
    with open(os.path.join(HERE, 'pc_results.json'), encoding='utf-8') as f:
        data = json.load(f)
    rows = data['round23']
    out_rows = []
    counts = {'PASS': 0, 'REFUSED': 0, 'WRONG': 0}
    cats = {}
    for r in rows:
        status, why = classify_row(r)
        counts[status] += 1
        cats.setdefault(r['category'], {'PASS': 0, 'REFUSED': 0, 'WRONG': 0, 'total': 0})
        cats[r['category']][status] += 1
        cats[r['category']]['total'] += 1
        out_rows.append({
            'name': r['name'], 'category': r['category'], 'title': r.get('title'),
            'verdict': status, 'reasons': why,
            'kern_volume': r.get('kern_volume'), 'kern_area': r.get('kern_area'),
            'fc_volume': (r.get('fc') or {}).get('volume'), 'fc_area': (r.get('fc') or {}).get('area'),
            'volume_rel': r.get('volume_rel'), 'area_rel': r.get('area_rel'),
            'bbox_max_abs': r.get('bbox_max_abs'),
            'kern_step_reimport_volume_rel': r.get('kern_step_reimport_volume_rel'),
            'kern_step_reimport_area_rel': r.get('kern_step_reimport_area_rel'),
            'kern_step_bytes': r.get('kern_step_bytes'),
            'kern_build_s': r.get('kern_build_s'), 'fc_build_s': r.get('fc_build_s'),
            'kern_mesh_ok': (r.get('kern_mesh') or {}).get('ok'),
            'kern_mesh_problems': (r.get('kern_mesh') or {}).get('problems'),
            'fc_mesh_watertight': (r.get('fc_mesh') or {}).get('watertight_manifold'),
            'fc_valid': r.get('fc_valid'), 'fc_solids': r.get('fc_solids'),
            'fc_error': r.get('fc_error'), 'kern_error': r.get('kern_error'),
        })
    summary = {
        'suite': 'round23',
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
    lines.append('# Round 23 classification (60 beginner hobbyist 3D-print recipes)')
    lines.append('')
    lines.append('Evidence: `evidence/round23/results.json` (from `pc_results.json`, PC Ryzen 5 2600, FreeCAD 1.1.4 / OCCT 7.8.1).')
    lines.append('Reference builder: `evidence/round23/fc23.py` (reuses the round-22 FreeCAD Part API builder).')
    lines.append('Rules: PASS = kern builds+measures, FreeCAD reference builds a valid single solid, both meshes watertight, volume/area diffs <= 0.5 %, kern STEP re-imports in FreeCAD within 0.5 % volume/area. Named refusal = kernel rejects the recipe. WRONG = any other disagreement.')
    lines.append('')
    lines.append('**Counts:** %d PASS, %d named refusal, %d WRONG.' % (counts['PASS'], counts['REFUSED'], counts['WRONG']))
    lines.append('')
    lines.append('| category | total | PASS | REFUSED | WRONG |')
    lines.append('|---|---:|---:|---:|---:|')
    for c in CATEGORIES:
        v = cats.get(c)
        if v:
            lines.append('| %s | %d | %d | %d | %d |' % (c, v['total'], v['PASS'], v['REFUSED'], v['WRONG']))
    lines.append('')
    lines.append('| recipe | category | title | verdict | volume diff | area diff | STEP re-import vol | mesh kern/FC | FC valid solid | kern s | FC s | evidence |')
    lines.append('|---|---|---|---|---:|---:|---:|---|---|---:|---:|---|')
    for r in rows:
        status, why = classify_row(r)
        kstep = r.get('kern_step_read_by_fc') or {}
        step_txt = pct(r.get('kern_step_reimport_volume_rel')) if 'volume' in kstep else ('err' if 'error' in kstep else '-')
        ev = '; '.join(why) if why else 'ok'
        lines.append('| %s | %s | %s | %s | %s | %s | %s | %s / %s | %s | %s | %s | %s |' % (
            r['name'], r['category'], (r.get('title') or '').replace('|', '/'),
            status, pct(r.get('volume_rel')), pct(r.get('area_rel')), step_txt,
            'yes' if (r.get('kern_mesh') or {}).get('ok') else 'NO',
            'yes' if (r.get('fc_mesh') or {}).get('watertight_manifold') else 'NO',
            'yes' if r.get('time_valid_solid') else 'NO',
            fmt_s(r.get('kern_build_s')), fmt_s(r.get('fc_build_s')), ev))
    with open(os.path.join(HERE, 'CLASSIFICATION.md'), 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(lines) + '\n')
    print('counts', counts)
    for status in ('WRONG', 'REFUSED'):
        for r in rows:
            s, why = classify_row(r)
            if s == status:
                print(status, r['name'], why)
    vols = [r['volume_rel'] for r in rows if r.get('volume_rel') is not None]
    areas = [r['area_rel'] for r in rows if r.get('area_rel') is not None]
    if vols:
        print('volume median %.3e max %.3e' % (statistics.median(vols), max(vols)))
        print('area   median %.3e max %.3e' % (statistics.median(areas), max(areas)))
        mx = max(rows, key=lambda r: r.get('volume_rel') or 0)
        print('worst vol', mx['name'], mx['volume_rel'])
        mx = max(rows, key=lambda r: r.get('area_rel') or 0)
        print('worst area', mx['name'], mx['area_rel'])
    print('wrote results.json and CLASSIFICATION.md')


if __name__ == '__main__':
    main()
