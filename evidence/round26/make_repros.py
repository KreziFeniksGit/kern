"""Write one minimal repro recipe per round-26 failure cause group.

Run after analyze.py:  python evidence/round26/make_repros.py
Reads results.json + params.json + source recipes, applies the same parameter
edits as run_params.py through r26lib.make_recipe, and writes each selected
variant recipe to evidence/round26/repros/<slug>.json.  index.json records the
group, the full failing row, and the expected kern/FreeCAD status.
"""
import collections
import json
import os
import re
import shutil

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
import sys
sys.path.insert(0, HERE)
from r26lib import make_recipe, recipe_sha  # noqa: E402


def slug(text, limit=56):
    s = re.sub(r'[^a-z0-9]+', '_', text.lower()).strip('_')
    return s[:limit].strip('_')


def sig_of(row):
    code = row.get('kern_error_code') or row.get('kern_status') or 'refused'
    msg = row.get('kern_error_message') or ''
    msg = re.sub(r"the '[^']+' \(([^)]+)\)", r"the <op> (\1)", msg)
    msg = re.sub(r"'[^']+' \(([^)]+)\)", r"<op> (\1)", msg)
    msg = re.sub(r'-?\d+(?:\.\d+)?(?:e[-+]?\d+)?', '<n>', msg)
    return code, msg


def main():
    spec = json.load(open(os.path.join(HERE, 'params.json'), encoding='utf-8'))
    res = json.load(open(os.path.join(HERE, 'results.json'), encoding='utf-8'))
    parts = {p['name']: p for p in spec['parts']}
    recipes = {}
    for name, p in parts.items():
        recipes[name] = json.load(open(os.path.join(ROOT, p['recipe']), encoding='utf-8'))
    rows = res['rows']
    # Build groups: every WRONG / FC_REF_INVALID / crash / timeout / kern-ok-fc-fail
    # row is its own entry; refusals are grouped by (status, code, message shape).
    groups = collections.OrderedDict()
    for r in rows:
        st = r['status']
        if st == 'PASS' or st in ('REFUSED_FC_INVALID', 'REFUSED_BOTH_FAIL'):
            continue
        if st in ('WRONG', 'WRONG_ANALYTIC', 'FC_REF_INVALID', 'KERN_OK_FC_FAIL', 'CRASH', 'TIMEOUT'):
            key = (st, r['name'])
        else:
            key = ('REFUSED',) + sig_of(r)
        groups.setdefault(key, []).append(r)
    outdir = os.path.join(HERE, 'repros')
    os.makedirs(outdir, exist_ok=True)
    for fn in os.listdir(outdir):
        if fn.endswith('.json'):
            os.remove(os.path.join(outdir, fn))
    index = []
    used = set()
    for key, items in groups.items():
        # choose the smallest source recipe to keep the repro compact
        items = sorted(items, key=lambda r: (len(json.dumps(recipes[r['name']])), r['name'], r['param'], r['value_idx']))
        r = items[0]
        part = parts[r['name']]
        param = next(p for p in part['params'] if p['name'] == r['param'])
        rec = make_recipe(recipes[r['name']], param, r['value'])
        if key[0] == 'REFUSED':
            label = 'min_' + slug(key[1] + '_' + key[2])
        else:
            label = 'min_' + slug(key[0] + '_' + key[1])
        base = label[:72]
        name = base
        n = 2
        while name in used:
            name = '%s_%d' % (base, n)
            n += 1
        used.add(name)
        path = os.path.join(outdir, name + '.json')
        with open(path, 'w', encoding='utf-8', newline='\n') as f:
            json.dump(rec, f, indent=1)
            f.write('\n')
        index.append({
            'repro': name + '.json',
            'group': list(key),
            'count': len(items),
            'example': {'name': r['name'], 'param': r['param'], 'value': r['value']},
            'variants': ['%s/%s=%s' % (x['name'], x['param'], x['value']) for x in items[:12]],
            'kern_status': r['kern_status'],
            'kern_error_code': r['kern_error_code'],
            'kern_error_message': r['kern_error_message'],
            'fc_ok': r['fc_ok'],
            'fc_valid': r['fc_valid'],
            'fc_error': r['fc_error'],
            'status': r['status'],
            'kern_volume': r['kern_volume'],
            'fc_volume': r['fc_volume'],
            'recipe_sha256': recipe_sha(rec),
        })
    with open(os.path.join(HERE, 'repros', 'index.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump({'count': len(index), 'repros': index}, f, indent=1)
        f.write('\n')
    print('repros', len(index))
    for e in index:
        print(' ', e['repro'], 'x%d' % e['count'], e['status'], e['example']['name'], e['example']['param'], '=', e['example']['value'])


if __name__ == '__main__':
    main()
