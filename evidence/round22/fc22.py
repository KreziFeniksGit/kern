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

# ---------------------------------------------------------------------------
# Round 22 extensions written for evidence/round22 (all helpers above are the
# tools/fc2.py helpers).  Adds:
#   * loft with ruled flag (ruled=false -> smooth loft, kern default ruled=true)
#   * sweep: straight/mitred polyline (any polygon or round profile, closed
#     loops), tangent line/arc runs (round profile, solid or hollow), full
#     circle path revolve (profile given at the path start)
#   * thread: helical groove swept as a ruled loft through triangle/square
#     sections every 5 degrees, clipped to the threaded length, cut from the
#     plain cylinder or tube.  FreeCAD 1.1.4's BRepOffsetAPI pipe shell gives
#     wrong geometry on a Part.makeHelix spine, so the reference uses a
#     many-section ruled loft instead (agrees with kern to < 0.5 %).


def _orient(shape, direction, at):
    z = V(0, 0, 1)
    u = direction.normalize() if isinstance(direction, V) else V(*direction).normalize()
    if (z - u).Length < 1e-12:
        return shape.translated(at)
    if (z + u).Length < 1e-12:
        return shape.rotated(V(0, 0, 0), V(1, 0, 0), 180).translated(at)
    ax = z.cross(u)
    return shape.rotated(V(0, 0, 0), ax, math.degrees(z.getAngle(u))).translated(at)


def _halfspace_cut(shape, c, m, keep_sign):
    # remove {p : keep_sign * m . (p - c) < 0}
    target = m * (-keep_sign)
    B = 5000.0
    box = Part.makeBox(B, B, B, V(-B / 2.0, -B / 2.0, 0))
    box = _orient(box, target, c)
    return shape.cut(box)


def _arc_info(P0, M, P1):
    a = P0 - M
    b = P1 - M
    nrm = a.cross(b)
    if nrm.Length < 1e-12:
        raise RuntimeError('degenerate sweep arc')
    au = a.Length
    u = a.normalize()
    w = nrm.cross(u).normalize()
    bu = b.dot(u)
    bw = b.dot(w)
    x = au / 2.0
    y = (b.Length ** 2 - 2.0 * x * bu) / (2.0 * bw)
    O = M + u * x + w * y
    v0 = P0 - O
    vm = M - O
    v1 = P1 - O
    n = v0.cross(vm).normalize()
    ang = math.atan2(v0.cross(v1).dot(n), v0.dot(v1))
    if ang <= 0:
        ang += 2 * math.pi
    return O, n, ang


def _path_segments(raw):
    corners = []
    through = []
    for e in raw:
        if isinstance(e, dict):
            if not through or through[-1] is not None:
                raise RuntimeError('bad path arc placement')
            through[-1] = V(*e['arc_through'])
        else:
            corners.append(V(*e))
            through.append(None)
    if len(corners) < 2:
        raise RuntimeError('path needs at least 2 corners')
    closed = len(corners) >= 3 and (corners[-1] - corners[0]).Length < 1e-9
    return corners, through, closed


