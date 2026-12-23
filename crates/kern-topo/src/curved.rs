//! Curved lofts and sweeps: coaxial circle lofts, round pipes and tubes along
//! straight, mitred polyline and tangent circular-arc paths, solid or hollow.
//!
//! The exact surfaces are the elementary ones this kernel already has: a cone
//! or cylinder for a coaxial circle loft, a cylinder for a straight run, a
//! torus patch for a circular arc and a mitred cylinder (an elliptic cut in a
//! plane) for a bend. Everything that would need a free-form (B-spline)
//! surface is refused as `UnsupportedFeature` rather than approximated.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::TAU;

use kern_math::{
    BSplineSurface, Circle, Cone, Cylinder, Ellipse, Frame, KnotData, Plane, Torus, Vec3,
};

use crate::error::ShapeError;
use crate::profile::make_revolve_profile;
use crate::shape::{
    EdgeCurve, EdgeId, FaceDomain, FaceSurface, OrientedEdge, Shape, ShapeBuilder, Shell,
    SolidClass, VertexId, Wire, WireKind,
};

/// One segment of a planar profile in its own 2D plane (same rules as the
/// prism/revolve profile reader).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Seg {
    Line {
        a: (f64, f64),
        b: (f64, f64),
    },
    Arc {
        a: (f64, f64),
        b: (f64, f64),
        center: (f64, f64),
        radius: f64,
        start: f64,
        sweep: f64,
    },
}

impl Seg {
    fn reversed(self) -> Seg {
        match self {
            Seg::Line { a, b } => Seg::Line { a: b, b: a },
            Seg::Arc {
                a,
                b,
                center,
                radius,
                start,
                sweep,
            } => Seg::Arc {
                a: b,
                b: a,
                center,
                radius,
                start: start + sweep,
                sweep: -sweep,
            },
        }
    }

    fn twice_area(&self) -> f64 {
        match *self {
            Seg::Line { a, b } => a.0 * b.1 - b.0 * a.1,
            Seg::Arc {
                a,
                b,
                center,
                radius,
                sweep,
                ..
            } => center.0 * (b.1 - a.1) - center.1 * (b.0 - a.0) + radius * radius * sweep,
        }
    }
}

fn cross2(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn sub2(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}

fn dist2(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn bad<T>(detail: impl Into<String>) -> Result<T, ShapeError> {
    Err(ShapeError::BadProfile {
        detail: detail.into(),
    })
}

fn unsupported<T>(detail: impl Into<String>) -> Result<T, ShapeError> {
    Err(ShapeError::UnsupportedFeature {
        detail: detail.into(),
    })
}

fn extent(points: &[Vec3]) -> f64 {
    let mut scale = 1.0_f64;
    for point in points {
        scale = scale
            .max(point.x.abs())
            .max(point.y.abs())
            .max(point.z.abs());
    }
    scale
}

pub(crate) fn close_profile(
    corners: &[Vec3],
    through: &[Option<Vec3>],
) -> (Vec<Vec3>, Vec<Option<Vec3>>) {
    let mut corners = corners.to_vec();
    let mut through = through.to_vec();
    through.resize(corners.len(), None);
    if corners.len() >= 3 {
        let first = corners[0];
        let last = corners[corners.len() - 1];
        if last.distance(first) <= 1e-12 * (1.0 + first.norm())
            && through[through.len() - 1].is_none()
        {
            corners.pop();
            through.pop();
        }
    }
    (corners, through)
}

pub(crate) struct Planar {
    pub(crate) origin: Vec3,
    pub(crate) normal: Vec3,
}

pub(crate) fn plane_of(corners: &[Vec3], through: &[Option<Vec3>]) -> Result<Planar, ShapeError> {
    if corners.len() < 2 {
        return bad(format!(
            "the profile has {} corner(s); it needs at least 2 corners (with arcs) or 3 \
             (without)",
            corners.len()
        ));
    }
    if corners.len() == 2 && through.iter().all(Option::is_none) {
        return bad(
            "two corners joined by straight segments enclose no area; make one segment an arc"
                .to_string(),
        );
    }
    let mut loop_points = Vec::with_capacity(2 * corners.len());
    for (i, corner) in corners.iter().enumerate() {
        loop_points.push(*corner);
        if let Some(point) = through[i] {
            loop_points.push(point);
        }
    }
    for point in &loop_points {
        if !point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    let mut area = Vec3::ZERO;
    for i in 0..loop_points.len() {
        area = area + loop_points[i].cross(loop_points[(i + 1) % loop_points.len()]);
    }
    let normal = area.normalized().ok_or_else(|| ShapeError::BadProfile {
        detail: "the profile's corners and arc points lie on one line, so it has no plane"
            .to_string(),
    })?;
    let origin = corners[0];
    let tolerance = 1e-7 * extent(&loop_points);
    for (i, corner) in corners.iter().enumerate() {
        if (*corner - origin).dot(normal).abs() > tolerance {
            return bad(format!(
                "corner {i} is off the plane of the other profile points by {:.3e}; every \
                 corner and arc_through point must lie in one plane",
                (*corner - origin).dot(normal).abs()
            ));
        }
        if let Some(point) = through[i] {
            if (point - origin).dot(normal).abs() > tolerance {
                return bad(format!(
                    "the arc_through point of segment {i} is off the profile's plane by \
                     {:.3e}; every corner and arc_through point must lie in one plane",
                    (point - origin).dot(normal).abs()
                ));
            }
        }
    }
    Ok(Planar { origin, normal })
}

pub(crate) fn arc_through(
    a: (f64, f64),
    m: (f64, f64),
    b: (f64, f64),
    index: usize,
    tolerance: f64,
) -> Result<Seg, ShapeError> {
    if dist2(a, m) <= tolerance || dist2(m, b) <= tolerance {
        return bad(format!(
            "segment {index} (from corner {index}): the arc_through point lies on one of the \
             segment's ends; give a point strictly between them on the arc"
        ));
    }
    if dist2(a, b) <= tolerance {
        return bad(format!(
            "segment {index} (from corner {index}): the arc starts and ends at the same corner; \
             a full circle needs two corners and two arcs"
        ));
    }
    let ab = sub2(b, a);
    let am = sub2(m, a);
    let det = 2.0 * cross2(am, ab);
    let scale = dist2(a, b).max(dist2(a, m)).max(dist2(m, b));
    if det.abs() <= 1e-9 * scale * scale {
        return bad(format!(
            "segment {index} (from corner {index}): the arc_through point is on the straight \
             line between the corners, so it makes no arc; leave it out for a straight segment \
             or move it off the line"
        ));
    }
    let am2 = am.0 * am.0 + am.1 * am.1;
    let ab2 = ab.0 * ab.0 + ab.1 * ab.1;
    let cx = (ab.1 * am2 - am.1 * ab2) / det;
    let cy = (am.0 * ab2 - ab.0 * am2) / det;
    let center = (a.0 + cx, a.1 + cy);
    let radius = cx.hypot(cy);
    let angle = |p: (f64, f64)| (p.1 - center.1).atan2(p.0 - center.0);
    let start = angle(a);
    let ccw = |p: (f64, f64)| (angle(p) - start).rem_euclid(TAU);
    let to_end = ccw(b);
    let to_mid = ccw(m);
    let sweep = if to_mid < to_end {
        to_end
    } else {
        to_end - TAU
    };
    if !(radius.is_finite() && sweep.is_finite()) {
        return Err(ShapeError::NotFinite);
    }
    Ok(Seg::Arc {
        a,
        b,
        center,
        radius,
        start,
        sweep,
    })
}

/// The segments in a 2D frame, counter-clockwise, after the simplicity check.
/// This is the same reader the prism/revolve profile uses, kept here so this
/// module does not have to touch `profile.rs`.
pub(crate) fn segments_in(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    origin: Vec3,
    x: Vec3,
    y: Vec3,
) -> Result<Vec<Seg>, ShapeError> {
    let to2 = |p: Vec3| {
        let offset = p - origin;
        (offset.dot(x), offset.dot(y))
    };
    let mut all = corners.to_vec();
    all.extend(through.iter().flatten().copied());
    let tolerance = 1e-9 * extent(&all);
    let count = corners.len();
    let mut segments = Vec::with_capacity(count);
    for i in 0..count {
        let a = to2(corners[i]);
        let b = to2(corners[(i + 1) % count]);
        match through[i] {
            None => {
                if dist2(a, b) <= tolerance {
                    return bad(format!(
                        "segment {i}: corner {i} and corner {} are the same point; remove one",
                        (i + 1) % count
                    ));
                }
                segments.push(Seg::Line { a, b });
            }
            Some(point) => segments.push(arc_through(a, to2(point), b, i, tolerance)?),
        }
    }
    let twice: f64 = segments.iter().map(Seg::twice_area).sum();
    if twice.abs() <= 1e-12 * extent(&all) * extent(&all) {
        return bad("the profile encloses no area".to_string());
    }
    if twice < 0.0 {
        segments.reverse();
        segments = segments.into_iter().map(Seg::reversed).collect();
    }
    Ok(segments)
}

/// A recognized circle profile: centre, unit normal, radius, and a radial
/// vector from the centre to the first corner (used as a seam direction).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CircleProfile {
    pub(crate) center: Vec3,
    pub(crate) normal: Vec3,
    pub(crate) radius: f64,
}

/// Read a planar outline with arcs; a circle if every segment is an arc on one
/// circle and the signed sweeps add up to one full turn.
pub(crate) fn circle_profile(
    corners: &[Vec3],
    through: &[Option<Vec3>],
) -> Result<Result<CircleProfile, String>, ShapeError> {
    let (corners, through) = close_profile(corners, through);
    let planar = plane_of(&corners, &through)?;
    let base = Frame::new(planar.origin, planar.normal)?;
    let segments = segments_in(&corners, &through, planar.origin, base.x(), base.y())?;
    let mut center2: Option<(f64, f64)> = None;
    let mut radius: Option<f64> = None;
    let mut total_sweep = 0.0_f64;
    let mut all_arcs = true;
    for segment in &segments {
        match *segment {
            Seg::Line { .. } => {
                all_arcs = false;
                break;
            }
            Seg::Arc {
                center,
                radius: r,
                sweep,
                ..
            } => {
                match center2 {
                    None => {
                        center2 = Some(center);
                        radius = Some(r);
                    }
                    Some(first) => {
                        let scale = 1.0 + first.0.abs().max(first.1.abs()).max(r) + r;
                        if dist2(first, center) > 1e-7 * scale
                            || (radius.unwrap_or(r) - r).abs() > 1e-7 * scale
                        {
                            all_arcs = false;
                            break;
                        }
                    }
                }
                total_sweep += sweep;
            }
        }
    }
    if !all_arcs {
        return Ok(Err(
            "an outline with arcs that is not a single full circle (a rounded outline, a \
             slot, a D-shape or a circle joined to straight sides)"
                .to_string(),
        ));
    }
    let (Some(center2), Some(radius)) = (center2, radius) else {
        return bad("the circle outline has no segments".to_string());
    };
    if (total_sweep.abs() - TAU).abs() > 1e-7 {
        return Ok(Err(format!(
            "arcs on one circle whose sweeps add up to {:.6} rad, not one full turn",
            total_sweep
        )));
    }
    if radius <= 1e-12 {
        return bad("the circle has zero radius".to_string());
    }
    let center = planar.origin + base.x() * center2.0 + base.y() * center2.1;
    Ok(Ok(CircleProfile {
        center,
        normal: planar.normal,
        radius,
    }))
}

/// Loft through two or more circle sections that share one axis.
///
/// The sections must be circles (written with `arc_through` entries), coaxial,
/// in parallel planes with the same winding, and ordered strictly along the
/// axis. Each band becomes an exact cylinder or cone and the ends are disks,
/// matching `Part.makeLoft` for coaxial circles. Any offset, tilt, winding
/// mismatch or mixed circle/polygon section is refused as `UnsupportedFeature`:
/// OCCT builds those as B-spline surfaces, which this kernel does not have.
pub fn make_circle_loft(sections: &[(Vec<Vec3>, Vec<Option<Vec3>>)]) -> Result<Shape, ShapeError> {
    if sections.len() < 2 {
        return bad(format!(
            "a loft needs at least two sections; got {}",
            sections.len()
        ));
    }
    let mut circles = Vec::with_capacity(sections.len());
    let mut any_plain = false;
    for (index, (corners, through)) in sections.iter().enumerate() {
        let has_arc = through.iter().any(Option::is_some);
        if !has_arc {
            any_plain = true;
            continue;
        }
        let reason = match circle_profile(corners, through) {
            Ok(Ok(circle)) => {
                circles.push((index, circle));
                continue;
            }
            Ok(Err(reason)) => reason,
            Err(ShapeError::BadProfile { detail }) => detail,
            Err(error) => return Err(error),
        };
        return unsupported(format!(
            "loft section {} uses arc_through entries but is not a single full circle \
             ({reason}); a curved loft section that is not a circle would need a \
             B-spline surface, which this kernel does not build. Use plain corners \
             for a polygon loft, or make every section a full circle.",
            index + 1
        ));
    }
    if any_plain || circles.len() != sections.len() {
        return unsupported(
            "a loft between circle sections and polygon sections (for example circle to \
             square) is built by OCCT as B-spline faces, which this kernel does not build; \
             use a circle-to-circle loft or a polygon-to-polygon loft",
        );
    }
    let first = circles[0].1;
    let scale = circles.iter().fold(1.0_f64, |scale, (_, c)| {
        scale.max(c.radius).max(c.center.norm())
    });
    let tol = 1e-9 * scale;
    let axis = first.normal;
    for (index, circle) in &circles {
        let along = circle.normal.dot(axis);
        if along < -1.0 + 1e-9 {
            return bad(format!(
                "loft section {} is wound the wrong way: its circle normal points against the \
                 first section's normal; list the corners of every section in the same \
                 direction",
                index + 1
            ));
        }
        if along < 1.0 - 1e-7 {
            return unsupported(format!(
                "loft section {} is tilted {:.3} degrees from section 1; a loft between \
                 tilted circles is a B-spline surface, which this kernel does not build. Keep \
                 every circle section parallel.",
                index + 1,
                along.clamp(-1.0, 1.0).acos().to_degrees()
            ));
        }
    }
    for (index, circle) in circles.iter().enumerate().skip(1) {
        let offset = circle.1.center - first.center;
        let sideways = (offset - axis * offset.dot(axis)).norm();
        if sideways > 1e-7 * scale {
            return unsupported(format!(
                "loft section {} is shifted {:.6} mm off the axis of section 1; a loft \
                 between off-axis circles is a B-spline surface, which this kernel does not \
                 build. Keep every circle centred on one axis.",
                index + 1,
                sideways
            ));
        }
        let height = offset.dot(axis);
        if height <= tol {
            return bad(format!(
                "loft section {} is not strictly ahead of section 1 along the loft axis (it is \
                 {:.6} mm along it); sections must advance along the axis without touching or \
                 crossing",
                index + 1,
                height
            ));
        }
    }
    for index in 1..circles.len() {
        let previous = (circles[index - 1].1.center - first.center).dot(axis);
        let current = (circles[index].1.center - first.center).dot(axis);
        if current <= previous + tol {
            return bad(format!(
                "loft section {} is not strictly ahead of section {} along the loft axis; \
                 order the sections along the axis",
                index + 1,
                index
            ));
        }
    }

    // All circle edges share one radial phase (`shared_x`) so that the bands'
    // seam lines join at the same vertex and the circle edges can be shared.
    let shared_x = Frame::new(first.center, axis)?.x();
    let mut builder = ShapeBuilder::new();
    let mut verts: Vec<VertexId> = Vec::with_capacity(circles.len());
    let mut edges: Vec<EdgeId> = Vec::with_capacity(circles.len());
    for (_, circle) in &circles {
        let frame = Frame::with_x(circle.center, axis, shared_x)?;
        let curve = Circle::new(frame, circle.radius)?;
        let point = curve.point(0.0)?;
        let vertex = builder.vertex_at(point);
        let edge = builder.add_edge(EdgeCurve::Circle(curve), 0.0, TAU, vertex, vertex);
        verts.push(vertex);
        edges.push(edge);
    }

    let mut faces = Vec::with_capacity(circles.len() + 1);
    for i in 0..circles.len() - 1 {
        let low = circles[i].1;
        let high = circles[i + 1].1;
        let height = (high.center - low.center).dot(axis);
        let frame = Frame::with_x(low.center, axis, shared_x)?;
        let slant = (height * height + (high.radius - low.radius).powi(2)).sqrt();
        let is_cylinder = (high.radius - low.radius).abs() <= 1e-12 * scale;
        let surface = if is_cylinder {
            FaceSurface::Cylinder(Cylinder::new(frame, low.radius)?)
        } else {
            let half_angle = ((high.radius - low.radius) / height).atan();
            FaceSurface::Cone(Cone::new(frame, low.radius, half_angle)?)
        };
        let domain = FaceDomain::Rectangle {
            u0: 0.0,
            u1: TAU,
            v0: 0.0,
            v1: if is_cylinder { height } else { slant },
        };
        let seam = builder.line_between(verts[i], verts[i + 1])?;
        let forward_seam = builder.shape().edge(seam).start == verts[i];
        let seam_forward = OrientedEdge {
            edge: seam,
            forward: forward_seam,
        };
        let seam_back = OrientedEdge {
            edge: seam,
            forward: !forward_seam,
        };
        let wire = vec![
            OrientedEdge {
                edge: edges[i],
                forward: true,
            },
            seam_forward,
            OrientedEdge {
                edge: edges[i + 1],
                forward: false,
            },
            seam_back,
        ];
        faces.push(builder.add_face(
            surface,
            domain,
            true,
            vec![Wire {
                outer: true,
                kind: WireKind::Edges(wire),
            }],
        ));
    }
    let base_cap = Frame::with_x(first.center, -axis, shared_x)?;
    faces.push(builder.add_face(
        FaceSurface::Plane(Plane::new(base_cap)),
        FaceDomain::Disk {
            radius: first.radius,
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(vec![OrientedEdge {
                edge: edges[0],
                forward: false,
            }]),
        }],
    ));
    let top_circle = circles[circles.len() - 1].1;
    let top_cap = Frame::with_x(top_circle.center, axis, shared_x)?;
    faces.push(builder.add_face(
        FaceSurface::Plane(Plane::new(top_cap)),
        FaceDomain::Disk {
            radius: top_circle.radius,
        },
        true,
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(vec![OrientedEdge {
                edge: edges[circles.len() - 1],
                forward: true,
            }]),
        }],
    ));
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

