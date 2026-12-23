# Metric ISO threads M3..M12: kern vs FreeCAD

`tools/threads_probe.py` answers whether kern can build real metric bolts and
nuts from M3 through M12 and compares every case with FreeCAD 1.1.4 (OCCT
7.8.1) built from the same ISO 60-degree profile and helix.

## What kern already has

Kern already builds true helical threads: the `thread` recipe operation
(`crates/kern-topo/src/threads.rs`, documented in `docs/THREADS.md`) turns a
plain cylinder into an external ISO or square thread, or a plain tube's bore
into an internal thread.  It is not a stacked-ring or lathe-groove shortcut:
every flank is a helical `BSplineSurface` ribbon (the one documented B-spline
exception in the kernel), with exact planar ends and a cylindrical crest or
root land.  The base must be a plain cylinder (or tube) with parallel ends;
bolts with heads or nuts with other outer shapes are made by applying `thread`
to the plain blank first, then adding the head/hex as a separate operation.

No kernel change was needed for this item.  The probe adds the missing
evidence that the existing operation is right on the standard metric sizes
and finds one measurement artifact in the FreeCAD reference, described below.

## Matrix and FreeCAD reference

`evidence/threads/cases.json` has 18 cases:

- 9 coarse metric sizes M3, M3.5, M4, M5, M6, M7, M8, M10, M12, each with
  - an external bolt blank (major diameter as the cylinder diameter, 10 to
    30 mm long), and
  - an internal nut blank (outer diameter 2x the nominal diameter, 3 to 12 mm
    high, bore at the nominal diameter);
- ISO 261 coarse pitches 0.5, 0.6, 0.7, 0.8, 1.0, 1.0, 1.25, 1.5, 1.75 mm;
- ISO basic-profile depth `5H/8` (`H = sqrt(3)/2 * pitch`), right-hand, full
  thread over the whole length;
- both sides use the same triangular 60-degree profile and one continuous
  right-hand helix; the kern recipe is the `thread` operation and FreeCAD is
  `PartDesign::SubtractiveHelix` with 1.25 pitch of overrun beyond each end.

`fc-run` writes `evidence/threads/fc_refs.json` (volume, area, centroid,
tessellated centroid, inertia, face types, validity, closedness).  For every
case FreeCAD returns one valid closed solid with 1 cylinder/plane faces plus
B-spline flank faces (`BSplineSurface`, `Cylinder`, `Plane`); its volume is
within `2.8e-6` relative of the analytic axial-groove ideal.

### FreeCAD centroid artifact on fine helical bolts

FreeCAD's `Solid.CenterOfMass` (OCCT `BRepGProp`) returns an impossible
off-axis centroid for several fine-pitch bolts (M3: 0.043 mm radially, M3.5:
0.050 mm, M5: 0.072 mm, with corresponding asymmetric inertia).  Tessellating
the same FreeCAD shape at deflection 0.05 mm and integrating the mesh volume
and centroid independently gives a centroid on the axis (for M3:
`(-1.6e-6, 1.8e-6, 5.0000025)`), matching the symmetric geometry and kern's
centroid to 1e-5 mm.  The probe therefore records both `center` and
`mesh_center`; when the two FreeCAD values disagree radially by more than
0.005 mm, the comparison uses `mesh_center` and marks
`ref_center_gprop_anomaly: true` in `results.json`.  Volume, area and the
ideal-volume comparison never use the anomalous first moment.

FreeCAD builds its helix from a sketch on the XZ plane, so its groove phase is
a quarter turn (90 degrees) around the thread axis from kern's helix start.
The thread is a helical sweep, so volume and area are rotation invariant; the
comparison compares the kern centroid after a +90-degree rotation about Z.
All 18 cases agree after that rotation (worst residual 7.2e-4 mm, M12 bolt;
most are below 1e-5 mm).

## Results (18/18 OK, 0 WRONG)

| class | count |
|---|---:|
| OK (volume/area/centroid within 1e-4 relative and 1e-3 mm) | **18** |
| WRONG | **0** |
| REFUSED / CRASH / HANG | **0** |

Worst relative differences against FreeCAD over the 18 cases:

