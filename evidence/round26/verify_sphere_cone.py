import numpy as np, math, json

def gauss(n):
    x, w = np.polynomial.legendre.leggauss(n)
    return x, w

def composite_nodes(a, b, panels, order):
    x, w = gauss(order)
    edges = np.linspace(a, b, panels + 1)
    nodes = []
    weights = []
    for l, r in zip(edges[:-1], edges[1:]):
        mid = 0.5*(l+r); half = 0.5*(r-l)
        nodes.append(mid + half*x)
        weights.append(half*w)
    return np.concatenate(nodes), np.concatenate(weights)

def sphere_cone_common(Rs, c0, u, H, r1, r2, ps=64, os=8, pp=64, op=8):
    u = np.array(u, float); u /= np.linalg.norm(u)
    ref = np.array([1.0, 0.0, 0.0]) if abs(u[0]) < 0.8 else np.array([0.0, 1.0, 0.0])
    e1 = np.cross(u, ref); e1 /= np.linalg.norm(e1)
    e2 = np.cross(u, e1)
    ss, ws = composite_nodes(0.0, H, ps, os)
    phis, wphi = composite_nodes(0.0, 2*math.pi, pp, op)
    cosphi = np.cos(phis); sinphi = np.sin(phis)
    # shape (Ns, Nphi)
    cs = c0[None, :] + ss[:, None]*u[None, :]
    rs = r1 + (r2 - r1) * ss / H
    # a = c . ephi = (c.e1) cos + (c.e2) sin
    a = (cs @ e1)[:, None] * cosphi[None, :] + (cs @ e2)[:, None] * sinphi[None, :]
    b = np.sum(cs*cs, axis=1)[:, None] - Rs*Rs
    disc = a*a - b
    root = np.sqrt(np.maximum(0.0, disc))
    lo = np.maximum(0.0, -a - root)
    hi = np.minimum(rs[:, None], -a + root)
    width = np.maximum(0.0, hi - lo)
    area_phi = 0.5 * (hi*hi - lo*lo) * (width > 0)
    area = area_phi @ wphi
    vol = float(np.dot(ws, area))
    return vol

if __name__ == '__main__':
    R = json.load(open('evidence/fuzz/seed9/recipes/s9_0527.json'))
    body = R['ops'][0]; tool = R['ops'][1]
    Rs = body['radius']
    c0 = np.array(tool['at'], float)
    u = np.array(tool['dir'], float)
    H = tool['height']; r1 = tool['radius1']; r2 = tool['radius2']
    for ps, os, pp, op in [(32, 8, 32, 8), (64, 8, 64, 8), (96, 8, 96, 8), (128, 8, 128, 8)]:
        v = sphere_cone_common(Rs, c0, u, H, r1, r2, ps, os, pp, op)
        print(ps, pp, repr(v))
