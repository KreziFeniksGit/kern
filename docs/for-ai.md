# kern for AI users

This page is the language reference for an assistant that designs parts with
kern. It lists every recipe operation, every rule and every MCP tool with the
arguments each takes, and each example is built by the test suite: if this page
and the code drift apart, `cargo test -p kern-mcp` fails.

The loop is always the same:

1. Describe the part as a JSON recipe and build it (`run_model`, or
   `kern run recipe.json --out part.step`).
2. Measure it (`measure`) and run its design rules (`check`).
3. Look at it (`render`) and name its faces and edges (`inspect`) when a
   fillet, chamfer or shell needs a selector.
4. Export STEP for CAD or STL for a printer (`export`).

Every refusal is one JSON line, not a stack trace:

    {"ok":false,"error":{"op":"f","line":2,"code":"FILLET_TOO_LARGE","message":"..."}}

`op` is the id of the operation that failed, `line` is the recipe line it came
from when the operation carries one (when the recipe omits `line`, the `line`
key is left out rather than printed as `0`), `code` is stable and
machine-readable, and `message` says what was asked,
what stopped it and what to do next. Read the code first, then the message.

This page covers the recipes, rules and MCP tools. For the command line without
a server, every command also accepts `--json` and prints exactly one JSON
object with its fields; [`AI-CLI.md`](AI-CLI.md) shows a real example of every
command in order and the remedy for every error code.

## Units and coordinates

- Every length is in millimetres, every area in mm², every volume in mm³, every
  angle in degrees. There is no unit field.
- Coordinates are absolute and right-handed. `+Z` is up and is the default
  axis for cylinders, cones, tori and revolves.
- `at` is a **point**: the minimum corner of a box, the centre of a cylinder's
  base circle, the centre of a sphere or torus.
- `dir` and `vector` are **directions**, not points. They need not be unit
  length; the kernel normalises them. A zero direction is `BAD_INPUT`.
- A box is placed by its corner and grows towards `+X, +Y, +Z`; it is never
  centred for you. To centre a 20 mm box on the origin, give
  `"at": [-10, -10, -10]`.
- No operation rotates or moves an earlier shape. Build it in place with `at`
  and `dir`, or write its polygon already in world coordinates.

## A recipe

A recipe is one JSON object with `ops` and, optionally, `result`:

- `ops` is the ordered list. Each operation has a unique `id`, an optional
  `line` (the script line echoed in errors when given; when absent errors omit
  the `line` key instead of reporting `0`) and an `op` tag.
- `result` is the id to return. When it is absent the **last operation** is
  returned.
- Later operations name earlier ones through `base` and `tools`. An id that
  does not exist yet is `UNKNOWN_REFERENCE`, even if it is defined later.
- The result is always checked to be a valid closed solid before it is
  returned. A shape that fails is an `INVALID_RESULT`, never a file.
- A recipe file may start with a UTF-8 byte-order mark (as Notepad writes); it
  is accepted and dropped before parsing. The same holds for a rule file and a
  `kern batch --list` file.

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": [40, 40, 10]},
    {"id": "hole", "line": 2, "op": "cylinder", "radius": 5, "height": 12,
     "at": [20, 20, -1]},
    {"id": "part", "line": 3, "op": "cut", "base": "plate", "tools": ["hole"]}
  ],
  "result": "part"
}
```

## Params and expressions

Any numeric field may be a string expression instead of a number, and the
recipe may carry a `params` table of names:

```json recipe
{
  "params": {"width": 40, "half": "width / 2"},
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": ["width", "half", 3]}
  ]
}
```

Expressions use `+ - * / % ^`, parentheses, the constants `pi`, `e` and `tau`,
and the functions `sqrt`, `abs`, `min`, `max`, `sin`, `cos`, `tan`, `asin`,
`acos`, `atan`, `atan2`, `hypot`, `exp`, `ln`, `log10`, `floor`, `ceil` and
`round`. Trigonometric functions take radians; recipe fields such as
`angle_deg` stay degrees, so write `sin(30 * pi / 180)` when you want degrees.
A parameter may refer to another parameter; a cycle is a `BAD_INPUT` that names
the parameters. A parameter can be written bare (`width`), with a dollar sign
(`$width`) or in braces (`{width}`); the last two keep it apart from the rest
of the expression, as in `$w/2` or `{w}-2*{t}`. An expression may appear in
any numeric slot, including inside arrays and selectors.
One expression may have at most 400 parts (numbers, names, signs and brackets).
Only numeric fields are evaluated: `id`, `result`, `base`, `tool`, `tools`,
`path`, `op` and `mode` are always read as names.

## Operations

| `op` | fields | meaning |
| --- | --- | --- |
| `box` | `size: [x, y, z]`, `at?` | Axis-aligned box with its minimum corner at `at` (default origin). |
| `cylinder` | `radius`, `height`, `at?`, `dir?` | Solid cylinder from the base circle at `at` along `dir` (default `+Z`). |
| `sphere` | `radius`, `at?` | Sphere centred at `at`. |
| `cone` | `radius1`, `radius2`, `height`, `at?`, `dir?` | Cone or truncated cone from `radius1` at `at` to `radius2` after `height`. |
| `torus` | `radius1`, `radius2`, `at?`, `dir?` | Torus whose tube centre circle has radius `radius1` and tube radius `radius2`. |
| `prism` | `vector`, `polygon` | Closed planar outline extruded along `vector`. |
| `revolve` | `angle_deg`, `polygon`, `at?`, `dir?` | Closed planar outline revolved about the axis through `at` along `dir`. |
| `loft` | `sections`, `ruled?` | Two or more planar sections closed with planar caps: polygons, full circles (written with `arc_through`) or a mixture, joined by ruled bands (`ruled` defaults to `true`) or a smooth B-spline loft through 3+ sections (`ruled: false`); co-axial circles in ruled mode make exact cone/cylinder bands. |
| `sweep` | `profile`, `path`, `holes?`, `twist_deg?` | Planar polygon profile swept along a straight, polyline or closed planar ring path with mitre joins, or a full-circle profile along straight/tangent-arc runs, closed tangent loops or a full-circle revolve (exact cylinders, tori and planes); `twist_deg` twists a straight polygon run and one concentric circular `holes` entry makes a hollow tube. |
| `gear` | `module`, `teeth`, `thickness`, `pressure_angle_deg?`, `bore?`, `at?`, `dir?` | Full-depth involute spur gear on the axis through `at` along `dir`, with an optional central bore. |
| `hole` | `base`, `diameter`, `at` or `positions`, `face?`, `dir?`, `depth?`, `counterbore?`, `countersink?` | Cut one or more holes into the entry face the points lie on: with no `depth` it cuts every solid wall along the ray, including the far wall of a hollow shell; give `depth` (for example the wall thickness) for only the entry wall. Optional wider step: `counterbore: {"diameter", "depth"}` or `countersink: {"diameter", "angle_deg"}`, the step diameter measured at the entry point's axial plane. |
| `slot` | `base`, `from`, `to`, `width`, `depth?`, `dir?` | Cut a rounded (stadium) slot into the plane face under `from` and `to`, which are the centres of the semicircular ends (overall length = distance + width). With no `depth` it cuts every solid wall along the ray, including the far wall of a hollow shell. |
| `linear` | `base`, `tool`, `count`, `step`, `mode` | Copy a primitive `tool` (any primitive, including box or gear) `count` times along `step` and cut or fuse the copies into `base`; a fuse adds the whole tool solid. |
| `polar` | `base`, `tool`, `count`, `angle_deg?`, `at?`, `dir?`, `mode` | Copy a primitive `tool` (any primitive; a box is rotated as an exact prism, a gear is refused) `count` times around an axis and cut or fuse the copies into `base`; a fuse adds the whole tool solid. |
| `mirror` | `base`, `tool?`, `at?`, `normal`, `mode?` | Mirror across a plane. With a `tool` (same tool shapes as `polar`), cut or fuse the tool and its mirror image into `base`; without one, the result is the mirror image of `base`. A fuse adds the whole tool solid. |
| `translate` | `base`, `offset: [dx, dy, dz]` | Move the whole shape by `offset`. |
| `rotate` | `base`, `angle_deg`, `at?`, `dir?` | Turn the whole shape around the axis through `at` along `dir` (default `+Z`). |
| `scale` | `base`, `factor`, `at?` | Scale the whole shape uniformly about `at` (default origin). |
| `thread` | `base`, `pitch?`, `depth?`, `length?`, `internal?`, `hand?`, `profile?` | True helical thread cut into a plain cylinder (external) or a tube's bore (internal): ISO 60 degree V or square groove, right or left hand, over the whole height or `length` from the low end. |
| `knurl` | `base`, `pitch?`, `depth?` | Named refusal: a true diamond knurl is not built; the message names a polar alternative. |
| `cut` | `base`, `tools` | Subtract every tool from the base. |
| `fuse` | `base`, `tools` | Add every tool to the base. The whole tool solid is added, including any part that reaches into a hollow cavity: fuse ribs/bosses onto the solid blank before cutting the cavity, or trim the tool. A later `cut` removes any earlier fused material inside its cutter too, so draw the cavity cut around bosses you want to keep. |
| `common` | `base`, `tools` | Keep only what the base and all tools share. |
| `fillet` | `base`, `radius`, `edges`, `radius2?` | Round the selected edges. With `radius2` on one straight edge between planar faces with square ends, the radius changes from `radius` at the edge start to `radius2` at its end (exact rational B-spline blend; several edges, slanted ends or curved sides refuse by name). |
| `chamfer` | `base`, `distance`, `edges`, `distance2?`, `angle_deg?` | Cut the selected edges at `distance`; `distance2` or `angle_deg` gives an asymmetric chamfer measured from the reference face (a `face` selector, or `reference` beside `near`). |
| `shell` | `base`, `thickness`, `open_faces` | Hollow the base, leaving the selected faces open (boxes 1-5 sides, cylinders/cones either or both ends, revolved profiles, filleted rounded-corner boxes, prisms with `arc_through` rounded corners, and drilled prisms). |
| `draft` | `base`, `angle_deg`, `faces`, `neutral_at`, `neutral_normal`, `pull?`, `reversed?` | Rotate selected faces about their intersection line with the neutral plane so each drafted face makes the final `angle_deg` with `pull` (magnitude < 90); `pull` defaults to `+Z` and `reversed` flips the angle sign. Planar faces stay planar; coaxial cylinder/cone revolves, planar loft walls and prisms with circular holes are rebuilt exactly. |
| `import` | `path` | Read a STEP solid and use it as a shape. |

A `polygon` is a list of corners `[x, y, z]` in order. A corner may be
followed by `{"arc_through": [x, y, z]}` to make the side leaving that corner a
circular arc through the given point. Without arc entries the sides are
straight.

### box

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10],
     "at": [0, 0, 0]}
  ],
  "result": "block"
}
```

