//! Triangulation of a B-rep and STL output.
//!
//! Ported from the meaning of OCCT `src/BRepMesh/BRepMesh_IncrementalMesh.hxx`
//! and `src/StlAPI/StlAPI_Writer.hxx` (tag V7_8_1), which mesh each face within
//! a deflection and write the triangles as STL. Changed for Rust on
//! 2026-12-14 and rewritten on 2026-12-16: as in OCCT, every edge is
//! discretised once and both faces that meet at it use the same points; each
//! face is then filled between its own boundary segments (see `face`).
//!
//! [`mesh`] never returns a mesh it has not checked: every undirected edge is
//! shared by exactly two triangles, one each way (two sheets that touch along a
//! tangent line have one sheet split there so the line still has two incident
//! triangles), no triangle is degenerate, at the coordinates written to the
//! text formats (ASCII STL and 3MF), and the enclosed volume agrees with the
//! exact one within the deflection. The exact coordinates are checked rather
//! than single precision because a sliver a millionth of the model wide stays
//! a valid mesh in the written text even where single precision would round
//! its two sides together.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;
use std::fmt::Write as _;

use kern_math::Vec3;
use kern_topo::{EdgeCurve, Face, FaceSurface, Shape, ShapeError, Solid, WireKind};

mod cdt;
mod face;
mod threemf;

pub use threemf::write_3mf;

/// How finely a shape is triangulated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshOptions {
    /// Largest allowed distance between a triangle and the exact surface, in
    /// model units. Always positive and finite.
    pub deflection: f64,
    /// Largest allowed turn between neighbouring triangle normals (and along
    /// sampled curves), in radians. `None` keeps the mesher's default half
    /// radian per boundary segment and 0.55 radian between interior normals.
    pub angle: Option<f64>,
    /// Largest allowed triangle edge length, in model units. `None` leaves
    /// edge length limited only by the deflection and angle. A face whose
    /// triangles would be longer is refined (including flat faces).
    pub max_edge: Option<f64>,
    /// If set, retry with a finer deflection until the signed mesh volume is
    /// within this relative fraction of the exact B-rep volume. The requested
    /// `deflection` stays an upper bound; the mesher may triangulate finer to
    /// meet it. `None` uses the deflection alone.
    pub volume_tolerance: Option<f64>,
}

impl MeshOptions {
    /// Deflection-only options, matching [`mesh`].
    pub fn new(deflection: f64) -> Self {
        Self {
            deflection,
            angle: None,
            max_edge: None,
            volume_tolerance: None,
        }
    }
}

/// Why a shape could not be meshed.
#[derive(Debug, Clone, PartialEq)]
pub enum MeshError {
    /// The deflection is not a finite positive length.
    BadDeflection {
        /// The value that was given.
        deflection: f64,
    },
    /// The angle tolerance is not a finite positive angle.
    BadAngle {
        /// The value that was given, in radians.
        angle: f64,
    },
    /// The maximum edge length is not a finite positive length.
    BadMaxEdge {
        /// The value that was given.
        max_edge: f64,
    },
    /// The volume tolerance is not a finite positive fraction.
    BadVolumeTolerance {
        /// The value that was given.
        tolerance: f64,
    },
    /// There is no solid to mesh.
    NoSolid,
    /// A face domain this mesher does not know.
    UnsupportedDomain {
        /// The face that carries it.
        face: usize,
    },
    /// A region whose triangles all collapse has no usable normal.
    DegenerateFace {
        /// The face that collapsed.
        face: usize,
    },
    /// The triangles that came out are not a printable solid, so none are
    /// returned.
    Unprintable {
        /// What is wrong with them.
        reason: String,
    },
    /// The topology layer refused a value.
    Shape(ShapeError),
    /// The math layer refused a value.
    Math(kern_math::MathError),
}

impl From<ShapeError> for MeshError {
    fn from(error: ShapeError) -> Self {
        Self::Shape(error)
    }
}

impl From<kern_math::MathError> for MeshError {
    fn from(error: kern_math::MathError) -> Self {
        Self::Math(error)
    }
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadDeflection { deflection } => write!(
                f,
                "the deflection {deflection} is not a finite positive length"
            ),
            Self::BadAngle { angle } => write!(
                f,
                "the angle tolerance {angle} is not a finite positive angle in radians"
            ),
            Self::BadMaxEdge { max_edge } => write!(
                f,
                "the maximum edge length {max_edge} is not a finite positive length"
            ),
            Self::BadVolumeTolerance { tolerance } => write!(
                f,
                "the volume tolerance {tolerance} is not a finite positive fraction"
            ),
            Self::NoSolid => write!(f, "there is no solid to mesh"),
            Self::UnsupportedDomain { face } => {
                write!(f, "face {face} has a region this mesher does not know")
            }
            Self::DegenerateFace { face } => {
                write!(f, "face {face} has no triangle with a usable normal")
            }
            Self::Unprintable { reason } => write!(f, "{reason}"),
            Self::Shape(error) => write!(f, "shape: {error}"),
            Self::Math(error) => write!(f, "math: {error}"),
        }
    }
}

impl std::error::Error for MeshError {}

/// A closed triangle mesh: shared vertices, counter-clockwise triangles whose
/// normals point out of the solid.
#[derive(Debug, Clone, PartialEq)]
pub struct TriangleMesh {
    vertices: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
}

impl TriangleMesh {
    /// The welded vertices.
    pub fn vertices(&self) -> &[Vec3] {
        &self.vertices
    }

    /// The triangles, as indices into `vertices()`.
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    /// The outward unit normal of one triangle.
    pub fn normal(&self, triangle: usize) -> Option<Vec3> {
        let [a, b, c] = *self.triangles.get(triangle)?;
        let a = self.vertices[a as usize];
        let b = self.vertices[b as usize];
        let c = self.vertices[c as usize];
        (b - a).cross(c - a).normalized()
    }

    /// The signed volume of the triangle soup, by the divergence theorem. A
    /// closed, outward-oriented mesh gives the solid's volume.
    pub fn volume(&self) -> f64 {
        let mut six = 0.0;
        // Measured from a point of the mesh itself: far from the origin, the
        // tetrahedra to the origin would drown a small part in round-off.
        let Some(&from) = self.vertices.first() else {
            return 0.0;
        };
        for [a, b, c] in &self.triangles {
            let a = self.vertices[*a as usize] - from;
            let b = self.vertices[*b as usize] - from;
            let c = self.vertices[*c as usize] - from;
            six += a.dot(b.cross(c));
        }
        six / 6.0
    }
}

/// The largest number of points one edge may add before it is refused.
const EDGE_POINT_LIMIT: usize = 2_000_000;

/// The largest sagitta of a free chord the mesher accepts, as a fraction of
/// the requested deflection. A quadratic surface patch deviates at least as
/// far at the midpoint of its worst edge and at most 4/3 of that inside the
/// triangle, so 0.25 keeps every triangle within 1/3 of the deflection
/// (0.0167 mm at the CLI's 0.05 mm default).
pub(crate) const CHORD_FRACTION: f64 = 0.25;

/// The sagitta per parameter direction of a closed grid (a whole sphere or
/// torus) as a fraction of the deflection. Each quad is split along a diagonal
/// whose own sagitta is the sum of the two directions', so 0.175 keeps it at
/// 0.35 of the deflection.
pub(crate) const WHOLE_FRACTION: f64 = 0.175;

/// The number of segments a circle of `radius` needs so that the chord stays
/// within `deflection` of the arc, optionally also keeping the turn per
/// segment at most `angle` radians and the chord at most `max_edge` long.
/// Without explicit limits this keeps the turn per segment at most half a
/// radian, like OCCT's default angular deflection.
fn circle_segments_with(
    radius: f64,
    deflection: f64,
    angle: Option<f64>,
    max_edge: Option<f64>,
) -> usize {
    if !(radius.is_finite() && radius > 0.0) {
        return 8;
    }
    let by_sagitta = std::f64::consts::PI * (radius / (2.0 * deflection)).sqrt();
    let by_angle = angle.map_or(TAU / 0.5, |limit| TAU / limit);
    let by_edge = max_edge.map_or(0.0, |limit| TAU * radius / limit);
    let count = by_sagitta.max(by_angle).max(by_edge).ceil();
    if !count.is_finite() || count > EDGE_POINT_LIMIT as f64 {
        return EDGE_POINT_LIMIT;
    }
    (count as usize).clamp(8, EDGE_POINT_LIMIT)
}

/// The number of segments a circle of `radius` needs so that the chord stays
/// within `deflection` of the arc. Also keeps the turn per segment at most
/// half a radian, like OCCT's default angular deflection.
#[cfg(test)]
fn circle_segments(radius: f64, deflection: f64) -> usize {
    circle_segments_with(radius, deflection, None, None)
}

