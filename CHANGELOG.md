# Changelog

Paths under `evidence/` name development records that are not part of this repository.

## 0.1.1 - 2026-12-23 (fixes from testing the 0.1.0 zip)

- **Render threads and gears:** `kern render` and MCP `render` no longer refuse
  threaded parts (bolts, nuts, threaded rods) or plain gears with a volume
  self-check mismatch. B-spline patches and sloped trimmed charts are sampled
  finely enough to draw them; the volume self-check is unchanged, neither
  disabled nor loosened.
- **Fillets and chamfers on split seams:** a circular fillet or chamfer on a
  rim whose seam was split by an earlier boolean (for example a boss fillet at
  the +X seam side) is accepted instead of being falsely refused. Planar rims
  with holes and genuinely impossible blends are still refused.
- **Rounded sweep arcs:** a round `sweep` through an `arc_through` point given
  to a few decimals is snapped to the exact arc tangent to its neighbouring
  run, so rounded tangent elbows (and prisms/revolves with rounded arc points)
  build the exact shape; an arc that is genuinely not tangent is still
  refused with a named `NOT_IMPLEMENTED` message that says so.
- **Thread turn limit:** a `thread` asking for more than 500 turns (length
  divided by pitch) is refused with `BAD_INPUT`, naming the turns asked and
  the 500-turn limit, instead of running for minutes.
- **Several separate solids are reported:** `kern validate` still accepts a
  valid result with more than one separate solid and exits 0 (print-in-place
  parts are intentional), but now prints a `warning:` naming the number of
  separate solids (and `warnings` in `--json`). The same `warnings` list is
  added to the run, inspect, check, export and import replies, including the
  MCP tools, only when the result has more than one solid.
- The version number in `Cargo.toml` remains 0.1.0 for this fixes-only tree.

## 0.1.0 - 2026-12-22 (final)

kern is a CAD kernel in Rust for parts written as JSON recipes, built to be
driven by an AI assistant. It builds exact B-rep solids, measures them exactly,
checks design rules and writes STEP, STL, 3MF, PNG, DXF and SVG. OCCT (through FreeCAD 1.1)
is the judge in the test suite, never a runtime dependency: building and using
kern needs only Rust 1.85+.

This file records what the 0.1.0 build can do and what it honestly refuses.
The full, file-by-file limit list is in [`docs/limits.md`](docs/limits.md).
The licence is unchanged from the source tree: GNU LGPL 2.1 with the OCCT
exception (see `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`); choosing
or publishing a release is the owner's decision.

### Works

- **Recipes and build:** 27 building operations - `box`, `cylinder`, `sphere`,
  `cone`, `torus`, `prism`, `revolve`, `loft`, `sweep`, `gear`, `hole`, `slot`,
  `linear`, `polar`, `mirror`, `translate`, `rotate`, `scale`, `thread`, `cut`,
  `fuse`, `common`, `fillet`, `chamfer`, `shell`, `draft` and `import` - plus `knurl`
  as the one named refusal with a practical alternative. Numbers may use a
  `params` table and expressions; a misspelled or extra field is refused by
  name with its op and line, never ignored. A recipe with no `line` omits the
  `line` key from errors instead of printing `line: 0`.
- **Exact geometry:** planes, cylinders, cones, spheres and tori stay exact;
  they are never silently turned into splines or triangles. Every result is
  validated as a valid closed solid (or solids) before it is returned.
- **Booleans and features:** `cut`, `fuse`, `common`; through, blind,
  counterbored and countersunk holes; slots; linear, polar and mirror patterns
  of primitives, including rotated or reflected box tools expanded into exact
  prisms; fillets and chamfers on edges and tangent chains, including exact
  torus/cone blends on circular rims, corner patches where blends meet, closed
  inner partial rims (slots, holes and rounded outlines in one pass), circular
  seam blends on a spherical or conical face trimmed by earlier pattern holes,
  circular blends on boolean-trimmed cone/sphere/torus faces and tilted
  (non-coaxial) sphere caps, asymmetric chamfers with two distances or a
  distance and an angle from a reference face, and variable-radius fillets on
  one straight edge between planar faces with square ends (exact rational
  B-spline blend); shells of boxes (1-5 sides open), cylinders and cones
  (either or both ends open), revolved profiles, filleted rounded-corner
  boxes and prisms (including `arc_through` rounded corners and round
  through-holes with counterbores). A fillet beside a
  through hole trims the blend exactly, a cylinder rim selector at a seam
  quarter point resolves to the real rim edge, sphere pole patches survive
  later booleans, and rigid/mirror/scale transforms keep chamfered solids
  valid.
