"""Run round-31 adversarial recipes under FreeCAD's bundled Python.

For every recipe:
  * kern measure (timeout --timeout seconds, default 60) + kern inspect
  * kern build RECIPE -o step --json (same timeout)
  * kern mesh --out stl --json with the recipe's mesh deflection (default 0.05)
    and strict ASCII STL audit through tools/mesh_audit.py
  * FreeCAD reference built by evidence/round31/fc31.py (fc22.py unchanged)
  * FreeCAD mesh watertightness with the same deflection
  * kern STEP read back in FreeCAD (or kern reader if > 2 MB)
  * volume/area/bbox/centre/solids comparison
Writes evidence/round31/pc_results.json.  Partial rows are written after each
recipe to pc_results.json.partial so a long or hanging row cannot lose work.
"""
import json
import os
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, 'evidence', 'parts20'))
sys.path.insert(0, os.path.join(ROOT, 'tools'))

import FreeCAD
import Part
import fc_common
import mesh_audit

MACHINE = 'laptop (13th Gen Intel Core i7-13620H, 16 threads; FreeCAD 1.1 / OCCT 7.8.1)'
LARGE_STEP_BYTES = 2_000_000
DEFAULT_DEFLECTION = 0.05
KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
if not os.path.exists(KERN):
    KERN = os.path.join(ROOT, 'target', 'release', 'kern')

FC31 = {}
_fc31_path = os.path.join(HERE, 'fc31.py')
FC31['__file__'] = _fc31_path
exec(compile(open(_fc31_path, encoding='utf-8').read(), _fc31_path, 'exec'), FC31)


def rel(a, b):
    return abs(float(a) - float(b)) / max(abs(float(b)), 1e-12)


def parse_json_line(text):
    for line in reversed((text or '').splitlines()):
        line = line.strip()
        if line.startswith('{'):
            try:
                return json.loads(line)
            except ValueError:
                pass
    return None


def run_kern(args, timeout):
    t0 = time.perf_counter()
    try:
        cp = subprocess.run([KERN] + args, cwd=ROOT, capture_output=True, text=True,
                            encoding='utf-8', errors='replace', timeout=timeout)
        return {'rc': cp.returncode, 'stdout': cp.stdout, 'stderr': cp.stderr,
                'seconds': time.perf_counter() - t0, 'timeout': False}
    except subprocess.TimeoutExpired as e:
        out = e.stdout if isinstance(e.stdout, str) else (e.stdout or b'').decode('utf-8', 'replace')
        err = e.stderr if isinstance(e.stderr, str) else (e.stderr or b'').decode('utf-8', 'replace')
        return {'rc': None, 'stdout': out, 'stderr': err,
                'seconds': time.perf_counter() - t0, 'timeout': True}


def error_of(resp, parsed):
    if isinstance(parsed, dict) and parsed.get('error'):
        return parsed['error']
    txt = ((resp.get('stdout') or '') + (resp.get('stderr') or '')).strip()
    return txt[-600:] if txt else 'no output'