### cylinder

`at` is the centre of the base circle; the cylinder grows along `dir`.

```json recipe
{
  "ops": [
    {"id": "post", "line": 1, "op": "cylinder", "radius": 5, "height": 20}
  ],
  "result": "post"
}
```

### sphere

```json recipe
{
  "ops": [
    {"id": "ball", "line": 1, "op": "sphere", "radius": 6}
  ],
  "result": "ball"
}
```

### cone

`radius2` may be `0` for a sharp cone.

```json recipe
{
  "ops": [
    {"id": "funnel", "line": 1, "op": "cone", "radius1": 6, "radius2": 2,
     "height": 12}
  ],
  "result": "funnel"
}
```

### torus

```json recipe
{
  "ops": [
    {"id": "ring", "line": 1, "op": "torus", "radius1": 10, "radius2": 3}
  ],
  "result": "ring"
}
```

### prism

The polygon lies in world coordinates and is extruded by `vector`. Extruding
towards `+Y` a profile drawn in the XZ plane is the usual way to make a plate
with a shaped outline.

```json recipe
{
  "ops": [
    {"id": "rail", "line": 1, "op": "prism", "vector": [0, 8, 0],
     "polygon": [[0, 0, 0], [20, 0, 0], [20, 0, 10], [0, 0, 10]]}
  ],
  "result": "rail"
}
```

### revolve

The polygon is revolved about the axis through `at` along `dir`. A full turn
of a profile that does not touch the axis makes a ring or tube; a profile that
touches the axis makes a solid of revolution. Use `"angle_deg": 360` for a
closed solid.

```json recipe
{
  "ops": [
    {"id": "collar", "line": 1, "op": "revolve", "angle_deg": 360,
     "polygon": [[10, 0, -5], [20, 0, -5], [20, 0, 5], [10, 0, 5]]}
  ],
  "result": "collar"
}
```

### loft

`sections` is a list of two or more planar outlines closed with planar caps.
List every section in the same direction (counter-clockwise seen from the last
section), in matching corner order, with each section strictly ahead of the
one before. Corner coordinates are absolute; a section carries its own
position. `ruled` defaults to `true`; set `ruled: false` for a smooth loft
through three or more sections (two sections are always ruled).

With plain corners each section is a polygon with the same number of corners;
corresponding corners are joined in matching order. A ruled band already
planar stays an exact plane; a twisted ruled band becomes an exact bilinear
B-spline face. A smooth polygon loft through three or more sections builds
B-spline side faces matching `Part.makeLoft`, including offset, scaled or
rotated rectangles. A mismatched corner count, self-crossing outline,
reversed winding, equal height or section behind the first is `BAD_INPUT`.

Every section may instead be one full circle written from two opposite corners
and two `arc_through` half arcs, for example
`[[-10, 0, 0], {"arc_through": [0, -10, 0]}, [10, 0, 0], {"arc_through": [0, 10, 0]}]`.
Co-axial circles in parallel planes at increasing height in ruled mode make an
exact cone frustum (or cylinder when two radii match): one conical or
cylindrical band per pair of circles, two planar caps and seams; two or more
circles written as two or four arcs give the same solid. Where exact cone
bands do not apply (shifted, offset or scaled circles, circle-to-polygon or
mixed circle/polygon sequences, or a smooth loft through three or more
sections), B-spline lateral faces join exact line and circular-arc rims,
matching `Part.makeLoft`. Tilted sections and outlines whose arcs are not a
full circle (D-shapes, rounded outlines) are refused with `NOT_IMPLEMENTED`.

```json recipe
{
  "ops": [
    {"id": "frustum", "line": 1, "op": "loft", "sections": [
      [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
      [[2, 2, 10], [8, 2, 10], [8, 8, 10], [2, 8, 10]]
    ]}
  ],
  "result": "frustum"
}
```

A round frustum, radius 10 to 5 over 20 mm:

```json recipe
{
  "ops": [
    {"id": "post", "line": 1, "op": "loft", "sections": [
      [[-10, 0, 0], {"arc_through": [0, -10, 0]}, [10, 0, 0], {"arc_through": [0, 10, 0]}],
      [[-5, 0, 20], {"arc_through": [0, -5, 20]}, [5, 0, 20], {"arc_through": [0, 5, 20]}]
    ]}
  ],
  "result": "post"
}
```

### sweep

`profile` is a closed planar outline drawn at the origin (0, 0, 0); `path[0]`
moves it to the path start, so profile coordinates are relative to the origin,
not to `path[0]`. `path` is a list of two or more corners. A two-point path is
a straight extrusion by `path[1] - path[0]`. More plain points make a polyline
path: at every turn the incoming and outgoing runs are cut by the mitre
(bisector) plane through the path point, so the bend is sharp and every face
stays planar. Each segment must leave the profile plane, and a turn or last
segment too short for the profile size is refused with `BAD_INPUT`.

A round profile is one full circle written from two opposite corners and two
`arc_through` half arcs, for example
`[[-2, 0, 0], {"arc_through": [0, -2, 0]}, [2, 0, 0], {"arc_through": [0, 2, 0]}]`.
With a round profile the same straight and mitred polyline paths build exact
cylinders and mitred tubes: every mitre cut is an ellipse where the cut
cylinder meets the bisector plane, the two end caps stay circular, and the
volume is section area times centre-line length for any bend angle, including
out-of-plane bends.