- **Threads:** `thread` cuts a real helical ISO 60-degree V or square groove
  into a plain cylinder (external) or the bore of a coaxial tube (internal),
  over the whole height or a partial `length`, right- or left-handed. The
  groove ends squarely at the end planes; helical flanks are B-spline faces,
  so a later boolean builds when the other bodies stay clear of the grooves or
  cover an end of the thread completely (bolt heads, flanges, bores, nuts);
  cuts across the threads and blends over them are refused by name.
- **Lofts, sweeps, revolves and gears:** general ruled and smooth lofts through
  polygon sections, full-circle sections or mixed sequences (shifted/scaled
  circles, circle-to-polygon, circle-rectangle-circle, twisted sections);
  straight, oblique, mitred, multi-arc tangent, S-bend, closed-loop and
  full-circle-revolve round sweeps (solid or concentric hollow tubes), closed
  planar polygon rings, and twisted straight polygon sweeps with ruled
  bilinear sides; full and partial revolves with lines, circles and arcs in
  the profile when the resulting surfaces stay in the supported set;
  full-depth involute spur gears with a bore: each straight flank chain is one
  ruled degree-(1, 1) B-spline face with exact mass (84 faces for a 20-tooth
  gear instead of 8,084; 2.91 MB STEP instead of 13.8 MB), gear-plus-hub
  booleans and rotated/translated gears keep exact volume/area and round-trip
  through STEP (`evidence/worker2_round33/NOTES.md`).
- **Measurement and checks:** exact volume, area, centre of mass, inertia and
  bounding box (`min`, `max`, `size`); checks for valid solid, volume, size,
  solid count, holes (diameter, position, count), face distance, minimum wall
  thickness (conservative sampled inward-normal ray check with exact
  wire-curve samples; a true zero-width seam reports 0.000 mm), and solid
  overlap/draft rules refused as bad input.
- **Formats:** STEP AP214 write and read (closed solids, including internal
  voids); the reader accepts AP203/AP214/AP242 headers, SI-prefixed metre units
  and conversion-based units (up to four levels: inch, foot, mile, mil,
  micro-inch and others), multi-solid files, single- and multi-level
  assemblies with shared parts and `MAPPED_ITEM` placements, and baked
  negative-scale or mirrored solids, ignores colours, presentation entities
  and product names, and reads planes, cylinders, cones, spheres, tori,
  extrusion/revolution surfaces and B-spline surfaces (rational and periodic
  trimmed faces included) with line, circle, ellipse, hyperbola, parabola or
  B-spline trim curves. An imported shape's edge/wire gap allowance is
  `max(1e-7 * (1 + diagonal), 4 * uncertainty_mm)` from the file's largest
  declared `UNCERTAINTY_MEASURE_WITH_UNIT`; kernel-built shapes keep the strict
  tolerance. STL at a chosen deflection is ASCII up to 50,000 triangles and
  binary above, so large meshes stay compact (`--ascii` / `--binary` on
  `kern mesh` and `kern build --stl` force one; MCP `export` takes an optional
  `encoding`); both encodings carry the same checked, closed, manifold,
  outward triangles. Default deflection is 0.05 mm at printer scale (10 mm to
  1000 mm bounding diagonal, scaled with the diagonal below 10 mm or above
  1000 mm); coincident vertices are welded by exact coordinates so 1e-6 mm
  plates mesh, and the 0.1% volume guard stops early with a named error when
  refining cannot close a non-chord gap. A minimal millimetre 3MF package (CLI
  `kern mesh --out part.3mf`, `--format 3mf` or MCP `export` to `.3mf`: one
  object, one build item, deterministic stored ZIP) writes any mesh, gears
  included. A four-view PNG preview from the built-in software rasteriser, and DXF R12 /
  SVG 2D drawings (planar face outline, axis-aligned section or orthographic
  view with exact edges, silhouette curves and optional hidden curves) from a
  recipe or an imported STEP.
- **Interfaces:** `kern` command line with `build`, `run`, `measure`,
  `inspect`, `check`, `mesh`, `read`, `render`, `drawing`, `ops`, `validate`,
  `batch`, `help`, `--version` (`kern 0.1.0`) and `--json`; `kern-mcp` stdio
  MCP server with nine tools (`run_model`, `inspect`, `measure`, `check`,
  `render`, `export`, `import_step`, `drawing`, `help`). The two front ends
  share the answer builders in `kern-script` (`answers.rs`, `checks.rs`,
  `drawing.rs`) and a 30-recipe parity test compares their JSON, bytes, errors
  and exit codes. Recipes and STEP files may start with a UTF-8 byte-order
  mark; `kern batch` measures each recipe in its own worker process with an
  optional `--timeout SECONDS` (crashed or timed-out recipes become one JSON
  line and the rest continue). Errors are one JSON line with an error code,
  op, line when given, and a message naming the limit and a remedy.
