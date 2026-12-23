# kern CAD: text-to-CAD MCP server for AI agents

**Made for AI, with AI.**

Ask your AI assistant for a 3D-printable part and get an exact STEP file, plus
STL, 3MF and a picture. kern is a CAD kernel written in Rust that Claude, Codex
and other AI agents drive through MCP or the command line. It is one Windows
download, with no Python or CAD program to install.

![Six of the thirty-three printable parts in examples/parts: knob, pulley, funnel, angle bracket, bearing block and panel, each built through kern-mcp and drawn by kern's own renderer](docs/parts.png)

## Why not OpenSCAD, CadQuery or build123d?

Those are mature and do far more. kern is for when you want exact solids and
STEP files (OpenSCAD does not export STEP) without setting up Python (CadQuery
and build123d need it), and answers an AI can act on: every refusal is one line
that says what is missing.

## What it is

kern is a CAD kernel in Rust for parts written as JSON recipes, built to be
driven by an AI assistant. It is an AI-driven rewrite of the part of
OpenCASCADE Technology (OCCT, the C++ kernel behind FreeCAD) that scripted
solid modelling needs: it builds exact B-rep solids, measures them exactly, and
writes STEP, STL, 3MF and PNG. What it cannot build it refuses in one line that
names the operation, the script line when the recipe gives one, and what is
missing. OCCT is the judge in the test suite, never a runtime dependency:
building and using kern needs only Rust.

The code is written by an AI from the OCCT 7.8.1 source (each ported file names
the OCCT file it came from) and checked against crate tests, golden data
recorded from OCCT, and a 42-part cookbook compared with an independent FreeCAD
1.1 rebuild. It is a working subset of OCCT, not a finished replacement: the
honest limits are below and in [`docs/limits.md`](docs/limits.md), and every
recipe operation is rated with pointers to real recipes in
[`docs/STATUS.md`](docs/STATUS.md).

**kern 0.1.1 supports Windows only.** On Linux two tests fail (one part that
builds on Windows is refused there), and this version has not been tested on
macOS. The test suite's judge needs FreeCAD 1.1; building and using kern does
not.

Paths under `evidence/` name development records that are not part of this repository.

## Quick start (Windows PowerShell)

### From the release zip (no build, no Rust needed)

Unzip `kern-v0.1.1-windows-x64.zip`, open PowerShell in the unzipped
`kern-0.1.1` folder (the one that contains `kern.exe`, `kern-mcp.exe`, `docs`
and `examples`), and run:

    .\kern.exe --version
    .\kern.exe ops
    .\kern.exe run examples\v0.1\mounting_plate.json --out mounting_plate.step
    .\kern.exe run examples\v0.1\knob.json --out knob.step
    .\kern.exe run examples\v0.1\o_ring_boss.json --out o_ring_boss.step
    .\kern.exe measure examples\v0.1\mounting_plate.json

No Rust, OCCT or Python is needed; `kern.exe` and `kern-mcp.exe` sit in the
zip root beside `docs` and `examples`. If you unzipped somewhere else, run
`cd` to that folder first: all the commands use paths relative to it. In the
zip, use `.\kern.exe` (or `./kern.exe`) wherever this file shows
`.\target\release\kern.exe` or `./target/release/kern` for a source checkout.
The zip ships `README.md`, `RELEASE-NOTES.md`, `CHANGELOG.md`, `docs/` and
`examples/`; links in them to `PROGRESS.md` or `evidence/` point to the source
repository's development record, which is not part of the zip.

### From source (clean checkout)

From a clean checkout, in PowerShell at the repository root:

    git clone https://github.com/KreziFeniksGit/kern.git kern
    cd kern
    cargo build --release
    .\target\release\kern.exe --version
    .\target\release\kern.exe ops
    .\target\release\kern.exe run examples\v0.1\mounting_plate.json --out mounting_plate.step
    .\target\release\kern.exe run examples\v0.1\knob.json --out knob.step
    .\target\release\kern.exe run examples\v0.1\o_ring_boss.json --out o_ring_boss.step

The first command prints `kern 0.1.1`; `ops` lists the 27 building operations
and 1 named refusal; the three `run` commands each write a STEP file from a
different v0.1 example (a rounded mounting plate, a filleted knob and a
revolved O-ring boss). All ten curated v0.1 recipes and their expected volumes
are in [`examples/v0.1/`](examples/v0.1/README.md); compare any of them with
`.\kern.exe measure examples\v0.1\<name>.json` in the zip or
`.\target\release\kern.exe measure examples\v0.1\<name>.json` in a source
checkout. The steps are also run by `tools/release_package.py` on the release zip.

## Install

To use the release zip, unzip it and run `kern.exe` as shown above; nothing
else is needed. To build from source, Rust 1.85 or newer is required (the
crates use edition 2024). No OCCT, no Python and no C/C++ library is needed to
build or use the kernel.

    git clone https://github.com/KreziFeniksGit/kern.git kern
    cd kern
    cargo build --release

That takes one to three minutes on an ordinary laptop and leaves two binaries in
`target/release`:

- `kern` - the command line (`kern.exe` on Windows);
- `kern-mcp` - the MCP server for Claude Code, Claude Desktop, opencode and
  any other MCP client (`kern-mcp.exe` on Windows).

The commands below use `./target/release/kern`, which works in PowerShell,
bash and zsh, for a source checkout. In a release zip use `./kern.exe`
(`.\kern.exe` in PowerShell) from the unzipped folder. In `cmd.exe`, write
`target\release\kern.exe` or `kern.exe`.

## First part in a minute

Build the washer from the examples, measure it, list its named faces, check it
against its rules and draw it - five commands:

    ./target/release/kern run examples/parts/washer/washer.json --out washer.step
    ./target/release/kern measure examples/parts/washer/washer.json
    ./target/release/kern inspect examples/parts/washer/washer.json
    ./target/release/kern check examples/parts/washer/washer.json --rules examples/parts/washer/rules.json
    ./target/release/kern render examples/parts/washer/washer.json --out washer.png

`run` writes the STEP file and prints nothing on success (here 4,485 bytes).
`measure` prints one JSON line with the exact volume, area, centre of mass,
inertia and bounding box (`bbox`: `min` and `max` corners plus `size`, all in
mm):

```json
{"ok":true,"result":"washer","volume":501.08402824757223,"area":683.2964021557804,"center":[-1.0864829715739622e-15,-1.7890519019760696e-16,0.9999999999999998],"inertia":[15230.866608608492,15230.866608608492,30127.677198385267,-6.397225013537968e-13,-1.1814902238188208e-13,1.914950661023357e-13],"bbox":{"min":[-10.0,-10.0,0.0],"max":[10.0,10.0,2.0],"size":[20.0,20.0,2.0]}}
```

`inspect` names every face and says which operation kept or made it:

```text
result washer (line 3): 1 solid(s), 4 faces, 6 edges, 4 vertices
faces:
  disc.side
  disc.bottom
  disc.top
  bore.side
history:
  cylinder disc (line 1): 3 faces
  cylinder bore (line 2): 3 faces
  cut washer (line 3): disc keeps 3/3 faces, bore keeps 1/3 faces; 0 new face(s)
```

`check` answers `OK 3 checks` (the recipe is valid, it is 1 solid, and its
volume lies in 498.578608..503.589448 mm3). `render` writes one 33,270-byte PNG
with top, front, right and isometric views; here the washer is 20 x 20 x 2 mm
with a 9 mm bore:

```text
wrote washer.png: size X 20 x Y 20 x Z 2 mm, from (-10, -10, 0) to (10, 10, 2). Views: top left TOP, bottom left FRONT, bottom right RIGHT, top right ISOMETRIC; hidden edges dashed.
```

The MCP `inspect` tool also names every edge and prints the `near` point that a
`fillet`, `chamfer` or `shell` takes, so a recipe never depends on face
numbering.

A recipe is one JSON object: operations, each with an `id` and an optional
`line` (the script line echoed in errors), and the `result` to export. Save
this as `box.json` and run it the same way:

```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [40, 30, 10], "line": 1},
    {"id": "bore", "op": "cylinder", "radius": 3, "height": 20,
     "at": [10, 10, -5], "dir": [0, 0, 1], "line": 2},
    {"id": "drilled", "op": "cut", "base": "plate", "tools": ["bore"], "line": 3}
  ],
  "result": "drilled"
}
```

The 27 building operations are `box`, `cylinder`, `sphere`, `cone`, `torus`,
`prism`, `revolve`, `loft`, `sweep`, `gear`, `hole`, `slot`, `linear`,
`polar`, `mirror`, `translate`, `rotate`, `scale`, `thread`, `cut`, `fuse`,
`common`, `fillet`, `chamfer`, `shell`, `draft` and `import`; `knurl` is a named
refusal that suggests a printable alternative.
Numbers may be written as expressions with a `params` table, and a recipe field
that is misspelled or extra is refused by name, never ignored.

The full contract is [`docs/design.md`](docs/design.md); the rule file for
`check` is [`docs/checks.md`](docs/checks.md). The language reference with one
tested example per building operation, per rule and per MCP tool is
[`docs/for-ai.md`](docs/for-ai.md), and its code blocks are run by the test
suite. For driving the command line from an AI without MCP, with `--json`
output, the self-teaching `kern ops`, `kern validate` and `kern batch`
commands, and the remedy for every error code, read
[`docs/AI-CLI.md`](docs/AI-CLI.md). For a hand-held walk from an empty folder
to an STL in the slicer, with the refusals a beginner meets and their fixes,
read [`docs/tutorial.md`](docs/tutorial.md). Forty-two ready-made mechanical parts
with their exact volumes are in [`docs/COOKBOOK.md`](docs/COOKBOOK.md).

A blend or shell selector names an entity by a point on it (`{"near": [x, y,
z]}`), or names more than one edge at once: `{"face": [x, y, z]}` blends every
edge of that face (and opens the face itself for a shell), and `{"all_edges":
true}` blends every edge of the part. A chamfer may also give `distance2` for a
different distance on the other face, or `angle_deg` for an angle measured from
the reference face; the reference face is the `face` selector, or a
`"reference"` point beside a `near` selector. The angle's other distance is
solved exactly, as OCCT does. A blend follows a tangent chain the way OCCT
does: naming one edge of a rounded outline's rim (lines and arcs meeting
smoothly), or of an inner slot or hole rim, blends the whole rim in one pass,
with exact cylinders and tori over the lines and arcs for a fillet, and exact
torus or cone (45 degrees for one distance, exact slope for two distances or an
angle) over each arc for a chamfer. An open smooth run between square corners,
like a D-shaped prism's straight back edge, is built in the same pass with the
flat corner faces rewritten to meet the end seams. A fillet with `radius` and
`radius2` gives a variable radius along one straight edge between planar faces
with square ends (an exact rational B-spline blend, matching OCCT).