A round profile may also follow circular arcs: put
`{"arc_through": [x, y, z]}` between an arc's start and end corners. Every
arc must be tangent to its neighbouring run or arc; each arc sweeps the
profile into an exact torus piece and the straight runs into cylinders, with
no step at the tangent joins. A path may carry any number of tangent arcs
(for example an S-bend or a loop); a non-tangent join or an arc mixed with a
sharp mitre corner is refused with `NOT_IMPLEMENTED`, and an arc radius not
larger than the profile radius is `BAD_INPUT`.

Repeat the first corner at the end of `path` to close it into a ring with no
end caps. A closed round profile path may be a planar mitred polyline, a
closed tangent line/arc loop, or a set of arcs sweeping one full circle of
one centre and radius. A full-circle path revolves any planar profile about
that circle's axis (for example a circle profile gives a torus and a
rectangle gives a revolved ring); the profile is given at the path start and
must lie in a plane containing the circle's axis. A closed path cannot carry
`holes`; a non-planar closed mitred ring and a closed tangent loop whose seam
does not close are refused with `NOT_IMPLEMENTED`. A closed planar polygonal
profile ring (profile plane perpendicular to the first run) is also built as
mitred prism runs with no caps.

For a single straight open path, `twist_deg` rotates the profile linearly
about the path direction through `path[0]`. A polygon profile perpendicular
to the path gets exact bilinear ruled B-spline sides and a rotated planar top
cap (positive degrees turn right-handed about the path direction); a
concentric round profile is unchanged by rotation and accepts any twist.
Twist on a curved, mitred, closed, oblique or off-centre profile is refused
with `NOT_IMPLEMENTED`.

Add `"holes": [outline]` with one concentric full-circle outline smaller than
the profile to hollow the sweep into a tube with a through bore; the two end
caps become annuli. One hole only; a non-circular, off-centre or non-coplanar
hole is refused. An off-centre round profile is only allowed on a single
straight run.

```json recipe
{
  "ops": [
    {"id": "elbow", "line": 1, "op": "sweep",
     "profile": [[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]],
     "path": [[0, 0, 0], [0, 0, 20], [20, 0, 20]]}
  ],
  "result": "elbow"
}
```

A hollow round elbow, outer radius 3, bore radius 2, legs 20 and 10 mm:

```json recipe
{
  "ops": [
    {"id": "pipe", "line": 1, "op": "sweep",
     "profile": [[-3, 0, 0], {"arc_through": [0, -3, 0]}, [3, 0, 0], {"arc_through": [0, 3, 0]}],
     "holes": [[[-2, 0, 0], {"arc_through": [0, -2, 0]}, [2, 0, 0], {"arc_through": [0, 2, 0]}]],
     "path": [[0, 0, 0], [0, 0, 20], [10, 0, 20]]}
  ],
  "result": "pipe"
}
```

A solid rod of radius 2 bent round a quarter arc of radius 10 mm (path from
`(0, 0, 0)` to `(10, 0, 10)` through `(10 - 10/√2, 0, 10/√2)`):

```json recipe
{
  "ops": [
    {"id": "rod", "line": 1, "op": "sweep",
     "profile": [[-2, 0, 0], {"arc_through": [0, -2, 0]}, [2, 0, 0], {"arc_through": [0, 2, 0]}],
     "path": [[0, 0, 0], {"arc_through": [2.9289321881345245, 0, 7.0710678118654755]}, [10, 0, 10]]}
  ],
  "result": "rod"
}
```

### gear

`gear` builds a standard full-depth involute spur gear. The pitch diameter is
`module * teeth`; the addendum is `module` and the dedendum is `1.25 * module`.
`pressure_angle_deg` defaults to 20. `thickness` is measured along `dir`, and
`at` is the centre of the bottom face. `bore`, when given, is the **diameter**
of a central hole and must stay inside the root circle.

The involute flanks are 200 chords per flank sampled at uniform radius steps
from the base (or root) circle to the tip circle, the same discretisation the
FreeCAD references use; tip and root lands are exact circular arcs. There is no
trochoidal root fillet and no undercut relief, so a gear with fewer than about
17 teeth is a geometric involute, not a manufacturable one. Omitting `bore`
builds a solid gear; no hole is added.

Only external straight spur gears are built. Helical, herringbone, bevel, worm
and internal gears, and a dedicated `rack` operation, are refused with
`NOT_IMPLEMENTED` rather than approximated. A straight-flank rack is a
trapezoid outline extruded as a `prism` (see
`examples/parts/rack_gear/rack_gear.json`). A meshing gear pair is written as
two `gear` operations: rotate the mate about its axis by `180 + 180/z2`
degrees, translate it by the centre distance `module * (z1 + z2) / 2`, and
combine the two with `fuse` (the result has two solids).

```json recipe
{
  "ops": [
    {"id": "gear", "line": 1, "op": "gear", "module": 2, "teeth": 8,
     "thickness": 8, "pressure_angle_deg": 20, "bore": 6}
  ],
  "result": "gear"
}
```

### hole

`hole` cuts a cylinder along the inward normal of the face its entry point
lies on. Give one entry with `at`, or several with `positions`; `face` names
the entry face by a point on it, which picks the face when an entry point sits
on an edge shared by two faces. Every `at`/`positions` entry must lie on that
one face: `face` forces all entries of the call onto the named face's region,
and a point over a hole, slot or cavity is not on the face. Separate faces,
even coplanar ones with the same normal (for example the two strips of a flat
face split by a raised tunnel), need one `hole` call per face, or omit `face`
so each point picks its own face. `depth` is measured along the hole's axis from
the entry point. Without `depth` the hole cuts through **every solid wall
along the ray**, including the far wall of a hollow shell; give `depth` (for
example the wall thickness) to cut only the entry wall. `dir` overrides the
inward direction and must point into the material.

`counterbore` opens the hole with a wider cylinder of `diameter` to `depth`
below the face along the axis. `countersink` opens it with a cone whose
`diameter` is the cone's diameter at the entry point's axial plane and whose
included `angle_deg` is usually 90. A step needs a planar entry face, but the
hole axis may meet that face at a slant: the plane then trims the cylinder or
cone in an exact ellipse or conic. A countersink whose cone is not steeper
than the slanted face is refused by name, because its opening would not close
on the face. The step's rim may run past a wall edge: the cone or cylinder is
cut through the side exactly, and a countersink cone keeps cutting onto a
neighbouring face that rises above the entry plane (when the rim leaves the
entry face, the cone is extended behind the entry point far enough to cover
that rise; a rim wholly on the entry face is not extended).

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": [80, 40, 8]},
    {"id": "bolts", "line": 2, "op": "hole", "base": "plate", "diameter": 5.5,
     "face": [40, 20, 8], "positions": [[10, 10, 8], [70, 10, 8],
     [10, 30, 8], [70, 30, 8]]},
    {"id": "counterbore", "line": 3, "op": "hole", "base": "bolts",
     "diameter": 6, "at": [40, 20, 8], "depth": 6,
     "counterbore": {"diameter": 11, "depth": 3}}
  ],
  "result": "counterbore"
}
```

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": [20, 20, 5]},
    {"id": "screw", "line": 2, "op": "hole", "base": "plate", "diameter": 3.2,
     "at": [2.5, 10, 5], "countersink": {"diameter": 8, "angle_deg": 90}}
  ],
  "result": "screw"
}
```

### slot