- **Examples and docs:** 5 worked examples, 33 printable parts with rules,
  render, STEP and STL, 10 curated v0.1 recipes with expected volumes in
  `examples/v0.1/`, 42 cookbook parts (39 with hand formulas, 33 with an
  independent FreeCAD 1.1 rebuild), the language reference, tutorial, CLI
  guide, checks reference, thread notes and MCP guide.

### Checked on the final v0.1.0 tree

Fresh on the final `worker1` release build at kernel commit `65b79022` (built
with remapped `RUSTFLAGS`; `kern.exe` sha256
`3118059a7f3ed876ff79fe973b644bed646003dcb0835ebeb129626bbb874ab1`,
7,989,248 B; `kern-mcp.exe` sha256
`9494f91acbd6813f6830cf1cfeb8f9a03a724b6ad64b749e5cb2cc1320c4316d`,
7,721,984 B; `kern --version` `kern 0.1.0`), one heavy job at a time, `-j 2`,
`RUST_TEST_THREADS=2`; logs and JSON in `evidence/release/v0_1_0/`:

- Workspace tests: **1296 passed, 0 failed, 0 ignored** across 193 result lines
  (`RUST_TEST_THREADS=2 cargo test --workspace --release -j 2 --no-fail-fast`);
  `cargo fmt --all -- --check` and `cargo clippy --workspace --release
  --all-targets -j 2 -- -D warnings` both exit 0.
- Judge: oracle 30 passed, 0 failed (OCCT 7.8.1 through FreeCAD 1.1.4);
  oracle selftest passed (27 correct answers accepted, 4 mistakes caught).
- 50-part benchmark: 50 of 50 PASS, 0 WRONG, 0 CRASH, 0 TOO_SLOW (3.05 s
  total, median 0.04 s, max 0.31 s `h14_grip_knob_dbore`). Hard-case bench2:
  98 PASS, 2 REFUSED, 0 WRONG, 0 CRASH, 0 TOO_SLOW (7.05 s total, median
  0.04 s, max 0.59 s `xh03_feed_scoop`); the two refusals are the named
  `NOT_IMPLEMENTED` torus/radial-cylinder cases `xh12_spoked_handwheel` and
  `xh13_gimbal_ring` (see "Known limits (honest summary)";
  `evidence/v0.1_scorecard/results/bench2_latest.json`).
- 12-part hobbyist end-to-end test written from the public docs (recorded
  earlier): 12 of 12 OK against hand formulas and FreeCAD 1.1
  (`evidence/e2e/NOTES.md`).
- Release gate: **PASS in 26.0 s (285 recipes: 282 OK, 3 expected refusals,
  0 WRONG, 0 HANG; repros 7 OK in 8.62 s)** on the final tree; separate
  `--suite repros` PASS in 8.8 s (7 OK). The three allow-listed refusals are
  `round8:new_brk_fillet_exact_max`, `round8:new_brk_fillet_too_big` and
  `round9:r9_thread_insert_boss`. Invariance gate PASS (900 OK, 0 DIFFERS,
  0 REFUSED-new, 0 HANG, active 92.5 s). Docs check exit 0: 138 rows, 129 PASS,
  8 NOT RUN, 1 NOTE, 0 FAIL (`evidence/round9/docs_check.md`).
- Museum: `--check` on the old 4,762-recipe baseline found 120 refused ->
  built, 0 built -> refused, 5 volume and 6 area changes (all tiny or closer
  to FreeCAD), 839 still-refused wording/code changes, 38 time flags (13 clear
  on 3-run median; 25 stay above after 5 runs, all under 0.7 s) and 11,502 new
  recipes; every difference explained, no regression
  (`evidence/finish/MUSEUM.md`). `tools/museum_baseline.json` regenerated by
  `python tools/museum.py`: 16,264 recipes (13,216 built, 3,048 refused; 332
  duplicate files) in 1,380.8 s, sha256
  `c79228d4cb6769a880a020297cbc3876bd223ff2f70abb7e6f6a5be95fa85a4e`,
  5,596,527 B. Against the regenerated baseline, three full `--check` runs
  each reported only `time_changed` wall-time flags (117, 100, 152 of 16,264;
  zero recipe-set, status, refusal, volume or area differences), and all 369
  flagged recipes were within `2 x baseline + 50 ms` on a 3-run serial retime
  (totals 1362.0 / 1344.0 / 1394.6 s vs baseline 1380.8 s). A literal
  `PASS ... 0 problem(s)` was not reached because of shared-laptop launch
  jitter; the check was not weakened (`evidence/finish/MUSEUM.md`,
  `evidence/release/v0_1_0/museum_check_final_run{1,2,3}.{json,log}`).
