# Round 2: build any kern recipe in FreeCAD (OpenCASCADE) and read kern's own STEP and STL of it.
# Reads round2/list2.txt (one recipe path per line), writes round2/fc2.json:
#   {name: {fc: {volume, area, bbox, solids, valid} or {error}, step: {...} kern STEP read back,
#           stl: {closed, nonmanifold, volume, facets}}}
# Run: cmd //c "C:\Users\user\workspace\tools\fcpy.bat C:\Users\user\workspace\tools\kern_tests\round2\fc2.py"
import FreeCAD, Part, Mesh, json, os, math, re
V = FreeCAD.Vector
D = r'C:\Users\user\workspace\tools\kern_tests\round2'
OUT = os.path.join(D, 'out')

# ---- params / expressions (same grammar as kern: + - * / % ^, pi e tau, math functions, $x {x} x)
FN = {k: getattr(math, k) for k in ('sqrt', 'sin', 'cos', 'tan', 'asin', 'acos', 'atan', 'atan2', 'hypot', 'exp',
                                     'floor', 'ceil', 'log10')}
FN.update(abs=abs, min=min, max=max, round=round, ln=math.log, pi=math.pi, e=math.e, tau=math.tau)

def ev(x, P):
    if isinstance(x, str):
        s = re.sub(r'\$(\w+)', r'\1', x); s = re.sub(r'\{(\w+)\}', r'\1', s).replace('^', '**')
        return float(eval(s, {'__builtins__': {}}, dict(FN, **P)))
    if isinstance(x, list): return [ev(v, P) for v in x]
    if isinstance(x, dict): return {k: (v if k in NAMES else ev(v, P)) for k, v in x.items()}
    return x
NAMES = {'id', 'result', 'base', 'tool', 'tools', 'path', 'op', 'mode'}

def params(r):
    raw, P = dict(r.get('params', {})), {}
    for _ in range(50):
        for k, v in raw.items():
            if k not in P:
                try: P[k] = ev(v, P)
                except NameError: pass
    return P

def wire(poly):
    items = []
    for p in poly:
        if isinstance(p, dict): items[-1][1] = p['arc_through']
        else: items.append([p, None])
    edges = []
    for k in range(len(items)):
        a, arc = items[k]; b = items[(k + 1) % len(items)][0]
        edges.append((Part.Arc(V(*a), V(*arc), V(*b)) if arc else Part.LineSegment(V(*a), V(*b))).toShape())
    return Part.Wire(edges)

def real_edges(shape, edges):
    out = []
    for e in edges:
        if len(shape.ancestorsOfType(e, Part.Face)) >= 2 and not any(e.isSame(o) for o in out):
            out.append(e)
    return out

def face_at(shape, p):
    pv = Part.Vertex(V(*p))
    hits = [f for f in shape.Faces if f.distToShape(pv)[0] < 1e-6]
    if len(hits) != 1: raise RuntimeError('face point %s on %d faces' % (p, len(hits)))
    return hits[0]

def pick_edges(shape, sels):
    es = []
    for sel in sels:
        if 'near' in sel:
            pv = Part.Vertex(V(*sel['near']))
            hits = real_edges(shape, [e for e in shape.Edges if e.distToShape(pv)[0] < 1e-6])
            if len(hits) != 1: raise RuntimeError('edge selector %s matches %d' % (sel['near'], len(hits)))
            es += hits
        elif 'face' in sel: es += real_edges(shape, face_at(shape, sel['face']).Edges)
        elif sel.get('all_edges'): es += real_edges(shape, shape.Edges)
    return real_edges(shape, es)

def inward(shape, at, face_pt=None):
    f = face_at(shape, face_pt or at)
    u, v = f.Surface.parameter(V(*at))
    n = f.normalAt(u, v)
    if f.Orientation == 'Reversed': pass  # normalAt already follows the face orientation
    return n * -1

def cyl(r, h, p, d): return Part.makeCylinder(r, h, p, d)

