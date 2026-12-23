"""FreeCAD reference builder for round 23.

Reuses the complete recipe interpreter (all kern ops) from
../round22/fc22.py, which extends tools/fc2.py.
"""
import os

_p = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'round22', 'fc22.py')
exec(compile(open(_p, encoding='utf-8').read(), _p, 'exec'))
