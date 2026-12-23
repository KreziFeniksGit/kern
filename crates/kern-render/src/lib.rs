//! A picture of a solid, so an agent can look at the part it just modelled.
//!
//! [`render`] draws one PNG with four views in third-angle layout: top above
//! front, right beside front, and an isometric view in the free corner. The
//! three flat views share one scale, show the overall size in mm and draw
//! hidden edges dashed. It is a plain software rasteriser: no GPU, no window.
//!
//! A picture that is missing a face would mislead more than no picture, so a
//! face that cannot be drawn is an error, and so is a drawing whose enclosed
//! volume does not match the exact volume of the solid.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

mod canvas;
mod font;
mod png;
mod tess;
mod view;

use std::collections::BTreeMap;

use kern_math::Vec3;
use kern_topo::{EdgeCurve, FaceId, FaceSurface, Shape, WireKind};

/// Why a shape could not be drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderError {
    /// There is no solid to draw.
    NoSolid,
    /// One face could not be turned into triangles.
    Face {
        /// The face.
        face: FaceId,
        /// Its surface kind.
        kind: &'static str,
    },
    /// An edge could not be evaluated.
    Edge {
        /// The edge.
        edge: usize,
    },
    /// The triangles do not enclose the solid's exact volume.
    VolumeMismatch {
        /// Volume enclosed by the triangles.
        drawn: f64,
        /// Exact volume of the B-rep.
        exact: f64,
    },
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSolid => write!(f, "there is no solid to draw"),
            Self::Face { face, kind } => {
                write!(
                    f,
                    "face {face} ({kind}) cannot be drawn by this renderer yet"
                )
            }
            Self::Edge { edge } => write!(f, "edge {edge} cannot be evaluated for drawing"),
            Self::VolumeMismatch { drawn, exact } => write!(
                f,
                "the drawn faces enclose {drawn:.3} mm3 but the solid's exact volume is \
                 {exact:.3} mm3, so the picture would be wrong and was not made"
            ),
        }
    }
}

impl std::error::Error for RenderError {}

/// A finished picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendering {
    /// The PNG file's bytes.
    pub png: Vec<u8>,
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Lowest corner of the bounding box, in mm.
    pub min: [f64; 3],
    /// Highest corner of the bounding box, in mm.
    pub max: [f64; 3],
}

impl Rendering {
    /// One line that says what the picture shows.
    pub fn summary(&self) -> String {
        let size: Vec<String> = (0..3).map(|a| number(self.max[a] - self.min[a])).collect();
        format!(
            "size X {} x Y {} x Z {} mm, from ({}) to ({}). Views: top left TOP, \
             bottom left FRONT, bottom right RIGHT, top right ISOMETRIC; hidden edges dashed.",
            size[0],
            size[1],
            size[2],
            corner(self.min),
            corner(self.max)
        )
    }
}

/// A length as people write it: two decimals at most, no trailing zeros.
fn number(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

fn corner(point: [f64; 3]) -> String {
    point.map(number).join(", ")
}

/// How an edge line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stroke {
    /// A real corner of the part.
    Sharp,
    /// Where two faces meet tangentially, such as the border of a fillet.
    Tangent,
}

/// What the views are drawn from.
struct Scene {
    triangles: Vec<tess::Triangle>,
    edges: Vec<(Stroke, Vec<Vec3>)>,
    min: Vec3,
    max: Vec3,
}

/// Draw `shape`. `name` is printed in the picture's title line.
///
/// The same shape and name always give the same bytes.
pub fn render(shape: &Shape, name: &str) -> Result<Rendering, RenderError> {
    let scene = scene(shape)?;
    let (min, max) = (scene.min, scene.max);
    let (min, max) = ([min.x, min.y, min.z], [max.x, max.y, max.z]);
    let canvas = view::draw(&scene, name, min, max);
    Ok(Rendering {
        png: png::encode(canvas.width, canvas.height, &canvas.resolve()),
        width: canvas.width,
        height: canvas.height,
        min,
        max,
    })
}

fn scene(shape: &Shape) -> Result<Scene, RenderError> {
    // Which faces use each edge.
    let mut uses: BTreeMap<usize, Vec<FaceId>> = BTreeMap::new();
    let mut triangles = Vec::new();
    for solid in shape.solids() {
        let shells = std::iter::once(&solid.outer).chain(solid.voids.iter());
        for &id in shells.flat_map(|shell| shell.faces.iter()) {
            let face = shape.face(id);
            tess::face(face, id, &mut triangles)?;
            for wire in &face.wires {
                if let WireKind::Edges(edges) = &wire.kind {
                    for oriented in edges {
                        uses.entry(oriented.edge).or_default().push(id);
                    }
                }
            }
        }
    }
    if triangles.is_empty() {
        return Err(RenderError::NoSolid);
    }

    let mut edges = Vec::new();
    for (&id, faces) in &uses {
        let edge = shape.edge(id);
        let span = edge.last - edge.first;
        let count = match &edge.curve {
            EdgeCurve::Line(_) => 1,
            EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) => {
                ((span.abs() / tess::ANGLE_STEP).ceil() as usize).clamp(2, 4096)
            }
            EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) | EdgeCurve::BSpline(_) => 256,
        };
        let mut points = Vec::with_capacity(count + 1);
        for k in 0..=count {
            let t = edge.first + span * k as f64 / count as f64;
            let point = edge
                .curve
                .point(t)
                .map_err(|_| RenderError::Edge { edge: id })?;
            if !point.is_finite() {
                return Err(RenderError::Edge { edge: id });
            }
            points.push(point);
        }
        let middle = edge
            .curve
            .point(edge.first + span * 0.5)
            .map_err(|_| RenderError::Edge { edge: id })?;
        if let Some(stroke) = stroke_of(shape, faces, middle) {
            edges.push((stroke, points));
        }
    }

    let (min, max) = extent(shape, &triangles, &edges);
    check_volume(shape, &triangles, min, max)?;
    Ok(Scene {
        triangles,
        edges,
        min,
        max,
    })
}