def hole(base, g):
    pts = g.get('positions') or [g['at']]
    out = base
    for p in pts:
        P0 = V(*p)
        n = V(*g['dir']).normalize() if 'dir' in g else inward(base, p, g.get('face'))
        r = g['diameter'] / 2
        L = g.get('depth')
        # Without depth the hole runs only forward along n from the entry point
        # (kern semantics: inward direction).  Starting it 1000 mm behind, as
        # round 8 did, cuts extra material when the entry face is not the outer
        # boundary (hinge bore, bolt hole through a lower flange under a duct).
        tool = cyl(r, L, P0, n) if L else cyl(r, 2000, P0 - n * 1e-4, n)
        if 'counterbore' in g:
            cb = g['counterbore']
            tool = tool.fuse(cyl(cb['diameter'] / 2, cb['depth'] + 1, P0 - n * 1, n))
        if 'countersink' in g:
            cs = g['countersink']; R = cs['diameter'] / 2; t = math.tan(math.radians(cs['angle_deg'] / 2))
            tool = tool.fuse(Part.makeCone(R + 1 * t, 0, (R + t) / t, P0 - n * 1, n))
        out = out.cut(tool)
    return out.removeSplitter()

def slot(base, g):
    A, B = V(*g['from']), V(*g['to'])
    n = V(*g['dir']).normalize() if 'dir' in g else inward(base, g['from'])
    L = g.get('depth'); w = g['width'] / 2
    # Without depth the slot cuts only forward along n from the face point.
    s0, h = (A, L) if L else (A - n * 1e-4, 2000)
    sB = B + (s0 - A)
    u = (B - A); u.normalize(); v = n.cross(u); v.normalize()
    rect = Part.Face(Part.makePolygon([s0 + v * w, sB + v * w, sB - v * w, s0 - v * w, s0 + v * w])).extrude(n * h)
    tool = rect.fuse([cyl(w, h, s0, n), cyl(w, h, sB, n)])
    return base.cut(tool).removeSplitter()

def gear_face(m, z, pa, at, d):
    # standard full-depth involute spur outline (true involute, finely sampled) in the XY plane at origin
    rp, ra, rf = m * z / 2, m * z / 2 + m, m * z / 2 - 1.25 * m
    rb = rp * math.cos(math.radians(pa))
    inv = lambda a: math.tan(a) - a
    half = math.pi / (2 * z) + inv(math.radians(pa))   # half tooth angle at the base circle (from tooth centre)
    pts = []
    for k in range(z):
        c = 2 * math.pi * k / z
        side = []
        r0 = max(rb, rf)
        for i in range(0, 201):
            r = r0 + (ra - r0) * i / 200
            a = math.acos(min(1, rb / r))
            side.append((r, half - inv(a)))
        right = [(r * math.cos(c - t), r * math.sin(c - t)) for r, t in side]
        left = [(r * math.cos(c + t), r * math.sin(c + t)) for r, t in reversed(side)]
        if rf < rb:
            right.insert(0, (rf * math.cos(c - side[0][1]), rf * math.sin(c - side[0][1])))
            left.append((rf * math.cos(c + side[0][1]), rf * math.sin(c + side[0][1])))
        pts.append((right, left))
    return pts, rp, ra, rf

