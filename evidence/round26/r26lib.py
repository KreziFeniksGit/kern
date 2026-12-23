"""Shared helpers for the round-26 parameter sweep (no FreeCAD imports)."""
import copy
import hashlib
import json


def get_parent(obj, parts):
    cur = obj
    for p in parts[:-1]:
        cur = cur[int(p)] if isinstance(cur, list) else cur[p]
    last = int(parts[-1]) if isinstance(cur, list) else parts[-1]
    return cur, last


def apply_edit(rec, edit, v, n):
    """Apply one edit tuple to rec in place; returns the previous field value."""
    op, path, mode = edit[0], edit[1], edit[2]
    hits = [x for x in rec['ops'] if x.get('id') == op]
    if len(hits) != 1:
        raise KeyError('op %r not unique/found (%d)' % (op, len(hits)))
    parts = path.split('.')
    par, key = get_parent(hits[0], parts)
    base = par[key]
    if isinstance(base, bool) or not isinstance(base, (int, float)):
        raise TypeError('field %s.%s is not numeric: %r' % (op, path, base))
    if mode == 'value':
        nv = v
    elif mode == 'delta':
        nv = base + (v - n)
    elif mode == 'lin':
        nv = base + edit[3] * (v - n)
    elif mode == 'scale':
        nv = base * v / n
    else:
        raise ValueError('bad edit mode %r' % (mode,))
    par[key] = float(nv) if isinstance(base, float) or isinstance(nv, float) else nv
    return base


def make_recipe(base_rec, param, value):
    rec = copy.deepcopy(base_rec)
    n = param['nominal']
    for edit in param['edits']:
        apply_edit(rec, edit, value, n)
    return rec


def recipe_sha(rec):
    blob = json.dumps(rec, sort_keys=True, separators=(',', ':')).encode('utf-8')
    return hashlib.sha256(blob).hexdigest()


def variant_key(part_name, param_name, value_idx):
    return '%s|%s|%d' % (part_name, param_name, value_idx)
