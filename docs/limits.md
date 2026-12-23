# Known limits

Paths under `evidence/` name development records that are not part of this repository.

This page is the honest edge of the kernel: what it refuses, what it measures
differently from OpenCASCADE, and the two judge cases that needed a per-case
tolerance. Nothing here is hidden by a loosened tolerance or a skipped test.
Every refusal is a `NOT_IMPLEMENTED` line that names the operand or surface
pair and the script line.

## Booleans and the numeric intersector

- **Cones and tori as operands:** a cone or torus builds when the kept surface
  is a band between two latitude circles (circles about its own axis), or a
  torus band between two loops that each wind once around the tube with
  contractible holes from other operands, clear of both chart seams, trimmed
  inside its chart. A kept
  region cut by a non-latitude curve that does not form such a band is refused
  as `NOT_IMPLEMENTED`. For a
  `hole` the refusal names the limit and the bodies that accept holes (boxes,
  cylinders, prisms and spheres): a vertical hole through the tube of a torus
  is refused, while FreeCAD 1.1.4 (OCCT 7.8.1) builds it (round 14,
  `torus_vertical_hole`, 58967.694 mm3 against the exact integral
  58967.562 mm3). Other non-latitude cuts (`cut`, `fuse`, `common`) may still
  report only the generic `this combination of solids or surface pairs has no
  supported construction path in this build ...` message (it names the likely
  cause — a boolean where a cone, sphere or torus face meets another face, or
  a solid carrying an exact tangency — and suggests reordering or resizing).
  When the intersector recognises the exact limit, the message names the
  faces and the remedy: cone latitude-circle rings, torus inside/outside
  switches, tangent-inside cylinders, tangency/open-intersection pairs, and a
  kept region that would be the outside of its boundary loop
  (`evidence/round26/ERROR_QUALITY.md`).
- **Tangent boss on a shelled wall:** the round-25 minimal repros
  (`evidence/round25/repro_tangent_boss_cut.json` and
  `repro_tangent_boss_hole.json`) now build (volumes `2128.4263283357473` and
  `2181.249161394593`), fixed by the round-25 tangent-line candidate change.
  A harder hard-round variant (`e01`: bosses exactly tangent to the inside wall
  of a filleted shelled box, then a cutout through the wall) is still refused
  by name; see "Hard-round and stress-limits" below.
- **Skew cylinder pairs:** a pair whose traced curve does not close, or whose
  trace hits a blind spot, is refused. Perpendicular axes that meet use the
  closed-form oval fast path; skew pairs are routed to the tracer.
- **Tangencies are detected but not traced.** A plane grazing a torus, a cone
  and a cylinder meeting along a tangent generator, and the four touch points
  of two equal tori reach the intersector to `1e-10`, and every point reports
  `tangent()`. A traced point with no usable marching direction is a blind
  spot; the tracer returns `NOT_IMPLEMENTED` rather than a curve that skips
  over it.
- **Sphere and cylinder pairs** build for the cases the judge and fuzz send:
  a sphere/sphere fuse keeps the complement of the traced chart loop; a
  cylinder/sphere fuse keeps the spherical cap inside the loop and the
  cylinder wall gets the loop as a hole.
- **Torus cut by a radial cylinder (bench2 xh12/xh13):** a radial cylinder
  narrower than a torus's tube, on an axis through the torus centre in its
  equatorial plane and reaching the tube's centre circle, cuts the torus in a
  curve this build cannot trace exactly. The operation is refused by name
  (`NOT_IMPLEMENTED`) instead of returning a near-miss solid, so bench2
  reports 98 PASS / 2 REFUSED / 0 WRONG for `xh12_spoked_handwheel` (fuse)
  and `xh13_gimbal_ring` (cut). A radial pocket that stops before the tube is
  not refused (`evidence/v0.1_scorecard/results/bench2_latest.json`).
- **Tangent tools and sphere chart poles:** a cut or fuse tool tangent to two
  boundary faces can pinch the kept material into separate solids; each solid
  is built and validated separately (a cylinder tangent to two sides of a box
  leaves the small corner sliver plus the rest, the two solids FreeCAD reports
  for `tan_08`). A curved face and a same-solid planar face meeting along a
  tangent line without a shared edge (for example a cylindrical boss tangent
  to a cavity wall after a `fuse`) keep that tangent line as a candidate in a
  later boolean, so a later cut or hole splits the boss rim at the tangency
  and builds. A sphere patch whose boundary passes through a chart pole
  stays a trimmed patch across later booleans even when the pole's longitude
  is undefined in the chart (`im4_12`): the pole is kept on a vertical chart
  edge instead of letting rounding pick another branch.
- **Oblique round sweeps as operands:** a straight oblique circular sweep is
  a rational B-spline tube with planar circular or annular caps. A `cut` by
  one coaxial tube with parallel caps (a through hole or a blind bore opening
  at an end, with the tool narrower than the base) is rebuilt exactly from
  sheared circular walls and planar caps. Other booleans, enclosed voids and
  unrelated B-spline operands are refused with `NOT_IMPLEMENTED`.

## Features

- Shells are built for boxes with any subset of their sides open (one to five;
  the four-wall sleeve and the L or U rim included), for cylinders and cones
  with either or both ends open (a two-end cylinder is a plain tube with an
  annular rim at each end),
  for solids of revolution made of coaxial planes, cylinders, cones and tori
  (including a rolled rim), and for prisms whose end profile is lines, circles
  and arcs with convex or reflex corners: an L-bracket, U-channel, plus,
  hexagon, or a box whose vertical edges are rounded by a fillet. A prism may also have
  round through-holes that are full circles on both ends and parallel to the
  axis; the cavity then keeps a boss of `thickness` round each hole, and an
  open end gets a ring. A through-hole may be widened at the open end into a
  counterbore: the boss then widens at the step with an exact quarter torus,
  and the offset step is an annulus, so volume and area stay closed forms. The
  wide side must be the open end; a counterbore that opens at the closed end,
  one whose radius leaves no ring of material, and a hole with more than one
  step are refused by name. A hole too close to the side or to another hole
  is refused by name, as are holes bounded by several edges (slots) and blind
  holes. A drilled prism open at both ends is refused: the boss would be a
  separate solid, which is what OCCT also refuses. A prism whose rounded
  corners are written directly as `arc_through` arcs in the polygon also
  shells open-top without a hole: tangent arc/line joins are snapped to their
  exact meeting points before the inner walls and vertices are built
  (`evidence/round24/repro_shell_rrect.json`, round-24 fix notes in
  `evidence/round24_fixes/NOTES.md`).
