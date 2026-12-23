# Status of the recipe operations

This page answers one question per operation: does it work, does it work
partly, or is it refused? It covers the **27 building operations** the recipe
parser accepts (`OPERATIONS` in `crates/kern-script/src/recipe.rs`, listed by
`kern ops` / `crates/kern-cli/src/ops.rs`) plus the one **named refusal**
(`knurl`).

## How the status is read

- **works** - the operation builds the documented cases; no open failing
  (`WRONG`, `REFUSED`, `HANG`) case in the evidence is attributed to this
  operation itself. Limitations that show up in a *later* operation (for
  example cutting a rounded-profile prism) are listed on that later
  operation's row and under `docs/limits.md`.
- **partly** - implemented and used by passing recipes, but at least one
  documented case fails, is refused, or hangs because of this operation's own
  limits (or is >3x slower than FreeCAD in the recorded run).
- **refused** - accepted by the parser only to return `NOT_IMPLEMENTED` with a
  practical alternative.

Every claim points to a recipe, test or evidence file. Paths without a leading
`../` are in this repository.

### Evidence sources

- **Cookbook** - 42 recipes in `docs/cookbook/`, each with a `.rules.json`.
  All 42 build a valid solid, export and pass six rules in
  `crates/kern-cli/tests/cookbook.rs`; 39 of the 42 volumes are compared with
  closed-form hand formulas in `docs/COOKBOOK.md` (the three clips/grommet
  have the FreeCAD rebuild only), and 33 of them also with an
  independent FreeCAD 1.1 rebuild (FreeCAD agrees to 0.00000% on 32 of those
  33; `shaft_coupler` differs by +0.0836 mm3, +0.00160%). The three thread
  parts are checked against the exact axial-groove integrals and their
  crate tests against FreeCAD reference solids. The 50-part
  benchmark on this tree is 50/50 PASS
  (`../bench/results/run-20261220-015857.md`, label `w1_item6`, 0.02-1.40 s).
- **Oracle** - `oracle/cases.py` and `oracle/golden/shapes.json`; 30 passed,
  0 failed on the cookbook tree, recorded in `PROGRESS.md`. Goldens are OCCT
  7.8.1 numbers and `oracle/` is read-only.
- **Round 3** - worker 6's 100 generated recipes,
  `evidence/round3/findings.md`, `compare.md` and minimized cases
  `evidence/round3/min/<id>.json`; recorded on kern commit `dfa7c2c`
  (main `93c9583`). Result: **42 OK, 35 REFUSED, 5 WRONG, 4 HANG, 8 SLOWER,
  6 NO_REF** (limit 120 s, relative tolerance `1e-6` on volume, area and
  bbox, SLOWER when kern > 3x FreeCAD build time).
- **Round 4** - worker 6's second set of 100 recipes,
  `evidence/round4/findings.md`, `compare.json` and
  `evidence/round4/min/<id>.json`; recorded on kern commit `f248829`
  (main `93f6e95`). Result: **58 OK, 18 REFUSED, 5 WRONG, 3 HANG, 16 SLOWER,
  0 NO_REF** under the same limits.
- **Where rounds 3 and 4 live** - both evidence folders are committed on the
  `worker6` branch (commits `7269ac8` and `7725438`, merged at `1876af8`),
  not yet in local `main`. They describe the builds named above; they are
  historical evidence, not a fresh re-run on the current tree.
- **Multiaxis 40** - `evidence/multiaxis40/`: 40 new 3+-operation recipes
  (oblique holes, curved faces, revolve/fillet/shell after holes), each with an
  independent reference (FreeCAD plus SHA-keyed analytic overlays where OCCT
  is not exact). **40/40 OK** at relative tolerance `1e-6`.
- **Rigid placements** - `evidence/multiaxis_rigid/`: the same 40 recipes rebuilt
  after a random reflection (half of them), rotation about a random axis and
  offset up to 600 mm. **40/40 OK** against the transformed references; exact
  oriented boxes and quarter-turn snapping fixed rotated/mirrored booleans.
- **Tiny features** - `evidence/tiny_features/`: 20 new 3+-operation recipes
  with 0.05 mm holes and 0.1 mm chamfers. **20/20 OK** against FreeCAD, STEP
  readback valid 20/20, and **20/20 OK** when every coordinate is translated to
  ~1e4 mm (`far_compare.md`).
- **Far origin** - `evidence/far_origin/`: all 40 multiaxis recipes translated
  to coordinates around 1e4 mm. **40/40 OK** and STEP readback valid 40/40
  against the translated references at `1e-6`; face-boundary trimming and
  circular rim blends now use local spans and radii, not world coordinates.
- **Round 8 extras** - the two kernel gaps from worker 6's round-8 audit
  (`evidence/round8/findings.md` problems 1 and 2, measured in
  `evidence/round8_extras/after.md`) now build and validate:
  `new_brk_fillet_hole_beside` (box 20x20x10, d4 through hole at (17.5, 10),
  then r2 fillet on the top edge) gives volume 3857.807534 and area
  1679.532167, against the exact closed-form 3857.80753354 (8.5e-8 mm3
  difference; FreeCAD fillet-first 3857.807523, hole-first 3858.855137);
  `r_magnet_hub` (r9 h12 cylinder, r2 rim fillet selected at the +X seam
  point `[9,0,12]`, bore and hex pocket) gives volume 2717.804465 and area
  1311.571215, matching FreeCAD and identical at all four rim quarter points.
  A selector on the cylinder seam line away from a real edge is still
  refused.
- **Round 10 flanges** - worker 6's audited `pipe_elbow_flanges` attempt 2
  (`evidence/round10_flanges/after.md`): fusing a hollow swept pipe (r10/r7)
  with two hollow r20/r7 flange rings built 25885.629 mm3 (+16.9%) before.
  The merged coincident bore/plane faces left the r7 seam circle interior,
  and the ray-cast face-domain test for `Disk`/`Annulus` admitted hits within
  a 1e-9 relative radial slack (~3.5e-9 mm at r7), so fine probes one-sided
  inside the void bore saw material and added a spurious disk face. Tightening
  that radial round-off slack to 1e-12 in `classify.rs::domain_contains_turn`
  fixes it generally: the recipe now gives volume 22139.803650 and area
  14326.329314 against closed forms 22139.803650104357 and 2958*pi+510*pi^2
  (relative 2e-14 and 5e-14); varied radii (r15, r20), smaller/larger bores
  (r5, r9), inlet overlap, both ends, reversed/sequential fuse, and a random
  90-pair hollow swept-ring fuse self-check (exact or refused) are pinned in
  `crates/kern-script/tests/boolean_coincident.rs`.