/// Parameters strictly inside `(first, last)` where one world coordinate of
/// `curve` reaches an extreme. Sampling these makes the mesh bounding box
/// include the exact bounding box of every boundary curve, instead of
/// stopping one chord short of it.
fn extremum_parameters(
    curve: &EdgeCurve,
    first: f64,
    last: f64,
    target: (kern_math::Vec3, kern_math::Vec3),
) -> Result<Vec<f64>, MeshError> {
    let (lo, hi) = if first <= last {
        (first, last)
    } else {
        (last, first)
    };
    if !(lo.is_finite() && hi.is_finite()) || hi <= lo {
        return Ok(Vec::new());
    }
    let tol = 1e-11 * (1.0 + lo.abs().max(hi.abs()));
    let mut out: Vec<f64> = Vec::new();
    let mut push = |t: f64| {
        if t > lo + tol && t < hi - tol && t.is_finite() {
            out.push(t);
        }
    };
    let component = |v: kern_math::Vec3, axis: usize| match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    };
    match curve {
        EdgeCurve::Line(_) => {}
        EdgeCurve::Circle(circle) => {
            let frame = circle.frame();
            let radius = circle.radius();
            let ex = frame.x();
            let ey = frame.y();
            for axis in 0..3 {
                let a = radius * component(ex, axis);
                let b = radius * component(ey, axis);
                if a == 0.0 && b == 0.0 {
                    continue;
                }
                let turn = b.atan2(a);
                let k_first = ((lo - turn) / std::f64::consts::PI).ceil() as i64;
                let k_last = ((hi - turn) / std::f64::consts::PI).floor() as i64;
                for k in k_first..=k_last {
                    push(turn + k as f64 * std::f64::consts::PI);
                }
            }
        }
        EdgeCurve::Ellipse(ellipse) => {
            let frame = ellipse.frame();
            let (major, minor) = ellipse.radii();
            let ex = frame.x();
            let ey = frame.y();
            for axis in 0..3 {
                let a = major * component(ex, axis);
                let b = minor * component(ey, axis);
                if a == 0.0 && b == 0.0 {
                    continue;
                }
                let turn = b.atan2(a);
                let k_first = ((lo - turn) / std::f64::consts::PI).ceil() as i64;
                let k_last = ((hi - turn) / std::f64::consts::PI).floor() as i64;
                for k in k_first..=k_last {
                    push(turn + k as f64 * std::f64::consts::PI);
                }
            }
        }
        EdgeCurve::BSpline(spline) => {
            // Sample each knot span on its own, exactly as the bounding-box
            // code does: a B-spline can bend only between knots, and crossing
            // a knot in one step makes a derivative jump look like an extreme.
            let domain = spline.domain();
            let low = lo.clamp(domain.0, domain.1);
            let high = hi.clamp(domain.0, domain.1);
            if high <= low {
                return Ok(Vec::new());
            }
            let mut breaks = vec![low, high];
            for &knot in spline.expanded_knots() {
                if knot > low && knot < high {
                    breaks.push(knot);
                }
            }
            breaks.sort_by(|a, b| a.total_cmp(b));
            breaks.dedup_by(|a, b| (*a - *b).abs() <= 1e-14 * (1.0 + a.abs() + b.abs()));
            for pair in breaks.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if b <= a {
                    continue;
                }
                let steps = 32_usize;
                let mut ts = Vec::with_capacity(steps + 1);
                for step in 0..=steps {
                    ts.push(a + (b - a) * step as f64 / steps as f64);
                }
                ts[steps] = b;
                for axis in 0..3 {
                    let mut d1s = Vec::with_capacity(steps + 1);
                    let mut d2s = Vec::with_capacity(steps + 1);
                    for &t in &ts {
                        let (_, d1) = spline.d1(t)?;
                        let (_, _, d2) = spline.d2(t)?;
                        d1s.push(component(d1, axis));
                        d2s.push(component(d2, axis));
                    }
                    for step in 0..steps {
                        let (t0, t1) = (ts[step], ts[step + 1]);
                        let (d0, d1) = (d1s[step], d1s[step + 1]);
                        if d0 == 0.0 {
                            push(t0);
                            continue;
                        }
                        if d1 == 0.0 {
                            push(t1);
                            continue;
                        }
                        if (d0 < 0.0) != (d1 < 0.0) {
                            if let Some(t) = bisect_bspline(spline, axis, t0, t1)? {
                                push(t);
                            }
                            continue;
                        }
                        let (e0, e1) = (d2s[step], d2s[step + 1]);
                        if e0 != 0.0 && e1 != 0.0 && (e0 < 0.0) != (e1 < 0.0) {
                            let mut pa = t0;
                            let mut pb = t1;
                            let mut fa = e0;
                            for _ in 0..70 {
                                let mid = 0.5 * (pa + pb);
                                if mid <= pa || mid >= pb {
                                    break;
                                }
                                let (_, _, d2) = spline.d2(mid)?;
                                let fm = component(d2, axis);
                                if (fa < 0.0) != (fm < 0.0) {
                                    pb = mid;
                                } else {
                                    pa = mid;
                                    fa = fm;
                                }
                            }
                            let inner = 0.5 * (pa + pb);
                            let (_, derivative) = spline.d1(inner)?;
                            let dm = component(derivative, axis);
                            if dm == 0.0 {
                                push(inner);
                            } else if (dm < 0.0) != (d0 < 0.0) {
                                if let Some(t) = bisect_bspline(spline, axis, t0, inner)? {
                                    push(t);
                                }
                                if let Some(t) = bisect_bspline(spline, axis, inner, t1)? {
                                    push(t);
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => {
            // Other curves are sampled for a sign change of each coordinate's
            // derivative, then the root is bisected. A derivative that dips
            // through zero and comes back within one sample is found through
            // the sign change of its own derivative.
            let steps = 96_usize;
            let dx = (hi - lo) / steps as f64;
            let mut ts = Vec::with_capacity(steps + 1);
            for step in 0..=steps {
                ts.push(lo + dx * step as f64);
            }
            ts[steps] = hi;
            for axis in 0..3 {
                let mut d1s = Vec::with_capacity(steps + 1);
                let mut d2s = Vec::with_capacity(steps + 1);
                for &t in &ts {
                    let (_, d1) = curve.d1(t)?;
                    let (_, _, d2) = curve.d2(t)?;
                    d1s.push(component(d1, axis));
                    d2s.push(component(d2, axis));
                }
                for step in 0..steps {
                    let (t0, t1) = (ts[step], ts[step + 1]);
                    let (d0, d1) = (d1s[step], d1s[step + 1]);
                    if d0 == 0.0 {
                        push(t0);
                        continue;
                    }
                    if d1 == 0.0 {
                        push(t1);
                        continue;
                    }
                    if (d0 < 0.0) != (d1 < 0.0) {
                        if let Some(t) = bisect_derivative(curve, axis, t0, t1)? {
                            push(t);
                        }
                        continue;
                    }
                    let (e0, e1) = (d2s[step], d2s[step + 1]);
                    if e0 != 0.0 && e1 != 0.0 && (e0 < 0.0) != (e1 < 0.0) {
                        let mut a = t0;
                        let mut b = t1;
                        let mut fa = e0;
                        for _ in 0..70 {
                            let mid = 0.5 * (a + b);
                            if mid <= a || mid >= b {
                                break;
                            }
                            let (_, _, d2) = curve.d2(mid)?;
                            let fm = component(d2, axis);
                            if (fa < 0.0) != (fm < 0.0) {
                                b = mid;
                            } else {
                                a = mid;
                                fa = fm;
                            }
                        }
                        let inner = 0.5 * (a + b);
                        let (_, derivative) = curve.d1(inner)?;
                        let dm = component(derivative, axis);
                        if dm == 0.0 {
                            push(inner);
                        } else if (dm < 0.0) != (d0 < 0.0) {
                            if let Some(t) = bisect_derivative(curve, axis, t0, inner)? {
                                push(t);
                            }
                            if let Some(t) = bisect_derivative(curve, axis, inner, t1)? {
                                push(t);
                            }
                        }
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.total_cmp(b));
    out.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * (1.0 + a.abs() + b.abs()));
    // Only the parameters whose point is an extreme of the whole shape's
    // bounding box are needed: other local extremes would add slivers along
    // a wiggly boundary without changing the box.
    let (low, high) = target;
    let span = (high - low).norm().max(1.0);
    let tolerance = 1e-9 * span;
    let component_of = |v: kern_math::Vec3, axis: usize| match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    };
    let mut values: Vec<(f64, kern_math::Vec3)> = Vec::with_capacity(out.len() + 2);
    for &t in &out {
        values.push((t, curve.point(t)?));
    }
    let ends = [(lo, curve.point(lo)?), (hi, curve.point(hi)?)];
    let mut keep = vec![false; out.len()];
    for axis in 0..3 {
        let want_low = component_of(low, axis);
        let want_high = component_of(high, axis);
        for (bound, is_low) in [(want_low, true), (want_high, false)] {
            let mut best: Option<(f64, usize)> = None;
            for (index, &(_t, p)) in values.iter().enumerate() {
                let value = component_of(p, axis);
                let better = match best {
                    None => true,
                    Some((current, _)) => {
                        if is_low {
                            value < current
                        } else {
                            value > current
                        }
                    }
                };
                if better {
                    best = Some((value, index));
                }
            }
            for &(_, p) in &ends {
                let value = component_of(p, axis);
                let better = match best {
                    None => true,
                    Some((current, _)) => {
                        if is_low {
                            value < current
                        } else {
                            value > current
                        }
                    }
                };
                if better {
                    best = Some((value, usize::MAX));
                }
            }
            if let Some((value, index)) = best {
                if index != usize::MAX && (value - bound).abs() <= tolerance {
                    keep[index] = true;
                }
            }
        }
    }
    let mut kept = Vec::with_capacity(out.len());
    for (index, &t) in out.iter().enumerate() {
        if keep[index] {
            kept.push(t);
        }
    }
    Ok(kept)
}

/// Bisect one coordinate's derivative on `[t0, t1]`, where it changes sign,
/// and return a root. `None` when the root is exactly at an end.
fn bisect_derivative(
    curve: &EdgeCurve,
    axis: usize,
    t0: f64,
    t1: f64,
) -> Result<Option<f64>, MeshError> {
    let component = |v: kern_math::Vec3| match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    };
    let (_, d1) = curve.d1(t0)?;
    let d0 = component(d1);
    if d0 == 0.0 {
        return Ok(None);
    }
    let mut lo = t0;
    let mut hi = t1;
    let mut dlo = d0;
    for _ in 0..70 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        let (_, derivative) = curve.d1(mid)?;
        let dm = component(derivative);
        if dm == 0.0 {
            return Ok(Some(mid));
        }
        if (dlo < 0.0) != (dm < 0.0) {
            hi = mid;
        } else {
            lo = mid;
            dlo = dm;
        }
    }
    Ok(Some(0.5 * (lo + hi)))
}

/// Bisect one coordinate's derivative of a B-spline on `[t0, t1]`.
fn bisect_bspline(
    spline: &kern_math::BSplineCurve,
    axis: usize,
    t0: f64,
    t1: f64,
) -> Result<Option<f64>, MeshError> {
    let component = |v: kern_math::Vec3| match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    };
    let (_, d1) = spline.d1(t0)?;
    let d0 = component(d1);
    if d0 == 0.0 {
        return Ok(None);
    }
    let mut lo = t0;
    let mut hi = t1;
    let mut dlo = d0;
    for _ in 0..70 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        let (_, derivative) = spline.d1(mid)?;
        let dm = component(derivative);
        if dm == 0.0 {
            return Ok(Some(mid));
        }
        if (dlo < 0.0) != (dm < 0.0) {
            hi = mid;
        } else {
            lo = mid;
            dlo = dm;
        }
    }
    Ok(Some(0.5 * (lo + hi)))
}

/// Merge extra parameters into a sorted list of stops and drop duplicates.
/// An extra parameter is kept only when its point actually moves the bounding
/// box beyond the stops already there (including both edge ends): a numerical
/// wiggle beside an existing sample would otherwise add slivers without
/// making the box any closer to the exact one.
fn merge_stops(
    stops: Vec<f64>,
    extra: Vec<f64>,
    curve: &EdgeCurve,
    first: f64,
    last: f64,
    target: (kern_math::Vec3, kern_math::Vec3),
) -> Result<Vec<f64>, MeshError> {
    if extra.is_empty() {
        return Ok(stops);
    }
    let descending = stops.len() >= 2 && stops[0] > stops[stops.len() - 1];
    let (low, high) = target;
    let scale = (high - low)
        .norm()
        .max(low.x.abs())
        .max(low.y.abs())
        .max(low.z.abs())
        .max(high.x.abs())
        .max(high.y.abs())
        .max(high.z.abs())
        .max(1.0);
    let meaningful = 1e-9 * scale;
    let component = |v: kern_math::Vec3, axis: usize| match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    };
    let mut base = [f64::INFINITY; 3];
    let mut top = [f64::NEG_INFINITY; 3];
    let mut sample = |t: f64| -> Result<(), MeshError> {
        let p = curve.point(t)?;
        for axis in 0..3 {
            let value = component(p, axis);
            base[axis] = base[axis].min(value);
            top[axis] = top[axis].max(value);
        }
        Ok(())
    };
    sample(first)?;
    sample(last)?;
    for &t in &stops {
        sample(t)?;
    }
    let (first_asc, last_asc) = if first <= last {
        (first, last)
    } else {
        (last, first)
    };
    let mut base_points: Vec<kern_math::Vec3> = Vec::with_capacity(stops.len() + 2);
    base_points.push(curve.point(first_asc)?);
    for &t in stops.iter().filter(|t| **t > first_asc && **t < last_asc) {
        base_points.push(curve.point(t)?);
    }
    base_points.push(curve.point(last_asc)?);
    // An extremum that lands within a hair of an existing sample (or of an
    // edge end) would add a chord far shorter than its neighbours, which
    // turns into sliver triangles and, on a periodic face, can even make two
    // boundary points coincide in the chart. Its bbox gain is below the
    // relative tolerance the mesh promises, so leave it out.
    let close = 1e-6 * scale;
    let mut keep = Vec::with_capacity(extra.len());
    for &t in &extra {
        if !(t > first_asc && t < last_asc) {
            continue;
        }
        let p = curve.point(t)?;
        let mut better = false;
        for axis in 0..3 {
            let value = component(p, axis);
            let at_low = (value - component(low, axis)).abs() <= 1e-9 * scale;
            let at_high = (value - component(high, axis)).abs() <= 1e-9 * scale;
            if at_low && base[axis] - value > meaningful {
                better = true;
            }
            if at_high && value - top[axis] > meaningful {
                better = true;
            }
        }
        if better && base_points.iter().all(|&q| (p - q).norm() > close) {
            keep.push(t);
        }
    }
    if keep.is_empty() {
        return Ok(stops);
    }
    let param_scale = 1.0 + first_asc.abs().max(last_asc.abs());
    let mut base: Vec<f64> = vec![first_asc];
    base.extend(
        stops
            .iter()
            .copied()
            .filter(|&t| t > first_asc && t < last_asc),
    );
    base.push(last_asc);
    base.sort_by(|a, b| a.total_cmp(b));
    base.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * param_scale);
    let (mut min_gap, mut max_gap) = (f64::INFINITY, 0.0_f64);
    for pair in base.windows(2) {
        let gap = pair[1] - pair[0];
        min_gap = min_gap.min(gap);
        max_gap = max_gap.max(gap);
    }
    let uniform = max_gap > 0.0 && max_gap - min_gap <= 1e-9 * max_gap;
    if uniform {
        // A uniform edge with extrema merged in: re-space each arc between
        // the edge ends and the kept extrema into equal steps no longer than
        // the original pitch. Inserting an extremum between two samples would
        // otherwise leave chords about half as long beside it, which turn
        // into flat sliver triangles on the faces touching the edge; removing
        // nearby samples instead would let the gap grow and the chord sag
        // past the deflection. Re-spacing keeps every chord close to the
        // original pitch, with no short chords and none longer.
        // Keep every exact bounding-box extremum, not just the ones that beat
        // the original samples: re-spacing drops the original samples, so an
        // extremum the original grid happened to hit (such as the leftmost
        // point of a circle sampled with an even number of steps) must be
        // carried into the new grid or the box would stop a chord short.
        let mut required: Vec<f64> = vec![first_asc, last_asc];
        required.extend(keep.iter().copied().filter(|t| t.is_finite()));
        for &t in &stops {
            if !(t > first_asc && t < last_asc) {
                continue;
            }
            let p = curve.point(t)?;
            let on_box = (0..3).any(|axis| {
                let value = component(p, axis);
                (value - component(low, axis)).abs() <= meaningful
                    || (value - component(high, axis)).abs() <= meaningful
            });
            if on_box {
                required.push(t);
            }
        }
        required.sort_by(|a, b| a.total_cmp(b));
        required.dedup_by(|a, b| (*a - *b).abs() <= 1e-9 * max_gap);
        let mut out: Vec<f64> = Vec::new();
        for (k, pair) in required.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let span = b - a;
            if k > 0 {
                out.push(a);
            }
            if !span.is_finite() || span <= 0.0 {
                continue;
            }
            let count = (span / max_gap - 1e-12).ceil();
            let m = if count.is_finite() && count >= 1.0 {
                count as usize
            } else {
                1
            };
            for j in 1..m {
                out.push(a + span * j as f64 / m as f64);
            }
        }
        if !out.iter().all(|t| t.is_finite()) {
            return Ok(stops);
        }
        if descending {
            out.reverse();
        }
        return Ok(out);
    }
    // An adaptive edge whose stops are not evenly spaced: adding an extremum
    // right beside a stop would leave one chord a tiny fraction of its
    // neighbours, which turns into sliver triangles. When it is that close,
    // move the stop onto the extremum; the gap grows by less than a quarter
    // of its own length, while the extremum itself stays exact.
    let mut out = base;
    let mut added = Vec::new();
    for &t in &keep {
        let mut nearest: Option<(f64, usize)> = None;
        for (index, &value) in out
            .iter()
            .enumerate()
            .take(out.len().saturating_sub(1))
            .skip(1)
        {
            let distance = (value - t).abs();
            if nearest.is_none_or(|(known, _)| distance < known) {
                nearest = Some((distance, index));
            }
        }
        if let Some((distance, index)) = nearest {
            let before = out[index] - out[index - 1];
            let after = out[index + 1] - out[index];
            if distance < 0.25 * before.min(after) {
                out[index] = t;
                continue;
            }
        }
        added.push(t);
    }
    out.extend(added);
    out.sort_by(|a, b| a.total_cmp(b));
    out.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * param_scale);
    // `base` carries the two edge ends for the gap checks above; only the
    // parameters strictly inside the edge are returned, as the caller adds
    // the ends itself.
    let margin = 1e-12 * param_scale;
    out.retain(|&t| t > first_asc + margin && t < last_asc - margin);
    if descending {
        out.reverse();
    }
    Ok(out)
}

