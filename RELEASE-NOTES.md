# kern 0.1.1 release notes

**Windows only.** Fixes for five problems found by testing the 0.1.0 zip:

- `render` draws screw threads and gears (it used to refuse them).
- A fillet is no longer refused because a hole sits at angle 0.
- Round sweeps accept rounded arc points.
- Threads are limited to 500 turns, with a clear message.
- `validate` warns when a result is several separate pieces.

# kern 0.1.0 release notes

**Windows only.** Linux has two failing tests; macOS is untested.

Paths under `evidence/` name development records that are not part of this repository.

kern is a CAD kernel in Rust for parts written as JSON recipes, made to be
driven by an AI assistant. It builds exact B-rep solids, measures them exactly,
checks design rules and writes STEP, STL, 3MF, PNG, DXF and SVG. OpenCASCADE (through
FreeCAD 1.1) is the judge in the tests, never a runtime dependency: building
and using kern needs only Rust 1.85+ (the release zip needs no Rust at all).

These notes describe the v0.1.0 release candidate. The full file-by-file
limit list is in `docs/limits.md`; the chronological record is in
`CHANGELOG.md` and `PROGRESS.md`; the development evidence is under
`evidence/` in the source repository. Nothing here has been tagged or pushed.

## What works

- **Recipe language:** 27 building operations (`box`, `cylinder`, `sphere`,
  `cone`, `torus`, `prism`, `revolve`, `loft`, `sweep`, `gear`, `hole`, `slot`,
  `linear`, `polar`, `mirror`, `translate`, `rotate`, `scale`, `thread`, `cut`,
  `fuse`, `common`, `fillet`, `chamfer`, `shell`, `draft`, `import`) plus `knurl` as
  one named refusal with an alternative. `params` tables and arithmetic
  expressions are allowed in numeric fields. Misspelled or extra fields are
  refused by name, op and line (a recipe without `line` omits the key instead
  of printing 0).
- **Solid modelling:** exact planes, cylinders, cones, spheres and tori
  (never silently converted to splines or triangles); every result is checked
  to be a valid closed solid before it is returned. Booleans, linear/polar/
  mirror patterns of primitives, through/blind/counterbored/countersunk holes,
  stadium slots, fillets and chamfers on edges and tangent loops (including
  variable-radius fillets on one straight planar edge, asymmetric chamfers,
  closed inner rims, and blends on trimmed cone/sphere/torus faces), shells of
  boxes (1-5 sides open), cylinders/cones (either or both ends), revolved
  profiles, filleted rounded-corner boxes, rounded-corner `arc_through`
  prisms and drilled or round-hole prisms.
- **Special features:** helical V or square threads on a plain cylinder or a
  coaxial tube bore; full-depth involute spur gears with an optional bore;
  ruled and smooth lofts through polygons, full circles or mixed sections;
  straight, mitred, curved, closed and twisted sweeps; full and partial
  revolves; STEP import as a shape.
- **Measurement and checks:** exact volume, area, centre of mass, inertia and
  bounding box; checks for valid solid, volume, size, solid count, holes,
  face distance and sampled minimum wall thickness; overlap and draft rules
  are refused as bad input.
- **Formats:** STEP AP214 write and read (AP203/AP214/AP242 headers,
  SI-prefixed metre and conversion-based units up to four levels, multi-solid
  files, single- and multi-level assemblies with shared parts and
  `MAPPED_ITEM` placements, baked negative-scale and mirrored solids); checked
  STL that is ASCII up to 50,000 triangles and binary above (`--ascii` /
  `--binary` on `kern mesh` and `kern build --stl`, optional MCP `export`
  `encoding`; default 0.05 mm chord at printer scale, 10-1000 mm bounding
  diagonal, scaled with the diagonal below 10 mm or above 1000 mm; exact
  coordinate vertex weld so 1e-6 mm plates mesh; 0.1% volume guard fails fast
  when refinement cannot close the gap); minimal millimetre 3MF for any mesh
  including gears (CLI `kern mesh --out part.3mf` / `--format 3mf` and MCP
  `export` to `.3mf`); four-view PNG preview from the built-in rasteriser;
  DXF R12 and SVG 2D drawings (planar face outline, axis-aligned section or
  orthographic view with exact edges and silhouette curves, optional hidden
  curves on their own layer) from a recipe or an imported STEP.
- **Interfaces:** command line `kern` with `build`, `run`, `measure`,
  `inspect`, `check`, `mesh`, `read`, `render`, `drawing`, `ops`, `validate`,
  `batch`, `help`, `--version` and `--json`; `kern-mcp` stdio MCP server with
  nine tools (`run_model`, `inspect`, `measure`, `check`, `render`, `export`,
  `import_step`, `drawing`, `help`). The CLI and MCP front ends share one set
  of answer builders in `kern-script` (`answers.rs`, `checks.rs`,
  `drawing.rs`), return the same JSON and refusal lines, and are checked by a
  30-recipe parity test (`crates/kern-cli/tests/parity.rs`). Recipes and STEP
  files may start with a UTF-8 byte-order mark; `kern batch` measures each
  recipe in its own worker process with an optional `--timeout SECONDS`, so a
  crashing or slow recipe becomes one `crashed: true` / `timed_out: true` JSON
  line while the rest continue (`evidence/batch_robustness/NOTES.md`).
