"""Derive the small STEP edge-case fixtures in `evidence/step_import/edge_cases`.

The base solid is `evidence/stepimport/corpus/judge_box.step` (a 40 x 30 x 3
mm FreeCAD box whose exact volume is 3600 mm^3 and area 2820 mm^2).  The
units, multiple-solid and assembly cases reuse separate tracked fixtures in
`evidence/stepimport/corpus` and `evidence/step_import/corpus` directly.

Run from the repository root:

    python tools/step_edge_cases_make.py
"""

import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, 'evidence', 'stepimport', 'corpus', 'judge_box.step')
OUT = os.path.join(ROOT, 'evidence', 'step_import', 'edge_cases')

REAL = re.compile(r'[+-]?(?:\d+\.\d*|\.\d+)(?:[eE][+-]?\d+)?')


def rewrite_outside_strings(text, transform):
    """Apply `transform` to every piece of text outside quoted STEP strings."""
    out = []
    i = 0
    while i < len(text):
        if text[i] == "'":
            j = i + 1
            while j < len(text):
                if text[j] == "'":
                    if j + 1 < len(text) and text[j + 1] == "'":
                        j += 2
                    else:
                        j += 1
                        break
                else:
                    j += 1
            out.append(text[i:j])
            i = j
        else:
            j = text.find("'", i)
            if j < 0:
                j = len(text)
            out.append(transform(text[i:j]))
            i = j
    return ''.join(out)


def scientific(text):
    counter = [0]

    def convert(piece):
        def replace(match):
            value = float(match.group(0))
            counter[0] += 1
            mode = counter[0] % 4
            if mode == 0:
                return '%.9e' % value
            if mode == 1 and value == int(value):
                return '%d.E+00' % int(value)
            if mode == 2:
                return '%.6E' % value
            return '%.12E' % value

        return REAL.sub(replace, piece)

    return rewrite_outside_strings(text, convert)


def main():
    os.makedirs(OUT, exist_ok=True)
    with open(SRC, encoding='utf-8') as handle:
        base = handle.read()

    def write(name, text, newline='\n'):
        path = os.path.join(OUT, name)
        with open(path, 'w', encoding='utf-8', newline=newline) as handle:
            handle.write(text)
        print('wrote', os.path.relpath(path, ROOT).replace('\\', '/'))

    write('box_crlf.step', base.replace('\n', '\r\n'), newline='')
    one_line = re.sub(r'\s+', ' ', base)
    one_line = one_line.replace('ISO-10303-21;', 'ISO-10303-21; /* ' + 'x' * 50000 + ' */', 1)
    write('box_oneline.step', one_line)
    write('box_scientific.step', scientific(base))

    for name, schema, app in [
        ('box_ap203.step', "('ISO-10303-203')", 'configuration_controlled_design'),
        ('box_ap242.step',
         "('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 1 1 4 }')",
         'ap242_managed_model_based_3d_engineering'),
    ]:
        text = base.replace(
            "FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));",
            'FILE_SCHEMA(' + schema + ');')
        text = text.replace("'automotive_design'", "'" + app + "'")
        text = text.replace("'core data for automotive mechanical design processes'",
                            "'core data for " + app + "'")
        write(name, text)

    colored = base.replace(
        "#7 = PRODUCT('Open CASCADE STEP translator 7.8 21',\n"
        "  'Open CASCADE STEP translator 7.8 21','',(#8));",
        "#7 = PRODUCT('Red ''Signal'' Box','Red ''Signal'' Box - colour test','',(#8));")
    assert colored != base, 'product name replacement did not match'
    extra = """#900 = COLOUR_RGB('signal red',1.,0.,0.);
#901 = FILL_AREA_STYLE_COLOUR('',#900);
#902 = FILL_AREA_STYLE('',(#901));
#903 = SURFACE_STYLE_FILL_AREA(#902);
#904 = SURFACE_SIDE_STYLE('',(#903));
#905 = SURFACE_STYLE_USAGE(.BOTH.,#904);
#906 = PRESENTATION_STYLE_ASSIGNMENT((#905));
#907 = STYLED_ITEM('red box',(#906),#15);
#908 = DRAUGHTING_PRE_DEFINED_COLOUR('green');
#909 = MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',(#907),#165);
"""
    assert 'ENDSEC;\nEND-ISO-10303-21;' in colored
    colored = colored.replace('ENDSEC;\nEND-ISO-10303-21;',
                              extra + 'ENDSEC;\nEND-ISO-10303-21;')
    write('box_colored_named.step', colored)


if __name__ == '__main__':
    main()
