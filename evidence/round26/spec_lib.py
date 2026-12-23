"""Parameter-sweep specification helpers for round 26.

A parameter has 8 explicit values.  Each edit names one op (or several), a dot
path inside the op, and how the new field value is computed from the parameter
value `v` and the parameter's nominal `n`:

  value  -> v
  delta  -> base + (v - n)
  lin    -> base + k * (v - n)

`base` is the number in the original recipe.  At v == n every edit is a no-op,
which the generator verifies before any build.
"""


def V(op, path):
    return (op, path, 'value')


def D(op, path):
    return (op, path, 'delta')


def L(op, path, k):
    return (op, path, 'lin', k)


def S(op, path):
    """Scale the original coordinate by v/n (base * value / nominal)."""
    return (op, path, 'scale')


def multi(ops, path, mode, *args):
    return [(op, path, mode) + args for op in ops]


def _flat(items):
    out = []
    for x in items:
        if isinstance(x, list):
            out.extend(_flat(x))
        else:
            out.append(tuple(x))
    return out


def P(name, nominal, values, *edits):
    return {'name': name, 'nominal': nominal, 'values': list(values),
            'edits': _flat(edits)}