## What works

- Recipes with the 27 building operations named above, including circular arcs
  in prism and revolve profiles, general ruled and smooth lofts through
  polygon, full-circle and mixed sections (including shifted circles,
  circle-to-polygon and twisted sections),
  straight, oblique, mitred, tangent-arc and closed round sweeps (solid or
  hollow tubes), twisted straight profile sweeps, involute gears (accuracy
  caveat under Gears below), helical threads (external ISO V or square groove
  on a plain cylinder, internal in a tube bore), holes
  (through, blind, counterbored, countersunk), slots, linear/polar/mirror
  patterns and rigid or uniform-scale transforms. Known
  rough spots for individual operations are in
  [`docs/STATUS.md`](docs/STATUS.md).
- `cut`, `fuse` and `common`, plus `fillet`, `chamfer` and `shell` on entities
  picked by a point, on every edge of a face, on every edge of the part, and
  chamfers with two distances or a distance and an angle from a reference face.
  A whole circular edge between coaxial surfaces of revolution (a shaft
  shoulder, a cone neck, a bicone ridge, a sphere or torus rim) blends exactly:
  the fillet is a torus and the chamfer a cone or cylinder band. Circular
  blends also build on boolean-trimmed cone, sphere and torus faces and on
  tilted (non-coaxial) sphere caps. A whole tangent rim of one planar face (a
  rounded-rectangle prism's top or bottom, or the inner rim of a slot or hole,
  say) blends in one pass: cylinders and tori for a fillet, planes and cones
  for a chamfer (one distance, two distances or an angle from a reference
  face). An open tangent run ending at square corners (a D-shaped prism's
  straight back edge) also blends in one pass. A variable-radius fillet builds
  on one straight edge between planar faces with square ends. Blends that meet
  at a vertex in one call join exactly while the corner is square or obtuse.
