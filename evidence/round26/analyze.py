"""Classify and summarize the round-26 parameter sweep.

Reads params.json + raw/roundN.jsonl (written by run_params.py).
Writes results.json, RESULTS.md, CLASSIFICATION.md.
Run: python evidence/round26/analyze.py
"""
import collections
import json
import math
import os
import statistics

HERE = os.path.dirname(os.path.abspath(__file__))
LIMIT = 0.005  # 0.5 % relative volume or area difference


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


def fin(x):
    return isinstance(x, (int, float)) and math.isfinite(float(x))


def err_code_msg(err):
    if isinstance(err, dict):
        code = err.get('code')
        msg = err.get('message')
        if msg is None:
            msg = json.dumps(err, ensure_ascii=False)
        return code, str(msg)
    return None, str(err)


def classify(row):
    kstatus = row.get('kern_status')
    fc_ok = bool(row.get('fc_ok'))
    fc = row.get('fc') or {}
    if kstatus == 'ok' and fc_ok:
        kv, ka = row.get('kern_volume'), row.get('kern_area')
        fv, fa = fc.get('volume'), fc.get('area')
        fc_valid = fc.get('valid') is not False
        if not all(fin(x) for x in (kv, ka, fv, fa)):
            return ('WRONG' if fc_valid else 'FC_REF_INVALID'), ['non-finite volume/area'], None, None
        if kv <= 0 or ka <= 0 or fv <= 0 or fa <= 0:
            return ('WRONG' if fc_valid else 'FC_REF_INVALID'), ['non-positive volume/area'], None, None
        vr, ar = rel(kv, fv), rel(ka, fa)
        why = []
        if vr > LIMIT:
            why.append('volume diff %s > 0.5%%' % pct(vr))
        if ar > LIMIT:
            why.append('area diff %s > 0.5%%' % pct(ar))
        if not fc_valid:
            why.append('FreeCAD reference shape is invalid (BRepCheck); differences vs kern are not a kern verdict')
            return 'FC_REF_INVALID', why, vr, ar
        if why:
            return 'WRONG', why, vr, ar
        return 'PASS', [], vr, ar
    if kstatus == 'ok' and not fc_ok:
        return 'KERN_OK_FC_FAIL', ['FreeCAD build failed'], None, None
    if kstatus == 'timeout':
        return 'TIMEOUT', ['kern measure timeout'], None, None
    if kstatus == 'crash':
        return 'CRASH', ['kern measure crash/no structured refusal'], None, None
    if kstatus == 'refused':
        if fc_ok:
            fv = fc.get('volume')
            if fc.get('valid') and fin(fv) and fv > 0:
                return 'REFUSED_FC_VALID', ['kern refused; FreeCAD built a valid solid'], None, None
            return 'REFUSED_FC_INVALID', ['kern refused; FreeCAD shape invalid/empty'], None, None
        return 'REFUSED_BOTH_FAIL', ['kern refused; FreeCAD also failed'], None, None
    return 'UNKNOWN', ['unexpected status combination'], None, None


def norm_sig(row):
    code, msg = err_code_msg(row.get('kern_error'))
    # Keep conjunctive causes as one signature, but fold the leading quoted op id
    # so the same cause on 'slot1' and 'slot2' stays together.
    import re
    sig = re.sub(r"the '[^']+' \(([^)]+)\)", r"the <op> (\1)", msg)
    sig = re.sub(r"'[^']+' \(([^)]+)\)", r"<op> (\1)", sig)
    return code or row.get('kern_status'), sig