- **Blend fuzz and new blend groups** - `evidence/blend_fuzz/NOTES.md`: seeded
  300-case extended fuzz (`seed_20261222`) gives OK 65, REFUSED 133,
  BOTH_REFUSED 102, WRONG 0, INVALID 0, HANG 0, CRASH 0; seeded 400-case fuzz
  (`seed_20261221`) gives OK 96, REFUSED 162, BOTH_REFUSED 141, KERN_ONLY 1
  (documented valid solid), 0 WRONG/INVALID/HANG/CRASH. Fixes: chamfer results
  pass the same validity gate as fillets; planar face wires are checked for
  self-crossing (`FaceWireSelfIntersects`); circular blends build on
  boolean-trimmed periodic cone/sphere/torus faces (`trim_loop_domain`) and
  on non-coaxial sphere rims (tilted sphere caps). Closed inner partial rims
  (rounded-rectangle prisms, slots, holes, tangent chains) are documented in
  `evidence/blends/REFUSALS.md`; the 133 REFUSED cases of the 300-case seed are
  grouped by exact named message in `evidence/blends/REFUSALS.md`, and the
  original seed's 188 REFUSED cases by family in
  `evidence/blend_fuzz/NOTES.md`.
- **Variable-radius fillet** - `evidence/variable_fillet/NOTES.md`: one
  straight edge between planar faces with square ends builds the exact
  rational B-spline blend from `radius` (start) to `radius2` (end), matching
  FreeCAD/OCCT; 8 tests in `crates/kern-topo/tests/variable_fillet.rs`
  (box, oblique prism, concave L-bar, reversed radii, equal-radius equivalence,
  slanted-end/curved-side/bad-input/too-large refusals).
- **Asymmetric chamfers** - `evidence/chamfer_asymmetric/NOTES.md`,
  `tools/chamfer_asymmetric_probe.py`: 24 cases (box, oblique prism, convex
  cylinder rims, concave hole rims, both reference orientations) OK against
  FreeCAD, 0 WRONG, worst relative error volume `2.28e-16`, area `2.43e-16`;
  two named-refusal checks pass (tangent chain of four edges refused for both
  `distance2` and `angle_deg`).
- **Shell offset probe** - `evidence/shell_offset/NOTES.md`: 23 shell cases
  (12 boxes, 11 cylinders including both-ends-open tubes) 23/23 OK against
  FreeCAD, 0 REFUSED, 0 WRONG, worst relative error volume `1.244e-14`,
  area `1.407e-15`; regression test
  `crates/kern-script/tests/shell_cylinder_both_open.rs`.
- **STEP import audit and round trip** - `evidence/step_import/NOTES.md`:
  120 FreeCAD 1.1 STEP parts (primitives, booleans, extrusions, blends,
  revolutions, B-spline surfaces, lofts, sweeps, patterns, shells, threads)
  imported and measured by kern: **120 OK, 0 WRONG, 0 REFUSED, 0 CRASH**
  (local 63.6 s; 15 discrepant references independently verified, 9 of 24
  spline references FreeCAD-only at `1e-4`). Round trip kern -> STEP ->
  FreeCAD -> kern for all 278 release-gate recipes: **275 OK, 3 expected
  refusals, 0 FAIL, 0 HANG** (worst FreeCAD volume/area relative error
  `8.07e-7`; worst kern STEP readback `2.45e-10` volume, `7.18e-10`
  area). 9 new edge-case tests in
  `crates/kern-step/tests/step_edge_cases.rs` cover inch/metre units,
  multi-solid files, assembly transforms, colours/names, AP203/AP214/AP242
  headers, very long lines, scientific numbers, CRLF and `DATA;` in header
  strings/comments.
- **STEP import variant audit** - `evidence/step_import/variants_audit.md`
  (corpus `evidence/step_import/variants/`, generator
  `tools/step_import_variants_make.py`, auditor
  `tools/step_import_variants_audit.py`): 150 FreeCAD 1.1 STEP files read by
  `kern inspect` and `kern measure` and compared with FreeCAD's read-back:
  **150 OK, 0 WRONG, 0 REFUSED, 0 CRASH** (45 assemblies with shared links
  and subassemblies, 35 nested 3-4 level `App::Part` hierarchies, 30 files
  in ten export units, 15 assemblies in inch/metre/foot/cm/um/mm, 25
  negative-scale or mirrored shapes; worst relative volume `9.75e-13`, area
  `1.54e-13`, inertia `1.10e-12`).

## The 27 building operations