def gear_solid(g):
    m, z, th = g['module'], int(g['teeth']), g['thickness']
    pts, rp, ra, rf = gear_face(m, z, g.get('pressure_angle_deg', 20), None, None)
    edges = []
    for k in range(z):
        right, left = pts[k]
        nxt_right = pts[(k + 1) % z][0]
        poly = [V(x, y, 0) for x, y in right]
        edges += Part.makePolygon(poly).Edges
        # tip arc
        a0, a1 = math.atan2(right[-1][1], right[-1][0]), math.atan2(left[0][1], left[0][0])
        am = (a0 + a1) / 2 if abs(a1 - a0) < math.pi else (a0 + a1) / 2 + math.pi
        edges.append(Part.Arc(V(*right[-1], 0), V(ra * math.cos(am), ra * math.sin(am), 0), V(*left[0], 0)).toShape())
        edges += Part.makePolygon([V(x, y, 0) for x, y in left]).Edges
        b0 = math.atan2(left[-1][1], left[-1][0]); b1 = math.atan2(nxt_right[0][1], nxt_right[0][0])
        if b1 < b0: b1 += 2 * math.pi
        bm = (b0 + b1) / 2
        edges.append(Part.Arc(V(*left[-1], 0), V(rf * math.cos(bm), rf * math.sin(bm), 0), V(*nxt_right[0], 0)).toShape())
    w = Part.Wire(Part.__sortEdges__(edges))
    s = Part.Face(w).extrude(V(0, 0, th))
    if g.get('bore'): s = s.cut(cyl(g['bore'] / 2, th + 2, V(0, 0, -1), V(0, 0, 1)))
    at = V(*g.get('at', [0, 0, 0])); d = V(*g.get('dir', [0, 0, 1]))
    if (d.normalize() - V(0, 0, 1)).Length > 1e-9:
        ax = V(0, 0, 1).cross(d); ang = math.degrees(V(0, 0, 1).getAngle(d))
        s = s.rotated(V(0, 0, 0), ax if ax.Length > 1e-12 else V(1, 0, 0), ang)
    return s.translated(at)

def rotate_copy(s, at, d, ang): return s.rotated(V(*at), V(*d), ang)

