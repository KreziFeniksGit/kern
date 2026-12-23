"""Collect every refusal/error message from rounds 21-26 into errors.json.

Round 26 comes from results.json (already classified); rounds 21-25 come from
their results.json and pc_results.json.  Duplicate reports of the same error
for the same round/part/kind are counted once.
"""
import collections
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


def add(out, seen, item):
    key = (item['round'], item.get('name'), item.get('param'), item.get('value'), item['kind'],
           item.get('code'), item.get('message'))
    if key in seen:
        return
    seen.add(key)
    out.append(item)


def from_err(e):
    if isinstance(e, dict):
        return e.get('code'), e.get('op'), str(e.get('message'))
    return None, None, str(e)


def main():
    out = []
    seen = set()
    # Rounds 21-25
    for rnd in range(21, 26):
        for fn in ('results.json', 'pc_results.json'):
            p = os.path.join(ROOT, 'evidence', 'round%d' % rnd, fn)
            if not os.path.exists(p):
                continue
            o = json.load(open(p, encoding='utf-8'))
            rs = o if isinstance(o, list) else (o.get('rows') or o.get('round%d' % rnd) or [])
            for r in rs:
                if not isinstance(r, dict):
                    continue
                base = {'round': rnd, 'name': r.get('name'), 'file': fn}
                for field in ('kern_error', 'fc_error'):
                    if r.get(field):
                        code, op, msg = from_err(r[field])
                        add(out, seen, dict(base, kind=field, code=code, op=op, message=msg))
                km = r.get('kern_mesh')
                if isinstance(km, dict):
                    if km.get('error'):
                        code, op, msg = from_err(km['error'])
                        add(out, seen, dict(base, kind='kern_mesh.error', code=code, op=op, message=msg))
                    if km.get('problems'):
                        for pr in km['problems']:
                            add(out, seen, dict(base, kind='kern_mesh.problem', message=str(pr)))
                if isinstance(r.get('kern_mesh_problems'), list):
                    for pr in r['kern_mesh_problems']:
                        add(out, seen, dict(base, kind='kern_mesh.problem', message=str(pr)))
                for reason in (r.get('reasons') or []):
                    s = str(reason)
                    if s.startswith('{'):
                        try:
                            e = json.loads(s.replace("'", '"'))
                        except Exception:
                            e = None
                        if isinstance(e, dict) and e.get('message'):
                            continue  # duplicate of kern_error
                    if 'diff' in s or 'invalid' in s.lower() or 'Mesh' in s or 'mesh' in s:
                        add(out, seen, dict(base, kind='audit_reason', message=s))
    # Round 26
    p26 = os.path.join(HERE, 'results.json')
    if os.path.exists(p26):
        o = json.load(open(p26, encoding='utf-8'))
        for r in o['rows']:
            base = {'round': 26, 'name': r['name'], 'param': r['param'], 'value': r['value']}
            if r.get('kern_status') != 'ok' and (r.get('kern_error_code') or r.get('kern_error_message')):
                add(out, seen, dict(base, kind='kern_' + str(r.get('kern_status')), code=r.get('kern_error_code'),
                                    message=r.get('kern_error_message')))
            if not r.get('fc_ok') and r.get('fc_error'):
                add(out, seen, dict(base, kind='fc_error', message=r['fc_error']))
    with open(os.path.join(HERE, 'errors.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump({'count': len(out), 'entries': out}, f, indent=1)
        f.write('\n')

    # summary by message (kern only vs FC)
    groups = collections.defaultdict(list)
    for e in out:
        if e['kind'].startswith('kern') or e['kind'] in ('fc_error',):
            code = e.get('code') or e['kind']
            msg = e.get('message') or ''
            sig = re.sub(r"the '[^']+' \(([^)]+)\)", r"the <op> (\1)", msg)
            sig = re.sub(r"'[^']+' \(([^)]+)\)", r"<op> (\1)", sig)
            sig = re.sub(r'-?\d+(?:\.\d+)?(?:e[-+]?\d+)?', '<n>', sig)
            groups[(e['kind'] if e['kind'] == 'fc_error' else code, sig)].append(e)
    print('entries', len(out), 'groups', len(groups))
    for (code, sig), items in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0][0], kv[0][1])):
        rounds = sorted(set(x['round'] for x in items))
        print('%4d r%s [%s] %s' % (len(items), ','.join(map(str, rounds)), code, sig[:260]))


if __name__ == '__main__':
    main()
