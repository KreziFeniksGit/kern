//! Shared implementation of `kern drawing` and the MCP `drawing` tool.
//!
//! Both front ends parse their own arguments into a [`DrawRequest`] and call
//! [`drawing_report`] (for a recipe) or [`drawing_report_step`] (for a STEP
//! solid), so the JSON answer, the written SVG/DXF bytes and every refusal
//! are the same through both doors.

use std::path::{Path, PathBuf};

pub use kern_draw::{Axis as DrawAxis, View as DrawView};
use kern_draw::{Curve, DrawError, View};
use kern_math::Vec3;
use kern_topo::Shape;
use serde_json::{Value, json};

use crate::error::{ErrorCode, KernelError};
use crate::history::build_history;
use crate::recipe::Recipe;

/// Output format of a drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawFormat {
    /// DXF R12, loaded by FreeCAD's Import DXF.
    Dxf,
    /// SVG in millimetres.
    Svg,
}

impl DrawFormat {
    /// Read `dxf` or `svg`, ignoring case.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "dxf" => Some(Self::Dxf),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }

    /// The format implied by a file extension.
    pub fn for_path(path: &Path) -> Option<Self> {
        match path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref()
        {
            Some("dxf") => Some(Self::Dxf),
            Some("svg") => Some(Self::Svg),
            _ => None,
        }
    }

    /// The format name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dxf => "dxf",
            Self::Svg => "svg",
        }
    }
}

/// How a face is chosen for a face outline.
#[derive(Debug, Clone, PartialEq)]
pub enum FaceChoice {
    /// By the recipe history name, such as `plate.zmax`.
    Name(String),
    /// By a point lying on the face, in model coordinates.
    Near(Vec3),
}

/// What to draw.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawKind {
    /// The outline of one planar face.
    Face(FaceChoice),
    /// The section of the solid at the axis-aligned plane `axis = value`.
    Section {
        /// Section plane axis.
        axis: DrawAxis,
        /// Plane coordinate along the axis, in millimetres.
        value: f64,
    },
    /// An orthographic top, front or side projection.
    View(View),
}

/// One complete drawing request.
#[derive(Debug, Clone)]
pub struct DrawRequest {
    /// What to draw.
    pub kind: DrawKind,
    /// File to write.
    pub out: PathBuf,
    /// Include hidden curves on the hidden layer.
    pub hidden: bool,
    /// Override the format otherwise chosen from `out`'s extension.
    pub format: Option<DrawFormat>,
}

/// Parse a section plane such as `z=5` or `x = -2.5`.
pub fn parse_section(text: &str) -> Result<(DrawAxis, f64), String> {
    let Some((axis_text, value_text)) = text.split_once('=') else {
        return Err(format!(
            "section '{text}' must look like AXIS=VALUE, such as z=5 or x=0"
        ));
    };
    let Some(axis) = DrawAxis::parse(axis_text) else {
        return Err(format!(
            "section axis '{}' is not x, y or z; write z=5, x=0 or y=2.5",
            axis_text.trim()
        ));
    };
    let value: f64 = value_text.trim().parse().map_err(|_| {
        format!(
            "section value '{}' is not a number; write z=5 or x=-2.5",
            value_text.trim()
        )
    })?;
    if !value.is_finite() {
        return Err(format!(
            "section value '{}' is not a finite length",
            value_text.trim()
        ));
    }
    Ok((axis, value))
}

/// Parse a point written as `x,y,z` or `[x,y,z]`.
pub fn parse_point(text: &str) -> Result<Vec3, String> {
    let trimmed = text.trim().trim_start_matches('[').trim_end_matches(']');
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(format!(
            "point '{text}' must have three coordinates, such as 10,20,5"
        ));
    }
    let mut values = [0.0; 3];
    for (slot, part) in values.iter_mut().zip(parts) {
        *slot = part
            .parse::<f64>()
            .map_err(|_| format!("point coordinate '{part}' in '{text}' is not a number"))?;
        if !slot.is_finite() {
            return Err(format!(
                "point coordinate '{part}' in '{text}' is not a finite number"
            ));
        }
    }
    Ok(Vec3::new(values[0], values[1], values[2]))
}