/// The points a face may use: the ones on the edges, which all faces share and
/// none may change, and after them the ones it adds itself.
struct Points<'a> {
    shared: &'a [Vec3],
    own: Vec<Vec3>,
}

impl Points<'_> {
    fn len(&self) -> usize {
        self.shared.len() + self.own.len()
    }

    /// Forget the points added since there were `count` of them.
    fn truncate(&mut self, count: usize) {
        self.own.truncate(count.saturating_sub(self.shared.len()));
    }
}

impl std::ops::Index<usize> for Points<'_> {
    type Output = Vec3;

    fn index(&self, index: usize) -> &Vec3 {
        match index.checked_sub(self.shared.len()) {
            Some(own) => &self.own[own],
            None => &self.shared[index],
        }
    }
}

/// The points and triangles of one solid, or of one of its faces, while it is
/// being meshed.
struct Builder<'a> {
    points: Points<'a>,
    triangles: Vec<[u32; 3]>,
    /// Whether to add points only to make the triangles more even.
    even: bool,
}

impl Builder<'_> {
    fn add(&mut self, point: Vec3) -> Result<u32, cdt::Failure> {
        let id = u32::try_from(self.points.len())
            .ok()
            .filter(|&id| id < u32::MAX)
            .ok_or("the mesh needs more vertices than an STL index can hold")?;
        self.points.own.push(point);
        Ok(id)
    }
}

