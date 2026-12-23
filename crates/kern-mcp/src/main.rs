//! `kern-mcp`: a Model Context Protocol server for the kern kernel.
//!
//! The server speaks JSON-RPC 2.0 over stdio, one message per line, the way the
//! MCP stdio transport does. Its tools cover the whole loop an assistant needs
//! to design a part:
//!
//! - `run_model` builds a recipe and reports the result id, entity counts, size
//!   and bounding box; it can also write the result as STEP.
//! - `inspect` names every face and edge of the result, with area, length,
//!   surface geometry and a point on the entity: copy that point into a
//!   fillet/chamfer edge selector or a shell face selector.
//! - `measure` reports the exact mass properties of the result.
//! - `check` builds a recipe and runs rules against it.
//! - `render` draws the result as one PNG with four views and returns it as
//!   MCP image content, so the caller can look at the part.
//! - `export` writes the result as STEP or STL, chosen by the file extension.
//! - `import_step` reads an existing STEP solid and reports what it is.
//! - `drawing` writes a planar face outline, plane section or projection as DXF or SVG.
//! - `help` returns the recipe language and rule reference.
//!
//! Every refusal from the kernel (a recipe that this build cannot make, an
//! invalid shape, a bad rule file) comes back as a tool result with
//! `isError: true` and the same JSON refusal line the CLI prints, so the
//! caller always sees the operation, the script line when the recipe gives one,
//! and the reason. The
//! `help` tool is the reference the tool descriptions point at: an assistant
//! never has to read this source to use the server.
//!
//! Nothing is written to stdout except protocol replies.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::ExitCode;

use kern_script::{
    Detail, DrawFormat, DrawKind, DrawRequest, DrawView, FaceChoice, KernelError, MeshKind, Recipe,
    build_reply, build_result, check_answer, drawing_report, drawing_report_step_file,
    has_extension, import_reply, inspect_report, measure_file, measure_result, mesh_reply,
    model_reply, parse_point, parse_section, positive_option, read_step_solid, read_text,
    render_recipe, step_stl_refusal, stl_options, write_imported_step,
    write_mesh_file_with_encoding, write_png_file, write_step_file,
};
use serde_json::{Value, json};

// The same global allocator as `kern` in kern-cli: with the system allocator
// the server took about twice as long to measure a shaft coupler as a cold
// `kern measure` process (evidence/round19/mimalloc_probe.json).
#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Read JSON-RPC messages from stdin until it closes, answering each one.
fn main() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("kern-mcp: {message}");
            ExitCode::from(1)
        }
    }
}

/// The stdio transport: one JSON message per line, one reply per request.
///
/// A line that is not UTF-8 is a malformed request, not a reason to exit:
/// answer it with a JSON-RPC parse error and keep reading.
fn serve() -> Result<(), String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut input = BufReader::new(stdin.lock());
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let read = match input.read_until(b'\n', &mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) => {
                let reply = fail(
                    Value::Null,
                    -32700,
                    format!("cannot read a message: {error}"),
                );
                write_reply(&mut out, &reply)?;
                break;
            }
        };
        if read > 0 && buffer.ends_with(b"\n") {
            buffer.pop();
            if buffer.ends_with(b"\r") {
                buffer.pop();
            }
        }
        let line = match std::str::from_utf8(&buffer) {
            Ok(text) => text.trim(),
            Err(error) => {
                let reply = fail(
                    Value::Null,
                    -32700,
                    format!("the message is not valid UTF-8: {error}"),
                );
                write_reply(&mut out, &reply)?;
                continue;
            }
        };
        if line.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(error) => {
                let reply = fail(
                    Value::Null,
                    -32700,
                    format!("the message is not valid JSON: {error}"),
                );
                write_reply(&mut out, &reply)?;
                continue;
            }
        };
        if let Some(reply) = handle(&request) {
            write_reply(&mut out, &reply)?;
        }
    }
    Ok(())
}

/// Write one reply line and flush it, so the client never waits on a buffer.
fn write_reply(out: &mut impl Write, reply: &Value) -> Result<(), String> {
    let text =
        serde_json::to_string(reply).map_err(|error| format!("cannot format a reply: {error}"))?;
    writeln!(out, "{text}").map_err(|error| format!("cannot write a reply: {error}"))?;
    out.flush()
        .map_err(|error| format!("cannot flush a reply: {error}"))
}

/// Answer one message, or return `None` for a notification.
fn handle(request: &Value) -> Option<Value> {
    if request.is_array() {
        return Some(fail(
            Value::Null,
            -32600,
            "batch requests are not supported; send one message per line.".to_string(),
        ));
    }
    let id = request.get("id").cloned();
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        let id = id?;
        return Some(fail(
            id,
            -32600,
            "the message has no method; it needs one such as \"initialize\".".to_string(),
        ));
    };
    // A message without an id is a notification: run nothing, answer nothing.
    let id = id?;
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => Some(respond(
            id,
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "kern", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Design parts from JSON recipes. Start with the `help` tool: \
                                 it documents every recipe operation and every check rule. The \
                                 loop is `run_model` to build, `measure` for exact mass \
                                 properties, `check` for the mass properties and the design rules \
                                 together, `inspect` to name the \
                                 faces and edges (each carries a `near` point to select it for \
                                 a fillet, chamfer or shell), `render` to look at a PNG, and \
                                 `export` to write STEP or STL. `import_step` reads an existing \
                                 STEP file; a recipe can also use it as {\"op\":\"import\", \
                                 \"path\":...}. Lengths are millimetres and all coordinates are \
                                 in the same right-handed Z-up frame."
            }),
        )),
        "ping" => Some(respond(id, json!({}))),
        "tools/list" => Some(respond(id, json!({ "tools": tools() }))),
        "tools/call" => Some(match call_tool(&params) {
            Ok(content) => respond(id, json!({ "content": content })),
            Err(text) => respond(
                id,
                json!({
                    "content": [{ "type": "text", "text": normalize_error(text) }],
                    "isError": true
                }),
            ),
        }),
        other => Some(fail(
            id,
            -32601,
            format!(
                "unknown method '{other}'; this server answers initialize, ping, \
                 tools/list and tools/call."
            ),
        )),
    }
}

fn respond(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Tool errors are JSON lines in the same shape the CLI prints. A handler that
/// already produced JSON (a kernel refusal or a failed check report) is kept;
/// a plain message about an argument or a file becomes a BAD_INPUT line, so
/// both doors answer with the same envelope.
fn normalize_error(text: String) -> String {
    if serde_json::from_str::<Value>(&text).is_ok() {
        text
    } else {
        KernelError::bad_input("", 0, text).reply_line()
    }
}

/// Shorten a protocol error message so an unknown method or huge argument key
/// is not echoed back whole.
fn bounded_text(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let suffix = format!("... ({count} characters, shortened)");
    let keep = limit.saturating_sub(suffix.chars().count());
    let head: String = text.chars().take(keep).collect();
    format!("{head}{suffix}")
}

fn fail(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": bounded_text(&message, 1024) }
    })
}

/// The recipe language, as the `help` tool returns it.
const HELP_RECIPE: &str = r#"KERN RECIPE LANGUAGE (JSON)

A recipe is one object:
  {"ops": [op, ...], "result": "id"}