`slot` cuts a stadium: a rectangle with half-circle ends centred on `from` and
`to`, `width` across. `from` and `to` are the centres of the two semicircular
ends, **not** the overall ends: the cut extends `width/2` beyond each end, so
overall length = distance between `from` and `to` + `width`. For a 20 mm slot
spanning x = 30..50 with width 6, use `from` x = 33 and `to` x = 47. Both
points lie on one plane face, and the cut runs along that face's inward normal
(or `dir`). `depth` is measured from the face; without it the slot cuts
through **every solid wall along the ray**, including the far wall of a hollow
shell, so give `depth` (for example the wall thickness) to cut only the entry
wall. An open slot whose end runs off the face is fine; the boolean trims it.

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": [60, 30, 8]},
    {"id": "slot", "line": 2, "op": "slot", "base": "plate",
     "from": [24, 15, 8], "to": [36, 15, 8], "width": 8, "depth": 5}
  ],
  "result": "slot"
}
```

Here `from` x = 24 and `to` x = 36 with width 8 span x = 20..40, a 20 mm slot.

### linear, polar, mirror

Each pattern names a `base` shape and one earlier primitive `tool`; `mode` is
`"cut"` or `"fuse"`. `linear` places copies at `index * step` for
`index = 0..count`, so copy 0 is the tool where it was written. `polar`
rotates copies about the axis through `at` along `dir` over `angle_deg`
(default 360); a full turn divides the circle by `count`, a partial arc by
`count - 1`. `mirror` uses the tool and its reflection across the plane
through `at` with `normal`. The tool may be any earlier primitive, or any
built feature shape such as a filleted, chamfered, shelled or boolean result:
a primitive is rebuilt exactly at each placement, and any other result is
moved as a whole exact shape (every surface and boundary curve keeps its
type). `linear` accepts any primitive, including a `box` or `gear`. `polar`
and `mirror` accept any primitive; a turned or reflected `box` is expanded
into the exact prism over its moved base corners, while a rotated or mirrored
`gear` is refused (its tooth phase needs a frame the placement does not
carry); pattern a prism or cylinder instead. `mode: "fuse"` adds the whole
tool solid, including any part that reaches into a hollow cavity: on a shelled
or bored part fuse ribs or bosses onto the solid blank before cutting the
cavity, or trim the tool.

Without a `tool`, `mirror` mirrors the `base` shape itself and returns it.
That is the cheap way to make a handed pair; a whole shape can be mirrored,
rotated, moved or scaled with the transform operations below.

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": [60, 20, 10]},
    {"id": "hole", "line": 2, "op": "cylinder", "radius": 3, "height": 12,
     "at": [10, 10, -1]},
    {"id": "part", "line": 3, "op": "linear", "base": "plate", "tool": "hole",
     "count": 4, "step": [13, 0, 0], "mode": "cut"}
  ],
  "result": "part"
}
```

```json recipe
{
  "ops": [
    {"id": "disc", "line": 1, "op": "cylinder", "radius": 30, "height": 6},
    {"id": "hole", "line": 2, "op": "cylinder", "radius": 2, "height": 8,
     "at": [20, 0, -1]},
    {"id": "part", "line": 3, "op": "polar", "base": "disc", "tool": "hole",
     "count": 6, "mode": "cut"}
  ],
  "result": "part"
}
```

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": [40, 20, 10]},
    {"id": "hole", "line": 2, "op": "cylinder", "radius": 2, "height": 12,
     "at": [30, 10, -1]},
    {"id": "part", "line": 3, "op": "mirror", "base": "plate", "tool": "hole",
     "at": [20, 0, 0], "normal": [1, 0, 0], "mode": "cut"}
  ],
  "result": "part"
}
```

### translate, rotate, scale

These move a finished shape without rebuilding it. Every elementary surface
stays elementary: a plane stays a plane, a cylinder stays a cylinder with a
scaled radius, and a B-spline keeps its poles moved. Rigid moves (`translate`,
`rotate`) and `mirror` are exact; `scale` multiplies every length by `factor`
and every volume by `factor^3`. `rotate` turns counter-clockwise about `dir`
by the right-hand rule; `at` is a point on the axis. `scale` is uniform and
its centre is `at` (default the origin), so a shape far from the origin grows
in place.

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 10, 6]},
    {"id": "boss", "line": 2, "op": "cylinder", "radius": 3, "height": 8,
     "at": [10, 5, 6]},
    {"id": "body", "line": 3, "op": "fuse", "base": "block", "tools": ["boss"]},
    {"id": "moved", "line": 4, "op": "translate", "base": "body",
     "offset": [40, 0, 0]},
    {"id": "turned", "line": 5, "op": "rotate", "base": "moved",
     "angle_deg": 30, "at": [50, 5, 0], "dir": [0, 0, 1]},
    {"id": "part", "line": 6, "op": "scale", "base": "turned", "factor": 1.5,
     "at": [50, 5, 0]}
  ],
  "result": "part"
}
```

Mirroring a whole shape (no tool) gives the other hand of a pair:

```json recipe
{
  "ops": [
    {"id": "bracket", "line": 1, "op": "box", "size": [30, 12, 5]},
    {"id": "web", "line": 2, "op": "box", "size": [5, 12, 20],
     "at": [25, 0, 5]},
    {"id": "left", "line": 3, "op": "fuse", "base": "bracket", "tools": ["web"]},
    {"id": "part", "line": 4, "op": "mirror", "base": "left",
     "at": [0, 0, 0], "normal": [1, 0, 0]}
  ],
  "result": "part"
}
```

### thread

`base` must be a plain cylinder (external thread) or a coaxial tube made of
two cylinders and two flat ends (internal thread in its bore). The groove is
cut over `0 <= z <= length` from the base's low end; `length` defaults to the
base height and may not exceed it. `pitch` defaults to 1 and `depth` to 0.5.
`profile: "iso"` (default) is a 60 degree V groove whose axial mouth is
`2 * depth * tan(30 deg)` and must stay smaller than the pitch;
`profile: "square"` is a groove `pitch / 2` wide with radial walls. `internal:
true` threads the bore outward from the bore radius and needs a hollow base;
`internal: false` (default) threads the outside of a plain cylinder. `hand`
is `"right"` (default) or `"left"`. The crest stays at the base radius or
bore radius, the low end is always threaded, and when `length` is shorter
than the base the plain cylinder or bore continues above the thread with a
flat shoulder at `z = length`. The result is one valid closed solid built
directly (helical flanks are B-spline surfaces). Later `fuse`, `cut` and
`hole` operations build as long as the other bodies stay clear of the grooves
or cover one end of the thread completely: a bolt head, a flange or a knob on
the low end (flush with it or drawn over the first turns), a bore up the
middle, a lid over a threaded ring. A cut across the threads (a cross hole or
a screwdriver slot through the grooves), a body that fills part of a groove,
and a threaded solid used as the cutting tool are refused with
`NOT_IMPLEMENTED`. For a threaded hole, bore a plain hole and fuse in a tube
with an internal thread, as in the nut below. Measure, check, mesh and STEP
export work on the result.

A hex bolt, its head drawn 1 mm over the start of the thread:

```json recipe
{"ops": [
  {"id": "shaft", "op": "cylinder", "radius": 4, "height": 26, "at": [0, 0, 5]},
  {"id": "rod", "op": "thread", "base": "shaft", "pitch": 1.25, "depth": 0.7668,
   "length": 20},
  {"id": "head", "op": "prism", "vector": [0, 0, 6], "polygon": [[7.5, 0, 0],
   [3.75, 6.495, 0], [-3.75, 6.495, 0], [-7.5, 0, 0], [-3.75, -6.495, 0],
   [3.75, -6.495, 0]]},
  {"id": "bolt", "op": "fuse", "base": "rod", "tools": ["head"]}
], "result": "bolt"}
```

A hex nut: a threaded tube inside a hexagon with a bore wider than the grooves
and narrower than the tube:

```json recipe
{"ops": [
  {"id": "blank", "op": "cylinder", "radius": 6, "height": 6.5},
  {"id": "bore", "op": "cylinder", "radius": 3.4, "height": 6.5},
  {"id": "tube", "op": "cut", "base": "blank", "tools": ["bore"]},
  {"id": "threaded", "op": "thread", "base": "tube", "pitch": 1.25, "depth": 0.7,
   "internal": true},
  {"id": "hex", "op": "prism", "vector": [0, 0, 6.5], "polygon": [[7.5, 0, 0],
   [3.75, 6.495, 0], [-3.75, 6.495, 0], [-7.5, 0, 0], [-3.75, -6.495, 0],
   [3.75, -6.495, 0]]},
  {"id": "room", "op": "cylinder", "radius": 5, "height": 6.5},
  {"id": "ring", "op": "cut", "base": "hex", "tools": ["room"]},
  {"id": "nut", "op": "fuse", "base": "threaded", "tools": ["ring"]}
], "result": "nut"}
```

A threaded solid meshes like any other part: `kern mesh` writes a watertight
STL or 3MF of an M8 x 30 rod (radius 4, pitch 1.25, depth 0.7668) in a few
seconds, within the usual 0.1% of the exact volume. Time grows with the number
of turns; an M8 x 200 rod (160 turns) takes 10 s or more.

