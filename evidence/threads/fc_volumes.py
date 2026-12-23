"""Run by freecadcmd: volume, area and validity of the STEP files in FC_STEPS."""
import os

import Part

for path in os.environ["FC_STEPS"].split(";"):
    s = Part.read(path)
    print("FC", os.path.basename(path), repr(s.Volume), repr(s.Area), s.isValid(), flush=True)
