# Architecture

kern is a Rust workspace of nine crates that builds exact boundary
representations (B-reps) of mechanical parts from JSON recipes, measures and
checks them, exports STEP, STL, 3MF and PNG, and writes DXF R12 and SVG 2D
drawings. It follows the algorithms and data meanings of OpenCASCADE
Technology (OCCT) 7.8.1 (tag `V7_8_1`), which is read
only as reference while coding and used only as a test judge. No OCCT, FreeCAD
or C++ code is linked or run by the kernel.

The workspace uses Rust edition 2024 (minimum Rust 1.85). Workspace lints forbid
`unsafe_code` and deny `unwrap_used`, `expect_used`, `panic`, `todo`,
`unimplemented` and `dbg_macro` in library code. The only third-party
dependencies are `serde`/`serde_json` in the script and front-end crates,
`miniz_oxide` (zlib for PNG pixel data) in the renderer, `rayon` for
data-parallel loops in `kern-topo`, and `mimalloc` as the allocator of the two
binaries.

## Crates at a glance

| Crate | Rust source (2026-12-22) | Depends on | Job |
| --- | ---: | --- | --- |
| `kern-math` | 9,577 lines | none | vectors, placements, elementary curves and surfaces, B-splines/NURBS, projection, intersection |
| `kern-topo` | 59,550 lines | `kern-math`, `rayon` | topology, primitives, sweeps, lofts, booleans, blends, shells, draft, threads, validity, mass properties, classification |
| `kern-step` | 7,291 lines | `kern-math`, `kern-topo` | STEP AP214 writer, exact plane/cone conic recovery, STEP reader |
| `kern-mesh` | 5,412 lines | `kern-math`, `kern-topo` | constrained-Delaunay meshing, checked STL (ASCII/binary) and minimal 3MF |
| `kern-render` | 1,366 lines | `kern-math`, `kern-topo`, `miniz_oxide` | software-rasterised four-view PNG |
| `kern-draw` | 2,951 lines | `kern-math`, `kern-topo`, `kern-mesh` | exact planar outline, plane section and orthographic projection as DXF R12 or SVG |
| `kern-script` | 13,625 lines | `kern-math`, `kern-topo`, `kern-step`, `kern-mesh`, `kern-render`, `kern-draw`, `serde`, `serde_json` | recipe parsing and validation, operations, expressions, history, inspect, checks, shared CLI/MCP answers |
| `kern-cli` | 3,932 lines | `kern-script`, `kern-step`, `kern-mesh`, `kern-render`, `kern-topo`, `serde_json`, `mimalloc` | the `kern` command line: build, run, measure, inspect, check, mesh, read, render, drawing, ops, validate, batch, help |
| `kern-mcp` | 1,666 lines | `kern-script`, `kern-step`, `kern-mesh`, `kern-render`, `kern-topo`, `serde_json`, `mimalloc` | stdio JSON-RPC MCP server with nine tools |

The two front ends (`kern-cli` and `kern-mcp`) contain no geometry of their own;
both call `kern-script` and the exporter crates (`kern-step`, `kern-mesh`,
`kern-render`, `kern-draw`).

## How a recipe moves through the kernel

```mermaid
flowchart TD
    R["Recipe JSON: params, ops, result"] --> P["kern-script: parse, params expressions, selector check"]
    P -->|"bad field, bad value, unknown op"| E["KernelError: one JSON line op, line, code, message"]
    P --> B["kern-script: build_result"]
    B --> M["kern-math: vectors, frames, elementary curves/surfaces, B-splines, projection, intersection"]
    B --> T["kern-topo: primitives, sweeps, booleans, fillets, chamfers, shells, transforms"]
    B --> I["kern-step: read STEP"]
    I --> T
    T --> V["kern-topo: validate closed solid, orientation, material side, positive volume"]
    V -->|"invalid shape"| E
    V --> W["kern-topo: exact mass properties"]
    V --> H["kern-script: history, face names, inspect report"]
    W --> C["kern-script: checks valid, volume, size, solids, hole, distance, min_wall_thickness"]
    H --> C
    T --> ST["kern-step: write STEP AP214"]
    T --> MS["kern-mesh: triangulate and write STL (ASCII/binary) or 3MF"]
    T --> RN["kern-render: four-view PNG"]
    T --> DR["kern-draw: DXF or SVG drawing"]
    ST --> X["kern-cli / kern-mcp: text, JSON, image content"]
    MS --> X
    RN --> X
    DR --> X
    W --> X
    H --> X
    C --> X
```

