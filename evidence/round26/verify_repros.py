"""Verify every minimal repro recipe with kern measure and the FreeCAD reference.

Run under FreeCAD 1.1 bundled Python:
  python.exe evidence/round26/verify_repros.py
Writes evidence/round26/repros_verification.json and prints one line per repro.
"""
import glob
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, 'evidence', 'parts20'))
import fc_common
FC = {}
p = os.path.join(ROOT, 'evidence', 'round25', 'fc25.py')
FC['__file__'] = p
exec(compile(open(p, encoding='utf-8').read(), p, 'exec'), FC)
KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
if not os.path.exists(KERN):
    KERN = os.path.join(ROOT, 'target', 'release', 'kern')


def parse(text):
    for line in reversed((text or '').splitlines()):
        line = line.strip()
        if line.startswith('{'):
            try:
                return json.loads(line)
            except ValueError:
                pass
    return None


def main():
    rows = []
    for path in sorted(glob.glob(os.path.join(HERE, 'repros', '*.json'))):
        name = os.path.basename(path)
        if name == 'index.json':
            continue
        rec = json.load(open(path, encoding='utf-8'))
        row = {'repro': name}
        t0 = time.perf_counter()
        try:
            cp = subprocess.run([KERN, 'measure', path, '--json'], cwd=ROOT, capture_output=True,
                                text=True, encoding='utf-8', errors='replace', timeout=60)
            row['kern_seconds'] = round(time.perf_counter() - t0, 4)
            obj = parse(cp.stdout) or {}
            row['kern_returncode'] = cp.returncode
            row['kern_ok'] = cp.returncode == 0 and obj.get('ok') is True
            row['kern_volume'] = obj.get('volume')
            row['kern_area'] = obj.get('area')
            row['kern_bbox'] = obj.get('bbox')
            row['kern_error'] = obj.get('error') or (None if row['kern_ok'] else ((cp.stdout or '') + (cp.stderr or ''))[-500:])
        except Exception as e:
            row['kern_ok'] = False
            row['kern_error'] = '%s: %s' % (type(e).__name__, e)
        t0 = time.perf_counter()
        try:
            shape = FC['build'](rec)
            row['fc_seconds'] = round(time.perf_counter() - t0, 4)
            row['fc'] = fc_common.part_props(shape)
            row['fc_ok'] = True
        except Exception as e:
            row['fc_seconds'] = round(time.perf_counter() - t0, 4)
            row['fc_ok'] = False
            row['fc_error'] = '%s: %s' % (type(e).__name__, str(e)[:500])
        rows.append(row)
        print(name, 'kern', row.get('kern_ok'), row.get('kern_error') if not row.get('kern_ok') else row.get('kern_volume'),
              'fc', row.get('fc_ok'), row.get('fc_error') if not row.get('fc_ok') else row['fc']['volume'], flush=True)
    with open(os.path.join(HERE, 'repros_verification.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump({'count': len(rows), 'rows': rows}, f, indent=1)
        f.write('\n')


if __name__ == '__main__':
    main()
