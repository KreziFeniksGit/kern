//! `kern` — the command line the judge talks to.
//!
//! Contract (oracle/oracle.py):
//!
//! ```text
//! kern run RECIPE.json --out FILE.step
//!   exit 0: FILE.step was written
//!   exit 1: clean refusal, one JSON error line on stdout, no STEP file
//! ```
//!
//! Anything else is a crash and always counts as a failure, so this file keeps
//! the exit paths small: `dispatch` either succeeds or returns one error.
//!
//! Exit codes:
//!   0  the command succeeded;
//!   1  the kernel refused the recipe or a `check` rule failed;
//!   2  the command line itself was wrong (bad flag, missing path, unknown
//!      command). The same JSON line is printed, with code `BAD_INPUT`.
//!
//! Every command accepts `--help` (or `-h`), and `kern help COMMAND` prints
//! the same text, so a caller never has to guess a flag.

mod batch;
mod drawing;
mod ops;
mod validate;

#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use kern_script::{
    Detail, History, KernelError, MeshKind, MeshWritten, Recipe, attach_solid_warnings,
    build_checked, build_history, build_reply, check_answer, entity_lists, has_extension,
    import_reply, measure_file, mesh_reply, model_reply, nearest, read_step_solid, read_text,
    render_recipe, step_stl_message, stl_options, write_imported_step,
    write_mesh_file_with_mass_and_encoding, write_png_file, write_step_file,
};
use serde_json::{Value, json};

const USAGE: &str = "usage: kern <command> [arguments]

commands:
  build    RECIPE.json [-o|--out FILE.step] [--stl FILE.stl] [--ascii|--binary] [--deflection LENGTH] [--angle DEG] [--max-edge LENGTH]
  run      RECIPE.json --out FILE.step
  measure  RECIPE.json | FILE.step
  inspect  RECIPE.json
  check    RECIPE.json --rules rules.json
  mesh     RECIPE.json --out FILE.stl [--format stl|3mf] [--ascii|--binary] [--deflection LENGTH] [--angle DEG] [--max-edge LENGTH]
  read     FILE.step --out FILE.step
  render   RECIPE.json --out FILE.png
  drawing  RECIPE.json|FILE.step (--face NAME|--near X,Y,Z|--section AXIS=VALUE|--view top|front|side) --out FILE.dxf|.svg [--hidden] [--json]
  ops      [--json]
  validate RECIPE.json [--json]
  batch    RECIPE1 RECIPE2 ... | --list FILE [--timeout SECONDS] [--json]
  help     [command]

Every command except 'help' accepts --json: stdout is then exactly one JSON
object with ok:true, or the same ok:false error line printed on refusal.
Run 'kern help <command>' or 'kern <command> --help' for one command.
Exit codes: 0 success, 1 the kernel refused or a check failed, 2 command-line misuse.";

const BUILD_HELP: &str =
    "usage: kern build RECIPE.json [-o|--out FILE.step] [--stl FILE.stl] [--ascii|--binary] [--deflection LENGTH] [--angle DEG] [--max-edge LENGTH] [--json]

Build the recipe once and write a STEP file, an STL file, or both.
  -o, --out FILE.step   write the exact B-rep as STEP
  --stl FILE.stl        write a triangle mesh as STL (ASCII up to 50,000
                        triangles, binary above; see --ascii and --binary)
  --ascii               force ASCII STL even above 50,000 triangles
  --binary              force binary STL even below 50,000 triangles
  --deflection LENGTH   largest triangle-to-surface distance for STL (default 0.05 at printer scale)
  --angle DEG           largest turn between neighbouring STL triangle normals, in degrees
  --max-edge LENGTH     largest STL triangle edge length, in mm
  --json                print one JSON object with the paths, byte sizes and counts

At least one of -o/--out and --stl is required. --out=FILE.step is also
accepted. '-o' writes STEP only, so a .stl or .3mf path is refused; '--stl'
writes STL only, so a .step path is refused; for 3MF use 'kern mesh RECIPE.json
--out FILE.3mf'. --ascii and --binary apply only to STL and cannot be combined.
The recipe is built once, so asking for both costs one build, not two. The STL
is refined further when needed to keep its signed volume within 0.1% of the
exact volume. Exit 0 when both files were written; exit 1 with one JSON error
line when the recipe is refused.";

const RUN_HELP: &str = "usage: kern run RECIPE.json --out FILE.step [--json]

Build the recipe and write the result as STEP. This is the judge's command:
  exit 0  FILE.step was written
  exit 1  clean refusal, one JSON error line on stdout, no STEP file
  --json  print one JSON object with the path, byte size and face count

--out=FILE.step is also accepted. A partial file is never left behind.
'run' writes STEP only: an --out path ending in .stl or .3mf is refused with a
hint to use 'kern mesh RECIPE.json --out FILE.stl'.";

const MEASURE_HELP: &str = "usage: kern measure RECIPE.json [--json]
       kern measure FILE.step [--json]

Build the recipe (or read the STEP solid), check that the result is a closed
solid, and print its exact mass properties and bounding box as one JSON line:
volume, area, centre of mass, inertia and bbox (min and max corners, plus
size, in mm). The output is the same with or without --json. For face and
edge names run 'kern inspect RECIPE.json --json'.";

const INSPECT_HELP: &str = "usage: kern inspect RECIPE.json [--json]

Build the recipe and print every operation, its id and the shape it produced,
so a caller can see the names and history instead of guessing them.
With --json the report also lists the face, edge and vertex names and the
bounding box as one JSON object, plus face_list and edge_list: each face and
edge with its name, kind and a \"near\" point to copy into a selector.";

const CHECK_HELP: &str = "usage: kern check RECIPE.json --rules rules.json [--json]

Build the recipe, run the rule file against it, and print the report. Exit 0
when every rule passes; exit 1 when any rule fails, with the failing rule and
the measured value named in the report. With --json the report is one JSON
object carrying ok and the per-rule list: name, passed, measured and limit.";