- **Documentation and examples:** `README.md` quick start (source and release
  zip), `docs/COOKBOOK.md` (42 complete printable parts: 39 with hand formulas,
  33 with an independent FreeCAD rebuild), the 33 printable parts under
  `examples/parts/`, 10 curated v0.1 recipes with expected volumes under
  `examples/v0.1/`, the recipe language reference (`docs/for-ai.md`), CLI and
  MCP guides, checks reference and tutorial.

## Exact limits

This is a working subset of OCCT, not a finished replacement. Unsupported
input is refused in one JSON line with a code, op, line and a message naming
the limit and a remedy; it is never quietly approximated. The main limits:

- **Shells:** a shell after a rounded box rim is refused (OCCT's inward shell
  is invalid for an open rounded top and valid when the opposite flat face is
  open, which kern still refuses). A shell of a solid with a void, a wall
  thicker than half a local feature, and a general offset of a trimmed
  free-form face are refused. Filleted rounded-corner boxes and prisms whose
  rounded corners are `arc_through` arcs work.
- **Fillets and chamfers:** variable-radius fillets on several edges, a
  corner, a slanted end or a curved side; two radii meeting at a shared
  corner; a blend on a curved edge split by a boolean; partial circular arcs
  that end where another face cuts across the rim; traced B-spline edges; a
  two-distance or angle chamfer along a tangent chain; a chamfer on a straight
  plane/cylinder edge; acute or concave/convex corner closures; and blending
  non-circular intersection curves are refused by name. A single straight
  planar edge with square ends builds an exact variable-radius fillet. A
  chamfer distance larger than a circular rim's radius is refused by name
  (`NOT_IMPLEMENTED`, with a working-distance hint) instead of building the
  old funnel wrong result.
- **Booleans and patterns:** cone/torus faces trimmed by anything other than
  latitude circles (except a torus ribbon between two tube-winding loops with
  contractible holes clear of both chart seams trimmed inside its chart; other
  cone/torus faces are now named in the message with a remedy when the exact
  limit is recognised), skew cylinder pairs whose traced intersection does not
  close, tangencies (a cylinder exactly tangent to a shelled box wall, fused,
  then cut or holed was refused through round 25, `evidence/round25/repro_tangent_boss_cut.json`
  and `repro_tangent_boss_hole.json`, and is fixed by the round-25 tangent-line
  candidate change) and tracer blind spots are refused.
  A pattern can repeat any earlier shape (primitive, fillet, chamfer, hole,
  shell, boolean, loft, sweep, pattern or import); a primitive is rebuilt at
  each placement and any other result is moved rigidly. A pattern cannot
  rotate or mirror a gear tool (a rotated or reflected box tool builds as an
  exact prism).
- **Lofts, sweeps, revolves:** tilted loft sections and arc outlines that are
  not a full circle are refused; plain polygon profiles on curved sweep paths,
  non-tangent joins, holes/twist on closed paths and twist on curved, oblique
  or off-centre profiles are refused; some partial-angle revolves with arc
  profiles and some holes in revolved V-pulleys are refused.
- **Threads and gears:** a thread base must be one plain cylinder or one
  coaxial tube with flat ends; heads, flanges, bores and nut bodies that stay
  clear of the grooves (or cover an end of them) can be added afterwards, while
  cuts across the threads, threaded cutting tools and blends over a thread are
  refused. A gear's straight flank chain is one ruled
  degree-(1, 1) B-spline face with exact volume/area (84 faces for a 20-tooth
  gear, 2.91 MB STEP, up from 8,084 faces / 13.8 MB), tips and roots stay
  exact cylinders and caps stay planes; gear-plus-hub booleans and
  rotated/translated gears keep exact mass and round-trip through STEP
  (`evidence/worker2_round33/NOTES.md`). There is no trochoidal root
  fillet/undercut, so below about 17 teeth is a geometric involute, not a
  manufacturable gear, and blends needing a non-planar intersection curve with
  a flank are refused by name. The small-module 20T gear (module 0.3) measures
  in about 1 s (was 24.89 s); see "Known open defects" below. At the default
  mesh deflection the ruled flanks leave 21 sliver triangles below the 1-degree
  audit threshold on `gear_pair_disjoint` (minimum corner 0.656 degree); the
  STL and 3MF are valid, watertight, 2-manifold and FreeCAD reads them (see
  "Checks run for this release candidate").
- **Holes and slots:** holes must enter a planar face unless the step is a
  counterbore centred on a sphere's axis; a counterbore on a cylinder or an
  off-centre counterbore on a sphere, and a countersink on a sphere, are
  refused naming the surface (the off-centre sphere step is a quartic curve
  and the radial cylinder step a bicylindric one). A countersink whose cone
  is not steeper than a slanted entry face is refused. A step's rim may cross
  a wall edge, including onto a neighbouring face rising above the entry
  plane (the countersink cone is extended there only when the rim leaves the
  entry face); a countersink rim that leaves its planar entry face onto a
  curved (non-planar) neighbour is refused by name. Slots need a planar face
  and an axis square to it.
- **STEP and other formats:** only closed solids are read; unsupported
  entities and winding loops on cylinder/torus charts are refused. There is
  no IGES, viewer, OCAF/XCAF document model, local features or shape healing.
  Minimum wall thickness is sampled, not proved. Overlap and draft-angle
  checks are refused as bad input.
