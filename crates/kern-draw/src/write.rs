//! Writing a drawing as DXF (R12, loaded by FreeCAD's Import DXF) or SVG.
//!
//! DXF uses only entities that the R12 reader accepts: LINE, ARC, CIRCLE,
//! ELLIPSE and old-style POLYLINE/VERTEX/SEQEND. Every visible curve goes on
//! layer `outline`; hidden curves, when asked for, go on layer `hidden`.

use std::f64::consts::{PI, TAU};

use crate::curve::{Curve, DrawingCurve, ellipse_point};
use crate::extent;

/// Format a number compactly with enough digits for a DXF/SVG reader.
fn number(value: f64) -> String {
    let rounded = if value.abs() < 5e-13 { 0.0 } else { value };
    let mut text = format!("{rounded:.12}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".to_string();
    }
    text
}

fn layer_of(entry: &DrawingCurve) -> &'static str {
    if entry.hidden { "hidden" } else { "outline" }
}

fn push_pair(out: &mut String, code: i32, value: &str) {
    out.push_str(&code.to_string());
    out.push('\n');
    out.push_str(value);
    out.push('\n');
}

fn push_number(out: &mut String, code: i32, value: f64) {
    push_pair(out, code, &number(value));
}

fn push_integer(out: &mut String, code: i32, value: i64) {
    push_pair(out, code, &value.to_string());
}

/// Write a DXF R12 document for a drawing.
pub fn to_dxf(curves: &[DrawingCurve]) -> Result<String, String> {
    if curves.is_empty() {
        return Err("the drawing has no curves to write".to_string());
    }
    let mut out = String::new();
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "HEADER");
    push_pair(&mut out, 9, "$ACADVER");
    push_pair(&mut out, 1, "AC1009");
    push_pair(&mut out, 9, "$INSUNITS");
    push_integer(&mut out, 70, 4);
    push_pair(&mut out, 0, "ENDSEC");
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "TABLES");
    push_pair(&mut out, 0, "TABLE");
    push_pair(&mut out, 2, "LAYER");
    push_integer(&mut out, 70, 3);
    for (name, color) in [("0", 7), ("outline", 7), ("hidden", 8)] {
        push_pair(&mut out, 0, "LAYER");
        push_pair(&mut out, 2, name);
        push_integer(&mut out, 70, 0);
        push_integer(&mut out, 62, color);
        push_pair(&mut out, 6, "CONTINUOUS");
    }
    push_pair(&mut out, 0, "ENDTAB");
    push_pair(&mut out, 0, "ENDSEC");
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "ENTITIES");

    for entry in curves {
        let layer = layer_of(entry);
        match &entry.curve {
            Curve::Line { a, b } => {
                push_pair(&mut out, 0, "LINE");
                push_pair(&mut out, 8, layer);
                push_number(&mut out, 10, a[0]);
                push_number(&mut out, 20, a[1]);
                push_number(&mut out, 30, 0.0);
                push_number(&mut out, 11, b[0]);
                push_number(&mut out, 21, b[1]);
                push_number(&mut out, 31, 0.0);
            }
            Curve::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                if sweep.abs() >= TAU - 1e-9 {
                    push_pair(&mut out, 0, "CIRCLE");
                    push_pair(&mut out, 8, layer);
                    push_number(&mut out, 10, center[0]);
                    push_number(&mut out, 20, center[1]);
                    push_number(&mut out, 30, 0.0);
                    push_number(&mut out, 40, *radius);
                } else {
                    // DXF arcs always turn counter-clockwise from start to end.
                    let (from, to) = if *sweep >= 0.0 {
                        (*start, *start + *sweep)
                    } else {
                        (*start + *sweep, *start)
                    };
                    push_pair(&mut out, 0, "ARC");
                    push_pair(&mut out, 8, layer);
                    push_number(&mut out, 10, center[0]);
                    push_number(&mut out, 20, center[1]);
                    push_number(&mut out, 30, 0.0);
                    push_number(&mut out, 40, *radius);
                    push_number(&mut out, 50, from.to_degrees().rem_euclid(360.0));
                    push_number(&mut out, 51, to.to_degrees().rem_euclid(360.0));
                }
            }
            Curve::Ellipse {
                center,
                rx,
                ry,
                rotation,
                start,
                sweep,
            } => {
                let (from, to) = if sweep.abs() >= TAU - 1e-9 {
                    (0.0, TAU)
                } else if *sweep >= 0.0 {
                    (*start, *start + *sweep)
                } else {
                    (*start + *sweep, *start)
                };
                let (sin_r, cos_r) = rotation.sin_cos();
                push_pair(&mut out, 0, "ELLIPSE");
                push_pair(&mut out, 8, layer);
                push_number(&mut out, 10, center[0]);
                push_number(&mut out, 20, center[1]);
                push_number(&mut out, 30, 0.0);
                push_number(&mut out, 11, rx * cos_r);
                push_number(&mut out, 21, rx * sin_r);
                push_number(&mut out, 31, 0.0);
                push_number(&mut out, 40, ry / rx);
                push_number(&mut out, 41, from);
                push_number(&mut out, 42, to);
            }
            Curve::Polyline { points } => {
                if points.len() < 2 {
                    continue;
                }
                let mut vertices: Vec<[f64; 2]> = points.clone();
                let mut closed = false;
                if vertices.len() >= 3 {
                    let first = vertices[0];
                    let last = vertices[vertices.len() - 1];
                    if (first[0] - last[0]).hypot(first[1] - last[1]) <= 1e-9 {
                        vertices.pop();
                        closed = true;
                    }
                }
                push_pair(&mut out, 0, "POLYLINE");
                push_pair(&mut out, 8, layer);
                push_integer(&mut out, 66, 1);
                push_integer(&mut out, 70, if closed { 1 } else { 0 });
                push_number(&mut out, 10, 0.0);
                push_number(&mut out, 20, 0.0);
                push_number(&mut out, 30, 0.0);
                for point in vertices {
                    push_pair(&mut out, 0, "VERTEX");
                    push_pair(&mut out, 8, layer);
                    push_number(&mut out, 10, point[0]);
                    push_number(&mut out, 20, point[1]);
                    push_number(&mut out, 30, 0.0);
                }
                push_pair(&mut out, 0, "SEQEND");
                push_pair(&mut out, 8, layer);
            }
        }
    }
    push_pair(&mut out, 0, "ENDSEC");
    push_pair(&mut out, 0, "EOF");
    Ok(out)
}