- Release package: `tools/release_package.py --skip-build --jobs 2` builds
  `dist/kern-v0.1.0-windows-x64.zip` (git ignored) and verifies it from a fresh
  unzipped temporary folder: **PASS**, 305 entries under `kern-0.1.0/`,
  `kern --version` `kern 0.1.0`, MCP initialize 0.1.0 with 9 tools, **11/11
  README quick-start commands**, **48/48 examples**, and the five-recipe
  `tools/release_smoke.py` spot check **5/5 PASS**
  (`evidence/release/v0_1_0/release_smoke.log`). Exact byte size and SHA-256
  are in `evidence/release/v0_1_0/release_package.json`.
- Mesh formats (40 curved/threaded/geared recipes; recorded earlier): strict binary STL and 3MF
  package/XML structure checks **40/40**, STL-vs-3MF agreement worst volume
  1.7e-8, FreeCAD 1.1 mesh reader **40/40 OK** (worst volume relative error
  9.27e-4, bbox 4.4e-7 mm); totals 379,478 triangles, 18.98 MB binary STL,
  33.41 MB 3MF. The item-2 1.0-degree sliver audit passes 39/40:
  `gear_pair_disjoint` has 21 triangles with a corner below 1.0 degree
  (minimum 0.656 degree) after the merged ruled gear flanks; its STL and 3MF
  are still valid, watertight 2-component meshes that FreeCAD reads cleanly
  (`evidence/mesh_quality/formats_40*.json`, `NOTES.md`).
- Round 14 adversarial limit prompts (40 recipes: 0.4 mm walls, half-wall
  fillets, holes 0.1 mm from an edge, 250-hole patterns, 0.05 mm features on
  200 mm parts, 1e5 mm origin offsets, 0.01 mm plates, sphere/cone/torus cuts,
  6+ tool nested booleans, revolve arcs, curved sweeps, stacked rings): 36 OK
  matching independent hand formulas (max volume relative error 2.4e-13),
  4 clean refusals, 0 WRONG, 0 SLOW, 0 HANG, 0 CRASH; all 36 OK matched
  FreeCAD 1.1.4 (max volume difference 2.2e-13).
- Pattern speed and random blends: 50/100/200-hole linear plate and polar
  cylinder/flange patterns measure 0.12-0.44 s after general mass, boolean-loop
  and validation fixes (200 holes were about 1.3-1.4 s before); 358 baseline
  cases stayed byte-identical (`evidence/round14_w5/`). A 30-recipe random
  pattern plus fillet/chamfer round gave 29 OK and 1 clean `NOT_IMPLEMENTED`
  refusal (non-circular cylinder/sphere seam edge in `all_edges`), with
  independent closed-form and commuted-order checks all clean
  (`evidence/round15_w5/`).
- AI usability rounds 10-16: the 25-prompt round 10 had one silent wrong fuse
  (fixed by the kernel/boolean work and now covered by tests and docs), rounds
  11-14 fixed the error-message and doc gaps found, round 15 refined the
  curated v0.1 examples and packaging checks, and round 16 authored 30
  hobbyist recipes before building them: 30/30 built on the first attempt and
  30/30 matched hand formulas at 0.0000% volume/bbox error, with all 13
  mistake probes valid or actionable; see `PROGRESS.md` for the per-round
  record.
- Rounds 21-23 hobbyist and usability rounds: 20 typical 3D-printing parts
  20/20 PASS against explicit FreeCAD scripts; 40 round-21 hobbyist recipes
  40/40 PASS; 60 round-22 feature-sweep recipes were 57 PASS and 3 WRONG (no
  geometry disagreement: two kernel defects handed off with minimal repros in
  `evidence/round23/KERNEL-BUGS.md`, a twisted-sweep face that cannot be
  triangulated and a smooth-loft bbox under-report), both fixed in round 23 so
  all 60 round-22 recipes now pass the mesh/bbox audit; 60 round-23 beginner
  hobbyist recipes (enclosure, stand, cable, hinge, pulley/knob, bearing, bin,
  pegboard, planter, household) **60 PASS, 0 named refusals, 0 WRONG**, volume
  median 3.456e-16 and max 2.712e-9 relative to FreeCAD, area median 2.187e-16
  and max 1.361e-9, kern STEP re-import max 1.786e-13 volume / 1.951e-13 area,
  kern mesh audit 60/60 and FreeCAD mesh watertight 60/60
  (`evidence/round23/RESULTS.md`). A 25-case CLI AI-usability audit
  (`evidence/cli-errors/NOTES.md`) led to two text-only error-message fixes.
