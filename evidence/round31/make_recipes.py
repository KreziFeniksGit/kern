"""Write the 100 round-31 adversarial recipes and prompts.json.

Seven categories:
  pattern_blends (16), shell_filleted (14), offset_curved (14),
  loft_sections (16), sweep_bends (12), revolve_axis (12),
  step_import_boolean (16).
Outputs evidence/round31/recipes/<name>.json and prompts.json.
Run: python evidence/round31/make_recipes.py
"""
import json
import os
import sys
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
REC = os.path.join(HERE, 'recipes')
os.makedirs(REC, exist_ok=True)

import gen_lib  # noqa: E402
import cat_pattern_blends  # noqa: E402
import cat_shell_filleted  # noqa: E402
import cat_offset_curved  # noqa: E402
import cat_loft_sections  # noqa: E402
import cat_sweep_bends  # noqa: E402
import cat_revolve_axis  # noqa: E402
import cat_step_import  # noqa: E402

CAT_ORDER = ['pattern_blends', 'shell_filleted', 'offset_curved',
             'loft_sections', 'sweep_bends', 'revolve_axis',
             'step_import_boolean']


def main():
    for mod in (cat_pattern_blends, cat_shell_filleted, cat_offset_curved,
                cat_loft_sections, cat_sweep_bends, cat_revolve_axis,
                cat_step_import):
        mod.build()
    parts = gen_lib.PARTS
    names = [p['name'] for p in parts]
    assert len(names) == len(set(names)), 'duplicate recipe names'
    assert len(parts) == 100, 'expected 100 recipes, got %d' % len(parts)
    for old in os.listdir(REC):
        if old.endswith('.json'):
            os.remove(os.path.join(REC, old))
    for p in parts:
        rec = {'ops': p['ops'], 'result': p['ops'][-1]['id']}
        with open(os.path.join(REC, p['name'] + '.json'), 'w',
                  encoding='utf-8', newline='\n') as f:
            json.dump(rec, f, indent=1)
            f.write('\n')
    prompts = {'recipes': [{
        'name': p['name'], 'category': p['category'], 'title': p['title'],
        'why': p['why'], 'expected': p['expected'], 'deflection': p['deflection'],
        'angular': p['angular'],
    } for p in parts]}
    with open(os.path.join(HERE, 'prompts.json'), 'w',
              encoding='utf-8', newline='\n') as f:
        json.dump(prompts, f, indent=1)
        f.write('\n')
    counts = Counter(p['category'] for p in parts)
    print('wrote', len(parts), 'recipes', dict(counts))


if __name__ == '__main__':
    main()