A refusal at any stage is a single JSON object with `ok: false` and an error
naming the operation id, script `line`, error code and a plain-language remedy.
The CLI exits 0 on success, 1 for a refusal or failed check, and 2 for command
line misuse (`BAD_INPUT`). The MCP server returns the same error line as a tool
result with `isError: true`. Nothing is approximated silently: cases the build
cannot prove valid become `NOT_IMPLEMENTED` or `INVALID_RESULT`.

## `kern-math`

**Purpose.** The exact-geometry foundation every other crate uses: points and
vectors, similarity placements, the five elementary surface kinds and their
curves, B-spline/NURBS evaluation, closest-point projection, curve/curve,
curve/surface and surface/surface intersection, and numeric surface/surface
tracing.

**Main modules.**

| Module | Contents |
| --- | --- |
| `vec.rs` | `Vec3` point/direction, 3x3 matrices, cross/dot/normalization with `Result` |
| `transform.rs` | `Transform` (scale, rotation, translation) applied to points, directions and frames |
| `elementary.rs` | line, circle, ellipse, parabola, hyperbola; plane, cylinder, cone, sphere, torus; `Frame` (axis placement); OCCT-compatible parameterization |
| `bspline.rs` | B-spline/NURBS curve and surface evaluation, derivatives, degrees up to 25 |
| `knots.rs` | compact knot vector with multiplicities, validation and expansion |
| `project.rs` | closest point and distance from a point to a curve or surface |
| `intersect.rs` | curve/curve, curve/surface and surface/surface hits, closed forms where available, Newton polish elsewhere |
| `trace.rs` | seeded Newton trace of a transverse surface/surface intersection, tangent/normal angle carried per point |
| `error.rs` | `MathError` (bad input data, never a panic) |

**OCCT correspondences (tag `V7_8_1`).**

| OCCT file | Rust module | Relation |
| --- | --- | --- |
| `src/gp/gp_Pnt.hxx`, `gp_Vec.hxx`, `gp_Dir.hxx` | `vec.rs` | one `Vec3` type instead of separate point/vector/direction classes |
| `src/gp/gp_Ax3.hxx`, `gp_Trsf.hxx` | `transform.rs` | frames and similarity placements keeping elementary geometry exact |
| `src/ElCLib/ElCLib.cxx`, `src/ElSLib/ElSLib.cxx`, `src/gp/gp_Circ.hxx` | `elementary.rs` | curve and surface evaluation and the parameter meanings |
| `src/BSplCLib/BSplCLib.cxx`, `src/BSplSLib/BSplSLib.cxx` | `bspline.rs` | derivative poles, knot-insertion evaluation (Bohm/Eval idea) |
| `src/Precision/Precision.hxx` | `lib.rs` | `CONFUSION = 1e-7` |
| `src/Extrema/Extrema_ExtPC.hxx`, `Extrema_ExtPS.hxx` | `project.rs` | first-order closest-point conditions without interval arithmetic |
| `src/IntAna/IntAna_IntConicQuad.hxx`, `src/IntCurveSurface/IntCurveSurface_Intersection.hxx`, `src/IntPatch/IntPatch_Intersection.hxx` | `intersect.rs` | meaning of curve/curve and curve/surface intersections; hits are accepted only within `CONFUSION` of both inputs |
| `src/IntPatch/IntPatch_PrmPrmIntersection.hxx`, `IntPatch_CurvIntSurf.hxx` | `trace.rs` | seeded Newton tracing; `TRACE_TOLERANCE = 1e-10`; tangent sine distinguishes crossing from tangency |

