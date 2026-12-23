"""Independent volume of the two seed-63 cone breakout cuts.

The plate is a vertical extrusion of a rectangle and the cone axis is
horizontal, so the removed volume is the integral over the footprint of the
disk chord length.  No kernel code is involved.
"""
import math
import numpy as np


def integrate(uspan, vspan, radius_at, centre, nu=4000, nv=4000):
    """Integral of 2*sqrt(r(v)^2-(u-c)^2) over the rectangle."""
    u0, u1 = uspan
    v0, v1 = vspan
    du = (u1 - u0) / nu
    dv = (v1 - v0) / nv
    u = u0 + (np.arange(nu) + 0.5) * du
    v = v0 + (np.arange(nv) + 0.5) * dv
    r = radius_at(v)              # (nv,)
    h = np.sqrt(np.maximum(r[:, None] ** 2 - (u[None, :] - centre) ** 2, 0.0))
    return float(np.sum(2.0 * h) * du * dv)


# p63_00006: local square [0,30]^2, axis line u=26.5, v from -1 to 31,
# radius 2 at v=-1 growing to 5.5 at v=31.
def case06():
    t = 13.5
    total = 30.0 * 30.0 * t
    removed = integrate((0.0, 30.0), (0.0, 30.0),
                        lambda v: 2.0 + 3.5 * (v + 1.0) / 32.0,
                        26.5)
    return total, removed, total - removed


# p63_00017: local rectangle u in [0,35], v in [-25,0], axis line v=-22,
# u from -1 to 36, radius 1 at u=-1 growing to 4 at u=36.
def case17():
    t = 10.5
    total = 35.0 * 25.0 * t
    # Here the axis runs along u, so the perpendicular coordinate is v.
    removed = integrate((-25.0, 0.0), (0.0, 35.0),
                        lambda v: 1.0 + 3.0 * (v + 1.0) / 37.0,
                        -22.0)
    return total, removed, total - removed


for name, fn, kern, occt in [
    ("p63_00006", case06, 10815.21605231679, 10811.488009620289),
    ("p63_00017", case17, 8444.45466, 8440.48551),
]:
    total, removed, v = fn()
    print(f"{name}: plate {total:.6f} removed {removed:.6f} volume {v:.6f}")
    print(f"   kern {kern:.6f} (diff {kern - v:+.6f})  "
          f"occt {occt:.6f} (diff {occt - v:+.6f})")