Each op is {"id": "name", "op": "kind", "line": n, ...fields}. Every id is
unique, and an op may only name ids of earlier ops. "line" is optional and is
echoed in errors when given (when omitted, errors have no "line" key rather
than line 0). Lengths are millimetres, angles degrees, and the frame
is right-handed with Z up. All coordinates are in that one frame.

Any numeric field may instead be a string expression, and the recipe may carry
a "params" table of named numbers or expressions:

  {"params": {"width": 40, "half": "width / 2"},
   "ops": [{"id": "plate", "op": "box", "size": ["width", "half", 3]}]}

Expressions use + - * / % ^, parentheses, the constants pi, e and tau, and the
functions sqrt, abs, min, max, sin, cos, tan, asin, acos, atan, atan2, hypot,
exp, ln, log10, floor, ceil and round. A parameter may refer to another
parameter. Write a parameter bare (width), as $width or as {width}; the last
two keep it apart from the rest, as in $w/2. Only numeric fields are
evaluated: ids, base, tool, tools, result, path, op and mode are always names,
even when a parameter has the same name.
A bad expression, an unknown name or a zero division is BAD_INPUT with the op
and line.

Field names are exact: a field that an op, selector or polygon entry does not
use is refused with BAD_INPUT naming the field, the op and the line, never
ignored.

Operations, with the fields after "op":

  box       size: [x, y, z], at?: [x, y, z] = [0, 0, 0]
            axis-aligned box with a corner at `at`
  cylinder  radius, height, at?: base-circle centre, dir?: axis = [0, 0, 1]
  sphere    radius, at?: centre
  cone      radius1, radius2, height, at?: base-circle centre, dir?: axis
            a truncated cone from radius1 to radius2
  torus     radius1 (axis to tube centre), radius2 (tube radius),
            at?, dir?: axis
  prism     vector: [dx, dy, dz], polygon: [...]
            a closed planar polygon extruded along `vector`; a polygon entry is
            [x, y, z] for a corner or {"arc_through": [x, y, z]} between two
            corners to make that segment a circular arc
  revolve   angle_deg, polygon: [...], at?: a point on the axis, dir?: axis
            the same polygon revolved about the axis
  loft      sections: [polygon, ...], ruled?: true
            two or more planar sections (polygons, full circles written with
            "arc_through", or a mixture) joined by ruled bands, or a smooth
            B-spline loft through 3+ sections when ruled is false; co-axial
            circles in ruled mode make exact cone/cylinder bands
  sweep     profile: polygon, path: [point, ...], holes?: [polygon, ...],
            twist_deg?: 0
            planar polygon profile swept along a straight, polyline or closed
            planar ring path with mitre joins, or a full-circle profile along
            straight/tangent-arc runs, closed tangent loops or a full-circle
            revolve; twist_deg twists a straight polygon run and one
            concentric circular `holes` entry makes a hollow tube
  gear      module, teeth, thickness, pressure_angle_deg?: 20, bore?: diameter,
            at?: bottom-face centre, dir?: axis
            a full-depth involute spur gear, optionally with a central bore
  hole      base: "id", diameter, at?: entry point, positions?: [entry, ...],
            face?: a point on the entry face, dir?: inward axis,
            depth?: mm (omit to cut every wall along dir, including the far
            wall of a hollow shell; give depth for the entry wall only),
            counterbore?: {"diameter", "depth"},
            countersink?: {"diameter", "angle_deg"}
            one hole at `at`, or one at each of `positions`, cut along the entry
            face's inward normal; the entry face is the face the point lies on,
            or the one named by `face`. A counterbore or countersink is a wider
            cylindrical or conical step at the entry face.
  slot      base: "id", from, to, width, depth?: mm (omit to cut every wall
            along dir, including the far wall of a hollow shell; give depth
            for the entry wall only), dir?: inward axis
            `from` and `to` are the centres of the two semicircular ends, NOT
            the overall ends: the cut extends width/2 beyond each end, so
            overall length = distance + width. A rounded (stadium) slot cut
            into the plane face under `from` and `to`, `width` across, along
            the face's inward normal
  linear    base: "id", tool: "primitive id", count, step: [dx, dy, dz],
            mode: "cut" | "fuse"
            count copies of the tool at index * step, cut or fused into base;
            linear accepts any primitive including a box or gear
  polar     base, tool, count, angle_deg?: 360, at?: axis point, dir?: axis,
            mode: "cut" | "fuse"
            count copies rotated about the axis, cut or fused into base; the
            tool may be any primitive; a box tool rotates as an exact prism,
            while a gear tool is refused (its tooth phase needs a frame)
  mirror    base, tool?: "primitive id", at?: plane point, normal: [x, y, z],
            mode?: "cut" | "fuse"
            with a tool: the tool and its reflection across the plane, cut or
            fused into base (same tool shapes as polar); without one: base's
            mirror image is the result
            `fuse`/`mode: "fuse"` adds the WHOLE tool solid, including into a
            hollow cavity: on a shelled or bored part fuse ribs/bosses onto the
            solid blank before cutting the cavity, or trim the tool
  translate base, offset: [dx, dy, dz]
            move the whole shape
  rotate    base, angle_deg, at?: point on the axis, dir?: axis = [0, 0, 1]
            turn the whole shape counter-clockwise about the axis
  scale     base, factor, at?: centre = [0, 0, 0]
            scale the whole shape uniformly about `at`
  thread    base: "id", pitch?, depth?, length?, internal?, hand?, profile?
            true helical thread cut into a plain cylinder (external) or a
            tube's bore (internal): ISO 60 degree V or square groove, right or
            left hand, over the whole height or `length` from the low end
  knurl     base: "id", pitch?, depth?
            named refusal: a true diamond knurl is not built; the message
            names a polar-groove alternative
  cut       base: "id", tools: ["id", ...]      base minus every tool
  fuse      base: "id", tools: ["id", ...]      base plus every tool (the
            whole tool solid, including into a hollow cavity: fuse ribs or
            bosses onto the solid blank before cutting the cavity, or trim the
            tool first)
  common    base: "id", tools: ["id", ...]      only what all of them share
  fillet    base: "id", radius, radius2?, edges: [selector, ...]
  chamfer   base: "id", distance, edges: [selector, ...],
            distance2?: mm, angle_deg?: degrees
  shell     base: "id", thickness, open_faces: [selector, ...]
  draft     base: "id", angle_deg, faces: [selector, ...],
            neutral_at: [x, y, z], neutral_normal: [x, y, z],
            pull?: [x, y, z] = [0, 0, 1], reversed?: false
            rotate selected faces about their intersection with the neutral
            plane so each makes the final angle_deg with `pull` (magnitude <
            90); reversed flips the angle sign. Planar faces stay planar;
            coaxial cylinder/cone revolves, planar loft walls and prisms with
            circular holes are rebuilt exactly
  import    path: "file.step"   an existing STEP solid

Selecting a face or an edge: the kernel picks the entity that a point lies on.
A selector names exactly one of these:

  {"near": [x, y, z]}       one entity, the one the point lies on
  {"face": [x, y, z]}       a whole face: a fillet or chamfer blends every edge
                            of it; a shell opens it; a draft rotates it
  {"all_edges": true}       every edge of the shape (fillet and chamfer only)

Call inspect with "what": "edges" (for a fillet or chamfer) or "what": "faces"
(for a shell open face or a draft face); each item carries a "near" array on
that exact entity. Copy it
into the recipe. A point off the part selects nothing, and a point where two
entities meet selects neither.