fn map_draw_error(error: DrawError, op: &str, line: u32) -> KernelError {
    match error {
        DrawError::FaceNotFound(detail) => KernelError::selector_no_match(
            op,
            line,
            format!(
                "no face contains the selector point: {detail}. Run 'kern inspect RECIPE.json --json' \
                 and copy a face's 'near' point into --near, or choose the face by name with --face."
            ),
        ),
        DrawError::FaceAmbiguous(detail) => KernelError::selector_ambiguous(
            op,
            line,
            format!(
                "{detail}. Copy a face's 'near' point from 'kern inspect RECIPE.json --json', \
                 or choose the face by name with --face."
            ),
        ),
        DrawError::FaceNotPlanar { face, kind } => KernelError::bad_input(
            op,
            line,
            format!(
                "face {face} is a {kind}, not planar, so it has no laser-cut outline. Pick a planar \
                 face: 'kern inspect RECIPE.json --json' lists each face's kind, name and near point."
            ),
        ),
        DrawError::EmptySection(plane) => KernelError::empty_result(
            op,
            line,
            format!(
                "the section plane {plane} does not cut the solid in a region of positive area."
            ),
        ),
        DrawError::SectionFailed { plane, reason } => KernelError {
            op: op.to_string(),
            line,
            code: ErrorCode::BooleanFailed,
            message: format!("the section at {plane} could not be computed: {reason}"),
        },
        DrawError::EmptyDrawing => KernelError::empty_result(
            op,
            line,
            "the drawing has no curves to write; the face or view is empty.".to_string(),
        ),
        other => KernelError::invalid_result(op, line, format!("the drawing failed: {other}")),
    }
}

/// Draw one shape, write the SVG or DXF file, and return the JSON report.
pub fn draw(
    shape: &Shape,
    face_names: &[String],
    request: &DrawRequest,
    op: &str,
    line: u32,
) -> Result<Value, KernelError> {
    let format = match request.format {
        Some(format) => format,
        None => DrawFormat::for_path(&request.out).ok_or_else(|| {
            KernelError::bad_input(
                op,
                line,
                format!(
                    "--out '{}' must end in .dxf or .svg so the drawing format is known.",
                    request.out.display()
                ),
            )
        })?,
    };
    let (drawing, mut extra) = match &request.kind {
        DrawKind::Face(choice) => {
            let face_id = match choice {
                FaceChoice::Name(name) => face_names
                    .iter()
                    .position(|candidate| candidate == name)
                    .ok_or_else(|| {
                        KernelError::selector_no_match(
                            op,
                            line,
                            format!(
                                "no face of the result is named '{name}'. Run 'kern inspect \
                                 RECIPE.json --json' to see the face names, or pass --near X,Y,Z \
                                 with a point on the face."
                            ),
                        )
                    })?,
                FaceChoice::Near(point) => kern_draw::face_near(shape, *point)
                    .map_err(|error| map_draw_error(error, op, line))?,
            };
            let drawing = kern_draw::face_outline(shape, face_id)
                .map_err(|error| map_draw_error(error, op, line))?;
            let entry = json!({
                "index": face_id,
                "name": face_names.get(face_id),
            });
            (drawing, json!({ "face": entry }))
        }
        DrawKind::Section { axis, value } => {
            let drawing = kern_draw::section(shape, *axis, *value)
                .map_err(|error| map_draw_error(error, op, line))?;
            let entry = json!({
                "axis": axis.name(),
                "value": value,
                "plane": format!("{}={value}", axis.name()),
            });
            (drawing, json!({ "section": entry }))
        }
        DrawKind::View(view) => {
            let drawing = kern_draw::projection(shape, *view, request.hidden)
                .map_err(|error| map_draw_error(error, op, line))?;
            (drawing, json!({ "view": view.name() }))
        }
    };

    let text = match format {
        DrawFormat::Dxf => kern_draw::to_dxf(&drawing.curves),
        DrawFormat::Svg => kern_draw::to_svg(&drawing.curves),
    }
    .map_err(|message| KernelError::invalid_result(op, line, message))?;
    std::fs::write(&request.out, text.as_bytes()).map_err(|error| {
        KernelError::bad_input(
            op,
            line,
            format!(
                "cannot write the drawing to '{}': {error}",
                request.out.display()
            ),
        )
    })?;

    let mut lines = 0usize;
    let mut arcs = 0usize;
    let mut circles = 0usize;
    let mut ellipses = 0usize;
    let mut polylines = 0usize;
    let mut hidden_curves = 0usize;
    for entry in &drawing.curves {
        if entry.hidden {
            hidden_curves += 1;
        }
        match &entry.curve {
            Curve::Line { .. } => lines += 1,
            Curve::Arc { sweep, .. } => {
                if sweep.abs() >= std::f64::consts::TAU - 1e-9 {
                    circles += 1;
                } else {
                    arcs += 1;
                }
            }
            Curve::Ellipse { .. } => ellipses += 1,
            Curve::Polyline { .. } => polylines += 1,
        }
    }
    let mut reply = json!({
        "ok": true,
        "mode": drawing.mode,
        "format": format.name(),
        "out": request.out.display().to_string(),
        "bytes": text.len(),
        "loops": drawing.loops,
        "curves": drawing.curves.len(),
        "hidden_curves": hidden_curves,
        "entities": {
            "line": lines,
            "arc": arcs,
            "circle": circles,
            "ellipse": ellipses,
            "polyline": polylines,
        },
        "area": drawing.area,
        "loop_area": drawing.loop_area,
        "perimeter": drawing.perimeter,
        "hidden_length": drawing.hidden_length,
        "hidden": drawing.hidden_included,
        "bbox": drawing.bbox.map(|(low, high)| json!({
            "min": [low[0], low[1]],
            "max": [high[0], high[1]],
        })),
        "origin": drawing.origin,
        "axes": drawing.axes,
        "normal": drawing.plane_normal,
    });
    if let (Some(target), Value::Object(extra)) = (reply.as_object_mut(), &mut extra) {
        for (key, value) in std::mem::take(extra) {
            target.insert(key, value);
        }
    }
    Ok(reply)
}