- Exact mass properties (volume, area, centre of mass, inertia) and bounding
  box (`bbox`: `min`, `max`, `size`), and design rules for validity, volume,
  size, solid count, holes, distances between named faces, and sampled minimum
  wall thickness.
- STEP AP214 write and read of closed solids (including solids with internal
  voids); the reader accepts AP203/AP214/AP242 files, millimetre, metre and
  inch units, multi-solid files and assembly transforms, ignores colours and
  names, and reads elementary surfaces, extrusion/revolution surfaces and
  B-spline surfaces. STL is ASCII up to 50,000 triangles and binary above
  (force either with `--ascii` / `--binary`), or a minimal millimetre 3MF
  package at a chosen deflection; gears and all other meshes write 3MF too.
  A four-view PNG comes from the software rasteriser.
- Five worked examples and ten curated v0.1 recipes with expected volumes in
  [`examples/`](examples/README.md), plus thirty-three printable parts in
  [`examples/parts/`](examples/parts/README.md), each with recipe, rules,
  render, STEP and STL.
- Forty-two cookbook parts in [`docs/cookbook/`](docs/cookbook/) whose rules
  and volumes are checked by a test; 39 have hand formulas, and 33 have an
  independent FreeCAD 1.1 rebuild. That rebuild agrees with kern to printed
  0.00000% on 31 of the 33 parts (`gear_hub_keyway` differs by -0.000112 mm3,
  printed -0.00000%; `shaft_coupler` differs by +0.083637 mm3, +0.00160%,
  inside its +/-0.5% rule). The 3 clips and grommet without a hand formula
  are checked by the FreeCAD rebuild alone. All 33 rebuilt parts are valid
  single solids in both kernels.
- The MCP server described below, with self-sufficient tool descriptions and
  errors that name the accepted choices.

## Known refusals and limits