// ---------------------------------------------------------------------------
// Round sweeps: a circular profile along straight, mitred polyline or tangent
// circular-arc paths.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Arc3 {
    a: Vec3,
    b: Vec3,
    center: Vec3,
    normal: Vec3,
    x: Vec3,
    y: Vec3,
    radius: f64,
    sweep: f64,
}

impl Arc3 {
    fn x_end(&self) -> Vec3 {
        self.x * self.sweep.cos() + self.y * self.sweep.sin()
    }

    fn y_end(&self) -> Vec3 {
        self.normal.cross(self.x_end())
    }
}

/// The circular arc from `a` to `b` through `m`, swept positively about
/// `normal = normalize((m - a) x (b - a))` from `x` (toward `a`) by `sweep`.
fn arc3(a: Vec3, m: Vec3, b: Vec3) -> Result<Arc3, ShapeError> {
    let am = m - a;
    let ab = b - a;
    let scale = 1.0 + a.norm().max(m.norm()).max(b.norm());
    let tol = 1e-12 * scale;
    if am.norm() <= tol || (m - b).norm() <= tol {
        return bad(
            "a path arc_through point lies on one of the segment's ends; give a point \
             strictly between the two corners on the arc"
                .to_string(),
        );
    }
    if ab.norm() <= tol {
        return bad(
            "a path arc starts and ends at the same corner; a full circle path is not a \
             sweep this kernel builds"
                .to_string(),
        );
    }
    let cross = am.cross(ab);
    let cross_len = cross.norm();
    if cross_len <= 1e-9 * am.norm() * ab.norm() {
        // Try the other ordering before declaring the points collinear.
        let cross2 = (m - b).cross(a - b);
        if cross2.norm() <= 1e-9 * (m - b).norm() * (a - b).norm() {
            return bad(
                "a path arc_through point lies on the straight line between the path \
                 corners, so it makes no arc; leave it out for a straight run or move it \
                 off the line"
                    .to_string(),
            );
        }
    }
    let cross = if cross_len > 1e-9 * am.norm() * ab.norm() {
        cross
    } else {
        (m - b).cross(a - b)
    };
    let normal = cross.normalized().ok_or_else(|| ShapeError::BadProfile {
        detail: "the path's arc points lie on one line, so the arc has no plane".to_string(),
    })?;
    let e1 = am * (1.0 / am.norm());
    let e2 = normal.cross(e1);
    let mm = am.norm();
    let bx = ab.dot(e1);
    let by = ab.dot(e2);
    if by.abs() <= 1e-12 * ab.norm() {
        return bad(
            "a path arc_through point lies on the straight line between the path corners, \
             so it makes no arc"
                .to_string(),
        );
    }
    let u = 0.5 * mm;
    let v = (0.5 * (bx * bx + by * by) - u * bx) / by;
    let center = a + e1 * u + e2 * v;
    let radius = u.hypot(v);
    if !(radius.is_finite() && radius > tol) {
        return bad("a path arc has zero or non-finite radius".to_string());
    }
    let x = (a - center) * (1.0 / radius);
    let angle = |p: Vec3, x: Vec3, y: Vec3| -> f64 {
        let d = p - center;
        d.dot(y).atan2(d.dot(x)).rem_euclid(TAU)
    };
    let mut normal = normal;
    let mut y = normal.cross(x);
    let mut sweep = angle(b, x, y);
    let to_mid = angle(m, x, y);
    if sweep <= 1e-12 || to_mid >= sweep {
        // Reverse the normal so that the arc through `m` runs positively.
        normal = -normal;
        y = normal.cross(x);
        sweep = angle(b, x, y);
        let to_mid = angle(m, x, y);
        if sweep <= 1e-12 || to_mid >= sweep || to_mid <= 1e-12 {
            return bad(
                "a path arc_through point does not lie strictly between the two corners on \
                 the arc"
                    .to_string(),
            );
        }
    }
    if sweep >= TAU - 1e-9 {
        return unsupported(
            "a sweep path arc that closes on itself (a full circle) has no start and end \
             caps; use an arc smaller than a full turn"
                .to_string(),
        );
    }
    Ok(Arc3 {
        a,
        b,
        center,
        normal,
        x,
        y,
        radius,
        sweep,
    })
}

enum ChainSeg {
    Line {
        a: Vec3,
        b: Vec3,
        dir: Vec3,
        length: f64,
    },
    Arc(Arc3),
}

impl ChainSeg {
    fn start_point(&self) -> Vec3 {
        match self {
            ChainSeg::Line { a, .. } => *a,
            ChainSeg::Arc(arc) => arc.a,
        }
    }

    fn end_point(&self) -> Vec3 {
        match self {
            ChainSeg::Line { b, .. } => *b,
            ChainSeg::Arc(arc) => arc.b,
        }
    }

    fn start_tangent(&self) -> Vec3 {
        match self {
            ChainSeg::Line { dir, .. } => *dir,
            ChainSeg::Arc(arc) => arc.y,
        }
    }

    fn end_tangent(&self) -> Vec3 {
        match self {
            ChainSeg::Line { dir, .. } => *dir,
            ChainSeg::Arc(arc) => arc.y_end(),
        }
    }
}

