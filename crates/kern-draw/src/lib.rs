//! 2D drawings of an exact solid: a planar face outline, a section at an
//! axis-aligned plane, or a top/front/side orthographic projection.
//!
//! The geometry comes from the exact B-rep: planar outlines and sections use
//! exact lines, circular arcs and ellipses, and report the exact face area and
//! exact boundary length that the kernel measures. Orthographic projections
//! project every B-rep edge exactly and add exact silhouette curves of
//! elementary surfaces (cylinder generators, cone generators, great circles
//! of spheres and torus contour curves). Hidden curves are found by ray casting
//! against the watertight kern mesh and are either omitted or written on a
//! separate hidden layer.

mod curve;
mod project;
mod write;

pub use curve::{
    Basis2, Curve, Curve3, DrawingCurve, FULL_TURN, curve3_from_circle, curve3_from_edge,
    curve3_from_ellipse, distance, ellipse_arc_length, ellipse_point, project_curve, wrap_angle,
};
pub use write::{to_dxf, to_svg};

use std::f64::consts::{FRAC_PI_2, TAU};

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Edge, EdgeCurve, Face, FaceSurface, Shape, WireKind, boolean, bounds, face_area,
    make_box,
};

/// Why a drawing could not be made.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawError {
    /// The shape has no solid.
    NoSolid,
    /// The selected face is not planar and has no laser-cut outline.
    FaceNotPlanar {
        /// The face.
        face: usize,
        /// Its surface kind.
        kind: &'static str,
    },
    /// A face selector point matched no face.
    FaceNotFound(String),
    /// A face selector point matched more than one face.
    FaceAmbiguous(String),
    /// A section plane missed the solid or only touched it in zero area.
    EmptySection(String),
    /// The kernel boolean could not cut the solid at the section plane.
    SectionFailed {
        /// What was asked.
        plane: String,
        /// Why the boolean stopped.
        reason: String,
    },
    /// A face measure could not be integrated.
    FaceMeasure {
        /// The face.
        face: usize,
    },
    /// The shape has no finite bounding box.
    NoBounds,
    /// The projection visibility mesh could not be built.
    Mesh(String),
    /// The drawing itself has no curves (nothing to write).
    EmptyDrawing,
}

impl std::fmt::Display for DrawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSolid => write!(f, "there is no solid to draw"),
            Self::FaceNotPlanar { face, kind } => write!(
                f,
                "face {face} is a {kind}, which is not planar; a laser-cut outline needs a planar face"
            ),
            Self::FaceNotFound(point) => write!(
                f,
                "no face of the shape contains the point {point}; inspect reports a near point on every face"
            ),
            Self::FaceAmbiguous(point) => write!(
                f,
                "the point {point} lies on the boundary of more than one face; move it into the middle of one face"
            ),
            Self::EmptySection(plane) => write!(
                f,
                "the section plane {plane} does not cut the solid in a region of positive area"
            ),
            Self::SectionFailed { plane, reason } => {
                write!(f, "the section at {plane} could not be computed: {reason}")
            }
            Self::FaceMeasure { face } => {
                write!(f, "the area of face {face} could not be integrated")
            }
            Self::NoBounds => write!(f, "the shape has no finite bounding box"),
            Self::Mesh(reason) => write!(f, "the projection visibility mesh failed: {reason}"),
            Self::EmptyDrawing => write!(f, "the drawing has no curves to write"),
        }
    }
}

impl std::error::Error for DrawError {}

/// The axis of an axis-aligned section plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Plane `x = value`, coordinates `(y, z)`.
    X,
    /// Plane `y = value`, coordinates `(z, x)`.
    Y,
    /// Plane `z = value`, coordinates `(x, y)`.
    Z,
}