def build(r):
    P = params(r); S = {}
    for o in r['ops']:
        g = ev(o, P); t = g['op']
        at = V(*g.get('at', [0, 0, 0])); d = V(*g.get('dir', [0, 0, 1]))
        if t == 'box': s = Part.makeBox(*g['size'], at)
        elif t == 'cylinder': s = Part.makeCylinder(g['radius'], g['height'], at, d)
        elif t == 'sphere': s = Part.makeSphere(g['radius'], at)
        elif t == 'cone': s = Part.makeCone(g['radius1'], g['radius2'], g['height'], at, d)
        elif t == 'torus': s = Part.makeTorus(g['radius1'], g['radius2'], at, d)
        elif t == 'prism': s = Part.Face(wire(g['polygon'])).extrude(V(*g['vector']))
        elif t == 'revolve':
            s = Part.Face(wire(g['polygon'])).revolve(at, d, g['angle_deg'])
            if s.ShapeType == 'Shell': s = Part.Solid(s)
        elif t == 'gear': s = gear_solid(g)
        elif t == 'hole': s = hole(S[g['base']], g)
        elif t == 'slot': s = slot(S[g['base']], g)
        elif t in ('linear', 'polar', 'mirror'):
            b = S[g['base']]
            if t == 'mirror' and 'tool' not in g:
                s = b.mirror(at, V(*g['normal']))
            else:
                tl = S[g['tool']]; cps = []
                if t == 'linear':
                    st = V(*g['step']); cps = [tl.translated(st * i) for i in range(int(g['count']))]
                elif t == 'polar':
                    n = int(g['count']); A = g.get('angle_deg', 360)
                    inc = A / n if abs(A - 360) < 1e-9 else A / (n - 1)
                    cps = [tl.rotated(at, d, inc * i) for i in range(n)]
                else:
                    cps = [tl, tl.mirror(at, V(*g['normal']))]
                s = b
                for c in cps: s = s.cut(c) if g['mode'] == 'cut' else s.fuse(c)
                s = s.removeSplitter()
        elif t == 'translate': s = S[g['base']].translated(V(*g['offset']))
        elif t == 'rotate': s = S[g['base']].rotated(at, d, g['angle_deg'])
        elif t == 'scale':
            s = S[g['base']].copy(); s.scale(g['factor'], at)
        elif t in ('cut', 'fuse', 'common'):
            s = S[g['base']]
            for k in g['tools']: s = getattr(s, t)(S[k])
            s = s.removeSplitter()
        elif t == 'fillet':
            b = S[g['base']]; s = b.makeFillet(g['radius'], pick_edges(b, g['edges']))
        elif t == 'chamfer':
            b = S[g['base']]
            if 'distance2' in g or 'angle_deg' in g: raise RuntimeError('two-distance chamfer not mirrored here')
            s = b.makeChamfer(g['distance'], pick_edges(b, g['edges']))
        elif t == 'shell':
            b = S[g['base']]; fs = [face_at(b, sel.get('near') or sel.get('face')) for sel in g['open_faces']]
            s = b.makeThickness(fs, -g['thickness'], 1e-3)
        elif t == 'loft':
            # Round-9: polygon sections loft with planar ruled faces (kern semantics);
            # circular sections stay smooth (FreeCAD default covers the exact cone/cylinder band).
            secs = g['sections']
            # kern lofts every pair of sections as a ruled band; ruled=True in
            # FreeCAD gives the same planar faces / cone bands for >2 sections too.
            s = Part.makeLoft([wire(sec) for sec in secs], True, True)
        elif t == 'sweep':
            # Round-9: straight extrusion (incl. one concentric round hole) and a round
            # profile along a path with one circular arc and tangent straight runs.
            raw = g['path']
            corners = [V(*p) for p in raw if not isinstance(p, dict)]
            prof = wire(g['profile']); holes = g.get('holes') or []
            arc_idx = next((i for i, p in enumerate(raw) if isinstance(p, dict)), None)
            if arc_idx is None:
                if len(corners) != 2: raise RuntimeError('mitred polyline sweep not mirrored here')
                if g.get('twist_deg'):
                    # Round-20: straight twisted polygon sweep = ruled loft from the
                    # profile at path[0] to the profile rotated about the path direction.
                    dvec = corners[1] - corners[0]
                    w0 = wire(g['profile']).translated(corners[0])
                    w1 = w0.rotated(corners[0], dvec, g['twist_deg']).translated(dvec)
                    s = Part.makeLoft([w0, w1], True, True)
                else:
                    f = Part.Face([prof, wire(holes[0])]) if holes else Part.Face(prof)
                    s = f.extrude(corners[1] - corners[0]).translated(corners[0])
            else:
                k = sum(1 for p in raw[:arc_idx] if not isinstance(p, dict))  # arc between corners[k-1] and corners[k]
                M = V(*raw[arc_idx]['arc_through']); P0, P1 = corners[k - 1], corners[k]
                # circumcenter O of P0, M, P1 in their plane
                a = P0 - M; b = P1 - M
                nrm = a.cross(b)
                if nrm.Length < 1e-12: raise RuntimeError('degenerate sweep arc')
                au = a.Length; u = a.normalize(); w = nrm.cross(u).normalize()
                bu = b.dot(u); bw = b.dot(w)
                x = au / 2.0
                y = (b.Length ** 2 - 2.0 * x * bu) / (2.0 * bw)
                O = M + u * x + w * y
                v0 = P0 - O; vm = M - O; v1 = P1 - O
                n = v0.cross(vm).normalize()
                ang = math.atan2(v0.cross(v1).dot(n), v0.dot(v1))
                if ang <= 0: ang += 2 * math.pi
                plain = [p for p in g['profile'] if not isinstance(p, dict)]
                c0 = V(*plain[0]); c2 = V(*plain[1]); C0 = (c0 + c2) * 0.5
                r_prof = (c0 - c2).Length / 2.0
                wf = wire(g['profile'])
                if (P0 - corners[0]).Length > 1e-9: wf = wf.translated(P0 - corners[0])
                rev = Part.Face(wf).revolve(O, n, math.degrees(ang))
                if rev.ShapeType == 'Shell': rev = Part.Solid(rev)
                parts = [rev]
                off = C0 - corners[0]
                if k - 1 >= 1:
                    dvec = P0 - corners[0]
                    parts.append(Part.makeCylinder(r_prof, dvec.Length, corners[0] + off, dvec))
                if k < len(corners) - 1:
                    dvec = corners[-1] - P1
                    parts.append(Part.makeCylinder(r_prof, dvec.Length, P1 + off, dvec))
                ss = parts[0]
                for pp in parts[1:]: ss = ss.fuse(pp)
                if holes:
                    hp = [p for p in holes[0] if not isinstance(p, dict)]
                    h0 = V(*hp[0]); h2 = V(*hp[1]); Hc = (h0 + h2) * 0.5
                    r_hole = (h0 - h2).Length / 2.0
                    hoff = Hc - corners[0]
                    hw = wire(holes[0])
                    if (P0 - corners[0]).Length > 1e-9: hw = hw.translated(P0 - corners[0])
                    hrev = Part.Face(hw).revolve(O, n, math.degrees(ang))
                    if hrev.ShapeType == 'Shell': hrev = Part.Solid(hrev)
                    hparts = [hrev]
                    if k - 1 >= 1:
                        dv = P0 - corners[0]
                        hparts.append(Part.makeCylinder(r_hole, dv.Length, corners[0] + hoff, dv))
                    if k < len(corners) - 1:
                        dv = corners[-1] - P1
                        hparts.append(Part.makeCylinder(r_hole, dv.Length, P1 + hoff, dv))
                    hs = hparts[0]
                    for hp2 in hparts[1:]: hs = hs.fuse(hp2)
                    s = ss.cut(hs).removeSplitter()
                else:
                    s = ss.removeSplitter()
        elif t == 'import':
            # Shape().read is the reader the workspace STEP probe used; Part.read
            # crashes on some imported STEP files that this accepts.
            s = Part.Shape(); s.read(g['path'])
        else: raise RuntimeError('op ' + t)
        S[o['id']] = s
    return S[r.get('result', r['ops'][-1]['id'])]