A chamfer is symmetric unless it gives "distance2" or "angle_deg", and it
must not give both. The first distance and the angle are measured on a
reference face: either the "face" selector itself, or the face named by
{"near": [x, y, z], "reference": [x, y, z]} on one of the edge's two faces.
"angle_deg" is measured from that reference face toward the other face and
must be between 0 and 90; the second distance is solved exactly from it.

A fillet has one "radius" for each selected edge. A "radius2" beside it asks
for a variable-radius fillet from "radius" at the edge's start vertex to
"radius2" at its end vertex: this is built for one straight edge between two
planar faces with square ends, as the exact rational B-spline surface OCCT
uses, and refused by name for several edges, slanted ends or other faces.

Example, a 80 x 50 x 6 plate with a 6 mm upright and three holes:

  {"ops": [
    {"id": "plate",   "op": "box", "size": [80, 50, 6]},
    {"id": "upright", "op": "box", "size": [6, 50, 36], "at": [0, 0, 6]},
    {"id": "body",    "op": "fuse", "base": "plate", "tools": ["upright"]},
    {"id": "h1", "op": "cylinder", "radius": 4, "height": 6, "at": [20, 25, 0]},
    {"id": "h2", "op": "cylinder", "radius": 4, "height": 6, "at": [60, 25, 0]},
    {"id": "h3", "op": "cylinder", "radius": 5, "height": 6,
     "at": [3, -2, 30], "dir": [0, 1, 0]},
    {"id": "part", "op": "cut", "base": "body", "tools": ["h1", "h2", "h3"]}
  ], "result": "part"}

A refusal names the op, the line when the op gives one (the "line" key is
omitted otherwise) and the reason, for example
{"ok": false, "error": {"op": "f", "line": 2, "code": "FILLET_TOO_LARGE",
"message": "..."}}. Read the code: BAD_INPUT or SELECTOR_NO_MATCH usually means
a recipe mistake; NOT_IMPLEMENTED means the kernel cannot build that shape yet."#;

/// The check rules, as the `help` tool returns them.
const HELP_RULES: &str = r#"CHECK RULES (JSON)

The check tool takes {"rules": [rule, ...]}. Every rule has a "type":

  {"type": "valid"}
      the result is a valid closed solid
  {"type": "volume", "min": mm3?, "max": mm3?}
  {"type": "size", "axis": "x" | "y" | "z", "min": mm?, "max": mm?}
      one bounding-box extent; without "axis", the largest extent
  {"type": "solids", "count": n?, "min": n?, "max": n?}
  {"type": "hole", "diameter": mm, "at": [x, y, z]?, "tolerance": mm?,
   "count": n?}
      a cylindrical hole of that diameter, optionally with its axis near `at`;
      without "count", at least one such hole
  {"type": "distance", "from": "face.name", "to": "face.name", "min": mm}
      the minimum distance between two named faces is at least `min`
  {"type": "min_wall_thickness", "min": mm, "samples": n?}
      the thinnest wall found by sampling every face (default 9 x 9 points
      per face) and casting a ray through the material is at least `min`;
      a failure names the two faces and the point. The answer is a sampled
      minimum, so on a curved or trimmed face it is an upper bound; raise
      `samples` where that matters.

Face names come from the inspect tool. A failing rule prints the measured
number and a hint, and the tool result has isError: true."#;

/// The tool list as text, for the `help` tool.
const HELP_TOOLS: &str = r#"TOOLS

  run_model    build a recipe; result id, counts, size, bbox; optional STEP out
  inspect      name every face and edge, with a `near` point on each
  measure      exact volume, area, centre of mass, inertia and bbox (min, max, size)
  check        build, measure and run design rules in one answer
  render       one PNG with four shaded views, returned as image content
  export       write STEP (.step/.stp), STL (.stl) or 3MF (.3mf), by extension;
                STL is ASCII up to 50,000 triangles and binary above unless encoding is set
  import_step  read an existing STEP solid and report what it is
  drawing      write a planar face outline, plane section or orthographic projection as DXF or SVG
  help         this reference

The recipe tools take the recipe as "recipe" (JSON text) or "recipe_path" (a
file); `measure` and `drawing` also take `path` for a STEP file. Every refusal
is one JSON line with op, line (when the op gives one), code and message."#;

/// The loop an assistant should follow, for the `help` tool.
const HELP_WORKFLOW: &str = r#"WORKFLOW

  1. run_model   Does the recipe build? Check the result id, counts and size.
  2. measure     Exact volume, area, centre, inertia and bbox (min, max, size) of the result.
  3. check       Run the design rules and get the measured numbers in one answer (size, holes, clearance, validity).
  4. inspect     what: "edges" to pick edges for a fillet/chamfer,
                 what: "faces" to pick the face a shell leaves open.
  5. render      Look at the part: four views in one PNG.
  6. export      Write STEP for CAD or STL for a printer.

When a step refuses, read the error code and message. Fix the recipe and run
the same step again; each call is independent, so the whole recipe is rebuilt
and there is no hidden state between calls."#;

/// The names of every tool, in the order `tools/list` returns them.
const TOOL_NAMES: [&str; 9] = [
    "run_model",
    "inspect",
    "measure",
    "check",
    "render",
    "export",
    "import_step",
    "drawing",
    "help",
];

/// The arguments every tool accepts. A misspelt one is refused with this list
/// rather than ignored, because an assistant that sends `rule` instead of
/// `rules` would otherwise get a silent pass.
const TOOL_ARGUMENTS: [(&str, &[&str]); 9] = [
    ("run_model", &["recipe", "recipe_path", "step_out"]),
    ("inspect", &["recipe", "recipe_path", "what"]),
    ("measure", &["recipe", "recipe_path", "path"]),
    ("check", &["recipe", "recipe_path", "rules", "rules_path"]),
    ("render", &["recipe", "recipe_path", "out"]),
    (
        "export",
        &[
            "recipe",
            "recipe_path",
            "out",
            "deflection",
            "angle",
            "max_edge",
            "encoding",
        ],
    ),
    ("import_step", &["path", "out"]),
    (
        "drawing",
        &[
            "recipe",
            "recipe_path",
            "path",
            "out",
            "format",
            "face",
            "near",
            "section",
            "view",
            "hidden",
        ],
    ),
    ("help", &["topic"]),
];

/// Check that every argument has the JSON type its tool's schema names. A
/// wrongly typed argument is refused, not silently treated as absent: a
/// `"step_out": 3` or `"what": 3` must not turn into a call without it.
fn check_argument_types(name: &str, args: &Value) -> Result<(), String> {
    let Some(arguments) = args.as_object() else {
        return Ok(());
    };
    for (key, value) in arguments {
        let expected = match key.as_str() {
            // `recipe` and `rules` are checked by `source`, which accepts the
            // JSON object itself, its text, or an array.
            "recipe" | "rules" => continue,
            "recipe_path" | "step_out" | "what" | "rules_path" | "out" | "path" | "topic"
            | "face" | "near" | "section" | "view" | "format" | "encoding" => {
                if value.is_string() {
                    continue;
                }
                "a string"
            }
            "deflection" | "angle" | "max_edge" => {
                if value.is_number() {
                    continue;
                }
                "a number"
            }
            "hidden" => {
                if value.is_boolean() {
                    continue;
                }
                "a boolean"
            }
            // Unreachable: `call_tool` has already refused unknown names.
            _ => continue,
        };
        let got = match value {
            Value::Null => "null",
            Value::Bool(_) => "a boolean",
            Value::Number(_) => "a number",
            Value::String(_) => "a string",
            Value::Array(_) => "an array",
            Value::Object(_) => "an object",
        };
        return Err(format!(
            "{name}'s '{key}' must be {expected}, not {got}. Call help topic \"tools\" for \
             every argument."
        ));
    }
    Ok(())
}

