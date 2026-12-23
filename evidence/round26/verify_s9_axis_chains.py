"""Independent volume of axis-aligned primitive boolean chains.

All primitives in the eight unproven seed-9 cases are axis-aligned about Z:
boxes, cylinders, cones, spheres and tori.  At fixed z each primitive slice is
a rectangle, disk or annulus.  For fixed y, every primitive contributes a
union of x-intervals whose endpoints are either vertical lines (boxes) or
circle arcs (x = xc + sign * sqrt(r^2 - (y-yc)^2)).  Splitting y at the
extrema and pairwise intersections of those arcs/lines keeps the x-order and
the boolean occupation fixed on each subinterval, so the slice area A(z) is
the exact sum of analytic circle/line antiderivatives.  The volume is then
integral A(z) dz by adaptive Gauss-Legendre at high order.

This uses only the recipe JSON and analytic primitive geometry, independent of
kern and FreeCAD/OCC.

Run from the repository root with no arguments to verify the eight unproven
seed-9 near-miss cases and write `verify_s9_axis_chains.json`; pass recipe
paths to print a single volume instead.
"""
import json
import math
import sys
import time

import numpy as np

UNPROVEN = ['s9_0265', 's9_0451', 's9_1206', 's9_1819',
            's9_1998', 's9_2032', 's9_2403', 's9_2766']


class Prim:
    def __init__(self, op):
        self.op = op
        self.kind = op['op']
        self.id = op['id']
        self.at = [float(v) for v in op['at']]
        if self.kind == 'box':
            sx, sy, sz = [float(v) for v in op['size']]
            self.x0, self.y0, self.z0 = self.at
            self.x1, self.y1, self.z1 = self.x0 + sx, self.y0 + sy, self.z0 + sz
        elif self.kind == 'cylinder':
            self.radius = float(op['radius'])
            self.height = float(op['height'])
            self.x0, self.y0, self.z0 = self.at
            self.z1 = self.z0 + self.height
        elif self.kind == 'cone':
            self.r1 = float(op['radius1'])
            self.r2 = float(op['radius2'])
            self.height = float(op['height'])
            self.x0, self.y0, self.z0 = self.at
            self.z1 = self.z0 + self.height
        elif self.kind == 'sphere':
            self.radius = float(op['radius'])
            self.x0, self.y0, self.z0 = self.at
        elif self.kind == 'torus':
            self.R = float(op['radius1'])
            self.r = float(op['radius2'])
            self.x0, self.y0, self.z0 = self.at
        else:
            raise ValueError('unsupported primitive %r' % self.kind)
        direction = op.get('dir', [0.0, 0.0, 1.0])
        if [float(v) for v in direction] != [0.0, 0.0, 1.0]:
            raise ValueError('non-Z primitive direction %r' % direction)

    def z_span(self):
        if self.kind == 'sphere':
            return (self.z0 - self.radius, self.z0 + self.radius)
        if self.kind == 'torus':
            return (self.z0 - self.r, self.z0 + self.r)
        return (self.z0, self.z1)

    def inside(self, x, y, z):
        k = self.kind
        if k == 'box':
            return (self.x0 <= x <= self.x1 and self.y0 <= y <= self.y1
                    and self.z0 <= z <= self.z1)
        if k == 'cylinder':
            if not (self.z0 <= z <= self.z1):
                return False
            return (x - self.x0) ** 2 + (y - self.y0) ** 2 <= self.radius ** 2
        if k == 'cone':
            if not (self.z0 <= z <= self.z1):
                return False
            r = self.r1 + (self.r2 - self.r1) * (z - self.z0) / self.height
            return (x - self.x0) ** 2 + (y - self.y0) ** 2 <= r * r
        if k == 'sphere':
            return ((x - self.x0) ** 2 + (y - self.y0) ** 2
                    + (z - self.z0) ** 2 <= self.radius ** 2)
        if k == 'torus':
            rho2 = (x - self.x0) ** 2 + (y - self.y0) ** 2
            return (math.sqrt(rho2) - self.R) ** 2 + (z - self.z0) ** 2 <= self.r ** 2
        raise AssertionError

    def slice_geometry(self, z):
        """Return the slice at height z: ('rect', x0,y0,x1,y1),
        ('disk', xc,yc,r) or ('annulus', xc,yc,outer,inner)."""
        k = self.kind
        if k == 'box':
            if self.z0 <= z <= self.z1:
                return ('rect', self.x0, self.y0, self.x1, self.y1)
            return None
        if k == 'cylinder':
            if self.z0 <= z <= self.z1:
                return ('disk', self.x0, self.y0, self.radius)
            return None
        if k == 'cone':
            if self.z0 <= z <= self.z1:
                r = self.r1 + (self.r2 - self.r1) * (z - self.z0) / self.height
                if r <= 0.0:
                    return None
                return ('disk', self.x0, self.y0, r)
            return None
        if k == 'sphere':
            dz = z - self.z0
            if abs(dz) <= self.radius:
                r = math.sqrt(max(0.0, self.radius ** 2 - dz ** 2))
                if r > 0.0:
                    return ('disk', self.x0, self.y0, r)
            return None
        if k == 'torus':
            dz = z - self.z0
            if abs(dz) <= self.r:
                s = math.sqrt(max(0.0, self.r ** 2 - dz ** 2))
                outer = self.R + s
                inner = max(0.0, self.R - s)
                if outer > 0.0:
                    return ('annulus', self.x0, self.y0, outer, inner)
            return None
        raise AssertionError


