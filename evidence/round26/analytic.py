"""Independent closed-form checks for the two FC-invalid chamfer variants.

Run: python evidence/round26/analytic.py
Writes analytic_checks.json and prints the tables.  No FreeCAD needed.

The chamfer on the top rim of a cylinder of radius R, height H, distance d:
  d <= R: the chamfer is the 45-degree cone through (r=R-d, z=H) and
          (r=R, z=H-d); remaining = cylinder(R, H-d) + frustum(R -> R-d, d).
  d > R : the same 45-degree plane r + z = H - d + R crosses the axis at
          z = H - d + R (< H), so the whole top face is removed and the
          remaining solid is cylinder(R, H-d) + cone(R, height R).
kern instead builds cylinder(R, H-d) + frustum(R -> |R-d|, d) for every d,
which is a funnel with the wrong slope whenever d > R.
"""
import json
import math
import os
import subprocess
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
if not os.path.exists(KERN):
    KERN = os.path.join(ROOT, 'target', 'release', 'kern')
PI = math.pi


def cyl_exact(R, H, d):
    if d <= R:
        vol = PI * R * R * (H - d) + PI * d / 3.0 * (R * R + R * (R - d) + (R - d) ** 2)
        # bottom disk + cylinder wall + frustum wall (slant length d*sqrt(2))
        area = PI * R * R + 2 * PI * R * (H - d) + PI * (R + (R - d)) * (d * math.sqrt(2.0)) + PI * (R - d) ** 2
    else:
        vol = PI * R * R * (H - d) + PI * R ** 3 / 3.0
        area = PI * R * R + 2 * PI * R * (H - d) + PI * R * (R * math.sqrt(2.0))
    return vol, area


def kern_measure(rec):
    fd, path = tempfile.mkstemp(suffix='.json', prefix='kern_analytic_')
    os.close(fd)
    try:
        with open(path, 'w', encoding='utf-8') as f:
            json.dump(rec, f)
        cp = subprocess.run([KERN, 'measure', path, '--json'], cwd=ROOT, capture_output=True,
                            text=True, encoding='utf-8', errors='replace', timeout=60)
        obj = None
        for line in reversed((cp.stdout or '').splitlines()):
            line = line.strip()
            if line.startswith('{'):
                obj = json.loads(line)
                break
        return cp.returncode, obj
    finally:
        try:
            os.remove(path)
        except OSError:
            pass


def cyl_probe(d):
    rec = {'ops': [
        {'id': 'c', 'op': 'cylinder', 'radius': 6.0, 'height': 10.0, 'line': 1},
        {'id': 's', 'op': 'chamfer', 'base': 'c', 'distance': float(d),
         'edges': [{'near': [6.0, 0.0, 10.0]}], 'line': 2}],
        'result': 's'}
    rc, obj = kern_measure(rec)
    ev, ea = cyl_exact(6.0, 10.0, float(d))
    out = {'d': d, 'kern_returncode': rc, 'exact_volume': ev, 'exact_area': ea}
    if obj and obj.get('ok'):
        out['kern_ok'] = True
        out['kern_volume'] = obj['volume']
        out['kern_area'] = obj['area']
        out['volume_rel_vs_exact'] = abs(obj['volume'] - ev) / ev
        out['area_rel_vs_exact'] = abs(obj['area'] - ea) / ea
    else:
        out['kern_ok'] = False
        out['kern_error'] = (obj or {}).get('error') or {'message': (obj or {}).get('message') or 'no output'}
    return out, rec


def shaft_exact(d, lower_r=10.0, lower_h=20.0, upper_r=6.0, upper_h=30.0, fillet_r=2.0):
    # lower cylinder z 0..lower_h; upper cylinder z lower_h..lower_h+upper_h; fillet at neck
    vlower = PI * lower_r ** 2 * lower_h
    vupper = PI * upper_r ** 2 * upper_h
    # fillet ring volume: pi * int_0^fr ((r0+fr - sqrt(fr^2-u^2))^2 - r0^2) du
    n = 400000
    s = 0.0
    for i in range(n):
        u = (i + 0.5) * fillet_r / n
        ra = upper_r + fillet_r - math.sqrt(fillet_r ** 2 - u * u)
        s += (ra * ra - upper_r * upper_r)
    vfil = PI * s * fillet_r / n
    if d <= upper_r:
        rem = PI * upper_r ** 2 * (upper_h - d) + PI * d / 3.0 * (upper_r ** 2 + upper_r * (upper_r - d) + (upper_r - d) ** 2)
    else:
        rem = PI * upper_r ** 2 * (upper_h - d) + PI * upper_r ** 3 / 3.0
    # rem is the remaining upper-cylinder volume; removed = vupper - rem
    return vlower + vfil + rem, vfil


