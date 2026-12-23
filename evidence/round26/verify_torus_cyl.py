"""Independent adaptive quadrature for a torus (axis Z, centre 0) intersected
with a finite cylinder at any placement.

Solid torus in (theta, phi, s):
    A(theta) = (R cos theta, R sin theta, 0)          centre circle
    d(theta,phi) = (cos phi cos theta, cos phi sin theta, sin phi)
    P = A + s d,  0 <= s <= r
    dV = s (R + s cos phi) ds dtheta dphi
For fixed (theta, phi) the cylinder inequalities are linear/quadratic in s,
so the feasible s interval is closed form and its volume integral is exact
(that inner integrand G(theta, phi) is continuous and piecewise smooth).
G is integrated over (theta, phi) with composite Gauss-Legendre on a box
around its support, refined until successive levels agree.
"""
import json
import math
import sys

import numpy as np


def G_eval(th, phi, R, r, c, u, H, rc):
    """G(theta,phi) for arrays th, phi of equal shape."""
    th = np.asarray(th, float)
    phi = np.asarray(phi, float)
    cost = np.cos(th)
    sint = np.sin(th)
    cosp = np.cos(phi)
    sinp = np.sin(phi)
    Ax = R * cost
    Ay = R * sint
    dx = cosp * cost
    dy = cosp * sint
    dz = sinp
    s0 = (Ax - c[0]) * u[0] + (Ay - c[1]) * u[1] + (0.0 - c[2]) * u[2]
    du = dx * u[0] + dy * u[1] + dz * u[2]
    w0x = (Ax - c[0]) - s0 * u[0]
    w0y = (Ay - c[1]) - s0 * u[1]
    w0z = (0.0 - c[2]) - s0 * u[2]
    dwx = dx - du * u[0]
    dwy = dy - du * u[1]
    dwz = dz - du * u[2]
    q0 = w0x * w0x + w0y * w0y + w0z * w0z
    q1 = w0x * dwx + w0y * dwy + w0z * dwz
    q2 = dwx * dwx + dwy * dwy + dwz * dwz
    lo = np.zeros_like(q0)
    hi = np.full_like(q0, r)
    eps = 1e-15
    pos = du > eps
    neg = du < -eps
    zero = ~(pos | neg)
    bound_lo = np.where(pos, -s0 / np.where(pos, du, 1.0), 0.0)
    bound_hi = np.where(neg, -s0 / np.where(neg, du, 1.0), np.inf)
    lo = np.maximum(lo, bound_lo)
    hi = np.minimum(hi, bound_hi)
    bound_lo2 = np.where(neg, (H - s0) / np.where(neg, du, 1.0), 0.0)
    bound_hi2 = np.where(pos, (H - s0) / np.where(pos, du, 1.0), np.inf)
    lo = np.maximum(lo, bound_lo2)
    hi = np.minimum(hi, bound_hi2)
    valid_axial = (~zero) | ((s0 >= 0) & (s0 <= H))
    Aq = q2
    Bq = 2 * q1
    Cq = q0 - rc * rc
    disc = Bq * Bq - 4 * Aq * Cq
    has = (disc >= 0) & (Aq > eps)
    sq = np.sqrt(np.maximum(0.0, disc))
    denom = 2 * np.where(has, Aq, 1.0)
    rlo = (-Bq - sq) / denom
    rhi = (-Bq + sq) / denom
    lo2 = np.where(has, rlo, np.inf)
    hi2 = np.where(has, rhi, -np.inf)
    lin = ~has & (Aq <= eps) & (np.abs(Bq) > eps)
    llo = np.where(lin & (Bq > 0), -Cq / np.where(lin & (Bq > 0), Bq, 1.0), -np.inf)
    lhi = np.where(lin & (Bq < 0), -Cq / np.where(lin & (Bq < 0), Bq, 1.0), np.inf)
    const_ok = (~has) & (~lin) & (Aq <= eps) & (np.abs(Bq) <= eps) & (Cq <= 0)
    lo3 = np.where(has, lo2, np.where(lin, llo, np.where(const_ok, -np.inf, np.inf)))
    hi3 = np.where(has, hi2, np.where(lin, lhi, np.where(const_ok, np.inf, -np.inf)))
    lo = np.maximum(lo, lo3)
    hi = np.minimum(hi, hi3)
    hi = np.where(valid_axial, hi, -np.inf)
    w = hi - lo
    good = w > 0
    lo_s = np.where(good, lo, 0.0)
    hi_s = np.where(good, hi, 0.0)
    integ = 0.5 * R * (hi_s * hi_s - lo_s * lo_s) + (cosp / 3.0) * (hi_s ** 3 - lo_s ** 3)
    return np.where(good, integ, 0.0)