/// The parameters strictly inside an edge at which to sample it.
fn edge_parameters(
    curve: &EdgeCurve,
    first: f64,
    last: f64,
    options: &MeshOptions,
    target: (kern_math::Vec3, kern_math::Vec3),
) -> Result<Vec<f64>, MeshError> {
    let deflection = options.deflection;
    let even = |n: usize| -> Vec<f64> {
        (1..n)
            .map(|i| first + (last - first) * i as f64 / n as f64)
            .collect()
    };
    let too_many = || unprintable("an edge needs more points than the mesher allows");
    match curve {
        EdgeCurve::Line(_) => {
            let Some(limit) = options.max_edge else {
                return Ok(Vec::new());
            };
            let length = (curve.point(last)? - curve.point(first)?).norm();
            let count = (length / limit).ceil();
            if !count.is_finite() || count > EDGE_POINT_LIMIT as f64 {
                return Err(too_many());
            }
            let n = (count as usize).max(1);
            Ok(if n <= 1 { Vec::new() } else { even(n) })
        }
        EdgeCurve::Circle(circle) => {
            let full = circle_segments_with(
                circle.radius(),
                0.15 * deflection,
                options.angle,
                options.max_edge,
            );
            // Round counts a few parts per million above an integer down to
            // that integer: two arcs of almost the same length (the two sides
            // of a crescent a millionth of a radius wide) must get the same
            // number of segments, or their chords drift out of phase and cross
            // even though the arcs themselves stay apart.
            let raw = (last - first).abs() / TAU * full as f64;
            let count = raw - 1e-6 * raw.max(1.0);
            if !count.is_finite() || count > EDGE_POINT_LIMIT as f64 {
                return Err(too_many());
            }
            // Two at least, or the arc would coincide with its own chord.
            let stops = even((count.ceil() as usize).max(2));
            let extra = extremum_parameters(curve, first, last, target)?;
            merge_stops(stops, extra, curve, first, last, target)
        }
        EdgeCurve::BSpline(spline)
            if spline.degree() == 1 && options.max_edge.is_none() && options.angle.is_none() =>
        {
            // A degree-1 B-spline is an exact polyline: its corners are the
            // interior knots and each span between them is a straight line.
            // Keep the knots needed to stay within the chord tolerance of that
            // polyline, so straight runs do not gather extra points (and near
            // collinear corners do not make sliver triangles).
            let domain = spline.domain();
            let low = first.min(last).clamp(domain.0, domain.1);
            let high = first.max(last).clamp(domain.0, domain.1);
            if high <= low {
                return Ok(Vec::new());
            }
            let mut params = vec![first];
            params.extend(
                spline
                    .expanded_knots()
                    .iter()
                    .copied()
                    .filter(|&knot| knot > low && knot < high),
            );
            params.sort_by(|a, b| a.total_cmp(b));
            params.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * (1.0 + a.abs() + b.abs()));
            params.push(last);
            if first > last {
                params.reverse();
            }
            let points: Vec<Vec3> = params
                .iter()
                .map(|&t| curve.point(t))
                .collect::<Result<Vec<_>, _>>()?;
            let tolerance = CHORD_FRACTION * deflection;
            let last_index = params.len() - 1;
            let mut keep = vec![false; params.len()];
            keep[0] = true;
            keep[last_index] = true;
            let mut ranges = vec![(0usize, last_index)];
            while let Some((i, j)) = ranges.pop() {
                if j <= i + 1 {
                    continue;
                }
                let (a, b) = (points[i], points[j]);
                let chord = b - a;
                let length_squared = chord.dot(chord);
                let mut worst = 0.0_f64;
                let mut worst_index = i;
                for (k, &p) in points.iter().enumerate().take(j).skip(i + 1) {
                    let t = if length_squared > 0.0 {
                        ((p - a).dot(chord) / length_squared).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let distance = (p - (a + chord * t)).norm();
                    if distance > worst {
                        worst = distance;
                        worst_index = k;
                    }
                }
                if worst > tolerance {
                    keep[worst_index] = true;
                    ranges.push((i, worst_index));
                    ranges.push((worst_index, j));
                }
            }
            let stops: Vec<f64> = params
                .iter()
                .zip(&keep)
                .filter_map(|(&t, &k)| k.then_some(t))
                .collect();
            let extra = extremum_parameters(curve, first, last, target)?;
            merge_stops(
                stops[1..stops.len() - 1].to_vec(),
                extra,
                curve,
                first,
                last,
                target,
            )
        }
        _ => {
            // Split until the middle of every piece is close to its chord,
            // the piece is short enough and its ends do not turn too far.
            let mut stops = vec![first];
            stops.extend(even(16));
            stops.push(last);
            let cos_angle = options.angle.map(f64::cos);
            for _ in 0..24 {
                let mut finer = Vec::with_capacity(2 * stops.len());
                let mut split = false;
                for pair in stops.windows(2) {
                    let (t0, t1) = (pair[0], pair[1]);
                    let (a, b) = (curve.point(t0)?, curve.point(t1)?);
                    let mid = 0.5 * (t0 + t1);
                    let mut need =
                        (curve.point(mid)? - (a + b) * 0.5).norm() > CHORD_FRACTION * deflection;
                    if let Some(limit) = options.max_edge {
                        need |= (b - a).norm() > limit;
                    }
                    if let Some(cos) = cos_angle {
                        let (_, ta) = curve.d1(t0)?;
                        let (_, tb) = curve.d1(t1)?;
                        if let (Some(ua), Some(ub)) = (ta.normalized(), tb.normalized()) {
                            need |= ua.dot(ub) < cos;
                        }
                    }
                    finer.push(t0);
                    if need {
                        finer.push(mid);
                        split = true;
                    }
                }
                finer.push(last);
                if finer.len() > EDGE_POINT_LIMIT {
                    return Err(too_many());
                }
                stops = finer;
                if !split {
                    break;
                }
            }
            stops.pop();
            stops.remove(0);
            let extra = extremum_parameters(curve, first, last, target)?;
            Ok(merge_stops(stops, extra, curve, first, last, target)?)
        }
    }
}

/// Whether a face is one closed loop of four straight lines meeting at right
/// angles with opposite sides equal: a box side or a plate face. Such a face
/// keeps its four corners; splitting its straight edges only adds rows of
/// triangles a flat rectangle does not need.
fn plain_rectangle_face(shape: &Shape, face: &Face) -> bool {
    if face.wires.len() != 1 {
        return false;
    }
    let WireKind::Edges(oriented) = &face.wires[0].kind else {
        return false;
    };
    if oriented.len() != 4 {
        return false;
    }
    let mut corners = Vec::with_capacity(4);
    let mut ends = Vec::with_capacity(4);
    for use_of in oriented {
        let Some(edge) = shape.edges().get(use_of.edge) else {
            return false;
        };
        if !matches!(edge.curve, EdgeCurve::Line(_)) {
            return false;
        }
        let (start, end) = if use_of.forward {
            (edge.start, edge.end)
        } else {
            (edge.end, edge.start)
        };
        let Some(&point) = shape.vertices().get(start).map(|v| &v.point) else {
            return false;
        };
        corners.push(point);
        ends.push(end);
    }
    for k in 0..4 {
        let next = oriented[(k + 1) % 4];
        let next_start = match next.forward {
            true => shape.edges()[next.edge].start,
            false => shape.edges()[next.edge].end,
        };
        if ends[k] != next_start {
            return false;
        }
    }
    let mut edges = [Vec3::ZERO; 4];
    let mut longest = 0.0_f64;
    for k in 0..4 {
        edges[k] = corners[(k + 1) % 4] - corners[k];
        longest = longest.max(edges[k].norm());
    }
    if longest.is_nan() || longest <= 0.0 {
        return false;
    }
    let short = 1e-9 * longest;
    for k in 0..4 {
        let (a, b) = (edges[k], edges[(k + 1) % 4]);
        let (la, lb) = (a.norm(), b.norm());
        if la <= short || lb <= short || a.dot(b).abs() > 1e-9 * la * lb {
            return false;
        }
        if (a + edges[(k + 2) % 4]).norm() > 1e-9 * la {
            return false;
        }
    }
    true
}

fn faces_of(solid: &Solid) -> Vec<usize> {
    let mut out = solid.outer.faces.clone();
    for void in &solid.voids {
        out.extend(void.faces.iter().copied());
    }
    out
}

/// Edges from which they are sampled on several threads.
const PARALLEL_MIN_EDGES: usize = 128;

/// Faces times edge points from which faces are filled on several threads.
const PARALLEL_MIN_WORK: usize = 20_000;

