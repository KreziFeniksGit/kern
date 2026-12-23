# Driving kern from the command line (AI guide)

The `kern` CLI needs no MCP server. Put `--json` anywhere on any command line
(before or after the command) and stdout is exactly one JSON object:
`{"ok":true,...}` on success, or the usual one-line error
`{"ok":false,"error":{...}}`. Exit codes are `0` success, `1` the recipe was
refused, a check rule failed, or a recipe/rules path cannot be read (JSON is
still printed), and `2` command-line misuse (missing or bad flag, missing
argument, unknown command: still `BAD_INPUT` JSON).

**Binary name.** The examples below write `kern` for a `kern` binary on your
`PATH`. From a source checkout, run `./target/release/kern` in bash or zsh, and
`.\target\release\kern.exe` (or `./target/release/kern`) in Windows PowerShell;
in an unzipped release, run `.\kern.exe` (`./kern.exe`) from the unzipped
folder. Only the binary prefix changes; every argument after it is the same.

**Read the error message, fix the recipe, rerun.** Never work around a refusal
by guessing geometry or editing files; the message names the operation, the
`line` when the recipe gives one, the code and what to do next.

Three commands make the CLI self-teaching: `kern ops` lists the whole recipe
language with one or more valid examples per operation (section 8), `kern validate`
reports every recipe problem in one pass without building geometry (section 9),
and `kern batch` measures many recipes, one short-lived worker process per
recipe (section 10).

## 1. Write the recipe

Save `washer.json` (the shipped `examples/parts/washer/washer.json`):

```json
{"ops": [
  {"id": "disc", "op": "cylinder", "radius": 10, "height": 2, "at": [0, 0, 0], "line": 1},
  {"id": "bore", "op": "cylinder", "radius": 4.5, "height": 6, "at": [0, 0, -2], "line": 2},
  {"id": "washer", "op": "cut", "base": "disc", "tools": ["bore"], "line": 3}
], "result": "washer"}
```

A recipe file may start with a UTF-8 byte-order mark (as Notepad writes); it
is accepted and dropped before the JSON is parsed. The same holds for rule
files passed to `kern check --rules`, for `kern validate`, and for a
`kern batch --list` file.

## 2. Measure

`kern measure examples/parts/washer/washer.json --json`

```json
{"ok":true,"result":"washer","volume":501.08402824757223,"area":683.2964021557804,"center":[-1.0864829715739622e-15,-3.563850712276363e-16,1.0],"inertia":[15230.86660860849,15230.866608608494,30127.677198385267,-6.64090162020843e-13,1.1218596595749725e-15,7.890880830166077e-14],"bbox":{"min":[-10.0,-10.0,0.0],"max":[10.0,10.0,2.0],"size":[20.0,20.0,2.0]}}
```

Fields: `ok`, `result`, `volume`, `area`, `center`, `inertia`, `bbox` (with
`min` and `max` corners and `size = max - min`, each `[x, y, z]` in mm). The
output is the same without `--json`. `kern measure FILE.step --json` measures
an existing STEP file instead of a recipe (its `result` is `"step"`). For face
and edge names (`inspect` section 3), use `kern inspect RECIPE.json --json`.

Recipe rules worth knowing: a `sweep` profile is drawn at the origin (0, 0, 0)
and `path[0]` moves it to the path start; `slot` `from` and `to` are the
centres of its semicircular ends (overall length = distance + width); omitting
`depth` on `hole` or `slot` cuts every solid wall along the ray, including the
far wall of a hollow shell; `fuse` and a pattern's `mode: "fuse"` add the whole
tool solid, including into hollow parts, and a later `cut` removes earlier
fused material inside its cutter (draw the cavity around bosses you keep);
all entries of one `hole` call must lie on one face region (`face` pins every
entry to that face, and separate faces, even coplanar ones, need separate
calls). `prism` and `revolve` outlines must be
simple closed planar polygons (no repeated corners, no crossing sides); a
`revolve` outline must also stay on one side of its axis (for the default z
axis, `x >= 0`, with `x = 0` touching the axis). A `cut`, `hole` or `slot`
whose tool misses the base is not an error: it leaves the part unchanged, so
compare `measure` volume and `bbox` against a hand formula after every boolean.
Only a tool that removes every point is refused (`EMPTY_RESULT`). `kern ops`
describes every field.