const MESH_HELP: &str = "usage: kern mesh RECIPE.json --out FILE.stl [--format stl|3mf] [--ascii|--binary] [--deflection LENGTH] [--angle DEG] [--max-edge LENGTH] [--json]

Build the recipe and write an STL triangle mesh (the default) or a 3MF package.
--format selects stl or 3mf; when it is not given, an --out path ending in .3mf
writes 3MF and any other path writes STL. 3MF is one mesh object in millimetres
with counter-clockwise outward triangles (use a .3mf --out path, for example
'kern mesh gear.json --out gear.3mf'). STL defaults to ASCII for small meshes
and switches to binary above 50,000 triangles, so large meshes stay small on
disk; --ascii forces ASCII text and --binary forces binary (they cannot be
combined and apply only to STL). --deflection is the largest allowed distance
between a triangle and the exact surface; the default 0.05 mm is finer than an
FDM printer can show, and scales with the bounding diagonal below 10 mm or
above 1000 mm. --angle limits how far neighbouring triangle normals may turn,
in degrees; --max-edge limits the longest triangle edge, in mm. The mesh is
refined further when needed to keep its signed volume within 0.1% of the exact
volume. 'mesh' does not write STEP: an --out path ending in .step or .stp is
refused with a hint to use 'kern build'. With --json the answer also gives the
byte size, STL encoding, B-rep face count, triangle count and tolerances.";

const READ_HELP: &str = "usage: kern read FILE.step --out FILE.step [--json]

Read a STEP solid, check that it is closed, and write it again in this build's
layout. A STEP file with an unsupported surface is refused with
NOT_IMPLEMENTED, naming the surface. With --json the answer gives the output
path, byte size and entity counts.";

const RENDER_HELP: &str = "usage: kern render RECIPE.json --out FILE.png [--json]

Build the recipe and write an isometric PNG preview with a size caption.
With --json the answer gives the PNG path, width, height, bounding box and
view names.";

const DRAWING_HELP: &str =
    "usage: kern drawing RECIPE.json|FILE.step --out FILE.dxf|FILE.svg [--json]
       kern drawing RECIPE.json --face NAME --out FILE.dxf|FILE.svg
       kern drawing RECIPE.json --near X,Y,Z --out FILE.dxf|FILE.svg
       kern drawing RECIPE.json --section AXIS=VALUE --out FILE.dxf|FILE.svg
       kern drawing RECIPE.json --view top|front|side [--hidden] --out FILE.dxf|FILE.svg

Write a 2D drawing of a solid for laser cutting or checking: DXF R12 or SVG,
picked from the --out extension (or --format dxf|svg). Exactly one of:
  --face NAME          outline of one planar face, named as in 'kern inspect' (e.g. plate.zmax)
  --near X,Y,Z         outline of the planar face containing this point (from inspect's near)
  --section AXIS=VALUE section at an axis-aligned plane, e.g. --section z=5 or --section x=0
  --view top|front|side  orthographic projection with exact edges and silhouette curves
  --hidden             include hidden curves (projection only) on the hidden layer
  --out FILE           where to write the drawing (.dxf or .svg)
  --format dxf|svg    override the format chosen from the extension
Coordinates are millimetres in the face plane or section plane; the JSON report
gives the axes and origin, entity counts, area and perimeter (face/section).
A non-planar face, a plane that misses the solid or bad options are refused
with the usual one-line JSON error.";

const OPS_HELP: &str = "usage: kern ops [--json]

List every recipe operation the parser accepts, with each parameter's name,
type, required or optional status, units and one-line meaning, plus one or more
minimal valid example recipes per operation. The table is read from the
parser's own operation list; thread and knurl are listed as named refusals.
With --json the list is one JSON object carrying common_parameters,
selector_fields and ops (each with example and examples).";

const VALIDATE_HELP: &str = "usage: kern validate RECIPE.json [--json]

Parse and type-check a recipe and report every problem in one pass, each with
op, code, message and a hint, plus line when the problem belongs to a recipe
line (document-level problems omit it). When there are no problems the recipe
is also built only to count its solids: a valid result with more than one
separate solid gets a warning (text: 'warning: ...'; --json: a 'warnings'
list) while still exiting 0, because print-in-place parts are intentional.
Exit 0 when the recipe is valid, 1 when any problem is found, 2 for
command-line misuse. With --json the answer is one JSON object
{ok, problems:[...]}, plus warnings:[...] when there is a warning.";

const BATCH_HELP: &str = "usage: kern batch RECIPE1 RECIPE2 ... [--timeout SECONDS] [--json]
       kern batch --list FILE [--timeout SECONDS] [--json]

Measure many recipes and print one JSON line per recipe in the given order.
Each recipe is measured in its own short-lived worker process, so a recipe that
crashes the kernel cannot stop the others. A success line carries recipe and
ok:true with the same measured fields as 'kern measure' (result, volume, area,
center, inertia, bbox). A failed recipe prints ok:false with recipe and the
usual error object and does not stop the remaining recipes. --timeout SECONDS
(a positive number, fractions allowed) kills a recipe that runs longer than
that: its line has ok:false, timed_out:true and error.code BAD_INPUT. A worker
that crashes or prints no JSON reply gives ok:false, crashed:true and
error.code BAD_INPUT.
--list reads one recipe path per line; blank lines and lines starting with #
are skipped and relative paths resolve from the list file's folder. Exit 0 when
every recipe measured, 1 when any failed, 2 for command-line misuse. The output
is already JSON lines, so --json changes nothing.";

const HELP_HELP: &str = "usage: kern help [command]

Print the general help, or the help for one command. The same text is printed
by 'kern <command> --help'. The --json flag is described in docs/AI-CLI.md.";

/// A command-line failure: the JSON error line, plus whether the fault is in
/// the command line itself (exit 2) rather than in the recipe (exit 1).
struct CliError {
    error: KernelError,
    usage: bool,
}

impl CliError {
    fn refusal(error: KernelError) -> Self {
        Self {
            error,
            usage: false,
        }
    }
}

impl From<KernelError> for CliError {
    fn from(error: KernelError) -> Self {
        Self::refusal(error)
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match dispatch(&args) {
        Ok(code) => code,
        Err(failure) => {
            stdout_line(&failure.error.reply_line());
            if failure.usage {
                ExitCode::from(2)
            } else {
                ExitCode::from(1)
            }
        }
    }
}

/// Write text to stdout, ignoring a closed pipe. A reader such as `head` or
/// `more` may stop early; that must end the command quietly, not panic with
/// "failed printing to stdout".
pub(crate) fn write_stdout(text: &str) {
    use std::io::Write;
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    let _ = lock.write_all(text.as_bytes());
    let _ = lock.flush();
}

/// [`write_stdout`] with a trailing newline.
pub(crate) fn stdout_line(text: &str) {
    let mut line = String::with_capacity(text.len() + 1);
    line.push_str(text);
    line.push('\n');
    write_stdout(&line);
}

/// Pick the command and run it. `--json` is a global flag: it is accepted
/// anywhere after the binary name and is removed before the command sees its
/// arguments, so every command parser stays unchanged.
fn dispatch(args: &[OsString]) -> Result<ExitCode, CliError> {
    let mut json = false;
    let mut kept: Vec<OsString> = Vec::with_capacity(args.len());
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            kept.push(arg.clone());
        }
    }
    let Some(first) = kept.first() else {
        return Err(usage_error("no command given"));
    };
    let command = first
        .to_str()
        .ok_or_else(|| usage_error("the command is not valid UTF-8"))?;
    let rest = &kept[1..];
    match command {
        "build" => with_help(rest, BUILD_HELP, json, build),
        "run" => with_help(rest, RUN_HELP, json, run),
        "measure" => with_help(rest, MEASURE_HELP, json, measure),
        "inspect" => with_help(rest, INSPECT_HELP, json, inspect),
        "check" => with_help(rest, CHECK_HELP, json, check),
        "mesh" => with_help(rest, MESH_HELP, json, mesh),
        "read" => with_help(rest, READ_HELP, json, read_step),
        "render" => with_help(rest, RENDER_HELP, json, render),
        "drawing" => with_help(rest, DRAWING_HELP, json, drawing::run),
        "ops" => with_help(rest, OPS_HELP, json, ops::run),
        "validate" => with_help(rest, VALIDATE_HELP, json, validate::run),
        "batch" => with_help(rest, BATCH_HELP, json, batch::run),
        "help" => help(rest),
        "--version" | "-V" => {
            stdout_line(&format!("kern {}", env!("CARGO_PKG_VERSION")));
            Ok(ExitCode::SUCCESS)
        }
        "--help" | "-h" => {
            stdout_line(USAGE);
            Ok(ExitCode::SUCCESS)
        }
        other => Err(unknown_command(other)),
    }
}

