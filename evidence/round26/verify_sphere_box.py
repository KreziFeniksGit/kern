import numpy as np, math

def rod(axis, deg):
    a = np.array(axis, float); a /= np.linalg.norm(a)
    th = math.radians(deg); c = math.cos(th); s = math.sin(th); x, y, z = a
    return np.array([
        [c + x*x*(1-c), x*y*(1-c) - z*s, x*z*(1-c) + y*s],
        [y*x*(1-c) + z*s, c + y*y*(1-c), y*z*(1-c) - x*s],
        [z*x*(1-c) - y*s, z*y*(1-c) + x*s, c + z*z*(1-c)],
    ])

R = rod([-0.66591327, -0.41988902, 0.616646356], 55.7876)
ax, ay, az = 21.2737/2, 17.7245/2, 16.5148/2
c_local = R.T @ np.array([1.949, -2.6949, -1.3285])
Rs = 7.0659
print('center local', c_local, 'half', ax, ay, az)

def gauss(n):
    x, w = np.polynomial.legendre.leggauss(n)
    return x, w

def circle_rect_area(r, cx, cy, ax, ay, n=96):
    if r <= 0:
        return 0.0
    lo = max(-1.0, min(1.0, (-ay - cy) / r))
    hi = max(-1.0, min(1.0, (ay - cy) / r))
    if hi <= lo:
        return 0.0
    t0 = math.asin(lo); t1 = math.asin(hi)
    cuts = [t0, t1]
    for xb in (-ax, ax):
        d = (xb - cx) / r
        if -1 < d < 1:
            for tt in (math.acos(d), -math.acos(d)):
                if t0 < tt < t1:
                    cuts.append(tt)
    cuts = sorted(cuts)
    x, w = gauss(n)
    total = 0.0
    for a, b in zip(cuts, cuts[1:]):
        if b - a < 1e-15:
            continue
        mid = (a + b) / 2; half = (b - a) / 2
        ts = mid + half * x
        wts = half * w
        rad = r * np.cos(ts)
        xl = np.maximum(-ax, cx - rad)
        xr = np.minimum(ax, cx + rad)
        width = np.maximum(0.0, xr - xl)
        total += np.sum(wts * width * rad)
    return total

def intersection_volume(nout=64, nin=96):
    zlo = max(-az, c_local[2] - Rs); zhi = min(az, c_local[2] + Rs)
    if zhi <= zlo:
        return 0.0
    p0 = math.asin(max(-1.0, min(1.0, (zlo - c_local[2]) / Rs)))
    p1 = math.asin(max(-1.0, min(1.0, (zhi - c_local[2]) / Rs)))
    cuts = [p0, p1]
    if p0 < 0 < p1:
        cuts.append(0.0)
    cuts = sorted(set(cuts))
    x, w = gauss(nout)
    total = 0.0
    for a, b in zip(cuts, cuts[1:]):
        if b - a < 1e-15:
            continue
        mid = (a + b) / 2; half = (b - a) / 2
        ps = mid + half * x
        wts = half * w
        r = Rs * np.cos(ps)
        for ri, wi in zip(r, wts):
            total += wi * ri * circle_rect_area(ri, c_local[0], c_local[1], ax, ay, nin)
    return total

Vbox = (2*ax) * (2*ay) * (2*az)
Vs = 4/3 * math.pi * Rs**3
for n in [32, 64, 96, 128]:
    v = intersection_volume(n, n)
    print(n, 'inter', repr(v), 'union', repr(Vbox + Vs - v))