| Op | Status | Works (pointers) | Failing or slow cases (pointers) |
| --- | --- | --- | --- |
| `box` | works | Oracle `box`, `plate_4_holes`; cookbook 17 of 42 recipes use `box` (e.g. `docs/cookbook/bearing_pillow_block.json`, `enclosure_box.json`; `washer.json` is cut from cylinders); round 4 `tw_01..04/06/08` all 6 OK and `ex_02..08` geometry matches. | None attributed to `box` itself. A 0.01 mm box is geometry-correct in `evidence/round4/min/ex_01.json` but flagged SLOWER (0.181 s vs 0.022 s; findings call it mostly process startup). Box boolean/pattern failures are listed under `cut`, `linear`, `polar`, `mirror`. |
| `cylinder` | works | Oracle `cylinder`, `cross_holes_*`; cookbook 24 recipes use `cylinder` (e.g. `docs/cookbook/adapter_ring.json`, `washer.json`); round 3 `dshape_03` fuse OK; round 4 `mh_07` hole-in-cylinder OK and the `ch_*` chamfer cases (hole rims, counterbores, pockets, cut edges) OK; round 8 `r_magnet_hub` fillets the top rim at the +X seam point (`evidence/round8_extras/`). | None attributed to `cylinder` itself. Tangent cylinder cuts refused (`touch_01..07`, `tan_03/05/08`) and polar-hole volume error (`pp_06`) are listed under `cut` and `polar`. |
| `sphere` | works | Oracle `sphere`, `common_sphere_corner`, `union_two_spheres`; round 3 `sphere_01/02/05` cut OK, and on the current tree `sphere_03` (sphere cut opening on a box boundary face) builds one valid solid with exact volume `4000 - 250 pi/3` and area `1600 + 25 pi` (`crates/kern-script/tests/tangent_and_pole_faces.rs`); round 4 `lp_06` (sphere in linear pattern) and `na_07` OK. | None attributed to `sphere` itself. `sphere_04` (cut bbox wrong) is listed under `cut`. The historical round 3 run recorded `sphere_03` refused; the current tree rebuilds its pole-vertex patches correctly. |
| `cone` | works | Oracle `cone`, `cone_hole`; round 4 `fc_05`, `fc_06` fillet on cone OK; bench parts `../bench/recipes/m06_countersunk_plate.json` and `m20_tapered_pin.json` use `cone` and pass in the 50/50 run. The cookbook has no `cone` operation. | None attributed to `cone` construction itself. Cone trimming failures `lp_05`, `pp_09`, `na_08` and wrong/slow cone cuts `cone_01..05` are listed under `cut`, `linear`, `polar`. |
| `torus` | works | Oracle `torus`, `torus_groove`; round 3 `torus_01`, `torus_03` cut OK; bench `../bench/recipes/h13_mug_torus_handle.json` passes in the 50/50 run; `examples/parts/pulley/pulley.json` uses `torus`. | None attributed to `torus` construction itself. Exact measuring of one trimmed torus solid is refused in `torus_02` (face integrals disagree with an independent check, `evidence/round3/min/torus_02.json`); trimming torus faces is refused in `torus_04/05`, `rv_10`; tangencies are refused in `imp_06`, `rv_07`, `im4_08/09`; listed under `cut`, `hole`, `import`. |
| `prism` | works | Cookbook `docs/cookbook/gear_hub_keyway.json` (16-tooth straight-flank polar blank), `gusseted_bracket.json`, `hex_standoff.json`, `phone_stand.json`, `wall_hook.json`; round 3 `slot_dshape` 10/10 OK (`dshape_01..03`, `slot_01..07`), `rr_01/03/04/05/06/08/09/10/12/13/15` OK (11 of 15 rounded-plate cases); round 4 `ch_09`, `lp_07`, `mp_03`, `na_03` OK. | None attributed to `prism` construction itself. Later planar cut/fuse/hole/pattern on a rounded-profile prism fails to close the plane boundary (`enc_05/06/07`, `lid_01/02/03`, `rr_02/07/11/14`); listed under `hole`, `cut`, `fuse`, `linear`, `mirror`. |
| `revolve` | partly | Round 3 `vp_03`, `vp_04` OK; round 4 `rv_01/02/04/06` (full 360 deg arc profiles and holes) and `fc_08/09/10` OK; `rv_05` geometry OK; cookbook `adapter_ring.json`, `cone_planter.json`, `funnel.json`, `o_ring_boss.json`, `pipe_flange.json`. | Partial-angle revolve with an arc profile refused as unsupported solid type: `rv_03`, `rv_08`, `rv_09` (`evidence/round4/min/rv_03.json` etc.). Revolved V-pulley + hole refused: `vp_06/07/09` (listed under `hole`). Slow: `vp_08` 6.013 s vs 0.601 s, `rv_05` 6.096 s vs 0.729 s; round 3 `vp_01/02/05` borderline SLOWER and flaky (0.18-0.25 s). |
| `loft` | works | Tester `ub_01` (10 × 10 square lofted to 6 × 6 over 10 mm) measures 653.333333 mm³ and area 462.337249 mm², matching FreeCAD; `crates/kern-topo/tests/loft_sweep.rs` checks the prismoid formula, three sections, a sheared prism, a tilted section, co-axial circle lofts (10→5 over 20 mm: 3665.191429 mm³, area 1364.182957 mm², 3 faces, matching FreeCAD; three-circle 10/6/4 stack: 2848.377339 mm³, 4 faces; two-arc and four-arc circles agreeing), general polygon lofts ruled or smooth (3 to 5 offset/uneven sections, twisted squares; FreeCAD `Part.makeLoft` volumes/areas to 1e-6 relative, e.g. five smooth 1036.362762 mm³ / 699.369562 mm², twisted three-square ruled 288.758057 / 337.197003 and smooth 316.339779 / 351.463457), curved and mixed lofts (circle-to-rectangle, offset square, shifted/scaled circles, circle-rectangle-circle, circle-rotated-rectangle-circle, circle-two-rectangles-circle, three smooth circles; 3 to 32 faces, FreeCAD surface degrees and volumes/areas to 1e-6 relative, e.g. circle-rectangle 876.904674 mm³ / 526.721937 mm², smooth circle-rect-circle 1949.261753 / 975.313809), and refusals; `crates/kern-script/tests/loft_sweep.rs` checks the recipes, `ruled`, a cut, STEP round trips for every general loft shape and `params` expressions; cookbook `transition_hopper.json`, `post_cap.json`, `wedge_block.json`, `tapered_post.json`. | Tilted sections and arc outlines that are not a full circle (half circles, D-shapes, rounded outlines) are refused `NOT_IMPLEMENTED`; non-planar sections, mismatched corner counts, reversed winding, equal section heights, sections behind the first, crossing outlines and self-folding lofts are `BAD_INPUT`. Round 4 `ub_01` was a missing operation before this build. |
| `sweep` | works | Tester `ub_02` (4 x 4 square extruded 20 mm) measures 320 mm3 and area 352 mm2, matching FreeCAD; `crates/kern-topo/tests/loft_sweep.rs` checks straight, oblique, L/U mitre and non-planar polyline sweeps, plus round sweeps: straight r2 L20 (251.327412 mm3, 3 faces), 90 and 60 degree mitred elbows (376.991118 / 502.654825 mm3), hollow straight and elbow (314.159265 / 471.238898 mm3, annulus caps), quarter/half/three-quarter torus arcs (197.392088 / 394.784176 / 592.176264 mm3), tangent line-arc-line and U-bends, hollow quarter arc and U-bend, an S-bend of five tangent line/arc runs matching FreeCAD (834.607148 mm3, 859.739889 mm2, 7 faces), a closed two-straight/two-arc tangent stadium loop (Pappus 4 pi (20 + 20 pi) mm3), a closed planar square round ring, a full-circle two-arc and four-arc path revolved to a torus (1579.136704 mm3 / 1579.136704 mm2) and a 4 x 6 rectangle revolved to a ring (3015.928947 mm3 / 2513.274123 mm2) matching FreeCAD, a closed square polygon ring (1280 mm3 / 1280 mm2, 16 faces), a straight 4 x 4 square twisted 45 degrees by ruled bilinear B-spline sides matching FreeCAD (288.758057 mm3 / 336.217989 mm2, 6 faces), a 6 x 4 rectangle twisted 30 degrees matching FreeCAD (458.564065 mm3 / 439.261516 mm2) and a 90 degree rectangle twist checked against the determinant integral (320 mm3), straight oblique round sweeps (r12 along (30,0,60): 27143.360527 / 5699.379082, and hollow R12/r8), a coaxial oblique tube cut (15079.643638 / 8493.655381, round6 pipe_sweep_diagonal_round), and refusals; `crates/kern-script/tests/loft_sweep.rs` checks the recipes, `holes`, multi-arc and closed paths, `twist_deg`, expressions, STEP round trips for every new shape and a loft cut; cookbook `elbow_spout.json`, `carry_handle.json`, `corner_guard.json`, `elbow_pipe.json`, `bent_handle.json`. | Plain polygon profiles on curved paths, an oblique round first run followed by a turn or arc, non-tangent line/arc joins, an arc joined to a sharp mitre, a closed tangent loop whose seam does not close, a non-planar closed mitred ring, a non-planar or oblique closed polygon ring, holes or twist on a closed path, and twist on curved, oblique or off-centre profiles are refused `NOT_IMPLEMENTED`; a path in the profile plane, repeated points, 180-degree folds, turns or last segments too short for the profile size, an arc radius not larger than the profile radius and a hole as large as the profile are `BAD_INPUT`. Round 4 `ub_02` was a missing operation before this build. |
| `hole` | partly | Multiaxis 40 suite `evidence/multiaxis40/` (40/40 OK against FreeCAD and the SHA-keyed analytic overlay; radial counterbores on a sphere and oblique holes in slanted/curved entries fixed; STEP readback valid for all 40); tiny-feature suite `evidence/tiny_features/` 20/20 OK with 0.05 mm holes, also 20/20 OK at 1e4 mm; far-origin suite `evidence/far_origin/` 40/40 OK at 1e4 mm; round 3 `dshape_01`, `fil_08`, `rr_03/04/05`, `slot_06`, `tan_09` OK; round 4 `ch_03`, `mh_01/05/06/07` OK; cookbook `docs/cookbook/mounting_plate_slots.json`. | Wrong: `na_04` oblique hole, `evidence/round4/min/na_04.json` (bbox includes removed tool; volume +2.02e-6 and area +1.86e-5 relative, over the `1e-6` bar). Refused: `vp_06/07/09` (revolved V-pulley solid type), `rv_07` (torus/cylinder tangency), `rr_02` (plane boundary on rounded-profile prism). Old round-4 slow numbers (`mh_02` 11.104 vs 3.003 s, `mh_03` 15.205 vs 4.784 s, `mh_04` 37.245 vs 12.026 s, `mh_08` 17.546 vs 5.426 s) are resolved on this tree: `mh_02/03/04/08` measure 0.56/0.74/1.40/0.65 s against fresh FreeCAD 0.47/0.58/1.45/0.58 s (`evidence/perf/pattern_profile.md`). Remaining historical slow notes: imported-part holes `imp_01` 1.657 vs 0.436 s, `imp_04` 1.387 vs 0.431 s; `rv_05` now 0.501 s. |
| `slot` | partly | Round 3 `slot_dshape` 10/10 OK (`dshape_02`, `slot_01..07`), `imp_03` (slot in imported STEP) OK, `rr_13` OK; round 4 `ex_04`, `tw_08` OK; cookbook `desk_cable_grommet.json`, `mounting_plate_slots.json`. | Slanted slot refused: `na_05`, `evidence/round4/min/na_05.json` (`dir` not square to the face; elliptic end walls not built). Chamfering the slot's top edge is refused in `ch_05` (listed under `chamfer`). |
| `gear` | partly | Builds a single valid solid in 2.6-20.0 s for the six recipes FreeCAD could not reference (`gear_01/02/03/04/05/07` NO_REF in `evidence/round3/findings.md`, section 12); `examples/parts/involute_gear/involute_gear.json` exercises it; `docs/limits.md` describes the involute chord refinement. | Wrong: `gear_06` (`evidence/round3/min/gear_06.json`) volume 2855.838972 vs FreeCAD 2432.808457 (+17.4%, area +31.3%); findings attribute it to the involute flank angle in `crates/kern-script/src/gear.rs`. Hang: gear + key cut / gear + hub fuse `gear_08/09/10/11` exceed 120 s. No FreeCAD reference: `gear_01..05/07` (FreeCAD builder timed out, so correctness is unconfirmed). `polar` of a gear refused (`docs/COOKBOOK.md`, Refusal 2); the cookbook uses straight prism flanks instead (`docs/cookbook/gear_hub_keyway.json`). Slow (round 26): the involute chord tolerance is absolute (0.0015 mm), so small-module gears take 10-25 s (`w25_spur_gear_20t`: module 0.3 24.89 s, 0.1 23.72 s, 0.6 23.35 s, 1.0 10.20 s, `hub_r` 16.5 22.61 s, 25 21.65 s; results correct, no timeout; `evidence/round26/RESULTS.md`). |
| `linear` | partly | Round 4 `lp_02/03/04/06/07/08/09` OK (7 of 10), `lp_07` is 0.109 s vs 0.591 s; round 3 `rr_11` is the only linear recipe and is refused. | Refused: `lp_05` cone face bounded by several latitude circles (`evidence/round4/min/lp_05.json`); round 3 `rr_11` rounded-profile prism plane boundary refused. Old round-4 slow numbers (`lp_01` 1.415 vs 0.367 s, `lp_10` 1.705 vs 0.529 s, `mh_02` 11.104 vs 3.003 s, `mh_08` 17.546 vs 5.426 s) are resolved on this tree: `lp_01` 0.107 s, `lp_10` 0.169 s, `mh_02` 0.559 s vs FreeCAD 0.466 s, `mh_08` 0.654 s vs 0.581 s; pattern placement adds no measurable time over writing the copies out (`evidence/perf/pattern_profile.md`). |
| `polar` | works | Round 3 `rr_12` OK; round 4 `pp_01..05/10` match volume/area/bbox; `pp_07`, `pp_08` (rotated box tool) now build as an exact prism over the moved base corners and match FreeCAD's volume, area and bbox (13156.819609 / 4123.277968 and 21468.667556 / 7640.689816); cookbook `adapter_ring.json`, `gear_hub_keyway.json`. | Clean `NOT_IMPLEMENTED` refusals: `pp_06` (two cylinders tangent inside each other trace a self-crossing curve), `pp_09` (cone sinks, multiple latitude circles), `gear` pattern (`docs/COOKBOOK.md`, Refusal 2). The earlier `pp_06` wrong volume is gone. Hole-heavy pattern cost is now at FreeCAD parity or within startup-dominated 1.8-2.5x on this tree: `mh_03` 0.740 vs 0.581 s, `mh_04` 1.397 vs 1.449 s, `pp_01..05/10` 0.13-0.28 s vs FreeCAD 0.06-0.16 s; a 60-hole polar pattern (0.998 s) is no slower than 60 explicit cylinders + cut (1.129 s) or one 60-position `hole` op (1.070 s), so pattern expansion is not the cost (`evidence/perf/pattern_profile.md`). |
| `mirror` | works | Round 4 `mp_01..06` OK (6 of 6): `mp_06` box boss mirrored across a plane now builds as an exact prism over the reflected base corners and matches FreeCAD (volume 5248, area 2624, bbox [-2, 0, 0, 42, 20, 10]); round 3 `rr_14` now OK; cookbook `docs/cookbook/hinge_half_b.json`; `docs/for-ai.md` mirror example (built by `crates/kern-mcp/tests/for_ai_docs.rs`). Rigid-placement suite `evidence/multiaxis_rigid/` 40/40 OK with half the recipes mirrored. | Patterns repeat any earlier shape (primitive, fillet, chamfer, hole, shell, boolean, loft, sweep, pattern or import), moved rigidly; a gear tool is still refused when reflected or turned (tooth phase needs a frame; `docs/limits.md`). |
| `translate` | works | `examples/parts/tilted_boss/tilted_boss.json` (translate a boss, then rotate and fuse; built and meshed by `crates/kern-mesh/tests/examples.rs`); `docs/for-ai.md` translate/rotate/scale example (built by `crates/kern-mcp/tests/for_ai_docs.rs`). Far-origin suite `evidence/far_origin/` 40/40 OK with every part translated to ~1e4 mm. | No round 3 or round 4 recipe uses `translate` directly; no failure attributed to it. Polar and mirror patterns move or reflect a box tool as an exact prism; a turned or reflected gear tool is still refused (see `polar`, `mirror`, `rotate`). |
| `rotate` | works | Round 4 `na_02` (rotated box cut) and `na_07` OK; `examples/parts/tilted_boss/tilted_boss.json`; `docs/for-ai.md` example built by `for_ai_docs.rs`. Rigid-placement suite `evidence/multiaxis_rigid/` 40/40 OK with random rotations, reflections and offsets (exact oriented boxes and quarter-turn snapping). | No failure attributed to `rotate` itself. `na_08` (cut of a rotated cone) is refused by the cone-trimming `cut`, listed above. A rotated `box` pattern now builds as an exact prism (`pp_07/08`); only a rotated `gear` tool is refused (`docs/COOKBOOK.md`, Refusal 2). |
| `thread` | works | `crates/kern-topo/tests/threads.rs` checks external M6x1 L10 right (volume 252.778069 mm3, area 335.879782 mm2) and left (252.777424 mm3, 335.879120 mm2), M8x1.25 L20 (905.026832 mm3, 854.817648 mm2), square profile (239.546596 mm3, 393.774413 mm2) and internal M6 in a 3/5 tube (468.854360 mm3, 735.719424 mm2) against FreeCAD 1.1 `SubtractiveHelix` solids to 1e-4, plus partial lengths, arbitrary axes and refusals; `crates/kern-script/tests/threads.rs` checks the recipe, bad-input errors and STEP round trip; cookbook `bolt.json`, `threaded_rod.json`, `nut.json`. | Supported base is exactly one plain cylinder (external) or one coaxial tube with flat ends (internal); any other base, depth reaching the axis or outer wall, ISO mouth as wide as the pitch, length past the base, internal on a plain cylinder and external on a tube are refused or `BAD_INPUT` (`docs/limits.md`). Helical flanks are B-spline surfaces, so later booleans and blends over a thread are refused by name. |
| `scale` | works | `docs/for-ai.md` translate/rotate/scale example (uniform scale of a fused, moved and turned part) is built by `crates/kern-mcp/tests/for_ai_docs.rs`; `crates/kern-topo/tests/scale_invariance.rs` checks boolean parts at 0.001x-10000x. | No round 3 or round 4 recipe uses the `scale` operation; round 4 `ex_01..08` test extreme sizes through ordinary primitives (0.01 mm box to 10 m cylinders and plates), and `ex_02..08` match FreeCAD geometry; `ex_01` and `ex_06` are flagged SLOWER (0.181 vs 0.022 s; 0.927 vs 0.281 s), the first mostly process startup. |
| `cut` | partly | Cookbook 22 of 42 recipes use `cut` (`washer.json`, `l_bracket.json`, `bearing_pillow_block.json`, ...); oracle `cylinder_minus_sphere`, `cone_hole`, `plate_holes_fillet`, `cross_holes_*` and others (30/30); round 3 14 OK including `rr_01/06`, `sphere_01/02/05`, `torus_01/03`, `tan_01/02/04/06/07`; round 4 25 OK including `ch_01/02/04/07/08`, `tw_01..04/06/08` (walls down to 0.1 mm in `tw_03`), `rv_01/02/04/06`, `im4_05`; oblique coaxial round tube cut `round6/pipe_sweep_diagonal_round` (exact volume 4800 pi, 4 faces). On the current tree `sphere_03` builds one valid solid, `tan_08` (cylinder tangent to two box sides) builds two valid solids matching FreeCAD's two-solid split and exact total volume `2000 - 45 pi` / area `1200 + 12 pi`, and `im4_12` (imported `wrist_shelf.step` cut) builds one valid solid in about 0.3 s with volume 6430.365633 and area 4602.169923 vs FreeCAD 6430.365627 / 4602.169922; all three are pinned by `crates/kern-script/tests/tangent_and_pole_faces.rs`. | Wrong: cut bbox includes removed tool `cone_03/04/05`, `sphere_04`, `na_01`, `na_06`; oblique hole `na_04` also volume/area high and bbox too tall; split-solid count `na_06` and `im4_06` report 1 solid instead of 2; `na_06` also has a wrong bbox and its STEP readback is 2.06e-6 relative low. Refused: rounded-profile plane boundary `enc_05`, `lid_01/02/03`, `rr_07`; tangent/touching tools `touch_01..07`, `tan_03/05`; torus trims `torus_02/04/05`, `rv_10`; cone trim `na_08`; tangencies `imp_06`, `im4_08/09`. Historical hangs (round 4 at commit `f248829`): imported cuts `im4_10/11/12` >120 s (`im4_12` now builds, `im4_11` builds in 1.565 s, `im4_10` is a clean `NOT_IMPLEMENTED` refusal in 0.705 s); gear+key cut `gear_08/09` >120 s. Historical slow numbers are resolved on this tree: `cone_01` 0.044 s, `cone_02` 0.027 s, `vp_08` 0.318 s, `im4_07` 0.151 s (`evidence/perf/pattern_profile.md`). Remaining slow case measured: `y_chain_guide` 4.56 s vs FreeCAD 0.68 s (chained boolean stages). |
| `fuse` | partly | Cookbook 15 of 42 recipes (`l_bracket.json`, `knob.json`, `gusseted_bracket.json`, ...); round 3 `dshape_03`, `rr_08/09/10/15` OK; round 4 `ch_10` OK; oracle `union_overlap`, `union_two_spheres`, `union_touching`. | Refused: `enc_06`, `enc_07` plane boundary on a rounded-profile prism (`evidence/round3/min/enc_06.json`); round 3 `lid_01..03` fail earlier at `lip` cut. Hang: `gear_10/11` gear + hub fuse exceeds 120 s. `pp_07` (a polar pattern of four rotated box bosses fused into a cylinder) now builds as an exact prism over the moved base corners and matches FreeCAD (volume 13156.819609, area 4123.277968, 23 faces; `evidence/round4/compare.json`). |
| `common` | works | Oracle `common_sphere_corner`, `torus_half` (both pass in the 30/30 run); bench parts `../bench/recipes/h13_mug_torus_handle.json`, `h14_grip_knob_dbore.json`, `m19_dome_cap.json` pass in the 50/50 run; `crates/kern-topo/tests/boolean.rs` and `docs/for-ai.md` example. | Round 3 and round 4 have no recipe that uses `common`, so there is no round 3/4 evidence for it either way. |
| `fillet` | partly | Round 3 `fil_08` OK; round 4 9 OK in `fillet_cyl_cone_revolve` (`fc_01..06`, `fc_08..10`), plus `ex_03`; cookbook `docs/cookbook/knob.json`; 16 bench parts use `fillet` (e.g. `h04..h07`, `h14`) and all pass; oracle `fillet_edge`, `fillet_exact_width`, `plate_holes_fillet`; circular-rim blends at 1e4 mm 20/20 OK (`evidence/tiny_features/far_compare.md`); round 8 `new_brk_fillet_hole_beside` (a hole trims the fillet strip exactly) and `r_magnet_hub` (rim fillet selected at the cylinder seam point) build (`evidence/round8_extras/`, `crates/kern-script/tests/round8_regressions.rs`). Variable-radius fillet (`radius` plus `radius2`) builds for one straight edge between planar faces with square ends as an exact rational B-spline blend (`evidence/variable_fillet/NOTES.md`; 8 tests in `crates/kern-topo/tests/variable_fillet.rs`); closed inner partial rims, open smooth tangent runs ending at square corners, and tangent chains build in one pass (`evidence/blends/REFUSALS.md`), as do circular blends on boolean-trimmed periodic cone/sphere/torus rims and non-coaxial sphere caps (`evidence/blend_fuzz/NOTES.md`: 400-case fuzz 96 OK / 162 REFUSED / 141 BOTH_REFUSED / 1 KERN_ONLY / 0 WRONG). | Refused: second fillet meeting a rounding cylinder from an earlier call, `fil_01..07` (`evidence/round3/findings.md`, section 5); selector miss on a cone base rim after a centre hole, `fc_07` (`SELECTOR_NO_MATCH` at 0.016 mm, `evidence/round4/min/fc_07.json`). `docs/limits.md` lists variable-radius fillet on several edges, a corner, a slanted end or a curved side, two radii meeting at a corner, blend on an edge split by a boolean, acute/oblique corners, curved-face pairs and partial circular arcs cut by non-meridian faces as named refusals; shell after a rim fillet is refused (see `shell`). An oversized circular-rim fillet whose offset profiles meet only on the axis (r >= R on a cylinder end rim) is refused by name (`oversized_rim_blend.rs`). |
| `chamfer` | partly | Round 4 9 OK in `chamfer_cut_edges` (`ch_01..04`, `ch_06..10`) covering hole rims, counterbores, pockets and cut edges; tiny-feature 0.1 mm chamfers 20/20 OK near the origin and 20/20 OK at 1e4 mm (`evidence/tiny_features/`); bench 50/50 includes 7 chamfer parts (`e10_chamfered_bar`, `h04_plate_holes_chamfer_fillet`, `h05_bearing_block_full`, `h11_shaft_keyway_crosshole`, `m13_shaft_chamfered`, `m14_spacer_chamfered`, `m20_tapered_pin`); `examples/parts/chamfered_plate/chamfered_plate.json`; `crates/kern-script/tests/selectors.rs` covers two-distance, angle and face-reference chamfers; asymmetric two-distance and distance-angle chamfers 24/24 OK against FreeCAD (box, oblique prism, convex cylinder rims, concave hole rims, both reference orientations; worst relative volume `2.28e-16`, area `2.43e-16`) in `evidence/chamfer_asymmetric/NOTES.md`. | Refused: `ch_05` chamfering the slot's top edge (`evidence/round4/min/ch_05.json`; the face at the end of the slot side edge is the rounding cylinder of the slot end). `docs/limits.md` says a chamfer on a straight plane/cylinder edge is refused (its flat would need a plane tangent to the cylinder's trim). A two-distance or angle chamfer along a tangent chain uses one common reference face and is supported (`evidence/blends/REFUSALS.md`). **Fixed (round 26):** a chamfer distance `d` at or above a circular rim's radius `R` (the trim reaches or passes the rim axis) is refused by name (`NOT_IMPLEMENTED`: chamfer flat has zero width or reaches the edge's axis) instead of building a funnel; R 6 d 6/7/8/9 and `w22_blend_stepped_shaft_fillet_chamfer / chamfer_d=8` are refused, d = 5 builds 790.634151 mm3 / 460.235390 mm2 matching FreeCAD 1.1.4, and a hole rim may still exceed the hole radius (`crates/kern-script/tests/oversized_rim_blend.rs`; analysis `evidence/round26/NOTES.md`). |
| `shell` | partly | Round 3 `enc_01..04` shell OK (`evidence/round3/min/` and `compare.json`); cookbook `docs/cookbook/enclosure_box.json`, `small_parts_tray.json`; examples `examples/enclosure/enclosure.json`, `examples/parts/cup/cup.json`; bench 50/50 includes 5 shell parts (`h01_esp32_case`, `h02_arduino_case_rounded`, `h13_mug_torus_handle`, `h15_pcb_sleeve`, `m03_enclosure_shell_port`); shell offset probe 23/23 OK against FreeCAD (12 boxes with every opening subset, 11 cylinders including both ends open; worst relative volume `1.244e-14`, area `1.407e-15`; `evidence/shell_offset/NOTES.md`); cylinder or cone shells accept either or both ends open (`crates/kern-script/tests/shell_cylinder_both_open.rs`). | Refused: shell after a 4 mm rim fillet (`docs/COOKBOOK.md`, Refusal 3; `docs/limits.md` says OCCT 7.8.1 also returns an invalid inward shell for that open rounded-rim case; OCCT does build a valid inward shell when the open face is opposite the rounded rim and kern still refuses it); shell of a solid with a void; prism shells with slots, blind holes or more than one counterbore step; walls thicker than half a local feature; offsetting a trimmed free-form face (`docs/limits.md`, "Features"). Round 3 `enc_05/06/07` built their `shell` step (`tray`) and then failed in later `cut`/`fuse` on the rounded-profile prism. |
| `import` | partly | Round 3 `imp_02` (import + box cut), `imp_03` (import + slot), `imp_05` (import + cylinder cut) OK; round 4 reading/measuring `im4_01..04` OK, `im4_05` (import + box cut) OK, and on the current tree `im4_12` (cut of imported `wrist_shelf.step`) builds one valid solid in about 0.3 s matching FreeCAD's volume, area and bbox (`crates/kern-script/tests/tangent_and_pole_faces.rs`); `docs/for-ai.md` `import` example built by `for_ai_docs.rs`; 120-part FreeCAD STEP import audit **120 OK / 0 WRONG / 0 REFUSED / 0 CRASH** (local 63.6 s; `evidence/step_import/NOTES.md`); round trip of all 278 release-gate recipes **275 OK / 3 expected refusals / 0 FAIL / 0 HANG** (worst FreeCAD error `8.07e-7`, worst kern STEP readback `2.45e-10`; `evidence/step_roundtrip/`); 9 edge-case tests in `crates/kern-step/tests/step_edge_cases.rs` (mm/metre/inch, multi-solid, assemblies with transforms, colours/names, AP203/AP214/AP242, long lines, scientific numbers, CRLF, `DATA;` in header strings). Faces read: planes, cylinders, cones, spheres, tori, extrusion/revolution surfaces and B-spline surfaces (rational included); `docs/limits.md` "STEP reading" states the reader contract and validation tolerance. | Wrong: `im4_06` cut of imported ring reports 1 solid instead of 2 (`evidence/round4/min/im4_06.json`). Refused: `imp_06` torus/cylinder tangency, `im4_08` torus/cylinder tangency, `im4_09` plane/torus tangency; winding loops on cylinder or torus charts still return `UnsupportedSolid` (double-cone winding loop at the apex is integrated); unsupported surface or entity types are `NOT_IMPLEMENTED` with the entity named. Historical hang (round 4 at commit `f248829`): cuts on imported STEP `im4_10/11/12` exceeded 120 s (FreeCAD 1.6-2.0 s); on this tree `im4_07` is 0.151 s, `im4_11` 1.565 s, `im4_12` 0.356 s and `im4_10` refuses cleanly in 0.705 s (`evidence/perf/pattern_profile.md`). Old slow notes: `im4_07` was 56.773 s vs 0.483 s, `imp_01` 1.657 vs 0.436 s, `imp_04` 1.387 vs 0.431 s. |
| `draft` | works | Two suites against FreeCAD 1.1.4: 50-case `evidence/draft/` (seed 20261228: 18 boxes, 14 straight convex/concave prisms, 18 plain cylinders) **50 OK, 0 WRONG** (worst rel vol 2.2e-15, area 1.2e-15), and 41-case `evidence/draft/round2/` (seed 20261229: 17 revolve side-wall cases on tubes/stepped tubes/stepped shafts/four-wall profiles, 12 planar loft side-wall cases, 12 tapered extrusions with circular/polygonal holes) **0 WRONG**; drafted face makes the final angle to `pull` (OCCT `FindRotation` rule, regression `r4_0608`); `crates/kern-script/tests/draft.rs` pins FreeCAD volumes/areas for boxes, prisms with square and round holes, coaxial tube/stepped revolved profiles, a cone, and planar loft walls; `docs/for-ai.md` example built by `for_ai_docs.rs`. | Refused `NOT_IMPLEMENTED`: trimmed/partial-turn/non-coaxial curved faces, faces whose wires mix lines and arcs, split coplanar loft bands, planar solids with curved edges, cylinder caps, multi-solid or voided bases, spheres/tori/B-spline faces. Refused `BAD_INPUT`: selected face parallel to the neutral plane, pull parallel to the face or neutral plane, angle >= 90, collapse/fold, empty faces, zero vectors. No tapered-extrude field on `prism`/`cylinder`, no 2D wire offset and no text-free engraving op (`docs/limits.md`, `evidence/draft/NOTES.md`). |
Count: **16 works, 11 partly, 0 refused** among the 27 building operations.
One more parser entry is refused by name.