/// Run a command, or print its help when `--help`/`-h` is anywhere in its
/// arguments. A help request never reads or writes a file.
fn with_help<F>(args: &[OsString], help: &str, json: bool, command: F) -> Result<ExitCode, CliError>
where
    F: FnOnce(&[OsString], bool) -> Result<ExitCode, CliError>,
{
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        stdout_line(help);
        return Ok(ExitCode::SUCCESS);
    }
    command(args, json)
}

/// Print one JSON object on one line. Serializing a plain `Value` cannot fail,
/// but a contract that says "one JSON object" never falls back to silence.
fn emit_json(value: &Value) {
    match serde_json::to_string(value) {
        Ok(line) => stdout_line(&line),
        Err(_) => stdout_line(
            &KernelError::bad_input("", 0, "could not format the result as JSON").reply_line(),
        ),
    }
}

/// `kern help [command]`: general help, or one command's help.
fn help(args: &[OsString]) -> Result<ExitCode, CliError> {
    let Some(topic) = args.first() else {
        stdout_line(USAGE);
        return Ok(ExitCode::SUCCESS);
    };
    if topic == "--help" || topic == "-h" {
        stdout_line(HELP_HELP);
        return Ok(ExitCode::SUCCESS);
    }
    let topic = topic
        .to_str()
        .ok_or_else(|| usage_error("the help topic is not valid UTF-8"))?;
    if args.len() > 1 {
        return Err(usage_error("'kern help' takes at most one command name"));
    }
    match topic {
        "build" => stdout_line(BUILD_HELP),
        "run" => stdout_line(RUN_HELP),
        "measure" => stdout_line(MEASURE_HELP),
        "inspect" => stdout_line(INSPECT_HELP),
        "check" => stdout_line(CHECK_HELP),
        "mesh" => stdout_line(MESH_HELP),
        "read" => stdout_line(READ_HELP),
        "render" => stdout_line(RENDER_HELP),
        "drawing" => stdout_line(DRAWING_HELP),
        "ops" => stdout_line(OPS_HELP),
        "validate" => stdout_line(VALIDATE_HELP),
        "batch" => stdout_line(BATCH_HELP),
        "help" => stdout_line(HELP_HELP),
        other => return Err(unknown_command(other)),
    }
    Ok(ExitCode::SUCCESS)
}

const COMMANDS: [&str; 13] = [
    "build", "run", "measure", "inspect", "check", "mesh", "read", "render", "drawing", "ops",
    "validate", "batch", "help",
];

/// An unknown command or help topic, with the nearest command when there is
/// one: `unknown command 'bulid'; did you mean 'build'?`
fn unknown_command(name: &str) -> CliError {
    let suggestion = match (nearest(name, COMMANDS), name) {
        (Some(command), _) => format!("; did you mean '{command}'?"),
        (None, "export" | "convert" | "save") => {
            "; use 'run' to write STEP, 'mesh' for STL or 3MF, 'drawing' for DXF or SVG".to_string()
        }
        (None, "info" | "volume" | "bbox") => "; did you mean 'measure'?".to_string(),
        (None, "list" | "schema") => "; did you mean 'ops'?".to_string(),
        (None, _) => String::new(),
    };
    usage_error(&format!("unknown command '{name}'{suggestion}"))
}