## 3. Inspect

`kern inspect examples/parts/washer/washer.json --json`

```json
{"area":683.2964021557804,"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0]},"edges":["washer.edge","disc.edge#2","washer.edge#2","washer.edge#3","disc.edge#3","bore.edge#3"],"faces":["disc.side","disc.bottom","disc.top","bore.side"],"history":[{"id":"disc","inputs":[],"line":1,"new_faces":3,"op":"cylinder"},{"id":"bore","inputs":[],"line":2,"new_faces":3,"op":"cylinder"},{"id":"washer","inputs":[{"id":"disc","kept":3,"total":3},{"id":"bore","kept":1,"total":3}],"line":3,"new_faces":0,"op":"cut"}],"line":3,"ok":true,"result":"washer","size":[20.0,20.0,2.0],"solids":1,"valid":true,"vertices":["disc.vertex","disc.vertex#2","washer.vertex","washer.vertex#2"],"volume":501.08402824757223}
```

Fields: `result`, `valid`, `solids`, `volume`, `area`, `faces` (names),
`edges` (names), `vertices` (names), `history` (one entry per operation: `op`,
`id`, `line`, `new_faces`, `inputs`), `size`, `bbox`. Use these names in
`check` rules and in `distance` rules.

The answer also has `face_list` and `edge_list`, left out of the example above.
Selectors take points, not names, and this is where the points come from: every
entry has `name`, `kind` and `near`, a point on that face or edge to copy into
`{"near": [x, y, z]}`. Faces add `area`, `outward` and `geometry`; edges add
`length`, `start`, `end`, `faces`, `angle_deg`, `convex` and `seam` (a `seam`
edge cannot be blended). To see the shape an operation reads, set `result` to
its `base` id and inspect that. One entry of each:

```json
{"area":250.54201412378615,"geometry":{"normal":[0.0,0.0,1.0],"origin":[0.0,0.0,2.0]},"kind":"plane","name":"disc.top","near":[7.971963848262639,1.3160579432889763,2.0],"outward":[0.0,0.0,1.0]}
{"angle_deg":90.0,"convex":true,"end":[4.5,1.102182119232618e-15,0.0],"faces":["disc.bottom","bore.side"],"kind":"circle","length":28.274333882308156,"name":"washer.edge#2","near":[-4.5,-5.51091059616309e-16,0.0],"seam":false,"start":[4.5,0.0,0.0]}
```

## 4. Check

`kern check examples/parts/washer/washer.json --rules examples/parts/washer/rules.json --json`

```json
{"area":683.2964021557804,"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0],"size":[20.0,20.0,2.0]},"center":[-1.0864829715739622e-15,-3.563850712276363e-16,1.0],"checks":{"failed":0,"failures":[],"passed":3,"total":3},"failed":0,"failures":[],"inertia":[15230.86660860849,15230.866608608494,30127.677198385267,-6.64090162020843e-13,1.1218596595749725e-15,7.890880830166077e-14],"ok":true,"passed":3,"result":"washer","rules":[{"limit":true,"measured":true,"name":"valid","passed":true},{"limit":{"count":1,"max":null,"min":null},"measured":1,"name":"solids","passed":true},{"limit":{"max":503.589448,"min":498.578608},"measured":501.08402824757223,"name":"volume","passed":true}],"summary":"OK 3 checks","total":3,"volume":501.08402824757223}
```

Fields: `result`, mass properties (`volume`, `area`, `center`, `inertia`,
`bbox` with `size`), `ok`, `passed`, `failed`, `total`, `checks` (the same
counts and failures), `rules` (each with `name`, `passed`, `measured`,
`limit`), `failures`, `summary`. If any rule fails, `ok` is `false` and the
exit code is `1`, with the same rule list and failure messages.

## 5. Run (STEP)

`kern run examples/parts/washer/washer.json --out washer.step --json`