/// `'a', 'b' or 'c'`, for an error that lists a tool's arguments.
fn argument_list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    match quoted.split_last() {
        None => "no arguments".to_string(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    }
}

/// The tool list, with a schema and a description for each.
fn tools() -> Value {
    let recipe = json!({
        "type": ["object", "string"],
        "description": "The recipe, as a JSON object or as its text. Call help first for \
                        the full grammar."
    });
    let recipe_path = json!({
        "type": "string",
        "description": "Path to a recipe JSON file, used when 'recipe' is absent."
    });
    json!([
        {
            "name": "run_model",
            "description": "Build a JSON recipe and report whether it built: result id, \
                            solids, faces, edges, vertices, size and bounding box. With \
                            step_out, also write the result as STEP. A recipe is \
                            {\"ops\":[op,...],\"result\":\"id\"}; ops are box, cylinder, \
                            sphere, cone, torus, prism, revolve, loft, sweep, gear, hole, \
                            slot, linear, polar, mirror, translate, rotate, scale, thread, \
                            knurl, cut, fuse, common, fillet, chamfer, shell, draft and \
                            import. Call help for every field and \
                            an example. Do not guess an edge: call inspect first and pass the \
                            `near` point it reports.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recipe": recipe,
                    "recipe_path": recipe_path,
                    "step_out": {
                        "type": "string",
                        "description": "Optional STEP file to write the result to."
                    }
                }
            }
        },
        {
            "name": "inspect",
            "description": "Name every face and edge of the shape a recipe builds, so one can \
                            be selected. `what`: \"summary\" (counts, size, bbox, volume, area), \
                            \"faces\" (name, area, outward normal, surface geometry and a `near` \
                            point on the face), \"edges\" (name, length, endpoints, adjacent face \
                            names, angle between outward normals, convex or concave, and a \
                            `near` point on the edge), or \"all\" (the default). Copy an entity's \
                            `near` array into a fillet/chamfer `edges` list or a shell \
                            `open_faces` list; the kernel selects the entity the point lies on. \
                            A face `near` also works as a `face` selector, which blends all its \
                            edges or opens the face for a shell; `all_edges: true` blends every \
                            edge.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recipe": recipe,
                    "recipe_path": recipe_path,
                    "what": {
                        "type": "string",
                        "enum": ["summary", "faces", "edges", "all"],
                        "description": "How much detail; the default is \"all\"."
                    }
                }
            }
        },
        {
            "name": "measure",
            "description": "Build a recipe and report the exact mass properties of the result: \
                            volume in mm3, surface area in mm2, centre of mass, the inertia \
                            matrix about the centre of mass, and bbox (min and max corners \
                            plus size in mm). The numbers are exact for the boundary \
                            representation, not from a mesh. With `path`, measure a file \
                            instead: a STEP file or a recipe JSON, just like `kern measure FILE`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recipe": recipe,
                    "recipe_path": recipe_path,
                    "path": {
                        "type": "string",
                        "description": "Optional STEP or recipe file to measure instead of the recipe arguments."
                    }
                }
            }
        },
        {
            "name": "check",
            "description": "Build a recipe, report its exact mass properties and run design \
                            rules against it in one call: the answer carries volume, area, \
                            centre, inertia and bbox plus the rule counts and failures, so a design \
                            loop needs one call, not `measure` then `check`. `rules` is \
                            {\"rules\":[rule,...]}; rule types are valid, volume, size, solids, \
                            hole, distance and min_wall_thickness. Failing rules come back as an error whose text is \
                            the same JSON, with each failure naming the measured number and a \
                            hint. Call help topic \"rules\" for every field.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recipe": recipe,
                    "recipe_path": recipe_path,
                    "rules": {
                        "type": ["object", "string"],
                        "description": "The rules, as a JSON object or as its text, for \
                                        example {\"rules\":[{\"type\":\"valid\"}]}."
                    },
                    "rules_path": {
                        "type": "string",
                        "description": "Path to a rules JSON file, used when 'rules' is absent."
                    }
                }
            }
        },
        {
            "name": "render",
            "description": "Build a recipe and look at the result: returns one PNG image with \
                            four shaded views (front, top, right, isometric), visible edges, \
                            hidden edges dashed, and the overall dimensions in mm, plus the \
                            size and bounding box as text. Use it to check that the part is \
                            the part that was meant; with `out`, the same PNG is saved to disk.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recipe": recipe,
                    "recipe_path": recipe_path,
                    "out": {
                        "type": "string",
                        "description": "Optional PNG file to write the same picture to."
                    }
                }
            }
        },
        {
            "name": "export",
            "description": "Build a recipe and write the result. The extension of `out` chooses \
                            the format: .step or .stp writes a STEP AP214 solid; .stl writes a \
                            triangle mesh (ASCII up to 50,000 triangles, binary above, unless \
                            `encoding` forces ascii or binary); .3mf writes a 3MF package. For a \
                            mesh, `deflection` is the largest allowed distance from a triangle \
                            to the exact surface in mm (default 0.05 mm at printer scale, scaled \
                            with the part size below 10 mm or above 1000 mm; pass an explicit \
                            coarser value for a very large model to override); `angle` limits \
                            how far neighbouring triangle normals may turn, in degrees, and \
                            `max_edge` limits the longest triangle edge, in mm.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recipe": recipe,
                    "recipe_path": recipe_path,
                    "out": {
                        "type": "string",
                        "description": "The file to write; the extension picks STEP, STL or 3MF."
                    },
                    "deflection": {
                        "type": "number",
                        "description": "Optional STL chord tolerance in mm; a positive length."
                    },
                    "angle": {
                        "type": "number",
                        "description": "Optional largest turn between STL triangle normals, in degrees."
                    },
                    "max_edge": {
                        "type": "number",
                        "description": "Optional largest STL triangle edge length, in mm."
                    },
                    "encoding": {
                        "type": "string",
                        "enum": ["auto", "ascii", "binary"],
                        "description": "Optional STL encoding: auto (default; ASCII up to \
                                        50,000 triangles, binary above), ascii or binary. \
                                        Applies to STL output only."
                    }
                },
                "required": ["out"]
            }
        },
        {
            "name": "import_step",
            "description": "Read an existing STEP solid without writing a recipe, and report \
                            whether it is valid plus its counts, size, volume and area. With \
                            `out`, rewrite it as normalized STEP. To use the shape in a recipe, \
                            add the op {\"id\":\"part\",\"op\":\"import\",\"path\":\"file.step\"} \
                            and build on `part` with cut, fuse, common, fillet, chamfer, shell, \
                            measure, check, render and export.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "The STEP file to read."
                    },
                    "out": {
                        "type": "string",
                        "description": "Optional STEP file to rewrite the read shape to."
                    }
                },
                "required": ["path"]
            }
        },
        {
            "name": "drawing",
            "description": "Write a 2D drawing of a recipe's result (or an existing STEP file \
                            with `path`) as DXF R12 or SVG for laser cutting: the outline of \
                            one planar face (`face` name from inspect, or `near` a point on \
                            it), a section at an axis-aligned plane (`section` like \"z=5\"), \
                            or an orthographic projection (`view` top, front or side; set \
                            `hidden` to include hidden curves). `out` is the .dxf or .svg file \
                            to write and `format` overrides its extension. The reply is one JSON \
                            line with the entity counts, axes, origin, area and perimeter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recipe": recipe,
                    "recipe_path": recipe_path,
                    "path": {
                        "type": "string",
                        "description": "Optional STEP file to draw instead of a recipe."
                    },
                    "out": {
                        "type": "string",
                        "description": "The .dxf or .svg file to write."
                    },
                    "format": {
                        "type": "string",
                        "enum": ["dxf", "svg"],
                        "description": "Optional format override; default from `out`."
                    },
                    "face": {
                        "type": "string",
                        "description": "Face name to outline, such as \"plate.zmax\"."
                    },
                    "near": {
                        "type": "string",
                        "description": "Point on a planar face as \"x,y,z\"."
                    },
                    "section": {
                        "type": "string",
                        "description": "Section plane AXIS=VALUE, such as \"z=5\"."
                    },
                    "view": {
                        "type": "string",
                        "enum": ["top", "front", "side"],
                        "description": "Orthographic view to project."
                    },
                    "hidden": {
                        "type": "boolean",
                        "description": "Include hidden curves for a projection."
                    }
                },
                "required": ["out"]
            }
        },
        {
            "name": "help",
            "description": "Return the kern recipe language and check-rule reference as text. \
                            Call this before writing your first recipe. `topic` is \"recipe\", \
                            \"rules\", \"tools\", \"workflow\" or \"all\" (the default).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "topic": {
                        "type": "string",
                        "enum": ["recipe", "rules", "tools", "workflow", "all"],
                        "description": "Which section to return; the default is \"all\"."
                    }
                }
            }
        }
    ])
}