def _sweep_round_shapes(profile, corners, through, closed):
    plain = [V(*p) for p in profile if not isinstance(p, dict)]
    C0 = (plain[0] + plain[1]) * 0.5
    radius = (plain[0] - plain[1]).Length / 2.0
    off = C0 - corners[0]
    nseg = len(corners) - 1
    frames = []
    for i in range(nseg):
        A, B, M = corners[i], corners[i + 1], through[i]
        if M is not None:
            O, nax, ang = _arc_info(A, M, B)
            st = nax.cross(A - O).normalize()
            et = nax.cross(B - O).normalize()
            frames.append({'arc': (O, nax, ang), 'A': A, 'B': B, 'st': st, 'et': et})
        else:
            d = B - A
            L = d.Length
            u = d * (1.0 / L)
            frames.append({'arc': None, 'A': A, 'B': B, 'st': u, 'et': u, 'u': u, 'L': L})
    cuts = [[] for _ in range(nseg)]

    def add_corner(inc, out, c):
        b = frames[inc]['et'] + frames[out]['st']
        if b.Length < 1e-9:
            return
        m = b.normalize()
        cuts[inc].append((c, m, -1.0))
        cuts[out].append((c, m, 1.0))

    if closed:
        for j in range(nseg):
            add_corner((j - 1) % nseg, j, corners[j])
    else:
        for j in range(1, len(corners) - 1):
            add_corner(j - 1, j, corners[j])
    margin = 4.0 * radius
    out = []
    for i, fr in enumerate(frames):
        start_clip = any(k[2] > 0 for k in cuts[i])
        end_clip = any(k[2] < 0 for k in cuts[i])
        if fr['arc'] is None:
            # extend a straight run past any mitred end so the oblique cut
            # keeps the outer half of the bend; free ends stay exact
            ext0 = margin if start_clip else 0.0
            ext1 = margin if end_clip else 0.0
            A = fr['A'] - fr['u'] * ext0
            sol = Part.makeCylinder(radius, fr['L'] + ext0 + ext1, A + off, fr['u'])
        else:
            O, nax, ang = fr['arc']
            # the profile plane must be perpendicular to the arc's start
            # tangent (not the first path direction) and contain the axis
            wf = _orient(wire(profile), fr['st'], V(0, 0, 0)).translated(fr['A'] + off)
            sol = Part.Face(wf).revolve(O, nax, math.degrees(ang))
            if sol.ShapeType == 'Shell':
                sol = Part.Solid(sol)
        for c, m, keep in cuts[i]:
            sol = _halfspace_cut(sol, c, m, keep)
        out.append(sol)
    return out


def _fuse_shapes(shapes):
    s = shapes[0]
    for t in shapes[1:]:
        s = s.fuse(t)
    return s.removeSplitter()


def _sweep_round(profile, holes, corners, through, closed):
    s = _fuse_shapes(_sweep_round_shapes(profile, corners, through, closed))
    if holes:
        h = _fuse_shapes(_sweep_round_shapes(holes[0], corners, through, closed))
        s = s.cut(h).removeSplitter()
    return s


def _sweep_polygon_mitred(profile, corners, through, closed):
    nseg = len(corners) - 1
    if any(t is not None for t in through[:nseg]):
        raise RuntimeError('polygon mitred sweep with arcs not mirrored')
    dirs = [(corners[i + 1] - corners[i]).normalize() for i in range(nseg)]
    lens = [(corners[i + 1] - corners[i]).Length for i in range(nseg)]
    cuts = [[] for _ in range(nseg)]

    def add_corner(inc, out, c):
        b = dirs[inc] + dirs[out]
        if b.Length < 1e-9:
            return
        m = b.normalize()
        cuts[inc].append((c, m, -1.0))
        cuts[out].append((c, m, 1.0))

    if closed:
        for j in range(nseg):
            add_corner((j - 1) % nseg, j, corners[j])
    else:
        for j in range(1, len(corners) - 1):
            add_corner(j - 1, j, corners[j])
    plain = [V(*p) for p in profile if not isinstance(p, dict)]
    margin = 4.0 * max(p.Length for p in plain)
    segs = []
    for i in range(nseg):
        start_clip = any(k[2] > 0 for k in cuts[i])
        end_clip = any(k[2] < 0 for k in cuts[i])
        ext0 = margin if start_clip else 0.0
        ext1 = margin if end_clip else 0.0
        A = corners[i] - dirs[i] * ext0
        w = _orient(wire(profile), dirs[i], A)
        sol = Part.Face(w).extrude(dirs[i] * (lens[i] + ext0 + ext1))
        for c, m, keep in cuts[i]:
            sol = _halfspace_cut(sol, c, m, keep)
        segs.append(sol)
    return _fuse_shapes(segs)