**Data flow.** Pure library with no I/O. Its accuracy gate is
`oracle/golden/math.json` (40 curves and 24 surfaces recorded from OCCT,
matched to `1e-9` relative by `crates/kern-math/tests/golden_math.rs`).
Tolerances and failures are `Result` values; no function panics on bad input.

## `kern-topo`

**Purpose.** The B-rep kernel: shared-vertex topology, the five primitive
solids, profile extrusion and revolution (with arcs), planar polygon,
co-axial circle and mixed ruled/smooth lofts, mitred and circular-arc round
sweeps, booleans, fillets, chamfers, shells, draft on planar and cylindrical
faces, helical ISO V and square threads, exact rigid/uniform
transforms, validity checking, point classification, exact mass properties and
sampled wall thickness.

**Main modules.**

| Module | Contents |
| --- | --- |
| `shape.rs` | `Shape` owning arenas of vertices, edges, faces, shells and solids; faces own their surface and trimming wires |
| `primitives.rs` | box, cylinder, sphere, cone, torus with exact surfaces and outward faces |
| `sweeps.rs`, `profile.rs` | polygon prism and revolve, plus straight/arc profiles (`arc_through`) whose walls are exact planes, cylinders, cones, spheres and tori |
| `loft.rs` | polyhedral loft through two or more planar polygon sections (rules out twisted faces), mitred sweep of a planar polygon along a straight, polyline or closed planar ring path, and ruled bilinear twist of a straight polygon sweep |
| `loft_general.rs` | general loft entry point: planar polygon sections ruled (exact planes or bilinear B-spline bands) or smooth (Bezier corner trajectories and B-spline sides), with exact planar caps and placement/ordering/fold checks |
| `loft_mixed.rs` | curved and mixed lofts through full-circle and polygon sections: OCCT-style polar station matching and `BRepFill_CompatibleWires` correspondence, OCCT-compatible Bezier arc fitting and degree lifting, ruled band and smooth `ThruSections` B-spline lateral surfaces over exact line and circular-arc rims, planar caps, and coaxial exact cone-band delegation |
| `curved.rs` | co-axial circle lofts (exact cone/cylinder bands) and round sweeps: straight, mitred, tangent multi-arc and closed loops (including a full-circle revolve) as cylinders, elliptical mitre planes and torus pieces, with one concentric hole for open hollow tubes |
| `boolean.rs`, `csg.rs` | cut, fuse and common. Box pairs use exact cell partitioning; general elementary solids extract the boundary of the CSG expression face by face |
| `classify.rs` | point-in-solid tests: closed forms for primitives, face-ray casting with a per-shell BVH for general solids |
| `features.rs` | direct wire-edit fillets, chamfers (one or two distances, distance/angle) and shells, including circular revolutions and tangent chains |
| `threads.rs` | helical external or internal ISO 60-degree V or square threads cut into a plain cylinder or tube bore: degree-13 B-spline flank ribbons per turn, exact cylinder crests, planar ends and shoulders |
| `draft.rs` | draft rotation of selected planar and cylindrical faces about their intersection with a planar neutral plane, rebuilt from exact planes or as an exact cone |
| `transform.rs` | translate, rotate, mirror and uniform scale keeping every surface elementary; charts and edge ranges follow handedness changes |
| `validate.rs` | closed-shell, edge-use (exactly two, opposite senses), orientation, material-side probe, wire and volume gates |
| `mass.rs` | volume, area, centre of mass and inertia by divergence theorem: chart Gauss rules for simple faces, exact boundary integration for trimmed faces |
| `region.rs` | face boundary wires mapped into the surface's 2D chart and triangulated for integrals, classification and meshing |
| `min_wall.rs` | sampled wall thickness by inward-normal rays from a grid on each face; reports thickness and both faces |
| `error.rs` | `ShapeError`: unsupported solid/feature, invalid parameter, invalid result with the failing check |

**OCCT correspondences (tag `V7_8_1`).**