/// A 2D curve in SVG coordinates: the model Y axis points up, SVG Y points
/// down, so every Y is negated and angles turn the other way.
enum SvgCurve {
    Line([f64; 2], [f64; 2]),
    Arc {
        center: [f64; 2],
        radius: f64,
        start: f64,
        sweep: f64,
    },
    Ellipse {
        center: [f64; 2],
        rx: f64,
        ry: f64,
        rotation: f64,
        start: f64,
        sweep: f64,
    },
    Polyline(Vec<[f64; 2]>),
}

fn flip_point(point: [f64; 2]) -> [f64; 2] {
    [point[0], -point[1]]
}

fn flip_curve(curve: &Curve) -> SvgCurve {
    match curve {
        Curve::Line { a, b } => SvgCurve::Line(flip_point(*a), flip_point(*b)),
        Curve::Arc {
            center,
            radius,
            start,
            sweep,
        } => SvgCurve::Arc {
            center: flip_point(*center),
            radius: *radius,
            start: -*start,
            sweep: -*sweep,
        },
        Curve::Ellipse {
            center,
            rx,
            ry,
            rotation,
            start,
            sweep,
        } => SvgCurve::Ellipse {
            center: flip_point(*center),
            rx: *rx,
            ry: *ry,
            rotation: -*rotation,
            start: -*start,
            sweep: -*sweep,
        },
        Curve::Polyline { points } => {
            SvgCurve::Polyline(points.iter().map(|p| flip_point(*p)).collect())
        }
    }
}

fn arc_path(
    out: &mut String,
    center: [f64; 2],
    radius: f64,
    start: f64,
    sweep: f64,
    move_to_start: bool,
) {
    let first = [
        center[0] + radius * start.cos(),
        center[1] + radius * start.sin(),
    ];
    if move_to_start {
        out.push_str(&format!("M {} {} ", number(first[0]), number(first[1])));
    }
    let pieces = if sweep.abs() > PI + 1e-12 {
        ((sweep.abs() / PI).ceil()) as usize
    } else {
        1
    };
    let piece_sweep = sweep / pieces as f64;
    let large = if piece_sweep.abs() > PI { 1 } else { 0 };
    let sweep_flag = if piece_sweep > 0.0 { 1 } else { 0 };
    let mut angle = start;
    for _ in 0..pieces {
        let next = angle + piece_sweep;
        let end = [
            center[0] + radius * next.cos(),
            center[1] + radius * next.sin(),
        ];
        out.push_str(&format!(
            "A {} {} 0 {large} {sweep_flag} {} {} ",
            number(radius),
            number(radius),
            number(end[0]),
            number(end[1])
        ));
        angle = next;
    }
}