fn mesh_solid(
    shape: &Shape,
    solid: &Solid,
    options: &MeshOptions,
    target: (kern_math::Vec3, kern_math::Vec3),
    out: &mut Builder<'_>,
) -> Result<(), MeshError> {
    let faces = faces_of(solid);
    let mut used = vec![false; shape.edges().len()];
    for &face in &faces {
        for wire in &shape.face(face).wires {
            if let WireKind::Edges(oriented) = &wire.kind {
                for use_of in oriented {
                    if let Some(slot) = used.get_mut(use_of.edge) {
                        *slot = true;
                    }
                }
            }
        }
    }

    // Vertices at exactly the same point are one point of the mesh. Only
    // exact coordinates are merged: a proximity tolerance scaled by the
    // model's largest coordinate would weld the two faces of a thin plate
    // together (a 1e-6 mm plate 20 mm wide collapsed at 1e-7 * 20 = 2e-6 mm),
    // and any such tolerance can swallow a real feature near a large origin.
    let mut ends: Vec<usize> = Vec::new();
    for (edge, _) in shape.edges().iter().zip(&used).filter(|&(_, &u)| u) {
        ends.push(edge.start);
        ends.push(edge.end);
    }
    ends.sort_unstable();
    ends.dedup();
    let size = ends.iter().fold(1.0_f64, |size, &v| {
        let p = shape.vertex(v).point;
        size.max(p.x.abs()).max(p.y.abs()).max(p.z.abs())
    });
    // The topology builder already merges vertices that coincide to within
    // 1e-12 of their size. Welding any coarser here would fold a distinct
    // vertex of a thin wall onto its opposite side and leave that face with
    // no boundary at all.
    let near = 1e-12 * (1.0 + size);
    let x_of = |v: usize| shape.vertex(v).point.x;
    ends.sort_by(|&a, &b| x_of(a).total_cmp(&x_of(b)));
    let key = |p: Vec3| {
        [p.x, p.y, p.z].map(|c| {
            let c = if c == 0.0 { 0.0 } else { c };
            c.to_bits()
        })
    };
    let mut spots: HashMap<[u64; 3], u32> = HashMap::with_capacity(ends.len());
    let mut id_of: BTreeMap<usize, u32> = BTreeMap::new();
    for (k, &v) in ends.iter().enumerate() {
        let p = shape.vertex(v).point;
        let mut id = spots.get(&key(p)).copied();
        if id.is_none() {
            // The topology builder already merges vertices that coincide to
            // within 1e-12 of their size; keep that tolerance for points that
            // are not bit-identical, without ever widening it coarser.
            let twin = ends[..k]
                .iter()
                .rev()
                .take_while(|&&w| p.x - x_of(w) <= near)
                .find(|&&w| (shape.vertex(w).point - p).norm() <= near);
            if let Some(w) = twin {
                id = id_of.get(w).copied();
            }
        }
        let id = match id {
            Some(id) => id,
            None => out.add(p).map_err(unprintable)?,
        };
        spots.entry(key(p)).or_insert(id);
        id_of.insert(v, id);
    }

    // The points inside every edge, each edge on its own.
    let sample = |k: usize| -> Result<Vec<Vec3>, MeshError> {
        let edge = &shape.edges()[k];
        edge_parameters(&edge.curve, edge.first, edge.last, options, target)?
            .into_iter()
            .map(|t| Ok(edge.curve.point(t)?))
            .collect()
    };
    let wanted: Vec<usize> = (0..used.len()).filter(|&k| used[k]).collect();
    let samples: Vec<Result<Vec<Vec3>, MeshError>> =
        if wanted.len() < PARALLEL_MIN_EDGES || kern_topo::thread_count() <= 1 {
            wanted.iter().map(|&k| sample(k)).collect()
        } else {
            use rayon::prelude::*;
            wanted.par_iter().map(|&k| sample(k)).collect()
        };
    let mut edges: Vec<Vec<u32>> = vec![Vec::new(); shape.edges().len()];
    for (&k, points) in wanted.iter().zip(samples) {
        let edge = &shape.edges()[k];
        let points = points?;
        let mut ids = Vec::with_capacity(points.len() + 2);
        ids.push(id_of[&edge.start]);
        for point in points {
            ids.push(out.add(point).map_err(unprintable)?);
        }
        ids.push(id_of[&edge.end]);
        edges[k] = ids;
    }

    // A straight edge shared with a curved face is the side of a strip that
    // the curved face has to span. Sample it as finely as the chords along
    // the curved directions next to it, so the strip can be filled with rows
    // of well-shaped triangles instead of a fan of long slivers. The edge is
    // shared, so the planar face across it gets the same points and stays
    // watertight.
    let mut line_spacing: BTreeMap<usize, f64> = BTreeMap::new();
    for &face_id in faces.iter().filter(|_| out.even) {
        let face = shape.face(face_id);
        let curved = !matches!(face.surface, FaceSurface::Plane(_));
        if !curved && plain_rectangle_face(shape, face) {
            continue;
        }
        let mut longest = 0.0_f64;
        let mut has_chord = false;
        let mut shortest = f64::INFINITY;
        let mut lines: BTreeMap<usize, usize> = BTreeMap::new();
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for wire in &face.wires {
            let WireKind::Edges(oriented) = &wire.kind else {
                continue;
            };
            for use_of in oriented {
                let e = use_of.edge;
                let Some(ids) = edges.get(e) else { continue };
                for &id in ids {
                    let p = out.points[id as usize];
                    let coords = [p.x, p.y, p.z];
                    for axis in 0..3 {
                        low[axis] = low[axis].min(coords[axis]);
                        high[axis] = high[axis].max(coords[axis]);
                    }
                }
                if matches!(shape.edges()[e].curve, EdgeCurve::Line(_)) {
                    *lines.entry(e).or_default() += 1;
                    if !curved {
                        for pair in ids.windows(2) {
                            let a = out.points[pair[0] as usize];
                            let b = out.points[pair[1] as usize];
                            let length = (b - a).norm();
                            if length > 0.0 {
                                shortest = shortest.min(length);
                            }
                        }
                    }
                    continue;
                }
                for pair in ids.windows(2) {
                    let a = out.points[pair[0] as usize];
                    let b = out.points[pair[1] as usize];
                    let length = (b - a).norm();
                    if length > 0.0 {
                        if curved {
                            longest = longest.max(length);
                        } else {
                            shortest = shortest.min(length);
                        }
                        has_chord = true;
                    }
                }
            }
        }
        // A seam edge is used twice by the same face and is not the side of a
        // strip: the face closes up across it. Seams of a cylinder that only
        // touches another face along a line stay single chords, as the
        // neighboring faces see the same edge.
        let lines: Vec<usize> = lines
            .into_iter()
            .filter_map(|(e, uses)| (uses == 1).then_some(e))
            .collect();
        if lines.is_empty() {
            continue;
        }
        let extent = (high[0] - low[0])
            .max(high[1] - low[1])
            .max(high[2] - low[2])
            .max(0.0);
        if curved {
            if !has_chord {
                continue;
            }
            let spacing = face::curved_spacing(&face.surface, options.deflection, longest, extent);
            if !(spacing.is_finite() && spacing > 0.0) {
                continue;
            }
            for e in lines {
                line_spacing
                    .entry(e)
                    .and_modify(|known| *known = known.min(spacing))
                    .or_insert(spacing);
            }
        } else {
            if !(shortest.is_finite() && shortest > 0.0) {
                continue;
            }
            // As in `quality_spacing`, a single tiny notch must not make every
            // straight edge of a large flat face split at its scale: that
            // would flood the face with points and fan slivers along the
            // straight edges. Never go finer than about a sixtieth of the
            // face extent.
            let spacing = (face::PLANAR_FACTOR * shortest).max(extent / 60.0);
            if !(spacing.is_finite() && spacing > 0.0) {
                continue;
            }
            for e in lines {
                line_spacing
                    .entry(e)
                    .and_modify(|known| *known = known.min(spacing))
                    .or_insert(spacing);
            }
        }
    }
    for (e, spacing) in line_spacing {
        let edge = &shape.edges()[e];
        let EdgeCurve::Line(_) = edge.curve else {
            continue;
        };
        let Some(ids) = edges.get(e) else { continue };
        let length = (edge.curve.point(edge.last)? - edge.curve.point(edge.first)?).norm();
        let wanted = (length / spacing).ceil();
        if !wanted.is_finite() || wanted > EDGE_POINT_LIMIT as f64 {
            return Err(unprintable(
                "an edge needs more points than the mesher allows",
            ));
        }
        let already = ids.len().saturating_sub(1);
        let n = (wanted as usize).max(already).max(1);
        if n <= already {
            continue;
        }
        let (start, end) = (ids[0], ids[ids.len() - 1]);
        let mut fresh = Vec::with_capacity(n + 1);
        fresh.push(start);
        for i in 1..n {
            let t = edge.first + (edge.last - edge.first) * i as f64 / n as f64;
            fresh.push(out.add(edge.curve.point(t)?).map_err(unprintable)?);
        }
        fresh.push(end);
        edges[e] = fresh;
    }

    // Between the edges, no face needs anything from another: each is filled on
    // its own, and the pieces are put together in the order of the faces, so
    // the mesh does not depend on the number of threads.
    let shared = out.points.own.as_slice();
    let even = out.even;
    let fill = |&face_id: &usize| -> Result<(Vec<Vec3>, Vec<[u32; 3]>), MeshError> {
        let mut part = Builder {
            points: Points {
                shared,
                own: Vec::new(),
            },
            triangles: Vec::new(),
            even,
        };
        face::mesh_face(shape.face(face_id), &edges, &mut part, options).map_err(|reason| {
            MeshError::Unprintable {
                reason: format!("face {face_id} could not be triangulated: {reason}"),
            }
        })?;
        Ok((part.points.own, part.triangles))
    };
    // Waking the workers costs more than a small part takes.
    let work = faces.len().saturating_mul(shared.len());
    let parts: Vec<Result<_, MeshError>> =
        if faces.len() < 2 || work < PARALLEL_MIN_WORK || kern_topo::thread_count() <= 1 {
            // One after another, stopping at the first face that fails.
            let mut parts = Vec::with_capacity(faces.len());
            for face_id in &faces {
                let part = fill(face_id);
                let failed = part.is_err();
                parts.push(part);
                if failed {
                    break;
                }
            }
            parts
        } else {
            use rayon::prelude::*;
            faces.par_iter().map(fill).collect()
        };
    let first = shared.len();
    let mut points: Vec<Vec3> = Vec::new();
    for part in parts {
        let (own, triangles) = part?;
        let moved = u32::try_from(points.len())
            .ok()
            .filter(|_| first + points.len() + own.len() < u32::MAX as usize)
            .ok_or_else(|| unprintable("the mesh needs more vertices than an STL can index"))?;
        points.extend(own);
        out.triangles.extend(
            triangles
                .into_iter()
                .map(|t| t.map(|v| if (v as usize) < first { v } else { v + moved })),
        );
    }
    out.points.own.extend(points);
    Ok(())
}

fn unprintable(reason: &str) -> MeshError {
    MeshError::Unprintable {
        reason: reason.to_owned(),
    }
}