class Chain:
    def __init__(self, recipe):
        self.ops = {}
        self.prims = {}
        self.order = []
        for op in recipe['ops']:
            self.ops[op['id']] = op
            if op['op'] in ('box', 'cylinder', 'cone', 'sphere', 'torus'):
                self.prims[op['id']] = Prim(op)
                self.order.append(op['id'])
        self.result = recipe['result']

    def inside_expr(self, expr_id, x, y, z):
        op = self.ops[expr_id]
        k = op['op']
        if k in ('box', 'cylinder', 'cone', 'sphere', 'torus'):
            return self.prims[expr_id].inside(x, y, z)
        base = self.inside_expr(op['base'], x, y, z)
        tools = op.get('tools', [])
        if k == 'fuse':
            for t in tools:
                if self.inside_expr(t, x, y, z):
                    return True
            return base
        if k == 'cut':
            if not base:
                return False
            for t in tools:
                if self.inside_expr(t, x, y, z):
                    return False
            return True
        if k == 'common':
            if not base:
                return False
            for t in tools:
                if not self.inside_expr(t, x, y, z):
                    return False
            return True
        raise ValueError('unsupported boolean %r' % k)

    def inside(self, x, y, z):
        return self.inside_expr(self.result, x, y, z)

    def z_extents(self):
        spans = [self.prims[p].z_span() for p in self.order]
        return min(a for a, _ in spans), max(b for _, b in spans)

    @staticmethod
    def arc_antiderivative(r, ya, yb, yc):
        """Integral of sqrt(r^2 - (y-yc)^2) dy from ya to yb."""
        def F(u):
            u = max(-r, min(r, u))
            # Snap endpoints that differ from +-r only by the rounding of
            # (yc +- r) - yc; asin'(+-1) would otherwise amplify 1 ulp.
            if r - abs(u) <= 1e-12 * r:
                u = math.copysign(r, u)
            root = math.sqrt(max(0.0, (r - u) * (r + u)))
            return 0.5 * (u * root + r * r * math.asin(max(-1.0, min(1.0, u / r))))
        return F(yb - yc) - F(ya - yc)

    def slice_area(self, z):
        geoms = []
        circles = []      # (xc, yc, r)
        lines = []        # (x, y0, y1) vertical box sides
        ylo = float('inf')
        yhi = float('-inf')
        for pid in self.order:
            prim = self.prims[pid]
            g = prim.slice_geometry(z)
            if g is None:
                geoms.append(None)
                continue
            geoms.append(g)
            if g[0] == 'rect':
                _, x0, y0, x1, y1 = g
                circles.append((x0, y0, 0.0, 'rect'))
                ylo, yhi = min(ylo, y0), max(yhi, y1)
                lines.append((x0, y0, y1))
                lines.append((x1, y0, y1))
            elif g[0] == 'disk':
                _, xc, yc, r = g
                circles.append((xc, yc, r, 'circle'))
                ylo, yhi = min(ylo, yc - r), max(yhi, yc + r)
            elif g[0] == 'annulus':
                _, xc, yc, outer, inner = g
                circles.append((xc, yc, outer, 'circle'))
                if inner > 0.0:
                    circles.append((xc, yc, inner, 'circle'))
                ylo, yhi = min(ylo, yc - outer), max(yhi, yc + outer)
        if ylo >= yhi:
            return 0.0

        # All y breakpoints: extrema, rectangle sides, circle/line intersections.
        pts = [ylo, yhi]
        for g in geoms:
            if g is None:
                continue
            if g[0] == 'rect':
                _, _, y0, _, y1 = g
                pts.extend([y0, y1])
            elif g[0] in ('disk', 'annulus'):
                yc = g[2]
                outer = g[3] if g[0] == 'annulus' else g[3]
                pts.extend([yc - outer, yc + outer])
                if g[0] == 'annulus' and g[4] > 0.0:
                    pts.extend([yc - g[4], yc + g[4]])
        real_circles = [(xc, yc, r) for (xc, yc, r, kind) in circles if kind == 'circle' and r > 0.0]
        for i in range(len(real_circles)):
            x1, y1, r1 = real_circles[i]
            for j in range(i + 1, len(real_circles)):
                x2, y2, r2 = real_circles[j]
                dx, dy = x2 - x1, y2 - y1
                d2 = dx * dx + dy * dy
                if d2 == 0.0:
                    continue
                d = math.sqrt(d2)
                if d > r1 + r2 or d < abs(r1 - r2):
                    continue
                a = (r1 * r1 - r2 * r2 + d2) / (2.0 * d)
                h2 = r1 * r1 - a * a
                if h2 < 0.0:
                    continue
                h = math.sqrt(max(0.0, h2))
                px = x1 + a * dx / d
                py = y1 + a * dy / d
                pts.append(py + h * dx / d)
                pts.append(py - h * dx / d)
        for xv, ly0, ly1 in lines:
            for xc, yc, r in real_circles:
                dx = xv - xc
                if abs(dx) <= r:
                    dy = math.sqrt(max(0.0, r * r - dx * dx))
                    if ly0 - 1e-12 <= yc + dy <= ly1 + 1e-12:
                        pts.append(yc + dy)
                    if ly0 - 1e-12 <= yc - dy <= ly1 + 1e-12:
                        pts.append(yc - dy)

        pts = sorted(p for p in pts if ylo - 1e-12 <= p <= yhi + 1e-12)
        merged = []
        tol = 1e-13 * max(1.0, abs(ylo), abs(yhi))
        for p in pts:
            if not merged or p - merged[-1] > tol:
                merged.append(p)

        area = 0.0
        for ya, yb in zip(merged, merged[1:]):
            if yb - ya <= tol:
                continue
            ym = 0.5 * (ya + yb)
            # Boundary endpoints at ym, each carrying a curve key for exact
            # integration over [ya, yb].
            endpoints = []
            for pid, g in zip(self.order, geoms):
                if g is None:
                    continue
                prim = self.prims[pid]
                if g[0] == 'rect':
                    _, x0, y0, x1, y1 = g
                    if y0 <= ym <= y1:
                        endpoints.append((x0, ('line', x0)))
                        endpoints.append((x1, ('line', x1)))
                elif g[0] == 'disk':
                    _, xc, yc, r = g
                    dy = ym - yc
                    if abs(dy) < r:
                        dx = math.sqrt(max(0.0, r * r - dy * dy))
                        endpoints.append((xc - dx, ('circle', xc, yc, r, -1)))
                        endpoints.append((xc + dx, ('circle', xc, yc, r, +1)))
                elif g[0] == 'annulus':
                    _, xc, yc, outer, inner = g
                    dy = ym - yc
                    if abs(dy) < outer:
                        dxo = math.sqrt(max(0.0, outer * outer - dy * dy))
                        if inner > 0.0 and abs(dy) < inner:
                            dxi = math.sqrt(max(0.0, inner * inner - dy * dy))
                            endpoints.append((xc - dxo, ('circle', xc, yc, outer, -1)))
                            endpoints.append((xc - dxi, ('circle', xc, yc, inner, -1)))
                            endpoints.append((xc + dxi, ('circle', xc, yc, inner, +1)))
                            endpoints.append((xc + dxo, ('circle', xc, yc, outer, +1)))
                        else:
                            endpoints.append((xc - dxo, ('circle', xc, yc, outer, -1)))
                            endpoints.append((xc + dxo, ('circle', xc, yc, outer, +1)))
            if len(endpoints) < 2:
                continue
            endpoints.sort(key=lambda item: item[0])
            coeff = {}
            for k in range(len(endpoints) - 1):
                xa, ca = endpoints[k]
                xb, cb = endpoints[k + 1]
                if xb - xa <= tol:
                    continue
                if self.inside(0.5 * (xa + xb), ym, z):
                    coeff[ca] = coeff.get(ca, 0) - 1
                    coeff[cb] = coeff.get(cb, 0) + 1
            for key, c in coeff.items():
                if c == 0:
                    continue
                if key[0] == 'line':
                    area += c * key[1] * (yb - ya)
                else:
                    _, xc, yc, r, sign = key
                    integral = xc * (yb - ya) + sign * self.arc_antiderivative(r, ya, yb, yc)
                    area += c * integral
        return area

    def volume(self, rel=1e-10, abs_tol=1e-10, order_lo=8, order_hi=16, max_depth=24):
        zlo, zhi = self.z_extents()
        cuts = [zlo, zhi]
        for pid in self.order:
            a, b = self.prims[pid].z_span()
            cuts.extend([a, b])
        cuts = sorted(c for c in cuts if zlo <= c <= zhi)
        merged = [cuts[0]]
        for c in cuts[1:]:
            if c - merged[-1] > 1e-13 * max(1.0, abs(zlo), abs(zhi)):
                merged.append(c)
        x_lo, w_lo = np.polynomial.legendre.leggauss(order_lo)
        x_hi, w_hi = np.polynomial.legendre.leggauss(order_hi)
        evals = [0]

        def gauss(ya, yb, nodes, weights):
            # Sine map clusters nodes at both ends of the z panel and turns
            # sqrt(z-a) / sqrt(b-z) torus edge behaviour into a smooth integrand.
            mid = 0.5 * (ya + yb)
            half = 0.5 * (yb - ya)
            total = 0.0
            for x, w in zip(nodes, weights):
                t = float(x) * (math.pi / 2.0)
                z = mid + half * math.sin(t)
                total += w * self.slice_area(z) * math.cos(t)
            evals[0] += len(nodes)
            return total * half * (math.pi / 2.0)

        def adapt(ya, yb, depth):
            lo = gauss(ya, yb, x_lo, w_lo)
            hi = gauss(ya, yb, x_hi, w_hi)
            err = abs(hi - lo)
            if depth >= max_depth or err <= max(abs_tol, rel * abs(hi)):
                if err > max(abs_tol, rel * abs(hi)) and depth >= max_depth:
                    print('WARNING depth limit at [%r,%r] err=%r' % (ya, yb, err), file=sys.stderr)
                return hi
            ym = 0.5 * (ya + yb)
            return adapt(ya, ym, depth + 1) + adapt(ym, yb, depth + 1)

        total = 0.0
        for ya, yb in zip(merged, merged[1:]):
            total += adapt(ya, yb, 0)
        return total, evals[0]