- **Known open limits and refusals in the final v0.1.0 build** (measured on
  the merged tree; see `docs/limits.md` for the complete list):
  1. **Named refusal on torus/radial-cylinder cuts (bench2 xh12/xh13):**
     `xh12_spoked_handwheel` (`u` fuse, line 7) and `xh13_gimbal_ring`
     (`part` cut, line 3) are refused with `NOT_IMPLEMENTED`: a radial
     cylinder narrower than a torus's tube, on an axis through the torus
     centre in its equatorial plane and reaching the tube's centre circle,
     cuts the torus in a curve this build cannot trace exactly. On the old
     `645cb3e5` baseline these were the two bench2 near-miss WRONG solids
     (`7.4e-6` / `2.0e-6` and `3.0e-6` relative); on this tree bench2 is
     **98 PASS, 2 REFUSED, 0 WRONG, 0 CRASH** (fresh final run recorded
     below). No wrong solid is returned, but two valid benchmark parts remain
     unsupported.
  2. **10,000-feature stress parts are over 10 s:** recorded merged-tree
     timings are `pockets_10000` 19.5 s, `holes_10000` 12.1 s and
     `ribs_10000` 11.75 s (`evidence/speed4/`); outputs are correct and
     byte-identical to the pre-optimization binary, but slower than the 10 s
     repro-gate target.
  3. **Hard-round refusals** (`evidence/finish/HARD_ROUND.md`): 13 of 60
     base parts and 38 of 188 variants refuse by name, 0 wrong. Fairly likely
     in ordinary work: a boss exactly tangent to the inside wall of a
     filleted shelled box then a cutout (`e01`); a square-to-round or smooth
     loft, or twisted sweep, fused or cut (`l02`, `l06`, `l09`); a threaded
     rod used as a cutting tool (`t03`). Sometimes: slots/flats/cross holes
     through threads (`t06`, `t07`), ball on a curved rod (`l03`), half
     pulley/bent pipe, several openings through one dome (`r05`), barrel
     resting on a plate along one line (`s02`). Rare: post as wide as a
     square loft top (`l08`), hole tangent inside a rounded edge (`f05`), body
     filling part of a groove/bore (`t14`, `t15`). See `docs/limits.md` for
     the full table and working alternatives.
  4. **Hobby-round post-merge** (`evidence/finish/hobby_round/post_merge_check.json`):
     59 of 60 ordinary parts build (all valid single solids, watertight
     meshes), 0 WRONG; verdicts are 54 PASS, 4 REFERENCE_ARTIFACT (`kn08`,
     `kn09`, `thr01`, `thr04` — stored FreeCAD references are defective on
     those rows), 1 FC_FAIL (`thr03`, FreeCAD timed out), 1 REFUSED
     (`swp03_twisted_post`).

  **Fixed before this release (probe evidence recorded on the merged trees
  named below):** the
  oversized-chamfer funnel wrong result (R 6 cylinder `d = 7`/`8`/`9` and
  `w22` `d = 8`) is now refused `NOT_IMPLEMENTED` with a working-distance
  hint (round-26 probes; `505a31af`, verified on `a29441a1`); the smooth-loft
  Y bounding-box under-report is fixed (`w22_smooth_loft_bbox` Y
  +/-28.204545, `w27_pebble_paperweight` Y +/-32.175279); both round-25
  tangent-boss repros now build (`2128.4263283357473` and `2181.249161394593`
  volumes); the shelled-wall notch at z 6..12 builds (`9202.806846178106` /
  `9604.0291125992`, matching FreeCAD to ~1e-14); and the small-module gear
  speed is fixed (20T module-0.3 gear 0.72-0.81 s on `a29441a1`, worst of the
  48-build gear sweep 2.64 s, versus 24.89 s before). The AI-usability round-2
  thin-plate `all_edges` fillet limit (now builds to half the thickness),
  threaded-solid mesh time-out (files recorded on `a29441a1`), and grab-handle
  STEP round trip (6,703 B, FreeCAD re-import relative 4.72e-9 volume /
  2.60e-9 area) are also fixed. The 20T gear STEP exchange gap (FreeCAD read the area
  4.36e-2 high) is fixed (`f7a9ff09`): FreeCAD 1.1 now reads it as one valid
  solid within 6e-7 of kern's volume and 2.4e-6 of its area.

