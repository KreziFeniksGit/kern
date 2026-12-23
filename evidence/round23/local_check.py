"""Quick local kern-only check for round-23 recipes: measure, build, mesh audit."""
import json, os, subprocess, sys, tempfile, time
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import mesh_audit
KERN = os.path.join(ROOT, 'target', 'release', 'kern.exe')
def pj(t):
    for line in reversed((t or '').splitlines()):
        line = line.strip()
        if line.startswith('{'):
            try: return json.loads(line)
            except ValueError: pass
    return None
tmp = tempfile.mkdtemp(prefix='kern_r23_')
prompts = json.load(open(os.path.join(HERE, 'prompts.json'), encoding='utf-8'))['recipes']
bad = 0
names = set(sys.argv[1:])
for item in prompts:
    name = item['name']
    if names and name not in names: continue
    rec = os.path.join(HERE, 'recipes', name + '.json')
    cp = subprocess.run([KERN, 'measure', rec, '--json'], capture_output=True, text=True, encoding='utf-8', errors='replace')
    mo = pj(cp.stdout) or {}
    ok_m = cp.returncode == 0 and mo.get('ok') is True
    stl = os.path.join(tmp, name + '.stl')
    mc = subprocess.run([KERN, 'mesh', rec, '--out', stl, '--json'], cwd=ROOT, capture_output=True, text=True, encoding='utf-8', errors='replace')
    mr = pj(mc.stdout) or {}
    msg = []
    if not ok_m: msg.append('MEASURE_FAIL ' + str(mo.get('error') or (cp.stdout+cp.stderr)[-200:]))
    if mc.returncode != 0 or not mr.get('ok'):
        msg.append('MESH_FAIL ' + str(mr.get('error') or (mc.stdout+mc.stderr)[-200:]))
    else:
        facets, problems = mesh_audit.parse_ascii_stl(stl)
        stats, aprob = mesh_audit.audit_stl(facets, mo, mr, os.path.getsize(stl))
        if problems or aprob: msg.append('AUDIT ' + '; '.join(problems + aprob))
    if msg:
        bad += 1
        print('%-36s %s' % (name, ' | '.join(msg)[:300]), flush=True)
    else:
        print('%-36s ok vol %.3f area %.3f' % (name, mo['volume'], mo['area']), flush=True)
print('checked', len(prompts) if not names else len(names), 'bad', bad)