- Rounds 24 and the final AI-usability test: 60 round-24 chained-feature
  stress recipes (boolean -> fillet -> pattern -> shell -> mirror, holes on
  curved/angled faces, slots through fillets, text-free labels). The original
  run had **55 PASS, 4 named refusals, 1 WRONG**: the WRONG was a countersink
  whose rim leaves the entry face onto a higher neighbouring face (area
  0.613 % high, minimal repro `evidence/round24/repro_angled_edge_breakout.json`),
  two refusals were the documented curved-face counterbore limits, and two
  were downstream of a bare rounded-corner `arc_through` prism shell failing
  `INVALID_RESULT` (`evidence/round24/repro_shell_rrect.json`). Final
  AI-usability test: 15 natural-language part requests turned into recipes
  using only `docs/COOKBOOK.md` + `kern ops --json`, **15/15 PASS** against
  FreeCAD, max volume 2.53e-11 / area 6.92e-12 relative, all meshes watertight
  and STEP re-imports valid (`evidence/ai_usability/NOTES.md`); its doc gaps
  were fixed in `docs/COOKBOOK.md` and `docs/for-ai.md`. Round-24 follow-up
  fixes (`evidence/round24_fixes/NOTES.md`): when its rim leaves the entry
  face the countersink cone is extended behind the entry point to cut onto a
  neighbouring face rising above the entry plane (capped at the rim radius;
  a rim wholly on the entry face is not extended), tangent arc/line joins on
  shelled rounded `arc_through` prisms are snapped to their exact
  intersection, and the mesh normal-turn refinement is gated on real surface
  curvature so twisted straight sweeps mesh watertight. On the merged tree
  round 24 is **58 PASS, 2 named curved-face counterbore refusals (off-axis
  sphere quartic, radial cylinder bicylindric), 0 WRONG** on the fresh laptop
  rerun: volume median 1.212e-15 / max 2.967e-4 relative, area median
  4.846e-16 / max 4.441e-3 (the two maximums are reference offsets on
  `w24_angled_wedge_csk_vertical` and `w24_angled_wedge_cbore_vertical`;
  excluding them every PASS row is within 3.2e-6 volume and 1.5e-5 area),
  STEP re-import max 3.07e-8 (`evidence/round24/RESULTS.md`, `NOTES.md`,
  `evidence/round24_fixes/NOTES.md`).
- Boolean fuzz round 5 (`tools/boolean_fuzz.py --round 4 --seed 9 --count
  3000`, 3000 cases): on the fixed tree **OK 2274, REFUSED 633 (483
  NOT_IMPLEMENTED, 150 EMPTY_RESULT), SLOWER 73, WRONG 20, HANG 0** (2997
  FreeCAD references + 3 skipped refusals; no CRASH, INVALID_RESULT or
  NO_REFERENCE; max kern wall 5.46 s), against pre-fix OK 1741, REFUSED 636,
  SLOWER 600, WRONG 21, HANG 2. The torus-sphere reach bug (`s9_1026`,
  `s9_1713` WRONG) and the two 10 s timeouts (`s9_0569` now a 5.5 s named
  refusal, `s9_0772` a 3.4 s valid result) are fixed; three previously
  refused chains now build within
  tolerance (`s9_0712`, `s9_2308`, `s9_2635`); all 20 remaining WRONG are
  near-miss FreeCAD/OCC reference residuals checked independently
  (`evidence/round26/NOTES.md`, pre-fix report
  `evidence/round26/seed9_pre_fix_report.md`).
- Boolean fuzz round 6 (`tools/boolean_fuzz.py --round 4 --seed 10 --count
  3000`, 3000 cases): on the fixed tree **OK 2346, REFUSED 560 (419
  NOT_IMPLEMENTED, 141 EMPTY_RESULT), SLOWER 72, WRONG 22, HANG 0** (3000
  FreeCAD references; no CRASH, INVALID_RESULT or NO_REFERENCE; max kern wall
  2.50 s), against pre-fix OK 2308, REFUSED 577, SLOWER 95, WRONG 20, HANG 0.
  Two boolean boundary-extraction bugs were fixed: holes on periodic-u
  surfaces (cone/cylinder/sphere/torus charts) are slid by whole turns into
  their outer loop's chart window instead of being dropped, and a sphere patch
  with one pole-winding cap plus a separate ordinary region emits both instead
  of refusing; `s10_2494` WRONG -> OK and 17 previously refused cases now
  build. All 22 remaining WRONG are near-miss FreeCAD/OCC reference residuals
  checked against independent integrators (`evidence/fuzz/seed10/INDEPENDENT.md`,
  `evidence/fuzz/NOTES.md`); regression tests are in
  `crates/kern-script/tests/round6_s10_2494.rs`.