fn raw_segments(corners: &[Vec3], through: &[Option<Vec3>]) -> Result<Vec<ChainSeg>, ShapeError> {
    if corners.len() < 2 {
        return bad(format!(
            "the sweep path has {} corner(s); it needs at least 2 (a start and an end)",
            corners.len()
        ));
    }
    if through.len() != corners.len() - 1 {
        return bad(format!(
            "internal path data mismatch: {} corners with {} arc slots",
            corners.len(),
            through.len()
        ));
    }
    for point in corners {
        if !point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    let mut scale = 1.0_f64;
    for point in corners {
        scale = scale.max(point.norm());
    }
    let tol = 1e-12 * scale;
    let mut segments: Vec<ChainSeg> = Vec::with_capacity(corners.len() - 1);
    for i in 0..corners.len() - 1 {
        let a = corners[i];
        let b = corners[i + 1];
        match through[i] {
            Some(m) => {
                if !m.is_finite() {
                    return Err(ShapeError::NotFinite);
                }
                segments.push(ChainSeg::Arc(arc3(a, m, b)?));
            }
            None => {
                let delta = b - a;
                let length = delta.norm();
                if !length.is_finite() || length <= tol {
                    return bad(format!(
                        "path points {} and {} are the same point (segment {} has no \
                         length); give distinct points along the path",
                        i + 1,
                        i + 2,
                        i + 1
                    ));
                }
                let dir = delta * (1.0 / length);
                if let Some(ChainSeg::Line {
                    b: previous_end,
                    dir: previous_dir,
                    length: previous_length,
                    ..
                }) = segments.last_mut()
                {
                    if previous_dir.dot(dir) > 1.0 - 1e-12 {
                        *previous_end = b;
                        *previous_length += length;
                        continue;
                    }
                }
                segments.push(ChainSeg::Line { a, b, dir, length });
            }
        }
    }
    Ok(segments)
}

/// Refit an arc to be exactly tangent to a neighbour at one of its ends,
/// keeping both path corners fixed.
///
/// A rounded `arc_through` point (written to a few decimal places) fits a
/// circle whose tangent at the corner differs from the adjoining line by a
/// tiny angle. The ring of faces then has two slightly different circles at
/// the join, and their start vertices do not coincide. The circle tangent to
/// the neighbour at `p` and through the other corner `q` has its centre on
/// the normal to the neighbour through `p`; the chord gives its radius.
fn refit_tangent_arc(arc: &Arc3, at_start: bool, dir: Vec3) -> Option<Arc3> {
    let (p, q) = if at_start {
        (arc.a, arc.b)
    } else {
        (arc.b, arc.a)
    };
    let n = arc.normal;
    let tangent = dir - n * n.dot(dir);
    let length = tangent.norm();
    if !length.is_finite() || length <= 1e-12 {
        return None;
    }
    let tangent = tangent * (1.0 / length);
    let normal_in_plane = n.cross(tangent);
    let chord = q - p;
    let denom = 2.0 * normal_in_plane.dot(chord);
    if !denom.is_finite() || denom <= 1e-15 * chord.norm() {
        return None;
    }
    let radius = chord.dot(chord) / denom;
    let center = p + normal_in_plane * radius;
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    let x = (arc.a - center) * (1.0 / radius);
    let y = n.cross(x);
    let to_b = arc.b - center;
    let sweep = to_b.dot(y).atan2(to_b.dot(x)).rem_euclid(TAU);
    if !sweep.is_finite() || sweep <= 1e-12 || sweep >= TAU - 1e-9 {
        return None;
    }
    Some(Arc3 {
        a: arc.a,
        b: arc.b,
        center,
        normal: n,
        x,
        y,
        radius,
        sweep,
    })
}

/// Snap arcs to exact tangency at every join whose tangents already agree
/// within the modelling tolerance (`1 - 1e-7` on the dot product). Joins that
/// differ more than that are left alone and refused by name afterwards.
fn snap_tangent_joins(segments: &mut [ChainSeg], closed: bool) {
    let count = segments.len();
    if count == 0 {
        return;
    }
    let join_count = if closed { count } else { count - 1 };
    let mut start_dir: Vec<Option<(Vec3, bool)>> = vec![None; count];
    let mut end_dir: Vec<Option<(Vec3, bool)>> = vec![None; count];
    for index in 0..join_count {
        let next = (index + 1) % count;
        let incoming = segments[index].end_tangent();
        let outgoing = segments[next].start_tangent();
        if incoming.dot(outgoing) < 1.0 - 1e-7 {
            continue;
        }
        let incoming_line = matches!(segments[index], ChainSeg::Line { .. });
        let outgoing_line = matches!(segments[next], ChainSeg::Line { .. });
        if matches!(segments[next], ChainSeg::Arc(_)) {
            start_dir[next] = Some((incoming, incoming_line));
        }
        if matches!(segments[index], ChainSeg::Arc(_)) {
            end_dir[index] = Some((outgoing, outgoing_line));
        }
    }
    for index in 0..count {
        let ChainSeg::Arc(arc) = &segments[index] else {
            continue;
        };
        let choice = match (start_dir[index], end_dir[index]) {
            (Some((dir, true)), _) => Some((true, dir)),
            (_, Some((dir, true))) => Some((false, dir)),
            (Some((dir, _)), None) => Some((true, dir)),
            (None, Some((dir, _))) => Some((false, dir)),
            (Some((dir, _)), Some(_)) => Some((true, dir)),
            (None, None) => None,
        };
        let Some((at_start, dir)) = choice else {
            continue;
        };
        if let Some(snapped) = refit_tangent_arc(arc, at_start, dir) {
            segments[index] = ChainSeg::Arc(snapped);
        }
    }
}

/// Split a closed sweep path (its repeated closing corner already removed)
/// into one cyclic run per corner. `through` has one slot per corner, each
/// leaving that corner toward the next; the last slot closes back to corner 0.
fn raw_segments_cyclic(
    corners: &[Vec3],
    through: &[Option<Vec3>],
) -> Result<Vec<ChainSeg>, ShapeError> {
    let count = corners.len();
    if count < 2 {
        return bad(format!(
            "the closed sweep path has {count} corner(s); a closed path needs at least 3"
        ));
    }
    if through.len() != count {
        return bad(format!(
            "internal path data mismatch: {count} closed corners with {} arc slots",
            through.len()
        ));
    }
    for point in corners {
        if !point.is_finite() {
            return Err(ShapeError::NotFinite);
        }
    }
    let mut scale = 1.0_f64;
    for point in corners {
        scale = scale.max(point.norm());
    }
    let tol = 1e-12 * scale;
    let mut segments: Vec<ChainSeg> = Vec::with_capacity(count);
    for i in 0..count {
        let a = corners[i];
        let b = corners[(i + 1) % count];
        match through[i] {
            Some(m) => {
                if !m.is_finite() {
                    return Err(ShapeError::NotFinite);
                }
                segments.push(ChainSeg::Arc(arc3(a, m, b)?));
            }
            None => {
                let delta = b - a;
                let length = delta.norm();
                if !length.is_finite() || length <= tol {
                    return bad(format!(
                        "closed path points {} and {} are the same point (segment {} has no \
                         length); give distinct points along the path",
                        i + 1,
                        (i + 1) % count + 1,
                        i + 1
                    ));
                }
                let dir = delta * (1.0 / length);
                if let Some(ChainSeg::Line {
                    b: previous_end,
                    dir: previous_dir,
                    length: previous_length,
                    ..
                }) = segments.last_mut()
                {
                    if previous_dir.dot(dir) > 1.0 - 1e-12 {
                        *previous_end = b;
                        *previous_length += length;
                        continue;
                    }
                }
                segments.push(ChainSeg::Line { a, b, dir, length });
            }
        }
    }
    if segments.len() < 2 {
        return bad(
            "the closed sweep path collapses to a single run; give at least three distinct \
             corners"
                .to_string(),
        );
    }
    Ok(segments)
}

/// Whether the path corners close on themselves (the last corner repeats the
/// first within tolerance).
fn path_closes(corners: &[Vec3]) -> bool {
    if corners.len() < 3 {
        return false;
    }
    let first = corners[0];
    let last = corners[corners.len() - 1];
    let scale = 1.0 + first.norm().max(last.norm());
    first.distance(last) <= 1e-9 * scale
}

/// The common circle of a closed path made only of circular arcs that sweep
/// one full turn, if there is one.
fn full_circle_path(segments: &[ChainSeg], scale: f64) -> Option<(Vec3, Vec3, f64)> {
    let mut first: Option<&Arc3> = None;
    let mut total = 0.0;
    let tol = 1e-7 * scale;
    for segment in segments {
        let ChainSeg::Arc(arc) = segment else {
            return None;
        };
        total += arc.sweep;
        match first {
            None => first = Some(arc),
            Some(base) => {
                if arc.center.distance(base.center) > tol
                    || (arc.radius - base.radius).abs() > tol
                    || arc.normal.dot(base.normal) < 1.0 - 1e-7
                {
                    return None;
                }
            }
        }
    }
    let base = first?;
    if (total - TAU).abs() > 1e-6 {
        return None;
    }
    Some((base.center, base.normal, base.radius))
}

fn read_round_profile(
    corners: &[Vec3],
    through: &[Option<Vec3>],
    what: &str,
) -> Result<CircleProfile, ShapeError> {
    if !through.iter().any(Option::is_some) {
        return unsupported(format!(
            "the {what} is a plain polygon, not a circle; a curved sweep needs a full \
             circular profile written with arc_through entries, for example \
             [[-r, 0, 0], {{\"arc_through\": [0, -r, 0]}}, [r, 0, 0], \
             {{\"arc_through\": [0, r, 0]}}]"
        ));
    }
    let reason = match circle_profile(corners, through) {
        Ok(Ok(circle)) => return Ok(circle),
        Ok(Err(reason)) => reason,
        Err(ShapeError::BadProfile { detail }) => detail,
        Err(error) => return Err(error),
    };
    unsupported(format!(
        "the {what} uses arc_through entries but is not a single full circle ({reason}); \
         a curved sweep profile must be a full circle, for example \
         [[-r, 0, 0], {{\"arc_through\": [0, -r, 0]}}, [r, 0, 0], \
         {{\"arc_through\": [0, r, 0]}}]"
    ))
}

#[derive(Debug, Clone, Copy)]
enum Cut {
    Flat(f64),
    Mitre { point: Vec3, normal: Vec3 },
}

impl Cut {
    /// Chart height `v(u) = c0 + c1 cos u + c2 sin u` on a cylinder frame.
    fn coeffs(
        &self,
        origin: Vec3,
        z: Vec3,
        x: Vec3,
        y: Vec3,
        radius: f64,
    ) -> Result<(f64, f64, f64), ShapeError> {
        match *self {
            Cut::Flat(value) => Ok((value, 0.0, 0.0)),
            Cut::Mitre { point, normal } => {
                let denom = z.dot(normal);
                if denom.abs() <= 1e-9 {
                    return bad(
                        "a mitre plane is parallel to the cylinder axis, so the cut has no \
                         finite ellipse"
                            .to_string(),
                    );
                }
                let c0 = (point - origin).dot(normal) / denom;
                let c1 = -radius * x.dot(normal) / denom;
                let c2 = -radius * y.dot(normal) / denom;
                Ok((c0, c1, c2))
            }
        }
    }
}

fn eval_cut(coeffs: (f64, f64, f64), u: f64) -> f64 {
    coeffs.0 + coeffs.1 * u.cos() + coeffs.2 * u.sin()
}

fn cylinder_loop(bottom: (f64, f64, f64), top: (f64, f64, f64)) -> Vec<(f64, f64)> {
    const SAMPLES: usize = 128;
    let mut points = Vec::with_capacity(2 * SAMPLES + 4);
    for k in 0..SAMPLES {
        let u = TAU * k as f64 / SAMPLES as f64;
        points.push((u, eval_cut(bottom, u)));
    }
    points.push((TAU, eval_cut(bottom, 0.0)));
    points.push((TAU, eval_cut(top, 0.0)));
    for k in (1..SAMPLES).rev() {
        let u = TAU * k as f64 / SAMPLES as f64;
        points.push((u, eval_cut(top, u)));
    }
    points.push((0.0, eval_cut(top, 0.0)));
    points
}

fn reverse_wire(wire: &Wire) -> Wire {
    match &wire.kind {
        WireKind::Edges(edges) => Wire {
            outer: wire.outer,
            kind: WireKind::Edges(
                edges
                    .iter()
                    .rev()
                    .map(|edge| OrientedEdge {
                        edge: edge.edge,
                        forward: !edge.forward,
                    })
                    .collect(),
            ),
        },
        WireKind::Vertex(vertex) => Wire {
            outer: wire.outer,
            kind: WireKind::Vertex(*vertex),
        },
    }
}

struct RadiusShell {
    faces: Vec<usize>,
    start_edge: EdgeId,
    end_edge: EdgeId,
    start_center: Vec3,
    end_center: Vec3,
    start_tangent: Vec3,
    end_tangent: Vec3,
    radius: f64,
}

/// Build the lateral faces of a straight or mitred round sweep at one radius.
fn build_straight_shell(
    builder: &mut ShapeBuilder,
    segments: &[ChainSeg],
    center_offset: Vec3,
    radius: f64,
    inner: bool,
) -> Result<RadiusShell, ShapeError> {
    let count = segments.len();
    let mut dirs = Vec::with_capacity(count);
    let mut lengths = Vec::with_capacity(count);
    let mut corners = Vec::with_capacity(count + 1);
    for (index, segment) in segments.iter().enumerate() {
        let ChainSeg::Line { a, b, dir, length } = segment else {
            return bad("internal error: a curved segment reached the straight sweep".to_string());
        };
        if index == 0 {
            corners.push(*a + center_offset);
        }
        corners.push(*b + center_offset);
        dirs.push(*dir);
        lengths.push(*length);
    }
    let scale = corners
        .iter()
        .fold(1.0_f64, |scale, point| scale.max(point.norm()))
        .max(radius);
    let tol = 1e-9 * scale;

    let mut origins = vec![Vec3::ZERO; count];
    let mut xs = vec![Vec3::ZERO; count];
    let mut ys = vec![Vec3::ZERO; count];
    origins[0] = corners[0];
    xs[0] = Frame::new(origins[0], dirs[0])?.x();
    ys[0] = dirs[0].cross(xs[0]);

    // Turn i is between segment i-1 and segment i, centred on corners[i].
    let mut turn_normals = vec![Vec3::ZERO; count];
    let mut turn_points = vec![Vec3::ZERO; count];
    for i in 1..count {
        let raw = dirs[i - 1] + dirs[i];
        let raw_len = raw.norm();
        if raw_len <= 1e-9 {
            return bad(format!(
                "the path doubles back at corner {} (the two runs reverse direction); a \
                 sweep cannot pass through a 180-degree fold",
                i + 1
            ));
        }
        let normal = raw * (1.0 / raw_len);
        let point = corners[i];
        let denom = dirs[i - 1].dot(normal);
        if denom.abs() <= 1e-9 {
            return bad(format!(
                "the turn at path corner {} is too sharp to have a mitre plane; give the \
                 path a clear change of direction there",
                i + 1
            ));
        }
        let c0 = (point - origins[i - 1]).dot(normal) / denom;
        let c1 = -radius * xs[i - 1].dot(normal) / denom;
        let v0 = c0 + c1;
        let seam_point = origins[i - 1] + xs[i - 1] * radius + dirs[i - 1] * v0;
        let w = seam_point - point;
        let w_perp = w - dirs[i] * w.dot(dirs[i]);
        let radial = w_perp.norm();
        if !radial.is_finite() || radial <= 1e-9 || (radial - radius).abs() > 1e-6 * (1.0 + radius)
        {
            return bad(format!(
                "the mitre cut at path corner {} does not meet the next run on a circle of \
                 the profile radius (it lands {:.6} mm from the run's axis instead of {:.6})",
                i + 1,
                radial,
                radius
            ));
        }
        let x = w_perp * (1.0 / radial);
        origins[i] = seam_point - x * radius;
        xs[i] = x;
        ys[i] = dirs[i].cross(x);
        turn_normals[i] = normal;
        turn_points[i] = point;
    }

    let start_frame = Frame::with_x(origins[0], dirs[0], xs[0])?;
    let start_edge = builder.circle_edge(start_frame, radius)?;
    let start_vertex = builder.shape().edge(start_edge).start;
    let last = count - 1;
    let top_flat = (corners[count] - origins[last]).dot(dirs[last]);
    let end_frame = Frame::with_x(corners[count], dirs[last], xs[last])?;
    let end_edge = builder.circle_edge(end_frame, radius)?;
    let end_vertex = builder.shape().edge(end_edge).start;

    // Shared mitre ellipses at each turn.
    let mut turn_vertices: Vec<Option<VertexId>> = vec![None; count];
    let mut turn_edges: Vec<Option<(EdgeId, bool)>> = vec![None; count];
    for i in 1..count {
        let normal = turn_normals[i];
        let point = turn_points[i];
        let incoming = dirs[i - 1];
        let denom = incoming.dot(normal);
        let c0 = (point - origins[i - 1]).dot(normal) / denom;
        let c1 = -radius * xs[i - 1].dot(normal) / denom;
        let v0 = c0 + c1;
        let seam_point = origins[i - 1] + xs[i - 1] * radius + incoming * v0;
        let vertex = builder.vertex_at(seam_point);
        let major_raw = incoming - normal * incoming.dot(normal);
        let major_dir = major_raw
            .normalized()
            .ok_or_else(|| ShapeError::BadProfile {
                detail: "the mitre ellipse has no major axis".to_string(),
            })?;
        let major = radius / denom;
        let minor = radius;
        let ellipse_frame = Frame::with_x(point, normal, major_dir)?;
        let ellipse = Ellipse::new(ellipse_frame, major, minor)?;
        let offset = seam_point - point;
        let cos_angle = offset.dot(ellipse_frame.x()) / major;
        let sin_angle = offset.dot(ellipse_frame.y()) / minor;
        if (cos_angle * cos_angle + sin_angle * sin_angle - 1.0).abs() > 1e-6 {
            return bad(format!(
                "the mitre cut at path corner {i} did not produce a closed ellipse on the \
                 cylinder; the turn is degenerate"
            ));
        }
        let t0 = sin_angle.atan2(cos_angle);
        let forward_out = ellipse.d1(t0)?.1.dot(ys[i]) > 0.0;
        let edge = builder.add_edge(EdgeCurve::Ellipse(ellipse), t0, t0 + TAU, vertex, vertex);
        turn_vertices[i] = Some(vertex);
        turn_edges[i] = Some((edge, forward_out));
    }

    let mut faces = Vec::with_capacity(count);
    for i in 0..count {
        let origin = origins[i];
        let z = dirs[i];
        let x = xs[i];
        let y = ys[i];
        let bottom_cut = if i == 0 {
            Cut::Flat(0.0)
        } else {
            Cut::Mitre {
                point: turn_points[i],
                normal: turn_normals[i],
            }
        };
        let top_cut = if i == last {
            Cut::Flat(top_flat)
        } else {
            Cut::Mitre {
                point: turn_points[i + 1],
                normal: turn_normals[i + 1],
            }
        };
        let bottom = bottom_cut.coeffs(origin, z, x, y, radius)?;
        let top = top_cut.coeffs(origin, z, x, y, radius)?;
        let gap_min = (top.0 - bottom.0) - (top.1 - bottom.1).hypot(top.2 - bottom.2);
        if gap_min <= tol {
            return bad(format!(
                "the mitre cut at a corner of segment {} reaches through the segment (the \
                 smallest gap between its two cuts is {:.6} mm); the path turns too sharply \
                 for the circle radius or the segment is too short. Lengthen the run or \
                 reduce the radius.",
                i + 1,
                gap_min
            ));
        }
        let (bottom_edge, bottom_flag, bottom_vertex) = if i == 0 {
            (start_edge, true, start_vertex)
        } else {
            let (edge, forward_out) = turn_edges[i].ok_or_else(|| ShapeError::BadProfile {
                detail: "a mitre edge was not built".to_string(),
            })?;
            let vertex = turn_vertices[i].ok_or_else(|| ShapeError::BadProfile {
                detail: "a mitre vertex was not built".to_string(),
            })?;
            (edge, forward_out, vertex)
        };
        let (top_edge, top_flag, top_vertex) = if i == last {
            (end_edge, false, end_vertex)
        } else {
            let (edge, forward_out) = turn_edges[i + 1].ok_or_else(|| ShapeError::BadProfile {
                detail: "a mitre edge was not built".to_string(),
            })?;
            let vertex = turn_vertices[i + 1].ok_or_else(|| ShapeError::BadProfile {
                detail: "a mitre vertex was not built".to_string(),
            })?;
            (edge, !forward_out, vertex)
        };
        let seam_forward = builder.line_walk(bottom_vertex, top_vertex)?;
        let seam_back = OrientedEdge {
            edge: seam_forward.edge,
            forward: !seam_forward.forward,
        };
        let wire = Wire {
            outer: true,
            kind: WireKind::Edges(vec![
                OrientedEdge {
                    edge: bottom_edge,
                    forward: bottom_flag,
                },
                seam_forward,
                OrientedEdge {
                    edge: top_edge,
                    forward: top_flag,
                },
                seam_back,
            ]),
        };
        let frame = Frame::with_x(origin, z, x)?;
        let surface = FaceSurface::Cylinder(Cylinder::new(frame, radius)?);
        let both_flat = matches!(bottom_cut, Cut::Flat(_)) && matches!(top_cut, Cut::Flat(_));
        let domain = if both_flat {
            FaceDomain::Rectangle {
                u0: 0.0,
                u1: TAU,
                v0: bottom.0,
                v1: top.0,
            }
        } else {
            FaceDomain::Trimmed {
                loops: vec![cylinder_loop(bottom, top)],
            }
        };
        let (same_sense, wires) = if inner {
            (false, vec![reverse_wire(&wire)])
        } else {
            (true, vec![wire])
        };
        faces.push(builder.add_face(surface, domain, same_sense, wires));
    }

    Ok(RadiusShell {
        faces,
        start_edge,
        end_edge,
        start_center: corners[0],
        end_center: corners[count],
        start_tangent: dirs[0],
        end_tangent: dirs[last],
        radius,
    })
}

/// Build the lateral faces of a tangent chain of straight runs and circular
/// arcs at one radius. Every join between runs is tangent. At a join the
/// cross-section circle is shared; each arc face is parameterised from the
/// physical seam angle so that consecutive arcs with opposite curvature
/// (an S-bend) still meet on one join vertex, and a closed tangent loop is
/// built without caps when `closed` is true.
fn build_arc_shell(
    builder: &mut ShapeBuilder,
    segments: &[ChainSeg],
    radius: f64,
    inner: bool,
    closed: bool,
) -> Result<RadiusShell, ShapeError> {
    let count = segments.len();
    let line_basis = |a: Vec3, dir: Vec3| -> Result<(Vec3, Vec3), ShapeError> {
        let e1 = Frame::new(a, dir)?.x();
        let e2 = e1.cross(dir);
        Ok((e1, e2))
    };
    let mut start_basis: Vec<(Vec3, Vec3)> = Vec::with_capacity(count);
    let mut end_basis: Vec<(Vec3, Vec3)> = Vec::with_capacity(count);
    for segment in segments {
        match segment {
            ChainSeg::Line { a, dir, .. } => {
                let basis = line_basis(*a, *dir)?;
                start_basis.push(basis);
                end_basis.push(basis);
            }
            ChainSeg::Arc(arc) => {
                start_basis.push((arc.x, arc.normal));
                end_basis.push((arc.x_end(), arc.normal));
            }
        }
    }
    let radial =
        |basis: (Vec3, Vec3), phase: f64| -> Vec3 { basis.0 * phase.cos() + basis.1 * phase.sin() };
    let turn_angle = |incoming: (Vec3, Vec3), outgoing: (Vec3, Vec3)| -> f64 {
        outgoing.0.dot(incoming.1).atan2(outgoing.0.dot(incoming.0))
    };
    let mut phases = vec![0.0; count];
    for index in 0..count.saturating_sub(1) {
        let delta = turn_angle(end_basis[index], start_basis[index + 1]);
        phases[index + 1] = phases[index] - delta;
    }
    if closed {
        let delta = turn_angle(end_basis[count - 1], start_basis[0]);
        let expected = phases[count - 1] - delta;
        let mut mismatch = (expected - phases[0]).rem_euclid(TAU);
        if mismatch > std::f64::consts::PI {
            mismatch = TAU - mismatch;
        }
        if mismatch > 1e-6 {
            return unsupported(format!(
                "the closed tangent sweep path returns to its start with the section seam \
                 rotated by {:.6} radians (the closed loop twists in space); a closed \
                 tangent loop whose cross-section does not close on itself is not built",
                mismatch
            ));
        }
    }

    let make_circle_edge = |builder: &mut ShapeBuilder,
                            center: Vec3,
                            tangent: Vec3,
                            direction: Vec3|
     -> Result<EdgeId, ShapeError> {
        let frame = Frame::with_x(center, -tangent, direction)?;
        builder.circle_edge(frame, radius)
    };
    let start_edge = if closed {
        None
    } else {
        let radial_start = radial(start_basis[0], phases[0]);
        Some(make_circle_edge(
            builder,
            segments[0].start_point(),
            segments[0].start_tangent(),
            radial_start,
        )?)
    };
    let last = count - 1;
    let end_edge = if closed {
        None
    } else {
        let radial_end = radial(end_basis[last], phases[last]);
        Some(make_circle_edge(
            builder,
            segments[last].end_point(),
            segments[last].end_tangent(),
            radial_end,
        )?)
    };
    let join_count = if closed { count } else { count - 1 };
    let mut joins: Vec<EdgeId> = Vec::with_capacity(join_count);
    for index in 0..join_count {
        let radial_end = radial(end_basis[index], phases[index]);
        joins.push(make_circle_edge(
            builder,
            segments[index].end_point(),
            segments[index].end_tangent(),
            radial_end,
        )?);
    }
    let edge_tangent = |builder: &ShapeBuilder, edge: EdgeId| -> Result<Vec3, ShapeError> {
        let e = builder.shape().edge(edge);
        Ok(e.curve.d1(e.first)?.1)
    };

    let mut faces = Vec::with_capacity(count);
    for (index, segment) in segments.iter().enumerate() {
        let start_edge_id = if closed {
            joins[(index + count - 1) % count]
        } else if index == 0 {
            start_edge.ok_or_else(|| ShapeError::BadProfile {
                detail: "internal error: missing start cap edge".to_string(),
            })?
        } else {
            joins[index - 1]
        };
        let end_edge_id = if closed {
            joins[index]
        } else if index == count - 1 {
            end_edge.ok_or_else(|| ShapeError::BadProfile {
                detail: "internal error: missing end cap edge".to_string(),
            })?
        } else {
            joins[index]
        };
        let radial_start = radial(start_basis[index], phases[index]);
        let radial_end = radial(end_basis[index], phases[index]);
        match segment {
            ChainSeg::Line { a, dir, length, .. } => {
                let frame = Frame::with_x(*a, *dir, radial_start)?;
                let x = frame.x();
                let y = dir.cross(x);
                let start_tan = edge_tangent(builder, start_edge_id)?;
                let end_tan = edge_tangent(builder, end_edge_id)?;
                let bottom_flag = (y * radius).dot(start_tan) > 0.0;
                let top_flag = (y * (-radius)).dot(end_tan) > 0.0;
                let bottom_vertex = builder.shape().edge(start_edge_id).start;
                let top_vertex = builder.shape().edge(end_edge_id).start;
                let seam_forward = builder.line_walk(bottom_vertex, top_vertex)?;
                let seam_back = OrientedEdge {
                    edge: seam_forward.edge,
                    forward: !seam_forward.forward,
                };
                let wire = Wire {
                    outer: true,
                    kind: WireKind::Edges(vec![
                        OrientedEdge {
                            edge: start_edge_id,
                            forward: bottom_flag,
                        },
                        seam_forward,
                        OrientedEdge {
                            edge: end_edge_id,
                            forward: top_flag,
                        },
                        seam_back,
                    ]),
                };
                let surface =
                    FaceSurface::Cylinder(Cylinder::new(Frame::with_x(*a, *dir, x)?, radius)?);
                let domain = FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: TAU,
                    v0: 0.0,
                    v1: *length,
                };
                let (same_sense, wires) = if inner {
                    (false, vec![reverse_wire(&wire)])
                } else {
                    (true, vec![wire])
                };
                faces.push(builder.add_face(surface, domain, same_sense, wires));
            }
            ChainSeg::Arc(arc) => {
                let phase = phases[index];
                let start_point = arc.a + radial_start * radius;
                let end_point = arc.b + radial_end * radius;
                let v_start = builder.vertex_at(start_point);
                let v_end = builder.vertex_at(end_point);
                let radius_s = arc.radius + radius * phase.cos();
                if !radius_s.is_finite() || radius_s <= 1e-9 * (1.0 + arc.radius) {
                    return bad(
                        "the arc sweep seam collapses; the profile radius is too close to the \
                         arc radius"
                            .to_string(),
                    );
                }
                let seam_center = arc.center + arc.normal * (radius * phase.sin());
                let seam_circle =
                    Circle::new(Frame::with_x(seam_center, arc.normal, arc.x)?, radius_s)?;
                let seam_edge = builder.add_edge(
                    EdgeCurve::Circle(seam_circle),
                    0.0,
                    arc.sweep,
                    v_start,
                    v_end,
                );
                let wire = Wire {
                    outer: true,
                    kind: WireKind::Edges(vec![
                        OrientedEdge {
                            edge: seam_edge,
                            forward: true,
                        },
                        OrientedEdge {
                            edge: end_edge_id,
                            forward: true,
                        },
                        OrientedEdge {
                            edge: seam_edge,
                            forward: false,
                        },
                        OrientedEdge {
                            edge: start_edge_id,
                            forward: false,
                        },
                    ]),
                };
                let frame = Frame::with_x(arc.center, arc.normal, arc.x)?;
                let surface = FaceSurface::Torus(Torus::new(frame, arc.radius, radius)?);
                let domain = FaceDomain::Rectangle {
                    u0: 0.0,
                    u1: arc.sweep,
                    v0: phase,
                    v1: phase + TAU,
                };
                let (same_sense, wires) = if inner {
                    (false, vec![reverse_wire(&wire)])
                } else {
                    (true, vec![wire])
                };
                faces.push(builder.add_face(surface, domain, same_sense, wires));
            }
        }
    }

    let (start_edge, end_edge) = if closed {
        (joins[count - 1], joins[0])
    } else {
        (
            start_edge.ok_or_else(|| ShapeError::BadProfile {
                detail: "internal error: missing start cap edge".to_string(),
            })?,
            end_edge.ok_or_else(|| ShapeError::BadProfile {
                detail: "internal error: missing end cap edge".to_string(),
            })?,
        )
    };
    Ok(RadiusShell {
        faces,
        start_edge,
        end_edge,
        start_center: segments[0].start_point(),
        end_center: segments[last].end_point(),
        start_tangent: segments[0].start_tangent(),
        end_tangent: segments[last].end_tangent(),
        radius,
    })
}

