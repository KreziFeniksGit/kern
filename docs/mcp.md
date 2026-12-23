# MCP server

`kern-mcp` lets an agent drive the kernel directly: build a recipe, inspect the
faces and edges, check it against rules, measure it, export STEP, STL or 3MF,
read an existing STEP solid, write a 2D drawing as DXF or SVG, or look at a
picture of it, without shelling out and parsing files.

    target/release/kern-mcp

On Windows the binary is `target\release\kern-mcp.exe`; in the release zip it is
`kern-mcp.exe` in the unzipped root, beside `kern.exe`. It is a stdio server:
the client starts it and speaks JSON-RPC 2.0 over stdin/stdout, one message per
line, which is the MCP stdio transport. Nothing but protocol replies is written
to stdout; diagnostics go to stderr. A message without an `id` is a
notification and gets no reply.

The three client configs (Claude Code, Claude Desktop and opencode) are in the
[README](../README.md#connect-an-assistant-mcp), with the config file each one
reads and the absolute path it needs.

The `initialize` reply declares protocol version `2024-11-05`, the `tools`
capability and the server name `kern`, and its `instructions` summarise the
loop below. Every tool's description says what it answers and what to do next;
the `help` tool carries the details, so an agent never has to read the source.

## Tools

Nine tools, and every one that builds a recipe refuses an invalid solid before
any number or file appears. When a built result has more than one separate
solid (a print-in-place part, or boxes that only touch along an edge), the
`run_model`, `inspect`, `check`, `export` and `import_step` answers add a
`"warnings"` list naming the number of separate solids; `check` also appends
the same `warning: ...` line to its text `summary`. The result is still valid
and the call does not fail; a one-solid result has no `warnings` key. Bulk
recipe checking without an MCP tool is `kern validate` on the command line,
which prints the same warning and still exits 0.

### `run_model`

Arguments: `recipe` (the recipe JSON object itself, or its text) or `recipe_path`
(a file), and optional `step_out` (where to write STEP). The answer is one JSON
line:

    {"ok":true,"result":"a","valid":true,"solids":1,"faces":6,"edges":12,
     "vertices":8,"size":[10,20,30],
     "bbox":{"min":[0,0,0],"max":[10,20,30]}}

with `"step"` added when `step_out` was given.

### `inspect`

Arguments: `recipe`/`recipe_path`, and `what`: `"summary"`, `"faces"`,
`"edges"` or `"all"` (the default). The answer is the `run_model` summary plus
`face_list` and/or `edge_list`. Every item carries a `near` array that is the
selector input for the blend and shell operations:

    {"name":"cap.edge#2","kind":"circle","length":75.398,
     "near":[-12,0,8],"start":[12,0,8],"end":[12,0,8],
     "faces":["cap.side","cap.top"],"seam":false,
     "angle_deg":90.0,"convex":true}

A face item carries `name`, `kind`, exact `area`, `outward` (unit normal),
`near` and surface `geometry` (origin/axis/radius/etc.). The `name` is the
recipe-history name of the entity (`plate.zmax`, `hole.side`, `f.cylinder`),
with `#2`, `#3` added when one operation makes several alike. Lengths and areas
are exact B-rep integrals, not mesh approximations.

To select an entity in a recipe, copy its `near` array into the operation:

    {"op":"fillet","base":"cap","radius":3,"edges":[{"near":[-12,0,8]}]}

The kernel selects the entity the point lies on. A point in mid-air selects
nothing; a point on a corner or a seam belongs to more than one entity and
selects none, and the refusal says exactly that and points back at `inspect`.

A selector may instead name more than one edge at once:

    {"face":[x, y, z]}    every real edge of that face (fillet and chamfer),
                          or the face itself (a shell's `open_faces`)
    {"all_edges":true}    every real edge of the shape (fillet and chamfer)

Seams are skipped: they are where a periodic surface's parameter wraps, not
edges of the solid, so OCCT's face selection does not blend them either.

A chamfer can cut a different distance on each of the two faces beside the
edge, or take one distance and an angle from a reference face:

    {"op":"chamfer","base":"plate","distance":1,"distance2":2,
     "edges":[{"near":[20,0,3],"reference":[20,15,3]}]}
    {"op":"chamfer","base":"plate","distance":1,"angle_deg":30,
     "edges":[{"face":[20,15,3]}]}

`distance` and `angle_deg` are measured from the reference face; with a
`face` selector that face is the reference. With `near`, add `reference`: a
point on one of the edge's two faces. `distance2` and `angle_deg` are
mutually exclusive; the angle must be between 0 and 90 degrees, and the
distance on the other face is solved exactly from it, as OCCT does. The
first distance of a two-distance chamfer is measured on the reference face.

### `measure`

Arguments: `recipe`/`recipe_path`, or `path` to measure an existing STEP file
or a recipe file instead (with `path` a recipe answers under its own result
name and a STEP file under `"result":"step"`). The answer is one JSON line with
the exact B-rep volume, area, centre of mass, inertia and bounding box
(`bbox`: `min` and `max` corners plus `size`, all in mm), for example:

    {"ok":true,"result":"a","volume":3600.0,"area":2820.0,
     "center":[20.0,15.0,1.5],"inertia":[...],
     "bbox":{"min":[0.0,0.0,0.0],"max":[40.0,30.0,3.0],"size":[40.0,30.0,3.0]}}

### `check`

Arguments: `recipe`/`recipe_path`, and `rules`/`rules_path`. `recipe` and
`rules` may each be the JSON object itself or its text, so an assistant can pass
its arguments through without stringifying them. The answer carries the same
mass properties as `measure` (including `bbox`) and checks: `OK 6 checks`, or
one block per failing rule with the measured number, the face names and lines
involved, and a hint. A failing check is a tool result with `isError: true`. The rule types
are `valid`, `volume`, `size`, `solids`, `hole`, `distance` and
`min_wall_thickness`; `help` topic `rules` lists every field.
`min_wall_thickness` samples every face (default 9 x 9 points per face, raise
`samples` where a curved or trimmed face matters) and casts a ray through the
material; the thinnest wall it finds must be at least `min` mm, and a failure
names the two faces and the point. The sampled minimum is an upper bound.

### `render`

Arguments: `recipe`/`recipe_path`, and optional `out` (a PNG file to write the
same picture to). The answer has two content blocks, the picture and one line
of text:

    {"content":[
      {"type":"image","mimeType":"image/png","data":"iVBORw0KGgo..."},
      {"type":"text","text":"size X 40 x Y 30 x Z 3 mm, from (0, 0, 0) to (40, 30, 3). Views: ..."}]}

The picture is 1280 by 1098 pixels: top, front, right and isometric views with
hidden edges dashed and the overall size in mm. A part that cannot be drawn
is a `NOT_IMPLEMENTED` refusal, not a partial picture.

### `export`

Arguments: `recipe`/`recipe_path`, `out`, and for a mesh optional
`deflection` (chord tolerance in mm, default 0.05 mm at printer scale and scaled with the bounding diagonal below 10 mm or above 1000 mm), `angle` (largest turn
between neighbouring triangle normals, in degrees) and `max_edge` (longest
triangle edge, in mm). For STL output only, optional `encoding` is `"auto"`
(the default: ASCII up to 50,000 triangles, binary above), `"ascii"` or
`"binary"`; `"auto"` is accepted for STEP and 3MF too, while `"ascii"` and
`"binary"` are refused there with a `BAD_INPUT` reply. The extension of `out`
chooses the format: `.step`/`.stp` writes a STEP AP214 solid, `.stl` writes an
STL triangle mesh with that encoding, `.3mf` writes a minimal millimetre 3MF
package (deterministic, one mesh object and build item, no materials or
components). The answer names the format and, for a mesh, the concrete STL
`encoding` (absent for 3MF), the chord tolerance, triangle and mesh-vertex
counts and the 0.1% volume guard:

    {"angle_deg":null,"bbox":{"max":[10.0,10.0,2.0],"min":[-10.0,-10.0,0.0]},
     "bytes":138237,"deflection":0.05,"edges":6,"encoding":"ascii","faces":4,
     "file":"washer.stl","format":"stl","max_edge":null,"mesh_vertices":278,
     "ok":true,"path":"washer.stl","result":"washer","size":[20.0,20.0,2.0],
     "solids":1,"triangles":556,"valid":true,"vertices":4,
     "volume_tolerance":0.001}

With `"encoding":"binary"` the same reply says `"encoding":"binary"` and the
file is binary (684 bytes for a 12-triangle box). Any other extension is
refused with the formats that work, and an unknown `encoding` names the three
accepted values.

### `import_step`

Arguments: `path` and optional `out` (write the read shape back as normalized
STEP). The answer validates the solid and reports what it is: counts, size,
volume and area. To build on an imported part, use the recipe operation
`{"id":"part","op":"import","path":"file.step"}` and then cut, fuse, common,
fillet, chamfer, shell, measure, check, render or export it like any other
shape.

### `drawing`

Arguments: a recipe (`recipe`/`recipe_path`) or `path` (an existing STEP
file), `out` (the `.dxf` or `.svg` file to write), and optional `format`
(`dxf` or `svg`, overriding the extension). Choose what to draw with one of:
`face` (a planar face name from `inspect`), `near` (a point on a planar face
as `"x,y,z"`), `section` (an axis-aligned plane such as `"z=5"`), or `view`
(`"top"`, `"front"` or `"side"`, with optional `"hidden": true` to include
hidden curves). The DXF is R12; the SVG is plain lines and arcs. The answer is
one JSON line with the format, byte count, entity counts, axes, origin, and
area and perimeter where they apply:

    {"area":null,"axes":[[1.0,0.0,0.0],[0.0,1.0,0.0]],
     "bbox":{"max":[10.0,10.0],"min":[-10.0,-10.0]},"bytes":591,"curves":3,
     "entities":{"arc":0,"circle":3,"ellipse":0,"line":0,"polyline":0},
     "format":"svg","hidden":false,"hidden_curves":0,"hidden_length":28.274,
     "loop_area":null,"loops":0,"mode":"projection","normal":null,"ok":true,
     "origin":[0.0,0.0,0.0],"out":"washer.svg","perimeter":153.938,
     "view":"top"}

### `help`

Arguments: `topic`: `"recipe"`, `"rules"`, `"tools"`, `"workflow"` or `"all"`
(the default). Returns the recipe grammar with every operation and field, the
check-rule reference, the tool list and the design loop as text. Call it before
writing the first recipe.

## Refusals

A recipe this build cannot make, an invalid closed solid, or a malformed
rules file is not a protocol error. It is a tool result with
`isError: true` whose text is the same JSON refusal line the CLI prints:

    {"ok":false,"error":{"op":"c","line":4,"code":"NOT_IMPLEMENTED",
     "message":"..."}}

so the caller always sees the operation, the script line when the recipe gives
one (the `line` key is omitted when no operation carries one), and the reason.
When the reason is a selector point, the message says to run `inspect` and copy
the `near` point of the entity that was meant.

Recipes that use `sweep`, `slot`, `hole`, `fuse` or patterns have a few rules
worth knowing: a sweep profile is drawn at the origin (0, 0, 0) and `path[0]`
moves it to the path start; `slot` `from` and `to` are end-centres (overall
length = distance + width); omitting `depth` on `hole` or `slot` cuts every
solid wall along the ray, including the far wall of a hollow shell; `fuse` and
`mode: "fuse"` add the whole tool solid, including into hollow parts; and
`polar`/`mirror` turn or reflect a `box` tool as an exact prism and refuse only a `gear` tool (use a prism or cylinder).
`help` topic `recipe` carries the full wording.

Bad arguments are answered the same way, as a text result with
`isError: true` carrying a `BAD_INPUT` JSON refusal (`op` is `""` for argument
errors and the operation name when a recipe or file operation fails), and name
the accepted values: an unknown tool lists all nine, a missing recipe names
`recipe` and `recipe_path`, an argument with the wrong JSON type (such as
`"what": 3` or `"out": 9`) names the argument and the type it takes instead of
being ignored, an argument the tool does not have lists the ones it does, an
unreadable path gives the OS reason, and an unknown `help` topic or `inspect`
detail lists the choices, for example:

    {"ok":false,"error":{"op":"","code":"BAD_INPUT",
     "message":"unknown tool 'nosuch'; the tools are run_model, inspect, measure, check, render, export, import_step, drawing, help. Call help for what each one does."}}

Unknown methods get a JSON-RPC error (`-32601`) and malformed JSON gets
`-32700`.

## Example session

    {"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}
    {"jsonrpc":"2.0","method":"notifications/initialized"}
    {"jsonrpc":"2.0","id":2,"method":"tools/list"}
    {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
      "name":"help","arguments":{"topic":"recipe"}}}
    {"jsonrpc":"2.0","id":4,"method":"tools/call","params":{
      "name":"inspect","arguments":{"recipe_path":"part.json","what":"edges"}}}
    {"jsonrpc":"2.0","id":5,"method":"tools/call","params":{
      "name":"measure","arguments":{"recipe_path":"part.json"}}}
    {"jsonrpc":"2.0","id":6,"method":"tools/call","params":{
      "name":"export","arguments":{"recipe_path":"part.json","out":"part.stl"}}}

`evidence/mcp/client.py` is that session as a script; `evidence/mcp/loop.md`
is one full loop recorded from the real binary, and `evidence/mcp/dogfood.py`
builds the thirty-three parts under `examples/parts/` through the server only.