| OCCT file | Rust module | Relation |
| --- | --- | --- |
| `src/TopoDS/TopoDS_Shape.hxx`, `TopoDS_TShape.hxx`, `src/BRep/BRep_TVertex.hxx`, `BRep_TEdge.hxx`, `BRep_TFace.hxx` | `shape.rs` | shape record with geometry and children; arena ids replace handles |
| `src/BRepPrimAPI/BRepPrimAPI_MakeBox.hxx`, `MakeCylinder.hxx`, `MakeSphere.hxx`, `MakeCone.hxx`, `MakeTorus.hxx`, `src/BRepPrim/BRepPrim_Builder.hxx` | `primitives.rs` | face layout, parameterization and outward orientation |
| `src/BRepPrimAPI/BRepPrimAPI_MakePrism.hxx`, `MakeRevol.hxx`, `src/BRepSweep/BRepSweep_Prism.hxx`, `BRepSweep_Revol.hxx` | `sweeps.rs`, `profile.rs` | swept profile semantics including circular arcs |
| `src/BRepOffsetAPI/BRepOffsetAPI_ThruSections.hxx`, `MakePipeShell.hxx`, `src/BRepFill/BRepFill_CompatibleWires.cxx` | `loft.rs`, `loft_general.rs`, `loft_mixed.rs`, `curved.rs` | planar polygon, full-circle and mixed lofts, ruled or smooth, matching `Part.makeLoft` face layout, polar station matching and surface degrees; straight/polyline path swept with bisector mitre planes; co-axial circles ruled into cone/cylinder bands; round profile swept with RightCorner-style mitres and tangent circular arcs (torus pieces) |
| `src/BOPAlgo/BOPAlgo_BOP.cxx`/`.hxx`, `BOPAlgo_PaveFiller.hxx`, `BOPAlgo_Builder.hxx`, `BOPAlgo_BuilderFace.cxx`, `src/BOPDS/BOPDS_DS.cxx`/`.hxx`, `src/IntTools/IntTools_EdgeFace.cxx` | `boolean.rs`, `csg.rs` | split operand faces at intersection curves, classify pieces, keep the result's boundary |
| `src/BRepClass3d/BRepClass3d_SolidClassifier.cxx`/`.hxx` | `classify.rs` | inside/outside classification with ray casting and per-shell acceleration |
| `src/BRepCheck/BRepCheck_Analyzer.cxx`, `BRepCheck_Shell.cxx`, `BRepCheck_Edge.cxx` and their headers | `validate.rs` | topology, shell closure, edge-on-surface and orientation checks |
| `src/BRepGProp/BRepGProp.cxx`/`.hxx`, `src/GProp/GProp_GProps.cxx`/`.hxx` | `mass.rs`, `validate.rs` | outward-normal sign, density one, inertia about centre of mass |
| `src/BRepFilletAPI/BRepFilletAPI_MakeFillet.cxx`/`.hxx`, `MakeChamfer.cxx`/`.hxx`, `src/BRepOffsetAPI/BRepOffsetAPI_MakeThickSolid.cxx`/`.hxx` | `features.rs` | trimming adjacent faces and inserting the blend/offset face; only cases provable by wire rewrite are built |
| `src/BRepOffsetAPI/BRepOffsetAPI_DraftAngle.hxx` | `draft.rs` | one angle on planar and cylindrical faces about a planar neutral plane, with exact rebuilt planes or cone |
| `src/BRepMesh/BRepMesh_ShapeTool.cxx`, `src/BRepTopAdaptor/BRepTopAdaptor_FClass2d.hxx` | `region.rs` | face as a 2D parameter region; trimmed wires classified in the chart |

`min_wall.rs`, `threads.rs` and `transform.rs` have no single OCCT
counterpart file here: `transform.rs` mirrors the `gp_Trsf` idea applied to
topology, `min_wall.rs` is kern's own sampled thickness helper for the
`min_wall_thickness` check, and `threads.rs` writes the helical flank ribbons
directly instead of sweeping a solid along a helix.
Every ported or adapted file carries an OCCT source header and date.