/// An option a command does not have: the nearest real one, then all of them.
/// Without the list a caller has to search the usage text of every command.
fn unknown_option(command: &str, text: &str, options: &[&str]) -> CliError {
    let name = text.split('=').next().unwrap_or(text);
    let meant = match name {
        "-o" | "--output" | "-out" | "--outfile" | "--file" => Some("--out"),
        "--tolerance" | "--tol" | "--linear-deflection" => Some("--deflection"),
        "--angular-deflection" | "--angle-deg" => Some("--angle"),
        "--text" => Some("--ascii"),
        _ => None,
    }
    .filter(|option| options.contains(option))
    .or_else(|| nearest(name, options.iter().copied()));
    let guess = meant.map_or_else(String::new, |option| format!(" did you mean '{option}'?"));
    usage_error(&format!(
        "unknown option '{text}' for 'kern {command}';{guess} its options are {} and --json",
        options.join(", ")
    ))
}

/// Everything `kern run` needs.
struct RunArgs {
    /// The JSON recipe to build.
    recipe: PathBuf,
    /// Where the STEP file would go.
    out: PathBuf,
}

/// Read the recipe, build it, and print its mass properties as one JSON line.
/// The answer is already one JSON object, so `--json` changes nothing.
fn measure(args: &[OsString], _json: bool) -> Result<ExitCode, CliError> {
    let path = parse_single_path(args, "recipe", "measure")?;
    test_crash_hook(&path);
    let measured = measure_file(&path)?;
    stdout_line(&measured.reply_line());
    Ok(ExitCode::SUCCESS)
}

/// Test-only fault injection for the batch crash test: when the environment
/// variable `KERN_TEST_CRASH_RECIPE=<text>` is set, `kern measure` aborts for
/// a recipe path containing `<text>`, so a test can prove one crashing recipe
/// does not stop the rest of a batch. Nothing happens unless that variable is
/// set explicitly; no recipe can trigger it by itself.
fn test_crash_hook(path: &std::path::Path) {
    if let Ok(pattern) = std::env::var("KERN_TEST_CRASH_RECIPE") {
        if !pattern.is_empty() && path.to_string_lossy().contains(&pattern) {
            std::process::abort();
        }
    }
}

/// Read the recipe, build it, and print its names and history as short text,
/// or as one JSON object that also lists the names and the bounding box.
fn inspect(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let recipe_path = parse_single_path(args, "recipe", "inspect")?;
    let text = read_text(&recipe_path, "recipe")?;
    let recipe = Recipe::parse(&text)?;
    let history = build_history(&recipe)?;
    if json_output {
        emit_json(&inspect_json(&history));
    } else {
        write_stdout(&history.report());
    }
    Ok(ExitCode::SUCCESS)
}

/// The `--json` answer of `kern inspect`: the result, counts, entity names,
/// one history entry per operation, and the bounding box.
fn inspect_json(history: &History) -> Value {
    let history_lines: Vec<Value> = history
        .ops
        .iter()
        .map(|op| {
            let inputs: Vec<Value> = op
                .inputs
                .iter()
                .map(|input| {
                    json!({
                        "id": input.id,
                        "kept": input.kept,
                        "total": input.total,
                    })
                })
                .collect();
            json!({
                "op": op.kind,
                "id": op.id,
                "line": op.line,
                "new_faces": op.new_faces,
                "inputs": inputs,
            })
        })
        .collect();
    let mut reply = json!({
        "ok": true,
        "result": history.result_id,
        "line": history.result_line,
        "solids": history.shape.solid_count(),
        "valid": true,
        "faces": &history.face_names,
        "edges": &history.edge_names,
        "vertices": &history.vertex_names,
        "volume": history.mass.volume,
        "area": history.mass.area,
        "history": history_lines,
    });
    // The names alone cannot be used in a selector; these carry the points.
    let (faces, edges) = entity_lists(history, Detail::All);
    reply["face_list"] = faces;
    reply["edge_list"] = edges;
    attach_solid_warnings(&mut reply, history.shape.solid_count());
    if let Ok((low, high)) = kern_topo::bounds(&history.shape) {
        let size = high - low;
        reply["size"] = json!([size.x, size.y, size.z]);
        reply["bbox"] = json!({
            "min": [low.x, low.y, low.z],
            "max": [high.x, high.y, high.z],
        });
    }
    reply
}