The round-23/24 defects (a countersink rim crossing onto a rising ridge
sliced flat at the entry plane, a bare `arc_through` rounded-corner prism
shell returning `INVALID_RESULT`, the two slot-fillet shells downstream, and
twisted straight sweeps failing to mesh) are fixed; the same probe script
checks the recorded values from `evidence/round24_fixes/NOTES.md` on the
merged binary (relative volume and area 0.00e+00 against the recorded
values; twisted sweep measures and now meshes). The round-25 exact-tangency
limitation (a later cut or hole on a fused solid with a boss exactly tangent
to a shelled box wall returned `NOT_IMPLEMENTED`) was also fixed: both minimal
repros under `evidence/round25/` now build with the exact closed-form volume
and area. Round 26 fixed two torus boolean bugs found by fuzz round 5: an
off-axis sphere that reaches the far side of the torus centre circle was
treated as missing the torus (keeping unsplit patches, `s9_1026`/`s9_1713`),
and a contractible hole from another operand, clear of both chart seams, was
not trimmed in a torus ribbon chart (a seam-crossing hole keeps its named
refusal); the five regression tests are in
`crates/kern-script/tests/round26_torus_sphere_reach.rs` and the evidence is in
`evidence/round26/NOTES.md`.
Round 6 fixed two boolean-boundary bugs found by fuzz round 6: a hole on a
periodic-u surface (cone/cylinder/sphere/torus) could be projected into a
different chart turn than its outer loop and silently dropped, and a sphere
patch with one pole-winding cap plus a separate ordinary sliver was refused
instead of emitting both; `s10_2494` now builds as one valid solid (800.752164
volume) and 17 previously refused cases build. The four regression tests are
in `crates/kern-script/tests/round6_s10_2494.rs` and the evidence is in
`evidence/fuzz/seed10/` and `evidence/fuzz/NOTES.md`.
A seed-10 refused-group follow-up fixed sphere patches bounded by one
pole-winding graph loop, latitude caps and ordinary contractible loops: the
patch is split into chart cells, ordinary loops become holes or islands, and
the mass uses the exact sphere band moment. `s10_0012`, `s10_0068` and
`s10_2221` now build as one valid solid within 1e-6 relative of FreeCAD
(regression tests in `crates/kern-script/tests/sphere_torus_winding_loops.rs`);
the other 19 sphere pole-loop cases and the torus winding/seam and cone
latitude-ring groups remain named refusals.
Boolean fuzz round 7 (seed 11, 3000 cases) found no new kernel correctness
defect: all 19 WRONG are near-miss FreeCAD/OCC reference residuals confirmed
by independent volume integrators (`evidence/fuzz/seed11/INDEPENDENT.md`), the
refusals repeat the documented groups (the 150 `EMPTY_RESULT` cases match an
empty FreeCAD reference), the 70 SLOWER cases are valid results and did not
reproduce as a regression on local reruns, and there are no crashes, hangs or
invalid results (`evidence/fuzz/NOTES.md`).

## Known refusals and disagreements, with counts

All counts below are recorded runs on the baseline candidate tree (`645cb3e5`)
unless noted; the `cf3c750f` rechecks are in `docs/V0.1-SCORECARD.md` and
`evidence/v0.1_scorecard/results/merged_main_cf3c750f.json`. See the
referenced evidence files for the per-case tables.

| Suite | Cases | Result |
|---|---:|---|
| Release gate (stored references, no FreeCAD needed) | 285 | final tree: **282 OK, 3 expected refusals, 0 WRONG, 0 HANG** in 26.0 s (the 278 stored-reference recipes are 275 OK, 3 expected refusals, 0 WRONG, 0 HANG; the 7 repros are all OK) |
| Release gate allow-listed refusals | 3 | `round8:new_brk_fillet_exact_max`, `round8:new_brk_fillet_too_big`, `round9:r9_thread_insert_boss` |
| Boolean fuzz round 5 seed 9 | 3000 | 2274 OK, 73 SLOWER, 633 REFUSED (483 NOT_IMPLEMENTED, 150 EMPTY_RESULT), 20 WRONG (near-miss FreeCAD/OCC references), 0 HANG/CRASH/INVALID |
| Boolean fuzz round 6 seed 10 | 3000 | 2346 OK, 72 SLOWER, 560 REFUSED (419 NOT_IMPLEMENTED, 141 EMPTY_RESULT), 22 WRONG (near-miss FreeCAD/OCC references), 0 HANG/CRASH/INVALID |
| Boolean fuzz round 7 seed 11 | 3000 | 2298 OK, 70 SLOWER, 613 REFUSED (463 NOT_IMPLEMENTED, 150 EMPTY_RESULT), 19 WRONG (near-miss FreeCAD/OCC references), 0 HANG/CRASH/INVALID |
| Blend fuzz seed 20261222 | 300 | 65 OK, 133 kern refusal, 102 both refused, 0 WRONG |
| Blend fuzz seed 20261221 | 400 | 96 OK, 162 kern refusal, 141 both refused, 1 kern-only valid solid, 0 WRONG |
| Round 28 mixed-feature stress | 100 | 100 PASS, 0 refusals, 0 WRONG |
| Round 27 ordinary printable parts | 80 | 79 PASS, 0 refusals, 1 previously WRONG on smooth-loft bbox (fixed in round 23, not re-audited here) |
| Round 26 parametric sweep (25 parts x 6 params x 8 values) | 1200 builds (1113 distinct recipes) | 1066 PASS, 69 REFUSED_FC_VALID, 49 REFUSED_BOTH_FAIL, 7 KERN_OK_FC_FAIL, 6 REFUSED_FC_INVALID, 2 FC_REF_INVALID, 1 WRONG_ANALYTIC, 0 CRASH, 0 TIMEOUT |
| Round 25 ordinary printable parts | 80 | 80 PASS, 0 refusals, 0 WRONG (volume max 8.31e-5, area max 8.66e-4; meshes watertight 80/80) |
| Round 24 chained-feature stress (fixed tree) | 60 | 58 PASS, 2 named refusals, 0 WRONG |
| Round 23 beginner hobbyist parts | 60 | 60 PASS, 0 refusals, 0 WRONG |
| Round 22 feature sweep | 60 | 60 PASS, 0 refusals, 0 WRONG (3 mesh/bbox verdicts re-audited after the fixes) |
| Round 21 hobbyist parts | 40 | 40 PASS, 0 refusals, 0 WRONG |
| Typical 3D-printing parts (round 20) | 20 | 20 PASS, 0 refusals, 0 WRONG |
| AI-usability natural-language requests | 15 | 15 PASS, 0 refusals, 0 WRONG |
| 12-part hobbyist end-to-end (written from the public docs) | 12 | 12 OK against hand formulas and FreeCAD 1.1 (`evidence/e2e/NOTES.md`) |
| Batch robustness (worker isolation, crash, timeout, BOM, output guards) | scenarios | all `ok:true` (`evidence/batch_robustness/report.json`) |
| Cookbook | 42 | 42 PASS (39 hand formulas, 33 FreeCAD rebuilds) |
| Real-parts benchmark | 50 | 50 PASS, 0 REFUSED, 0 WRONG, 0 CRASH, 0 TOO_SLOW |
| Round 2 real parts (old report table, 85 rows) | 85 | 81 within 0.5 %, 0 outside, 2 refused (intentional invalid fillets), 2 built with no FreeCAD number |