/// Run the tool named in `params` and return the content blocks of its answer.
fn call_tool(params: &Value) -> Result<Value, String> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err(format!(
            "tools/call needs a tool 'name'; the tools are {}. Call help if you are \
             unsure which one to use.",
            TOOL_NAMES.join(", ")
        ));
    };
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);
    if !args.is_object() {
        return Err(
            "tools/call 'arguments' must be a JSON object, such as {\"recipe\": \
                    \"...\"}."
                .to_string(),
        );
    }
    let Some((_, accepted)) = TOOL_ARGUMENTS.iter().find(|(tool, _)| *tool == name) else {
        return Err(format!(
            "unknown tool '{name}'; the tools are {}. Call help for what each one does.",
            TOOL_NAMES.join(", ")
        ));
    };
    if let Some(arguments) = args.as_object() {
        for key in arguments.keys() {
            if !accepted.contains(&key.as_str()) {
                return Err(format!(
                    "{name} does not take '{key}'; it takes {}. Call help topic \"tools\" for \
                     every argument.",
                    argument_list(accepted)
                ));
            }
        }
    }
    check_argument_types(name, args)?;
    let text = match name {
        "run_model" => run_model(args),
        "inspect" => inspect(args),
        "measure" => measure(args),
        "check" => check(args),
        "export" => export(args),
        "import_step" => import_step(args),
        "drawing" => drawing(args),
        "help" => help(args),
        "render" => return render(args),
        other => Err(format!(
            "unknown tool '{other}'; the tools are {}. Call help for what each one does.",
            TOOL_NAMES.join(", ")
        )),
    }?;
    Ok(json!([{ "type": "text", "text": text }]))
}

/// Build the recipe and draw it: an image block, then the size as text.
fn render(args: &Value) -> Result<Value, String> {
    let recipe = parse_recipe(args)?;
    let (built, picture) = render_recipe(&recipe).map_err(kernel_text)?;
    let mut text = picture.summary();
    if let Some(out) = args.get("out").and_then(Value::as_str) {
        write_png_file(&picture, &built.id, Path::new(out)).map_err(kernel_text)?;
        text = format!("{text} Saved to {out}");
    }
    Ok(json!([
        { "type": "image", "data": base64(&picture.png), "mimeType": "image/png" },
        { "type": "text", "text": text }
    ]))
}

/// Standard base64 with padding, the encoding MCP asks for in image content.
fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .enumerate()
            .fold(0u32, |word, (i, &b)| word | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            text.push(if i <= chunk.len() {
                char::from(DIGITS[((word >> (18 - 6 * i)) & 63) as usize])
            } else {
                '='
            });
        }
    }
    text
}

/// Build the recipe and report what came out.
fn run_model(args: &Value) -> Result<String, String> {
    let recipe = parse_recipe(args)?;
    let step_out = args.get("step_out").and_then(Value::as_str).map(Path::new);
    if let Some(out) = step_out {
        if has_extension(out, "stl") {
            return Err(kernel_text(step_stl_refusal(out)));
        }
    }
    let reply = model_reply(&recipe, step_out).map_err(kernel_text)?;
    format_json(&reply)
}

/// Name the faces and edges of the result, so one can be selected.
fn inspect(args: &Value) -> Result<String, String> {
    let recipe = parse_recipe(args)?;
    let what = args.get("what").and_then(Value::as_str);
    let detail = Detail::parse(what).map_err(kernel_text)?;
    inspect_report(&recipe, detail).map_err(kernel_text)
}

/// Read a STEP solid and report what it is.
fn import_step(args: &Value) -> Result<String, String> {
    let Some(path) = args.get("path").and_then(Value::as_str) else {
        return Err(
            "import_step needs 'path', the STEP file to read. Give the path of an \
                    existing .step file, or use a recipe op {\"op\":\"import\",\"path\":...}."
                .to_string(),
        );
    };
    let input = Path::new(path);
    let solid = read_step_solid(input, "import").map_err(kernel_text)?;
    let out = args.get("out").and_then(Value::as_str).map(Path::new);
    let written = match out {
        Some(out) => Some((
            out,
            write_imported_step(&solid.shape, input, out).map_err(kernel_text)?,
        )),
        None => None,
    };
    format_json(&import_reply(&solid, input, written))
}

/// Read the optional `encoding` argument of `export`; only STL output honours
/// `ascii` and `binary`, while `auto` is accepted everywhere.
fn export_encoding(args: &Value, stl: bool) -> Result<kern_mesh::StlEncoding, String> {
    let encoding = match args.get("encoding") {
        None => kern_mesh::StlEncoding::Auto,
        Some(value) => {
            let text = value.as_str().ok_or_else(|| {
                "export's 'encoding' must be \"auto\", \"ascii\" or \"binary\".".to_string()
            })?;
            kern_mesh::StlEncoding::from_name(text).ok_or_else(|| {
                format!("export's 'encoding' is '{text}', but it takes auto, ascii or binary.")
            })?
        }
    };
    if !stl && encoding != kern_mesh::StlEncoding::Auto {
        return Err(
            "export's 'encoding' applies to STL output only; STEP and 3MF files keep their own \
             format."
                .to_string(),
        );
    }
    Ok(encoding)
}

