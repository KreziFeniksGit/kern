"""Round-26 parameter sweep runner.  Run under FreeCAD 1.1's bundled Python.

Usage:
  python.exe evidence/round26/run_params.py --round 21 [--timeout 30] [--limit N]
  python.exe evidence/round26/run_params.py --all

Writes evidence/round26/raw/roundN.jsonl, one row per (part, parameter, value).
Rows are appended and flushed one by one, so an interrupted run resumes where it
stopped.  Identical recipes (the nominal value is repeated for all six
parameters of a part) reuse the first measurement in the same run/round.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, 'evidence', 'parts20'))

from r26lib import make_recipe, recipe_sha, variant_key

import FreeCAD
import Part
import fc_common

FC = {}
_fc_path = os.path.join(ROOT, 'evidence', 'round25', 'fc25.py')
FC['__file__'] = _fc_path
exec(compile(open(_fc_path, encoding='utf-8').read(), _fc_path, 'exec'), FC)

KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
if not os.path.exists(KERN):
    KERN = os.path.join(ROOT, 'target', 'release', 'kern')
WORK = os.path.join(tempfile.gettempdir(), 'kern_r26_variants')
os.makedirs(WORK, exist_ok=True)
RAW = os.path.join(HERE, 'raw')
os.makedirs(RAW, exist_ok=True)


def parse_json_line(text):
    for line in reversed((text or '').splitlines()):
        line = line.strip()
        if line.startswith('{'):
            try:
                obj = json.loads(line)
                if isinstance(obj, dict):
                    return obj
            except ValueError:
                pass
    return None


def run_kern_measure(recipe_path, timeout):
    row = {'kern_ok': False, 'kern_seconds': None, 'kern_volume': None,
           'kern_area': None, 'kern_bbox': None, 'kern_error': None,
           'kern_status': None}
    t0 = time.perf_counter()
    try:
        cp = subprocess.run([KERN, 'measure', recipe_path, '--json'], cwd=ROOT,
                            capture_output=True, text=True, encoding='utf-8',
                            errors='replace', timeout=timeout)
    except subprocess.TimeoutExpired:
        row['kern_seconds'] = round(time.perf_counter() - t0, 4)
        row['kern_status'] = 'timeout'
        row['kern_error'] = {'code': 'TIMEOUT', 'message': 'kern measure exceeded %s s' % timeout}
        return row
    except Exception as e:
        row['kern_seconds'] = round(time.perf_counter() - t0, 4)
        row['kern_status'] = 'crash'
        row['kern_error'] = {'code': 'LAUNCH', 'message': '%s: %s' % (type(e).__name__, str(e)[:300])}
        return row
    row['kern_seconds'] = round(time.perf_counter() - t0, 4)
    obj = parse_json_line(cp.stdout)
    if cp.returncode == 0 and isinstance(obj, dict) and obj.get('ok') is True:
        row['kern_ok'] = True
        row['kern_status'] = 'ok'
        row['kern_volume'] = obj.get('volume')
        row['kern_area'] = obj.get('area')
        row['kern_bbox'] = obj.get('bbox')
        return row
    if isinstance(obj, dict) and obj.get('ok') is False and obj.get('error'):
        row['kern_status'] = 'refused'
        row['kern_error'] = obj.get('error')
        return row
    row['kern_status'] = 'crash'
    detail = ((cp.stdout or '') + '\n' + (cp.stderr or '')).strip()
    row['kern_error'] = {'code': 'PROCESS', 'returncode': cp.returncode,
                         'message': detail[-800:] if detail else 'no output'}
    return row


def run_fc(rec):
    row = {'fc_ok': False, 'fc_seconds': None, 'fc': None, 'fc_error': None}
    t0 = time.perf_counter()
    try:
        shape = FC['build'](rec)
        row['fc_seconds'] = round(time.perf_counter() - t0, 4)
        props = fc_common.part_props(shape)
        row['fc'] = props
        row['fc_ok'] = True
    except Exception as e:
        row['fc_seconds'] = round(time.perf_counter() - t0, 4)
        row['fc_error'] = '%s: %s' % (type(e).__name__, str(e)[:500])
        row['fc_trace'] = traceback.format_exc()[-1000:]
    return row


def load_done(path):
    done = {}
    if os.path.exists(path):
        for line in open(path, encoding='utf-8'):
            line = line.strip()
            if not line:
                continue
            try:
                row = json.loads(line)
            except ValueError:
                continue
            done[row['key']] = row
    return done


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--round', type=int, action='append')
    ap.add_argument('--all', action='store_true')
    ap.add_argument('--timeout', type=float, default=30.0)
    ap.add_argument('--limit', type=int, default=0)
    ap.add_argument('--part')
    args = ap.parse_args()
    rounds = [21, 22, 23, 24, 25] if args.all else (args.round or [])
    if not rounds:
        ap.error('give --round N or --all')
    spec = json.load(open(os.path.join(HERE, 'params.json'), encoding='utf-8'))
    parts = spec['parts']
    for rnd in rounds:
        out_path = os.path.join(RAW, 'round%d.jsonl' % rnd)
        done = load_done(out_path)
        cache = {row['recipe_sha256']: row for row in done.values()}
        todo = []
        for part in parts:
            if part['round'] != rnd:
                continue
            if args.part and part['name'] != args.part:
                continue
            base = json.load(open(os.path.join(ROOT, part['recipe']), encoding='utf-8'))
            for param in part['params']:
                for vi, value in enumerate(param['values']):
                    key = variant_key(part['name'], param['name'], vi)
                    if key in done:
                        continue
                    rec = make_recipe(base, param, value)
                    todo.append((part, param, vi, value, key, rec, recipe_sha(rec)))
        total = len(todo)
        if args.limit:
            todo = todo[:args.limit]
        print('ROUND %d todo %d (done %d) out %s' % (rnd, len(todo), len(done), out_path), flush=True)
        if not todo:
            continue
        f = open(out_path, 'a', encoding='utf-8', newline='\n')
        t_start = time.perf_counter()
        for i, (part, param, vi, value, key, rec, sha) in enumerate(todo, 1):
            row = {'round': rnd, 'name': part['name'], 'param': param['name'],
                   'value': value, 'value_idx': vi, 'nominal': param['nominal'],
                   'key': key, 'recipe_sha256': sha}
            src = cache.get(sha)
            if src is not None:
                row['reused'] = True
                for k in ('kern_ok', 'kern_seconds', 'kern_volume', 'kern_area', 'kern_bbox',
                          'kern_error', 'kern_status', 'fc_ok', 'fc_seconds', 'fc', 'fc_error'):
                    if k in src:
                        row[k] = src[k]
            else:
                row['reused'] = False
                rpath = os.path.join(WORK, sha[:20] + '.json')
                if not os.path.exists(rpath):
                    with open(rpath, 'w', encoding='utf-8', newline='\n') as rf:
                        json.dump(rec, rf, separators=(',', ':'))
                krow = run_kern_measure(rpath, args.timeout)
                row.update(krow)
                frow = run_fc(rec)
                row.update(frow)
                cache[sha] = row
            f.write(json.dumps(row, separators=(',', ':')) + '\n')
            f.flush()
            os.fsync(f.fileno())
            if i % 10 == 0 or i == len(todo):
                elapsed = time.perf_counter() - t_start
                print('R%02d %d/%d %.1fs %.2fs/var last=%s/%s=%s kern=%s fc=%s' % (
                    rnd, i, len(todo), elapsed, elapsed / i, part['name'], param['name'], value,
                    row.get('kern_status'), row.get('fc_ok')), flush=True)
        f.close()
        print('ROUND %d DONE %.1fs' % (rnd, time.perf_counter() - t_start), flush=True)


if __name__ == '__main__':
    main()