```json recipe
{"ops": [
  {"id": "shaft", "op": "cylinder", "radius": 3, "height": 10, "line": 1},
  {"id": "rod", "op": "thread", "base": "shaft", "pitch": 1.0,
   "depth": 0.5412658773652741, "line": 2}
], "result": "rod"}
```

### knurl

`knurl` is a named refusal, not a silent approximation: a true diamond knurl
needs a swept solid. The op returns `NOT_IMPLEMENTED` with a message that
names a polar pattern of V-grooves as the printable alternative.

### cut, fuse, common

The base and every tool must already exist. `tools: []` returns the base
unchanged, which is what OpenCASCADE does too. Cutting everything away is
`EMPTY_RESULT`, not an empty file.

`fuse` adds the **whole** tool solid, including any part that reaches into a
hollow cavity: on a shelled or bored part, fuse ribs or bosses onto the solid
blank before cutting the cavity, or trim the tool. Fusing first only keeps a
boss if the later cavity cut goes around it: a `cut` removes every point inside
its cutter, including earlier fused material there. For an open-top box with
internal corner posts, either draw the cavity cut around the posts or build the
floor, walls and posts by fusing solid pieces without a full-interior cut
afterwards. For two hollow rings that touch at a face and share a bore, fuse
the solid blanks first and cut the shared bore afterwards with `cut` rather
than fusing already-bored rings.

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "size": [40, 40, 10]},
    {"id": "hole", "line": 2, "op": "cylinder", "radius": 5, "height": 12,
     "at": [20, 20, -1]},
    {"id": "part", "line": 3, "op": "cut", "base": "plate", "tools": ["hole"]}
  ],
  "result": "part"
}
```

```json recipe
{
  "ops": [
    {"id": "base", "line": 1, "op": "box", "size": [20, 20, 10]},
    {"id": "boss", "line": 2, "op": "box", "size": [20, 20, 10],
     "at": [10, 10, 5]},
    {"id": "joined", "line": 3, "op": "fuse", "base": "base", "tools": ["boss"]}
  ],
  "result": "joined"
}
```

```json recipe
{
  "ops": [
    {"id": "a", "line": 1, "op": "box", "size": [20, 20, 10]},
    {"id": "b", "line": 2, "op": "box", "size": [20, 20, 10],
     "at": [10, 10, 5]},
    {"id": "overlap", "line": 3, "op": "common", "base": "a", "tools": ["b"]}
  ],
  "result": "overlap"
}
```

### fillet

`edges` is a list of selectors. `{"near": [x, y, z]}` names one edge: the
point must lie on exactly one edge of the base, within 1e-6 mm. Get it from
`inspect` (MCP `inspect` with `"what": "edges"`): every edge it reports has a
`near` array. A point on a corner belongs to several edges and is
`SELECTOR_AMBIGUOUS`; a point that touches nothing is `SELECTOR_NO_MATCH`.
`{"face": [x, y, z]}` names every real edge of the face the point is on, and
`{"all_edges": true}` names every real edge of the part. Never guess edge
numbers: kern has none.

One call applies its edges in the order given. When a later edge meets a corner
that an earlier edge's blend trims, its `near` can stop lying on the edge, and
the call answers `SELECTOR_NO_MATCH` naming that point. List the short edges at
a corner first, or split the work: fillet a corner-free group, `inspect` the
result, then add the next call on the new shape. A fillet also cannot be built
where a groove or hole cuts the face beside the edge before the rounding's
tangent line; that answers `NOT_IMPLEMENTED` naming the edge and the curved
face. The design that works is to fillet the fused body first and cut the
grooves afterwards (this is how the X motor mount is drawn).

A fillet of every edge (`all_edges`) on a thin plate works up to the
half-thickness limit: on a 50 x 50 x 4 box, radius 1.99 builds and 2.0 is
refused with `FILLET_TOO_LARGE` (at half the thickness the four side faces
would vanish), and on 50 x 50 x 5 radius 2.49 builds while 2.5 is refused.
Keep an `all_edges` radius under half the shortest edge, or name just the four
vertical corner edges (as a fan plate does).

`radius` is one number for the whole edge. A `radius2` beside it asks for a
fillet whose radius changes along the edge. That is built for one straight edge
between two planar faces with square ends: `radius` is the radius at the edge's
start vertex and `radius2` at its end vertex, and the blend is the exact
rational B-spline surface, matching OCCT. Several edges, a corner, a slanted
end or a curved side are refused by name (`NOT_IMPLEMENTED`), and a non-positive
or non-finite `radius2` is `BAD_INPUT`; a constant-radius solid is never
returned in place of a requested variable one.

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]},
    {"id": "rounded", "line": 2, "op": "fillet", "base": "block",
     "radius": 2, "edges": [{"near": [20, 20, 5]}]}
  ],
  "result": "rounded"
}
```

A whole face at once: every edge of the top is rounded, and each corner where
two of them meet closes with an eighth of a sphere.

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]},
    {"id": "capped", "line": 2, "op": "fillet", "base": "block", "radius": 2,
     "edges": [{"face": [10, 10, 10]}]}
  ],
  "result": "capped"
}
```

A concave (inside) edge is filled, not cut: the ball rolls in the notch and the
blend adds material. A round boss on a plate is one plane and one cylinder
meeting in a whole circle, so its base rounds into an exact quarter torus.

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "box", "at": [0, 0, 0], "size": [40, 30, 10]},
    {"id": "boss", "line": 2, "op": "cylinder", "at": [20, 15, 10],
     "dir": [0, 0, 1], "radius": 5, "height": 6},
    {"id": "body", "line": 3, "op": "fuse", "base": "plate", "tools": ["boss"]},
    {"id": "base", "line": 4, "op": "fillet", "base": "body", "radius": 1.5,
     "edges": [{"near": [20, 20, 10]}]}
  ],
  "result": "base"
}
```

A straight edge with a cylinder beside it is built when the cylinder's axis is
parallel to the edge: the top edge of a cylindrical groove, a flat milled on a
shaft, or the base of a half-round ridge fused on a plate. The groove's end
arcs are trimmed to the new tangent points; on a ridge the end arc is
lengthened onto the exposed cylinder instead. A circular rim about the
cylinder's axis is built too, as above; a fillet or chamfer whose trim would
reach or pass the rim's axis is refused by name. A chamfer on such an edge,
and a blend between two curved faces, are refused by name.

A blend follows the tangent continuation of a named edge, as OCCT does. On a
prism whose outline is a rounded rectangle (four straight edges and four
corner arcs meeting smoothly), naming any one edge of the top rim blends the
whole rim: a cylinder over each line, a torus over each arc, joined exactly at
the tangent points. This is still one closed solid; the radius must stay
smaller than the corner arcs and the wall height.

```json recipe
{
  "ops": [
    {"id": "plate", "line": 1, "op": "prism", "vector": [0, 0, 10],
     "polygon": [
       [5, 0, 0], [35, 0, 0], {"arc_through": [38.53553390593274, 1.464466094067262, 0]},
       [40, 5, 0], [40, 25, 0], {"arc_through": [38.53553390593274, 28.535533905932738, 0]},
       [35, 30, 0], [5, 30, 0], {"arc_through": [1.464466094067262, 28.535533905932738, 0]},
       [0, 25, 0], [0, 5, 0], {"arc_through": [1.464466094067262, 1.464466094067262, 0]}
     ]},
    {"id": "rim", "line": 2, "op": "fillet", "base": "plate", "radius": 1,
     "edges": [{"near": [20, 0, 10]}]}
  ],
  "result": "rim"
}
```

### chamfer

The same selectors work here. `distance` is the cut on both faces. `distance2`
cuts a different distance on the other face, and `angle_deg` gives the angle
from the reference face instead; either way the reference face is named by
`face`, or by a `reference` point beside a `near` selector on one of the edge's
two faces. The other distance is solved exactly.

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]},
    {"id": "beveled", "line": 2, "op": "chamfer", "base": "block",
     "distance": 2, "edges": [{"near": [20, 20, 5]}]}
  ],
  "result": "beveled"
}
```

One distance on the top face (the reference), another on the wall:

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]},
    {"id": "slanted", "line": 2, "op": "chamfer", "base": "block",
     "distance": 1, "distance2": 2,
     "edges": [{"near": [0, 10, 10], "reference": [10, 10, 10]}]}
  ],
  "result": "slanted"
}
```