def _thread_groove(R, P, D, H, z0, square, internal, sign, step_deg=5.0):
    turns = H / P
    n = max(2, int(math.ceil(turns * 360.0 / step_deg)) + 1)
    sgn = 1.0 if internal else -1.0
    if square:
        q = P / 4.0
        r_in = R + sgn * D
        r_out = R - sgn * 1.0
        prof = [(r_out, -q), (r_in, -q), (r_in, q), (r_out, q), (r_out, -q)]
    else:
        w = D / math.sqrt(3.0)
        ext = 1.25
        root = R + sgn * D
        rext = root - sgn * ext * D
        prof = [(rext, -ext * w), (root, 0.0), (rext, ext * w), (rext, -ext * w)]
    wires = []
    for i in range(n):
        z = z0 + H * i / (n - 1)
        a = sign * 2 * math.pi * (z - z0) / P
        ca, sa = math.cos(a), math.sin(a)
        wires.append(Part.makePolygon([V(r * ca, r * sa, z + dz) for r, dz in prof]))
    g = Part.makeLoft(wires, True, True)
    B = 100.0 + 2.0 * (R + D + H)
    slab = Part.makeBox(4 * B, 4 * B, H, V(-2 * B, -2 * B, z0))
    return g.common(slab)


def _coaxial_radii(shape):
    rs = []
    for f in shape.Faces:
        s = f.Surface
        if isinstance(s, Part.Cylinder):
            r = s.Radius
            if not any(abs(r - q) < 1e-6 for q in rs):
                rs.append(r)
    return sorted(rs)