- A shell after a fillet is built when the fillet goes along the profile
  (vertical edges of a prism) or around a solid of revolution. A rounded
  *rim* of a box (a fillet round its top or bottom edges) is refused by name:
  the blend cylinders are not parallel to the ends, and offsetting that blend
  is not derived yet. For the cookbook enclosure (open face at the rounded top
  rim, `docs/COOKBOOK.md`, Refusal 3), OCCT 7.8.1's inward `MakeThickSolid`
  returns an invalid shape ("Bad orientation of sub-shape", walls about 1.05
  thick and a broken rim), while the valid result of the opposite sign is the
  outward shell. OCCT does build a valid inward shell when the open face is
  the flat face opposite the rounded rim: round 14's
  `box_rim_fillet_then_shell` (bottom open, top rim R2) measures 5408.210146
  mm3 in FreeCAD, matching the closed-form offset, and kern still refuses it.
  Shelling a solid with a void inside it is refused as well.
- A wall thicker than half a local feature (a U arm, a thin floor) is refused
  by name: OCCT returns a collapsed solid with the original volume there, and
  a silent wrong shape is worse than a refusal.
- Kern splits a prism's rim into one planar face per profile edge where OCCT
  merges them into one. Volume and area agree to `1e-12` relative; only the
  face count differs, and the judge does not compare face counts.