fn ellipse_path(
    out: &mut String,
    center: [f64; 2],
    rx: f64,
    ry: f64,
    rotation: f64,
    start: f64,
    sweep: f64,
) {
    let first = ellipse_point(center, rx, ry, rotation, start);
    out.push_str(&format!("M {} {} ", number(first[0]), number(first[1])));
    let pieces = if sweep.abs() > PI + 1e-12 {
        ((sweep.abs() / PI).ceil()) as usize
    } else {
        1
    };
    let piece_sweep = sweep / pieces as f64;
    let large = if piece_sweep.abs() > PI { 1 } else { 0 };
    let sweep_flag = if piece_sweep > 0.0 { 1 } else { 0 };
    let rotation_deg = rotation.to_degrees();
    let mut angle = start;
    for _ in 0..pieces {
        let next = angle + piece_sweep;
        let end = ellipse_point(center, rx, ry, rotation, next);
        out.push_str(&format!(
            "A {} {} {} {large} {sweep_flag} {} {} ",
            number(rx),
            number(ry),
            number(rotation_deg),
            number(end[0]),
            number(end[1])
        ));
        angle = next;
    }
}

/// Write an SVG document in millimetres for a drawing.
pub fn to_svg(curves: &[DrawingCurve]) -> Result<String, String> {
    if curves.is_empty() {
        return Err("the drawing has no curves to write".to_string());
    }
    let Some((low, high)) = extent(curves) else {
        return Err("the drawing has no finite extent".to_string());
    };
    let width = (high[0] - low[0]).max(1e-6);
    let height = (high[1] - low[1]).max(1e-6);
    let pad = (0.02 * width.max(height)).max(0.5);
    // SVG Y is the negated model Y.
    let svg_low_x = low[0] - pad;
    let svg_low_y = -high[1] - pad;
    let svg_width = width + 2.0 * pad;
    let svg_height = height + 2.0 * pad;
    let stroke = (0.002 * width.max(height)).clamp(0.05, 2.0);
    let dash = 6.0 * stroke;
    let gap = 4.0 * stroke;

    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" width=\"{}mm\" height=\"{}mm\" viewBox=\"{} {} {} {}\">\n",
        number(svg_width),
        number(svg_height),
        number(svg_low_x),
        number(svg_low_y),
        number(svg_width),
        number(svg_height)
    ));
    out.push_str("<title>kern drawing (millimetres)</title>\n");
    out.push_str(&format!(
        "<g fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke-width=\"{}\">\n",
        number(stroke)
    ));
    for entry in curves {
        let body = match flip_curve(&entry.curve) {
            SvgCurve::Line(a, b) => {
                format!(
                    "M {} {} L {} {}",
                    number(a[0]),
                    number(a[1]),
                    number(b[0]),
                    number(b[1])
                )
            }
            SvgCurve::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let mut path = String::new();
                if sweep.abs() >= TAU - 1e-9 {
                    // A full circle as two half arcs.
                    let mut first = String::new();
                    arc_path(&mut first, center, radius, start, PI, true);
                    let middle = [
                        center[0] + radius * (start + PI).cos(),
                        center[1] + radius * (start + PI).sin(),
                    ];
                    first.push_str(&format!("M {} {} ", number(middle[0]), number(middle[1])));
                    arc_path(&mut first, center, radius, start + PI, PI, false);
                    first
                } else {
                    arc_path(&mut path, center, radius, start, sweep, true);
                    path
                }
            }
            SvgCurve::Ellipse {
                center,
                rx,
                ry,
                rotation,
                start,
                sweep,
            } => {
                let mut path = String::new();
                ellipse_path(&mut path, center, rx, ry, rotation, start, sweep);
                path
            }
            SvgCurve::Polyline(points) => {
                let mut path = String::new();
                for (index, point) in points.iter().enumerate() {
                    if index == 0 {
                        path.push_str(&format!("M {} {} ", number(point[0]), number(point[1])));
                    } else {
                        path.push_str(&format!("L {} {} ", number(point[0]), number(point[1])));
                    }
                }
                path
            }
        };
        if entry.hidden {
            out.push_str(&format!(
                "<path class=\"hidden\" stroke=\"#555555\" stroke-dasharray=\"{} {}\" d=\"{}\"/>\n",
                number(dash),
                number(gap),
                body.trim()
            ));
        } else {
            out.push_str(&format!(
                "<path class=\"visible\" stroke=\"#000000\" d=\"{}\"/>\n",
                body.trim()
            ));
        }
    }
    out.push_str("</g>\n</svg>\n");
    Ok(out)
}