- Seed-10 refused-group follow-up: sphere patches bounded by a pole-winding
  graph loop plus latitude caps and ordinary contractible loops now split
  into chart bands/cells (ordinary loops become holes or islands in the cell
  that contains them) and measure by the exact sphere band moment; the sphere
  area antiderivative uses the absolute jacobian on its own `v` range.
  `s10_0012` (cut), `s10_0068` (fuse) and `s10_2221` (common) now build as
  one valid solid matching FreeCAD within the 1e-6 fuzz tolerance (relative
  volume 3.6e-10, 8.9e-10 and 2.0e-8; relative area <= 6.1e-9); regression
  tests are in `crates/kern-script/tests/sphere_torus_winding_loops.rs`. The
  other 19 sphere pole-loop cases still refuse honestly: 14 winding patches
  fail the monotone-graph/band conditions (13 single-loop graphs backtrack in
  `u`; one two-loop band does not pass graph preparation), one fuse patch
  has material on both sides of a boundary loop because the other sphere
  covers it, and four fail later on torus or ordinary face-boundary limits.
  Torus winding/seam loops
  (148 cases; the canonical `v` seam is fixed by pinned refusals and STEP
  seam bounds) and cone latitude-ring decomposition (28 cases) were left as
  documented refusals in this bounded pass; no guard, tolerance or reference
  was changed.
- Boolean fuzz round 7 (`tools/boolean_fuzz.py --round 4 --seed 11 --count
  3000`, 3000 cases): **OK 2298, REFUSED 613 (463 NOT_IMPLEMENTED, 150
  EMPTY_RESULT), SLOWER 70, WRONG 19, HANG 0** (2998 FreeCAD references plus 2
  skipped refusals; no CRASH, INVALID_RESULT or NO_REFERENCE; max kern wall
  5.54 s). All 19 WRONG are near-miss FreeCAD/OCC curved-boolean reference
  residuals (relative volume 4.10e-7..5.01e-4, relative area
  1.63e-7..7.44e-4); independent integrators match kern to 2.03e-8 relative or
  better on all 19 while FreeCAD is off by 4.10e-7..5.01e-4
  (`evidence/fuzz/seed11/INDEPENDENT.md`, `evidence/fuzz/NOTES.md`). The
  refusals are the documented groups: torus winding/seam 152, far torus guard
  67, aligned curved cut-chain guard 60, oblique cone+origin cylinder guard
  30, generic no supported path 27, cone latitude rings 23, cone open chain
  16, cone tangent-open 32, tilted plane torus guard 14, open chain 10, cone
  tilted cuts/trim 14, sphere pole loops 9, oblique torus guard 5, other
  named limits 4. The 150 EMPTY_RESULT refusals all return an empty result
  matching the empty FreeCAD reference (147 common, 3 cut); the 2 skipped
  refusals are the aligned-chain guard. The 70 SLOWER cases are all valid
  results; local reruns of the slowest on the PC-built binary found no
  reproducible regression (`s11_2389` 0.28-0.79 s vs 5.54 s under fuzz-run
  load; remaining cone/cylinder chains 0.5-4 s, speed work owned by worker
  10). No new correctness, crash or hang issue was found and no kernel code
  changed for this round.
- Blend, chamfer, shell and STEP evidence added with the features above:
  - Seeded 400-case blend fuzz (`seed_20261221`): OK 96, REFUSED 162,
    BOTH_REFUSED 141, KERN_ONLY 1 (valid solid), 0 WRONG/INVALID/HANG/CRASH;
    seeded 300-case fuzz (`seed_20261222`): OK 65, REFUSED 133,
    BOTH_REFUSED 102, 0 WRONG; the 133 refusals of the 300-case seed are grouped by
    exact named message in `evidence/blends/REFUSALS.md`, and the original
    seed's 188 refusals by family in `evidence/blend_fuzz/NOTES.md`.
  - Variable-radius fillet: 8 tests in
    `crates/kern-topo/tests/variable_fillet.rs`, matching FreeCAD/OCCT
    (`evidence/variable_fillet/NOTES.md`).
  - Asymmetric chamfers: 24/24 cases OK against FreeCAD, 0 WRONG, worst
    relative volume 2.28e-16 and area 2.43e-16, 2/2 named-refusal checks
    (`evidence/chamfer_asymmetric/`).
  - Shell offset probe: 23/23 OK against FreeCAD (12 boxes, 11 cylinders
    including both-ends-open tubes), 0 REFUSED, worst relative volume
    1.244e-14 and area 1.407e-15 (`evidence/shell_offset/`).
  - STEP import audit: 120 FreeCAD 1.1 STEP parts **120 OK, 0 WRONG,
    0 REFUSED, 0 CRASH**; round trip of all 278 release-gate recipes
    **275 OK, 3 expected refusals, 0 FAIL, 0 HANG** (worst FreeCAD relative
    error 8.07e-7 volume; worst kern readback 2.45e-10 volume / 7.18e-10
    area); 9 edge-case tests in `crates/kern-step/tests/step_edge_cases.rs`
    (`evidence/step_import/`, `evidence/step_roundtrip/`).

