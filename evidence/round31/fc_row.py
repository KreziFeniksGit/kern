"""Build and mesh ONE round-31 recipe with FreeCAD, in its own process.

Usage: freecad-python fc_row.py RECIPE.json DEFLECTION ANGULAR OUT.json
Writes {'fc': {...}, 'fc_mesh': {...}, 'fc_build_s': ...} or {'fc_error': ...}
to OUT.json.  Running each row in a separate process lets run_pc.py put a hard
wall-clock timeout around FreeCAD too (a fine deflection/angle on a 10 m torus
can otherwise eat gigabytes and minutes).
"""
import json
import os
import sys
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, 'evidence', 'parts20'))

import fc_common  # noqa: E402

FC31 = {}
_fc31_path = os.path.join(HERE, 'fc31.py')
FC31['__file__'] = _fc31_path
exec(compile(open(_fc31_path, encoding='utf-8').read(), _fc31_path, 'exec'), FC31)


def main():
    recipe, defl, ang, out = sys.argv[1], float(sys.argv[2]), float(sys.argv[3]), sys.argv[4]
    res = {}
    try:
        rec = json.load(open(recipe, encoding='utf-8'))
        t0 = time.perf_counter()
        shape = FC31['build'](rec)
        res['fc_build_s'] = round(time.perf_counter() - t0, 6)
        res['fc'] = fc_common.part_props(shape)
        try:
            res['fc_mesh'] = fc_common.mesh_props(shape, deflection=defl, angular=ang)
        except Exception as e:
            res['fc_mesh'] = {'error': '%s: %s' % (type(e).__name__, str(e)[:300]),
                              'watertight_manifold': False}
    except Exception as e:
        res['fc_error'] = '%s: %s' % (type(e).__name__, str(e)[:400])
        res['fc_trace'] = traceback.format_exc()[-1600:]
    with open(out, 'w', encoding='utf-8', newline='\n') as f:
        json.dump(res, f)


if __name__ == '__main__':
    main()