```json
{"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0]},"bytes":4485,"edges":6,"faces":4,"file":"washer.step","format":"step","ok":true,"path":"washer.step","result":"washer","size":[20.0,20.0,2.0],"solids":1,"step":"washer.step","valid":true,"vertices":4}
```

Fields: `result`, `valid`, `format`, `path` (`file` and `step` repeat the same
written path), `bytes`, `solids`, `faces`, `edges`, `vertices`, `size`, `bbox`.
`run` writes STEP only: an `--out` path ending in `.stl` or `.3mf` is refused
(exit 2, `BAD_INPUT`) and names `kern mesh`. Every command that writes a file
refuses a path that ends in another known format (`.obj`, `.png`, `.json` and so
on, exit 1), so a file never holds something else than its name says.

## 6. Mesh (STL or 3MF)

`kern mesh examples/parts/washer/washer.json --out washer.stl --json`

```json
{"angle_deg":null,"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0]},"bytes":138251,"deflection":0.05,"edges":6,"encoding":"ascii","faces":4,"file":"washer.stl","format":"stl","max_edge":null,"mesh_vertices":278,"ok":true,"path":"washer.stl","result":"washer","size":[20.0,20.0,2.0],"solids":1,"triangles":556,"valid":true,"vertices":4,"volume_tolerance":0.001}
```

Fields: `result`, `valid`, `format`, `path` (`file` repeats the written path),
`bytes`, B-rep counts (`solids`, `faces`, `edges`, `vertices`), `size`, `bbox`,
`deflection` (mm, default 0.05 at printer scale, scaled with the bounding
diagonal below 10 mm or above 1000 mm), `angle_deg` and `max_edge` (the limits used,
`null` when unset), `mesh_vertices`, `triangles` (one STL facet each) and
`volume_tolerance` (`0.001`, the 0.1% volume guard). `encoding` is `ascii` or
`binary`, and is left out for 3MF: STL is ASCII up to 50,000 triangles and
binary above; `--ascii` or `--binary` forces one (give only one, STL only). Use `--deflection MM`,
`--angle DEG` and `--max-edge MM` to change the mesh limits; `--angle` bounds
the turn between neighbouring triangle normals and `--max-edge` the longest
triangle edge.

Add `--format 3mf` (or `--format=3mf`) to write a minimal millimetre 3MF
package instead: one mesh object, one build item, counter-clockwise outward
triangles and a deterministic stored ZIP; `format` in the reply is `"3mf"` and
the other fields are the same as STL. The `--out` extension also chooses the
format when `--format` is omitted: a path ending in `.3mf` (any ASCII case)
writes 3MF and a `.stl` path writes STL. An explicit `--format stl|3mf`
wins even over a `.3mf` path. `kern mesh` writes a mesh only: an `--out` path
ending in `.step` or `.stp` is refused (`BAD_INPUT`, exit 1) with a hint to
use `kern build`, and no file is written. The default meshing uses a 0.05 mm
deflection at printer scale (scaled with the bounding diagonal below 10 mm or
above 1000 mm), natural angle sampling, no max-edge limit and the 0.1% volume
guard; measured default deviation is below 0.02 mm on curved parts up to
100 mm. `kern build --stl` writes STL only, with the same
`--ascii` and `--binary` flags.

## 7. Render (PNG)

`kern render examples/parts/washer/washer.json --out washer.png --json`

```json
{"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0]},"bytes":33270,"format":"png","height":1098,"ok":true,"path":"washer.png","result":"washer","views":["top","front","right","isometric"],"width":1280}
```

Fields: `path`, `bytes`, `width`, `height`, `bbox`, `views` (top left, bottom
left, bottom right, top right).

`build RECIPE.json -o out.step [--stl out.stl] --json` writes one or both and
returns `step:{path,bytes}` and/or
`stl:{path,bytes,encoding,deflection,angle_deg,max_edge,triangles,mesh_vertices,volume_tolerance}`
plus `result`, `valid`, `solids`, `faces`, `edges`, `vertices`, `size` and
`bbox`. `-o`/`--out` writes STEP only, so a `.stl` or `.3mf` path there is
refused (`BAD_INPUT`, exit 1) with a hint to use `--stl` or `kern mesh`;
`--stl` writes STL only, so a `.step`, `.stp` or `.3mf` path there is
refused (`BAD_INPUT`, exit 1) with a hint to use `-o` or `kern mesh`. A
refused build writes no file.