| metric | worst | case |
|---|---:|---|
| volume | `4.22e-6` | M5 bolt |
| area | `2.87e-6` | M5 bolt |
| centroid after 90-degree phase turn | `7.23e-4` mm | M12 bolt |
| volume vs exact axial-groove ideal | `6.99e-10` | M10 bolt |

The residual with FreeCAD is its degree-10 polynomial approximation of the
helix (about 2.6e-6 relative in the FreeCAD reference itself, documented in
`docs/THREADS.md`); kern's rational-ish degree-13 ribbon interpolation
matches the exact groove ideal to `7e-10` relative.  All 18 recipes build as
one valid solid with kern's exact mass cross-check.

## Reproduction

```powershell
python tools/threads_probe.py gen --out evidence/threads/cases.json
# On the PC (FreeCAD bundled Python, PYTHONPATH not required):
$env:PYTHONPATH = 'C:\Program Files\FreeCAD 1.1\bin;C:\Program Files\FreeCAD 1.1\lib'
& 'C:\Program Files\FreeCAD 1.1\bin\python.exe' -u tools/threads_probe.py fc-run `
  --cases evidence/threads/cases.json --out evidence/threads/fc_refs.json
python tools/threads_probe.py compare --cases evidence/threads/cases.json `
  --refs evidence/threads/fc_refs.json --kern target/release/kern.exe `
  --out evidence/threads/results.json