An angle from the reference face, on every edge of the top at once:

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]},
    {"id": "slanted", "line": 2, "op": "chamfer", "base": "block",
     "distance": 1, "angle_deg": 30, "edges": [{"face": [10, 10, 10]}]}
  ],
  "result": "slanted"
}
```

A chamfer follows a tangent rim like the fillet: a plane over each straight
edge and a cone over each arc (45 degrees for one distance; the two tangent
lines give the exact plane or cone slope for `distance2` or `angle_deg`).
A two-distance or angle chamfer along such a chain uses one common reference
face for the whole chain; selecting edges that ask for different sizes is
refused by name.

### shell

`open_faces` selects the faces that are removed, with `near` or `face`; a point
on the middle of a face is unambiguous, and a point on an edge or corner is
not. `all_edges` has no meaning here.

```json recipe
{
  "ops": [
    {"id": "box", "line": 1, "op": "box", "size": [30, 30, 15]},
    {"id": "tray", "line": 2, "op": "shell", "base": "box", "thickness": 2,
     "open_faces": [{"near": [30, 15, 7.5]}]}
  ],
  "result": "tray"
}
```

A rounded-corner prism shell is accepted when its vertical corners are written
as `arc_through` arcs (with or without a hole) or when a box is filleted first.

Shell the blank first, then cut rim notches and finger holes through the wall;
cutting them from the solid before `shell` is refused, because shelling cannot
wall around a step or pocket yet. A planar notch cut into an already shelled
wall builds for most placements but can be refused by name at some exact
positions: on a disc of radius 30 and height 12 shelled 2 mm, a 10 x 8 x 6 box
notch at `x` 22..32, `y` -4..4, `z` 6..12 is refused (`NOT_IMPLEMENTED`, no
supported construction path), while the same notch at `z` 7..13 builds, and so
does a round finger hole through the wall. Nudge the cutter and retry.

### draft

`faces` selects the faces to rotate, with `near` or `face`; a point on the
middle of a face is unambiguous, and `all_edges` has no meaning here. The
neutral plane passes through `neutral_at` with normal `neutral_normal`; each
selected face turns about its intersection line with that plane until it makes
the final `angle_deg` with `pull` (as FreeCAD's `PartDesign::Draft` does; an
already slanted face is reset to that angle, not tilted further). `pull`
(default `[0, 0, 1]`) chooses which side the face tilts toward, and
`reversed: true` flips the sign of `angle_deg`. A planar face stays planar, so
all-planar solids (including polygonal holes) and planar loft walls are
rebuilt from their rotated face planes. Coaxial full-turn cylinder/cone
revolves (tubes, stepped tubes and shafts, cones) are rebuilt from their
drafted meridian profile, and a prism with circular holes drafts its planar
walls and coaxial hole walls exactly; the neutral plane is perpendicular to
the axis and `pull` lies along it. Angle 0 returns the base unchanged. Trimmed
or non-coaxial curved faces, split coplanar loft bands, spheres, tori and
B-spline faces are refused by name.

```json recipe
{
  "ops": [
    {"id": "block", "line": 1, "op": "box", "size": [20, 10, 12]},
    {"id": "tapered", "line": 2, "op": "draft", "base": "block", "angle_deg": 5,
     "faces": [{"face": [0, 5, 6]}, {"face": [20, 5, 6]},
               {"face": [10, 0, 6]}, {"face": [10, 10, 6]}],
     "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "pull": [0, 0, 1]}
  ],
  "result": "tapered"
}
```

### import

`path` is read relative to the working directory, or may be absolute. The file
must contain a valid closed solid (a `MANIFOLD_SOLID_BREP`, or a
`BREP_WITH_VOIDS` with void shells); a shell or surface model is
`NOT_IMPLEMENTED`, with the entity named. Length units may be millimetres,
metres or conversion-based inches; `AP203`, `AP214` and `AP242` headers are
accepted. Multi-solid files are read in full, and assemblies using
`NEXT_ASSEMBLY_USAGE_OCCURRENCE` transforms are read with those transforms
applied. Colours, presentation entities and product names are ignored; long
lines, scientific numbers and CRLF are accepted. Faces may carry planes,
cylinders, cones, spheres, tori, surfaces of linear extrusion or revolution
and B-spline surfaces (rational included, including periodic trimmed faces),
with line, circle, ellipse, hyperbola, parabola or B-spline trim curves. An
imported shape's edge/wire gap allowance is
`max(1e-7 * (1 + diagonal), 4 * uncertainty_mm)`, where `uncertainty_mm` is
the largest `UNCERTAINTY_MEASURE_WITH_UNIT` declared in the file (converted
to mm); kernel-built shapes keep the strict tolerance. Winding loops on
cylinder or torus charts are still refused (`UnsupportedSolid`).

```json recipe
{
  "ops": [
    {"id": "washer", "line": 1, "op": "import",
     "path": "examples/parts/washer/washer.step"}
  ],
  "result": "washer"
}
```

## Selectors, faces and `what`

A selector chooses entities in one of three ways:

- `{"near": [x, y, z]}`: the one edge (or, for `shell` and `draft`, the one face) within
  `1e-6` mm of the point. If the point lies on none, the answer is
  `SELECTOR_NO_MATCH`; if it lies on more than one (a corner, a shared edge),
  the answer is `SELECTOR_AMBIGUOUS`. Both messages say to run `inspect`.
- `{"face": [x, y, z]}`: a point on a face. A fillet or chamfer then blends
  every real edge of that face; a shell opens the face itself; a draft
  rotates the face itself. For a
  two-distance or angle chamfer the face is also the reference face.
- `{"all_edges": true}`: every real edge of the solid. A shell or draft does
  not take it (they work on faces), and a two-distance or angle chamfer cannot use it,
  because it needs one reference face per edge.

Seams are skipped, as in OCCT: a seam is where a periodic surface's parameter
wraps, not an edge of the solid. A selection is expanded before any blend:
when several selectors name the same edge it is blended once.

A blend follows the tangent continuation of a named edge, as OCCT does. When
the named edges are one planar face's whole outline and every junction is
tangent -- the top rim of a rounded-rectangle prism, four lines and four arcs
-- or an inner loop of a face (the rim of a slot or hole opening), the rim is
built in one pass: the walls are trimmed and the face shrunk by the blend
distance, a cylinder (fillet) or plane (chamfer) covers each line, a torus
(fillet) or cone (chamfer, 45 degrees for one distance, the exact slope for two
distances or an angle) covers each arc, and the exact quarter circle or section
line joins them at each tangent point. The shrunk loop must stay inside the
face's material region; a blend that would touch, cross or swallow another
boundary of that planar face is refused by name. The same holds for an open
smooth run of a planar face's outline that ends at sharp square corners along
straight edges of that outline (a D-shaped prism's straight back edge): the
leftover planar rim edge is trimmed by the two end seams and the flat corner
faces are rewritten to meet them exactly. Selecting one edge of a closed rim
or an open run blends the whole continuation, as OCCT does. A two-distance or
angle chamfer along a chain uses one common reference face (for example the
planar face itself).

A full circular rim is blended whole: between coaxial planes, cylinders,
cones, spheres and tori the trim is exact; on a tilted sphere cap (the rim's
axis differs from the sphere's stored chart axis) the sphere is re-expressed
as an exact latitude cap; on a cone, sphere or torus face already trimmed by
earlier booleans the chart loop is moved to the new rim latitude. Other
curved edges (partial circular arcs split by earlier cuts, traced B-spline
intersection curves) and a rim beside an earlier rounding cylinder refuse by
name.

`inspect` takes `"what"`:

- `"summary"`: counts, bounding box, volume and area.
- `"faces"`: each face's name, area, outward normal, surface kind and a `near`
  point on it.
- `"edges"`: each edge's name, length, endpoints, the names of its two faces,
  the angle between them, whether it is convex or concave, and a `near` point.
- `"all"`: the default, all of the above.

Face **names** are stable labels, not numbers: `<operation>.<surface>`, such as
`plate.xmin`, `plate.zmax` or `hole.side`. A repeated name gets `#2`, `#3`, and
so on. Use these names in `distance` rules. The same names appear in history
lines so a failure points back to the operation and line that made the face.

`inspect` is a tool for naming; it is not a mesh and does not approximate the
shape.

## Rules

A rule file is `{"rules": [rule, ...]}`. The same rules are the `rules`
argument of the MCP `check` tool.

| `type` | fields | passes when |
| --- | --- | --- |
| `valid` | - | the result is a valid closed solid. |
| `volume` | `min?`, `max?` (mm³) | the exact volume is inside the bounds. |
| `size` | `axis?` (`x`, `y`, `z`), `min?`, `max?` (mm) | one bounding extent, or the largest when `axis` is absent, is inside the bounds. |
| `solids` | `count?`, `min?`, `max?` | the number of solids matches. |
| `hole` | `diameter` (mm), `at?`, `count?`, `tolerance?` (mm) | there is an inward cylindrical face of that diameter, `count` times, with its axis through `at` within `tolerance` (default 1e-6). |
| `distance` | `from`, `to`, `min` (mm) | the minimum distance between two named faces is at least `min`. |
| `min_wall_thickness` | `min` (mm), `samples?` | the thinnest wall found by sampling each face (default 9 x 9 per face) is at least `min`. Hits on a face sharing an edge or vertex with the sample's face are contact at an edge of the same solid, not a wall, and are skipped. Trimmed faces are also sampled on their exact wire curves, boundary samples resolve tangent touches, and promising faces are refined; a true zero-width seam reports 0.000 mm. This is a sampled minimum: exact on a flat wall, and conservative on a curved or trimmed one (it can read slightly smaller from sampling, never larger), so raise `samples` when a curved wall away from boundaries matters. |

Failing rules are not silent: each failure names the rule, the measured number
and a hint. A bad rule file (unknown type, missing field, negative bound) is a
JSON refusal, because the checks could not run at all.

```json check
{
  "recipe": {
    "ops": [
      {"id": "plate", "line": 1, "op": "box", "size": [40, 40, 10]},
      {"id": "hole", "line": 2, "op": "cylinder", "radius": 5, "height": 12,
       "at": [20, 20, -1]},
      {"id": "part", "line": 3, "op": "cut", "base": "plate",
       "tools": ["hole"]}
    ],
    "result": "part"
  },
  "rules": {
    "rules": [
      {"type": "valid"},
      {"type": "volume", "min": 15100, "max": 15300},
      {"type": "size", "axis": "x", "min": 39.9, "max": 40.1},
      {"type": "solids", "count": 1},
      {"type": "hole", "diameter": 10, "at": [20, 20, 0], "count": 1},
      {"type": "distance", "from": "plate.xmin", "to": "hole.side", "min": 14},
      {"type": "min_wall_thickness", "min": 9.9}
    ]
  }
}
```

The block above shows the two objects that are separate arguments in real use:
the recipe and the rules file. `kern check recipe.json --rules rules.json`
takes them as files; MCP `check` takes both in one call.

## MCP tools

The server speaks MCP over stdio: one JSON object per line. Send
`initialize`, then `notifications/initialized`, then `tools/list` or
`tools/call`. A `tools/call` message has
`"params": {"name": "<tool>", "arguments": {...}}`. Every example below is that
`params` object, and every one is run by the test suite.

| tool | arguments | answer |
| --- | --- | --- |
| `run_model` | `recipe` or `recipe_path`; optional `step_out` | builds; reports result id, solid/face/edge/vertex counts, size and bbox; writes STEP with `step_out`. |
| `inspect` | `recipe` or `recipe_path`; `what` = `summary`, `faces`, `edges` or `all` | names faces and edges and gives `near` points. |
| `measure` | `recipe` or `recipe_path`, or `path` (a STEP or recipe file) | exact volume, area, centre of mass, inertia and bbox (`min`, `max`, `size`). |
| `check` | `recipe` or `recipe_path`; `rules` or `rules_path` | mass properties including bbox **and** rule counts/failures in one answer. |
| `render` | `recipe` or `recipe_path`; optional `out` | one PNG with four views, as an image block plus a text summary. |
| `export` | `recipe` or `recipe_path`; `out`; optional `deflection`, `angle`, `max_edge` | writes STEP, STL or 3MF by the extension; `out` is required. |
| `import_step` | `path`; optional `out` | reads a STEP solid, reports validity and mass properties; rewrites with `out`. |
| `drawing` | `recipe` or `recipe_path`, or `path` (a STEP file); `out`; optional `format`, and `face`, `near`, `section` or `view` (+ `hidden`) | writes a DXF R12 or SVG outline, section or projection; see `docs/mcp.md` for the reply. |
| `help` | `topic` = `recipe`, `rules`, `tools`, `workflow` or `all` | the built-in reference text. |

`recipe` may be the JSON object itself or its text. `recipe_path` is used when
`recipe` is absent. Giving a tool an argument it does not have is a refusal
that lists its real arguments, so a misspelt `rule` cannot silently run with no
rules.

### run_model

```json mcp
{
  "name": "run_model",
  "arguments": {
    "recipe": {
      "ops": [
        {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]}
      ],
      "result": "block"
    }
  }
}
```

### inspect

```json mcp
{
  "name": "inspect",
  "arguments": {
    "recipe": {
      "ops": [
        {"id": "plate", "line": 1, "op": "box", "size": [40, 40, 10]},
        {"id": "hole", "line": 2, "op": "cylinder", "radius": 5,
         "height": 12, "at": [20, 20, -1]},
        {"id": "part", "line": 3, "op": "cut", "base": "plate",
         "tools": ["hole"]}
      ],
      "result": "part"
    },
    "what": "edges"
  }
}
```

### measure

`recipe_path` works anywhere `recipe` does; this example reads a shipped part.

```json mcp
{
  "name": "measure",
  "arguments": {"recipe_path": "examples/parts/washer/washer.json"}
}
```

### check

A failing rule comes back as a tool error whose text is this same JSON, with
`ok: false`, `checks.failed` greater than zero and the failures listed. The
mass properties are still present, so the next iteration does not need a second
call.

```json mcp
{
  "name": "check",
  "arguments": {
    "recipe": {
      "ops": [
        {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]}
      ],
      "result": "block"
    },
    "rules": {
      "rules": [
        {"type": "valid"},
        {"type": "volume", "min": 3900, "max": 4100},
        {"type": "solids", "count": 1}
      ]
    }
  }
}
```

### render

```json mcp
{
  "name": "render",
  "arguments": {
    "recipe": {
      "ops": [
        {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]}
      ],
      "result": "block"
    },
    "out": "block.png"
  }
}
```

### export

The extension chooses the format: `.step`/`.stp`, `.stl` or `.3mf` (a minimal
millimetre 3MF package). For a mesh, `deflection` is the largest allowed
distance in mm between a triangle and the exact surface (default 0.05 mm at
printer scale, scaled with the part size below 10 mm or above 1000 mm), and
optional `angle` (degrees) and `max_edge` (mm) limit the
triangle normals and edges. A STEP file stays exact; a mesh never does.
On the command line the same extension rule applies to `kern mesh`: `--out
part.3mf` selects 3MF without `--format` (an explicit `--format stl|3mf`
wins), and `kern mesh --out *.step` is refused with a hint to use `kern build`.
`kern build -o *.3mf`, `kern build --stl *.step` and `kern build --stl *.3mf`
are refused with hints to use `kern mesh` and `-o`; `kern run --out *.3mf` is
refused with a hint to use `kern mesh`. A refused extension writes no file.

```json mcp
{
  "name": "export",
  "arguments": {
    "recipe": {
      "ops": [
        {"id": "block", "line": 1, "op": "box", "size": [20, 20, 10]}
      ],
      "result": "block"
    },
    "out": "block.stl",
    "deflection": 0.1
  }
}
```

### import_step

```json mcp
{
  "name": "import_step",
  "arguments": {
    "path": "examples/parts/washer/washer.step",
    "out": "washer_normalized.step"
  }
}
```

### help

Start here when an argument or a field is unclear. The same text is available
without the server through `docs/for-ai.md` (this page) and the other guides
under `docs/`.

```json mcp
{"name": "help", "arguments": {"topic": "recipe"}}
```

## Error codes

| code | meaning | what to do next |
| --- | --- | --- |
| `BAD_INPUT` | The recipe or rule file is malformed: bad JSON, missing or wrong-typed field, a negative size, a bad number. | Read the message; it names the field. Fix the JSON, not the geometry. |
| `UNKNOWN_REFERENCE` | `base`, `tools`, `tool` or `result` names an id that no earlier operation made. | Move the operation, or fix the id. The message lists the ids that do exist. |
| `SELECTOR_NO_MATCH` | A `near` point is not on the edge or face it should select. | Run `inspect` and copy the entity's own `near` array. |
| `SELECTOR_AMBIGUOUS` | A `near` point lies on more than one entity (a corner, a shared edge). | Pick a point in the middle of the one edge or face; do not use a corner. |
| `EMPTY_RESULT` | The operation leaves no material (for example a cut that removes the whole base). | Change the cut, or check the tool's position and size. |
| `FILLET_TOO_LARGE` | The fillet radius or chamfer distance does not fit between the neighbouring faces. | Reduce the radius or distance, or move the feature that is too close. |
| `BLEND_FAILED` | Reserved by the contract for a blend that exists but cannot be computed. | This build does not emit it yet: an unsupported blend is `NOT_IMPLEMENTED` and names the edge. |
| `BOOLEAN_FAILED` | Reserved by the contract for a boolean that exists but cannot be computed. | This build does not emit it yet: an unsupported boolean is `NOT_IMPLEMENTED` and names the operands. |
| `INVALID_RESULT` | The built shape is not a valid closed solid, so it is refused rather than written. | Fix the geometry or the operation; a file is never written for it. |
| `NOT_IMPLEMENTED` | The operation is understood but this build cannot do it correctly. | Do not weaken the part silently: use a supported construction, or read `docs/limits.md` and report it. |

`NOT_IMPLEMENTED` is the honest answer for a gap. A wrong solid is much worse
than a refusal.

## Common mistakes

These are real refusal messages, with what they mean:

| message (shortened) | fix |
| --- | --- |
| `check does not take 'rule'; it takes ...` | Tool arguments are exact. `rules` and `rules_path`, not `rule`. |
| `the id 'a' is used twice` | Every operation needs its own id; later ops find shapes by id. |
| `the recipe asks for the result 'b', but no operation makes it` | The `result` id must be one of `ops`; ids are not forward references. |
| `no edge passes through the selector point` / `more than one edge passes through the selector point` | Run `inspect`; use the `near` array of exactly one edge, never a corner. |
| `the 'fillet' lists no edges` | A fillet needs at least one `{"near": [...]}` in `edges`. The same holds for `chamfer`, for `shell`'s `open_faces` and for `draft`'s `faces`. |
| `the 'f' (fillet) has a field 'radus' that it does not use. Its fields are ...` | Field names are exact. Every operation and selector is checked before it is built: a misspelled or extra field is `BAD_INPUT`, naming the field, the op and the line, instead of being dropped silently. |
| `removes every point, so there is no solid to write` | The cut removed all material. Move or shrink the tool. |
| `the radius is too large for the faces beside the edge` | Reduce `radius` (or `distance`) so the blend fits the local material. This code is only used when the radius really is too large; if a groove, hole or earlier rounding cuts the corner, the answer is `NOT_IMPLEMENTED` and names that edge. |
| `cannot be built by this kernel yet: ...` | This is `NOT_IMPLEMENTED`; the message names the surface or feature. See `docs/limits.md`. |
| `the radius is too large for the faces beside the edge` on `all_edges` of a thin plate | The `all_edges` radius is at or over half the plate thickness: lower it below half, or fillet only the vertical corner edges. |
| `(cut) ... no supported construction path` when notching a shelled wall | Shift the cutter slightly (for example raise a rim notch by 1 mm) or use a round finger hole; cutting the notch before `shell` is refused too. |
| `export needs 'out'` / `export cannot tell the format from ...` | `out` is required and must end in `.step`, `.stp`, `.stl` or `.3mf`. |
| `line` is absent from a refusal | The recipe did not carry the `line` field. Add the source line to every op so the message points at it. |
| `the circular profile is centred ... from the origin` | For a curved or mitred sweep, draw the round profile at the origin (0, 0, 0); `path[0]` moves it to the path start, so profile coordinates are not relative to `path[0]`. |
| `slot` comes out longer than asked | `from` and `to` are end-centres: overall length = distance + width. Move each end in by `width/2`. |
| a hole or slot also cuts the far wall | With no `depth`, every solid wall along the ray is cut. Give `depth` (for example the wall thickness) to cut only the entry wall. |
| a hole is missing or a hollow part gets heavier | Fusing adds the whole tool. On a hollow part, fuse ribs/bosses before cutting the cavity or trim the tool. |
| `the 'holes' (hole) entry point at [...] is not on the face chosen by 'face'` | `face` forces every entry of that call onto one face region. A point over a hole, slot or cavity, or on a separate coplanar face, is outside it: put the entries on the named face, omit `face` so each picks its own face, or call `hole` once per face. |
| a fused post, rib or boss vanished after a cavity cut | A later `cut` removes everything inside its cutter, including earlier fused material. Draw the cavity cut around the bosses you want to keep, or fuse walls and bosses without a full-interior cut afterwards. |

## Not yet

These are refused today rather than approximated; the refusal names the feature
and the line:

- General offsets of free-form faces, and shells whose offset cannot be
  derived.
- Cuts or blends that need a shape this build does not make (some torus and
  cone intersections, a tangent chain beside an earlier fillet, a partial
  circular rim cut across by another face into a non-elementary runout).
- A variable-radius fillet (`radius` plus `radius2`) on several edges, a
  corner, a slanted end or a curved side (one straight edge between planar
  faces with square ends is built).- Skew, non-closing or tangent-intersection curves that the numeric
  intersector cannot trace.
- STEP winding loops on cylinder or torus charts (double-cone winding loops,
  multi-solid/assembly/unit/AP203-AP214-AP242 files and B-spline surfaces are
  read; see the `import` section above).
- Shelling a prism with slots, counterbores or blind holes; only full round
  through-holes and the profiles listed in `docs/limits.md` are supported.
- Drafting solids with curved faces other than full-turn coaxial
  cylinders/cones and circular hole walls, trimmed or partial-turn curved
  faces, faces whose wires mix lines and arcs, split coplanar loft bands, or
  a curved solid whose pull direction is not along its axis. There is no
  tapered-extrude field and no 2D wire offset operation.
- Overlap-between-solids rules; unknown rule types are refused, not skipped.
  `min_wall_thickness` is sampled, not proved.
- Diamond knurls: the `knurl` operation refuses with `NOT_IMPLEMENTED` and
  names a polar pattern of V-grooves as a printable alternative. Pattern
  copies must be primitives: a box tool is expanded to its exact prism when
  turned or reflected, but a gear tool cannot be turned or reflected (its
  tooth phase needs a frame the placement does not carry). Threads whose base
  is not one plain cylinder or one coaxial tube (for example a shaft with a
  head) are refused; thread the shaft before adding the head, or use separate
  parts.
- Tilted loft sections and arc outlines that are not a full circle (half
  circles, D-shapes, rounded outlines); smooth lofts of more than 26 sections
  (above the B-spline degree limit). Polygon, full-circle and mixed
  circle/polygon lofts in parallel planes, ruled or smooth, are built: exact
  planes and cone/cylinder bands where possible, bilinear or general B-spline
  lateral faces over exact rims otherwise. Planar paths and round sweeps along
  straight, polyline or tangent circular arcs are built exactly.
- Multi-hole sweeps, non-circular or off-centre sweep profiles on bends,
  non-tangent arc joins, non-planar closed mitred rings, closed tangent loops
  whose seam does not close, and twist on curved, closed, oblique or
  off-centre profiles.

## Where to read next

- [`design.md`](design.md) - the contracts behind recipes, errors, names and
  checks.
- [`checks.md`](checks.md) - the rule file in more detail.
- [`limits.md`](limits.md) - every known refusal and the OCCT difference.
- [`mcp.md`](mcp.md) - the server, transport and a worked session.
- [`AI-CLI.md`](AI-CLI.md) - driving the `kern` command line with `--json`.
- [`../examples/parts/`](../examples/parts/) - thirty-three printable parts with
  recipes, rules, STEP, STL and PNG.