The 133 refusals of the 300-case blend fuzz fall into 13 exact reason groups
(`evidence/blends/REFUSALS.md`): partial circular rim ending on a cutting face
59; B-spline edge 34; sphere/cone/torus end face 13; no single planar end
face 5; edge beside an earlier fillet cylinder 4; trimming case not derived 4;
corner patch between blends 3; faces flat/folded back 3; concave/convex corner
3; cylinder end face 2; tangency line crossing an earlier blend 2; radius too
large 1; blend into an inner cavity 1.

The 20 WRONG classes in boolean fuzz round 5
(`evidence/fuzz/seed9/report.md`, `evidence/round26/NOTES.md`) are near-miss
disagreements with the stored FreeCAD reference: twelve were checked
independently (adaptive/analytic/quadrature or Monte Carlo) and kern matches
the independent value while FreeCAD/OCC is off by 1e-6 to 0.43 relative
(`s9_2052` is a FreeCAD cut-chain failure); the other eight are 1e-6 to 1e-5
axis-aligned chain differences in the same FreeCAD/OCC curved-boolean band.
The fuzz run has no CRASH, INVALID_RESULT, NO_REFERENCE or HANG.

The 22 WRONG classes in boolean fuzz round 6
(`evidence/fuzz/seed10/report.md`, `evidence/fuzz/seed10/INDEPENDENT.md`) are
also near-miss disagreements with the stored FreeCAD reference: every case
has an independent analytic/quadrature volume check matching kern to 2.2e-8
relative or better (17 to 1e-9 or better), while FreeCAD/OCC is off by
7.65e-7 to 1.19e-4 relative. `s10_0690` also has an independent area check
matching kern rather than FreeCAD. The round-6 run has no CRASH,
INVALID_RESULT, NO_REFERENCE or HANG.

The 19 WRONG classes in boolean fuzz round 7
(`evidence/fuzz/seed11/report.md`, `evidence/fuzz/seed11/INDEPENDENT.md`) are
also near-miss disagreements with the stored FreeCAD reference: every case has
an independent analytic/quadrature volume check matching kern to 2.03e-8
relative or better, while FreeCAD/OCC is off by 4.10e-7 to 5.01e-4 relative.
The largest residual (`s11_2657`) has FreeCAD off by 5.01e-4 in volume and
7.44e-4 in area while kern matches the independent volume to 6.8e-11; two
cases (`s11_1146`, `s11_2895`) crossed the 1e-6 tolerance on area only, and
their FreeCAD volumes are independently off by 9.47e-7 and 4.10e-7 while kern
volumes match to 2.5e-10 and 4.4e-12. The round-7 run has no CRASH,
INVALID_RESULT, NO_REFERENCE or HANG. Its two skipped references
(`s11_0326`, `s11_2083`) are five-step aligned-chain cuts stopped by the
documented reference-accuracy guard, and its three `EMPTY_RESULT` cut
refusals are chains whose FreeCAD result is empty.

The 4 named refusals in round 24 (`evidence/round24/NOTES.md`):
`w24_curved_ball_cbore_offcenter` and `w24_curved_tube_radial_cbore` are the
documented curved-face counterbore limits; `w24_slot_fillet_shell_side` and
`w24_slot_fillet_shell_vertical_corner` are downstream of the bare
rounded-corner prism shell bug above. The single WRONG is
`w24_angled_edge_breakout_csk`, the countersink-over-a-rising-ridge bug above.

On the merged tree, round 24 (`evidence/round24/NOTES.md`,
`evidence/round24_fixes/NOTES.md`) has **58 PASS, 2 named refusals and 0 WRONG**
on the fresh laptop rerun: the refusals are the documented curved-face
counterbore limits (`w24_curved_ball_cbore_offcenter`, an off-axis sphere step
meeting in a quartic curve, and `w24_curved_tube_radial_cbore`, a radial
cylinder step meeting in a bicylindric curve). The rising-ridge countersink
(`w24_angled_edge_breakout_csk`) and both shelled rounded-rectangle tray
recipes now build and match FreeCAD (`evidence/round24_fixes/NOTES.md`).
Round-24 PASS residuals: the two maximums are reference offsets on
`w24_angled_wedge_csk_vertical` (2.967e-4 volume, 4.441e-3 area) and
`w24_angled_wedge_cbore_vertical` (6.398e-5, 2.053e-3); every other PASS row
is within 3.2e-6 relative volume and 1.5e-5 relative area.

