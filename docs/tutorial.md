# kern tutorial: from an idea to a printable part

This page is for someone with a 3D printer who wants a part with exact
dimensions and does not want to learn a GUI CAD program. A kern part is a
short JSON recipe: you write the dimensions, kern builds an exact solid, and it
writes STEP for CAD or STL for your slicer.

Every `kern ...` command on this page is run by
`crates/kern-cli/tests/tutorial.rs`, so the page cannot drift away from the
program. The recipes are written into `tutorial_out/`, which git ignores.

Units are millimetres and degrees throughout. `+Z` is up. A box's `at` is its
minimum corner; a cylinder's `at` is the centre of its base circle.

## Install

With the release zip, no build is needed: unzip
`kern-0.1.0-windows-x64.zip`, open a terminal in the unzipped
`kern-0.1.0` folder (it contains `kern.exe`, `docs` and `examples`) and run
`.kern.exe --version` (PowerShell) or `./kern.exe --version`. In the
commands on this page, type `.kern.exe` instead of `kern` (or add the folder
to `PATH`).

From source you need Rust 1.85 or newer (<https://rustup.rs>). From the
repository root:

```text
cargo build --release -j 4
```

That writes the binary to `target/release/kern` (`target\release\kern.exe` on
Windows). This page writes `kern`; if it is not on your PATH, type the full
path instead. The test that runs this page uses the binary that build produced.

```console
kern --version
```

Make a folder for the examples. On Windows:

```text
mkdir tutorial_out
```

On macOS or Linux use `mkdir -p tutorial_out`.

## Your first part: a 60 x 40 x 5 mm plate

Save this as `tutorial_out/plate.json`. `line` is the line number an error
message would point at; it is bookkeeping. `result` names the operation whose
shape you want, so it must match an `id`.

<!-- file: tutorial_out/plate.json -->
```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [60, 40, 5], "line": 1}
  ],
  "result": "plate"
}
```

Build it:

```console
kern build tutorial_out/plate.json -o tutorial_out/plate.step
```

`build` prints nothing on success and writes a STEP file. `kern run` is the
same command under the name the automated judge uses:

```console
kern run tutorial_out/plate.json --out tutorial_out/plate_run.step
```

Ask for the exact numbers:

```console
kern measure tutorial_out/plate.json
```

The volume is `12000.000` mm³ and the area is `5800.000` mm², as a 60 x 40 x 5
box should be. The line also carries the centre of mass, the inertia tensor and
`bbox` (`min`, `max` and `size`, each `[x, y, z]` in mm).

`inspect` is how you learn the names and points a fillet or chamfer needs:

```console
kern inspect tutorial_out/plate.json
```

It prints the six faces (`plate.zmin`, `plate.zmax`, `plate.xmin`,
`plate.xmax`, `plate.ymin`, `plate.ymax`), the edges and vertices, and the
history of every operation. Look at the part without a CAD program:

```console
kern render tutorial_out/plate.json --out tutorial_out/plate.png
```

The PNG has top, front, right and isometric views and a caption with the
bounding size.

## Round the corners: fillet

A fillet selects edges by a point **near** each edge, not by an index. The four
vertical corner edges of the plate run from z=0 to z=5; the point halfway up
the corner at x=60, y=0 is `[60, 0, 2.5]`.

<!-- file: tutorial_out/rounded.json -->
```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [60, 40, 5], "line": 1},
    {"id": "rounded", "op": "fillet", "base": "plate", "radius": 4,
     "edges": [
       {"near": [60, 0, 2.5]},
       {"near": [60, 40, 2.5]},
       {"near": [0, 40, 2.5]},
       {"near": [0, 0, 2.5]}
     ],
     "line": 2}
  ],
  "result": "rounded"
}
```

```console
kern build tutorial_out/rounded.json -o tutorial_out/rounded.step
kern measure tutorial_out/rounded.json
```

The four corners are now 4 mm radius arcs, and the part is a little lighter:
`11931.327` mm³.

## Drill a hole: cut

A hole is a cylinder subtracted from the body. Make the cylinder longer than
the plate and start it below the bottom face: a cutter that ends exactly on a
face is a coincident-face headache in any kernel, and one that overshoots by a
millimetre or two is not.

<!-- file: tutorial_out/bracket.json -->
```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [60, 40, 5], "line": 1},
    {"id": "rounded", "op": "fillet", "base": "plate", "radius": 4,
     "edges": [
       {"near": [60, 0, 2.5]},
       {"near": [60, 40, 2.5]},
       {"near": [0, 40, 2.5]},
       {"near": [0, 0, 2.5]}
     ],
     "line": 2},
    {"id": "hole", "op": "cylinder", "radius": 5, "height": 11,
     "at": [30, 20, -3], "line": 3},
    {"id": "bracket", "op": "cut", "base": "rounded", "tools": ["hole"],
     "line": 4}
  ],
  "result": "bracket"
}
```

```console
kern build tutorial_out/bracket.json -o tutorial_out/bracket.step
kern measure tutorial_out/bracket.json
kern inspect tutorial_out/bracket.json
```

The hole removes 157.08 mm³, leaving `11538.628` mm³. `inspect` now reports 11
faces: the six original planes, four fillet cylinders and the hole's side.
`cut` takes a list of tools, so several holes are one operation.

## Keep the numbers honest: check

A rules file states what the part must satisfy, so a later edit cannot silently
change it. Save this as `tutorial_out/bracket_rules.json`:

<!-- file: tutorial_out/bracket_rules.json -->
```json
{
  "rules": [
    {"type": "valid"},
    {"type": "solids", "count": 1},
    {"type": "volume", "min": 11000, "max": 12000}
  ]
}
```

```console
kern check tutorial_out/bracket.json --rules tutorial_out/bracket_rules.json
```

It prints `OK 3 checks` and exits 0. A rule that fails prints the measured
value and exits 1. The rule types are in `docs/for-ai.md`.

## Export STL for the slicer

```console
kern mesh tutorial_out/bracket.json --out tutorial_out/bracket.stl --deflection 0.05
```

The STL is in millimetres, with the part sitting on z=0, so it imports upright
into Cura, PrusaSlicer or Bambu Studio. STL is ASCII up to 50,000 triangles
(this bracket is far below that) and binary above, so large parts stay small;
add `--ascii` or `--binary` to force one encoding. For a 3MF package instead,
write a `.3mf` path:
`kern mesh tutorial_out/bracket.json --out tutorial_out/bracket.3mf`
(or add `--format 3mf`). `--deflection 0.05` is the
default and the largest distance between a triangle and the true surface: five
times finer than a 0.4 mm nozzle can show. Raise it to 0.2 for a rough draft;
lower it only if a curved face looks faceted in the slicer preview.

`kern build` can write both files from one build, which is faster than two
commands:

```console
kern build tutorial_out/bracket.json -o tutorial_out/bracket.step --stl tutorial_out/bracket.stl
```

## Import a STEP from FreeCAD

kern reads one closed solid made of planes, cylinders, cones, spheres, tori
and B-spline faces. In FreeCAD, select the body, then **File > Export** and
choose STEP with the AP214 schema; a shell or a surface model is refused by
name instead of being approximated.

```console
kern read tutorial_out/plate.step --out tutorial_out/plate_roundtrip.step
```

The test runs this on the STEP file the page just built, which is the same
format FreeCAD writes: read it, check that it is a closed solid and write it
again. A file kern cannot use produces one JSON line with code
`NOT_IMPLEMENTED` and the surface name; the fix is to export the solid, not the
sketch or the face.

## Common refusals and fixes

Every refusal is one JSON line with `ok: false`, the failing operation, the
recipe line when the op carries one (the `line` key is omitted otherwise), a
stable `code`, and a message written to be read. Exit code 1 means the
kernel refused or could not read the recipe file; exit code 2 means the command
line itself was wrong (a missing argument, an unknown flag).

| Code | What happened | Fix |
| --- | --- | --- |
| `SELECTOR_AMBIGUOUS` | A `near` point sits on a corner, where three edges meet. | Pick a point halfway along the one edge you mean. |
| `FILLET_TOO_LARGE` | The radius does not fit between the faces beside the edge. | Use a smaller radius; on a 40 mm side the limit is 20 mm. |
| `NOT_IMPLEMENTED` | The recipe asks for something this build refuses by name, such as a true diamond `knurl` or a thread on a base that is not one plain cylinder or coaxial tube. | Use `thread` on the plain shaft or tube, or cut a polar pattern of V-grooves; the message names the alternative. |
| `UNKNOWN_REFERENCE` | `result` or `base` names an id that no operation makes. | Make `result` equal an operation's `id`; the message lists the ids that exist. |
| `BAD_INPUT` | The JSON, a field or the file itself is wrong. | Read the message: it names the field and often quotes the expected shape. |

Three of these, run for real. The first tries to round a corner by pointing at
the corner itself:

<!-- file: tutorial_out/ambiguous.json -->
```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [60, 40, 5], "line": 1},
    {"id": "soft", "op": "fillet", "base": "plate", "radius": 1,
     "edges": [{"near": [0, 0, 5]}], "line": 2}
  ],
  "result": "soft"
}
```

```console fail SELECTOR_AMBIGUOUS
kern build tutorial_out/ambiguous.json -o tutorial_out/ambiguous.step
```

The fix is a point in the middle of the top front edge, `[30, 0, 5]`, which
rounds that one edge and leaves the corners sharp:

<!-- file: tutorial_out/soft_edge.json -->
```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [60, 40, 5], "line": 1},
    {"id": "soft", "op": "fillet", "base": "plate", "radius": 1,
     "edges": [{"near": [30, 0, 5]}], "line": 2}
  ],
  "result": "soft"
}
```

```console
kern build tutorial_out/soft_edge.json -o tutorial_out/soft_edge.step
```

A radius of 21 mm does not fit on a 40 mm wide plate; the message names the
radius and the faces:

<!-- file: tutorial_out/too_big.json -->
```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [60, 40, 5], "line": 1},
    {"id": "rounded", "op": "fillet", "base": "plate", "radius": 21,
     "edges": [
       {"near": [60, 0, 2.5]},
       {"near": [60, 40, 2.5]},
       {"near": [0, 40, 2.5]},
       {"near": [0, 0, 2.5]}
     ],
     "line": 2}
  ],
  "result": "rounded"
}
```

```console fail FILLET_TOO_LARGE
kern build tutorial_out/too_big.json -o tutorial_out/too_big.step
```

A true diamond knurl is refused, not approximated:

<!-- file: tutorial_out/knurl.json -->
```json
{
  "ops": [
    {"id": "knob", "op": "cylinder", "radius": 10, "height": 10, "line": 1},
    {"id": "knurled", "op": "knurl", "base": "knob", "line": 2}
  ],
  "result": "knurled"
}
```

```console fail NOT_IMPLEMENTED
kern build tutorial_out/knurl.json -o tutorial_out/knurl.step
```

And a `result` that names nothing:

<!-- file: tutorial_out/wrong_result.json -->
```json
{
  "ops": [
    {"id": "plate", "op": "box", "size": [60, 40, 5], "line": 1}
  ],
  "result": "part"
}
```

```console fail UNKNOWN_REFERENCE
kern build tutorial_out/wrong_result.json -o tutorial_out/wrong_result.step
```

## Where to go next

- `docs/for-ai.md` is the full language reference: every operation, every
  selector, every rule and every error code.
- `docs/limits.md` says what is refused on purpose and which alternative to
  use, so a refusal is never a mystery.
- `examples/parts/` has 31 complete printable parts with their rules files;
  `kern check` on one is a good way to see a real design.
- `kern help` lists every command and `kern help build` prints the flags
  without leaving the terminal.

```console
kern help
kern help build
```