**Data flow.** `kern-script` calls builders (`make_box`, `make_prism_profile`,
`boolean`, `fillet_edges`, `shell_faces`, `transform_shape`, ...) and receives
a `Shape` or a `ShapeError`. The blend/shell builder validates its own result
before returning it; every other build is validated once by the recipe layer
(`kern_topo::validate_mass` in `kern-script`), so an invalid solid becomes an
error before any exporter sees it. Two boolean paths exist: plain box pairs
partition space by face planes into exact cells; all other elementary pairs
trace or solve surface/surface intersections and extract the result boundary
(`csg.rs`). Known refusals and tolerances are listed in
[`limits.md`](limits.md).

## `kern-step`

**Purpose.** Write the B-rep as STEP AP214 and read closed-solid STEP files
(including `BREP_WITH_VOIDS` solids with internal void shells) back into the
same `Shape` type.

**Main modules.**

| Module | Contents |
| --- | --- |
| `lib.rs` | `write`: id table, units, placements, surfaces, curves, shells, solids, `ADVANCED_BREP_SHAPE_REPRESENTATION`; `read` entry points |
| `reader.rs` | recursive-descent STEP parser, entity subset mapping, unit and placement handling, face-bound/oriented-edge rules, validation of the rebuilt shape |
| `conic.rs` | recovers an exact circle, ellipse, hyperbola or parabola for a B-spline edge lying on one plane face and one cone face, so STEP carries the exact conic instead of a long traced spline |

**OCCT correspondences (tag `V7_8_1`).** The entity layout follows
`src/STEPControl/STEPControl_Writer.cxx`,
`src/TopoDSToStep/TopoDSToStep_MakeManifoldSolidBrep.cxx`,
`TopoDSToStep_MakeBrepWithVoids.cxx`, `src/GeomToStep/GeomToStep_MakeSurface.cxx`,
`GeomToStep_MakeCurve.cxx`, and the reader follows the entity handling in
`src/StepToTopoDS/StepToTopoDS*.cxx` and
`src/STEPControl/STEPControl_Reader.cxx`. The reader uses the same `FACE_BOUND`
orientation rule, the same `ORIENTED_EDGE` / `EDGE_CURVE.same_sense`
combination and the same "largest loop is outer" rule as OCCT. Unknown entities
are named refusals rather than warnings.

**Data flow.** `kern-script`'s `import` operation calls `kern_step::read`; the
resulting shape enters the same `kern-topo` validation and operation pipeline
as built shapes. `kern-cli` and `kern-mcp` export with `kern_step::write`.
Surfaces stay exact (planes, cylinders, cones, spheres, tori, B-splines); shared
edges and vertices stay shared. Only shapes and entities this writer and the
supported OCCT subset produce are read; anything else is `NOT_IMPLEMENTED`.

## `kern-mesh`

**Purpose.** Triangulate a B-rep within a chord deflection and write STL
(ASCII up to 50,000 triangles and binary above, unless `--ascii` or `--binary`
forces one) or a minimal millimetre 3MF package for printing, checking
watertightness before returning the mesh.

**Main modules.**

| Module | Contents |
| --- | --- |
| `lib.rs` | edge discretisation shared by both adjacent faces, triangle assembly, directed-edge/duplicate/degenerate checks, volume agreement, `StlEncoding` (`auto`/`ascii`/`binary`, threshold `STL_AUTO_BINARY_TRIANGLES = 50_000`), ASCII STL and binary STL writers (84-byte header, 50 bytes per facet), default deflection 0.05 mm at printer scale, scaled with the bounding diagonal at micro and macro sizes |
| `face.rs` | fill one face between fixed boundary points: chart projection, constrained Delaunay triangulation, interior refinement until no triangle strays past the deflection; local B-spline parameter and normal searches from the previous point, with the global search only as fallback |
| `cdt.rs` | constrained Delaunay triangulation with integer-snapped exact `i128` predicates, Lawson flips, Sloan segment forcing and the odd/even boundary-separation parity rule |
| `threemf.rs` | minimal 3MF core writer: stored (fixed-timestamp) ZIP holding `[Content_Types].xml`, `_rels/.rels` and one millimetre `3D/3dmodel.model` with one mesh object and one build item, the same outward triangles, and no materials or components |