def props(s):
    bb = s.optimalBoundingBox(False, False) if s.Solids else s.BoundBox
    return {'volume': s.Volume, 'area': s.Area, 'solids': len(s.Solids), 'valid': s.isValid(),
            'faces': len(s.Faces), 'bbox': [bb.XMin, bb.YMin, bb.ZMin, bb.XMax, bb.YMax, bb.ZMax]}

import time, tempfile
# FC2_LIST = another list file (default list2.txt); FC2_OUT = another result file (default fc2.json)
LIST = os.environ.get('FC2_LIST', os.path.join(D, 'list2.txt'))
RES = os.environ.get('FC2_OUT', os.path.join(D, 'fc2.json'))
TMP_STEP = os.path.join(tempfile.gettempdir(), 'fc2_speed.step')
res = {}
for line in open(LIST):
    p = line.strip()
    if not p: continue
    n = os.path.basename(os.path.dirname(p)) + '_' + os.path.splitext(os.path.basename(p))[0]; R = {}
    print(n, flush=True)
    try:
        t0 = time.perf_counter(); s = build(json.load(open(p))); v = s.Volume; t1 = time.perf_counter()
        s.exportStep(TMP_STEP); t2 = time.perf_counter()
        R['fc'] = props(s); R['fc']['build_s'] = t1 - t0; R['fc']['step_s'] = t2 - t1
    except Exception as e: R['fc'] = {'error': '%s: %s' % (type(e).__name__, str(e)[:200])}
    sp, tp = os.path.join(OUT, n + '.step'), os.path.join(OUT, n + '.stl')
    if os.path.exists(sp):
        try: R['step'] = props(Part.read(sp))
        except Exception as e: R['step'] = {'error': str(e)[:200]}
    if os.path.exists(tp):
        try:
            m = Mesh.Mesh(tp)
            R['stl'] = {'closed': m.isSolid(), 'nonmanifold': m.hasNonManifolds(), 'selfint': m.hasSelfIntersections(),
                        'volume': m.Volume, 'facets': m.CountFacets, 'components': len(m.getSeparateComponents())}
        except Exception as e: R['stl'] = {'error': str(e)[:200]}
    res[n] = R
json.dump(res, open(RES, 'w'), indent=1)
print('done', len(res))
