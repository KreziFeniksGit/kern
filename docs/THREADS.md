# Threads: how FreeCAD and OCCT build them, and what kern builds

This note records the investigation behind the `thread` operation. All
FreeCAD numbers below were measured with FreeCAD 1.1.4 (OCCT 7.8.1) on
2026-12-19; the probe scripts are not part of the repository.

## 1. What FreeCAD 1.1.4 has

- **`Part.makeThread(pitch, depth, height, radius)`** does not build a threaded
  solid. It returns a decorative helical strip: two `BSplineSurface` faces and
  two `Cylinder` faces, 10.32 mm3 and a loose bounding box for pitch 1, depth
  0.5, radius 3, height 10. `check(True)` reports `InvalidCurveOnSurface`.
- **Fasteners / Thread workbench** is not installed in the standard FreeCAD
  1.1.4 `Mod` directory (only the stock workbenches are present).
- **`Part.makeHelix(pitch, height, radius)`** returns one edge carrying a
  non-rational `BSplineCurve`: degree 13 and 98 poles for 10 turns at radius
  3, exact length 188.7606 (10 turns of radius 3 and pitch 1), radial
  deviation up to about 5e-6, and a control-point box about 7% too wide in x
  and y. `Part.makeLongHelix` is much coarser (about 0.17 mm radial
  deviation) and is not suitable for a solid.
- **`PartDesign::SubtractiveHelix`** is the working way to make a real
  external or internal thread. A profile sketch is drawn in an axial plane
  (the ISO V triangle or the square groove rectangle), then swept along a
  helix about the sketch's vertical axis and subtracted from a pad. Internally
  it calls OCCT's helical sweep (`BRepOffsetAPI_MakePipeShell` with a Frenet
  trihedron) and a boolean cut against the base. The same low-level API is
  reachable from Python as `Part.BRepOffsetAPI.MakePipeShell`: add the wire,
  `setFrenetMode(True)`, `setMaxDegree(8)`, `build()`, `makeSolid()`, then
  `shape()` is a valid solid tool.

## 2. What OCCT produces for a thread

`BRepOffsetAPI_MakePipeShell` sweeps the profile along the helix and returns
approximated B-spline surfaces, not an exact analytic helicoid. For a
single-turn tool the flank sweep is a ruled `BSplineSurface` of degree
(1, 7..8) with 2 by 15..23 poles; `PartDesign::SubtractiveHelix` uses degree
(1, 10) with 2 by 11 poles per turn. A multi-turn tool boolean cut against a
cylinder hangs FreeCAD/OCCT (over 300 s for the M6 test); cutting one turn at
a time takes about 1-3 s in total. The final solid is a valid closed shell of:

- one exact `Cylinder` face for the crest land (or two for an internal thread),
- non-rational `BSplineSurface` faces for the helical flanks, split per turn
  and at the ends,
- two planar end faces (`Plane`) trimmed by the helical groove; when the
  groove is extended 1.25 pitches beyond both ends, the end faces are cut
  with the thread profile rather than being full circles.

### Real FreeCAD 1.1.4 numbers

Groove definitions used for the reference solids:

- **ISO triangle**: 60 degree included V groove, radial depth `D` (the
  measuring depth `5H/8` for the standard coarse pitches, `H = sqrt(3)/2`),
  crest opening `2 D tan(30 deg) = 1.1547 D` along the axis.
- **Square**: axial groove width `P/2`, radial depth `D`.

The groove is swept with 1.25 pitch of overshoot past both ends of the
cylinder and subtracted (`PartDesign::SubtractiveHelix`, `LeftHanded`
according to the hand):

| Solid | Volume (mm3) | Area (mm2) | Faces | Edges | Vertices |
| --- | ---: | ---: | ---: | ---: | ---: |
| M6x1 L10, ISO, D=5H/8, right | 252.77806887245367 | 335.87978237766976 | 26: 23 BSplineSurface, 2 Plane, 1 Cylinder | 62 | 38 |
| M6x1 L10, ISO, D=5H/8, left | 252.77742402265534 | 335.87912019143033 | 26: 23 BSplineSurface, 2 Plane, 1 Cylinder | 62 | 38 |
| M8x1.25 L20, ISO, D=5H/8*1.25, right | 905.0268316320432 | 854.8176477607823 | 38: 35 BSplineSurface, 2 Plane, 1 Cylinder | 92 | 56 |
| M6x1 L10, square width P/2, D=0.5 | 239.54659553652 | 393.7744125981904 | 35: 32 BSplineSurface, 2 Plane, 1 Cylinder | 79 | 46 |
| M6x1 V internal, tube Ro=5 bore R=3, L10 | 468.8543603454798 | 735.7194244000001 | 27: 23 BSplineSurface, 2 Cylinder, 2 Plane | 65 | 40 |