**OCCT correspondences (tag `V7_8_1`).** Ported from the meaning of
`src/BRepMesh/BRepMesh_IncrementalMesh.hxx` and
`src/StlAPI/StlAPI_Writer.hxx`: as in OCCT every edge is discretised once and
both faces meeting at it use the same points, and the STL facet layout follows
the writer's meaning (ASCII facets, or the usual binary layout with
single-precision coordinates). The 3MF package has no OCCT counterpart; it is
kern's own writer.

**Data flow.** Called through `kern-script`'s shared mesh writers by
`kern-cli` (`mesh`, `build --stl`) and `kern-mcp` (`export` to `.stl` or
`.3mf`). The mesher never returns a mesh it has not checked: every directed
edge appears once and its reverse once, no triangle is degenerate or
duplicated, and the enclosed volume agrees with the exact B-rep volume within
the deflection. Unwatertight or self-touching parts are refused rather than
written, and the same checked triangles feed the STL and 3MF writers.

## `kern-script`

**Purpose.** The recipe and AI layer: parse and validate recipes, evaluate
`params` expressions, execute the 27 building operations, track names and
history through operations, produce inspect reports, run design-rule checks,
generate involute gears, and turn every failure into the documented JSON error.

**Main modules.**

| Module | Contents |
| --- | --- |
| `recipe.rs` | `Recipe`, `Op`, `OpKind`, `Selector`, operation parameter tables (`OPERATIONS`), validation before geometry, `execute`, `build_result`, `measure_result` |
| `expr.rs` | arithmetic expressions in numeric fields: `+ - * / % ^`, functions (`sqrt`, `sin`, `cos`, `atan2`, `min`, `max`, ...), constants `pi`, `e`, `tau`, `params` references |
| `error.rs` | `ErrorCode` and `KernelError`: `BAD_INPUT`, `UNKNOWN_REFERENCE`, `SELECTOR_NO_MATCH`, `SELECTOR_AMBIGUOUS`, `EMPTY_RESULT`, `FILLET_TOO_LARGE`, `BLEND_FAILED`, `BOOLEAN_FAILED`, `INVALID_RESULT`, `NOT_IMPLEMENTED` |
| `suggest.rs` | advice added to refusals: nearest operation or field name, valid values, a fitting radius, the closest edge to a missed selector |
| `gear.rs` | full-depth involute spur gear outline: exact tip/root arcs and 200 uniform-radius chords per flank matching the FreeCAD reference profile (the `gear` operation adds the optional bore) |
| `history.rs` | face/edge/vertex names rooted in the operation that made them, `kept`/`new_faces` history, deterministic suffixing (`#2`, `#3`, ...) |
| `inspect.rs` | per-face and per-edge detail with area/length/surface and a `near` point usable as a selector |
| `checks.rs` | rule file parsing and checking: `valid`, `volume`, `size`, `solids`, `hole` (diameter, position, count), `distance` between named faces, `min_wall_thickness` (sampled grid, optional `samples`) |
| `answers.rs` | shared command answers and writers for the CLI and MCP front ends (`run`/`run_model`, STEP export, mesh STL/3MF export with `MeshKind` and `MeshWritten`, `read`/`import_step`, STEP measure, STL options and encoding) |
| `drawing.rs` | shared `kern drawing` / MCP `drawing` report: parses the request, calls `kern-draw`, returns the JSON answer and DXF/SVG bytes |
| `lib.rs` | crate re-exports |

**OCCT correspondence.** The history model follows the idea of
`src/BRepBuilderAPI/BRepBuilderAPI_MakeShape.hxx` (`Modified`, `Generated`,
`IsDeleted`) and `src/BRepTools/BRepTools_History.hxx` (tag `V7_8_1`): every
boolean and blend records what each input entity became so names survive
operations. The operation semantics themselves are fixed by the recipe
contract (`docs/design.md`, `oracle/occt_side.py`) and implemented against the
`kern-topo` builders.

