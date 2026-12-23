# Checks

A check is a short question about a recipe's result: is it valid, is it the
right size, is the hole where the drawing says, is the clearance enough. It
answers in a few lines and points at a named face and the script line that
made it.

    kern check recipe.json --rules rules.json

The command exits `0` when every rule passes and `1` when a rule fails. A bad
recipe or a malformed rule file is still a JSON refusal, because the recipe
could not be built at all.

## Rule file

    {
      "rules": [
        {"type": "valid"},
        {"type": "volume", "min": 780, "max": 800},
        {"type": "size", "axis": "x", "min": 9.9, "max": 10.1},
        {"type": "solids", "count": 1},
        {"type": "hole", "diameter": 4.0, "at": [0, 0, 0], "count": 2},
        {"type": "distance", "from": "a.ymax", "to": "x.side", "min": 2.4},
        {"type": "min_wall_thickness", "min": 1.2}
      ]
    }

Rule types:

- `valid` - the result is a valid closed solid. This is already checked while
  building; the rule states the requirement explicitly.
- `volume` - the volume in mm^3 is inside `min`/`max` (at least one bound).
- `size` - one bounding-box extent in mm, measured from the exact geometry:
  curves count, so a cylinder's width is its diameter even though it has no
  vertex there. `"axis"` is `x`, `y` or `z`; without it the largest extent is
  measured. At least one bound is required.
- `solids` - the number of solids matches `count`, or lies inside `min`/`max`.
- `hole` - there is an inward cylindrical face of this diameter (mm), at least
  `count` times (default 1). With `"at": [x, y, z]` the hole's axis must pass
  within `tolerance` (default `1e-6` mm) of that point.
- `distance` - the minimum distance between two **named faces** is at least
  `min` mm. The names come from `kern inspect`; a failure prints the names and
  the lines that made them.
- `min_wall_thickness` - the thinnest wall is at least `min` mm. Every face is
  sampled on a grid in its own chart (9 x 9 points by default; `samples`
  changes it), and from each sample a ray runs along the inward normal; the
  first face it leaves through is the other side of the wall. Contact at an
  edge or vertex of the same solid is not a wall: a hit on a face that shares
  an edge or vertex with the sample's face is skipped, so a sample beside an
  edge (for example a hole breaking through a face) cannot report the wedge
  between the two faces as a near-zero thickness. The exception is a true
  zero-width seam: when two faces meet along an edge with opposite outward
  normals (a hole tangent to an outside face), there is no material between
  them and the wall is reported as 0.000 mm. Trimmed faces are also sampled on
  their exact wire curves, boundary samples solve tangent touches at the
  boundary limit, and the best samples of the promising faces are refined, so
  a minimum reached at a curved trim boundary is reached instead of being cut
  short by the chord polygons. A grazing touch counts only when the ray really
  leaves the material there; sliding along a boundary face into more material
  is not an exit. The failure gives the thickness, the midpoint and both face
  names. On a flat wall the value is exact. On a curved or trimmed face the
  true thinnest point can fall between grid centres; the reported value is
  conservative: it may be slightly smaller from sampling, never larger, so a
  thin wall is not missed. Raise `samples` when a curved wall away from all
  boundaries matters; the cost grows with the square of `samples` and with the
  square of the face count, because every sample tests every face. If every
  sample is skipped or no sample finds material across it, the rule fails and
  says a wall could not be measured; it never passes because nothing was
  found.

## Face names

`kern inspect recipe.json` lists the result's faces:

    result part (line 3): 1 solid(s), 10 faces, 27 edges, 17 vertices
    faces:
      plate.xmin
      plate.xmax
      ...
      hole.side
    history:
      box plate (line 1): 6 faces
      cylinder hole (line 2): 3 faces
      cut part (line 3): plate keeps 6/6 faces, hole keeps 1/3 faces; 0 new face(s)

The first part of a name is the operation that made the entity. A boolean or
blend keeps that name for every face it inherited, so `plate.xmax` still
means the original +X face after a hole is cut. A face created by the
operation itself (a fillet wall, a traced cut wall) is named after that
operation, for example `part.cylinder`. A repeated name gets `#2`, `#3`, ...
in a deterministic geometric order.

## What the distance means

`distance` measures between the two faces, not between their infinite
supporting planes. It samples 33 points along every boundary edge plus a few
interior points of each face and projects each point onto the other exact
surface (plane, cylinder, cone, sphere or torus). This is accurate to the
sample spacing; it does not build a mesh of the whole solid. Two faces that
meet (for example a hole wall and the plate face it pierces) measure `0`.

Overlap between two solids is not a rule yet; it is refused as an unknown rule
type rather than silently skipped.