All five are single solids, `isValid() == True`, `isClosed() == True`,
`check(True) == None`. The flank faces of the external solids are degree
(1, 10) B-splines with 2 by 11 poles; the crest cylinder areas are 70.68628
(M6), 188.4972 (M8) and 94.24788 (square), and the two end planes each have
area 25.27777 (M6 V; a full pi R^2 disk is 28.27433), 45.25124 (M8) and
23.95465 (square).

The exact ideal integral for a helical groove cut through a cylinder of
radius `R` and length `L` (no end overshoot effect in the volume) is:

- ISO external: `pi R^2 L - (2 pi / sqrt(3)) D^2 (R - D/3) L/P`
- ISO internal (bore radius `R`): `pi (Ro^2 - R^2) L - (2 pi / sqrt(3)) D^2 (R + D/3) L/P`
- square external: `pi R^2 L - pi D (R - D/2) L` (width `P/2`, one groove per
  pitch)
- square internal: `pi (Ro^2 - R^2) L - pi D (R + D/2) L`

For the rows above the ideal volumes are 252.77762285850883 (M6 V),
905.0244551033134 (M8), 239.54643983622174 (M6 square) and 468.85415664008025
(internal M6). FreeCAD's B-spline approximation is within 2.6e-6 relative of
these (its area similarly differs from the exact ideal surface by a few parts
in 10^5 because the sweep is a polynomial approximation of the helix).

## 3. What kern builds

`thread` builds the same ideal geometry directly as a boundary
representation, without booleans (kern booleans refuse B-spline faces). The
code is `crates/kern-topo/src/threads.rs`.

