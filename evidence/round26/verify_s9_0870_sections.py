"""Independent vertical cross-section integration for s9_0870 prefixes.

All primitives have a vertical axis: a sphere or plane-cut cylinder gives a
disk at height z and a torus gives an annulus.  At a fixed z the boolean region
is a set of disks/annuli; its area is computed exactly by Green's theorem over
the active circular arcs, and the area is integrated over z with composite
Gauss-Legendre quadrature.
"""
import json
import math
import os
import sys
import numpy as np

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
R = json.load(open(os.path.join(ROOT, 'evidence', 'fuzz', 'seed9', 'recipes',
                                's9_0870.json')))
OPS = {o['id']: o for o in R['ops']}

TWO_PI = 2.0 * math.pi


def sphere(o):
    x, y, z = o['at']
    return ('s', x, y, z, o['radius'])


def torus(o):
    x, y, z = o['at']
    return ('t', x, y, z, o['radius1'], o['radius2'])


def cyl(o):
    x, y, z = o['at']
    return ('c', x, y, z, z + o['height'], o['radius'])


s0 = sphere(OPS['base'])
s2 = sphere(OPS['o2'])
s4 = sphere(OPS['o4'])
tor6 = torus(OPS['o6'])
s8 = sphere(OPS['o8'])
cy10 = cyl(OPS['o10'])


def group_at(sh, z):
    """Return the disk/annulus group (list of 0 or 1 entries) at height z."""
    if sh[0] == 's':
        _, cx, cy, cz, rad = sh
        dz = z - cz
        if abs(dz) < rad:
            return [('disk', cx, cy, math.sqrt(rad * rad - dz * dz), 0.0)]
        return []
    if sh[0] == 't':
        _, cx, cy, cz, rm, rn = sh
        dz = z - cz
        if abs(dz) < rn:
            h = math.sqrt(rn * rn - dz * dz)
            inner = rm - h
            outer = rm + h
            if inner > 0:
                return [('annulus', cx, cy, inner, outer)]
            return [('disk', cx, cy, outer, 0.0)]
        return []
    if sh[0] == 'c':
        _, cx, cy, z0, z1, rad = sh
        if z0 <= z <= z1:
            return [('disk', cx, cy, rad, 0.0)]
        return []
    raise ValueError(sh[0])


def inside_group(group, x, y, i):
    kind, cx, cy, r1, r2 = group[i]
    d2 = (x - cx) ** 2 + (y - cy) ** 2
    if kind == 'disk':
        return d2 < r1 * r1
    return r1 * r1 < d2 < r2 * r2


def raw_circle_area(groups, pred):
    """Area of the planar region whose active boundary circles are in groups."""
    circ = []
    for group in groups:
        for g in group:
            kind, cx, cy, r1, r2 = g
            circ.append((cx, cy, r1))
            if kind == 'annulus':
                circ.append((cx, cy, r2))
    total = 0.0
    for i, (cx, cy, r) in enumerate(circ):
        if r <= 0:
            continue
        angs = []
        for j, (dx, dy, s) in enumerate(circ):
            if j == i:
                continue
            vx, vy = dx - cx, dy - cy
            d = math.hypot(vx, vy)
            if d < 1e-14:
                continue
            if d > r + s + 1e-12 or d < abs(r - s) - 1e-12:
                continue
            a = (r * r - s * s + d * d) / (2 * d)
            a = max(-r, min(r, a))
            h2 = r * r - a * a
            if h2 < 0:
                continue
            h = math.sqrt(h2)
            base = math.atan2(vy, vx)
            off = math.atan2(h, a)
            angs.append((base + off) % TWO_PI)
            if h > 1e-14:
                angs.append((base - off) % TWO_PI)
        angs = sorted(angs)
        if not angs:
            arcs = [(0.0, TWO_PI)]
        else:
            arcs = []
            for k in range(len(angs)):
                a0 = angs[k]
                a1 = angs[(k + 1) % len(angs)]
                if a1 <= a0:
                    a1 += TWO_PI
                if a1 - a0 > 1e-13:
                    arcs.append((a0, a1))
        for a0, a1 in arcs:
            mid = 0.5 * (a0 + a1)
            umx, umy = math.cos(mid), math.sin(mid)
            eps = min(1e-7, r * 1e-4)
            pin = pred(cx + (r - eps) * umx, cy + (r - eps) * umy)
            pout = pred(cx + (r + eps) * umx, cy + (r + eps) * umy)
            if pin == pout:
                continue
            sign = 1.0 if pin else -1.0
            contrib = 0.5 * (
                r * r * (a1 - a0)
                + r * cx * (math.sin(a1) - math.sin(a0))
                - r * cy * (math.cos(a1) - math.cos(a0))
            )
            total += sign * contrib
    return total


def make_area_fn(names, pred_of):
    """names: primitives whose boundary circles are considered.  pred_of(mem)
    receives a dict name -> bool membership at (x, y) and returns inside."""
    def area_at(z):
        groups = {n: group_at(sh, z) for n, sh in names.items()}
        gs = [g for g in groups.values() if g]
        if not gs:
            return 0.0

        def member(n, x, y):
            g = groups[n]
            return any(inside_group(g, x, y, i) for i in range(len(g)))

        def pred(x, y):
            mem = {n: member(n, x, y) for n in names}
            return pred_of(mem)

        return raw_circle_area(gs, pred)
    return area_at


def z_breaks(names):
    br = set()
    for sh in names.values():
        if sh[0] == 's':
            _, cx, cy, cz, rad = sh
            br.add(cz - rad)
            br.add(cz + rad)
        elif sh[0] == 't':
            _, cx, cy, cz, rm, rn = sh
            br.add(cz - rn)
            br.add(cz + rn)
        elif sh[0] == 'c':
            _, cx, cy, z0, z1, rad = sh
            br.add(z0)
            br.add(z1)
    return sorted(br)


def integrate(names, pred_of, nsub=8, n=16):
    br = z_breaks(names)
    area_at = make_area_fn(names, pred_of)
    xs, ws = np.polynomial.legendre.leggauss(n)
    total = 0.0
    for a, b in zip(br[:-1], br[1:]):
        if b - a < 1e-12:
            continue
        for k in range(nsub):
            lo = a + (b - a) * k / nsub
            hi = a + (b - a) * (k + 1) / nsub
            mid = 0.5 * (lo + hi)
            half = 0.5 * (hi - lo)
            for x, w in zip(xs, ws):
                total += w * half * area_at(mid + half * x)
    return total


def report(label, names, pred_of, nsubs=(4, 8, 16, 32)):
    print('==', label)
    for ns in nsubs:
        v = integrate(names, pred_of, nsub=ns)
        print('   nsub=%2d vol=%.10f' % (ns, v))


if __name__ == '__main__':
    # o7 = (s0 & s2 | s4) & ~torus
    n7 = {'s0': s0, 's2': s2, 's4': s4, 't': tor6}
    report('o7', n7, lambda m: ((m['s0'] and m['s2']) or m['s4']) and not m['t'])
    # o9 = o7 & s8.  torus is only a boundary of o7; s8 adds its circle.
    n9 = {'s0': s0, 's2': s2, 's4': s4, 't': tor6, 's8': s8}
    report('o9', n9, lambda m: (((m['s0'] and m['s2']) or m['s4']) and not m['t']) and m['s8'])
    # o11 = o9 & cylinder
    n11 = {'s0': s0, 's2': s2, 's4': s4, 't': tor6, 's8': s8, 'c': cy10}
    report('o11', n11, lambda m: ((((m['s0'] and m['s2']) or m['s4']) and not m['t']) and m['s8']) and m['c'])