`read FILE.step --out out.step --json` returns `input`, `path` (`file` and
`step` repeat the written path), `bytes`, `format`, `valid`, `volume`, `area`,
`solids`, `faces`, `edges`, `vertices`, `size` and `bbox`, for example:

```json
{"area":683.2964021557801,"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0]},"bytes":4442,"edges":6,"faces":4,"file":"washer2.step","format":"step","input":"washer.step","ok":true,"path":"washer2.step","size":[20.0,20.0,2.0],"solids":1,"step":"washer2.step","valid":true,"vertices":4,"volume":501.084028247572}
```

## 8. Learn the recipe language (`ops`)

`kern ops` prints every operation the recipe parser accepts, each parameter's
name, type, required/optional status, units and one-line meaning, and one or
more minimal valid recipes per operation (for example `sweep` shows a straight
square profile and a round tube bent along an arc, and `fuse` shows the
fuse-solid-then-cut-bore pattern). `kern ops --json` returns the same table as
one JSON object. The table is read from the parser's own operation list
(`OPERATIONS` in `kern-script`), and a test fails if the parser has an operation
or field with no description, so the list cannot go stale.

`kern ops` (excerpt; every operation follows in this form with its example,
and an operation with a second recipe prints another `example:` line):

```text
Recipe operations: 28 total (27 build, 1 named refusals)
Every op is an object with "id" (unique name) and "op" (the operation name), and may carry "line" (script line echoed in errors).

Common fields:
  id           string                         required name         unique name for this shape; later operations and `result` refer to it
  line         integer                        optional line number  script line echoed in errors when given; when omitted, errors have no "line" key (not 0)

box — Axis-aligned box with a corner at `at` and the given sizes.
  size         [number, number, number]       required mm           width along x, depth along y and height along z; each > 0
  at           [number, number, number]       optional mm           corner of the box with the smallest x, y and z (default [0, 0, 0])
  example: {"ops":[{"id":"block","op":"box","size":[20,20,10]}],"result":"block"}
```

The 28 operations are 27 building operations plus `knurl`, which
the parser accepts and `measure`/`run` refuse by name with `NOT_IMPLEMENTED`
(status `refusal` in the JSON). `kern ops --json` has top-level fields `ok`,
`total` (28), `build` (27), `refused` (1), `common_parameters`,
`selector_fields` and `ops`. Each `ops` entry has `op`, `status` (`build` or
`refusal`), `summary`, `parameters` (each with `name`, `type`, `required`,
`units`, `meaning`, and `default` when optional with a default), a complete
`example` recipe, and `examples` (a list containing `example` and any further
recipes, so `examples[0] == example`). The real `ops[0]` entry from
`kern ops --json`, pretty-printed for reading (the command itself prints the
whole object on one line):

```json
{
  "example": {
    "ops": [{"id": "block", "op": "box", "size": [20, 20, 10]}],
    "result": "block"
  },
  "examples": [
    {
      "ops": [{"id": "block", "op": "box", "size": [20, 20, 10]}],
      "result": "block"
    }
  ],
  "op": "box",
  "parameters": [
    {
      "meaning": "width along x, depth along y and height along z; each > 0",
      "name": "size",
      "required": true,
      "type": "[number, number, number]",
      "units": "mm"
    },
    {
      "default": [0, 0, 0],
      "meaning": "corner of the box with the smallest x, y and z",
      "name": "at",
      "required": false,
      "type": "[number, number, number]",
      "units": "mm"
    }
  ],
  "status": "build",
  "summary": "Axis-aligned box with a corner at `at` and the given sizes."
}
```

## 9. Validate before building (`validate`)

`kern validate RECIPE.json [--json]` parses and type-checks a recipe and
reports every problem in one pass instead of stopping at the first. Example
`broken.json`:

```json
{"ops": [
  {"id": "plate", "line": 1, "op": "box", "size": [40, 30, 5], "radus": 2},
  {"id": "hole", "line": 2, "op": "hole", "base": "plate", "diameter": -4, "at": [20, 15, 5]},
  {"id": "slot", "line": 3, "op": "slot", "base": "plate", "from": [10, 15, 5], "to": "far", "width": 6, "depth": 2},
  {"id": "finish", "line": 4, "op": "chamfer", "base": "slot", "distance": 1, "edges": [{"near": [40, 30, 2.5]}]}
], "result": "finish"}
```

`kern validate broken.json` (exit code 1):

```text
3 problems:
- line 1, op 'plate', BAD_INPUT: the 'plate' (box) has a field 'radus' that it does not use. Its fields are 'size', 'at'. Check the spelling: an unknown field would otherwise be ignored, and the part would come out different.
  hint: Remove 'radus' or fix its spelling. Run 'kern ops --json' for the fields 'box' accepts.
- line 2, op 'hole', BAD_INPUT: the 'hole' diameter must be a finite number greater than zero.
  hint: Fix the value or field named in the message, then run 'kern validate' again. 'kern ops --json' lists each field's type, units and meaning.
- line 3, op 'slot', BAD_INPUT: the 'slot' (slot): 'to' must be three numbers [x, y, z], not the string 'far'.
  hint: Fix the field named in the message. 'kern ops --json' lists the fields, types and units of 'slot'.
```

`kern validate broken.json --json` (same exit code 1):

```json
{"ok":false,"problems":[{"code":"BAD_INPUT","hint":"Remove 'radus' or fix its spelling. Run 'kern ops --json' for the fields 'box' accepts.","line":1,"message":"the 'plate' (box) has a field 'radus' that it does not use. Its fields are 'size', 'at'. Check the spelling: an unknown field would otherwise be ignored, and the part would come out different.","op":"plate"},{"code":"BAD_INPUT","hint":"Fix the value or field named in the message, then run 'kern validate' again. 'kern ops --json' lists each field's type, units and meaning.","line":2,"message":"the 'hole' diameter must be a finite number greater than zero.","op":"hole"},{"code":"BAD_INPUT","hint":"Fix the field named in the message. 'kern ops --json' lists the fields, types and units of 'slot'.","line":3,"message":"the 'slot' (slot): 'to' must be three numbers [x, y, z], not the string 'far'.","op":"slot"}]}
```

A valid recipe prints `OK: recipe is valid (no problems)` and exits 0; with
`--json` it prints `{"ok":true,"problems":[]}`. If that recipe builds a result
with more than one separate solid (for example a box fused with another box
that only touches it along an edge, or a cut that splits a body in two),
`validate` still exits 0 because print-in-place parts are intentional, and
adds a warning naming the number of separate solids: the text output gains a
`warning: the result has 2 separate solids: ...` line after the OK line, and
`--json` gains `"warnings": ["..."]`. A one-solid result has no `warnings`
key. The same `warnings` list appears in the `--json` replies of `run`,
`inspect`, `check`, `build`, `mesh`, `read` and in the MCP tools that share
them, only when the result has more than one solid. Every problem has `op`, `code`,
`message` and `hint`, plus `line` when it belongs to a recipe line
(document-level problems such as a missing `result` or a bad file omit `line`).
Validation covers JSON syntax, unknown fields and
unknown operations, wrong or missing field types, `params` and expressions,
empty or duplicate ids, earlier-id references and `result`, and the same value
rules the parser checks (for example a `rotate` `angle_deg` outside -3600 to
3600 degrees is `BAD_INPUT`, because `sin`/`cos` of a huge angle cannot place
the part accurately).