### Known limits (honest summary)

- **Fixed before this release:** the oversized-chamfer funnel wrong result
  (chamfer distance larger than a circular cylinder rim's radius; R 6 `d = 7`
  / `8` / `9` and `w22_blend_stepped_shaft_fillet_chamfer` `chamfer_d = 8`)
  is now refused by name `NOT_IMPLEMENTED` with a working-distance hint
  (`505a31af`, verified on `a29441a1`; `evidence/round26/repros/`). It no
  longer builds a wrong solid. **10,000-feature stress parts remain over the
  10 s target:** `pockets_10000` 19.5 s, `holes_10000` 12.1 s and
  `ribs_10000` 11.75 s recorded on the merged tree (`evidence/speed4/`), with
  identical output to the pre-optimization binary.
- **Hard and hobby rounds (final tree):** hard round (`evidence/finish/
  HARD_ROUND.md`) has 45/60 base parts agreeing with FreeCAD, 2 kern-right /
  FreeCAD-off, 13 named refusals, 0 wrong; 188 variants: 144 / 6 / 38 / 0.
  Fairly likely refusals are `e01` (boss exactly tangent to the inside wall of
  a filleted shelled box then cutout), `l02`/`l06`/`l09` (square-to-round or
  smooth loft / twisted sweep fused or cut), and `t03` (threaded rod as a
  cutting tool); the full sometimes/rare lists are in `docs/limits.md`.
  Hobby round post-merge (`evidence/finish/hobby_round/post_merge_check.json`):
  59/60 build, 54 PASS, 4 REFERENCE_ARTIFACT (`kn08`, `kn09`, `thr01`,
  `thr04`), 1 FC_FAIL (`thr03`), 1 REFUSED (`swp03_twisted_post`), 0 WRONG.