/// A hasher for coordinates and grid cells of our own making. The standard one
/// guards against chosen keys, which costs a large mesh most of its checks.
#[derive(Default)]
struct SpotHasher(u64);

impl std::hash::Hasher for SpotHasher {
    fn finish(&self) -> u64 {
        // The map takes its slot from the low bits and a tag from the high.
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(23) ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 ^= self.0 >> 29;
    }

    fn write_i64(&mut self, value: i64) {
        self.write_u64(value as u64);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

type SpotMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<SpotHasher>>;

/// Check the triangles as written: corners joined by their exact coordinates
/// and every edge used once in each direction.
fn check_closed(mesh: &TriangleMesh) -> Result<(), MeshError> {
    let mut spots: SpotMap<[u64; 3], u32> =
        SpotMap::with_capacity_and_hasher(mesh.vertices.len(), Default::default());
    let mut id_of = Vec::with_capacity(mesh.vertices.len());
    let mut first_at = Vec::new();
    for p in &mesh.vertices {
        // Adding zero turns -0.0 into 0.0.
        let key = [p.x, p.y, p.z].map(|c| (c + 0.0).to_bits());
        let next = spots.len() as u32;
        let id = *spots.entry(key).or_insert(next);
        if id == next {
            first_at.push(*p);
        }
        id_of.push(id);
    }
    let mut directed: Vec<(u32, u32)> = Vec::with_capacity(3 * mesh.triangles.len());
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|v| id_of[v as usize]);
        let at = mesh.vertices[t[0] as usize];
        if a == b || b == c || c == a {
            return Err(MeshError::Unprintable {
                reason: format!(
                    "a triangle near ({:.6}, {:.6}, {:.6}) is too small for an STL file",
                    at.x, at.y, at.z
                ),
            });
        }
        directed.extend([(a, b), (b, c), (c, a)]);
    }
    if directed.is_empty() {
        return Err(unprintable("the mesh has no triangles"));
    }
    // Closed means that the edges and their reverses are the same list. Only a
    // mesh that fails needs the counts below, to say where.
    let packed = |a: u32, b: u32| (u64::from(a) << 32) | u64::from(b);
    let mut ahead: Vec<u64> = directed.iter().map(|&(a, b)| packed(a, b)).collect();
    let mut back: Vec<u64> = directed.iter().map(|&(a, b)| packed(b, a)).collect();
    ahead.sort_unstable();
    back.sort_unstable();
    if ahead == back {
        return Ok(());
    }
    // One sorted run of directed edges replaces the map of edge counts: the
    // reverse of an edge is a binary search in the same run list. A map of
    // every directed edge costs far more than the sorted list on large meshes.
    directed.sort_unstable();
    let mut counts: Vec<((u32, u32), usize)> = Vec::new();
    for &edge in &directed {
        match counts.last_mut() {
            Some(last) if last.0 == edge => last.1 += 1,
            _ => counts.push((edge, 1)),
        }
    }
    let count_of = |edge: (u32, u32)| -> usize {
        counts
            .binary_search_by_key(&edge, |&(key, _)| key)
            .map_or(0, |index| counts[index].1)
    };
    let place = |id: u32| {
        let p = first_at[id as usize];
        format!("({:.3}, {:.3}, {:.3})", p.x, p.y, p.z)
    };
    let mut open_count = 0_usize;
    let mut open_first: Option<(u32, u32)> = None;
    for &(edge, _) in &counts {
        if count_of((edge.1, edge.0)) == 0 {
            open_count += 1;
            if open_first.is_none() {
                open_first = Some(edge);
            }
        }
    }
    if let Some((a, b)) = open_first {
        return Err(MeshError::Unprintable {
            reason: format!(
                "the mesh is not watertight: {} edges are open, the first from {} to {}",
                open_count,
                place(a),
                place(b)
            ),
        });
    }
    // Two closed sheets that touch along a tangent line walk its edge once
    // each way per sheet: every direction still balances. An edge with a
    // different number of triangles on its two sides is not closed.
    let mut uneven: Vec<(u32, u32)> = counts
        .iter()
        .filter_map(|&(edge, count)| (count_of((edge.1, edge.0)) != count).then_some(edge))
        .collect();
    uneven.sort_unstable();
    if let Some((a, b)) = uneven.first().copied() {
        return Err(MeshError::Unprintable {
            reason: format!(
                "the mesh is not watertight: {} edges have unequal triangle counts on their two \
                 sides, the first from {} to {}",
                uneven.len(),
                place(a),
                place(b)
            ),
        });
    }
    Ok(())
}

/// Points told apart only when they are further than `near` from each other.
struct Spots {
    near: f64,
    /// The newest point of every cell.
    cells: SpotMap<[i64; 3], u32>,
    /// Every point, with the one before it in its cell.
    points: Vec<(Vec3, Option<u32>)>,
}

impl Spots {
    fn new(near: f64) -> Self {
        Self {
            near,
            cells: SpotMap::default(),
            points: Vec::new(),
        }
    }

    /// Cells are far wider than `near`, so nearly every search reads one.
    fn cell(&self, c: f64) -> i64 {
        (c / (1000.0 * self.near)).floor() as i64
    }

    fn find(&self, p: Vec3) -> Option<u32> {
        let range = |c: f64| self.cell(c - self.near)..=self.cell(c + self.near);
        for x in range(p.x) {
            for y in range(p.y) {
                for z in range(p.z) {
                    // The oldest point that is close enough counts.
                    let mut next = self.cells.get(&[x, y, z]).copied();
                    let mut found = None;
                    while let Some(id) = next {
                        let (q, before) = self.points[id as usize];
                        if (q - p).norm() <= self.near {
                            found = Some(id);
                        }
                        next = before;
                    }
                    if found.is_some() {
                        return found;
                    }
                }
            }
        }
        None
    }

    fn add(&mut self, p: Vec3) -> u32 {
        let id = self.points.len() as u32;
        let cell = [self.cell(p.x), self.cell(p.y), self.cell(p.z)];
        let before = self.cells.insert(cell, id);
        self.points.push((p, before));
        id
    }
}

/// Split one pair of opposite triangles along every edge that more than two
/// triangles share. Exact solids can touch themselves along a line (a cylinder
/// tangent to a plane, two blocks fused along an edge, a tangent hole rim), and
/// two sheets that each triangulate the shared line put four triangles on one
/// edge. Replacing the two triangles of one sheet by four around a midpoint of
/// that edge leaves the covered surface exactly the same, keeps both
/// orientations, and leaves every edge shared by exactly two triangles.
///
/// The two sheets compute their points on the shared line separately, and these
/// may differ in the last bits, which an STL file rounds away. Points that close
/// count as one here; the two sides of a very thin wall are much further apart.
fn resolve_touching_edges(mesh: &mut TriangleMesh) {
    let size = mesh.vertices.iter().fold(1.0_f64, |size, p| {
        size.max(p.x.abs()).max(p.y.abs()).max(p.z.abs())
    });
    let mut spots = Spots::new(1e-13 * size);
    let mut first_vertex: Vec<u32> = Vec::new();
    let mut spot_of: Vec<u32> = Vec::with_capacity(mesh.vertices.len());
    for (vi, &p) in mesh.vertices.iter().enumerate() {
        let id = spots.find(p).unwrap_or_else(|| {
            first_vertex.push(vi as u32);
            spots.add(p)
        });
        spot_of.push(id);
    }
    // A split may join triangles of both sheets, so they must agree exactly.
    for (v, &spot) in spot_of.iter().enumerate() {
        mesh.vertices[v] = mesh.vertices[first_vertex[spot as usize] as usize];
    }
    // Every pass handles all crowded edges whose triangles it has not changed
    // yet; an edge with more than four triangles needs another pass.
    for _ in 0..64 {
        // Which edge (low spot, high spot), and which corner of which triangle
        // it starts at, so that the edges of one key keep their order.
        let mut keys: Vec<(u64, u64)> = Vec::with_capacity(3 * mesh.triangles.len());
        for (ti, tri) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                let (sa, sb) = (spot_of[tri[k] as usize], spot_of[tri[(k + 1) % 3] as usize]);
                if sa != sb {
                    let edge = (u64::from(sa.min(sb)) << 32) | u64::from(sa.max(sb));
                    keys.push((edge, (3 * ti + k) as u64));
                }
            }
        }
        keys.sort_unstable();
        // Nearly every edge has its two triangles and needs nothing more:
        // (low spot, high spot, triangle, corner in triangle, forward).
        let edges: Vec<(u32, u32, usize, usize, bool)> = keys
            .chunk_by(|a, b| a.0 == b.0)
            .filter(|uses| uses.len() > 2)
            .flatten()
            .map(|&(edge, place)| {
                let (low, high) = ((edge >> 32) as u32, edge as u32);
                let (ti, k) = ((place / 3) as usize, (place % 3) as usize);
                let forward = spot_of[mesh.triangles[ti][k] as usize] == low;
                (low, high, ti, k, forward)
            })
            .collect();
        let mut changed = vec![false; mesh.triangles.len()];
        let mut progress = false;
        for uses in edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            if uses.iter().any(|e| changed[e.2]) {
                continue;
            }
            let (first, second) = (0..uses.len())
                .flat_map(|i| (i + 1..uses.len()).map(move |j| (i, j)))
                .find(|&(i, j)| uses[i].4 != uses[j].4)
                .unwrap_or((0, 1));
            let pa = mesh.vertices[first_vertex[uses[0].0 as usize] as usize];
            let pb = mesh.vertices[first_vertex[uses[0].1 as usize] as usize];
            let Some(middle) = [0.5, 0.37, 0.63, 0.29, 0.71, 0.43, 0.57]
                .into_iter()
                .map(|t| pa * (1.0 - t) + pb * t)
                .find(|&p| spots.find(p).is_none())
            else {
                continue;
            };
            let mid = mesh.vertices.len() as u32;
            mesh.vertices.push(middle);
            first_vertex.push(mid);
            spot_of.push(spots.add(middle));
            for &(_, _, ti, k, _) in [&uses[first], &uses[second]] {
                let tri = mesh.triangles[ti];
                let (a, b, c) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
                mesh.triangles[ti] = [a, mid, c];
                mesh.triangles.push([mid, b, c]);
                changed[ti] = true;
            }
            progress = true;
        }
        if !progress {
            break;
        }
    }
}

