//! One place for the answers and refusals the command line and the MCP server
//! share.
//!
//! `kern` and `kern-mcp` are two doors to the same kernel. A caller that
//! switches from one to the other should see the same JSON fields, the same
//! error line and the same written files. The builders here own the shared
//! front half of each pair of commands:
//!
//! - `run` and `run_model`, and `build` and `export` of STEP;
//! - `mesh` and `export` of STL or 3MF;
//! - `read` and `import_step`;
//! - `measure` of a STEP file;
//! - the STL options, the all-at-once file writer and the STEP reader.
//!
//! `check` shares its builder in [`crate::checks`] and `drawing` in
//! [`crate::drawing`]. The builders stay in one crate so a field added here
//! reaches both front ends without a second edit.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::path::Path;

use kern_math::Vec3;
use kern_topo::{MassProperties, Shape, ShapeError};
use serde_json::{Value, json};

use crate::error::KernelError;
use crate::recipe::{BBox, BuiltShape, Measured, Recipe, build_result, measure_result};

/// Warnings about a validated result that has more than one separate solid.
///
/// Several solids are a valid result and sometimes intended (a print-in-place
/// part, or two pieces that only touch along an edge), so this is a warning and
/// never a failure. The text names the count so a caller can tell a split cut
/// or an edge-touching fuse from one connected body.
pub fn solid_warnings(solids: usize) -> Vec<String> {
    if solids <= 1 {
        return Vec::new();
    }
    vec![format!(
        "the result has {solids} separate solids: it is still valid, but if you meant \
         one connected body check where the pieces touch or cut apart"
    )]
}

/// Add a `warnings` list to a JSON reply only when there is something to say,
/// so a one-solid result keeps its existing reply shape.
pub fn attach_solid_warnings(reply: &mut Value, solids: usize) {
    let warnings = solid_warnings(solids);
    if !warnings.is_empty() {
        reply["warnings"] = json!(warnings);
    }
}

/// The STL chord tolerance in millimetres when the caller gives none and the
/// part is at printer scale (bounding diagonal from 10 mm to 1000 mm). 0.05 mm
/// is finer than an FDM nozzle and layer can show on a normal part, and it
/// stays a comfortable size for anything a desktop printer can hold.
pub const DEFAULT_DEFLECTION: f64 = 0.05;

/// Bounding diagonal range, in millimetres, over which the default stays the
/// fixed 0.05 mm FDM chord tolerance. Outside it the default follows the
/// model size so micro parts are not given a tolerance larger than themselves
/// and metre-scale parts do not spend hundreds of thousands of triangles on a
/// 0.05 mm chord.
const PRINTER_SCALE_MIN: f64 = 10.0;
const PRINTER_SCALE_MAX: f64 = 1000.0;

/// The default chord tolerance for `shape`: 0.05 mm at printer scale, scaled
/// with the bounding diagonal below 10 mm and above 1000 mm.
pub fn default_deflection(shape: &Shape) -> f64 {
    let Ok((low, high)) = kern_topo::bounds(shape) else {
        return DEFAULT_DEFLECTION;
    };
    let diagonal = (high - low).norm();
    if !diagonal.is_finite() || diagonal <= 0.0 {
        return DEFAULT_DEFLECTION;
    }
    DEFAULT_DEFLECTION * diagonal / diagonal.clamp(PRINTER_SCALE_MIN, PRINTER_SCALE_MAX)
}

/// Relative volume error the STL writer refines to: 0.1% of the exact volume.
/// Chords alone can lose more than that on small rounded features at 0.05 mm,
/// so the mesher tightens its sampling until this bar is met.
pub const DEFAULT_VOLUME_TOLERANCE: f64 = 0.001;

/// Whether a path's final extension is `wanted`, ignoring ASCII case.
pub fn has_extension(path: &Path, wanted: &str) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
}

/// What else to say about a path that cannot be read: it is a folder, or it is
/// relative to a folder the caller may not expect.
pub(crate) fn path_advice(path: &Path) -> String {
    if path.is_dir() {
        return " This path is a folder.".to_string();
    }
    match std::env::current_dir() {
        Ok(folder) if path.is_relative() && !path.exists() => format!(
            " A relative path starts from the current folder, '{}'.",
            folder.display()
        ),
        _ => String::new(),
    }
}