Every unbuilt case is a `NOT_IMPLEMENTED` line naming the operand pair,
surface or edge, and the script line when the recipe gives one; an operation
written without `line` produces an error with no `line` key rather than
`"line": 0` (a bad recipe field is `BAD_INPUT`). Nothing is approximated
silently and no test is skipped or loosened. The full list is in
[`docs/limits.md`](docs/limits.md);
[`docs/STATUS.md`](docs/STATUS.md) maps each operation to the recipes that
pass and the cases that fail.

- **Recipe rules worth knowing.** A sweep profile is drawn at the origin
  (0, 0, 0) and `path[0]` moves it to the path start; draw a round profile
  centred at the origin for a curved or mitred path. `slot` `from` and `to`
  are the centres of its semicircular ends, not the overall ends: overall
  length = distance + width. Omitting `depth` on `hole` or `slot` cuts every
  solid wall along the ray, including the far wall of a hollow shell; give
  `depth` (for example the wall thickness) to cut only the entry wall. `fuse`
  and a pattern's `mode: "fuse"` add the whole tool solid, including any part
  that reaches into a hollow cavity: fuse ribs and bosses onto the solid blank
  before cutting the cavity, or trim the tool. `polar` and `mirror` turn or
  reflect a `box` tool as an exact prism; only a `gear` tool is refused there
  (use a prism or cylinder); `linear` accepts a box or gear because its copies
  are translations.
- **Named refusals.** `knurl` (true diamond knurl); its message names a
  printable alternative. `knurl`, `polar` of a `gear` and `shell` after a
  rounded box rim are the three known refusals worked through in
  [`docs/COOKBOOK.md`](docs/COOKBOOK.md) with their exact reply JSON.
- **Threads.** `thread` cuts a real helical ISO V or square groove into a plain
  cylinder or a tube's bore; the base must be one plain cylinder or one coaxial
  tube. Bodies that stay clear of the grooves, or cover an end of the thread
  completely (a bolt head, a flange, a bore, the hexagon round a threaded
  tube), can be fused or cut afterwards; cuts across the threads, a threaded
  cutting tool and blends that touch a thread are refused.
- **Booleans.** Cone and torus faces trimmed by anything other than latitude
  circles are refused (for example a vertical hole through a torus tube; see
  `docs/limits.md`); skew cylinder pairs whose traced intersection does not
  close, tangencies and tracer blind spots are refused. Round 3 and round 4
  evidence (below) also lists cut bounding boxes that include a removed tool,
  a few wrong volumes/areas on oblique and radial cuts, split solids reported
  as one, and rounded-profile plane boundaries that do not close.