- A general offset of a trimmed free-form face is not derived yet.
- A fillet larger than the material, or a fillet that would need a blend this
  build does not make, is refused with `FILLET_TOO_LARGE` or
  `NOT_IMPLEMENTED` naming the edge and line. `FILLET_TOO_LARGE` is only used
  when the radius genuinely does not fit between planar faces at that end; if a
  hole, groove or earlier rounding cuts the face beside the edge before the
  tangent point, the answer is `NOT_IMPLEMENTED`, naming the edge and that
  curved face, because ending the blend there needs a patch this build does not
  make (this is the X motor mount's screw-head groove, BUG 7).
- A fillet of every edge (`all_edges`) on a thin box is built up to just under
  half the shortest edge and refused by name at half: on a 50 x 50 x 4 box,
  radius 1.99 builds and 2.0 is refused with `FILLET_TOO_LARGE` (the four side
  faces would vanish); on 50 x 50 x 5 radius 2.49 builds and 2.5 is refused.
  Naming only the vertical corner edges has no such limit. A planar notch cut
  through a shelled wall is now built at the exact AI-usability round-2
  placements that used to refuse (disc R30 H12 shelled 2 mm, box notch
  10 x 8 x 6 at x 22..32 / x 24..34, y -4..4, z 6..12: volume
  `9202.806846178106`, area `9604.0291125992`, matching FreeCAD to ~1e-14);
  cutting the notch from the blank before `shell` is still refused because
  shelling cannot wall around a step or pocket.
- Two roundings of different radii that meet at a shared corner are refused by
  name: the two blend cylinders meet in a quartic curve, and OCCT trims the
  faces with a B-spline curve (a degree-6, 0.533 mm edge at the X motor mount's
  cheek in FreeCAD 1.1.4, where the 1.5 mm inside and 1.0 mm outside fillets
  meet), which this build does not make. The same build also refuses a
  later cut whose cylinder is tangent to the sphere patch where three equal
  roundings meet ("the cylinder and sphere pair has a tangency ...").
- A fillet whose radius changes along the edge (`radius` plus `radius2`) is
  built for one straight edge between two planar faces with square ends:
  `radius` is the radius at the edge's start vertex and `radius2` at its end
  vertex. The blend is the exact rational B-spline surface (degree 2 x 3) with
  the cubic radius law `r(s) = r0 + (r1 - r0) * (3s + 12s^2 - 8s^3) / 7` over
  normalized arclength `s`, matching OCCT/FreeCAD (`evidence/variable_fillet/
  NOTES.md`, `crates/kern-topo/tests/variable_fillet.rs`). Equal radii (or no
  `radius2`) take the existing constant-radius cylinder/ellipse path. Several
  edges, a corner, a slanted end, curved or oblique side faces and ends
  consumed by a third face are refused by name with `NOT_IMPLEMENTED`; a
  non-positive or non-finite `radius2` is `BAD_INPUT`, and a blend too large
  for the face is `FILLET_TOO_LARGE`. A misspelled or extra field anywhere in
  a recipe (op, selector or polygon entry) is `BAD_INPUT` naming the field,
  the op and the line, so a typo can never silently build a different part.
- A blend selector may name one entity with `near`, a whole face with `face`
  (every real edge of it; for a shell, the face itself), or every edge with
  `all_edges`. Seams are skipped, as in OCCT. A chamfer also takes `distance2`
  or `angle_deg`, measured from a reference face (`face`, or a `reference`
  point beside `near`); the other distance is solved exactly and the flat is
  the plane or cone through the two tangent lines. On faces whose outward
  normals have dot product `-cos_dir`, an angle `a` gives the second distance
  `d / (cos_dir + sin_dir / tan(a))`. `distance2` or `angle_deg` without a
  reference, or both at once, are `BAD_INPUT`. Verified against FreeCAD on 24
  cases (box, oblique prism, convex cylinder rims and concave hole rims, both
  reference orientations): worst relative error volume `2.28e-16`, area
  `2.43e-16` (`evidence/chamfer_asymmetric/NOTES.md`). A blend follows the tangent
  continuation of a named edge, as OCCT does (its spine is C1). When the
  continuation is one planar face's whole outline with tangent joins -- a
  rounded-rectangle prism's top or bottom rim, or the inner loop of a slot or
  hole opening, lines and arcs -- the rim is built in one pass: every wall is
  trimmed a distance off the rim, the planar face is shrunk by the same
  distance, a cylinder (fillet) or plane (one-distance chamfer) spans each
  straight edge, a torus (fillet) or cone (chamfer; 45 degrees for one
  distance, the exact plane/cone slope for `distance2` or `angle_deg`) each
  arc, and the exact quarter circle or section line joins them at each tangent
  point. An open smooth run of the same outline that ends on straight leftover
  rim edges at sharp square corners (a D-shaped prism's straight back edge) is
  also built in one pass: the leftover rim edge is trimmed by the two end
  seams and the planar corner faces are rewritten to meet them. A
  two-distance or angle chamfer along a chain uses one common reference face;
  edges that ask for different sizes on one chain are refused by name.
  The shrunk loop must stay inside the face's material region: a blend that
  would touch, cross or swallow another boundary of the same planar face (for
  example a slot rim closer to the outer side than the radius) is refused by
  name instead of building a self-overlapping face. A tangent continuation
  this build cannot blend -- a rim beside an earlier fillet, or a chain that
  is cut across by a non-meridian face into a quartic/B-spline runout -- is
  refused by name instead of blending only the named edge, which would be a
  different solid. A full circular rim is one edge, so it is
  blended whole. A circular edge between
  two coaxial surfaces of revolution -- planes square to the axis, cylinders,
  cones, spheres and tori -- is built exactly: the fillet is a torus, and the
  chamfer is the cone through the two trim circles (or a cylinder band when
  both trims land at one radius). Each trim is found on the face's meridian
  profile: a straight profile takes the blend distance along itself, and a
  circular profile (a sphere or torus meridian) takes it as a chord, as OCCT
  does. A sphere or torus is only used when its centre lies on the rim's axis;
  a sphere rim whose axis differs from the sphere's stored chart axis (a
  tilted sphere cap, or a sphere/sphere junction) is re-expressed in a frame
  whose Z is the rim axis and kept as an exact latitude cap. A torus rim also
  needs the torus axis parallel to the rim axis; a rim beside any other torus
  is refused by name. A trim that would reach the far end of its face -- a
  fillet that eats the whole tube of a torus pad -- is refused by name too, as
  OCCT does. A circular rim on a cone, sphere or torus face already trimmed by
  earlier booleans is built too: its chart loop is moved to the new rim
  latitude rather than rebuilt from wires (`evidence/blend_fuzz/NOTES.md`,
  seeded 400-case fuzz: OK 96, REFUSED 162, BOTH_REFUSED 141, KERN_ONLY 1
  documented valid case, 0 WRONG/INVALID/HANG/CRASH).
- **Oversized chamfer or fillet on a circular rim is refused by name.** On a
  cylinder end rim of radius R, a 45-degree chamfer with distance `d >= R`
  reaches or passes the rim's axis. It used to build a funnel (the remaining
  cylinder of height `H - d` plus a frustum from radius R to `|R - d|`)
  instead of the 45-degree chamfer plane `r + z = H - d + R` (on a 10 mm tall
  R 6 cylinder the volume was too large by 15.74 % at d 7, 46.30 % at d 8
  and 108.33 % at d 9; closed forms in
  `evidence/round26/analytic_checks.json`). Both trims are now checked by
  their signed radial coordinate, and a chamfer trim that reaches or passes
  the axis is refused with `NOT_IMPLEMENTED` (`the chamfer flat has zero
  width or reaches the edge's axis at this distance`). A circular-rim fillet
  whose offset profiles meet only on the axis is refused by name too. On the
  R 6, H 10 cylinder d = 5 still builds exactly (790.634151 mm3, 460.235390
  mm2, matching FreeCAD 1.1.4) and d = 6, 7, 8, 9 are refused;
  `w22_blend_stepped_shaft_fillet_chamfer` at `chamfer_d = 8` is refused.
  A concave rim is unaffected: on a hole's top rim the planar trim moves
  radially outward, so a distance larger than the hole radius still builds
  the exact widening (hole r 3, d 5: 3350.737518 mm3 against FreeCAD). The
  minimal repros stay in `evidence/round26/repros/`
  (`min_chamfer_distance_exceeds_radius_cyl_r6_d7.json`, `_d8`, `_d9`);
  analysis in `evidence/round26/NOTES.md`; regression tests in
  `crates/kern-script/tests/oversized_rim_blend.rs`. FreeCAD's own oversized
  chamfer is invalid, so the closed form was the reference.
- A box boolean merges each plane's kept area into one face with holes, so a
  straight edge that earlier operations did not touch stays one edge and a
  fillet or chamfer reaches it: a slot in the middle of a face no longer
  splits the block's corner. A boolean of curved operands can still leave a
  face whose edge the blend cannot use, and the refusal names both endpoints
  of the edge and says an earlier operation split it or left a curved face
  beside it. Coincident cylinder or plane faces of two operands are merged
  too: a bore shared by a fused hollow tube and a flange ring is one cylinder
  face and the rim where it meets a touching end plane is interior, not an
  edge (`evidence/round10_flanges/`). The radial rim test in ray-cast point
  classification keeps only round-off slack (1e-12 relative on radius
  squared), so probes just inside a bore are not counted as material.
- A blend on a concave (reflex) straight edge between two planar faces is
  built, exactly: the ball rolls in the notch and its cylinder patch adds
  material, including at corners where several concave edges meet (the X motor
  mount's 18 inside fillets at 1.5 mm match OCCT; the corner order follows the
  same short-edges-first rule as convex blends). A concave *circular* neck
  between coaxial surfaces is built too: a boss base or a counterbore floor
  rounds into an exact quarter torus.