/// Build the lateral faces of a closed planar mitred round path, one trimmed
/// cylinder per run and one shared mitre ellipse per corner. The seam through
/// a planar loop stays on the path plane's normal, so the last corner lands
/// back on the first corner and the ring needs no end caps.
fn build_closed_straight_shell(
    builder: &mut ShapeBuilder,
    segments: &[ChainSeg],
    radius: f64,
    inner: bool,
) -> Result<RadiusShell, ShapeError> {
    let count = segments.len();
    if count < 3 {
        return bad("a closed mitred round sweep needs at least three straight runs".to_string());
    }
    let mut corners: Vec<Vec3> = Vec::with_capacity(count);
    let mut dirs: Vec<Vec3> = Vec::with_capacity(count);
    for (index, segment) in segments.iter().enumerate() {
        let ChainSeg::Line { a, b, dir, .. } = segment else {
            return bad(
                "internal error: a curved segment reached the closed straight sweep".to_string(),
            );
        };
        corners.push(*a);
        dirs.push(*dir);
        let next_start = segments[(index + 1) % count].start_point();
        if b.distance(next_start) > 1e-9 * (1.0 + b.norm()) {
            return bad("internal error: a closed sweep path has a gap".to_string());
        }
    }
    let mut scale = 1.0_f64;
    for point in &corners {
        scale = scale.max(point.norm());
    }
    let tol = 1e-9 * scale;
    // The closed loop must be planar so that the mitre seam closes on itself.
    let mut area_normal = Vec3::ZERO;
    for index in 0..count {
        let a = corners[index];
        let b = corners[(index + 1) % count];
        area_normal = area_normal + a.cross(b);
    }
    let plane_normal = area_normal
        .normalized()
        .ok_or_else(|| ShapeError::BadProfile {
            detail: "the closed sweep path encloses no area in any plane".to_string(),
        })?;
    for point in &corners {
        if (*point - corners[0]).dot(plane_normal).abs() > 1e-6 * scale {
            return unsupported(
                "a closed mitred round sweep supports a planar closed polyline; this path \
                 does not lie in one plane"
                    .to_string(),
            );
        }
    }
    let mut turn_normals = vec![Vec3::ZERO; count];
    let mut turn_points = vec![Vec3::ZERO; count];
    for index in 0..count {
        let incoming = dirs[(index + count - 1) % count];
        let outgoing = dirs[index];
        let raw = incoming + outgoing;
        let raw_len = raw.norm();
        if raw_len <= 1e-9 {
            return bad(format!(
                "the closed sweep path doubles back at corner {} (the two runs reverse \
                 direction); a sweep cannot pass through a 180-degree fold",
                index + 1
            ));
        }
        let normal = raw * (1.0 / raw_len);
        if incoming.dot(normal).abs() <= 1e-9 {
            return bad(format!(
                "the turn at closed path corner {} is too sharp to have a mitre plane",
                index + 1
            ));
        }
        turn_normals[index] = normal;
        turn_points[index] = corners[index];
    }
    let mut origins = vec![Vec3::ZERO; count];
    let mut xs = vec![Vec3::ZERO; count];
    origins[0] = corners[0];
    xs[0] = plane_normal;
    let advance = |builder_origin: Vec3,
                   builder_x: Vec3,
                   incoming: Vec3,
                   outgoing: Vec3,
                   point: Vec3,
                   normal: Vec3,
                   radius: f64|
     -> Result<(Vec3, Vec3), ShapeError> {
        let denom = incoming.dot(normal);
        let c0 = (point - builder_origin).dot(normal) / denom;
        let c1 = -radius * builder_x.dot(normal) / denom;
        let v0 = c0 + c1;
        let seam_point = builder_origin + builder_x * radius + incoming * v0;
        let w = seam_point - point;
        let w_perp = w - outgoing * w.dot(outgoing);
        let radial = w_perp.norm();
        if !radial.is_finite() || radial <= 1e-9 || (radial - radius).abs() > 1e-6 * (1.0 + radius)
        {
            return bad(format!(
                "the mitre cut at a corner of the closed path does not meet the next run on \
                 a circle of the profile radius (it lands {radial:.6} mm from the axis \
                 instead of {radius:.6})"
            ));
        }
        let x = w_perp * (1.0 / radial);
        Ok((seam_point - x * radius, x))
    };
    for index in 1..count {
        let incoming = dirs[index - 1];
        let outgoing = dirs[index];
        let (origin, x) = advance(
            origins[index - 1],
            xs[index - 1],
            incoming,
            outgoing,
            corners[index],
            turn_normals[index],
            radius,
        )?;
        origins[index] = origin;
        xs[index] = x;
    }
    // The closing turn from the last run back into the first must reproduce
    // the first run's frame and seam.
    let (close_origin, close_x) = advance(
        origins[count - 1],
        xs[count - 1],
        dirs[count - 1],
        dirs[0],
        corners[0],
        turn_normals[0],
        radius,
    )?;
    if close_x.distance(xs[0]) > 1e-6 || close_origin.distance(origins[0]) > 1e-6 * scale {
        return unsupported(
            "the closed mitred sweep path does not return the tube seam to its starting \
             section (its cross-section twists around the loop); this closed path is not \
             built"
                .to_string(),
        );
    }

    let mut ys = vec![Vec3::ZERO; count];
    for index in 0..count {
        ys[index] = dirs[index].cross(xs[index]);
    }
    let mut turn_vertices: Vec<VertexId> = Vec::with_capacity(count);
    let mut turn_edges: Vec<(EdgeId, bool)> = Vec::with_capacity(count);
    for index in 0..count {
        let incoming = dirs[(index + count - 1) % count];
        let point = corners[index];
        let normal = turn_normals[index];
        let denom = incoming.dot(normal);
        let previous = (index + count - 1) % count;
        let c0 = (point - origins[previous]).dot(normal) / denom;
        let c1 = -radius * xs[previous].dot(normal) / denom;
        let v0 = c0 + c1;
        let seam_point = origins[previous] + xs[previous] * radius + incoming * v0;
        let expected = origins[index] + xs[index] * radius;
        if seam_point.distance(expected) > 1e-6 * scale {
            return unsupported(
                "the closed mitred round sweep seam is inconsistent at a corner".to_string(),
            );
        }
        let vertex = builder.vertex_at(seam_point);
        let major_raw = incoming - normal * incoming.dot(normal);
        let major_dir = major_raw
            .normalized()
            .ok_or_else(|| ShapeError::BadProfile {
                detail: "the closed mitre ellipse has no major axis".to_string(),
            })?;
        let major = radius / denom;
        let minor = radius;
        let ellipse_frame = Frame::with_x(point, normal, major_dir)?;
        let ellipse = Ellipse::new(ellipse_frame, major, minor)?;
        let offset = seam_point - point;
        let cos_angle = offset.dot(ellipse_frame.x()) / major;
        let sin_angle = offset.dot(ellipse_frame.y()) / minor;
        if (cos_angle * cos_angle + sin_angle * sin_angle - 1.0).abs() > 1e-6 {
            return bad(
                "the mitre cut at a closed path corner did not produce a closed ellipse on \
                 the cylinder; the turn is degenerate"
                    .to_string(),
            );
        }
        let t0 = sin_angle.atan2(cos_angle);
        let forward_out = ellipse.d1(t0)?.1.dot(ys[index]) > 0.0;
        let edge = builder.add_edge(EdgeCurve::Ellipse(ellipse), t0, t0 + TAU, vertex, vertex);
        turn_vertices.push(vertex);
        turn_edges.push((edge, forward_out));
    }

    let mut faces = Vec::with_capacity(count);
    for index in 0..count {
        let next = (index + 1) % count;
        let origin = origins[index];
        let z = dirs[index];
        let x = xs[index];
        let y = ys[index];
        let bottom_cut = Cut::Mitre {
            point: turn_points[index],
            normal: turn_normals[index],
        };
        let top_cut = Cut::Mitre {
            point: turn_points[next],
            normal: turn_normals[next],
        };
        let bottom = bottom_cut.coeffs(origin, z, x, y, radius)?;
        let top = top_cut.coeffs(origin, z, x, y, radius)?;
        let gap_min = (top.0 - bottom.0) - (top.1 - bottom.1).hypot(top.2 - bottom.2);
        if gap_min <= tol {
            return bad(format!(
                "the mitre cut at a corner of closed segment {} reaches through the segment \
                 (the smallest gap between its two cuts is {:.6} mm); the path turns too \
                 sharply for the circle radius or the segment is too short",
                index + 1,
                gap_min
            ));
        }
        let (bottom_edge, bottom_flag) = turn_edges[index];
        let (top_edge, top_forward) = turn_edges[next];
        let bottom_vertex = turn_vertices[index];
        let top_vertex = turn_vertices[next];
        let seam_forward = builder.line_walk(bottom_vertex, top_vertex)?;
        let seam_back = OrientedEdge {
            edge: seam_forward.edge,
            forward: !seam_forward.forward,
        };
        let wire = Wire {
            outer: true,
            kind: WireKind::Edges(vec![
                OrientedEdge {
                    edge: bottom_edge,
                    forward: bottom_flag,
                },
                seam_forward,
                OrientedEdge {
                    edge: top_edge,
                    forward: !top_forward,
                },
                seam_back,
            ]),
        };
        let frame = Frame::with_x(origin, z, x)?;
        let surface = FaceSurface::Cylinder(Cylinder::new(frame, radius)?);
        let domain = FaceDomain::Trimmed {
            loops: vec![cylinder_loop(bottom, top)],
        };
        let (same_sense, wires) = if inner {
            (false, vec![reverse_wire(&wire)])
        } else {
            (true, vec![wire])
        };
        faces.push(builder.add_face(surface, domain, same_sense, wires));
    }

    Ok(RadiusShell {
        faces,
        start_edge: turn_edges[0].0,
        end_edge: turn_edges[0].0,
        start_center: corners[0],
        end_center: corners[0],
        start_tangent: dirs[0],
        end_tangent: dirs[count - 1],
        radius,
    })
}