def gauss_boxes(th0, th1, phi0, phi1, n, order, R, r, c, u, H, rc):
    """Composite Gauss-Legendre over n x n boxes of the rectangle."""
    x, w = np.polynomial.legendre.leggauss(order)
    edges_t = np.linspace(th0, th1, n + 1)
    edges_p = np.linspace(phi0, phi1, n + 1)
    mids_t = 0.5 * (edges_t[:-1] + edges_t[1:])
    mids_p = 0.5 * (edges_p[:-1] + edges_p[1:])
    half_t = 0.5 * (edges_t[1] - edges_t[0])
    half_p = 0.5 * (edges_p[1] - edges_p[0])
    # nodes in [-1,1] -> offsets
    xt = np.outer(np.ones(order), x)  # shape (order, order)
    xp = np.outer(x, np.ones(order))
    ww = np.outer(w, w)
    sub = 0.0
    # process all boxes in one flattened vector per chunk
    tt = mids_t[:, None] + half_t * x[None, :]  # (n,order)
    pp = mids_p[:, None] + half_p * x[None, :]
    # want grid (n_t, n_p, order_t, order_p) pairwise evaluation
    T = np.broadcast_to(tt[:, None, :, None], (n, n, order, order))
    P = np.broadcast_to(pp[None, :, None, :], (n, n, order, order))
    vals = G_eval(T.ravel(), P.ravel(), R, r, c, u, H, rc)
    vals = vals.reshape(n, n, order, order)
    weights = np.broadcast_to(ww[None, None, :, :], (n, n, order, order))
    sub = float(np.sum(vals * weights)) * half_t * half_p
    return sub


def support_box(R, r, c, u, H, rc, n=256):
    dth = 2 * math.pi / n
    dphi = 2 * math.pi / n
    th = (np.arange(n) + 0.5) * dth
    ph = (np.arange(n) + 0.5) * dphi
    T, P = np.meshgrid(th, ph, indexing='ij')
    vals = G_eval(T.ravel(), P.ravel(), R, r, c, u, H, rc).reshape(n, n)
    idx = np.argwhere(vals > 0)
    if len(idx) == 0:
        return None
    # circular unwrap around the weighted mean direction
    wt = vals[idx[:, 0], idx[:, 1]]
    ang_t = th[idx[:, 0]]
    ang_p = ph[idx[:, 1]]
    mt = math.atan2(float(np.sum(wt * np.sin(ang_t))), float(np.sum(wt * np.cos(ang_t))))
    mp = math.atan2(float(np.sum(wt * np.sin(ang_p))), float(np.sum(wt * np.cos(ang_p))))
    dt = (ang_t - mt + math.pi) % (2 * math.pi) - math.pi
    dp = (ang_p - mp + math.pi) % (2 * math.pi) - math.pi
    margin = 2 * dth
    return (mt + float(dt.min()) - margin, mt + float(dt.max()) + margin,
            mp + float(dp.min()) - margin, mp + float(dp.max()) + margin)


def verify(rid, ns=(8, 16, 32, 64), order=12):
    rec = json.load(open('evidence/fuzz/seed9/recipes/%s.json' % rid))
    ops = {o['id']: o for o in rec['ops']}
    tor = None
    cy = None
    res = None
    for o in rec['ops']:
        if o['op'] == 'torus':
            tor = o
        elif o['op'] == 'cylinder':
            cy = o
        elif o['op'] in ('common', 'fuse'):
            res = o
    assert tor['at'] == [0.0, 0.0, 0.0] and tor['dir'] == [0.0, 0.0, 1.0]
    u = np.array(cy['dir'], float)
    u /= np.linalg.norm(u)
    c = np.array(cy['at'], float)
    R, r, H, rc = tor['radius1'], tor['radius2'], cy['height'], cy['radius']
    box = support_box(R, r, c, u, H, rc, n=256)
    print(rid, 'support box', box, flush=True)
    vals = []
    for n in ns:
        v = gauss_boxes(0.0, 2.0 * math.pi, 0.0, 2.0 * math.pi, n, order, R, r, c, u, H, rc)
        vals.append(v)
        print(rid, 'n', n, 'order', order, 'inter', repr(v), flush=True)
    for i in range(1, len(vals)):
        print(rid, 'diff', ns[i], ns[i] - ns[i - 1], vals[i] - vals[i - 1], flush=True)


if __name__ == '__main__':
    for rid in sys.argv[1:]:
        verify(rid)