- A straight edge between a plane and a cylinder whose axis is parallel to the
  edge is built, exactly, convex or concave: a cylindrical groove's top edge, a
  flat milled on a shaft, and a half-round ridge fused on a plate. The ball
  centre is where the offset plane line meets the offset circle, and the
  rounding arc starts at the tangent point instead of the side normal, so it is
  a little shorter or longer than the angle between the faces. The end arcs
  (circles in the end plane) are shortened to the new tangent points by
  parameter; on a ridge the exposed cylinder carries on past the plate's end
  face while the end arc stops there, so the arc is lengthened instead, as long
  as the tangent point stays inside the cylinder face's own trimmed region. A
  tangent point outside it is still the ordinary size refusal. The blend's end
  cap is the exact section arc, merged into the end face's wire as OCCT does.
  OCCT agrees to the printed digits on volume, area and centre for the pinned
  cases and within 1e-9 relative on 240 random recipes (groove, blind groove,
  flat on a shaft, ridge). A chamfer on such an edge is still refused by name
  (its flat would need a plane tangent to the cylinder's trim), as is a blend
  between two curved faces (two cylinders cannot both be beside one straight
  edge in a solid this kernel builds).
- Blends named in one call join exactly where their edges meet at a vertex, as
  long as the corner is square or obtuse between planar faces: two fillets meet
  in a corner patch, three meet in a piece of a sphere, three chamfers leave a
  triangle, and all twelve edges of a box come out like OCCT. An acute oblique
  corner, a corner where a concave rounding meets a convex one (the L-bar
  case), and a blend added in a later call that would have to close a corner
  first are refused by name: OCCT closes those with a free-form B-spline
  surface (for the L-bar its exact patch fits no quadric, sphere or torus closer
  than 0.030 mm), which this build does not make.

- **`draft`** rotates selected faces about their intersection line with the
  neutral plane so each drafted face makes the final `angle_deg` with the
  pull direction, matching FreeCAD's `PartDesign::Draft` (the angle is not
  added to an already slanted face). Planar faces stay planar and the solid is
  rebuilt from the rotated face planes: boxes, straight convex or concave
  prisms, all-planar solids with polygonal holes, planar facets of ruled
  polygon lofts and prisms with circular holes (planar walls plus coaxial
  cylindrical hole walls) are exact. Coaxial full-turn revolved solids made of
  cylinder and cone faces (tubes, stepped tubes and shafts, cones, also
  translated) are rebuilt from their drafted meridian profile, and the lateral
  face of a plain cylinder becomes an exact cone or frustum, when the neutral
  plane is perpendicular to the axis and `pull` lies along it. A selected face
  parallel to the neutral plane, a pull direction along the intersection line
  or face normal, an angle of 90 degrees or more, and a draft that collapses
  an edge or folds a face over itself are `BAD_INPUT`; the base is never
  returned invalid. Trimmed, partial-turn or non-coaxial curved faces, faces
  whose wires mix straight edges and arcs, split coplanar loft bands (a wall
  divided into several coplanar faces), planar solids with curved edges,
  cylinder caps, multi-solid or voided bases, and spheres, tori or B-spline
  faces are refused with `NOT_IMPLEMENTED`. The neutral plane and pull
  direction are numeric vectors, not references to faces or edges of another
  feature. There is no tapered-extrusion field on `prism` or `cylinder` (use
  `prism` or `cylinder` followed by `draft`, or a `cone`, noting that `draft`
  angle +5 contracts upward where a FreeCAD `Part::Extrusion`/`PartDesign::Pad`
  `TaperAngle` +5 expands upward), and there is no 2D wire-offset or
  text-engraving operation; `slot` and a cut `prism` cover straight grooves
  and pockets.

## Lofts and sweeps

- **`loft`** joins two or more planar sections, in matching order and
  consistent winding, each section strictly ahead of the previous one. Caps
  are planar; section rims stay exact lines and circular arcs.
  - `ruled` defaults to `true`, keeping the legacy ruled bands; `ruled: false`
    builds a smooth loft through three or more sections (two sections are
    always ruled, as in OCCT). A smooth loft of more than 26 sections would
    exceed the kernel's B-spline degree limit of 25 and is refused with
    `NOT_IMPLEMENTED`.
  - *Polygon sections* need the same corner count in matching order. Ruled
    bands whose four corners stay coplanar are exact planes; a twisted band
    becomes an exact bilinear ruled B-spline face (degree 1 × 1) rather than
    being flattened. Smooth polygon lofts through three or more sections
    match `Part.makeLoft`: one B-spline side face per side (u degree 1, v
    degree sections − 1) over Bezier corner trajectories. Offsetting,
    scaling or rotating sections is supported.
  - *Circle sections* must each be one full circle, written from two opposite
    corners and two `arc_through` half arcs (two or four arcs give the same
    solid). Circles may be mixed with polygon sections in any order, and
    shifted, offset or scaled circles are supported. Co-axial circles in
    ruled mode (and any two coaxial circles) still build exact cone or
    cylinder bands with planar circular caps; other circle and mixed lofts
    build B-spline lateral faces over exact line and circular-arc rims,
    matching FreeCAD `Part.makeLoft` face layout and surface degrees in the
    tested 2 to 5 section cases.
  - Tilted (non-parallel) sections and arc outlines that are not a full
    circle (half circles, D-shapes, rounded outlines) are refused with
    `NOT_IMPLEMENTED`. Non-planar sections, crossing or zero-area outlines,
    mismatched corner counts, reversed winding, equal heights and sections
    whose loft would fold through itself are `BAD_INPUT`.