## Named refusals (not building operations)

| Op | Status | Evidence |
| --- | --- | --- |
| `knurl` | refused | `NOT_IMPLEMENTED`: true diamond knurl needs a swept pattern; suggests a polar pattern of V-grooves. Recipe and exact reply in `docs/COOKBOOK.md`, Refusal 1; `crates/kern-script/src/recipe.rs` (`OpKind::Knurl`). |

Round 4 also checked two operation names that were then missing features
rather than building operations: `loft` (`ub_01`) and `sweep` (`ub_02`), both
`NOT_IMPLEMENTED` with remedies at the time, in `evidence/round4/findings.md`
section 10 and `evidence/round4/min/ub_01.json`, `ub_02.json`. Both are now
building operations and match FreeCAD's reference numbers (see their rows).

## Cookbook known refusals

The three refusals recorded in `docs/COOKBOOK.md` (its "Known refusals"
section) are all `NOT_IMPLEMENTED` with exit code 1 and an exact reply JSON:

1. `knurl` on the knob cap.
2. `polar` pattern rotating a `gear` tool (needs a frame for tooth phase;
   pattern a cylinder or prism, or write separate gear ops).
3. `shell` after a 4 mm rim `fillet` on the enclosure box (rounded rim is not a
   prism with two planar ends).