impl Axis {
    /// Parse `x`, `y` or `z`, ignoring case.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "x" => Some(Self::X),
            "y" => Some(Self::Y),
            "z" => Some(Self::Z),
            _ => None,
        }
    }

    /// The axis name.
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        }
    }

    /// The natural 2D axes of the section plane. Their cross product is the
    /// positive axis direction.
    fn plane_axes(self) -> (Vec3, Vec3) {
        match self {
            Self::X => (Vec3::Y, Vec3::Z),
            Self::Y => (Vec3::Z, Vec3::X),
            Self::Z => (Vec3::X, Vec3::Y),
        }
    }

    /// The positive unit normal of the plane.
    fn direction(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }

    /// The point of the plane on the axis, with the other coordinates zero.
    fn plane_origin(self, value: f64) -> Vec3 {
        match self {
            Self::X => Vec3::new(value, 0.0, 0.0),
            Self::Y => Vec3::new(0.0, value, 0.0),
            Self::Z => Vec3::new(0.0, 0.0, value),
        }
    }

    /// The coordinate of a point along this axis.
    fn coordinate(self, point: Vec3) -> f64 {
        match self {
            Self::X => point.x,
            Self::Y => point.y,
            Self::Z => point.z,
        }
    }
}

/// The three standard orthographic views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Looking down from +Z: horizontal +X, vertical +Y.
    Top,
    /// Looking from -Y: horizontal +X, vertical +Z.
    Front,
    /// Looking from +X: horizontal +Y, vertical +Z.
    Side,
}

impl View {
    /// Parse `top`, `front` or `side` (or `right`).
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "top" => Some(Self::Top),
            "front" => Some(Self::Front),
            "side" | "right" => Some(Self::Side),
            _ => None,
        }
    }

    /// The view name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Front => "front",
            Self::Side => "side",
        }
    }

    /// Horizontal axis, vertical axis, and the direction towards the viewer.
    pub fn axes(self) -> (Vec3, Vec3, Vec3) {
        match self {
            Self::Top => (Vec3::X, Vec3::Y, Vec3::Z),
            Self::Front => (Vec3::X, Vec3::Z, Vec3::new(0.0, -1.0, 0.0)),
            Self::Side => (Vec3::Y, Vec3::Z, Vec3::X),
        }
    }
}

/// One finished 2D drawing.
#[derive(Debug, Clone)]
pub struct Drawing {
    /// `face`, `section` or `projection`.
    pub mode: &'static str,
    /// The curves to write; hidden curves are flagged.
    pub curves: Vec<DrawingCurve>,
    /// Number of closed loops for a face or section.
    pub loops: usize,
    /// Exact area in square millimetres from the kernel's face measure (face
    /// and section only; a projection has no single filled region here).
    pub area: Option<f64>,
    /// Area of the 2D loops by Green's theorem (face and section only).
    pub loop_area: Option<f64>,
    /// Exact boundary length for a face or section; total visible curve length
    /// for a projection.
    pub perimeter: f64,
    /// Total length of hidden curves (always measured, even when omitted).
    pub hidden_length: f64,
    /// Bounding box of all written curves.
    pub bbox: Option<([f64; 2], [f64; 2])>,
    /// 3D origin of the 2D coordinate system.
    pub origin: [f64; 3],
    /// 3D axes of the 2D coordinate system.
    pub axes: [[f64; 3]; 2],
    /// Plane normal for a face or section.
    pub plane_normal: Option<[f64; 3]>,
    /// Whether hidden curves are included in `curves`.
    pub hidden_included: bool,
}

/// The diagonal of a shape's bounding box, at least 1.
pub fn diagonal_of(shape: &Shape) -> f64 {
    bounds(shape)
        .map(|(low, high)| (high - low).norm())
        .unwrap_or(1.0)
        .max(1.0)
}