- **`sweep`** moves a planar outline along a path.
  - *Polygon profile and straight/polyline path*: a two-point path is the
    exact extrusion by `path[1] - path[0]`. At each turn the incoming and
    outgoing runs are cut by the bisector mitre plane through the path point,
    so the bend is sharp and every face is a plane. Repeating the first corner
    at the end makes a closed planar ring of mitred prism runs with no end
    caps; the profile plane must be perpendicular to the first run. A
    non-planar or oblique closed polygon ring is refused with
    `NOT_IMPLEMENTED`.
  - *Round profile* (one full circle): straight and mitred polyline paths
    build exact cylinders and mitred tubes. Each mitre cut is an elliptical
    plane section of the cylinder and the end caps stay circular; one bend can
    leave the first plane (a non-planar polyline). A single straight run whose
    direction is oblique to the profile plane translates the circle along the
    path (matching OCCT `BRepOffsetAPI_MakePipeShell` and FreeCAD): its lateral
    wall is an exact rational B-spline surface (a sheared circle) with planar
    circular or annular caps. An oblique first run followed by a turn or arc is
    refused with `NOT_IMPLEMENTED`. A path may carry any number of circular
    arcs as `{"arc_through": [x, y, z]}` between corners, each tangent to its
    neighbours; every arc sweeps the circle into an exact torus piece, so
    S-bends and multiple-bend pipes meet without a seam step. Non-tangent
    line/arc joins, an arc mixed with a sharp mitre corner, an arc whose
    tangent does not close around a loop, and a plain polygon profile on a
    curved path are refused with `NOT_IMPLEMENTED`. An arc radius not larger
    than the profile radius (the tube would fold through the arc centre) is
    `BAD_INPUT`. Repeating the first corner at the end closes a tangent
    line/arc loop or a planar mitred polyline into a ring without end caps; a
    closed path that is all arcs on one circle and sweeps a full turn revolves
    any planar profile about that circle's axis (a circular profile gives a
    torus). A non-planar closed mitred ring and a closed tangent loop whose
    seam does not close are refused with `NOT_IMPLEMENTED`.
  - *Hollow tubes*: `holes` takes exactly one concentric circular outline
    smaller than the profile; the result has an inner cylinder or torus wall
    and annular end caps. Off-centre or non-circular holes are refused; an
    off-centre round profile is only accepted on a single straight run. A
    closed path with a hole is refused with `NOT_IMPLEMENTED`.
  - *Twist*: `twist_deg` rotates the profile linearly about the path direction
    through `path[0]` along one straight open run. A polygon profile must lie
    in a plane perpendicular to the path; each side becomes an exact bilinear
    ruled B-spline face (degree 1 x 1) and the top cap is the rotated planar
    profile, matching FreeCAD `Part.makeLoft` where the rotated sections pair
    without reordering. A concentric round profile is unchanged by rotation
    and accepts any twist. Twist on a curved, mitred or closed path, an
    oblique twisted sweep, an off-centre twisted round profile and a twist on
    a full-circle sweep are refused with `NOT_IMPLEMENTED`.
  - A path in the profile plane, repeated path points, a 180-degree fold, and
    a turn or last segment shorter than its mitre cut for the profile size are
    `BAD_INPUT`.
  - The profile is drawn at the origin `(0, 0, 0)` and `path[0]` moves it to
    the path start; for a curved or mitred path a round profile must therefore
    be centred at the origin, not at `path[0]`.
  - Pattern operations (`linear`, `polar`, `mirror`) may repeat any earlier
    shape, including a `loft` or `sweep` result: a primitive is rebuilt at each
    placement and any other result is moved rigidly (see Gears, patterns and
    named refusals).

## Gears, patterns and named refusals