## Accuracy and speed evidence behind these rows

- **Accuracy on the 42 cookbook parts** - `docs/COOKBOOK.md`: 39 have
  closed-form hand formulas (the original 30 minus the three clips/grommet,
  the six polygon loft/sweep parts, the three curved parts tapered post,
  hollow elbow pipe, bent round handle, and the three thread parts checked
  against the exact axial-groove integrals); the other three (pipe clip, cable
  clip, desk cable grommet) have the FreeCAD rebuild only; the independent
  FreeCAD 1.1 rebuild of 33 parts (the original 30
  plus the three curved parts, rebuilt with `ThruSections` and `makePipeShell`
  with right-corner transition) agrees with 32 to 0.00000%, `shaft_coupler`
  +0.0836 mm3 (+0.00160%), inside its +/-0.5% rule. All rebuilt parts are valid
  single solids in both kernels, and the tester cases `ub_01`/`ub_02`, circle
  lofts, mitred elbows and torus arcs agree with FreeCAD to the printed digits.
- **Boolean fuzz (1000 random cases)** - `evidence/fuzz/seed1/` and
  `evidence/fuzz/seed2/` (500 cases each, 985 FreeCAD and 15 Monte-Carlo
  references): final seed1 332 OK / 168 REFUSED (`NOT_IMPLEMENTED` 79,
  `EMPTY_RESULT` 89) and seed2 322 OK / 178 REFUSED (`NOT_IMPLEMENTED` 80,
  `EMPTY_RESULT` 98), with **0 WRONG, 0 INVALID_RESULT, 0 HANG, 0 CRASH** on
  both. Fixes cover coincident box planes, cone/torus same-surface dedup,
  torus-sphere tangency, pinches and tangent parallel cylinder/box cases,
  `FaceDomain::Complement` seam side sign, and empty intermediate booleans as
  the empty set; all remaining EMPTY_RESULT cases match zero-volume references
  and every accepted FreeCAD mismatch above 1e-5 is listed in each
  `report.md` (tolerance 5e-4 for OCC curved-curved references; exact analytic
  audit for `s2_0303` in `PROGRESS.md`).