/// Refuse to write one format under another format's file name: a STEP file
/// called `part.obj`, or one written over the recipe itself, looks like success
/// and fails later in another program. Unknown and missing extensions pass.
fn refuse_foreign_extension(
    id: &str,
    out: &Path,
    writes: &str,
    fits: &[&str],
) -> Result<(), KernelError> {
    const KNOWN: &[&str] = &[
        "step", "stp", "stl", "3mf", "obj", "ply", "off", "amf", "gltf", "glb", "iges", "igs",
        "brep", "fcstd", "scad", "dxf", "svg", "pdf", "png", "jpg", "jpeg", "json",
    ];
    let foreign = KNOWN.iter().any(|name| has_extension(out, name))
        && !fits.iter().any(|name| has_extension(out, name));
    if !foreign {
        return Ok(());
    }
    Err(KernelError::bad_input(
        id,
        0,
        format!(
            "this command writes {writes}, so it will not write '{}'. Give a path ending in \
             .{}. kern writes STEP ('kern run'), STL and 3MF ('kern mesh'), PNG ('kern \
             render'), and DXF and SVG ('kern drawing'); it has no other output format.",
            out.display(),
            fits.join(" or .")
        ),
    ))
}

/// Read a text file, naming the path when it cannot be read. A leading UTF-8
/// byte-order mark (written by Notepad and some Windows editors) is dropped so
/// JSON text that starts with one still parses.
pub fn read_text(path: &Path, what: &str) -> Result<String, KernelError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        KernelError::bad_input(
            "",
            0,
            format!(
                "cannot read the {what} file '{}': {error}. Give the path of an existing file.{}",
                path.display(),
                path_advice(path)
            ),
        )
    })?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

/// The STL options for one call. Both front ends ask for the 0.1% volume
/// accuracy that printer users need; the deflection the caller gave stays the
/// upper bound on triangle-to-surface distance. Without one, the default
/// follows the shape's scale (see [`default_deflection`]).
pub fn stl_options(
    shape: &Shape,
    deflection: Option<f64>,
    angle_deg: Option<f64>,
    max_edge: Option<f64>,
) -> kern_mesh::MeshOptions {
    kern_mesh::MeshOptions {
        deflection: deflection.unwrap_or_else(|| default_deflection(shape)),
        angle: angle_deg.map(f64::to_radians),
        max_edge,
        volume_tolerance: Some(DEFAULT_VOLUME_TOLERANCE),
    }
}

/// Check one optional positive finite number, naming the option in the error.
pub fn positive_option(value: Option<f64>, what: &str) -> Result<Option<f64>, KernelError> {
    match value {
        None => Ok(None),
        Some(number) if number.is_finite() && number > 0.0 => Ok(Some(number)),
        Some(_) => Err(KernelError::bad_input(
            "",
            0,
            format!("the {what} must be a finite positive number"),
        )),
    }
}