- `gear` builds a full-depth involute spur gear. The profile is chords refined
  until each chord's midpoint is within 0.0015 mm of the true involute, so the
  built volume is a few parts in `10^5` above the exact involute (larger, since
  the chord lies outside the curve). Tip and root lands are exact circular
  arcs. Each straight run of flank chords is one ruled B-spline flank face
  (4 faces per tooth instead of 200 chord planes), so the former small-module
  gear slowness is fixed: the 20T module-0.3 gear now measures in 0.72-0.81 s
  instead of 24.89 s (see Speed), and a 20-tooth STEP is 2,886,952 B. The
  gear STEP still reads back in FreeCAD with an area difference (4.36 % high
  against kern's exact area while volume is 0.01 % low); see
  `docs/V0.1-SCORECARD.md` blocker 4. There is no trochoidal root fillet or
  undercut relief, so a gear with
  fewer than about 17 teeth is a geometric involute, not a manufacturable one.
  A bore is an inner wire of the same prism, not a boolean cut; it must stay
  inside the root circle.
- A pattern (`linear`, `polar`, `mirror`) repeats a tool shape and then cuts
  or fuses every copy. A primitive is rebuilt at each placement; any other
  earlier result (a fillet, chamfer, shell, hole, boolean or pattern result)
  is moved as a whole exact shape by its rigid placement, so a filleted boss,
  slot or pocket can be patterned. `linear` accepts any primitive, including
  a box or gear. A turned or reflected box is expanded into the exact prism
  over its four moved base corners, so polar and mirror patterns of box tools
  build; a gear is still refused when turned or reflected (its tooth phase
  needs a frame the placement does not carry).
- `thread` cuts a real helical groove into a plain cylinder (external) or the
  bore of a coaxial tube (internal), over the whole height or a `length` from
  the low end. The base must be exactly one cylinder or one coaxial tube with
  flat ends; a shaft fused to a head, a tilted end, a hollow solid with a void
  or any other face is refused with a message naming the supported base. The
  profile is an ISO 60 degree V (`2 * depth * tan(30 deg) < pitch`) or a
  square groove `pitch / 2` wide with radial walls. The helical flank faces
  are non-rational B-spline surfaces (one patch per profile piece per turn),
  approximating the true helix to a few parts in `10^9`; the groove ends
  squarely at the plane `z = length` (or the base end) with no run-out or
  chamfer. A later `fuse`, `cut` or `hole` builds when the other bodies stay
  clear of the grooves or cover (or remove) one end of the thread completely;
  the operation is done on the plain blank and the same groove is cut again
  into the cylinder wall that is left. Cuts across the threads, bodies that
  fill part of a groove, a threaded cutting tool, `common`, and blends or
  shells that touch the threaded wall are refused by name, and after a
  mirror, scale or successful blend a thread no longer takes such booleans. A depth
  reaching the axis (external) or the outer wall (internal), a length longer
  than the base, an internal thread on a plain cylinder and an external
  thread on a tube are `BAD_INPUT`. A thread of more than 500 turns (the
  threaded length divided by `pitch`) is also `BAD_INPUT`, naming the turns
  asked and the 500-turn limit, so a tiny pitch cannot stall a build for
  minutes; use a coarser pitch or a shorter thread.
- `knurl` is a named refusal with a practical alternative in the message: a
  polar pattern of V-grooves. It is not quietly approximated.
- Fuse adds the whole tool solid: `fuse` and `mode: "fuse"` on a pattern add
  every part of the tool, including any part that reaches into a hollow
  cavity. On a shelled or bored part, fuse ribs or bosses onto the solid blank
  before cutting the cavity, or trim the tool first. For two hollow rings that
  touch at a face and share a bore, fuse the solid blanks and cut the shared
  bore afterwards with `cut`.

## Holes and slots

- `hole` cuts a cylinder along the inward normal of the face its entry point
  lies on: one entry with `at`, or several with `positions`; `face` names the
  entry face by a point on it. `depth` is measured from the entry point;
  omitting it cuts through every solid wall along the ray, including the far
  wall of a hollow shell, so give `depth` (for example the wall thickness) to
  cut only the entry wall. A `counterbore` adds a wider cylinder to its own
  `depth`; a `countersink` adds a cone whose `diameter` is measured at the
  entry point's axial plane and whose included `angle_deg` is usually 90.
- A counterbore or countersink needs a planar entry face, but its axis may meet
  that face at a slant: the plane trims the cylinder or cone in an exact
  ellipse or conic. The cone's `diameter` is its diameter at the entry point's
  axial plane, and `depth` is measured along the axis. A countersink whose cone
  is not steeper than the slanted face (so its opening would not close on the
  face) is `NOT_IMPLEMENTED`, and a step on a curved face is `NOT_IMPLEMENTED`
  naming the surface. One curved seat is exact: a counterbore whose axis runs
  through the centre of a spherical face meets that sphere in circles and is
  built; a countersink on a sphere and any off-centre counterbore stay
  `NOT_IMPLEMENTED`. An off-centre counterbore on a sphere meets it in a
  quartic curve and a radial counterbore on a cylinder in a bicylindric
  curve, neither of which this kernel trims (round-24 recipes
  `w24_curved_ball_cbore_offcenter`, `w24_curved_tube_radial_cbore`). The
  step's rim may run past a wall edge and be trimmed by the side face exactly,
  including onto a neighbouring face that rises above the entry plane: when
  the rim actually leaves the entry face, the countersink cone is extended
  behind the entry point far enough to cover that rise (capped at the rim
  radius so it does not reach unrelated far walls) instead of being sliced
  flat at the entry plane. When the whole rim stays on the entry face the cone
  is not extended, so a nearby rib or wall outside the rim is left untouched. The review's countersunk
  hole 2.5 mm from an edge measures 1920.1020507198 mm^3 against FreeCAD's
  1920.1021; the round-24 rising-ridge repro
  (`evidence/round24/repro_angled_edge_breakout.json`) now matches FreeCAD to
  `1.2e-11` volume and `1.1e-10` area relative.
- `slot` cuts a stadium (a rectangle with half-circle ends) between two
  end-centres on one plane face, `width` across, along the face's inward
  normal. `from` and `to` are the centres of the semicircular ends, not the
  overall ends: the cut extends `width/2` beyond each, so overall length =
  distance + width (a 20 mm slot spanning x = 30..50 with width 6 uses
  `from` x = 33 and `to` x = 47). `depth` is measured from the face and
  omitting it cuts through every solid wall along the ray, including the far
  wall of a hollow shell. A slot whose end runs off an open face is trimmed by
  the boolean, so a slot that opens a pocket to the side is allowed. A slot on
  a non-planar face, or one whose `dir` is not square to the face, is
  `NOT_IMPLEMENTED`.

## STEP reading

- Only closed solids are read: a `MANIFOLD_SOLID_BREP`, or a
  `BREP_WITH_VOIDS` holding one outer shell and its internal void shells. Any
  entity the reader does not map is refused with `NOT_IMPLEMENTED`.
  `AP203`, `AP214` and `AP242` headers are accepted. Length units may be
  millimetres, metres, any other SI-prefixed metre (`SI_UNIT` with a prefix
  from `EXA` down to `ATTO`) or a conversion-based unit
  (`CONVERSION_BASED_UNIT`, up to four conversion levels) such as inch, foot,
  mile, mil or micro-inch; they are converted to millimetres. A file without
  units is read as millimetres and radians; a file whose representations
  disagree on length or angle units is refused. Multi-solid shape
  representations are read in full; assemblies using
  `NEXT_ASSEMBLY_USAGE_OCCURRENCE` with
  `REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION` and
  `ITEM_DEFINED_TRANSFORMATION`, multi-level `App::Part` hierarchies and
  nested shared subassemblies (a shared part used more than once yields its
  solids once per instance), and `MAPPED_ITEM`/`REPRESENTATION_MAP` placements
  have those transforms applied, up to 100000 solid instances; an assembly
  structure with a cycle is refused. Placement frames must be rigid
  `AXIS2_PLACEMENT_3D` axes: a scaling placement
  (`CARTESIAN_TRANSFORMATION_OPERATOR_3D`, for example an unbaked
  negative-scale link) is refused. Negative-scale and mirrored shapes that the
  exporting CAD system baked into ordinary B-rep geometry (FreeCAD `App::Link`
  negative `Scale`/`ScaleVector`, including nested links, and `Part.mirror`
  shapes) are read as ordinary solids. Colours, presentation entities and
  product names are ignored. Arbitrarily long lines, scientific number
  spellings, CRLF line endings and `DATA;` inside header strings or comments
  are accepted.
  Faces may carry planes, cylinders, cones, spheres, tori, surfaces of linear
  extrusion or revolution, and B-spline surfaces (rational included, including
  periodic trimmed B-spline faces); trim curves may be lines, circles,
  ellipses, hyperbolas, parabolas or B-splines. Other surfaces or entities are
  refused with `NOT_IMPLEMENTED` and the entity named.
- An imported shape's edge-on-surface and wire gap allowance is
  `max(1e-7 * (1 + diagonal), 4 * uncertainty_mm)`, where `uncertainty_mm`
  is the largest `UNCERTAINTY_MEASURE_WITH_UNIT` in the file converted to
  millimetres (`kern_step::read_shape` +
  `kern_topo::validate_with_mass_and_uncertainty`). Kernel-built shapes and
  `kern_step::read` keep the strict tolerance (`uncertainty = 0`), so a
  file that declares too small an uncertainty for its own edge gap is refused.
- Limits: winding loops on cylinder or torus charts still return
  `UnsupportedSolid` (a double-cone winding loop closing at the apex is
  integrated; sphere handling is unchanged). Of the 24 spline references in
  the 120-part audit corpus, 15 were independently verified (FreeCAD
  BRepGProp errors up to 10.3% on B-spline lofts) and 9 remain FreeCAD-only
  at the `1e-4` spline tolerance. `round8:new_import_arm_cut` needs an
  external STEP file outside the repository. The 120-part corpus audit is
  120 OK / 0 WRONG / 0 REFUSED / 0 CRASH and the 278-recipe round trip is
  275 OK / 3 expected refusals / 0 FAIL / 0 HANG (`evidence/step_import/
  NOTES.md`). The 150-file FreeCAD 1.1 variant audit
  (`evidence/step_import/variants_audit.md`; corpus
  `evidence/step_import/variants/`, generated by
  `tools/step_import_variants_make.py` and checked by
  `tools/step_import_variants_audit.py`) is **150 OK / 0 WRONG / 0 REFUSED /
  0 CRASH**: 45 assemblies (including shared links and shared
  subassemblies), 35 nested 3-4 level `App::Part` hierarchies, 30 files
  exported in ten units (mm, m, inch, cm, um, ft, mi, km, mil, uin), 15
  assemblies exported in inch, metre, foot, cm, um and mm, and 25
  negative-scale or mirrored shapes. Worst relative errors: volume
  9.75e-13, area 1.54e-13, inertia 1.10e-12.

## Mesh output

- `kern mesh RECIPE --out FILE.stl [--format stl|3mf] [--ascii|--binary]`
  writes STL or a minimal millimetre 3MF package (one mesh object, one build
  item, counter-clockwise outward triangles, deterministic stored ZIP, no
  materials or components). STL is ASCII up to 50,000 triangles and binary
  above (an 84-byte header and 50 bytes per triangle); `--ascii` or `--binary`
  forces one encoding. Give at most one encoding flag, once; `--ascii` and
  `--binary` are refused for 3MF as command-line misuse (`BAD_INPUT`, exit 2).
  An `--out` path ending in `.3mf` picks 3MF without `--format` (an explicit
  `--format stl|3mf` wins, even against the extension), and an `--out` path
  ending in `.step` or `.stp` is refused (`BAD_INPUT`) with a hint to use
  `kern build`. `kern build --stl` uses the same auto or forced STL encoding;
  `--ascii`/`--binary` without `--stl` are refused, `--stl` refuses
  `.step`/`.stp`/`.3mf`, and `-o` refuses `.stl`/`.3mf`; `kern run --out`
  refuses `.stl`/`.3mf` with a hint to use `kern mesh`. MCP `export` picks
  STEP, STL or 3MF by the extension and takes an optional STL `encoding`
  (`auto`, `ascii` or `binary`; `auto` is accepted for STEP and 3MF, the other
  two are refused as bad input). There is no OBJ writer.
- A leading UTF-8 byte-order mark (as Notepad writes) is accepted and dropped
  in recipe files, rule files and `kern batch --list` files.
- Defaults: `--deflection 0.05` mm at printer scale (bounding diagonal 10 mm
  to 1000 mm), scaled with the diagonal below 10 mm or above 1000 mm, natural
  angle sampling, no max edge, and a 0.1% signed-volume guard. Measured default
  deviation is below 0.02 mm on curved parts up to 100 mm (internal chord
  fractions 0.25 for open edges/CDT refinement and 0.175 for closed
  sphere/torus grids).

## Checks

- Built: `valid`, `volume`, `size`, `solids`, `hole` (diameter, position,
  count), `distance` between two named faces, and `min_wall_thickness` (a
  sampled inward-normal ray minimum, default 9 x 9 samples per face; trimmed
  faces also sample their exact wire curves, boundary samples resolve tangent
  touches and promising faces are refined, so the reported value is
  conservative on curved or trimmed faces — never larger than the sampled
  minimum — and a true zero-width seam reports 0.000 mm). See
  `docs/checks.md`.
- Not built: overlap between solids and draft angle. A rule file that asks for
  them is refused as bad input rather than silently skipped.

## Measurement

- `kern measure` integrates the exact B-rep boundary: Green's theorem along
  each face's exact wires, with a chart antiderivative that is exact for planes
  and a 12-sample harmonic fit (harmonics up to 5) for surfaces of revolution.
  It also reports the exact axis-aligned bounding box as `bbox` (`min` and
  `max` corners plus `size = max - min`, in mm); `inspect --json` still reports
  `size` and `bbox` too.
- The judge still measures the exported STEP with OCCT. On all 30 judge cases
  our number is within `1e-6` relative of the golden except the two noted
  below. `union_two_spheres` agrees with the closed form to `1e-12`.

## The two per-case tolerances

Both are set in `oracle/cases.py` next to the recipe, so they are visible in
the judge rather than hidden in the comparison code.

`cross_holes_skew` allows `3e-6` because OCCT's own area is high. The exact
area of the solid is `742.7994302` (computed by quadrature in two independent
programs), OCCT's golden is `742.8004110`, and our exported STEP measures
`742.799388`; the difference from the golden is `1.4e-6`. The owner corrected
the case in `0fa05c0` by allowing `3e-6` and recording the reason, so the case
now passes on the shape rather than on a bent measurement. Loosening every
tolerance or bending our area toward the golden would have been a fake pass.

`cross_holes_unequal` is judged at `tol = 5e-6`; our exact volume is
`829.7636248` and area `733.5609966`, each about `1.6e-6` / `2.5e-6` from the
golden, inside that band.

## Speed

`kern measure` on `cone_hole` takes about 40 s in a debug build; the boolean
build is about 38 s of that and is pre-existing. Release builds are much
faster, and no test or fuzz seed has timed out.

The judge allows `cone_hole` 60 s per case. In release it takes about 30 s, so
the gate is run with `target\release\kern.exe` and without a competing build;
once, while another build was loading the machine, it hit the limit, and the
same binary passed when rerun. That was load, not a changed shape.

**Small-module gear speed is fixed.** The round-26 parametric sweep (25 parts
x 6 dimensions x 8 values = 1200 builds; `evidence/round26/RESULTS.md`) timed
kern median 0.067 s and max 24.89 s on the old chord-plane gear: every row
over 7 s was a `gear` recipe on `w25_spur_gear_20t` (module 0.3 24.89 s,
module 0.1 23.72 s, module 0.6 23.35 s, module 1.0 10.20 s; `hub_r` 16.5
22.61 s, `hub_r` 25 21.65 s; `bore_r` 15 11.61 s; `teeth` 12 7.25 s), because
the absolute chord tolerance made a small module build thousands of narrow
chord faces. Worker 2's ruled B-spline flank faces (`60664ea8`, 4 faces per
tooth, 84 faces for a 20-tooth gear instead of 8084) fixed the cost without
changing the numbers: on the `a29441a1` snapshot the 20T module-0.3 gear
measures in 0.7175-0.8053 s over three runs (build + STEP 0.7867 s, STEP
63,994 B) with volume `6239.502564665075` and area `2421.659905555356`
identical to the recorded round-26 kern values; worker 2's 48-build sweep on
the merged tree had worst time 2.64 s and no timeout
(`evidence/speed4/SCORECARD_FIXES.md`). (In the fresh merged-tree round-25 run
the same 20T gear at its nominal module 1.5 measured 2.07 s, the slowest part
was the 5.88 s timing pulley and the 30T gear 5.13 s.) The absolute tolerance
still means the profile is a chord approximation a few parts in `10^5` above
the exact involute, and the larger 20-tooth gear STEP (2.89 MB) is still
reported in `docs/V0.1-SCORECARD.md` blocker 4.