/// Read the recipe and the rule file, and print the check report as short text
/// or as one JSON object carrying the generic per-rule list.
fn check(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let CheckArgs { recipe, rules } = parse_check_args(args)?;
    let recipe_text = read_text(&recipe, "recipe")?;
    let rules_text = read_text(&rules, "rules")?;
    let recipe = Recipe::parse(&recipe_text)?;
    let answer = check_answer(&recipe, &rules_text)?;
    if json_output {
        emit_json(&answer.json());
    } else {
        write_stdout(&answer.report.text());
    }
    if answer.report.ok() {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

/// Read the recipe and ask the kernel to build it and write STEP.
fn run(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let RunArgs {
        recipe: recipe_path,
        out,
    } = parse_run_args(args, "run")?;
    if has_extension(&out, "stl") {
        return Err(usage_error(&step_stl_message(&out)));
    }
    if has_extension(&out, "3mf") {
        return Err(usage_error(&format!(
            "'kern run' writes a STEP solid, not a 3MF mesh, so it will not write '{}'. \
             Give a .step path, or use 'kern mesh {} --out {} --format 3mf'.",
            out.display(),
            recipe_path.display(),
            out.display()
        )));
    }
    let text = read_text(&recipe_path, "recipe")?;
    let recipe = Recipe::parse(&text)?;
    let reply = model_reply(&recipe, Some(&out))?;
    if json_output {
        emit_json(&reply);
    }
    Ok(ExitCode::SUCCESS)
}

/// Everything `kern build` needs.
struct BuildArgs {
    /// The JSON recipe to build.
    recipe: PathBuf,
    /// Where the STEP file goes, when asked for.
    step: Option<PathBuf>,
    /// Where the STL file goes, when asked for.
    stl: Option<PathBuf>,
    /// Largest allowed distance between a triangle and the exact surface.
    deflection: Option<f64>,
    /// Largest allowed turn between neighbouring triangle normals, in degrees.
    angle: Option<f64>,
    /// Largest allowed triangle edge length, in mm.
    max_edge: Option<f64>,
    /// STL encoding when forced with --ascii or --binary; auto when absent.
    encoding: Option<kern_mesh::StlEncoding>,
}

/// Build the recipe once and write a STEP file, an STL file, or both.
fn build(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let BuildArgs {
        recipe: recipe_path,
        step,
        stl,
        deflection,
        angle,
        max_edge,
        encoding,
    } = parse_build_args(args)?;
    let text = read_text(&recipe_path, "recipe")?;
    let recipe = Recipe::parse(&text)?;
    if let Some(step) = &step {
        if has_extension(step, "stl") {
            return Err(CliError::refusal(KernelError::bad_input(
                "",
                0,
                format!(
                    "'kern build -o' writes a STEP solid, not an STL file, so it will not \
                     write '{}'. Give the STL path to 'kern build {} -o FILE.step --stl {}' \
                     or use 'kern mesh {} --out {}'.",
                    step.display(),
                    recipe_path.display(),
                    step.display(),
                    recipe_path.display(),
                    step.display()
                ),
            )));
        }
        if has_extension(step, "3mf") {
            return Err(CliError::refusal(KernelError::bad_input(
                "",
                0,
                format!(
                    "'kern build -o' writes a STEP solid, not a 3MF mesh, so it will not \
                     write '{}'. Give a .step path to 'kern build' or use 'kern mesh {} \
                     --out {} --format 3mf'.",
                    step.display(),
                    recipe_path.display(),
                    step.display()
                ),
            )));
        }
    }
    if let Some(stl) = &stl {
        if has_extension(stl, "step") || has_extension(stl, "stp") {
            return Err(CliError::refusal(KernelError::bad_input(
                "",
                0,
                format!(
                    "'kern build --stl' writes an STL mesh, not a STEP solid, so it will \
                     not write '{}'. Give a .stl path, or give the .step path to \
                     'kern build {} -o {}'.",
                    stl.display(),
                    recipe_path.display(),
                    stl.display()
                ),
            )));
        }
        if has_extension(stl, "3mf") {
            return Err(CliError::refusal(KernelError::bad_input(
                "",
                0,
                format!(
                    "'kern build --stl' writes an STL mesh, not a 3MF mesh, so it will not \
                     write '{}'. Give a .stl path, or use 'kern mesh {} --out {} \
                     --format 3mf'.",
                    stl.display(),
                    recipe_path.display(),
                    stl.display()
                ),
            )));
        }
    }
    let (built, mass) = build_checked(&recipe)?;
    let mut step_done = None;
    if let Some(step) = &step {
        let bytes = write_step_file(&built.shape, &built.id, step)?;
        step_done = Some((step.as_path(), bytes));
    }
    let mut stl_done: Option<(PathBuf, kern_mesh::MeshOptions, MeshWritten)> = None;
    if let Some(stl) = stl {
        let options = stl_options(&built.shape, deflection, angle, max_edge);
        let encoding = encoding.unwrap_or(kern_mesh::StlEncoding::Auto);
        let written = write_mesh_file_with_mass_and_encoding(
            &built.shape,
            &built.id,
            &stl,
            &options,
            MeshKind::Stl,
            encoding,
            &mass,
        )?;
        stl_done = Some((stl, options, written));
    }
    if json_output {
        let stl_ref = stl_done
            .as_ref()
            .map(|(path, options, written)| (path.as_path(), options, written));
        let reply = build_reply(&built, step_done, stl_ref);
        emit_json(&reply);
    }
    Ok(ExitCode::SUCCESS)
}

/// Everything `kern read` needs.
struct ReadArgs {
    /// The STEP file to read.
    input: PathBuf,
    /// Where the rewritten STEP file goes.
    out: PathBuf,
}

/// Read a STEP file, check it is a closed solid, and write it again.
fn read_step(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let ReadArgs { input, out } = parse_read_args(args)?;
    let solid = read_step_solid(&input, "import")?;
    let bytes = write_imported_step(&solid.shape, &input, &out)?;
    if json_output {
        emit_json(&import_reply(&solid, &input, Some((&out, bytes))));
    }
    Ok(ExitCode::SUCCESS)
}

/// The mesh file formats `kern mesh` can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MeshFormat {
    /// STL: ASCII up to 50,000 triangles, binary above unless forced.
    Stl,
    /// Minimal 3MF core package in millimetres.
    ThreeMf,
}

/// Everything `kern mesh` needs.
struct MeshArgs {
    /// The JSON recipe to build.
    recipe: PathBuf,
    /// Where the mesh file goes.
    out: PathBuf,
    /// Largest allowed distance between a triangle and the exact surface.
    deflection: Option<f64>,
    /// Largest allowed turn between neighbouring triangle normals, in degrees.
    angle: Option<f64>,
    /// Largest allowed triangle edge length, in mm.
    max_edge: Option<f64>,
    /// Output format; STL when not given.
    format: Option<MeshFormat>,
    /// STL encoding when forced with --ascii or --binary; auto when absent.
    encoding: Option<kern_mesh::StlEncoding>,
}

/// Read the recipe, build it, and write a triangle mesh as STL or 3MF.
fn mesh(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let MeshArgs {
        recipe: recipe_path,
        out,
        deflection,
        angle,
        max_edge,
        format,
        encoding,
    } = parse_mesh_args(args)?;
    if has_extension(&out, "step") || has_extension(&out, "stp") {
        return Err(CliError::refusal(KernelError::bad_input(
            "",
            0,
            format!(
                "'kern mesh' writes an STL or 3MF triangle mesh, not a STEP solid, so it \
                 will not write '{}'. Give --out a .stl or .3mf path, or use 'kern build {} \
                 -o {}'.",
                out.display(),
                recipe_path.display(),
                out.display()
            ),
        )));
    }
    let format = match format {
        Some(format) => format,
        None if has_extension(&out, "3mf") => MeshFormat::ThreeMf,
        None => MeshFormat::Stl,
    };
    if format == MeshFormat::ThreeMf && encoding.is_some() {
        return Err(usage_error(
            "--ascii and --binary only apply to STL; 3MF is already a binary package. \
             Drop the flag or pass --format stl",
        ));
    }
    let text = read_text(&recipe_path, "recipe")?;
    let recipe = Recipe::parse(&text)?;
    let (built, mass) = build_checked(&recipe)?;
    let options = stl_options(&built.shape, deflection, angle, max_edge);
    let kind = match format {
        MeshFormat::Stl => MeshKind::Stl,
        MeshFormat::ThreeMf => MeshKind::ThreeMf,
    };
    let encoding = encoding.unwrap_or(kern_mesh::StlEncoding::Auto);
    let written = write_mesh_file_with_mass_and_encoding(
        &built.shape,
        &built.id,
        &out,
        &options,
        kind,
        encoding,
        &mass,
    )?;
    if json_output {
        emit_json(&mesh_reply(&built, &out, &options, kind, &written));
    }
    Ok(ExitCode::SUCCESS)
}

/// Read the recipe, build it, and write a picture of the result as PNG.
fn render(args: &[OsString], json_output: bool) -> Result<ExitCode, CliError> {
    let RunArgs {
        recipe: recipe_path,
        out,
    } = parse_run_args(args, "render")?;
    let recipe = Recipe::parse(&read_text(&recipe_path, "recipe")?)?;
    let (built, picture) = render_recipe(&recipe)?;
    write_png_file(&picture, &built.id, &out)?;
    if json_output {
        emit_json(&json!({
            "ok": true,
            "result": built.id,
            "format": "png",
            "path": out.display().to_string(),
            "bytes": picture.png.len(),
            "width": picture.width,
            "height": picture.height,
            "bbox": {
                "min": picture.min,
                "max": picture.max,
            },
            "views": ["top", "front", "right", "isometric"],
        }));
    } else {
        stdout_line(&format!("wrote {}: {}", out.display(), picture.summary()));
    }
    Ok(ExitCode::SUCCESS)
}

/// Parse `RECIPE.json -o FILE.step [--stl FILE.stl] [--deflection LENGTH]
/// [--angle DEG] [--max-edge LENGTH]` in any order. `--out` is accepted as
/// another name for `-o`.
fn parse_build_args(args: &[OsString]) -> Result<BuildArgs, CliError> {
    let mut recipe: Option<PathBuf> = None;
    let mut step: Option<PathBuf> = None;
    let mut stl: Option<PathBuf> = None;
    let mut deflection: Option<f64> = None;
    let mut angle: Option<f64> = None;
    let mut max_edge: Option<f64> = None;
    let mut encoding: Option<kern_mesh::StlEncoding> = None;
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let text = arg.to_string_lossy();
        if text == "-o" || text == "--out" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error(&format!("{text} needs a file path after it")))?;
            set_step(&mut step, PathBuf::from(value))?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--out=") {
            if value.is_empty() {
                return Err(usage_error("--out needs a file path after it"));
            }
            set_step(&mut step, PathBuf::from(value))?;
            index += 1;
        } else if text == "--stl" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--stl needs a file path after it"))?;
            set_stl(&mut stl, PathBuf::from(value))?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--stl=") {
            if value.is_empty() {
                return Err(usage_error("--stl needs a file path after it"));
            }
            set_stl(&mut stl, PathBuf::from(value))?;
            index += 1;
        } else if text == "--deflection" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--deflection needs a length after it"))?;
            set_deflection(&mut deflection, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--deflection=") {
            set_deflection(&mut deflection, &OsString::from(value))?;
            index += 1;
        } else if text == "--angle" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--angle needs a number of degrees after it"))?;
            set_angle(&mut angle, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--angle=") {
            set_angle(&mut angle, &OsString::from(value))?;
            index += 1;
        } else if text == "--max-edge" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--max-edge needs a length after it"))?;
            set_max_edge(&mut max_edge, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--max-edge=") {
            set_max_edge(&mut max_edge, &OsString::from(value))?;
            index += 1;
        } else if text == "--ascii" || text == "--binary" {
            set_stl_encoding(&mut encoding, &text)?;
            index += 1;
        } else if text.starts_with('-') && text != "-" {
            return Err(unknown_option(
                "build",
                &text,
                &[
                    "-o",
                    "--out",
                    "--stl",
                    "--ascii",
                    "--binary",
                    "--deflection",
                    "--angle",
                    "--max-edge",
                ],
            ));
        } else {
            if recipe.is_some() {
                return Err(usage_error(
                    "there is more than one recipe file; give exactly one path",
                ));
            }
            recipe = Some(PathBuf::from(arg));
            index += 1;
        }
    }
    let recipe = recipe.ok_or_else(|| usage_error("no recipe file given"))?;
    if step.is_none() && stl.is_none() {
        return Err(usage_error(
            "no output asked for; give -o FILE.step, --stl FILE.stl, or both",
        ));
    }
    if stl.is_none() {
        for (given, name) in [
            (deflection.is_some(), "--deflection"),
            (angle.is_some(), "--angle"),
            (max_edge.is_some(), "--max-edge"),
        ] {
            if given {
                return Err(usage_error(&format!(
                    "{name} only affects the STL; add --stl FILE.stl or drop {name}"
                )));
            }
        }
        if encoding.is_some() {
            return Err(usage_error(
                "--ascii and --binary only affect the STL; add --stl FILE.stl or drop them",
            ));
        }
    }
    Ok(BuildArgs {
        recipe,
        step,
        stl,
        deflection,
        angle,
        max_edge,
        encoding,
    })
}