Round 25 (`evidence/round25/RESULTS.md`, `NOTES.md`): 80 ordinary printable
parts in eight categories are all PASS against FreeCAD on a full laptop run;
56 of 80 are within 1e-12 relative volume, the largest difference is 8.31e-5
volume / 8.66e-4 area (`w25_bike_pedal_wall_hook`, trim curves on a tangent
hook), both meshes are watertight 80/80, and STEP re-imports within 0.5 %
(FreeCAD reader for 78 parts, kern's reader for the two 13.9/20.9 MB gear
STEP files). The one kernel limitation met while authoring that suite was the
exact tangent boss on a shelled wall (`repro_tangent_boss_cut.json` and
`repro_tangent_boss_hole.json`); both repros now build on the final tree
(volumes `2128.4263283357473` and `2181.249161394593`), fixed by the round-25
tangent-line candidate change (the harder hard-round `e01` variant remains a
named refusal).

Round 26 (`evidence/round26/RESULTS.md`, `CLASSIFICATION.md`, `NOTES.md`):
the 1200 requested builds contain 124 kern refusals in 36 cause groups (30
minimal repro recipes plus 3 oversized-chamfer probes in `repros/`), every one
a structured `ok:false` with a code; 69 are refusals on input FreeCAD builds
validly (out-of-domain coupled edits such as a counterbore wider than its hole
or a hole moved off its face, and named kernel limits on curved-face cuts,
shells and blends). 49 rows both tools refused, 6 kern refused where FreeCAD's
shape is invalid, 7 kern built where FreeCAD's reference builder failed
(`w24_chain_tab_tray` 6 variants, `w25_drawer_knob_round/base_r=6`), and 2
rows have an invalid FreeCAD reference while kern agrees with independent
integration (`w24_curved_collar_cross_holes`). The one WRONG_ANALYTIC row was
the oversized chamfer, which is now refused by name (see "Known open limits"
above and "Fixed before this release"). The 195-entry error inventory from
rounds 21-26 (`errors.json`, `error_inventory.py`) was used for a text-only
message pass: the 10 worst kern messages and 5 more were rewritten to name the
values, the limit and a remedy (`evidence/round26/ERROR_QUALITY.md`); no
geometry, boolean, validation or control-flow behaviour changed.
`knurl` remains the one named refusal operation (alternative: a polar pattern
of V-grooves).

Round 27 (`evidence/round27/RESULTS.md`, `CLASSIFICATION.md`) adds 80 ordinary
printable parts in 8 new categories: 79 PASS, 0 named refusals, 1 known WRONG
(`w27_pebble_paperweight`, the smooth-loft Y bbox under-report since fixed in
round 23 — now Y +/-32.175279; the old-pebble probe volume 90962.863 vs
FreeCAD 90928.408 and area 10558.784 vs 10555.475, 0.038 %
/ 0.031 % relative, mesh watertight, bbox audit off by 0.1785 mm). Every other
part passes; kern build median 0.1054 s vs FreeCAD 0.1318 s; the 79 other STEP
files re-import in FreeCAD within 6.22e-8 volume / 5.08e-8 area. Round 28
(`evidence/round28/RESULTS.md`) adds 100 mixed-feature stress recipes in 4
families (25 each, 4-8 features, 966 ops): 100 PASS, 0 refused, 0 WRONG; all
meshes watertight and all 100 STEP files re-read by FreeCAD (volume median
relative difference 7.97e-16, max 9.64e-9; kern build median 0.1267 s vs
FreeCAD 0.3729 s, faster on 66/100).

## Benchmarks against FreeCAD

Baseline reference runs below are fresh runs on the merged tree `645cb3e5`
(not re-run after the worker-2 merge; the `cf3c750f` fast-gate and blocker
rechecks are in `docs/V0.1-SCORECARD.md`) with
FreeCAD 1.1.4 / OCCT 7.8.1 bundled Python, a release build of this tree and
one shared laptop (13th Gen Intel Core i7-13620H, Windows x64; the second PC
was retired before the final reruns, so its older numbers are marked "PC" and
not mixed into this table). kern time is one `kern build RECIPE -o
file.step --json` subprocess including process start and STEP write; FreeCAD
time is one in-process build of the equivalent recipe. Absolute seconds on a
shared machine are not portable (other workers were building on the laptop
during these runs, which is why round 6 shows a 58.9 s FreeCAD outlier and an
earlier round-25 run a 9.79 s pulley); the comparisons show where the kernel
stands.