/// Draw a recipe's result and return the one-line JSON report.
pub fn drawing_report(recipe: &Recipe, request: &DrawRequest) -> Result<String, KernelError> {
    let history = build_history(recipe)?;
    let value = draw(
        &history.shape,
        &history.face_names,
        request,
        &history.result_id,
        history.result_line,
    )?;
    serde_json::to_string(&value).map_err(|error| {
        KernelError::invalid_result(
            &history.result_id,
            history.result_line,
            format!("the drawing report cannot be formatted: {error}"),
        )
    })
}

/// Draw a STEP solid and return the one-line JSON report.
pub fn drawing_report_step(shape: &Shape, request: &DrawRequest) -> Result<String, KernelError> {
    let value = draw(shape, &[], request, "drawing", 0)?;
    serde_json::to_string(&value).map_err(|error| {
        KernelError::invalid_result(
            "drawing",
            0,
            format!("the drawing report cannot be formatted: {error}"),
        )
    })
}

/// Read a STEP file, validate it and draw it. Shared by `kern drawing` and the
/// MCP `drawing` tool so a bad or unsupported file is refused with the same
/// JSON line through both doors.
pub fn drawing_report_step_file(
    input: &Path,
    request: &DrawRequest,
) -> Result<String, KernelError> {
    let text = std::fs::read_to_string(input).map_err(|error| {
        KernelError::bad_input(
            "drawing",
            0,
            format!(
                "cannot read the STEP file '{}': {error}. Give the path of an existing \
                 STEP file.",
                input.display()
            ),
        )
    })?;
    let shape = kern_step::read(&text).map_err(|error| match error {
        kern_step::ReadError::Unsupported(message) => KernelError::not_implemented(
            "drawing",
            0,
            format!("the STEP file '{}': {message}", input.display()),
        ),
        other => KernelError::bad_input(
            "drawing",
            0,
            format!(
                "the STEP file '{}' could not be read: {other}",
                input.display()
            ),
        ),
    })?;
    kern_topo::validate(&shape).map_err(|error| {
        KernelError::invalid_result(
            "drawing",
            0,
            format!(
                "the STEP file '{}' read as an invalid solid: {error}",
                input.display()
            ),
        )
    })?;
    drawing_report_step(&shape, request)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn section_planes_parse_in_any_case_and_refuse_bad_text() {
        let (axis, value) = parse_section(" z = -2.5 ").unwrap();
        assert_eq!(axis, DrawAxis::Z);
        assert_eq!(value, -2.5);
        assert_eq!(parse_section("X=10").unwrap().0, DrawAxis::X);
        assert_eq!(parse_section("y=0").unwrap().1, 0.0);
        for bad in ["5", "w=1", "z=abc", "z=inf", "z=NaN", "=3"] {
            assert!(parse_section(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn selector_points_parse_with_or_without_brackets() {
        let point = parse_point("10, 20, -5.5").unwrap();
        assert_eq!([point.x, point.y, point.z], [10.0, 20.0, -5.5]);
        let bracketed = parse_point("[1,2,3]").unwrap();
        assert_eq!([bracketed.x, bracketed.y, bracketed.z], [1.0, 2.0, 3.0]);
        for bad in ["1,2", "1,2,3,4", "1,x,3", "1,inf,3"] {
            assert!(parse_point(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn formats_axes_and_views_parse_and_reject_unknown_names() {
        assert_eq!(DrawFormat::parse("DXF"), Some(DrawFormat::Dxf));
        assert_eq!(DrawFormat::parse("svg"), Some(DrawFormat::Svg));
        assert_eq!(DrawFormat::parse("pdf"), None);
        assert_eq!(
            DrawFormat::for_path(Path::new("a/b.SVG")),
            Some(DrawFormat::Svg)
        );
        assert_eq!(DrawFormat::for_path(Path::new("a/b.txt")), None);
        assert_eq!(DrawAxis::parse("Y"), Some(DrawAxis::Y));
        assert_eq!(DrawAxis::parse("w"), None);
        assert_eq!(View::parse("right"), Some(View::Side));
        assert_eq!(View::parse("bottom"), None);
    }
}