/// Build the recipe and write the result as STEP or STL, by extension.
fn export(args: &Value) -> Result<String, String> {
    let Some(out) = args.get("out").and_then(Value::as_str) else {
        return Err(
            "export needs 'out', the file to write. Use a .step, .stp, .stl or .3mf \
                    extension to choose the format."
                .to_string(),
        );
    };
    let recipe = parse_recipe(args)?;
    let out_path = Path::new(out);
    let extension = out_path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "step" | "stp" => {
            export_encoding(args, false)?;
            let built = build_result(&recipe).map_err(kernel_text)?;
            let bytes = write_step_file(&built.shape, &built.id, out_path).map_err(kernel_text)?;
            format_json(&build_reply(&built, Some((out_path, bytes)), None))
        }
        "stl" | "3mf" => {
            let deflection =
                positive_option(args.get("deflection").and_then(Value::as_f64), "deflection")
                    .map_err(kernel_text)?;
            let angle = positive_option(args.get("angle").and_then(Value::as_f64), "angle")
                .map_err(kernel_text)?;
            let max_edge = positive_option(
                args.get("max_edge").and_then(Value::as_f64),
                "maximum edge length",
            )
            .map_err(kernel_text)?;
            let kind = if extension == "3mf" {
                MeshKind::ThreeMf
            } else {
                MeshKind::Stl
            };
            let encoding = export_encoding(args, kind == MeshKind::Stl)?;
            let built = build_result(&recipe).map_err(kernel_text)?;
            let options = stl_options(&built.shape, deflection, angle, max_edge);
            let written = write_mesh_file_with_encoding(
                &built.shape,
                &built.id,
                out_path,
                &options,
                kind,
                encoding,
            )
            .map_err(kernel_text)?;
            format_json(&mesh_reply(&built, out_path, &options, kind, &written))
        }
        other => Err(format!(
            "export cannot tell the format from '{out}'{}. Use .step or .stp for a STEP \
             solid, .stl or .3mf for a triangle mesh.",
            if other.is_empty() {
                String::new()
            } else {
                format!(" (extension '{other}')")
            }
        )),
    }
}

/// Draw a planar face outline, section or projection as DXF or SVG.
fn drawing(args: &Value) -> Result<String, String> {
    let Some(out) = args.get("out").and_then(Value::as_str) else {
        return Err("drawing needs 'out', the .dxf or .svg file to write.".to_string());
    };
    let format = match args.get("format") {
        None => None,
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| "drawing's 'format' must be \"dxf\" or \"svg\".".to_string())?;
            Some(DrawFormat::parse(text).ok_or_else(|| {
                format!("drawing's 'format' is '{text}', but it takes dxf or svg.")
            })?)
        }
    };
    let hidden = match args.get("hidden") {
        None => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| "drawing's 'hidden' must be true or false.".to_string())?,
    };
    let modes = ["face", "near", "section", "view"]
        .iter()
        .filter(|key| args.get(**key).is_some())
        .count();
    if modes != 1 {
        return Err(
            "drawing needs exactly one of 'face', 'near', 'section' or 'view'.".to_string(),
        );
    }
    let kind = if let Some(face) = args.get("face") {
        let name = face
            .as_str()
            .ok_or_else(|| "drawing's 'face' must be a face name string.".to_string())?;
        DrawKind::Face(FaceChoice::Name(name.to_string()))
    } else if let Some(near) = args.get("near") {
        let text = near
            .as_str()
            .ok_or_else(|| "drawing's 'near' must be \"x,y,z\".".to_string())?;
        DrawKind::Face(FaceChoice::Near(
            parse_point(text).map_err(|message| format!("drawing's 'near': {message}."))?,
        ))
    } else if let Some(section) = args.get("section") {
        let text = section.as_str().ok_or_else(|| {
            "drawing's 'section' must be \"AXIS=VALUE\", such as \"z=5\".".to_string()
        })?;
        let (axis, value) =
            parse_section(text).map_err(|message| format!("drawing's 'section': {message}."))?;
        DrawKind::Section { axis, value }
    } else {
        let text = args.get("view").and_then(Value::as_str).ok_or_else(|| {
            "drawing's 'view' must be \"top\", \"front\" or \"side\".".to_string()
        })?;
        let view = DrawView::parse(text).ok_or_else(|| {
            format!("drawing's 'view' is '{text}', but it takes top, front or side.")
        })?;
        DrawKind::View(view)
    };
    let request = DrawRequest {
        kind,
        out: std::path::PathBuf::from(out),
        hidden,
        format,
    };
    if let Some(path) = args.get("path").and_then(Value::as_str) {
        drawing_report_step_file(Path::new(path), &request).map_err(kernel_text)
    } else {
        let recipe = parse_recipe(args)?;
        drawing_report(&recipe, &request).map_err(kernel_text)
    }
}

/// The recipe language and rule reference.
fn help(args: &Value) -> Result<String, String> {
    let topic = args.get("topic").and_then(Value::as_str).unwrap_or("all");
    let text = match topic {
        "recipe" => HELP_RECIPE,
        "rules" => HELP_RULES,
        "tools" => HELP_TOOLS,
        "workflow" => HELP_WORKFLOW,
        "all" => {
            return Ok(format!(
                "{HELP_RECIPE}\n\n{HELP_RULES}\n\n{HELP_TOOLS}\n\n{HELP_WORKFLOW}"
            ));
        }
        other => {
            return Err(format!(
                "help's 'topic' is '{other}', but it takes 'recipe', 'rules', 'tools', \
                 'workflow' or 'all'."
            ));
        }
    };
    Ok(text.to_string())
}

/// Build the recipe once, measure it and run the rule file: one answer with
/// both halves, so an assistant does not have to ask twice for the numbers the
/// rules were judged against.
fn check(args: &Value) -> Result<String, String> {
    let recipe = parse_recipe(args)?;
    let rules = source(args, "rules", "rules_path")?;
    let answer = check_answer(&recipe, &rules).map_err(kernel_text)?;
    let text = format_json(&answer.json())?;
    if answer.report.ok() {
        Ok(text)
    } else {
        Err(text)
    }
}

/// Build the recipe and measure it exactly, or measure a file by `path`.
fn measure(args: &Value) -> Result<String, String> {
    if let Some(path) = args.get("path").and_then(Value::as_str) {
        if args.get("recipe").is_some() || args.get("recipe_path").is_some() {
            return Err(
                "measure takes either 'recipe'/'recipe_path' or 'path', not both.".to_string(),
            );
        }
        let measured = measure_file(Path::new(path)).map_err(kernel_text)?;
        return Ok(measured.reply_line());
    }
    let recipe = parse_recipe(args)?;
    let measured = measure_result(&recipe).map_err(kernel_text)?;
    Ok(measured.reply_line())
}

/// Read a recipe from inline text or from a file.
fn parse_recipe(args: &Value) -> Result<Recipe, String> {
    let text = source(args, "recipe", "recipe_path")?;
    Recipe::parse(&text).map_err(kernel_text)
}

/// Read JSON named by an inline argument or by a path argument.
///
/// The inline value is normally JSON text, but an assistant may send the
/// recipe or rule object directly. Both mean the same thing here, so accept
/// either and reserve the error for a value that is neither.
fn source(args: &Value, inline: &str, path: &str) -> Result<String, String> {
    if let Some(value) = args.get(inline) {
        if let Some(text) = value.as_str() {
            return Ok(text.to_string());
        }
        if value.is_object() || value.is_array() {
            return serde_json::to_string(value).map_err(|error| {
                format!("'{inline}' is a JSON value but cannot be written as text: {error}")
            });
        }
        return Err(format!(
            "'{inline}' must be the JSON object itself or its text, not {}.",
            match value {
                Value::Null => "null",
                Value::Bool(_) => "a boolean",
                Value::Number(_) => "a number",
                _ => "that value",
            }
        ));
    }
    if let Some(file) = args.get(path).and_then(Value::as_str) {
        let what = if inline == "recipe" {
            "recipe"
        } else {
            "rules"
        };
        return read_text(Path::new(file), what).map_err(|error| error.reply_line());
    }
    let hint = if inline == "recipe" {
        "; call help topic \"recipe\" for the grammar"
    } else {
        "; call help topic \"rules\" for the rule types"
    };
    Err(format!(
        "give '{inline}' (the JSON object or its text) or '{path}' (a file path){hint}."
    ))
}