/// Put `bytes` at `path` all at once: a write that fails half way leaves
/// whatever was there before, never the first half of a STEP or STL file.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(format!(".{}.partial", std::process::id()));
    let partial = std::path::PathBuf::from(partial);
    let written = std::fs::write(&partial, bytes).and_then(|()| std::fs::rename(&partial, path));
    if written.is_err() {
        // The first error is the one worth reporting.
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// Why a streamed STEP file could not be finished: the shape could not be
/// written, or the file system refused a write, flush or rename.
enum StepWriteFailure {
    Step(kern_step::StepError),
    Io(std::io::Error),
}

/// Stream `shape` as STEP into a sibling partial file and rename it into place
/// once complete, so a failed write never leaves half a file at `out`.
fn write_step_whole(shape: &Shape, out: &Path) -> Result<u64, StepWriteFailure> {
    if shape.solids().is_empty() {
        return Err(StepWriteFailure::Step(kern_step::StepError::NoSolid));
    }
    let mut partial = out.as_os_str().to_owned();
    partial.push(format!(".{}.partial", std::process::id()));
    let partial = std::path::PathBuf::from(partial);
    let written = (|| -> Result<u64, StepWriteFailure> {
        let mut file = std::fs::File::create(&partial).map_err(StepWriteFailure::Io)?;
        let bytes = kern_step::write_to(shape, &mut file).map_err(|error| match error {
            kern_step::StreamError::Step(error) => StepWriteFailure::Step(error),
            kern_step::StreamError::Io(error) => StepWriteFailure::Io(error),
        })?;
        {
            use std::io::Write as _;
            file.flush().map_err(StepWriteFailure::Io)?;
        }
        drop(file);
        std::fs::rename(&partial, out).map_err(StepWriteFailure::Io)?;
        Ok(bytes)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// Write the exact boundary of a built result as STEP, all at once. Returns
/// the byte size of the file.
pub fn write_step_file(shape: &Shape, id: &str, out: &Path) -> Result<u64, KernelError> {
    refuse_foreign_extension(id, out, "a STEP solid", &["step", "stp"])?;
    write_step_whole(shape, out).map_err(|failure| match failure {
        StepWriteFailure::Step(error) => KernelError::invalid_result(
            id,
            0,
            format!("the shape built by '{id}' could not be written: {error}"),
        ),
        StepWriteFailure::Io(error) => KernelError::bad_input(
            id,
            0,
            format!(
                "cannot write the STEP file '{}': {error}. Give a path in an existing folder.",
                out.display()
            ),
        ),
    })
}

/// The mesh file formats `mesh` and `export` can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshKind {
    /// STL: ASCII up to 50,000 triangles, binary above unless asked otherwise.
    Stl,
    /// Minimal 3MF core package in millimetres.
    ThreeMf,
}

impl MeshKind {
    /// The name reported in JSON replies.
    pub fn name(self) -> &'static str {
        match self {
            Self::Stl => "stl",
            Self::ThreeMf => "3mf",
        }
    }
}

/// What writing a mesh file produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshWritten {
    /// Bytes written to the file.
    pub bytes: u64,
    /// Triangles in the mesh (one per STL facet or 3MF triangle).
    pub triangles: usize,
    /// Vertices in the mesh, which differ from the B-rep vertex count.
    pub mesh_vertices: usize,
    /// The concrete STL encoding (`ascii` or `binary`), or `None` for 3MF.
    pub encoding: Option<kern_mesh::StlEncoding>,
}

/// Mesh a built result and write it as STL (auto encoding) or 3MF, all at once.
pub fn write_mesh_file(
    shape: &Shape,
    id: &str,
    out: &Path,
    options: &kern_mesh::MeshOptions,
    kind: MeshKind,
) -> Result<MeshWritten, KernelError> {
    write_mesh_file_inner(
        shape,
        id,
        out,
        options,
        kind,
        kern_mesh::StlEncoding::Auto,
        None,
    )
}

/// Mesh a built result and write it as STL or 3MF with the requested STL
/// encoding, all at once.
pub fn write_mesh_file_with_encoding(
    shape: &Shape,
    id: &str,
    out: &Path,
    options: &kern_mesh::MeshOptions,
    kind: MeshKind,
    encoding: kern_mesh::StlEncoding,
) -> Result<MeshWritten, KernelError> {
    write_mesh_file_inner(shape, id, out, options, kind, encoding, None)
}

/// Mesh a built result and write it as STL (auto encoding) or 3MF, reusing
/// mass properties the caller already integrated during validation.
pub fn write_mesh_file_with_mass(
    shape: &Shape,
    id: &str,
    out: &Path,
    options: &kern_mesh::MeshOptions,
    kind: MeshKind,
    exact: &MassProperties,
) -> Result<MeshWritten, KernelError> {
    write_mesh_file_inner(
        shape,
        id,
        out,
        options,
        kind,
        kern_mesh::StlEncoding::Auto,
        Some(exact),
    )
}

/// Mesh a built result and write it as STL or 3MF with the requested STL
/// encoding, reusing mass properties already integrated during validation.
#[allow(clippy::too_many_arguments)]
pub fn write_mesh_file_with_mass_and_encoding(
    shape: &Shape,
    id: &str,
    out: &Path,
    options: &kern_mesh::MeshOptions,
    kind: MeshKind,
    encoding: kern_mesh::StlEncoding,
    exact: &MassProperties,
) -> Result<MeshWritten, KernelError> {
    write_mesh_file_inner(shape, id, out, options, kind, encoding, Some(exact))
}

#[allow(clippy::too_many_arguments)]
fn write_mesh_file_inner(
    shape: &Shape,
    id: &str,
    out: &Path,
    options: &kern_mesh::MeshOptions,
    kind: MeshKind,
    encoding: kern_mesh::StlEncoding,
    exact: Option<&MassProperties>,
) -> Result<MeshWritten, KernelError> {
    refuse_foreign_extension(id, out, "a triangle mesh", &["stl", "3mf"])?;
    let meshed = match exact {
        Some(mass) => kern_mesh::mesh_with_options_and_mass(shape, options, mass),
        None => kern_mesh::mesh_with_options(shape, options),
    };
    let mesh = meshed.map_err(|error| {
        let reason = error.to_string();
        // The mesher welds points closer than about 1e-7 of the shape's
        // overall size. On a very thin plate that weld collapses a whole
        // planar face boundary to one point, and the face layer then reports
        // "a face on an open surface has no boundary". The face is a normal
        // closed bounded face and the solid is valid; name the real limit.
        let message = if reason.contains("a face on an open surface has no boundary") {
            format!(
                "the shape built by '{id}' is too thin or too small to mesh: the mesher \
                 treats points closer than about 1e-7 of the shape's overall size as one \
                 point, which collapsed the boundary of a face; the solid itself is valid. \
                 Thicken the thinnest feature or scale the part up to mesh it."
            )
        } else {
            format!("the shape built by '{id}' could not be meshed: {reason}")
        };
        KernelError::invalid_result(id, 0, message)
    })?;
    let label = match kind {
        MeshKind::Stl => "STL",
        MeshKind::ThreeMf => "3MF",
    };
    let triangles = mesh.triangles().len();
    let stl_encoding = match kind {
        MeshKind::Stl => Some(encoding.resolve(triangles)),
        MeshKind::ThreeMf => None,
    };
    let bytes_vec = match kind {
        MeshKind::Stl => kern_mesh::write_stl(&mesh, "kern", encoding),
        MeshKind::ThreeMf => kern_mesh::write_3mf(&mesh),
    };
    let bytes = bytes_vec.len() as u64;
    let mesh_vertices = mesh.vertices().len();
    write_whole(out, &bytes_vec).map_err(|error| {
        KernelError::bad_input(
            id,
            0,
            format!(
                "cannot write the {label} file '{}': {error}. Give a path in an existing folder.",
                out.display()
            ),
        )
    })?;
    Ok(MeshWritten {
        bytes,
        triangles,
        mesh_vertices,
        encoding: stl_encoding,
    })
}

/// Add the size and bounding box of a shape to a reply when they exist.
fn add_bounds(reply: &mut Value, shape: &Shape) {
    if let Ok((low, high)) = kern_topo::bounds(shape) {
        let size = high - low;
        reply["size"] = json!([size.x, size.y, size.z]);
        reply["bbox"] = json!({
            "min": [low.x, low.y, low.z],
            "max": [high.x, high.y, high.z],
        });
    }
}

/// The `stl` object of a build answer: path, size, encoding, tolerances and counts.
fn stl_object(out: &Path, options: &kern_mesh::MeshOptions, written: &MeshWritten) -> Value {
    let mut object = json!({
        "path": out.display().to_string(),
        "bytes": written.bytes,
        "triangles": written.triangles,
        "deflection": options.deflection,
        "angle_deg": options.angle.map(f64::to_degrees),
        "max_edge": options.max_edge,
        "volume_tolerance": options.volume_tolerance,
        "mesh_vertices": written.mesh_vertices,
    });
    if let Some(encoding) = written.encoding {
        object["encoding"] = json!(encoding.name());
    }
    object
}

/// The JSON answer of `kern mesh` and the MCP `export` tool writing a mesh.
pub fn mesh_reply(
    built: &BuiltShape,
    out: &Path,
    options: &kern_mesh::MeshOptions,
    kind: MeshKind,
    written: &MeshWritten,
) -> Value {
    let path = out.display().to_string();
    let mut reply = json!({
        "ok": true,
        "result": built.id,
        "valid": true,
        "format": kind.name(),
        "path": path,
        "file": path,
        "bytes": written.bytes,
        "deflection": options.deflection,
        "angle_deg": options.angle.map(f64::to_degrees),
        "max_edge": options.max_edge,
        "volume_tolerance": options.volume_tolerance,
        "triangles": written.triangles,
        "mesh_vertices": written.mesh_vertices,
        "solids": built.shape.solid_count(),
        "faces": built.shape.faces().len(),
        "edges": built.shape.edges().len(),
        "vertices": built.shape.vertices().len(),
    });
    if let Some(encoding) = written.encoding {
        reply["encoding"] = json!(encoding.name());
    }
    add_bounds(&mut reply, &built.shape);
    attach_solid_warnings(&mut reply, built.shape.solid_count());
    reply
}

/// The JSON answer of `kern build` and of MCP `export` when it writes exactly
/// one file. Both outputs nest under `step` and `stl`; a single output is also
/// flattened to the top level, so `build -o part.step` and `export` of a STEP
/// file answer with the same fields.
pub fn build_reply(
    built: &BuiltShape,
    step: Option<(&Path, u64)>,
    stl: Option<(&Path, &kern_mesh::MeshOptions, &MeshWritten)>,
) -> Value {
    let mut reply = json!({
        "ok": true,
        "result": built.id,
        "valid": true,
        "solids": built.shape.solid_count(),
        "faces": built.shape.faces().len(),
        "edges": built.shape.edges().len(),
        "vertices": built.shape.vertices().len(),
    });
    add_bounds(&mut reply, &built.shape);
    attach_solid_warnings(&mut reply, built.shape.solid_count());
    let many = usize::from(step.is_some()) + usize::from(stl.is_some()) > 1;
    if let Some((out, bytes)) = step {
        let path = out.display().to_string();
        reply["step"] = json!({ "path": path, "bytes": bytes });
        if !many {
            reply["format"] = json!("step");
            reply["path"] = json!(path);
            reply["file"] = json!(path);
            reply["bytes"] = json!(bytes);
        }
    }
    if let Some((out, options, written)) = stl {
        let object = stl_object(out, options, written);
        if !many {
            if let Some(fields) = object.as_object() {
                for (key, value) in fields {
                    reply[key] = value.clone();
                }
            }
            reply["format"] = json!("stl");
            reply["file"] = json!(out.display().to_string());
        }
        reply["stl"] = object;
    }
    reply
}

/// The shared answer of `kern run` and MCP `run_model`: build the recipe,
/// report the result and, when `step_out` is given, write the STEP file.
pub fn model_reply(recipe: &Recipe, step_out: Option<&Path>) -> Result<Value, KernelError> {
    let built = build_result(recipe)?;
    let mut reply = json!({
        "ok": true,
        "result": built.id,
        "valid": true,
        "solids": built.shape.solid_count(),
        "faces": built.shape.faces().len(),
        "edges": built.shape.edges().len(),
        "vertices": built.shape.vertices().len(),
    });
    add_bounds(&mut reply, &built.shape);
    attach_solid_warnings(&mut reply, built.shape.solid_count());
    if let Some(out) = step_out {
        let bytes = write_step_file(&built.shape, &built.id, out)?;
        let path = out.display().to_string();
        reply["format"] = json!("step");
        reply["path"] = json!(path);
        reply["file"] = json!(path);
        reply["bytes"] = json!(bytes);
        reply["step"] = json!(path);
    }
    Ok(reply)
}

/// The refusal shared by `kern run` and MCP `run_model` when the STEP output
/// path ends in `.stl`.
pub fn step_stl_message(out: &Path) -> String {
    format!(
        "kern run writes a STEP file, but the --out path '{}' ends in .stl. Use \
         'kern mesh RECIPE.json --out FILE.stl' for an STL mesh, or give a .step path \
         to 'kern run'",
        out.display()
    )
}

/// [`step_stl_message`] as the kernel's JSON refusal.
pub fn step_stl_refusal(out: &Path) -> KernelError {
    KernelError::bad_input("", 0, step_stl_message(out))
}

/// A STEP solid read from disk, with its validation mass properties and
/// bounding box.
#[derive(Debug, Clone)]
pub struct StepSolid {
    /// The validated closed solid.
    pub shape: Shape,
    /// Volume, area, centre and inertia integrated by the validation pass.
    pub mass: MassProperties,
    /// Lowest corner of the bounding box.
    pub low: Vec3,
    /// Highest corner of the bounding box.
    pub high: Vec3,
}

/// Read a STEP file, check that it is a valid closed solid with the
/// uncertainty its own header declares, and measure it in that one pass.
pub fn read_step_solid(input: &Path, op: &str) -> Result<StepSolid, KernelError> {
    let text = std::fs::read_to_string(input).map_err(|error| {
        KernelError::bad_input(
            op,
            0,
            format!(
                "cannot read the STEP file '{}': {error}. Give the path of an existing \
                 STEP file.",
                input.display()
            ),
        )
    })?;
    let (shape, uncertainty) = kern_step::read_shape(&text).map_err(|error| match error {
        kern_step::ReadError::Unsupported(message) => KernelError::not_implemented(
            op,
            0,
            format!("the STEP file '{}': {message}", input.display()),
        ),
        other => KernelError::bad_input(
            op,
            0,
            format!(
                "the STEP file '{}' could not be read: {other}",
                input.display()
            ),
        ),
    })?;
    let mass =
        kern_topo::validate_mass_with_uncertainty(&shape, uncertainty).map_err(
            |error| match error {
                ShapeError::VolumeSumsDisagree { one, other } => KernelError::not_implemented(
                    op,
                    0,
                    format!(
                        "the shape read from '{}' cannot be measured exactly: two independent \
                     volume sums over its boundary disagree ({one:.12e} and {other:.12e}), \
                     so no volume is reported. This is a limit of this kernel on this shape, \
                     not a malformed file: the STEP file is unchanged; try re-exporting it or \
                     simplifying tangent or curved faces, and report the file if it persists.",
                        input.display()
                    ),
                ),
                ShapeError::UnsupportedSolid => KernelError::not_implemented(
                    op,
                    0,
                    format!(
                        "the shape read from '{}' cannot be measured exactly: its face \
                     integrals disagree with an independent chart rule, so no volume is \
                     reported. This is a limit of this kernel on this shape (often where \
                     tangent or curved faces meet), not a malformed file: the STEP file is \
                     unchanged; try re-exporting it or simplifying tangent or curved faces, \
                     and report the file if it persists.",
                        input.display()
                    ),
                ),
                other => KernelError::invalid_result(
                    op,
                    0,
                    format!(
                        "the shape read from '{}' is not a valid closed solid: {other}. This is a \
                     limit of this kernel on this shape, not a verdict that the file is \
                     malformed: try re-exporting the STEP file from the source CAD tool or \
                     repairing it; no measurement is reported.",
                        input.display()
                    ),
                ),
            },
        )?;
    let (low, high) = kern_topo::bounds(&shape).map_err(|error| {
        KernelError::invalid_result(
            op,
            0,
            format!(
                "the shape read from '{}' has no finite bounding box: {error}",
                input.display()
            ),
        )
    })?;
    Ok(StepSolid {
        shape,
        mass,
        low,
        high,
    })
}

/// Measure a STEP file in the same shape as `kern measure RECIPE.json`.
pub fn measure_step_file(input: &Path) -> Result<Measured, KernelError> {
    let solid = read_step_solid(input, "step")?;
    let size = solid.high - solid.low;
    Ok(Measured {
        id: "step".to_string(),
        volume: solid.mass.volume,
        area: solid.mass.area,
        center: [
            solid.mass.center.x,
            solid.mass.center.y,
            solid.mass.center.z,
        ],
        inertia: solid.mass.inertia,
        bbox: BBox {
            min: [solid.low.x, solid.low.y, solid.low.z],
            max: [solid.high.x, solid.high.y, solid.high.z],
            size: [size.x, size.y, size.z],
        },
    })
}

/// The refusal shared by `kern measure` and MCP `measure` with `path` when the
/// file is an STL mesh: a mesh has no exact mass properties to report.
pub fn measure_stl_refusal(path: &Path) -> KernelError {
    KernelError::bad_input(
        "",
        0,
        format!(
            "kern measure reads a JSON recipe or a STEP file, but '{}' is an STL mesh. \
             Measure the recipe, or the STEP file that kern build wrote, or use 'kern mesh \
             RECIPE.json --out FILE.stl' for the mesh itself.",
            path.display()
        ),
    )
}

/// Measure one input file the way `kern measure PATH` does: a `.step`/`.stp`
/// file is read as a STEP solid, an `.stl` mesh is refused with a hint, and
/// anything else is read as a JSON recipe.
pub fn measure_file(path: &Path) -> Result<Measured, KernelError> {
    if has_extension(path, "step") || has_extension(path, "stp") {
        return measure_step_file(path);
    }
    if has_extension(path, "stl") {
        return Err(measure_stl_refusal(path));
    }
    let text = read_text(path, "recipe")?;
    let recipe = Recipe::parse(&text)?;
    measure_result(&recipe)
}

/// Write an imported shape back as normalized STEP, all at once. Returns the
/// byte size of the file.
pub fn write_imported_step(shape: &Shape, input: &Path, out: &Path) -> Result<u64, KernelError> {
    write_step_whole(shape, out).map_err(|failure| match failure {
        StepWriteFailure::Step(error) => KernelError::invalid_result(
            "import",
            0,
            format!(
                "the shape read from '{}' could not be written: {error}",
                input.display()
            ),
        ),
        StepWriteFailure::Io(error) => KernelError::bad_input(
            "import",
            0,
            format!(
                "cannot write the STEP file '{}': {error}. Give a path in an existing folder.",
                out.display()
            ),
        ),
    })
}

/// The shared JSON answer of `kern read --json` and MCP `import_step`.
pub fn import_reply(solid: &StepSolid, input: &Path, out: Option<(&Path, u64)>) -> Value {
    let size = solid.high - solid.low;
    let mut reply = json!({
        "ok": true,
        "format": "step",
        "input": input.display().to_string(),
        "valid": true,
        "solids": solid.shape.solid_count(),
        "faces": solid.shape.faces().len(),
        "edges": solid.shape.edges().len(),
        "vertices": solid.shape.vertices().len(),
        "size": [size.x, size.y, size.z],
        "bbox": {
            "min": [solid.low.x, solid.low.y, solid.low.z],
            "max": [solid.high.x, solid.high.y, solid.high.z],
        },
        "volume": solid.mass.volume,
        "area": solid.mass.area,
    });
    attach_solid_warnings(&mut reply, solid.shape.solid_count());
    if let Some((out, bytes)) = out {
        let path = out.display().to_string();
        reply["path"] = json!(path);
        reply["file"] = json!(path);
        reply["step"] = json!(path);
        reply["bytes"] = json!(bytes);
    }
    reply
}

/// Build a recipe and draw its picture, mapping a renderer refusal to the
/// kernel's NOT_IMPLEMENTED line shared by both front ends.
pub fn render_recipe(recipe: &Recipe) -> Result<(BuiltShape, kern_render::Rendering), KernelError> {
    let built = build_result(recipe)?;
    let picture = kern_render::render(&built.shape, &built.id).map_err(|error| {
        KernelError::not_implemented(
            &built.id,
            0,
            format!(
                "the shape built by '{}' could not be rendered: {error}",
                built.id
            ),
        )
    })?;
    Ok((built, picture))
}

/// Write the PNG bytes all at once, with the shared refusal when it fails.
pub fn write_png_file(
    picture: &kern_render::Rendering,
    id: &str,
    out: &Path,
) -> Result<(), KernelError> {
    refuse_foreign_extension(id, out, "a PNG picture", &["png"])?;
    write_whole(out, &picture.png).map_err(|error| {
        KernelError::bad_input(
            id,
            0,
            format!(
                "cannot write the PNG file '{}': {error}. Give a path in an existing folder.",
                out.display()
            ),
        )
    })
}