| Suite | PASS / refused / wrong | Volume rel. diff median / max | Area rel. diff median / max | kern median / max s | FreeCAD median / max s | kern faster |
|---|---|---|---|---|---|---:|
| Round 25 (80 ordinary parts) | 80 / 0 / 0 | 5.744e-16 / 8.310e-5 | 3.037e-16 / 8.660e-4 | 0.0582 / 5.879 | 0.1161 / 2.626 | 63/80 |
| Round 23 (60 beginner parts) | 60 / 0 / 0 | 3.456e-16 / 2.712e-9 | 2.187e-16 / 1.361e-9 | 0.0370 / 0.580 | 0.0466 / 0.223 | 29/60 |
| Round 24 (60 chained features) | 58 / 2 / 0 | 1.212e-15 / 2.967e-4 * | 4.846e-16 / 4.441e-3 * | 0.0501 / 0.309 | 0.0603 / 0.339 | 24/58 |
| Round 21 (40 hobbyist parts) | 40 / 0 / 0 | 3.623e-16 / 1.337e-5 | 2.408e-16 / 2.447e-6 | 0.0440 / 0.118 | 0.0740 / 0.534 | 31/40 |
| Round 6 (60 sweeps/tapers/gears) | 60 / 0 / 0 | 5.849e-16 / 7.289e-8 | 3.225e-16 / 1.294e-8 | 0.0561 / 1.505 | 0.0634 / 58.92 | 36/60 |
| Round 20 (20 typical parts) | 20 / 0 / 0 | 2.011e-16 / 2.384e-4 | 2.252e-16 / 1.634e-4 | 0.0350 / 0.845 | 0.0515 / 1.005 | 11/20 |
| Real-parts benchmark (50) | 50 / 0 / 0 | no FreeCAD reference in this report | - | 0.040 / 0.540 | - | - |
| AI-usability (15 requests, earlier PC run) | 15 / 0 / 0 | 1.1e-16 / 2.53e-11 | 2.6e-16 / 6.92e-12 | 0.0291 / 0.5222 | 0.0392 / 0.0820 | 9/15 |

\* The two round-24 maximums are reference residuals on
`w24_angled_wedge_csk_vertical` (FreeCAD's reference tool starts its cone only
1 mm behind the entry point and truncates the slanted-face opening); kern
matches the closed-form volume to all printed digits. Excluding that recipe
and its counterbore sibling, every round-24 PASS recipe is within 1.5e-5
relative area and 3.2e-6 relative volume. In round 23, 57 of 60 parts agree to round-off
(1.8e-12) or better; the largest differences are fused cylinder/sphere hooks
(2.7e-9 volume). In round 25, 56 of 80 parts agree within 1e-12 relative
volume and the largest difference is 8.31e-5 volume / 8.66e-4 area
(`w25_bike_pedal_wall_hook`); the slowest parts are the timing pulley
(5.88 s), the 30-tooth gear (5.13 s), the 20-tooth gear (2.07 s) and the
self-watering planter (1.76 s), all below the 10 s limit, and every other
part is <= 0.53 s. In round 6 the 7 SLOWER rows are 6 taper parts
(0.024-0.032 s vs 0.005-0.009 s) and 1 thread part (`thread_wing_nut_m8`
0.143 vs 0.039 s); all 60 checks pass and the 7 gear STEP files (4-12 MB) are
re-read by kern's reader instead of OCCT. In the AI test every request built
and matched to 2.53e-11 volume or better, with watertight meshes and valid
STEP readback. Round 2 (83 built, 2 intentional refusals, 2 no FreeCAD number
in the old table): 81 within 0.5 %, largest volume difference 2.715e-4,
`kern measure` median 0.0399 s, max 3.2426 s (`new_gear_hub`), total 8.09 s.

Other recorded speed numbers (older generated rounds and rechecks, from the
README speed section and `evidence/perf/pattern_profile.md`):

- Round 3, 100 generated recipes (older tree): 42 OK, 35 refused, 5 wrong,
  4 hang (>120 s); among 42 OK, 8 were faster than FreeCAD, median
  kern/FreeCAD time 1.48x.
- Round 4, 100 generated recipes (older tree): 58 OK, 18 refused, 5 wrong,
  3 hang; among 58 OK, 26 were faster, median 1.25x.
- Recheck on the current tree: 32-60 hole plates 0.56-1.40 s vs FreeCAD
  0.47-1.45 s (0.96-1.27x); polar/linear hole patterns 0.11-0.28 s (startup
  dominated); 50/100/200-hole linear and polar patterns measure 117-437 ms; a
  60-hole polar pattern takes the same ~1.0-1.1 s as 60 copies written out or
  one 60-position `hole` op. The slowest remaining rechecked case is
  `y_chain_guide` at 4.56 s vs FreeCAD 0.68 s (6.75x, chained boolean stages).

## Checks run on the final v0.1.0 tree

These are fresh on the final `worker1` release build at kernel commit
`65b79022` (built with remapped `RUSTFLAGS`: `kern.exe` sha256
`3118059a7f3ed876ff79fe973b644bed646003dcb0835ebeb129626bbb874ab1`,
7,989,248 B, `kern --version` `kern 0.1.0`; `kern-mcp.exe` sha256
`9494f91acbd6813f6830cf1cfeb8f9a03a724b6ad64b749e5cb2cc1320c4316d`,
7,721,984 B), run one heavy job at a time with `-j 2` and
`RUST_TEST_THREADS=2` on the shared laptop. Logs and JSON are in
`evidence/release/v0_1_0/`. The FreeCAD comparison suites in the tables above
keep their earlier recorded baseline runs; the retest run 7 rows (a29441a1)
were not re-run on this tree.

- Workspace tests: **1296 passed, 0 failed, 0 ignored** across 193 result
  lines (`RUST_TEST_THREADS=2 cargo test --workspace --release -j 2
  --no-fail-fast`). `cargo fmt --all -- --check` and `cargo clippy --workspace
  --release --all-targets -j 2 -- -D warnings` both exit 0.
- Judge: oracle selftest PASS (27 correct shapes accepted, 4 deliberate
  mistakes caught); oracle run **30 passed, 0 failed** (OCCT 7.8.1 through
  FreeCAD 1.1.4).
