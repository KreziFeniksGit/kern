"""FreeCAD reference builder for round 31 (feature-combination recipes).

Reuses the complete recipe interpreter (all kern ops) from ../round22/fc22.py
unchanged.  The round-31 recipes need boxes, cylinders, spheres, cones, tori,
prisms, revolves, lofts (ruled and smooth), sweeps (mitre, round, arc, twisted,
hollow, closed-path), holes, linear/polar/mirror patterns, cut/fuse/common,
fillet/chamfer, shell, translate and import (Part.Shape().read).
"""
import os

_p = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'round22', 'fc22.py')
exec(compile(open(_p, encoding='utf-8').read(), _p, 'exec'))