/// The exact length of a B-rep edge, by Gauss-Legendre quadrature over its
/// pieces (the same rule `kern inspect` reports).
pub fn exact_edge_length(edge: &Edge) -> f64 {
    const NODES: [(f64, f64); 8] = [
        (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
        (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
        (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
        (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
        (0.183_434_642_495_649_8, 0.362_683_783_378_362),
        (0.525_532_409_916_329, 0.313_706_645_877_887_3),
        (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
        (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
    ];
    let (low, high) = if edge.first <= edge.last {
        (edge.first, edge.last)
    } else {
        (edge.last, edge.first)
    };
    if !low.is_finite() || !high.is_finite() || high <= low {
        return 0.0;
    }
    let pieces = match edge.curve {
        EdgeCurve::Line(_) => 1,
        EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) => {
            ((high - low) / FRAC_PI_2).ceil().max(1.0) as usize
        }
        EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) | EdgeCurve::BSpline(_) => 16,
    };
    let mut length = 0.0;
    for piece in 0..pieces {
        let a = low + (high - low) * piece as f64 / pieces as f64;
        let b = low + (high - low) * (piece + 1) as f64 / pieces as f64;
        let half = 0.5 * (b - a);
        let middle = 0.5 * (a + b);
        for &(node, weight) in &NODES {
            let Ok((_, tangent)) = edge.curve.d1(middle + half * node) else {
                continue;
            };
            length += weight * half * tangent.norm();
        }
    }
    length
}

/// Pick the one face containing `point` within the tolerance recipe selectors
/// use.
pub fn face_near(shape: &Shape, point: Vec3) -> Result<usize, DrawError> {
    let tolerance = 1e-6 * diagonal_of(shape);
    let text = format!("[{}, {}, {}]", point.x, point.y, point.z);
    let mut hits: Vec<usize> = Vec::new();
    for (id, face) in shape.faces().iter().enumerate() {
        let Ok(projection) = face.surface.project_point(point) else {
            continue;
        };
        if projection.distance > tolerance {
            continue;
        }
        if kern_topo::face_domain_contains(face, projection.u, projection.v) {
            hits.push(id);
        }
    }
    match hits.as_slice() {
        [] => Err(DrawError::FaceNotFound(text)),
        [only] => Ok(*only),
        _ => Err(DrawError::FaceAmbiguous(text)),
    }
}

/// The outward unit normal of a planar face.
pub fn plane_outward(face: &Face) -> Option<Vec3> {
    let FaceSurface::Plane(plane) = &face.surface else {
        return None;
    };
    let normal = plane.frame().z();
    Some(if face.same_sense { normal } else { -normal })
}

/// The wires of one face projected to 2D in `basis`.
pub(crate) struct FaceCurves {
    pub(crate) loops: Vec<Vec<Curve>>,
    pub(crate) perimeter: f64,
    pub(crate) signed_area: f64,
}

pub(crate) fn face_curves(
    shape: &Shape,
    face_id: usize,
    basis: &Basis2,
) -> Result<FaceCurves, DrawError> {
    let face = shape.face(face_id);
    let mut loops = Vec::new();
    let mut perimeter = 0.0;
    let mut signed_area = 0.0;
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            continue;
        };
        let mut curves = Vec::new();
        for oriented in edges {
            let edge = shape.edge(oriented.edge);
            let (t0, t1) = if oriented.forward {
                (edge.first, edge.last)
            } else {
                (edge.last, edge.first)
            };
            let curve3 = curve3_from_edge(edge, t0, t1);
            if let Some(curve) = project_curve(&curve3, basis) {
                if curve.length() > 1e-12 {
                    curves.push(curve);
                }
            }
            perimeter += exact_edge_length(edge);
        }
        if curves.is_empty() {
            continue;
        }
        signed_area += curves.iter().map(Curve::green_area).sum::<f64>();
        loops.push(curves);
    }
    Ok(FaceCurves {
        loops,
        perimeter,
        signed_area,
    })
}

/// The 2D basis of a planar face, with the face's outward normal as the
/// positive Z so the outer wire is counter-clockwise, and the plane frame's
/// origin as the 2D origin.
fn face_basis(face: &Face) -> Result<Basis2, DrawError> {
    let Some(outward) = plane_outward(face) else {
        return Err(DrawError::FaceNotPlanar {
            face: 0,
            kind: face.surface.kind(),
        });
    };
    let FaceSurface::Plane(plane) = &face.surface else {
        return Err(DrawError::FaceNotPlanar {
            face: 0,
            kind: face.surface.kind(),
        });
    };
    let frame = plane.frame();
    let u = frame.x();
    let v = if outward.dot(u.cross(frame.y())) >= 0.0 {
        frame.y()
    } else {
        -frame.y()
    };
    Ok(Basis2 {
        origin: frame.origin(),
        u,
        v,
    })
}

/// The outline of one planar face of `shape` in its own plane: coordinates are
/// millimetres from the plane frame's origin along the reported axes.
pub fn face_outline(shape: &Shape, face_id: usize) -> Result<Drawing, DrawError> {
    let face = shape.face(face_id);
    let FaceSurface::Plane(_) = &face.surface else {
        return Err(DrawError::FaceNotPlanar {
            face: face_id,
            kind: face.surface.kind(),
        });
    };
    let basis = face_basis(face).map_err(|error| match error {
        DrawError::FaceNotPlanar { kind, .. } => DrawError::FaceNotPlanar {
            face: face_id,
            kind,
        },
        other => other,
    })?;
    let turned = face_curves(shape, face_id, &basis)?;
    let area = face_area(shape, face_id).map_err(|_| DrawError::FaceMeasure { face: face_id })?;
    // The wires run counter-clockwise about the outward normal, which is the
    // positive Z of `basis`, so the Green integral is the enclosed area with
    // holes subtracted.
    let loop_area = turned.signed_area;
    let curves: Vec<DrawingCurve> = turned
        .loops
        .iter()
        .flat_map(|curves| curves.iter().cloned())
        .map(|curve| DrawingCurve {
            curve,
            hidden: false,
        })
        .collect();
    if curves.is_empty() {
        return Err(DrawError::EmptyDrawing);
    }
    let outward = basis.u.cross(basis.v);
    let mut drawing = Drawing {
        mode: "face",
        loops: turned.loops.len(),
        curves,
        area: Some(area),
        loop_area: Some(loop_area),
        perimeter: turned.perimeter,
        hidden_length: 0.0,
        bbox: None,
        origin: [basis.origin.x, basis.origin.y, basis.origin.z],
        axes: [
            [basis.u.x, basis.u.y, basis.u.z],
            [basis.v.x, basis.v.y, basis.v.z],
        ],
        plane_normal: Some([outward.x, outward.y, outward.z]),
        hidden_included: false,
    };
    drawing.bbox = extent(&drawing.curves);
    Ok(drawing)
}

/// The exact section of `shape` by the plane `axis = value`, in the plane's
/// natural 2D coordinates: `z=...` gives `(x, y)`, `x=...` gives `(y, z)`,
/// `y=...` gives `(z, x)`.
pub fn section(shape: &Shape, axis: Axis, value: f64) -> Result<Drawing, DrawError> {
    if !value.is_finite() {
        return Err(DrawError::EmptySection(format!("{}={value}", axis.name())));
    }
    let (low, high) = bounds(shape).map_err(|_| DrawError::NoBounds)?;
    let lo = axis.coordinate(low);
    let hi = axis.coordinate(high);
    let diagonal = diagonal_of(shape);
    let tolerance = 1e-7 * diagonal.max(1.0);
    if value < lo - tolerance || value > hi + tolerance {
        return Err(DrawError::EmptySection(format!(
            "{}={value} (the solid spans {} from {lo} to {hi})",
            axis.name(),
            axis.name()
        )));
    }
    let (u, v) = axis.plane_axes();
    let basis = Basis2 {
        origin: axis.plane_origin(value),
        u,
        v,
    };
    let direction = axis.direction();
    let margin = 0.05 * diagonal + 1.0;

    // `normal_sign` is +1 when the cut face looks along +axis (material kept
    // on the negative side), -1 when it looks along -axis.
    let (source, selector, normal_sign): (Shape, f64, f64) = if value >= hi - tolerance {
        // The section is the original end face looking out along +axis.
        (shape.clone(), 1.0, 1.0)
    } else if value <= lo + tolerance {
        // The section is the original end face looking out along -axis.
        (shape.clone(), -1.0, -1.0)
    } else if value <= 0.5 * (lo + hi) {
        // Cut away the negative side and keep the positive side.
        let tool = axis_box(axis, lo - margin, value - lo + margin, low, high, margin)?;
        let cut =
            boolean(BooleanOp::Cut, shape, &[tool]).map_err(|error| DrawError::SectionFailed {
                plane: format!("{}={value}", axis.name()),
                reason: error.to_string(),
            })?;
        (cut, -1.0, -1.0)
    } else {
        // Cut away the positive side and keep the negative side.
        let tool = axis_box(axis, value, hi - value + margin, low, high, margin)?;
        let cut =
            boolean(BooleanOp::Cut, shape, &[tool]).map_err(|error| DrawError::SectionFailed {
                plane: format!("{}={value}", axis.name()),
                reason: error.to_string(),
            })?;
        (cut, 1.0, 1.0)
    };

    let mut selected = Vec::new();
    for (id, face) in source.faces().iter().enumerate() {
        let Some(outward) = plane_outward(face) else {
            continue;
        };
        if outward.dot(direction) * selector < 1.0 - 1e-9 {
            continue;
        }
        let FaceSurface::Plane(plane) = &face.surface else {
            continue;
        };
        if (axis.coordinate(plane.frame().origin()) - value).abs() > tolerance.max(1e-9) {
            continue;
        }
        selected.push(id);
    }
    if selected.is_empty() {
        return Err(DrawError::EmptySection(format!("{}={value}", axis.name())));
    }

    let mut curves = Vec::new();
    let mut loops = 0;
    let mut area = 0.0;
    let mut signed_area = 0.0;
    let mut perimeter = 0.0;
    for id in selected {
        let turned = face_curves(&source, id, &basis)?;
        let face_region_area =
            face_area(&source, id).map_err(|_| DrawError::FaceMeasure { face: id })?;
        if face_region_area <= 1e-12 {
            continue;
        }
        area += face_region_area;
        // The wires run counter-clockwise about the cut face's outward normal,
        // which is `normal_sign * axis`; in the natural plane axes (u x v =
        // +axis) their signed area is `normal_sign` times the true area.
        signed_area += normal_sign * turned.signed_area;
        perimeter += turned.perimeter;
        loops += turned.loops.len();
        for curve in turned.loops.into_iter().flatten() {
            curves.push(DrawingCurve {
                curve,
                hidden: false,
            });
        }
    }
    if curves.is_empty() || area <= 1e-12 {
        return Err(DrawError::EmptySection(format!("{}={value}", axis.name())));
    }
    let outward = direction * normal_sign;
    let mut drawing = Drawing {
        mode: "section",
        loops,
        curves,
        area: Some(area),
        loop_area: Some(signed_area.abs()),
        perimeter,
        hidden_length: 0.0,
        bbox: None,
        origin: [basis.origin.x, basis.origin.y, basis.origin.z],
        axes: [
            [basis.u.x, basis.u.y, basis.u.z],
            [basis.v.x, basis.v.y, basis.v.z],
        ],
        plane_normal: Some([outward.x, outward.y, outward.z]),
        hidden_included: false,
    };
    drawing.bbox = extent(&drawing.curves);
    Ok(drawing)
}

/// A box covering the region of `axis` between `start` and `start + span`,
/// wide enough to contain the whole solid in the other two axes.
fn axis_box(
    axis: Axis,
    start: f64,
    span: f64,
    low: Vec3,
    high: Vec3,
    margin: f64,
) -> Result<Shape, DrawError> {
    let span = span.max(margin);
    let (origin, size) = match axis {
        Axis::X => (
            Vec3::new(start, low.y - margin, low.z - margin),
            Vec3::new(
                span,
                high.y - low.y + 2.0 * margin,
                high.z - low.z + 2.0 * margin,
            ),
        ),
        Axis::Y => (
            Vec3::new(low.x - margin, start, low.z - margin),
            Vec3::new(
                high.x - low.x + 2.0 * margin,
                span,
                high.z - low.z + 2.0 * margin,
            ),
        ),
        Axis::Z => (
            Vec3::new(low.x - margin, low.y - margin, start),
            Vec3::new(
                high.x - low.x + 2.0 * margin,
                high.y - low.y + 2.0 * margin,
                span,
            ),
        ),
    };
    make_box(size, origin).map_err(|error| DrawError::SectionFailed {
        plane: format!("{} box", axis.name()),
        reason: error.to_string(),
    })
}

/// Note one point in a growing bounding box.
fn note_point(low: &mut [f64; 2], high: &mut [f64; 2], point: [f64; 2]) {
    low[0] = low[0].min(point[0]);
    low[1] = low[1].min(point[1]);
    high[0] = high[0].max(point[0]);
    high[1] = high[1].max(point[1]);
}

/// The exact bounding box of one 2D curve.
fn note_curve(low: &mut [f64; 2], high: &mut [f64; 2], curve: &Curve) {
    match curve {
        Curve::Line { a, b } => {
            note_point(low, high, *a);
            note_point(low, high, *b);
        }
        Curve::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            note_point(low, high, curve.start());
            note_point(low, high, curve.end());
            if sweep.abs() >= TAU - 1e-12 {
                note_point(low, high, [center[0] - radius, center[1] - radius]);
                note_point(low, high, [center[0] + radius, center[1] + radius]);
            } else {
                let low_angle = start.min(start + sweep);
                let high_angle = start.max(start + sweep);
                for quadrant in 0..4 {
                    let base = quadrant as f64 * FRAC_PI_2;
                    for shift in -4..=4 {
                        let candidate = base + shift as f64 * TAU;
                        if candidate >= low_angle - 1e-12 && candidate <= high_angle + 1e-12 {
                            let (sin_a, cos_a) = candidate.sin_cos();
                            note_point(
                                low,
                                high,
                                [center[0] + radius * cos_a, center[1] + radius * sin_a],
                            );
                        }
                    }
                }
            }
        }
        Curve::Ellipse { .. } => {
            for k in 0..=256 {
                note_point(low, high, curve.point_at(k as f64 / 256.0));
            }
        }
        Curve::Polyline { points } => {
            for &point in points {
                note_point(low, high, point);
            }
        }
    }
}

/// The bounding box of all curves in a drawing, or the drawing below fixed
/// size when that is bigger.
pub(crate) fn extent(curves: &[DrawingCurve]) -> Option<([f64; 2], [f64; 2])> {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for entry in curves {
        note_curve(&mut low, &mut high, &entry.curve);
    }
    if low[0].is_finite() && high[0].is_finite() {
        Some((low, high))
    } else {
        None
    }
}

/// Projection entry point, re-exported from the projection module.
pub fn projection(shape: &Shape, view: View, hidden: bool) -> Result<Drawing, DrawError> {
    project::projection(shape, view, hidden)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn block() -> Shape {
        make_box(Vec3::new(40.0, 30.0, 3.0), Vec3::ZERO).unwrap()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn a_planar_face_outline_reports_the_exact_face_measure() {
        let shape = block();
        let face = face_near(&shape, Vec3::new(20.0, 15.0, 3.0)).unwrap();
        let drawing = face_outline(&shape, face).unwrap();
        assert_eq!(drawing.mode, "face");
        assert_eq!(drawing.loops, 1);
        assert_eq!(drawing.curves.len(), 4);
        assert!(near(drawing.area.unwrap(), 1200.0));
        assert!(near(drawing.loop_area.unwrap(), 1200.0));
        assert!(near(drawing.perimeter, 140.0));
        let (low, high) = drawing.bbox.unwrap();
        assert!(near(high[0] - low[0], 40.0));
        assert!(near(high[1] - low[1], 30.0));
        assert_eq!(drawing.plane_normal.unwrap(), [0.0, 0.0, 1.0]);
        assert!(drawing.curves.iter().all(|entry| !entry.hidden));
    }

    #[test]
    fn sections_use_natural_axes_and_exact_measures() {
        let shape = block();
        let z = section(&shape, Axis::Z, 1.5).unwrap();
        assert_eq!(z.mode, "section");
        assert_eq!(z.loops, 1);
        assert!(near(z.area.unwrap(), 1200.0));
        assert!(near(z.loop_area.unwrap(), 1200.0));
        assert!(near(z.perimeter, 140.0));
        assert_eq!(z.origin, [0.0, 0.0, 1.5]);
        assert_eq!(z.axes, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);

        let y = section(&shape, Axis::Y, 10.0).unwrap();
        assert!(near(y.area.unwrap(), 3.0 * 40.0));
        assert!(near(y.perimeter, 2.0 * (3.0 + 40.0)));
        let (low, high) = y.bbox.unwrap();
        assert!(near(high[0] - low[0], 3.0));
        assert!(near(high[1] - low[1], 40.0));

        // A section on an end face returns that original face.
        let top = section(&shape, Axis::Z, 3.0).unwrap();
        assert!(near(top.area.unwrap(), 1200.0));
        assert_eq!(top.plane_normal.unwrap(), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_section_outside_the_solid_is_a_named_refusal() {
        let shape = block();
        let error = section(&shape, Axis::Z, 3.5).unwrap_err();
        assert!(matches!(error, DrawError::EmptySection(_)));
        assert!(error.to_string().contains("z=3.5"));
        let error = section(&shape, Axis::X, -0.001).unwrap_err();
        assert!(matches!(error, DrawError::EmptySection(_)));
        assert!(matches!(
            face_near(&shape, Vec3::new(100.0, 0.0, 0.0)),
            Err(DrawError::FaceNotFound(_))
        ));
    }

    #[test]
    fn projections_report_exact_curve_lengths() {
        let shape = block();
        let view = projection(&shape, View::Top, false).unwrap();
        assert_eq!(view.mode, "projection");
        assert!(!view.hidden_included);
        assert!(view.curves.iter().all(|entry| !entry.hidden));
        assert!(near(view.perimeter, 140.0));
        let (low, high) = view.bbox.unwrap();
        assert!(near(high[0] - low[0], 40.0));
        assert!(near(high[1] - low[1], 30.0));

        let hidden = projection(&shape, View::Front, true).unwrap();
        assert!(hidden.hidden_included);
        assert!(
            hidden
                .curves
                .iter()
                .any(|entry| entry.hidden && entry.curve.length() > 0.0)
        );
        assert!(hidden.hidden_length > 0.0);
        assert!(hidden.perimeter > 0.0);
        let (low, high) = hidden.bbox.unwrap();
        assert!(near(high[0] - low[0], 40.0));
        assert!(near(high[1] - low[1], 3.0));
    }

    #[test]
    fn conic_lengths_and_green_areas_are_exact() {
        let ellipse = ellipse_arc_length(2.0, 1.0, 0.0, TAU);
        assert!((ellipse - 9.688_448_220_547_6).abs() < 1e-11);
        let half = ellipse_arc_length(2.0, 1.0, 0.3, std::f64::consts::PI);
        assert!((half - 0.5 * ellipse).abs() < 1e-9);

        let circle = Curve::Arc {
            center: [3.0, -2.0],
            radius: 5.0,
            start: 0.0,
            sweep: TAU,
        };
        assert!((circle.length() - 10.0 * std::f64::consts::PI).abs() < 1e-12);
        assert!((circle.green_area() - 25.0 * std::f64::consts::PI).abs() < 1e-9);
        assert_eq!(circle.start(), [8.0, -2.0]);
        assert!((circle.end()[0] - 8.0).abs() < 1e-12);

        let square = Curve::Polyline {
            points: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
        };
        assert!((square.length() - 14.0).abs() < 1e-12);
        assert!((square.green_area() - 12.0).abs() < 1e-12);
    }

    #[test]
    fn writers_emit_r12_dxf_and_millimetre_svg_with_layers() {
        let curves = vec![
            DrawingCurve {
                curve: Curve::Line {
                    a: [0.0, 0.0],
                    b: [10.0, 0.0],
                },
                hidden: false,
            },
            DrawingCurve {
                curve: Curve::Line {
                    a: [0.0, 5.0],
                    b: [10.0, 5.0],
                },
                hidden: true,
            },
            DrawingCurve {
                curve: Curve::Arc {
                    center: [5.0, 2.5],
                    radius: 2.0,
                    start: 0.0,
                    sweep: TAU,
                },
                hidden: false,
            },
        ];
        let dxf = to_dxf(&curves).unwrap();
        assert!(dxf.contains("AC1009"));
        assert!(dxf.contains("ENTITIES"));
        assert!(dxf.ends_with("0\nEOF\n"));
        assert_eq!(dxf.matches("\nLINE\n").count(), 2);
        assert_eq!(dxf.matches("\nCIRCLE\n").count(), 1);
        assert!(dxf.contains("\noutline\n"));
        assert!(dxf.contains("\nhidden\n"));

        let svg = to_svg(&curves).unwrap();
        assert!(svg.contains("width=\"") && svg.contains("mm\""));
        assert!(svg.contains("viewBox=\""));
        assert_eq!(svg.matches("<path ").count(), 3);
        assert_eq!(svg.matches("class=\"visible\"").count(), 2);
        assert_eq!(svg.matches("class=\"hidden\"").count(), 1);
        assert!(svg.ends_with("</svg>\n"));

        assert!(to_dxf(&[]).is_err());
        assert!(to_svg(&[]).is_err());
    }
}