- **Transformed, tiny and far-origin suites** - `evidence/multiaxis40/`,
  `evidence/multiaxis_rigid/`, `evidence/tiny_features/` and
  `evidence/far_origin/`: 40/40, 40/40, 20/20 and 40/40 OK at relative
  tolerance `1e-6`, plus STEP readback validity 20/20 tiny and 40/40 far.
  Worst relative errors: far-origin multiaxis volume 6.88e-7
  (`m06_plate_tilted_nozzle`), area 9.28e-7 (`m30_bracket_two_tilted_bosses`);
  tiny-feature volume 3.52e-7, area 2.88e-7, inertia 4.02e-7 on
  `t18_tiny_nozzle_ring`. At 1e4 mm the tiny suite is 20/20 OK with the same
  worst errors. One residual rotation limit remains: a box tilted by
  1.7e-12 rad (`89.9999999999` deg) is refused; 90, 180, 270, -90 and
  `89.999999999` deg boxes are exact.
- **Round 3 and round 4 totals** - `evidence/round3/compare.md` and
  `evidence/round4/compare.md` (on `worker6`): round 3 had 8 of 42 OK recipes
  faster than FreeCAD, median kern/FreeCAD time ratio 1.48x on OK recipes,
  max ratio 2.83x; round 4 had 26 of 58 OK recipes faster, median ratio 1.25x,
  max 2.91x. In both rounds kern time is `measure` wall time including process
  start and export, while FreeCAD time is its internal build time, so the
  comparison is approximate and machine-dependent.