```

`fc_run` also inserts FreeCAD's `bin` and `lib` directories into `sys.path`
when `PYTHONPATH` is absent, so it works when invoked directly by FreeCAD's
Python.

---

# Meshing threaded solids (scorecard blocker 5)

## Root cause

A thread's flanks are B-spline ribbons, one per profile segment per turn,
degree 13 in the angle. The mesher located *every* point it asked about with
the global `BSplineSurface::project_point`: a sample grid over the whole patch,
Newton from each local minimum, and a sign-change search with bisection along
all four sides, thousands of degree-13 evaluations per query. It was called

- up to four times for each boundary point (chart choice, cut, unwrapping), and
- one to three times for each interior edge tested by the refinement (sagitta,
  then the normals at both ends),

on every ribbon, and again for each pass that tightens the mesh to the 0.1 %
volume target. The refinement itself was never running away: the triangle
counts are ordinary. Only the queries were expensive.

## Change (`crates/kern-mesh/src/face.rs`)

Each of those points already has a nearly known place on the patch.

- Boundary points are located once per face, by Gauss-Newton from the previous
  point on the loop. The result is used only if it lands on the point (1e-8
  relative), is well conditioned and is not on a side that may be a seam;
  otherwise the global search runs as before.
- Every chart point keeps its parameters. The middle of an edge is searched
  from the middle of its ends' parameters, and the normals are evaluated at
  the parameters directly.
- The local search returns the distance to a real point of the patch, so it is
  never below the exact distance. A search that goes astray can only split an
  edge that did not need it; it cannot leave a chord too far off.

The tolerances, the refinement rule and the triangulation are unchanged. Only
B-spline faces take the new path.

## Times

Whole `kern mesh` process (build, validation, mesh, file), wall clock, on the
second PC while other workers' builds ran on it, so single times are noisy.
"Before" is `main` at `66ae180d` (with worker 5's strip seeding, chart scaling
and binary STL); "after" is this branch with that `main` merged in.
Raw rows: `before.json` (60 s cap, STL only) and `after.json`.

| part | before, STL (s) | after, STL (s) | after, 0.2 mm / 15 deg (s) | after, 3MF (s) | triangles | mesh volume error |
|---|---:|---:|---:|---:|---:|---:|
| `ai2_threaded_rod` | > 60 | 1.7 | 1.7 | 1.7 | 18670 | 3.0e-04 |
| `r20_bottle_cap_thread_sleeve` | 10.9 | 0.8 | 0.8 | 0.7 | 4126 | 8.2e-04 |
| `r20_bottle_neck_thread` | 18.0 | 1.0 | 1.1 | 1.0 | 6510 | 6.4e-04 |
| `w22_thread_internal_coupling_long` | 20.1 | 1.3 | 1.5 | 1.3 | 8724 | 3.7e-04 |
| `w22_thread_internal_nut_sleeve` | 14.7 | 0.9 | 1.0 | 0.9 | 4526 | 5.4e-04 |
| `w22_thread_left_hand_spindle` | > 60 | 1.2 | 1.3 | 1.3 | 15646 | 4.6e-04 |
| `w22_thread_m10_bolt_shaft` | > 60 | 1.7 | 2.1 | 1.9 | 11174 | 6.2e-04 |
| `w22_thread_partial_length_shoulder` | 41.8 | 1.4 | 1.4 | 1.2 | 13336 | 8.1e-04 |
| `w22_thread_square_lead_screw` | 21.7 | 0.9 | 0.9 | 1.0 | 16834 | 4.9e-04 |
| `m20x60_rod` | > 60 | 1.4 | 1.3 | 1.3 | 18678 | 3.4e-04 |
| `m3x30_rod` | > 60 | 2.5 | 3.4 | 2.5 | 38630 | 6.1e-04 |
| `m8x100_rod` | > 60 | 5.1 | 4.6 | 4.7 | 61678 | 3.0e-04 |
| `m8x200_rod` | > 60 | 9.1 | 8.1 | 10.2 | 123118 | 2.9e-04 |
| `tr40x7_square` | 31.5 | 1.4 | 1.5 | 1.3 | 19270 | 3.1e-04 |

All 14 are watertight, and where the old build finished the triangle count is
the same.

The time grows linearly with the number of turns. `m8x200_rod` (160 turns) is a
deliberate stress part. Before the merge it took 10-16 s on the busy PC; with
worker 5's smaller meshes two runs gave 6.7-10.2 s over the three formats, a
good part of it build and mass integration (`kern measure` alone 3.7 s). It is
**at the 10 s limit**, not safely under it.

FreeCAD 1.1.4 reading kern's STEP (`fc_volumes.py`, all `isValid()`):

| part | FreeCAD volume | kern exact volume | relative |
|---|---:|---:|---:|
| `m8x30` (`ai2_threaded_rod`) | 1316.2844183921293 | 1316.2844179755436 | 3.2e-10 |
| `m8x100_rod` | 4387.614727996469 | 4387.6147265851605 | 3.2e-10 |
| `tr40x7_square` | 105596.78314635497 | 105596.78305724147 | 8.4e-10 |
| `m3x30_rod` | 183.43993626391037 | 183.43993620514675 | 3.2e-10 |

`bench.py` welds each STL at single precision and checks every directed edge
once each way; its volume is compared with `kern measure`.

## Other parts

`compare.py` meshed 702 non-threaded recipes (examples, rounds 20-29 and 31, AI round 2)
with `main` and with this branch. Triangle count and volume are the same on all
of them except two that hit the 30 s cap on `main` and now mesh:
`w22_vase_smooth_round_loft` (0.56 s) and `w27_pebble_paperweight` (0.46 s).
Lofts gain most, e.g. `w22_offset_circle_transition_loft` 24.9 s to 0.46 s and
`l05_smooth_circles_shifted_large_shrink` 17.0 s to 0.19 s. Total 318.5 s to
106.8 s. Rows in `compare.json` listed as slower are load on the PC: the best of
15 alternating runs is the same to within 4 ms for each.

Gear flanks (degree (1,1), every cell a parallelogram) keep `main`'s exact
closed-form `project_point`: a Newton step cannot see across their creases.
Twisted (bilinear) cells are not covered by that closed form and use the local
search (`w22_twisted_handle_bar` 1.9 s to 0.05 s).

## Not covered

- Fusing a head onto a thread is refused by the boolean, by name (`a b-spline
  surface operand is not supported in booleans yet`), before any meshing.
- `docs/limits.md` ("`kern mesh` on a threaded solid is slow") and
  `docs/V0.1-SCORECARD.md` blocker 5 still describe the old state; this branch
  does not edit limits.md.

## Reproduce

    python evidence/threads/bench.py target/release/kern.exe after.json
    python evidence/threads/compare.py OLD_KERN NEW_KERN compare.json
    cargo test --release -p kern-mesh --test threads