**`kern mesh` on a threaded solid** was slow, and is fixed. Thread flanks are
degree-13 B-spline ribbons, and the mesher used global closest-point searches
on them: an M8 x 30 rod (radius 4, pitch 1.25, depth 0.7668) had not finished
`kern mesh` after 2.5 minutes with the default tolerances, nor after 120 s
with `--deflection 0.2 --angle 15` (`evidence/ai_usability_round2/NOTES.md`,
recorded before the fix). Local B-spline searches in
`crates/kern-mesh/src/face.rs` fixed it (merged as `2d1a3b36`): on the current
build the same rod measures in about 2 s, then meshes in about 4 s to a
watertight ASCII STL (18,670 triangles, 5.87 MB, volume error 0.03 %) or
about 3.5 s to 3MF (`evidence/threads/NOTES.md` records 1.7 s for the same
part on the faster second PC). All 14 threaded parts in
`evidence/threads/NOTES.md` are watertight. Time grows linearly with the
number of turns: the 160-turn M8 x 200 stress part took 9.1 s to STL and
10.2 s to 3MF, at the 10 s release-gate limit, so it is not safely under it.
The FreeCAD reference for a thread is a many-section ruled loft, so it is
itself slow (292 s here) and only expected to agree within 0.5 %.

## Known refusals on harder parts (final v0.1.0)