/// How to draw an edge used by `faces`, or `None` when it is only a seam.
fn stroke_of(shape: &Shape, faces: &[FaceId], middle: Vec3) -> Option<Stroke> {
    let &[one, two] = faces else {
        return Some(Stroke::Sharp);
    };
    if one == two {
        return None;
    }
    let normal = |id: FaceId| {
        let face = shape.face(id);
        let at = face.surface.project_point(middle).ok()?;
        tess::outward(face, at.u, at.v, (at.u + 1e-3, at.v + 1e-3))
    };
    let (Some(a), Some(b)) = (normal(one), normal(two)) else {
        return Some(Stroke::Sharp);
    };
    // Within four degrees the two faces flow into each other.
    if a.dot(b).abs() < 0.9976 {
        return Some(Stroke::Sharp);
    }
    match (&shape.face(one).surface, &shape.face(two).surface) {
        // Two pieces of one plane have no edge between them at all.
        (FaceSurface::Plane(_), FaceSurface::Plane(_)) => None,
        _ => Some(Stroke::Tangent),
    }
}

/// The bounding box. The kernel's own box is exact on edges but takes a
/// trimmed sphere or torus as whole, so each side of it is used only when the
/// drawn points reach it.
fn extent(
    shape: &Shape,
    triangles: &[tess::Triangle],
    edges: &[(Stroke, Vec<Vec3>)],
) -> (Vec3, Vec3) {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let points = triangles
        .iter()
        .flat_map(|t| t.p.iter())
        .chain(edges.iter().flat_map(|(_, points)| points.iter()));
    for p in points {
        for (axis, value) in [p.x, p.y, p.z].into_iter().enumerate() {
            low[axis] = low[axis].min(value);
            high[axis] = high[axis].max(value);
        }
    }
    if let Ok((exact_low, exact_high)) = kern_topo::bounds(shape) {
        let exact_low = [exact_low.x, exact_low.y, exact_low.z];
        let exact_high = [exact_high.x, exact_high.y, exact_high.z];
        let diagonal = (0..3)
            .map(|a| (high[a] - low[a]).powi(2))
            .sum::<f64>()
            .sqrt();
        let near = 1e-3 * diagonal;
        for axis in 0..3 {
            if (exact_low[axis] - low[axis]).abs() <= near {
                low[axis] = exact_low[axis];
            }
            if (exact_high[axis] - high[axis]).abs() <= near {
                high[axis] = exact_high[axis];
            }
        }
    }
    (
        Vec3::new(low[0], low[1], low[2]),
        Vec3::new(high[0], high[1], high[2]),
    )
}

/// Refuse to draw faces that do not add up to the solid.
///
/// The exact volume is read with `mass_properties`, not `measure`: callers
/// reach here with a shape the recipe layer has already validated (a 20-tooth
/// gear has 1364 faces and the validation is the expensive part of drawing
/// it), and this check is about the triangles, not about proving the solid a
/// second time. `measure` would validate again for the same number.
fn check_volume(
    shape: &Shape,
    triangles: &[tess::Triangle],
    min: Vec3,
    max: Vec3,
) -> Result<(), RenderError> {
    let Ok(mass) = kern_topo::mass_properties(shape) else {
        return Ok(());
    };
    let exact = mass.volume;
    let centre = (min + max) * 0.5;
    let mut six = 0.0;
    for t in triangles {
        let [a, b, c] = t.p.map(|p| p - centre);
        let signed = a.dot(b.cross(c));
        let facing = (b - a).cross(c - a).dot(t.n[0] + t.n[1] + t.n[2]);
        six += if facing < 0.0 { -signed } else { signed };
    }
    let drawn = six / 6.0;
    if (drawn - exact).abs() > 0.02 * exact.abs() {
        return Err(RenderError::VolumeMismatch { drawn, exact });
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use kern_script::{Recipe, build_result};

    #[test]
    fn a_tessellation_that_encloses_nothing_is_refused() {
        // The check still has an exact volume to compare against: an empty
        // triangle list cannot account for a 40 x 30 x 10 block.
        let recipe = Recipe::parse(
            r#"{"ops":[{"id":"a","op":"box","size":[40,30,10],"line":1}],"result":"a"}"#,
        )
        .unwrap();
        let built = build_result(&recipe).unwrap();
        let error = check_volume(&built.shape, &[], Vec3::ZERO, Vec3::ZERO).unwrap_err();
        assert!(
            matches!(error, RenderError::VolumeMismatch { exact, .. } if (exact - 12000.0).abs() < 1e-6),
            "{error:?}"
        );
    }
}