/// Parse `RECIPE.json --out FILE.stl [--format stl|3mf] [--deflection LENGTH]
/// [--angle DEG] [--max-edge LENGTH]` in any order.
fn parse_mesh_args(args: &[OsString]) -> Result<MeshArgs, CliError> {
    let mut recipe: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut deflection: Option<f64> = None;
    let mut angle: Option<f64> = None;
    let mut max_edge: Option<f64> = None;
    let mut format: Option<MeshFormat> = None;
    let mut encoding: Option<kern_mesh::StlEncoding> = None;
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let text = arg.to_string_lossy();
        if text == "--out" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--out needs a file path after it"))?;
            set_out(&mut out, PathBuf::from(value))?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--out=") {
            if value.is_empty() {
                return Err(usage_error("--out needs a file path after it"));
            }
            set_out(&mut out, PathBuf::from(value))?;
            index += 1;
        } else if text == "--format" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--format needs 'stl' or '3mf' after it"))?;
            set_format(&mut format, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--format=") {
            set_format(&mut format, &OsString::from(value))?;
            index += 1;
        } else if text == "--deflection" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--deflection needs a length after it"))?;
            set_deflection(&mut deflection, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--deflection=") {
            set_deflection(&mut deflection, &OsString::from(value))?;
            index += 1;
        } else if text == "--angle" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--angle needs a number of degrees after it"))?;
            set_angle(&mut angle, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--angle=") {
            set_angle(&mut angle, &OsString::from(value))?;
            index += 1;
        } else if text == "--max-edge" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--max-edge needs a length after it"))?;
            set_max_edge(&mut max_edge, value)?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--max-edge=") {
            set_max_edge(&mut max_edge, &OsString::from(value))?;
            index += 1;
        } else if text == "--ascii" || text == "--binary" {
            set_stl_encoding(&mut encoding, &text)?;
            index += 1;
        } else if text.starts_with('-') && text != "-" {
            return Err(unknown_option(
                "mesh",
                &text,
                &[
                    "--out",
                    "--format",
                    "--ascii",
                    "--binary",
                    "--deflection",
                    "--angle",
                    "--max-edge",
                ],
            ));
        } else {
            if recipe.is_some() {
                return Err(usage_error(
                    "there is more than one recipe file; give exactly one path",
                ));
            }
            recipe = Some(PathBuf::from(arg));
            index += 1;
        }
    }
    let recipe = recipe.ok_or_else(|| usage_error("no recipe file given"))?;
    let out = out.ok_or_else(|| usage_error("no --out file given"))?;
    Ok(MeshArgs {
        recipe,
        out,
        deflection,
        angle,
        max_edge,
        format,
        encoding,
    })
}