fn cap_circle_flag(
    builder: &ShapeBuilder,
    edge: EdgeId,
    center: Vec3,
    normal: Vec3,
    ccw: f64,
) -> Result<bool, ShapeError> {
    let e = builder.shape().edge(edge);
    let (point, tangent) = e.curve.d1(e.first)?;
    let desired = normal.cross(point - center) * ccw;
    let dot = desired.dot(tangent);
    if dot.abs() <= 1e-12 * (1.0 + desired.norm() * tangent.norm()) {
        return bad("a cap circle edge is tangent to the wrong direction".to_string());
    }
    Ok(dot > 0.0)
}

fn add_cap_face(
    builder: &mut ShapeBuilder,
    center: Vec3,
    normal: Vec3,
    outer: &RadiusShell,
    outer_edge: EdgeId,
    inner: Option<(&RadiusShell, EdgeId)>,
    faces: &mut Vec<usize>,
) -> Result<(), ShapeError> {
    let frame = Frame::new(center, normal)?;
    let outer_flag = cap_circle_flag(builder, outer_edge, center, normal, 1.0)?;
    let mut wires = vec![Wire {
        outer: true,
        kind: WireKind::Edges(vec![OrientedEdge {
            edge: outer_edge,
            forward: outer_flag,
        }]),
    }];
    let domain = match inner {
        Some((inner_shell, inner_edge)) => {
            let inner_flag = cap_circle_flag(builder, inner_edge, center, normal, -1.0)?;
            wires.push(Wire {
                outer: false,
                kind: WireKind::Edges(vec![OrientedEdge {
                    edge: inner_edge,
                    forward: inner_flag,
                }]),
            });
            FaceDomain::Annulus {
                inner: inner_shell.radius,
                outer: outer.radius,
            }
        }
        None => FaceDomain::Disk {
            radius: outer.radius,
        },
    };
    faces.push(builder.add_face(FaceSurface::Plane(Plane::new(frame)), domain, true, wires));
    Ok(())
}

