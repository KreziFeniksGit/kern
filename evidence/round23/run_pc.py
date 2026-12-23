"""Run on the PC under FreeCAD's Python (via evidence/round23/run_pc.sh).

Round 23: 60 beginner-style hobbyist 3D-print recipes (enclosures, stands,
cable clips, hinges, pulleys/knobs, bearing holders, bins, pegboard, planters).

For every recipe:
  * kern measure (exact volume/area/bbox) and one 'kern build RECIPE -o step --json'
  * kern mesh audit (kern mesh --out stl, tools/mesh_audit.py)
  * FreeCAD reference built by evidence/round23/fc23.py (one build, timed)
  * FreeCAD mesh watertightness (fc_common.mesh_props)
  * kern STEP read back in FreeCAD: volume/area/solids/valid
Writes evidence/round23/pc_results.json on the PC and prints one compact JSON
line between markers for recovery from the log.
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

KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
if not os.path.exists(KERN):
    KERN = os.path.join(ROOT, 'target', 'release', 'kern')

FC23 = {}
_fc23_path = os.path.join(HERE, 'fc23.py')
FC23['__file__'] = _fc23_path
exec(compile(open(_fc23_path, encoding='utf-8').read(), _fc23_path, 'exec'), FC23)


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


def run_kern(args, timeout=600):
    t0 = time.perf_counter()
    cp = subprocess.run([KERN] + args, cwd=ROOT, capture_output=True, text=True,
                        encoding='utf-8', errors='replace', timeout=timeout)
    return cp, time.perf_counter() - t0


def main():
    tmpdir = tempfile.mkdtemp(prefix='kern_r23_')
    prompts = json.load(open(os.path.join(HERE, 'prompts.json'), encoding='utf-8'))['recipes']
    # Optional subset for a quick rerun: --only a,b,c or --category thread
    subset = None
    category_filter = None
    argv = sys.argv[1:]
    if '--only' in argv:
        subset = set(argv[argv.index('--only') + 1].split(','))
    if '--category' in argv:
        category_filter = argv[argv.index('--category') + 1]
    rows = []
    for item in prompts:
        name, category = item['name'], item['category']
        if subset is not None and name not in subset:
            continue
        if category_filter is not None and category != category_filter:
            continue
        recipe = os.path.join(HERE, 'recipes', name + '.json')
        row = {'name': name, 'category': category, 'title': item.get('title'),
               'recipe': os.path.relpath(recipe, ROOT).replace('\\', '/')}
        # kern exact measure
        mcp, mdt = run_kern(['measure', recipe, '--json'])
        mobj = parse_json_line(mcp.stdout) or {}
        row['kern_measure_ok'] = mcp.returncode == 0 and mobj.get('ok') is True
        row['kern_volume'] = mobj.get('volume')
        row['kern_area'] = mobj.get('area')
        row['kern_bbox'] = mobj.get('bbox')
        row['kern_error'] = None if row['kern_measure_ok'] else (mobj.get('error') or (mcp.stdout + mcp.stderr)[-400:])
        # kern build (one run, timed) + STEP
        step = os.path.join(tmpdir, name + '.step')
        bcp, bdt = run_kern(['build', recipe, '-o', step, '--json'])
        bobj = parse_json_line(bcp.stdout) or {}
        row['kern_build_s'] = round(bdt, 6)
        row['kern_build_ok'] = bcp.returncode == 0 and bobj.get('ok') is True and os.path.exists(step)
        row['kern_step_bytes'] = os.path.getsize(step) if os.path.exists(step) else None
        if not row['kern_build_ok'] and not row['kern_error']:
            row['kern_error'] = bobj.get('error') or (bcp.stdout + bcp.stderr)[-400:]
        # kern mesh audit
        stl = os.path.join(tmpdir, name + '.stl')
        mcp2, mdt2 = run_kern(['mesh', recipe, '--out', stl, '--json'])
        mreply = parse_json_line(mcp2.stdout)
        if mcp2.returncode != 0 or not isinstance(mreply, dict) or not mreply.get('ok'):
            row['kern_mesh'] = {'ok': False, 'seconds': round(mdt2, 4),
                                'error': (mreply or {}).get('error') or (mcp2.stdout + mcp2.stderr)[-300:]}
        else:
            facets, problems = mesh_audit.parse_ascii_stl(stl)
            stats, aprob = mesh_audit.audit_stl(facets, mobj, mreply, os.path.getsize(stl))
            row['kern_mesh'] = {'ok': not problems and not aprob, 'problems': problems + aprob,
                                'stats': stats, 'seconds': round(mdt2, 4),
                                'stl_bytes': os.path.getsize(stl)}
        # kern STEP read back in FreeCAD
        if row['kern_build_ok']:
            try:
                row['kern_step_read_by_fc'] = fc_common.read_step(step)
            except Exception as e:
                row['kern_step_read_by_fc'] = {'error': '%s: %s' % (type(e).__name__, str(e)[:300])}
        # FreeCAD reference
        try:
            rec = json.load(open(recipe, encoding='utf-8'))
            t0 = time.perf_counter()
            shape = FC23['build'](rec)
            row['fc_build_s'] = round(time.perf_counter() - t0, 6)
            row['fc'] = fc_common.part_props(shape)
            row['fc_mesh'] = fc_common.mesh_props(shape)
            row['fc_valid'] = row['fc']['valid']
            row['fc_solids'] = row['fc']['solids']
            row['time_valid_solid'] = bool(row['fc_valid'] and row['fc_solids'] == 1)
        except Exception as e:
            import traceback
            row['fc_error'] = '%s: %s' % (type(e).__name__, str(e)[:400])
            row['fc_trace'] = traceback.format_exc()[-1200:]
        if row['kern_measure_ok'] and 'fc' in row:
            row['volume_rel'] = rel(row['kern_volume'], row['fc']['volume'])
            row['area_rel'] = rel(row['kern_area'], row['fc']['area'])
            row['bbox_max_abs'] = max(
                max(abs(row['kern_bbox']['min'][k] - row['fc']['bbox'][k]),
                    abs(row['kern_bbox']['max'][k] - row['fc']['bbox'][k + 3]))
                for k in range(3))
            row['mesh_watertight'] = bool(row['kern_mesh'].get('ok') and row['fc_mesh'].get('watertight_manifold'))
            kstep = row.get('kern_step_read_by_fc') or {}
            if 'volume' in kstep:
                row['kern_step_reimport_volume_rel'] = rel(kstep['volume'], row['kern_volume'])
                row['kern_step_reimport_area_rel'] = rel(kstep.get('area', row['kern_volume']), row['kern_area'])
            if row.get('kern_build_s') and row.get('fc_build_s'):
                row['kern_fc_build_ratio'] = round(row['kern_build_s'] / row['fc_build_s'], 4) if row['fc_build_s'] else None
        rows.append(row)
        if 'fc_error' in row:
            print('%-44s FC_ERROR %s' % (name, row['fc_error']), flush=True)
        elif not row['kern_measure_ok'] or not row['kern_build_ok']:
            print('%-44s KERN_FAIL %s' % (name, str(row['kern_error'])[:180]), flush=True)
        else:
            print('%-44s kern %8.4fs fc %7.4fs ratio %6.3fx vol %.2e area %.2e step %.2e valid=%s mesh=%s' % (
                name, row['kern_build_s'], row['fc_build_s'], row.get('kern_fc_build_ratio') or 0.0,
                row.get('volume_rel', -1), row.get('area_rel', -1),
                row.get('kern_step_reimport_volume_rel', -1),
                row.get('fc_valid'), row.get('mesh_watertight')), flush=True)
    summary = {
        'machine': 'PC (Ryzen 5 2600, FreeCAD 1.1 / OCCT 7.8.1)',
        'method': {
            'kern_build_s': "one subprocess wall time: kern build RECIPE -o tmp.step --json",
            'fc_build_s': 'one in-process fc23.build(recipe) call in FreeCAD bundled Python',
            'kern_mesh': 'kern mesh --out tmp.stl --json, ASCII STL audited with tools/mesh_audit.py',
            'fc_mesh': 'MeshPart.meshFromShape(LinearDeflection=0.05, AngularDeflection=0.5) closed and no non-manifolds',
            'thread_reference': 'fc23 sweeps the helical groove as a ruled loft every 5 degrees clipped to the threaded length (FreeCAD pipe shell on a helix is wrong)',
        },
        'round23': rows,
    }
    text = json.dumps(summary, separators=(',', ':'))
    if subset is None and category_filter is None:
        with open(os.path.join(HERE, 'pc_results.json'), 'w', encoding='utf-8', newline='\n') as f:
            json.dump(summary, f, indent=1)
            f.write('\n')
    print('ROUND23_PC_JSON_BEGIN')
    print(text)
    print('ROUND23_PC_JSON_END')
    print('done round23=%d' % len(rows), flush=True)


if __name__ == '__main__':
    main()