/// Record one forced STL encoding flag (`--ascii` or `--binary`), refusing a
/// second one so the two cannot fight.
fn set_stl_encoding(slot: &mut Option<kern_mesh::StlEncoding>, flag: &str) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(usage_error(
            "give only one STL encoding: --ascii or --binary, and only once",
        ));
    }
    *slot = Some(if flag == "--ascii" {
        kern_mesh::StlEncoding::Ascii
    } else {
        kern_mesh::StlEncoding::Binary
    });
    Ok(())
}

/// Parse one `--format` value: `stl` (STL; ASCII or binary) or `3mf`, refusing a repeat.
fn set_format(slot: &mut Option<MeshFormat>, value: &OsString) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(usage_error("--format was given twice; give it once"));
    }
    let text = value
        .to_str()
        .ok_or_else(|| usage_error("the mesh format is not valid UTF-8"))?;
    let parsed = match text {
        "stl" => MeshFormat::Stl,
        "3mf" => MeshFormat::ThreeMf,
        other => {
            return Err(usage_error(&format!(
                "unknown mesh format '{other}'; use 'stl' or '3mf'"
            )));
        }
    };
    *slot = Some(parsed);
    Ok(())
}

/// Parse one positive finite number, refusing a repeated option.
fn set_positive(
    slot: &mut Option<f64>,
    value: &OsString,
    flag: &str,
    what: &str,
) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(usage_error(&format!(
            "{flag} was given twice; give it once"
        )));
    }
    let parsed = value
        .to_str()
        .ok_or_else(|| usage_error(&format!("the {what} is not valid UTF-8")))?
        .parse::<f64>()
        .map_err(|_| {
            usage_error(&format!(
                "the {what} is not a number: {flag} was given '{}'. Write a plain number \
                 without a unit, for example {flag} {}",
                value.to_string_lossy(),
                if flag == "--deflection" { "0.05" } else { "10" }
            ))
        })?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return Err(usage_error(&format!(
            "the {what} must be a finite positive number, but {flag} was given {parsed}"
        )));
    }
    *slot = Some(parsed);
    Ok(())
}

/// Parse one positive length for `--deflection`.
fn set_deflection(slot: &mut Option<f64>, value: &OsString) -> Result<(), CliError> {
    set_positive(slot, value, "--deflection", "deflection")
}

/// Parse one positive angle in degrees for `--angle`.
fn set_angle(slot: &mut Option<f64>, value: &OsString) -> Result<(), CliError> {
    set_positive(slot, value, "--angle", "angle")
}

/// Parse one positive length for `--max-edge`.
fn set_max_edge(slot: &mut Option<f64>, value: &OsString) -> Result<(), CliError> {
    set_positive(slot, value, "--max-edge", "maximum edge length")
}