fn add_round_caps(
    builder: &mut ShapeBuilder,
    outer: &RadiusShell,
    inner: Option<&RadiusShell>,
    faces: &mut Vec<usize>,
) -> Result<(), ShapeError> {
    add_cap_face(
        builder,
        outer.start_center,
        -outer.start_tangent,
        outer,
        outer.start_edge,
        inner.map(|shell| (shell, shell.start_edge)),
        faces,
    )?;
    add_cap_face(
        builder,
        outer.end_center,
        outer.end_tangent,
        outer,
        outer.end_edge,
        inner.map(|shell| (shell, shell.end_edge)),
        faces,
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Oblique straight sweeps: a circular profile translated along a direction
// that is not normal to its plane. The exact lateral surface is a rational
// quadratic-by-linear B-spline surface (the circle shear-translated along the
// path), with planar circular or annular caps.
// ---------------------------------------------------------------------------

fn circle_weights() -> [f64; 9] {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    [1.0, w, 1.0, w, 1.0, w, 1.0, w, 1.0]
}

fn circle_knots() -> Result<KnotData, ShapeError> {
    Ok(KnotData::new(
        vec![0.0, 0.25, 0.5, 0.75, 1.0],
        vec![3, 2, 2, 2, 3],
    ))
}

/// The exact rational B-spline lateral surface of a circle of `radius` about
/// `center0` in the plane normal to `normal_lat`, translated so its centre
/// moves to `center1`. `normal_lat` points so that `(center1 - center0)` has
/// positive dot product with it; then the surface normal `du x dv` is outward.
fn oblique_lateral_surface(
    center0: Vec3,
    center1: Vec3,
    normal_lat: Vec3,
    x_o: Vec3,
    y_o: Vec3,
    radius: f64,
) -> Result<BSplineSurface, ShapeError> {
    let weights2 = circle_weights();
    let ring = [
        (radius, 0.0),
        (radius, radius),
        (0.0, radius),
        (-radius, radius),
        (-radius, 0.0),
        (-radius, -radius),
        (0.0, -radius),
        (radius, -radius),
        (radius, 0.0),
    ];
    let mut poles = Vec::with_capacity(9);
    let mut weights = Vec::with_capacity(9);
    for (index, &(px, py)) in ring.iter().enumerate() {
        let radial = x_o * px + y_o * py;
        poles.push(vec![center0 + radial, center1 + radial]);
        weights.push(vec![weights2[index], weights2[index]]);
    }
    let knots_u = circle_knots()?;
    let knots_v = KnotData::new(vec![0.0, 1.0], vec![2, 2]);
    let surface = BSplineSurface::new(2, 1, poles, Some(weights), &knots_u, &knots_v)?;
    // The caller checks this, but guard the orientation invariant here too.
    if (center1 - center0).dot(normal_lat) <= 0.0 {
        return bad(
            "internal error: an oblique lateral surface runs against its normal".to_string(),
        );
    }
    Ok(surface)
}

/// Build one oblique lateral face, returning the shell information used by the
/// cap builder. `start` and `end` are the circle centres at the low and high
/// path parameters.
fn add_oblique_lateral(
    builder: &mut ShapeBuilder,
    faces: &mut Vec<usize>,
    centers: (Vec3, Vec3),
    normal_lat: Vec3,
    basis: (Vec3, Vec3),
    radius: f64,
    inner: bool,
) -> Result<RadiusShell, ShapeError> {
    let (center0, center1) = centers;
    let (x_o, y_o) = basis;
    let surface = oblique_lateral_surface(center0, center1, normal_lat, x_o, y_o, radius)?;
    let start_edge = builder.circle_edge(Frame::with_x(center0, normal_lat, x_o)?, radius)?;
    let end_edge = builder.circle_edge(Frame::with_x(center1, normal_lat, x_o)?, radius)?;
    let start_vertex = builder.shape().edge(start_edge).start;
    let end_vertex = builder.shape().edge(end_edge).start;
    let seam_forward = builder.line_walk(start_vertex, end_vertex)?;
    let seam_back = OrientedEdge {
        edge: seam_forward.edge,
        forward: !seam_forward.forward,
    };
    let wire = Wire {
        outer: true,
        kind: WireKind::Edges(vec![
            OrientedEdge {
                edge: start_edge,
                forward: true,
            },
            seam_forward,
            OrientedEdge {
                edge: end_edge,
                forward: false,
            },
            seam_back,
        ]),
    };
    let domain = FaceDomain::Rectangle {
        u0: 0.0,
        u1: 1.0,
        v0: 0.0,
        v1: 1.0,
    };
    let (same_sense, wires) = if inner {
        (false, vec![reverse_wire(&wire)])
    } else {
        (true, vec![wire])
    };
    faces.push(builder.add_face(FaceSurface::BSpline(surface), domain, same_sense, wires));
    Ok(RadiusShell {
        faces: Vec::new(),
        start_edge,
        end_edge,
        start_center: center0,
        end_center: center1,
        start_tangent: normal_lat,
        end_tangent: normal_lat,
        radius,
    })
}

/// Build a straight circular sweep whose path direction is oblique to the
/// profile plane. The solid is the exact translation of the profile disk
/// along the path, matching OCCT `BRepOffsetAPI_MakePipeShell` for a straight
/// spine.
fn make_oblique_round_sweep(
    circle: CircleProfile,
    hole_circle: Option<CircleProfile>,
    path_start: Vec3,
    path_end: Vec3,
) -> Result<Shape, ShapeError> {
    let delta = path_end - path_start;
    let along = delta.dot(circle.normal);
    let scale = 1.0_f64.max(delta.norm()).max(circle.radius);
    if along.abs() <= 1e-9 * scale {
        return bad(
            "the sweep path lies in the profile's plane, so translating the profile along \
             it encloses no solid volume"
                .to_string(),
        );
    }
    let center0 = path_start + circle.center;
    let center1 = path_end + circle.center;
    let sign = if along > 0.0 { 1.0 } else { -1.0 };
    let normal_lat = circle.normal * sign;
    let x_o = Frame::new(Vec3::ZERO, normal_lat)?.x();
    let y_o = normal_lat.cross(x_o);

    let mut builder = ShapeBuilder::new();
    let mut faces = Vec::new();
    let outer = add_oblique_lateral(
        &mut builder,
        &mut faces,
        (center0, center1),
        normal_lat,
        (x_o, y_o),
        circle.radius,
        false,
    )?;
    let inner = if let Some(hole) = hole_circle {
        if hole.center.distance(circle.center) > 1e-9 * (1.0 + scale) {
            return unsupported(
                "an oblique round sweep hole must be concentric with the profile circle"
                    .to_string(),
            );
        }
        Some(add_oblique_lateral(
            &mut builder,
            &mut faces,
            (center0, center1),
            normal_lat,
            (x_o, y_o),
            hole.radius,
            true,
        )?)
    } else {
        None
    };
    add_cap_face(
        &mut builder,
        center0,
        -normal_lat,
        &outer,
        outer.start_edge,
        inner.as_ref().map(|shell| (shell, shell.start_edge)),
        &mut faces,
    )?;
    add_cap_face(
        &mut builder,
        center1,
        normal_lat,
        &outer,
        outer.end_edge,
        inner.as_ref().map(|shell| (shell, shell.end_edge)),
        &mut faces,
    )?;
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}

/// The shortest distance between two 3D line segments.
fn segment_segment_distance(one_a: Vec3, one_b: Vec3, two_a: Vec3, two_b: Vec3) -> f64 {
    let first = one_b - one_a;
    let second = two_b - two_a;
    let gap = one_a - two_a;
    let a = first.dot(first);
    let e = second.dot(second);
    let f = second.dot(gap);
    let (s, t);
    if a <= 1e-30 && e <= 1e-30 {
        return one_a.distance(two_a);
    } else if a <= 1e-30 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = first.dot(gap);
        if e <= 1e-30 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = first.dot(second);
            let denominator = a * e - b * b;
            let s0 = if denominator > 1e-30 * a * e {
                ((b * f - c * e) / denominator).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            } else {
                s = s0;
                t = t0;
            }
        }
    }
    let one = one_a + first * s;
    let two = two_a + second * t;
    one.distance(two)
}