def collar_numeric(depth=7.5, hr=10.0, Ro=15.0, Ri=8.0, H=20.0, n=800, m=800):
    vol = PI * (Ro * Ro - Ri * Ri) * H
    x0 = Ro - depth
    tot = 0.0
    for i in range(n):
        x = x0 + (i + 0.5) * depth / n
        yc = math.sqrt(max(0.0, Ro * Ro - x * x))
        for j in range(m):
            z = (j + 0.5) * H / m
            w = math.sqrt(max(0.0, hr * hr - (z - H / 2.0) ** 2))
            a = min(w, yc)
            lo = 0.0
            if abs(x) < Ri:
                b = math.sqrt(Ri * Ri - x * x)
                if b >= a:
                    continue
                lo = b
            tot += 2.0 * (a - lo)
    removed = 2.0 * tot * depth / n * H / m
    return vol - removed


def main():
    out = {'cylinder_probes': [], 'shaft': {}, 'collar': {}}
    for d in (5, 7, 8, 9):
        row, rec = cyl_probe(d)
        out['cylinder_probes'].append(row)
        if d in (7, 8, 9):
            path = os.path.join(HERE, 'repros', 'min_chamfer_distance_exceeds_radius_cyl_r6_d%d.json' % d)
            with open(path, 'w', encoding='utf-8', newline='\n') as f:
                json.dump(rec, f, indent=1)
                f.write('\n')
        print('cyl R6 H10 d=%s: kern %s vol %s exact %.6f (diff %s) area exact %.6f' % (
            d, row.get('kern_ok'), ('%.6f' % row['kern_volume']) if row.get('kern_ok') else row.get('kern_error'),
            row['exact_volume'], ('%+.3f%%' % (100 * row['volume_rel_vs_exact'])) if row.get('kern_ok') else '-',
            row['exact_area']))
    # shaft: kern values from raw rows
    rows = [json.loads(l) for l in open(os.path.join(HERE, 'raw', 'round22.jsonl'), encoding='utf-8') if l.strip()]
    for d in (1, 5, 8):
        ex, vfil = shaft_exact(float(d))
        k = next(r for r in rows if r['name'] == 'w22_blend_stepped_shaft_fillet_chamfer'
                 and r['param'] == 'chamfer_d' and r['value'] == d)
        out['shaft'][str(d)] = {
            'exact_volume': ex, 'fillet_volume': vfil,
            'kern_volume': k.get('kern_volume'), 'kern_area': k.get('kern_area'),
            'fc_volume': (k.get('fc') or {}).get('volume'), 'fc_valid': (k.get('fc') or {}).get('valid'),
            'volume_rel_vs_exact': (abs(k['kern_volume'] - ex) / ex) if k.get('kern_volume') else None,
        }
        print('shaft chamfer_d=%s exact %.6f kern %s (diff %s) fc %s valid=%s' % (
            d, ex, k.get('kern_volume'),
            ('%+.3f%%' % (100 * abs(k['kern_volume'] - ex) / ex)) if k.get('kern_volume') else '-',
            (k.get('fc') or {}).get('volume'), (k.get('fc') or {}).get('valid')))
    # collar hole_d=20
    rows24 = [json.loads(l) for l in open(os.path.join(HERE, 'raw', 'round24.jsonl'), encoding='utf-8') if l.strip()]
    k20 = next(r for r in rows24 if r['name'] == 'w24_curved_collar_cross_holes'
               and r['param'] == 'hole_d' and r['value'] == 20)
    ex20 = collar_numeric()
    out['collar'] = {'exact_volume_numeric': ex20, 'kern_volume': k20.get('kern_volume'),
                     'fc_volume': (k20.get('fc') or {}).get('volume'), 'fc_valid': (k20.get('fc') or {}).get('valid'),
                     'kern_rel_vs_exact': abs(k20['kern_volume'] - ex20) / ex20}
    print('collar hole_d=20 numeric exact %.4f kern %.4f (diff %.4f%%) fc %.4f valid=%s' % (
        ex20, k20['kern_volume'], 100 * out['collar']['kern_rel_vs_exact'],
        (k20.get('fc') or {}).get('volume', 0), (k20.get('fc') or {}).get('valid')))
    with open(os.path.join(HERE, 'analytic_checks.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(out, f, indent=1)
        f.write('\n')


if __name__ == '__main__':
    main()