Numeric values are also checked against a sane range before any geometry is
built, and both `validate` and `measure` refuse an out-of-range value with
`BAD_INPUT` naming the operation, the field and the allowed range: lengths and
extents must be finite and between `1e-6` and `1e6` mm (a non-zero extent
smaller than `1e-6` mm is refused, and so is a length or coordinate near
`1e300` mm); coordinates and vector offsets must be between `-1e6` and `1e6`
mm; a scale `factor` must be between `1e-6` and `1e6`; and angles stay within
each operation's limit (`rotate` and `sweep` `twist_deg` -3600 to 3600,
`revolve` up to 360, `polar` -360 to 360, `chamfer` 0 to 90, `countersink` 0
to 180, gear `pressure_angle_deg` 0 to 45 degrees). A value that is not finite
(such as an expression `1e300 * 1e300` or `1/0`) is refused the same way with
the field and range in the message. A very long string in a numeric field is
shortened to its first 60 characters followed by `...` in the refusal instead
of being echoed whole. Zero and negative lengths keep their operation-specific
rules and messages (for example a `hole` `diameter` of `-4` still says it
must be greater than zero).

Validation itself is static, so geometry-dependent
failures such as a selector point matching no edge pass `validate` and are
reported by `measure`/`run` (`SELECTOR_NO_MATCH`). Only when the static pass
finds no problem does `validate` build the recipe, and only to count the
solids for the warning above; a build refusal adds no warning and stays the
job of `measure`/`run`. Some value checks also run
only when geometry is built: `validate` accepts a `box` `size` or `cylinder`
`height` that is zero or negative, a `revolve` `angle_deg` of zero, a `shell`
thickness that does not fit, a non-planar or self-crossing polygon, a `revolve`
polygon crossing the axis, a fillet radius too large for its faces, and a cut
that would remove the whole solid; `measure` or `run` refuses each with
`BAD_INPUT` or `EMPTY_RESULT` naming the field and the rule. When values matter,
run `measure` as well as `validate` before building. An unreadable file is one
problem with exit 1; bad command-line use exits 2.

## 10. Measure many recipes (`batch`)

`kern batch RECIPE1 RECIPE2 ... [--timeout SECONDS]` (or `--list FILE`) runs
`measure` on many recipes, **one short-lived worker process per recipe**
(`kern measure RECIPE --json`). It prints one JSON line per recipe in the
given order (direct arguments first, then entries from `--list`), one object
per line and nothing on stderr, whether it succeeded or failed. A failing,
timed-out or crashed recipe never stops the remaining recipes. Example:

`kern batch examples/parts/washer/washer.json examples/parts/standoff/standoff.json`

```json
{"area":683.2964021557804,"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0],"size":[20.0,20.0,2.0]},"center":[-1.0864829715739622e-15,-1.7890519019760696e-16,0.9999999999999998],"inertia":[15230.866608608492,15230.866608608492,30127.677198385267,-6.397225013537968e-13,-1.1814902238188208e-13,1.914950661023357e-13],"ok":true,"recipe":"examples/parts/washer/washer.json","result":"washer","volume":501.08402824757223}
{"area":404.57430192929354,"bbox":{"max":[3.2,3.2,12.0],"min":[-3.2,-3.2,0.0],"size":[6.4,6.4,12.0]},"center":[-2.6906367526071686e-16,-8.910933244765871e-18,6.000000000000001],"inertia":[4555.137502587047,4555.137502587047,1881.093318145553,-5.979986014938571e-14,3.243768093644219e-14,-4.359593044338941e-15],"ok":true,"recipe":"examples/parts/standoff/standoff.json","result":"standoff","volume":301.2159036261894}
```

A success line carries `ok`, `recipe` and the same fields as `kern measure`
(`result`, `volume`, `area`, `center`, `inertia`, `bbox`). A failing recipe prints an
`ok:false` line with the usual error object and does not stop the remaining
recipes; for a `broken.json` reading a missing `plate` at line 2:

```json
{"error":{"code":"UNKNOWN_REFERENCE","line":2,"message":"'part' reads 'plate', but no earlier operation made it. Write the recipe top to bottom, so that every shape is built before it is used. This is the first operation, so there is nothing to read yet.","op":"part"},"ok":false,"recipe":"broken.json"}
```

`--timeout SECONDS` (a positive finite number; fractions are allowed) kills a
worker that runs longer than the limit and reports that recipe as a timeout
line with a top-level `"timed_out": true` and `error.code` `BAD_INPUT`; the
rest keep running:

```json
{"error":{"code":"BAD_INPUT","message":"the recipe timed out after 0.5 s (kern batch --timeout); raise --timeout or simplify the recipe.","op":""},"ok":false,"recipe":"slow.json","timed_out":true}
```

A worker that dies without printing a JSON line (crash, abort, access
violation) becomes a crash line with a top-level `"crashed": true` and
`error.code` `BAD_INPUT`; the message names the worker exit code and the rest
keep running:

```json
{"crashed":true,"error":{"code":"BAD_INPUT","message":"the measure worker for 'crashme.json' ended without a JSON reply (exit code: 0xc0000409); the recipe may have crashed the kernel. The other recipes were still measured.","op":""},"ok":false,"recipe":"crashme.json"}
```

Both batch-level failures use `BAD_INPUT` because the error-code set is fixed
and has no separate timeout or crash code; the machine-readable distinction is
the top-level `timed_out: true` / `crashed: true` boolean, which an ordinary
recipe refusal never carries. A worker that exits nonzero but prints a normal
`{"ok":false,"error":{...}}` line is an ordinary recipe refusal and keeps its
error object. `--list FILE` reads one recipe path per line; blank lines and
lines starting with `#` are skipped, relative paths resolve from the list
file's folder, and a leading UTF-8 BOM is accepted. The output is already JSON
lines, so `--json` changes nothing (it is accepted anywhere). Exit code is 0
when every recipe measured, 1 when any failed (refusal, timeout or crash), and
2 for command-line misuse with one error line and no recipe lines (no recipes,
empty `--list`, unknown option, missing value, repeated `--list` or
`--timeout`, or a `--timeout` that is missing, zero, negative, NaN, infinite
or not a number).

## Error codes and remedies

| code | meaning | remedy |
| --- | --- | --- |
| `BAD_INPUT` | Malformed recipe/rule file or command line: bad JSON, missing or wrong-typed field, bad number, unreadable path, bad flag. In `kern batch`, a timeout or worker crash line also uses `BAD_INPUT` and adds top-level `timed_out: true` or `crashed: true`. | Read the message; it names the field, path or flag. Fix the JSON or command line and rerun (command-line misuse exits 2). |
| `UNKNOWN_REFERENCE` | `base`, `tools`, `tool` or `result` names an id no earlier operation built. | Fix the id or move the operation after its operand; the message lists what exists. |
| `SELECTOR_NO_MATCH` | A `near` point is not on the edge or face it should select. | The message names the selector (`edges[1].near`) and the `near` points of the closest edges: copy the one you meant, or take it from `inspect --json` (`edge_list`, `face_list`); never guess coordinates. |
| `SELECTOR_AMBIGUOUS` | The `near` point lies on a corner or shared boundary, matching more than one entity. | Copy one of the `near` points the message lists; do not use a corner. |
| `EMPTY_RESULT` | The operation removes every point, leaving no solid. | Move or shrink the tool (or enlarge the base) so material remains. |
| `FILLET_TOO_LARGE` | The fillet radius or chamfer distance does not fit the neighbouring faces. | Use the size after "Tried here:" in the message: that one was built on your edges. Without it, reduce `radius`/`distance` (usually below half the narrowest face width beside the selected edges), run `inspect` to confirm which edges and faces the selector chose, or move the feature that is too close. |
| `BLEND_FAILED` | Reserved for a blend that exists but cannot be computed. | This build emits `NOT_IMPLEMENTED` instead; use a supported blend or report the gap. |
| `BOOLEAN_FAILED` | Reserved for a boolean that exists but cannot be computed. | This build emits `NOT_IMPLEMENTED` naming the operands; use a supported construction or report the gap. |
| `INVALID_RESULT` | The built shape is not a valid closed solid, so no file is written. | Fix the geometry or operation named in the message and rerun. |
| `NOT_IMPLEMENTED` | The operation is understood but this build cannot do it correctly. | Do not approximate or weaken the part: use a supported construction, read `docs/limits.md`, or report the gap. |