**Data flow.** Input is recipe JSON; output is a `BuiltShape` (shape, history,
operation records) or `KernelError`. `measure_result` reuses the mass
properties produced with the validated shape instead of integrating or
validating twice. `answers.rs` and `drawing.rs` keep the CLI and MCP answers,
refusals and written bytes identical. `kern-cli` (`ops`, `validate`, `batch`)
reads the operation and field tables from this crate, so the CLI language
listing cannot drift from the parser. `kern-script` is also where path-based
`import` calls `kern_step::read`.

## `kern-render`

**Purpose.** Draw a solid as one PNG with four third-angle views so an AI or a
person can look at a part without a GUI or GPU.

**Main modules.**

| Module | Contents |
| --- | --- |
| `lib.rs` | `render` entry point, view assembly, enclosed-volume cross-check against exact mass properties |
| `tess.rs` | drawing triangles per face from the B-rep (chart slabs and even-odd fill, any loop set) |
| `view.rs` | layout of top, front, right and isometric views, hidden-edge dashing, size caption in mm |
| `canvas.rs` | RGB canvas drawn at 2x2 samples per pixel and averaged down (antialiasing) |
| `font.rs` | small built-in bitmap font for labels and dimensions |
| `png.rs` | 8-bit RGB PNG framing and chunk writing; deflate through `miniz_oxide` |

**OCCT correspondence.** None: this is kern's own software rasteriser and PNG
encoder; it does not call OCCT's viewer, XCAF or any GPU API. Geometry comes
from `kern-topo` faces and mass properties.

**Data flow.** Called by `kern-cli render` and the MCP `render` tool (which
returns the PNG as image content). Front, top and right flat views share one
scale, hidden edges are dashed, and the caption states the overall size and
bounding box. A face that cannot be drawn is an error, and the drawing's
enclosed volume must agree with the exact volume before a PNG is returned.

## `kern-draw`

**Purpose.** Make exact 2D drawings of a solid for laser cutting or checking:
the outline of one planar face, a section at an axis-aligned plane, or a
top/front/side orthographic projection, written as DXF R12 or SVG.

**Main modules.**

| Module | Contents |
| --- | --- |
| `lib.rs` | drawing entry points (`face_near`, `face_outline`, `section`, `projection`), face/axis/view types, exact face area and boundary length, `DrawError` |
| `curve.rs` | exact 2D drawing curves (lines, circular arcs, ellipses; B-spline edges and general torus silhouettes become polylines) and exact area/length integration from the curve parameters |
| `project.rs` | orthographic projections: every B-rep edge projected exactly plus analytic silhouette curves for elementary surfaces; hidden curves classified by depth against the projected watertight kern mesh |
| `write.rs` | DXF R12 entities (`LINE`, `ARC`, `CIRCLE`, `ELLIPSE`, `POLYLINE`/`VERTEX`/`SEQEND`) and SVG lines and arcs, with visible curves on `outline` and hidden curves on `hidden` |

**OCCT correspondence.** None: the projection and the DXF/SVG writers are
kern's own, and hidden-line visibility uses the `kern-mesh` watertight mesh.