- **Fillet, chamfer and shell.** A second fillet meeting a rounding cylinder
  from an earlier call is refused (`fil_01..07` in round 3); a variable-radius
  fillet (`radius` plus `radius2`) on several edges, a corner, a slanted end or
  a curved side, two radii meeting at a shared corner, a blend on an edge split
  by an earlier boolean, partial circular arcs cut by non-meridian faces,
  traced spline edges, and a chamfer on a straight plane/cylinder edge or on a
  slot's rounding-cylinder end (`ch_05`) are refused. Shells of a solid with a
  void, a shell after a rounded box rim (OCCT 7.8.1 also returns an invalid
  inward shell for the enclosure's open rounded rim), shells thicker than half
  a local feature, and offsets of trimmed free-form faces are refused.
  Cylinders and cones may be shelled with either or both ends open, and boxes
  with one to five sides open.
- **Patterns and sweeps.** A pattern cannot rotate or mirror a gear tool;
  any other earlier shape -- including a filleted, chamfered, shelled or
  boolean result -- can be repeated by moving it rigidly. A primitive is
  rebuilt at each placement, and a box tool in a polar or mirror pattern is
  expanded into its exact prism.  A partial-angle revolve with an arc profile (`rv_03/08/09`), a hole in a
  revolved V-pulley (`vp_06/07/09`), and a slanted slot (`na_05`) are refused.
  Lofts build polygons, full circles and mixed sequences, ruled or smooth,
  including shifted circles, circle-to-polygon and twisted sections; tilted
  loft sections and arc outlines that are not a full circle (half circles,
  D-shapes, rounded outlines) are refused with `NOT_IMPLEMENTED`. Sweeps build
  straight-sided planar cases and round sweeps along straight, oblique
  straight, mitred, tangent-arc and closed paths, including multiple tangent
  arcs, S-bends and full-circle revolves (with one concentric hole for open
  hollow tubes), plus `twist_deg` on straight polygon runs. Plain polygon
  profiles on curved paths, non-tangent line/arc joins, holes or twist on
  closed paths, and twist on curved, oblique or off-centre profiles are
  refused with `NOT_IMPLEMENTED`.
- **Gears.** `gear` builds a full-depth involute spur gear; the round-3 wrong
  volume on `gear_06` was fixed (`gear_06` now measures volume
  `2432.8084571366844`, area `1833.8520229976616` in 0.094 s, matching
  FreeCAD 2432.808457 / 1833.852023), and the round-3 gear-plus-boolean hangs
  are gone: on the `a29441a1` snapshot `gear_09` and `gear_11` build in
  0.545 s / 0.829 s, while `gear_08` (cut) and `gear_10` (hole) refuse cleanly
  with `NOT_IMPLEMENTED` in 0.331 s / 0.779 s
  (`evidence/v0.1_scorecard/results/round3_gears_probe.json`). Flanks are
  ruled B-spline faces, so the 20-tooth gear has 84 faces instead of 8084 and
  the former 24.9 s 20T module-0.3 gear measures in 0.72-0.81 s
  (`evidence/worker2_round33/NOTES.md`). Small-module gears are therefore no
  longer slow, but the 2.89 MB gear STEP still reads back in FreeCAD with an
  area difference (`docs/V0.1-SCORECARD.md`, blocker 4). The cookbook uses a
  straight-flank polar blank for its gear hub instead.
- **STEP import.** Reading and measuring an imported solid works: a 120-part
  FreeCAD STEP audit is 120 OK / 0 WRONG / 0 refused (`evidence/step_import/`),
  and all 275 buildable release-gate recipes round-trip through FreeCAD and
  back. Winding loops on cylinder or torus charts still return
  `UnsupportedSolid`, and tangencies or unsupported surface pairs in later
  booleans are still refused. The round-4 imported cuts that were slow or hung
  (`im4_07..12`) are resolved on this tree: `im4_07` 0.151 s, `im4_11` 1.565 s,
  `im4_12` 0.356 s, and `im4_10` a clean `NOT_IMPLEMENTED` refusal in 0.705 s
  (`evidence/perf/pattern_profile.md`).
- **Rules and formats not built.** Overlap and draft-angle rules are refused
  as bad input; minimum wall thickness is built as a sampled ray check, not an
  exact proof. There is no IGES, no viewer, no documents (OCAF/XCAF), no local
  features and no shape healing.

## Speed and how it compares with FreeCAD

These are recorded evidence numbers, not a new benchmark run on this tree.
Worker 6 ran two rounds of 100 generated recipes each against FreeCAD 1.1
(OCCT 7.8.1); the recipes and comparisons are in this repository under
`evidence/round3/` and `evidence/round4/` (commits `7269ac8`, `7725438`, merged
at `1876af8`). They describe kern at commits `dfa7c2c`
(round 3) and `f248829` (round 4).

| Measurement | Result | Source |
| --- | --- | --- |
| Round 3, 100 recipes | 42 OK, 35 refused, 5 wrong, 4 hang (>120 s), 8 slower (>3x FreeCAD), 6 no FreeCAD reference (its gear builder timed out). Among 42 OK, 8 were faster than FreeCAD; median kern/FreeCAD time 1.48x. | worker6 `evidence/round3/findings.md`, `compare.md` |
| Round 4, 100 recipes | 58 OK, 18 refused, 5 wrong, 3 hang, 16 slower, 0 no reference. Among 58 OK, 26 were faster; median 1.25x. 41 of 42 minimized recipes reproduced the status. | worker6 `evidence/round4/findings.md`, `compare.md` |
| Where kern was much slower (round 3/4 tree) | Imported STEP cut `im4_07` 56.773 s vs 0.483 s (117x); `im4_10/11/12` still running at 120 s vs 1.6-2.0 s in FreeCAD. 32-60 hole plates `mh_02/03/04/08` 11.1-37.2 s vs 3.0-12.0 s. Polar hole patterns `pp_01..05/10` 1.7-4.0 s vs 0.40-1.10 s. Cone cuts `cone_02` 11.825 vs 0.258 s, `cone_01` 4.559 vs 0.271 s; `rv_05` 6.096 vs 0.729 s; `vp_08` 6.013 vs 0.601 s. | worker6 round 3/4 `compare.json`, `findings.md` |
| Recheck of those cases on this tree | Hole plates `mh_02/03/04/08` 0.56-1.40 s vs fresh FreeCAD 0.47-1.45 s (0.96-1.27x); polar/linear hole patterns `pp_01..05/10`, `lp_01/10` 0.11-0.28 s (1.8-2.5x, startup-dominated); `im4_07` 0.151 s, `im4_11` 1.565 s, `im4_12` 0.356 s, `im4_10` a clean `NOT_IMPLEMENTED` refusal in 0.705 s; `cone_01/02` 0.044/0.027 s, `rv_05` 0.501 s, `vp_08` 0.318 s. A 60-hole polar pattern takes the same time as the 60 copies written out or one 60-position `hole` op (1.0-1.1 s), so pattern expansion is not a hotspot. Remaining slow case measured: `y_chain_guide` 4.56 s vs FreeCAD 0.68 s (6.75x, chained boolean stages). | `evidence/perf/pattern_profile.md` |
| Where kern is comparable or faster | `enc_01` 0.504 vs 0.808 s, `slot_01` 0.489 vs 0.770 s, `torus_01` 0.490 vs 0.682 s; round 4 `lp_03` 0.120 vs 0.682 s, `ch_09` 0.189 vs 0.854 s, `rv_02` 0.126 vs 0.647 s. | worker6 `compare.json` |
| Gears | FreeCAD's builder exceeded 120 s on 6 of 11 gear recipes; kern built those single gears in 2.6-20.0 s. On `gear_06` kern took 0.956 s against FreeCAD's 87.503 s, but kern's volume was wrong (+17.4%). | worker6 `evidence/round3/findings.md` |
| Performance fix recorded here | Validation's material-side probe was quadratic in faces: after per-face boxes and a per-shell BVH, a 2724-face gear measured 4.14 / 8.07 / 1.89 s against 30.28 / 50.92 / 8.86 s before, and an 8-tooth gear 0.389 s against 0.922 s, with identical output on 150/150 recipes. | `evidence/perf/validate_material_side.md` |
| Pattern speed fix recorded here | 50/100/200-hole linear plate and polar cylinder/flange patterns measure 117-437 ms after convex-fan chart estimation, bounding-box/bucket hole-loop parity and closed-form circle distance in validation (200 holes were about 1.3-1.4 s before); 358 baseline cases stayed unchanged. | `evidence/round14_w5/README.md` |
| Cookbook benchmark on this tree | 50 of 50 parts PASS, per-part 0.04-4.20 s (slowest `h06_clevis_filleted` 4.20 s, `h14_grip_knob_dbore` 3.53 s, `h13_mug_torus_handle` 1.84 s). | `../bench/results/run-20261220-173457.md` (separate benchmark checkout, not in this repository; see [`CONTRIBUTING.md`](CONTRIBUTING.md)) |

Read those numbers with their caveats: kern's time is `measure` wall time
including process start (and STEP export where `run` is used), while FreeCAD's
is its internal build time; times were measured on a shared loaded machine, so
absolute seconds are not portable. The comparison is evidence of where the
kernel stands, not a controlled speed contest. The fresh recheck row uses
`kern measure --json` best of 3 and `tools/fc_props.py` in the same session;
its commands and full table are in `evidence/perf/pattern_profile.md`.

## Connect an assistant (MCP)

`kern-mcp` is a stdio MCP server: the client starts the binary and speaks
JSON-RPC 2.0 on stdin/stdout, one message per line. Use the absolute path to
the binary; on Windows it must end in `kern-mcp.exe`. Build it first with
`cargo build --release`.

It offers nine tools: `run_model`, `inspect`, `measure`, `check`, `render`,
`export` (STEP, STL or 3MF by extension; optional STL `encoding` auto, ascii or binary), `import_step`, `drawing` (DXF or SVG)
and `help`. The `help` tool
carries the recipe grammar, the rule reference and the design loop, so an
assistant can learn the surface from the server itself. Tool-by-tool arguments
and a recorded session are in [`docs/mcp.md`](docs/mcp.md).

### Claude Code

    claude mcp add --transport stdio kern -- /absolute/path/to/kern-mcp
    claude mcp list

For a project shared with others, commit this as `.mcp.json` at the project
root and approve the server when Claude Code starts:

```json
{
  "mcpServers": {
    "kern": {
      "command": "/absolute/path/to/kern-mcp",
      "args": []
    }
  }
}
```

### Claude Desktop

Open Settings -> Developer -> Edit Config and add `kern` under `mcpServers`,
then restart Claude Desktop completely. The file is
`%APPDATA%\Claude\claude_desktop_config.json` on Windows,
`~/Library/Application Support/Claude/claude_desktop_config.json` on macOS and
`~/.config/Claude/claude_desktop_config.json` on Linux.

```json
{
  "mcpServers": {
    "kern": {
      "command": "/absolute/path/to/kern-mcp",
      "args": []
    }
  }
}
```

Connection errors and the server's stderr go to `mcp*.log` under
`%APPDATA%\Claude\logs` on Windows, `~/Library/Logs/Claude` on macOS and
`~/.config/Claude/logs` on Linux.

### opencode

Add the server to `opencode.json` (project) or the global config:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "kern": {
        "type": "local",
        "command": ["/absolute/path/to/kern-mcp"]
      }
    }
  }
}
```

That is the V2 layout. OpenCode V1 put servers directly under `mcp`; check
`opencode --version` if the file does not load. The CLI can write the entry for
you:

    opencode mcp add kern -- /absolute/path/to/kern-mcp
    opencode mcp list

Once connected, ask the assistant for a part, for example: "build
examples/parts/knob/knob.json, inspect the edges, fillet the rim at the point
`inspect` reports, then export STEP and STL". Every text answer is one JSON
line (`render` adds an image content block); a refusal is a tool result with
`isError: true` and the same JSON line the command line prints.

## Proving it

Everything below needs only the repository and Rust:

    cargo fmt --all -- --check
    cargo clippy --workspace --release --all-targets -j 2 -- -D warnings
    cargo test --workspace --release -j 2 --no-fail-fast

On 2026-12-22 the workspace suite ended with **1,296 passed, 0 failed** (193
test result lines) on the final `worker1` release build (kernel commit
`65b79022`, remapped `RUSTFLAGS`); `cargo fmt --all -- --check` and `cargo
clippy --workspace --release --all-targets -j 2 -- -D warnings` were clean.
The suite builds
every example, every printable part and the forty-two cookbook parts, runs
each part's rules, reads back STEP round trips, and runs every code block in
`docs/for-ai.md` and the tutorial. The cookbook test alone is `cargo test -p
kern-cli --test cookbook --release`.

The no-FreeCAD release gate replays the 278 stored-reference recipes plus 7
round-30 regression repros (`measure`, `inspect` and `mesh --ascii`, with a
10 s per-part limit):

    python tools/release_gate.py

On 2026-12-22 the final `worker1` tree reported **PASS in 26.0 s (285 recipes:
282 OK, 3 expected refusals, 0 WRONG, 0 HANG)** with all 7 regression repros
passing (`evidence/release/v0_1_0/release_gate.{log,json}`); the 278
stored-reference suites were **275 OK, 3 expected refusals, 0 WRONG, 0 HANG**
and the 7-recipe `--suite repros` gate passed in 8.8 s. The museum check found
no deterministic difference against the regenerated 16,264-recipe baseline in
three full runs, though each run had timing-only flags on shared-laptop launch
jitter (see `docs/V0.1-SCORECARD.md` and `evidence/finish/MUSEUM.md`). The invariance gate
repeats the buildable stored-reference recipes under a rigid motion, a mirror
and a 2.5x scale (`python tools/invariance_gate.py`): **PASS, 900 OK,
0 DIFFERS, 0 REFUSED-new, 0 HANG**, active 92.5 s.

The judge is OCCT itself, driven by `oracle/oracle.py`. It needs Python 3.12
and FreeCAD 1.1 (which contains OCCT 7.8.1); it is not needed to use kern, only
to prove it:

    python oracle/oracle.py run -- target/release/kern.exe

On Windows, pass the absolute path to `kern.exe`. On 2026-12-22 the judge
reported **30 passed, 0 failed** (fresh on the final `65b79022` binary
`kern.exe` sha256 `3118059a...`; selftest PASS). It writes and measures STEP files and
compares volume, area, centre of mass, inertia, bounding box, solid count,
validity, inside/outside samples and exact surface kinds against OCCT's own
numbers.

The 50-part real-parts benchmark reported **50 of 50 PASS, 0 WRONG, 0 CRASH,
0 TOO_SLOW** on the final `65b79022` tree in 3.05 s total (median 0.04 s, max
0.31 s `h14_grip_knob_dbore`, `evidence/release/v0_1_0/bench50.log`).
The hard bench2 suite reported **98 PASS, 2 named REFUSED, 0 WRONG, 0 CRASH,
0 TOO_SLOW** in 7.05 s total (median 0.04 s, max 0.59 s `xh03_feed_scoop`,
`evidence/v0.1_scorecard/results/bench2_latest.json`); the two refusals are
`xh12_spoked_handwheel` and `xh13_gimbal_ring`, both the named
radial-cylinder/torus trim limit. The cookbook's FreeCAD 1.1 cross-check (33 parts)
and its hand formulas (39 parts) are described in [`docs/COOKBOOK.md`](docs/COOKBOOK.md).

## Commands

| Command | Answer |
| --- | --- |
| `kern build RECIPE.json [-o\|--out FILE.step] [--stl FILE.stl] [--ascii\|--binary]` | Builds once and writes STEP, STL, or both; at least one of `-o`/`--out` and `--stl` is required. `-o`/`--out` refuses `.stl`/`.3mf` (use `--stl` or `kern mesh`), and `--stl` refuses `.step`/`.stp`/`.3mf` (use `-o` or `kern mesh`). STL is ASCII up to 50,000 triangles and binary above; `--ascii`/`--binary` force one encoding. |
| `kern run RECIPE.json --out FILE.step` | Writes STEP, or one JSON refusal line; an `--out` path ending in `.stl` or `.3mf` is refused with a hint to use `kern mesh`. |
| `kern measure RECIPE.json` | Exact volume, area, centre of mass, inertia and bounding box (`bbox`: min, max, size). |
| `kern inspect RECIPE.json` | Face names, history, and (with MCP `inspect`) edge `near` points. |
| `kern check RECIPE.json --rules rules.json` | `OK n checks`, or the failing rules. |
| `kern mesh RECIPE.json --out FILE.stl [--format stl\|3mf] [--ascii\|--binary]` | Writes STL (ASCII up to 50,000 triangles, binary above; `--ascii`/`--binary` force one) or a minimal millimetre 3MF package; an `--out` path ending in `.3mf` picks 3MF without `--format` (for example `kern mesh gear.json --out gear.3mf`; an explicit `--format` wins), and a `.step`/`.stp` path is refused with a hint to use `kern build`. `--deflection` in mm, default 0.05 mm at printer scale (10-1000 mm bounding diagonal, scaled with the diagonal below 10 mm or above 1000 mm), plus `--angle`, `--max-edge` and a 0.1% volume guard. |
| `kern render RECIPE.json --out FILE.png` | Four views with the size in mm. |
| `kern read FILE.step --out FILE.step` | Reads a closed-solid STEP and writes it again. |
| `kern ops [--json]` | Lists all 27 building operations and 1 named refusal with parameters, units and one or more complete examples. |
| `kern validate RECIPE.json [--json]` | Checks syntax, fields and selectors, reporting every problem at once. A recipe with no problems is also built only to count solids, and warns (still exit 0) when the result has more than one separate solid. |
| `kern batch RECIPE... \| --list FILE [--timeout SECONDS] [--json]` | Measures each recipe in its own short-lived worker process; a timed-out recipe (`timed_out: true`) or a crashed worker (`crashed: true`) prints one `BAD_INPUT` JSON line and the rest continue. `--list FILE` reads paths from a file. |
| `kern --version` (or `-V`) | Prints `kern 0.1.1` and exits 0. |

Every command accepts `--help` (or `-h`), and `kern help COMMAND` prints the
same text. Every command except `help` also accepts `--json`, which prints
exactly one JSON object on stdout with its paths, byte sizes, counts and rule
results; see [`docs/AI-CLI.md`](docs/AI-CLI.md). The failure contract is fixed:
exit code 1 and exactly one JSON line for a refused recipe (or a failed check
rule),

    {"ok":false,"error":{"op":"c","line":4,"code":"NOT_IMPLEMENTED","message":"..."}}

`line` is present when the operation carried one; when the recipe omits it the
key is left out instead of reporting `"line": 0`. A mistake in the command
line itself (unknown command, unknown or bad flag, a missing argument) prints
the same JSON shape with code `BAD_INPUT` and exits 2.
A recipe or rules path that cannot be read is also `BAD_INPUT`, with exit code 1.
A recipe, rules or `batch --list` file that starts with a UTF-8 byte-order mark
(as Notepad writes) is accepted; the mark is dropped before parsing.

## Layout

    crates/kern-math    vectors, frames, curves and surfaces, B-splines,
                        projection, intersection
    crates/kern-topo    topology, validity, mass properties, primitives,
                        booleans, fillets, chamfers, shells, sweeps
    crates/kern-step    STEP AP214 write and read, exact plane/cone conics
    crates/kern-mesh    mesh triangulation, STL (ASCII/binary) and 3MF
    crates/kern-script  recipes, expressions, refusals, exact measure,
                        names/history, inspect, checks
    crates/kern-render  four-view PNG of a part, software rasteriser
    crates/kern-cli     kern build / run / measure / inspect / check / mesh /
                        read / render / ops / validate / batch
    crates/kern-mcp     MCP server: run_model, inspect, measure, check,
                        render, export, import_step, drawing, help

`oracle/` holds the judge: recipes, goldens stored from OCCT, and the
comparison script. It is read-only for kernel work; changing it to make a case
pass is a fake pass. [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) has one
section per crate, the OCCT packages and files each crate corresponds to, and
the data flow from recipe to STEP/STL/PNG.

## More

- [`docs/tutorial.md`](docs/tutorial.md) - a first part, a fillet, a hole and an
  STL for a person with a 3D printer; every command is run by a test.
- [`docs/COOKBOOK.md`](docs/COOKBOOK.md) - forty-two complete parts with
  exact volumes, hand formulas, FreeCAD comparisons and three known refusals.
- [`docs/STATUS.md`](docs/STATUS.md) - all 28 recipe operations (27 building
  and 1 named refusal) rated works / partly / refused, with the passing and
  failing recipes behind every row.
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) - crates, modules, real OCCT
  file correspondences, data flow and a mermaid diagram.
- [`docs/AI-CLI.md`](docs/AI-CLI.md) - driving the CLI from an AI with `--json`,
  `ops`, `validate`, `batch`, and error-code remedies.
- [`docs/design.md`](docs/design.md) - recipe, error and naming contracts.
- [`docs/for-ai.md`](docs/for-ai.md) - every operation, rule and MCP tool, with
  a tested example each; every code block is run by `cargo test -p kern-mcp`.
- [`docs/checks.md`](docs/checks.md) - the rule file for `kern check`.
- [`docs/limits.md`](docs/limits.md) - what is refused and why.
- [`CHANGELOG.md`](CHANGELOG.md) - the 0.1.0 release notes: what works and the honest limits.
- [`docs/mcp.md`](docs/mcp.md) - the MCP server, its nine tools and the design loop.

## Licence

kern is licensed under the GNU Lesser General Public License, version 2.1 only
(SPDX: `LGPL-2.1-only`), with the OCCT exception for the OCCT files whose
algorithms are ported here; see `LICENSE_LGPL_21.txt` and
`OCCT_LGPL_EXCEPTION.txt`. Each ported file says which OCCT file it came from.