/// Parse `FILE.step --out FILE.step` in any order.
fn parse_read_args(args: &[OsString]) -> Result<ReadArgs, CliError> {
    let mut input: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let text = arg.to_string_lossy();
        if text == "--out" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--out needs a file path after it"))?;
            set_out(&mut out, PathBuf::from(value))?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--out=") {
            if value.is_empty() {
                return Err(usage_error("--out needs a file path after it"));
            }
            set_out(&mut out, PathBuf::from(value))?;
            index += 1;
        } else if text.starts_with('-') && text != "-" {
            return Err(unknown_option("read", &text, &["--out"]));
        } else {
            if input.is_some() {
                return Err(usage_error(
                    "there is more than one input file; give exactly one path",
                ));
            }
            input = Some(PathBuf::from(arg));
            index += 1;
        }
    }
    let input = input.ok_or_else(|| usage_error("no STEP file given"))?;
    let out = out.ok_or_else(|| usage_error("no --out file given"))?;
    Ok(ReadArgs { input, out })
}

/// Everything `kern check` needs.
struct CheckArgs {
    /// The JSON recipe to build.
    recipe: PathBuf,
    /// The JSON rules to run against it.
    rules: PathBuf,
}

/// Parse exactly one path and no options, for commands that take no output.
fn parse_single_path(args: &[OsString], what: &str, command: &str) -> Result<PathBuf, CliError> {
    let mut path: Option<PathBuf> = None;
    for arg in args {
        let text = arg.to_string_lossy();
        if text.starts_with('-') && text != "-" {
            return Err(usage_error(&format!(
                "'kern {command}' takes no option, but got '{text}'; it prints its answer \
                 instead of writing a file"
            )));
        }
        if path.is_some() {
            return Err(usage_error(&format!(
                "'kern {command}' takes one {what} file; give exactly one path"
            )));
        }
        path = Some(PathBuf::from(arg));
    }
    path.ok_or_else(|| usage_error(&format!("'kern {command}' needs a {what} file")))
}

/// Parse `RECIPE.json --rules rules.json` in any order.
fn parse_check_args(args: &[OsString]) -> Result<CheckArgs, CliError> {
    let mut recipe: Option<PathBuf> = None;
    let mut rules: Option<PathBuf> = None;
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let text = arg.to_string_lossy();
        if text == "--rules" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--rules needs a file path after it"))?;
            set_rules(&mut rules, PathBuf::from(value))?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--rules=") {
            if value.is_empty() {
                return Err(usage_error("--rules needs a file path after it"));
            }
            set_rules(&mut rules, PathBuf::from(value))?;
            index += 1;
        } else if text.starts_with('-') && text != "-" {
            return Err(unknown_option("check", &text, &["--rules"]));
        } else {
            if recipe.is_some() {
                return Err(usage_error(
                    "there is more than one recipe file; give exactly one path",
                ));
            }
            recipe = Some(PathBuf::from(arg));
            index += 1;
        }
    }
    let recipe = recipe.ok_or_else(|| usage_error("no recipe file given"))?;
    let rules = rules.ok_or_else(|| usage_error("no --rules file given"))?;
    Ok(CheckArgs { recipe, rules })
}

/// Parse `RECIPE.json --out FILE.step` in any order.
fn parse_run_args(args: &[OsString], command: &str) -> Result<RunArgs, CliError> {
    let mut recipe: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let text = arg.to_string_lossy();
        if text == "--out" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| usage_error("--out needs a file path after it"))?;
            set_out(&mut out, PathBuf::from(value))?;
            index += 2;
        } else if let Some(value) = text.strip_prefix("--out=") {
            if value.is_empty() {
                return Err(usage_error("--out needs a file path after it"));
            }
            set_out(&mut out, PathBuf::from(value))?;
            index += 1;
        } else if text.starts_with('-') && text != "-" {
            return Err(unknown_option(command, &text, &["--out"]));
        } else {
            if recipe.is_some() {
                return Err(usage_error(
                    "there is more than one recipe file; give exactly one path",
                ));
            }
            recipe = Some(PathBuf::from(arg));
            index += 1;
        }
    }
    let recipe = recipe.ok_or_else(|| usage_error("no recipe file given"))?;
    let out =
        out.ok_or_else(|| usage_error("no --out file given; add --out and the file to write"))?;
    Ok(RunArgs { recipe, out })
}

/// Remember the STEP output path, refusing a second one.
fn set_step(step: &mut Option<PathBuf>, path: PathBuf) -> Result<(), CliError> {
    if step.replace(path).is_some() {
        return Err(usage_error("the STEP output was given twice; give -o once"));
    }
    Ok(())
}

/// Remember the STL output path, refusing a second one.
fn set_stl(stl: &mut Option<PathBuf>, path: PathBuf) -> Result<(), CliError> {
    if stl.replace(path).is_some() {
        return Err(usage_error("--stl was given twice; give it once"));
    }
    Ok(())
}

/// Remember the output path, refusing a second one.
fn set_out(out: &mut Option<PathBuf>, path: PathBuf) -> Result<(), CliError> {
    if out.replace(path).is_some() {
        return Err(usage_error("--out was given twice; give it once"));
    }
    Ok(())
}

/// Remember the rules path, refusing a second one.
fn set_rules(rules: &mut Option<PathBuf>, path: PathBuf) -> Result<(), CliError> {
    if rules.replace(path).is_some() {
        return Err(usage_error("--rules was given twice; give it once"));
    }
    Ok(())
}

/// A command-line mistake, in the same JSON shape as every other refusal but
/// with exit code 2. `line` is 0 because no recipe line is to blame.
fn usage_error(problem: &str) -> CliError {
    // Messages written with their own final period must not become ".. usage:".
    let problem = problem.trim_end_matches('.');
    let stop = if problem.ends_with('?') { "" } else { "." };
    CliError {
        error: KernelError::bad_input("", 0, format!("{problem}{stop} {USAGE}")),
        usage: true,
    }
}
