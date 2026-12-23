"""Write a readable inventory of every refusal/error message from rounds 21-26."""
import collections
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))


def norm(msg):
    s = re.sub(r"the '[^']+' \(([^)]+)\)", r"the <op> (\1)", msg)
    s = re.sub(r"'[^']+' \(([^)]+)\)", r"<op> (\1)", s)
    # keep numbers in a separate column rather than collapsing useful values in the main list
    return s


def main():
    data = json.load(open(os.path.join(HERE, 'errors.json'), encoding='utf-8'))
    entries = data['entries']
    groups = collections.OrderedDict()
    for e in entries:
        kind = e['kind']
        if kind in ('kern_refused',):
            cat = 'kern refusal'
        elif kind in ('kern_crash', 'kern_timeout'):
            cat = 'kern crash/timeout'
        elif kind in ('kern_mesh.error', 'kern_mesh.refusal'):
            cat = 'kern mesh error'
        elif kind == 'kern_mesh.problem':
            cat = 'kern mesh audit problem'
        elif kind == 'fc_error':
            cat = 'FreeCAD reference failure'
        elif kind == 'audit_reason':
            cat = 'audit reason (WRONG)'
        else:
            cat = kind
        code = e.get('code')
        msg = e.get('message') or ''
        key = (cat, code, norm(msg))
        groups.setdefault(key, []).append(e)
    lines = ['# Error/refusal inventory, rounds 21-26 (generated from errors.json)', '']
    lines.append('Total deduplicated occurrences: %d; distinct message shapes: %d.' % (len(entries), len(groups)))
    lines.append('')
    for (cat, code, sig), items in sorted(groups.items(), key=lambda kv: (kv[0][0], -len(kv[1]), kv[0][2])):
        rounds = sorted(set(x['round'] for x in items))
        examples = []
        for x in items[:4]:
            s = x.get('name')
            if x.get('param'):
                s += '/%s=%s' % (x['param'], x.get('value'))
            examples.append(s)
        lines.append('## %s | %s | count %d | rounds %s' % (cat, code or '-', len(items), ','.join(map(str, rounds))))
        lines.append('')
        lines.append('Message: %s' % items[0].get('message'))
        lines.append('')
        lines.append('Examples: %s' % ', '.join(examples))
        lines.append('')
    out = os.path.join(HERE, 'errors_by_message.md')
    with open(out, 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(lines) + '\n')
    print('wrote', out, 'groups', len(groups))


if __name__ == '__main__':
    main()