- **Base recognition.** The base must be one solid whose outer shell is one
  plain cylinder plus two parallel planar ends (external thread on a plain
  cylinder) or two coaxial cylinders plus two parallel planar ends (internal
  thread in a tube's bore). The axis, height, outer radius and bore radius are
  read from those faces; anything else (a shaft fused to a head, tilted ends,
  hollow solids with inner cavities, other surfaces) is refused with
  `UnsupportedFeature` naming the supported base. The result is built
  directly in the base's world frame, so any axis, position and orientation
  work without transforming a B-spline surface afterwards.
- **One ribbon per profile piece per turn.** In the local frame (`z` along
  the axis from the low end) the thread surface is the helical sweep of the
  profile loop `(delta, radius)` across one pitch:
  `S(u, v) = (r(v) cos 2 pi u, r(v) sin 2 pi u, k P + phi P + delta(v) + s P u)`
  with `s = +1` right-hand, `-1` left-hand, `phi` a small profile phase (zero
  unless needed, see below). Every profile piece becomes one degree-(13, 1)
  non-rational `BSplineSurface` patch on a unit chart square `(u, v) in [0,1]^2`:
  the two pole rows sit on the two profile corners of the piece, and the 15
  poles in `u` are the unit-circle interpolation at the clamped knot vector
  `[0 (x14), 0.5, 1 (x14)]`, solved once by a 15x15 collocation at the
  Greville abscissae. The `z` coordinate is linear and exact; the circle
  interpolation reproduces the helix to a measured relative radial deviation
  of about 4e-9 (the collocation matrix conditioning; a Python check gave a
  2.2e-16 residual at the nodes), far tighter than FreeCAD's degree-10 sweep
  at 2.6e-6 relative volume error. The helix has a linear-in-angle term next
  to `cos`/`sin`, so a single rational surface cannot carry it exactly;
  polynomial B-splines are the honest representation.
- **Pieces.** ISO 60 degree V: two straight flanks plus the crest land
  (`c0 = (-w, R), c1 = (0, R -/+ D), c2 = (w, R), w = D / sqrt(3)`; the sign
  is `-` external, `+` internal, and the last piece runs from `c2` to next
  turn's `c0`). Square: two radial walls (constant `delta = -/+ P/4`), the
  root land and the crest land. Square walls have a constant-height seam; a
  small phase `phi` (an irrational fraction of the pitch, moved by a second
  irrational step if needed) keeps no wall seam exactly in an end plane at
  `z = 0`, `z = length` or `z = height`, where it would be shared by three
  faces.
- **Clipping.** Each ribbon is clipped in its chart square to
  `0 <= z(u, v) <= length` by Sutherland-Hodgman; an unclipped piece keeps
  `FaceDomain::Rectangle { 0..1, 0..1 }`, a clipped piece gets the clipped
  polygon as a `Trimmed` loop (`z` is linear in `(u, v)`, so the clip can
  only add straight chart edges). The natural surface normal is outward for an
  external thread (`same_sense = true`) and inward for an internal one
  (`same_sense = false`); wires are the polygon edges, reversed when needed
  so the material is on the left.
- **Shared edges.** Every seam (`u = 0` / `u = 1` between turns) is one exact
  `Line`; every helical corner (`v = 0` / `v = 1`) is one non-rational
  degree-13 `BSplineCurve` with the same poles as the adjacent surfaces, keyed
  per turn so the last piece of a turn and the first piece of the next turn
  share it. A clipped edge on `z = 0` or `z = length` is a degree-7
  interpolating `BSplineCurve` through 25 surface samples (the exact spiral
  where a flank or wall meets the plane); crest cut edges are flagged so the
  finishing can tell them from groove edges. Vertices come from one
  `vertex_at` point factory, so two faces meeting at a point always share the
  vertex. Every edge is used once forward and once backward.
- **End treatment.** `length` defaults to the base height and may not exceed
  it (a hair above is clamped). When the thread spans the full height, both
  end planes are wavy caps: the closed loop of cut edges at that height, with
  the groove open through the plane, exactly as the overshoot cut produces
  (a disk for an external thread, an annulus down to the bore for a tube).
  When `length < height`, the plain part above stays a full-radius cylinder
  (external) or bore cylinder (internal) with the `theta = 0` seam line; at
  `z = length` a planar shoulder (facing `-z`, since the plain part above
  overhangs the groove) closes the pocket between the exact circular arc
  `G` at radius `R` spanning the groove opening and the wavy groove chain,
  and the outer/bore edge at `z = length` is the circular chain of crest cut
  edges plus arc `G`. The end planes and shoulders are exact `Plane` faces
  with dense counter-clockwise chart polygons (and exact boundary loops from
  their edges where the mass pass uses them). `length` within 1e-9 relative
  of the height counts as full length.
- **Internal thread**: the bore wall is threaded outward from the bore radius
  by `depth`; the outer cylinder stays the base's outer radius, and the outer
  shell is a plain `Cylinder` face over the full height.

Because the faces are split per turn and per profile piece, a 10-turn M6 rod
has more faces than FreeCAD's 26 (roughly four per turn plus caps and seams);
the volume and area match the exact ideal values. `kern check` validates the
closed shell, edge-on-surface, material side, wire clearance and mass; STEP
export writes plain `B_SPLINE_SURFACE_WITH_KNOTS` faces and
`B_SPLINE_CURVE_WITH_KNOTS` edges, and FreeCAD reads the result as one valid
closed solid.

### What kern refuses

- `knurl` remains a named refusal (needs a swept diamond pattern).
- A base that is not a plain cylinder or a coaxial tube (for example a shaft
  fused to a head, or two cylinders) is refused with a message naming the
  supported base; use a cylinder or a cylinder with a coaxial bore.
- `depth` wider than the pitch allows (`2 depth tan 30 >= pitch` for ISO),
  `depth` reaching the axis or through the wall, `length <= 0` or
  `length > base height`, an internal thread on a plain cylinder, and a
  non-positive/zero pitch or depth are bad input errors, not approximations.
- `thread` does not imitate partial thread run-out or chamfers; the groove
  ends square at the requested length/end planes as described above.

## 4. Tests and comparison

Tests compare kern's volume and area against the FreeCAD numbers in the
table (within 1e-4 relative, as required by the job; in practice within
1e-5 because FreeCAD's own sweep deviates from the exact ideal by ~2.6e-6),
check that left hand has the same mass as right hand, check the internal nut
and the three cookbook parts (`bolt`, `nut`, `threaded_rod`), and write STEP
files that FreeCAD reads back as a single valid closed solid.
