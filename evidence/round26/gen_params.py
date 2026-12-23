"""Generate and validate evidence/round26/params.json from spec_r21..spec_r25."""
import copy
import hashlib
import importlib
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
from r26lib import make_recipe, recipe_sha

def main():
    parts = []
    seen = set()
    for rnd in range(21, 26):
        mod = importlib.import_module('spec_r%d' % rnd)
        for part in mod.PARTS:
            assert part['round'] == rnd
            name = part['name']
            assert name not in seen
            seen.add(name)
            rel = 'evidence/round%d/recipes/%s.json' % (rnd, name)
            base_rec = json.load(open(os.path.join(ROOT, rel), encoding='utf-8'))
            params = []
            used = set()
            for p in part['params']:
                assert len(p['values']) == 8, (name, p['name'])
                assert len(set(p['values'])) == 8, (name, p['name'], 'duplicate value')
                assert p['nominal'] in p['values'], (name, p['name'], 'nominal missing')
                assert p['name'] not in used
                used.add(p['name'])
                # nominal must be a bit-for-bit no-op on the recipe
                rec = make_recipe(base_rec, p, p['nominal'])
                if rec != base_rec:
                    raise AssertionError('nominal changes recipe: %s %s' % (name, p['name']))
                # every value must be applicable
                for v in p['values']:
                    make_recipe(base_rec, p, v)
                params.append({'name': p['name'], 'nominal': p['nominal'],
                               'values': list(p['values']), 'edits': [list(e) for e in p['edits']]})
            assert len(params) == 6, (name, len(params))
            parts.append({'round': rnd, 'name': name, 'recipe': rel,
                          'recipe_sha256': hashlib.sha256(json.dumps(base_rec, sort_keys=True, separators=(',', ':')).encode()).hexdigest(),
                          'params': params})
    assert len(parts) == 25, len(parts)
    assert sum(len(p['params']) * len(p['params'][0]['values']) for p in parts) == 1200
    out = {'version': 1, 'description': 'Round 26 parameter sweep: 25 parts x 6 parameters x 8 explicit values = 1200 variants',
           'edit_modes': {'value': 'field = v', 'delta': 'field = base + (v - nominal)',
                          'lin': 'field = base + k * (v - nominal)', 'scale': 'field = base * v / nominal'},
           'parts': parts}
    path = os.path.join(HERE, 'params.json')
    with open(path, 'w', encoding='utf-8', newline='\n') as f:
        json.dump(out, f, indent=1)
        f.write('\n')
    print('wrote', path, 'parts', len(parts), 'variants', 1200)

if __name__ == '__main__':
    main()
