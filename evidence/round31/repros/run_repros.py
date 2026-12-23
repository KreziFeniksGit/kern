"""Run measure, build and mesh on every repro recipe and record the outputs.

Run from the repository root:  python evidence/round31/repros/run_repros.py
Writes repro_outputs.json next to this script. Does not call FreeCAD.
"""
import glob
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')


def run(args):
    p = subprocess.run([KERN] + args, cwd=ROOT, capture_output=True, text=True,
                       encoding='utf-8', errors='replace', timeout=120)
    lines = [l for l in p.stdout.strip().splitlines() if l.strip()]
    try:
        return json.loads(lines[-1])
    except Exception:
        return {'ok': False, 'raw': p.stdout[:400], 'stderr': p.stderr[:400]}


def main():
    tmp = tempfile.mkdtemp(prefix='r31repro_')
    out = {}
    for path in sorted(glob.glob(os.path.join(HERE, '*.json'))):
        name = os.path.basename(path)
        if name == 'repro_outputs.json' or name.endswith('_fc.json'):
            continue
        rel = os.path.relpath(path, ROOT).replace('\\', '/')
        step = os.path.join(tmp, name[:-5] + '.step')
        stl = os.path.join(tmp, name[:-5] + '.stl')
        m = run(['measure', rel, '--json'])
        b = run(['build', rel, '-o', step, '--json'])
        g = run(['mesh', rel, '--out', stl, '--json', '--deflection', '0.05'])
        row = {'recipe': rel}
        if m.get('ok'):
            row['measure'] = {'ok': True, 'volume': m.get('volume'), 'area': m.get('area'),
                              'solids': m.get('solids'), 'valid': m.get('valid')}
        else:
            row['measure'] = {'ok': False, 'error': m.get('error') or m}
        if b.get('ok'):
            row['build'] = {'ok': True, 'bytes': (b.get('step') or {}).get('bytes')}
        else:
            row['build'] = {'ok': False, 'error': b.get('error') or b}
        if g.get('ok'):
            row['mesh'] = {'ok': True, 'triangles': g.get('triangles') or g.get('tris')}
        else:
            row['mesh'] = {'ok': False, 'error': g.get('error') or g}
        out[name] = row
        code = lambda r: 'ok' if r['ok'] else '%s: %s' % (
            (r.get('error') or {}).get('code'), ((r.get('error') or {}).get('message') or '')[:90])
        print('%-42s M %-62s | B %-5s | G %s' % (
            name, code(row['measure'])[:62], 'ok' if row['build']['ok'] else 'FAIL',
            code(row['mesh'])[:80]))
    with open(os.path.join(HERE, 'repro_outputs.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(out, f, indent=1)
        f.write('\n')


if __name__ == '__main__':
    main()