- Real-parts benchmark: **50/50 PASS**, 0 REFUSED / 0 WRONG / 0 CRASH /
  0 TOO_SLOW (3.05 s total, median 0.04 s, max 0.31 s
  `h14_grip_knob_dbore`).
- bench2 (hard cases; `evidence/v0.1_scorecard/run_bench2_local.py`):
  **98 PASS, 2 REFUSED, 0 WRONG, 0 CRASH, 0 TOO_SLOW** (7.05 s total, median
  0.04 s, max 0.59 s `xh03_feed_scoop`). The two refusals are the named
  `NOT_IMPLEMENTED` torus/radial-cylinder cases `xh12_spoked_handwheel` and
  `xh13_gimbal_ring`, unchanged.
- Release gate: **PASS in 26.0 s (285 recipes: 282 OK, 3 expected refusals,
  0 WRONG, 0 HANG; repros 7 OK in 8.62 s)**; the three allow-listed refusals
  are `round8:new_brk_fillet_exact_max`, `round8:new_brk_fillet_too_big` and
  `round9:r9_thread_insert_boss`. Worst relative differences against stored
  references: round9 volume 1.14e-06 (`r9_pulley_timing_belt`), area 2.68e-06
  (`r9_drawer_handle_bar`). Separate `--suite repros`: **PASS in 8.8 s (7 OK,
  0 WRONG, 0 HANG)**.
- Invariance gate: **PASS** (rigid, mirror and scale 300/300 each: 900 OK,
  0 DIFFERS, 0 REFUSED-new, 0 HANG; active 92.5 s, budget 240 s).
- Docs check: exit 0, 138 rows, **129 PASS, 8 NOT RUN, 1 NOTE, 0 FAIL**
  (`evidence/round9/docs_check.md` updated for the final commit and binary
  outputs).
- Museum: `--check` against the old 4,762-recipe baseline found 120 refused ->
  built (0 built -> refused), 5 volume and 6 area changes (all tiny or closer
  to FreeCAD; `evidence/finish/MUSEUM.md`), 839 still-refused message/code
  changes, 38 time flags (13 clear on 3-run median; 25 stay above 2x + 50 ms
  on 5-run median, all under 0.7 s), and 11,502 new recipes; all explained,
  no regression. Baseline regenerated with `python tools/museum.py`:
  **16,264 recipes (13,216 built, 3,048 refused; 332 duplicate files)** in
  1,380.8 s, sha256
  `c79228d4cb6769a880a020297cbc3876bd223ff2f70abb7e6f6a5be95fa85a4e`,
  5,596,527 B. Against this regenerated baseline, three full `--check` runs
  each reported **only `time_changed` wall-time flags** (117, 100, 152 of
  16,264; no recipe-set, status, refusal, volume or area difference), and all
  369 flagged recipes were within the `2 x baseline + 50 ms` limit on a 3-run
  serial retime; totals were 1362.0 / 1344.0 / 1394.6 s vs baseline 1380.8 s.
  A literal `PASS ... 0 problem(s)` was not reached because of shared-laptop
  launch jitter; the check was not weakened (`evidence/finish/MUSEUM.md`,
  `evidence/release/v0_1_0/museum_check_final_run{1,2,3}.{json,log}` and
  `..._retime.json`).
- Release zip: `dist/kern-v0.1.0-windows-x64.zip` built by
  `tools/release_package.py --skip-build --jobs 2` from this tree and tested
  from a fresh unzipped temporary folder: **PASS** — 305 entries under
  `kern-0.1.0/`, `kern --version` prints `kern 0.1.0`, `kern-mcp` initialize
  reports 0.1.0 with all 9 tools, **11/11 README quick-start commands** exit
  0 with the documented output, and **48/48 examples** build, measure (v0.1
  volumes within 1e-6) and pass their rules where given.
  `tools/release_smoke.py` spot check: **5/5 PASS** on a fresh unzipped folder
  (`evidence/release/v0_1_0/release_smoke.log`). Exact byte size and SHA-256
  are recorded in `evidence/release/v0_1_0/release_package.json` (305-entry
  zip built from this tree).
- Mesh formats (40 curved/threaded/geared recipes; recorded earlier): strict binary STL and 3MF
  package/XML structure checks **40/40**, STL-vs-3MF agreement worst volume
  1.7e-8, FreeCAD 1.1 mesh reader **40/40 OK** (worst volume relative error
  9.27e-4, worst bbox 4.4e-7 mm); totals 379,478 triangles, 18.98 MB binary
  STL, 33.41 MB 3MF. The item-2 1.0-degree sliver audit passes 39/40:
  `gear_pair_disjoint` has 21 triangles with a corner below 1.0 degree
  (minimum 0.656 degree) after main's ruled gear flanks; its STL and 3MF are
  valid, watertight 2-component meshes that agree to 6.3e-9 relative volume
  and that FreeCAD reads cleanly (`evidence/mesh_quality/formats_40*.json`,
  `NOTES.md`).
- Error-quality pass: the 195-entry inventory of refused and failed builds in
  rounds 21-26 was reviewed; the 10 worst kern messages and 5 more were
  rewritten to name the values, the limit and a remedy, text only, with the
  full gates rerun (`evidence/round26/ERROR_QUALITY.md`).