def build(r):
    P = params(r)
    S = {}
    for o in r['ops']:
        if o.get('op') == 'thread':
            # 'profile' and 'hand' are plain words (not expressions); ev()
            # would try to evaluate them as parameter names.
            oo = dict(o)
            keep = {k: oo[k] for k in ('profile', 'hand') if isinstance(oo.get(k), str)}
            for k in keep:
                oo[k] = 0
            g = ev(oo, P)
            g.update(keep)
        else:
            g = ev(o, P)
        t = g['op']
        at = V(*g.get('at', [0, 0, 0]))
        d = V(*g.get('dir', [0, 0, 1]))
        if t == 'box':
            s = Part.makeBox(*g['size'], at)
        elif t == 'cylinder':
            s = Part.makeCylinder(g['radius'], g['height'], at, d)
        elif t == 'sphere':
            s = Part.makeSphere(g['radius'], at)
        elif t == 'cone':
            s = Part.makeCone(g['radius1'], g['radius2'], g['height'], at, d)
        elif t == 'torus':
            s = Part.makeTorus(g['radius1'], g['radius2'], at, d)
        elif t == 'prism':
            s = Part.Face(wire(g['polygon'])).extrude(V(*g['vector']))
        elif t == 'revolve':
            s = Part.Face(wire(g['polygon'])).revolve(at, d, g['angle_deg'])
            if s.ShapeType == 'Shell':
                s = Part.Solid(s)
        elif t == 'gear':
            s = gear_solid(g)
        elif t == 'hole':
            s = hole(S[g['base']], g)
        elif t == 'slot':
            s = slot(S[g['base']], g)
        elif t in ('linear', 'polar', 'mirror'):
            b = S[g['base']]
            if t == 'mirror' and 'tool' not in g:
                s = b.mirror(at, V(*g['normal']))
            else:
                tl = S[g['tool']]
                if t == 'linear':
                    st = V(*g['step'])
                    cps = [tl.translated(st * i) for i in range(int(g['count']))]
                elif t == 'polar':
                    n = int(g['count'])
                    A = g.get('angle_deg', 360)
                    inc = A / n if abs(A - 360) < 1e-9 else A / (n - 1)
                    cps = [tl.rotated(at, d, inc * i) for i in range(n)]
                else:
                    cps = [tl, tl.mirror(at, V(*g['normal']))]
                s = b
                for c in cps:
                    s = s.cut(c) if g['mode'] == 'cut' else s.fuse(c)
                s = s.removeSplitter()
        elif t == 'translate':
            s = S[g['base']].translated(V(*g['offset']))
        elif t == 'rotate':
            s = S[g['base']].rotated(at, d, g['angle_deg'])
        elif t == 'scale':
            s = S[g['base']].copy()
            s.scale(g['factor'], at)
        elif t in ('cut', 'fuse', 'common'):
            s = S[g['base']]
            for k in g['tools']:
                s = getattr(s, t)(S[k])
            s = s.removeSplitter()
        elif t == 'fillet':
            b = S[g['base']]
            s = b.makeFillet(g['radius'], pick_edges(b, g['edges']))
        elif t == 'chamfer':
            b = S[g['base']]
            if 'distance2' in g or 'angle_deg' in g:
                raise RuntimeError('two-distance chamfer not mirrored here')
            s = b.makeChamfer(g['distance'], pick_edges(b, g['edges']))
        elif t == 'shell':
            b = S[g['base']]
            fs = [face_at(b, sel.get('near') or sel.get('face')) for sel in g['open_faces']]
            s = b.makeThickness(fs, -g['thickness'], 1e-3)
        elif t == 'loft':
            ruled = bool(g.get('ruled', True))
            s = Part.makeLoft([wire(sec) for sec in g['sections']], True, ruled)
        elif t == 'sweep':
            raw = g['path']
            corners, through, closed = _path_segments(raw)
            prof = g['profile']
            holes = g.get('holes') or []
            nseg = len(corners) - 1
            is_round = any(isinstance(p, dict) for p in prof)
            twist = g.get('twist_deg') or 0.0
            if abs(twist) > 1e-12:
                if closed or nseg != 1 or any(x is not None for x in through):
                    raise RuntimeError('twist is mirrored only for one straight open run')
                # kern's twisted straight sweep is the ruled loft between the
                # profile and the rotated end profile (linear between them).
                # OCCT makeLoft with only 2 wires is not ruled, so use 9
                # linearly interpolated intermediate sections (exact).
                dvec = corners[1] - corners[0]
                rot = FreeCAD.Rotation(dvec, twist)
                p0 = [V(*q) for q in prof if not isinstance(q, dict)]
                p1 = [rot.multVec(q) + corners[0] + dvec for q in p0]
                q0 = [q + corners[0] for q in p0]
                ws = []
                for i in range(9):
                    t = i / 8.0
                    ws.append(wire([[q0[k].x + t * (p1[k].x - q0[k].x),
                                     q0[k].y + t * (p1[k].y - q0[k].y),
                                     q0[k].z + t * (p1[k].z - q0[k].z)] for k in range(len(p0))]))
                s = Part.makeLoft(ws, True, True)
            elif closed and all(through[i] is not None for i in range(nseg)):
                O, nax, ang = _arc_info(corners[0], through[0], corners[1])
                s = Part.Face(wire(prof)).revolve(O, nax, 360.0)
                if s.ShapeType == 'Shell':
                    s = Part.Solid(s)
            elif is_round:
                s = _sweep_round(prof, holes, corners, through, closed)
            else:
                s = _sweep_polygon_mitred(prof, corners, through, closed)
        elif t == 'thread':
            b = S[g['base']]
            pitch = g['pitch']
            depth = g['depth']
            internal = bool(g.get('internal', False))
            square = g.get('profile', 'iso') == 'square'
            sign = -1.0 if g.get('hand', 'right') == 'left' else 1.0
            bb = b.BoundBox
            z0 = bb.ZMin
            hbase = bb.ZMax - bb.ZMin
            radii = _coaxial_radii(b)
            if internal:
                R = radii[0]
            else:
                R = radii[-1]
            Ht = g.get('length')
            Ht = hbase if Ht is None else float(Ht)
            groove = _thread_groove(R, pitch, depth, Ht, z0, square, internal, sign)
            s = b.cut(groove).removeSplitter()
        elif t == 'import':
            s = Part.Shape()
            s.read(g['path'])
        else:
            raise RuntimeError('op ' + t)
        S[o['id']] = s
    return S[r.get('result', r['ops'][-1]['id'])]
