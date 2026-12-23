# Runs under FreeCAD's bundled Python.  Usage: fcpy.bat fc_batch.py DIR STEPS_DIR
# Builds every recipe in DIR with fc2.py and reads kern's STEP for it (if any).
import sys, json, os, glob, time

HERE = r'C:\Users\user\Desktop\opencode-test\kern-workers\w2\code\tools'
_src = open(os.path.join(HERE, 'fc2.py'), encoding='utf-8').read().split('# FC2_LIST')[0]
_ns = {}
exec(compile(_src, os.path.join(HERE, 'fc2.py'), 'exec'), _ns)
import Part


def props(s):
    bb = s.optimalBoundingBox(False, False) if len(s.Solids) else s.BoundBox
    return {'volume': float(s.Volume), 'area': float(s.Area),
            'solids': len(s.Solids), 'valid': bool(s.isValid()),
            'faces': len(s.Faces),
            'bbox': [bb.XMin, bb.YMin, bb.ZMin, bb.XMax, bb.YMax, bb.ZMax]}


d = sys.argv[1]
steps = sys.argv[2] if len(sys.argv) > 2 else None
out = {}
for p in sorted(glob.glob(os.path.join(d, '*.json'))):
    name = os.path.splitext(os.path.basename(p))[0]
    entry = {}
    try:
        r = json.load(open(p, encoding='utf-8'))
        if 'ops' not in r:
            continue
        t0 = time.perf_counter()
        s = _ns['build'](r)
        pr = props(s)
        pr['build_s'] = time.perf_counter() - t0
        entry['fc'] = pr
    except Exception as e:
        entry['fc'] = {'error': '%s: %s' % (type(e).__name__, str(e)[:250])}
    if steps:
        sp = os.path.join(steps, name + '.step')
        if os.path.exists(sp):
            try:
                st = Part.Shape()
                st.read(sp)
                entry['step'] = props(st)
            except Exception as e:
                entry['step'] = {'error': '%s: %s' % (type(e).__name__, str(e)[:250])}
    out[name] = entry
print('RESULT ' + json.dumps(out), flush=True)