fn arc_polyline(arc: &Arc3, chords: usize) -> Vec<Vec3> {
    let count = chords.max(1);
    let step = arc.sweep / count as f64;
    let mut points = Vec::with_capacity(count + 1);
    for index in 0..=count {
        let angle = step * index as f64;
        let radial = arc.x * angle.cos() + arc.y * angle.sin();
        points.push(arc.center + radial * arc.radius);
    }
    points
}

/// A polyline chord approximation of one path run and the largest distance
/// between the run and that polyline (zero for a straight line).
fn run_polyline(run: &ChainSeg, chords: usize) -> (Vec<Vec3>, f64) {
    match run {
        ChainSeg::Line { a, b, .. } => (vec![*a, *b], 0.0),
        ChainSeg::Arc(arc) => {
            let count = chords.max(1);
            let half_step = arc.sweep / (2.0 * count as f64);
            let error = arc.radius * (1.0 - half_step.cos());
            (arc_polyline(arc, count), error)
        }
    }
}

fn polylines_distance(one: &[Vec3], two: &[Vec3]) -> f64 {
    let mut best = f64::INFINITY;
    for i in 0..one.len().saturating_sub(1) {
        let one_a = one[i];
        let one_b = one[i + 1];
        let (one_low, one_high) = (
            Vec3::new(
                one_a.x.min(one_b.x),
                one_a.y.min(one_b.y),
                one_a.z.min(one_b.z),
            ),
            Vec3::new(
                one_a.x.max(one_b.x),
                one_a.y.max(one_b.y),
                one_a.z.max(one_b.z),
            ),
        );
        for j in 0..two.len().saturating_sub(1) {
            let two_a = two[j];
            let two_b = two[j + 1];
            if best.is_finite() {
                let (two_low, two_high) = (
                    Vec3::new(
                        two_a.x.min(two_b.x),
                        two_a.y.min(two_b.y),
                        two_a.z.min(two_b.z),
                    ),
                    Vec3::new(
                        two_a.x.max(two_b.x),
                        two_a.y.max(two_b.y),
                        two_a.z.max(two_b.z),
                    ),
                );
                let separation = (one_low.x - two_high.x)
                    .max(two_low.x - one_high.x)
                    .max(one_low.y - two_high.y)
                    .max(two_low.y - one_high.y)
                    .max(one_low.z - two_high.z)
                    .max(two_low.z - one_high.z);
                if separation > best {
                    continue;
                }
            }
            let distance = segment_segment_distance(one_a, one_b, two_a, two_b);
            if distance < best {
                best = distance;
                if best <= 0.0 {
                    return 0.0;
                }
            }
        }
    }
    best
}

/// Whether two path runs of a round sweep bring the tube centerlines within
/// `limit` (twice the profile radius). The arcs are approximated by chords
/// with a known error bound and refined until the answer is unambiguous; a
/// pair that stays within the error band of the limit is treated as touching.
fn runs_overlap(one: &ChainSeg, two: &ChainSeg, limit: f64) -> bool {
    let mut chords = 16usize;
    loop {
        let (one_points, one_error) = run_polyline(one, chords);
        let (two_points, two_error) = run_polyline(two, chords);
        let distance = polylines_distance(&one_points, &two_points);
        let error = one_error + two_error;
        if distance - error > limit {
            return false;
        }
        if distance + error <= limit {
            return true;
        }
        if chords >= 4096 {
            return true;
        }
        chords *= 2;
    }
}

/// Whether the runs `indices` form one smooth planar circular bend: at least
/// one run, every run an arc turning the same way in the same plane, with a
/// total turn of at most half a circle. Two straight runs on either side of
/// such a bend leave the bend on diverging tangent rays, so they cannot cross
/// even when the bend's chord is shorter than the tube diameter; the tube
/// stays regular there because every arc radius exceeds the profile radius.
fn is_smooth_arc_bend<I>(segments: &[ChainSeg], indices: I) -> bool
where
    I: Iterator<Item = usize>,
{
    let mut count = 0usize;
    let mut normal: Option<Vec3> = None;
    let mut total_sweep = 0.0;
    for index in indices {
        let ChainSeg::Arc(arc) = &segments[index] else {
            return false;
        };
        match normal {
            None => normal = Some(arc.normal),
            Some(first) => {
                if arc.normal.dot(first) < 1.0 - 1e-9 {
                    return false;
                }
            }
        }
        total_sweep += arc.sweep;
        count += 1;
    }
    count > 0 && total_sweep <= std::f64::consts::PI + 1e-9
}

/// Refuse a round sweep whose path has two non-adjacent runs closer than the
/// tube diameter: the swept tubes would pass through each other. Adjacent
/// runs meet at their shared corner, where the mitre cuts keep them apart,
/// and straight runs on either side of a smooth arc bend join through the
/// bend instead of passing through each other.
fn check_round_path_overlap(
    segments: &[ChainSeg],
    radius: f64,
    closed: bool,
) -> Result<(), ShapeError> {
    let count = segments.len();
    if count < 2 {
        return Ok(());
    }
    let limit = 2.0 * radius;
    for i in 0..count {
        for j in (i + 1)..count {
            let adjacent = if closed {
                j == (i + 1) % count || i == (j + 1) % count
            } else {
                j == i + 1
            };
            if adjacent {
                continue;
            }
            let both_lines = matches!(segments[i], ChainSeg::Line { .. })
                && matches!(segments[j], ChainSeg::Line { .. });
            if both_lines {
                let open_bend =
                    (i + 1..j).next().is_some() && is_smooth_arc_bend(segments, (i + 1)..j);
                let closed_bend =
                    closed && is_smooth_arc_bend(segments, ((j + 1)..count).chain(0..i));
                if open_bend || closed_bend {
                    continue;
                }
            }
            if runs_overlap(&segments[i], &segments[j], limit) {
                return Err(ShapeError::BadSweep {
                    detail: format!(
                        "the sweep path crosses or overlaps itself: path runs {} and {} pass \
                         closer than the profile diameter ({limit:.6} mm), so the swept tube \
                         passes through itself. Give a path whose runs stay clear of each \
                         other by the profile diameter",
                        i + 1,
                        j + 1
                    ),
                });
            }
        }
    }
    Ok(())
}

/// Sweep a circular profile along a straight, mitred, circular-arc or tangent
/// mixed path, solid or with one concentric circular hole.
///
/// `profile` and each hole are `(corners, arc_through)` as split by the recipe
/// reader for a closed outline; `path` is `(corners, arc_through)` for an open
/// run (`through[i]` belongs to the segment from corner `i` to corner `i+1`).
/// A closed path repeats its first corner at the end; `through` then has one
/// slot per cyclic run.
pub fn make_round_sweep(
    profile: (&[Vec3], &[Option<Vec3>]),
    holes: &[(&[Vec3], &[Option<Vec3>])],
    path: (&[Vec3], &[Option<Vec3>]),
) -> Result<Shape, ShapeError> {
    make_round_sweep_twisted(profile, holes, path, 0.0)
}

/// Like [`make_round_sweep`], with an optional profile twist in degrees. A
/// twist changes a round profile only when the profile is off-centre or the
/// run is oblique; a concentric circular profile on a straight perpendicular
/// run is unchanged by rotation and accepts any twist.
pub fn make_round_sweep_twisted(
    profile: (&[Vec3], &[Option<Vec3>]),
    holes: &[(&[Vec3], &[Option<Vec3>])],
    path: (&[Vec3], &[Option<Vec3>]),
    twist_deg: f64,
) -> Result<Shape, ShapeError> {
    let (profile_corners, profile_through) = profile;
    let (path_corners, path_through) = path;
    if !twist_deg.is_finite() {
        return bad("the sweep twist angle is not finite".to_string());
    }
    let twist_nonzero = twist_deg.abs() > 1e-12;
    let mut path_scale = 1.0_f64;
    for point in path_corners {
        path_scale = path_scale.max(point.norm());
    }
    let closed = path_closes(path_corners);
    let mut segments = if closed {
        let core = &path_corners[..path_corners.len() - 1];
        raw_segments_cyclic(core, path_through)?
    } else {
        raw_segments(path_corners, path_through)?
    };
    snap_tangent_joins(&mut segments, closed);
    if closed {
        if let Some((center, axis, _)) = full_circle_path(&segments, path_scale) {
            if twist_nonzero {
                return unsupported(
                    "a sweep with twist along a closed circular path is not built; set \
                     twist_deg to 0 for a torus or revolved ring"
                        .to_string(),
                );
            }
            if !holes.is_empty() {
                return unsupported(
                    "a hollow sweep along a closed circular path is not built; give a \
                     solid profile (a revolved ring or torus) without holes"
                        .to_string(),
                );
            }
            return make_revolve_profile(profile_corners, profile_through, center, axis, 360.0);
        }
    }
    let circle = read_round_profile(profile_corners, profile_through, "sweep profile")?;
    if holes.len() > 1 {
        return bad(format!(
            "the 'sweep' has {} holes; a hollow round sweep takes one concentric circular \
             hole",
            holes.len()
        ));
    }
    let hole_circle = match holes.first() {
        Some((corners, through)) => Some(read_round_profile(corners, through, "sweep hole")?),
        None => None,
    };
    if closed && hole_circle.is_some() {
        return unsupported(
            "a hollow round sweep along a closed path is not built: the outer and inner \
             walls would have no end caps to join; give a solid profile"
                .to_string(),
        );
    }
    let arc_count = segments
        .iter()
        .filter(|segment| matches!(segment, ChainSeg::Arc(_)))
        .count();
    let has_arc = arc_count > 0;
    let mut scale = 1.0_f64;
    for point in path_corners {
        scale = scale.max(point.norm());
    }
    for profile_point in profile_corners {
        scale = scale.max(profile_point.norm());
    }
    scale = scale.max(circle.radius);
    let tol = 1e-7 * scale;

    let first_tangent = segments[0].start_tangent();
    let normal_dot = circle.normal.dot(first_tangent);
    let single_open_straight = !closed && !has_arc && segments.len() == 1;
    let straight_oblique = single_open_straight && normal_dot.abs() < 1.0 - 1e-7;
    if normal_dot.abs() < 1.0 - 1e-7 && !straight_oblique {
        return unsupported(format!(
            "the first path segment is not perpendicular to the profile's plane (the \
             profile normal has dot product {:.6} with the path direction); only a single \
             straight run supports an oblique sweep in this build",
            normal_dot
        ));
    }
    let centered = circle.center.norm() <= tol;
    if twist_nonzero && !(single_open_straight && centered && !straight_oblique) {
        if single_open_straight && straight_oblique {
            return unsupported(
                "a twist along an oblique straight sweep of a round profile is not built; \
                 set twist_deg to 0"
                    .to_string(),
            );
        }
        if single_open_straight && !centered {
            return unsupported(format!(
                "the circular profile is centred {:.6} mm off the path start; a twist of an \
                 off-centre round profile is not built, centre the circle on the path axis \
                 or set twist_deg to 0",
                circle.center.norm()
            ));
        }
        return unsupported(
            "twist on a round profile is supported only along a single straight perpendicular \
             open run; a curved, mitred or closed round path with twist is not built"
                .to_string(),
        );
    }

    if has_arc {
        let join_count = if closed {
            segments.len()
        } else {
            segments.len() - 1
        };
        for index in 0..join_count {
            let next = (index + 1) % segments.len();
            let incoming = segments[index].end_tangent();
            let outgoing = segments[next].start_tangent();
            let dot = incoming.dot(outgoing).clamp(-1.0, 1.0);
            if dot < 1.0 - 1e-7 {
                return unsupported(format!(
                    "path corner {} joins a circular arc and a run that is not tangent to it \
                     (their tangents differ by {:.3} degrees); a non-tangent join between an \
                     arc and another run would need a free-form or surface-of-revolution \
                     face, which this kernel does not build. Make the straight runs tangent \
                     to the arc, or use only straight runs for mitred bends.",
                    index + 1,
                    dot.acos().to_degrees()
                ));
            }
        }
        for segment in &segments {
            if let ChainSeg::Arc(arc) = segment {
                if circle.radius >= arc.radius - 1e-9 * scale {
                    return bad(format!(
                        "the profile radius {} must be smaller than the arc radius {}; a \
                         tube as fat as the bend reaches the arc's centre and folds over itself",
                        circle.radius, arc.radius
                    ));
                }
            }
        }
        if !centered {
            return unsupported(format!(
                "the circular profile is centred {:.6} mm from the origin (0,0,0), not from \
                 the path start: for a curved or mitred path, draw the profile circle centred \
                 at the origin and `path[0]` moves it to the path start. An off-centre circle \
                 can only be swept along a single straight segment.",
                circle.center.norm()
            ));
        }
    } else if (closed || segments.len() > 1) && !centered {
        return unsupported(format!(
            "the circular profile is centred {:.6} mm from the origin (0,0,0), not from the \
             path start: for a closed or mitred path, draw the profile circle centred at the \
             origin and `path[0]` moves it to the path start. An off-centre circle can only \
             be swept along a single straight segment.",
            circle.center.norm()
        ));
    }

    if let Some(hole) = hole_circle {
        if hole.center.distance(circle.center) > tol {
            return unsupported(format!(
                "the sweep hole is centred {:.6} mm away from the profile circle; a hollow \
                 round sweep needs a concentric circular hole",
                hole.center.distance(circle.center)
            ));
        }
        if hole.normal.dot(circle.normal).abs() < 1.0 - 1e-7 {
            return bad(
                "the sweep hole lies in a different plane from the profile circle; give the \
                 hole in the same plane with the same centre"
                    .to_string(),
            );
        }
        if hole.radius <= 1e-9 * scale || hole.radius >= circle.radius - 1e-9 * scale {
            return bad(format!(
                "the sweep hole radius {} must be positive and smaller than the profile \
                 radius {}",
                hole.radius, circle.radius
            ));
        }
        if has_arc {
            for segment in &segments {
                if let ChainSeg::Arc(arc) = segment {
                    if hole.radius >= arc.radius - 1e-9 * scale {
                        return bad(format!(
                            "the hole radius {} must be smaller than the arc radius {}",
                            hole.radius, arc.radius
                        ));
                    }
                }
            }
        }
    }

    check_round_path_overlap(&segments, circle.radius, closed)?;

    if straight_oblique {
        return make_oblique_round_sweep(
            circle,
            hole_circle,
            path_corners[0],
            path_corners[path_corners.len() - 1],
        );
    }

    let mut builder = ShapeBuilder::new();
    let mut faces = Vec::new();
    let offset = if single_open_straight {
        circle.center
    } else {
        Vec3::ZERO
    };
    let build_shell =
        |builder: &mut ShapeBuilder, radius: f64, inner: bool| -> Result<RadiusShell, ShapeError> {
            if has_arc {
                build_arc_shell(builder, &segments, radius, inner, closed)
            } else if closed {
                build_closed_straight_shell(builder, &segments, radius, inner)
            } else {
                build_straight_shell(builder, &segments, offset, radius, inner)
            }
        };
    let outer = build_shell(&mut builder, circle.radius, false)?;
    faces.extend(outer.faces.iter().copied());
    let inner = if let Some(hole) = hole_circle {
        let shell = build_shell(&mut builder, hole.radius, true)?;
        faces.extend(shell.faces.iter().copied());
        Some(shell)
    } else {
        None
    };
    if !closed {
        add_round_caps(&mut builder, &outer, inner.as_ref(), &mut faces)?;
    }
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(shape)
}
// ---------------------------------------------------------------------------
// Coaxial parallel-cap tube cut (used when one or both operands are oblique
// circle sweeps represented by rational B-spline lateral faces). Two solids
// whose cross-sections in planes normal to a common `n` are concentric disks
// with fixed radii, with lateral generators along one common axis direction,
// reduce to interval and radius bookkeeping; the result is rebuilt from exact
// rational lateral faces and planar circular or annular caps.
// ---------------------------------------------------------------------------