- **Still refused by name in this tree:** the two bench2 hard cases
  (`xh12_spoked_handwheel`, `xh13_gimbal_ring`) are named `NOT_IMPLEMENTED`
  refusals for a radial cylinder narrower than a torus tube (on the old
  baseline they were near-miss WRONG solids at 7.4e-6 / 2.0e-6 and 3.0e-6
  relative; final bench2 run is recorded under "Checked on this release
  candidate"). **Other fixes in this tree:** the
  small-module spur-gear slowness was fixed: ruled degree-(1, 1) flank faces
  bring the 20T module-0.3 gear to about 1 s and the worst of the 48-build
  gear sweep to 2.64 s (`evidence/worker2_round33/timings.json`), on top of
  the earlier clean speed work merged from `main` (`cf3c750f`; see
  `RELEASE-NOTES.md`). The round-23/24 defects (rising-ridge countersink cut
  flat, bare `arc_through` rounded prism shell `INVALID_RESULT`, the two
  slot-fillet shells downstream, twisted straight sweep mesh refusal, and the
  smooth-loft bbox fix from worker 1's round 23) are fixed and re-checked on
  the merged release binary; see `evidence/round24_fixes/NOTES.md` and
  `evidence/round26/merged_repro_verification.json` (15 of 15 probes met). The
  round-25 exact-tangency limitation (a later cut or hole on a fused solid
  with a boss exactly tangent to a shelled box wall returned
  `NOT_IMPLEMENTED`) was fixed after round 25: the tangent line stays a
  candidate in the rebuilt base, both minimal repros build with the exact
  closed-form volume and area, and
  `crates/kern-script/tests/round25_tangent_base_rebuild.rs` covers them plus
  the 0.2 mm clear and overlapping controls. Round 26 fixed the torus-sphere
  reach test (an off-axis sphere that reaches the far side of the torus centre
  circle was treated as missing the torus, leaving unsplit patches) and torus
  ribbon hole placement (contractible holes from another operand that stay
  clear of both chart seams are trimmed in the ribbon chart; a seam-crossing
  hole keeps the existing named refusal);
  `crates/kern-script/tests/round26_torus_sphere_reach.rs` has 5 regression
  tests and `evidence/round26/NOTES.md` records the fuzz run and independent
  checks.
- **Named refusals:** `knurl` is refused with a printable alternative (a polar
  pattern of V-grooves); a true diamond knurl is not built.
- **Threads:** only a single plain cylinder (external) or one coaxial tube
  with flat ends (internal) is a supported base; booleans that cut across or
  partly fill the grooves, a threaded solid as a cutting tool, and blends over
  a thread are refused by name.
- **Shells:** a shell after a rounded box rim is refused by name (OCCT 7.8.1
  also returns an invalid inward shell for the open rounded top; it does build
  a valid inward shell when the open face is opposite the rounded rim and kern
  still refuses that); a shell of a solid with a void, and a wall thicker than
  half a local feature, are refused; general offsets of trimmed free-form faces
  are not derived. Boxes (1-5 sides), cylinders and cones (either or both ends
  open), revolved profiles, filleted rounded-corner boxes, rounded-corner
  `arc_through` prisms and drilled prisms (including round through-holes with
  counterbores) are built.
- **Fillet/chamfer:** variable-radius fillets on several edges, a corner, a
  slanted end or a curved side; two radii meeting at a shared corner; a blend
  on a curved edge split by an earlier boolean; partial circular arcs and
  traced B-spline edges; a two-distance or distance-angle chamfer along a
  tangent chain; a chamfer on a straight plane/cylinder edge; and acute or
  concave/convex corner closures are refused by name. Blending non-circular
  intersection curves (for example cylinder cuts meeting a sphere,
  `all_edges`) is refused. One straight edge between planar faces with square
  ends builds a variable-radius fillet exactly; closed inner rims and
  boolean-trimmed cone/sphere/torus rims build; see `docs/limits.md`.
- **Booleans:** cone or torus faces trimmed by anything other than latitude
  circles are refused (for example a vertical hole through a torus tube);
  skew cylinder pairs whose traced intersection does not close, tangencies and
  tracer blind spots are refused. `cut`/`fuse`/`common` may report the generic
  `NOT_IMPLEMENTED: this combination of solids or surface pairs has no
  supported construction path in this build ...` message for some unsupported
  surface pairs; where the intersector recognises the exact limit (cone
  latitude rings, torus inside/outside switch, tangent-inside cylinders,
  tangency/open-intersection pairs, outside-of-boundary-loop region) the
  message names the faces and a remedy.
- **Patterns, lofts, sweeps and revolves:** a pattern can repeat any earlier
  shape (primitive, fillet, chamfer, hole, shell, boolean, loft, sweep,
  pattern or import); a primitive is rebuilt at each placement and any other
  result is moved rigidly. A pattern cannot turn or reflect a gear tool
  (a rotated or reflected box tool builds as an exact prism). Tilted loft
  sections and arc outlines that are not a full circle are refused. Plain
  polygon profiles on curved sweep paths, non-tangent line/arc joins, holes or
  twist on closed paths, and twist on curved, oblique or off-centre profiles
  are refused. Partial-angle revolves with an arc profile in cases needing a
  free-form patch and some holes in revolved V-pulleys are refused.
- **Gears:** a flank chain is a ruled B-spline face (exact volume/area), with
  exact cylinders for tips and roots and planar caps; there is no trochoidal
  root fillet/undercut, so fewer than about 17 teeth is a geometric involute,
  not a manufacturable gear. Blends needing a non-planar intersection curve
  with a flank are refused by name.
- **STEP import:** only closed solids are read; unsupported entities and
  winding loops on cylinder or torus charts are refused by name. The
  historical slow or hanging round-4 cuts on imported STEP parts are resolved
  on this tree; tangencies and unsupported surface pairs in later booleans
  still refuse.
- **Checks and formats:** solid-overlap and draft-angle rules are refused as
  bad input; minimum wall thickness is sampled, not an exact proof. There is no
  IGES, viewer, OCAF/XCAF documents, local features or shape healing.
- **Mesh output:** triangles follow the chosen deflection (default 0.05 mm)
  with a 0.1% volume guard; a 3MF holds one body with no materials, colours or
  components; STL defaults to binary above 50,000 triangles but `--ascii` can
  still produce very large files on dense hole grids, and `kern mesh` has no
  coarse quick mode. Facet counts depend on the deflection and profile; dense
  hole grids emit hundreds of triangles per hole. Threaded solids are meshed
  in the 40-part audit, but a long threaded hub mesh can still exceed a short
  tool timeout (`evidence/v0.1_scorecard/results/open_blockers_cf3c750f.json`).
  At the default deflection the merged ruled gear flanks leave 21 sliver
  triangles below the 1-degree audit threshold on `gear_pair_disjoint`
  (minimum corner 0.656 degree); the mesh is still valid, watertight, 2-manifold
  and reads in FreeCAD (see "Checked on the final v0.1.0 tree").
- **Measurement tolerances:** the judge uses two documented per-case
  tolerances (`cross_holes_skew` area `3e-6`, `cross_holes_unequal` `5e-6`)
  because OCCT's own numbers are high; see `docs/limits.md`.
- **Speed:** release builds are fast on ordinary parts and hole-heavy patterns
  are now at FreeCAD parity or startup-dominated; a chained boolean case
  (`y_chain_guide`, 4.56 s against FreeCAD 0.68 s) and some historical
  round-3/4 cases still differ; see `evidence/perf/pattern_profile.md` and the
  round-3/4 evidence in this repository.