def main():
    tmpdir = tempfile.mkdtemp(prefix='kern_r31_')
    prompts = json.load(open(os.path.join(HERE, 'prompts.json'), encoding='utf-8'))['recipes']
    subset = None
    skip = set()
    cat_filter = None
    timeout = 60.0
    out_path = os.path.join(HERE, 'pc_results.json')
    argv = sys.argv[1:]
    if '--only' in argv:
        subset = set(argv[argv.index('--only') + 1].split(','))
    if '--skip' in argv:
        skip = set(argv[argv.index('--skip') + 1].split(','))
    if '--category' in argv:
        cat_filter = argv[argv.index('--category') + 1]
    if '--timeout' in argv:
        timeout = float(argv[argv.index('--timeout') + 1])
    if '--out' in argv:
        out_path = argv[argv.index('--out') + 1]
        if not os.path.isabs(out_path):
            out_path = os.path.join(ROOT, out_path)
    partial_path = out_path + '.partial'
    rows = []
    for item in prompts:
        name, category = item['name'], item['category']
        if subset is not None and name not in subset:
            continue
        if name in skip:
            continue
        if cat_filter is not None and category != cat_filter:
            continue
        recipe = os.path.join(HERE, 'recipes', name + '.json')
        defl = item.get('deflection') or DEFAULT_DEFLECTION
        ang = item.get('angular') or 0.5
        row = {'name': name, 'category': category, 'title': item.get('title'),
               'why': item.get('why'), 'expected': item.get('expected'),
               'deflection': defl, 'angular': ang,
               'recipe': os.path.relpath(recipe, ROOT).replace('\\', '/')}

        # --- kern measure + inspect -------------------------------------
        m = run_kern(['measure', recipe, '--json'], timeout)
        mobj = parse_json_line(m['stdout']) or {}
        row['kern_measure_timeout'] = m['timeout']
        row['kern_measure_rc'] = m['rc']
        row['kern_measure_s'] = round(m['seconds'], 6)
        row['kern_measure_ok'] = (not m['timeout']) and m['rc'] == 0 and mobj.get('ok') is True
        row['kern_volume'] = mobj.get('volume')
        row['kern_area'] = mobj.get('area')
        row['kern_bbox'] = mobj.get('bbox')
        row['kern_center'] = mobj.get('center')
        row['kern_measure_error'] = None if row['kern_measure_ok'] else error_of(m, mobj)
        row['kern_measure_stderr'] = (m.get('stderr') or '')[-400:]

        if row['kern_measure_ok']:
            i = run_kern(['inspect', recipe, '--json'], timeout)
            iobj = parse_json_line(i['stdout']) or {}
            row['kern_inspect_ok'] = (not i['timeout']) and i['rc'] == 0 and iobj.get('ok') is True
            row['kern_inspect_timeout'] = i['timeout']
            row['kern_inspect_s'] = round(i['seconds'], 6)
            if row['kern_inspect_ok']:
                row['kern_solids'] = iobj.get('solids')
                row['kern_valid'] = iobj.get('valid')
                row['kern_faces'] = len(iobj.get('faces') or [])
                row['kern_edges'] = len(iobj.get('edges') or [])
            else:
                row['kern_inspect_error'] = error_of(i, iobj)
        else:
            row['kern_inspect_ok'] = False
            row['kern_solids'] = None
            row['kern_valid'] = None

        # --- kern build / mesh / STEP ------------------------------------
        row['kern_build_ok'] = False
        row['kern_mesh'] = {'ok': False, 'skipped': 'measure failed or timed out'}
        if row['kern_measure_ok']:
            step = os.path.join(tmpdir, name + '.step')
            b = run_kern(['build', recipe, '-o', step, '--json'], timeout)
            bobj = parse_json_line(b['stdout']) or {}
            row['kern_build_timeout'] = b['timeout']
            row['kern_build_rc'] = b['rc']
            row['kern_build_s'] = round(b['seconds'], 6)
            row['kern_build_ok'] = (not b['timeout']) and b['rc'] == 0 and bobj.get('ok') is True and os.path.exists(step)
            row['kern_step_bytes'] = os.path.getsize(step) if os.path.exists(step) else None
            if not row['kern_build_ok']:
                row['kern_build_error'] = error_of(b, bobj)

            stl = os.path.join(tmpdir, name + '.stl')
            args = ['mesh', recipe, '--out', stl, '--json', '--deflection', repr(defl)]
            mm = run_kern(args, max(timeout * 2, 120.0))
            mreply = parse_json_line(mm['stdout'])
            row['kern_mesh_timeout'] = mm['timeout']
            row['kern_mesh_s'] = round(mm['seconds'], 4)
            if mm['timeout'] or mm['rc'] != 0 or not isinstance(mreply, dict) or not mreply.get('ok'):
                row['kern_mesh'] = {'ok': False, 'timeout': mm['timeout'],
                                    'error': error_of(mm, mreply if isinstance(mreply, dict) else None)}
            else:
                facets, problems = mesh_audit.parse_ascii_stl(stl)
                stats, aprob = mesh_audit.audit_stl(facets, mobj, mreply, os.path.getsize(stl))
                row['kern_mesh'] = {'ok': not problems and not aprob,
                                    'problems': problems + aprob, 'stats': stats,
                                    'seconds': row['kern_mesh_s'],
                                    'stl_bytes': os.path.getsize(stl)}

            if row['kern_build_ok']:
                step_bytes = row['kern_step_bytes'] or 0
                if step_bytes > LARGE_STEP_BYTES:
                    rb = run_kern(['measure', step, '--json'], timeout)
                    robj = parse_json_line(rb['stdout']) or {}
                    row['kern_step_read_by_fc'] = {
                        'skipped_fc_readback': 'STEP is %d bytes > %d' % (step_bytes, LARGE_STEP_BYTES),
                        'kern_readback_ok': (not rb['timeout']) and rb['rc'] == 0 and robj.get('ok') is True,
                        'volume': robj.get('volume'), 'area': robj.get('area')}
                else:
                    try:
                        row['kern_step_read_by_fc'] = fc_common.read_step(step)
                    except Exception as e:
                        row['kern_step_read_by_fc'] = {'error': '%s: %s' % (type(e).__name__, str(e)[:300])}

        # --- FreeCAD reference (isolated process, hard timeout) ----------
        fc_out = os.path.join(tmpdir, name + '.fc.json')
        fc_args = [sys.executable, os.path.join(HERE, 'fc_row.py'), recipe,
                   repr(defl), repr(ang), fc_out]
        try:
            cp = subprocess.run(fc_args, cwd=ROOT, capture_output=True, text=True,
                                encoding='utf-8', errors='replace', timeout=timeout)
            fc_done = os.path.exists(fc_out)
            if fc_done:
                row.update(json.load(open(fc_out, encoding='utf-8')))
            else:
                row['fc_error'] = 'fc_row produced no output (rc=%s): %s' % (
                    cp.returncode, ((cp.stdout or '') + (cp.stderr or ''))[-300:])
        except subprocess.TimeoutExpired:
            row['fc_error'] = 'TIMEOUT >%.1fs' % timeout
        if isinstance(row.get('fc'), dict):
            row['fc_valid'] = row['fc']['valid']
            row['fc_solids'] = row['fc']['solids']

        if row['kern_measure_ok'] and row['kern_volume'] is not None:
            if 'fc' in row:
                row['volume_rel'] = rel(row['kern_volume'], row['fc']['volume'])
                row['area_rel'] = rel(row['kern_area'], row['fc']['area'])
                kb = row['kern_bbox']
                fb = row['fc']['bbox']
                row['bbox_max_abs'] = max(
                    max(abs(kb['min'][k] - fb[k]), abs(kb['max'][k] - fb[k + 3]))
                    for k in range(3))
                kc = row.get('kern_center')
                fc_c = row['fc'].get('center')
                if kc and fc_c and row.get('kern_solids') == 1 and row['fc_solids'] == 1:
                    row['center_max_abs'] = max(abs(kc[k] - fc_c[k]) for k in range(3))
                kstep = row.get('kern_step_read_by_fc') or {}
                if 'volume' in kstep and kstep.get('volume') is not None:
                    row['kern_step_reimport_volume_rel'] = rel(kstep['volume'], row['kern_volume'])
                    row['kern_step_reimport_area_rel'] = rel(kstep.get('area', row['kern_area']), row['kern_area'])
                kb_s = row.get('kern_build_s') if row.get('kern_build_s') is not None else row.get('kern_measure_s')
                if kb_s and row.get('fc_build_s'):
                    row['kern_fc_build_ratio'] = round(kb_s / row['fc_build_s'], 4) if row['fc_build_s'] else None

        rows.append(row)
        with open(partial_path, 'w', encoding='utf-8', newline='\n') as f:
            json.dump({'machine': MACHINE, 'partial': True, 'round31': rows}, f,
                      separators=(',', ':'))
            f.write('\n')
        if row.get('kern_measure_timeout'):
            print('%-32s KERN_TIMEOUT >%.1fs' % (name, timeout), flush=True)
        elif 'fc_error' in row:
            print('%-32s FC_ERROR %s | kern %s %.3fs' % (
                name, row['fc_error'][:120], 'OK' if row['kern_measure_ok'] else 'FAIL',
                row['kern_measure_s']), flush=True)
        elif not row['kern_measure_ok']:
            print('%-32s KERN_FAIL %.3fs %s' % (
                name, row['kern_measure_s'], str(row['kern_measure_error'])[:160]), flush=True)
        elif 'fc' in row:
            print('%-32s kern %7.3fs fc %7.3fs ratio %6.3fx vol %.2e area %.2e step %.2e solids K=%s F=%s valid K=%s F=%s mesh K=%s F=%s' % (
                name, row.get('kern_build_s') or row.get('kern_measure_s') or 0.0,
                row.get('fc_build_s') or 0.0, row.get('kern_fc_build_ratio') or 0.0,
                row.get('volume_rel', -1), row.get('area_rel', -1),
                row.get('kern_step_reimport_volume_rel', -1),
                row.get('kern_solids'), row.get('fc_solids'), row.get('kern_valid'), row.get('fc_valid'),
                (row.get('kern_mesh') or {}).get('ok'), (row.get('fc_mesh') or {}).get('watertight_manifold')),
                flush=True)
        else:
            print('%-32s kern OK but FC missing' % name, flush=True)

    summary = {
        'machine': MACHINE,
        'method': {
            'kern_measure_s': 'one subprocess wall time: kern measure RECIPE --json (timeout %.1f s)' % timeout,
            'kern_build_s': 'one subprocess wall time: kern build RECIPE -o tmp.step --json (timeout %.1f s)' % timeout,
            'fc_build_s': 'one fc31.build(recipe) call in a separate FreeCAD bundled-Python process (hard timeout %.1f s)' % timeout,
            'kern_mesh': 'kern mesh --out tmp.stl --json --deflection <recipe deflection, default 0.05>, ASCII STL audited with tools/mesh_audit.py',
            'fc_mesh': 'MeshPart.meshFromShape(LinearDeflection=<same>, AngularDeflection=<recipe angular, default 0.5>) closed and no non-manifolds',
            'timeout_s': timeout,
            'fc_builder': 'evidence/round31/fc31.py executes evidence/round22/fc22.py unchanged',
        },
        'round31': rows,
    }
    text = json.dumps(summary, separators=(',', ':'))
    with open(out_path, 'w', encoding='utf-8', newline='\n') as f:
        json.dump(summary, f, indent=1)
        f.write('\n')
    print('ROUND31_PC_JSON_BEGIN')
    print(text)
    print('ROUND31_PC_JSON_END')
    print('done round31=%d' % len(rows), flush=True)


if __name__ == '__main__':
    main()