- **Performance fixes recorded in this repo** -
  `evidence/perf/validate_material_side.md`: the material-side validity probe
  was quadratic in faces (a 40-tooth gear, 2724 faces, spent 4.68 s in
  validation). After worker 1's per-face boxes and per-shell BVH, gear40
  measured 4.14 / 8.07 / 1.89 s against 30.28 / 50.92 / 8.86 s before, and
  gear8 0.389 s against 0.922 s, with identical output on 150/150 recipes.
  The same file records the earlier removal of per-edge full validation and
  second integration: `x_motor_mount` CPU seconds 31.23/33.27 -> 10.14/10.20
  for `measure` and 37.69/36.67 -> 14.91/14.45 for `inspect`. These were
  measured on a shared, loaded machine; absolute seconds are not portable.
- **Current known slow spots** - imported STEP cuts (`im4_07` 117x, `im4_10..12`
  hang), 32-60 hole parts (`mh_02/03/04/08` 11.1-37.2 s vs 3.0-12.0 s),
  polar hole patterns (1.7-4.0 s vs 0.40-1.10 s), and a few large boolean
  cases (`cone_02` 11.825 vs 0.258 s, `rv_05` 6.096 vs 0.729 s, `vp_08`
  6.013 vs 0.601 s), all in the round 3/4 evidence above. The 50-part bench
  on this tree (label `w1_fuzz_fixes`) finished 50/50 PASS with 0 WRONG and
  0 CRASH, per-part times 0.02-1.40 s
  (`../bench/results/run-20261220-135929.md`;
  slowest `h06_clevis_filleted` 1.40 s, then `h14_grip_knob_dbore` 1.05 s,
  `h13_mug_torus_handle` 0.54 s).
- **Current known slow spots** - the old round 3/4 slow lists for hole plates
  (`mh_02/03/04/08`), polar/linear hole patterns (`pp_*`, `lp_*`), imported
  cuts (`im4_07/11/12`) and cone/revolve cuts (`cone_01/02`, `rv_05`, `vp_08`)
  were rechecked on this tree: all are 0.03-1.57 s and hole plates are
  0.96-1.27x fresh FreeCAD build time (`evidence/perf/pattern_profile.md`;
  `im4_10` is now a clean `NOT_IMPLEMENTED` refusal, not a hang). The main
  remaining slow recipe measured from round 5 is `y_chain_guide` at 4.56 s
  vs FreeCAD 0.68 s (6.75x), caused by chained boolean stages rather than
  hole patterns; `wrist_wrist_carriage` is 3.27 vs 2.08 s (1.58x). The 50-part
  bench on this tree (after merging main `4c1b20c`) finished 50/50 PASS with
  per-part times 0.02-2.74 s (`../bench/results/run-20261219-092224.md`;
  slowest `h14_grip_knob_dbore` 2.74 s, then `h06_clevis_filleted` 1.75 s,
  `h07_gusset_fillet` 1.40 s).