fn kernel_text(error: KernelError) -> String {
    error.reply_line()
}

fn format_json(value: &Value) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| format!("cannot format the answer: {error}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn box_recipe() -> String {
        json!({
            "ops": [{"id": "a", "op": "box", "size": [2, 2, 2], "line": 1}],
            "result": "a"
        })
        .to_string()
    }

    fn request(id: i64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    fn tool(name: &str, arguments: Value) -> Value {
        request(
            9,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    /// Whether `text` mentions `word` as a whole identifier, not inside another word.
    fn mentions_word(text: &str, word: &str) -> bool {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .any(|token| token == word)
    }

    #[test]
    fn initialize_names_the_server_and_a_protocol_version() {
        let reply = handle(&request(1, "initialize", json!({}))).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(reply["result"]["serverInfo"]["name"], "kern");
        assert!(reply["result"]["capabilities"]["tools"].is_object());
    }

    #[test]
    fn the_tool_list_has_every_tool() {
        let reply = handle(&request(2, "tools/list", json!({}))).unwrap();
        let tools = reply["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, TOOL_NAMES);
        for tool in tools {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
            let description = tool["description"].as_str().unwrap();
            assert!(description.len() > 40, "{tool}");
        }
    }

    #[test]
    fn help_documents_the_recipe_and_every_tool() {
        let reply = handle(&tool("help", json!({}))).unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        for word in ["RECIPE LANGUAGE", "CHECK RULES", "TOOLS", "WORKFLOW"] {
            assert!(text.contains(word), "missing {word}: {text}");
        }
        for &(op, fields) in kern_script::OPERATIONS {
            assert!(mentions_word(text, op), "help is missing op {op}");
            for &field in fields {
                assert!(
                    mentions_word(text, field),
                    "help for op {op} is missing field {field}"
                );
            }
        }
        let listed = handle(&request(2, "tools/list", json!({}))).unwrap();
        let tools = listed["result"]["tools"].as_array().unwrap();
        let run_model = tools
            .iter()
            .find(|tool| tool["name"] == "run_model")
            .unwrap();
        let description = run_model["description"].as_str().unwrap();
        for &(op, _) in kern_script::OPERATIONS {
            assert!(
                mentions_word(description, op),
                "the run_model description is missing op {op}"
            );
        }
        let one = handle(&tool("help", json!({"topic": "rules"}))).unwrap();
        let text = one["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("\"hole\"") && text.contains("\"distance\""),
            "{text}"
        );
    }

    #[test]
    fn inspect_names_edges_and_gives_a_usable_near_point() {
        let reply = handle(&tool(
            "inspect",
            json!({ "recipe": box_recipe(), "what": "edges" }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["faces"], 6);
        assert_eq!(answer["edges"], 12);
        assert!(answer.get("face_list").is_none());
        let edges = answer["edge_list"].as_array().unwrap();
        assert_eq!(edges.len(), 12);
        let near = edges[0]["near"].as_array().unwrap();
        let near = [
            near[0].as_f64().unwrap(),
            near[1].as_f64().unwrap(),
            near[2].as_f64().unwrap(),
        ];
        let recipe = json!({
            "ops": [
                {"id": "a", "op": "box", "size": [2, 2, 2], "line": 1},
                {"id": "f", "op": "fillet", "base": "a", "radius": 0.25,
                 "edges": [{"near": near}], "line": 2}
            ],
            "result": "f"
        })
        .to_string();
        let reply = handle(&tool("run_model", json!({ "recipe": recipe }))).unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
    }

    #[test]
    fn inspect_refuses_an_unknown_detail_with_the_choices() {
        let reply = handle(&tool(
            "inspect",
            json!({ "recipe": box_recipe(), "what": "curves" }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("summary") && text.contains("edges"), "{text}");
    }

    #[test]
    fn import_step_reports_a_file_written_by_export() {
        let dir = std::env::temp_dir();
        let step = dir.join(format!("kern_mcp_import_{}.step", std::process::id()));
        let step_text = step.to_string_lossy().to_string();
        let reply = handle(&tool(
            "export",
            json!({ "recipe": box_recipe(), "out": step_text }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let reply = handle(&tool("import_step", json!({ "path": step_text }))).unwrap();
        std::fs::remove_file(&step).unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["ok"], true);
        assert_eq!(answer["solids"], 1);
        assert_eq!(answer["faces"], 6);
        assert!((answer["volume"].as_f64().unwrap() - 8.0).abs() < 1e-9);
        assert_eq!(answer["size"], json!([2.0, 2.0, 2.0]));
    }

    #[test]
    fn export_writes_an_stl_when_the_extension_says_so() {
        let dir = std::env::temp_dir();
        let out = dir.join(format!("kern_mcp_export_{}.stl", std::process::id()));
        let out_text = out.to_string_lossy().to_string();
        let reply = handle(&tool(
            "export",
            json!({ "recipe": box_recipe(), "out": out_text }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["format"], "stl");
        assert!(answer["triangles"].as_u64().unwrap() >= 12);
        let written = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        assert!(written.starts_with("solid kern\n"), "{}", &written[..20]);
        assert!(written.trim_end().ends_with("endsolid kern"));
    }

    #[test]
    fn export_refuses_an_extension_it_cannot_write() {
        let reply = handle(&tool(
            "export",
            json!({ "recipe": box_recipe(), "out": "part.iges" }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(".step") && text.contains(".stl"), "{text}");
    }

    #[test]
    fn an_unknown_tool_lists_the_tools() {
        let reply = handle(&tool("weld", json!({}))).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("run_model") && text.contains("inspect"),
            "{text}"
        );
    }

    #[test]
    fn a_notification_gets_no_reply() {
        let notification = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        assert!(handle(&notification).is_none());
    }

    #[test]
    fn an_unknown_method_is_a_json_rpc_error() {
        let reply = handle(&request(3, "weld", json!({}))).unwrap();
        assert_eq!(reply["error"]["code"], -32601);
        assert!(reply["error"]["message"].as_str().unwrap().contains("weld"));
    }

    #[test]
    fn run_model_builds_a_box_and_reports_its_counts() {
        let reply = handle(&tool("run_model", json!({ "recipe": box_recipe() }))).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        assert_eq!(reply["result"]["isError"], Value::Null);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["ok"], true);
        assert_eq!(answer["result"], "a");
        assert_eq!(answer["solids"], 1);
        assert_eq!(answer["faces"], 6);
        assert_eq!(answer["edges"], 12);
        assert_eq!(answer["vertices"], 8);
    }

    #[test]
    fn measure_returns_the_exact_volume_of_a_box() {
        let reply = handle(&tool("measure", json!({ "recipe": box_recipe() }))).unwrap();
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["ok"], true);
        let volume = answer["volume"].as_f64().unwrap();
        assert!((volume - 8.0).abs() < 1e-9, "{volume}");
    }

    #[test]
    fn a_failing_check_is_a_tool_error_that_still_reports_the_measurement() {
        let rules = json!({ "rules": [{ "type": "volume", "max": 7.0 }] }).to_string();
        let reply = handle(&tool(
            "check",
            json!({ "recipe": box_recipe(), "rules": rules }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["ok"], false, "{text}");
        assert_eq!(answer["checks"]["failed"], 1, "{text}");
        let volume = answer["volume"].as_f64().unwrap();
        assert!((volume - 8.0).abs() < 1e-9, "{volume}: {text}");
        assert!(text.contains("FAIL rule 1 (volume)"), "{text}");
        assert!(text.contains("hint:"), "{text}");
    }

    #[test]
    fn a_check_that_passes_is_not_an_error_and_carries_the_mass_properties() {
        let rules =
            json!({ "rules": [{ "type": "valid" }, { "type": "solids", "count": 1 }] }).to_string();
        let reply = handle(&tool(
            "check",
            json!({ "recipe": box_recipe(), "rules": rules }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["ok"], true, "{text}");
        assert_eq!(answer["result"], "a");
        let volume = answer["volume"].as_f64().unwrap();
        assert!((volume - 8.0).abs() < 1e-9, "{volume}: {text}");
        let area = answer["area"].as_f64().unwrap();
        assert!((area - 24.0).abs() < 1e-9, "{area}: {text}");
        assert_eq!(answer["checks"]["passed"], 2, "{text}");
        assert_eq!(answer["checks"]["failed"], 0, "{text}");
        assert_eq!(answer["checks"]["total"], 2, "{text}");
        assert_eq!(answer["summary"], "OK 2 checks", "{text}");
    }

    #[test]
    fn a_misspelt_argument_is_refused_with_the_tools_own_list() {
        let reply = handle(&tool(
            "check",
            json!({ "recipe": box_recipe(), "rule": {"rules": []} }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("check does not take 'rule'"), "{text}");
        assert!(text.contains("'rules' or 'rules_path'"), "{text}");
    }

    #[test]
    fn a_recipe_may_be_a_json_object_instead_of_text() {
        let reply = handle(&tool(
            "measure",
            json!({
                "recipe": {
                    "ops": [{"id": "a", "op": "box", "size": [2, 2, 2], "line": 1}],
                    "result": "a"
                }
            }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert!((answer["volume"].as_f64().unwrap() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn rules_may_be_a_json_object_instead_of_text() {
        let reply = handle(&tool(
            "check",
            json!({
                "recipe": box_recipe(),
                "rules": {"rules": [{"type": "valid"}, {"type": "solids", "count": 1}]}
            }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let answer: Value = serde_json::from_str(text).unwrap();
        assert_eq!(answer["checks"]["passed"], 2, "{text}");
    }

    #[test]
    fn a_wrong_typed_argument_is_refused_not_silently_ignored() {
        let cases = [
            (
                "run_model",
                json!({ "recipe": box_recipe(), "step_out": 3 }),
                "step_out",
                "a string",
            ),
            (
                "inspect",
                json!({ "recipe": box_recipe(), "what": 3 }),
                "what",
                "a string",
            ),
            (
                "render",
                json!({ "recipe": box_recipe(), "out": 3 }),
                "out",
                "a string",
            ),
            (
                "export",
                json!({ "recipe": box_recipe(), "out": 3 }),
                "out",
                "a string",
            ),
            (
                "export",
                json!({ "recipe": box_recipe(), "out": "a.step", "deflection": "x" }),
                "deflection",
                "a number",
            ),
            ("import_step", json!({ "path": 3 }), "path", "a string"),
            (
                "import_step",
                json!({ "path": "a.step", "out": 3 }),
                "out",
                "a string",
            ),
            ("help", json!({ "topic": 3 }), "topic", "a string"),
            (
                "measure",
                json!({ "recipe": box_recipe(), "recipe_path": 3 }),
                "recipe_path",
                "a string",
            ),
            (
                "check",
                json!({ "recipe": box_recipe(), "rules_path": 3 }),
                "rules_path",
                "a string",
            ),
        ];
        for (name, arguments, key, expected) in cases {
            let reply = handle(&tool(name, arguments)).unwrap();
            assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
            let text = reply["result"]["content"][0]["text"].as_str().unwrap();
            assert!(text.contains(key), "{name}: {text}");
            assert!(text.contains(expected), "{name}: {text}");
            assert!(text.contains("must be"), "{name}: {text}");
        }
    }

    #[test]
    fn a_non_json_inline_recipe_says_what_it_accepts() {
        let reply = handle(&tool("measure", json!({ "recipe": 42 }))).unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("JSON object"), "{text}");
        assert!(text.contains("number"), "{text}");
    }

    #[test]
    fn a_bad_recipe_comes_back_as_the_kernel_refusal() {
        let reply = handle(&tool(
            "run_model",
            json!({ "recipe": "{\"ops\": [], \"result\": \"a\"}" }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("BAD_INPUT"), "{text}");
    }

    #[test]
    fn base64_matches_the_rfc_4648_vectors() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
        assert_eq!(base64(&[0xFF, 0xFE, 0xFD]), "//79");
    }

    #[test]
    fn render_returns_the_picture_as_image_content_and_the_size_as_text() {
        let reply = handle(&tool("render", json!({ "recipe": box_recipe() }))).unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let content = reply["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[0]["mimeType"], "image/png");
        let shape = build_result(&Recipe::parse(&box_recipe()).unwrap())
            .unwrap()
            .shape;
        let png = kern_render::render(&shape, "a").unwrap().png;
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(content[0]["data"], base64(&png));
        assert_eq!(content[1]["type"], "text");
        let text = content[1]["text"].as_str().unwrap();
        assert!(text.contains("size X 2 x Y 2 x Z 2 mm"), "{text}");
    }

    #[test]
    fn render_writes_the_same_picture_to_out() {
        let out = std::env::temp_dir().join(format!("kern_mcp_render_{}.png", std::process::id()));
        let out_text = out.to_string_lossy().to_string();
        let reply = handle(&tool(
            "render",
            json!({ "recipe": box_recipe(), "out": out_text }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null, "{reply}");
        let written = std::fs::read(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        assert_eq!(reply["result"]["content"][0]["data"], base64(&written));
    }

    #[test]
    fn render_of_a_recipe_that_does_not_build_is_the_kernel_refusal() {
        let reply = handle(&tool(
            "render",
            json!({ "recipe": "{\"ops\": [], \"result\": \"a\"}" }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let content = reply["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        assert!(content[0]["text"].as_str().unwrap().contains("BAD_INPUT"));
    }

    #[test]
    fn export_writes_a_readable_step_file() {
        let dir = std::env::temp_dir();
        let out = dir.join(format!("kern_mcp_export_{}.step", std::process::id()));
        let out_text = out.to_string_lossy().to_string();
        let reply = handle(&tool(
            "export",
            json!({ "recipe": box_recipe(), "out": out_text }),
        ))
        .unwrap();
        assert_eq!(reply["result"]["isError"], Value::Null);
        let written = std::fs::read_to_string(&out).unwrap();
        assert!(written.starts_with("ISO-10303-21;"), "{}", &written[..40]);
        std::fs::remove_file(&out).unwrap();
    }
}