These are measured results on the merged v0.1.0 tree; every refusal is a
structured `ok:false` with a code and a named remedy, never a guessed solid.

- **10,000-feature stress parts are over the 10 s target.** On the merged tree
  `evidence/speed4/` parts measured `pockets_10000` 19.5 s, `holes_10000`
  12.1 s and `ribs_10000` 11.75 s with byte-identical output to the
  pre-optimization binary. They are finite and deterministic, but slower than
  the 10 s per-part limit used by the release repros gate.
- **Hard round** (`evidence/finish/HARD_ROUND.md`, 60 harder hobby parts and
  188 variants): 45 of 60 base parts agree with FreeCAD, 2 are kern-right /
  FreeCAD-off (`c01`, `e03`), 13 are refused by name and 0 are wrong; variants:
  144 agree, 6 kern-right / FreeCAD-off, 38 refused, 0 wrong. The refusals
  most likely to be met in ordinary work:
  - **fairly likely:** a boss exactly tangent to the inside wall of a
    filleted shelled box, then a cutout through the wall (`e01`); a
    square-to-round or smooth loft, or a twisted sweep, fused or cut (`l02`,
    `l06`, `l09`; round-to-round adapters build); a threaded rod used as a
    cutting tool (`t03`; bore a hole and fuse an internally threaded tube).
  - **sometimes:** a slot, flat or cross hole through threads or a half cut of
    a bolt (`t06`, `t07`); a ball on the end of a curved rod (`l03`); half of
    a round-groove pulley or bent pipe (variants); several openings through
    one dome, or a drilled sphere/cone with other bores (`r05` variants); a
    hinge barrel resting on a plate along one line (`s02` variant).
  - **rare:** a round post exactly as wide as the square loft top it stands on
    (`l08`); a hole exactly tangent inside a rounded edge (`f05`); a body that
    fills part of a groove or a bore that breaks into it (`t14`, `t15`;
    intended refusal).
- **Hobby round post-merge** (`evidence/finish/hobby_round/post_merge_check.json`,
  60 ordinary 3D-printing parts): 59 build (all valid single solids,
  watertight meshes); verdicts are 54 PASS, 4 REFERENCE_ARTIFACT
  (`kn08_threaded_coupling`, `kn09_leveling_foot`, `thr01_hex_bolt`,
  `thr04_square_lead_screw` — stored FreeCAD references are defective for
  those rows), 1 FC_FAIL (`thr03_knob_threaded_insert`, FreeCAD timed out) and
  1 REFUSED (`swp03_twisted_post`), with 0 WRONG.
- **Hard-case bench2** (`evidence/v0.1_scorecard/results/bench2_latest.json`):
  98 PASS, 2 named REFUSED, 0 WRONG, 0 CRASH, 0 TOO_SLOW. The two refusals
  are `xh12_spoked_handwheel` (`u` fuse line 7) and `xh13_gimbal_ring`
  (`part` cut line 3), both the radial-cylinder/torus trim limit above.

## What is deliberately absent

No IGES, no viewer, no documents (OCAF/XCAF), no local features, no shape
healing. Those are later phases; asking for them is an explicit
`NOT_IMPLEMENTED`, not a wrong answer.