**Data flow.** Called only by `kern-script`'s `drawing.rs` for `kern-cli
drawing` and the MCP `drawing` tool, so both doors parse the request the same
way and return the same JSON and bytes. A non-planar face, a section plane
that misses the solid, or a shape that cannot be projected is a named refusal.

## `kern-cli`

**Purpose.** The `kern` executable: the command-line contract used by the
judge and by AI agents, plus self-teaching commands for recipe discovery and
batch operation.

**Main modules.**

| Module | Contents |
| --- | --- |
| `main.rs` | argument parsing, `--json`, `--help`/`help`, dispatch, fixed error output and exit codes 0/1/2 |
| `ops.rs` | `kern ops [--json]`: the full operation table read from `kern-script`, with parameters, units, examples and status (`build` or `refusal`) |
| `validate.rs` | `kern validate RECIPE.json`: parses and checks all recipe problems in one pass without building geometry |
| `batch.rs` | `kern batch RECIPE... | --list FILE [--timeout SECONDS]`: measures each recipe in its own short-lived worker process; a timeout (`timed_out: true`) or worker crash (`crashed: true`) becomes one `BAD_INPUT` JSON line and the rest continue |
| `drawing.rs` | `kern drawing`: parses the face/near/section/view request and calls the shared `kern-script` drawing answer |

**OCCT correspondence.** None; it is a thin front end over `kern-script`,
`kern-step`, `kern-mesh`, `kern-render` and `kern-topo`.

**Data flow.** Commands: `build` (STEP, STL or both), `run` (STEP), `measure`,
`inspect`, `check`, `mesh`, `read`, `render`, `drawing`, `ops`, `validate`,
`batch`, `help`. Every command except `help` accepts `--json` anywhere on the
command line and prints exactly one JSON object; text mode is the compact
human form. `run` and `build` are silent on success in text mode and report
bytes in `--json` mode. Output extensions are guarded so a command never
writes another command's format: `mesh --out FILE.stl` writes STL (ASCII up to
50,000 triangles, binary above; `--ascii`/`--binary` force one encoding) and
`mesh --out FILE.3mf` selects 3MF without `--format` (an explicit `--format`
wins; `--ascii`/`--binary` are refused for 3MF), while `mesh --out *.step`,
`build -o *.stl`/`*.3mf`, `build --stl *.step`/`*.stp`/`*.3mf` and `run --out
*.stl`/`*.3mf` are refused with a hint to the right command. Text reads drop a
leading UTF-8 byte-order mark, so BOM files from Notepad load as recipes, rules
and `batch --list` files. Errors are always the single JSON refusal line, with
exit code 1 for recipe/check failures and 2 for command-line misuse
(`BAD_INPUT`). Full examples are in [`AI-CLI.md`](AI-CLI.md).

## `kern-mcp`

**Purpose.** A stdio Model Context Protocol server so an assistant can drive
the whole loop (build, inspect, measure, check, render, export, import, draw)
as JSON-RPC tool calls without shelling out.

**Main modules.** A single `main.rs`: JSON-RPC 2.0 framing, one message per
line, `initialize` (protocol `2024-11-05`, tools capability, server name
`kern`, instructions), `tools/list`, `tools/call`, notifications without
`id` get no reply, diagnostics on stderr only.

**Tools.** Nine: `run_model`, `inspect`, `measure`, `check`, `render`,
`export` (STEP, STL or 3MF by extension; optional STL `encoding` `auto`,
`ascii` or `binary`), `import_step`, `drawing` (DXF or SVG),
`help`. `help` carries the recipe grammar, rule reference and design loop so an
assistant can learn the surface from the server. Refusals and bad arguments are
tool results with `isError: true` and the same JSON refusal line the CLI prints.

**OCCT correspondence.** None; same library calls as `kern-cli`. Tool
arguments and a recorded session are in [`mcp.md`](mcp.md).

## Cross-cutting contracts

- **Licence.** GNU LGPL 2.1 with the OCCT exception. Ported files name the OCCT
  file, the change and the date in their header; the licence texts are
  `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`.
- **Test judges.** `oracle/` is read-only and holds recipes and OCCT goldens;
  `cargo test` runs crate tests plus the cookbook test
  (`crates/kern-cli/tests/cookbook.rs`), the tutorial and `for-ai` doc tests,
  and STEP round trips. The 50-part benchmark lives in `../bench` beside the
  kernel; its latest result is `../bench/results/latest.md`.
- **Exactness rule.** Planes, cylinders, cones, spheres and tori stay exact
  through booleans, blends, shells, transforms and STEP I/O; a B-spline is only
  built where the geometry genuinely needs one (e.g. a traced intersection),
  and an unsupported case is refused rather than approximated.
- **One validation path.** `kern-script` builds and validates once, measures
  from the validated shape, and passes that shape to exporters. `kern-step`
  validates what it reads, and `kern-topo` validates every builder result, so
  no invalid shape reaches a file without an error.