def main():
    spec = json.load(open(os.path.join(HERE, 'params.json'), encoding='utf-8'))
    parts = spec['parts']
    rows = []
    for rnd in range(21, 26):
        p = os.path.join(HERE, 'raw', 'round%d.jsonl' % rnd)
        if not os.path.exists(p):
            raise SystemExit('missing %s' % p)
        for line in open(p, encoding='utf-8'):
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    by_key = {r['key']: r for r in rows}
    missing = []
    for part in parts:
        for param in part['params']:
            for vi in range(len(param['values'])):
                k = '%s|%s|%d' % (part['name'], param['name'], vi)
                if k not in by_key:
                    missing.append(k)
    if missing:
        raise SystemExit('missing rows: %d (%s...)' % (len(missing), missing[:3]))
    if len(rows) != 1200:
        raise SystemExit('expected 1200 rows, got %d' % len(rows))
    out_rows = []
    counts = collections.Counter()
    per_round = collections.defaultdict(collections.Counter)
    per_part = collections.defaultdict(collections.Counter)
    per_param = collections.defaultdict(collections.Counter)
    causes = collections.defaultdict(list)
    analytic = {}
    ap = os.path.join(HERE, 'analytic_checks.json')
    if os.path.exists(ap):
        analytic = json.load(open(ap, encoding='utf-8'))
    for r in rows:
        status, why, vr, ar = classify(r)
        if (status == 'FC_REF_INVALID' and r['name'] == 'w22_blend_stepped_shaft_fillet_chamfer'
                and r['param'] == 'chamfer_d' and r['value'] == 8):
            ex = (analytic.get('shaft') or {}).get('8') or {}
            exv = ex.get('exact_volume')
            if exv and r.get('kern_volume'):
                drel = abs(r['kern_volume'] - exv) / exv
                status = 'WRONG_ANALYTIC'
                why = [
                    'chamfer distance 8 > upper radius 6: kern builds a funnel with a flat top of '
                    'radius 2 at z=50 (cone slope 5/8) instead of the 45-degree chamfer, whose plane '
                    'r + z = 48 reaches the axis at z=48 and removes the whole top face',
                    'closed-form remaining volume %.6f vs kern %.6f (%+.3f%% high); minimal '
                    'repros min_chamfer_distance_exceeds_radius_cyl_r6_d7/d8/d9.json' % (
                        exv, r['kern_volume'], 100.0 * drel),
                    'FreeCAD reference is itself invalid (BRepCheck): volume %.6f, valid=%s' % (
                        (r.get('fc') or {}).get('volume') or 0, (r.get('fc') or {}).get('valid')),
                ]
                vr = ar = None
        code, msg = (None, None)
        if r.get('kern_status') != 'ok':
            code, msg = err_code_msg(r.get('kern_error'))
        o = {
            'round': r['round'], 'name': r['name'], 'param': r['param'],
            'value': r['value'], 'value_idx': r['value_idx'], 'nominal': r['nominal'],
            'status': status, 'reasons': why,
            'kern_status': r.get('kern_status'), 'kern_ok': r.get('kern_ok'),
            'kern_volume': r.get('kern_volume'), 'kern_area': r.get('kern_area'),
            'kern_bbox': r.get('kern_bbox'), 'kern_seconds': r.get('kern_seconds'),
            'kern_error_code': code, 'kern_error_message': msg,
            'fc_ok': r.get('fc_ok'), 'fc_volume': (r.get('fc') or {}).get('volume'),
            'fc_area': (r.get('fc') or {}).get('area'),
            'fc_valid': (r.get('fc') or {}).get('valid'),
            'fc_solids': (r.get('fc') or {}).get('solids'),
            'fc_error': r.get('fc_error'), 'fc_seconds': r.get('fc_seconds'),
            'volume_rel': vr, 'area_rel': ar,
            'analytic_volume': ((analytic.get('shaft') or {}).get('8') or {}).get('exact_volume') if status == 'WRONG_ANALYTIC' else None,
            'reused': r.get('reused'), 'recipe_sha256': r.get('recipe_sha256'),
        }
        out_rows.append(o)
        counts[status] += 1
        per_round[r['round']][status] += 1
        per_part[r['name']][status] += 1
        per_param[(r['name'], r['param'])][status] += 1
        if status not in ('PASS', 'REFUSED_BOTH_FAIL', 'REFUSED_FC_INVALID'):
            if status.startswith('REFUSED'):
                sig = ('REFUSED',) + norm_sig(r)
            elif status in ('WRONG', 'WRONG_ANALYTIC', 'KERN_OK_FC_FAIL', 'FC_REF_INVALID'):
                sig = (status, r['name'])
            else:
                sig = (status,) + norm_sig(r)
            causes[sig].append(o)
    summary = {
        'suite': 'round26',
        'description': '25 parts x 6 parameters x 8 values = 1200 builds; kern measure vs FreeCAD 1.1/OCCT 7.8.1 reference',
        'limit_rel': LIMIT,
        'counts': dict(counts),
        'by_round': {str(k): dict(v) for k, v in sorted(per_round.items())},
        'by_part': {k: dict(v) for k, v in sorted(per_part.items())},
        'rows': out_rows,
    }
    with open(os.path.join(HERE, 'results.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(summary, f, indent=1)
        f.write('\n')

    passed = [o for o in out_rows if o['status'] == 'PASS']
    wrong = [o for o in out_rows if o['status'] == 'WRONG']
    wrong_an = [o for o in out_rows if o['status'] == 'WRONG_ANALYTIC']
    wrong_all = wrong + wrong_an
    lines = []
    lines.append('# Round 26: parametric robustness sweep (25 parts x 6 parameters x 8 values = 1200 builds)')
    lines.append('')
    lines.append('Reference: FreeCAD 1.1 / OCCT 7.8.1 via `evidence/round25/fc25.py`; kern `measure --json`; per-variant timeout 30 s.')
    lines.append('Same recipe is sent to both; a nominal value repeats once per parameter and is measured once (reused flag in raw rows).')
    lines.append('PASS = kern and FreeCAD both report volume/area within 0.5 % of each other.  WRONG = both built and volume/area differ by more than 0.5 %, or a quantity is zero/non-finite.')
    lines.append('')
    lines.append('## Counts')
    lines.append('')
    lines.append('| status | count | share |')
    lines.append('|---|---:|---:|')
    for k in sorted(counts, key=lambda x: (-counts[x], x)):
        lines.append('| %s | %d | %.2f%% |' % (k, counts[k], 100.0 * counts[k] / len(out_rows)))
    lines.append('')
    lines.append('## By round')
    lines.append('')
    lines.append('| round | rows | PASS | WRONG | WRONG_ANALYTIC | FC_REF_INVALID | CRASH | TIMEOUT | REFUSED_FC_VALID | REFUSED_FC_INVALID | REFUSED_BOTH_FAIL | KERN_OK_FC_FAIL |')
    lines.append('|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|')
    for rnd in range(21, 26):
        c = per_round[rnd]
        lines.append('| %d | %d | %d | %d | %d | %d | %d | %d | %d | %d | %d | %d |' % (
            rnd, sum(c.values()), c['PASS'], c['WRONG'], c['WRONG_ANALYTIC'], c['FC_REF_INVALID'], c['CRASH'], c['TIMEOUT'],
            c['REFUSED_FC_VALID'], c['REFUSED_FC_INVALID'], c['REFUSED_BOTH_FAIL'], c['KERN_OK_FC_FAIL']))
    lines.append('')
    if passed:
        vrs = [o['volume_rel'] for o in passed]
        ars = [o['area_rel'] for o in passed]
        lines.append('Among %d PASS rows: volume rel median %.3e, max %.3e; area rel median %.3e, max %.3e; '
                     'FreeCAD valid %d/%d; FreeCAD solids == 1 for %d/%d.' % (
                         len(passed), statistics.median(vrs), max(vrs), statistics.median(ars), max(ars),
                         sum(1 for o in passed if o['fc_valid']), len(passed),
                         sum(1 for o in passed if o['fc_solids'] == 1), len(passed)))
        lines.append('')
    lines.append('## WRONG results (first priority)')
    lines.append('')
    if not wrong_all:
        lines.append('None: no variant produced a volume or area disagreement above 0.5 %.')
    else:
        lines.append('| part | parameter | value | status | kern vol | reference vol | vol diff | kern area | reference area | area diff | reference solids/valid |')
        lines.append('|---|---|---:|---|---:|---:|---:|---:|---:|---:|---|')
        for o in sorted(wrong_all, key=lambda x: -max(x.get('volume_rel') or 0, x.get('area_rel') or 0)):
            if o['status'] == 'WRONG_ANALYTIC':
                exv = o.get('analytic_volume') or 0
                lines.append('| %s | %s | %s | WRONG_ANALYTIC | %.6g | %.6g (closed form) | %s | %.6g | n/a | n/a | FC invalid (BRepCheck) |' % (
                    o['name'], o['param'], o['value'], o['kern_volume'] or 0, exv,
                    pct(abs((o['kern_volume'] or 0) - exv) / exv) if exv else '-', o['kern_area'] or 0))
            else:
                lines.append('| %s | %s | %s | WRONG | %.6g | %.6g | %s | %.6g | %.6g | %s | %s/%s |' % (
                    o['name'], o['param'], o['value'], o['kern_volume'] or 0, o['fc_volume'] or 0,
                    pct(o['volume_rel']), o['kern_area'] or 0, o['fc_area'] or 0, pct(o['area_rel']),
                    o['fc_solids'], o['fc_valid']))
        for o in wrong_an:
            for w in o['reasons']:
                lines.append('- %s / %s = %s: %s' % (o['name'], o['param'], o['value'], w))
    lines.append('')
    fc_bad = [o for o in out_rows if o['status'] == 'FC_REF_INVALID']
    lines.append('## FreeCAD reference invalid (kern built; FreeCAD BRepCheck failed, so not a WRONG verdict)')
    lines.append('')
    if not fc_bad:
        lines.append('None.')
    else:
        lines.append('| part | parameter | value | kern vol | FC vol | vol diff | kern area | FC area | area diff | FC solids | FC error |')
        lines.append('|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|')
        for o in sorted(fc_bad, key=lambda x: x['name']):
            lines.append('| %s | %s | %s | %.6g | %.6g | %s | %.6g | %.6g | %s | %s | %s |' % (
                o['name'], o['param'], o['value'], o['kern_volume'] or 0, o['fc_volume'] or 0,
                pct(o['volume_rel']), o['kern_area'] or 0, o['fc_area'] or 0, pct(o['area_rel']),
                o['fc_solids'], str(o.get('fc_error') or '').replace('|', '/')[:80]))
    lines.append('')
    lines.append('## Crashes, timeouts and FC-only failures')
    lines.append('')
    lines.append('| part | parameter | value | status | detail |')
    lines.append('|---|---|---:|---|---|')
    for o in out_rows:
        if o['status'] in ('CRASH', 'TIMEOUT', 'KERN_OK_FC_FAIL'):
            detail = o.get('kern_error_message') or o.get('fc_error') or '; '.join(o['reasons'])
            lines.append('| %s | %s | %s | %s | %s |' % (o['name'], o['param'], o['value'], o['status'], str(detail).replace('|', '/')[:220]))
    lines.append('')
    lines.append('## Failure causes (grouped)')
    lines.append('')
    lines.append('| cause | count | kern code | FC valid-built / invalid-or-fail | example variants |')
    lines.append('|---|---:|---|---|---|')
    for sig, items in sorted(causes.items(), key=lambda kv: (-len(kv[1]), str(kv[0]))):
        code = sig[1] if len(sig) > 1 else None
        msg = sig[2] if len(sig) > 2 else (sig[0] if len(sig) == 1 else '')
        fcv = sum(1 for o in items if o['status'] == 'REFUSED_FC_VALID')
        fci = len(items) - fcv
        ex = ', '.join('%s/%s=%s' % (o['name'].replace('w2', ''), o['param'], o['value']) for o in items[:3])
        label = '%s %s' % (sig[0], msg)
        lines.append('| %s | %d | %s | %d / %d | %s |' % (label.replace('|', '/')[:320], len(items), code or '-', fcv, fci, ex))
    lines.append('')
    lines.append('## Per-part matrix (PASS / total, then non-PASS statuses by parameter)')
    lines.append('')
    lines.append('| part | PASS/total | non-PASS parameters (status count) |')
    lines.append('|---|---:|---|')
    for part in parts:
        name = part['name']
        c = per_part[name]
        bad = []
        for param in part['params']:
            pc = per_param[(name, param['name'])]
            if pc.get('PASS', 0) != 8:
                desc = ', '.join('%s=%d' % (k, v) for k, v in sorted(pc.items()) if k != 'PASS')
                bad.append('%s(%s)' % (param['name'], desc))
        lines.append('| %s | %d/48 | %s |' % (name, c.get('PASS', 0), '; '.join(bad) if bad else '-'))
    with open(os.path.join(HERE, 'CLASSIFICATION.md'), 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(lines) + '\n')

    lines2 = []
    lines2.append('# Round 26 results (25 parts x 6 parameters x 8 values = 1200 builds)')
    lines2.append('')
    lines2.append('Counts: ' + ', '.join('%s %d' % (k, counts[k]) for k in sorted(counts, key=lambda x: (-counts[x], x))))
    lines2.append('')
    lines2.append('See `CLASSIFICATION.md` for the full tables, grouped causes and per-part matrix; raw rows are in `raw/roundN.jsonl`; parameter specs in `params.json`; runner `run_params.py`; analysis `analyze.py`.')
    lines2.append('')
    lines2.append('## WRONG results')
    lines2.append('')
    if not wrong_all:
        lines2.append('None (0 variants with volume/area diff > 0.5 %).')
    else:
        for o in sorted(wrong, key=lambda x: -max(x.get('volume_rel') or 0, x.get('area_rel') or 0)):
            lines2.append('- %s / %s = %s: vol %s (kern %.6g vs FC %.6g), area %s (kern %.6g vs FC %.6g)' % (
                o['name'], o['param'], o['value'], pct(o['volume_rel']), o['kern_volume'] or 0, o['fc_volume'] or 0,
                pct(o['area_rel']), o['kern_area'] or 0, o['fc_area'] or 0))
        for o in wrong_an:
            exv = o.get('analytic_volume') or 0
            lines2.append('- **WRONG_ANALYTIC** %s / %s = %s: kern %.6f vs closed-form %.6f (%+.3f%% high); '
                          'minimal cylinder probes R=6 H=10 chamfer d=7/8/9: +15.74%% / +46.30%% / +108.33%% '
                          '(`analytic_checks.json`, repros `min_chamfer_distance_exceeds_radius_cyl_r6_d*.json`); '
                          'FreeCAD reference shape is invalid (BRepCheck), so the closed form is the reference. %s' % (
                              o['name'], o['param'], o['value'], o['kern_volume'] or 0, exv,
                              100.0 * ((o['kern_volume'] or 0) - exv) / exv if exv else 0,
                              ' '.join(o['reasons'][:1])))
            for w in o['reasons']:
                lines2.append('  - ' + w)
    lines2.append('')
    fc_bad = [o for o in out_rows if o['status'] == 'FC_REF_INVALID']
    lines2.append('## FreeCAD reference invalid (not WRONG: FreeCAD shape failed BRepCheck)')
    lines2.append('')
    if not fc_bad:
        lines2.append('None.')
    else:
        for o in fc_bad:
            lines2.append('- %s / %s = %s: kern vol %.6g area %.6g valid; FreeCAD vol %.6g area %.6g valid=%s solids=%s (vol diff %s, area diff %s)' % (
                o['name'], o['param'], o['value'], o['kern_volume'] or 0, o['kern_area'] or 0,
                o['fc_volume'] or 0, o['fc_area'] or 0, o['fc_valid'], o['fc_solids'],
                pct(o['volume_rel']), pct(o['area_rel'])))
    lines2.append('')
    lines2.append('## Failure groups')
    lines2.append('')
    for sig, items in sorted(causes.items(), key=lambda kv: (-len(kv[1]), str(kv[0]))):
        code = sig[1] if len(sig) > 1 else None
        msg = sig[2] if len(sig) > 2 else (sig[0] if len(sig) == 1 else '')
        fcv = sum(1 for o in items if o['status'] == 'REFUSED_FC_VALID')
        lines2.append('- %d x `%s` %s (kern %s; FC valid-built %d/%d): %s' % (
            len(items), code or sig[0], msg.replace('|', '/')[:400], sig[0], fcv, len(items),
            ', '.join('%s/%s=%s' % (o['name'], o['param'], o['value']) for o in items[:6])))
    with open(os.path.join(HERE, 'RESULTS.md'), 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(lines2) + '\n')
    print('counts', dict(counts))
    print('wrong', len(wrong), 'wrong_analytic', len(wrong_an), 'causes', len(causes))
    for o in sorted(wrong, key=lambda x: -max(x.get('volume_rel') or 0, x.get('area_rel') or 0)):
        print(' WRONG', o['name'], o['param'], o['value'], o['volume_rel'], o['area_rel'])
    for o in wrong_an:
        print(' WRONG_ANALYTIC', o['name'], o['param'], o['value'], o['analytic_volume'], o['kern_volume'])
    for sig, items in sorted(causes.items(), key=lambda kv: (-len(kv[1]), str(kv[0]))):
        print(' CAUSE', len(items), sig, 'ex', items[0]['name'], items[0]['param'], items[0]['value'])


if __name__ == '__main__':
    main()