/// Remove triangles without area by turning the edge under them.
///
/// Three boundary points on one straight line can end up as a triangle. Its
/// longest edge runs through the middle corner, so giving that corner to the
/// triangle across the edge covers the same surface with the same number of
/// triangles, and none of them flat.
fn turn_flat_triangles(mesh: &mut TriangleMesh) {
    let Some(&first) = mesh.vertices.first() else {
        return;
    };
    let (size, extent) = mesh.vertices.iter().fold((0.0_f64, 0.0_f64), |(s, e), &p| {
        (s.max(p.norm()), e.max((p - first).norm()))
    });
    // Far below any tolerance here, and no more than round-off where the part
    // stands: the surface does not notice being moved by this much.
    let near = 1e-10 * extent + 1e-12 * size;
    let (vertices, triangles) = (&mesh.vertices, &mut mesh.triangles);
    // The corner opposite the longest edge, when it lies on that edge.
    let flat_corner = |t: &[u32; 3]| -> Option<usize> {
        let p = t.map(|v| vertices[v as usize]);
        let length = |k: usize| (p[(k + 2) % 3] - p[(k + 1) % 3]).norm();
        let k = (0..3).max_by(|&a, &b| length(a).total_cmp(&length(b)))?;
        let double_area = (p[1] - p[0]).cross(p[2] - p[0]).norm();
        (double_area <= near * length(k)).then_some(k)
    };
    let flat: Vec<usize> = (0..triangles.len())
        .filter(|&t| flat_corner(&triangles[t]).is_some())
        .collect();
    if flat.is_empty() {
        return;
    }
    // Which triangles walk an edge that way. The points of two faces along
    // their common edge are the same vertices.
    let mut users: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (t, tri) in triangles.iter().enumerate() {
        for k in 0..3 {
            users.entry((tri[k], tri[(k + 1) % 3])).or_default().push(t);
        }
    }
    // Turning one may leave its neighbour the next to turn, so go round a few
    // times; what cannot be turned stays, closed as it was.
    for _ in 0..8 {
        let mut turned = false;
        for &t in &flat {
            let Some(k) = flat_corner(&triangles[t]) else {
                continue;
            };
            let tri = triangles[t];
            let (b, c, a) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
            // This triangle walks c to a; its neighbour walks a to c.
            let across = match users.get(&(a, c)).map(Vec::as_slice) {
                Some(&[u]) if u != t && users.get(&(c, a)).is_some_and(|w| w.len() == 1) => u,
                _ => continue,
            };
            let Some(&d) = triangles[across].iter().find(|&&v| v != a && v != c) else {
                continue;
            };
            let known = |x: u32, y: u32| users.get(&(x, y)).is_some_and(|w| !w.is_empty());
            let (one, two) = ([a, b, d], [b, c, d]);
            if d == b
                || known(b, d)
                || known(d, b)
                || flat_corner(&one).is_some()
                || flat_corner(&two).is_some()
            {
                continue;
            }
            for (old, index) in [(tri, t), (triangles[across], across)] {
                for k in 0..3 {
                    if let Some(list) = users.get_mut(&(old[k], old[(k + 1) % 3])) {
                        list.retain(|&w| w != index);
                    }
                }
            }
            for (new, index) in [(one, t), (two, across)] {
                for k in 0..3 {
                    users
                        .entry((new[k], new[(k + 1) % 3]))
                        .or_default()
                        .push(index);
                }
                triangles[index] = new;
            }
            turned = true;
        }
        if !turned {
            break;
        }
    }
}

fn mesh_once(
    shape: &Shape,
    options: &MeshOptions,
    exact: &kern_topo::MassProperties,
    target: (kern_math::Vec3, kern_math::Vec3),
    allowed_deflection: f64,
    even: bool,
) -> Result<TriangleMesh, MeshError> {
    let mut mesh = TriangleMesh {
        vertices: Vec::new(),
        triangles: Vec::new(),
    };
    for solid in shape.solids() {
        let mut part = Builder {
            points: Points {
                shared: &[],
                own: Vec::new(),
            },
            triangles: Vec::new(),
            even,
        };
        mesh_solid(shape, solid, options, target, &mut part)?;
        let offset = u32::try_from(mesh.vertices.len())
            .ok()
            .filter(|&o| (o as usize + part.points.len()) < u32::MAX as usize)
            .ok_or_else(|| unprintable("the mesh needs more vertices than an STL can index"))?;
        mesh.vertices.extend(part.points.own);
        mesh.triangles
            .extend(part.triangles.into_iter().map(|t| t.map(|v| v + offset)));
    }
    resolve_touching_edges(&mut mesh);
    turn_flat_triangles(&mut mesh);
    check_closed(&mesh)?;
    let allowed = exact.area * allowed_deflection + 1e-9 * exact.volume.abs();
    let volume = mesh.volume();
    if !(volume > 0.0 && (volume - exact.volume).abs() <= allowed) {
        return Err(MeshError::Unprintable {
            reason: format!(
                "the mesh encloses {volume} but the solid's volume is {}, further apart than \
                 the deflection allows",
                exact.volume
            ),
        });
    }
    Ok(mesh)
}

fn check_options(options: &MeshOptions) -> Result<(), MeshError> {
    if !options.deflection.is_finite() || options.deflection <= 0.0 {
        return Err(MeshError::BadDeflection {
            deflection: options.deflection,
        });
    }
    if let Some(angle) = options.angle {
        if !angle.is_finite() || angle <= 0.0 {
            return Err(MeshError::BadAngle { angle });
        }
    }
    if let Some(max_edge) = options.max_edge {
        if !max_edge.is_finite() || max_edge <= 0.0 {
            return Err(MeshError::BadMaxEdge { max_edge });
        }
    }
    if let Some(tolerance) = options.volume_tolerance {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(MeshError::BadVolumeTolerance { tolerance });
        }
    }
    Ok(())
}

/// Triangulate every face of every solid in `shape` with explicit quality
/// options.
///
/// `deflection` is the largest allowed distance between a triangle and the
/// exact surface, in model units; `angle` limits how far neighbouring
/// normals (and sampled curves) may turn; `max_edge` limits triangle edge
/// length; and `volume_tolerance`, when set, asks for the mesh volume to sit
/// within that relative fraction of the exact volume, refining the deflection
/// further when the first pass is not close enough. The result is closed and
/// consistently oriented; if such a mesh cannot be made, or the requested
/// tolerances cannot be reached, this is an error.
pub fn mesh_with_options(shape: &Shape, options: &MeshOptions) -> Result<TriangleMesh, MeshError> {
    check_options(options)?;
    if shape.solids().is_empty() {
        return Err(MeshError::NoSolid);
    }
    let exact = kern_topo::mass_properties(shape)?;
    mesh_with_options_and_mass(shape, options, &exact)
}

/// Triangulate every face of every solid in `shape` with explicit quality
/// options, reusing mass properties that a validating caller already
/// integrated. The answer and the checks are the same as [`mesh_with_options`].
pub fn mesh_with_options_and_mass(
    shape: &Shape,
    options: &MeshOptions,
    exact: &kern_topo::MassProperties,
) -> Result<TriangleMesh, MeshError> {
    check_options(options)?;
    if shape.solids().is_empty() {
        return Err(MeshError::NoSolid);
    }
    let target = kern_topo::bounds(shape).map_err(MeshError::Shape)?;
    let mut scale = 1.0_f64;
    let mut geometric_retries = 0_usize;
    let mut accuracy_retries = 0_usize;
    let mut first_error: Option<MeshError> = None;
    let mut best_difference = f64::INFINITY;
    let mut stalled_retries = 0_usize;
    // The volume message of the last successful mesh that missed the volume
    // target. If a later refinement attempt fails outright, the deflection
    // was already being pushed finer to close that gap, so report the gap
    // rather than the deeper meshing failure.
    let mut volume_gap: Option<String> = None;
    // Points that only make triangles more even must never cost a part its
    // mesh: on a wedge a few hundred-thousandths of a millimetre wide they
    // land on top of each other. When nothing else helped, leave them out.
    let mut even = true;
    for _ in 0..30 {
        let current = MeshOptions {
            deflection: options.deflection * scale,
            ..*options
        };
        match mesh_once(shape, &current, exact, target, options.deflection, even) {
            Ok(mesh) => {
                if let Some(tolerance) = options.volume_tolerance {
                    let limit = tolerance * exact.volume.abs();
                    let difference = (mesh.volume() - exact.volume).abs();
                    if difference > limit {
                        let volume_message = || {
                            format!(
                                "the mesh encloses {} but the solid's volume is {}, further \
                                 apart than the volume tolerance {tolerance} allows",
                                mesh.volume(),
                                exact.volume
                            )
                        };
                        volume_gap = Some(volume_message());
                        // When the mesh lacks almost the whole volume, the gap
                        // is not chord error: refining further only multiplies
                        // the triangles (a 1e-6 mm cylinder sliver took 54 s
                        // this way) and cannot succeed. Even the coarsest
                        // legitimate mesh keeps far more than a tenth of the
                        // solid's volume, since every circle has at least
                        // eight sides. A retry can also fail to bring the
                        // volume closer for one step and recover on the next
                        // (thread ribbons change their sampling in steps), so
                        // give it a few stalled retries before giving up.
                        // Only a mesh that lacks almost the whole volume is
                        // hopeless at once; a mesh that overshoots a thin
                        // sliver by several times its volume can still close
                        // in as the arcs on its two sides pick up more
                        // segments.
                        if exact.volume.abs() - mesh.volume() > 0.9 * exact.volume.abs() {
                            return Err(MeshError::Unprintable {
                                reason: format!(
                                    "{}; refining the deflection did not close the gap",
                                    volume_message()
                                ),
                            });
                        }
                        if difference > best_difference {
                            // Finer sampling made the volume error larger than
                            // the best mesh tried so far: this is diverging, not
                            // a small sampling step, so stop now instead of
                            // spending minutes on meshes that cannot close it.
                            return Err(MeshError::Unprintable {
                                reason: format!(
                                    "{}; refining the deflection did not close the gap",
                                    volume_message()
                                ),
                            });
                        }
                        if difference >= 0.95 * best_difference {
                            stalled_retries += 1;
                            if stalled_retries >= 4 {
                                return Err(MeshError::Unprintable {
                                    reason: format!(
                                        "{}; refining the deflection did not close the gap",
                                        volume_message()
                                    ),
                                });
                            }
                        } else {
                            stalled_retries = 0;
                            best_difference = difference;
                        }
                        accuracy_retries += 1;
                        if accuracy_retries > 12 {
                            return Err(MeshError::Unprintable {
                                reason: volume_message(),
                            });
                        }
                        let factor = (0.8 * limit / difference).clamp(0.05, 0.9);
                        scale *= factor;
                        continue;
                    }
                }
                return Ok(mesh);
            }
            Err(error) => {
                let unprintable_error = matches!(error, MeshError::Unprintable { .. });
                if !unprintable_error {
                    return Err(error);
                }
                if first_error.is_none() {
                    first_error = Some(error);
                }
                // A wall thinner than the deflection needs its two sides
                // sampled finer than asked for, or their chords cross.
                if geometric_retries < 2 {
                    geometric_retries += 1;
                    scale *= 0.25;
                    continue;
                }
                if even {
                    even = false;
                    geometric_retries = 0;
                    accuracy_retries = 0;
                    best_difference = f64::INFINITY;
                    stalled_retries = 0;
                    volume_gap = None;
                    scale = 1.0;
                    continue;
                }
                if let Some(message) = volume_gap.take() {
                    return Err(MeshError::Unprintable {
                        reason: format!("{message}; refining the deflection did not close the gap"),
                    });
                }
                return Err(first_error
                    .take()
                    .unwrap_or_else(|| unprintable("the mesher did not settle")));
            }
        }
    }
    Err(first_error.unwrap_or_else(|| unprintable("the mesher did not settle")))
}