def verify():
    """Check the eight unproven seed-9 cases against kern and FreeCAD."""
    kern = json.load(open('evidence/fuzz/seed9/kern.json', encoding='utf-8'))
    fc = json.load(open('evidence/fuzz/seed9/fc.json', encoding='utf-8'))
    rows = {}
    for rid in UNPROVEN:
        rec = json.load(open('evidence/fuzz/seed9/recipes/%s.json' % rid, encoding='utf-8'))
        started = time.time()
        volume, evals = Chain(rec).volume(rel=1e-10, abs_tol=1e-10, max_depth=20)
        loose, _ = Chain(rec).volume(rel=1e-9, abs_tol=1e-9, max_depth=20)
        kv = float(kern[rid]['obj']['volume'])
        fv = float(fc[rid]['volume'])
        ka = float(kern[rid]['obj']['area'])
        fa = float(fc[rid]['area'])
        row = {
            'independent_volume': float(volume),
            'independent_loose_volume': float(loose),
            'independent_change': float(loose - volume),
            'evals': evals,
            'seconds': time.time() - started,
            'kern_volume': kv,
            'freecad_volume': fv,
            'kern_vs_independent_rel': (kv - volume) / volume,
            'freecad_vs_independent_rel': (fv - volume) / volume,
            'kern_area': ka,
            'freecad_area': fa,
            'area_rel': (ka - fa) / fa,
            'verdict': 'kern matches independent' if abs((kv - volume) / volume) < 1e-7
                       else 'kern differs',
        }
        rows[rid] = row
        print('%s ind=%.15f change=%.3g evals=%d %.2fs | kern %+.3g FC %+.3g | area %+.3g' % (
            rid, volume, loose - volume, evals, time.time() - started,
            row['kern_vs_independent_rel'], row['freecad_vs_independent_rel'],
            row['area_rel']), flush=True)
    # Cross-check the method on s9_1702, whose volume was already confirmed by
    # the separate cone/cylinder analytic derivation in round 26.
    rec = json.load(open('evidence/fuzz/seed9/recipes/s9_1702.json', encoding='utf-8'))
    cross, evals = Chain(rec).volume(rel=1e-10, abs_tol=1e-10, max_depth=20)
    rows['_cross_check_s9_1702'] = {
        'independent_volume': float(cross),
        'evals': evals,
        'kern_volume': float(kern['s9_1702']['obj']['volume']),
        'freecad_volume': float(fc['s9_1702']['volume']),
        'note': 'existing analytic cone/cylinder result matches kern; FC off 0.0156',
    }
    print('cross-check s9_1702 ind=%.15f kern=%+.3g FC=%+.3g' % (
        cross,
        (kern['s9_1702']['obj']['volume'] - cross) / cross,
        (fc['s9_1702']['volume'] - cross) / cross), flush=True)
    with open('evidence/round26/verify_s9_axis_chains.json', 'w', encoding='utf-8', newline='\n') as f:
        json.dump(rows, f, indent=2)
        f.write('\n')


def main():
    if len(sys.argv) > 1:
        path = sys.argv[1]
        rec = json.load(open(path, encoding='utf-8'))
        volume, evals = Chain(rec).volume()
        print('volume %.15f evals %d' % (volume, evals))
    else:
        verify()


if __name__ == '__main__':
    main()