struct TubeInfo {
    normal: Vec3,
    center_a: Vec3,
    center_b: Vec3,
    radius: f64,
}

fn cap_circle_of_face(shape: &Shape, face_index: usize) -> Option<(Vec3, Vec3, f64)> {
    let face = shape.face(face_index);
    let FaceSurface::Plane(plane) = &face.surface else {
        return None;
    };
    let FaceDomain::Disk { radius } = face.domain else {
        return None;
    };
    if face.wires.len() != 1 {
        return None;
    }
    let WireKind::Edges(edges) = &face.wires[0].kind else {
        return None;
    };
    if edges.len() != 1 {
        return None;
    }
    let edge = shape.edge(edges[0].edge);
    let EdgeCurve::Circle(circle) = &edge.curve else {
        return None;
    };
    if (circle.radius() - radius).abs() > 1e-7 * (1.0 + radius) {
        return None;
    }
    Some((plane.frame().z(), circle.frame().origin(), circle.radius()))
}

fn recognize_oblique_tube(shape: &Shape) -> Option<TubeInfo> {
    if shape.solids().len() != 1 || shape.faces().len() != 3 {
        return None;
    }
    let mut caps: Vec<(Vec3, Vec3, f64)> = Vec::new();
    let mut lateral_index = None;
    for (index, face) in shape.faces().iter().enumerate() {
        match &face.surface {
            FaceSurface::BSpline(surface) => {
                if lateral_index.is_some() || surface.degrees() != (2, 1) {
                    return None;
                }
                if surface.pole_counts() != (9, 2) {
                    return None;
                }
                lateral_index = Some(index);
            }
            FaceSurface::Plane(_) => {
                caps.push(cap_circle_of_face(shape, index)?);
            }
            _ => return None,
        }
    }
    let lateral_index = lateral_index?;
    if caps.len() != 2 {
        return None;
    }
    let (normal_a, center_a, radius_a) = caps[0];
    let (normal_b, center_b, radius_b) = caps[1];
    let scale = 1.0_f64
        .max(center_a.norm())
        .max(center_b.norm())
        .max(radius_a)
        .max(center_b.norm());
    if (radius_a - radius_b).abs() > 1e-7 * scale {
        return None;
    }
    // Outward cap normals of one closed tube point opposite ways.
    if normal_a.dot(normal_b) > -1.0 + 1e-7 {
        return None;
    }
    let normal = normal_a;
    let delta = center_b - center_a;
    let length = delta.norm();
    if !(length.is_finite() && length > 1e-9 * scale) {
        return None;
    }
    let axis = delta * (1.0 / length);
    let along = normal.dot(axis);
    if along.abs() <= 1e-7 {
        return None;
    }
    // Check the lateral surface really is the translated circle the two caps
    // describe, not some unrelated B-spline patch that happens to fit the shell
    // layout.
    let FaceSurface::BSpline(surface) = &shape.face(lateral_index).surface else {
        return None;
    };
    let tolerance = 1e-6 * scale;
    for step in 0..=8 {
        let u = step as f64 / 8.0;
        for v in [0.0, 1.0] {
            let point = surface.point(u, v).ok()?;
            let s = normal.dot(point);
            let t = (s - normal.dot(center_a)) / along;
            let axis_point = center_a + axis * t;
            let offset = point - axis_point;
            let axial = offset.dot(normal);
            let radial = (offset - normal * axial).norm();
            if axial.abs() > tolerance || (radial - radius_a).abs() > tolerance {
                return None;
            }
        }
    }
    Some(TubeInfo {
        normal,
        center_a,
        center_b,
        radius: radius_a,
    })
}

/// Cut one oblique circular sweep by a concentric parallel-cap tube that is
/// strictly narrower. Returns `Ok(None)` when the operands are not tubes this
/// path understands, so the caller can fall back to the general boolean path.
pub(crate) fn cut_coaxial_tubes(
    base: &Shape,
    tools: &[Shape],
) -> Result<Option<Shape>, ShapeError> {
    if tools.len() != 1 {
        return Ok(None);
    }
    let Some(base_tube) = recognize_oblique_tube(base) else {
        return Ok(None);
    };
    let Some(tool_tube) = recognize_oblique_tube(&tools[0]) else {
        return Ok(None);
    };
    let normal = base_tube.normal;
    if tool_tube.normal.dot(normal).abs() < 1.0 - 1e-7 {
        return Ok(None);
    }
    let base_axis_raw = base_tube.center_b - base_tube.center_a;
    let base_length = base_axis_raw.norm();
    let axis = base_axis_raw * (1.0 / base_length);
    let q = base_tube.center_a;
    let scale = 1.0_f64
        .max(q.norm())
        .max(base_tube.center_b.norm())
        .max(tool_tube.center_a.norm())
        .max(tool_tube.center_b.norm())
        .max(base_tube.radius);
    let tol = 1e-7 * scale;
    for point in [tool_tube.center_a, tool_tube.center_b] {
        let w = point - q;
        let off_line = (w - axis * w.dot(axis)).norm();
        if off_line > tol {
            return Ok(None);
        }
    }
    let base_s0 = normal.dot(base_tube.center_a);
    let base_s1 = normal.dot(base_tube.center_b);
    let (b0, b1) = if base_s0 <= base_s1 {
        (base_s0, base_s1)
    } else {
        (base_s1, base_s0)
    };
    let tool_s0 = normal.dot(tool_tube.center_a);
    let tool_s1 = normal.dot(tool_tube.center_b);
    let (t0, t1) = if tool_s0 <= tool_s1 {
        (tool_s0, tool_s1)
    } else {
        (tool_s1, tool_s0)
    };
    let big = base_tube.radius;
    let small = tool_tube.radius;
    if small >= big - 1e-9 * scale || small <= 1e-9 * scale {
        return Ok(None);
    }
    let overlap0 = b0.max(t0);
    let overlap1 = b1.min(t1);
    if overlap1 <= overlap0 + 1e-9 * scale {
        return Ok(None);
    }
    // A tool wholly enclosed by the base leaves a second, disconnected shell:
    // an internal void. That needs multi-shell solids, so leave it to the
    // general boolean path (which refuses a B-spline operand by name).
    if t0 > b0 + tol && t1 < b1 - tol {
        return Ok(None);
    }
    let along = normal.dot(axis);
    if along.abs() <= 1e-7 {
        return Ok(None);
    }
    let center_at = |s: f64| q + axis * ((s - normal.dot(q)) / along);
    let x_o = Frame::new(Vec3::ZERO, normal)?.x();
    let y_o = normal.cross(x_o);

    let mut builder = ShapeBuilder::new();
    let mut faces = Vec::new();
    let outer = add_oblique_lateral(
        &mut builder,
        &mut faces,
        (center_at(b0), center_at(b1)),
        normal,
        (x_o, y_o),
        big,
        false,
    )?;
    let inner = add_oblique_lateral(
        &mut builder,
        &mut faces,
        (center_at(overlap0), center_at(overlap1)),
        normal,
        (x_o, y_o),
        small,
        true,
    )?;
    let covered = |s: f64| t0 <= s + tol && t1 >= s - tol;
    // Base low cap: outward normal -normal.
    let low_center = center_at(b0);
    if covered(b0) {
        add_cap_face(
            &mut builder,
            low_center,
            -normal,
            &outer,
            outer.start_edge,
            Some((&inner, inner.start_edge)),
            &mut faces,
        )?;
    } else {
        add_cap_face(
            &mut builder,
            low_center,
            -normal,
            &outer,
            outer.start_edge,
            None,
            &mut faces,
        )?;
    }
    // Base high cap: outward normal +normal.
    let high_center = center_at(b1);
    if covered(b1) {
        add_cap_face(
            &mut builder,
            high_center,
            normal,
            &outer,
            outer.end_edge,
            Some((&inner, inner.end_edge)),
            &mut faces,
        )?;
    } else {
        add_cap_face(
            &mut builder,
            high_center,
            normal,
            &outer,
            outer.end_edge,
            None,
            &mut faces,
        )?;
    }
    // A tool end cap inside the base leaves a circular floor or ceiling.
    if t0 > b0 + tol && t0 < b1 - tol {
        add_cap_face(
            &mut builder,
            center_at(t0),
            normal,
            &inner,
            inner.start_edge,
            None,
            &mut faces,
        )?;
    }
    if t1 > b0 + tol && t1 < b1 - tol {
        add_cap_face(
            &mut builder,
            center_at(t1),
            -normal,
            &inner,
            inner.end_edge,
            None,
            &mut faces,
        )?;
    }
    let mut shape = builder.finish();
    shape.add_solid(Shell { faces }, SolidClass::General);
    Ok(Some(shape))
}