/// Triangulate every face of every solid in `shape`.
///
/// `deflection` is the largest allowed distance between a triangle and the
/// exact surface, in model units. The result is closed and consistently
/// oriented with every edge shared by exactly two triangles; if such a mesh
/// cannot be made, this is an error. This deflection-only entry point keeps the
/// natural sampling for the given deflection; [`mesh_with_options`] adds
/// angle, maximum edge and volume accuracy targets.
pub fn mesh(shape: &Shape, deflection: f64) -> Result<TriangleMesh, MeshError> {
    if !deflection.is_finite() || deflection <= 0.0 {
        return Err(MeshError::BadDeflection { deflection });
    }
    if shape.solids().is_empty() {
        return Err(MeshError::NoSolid);
    }
    mesh_with_options(shape, &MeshOptions::new(deflection))
}

/// How an STL file is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StlEncoding {
    /// ASCII up to [`STL_AUTO_BINARY_TRIANGLES`] triangles, binary above.
    Auto,
    /// Always ASCII, with one readable facet per triangle.
    Ascii,
    /// Always binary, 50 bytes per triangle.
    Binary,
}

/// The largest triangle count `StlEncoding::Auto` still writes as ASCII.
///
/// Small parts stay readable text (and small enough on disk either way); once
/// a mesh grows past this, ASCII text is several times larger than binary and
/// much slower to format, so binary becomes the default.
pub const STL_AUTO_BINARY_TRIANGLES: usize = 50_000;

impl StlEncoding {
    /// The name reported in replies: `auto`, `ascii` or `binary`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ascii => "ascii",
            Self::Binary => "binary",
        }
    }

    /// Parse an encoding name: `auto`, `ascii` or `binary`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Self::Auto),
            "ascii" => Some(Self::Ascii),
            "binary" => Some(Self::Binary),
            _ => None,
        }
    }

    /// The concrete encoding chosen for a mesh with `triangles` facets.
    pub fn resolve(self, triangles: usize) -> Self {
        match self {
            Self::Auto if triangles > STL_AUTO_BINARY_TRIANGLES => Self::Binary,
            Self::Auto => Self::Ascii,
            other => other,
        }
    }
}

/// Write the mesh as STL with the requested encoding.
pub fn write_stl(mesh: &TriangleMesh, name: &str, encoding: StlEncoding) -> Vec<u8> {
    match encoding.resolve(mesh.triangles.len()) {
        StlEncoding::Binary => write_binary(mesh),
        _ => write_ascii(mesh, name).into_bytes(),
    }
}

/// Write the mesh as an ASCII STL file.
pub fn write_ascii(mesh: &TriangleMesh, name: &str) -> String {
    let mut out = String::with_capacity(64 + 2 * name.len() + 200 * mesh.triangles.len());
    out.push_str("solid ");
    out.push_str(name);
    out.push('\n');
    for [a, b, c] in &mesh.triangles {
        let a = mesh.vertices[*a as usize];
        let b = mesh.vertices[*b as usize];
        let c = mesh.vertices[*c as usize];
        let normal = (b - a).cross(c - a).normalized().unwrap_or(Vec3::ZERO);
        let _ = write!(
            out,
            "  facet normal {} {} {}\n    outer loop\n      vertex {} {} {}\n      vertex {} {} \
             {}\n      vertex {} {} {}\n    endloop\n  endfacet\n",
            normal.x, normal.y, normal.z, a.x, a.y, a.z, b.x, b.y, b.z, c.x, c.y, c.z
        );
    }
    out.push_str("endsolid ");
    out.push_str(name);
    out.push('\n');
    out
}

/// Write the mesh as a binary STL file.
pub fn write_binary(mesh: &TriangleMesh) -> Vec<u8> {
    let count = u32::try_from(mesh.triangles.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(84 + 50 * mesh.triangles.len());
    out.extend_from_slice(&[0_u8; 80]);
    out.extend_from_slice(&count.to_le_bytes());
    for [a, b, c] in &mesh.triangles {
        let a = mesh.vertices[*a as usize];
        let b = mesh.vertices[*b as usize];
        let c = mesh.vertices[*c as usize];
        let normal = (b - a).cross(c - a).normalized().unwrap_or(Vec3::ZERO);
        for value in [
            normal.x, normal.y, normal.z, a.x, a.y, a.z, b.x, b.y, b.z, c.x, c.y, c.z,
        ] {
            out.extend_from_slice(&(value as f32).to_le_bytes());
        }
        out.extend_from_slice(&0_u16.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_segments_respects_the_deflection() {
        assert!(circle_segments(10.0, 0.01) >= 8);
        assert!(circle_segments(100.0, 0.001) > circle_segments(10.0, 0.001));
        assert_eq!(circle_segments(0.0, 0.01), 8);
    }

    /// A unit corner whose slanted face has a point on its long edge, with a
    /// triangle of no area along that edge.
    fn corner_with_a_flat_triangle(at: Vec3) -> TriangleMesh {
        let points = [
            (0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, 0.0, 1.0),
            (0.5, 0.5, 0.0),
        ];
        TriangleMesh {
            vertices: points
                .into_iter()
                .map(|(x, y, z)| at + Vec3::new(x, y, z))
                .collect(),
            triangles: vec![
                [0, 2, 4],
                [0, 4, 1],
                [0, 1, 3],
                [0, 3, 2],
                [1, 4, 2],
                [1, 2, 3],
            ],
        }
    }

    #[test]
    fn a_flat_triangle_is_turned_away() {
        let mut mesh = corner_with_a_flat_triangle(Vec3::ZERO);
        assert!(check_closed(&mesh).is_ok());
        turn_flat_triangles(&mut mesh);
        assert!(check_closed(&mesh).is_ok());
        assert_eq!(mesh.triangles.len(), 6);
        assert!((0..6).all(|t| mesh.normal(t).is_some()));
        assert!((mesh.volume() - 1.0 / 6.0).abs() < 1e-12);
    }

    #[test]
    fn the_volume_does_not_drown_far_from_the_origin() {
        let mesh = corner_with_a_flat_triangle(Vec3::new(1e6, -1e6, 1e6));
        assert!((mesh.volume() - 1.0 / 6.0).abs() < 1e-9);
    }

    #[test]
    fn an_empty_shape_is_refused() {
        let shape = Shape::new();
        assert_eq!(mesh(&shape, 0.1), Err(MeshError::NoSolid));
    }

    #[test]
    fn stl_encoding_auto_keeps_small_meshes_ascii_and_big_ones_binary() {
        assert_eq!(StlEncoding::Auto.resolve(12), StlEncoding::Ascii);
        assert_eq!(
            StlEncoding::Auto.resolve(STL_AUTO_BINARY_TRIANGLES),
            StlEncoding::Ascii
        );
        assert_eq!(
            StlEncoding::Auto.resolve(STL_AUTO_BINARY_TRIANGLES + 1),
            StlEncoding::Binary
        );
        assert_eq!(StlEncoding::Ascii.resolve(1_000_000), StlEncoding::Ascii);
        assert_eq!(StlEncoding::Binary.resolve(12), StlEncoding::Binary);
        assert_eq!(StlEncoding::Auto.name(), "auto");
        assert_eq!(StlEncoding::Ascii.name(), "ascii");
        assert_eq!(StlEncoding::Binary.name(), "binary");
    }
}
