//! Intersections of curves and surfaces.
//!
//! Ported from the meaning of OCCT `src/IntAna/IntAna_IntConicQuad.hxx`,
//! `src/IntCurveSurface/IntCurveSurface_Intersection.hxx` and
//! `src/IntPatch/IntPatch_Intersection.hxx` (tag V7_8_1), which intersect two
//! curves, a curve and a surface, and two surfaces. Changed for Rust on
//! 2026-12-14: a hit is found from a dense sampling seed and polished by
//! Newton's method on the residual, and every hit is accepted only after the
//! distance between the two inputs at that point is at most `CONFUSION`. The
//! pairs that have a closed form (line with line, line with circle, circle
//! with circle, spline with line) are solved directly instead of sampled; they
//! still accept only hits within `CONFUSION` of both curves. The
//! surface/surface result is the same validated sampling: it is a set of
//! points known to lie on both surfaces, not yet a traced curve.
//!
//! A pair that shares a whole curve (a line in a plane, a circle on a sphere)
//! is reported as `Coincident` instead of pretending to list infinitely many
//! points.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use crate::CONFUSION;
use crate::bspline::{BSplineCurve, BSplineSurface};
use crate::elementary::{Circle, Curve, Line, Surface};
use crate::error::MathError;
use crate::project::{
    ParametricCurve, Projection, SurfaceProjection, project_point, project_point_on_surface,
};
use crate::vec::Vec3;
use std::f64::consts::{FRAC_PI_2, TAU};

/// How many sample points one smooth piece of a curve gets as a seed.
const CURVE_SEEDS: usize = 96;

/// How many sample points one smooth piece of a surface direction gets.
const SURFACE_SEEDS: usize = 16;

/// How many Newton steps one hit may take.
const MAX_NEWTON: usize = 80;

/// How many halvings a Newton step may use before it is abandoned.
const MAX_HALVINGS: usize = 40;

/// How many Gauss-Newton steps one surface/surface seed may take.
const MAX_SURFACE_NEWTON: usize = 40;

/// Why an intersection could not be answered.
#[derive(Debug, Clone, PartialEq)]
pub enum IntersectError {
    /// A curve, surface or parameter was refused by the math layer.
    Math(MathError),
    /// The two objects share a whole curve, so the answer is not a point list.
    Coincident,
    /// No finite parameter range could be built for the search.
    NoFiniteRange,
}

impl From<MathError> for IntersectError {
    fn from(error: MathError) -> Self {
        Self::Math(error)
    }
}

impl std::fmt::Display for IntersectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Math(error) => write!(f, "math: {error}"),
            Self::Coincident => write!(f, "the two objects share a whole curve"),
            Self::NoFiniteRange => write!(f, "no finite parameter range could be searched"),
        }
    }
}

impl std::error::Error for IntersectError {}

/// A curve or a B-spline curve, for one intersection call.
#[derive(Debug, Clone, Copy)]
pub enum CurveRef<'a> {
    /// An elementary curve.
    Elementary(&'a Curve),
    /// A B-spline or NURBS curve.
    Spline(&'a BSplineCurve),
}

impl CurveRef<'_> {
    /// Point at `t`.
    pub fn point(&self, t: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Elementary(curve) => curve.point(t),
            Self::Spline(curve) => curve.point(t),
        }
    }

    /// Point and first derivative at `t`.
    pub fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        match self {
            Self::Elementary(curve) => curve.d1(t),
            Self::Spline(curve) => curve.d1(t),
        }
    }

    /// Point, first and second derivative at `t`.
    pub fn d2(&self, t: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        match self {
            Self::Elementary(curve) => curve.d2(t),
            Self::Spline(curve) => curve.d2(t),
        }
    }

    /// The natural parameter range; it may be infinite.
    pub fn domain(&self) -> (f64, f64) {
        match self {
            Self::Elementary(curve) => curve.domain(),
            Self::Spline(curve) => curve.domain(),
        }
    }

    /// Interior parameters where a B-spline is not smooth.
    ///
    /// A knot repeated fewer times than the degree leaves the curve at least
    /// `C^1` across it, so the pieces on either side meet smoothly and the
    /// knot is no sampling break. An interpolated spline through traced points
    /// has one such knot per chord; reporting them all would make a later
    /// curve/curve search sample the curve once per chord, which is both
    /// needless and ruinously slow. Only a knot repeated at least `degree`
    /// times, where the tangent itself may jump, is a break.
    pub fn breaks(&self) -> Vec<f64> {
        match self {
            Self::Elementary(_) => Vec::new(),
            Self::Spline(curve) => curve.breaks().to_vec(),
        }
    }

    /// The closest point on the curve, using the existing projection search.
    pub fn project(&self, query: Vec3) -> Result<Projection, MathError> {
        project_point(self, query)
    }
}

impl ParametricCurve for CurveRef<'_> {
    fn domain(&self) -> (f64, f64) {
        CurveRef::domain(self)
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        CurveRef::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        CurveRef::d1(self, t)
    }

    fn breaks(&self) -> Vec<f64> {
        CurveRef::breaks(self)
    }

    fn projection_range(&self, query: Vec3) -> (f64, f64) {
        match self {
            Self::Elementary(curve) => curve.projection_range(query),
            Self::Spline(_) => self.domain(),
        }
    }
}

/// A surface or a B-spline surface, for one intersection call.
#[derive(Debug, Clone, Copy)]
pub enum SurfaceRef<'a> {
    /// An elementary surface.
    Elementary(&'a Surface),
    /// A B-spline or NURBS patch.
    Spline(&'a BSplineSurface),
}

impl SurfaceRef<'_> {
    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Elementary(surface) => surface.point(u, v),
            Self::Spline(surface) => surface.point(u, v),
        }
    }

    /// Point and first derivatives at `(u, v)`.
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        match self {
            Self::Elementary(surface) => surface.d1(u, v),
            Self::Spline(surface) => {
                let derivatives = surface.derivatives(u, v)?;
                Ok((derivatives.point, derivatives.du, derivatives.dv))
            }
        }
    }

    /// The point of `d1(u, v)`, without the derivatives: the same point,
    /// digit for digit, for every surface.
    fn d1_point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Elementary(surface) => surface.d1_point(u, v),
            Self::Spline(surface) => Ok(surface.derivatives(u, v)?.point),
        }
    }

    /// The unit normal, or `None` at a degenerate point.
    ///
    /// An elementary surface knows its normal everywhere, including where its
    /// parameterization is degenerate; a spline only has the cross product of
    /// its derivatives, so a degenerate patch parameter is `None` there.
    pub fn normal(&self, u: f64, v: f64) -> Result<Option<Vec3>, MathError> {
        match self {
            Self::Elementary(surface) => Ok(Some(surface.normal(u, v)?)),
            Self::Spline(_) => {
                let (_, du, dv) = self.d1(u, v)?;
                Ok(du.cross(dv).normalized())
            }
        }
    }

    /// The closest point on the surface.
    pub fn project(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        match self {
            Self::Elementary(surface) => surface.project_point(query),
            Self::Spline(surface) => project_point_on_surface(*surface, query),
        }
    }

    /// Interior `u` values where a patch is not smooth.
    pub fn breaks_u(&self) -> Vec<f64> {
        match self {
            Self::Elementary(_) => Vec::new(),
            Self::Spline(surface) => {
                let (first, last) = surface.domain_u();
                let mut out: Vec<f64> = Vec::new();
                for &knot in surface.expanded_knots_u() {
                    if knot > first
                        && knot < last
                        && out.last().is_none_or(|&previous| knot > previous)
                    {
                        out.push(knot);
                    }
                }
                out
            }
        }
    }

    /// Interior `v` values where a patch is not smooth.
    pub fn breaks_v(&self) -> Vec<f64> {
        match self {
            Self::Elementary(_) => Vec::new(),
            Self::Spline(surface) => {
                let (first, last) = surface.domain_v();
                let mut out: Vec<f64> = Vec::new();
                for &knot in surface.expanded_knots_v() {
                    if knot > first
                        && knot < last
                        && out.last().is_none_or(|&previous| knot > previous)
                    {
                        out.push(knot);
                    }
                }
                out
            }
        }
    }

    /// Which parameters are angles that repeat every turn.
    pub fn periodic(&self) -> (bool, bool) {
        match self {
            Self::Elementary(surface) => match surface {
                Surface::Plane(_) => (false, false),
                Surface::Cylinder(_) | Surface::Cone(_) | Surface::Sphere(_) => (true, false),
                Surface::Torus(_) => (true, true),
            },
            Self::Spline(_) => (false, false),
        }
    }

    /// The natural parameter ranges; each may be infinite.
    pub fn domains(&self) -> ((f64, f64), (f64, f64)) {
        match self {
            Self::Elementary(surface) => match surface {
                Surface::Plane(_) => (
                    (-f64::INFINITY, f64::INFINITY),
                    (-f64::INFINITY, f64::INFINITY),
                ),
                Surface::Cylinder(_) | Surface::Cone(_) => {
                    ((0.0, TAU), (-f64::INFINITY, f64::INFINITY))
                }
                Surface::Sphere(_) => ((0.0, TAU), (-FRAC_PI_2, FRAC_PI_2)),
                Surface::Torus(_) => ((0.0, TAU), (0.0, TAU)),
            },
            Self::Spline(surface) => (surface.domain_u(), surface.domain_v()),
        }
    }

    /// A reference point and a radius that cover the surface's natural size.
    pub fn extent(&self) -> Result<(Vec3, f64), MathError> {
        match self {
            Self::Elementary(surface) => Ok(match surface {
                Surface::Plane(plane) => (plane.frame().origin(), 1.0),
                Surface::Cylinder(cylinder) => {
                    (cylinder.frame().origin(), cylinder.radius().max(1.0))
                }
                Surface::Cone(cone) => (cone.frame().origin(), cone.shape().0.abs().max(1.0)),
                Surface::Sphere(sphere) => (sphere.frame().origin(), sphere.radius().max(1.0)),
                Surface::Torus(torus) => {
                    let (major, minor) = torus.radii();
                    (torus.frame().origin(), (major + minor.abs()).max(1.0))
                }
            }),
            Self::Spline(surface) => {
                let (u0, u1) = surface.domain_u();
                let (v0, v1) = surface.domain_v();
                let mut points = Vec::with_capacity(9);
                for i in 0..3 {
                    for j in 0..3 {
                        let u = u0 + (u1 - u0) * i as f64 / 2.0;
                        let v = v0 + (v1 - v0) * j as f64 / 2.0;
                        points.push(surface.point(u, v)?);
                    }
                }
                let center = points.iter().fold(Vec3::ZERO, |sum, point| sum + *point)
                    * (1.0 / points.len() as f64);
                let radius = points.iter().fold(1.0_f64, |largest, point| {
                    largest.max(point.distance(center))
                });
                Ok((center, radius))
            }
        }
    }
}

/// One point where two curves meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveCurveHit {
    /// The common point.
    pub point: Vec3,
    /// Parameter on the first curve.
    pub t1: f64,
    /// Parameter on the second curve.
    pub t2: f64,
}

/// One point where a curve meets a surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveSurfaceHit {
    /// The common point.
    pub point: Vec3,
    /// Parameter on the curve.
    pub t: f64,
    /// First surface parameter.
    pub u: f64,
    /// Second surface parameter.
    pub v: f64,
}

/// One sampled point where two surfaces meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceSurfaceHit {
    /// The common point.
    pub point: Vec3,
    /// First parameter on the first surface.
    pub u1: f64,
    /// Second parameter on the first surface.
    pub v1: f64,
    /// First parameter on the second surface.
    pub u2: f64,
    /// Second parameter on the second surface.
    pub v2: f64,
}

/// Whether a parameter range is finite and non-empty.
///
/// Elementary curves and surfaces mark their unbounded directions with
/// `crate::INFINITE` (`1e100`), which is an ordinary finite `f64`; a range
/// reaching that sentinel is unbounded, so the search has to ask the curve
/// for a finite window around the query instead of sampling out to it.
fn finite(range: (f64, f64)) -> bool {
    range.0.is_finite()
        && range.1.is_finite()
        && range.1 > range.0
        && range.0 > -crate::INFINITE
        && range.1 < crate::INFINITE
}

/// Seed parameters over `range`, broken at `breaks`.
pub(crate) fn seeds(range: (f64, f64), breaks: &[f64], per_span: usize) -> Vec<f64> {
    let (first, last) = range;
    let mut pieces = vec![first];
    for &value in breaks {
        if value > first && value < last && pieces.last().is_none_or(|&previous| value > previous) {
            pieces.push(value);
        }
    }
    pieces.push(last);
    let mut out = Vec::with_capacity(pieces.len() * per_span + 1);
    for window in pieces.windows(2) {
        let (lo, hi) = (window[0], window[1]);
        for i in 0..per_span {
            out.push(lo + (hi - lo) * (i as f64 + 0.5) / per_span as f64);
        }
    }
    out.push(last);
    out
}

/// A finite range to sample a curve: its own domain, or a window around the
/// point nearest to `reference` as wide as `scale`.
fn curve_search_range(curve: CurveRef<'_>, reference: Vec3, scale: f64) -> (f64, f64) {
    // An unbounded conic grows exponentially (hyperbola) or quadratically
    // (parabola) away from its centre, so its nominal `(-INFINITE, INFINITE)`
    // domain would put the search window past the range where the curve is
    // even a finite number. Cut the window where the curve leaves a sphere
    // that covers the other curve around `reference` instead. A line keeps
    // its nominal domain: every point on it is finite.
    match curve {
        CurveRef::Elementary(Curve::Hyperbola(hyperbola)) => {
            let frame = hyperbola.frame();
            let (a, b) = hyperbola.radii();
            let reach = frame.origin().distance(reference) + 2.0 * scale + 1.0;
            let cosh2 = (reach * reach + b * b) / (a * a + b * b).max(f64::MIN_POSITIVE);
            let bound = cosh2.max(1.0).sqrt().acosh();
            if bound.is_finite() && bound > 0.0 {
                return (-bound, bound);
            }
            // The other curve lies entirely inside the vertex circle of
            // this branch: nothing on it can meet this curve, but keep a
            // small finite window around the vertex instead of falling back
            // to the unbounded nominal domain.
            return (-1.0, 1.0);
        }
        CurveRef::Elementary(Curve::Parabola(parabola)) => {
            let frame = parabola.frame();
            let focal = parabola.focal();
            let reach = frame.origin().distance(reference) + 2.0 * scale + 1.0;
            if focal > 0.0 {
                let w = -8.0 * focal * focal
                    + 4.0 * focal * (4.0 * focal * focal + reach * reach).sqrt();
                let bound = w.max(0.0).sqrt();
                if bound.is_finite() && bound > 0.0 {
                    return (-bound, bound);
                }
            } else if reach.is_finite() && reach > 0.0 {
                return (-reach, reach);
            }
        }
        _ => {}
    }
    let domain = curve.domain();
    if finite(domain) {
        return domain;
    }
    // A hyperbola or parabola parameter grows much faster than the distance
    // along it (`cosh u`, `u^2`), so padding its range by an arc-length-like
    // `scale` can push the samples out to where `point` overflows to infinity.
    // Convert the distance bound directly into the curve's own parameters.
    if let CurveRef::Elementary(elementary) = curve {
        match elementary {
            Curve::Hyperbola(hyperbola) => {
                let (a, b) = hyperbola.radii();
                let reach = hyperbola.frame().origin().distance(reference) + 4.0 * scale + 1.0;
                let along = if a > 0.0 && reach > a {
                    (reach / a).acosh()
                } else {
                    0.0
                };
                let across = if b > 0.0 {
                    (reach / b).asinh()
                } else {
                    f64::INFINITY
                };
                let bound = along.min(across).min(700.0);
                let bound = if bound.is_finite() && bound > 0.0 {
                    bound
                } else {
                    1e-9
                };
                return (-bound, bound);
            }
            Curve::Parabola(parabola) => {
                let focal = parabola.focal();
                if focal > 0.0 {
                    let reach = parabola.frame().origin().distance(reference) + 4.0 * scale + 1.0;
                    let bound = reach.min((4.0 * focal * reach).sqrt());
                    if bound.is_finite() && bound > 0.0 {
                        return (-bound, bound);
                    }
                }
            }
            _ => {}
        }
    }
    let (lo, hi) = ParametricCurve::projection_range(&curve, reference);
    if !(lo.is_finite() && hi.is_finite() && hi > lo) {
        return (-scale * 8.0, scale * 8.0);
    }
    let center = 0.5 * (lo + hi);
    let half = (0.5 * (hi - lo)).max(scale * 4.0);
    (center - half, center + half)
}

/// A finite box of `(u, v)` parameters covering the surface near `reference`.
pub(crate) fn surface_box(
    surface: SurfaceRef<'_>,
    reference: Vec3,
    scale: f64,
) -> ((f64, f64), (f64, f64)) {
    let ((u0, u1), (v0, v1)) = surface.domains();
    let half = scale * 6.0;
    let u = if finite((u0, u1)) {
        (u0, u1)
    } else if let Ok(projection) = surface.project(reference) {
        (projection.u - half, projection.u + half)
    } else {
        (-half, half)
    };
    let v = if finite((v0, v1)) {
        (v0, v1)
    } else if let Ok(projection) = surface.project(reference) {
        (projection.v - half, projection.v + half)
    } else {
        (-half, half)
    };
    (u, v)
}

fn clamp(value: f64, range: (f64, f64)) -> f64 {
    if value.is_finite() {
        value.clamp(range.0, range.1)
    } else {
        0.5 * (range.0 + range.1)
    }
}

/// Move `value` into `range`: an angle is wrapped (a cylinder's `u` of -pi/2
/// is the same point as 3*pi/2), a free parameter is clamped.
///
/// The period of an angle is a full turn, never the width of the box. A box
/// widened by a face window that was unwound past the seam can be more than a
/// turn wide, or start a turn away from the raw projection; folding by the box
/// width would then move the point by something other than whole turns, which
/// is a different place on the surface.
fn adjust(value: f64, range: (f64, f64), periodic: bool) -> f64 {
    if periodic && value.is_finite() {
        let wrapped = range.0 + (value - range.0).rem_euclid(TAU);
        if wrapped <= range.1 {
            return wrapped;
        }
        let back = wrapped - TAU;
        if back >= range.0 {
            return back;
        }
        // The box is narrower than a turn: both representatives are outside
        // it, so take the end nearer the place the value names.
        return if wrapped - range.1 <= range.0 - back {
            range.1
        } else {
            range.0
        };
    }
    clamp(value, range)
}

fn center_of(points: &[Vec3]) -> Vec3 {
    if points.is_empty() {
        return Vec3::ZERO;
    }
    points.iter().fold(Vec3::ZERO, |sum, point| sum + *point) * (1.0 / points.len() as f64)
}

fn radius_of(points: &[Vec3], center: Vec3) -> f64 {
    points.iter().fold(1.0_f64, |largest, point| {
        largest.max(point.distance(center))
    })
}

/// A rough centre and size of a curve's natural piece.
fn curve_extent(curve: CurveRef<'_>) -> Result<(Vec3, f64), MathError> {
    let domain = curve.domain();
    let unbounded_conic = matches!(
        curve,
        CurveRef::Elementary(Curve::Hyperbola(_) | Curve::Parabola(_))
    );
    let range = if finite(domain) && !unbounded_conic {
        domain
    } else {
        curve_search_range(curve, Vec3::ZERO, 1.0)
    };
    let mut points = Vec::with_capacity(9);
    for i in 0..=8 {
        let t = range.0 + (range.1 - range.0) * i as f64 / 8.0;
        points.push(curve.point(t)?);
    }
    let center = center_of(&points);
    Ok((center, radius_of(&points, center)))
}

/// Push `hit` unless an earlier hit is the same point.
fn push_curve_curve(hits: &mut Vec<CurveCurveHit>, hit: CurveCurveHit) {
    if hits
        .iter()
        .all(|known| known.point.distance(hit.point) > CONFUSION)
    {
        hits.push(hit);
    }
}

fn push_curve_surface(hits: &mut Vec<CurveSurfaceHit>, hit: CurveSurfaceHit) {
    // A tangent contact has a double root: Newton's residual near it is only
    // quadratic in the distance from the contact, so two seeds on either side
    // stop a fraction of `CONFUSION` apart. They are one contact, not two;
    // average the pair instead of counting it twice.
    let merge = 4.0 * CONFUSION;
    if let Some(known) = hits
        .iter_mut()
        .find(|known| known.point.distance(hit.point) <= merge)
    {
        known.point = (known.point + hit.point) * 0.5;
        known.t = 0.5 * (known.t + hit.t);
        known.u = 0.5 * (known.u + hit.u);
        known.v = 0.5 * (known.v + hit.v);
        return;
    }
    hits.push(hit);
}

fn push_surface_surface(hits: &mut Vec<SurfaceSurfaceHit>, hit: SurfaceSurfaceHit) {
    if hits
        .iter()
        .all(|known| known.point.distance(hit.point) > 10.0 * CONFUSION)
    {
        hits.push(hit);
    }
}

/// Newton on `A(t) = B(s)`, with a halving line search on the distance.
fn polish_curves(
    a: CurveRef<'_>,
    b: CurveRef<'_>,
    range_a: (f64, f64),
    range_b: (f64, f64),
    mut t: f64,
    mut s: f64,
) -> Result<CurveCurveHit, IntersectError> {
    let mut best = {
        let (pa, _) = a.d1(t)?;
        let (pb, _) = b.d1(s)?;
        (pa.distance(pb), t, s)
    };
    for _ in 0..MAX_NEWTON {
        let (pa, da, dda) = a.d2(t)?;
        let (pb, db, ddb) = b.d2(s)?;
        let offset = pa - pb;
        let g1 = offset.dot(da);
        let g2 = -offset.dot(db);
        let aa = da.norm2() + offset.dot(dda);
        let bb = -da.dot(db);
        let cc = db.norm2() - offset.dot(ddb);
        let determinant = aa * cc - bb * bb;
        // A tangency makes this determinant vanish at the hit, but the step is
        // still finite there (both the residual and the determinant are
        // second order in the angle between the tangents), so only a truly
        // degenerate system is abandoned.
        if determinant.abs() <= 1e-30 * aa.abs().max(cc.abs()).max(1.0) {
            break;
        }
        let step_t = (-g1 * cc + bb * g2) / determinant;
        let step_s = (bb * g1 - aa * g2) / determinant;
        if !(step_t.is_finite() && step_s.is_finite()) {
            break;
        }
        if step_t.abs() > 10.0 * (1.0 + t.abs()) || step_s.abs() > 10.0 * (1.0 + s.abs()) {
            break;
        }
        let current = offset.norm2();
        let mut factor = 1.0;
        let mut accepted = false;
        let mut next = (t, s);
        let mut next_distance = 0.0;
        for _ in 0..MAX_HALVINGS {
            let nt = clamp(t + factor * step_t, range_a);
            let ns = clamp(s + factor * step_s, range_b);
            let (qa, _) = a.d1(nt)?;
            let (qb, _) = b.d1(ns)?;
            if (qa - qb).norm2() < current {
                next = (nt, ns);
                next_distance = qa.distance(qb);
                accepted = true;
                break;
            }
            factor *= 0.5;
        }
        if !accepted {
            break;
        }
        let movement = (next.0 - t).abs() + (next.1 - s).abs();
        (t, s) = next;
        if next_distance < best.0 {
            best = (next_distance, t, s);
        }
        if movement <= 1e-15 * (1.0 + t.abs() + s.abs()) {
            break;
        }
    }
    let (pa, da) = a.d1(best.1)?;
    let (pb, db) = b.d1(best.2)?;
    let mut hit = CurveCurveHit {
        point: (pa + pb) * 0.5,
        t1: best.1,
        t2: best.2,
    };
    // Two curves that graze each other meet at a double root. The Newton
    // system above is singular there, so it stops as soon as both tangents are
    // parallel and the distance is small, leaving the parameter off by the
    // square root of the round-off. A golden-section search on the distance
    // from one curve to the other recovers the double root to full precision.
    let parallel = da.cross(db).norm() <= 1e-5 * da.norm() * db.norm();
    if parallel && hit.point.distance(pa) <= 10.0 * CONFUSION {
        let window = 0.01 * (1.0 + hit.t1.abs());
        let mut lo = clamp(hit.t1 - window, range_a);
        let mut hi = clamp(hit.t1 + window, range_a);
        if hi > lo {
            let shrink = 0.5 * (5.0_f64.sqrt() - 1.0);
            let mut c = hi - shrink * (hi - lo);
            let mut d = lo + shrink * (hi - lo);
            // The golden search only moves `a` inside a 1% window around the
            // contact, so the closest point on `b` moves smoothly nearby. Keep
            // that parameter as the seed for the next projection: on a traced
            // spline with thousands of knots a full global search per golden
            // step is what makes a tangency expensive.
            let mut near = hit.t2;
            let mut fc = distance_on(a, b, c, &mut near)?;
            let mut fd = distance_on(a, b, d, &mut near)?;
            for _ in 0..80 {
                if fc <= fd {
                    hi = d;
                    d = c;
                    fd = fc;
                    c = hi - shrink * (hi - lo);
                    fc = distance_on(a, b, c, &mut near)?;
                } else {
                    lo = c;
                    c = d;
                    fc = fd;
                    d = lo + shrink * (hi - lo);
                    fd = distance_on(a, b, d, &mut near)?;
                }
            }
            let t = 0.5 * (lo + hi);
            let point = a.point(t)?;
            let projection = b.project(point)?;
            if projection.distance < pa.distance(pb) {
                hit.point = point;
                hit.t1 = t;
                hit.t2 = projection.parameter;
            }
        }
    }
    Ok(hit)
}

/// How far one point of curve `a` is from curve `b`, starting the projection
/// on `b` at `near` and updating it to the parameter found.
fn distance_on(
    a: CurveRef<'_>,
    b: CurveRef<'_>,
    t: f64,
    near: &mut f64,
) -> Result<f64, IntersectError> {
    let point = a.point(t)?;
    let projection = seed_project_near(b, point, *near)?;
    *near = projection.parameter;
    Ok(projection.distance)
}

/// The one point where two lines meet, in closed form.
///
/// The sampling seed below needs a seed near the crossing, which two long
/// lines far from the origin do not offer; two lines always have a closed
/// form, so they are solved directly.
fn line_line(one: &Line, two: &Line) -> Result<Vec<CurveCurveHit>, IntersectError> {
    let d1 = one.direction();
    let d2 = two.direction();
    let p = two.origin() - one.origin();
    let aa = d1.dot(d1);
    let bb = d1.dot(d2);
    let cc = d2.dot(d2);
    let dd = d1.dot(p);
    let ee = d2.dot(p);
    let det = aa * cc - bb * bb;
    // Lines a nanometre apart are distinct: a coincidence or a meeting is
    // judged at round-off scale relative to where the lines lie, not at the
    // modelling tolerance. Two skew lines whose closest approach is smaller
    // than `CONFUSION` would otherwise report a false vertex on each.
    let scale = 1.0 + one.origin().norm().max(two.origin().norm());
    let tolerance = 1e-12 * scale;
    if det.abs() <= 1e-24 * aa * cc {
        // Parallel: they share a curve when they are also collinear.
        if d1.cross(p).norm() <= tolerance * aa.sqrt() {
            return Err(IntersectError::Coincident);
        }
        return Ok(Vec::new());
    }
    let t1 = (cc * dd - bb * ee) / det;
    let t2 = (bb * dd - aa * ee) / det;
    let pa = one.point(t1)?;
    let pb = two.point(t2)?;
    let reach = 1.0 + pa.norm().max(pb.norm());
    if pa.distance(pb) > 1e-12 * reach {
        return Ok(Vec::new());
    }
    Ok(vec![CurveCurveHit {
        point: (pa + pb) * 0.5,
        t1,
        t2,
    }])
}

/// The angle a point makes about a circle's own axis.
fn circle_parameter(circle: &Circle, point: Vec3) -> f64 {
    let frame = circle.frame();
    let offset = point - frame.origin();
    frame.y().dot(offset).atan2(frame.x().dot(offset))
}

/// A line and a circle, solved on the circle's own plane.
///
/// The line pierces the plane at one parameter, or lies in it and meets the
/// circle in the two roots of a quadratic. Both cases then place the hit on the
/// circle by its angle, which is how the splitter names a point on the curve.
fn line_circle(line: &Line, circle: &Circle) -> Result<Vec<CurveCurveHit>, IntersectError> {
    let frame = circle.frame();
    let center = frame.origin();
    let normal = frame.z();
    let radius = circle.radius();
    let direction = line.direction();
    let offset = line.origin() - center;
    // As for two lines, a miss by a nanometre is a miss: judge the meeting at
    // round-off scale relative to the circle and line, not at `CONFUSION`.
    let scale = 1.0 + center.norm().max(line.origin().norm()) + radius;
    let tolerance = 1e-12 * scale;
    let denominator = normal.dot(direction);
    let height = normal.dot(offset);
    let mut points: Vec<(f64, Vec3)> = Vec::new();
    if denominator.abs() > 1e-12 {
        // The line crosses the plane in a single point; it is on the circle
        // only when that point is the right distance from the centre.
        let t1 = -height / denominator;
        let point = line.point(t1)?;
        if (point.distance(center) - radius).abs() <= tolerance {
            points.push((t1, point));
        }
    } else {
        // Parallel to the plane: either clear of it, or lying in it.
        if height.abs() > tolerance {
            return Ok(Vec::new());
        }
        let along = offset.dot(direction);
        let gap = (offset.dot(offset) - along * along).max(0.0);
        let square = radius * radius - gap;
        if square < -tolerance * radius.max(1.0) {
            return Ok(Vec::new());
        }
        let reach = square.max(0.0).sqrt();
        let first = -along - reach;
        points.push((first, line.point(first)?));
        let last = -along + reach;
        if (last - first).abs() > tolerance {
            points.push((last, line.point(last)?));
        }
    }
    let mut hits = Vec::with_capacity(points.len());
    for (t1, point) in points {
        let t2 = circle_parameter(circle, point);
        if circle.point(t2)?.distance(point) <= tolerance * 2.0 {
            hits.push(CurveCurveHit { point, t1, t2 });
        }
    }
    Ok(hits)
}

/// The conic part of a line-and-conic problem.
#[derive(Clone, Copy)]
enum ConicKind {
    Ellipse { a: f64, b: f64 },
    Hyperbola { a: f64, b: f64 },
    Parabola { focal: f64 },
}

/// A line and an elementary conic, solved from the conic's quadratic form.
///
/// A conic is planar. A line that crosses its plane meets it in at most one
/// point, the point where it pierces the plane; that point alone is tested
/// against the conic. Solving the conic's equation for the line's projection
/// instead would report roots of the projected line, and a projection that
/// grazes the conic can land inside the tolerance beside the one true
/// crossing. A line lying in the conic's plane is `p0 + t d` in the conic's
/// own frame, and the implicit equation is quadratic in `t`, so the meetings
/// are the real roots of one quadratic. Each root is named by the conic's own
/// parameter, which is how the splitter places a vertex on the curve. This
/// replaces the sampled search, which walked every break of the conic and
/// cost milliseconds per pair in a boolean with many elliptical rims.
fn line_conic(line: &Line, curve: &Curve) -> Result<Vec<CurveCurveHit>, IntersectError> {
    let (frame, kind) = match curve {
        Curve::Circle(circle) => {
            let radius = circle.radius();
            (
                *circle.frame(),
                ConicKind::Ellipse {
                    a: radius,
                    b: radius,
                },
            )
        }
        Curve::Ellipse(ellipse) => {
            let (a, b) = ellipse.radii();
            (*ellipse.frame(), ConicKind::Ellipse { a, b })
        }
        Curve::Hyperbola(hyperbola) => {
            let (a, b) = hyperbola.radii();
            (*hyperbola.frame(), ConicKind::Hyperbola { a, b })
        }
        Curve::Parabola(parabola) => (
            *parabola.frame(),
            ConicKind::Parabola {
                focal: parabola.focal(),
            },
        ),
        _ => return Ok(Vec::new()),
    };
    if matches!(kind, ConicKind::Parabola { focal } if focal == 0.0) {
        // A zero focal length makes the parabola its own axis line, whose
        // parameter is the local x coordinate.
        let axis = Line::new(frame.origin(), frame.x())?;
        let mut out = Vec::new();
        for hit in line_line(line, &axis)? {
            let point = line.point(hit.t1)?;
            let u = frame.x().dot(point - frame.origin());
            if curve.point(u)?.distance(point) <= CONFUSION {
                out.push(CurveCurveHit {
                    point,
                    t1: hit.t1,
                    t2: u,
                });
            }
        }
        return Ok(out);
    }
    let start = line.origin() - frame.origin();
    let u0 = frame.x().dot(start);
    let v0 = frame.y().dot(start);
    let direction = line.direction();
    let du = frame.x().dot(direction);
    let dv = frame.y().dot(direction);
    let across = frame.z().dot(direction);
    let height = frame.z().dot(start);
    if across.abs() > 1e-12 {
        // The line pierces the conic's plane once. Test that point directly.
        let t = -height / across;
        let point = line.point(t)?;
        let offset = point - frame.origin();
        let local_u = frame.x().dot(offset);
        let local_v = frame.y().dot(offset);
        let t2 = match kind {
            ConicKind::Ellipse { a, b } => (local_v / b).atan2(local_u / a),
            ConicKind::Hyperbola { a: _, b } => (local_v / b).asinh(),
            ConicKind::Parabola { .. } => local_v,
        };
        if curve.point(t2)?.distance(point) <= CONFUSION {
            return Ok(vec![CurveCurveHit { point, t1: t, t2 }]);
        }
        return Ok(Vec::new());
    }
    if height.abs() > CONFUSION {
        return Ok(Vec::new());
    }
    let (qa, qb, qc) = match kind {
        ConicKind::Ellipse { a, b } => (
            (du / a).powi(2) + (dv / b).powi(2),
            2.0 * (u0 * du / (a * a) + v0 * dv / (b * b)),
            (u0 / a).powi(2) + (v0 / b).powi(2) - 1.0,
        ),
        ConicKind::Hyperbola { a, b } => (
            (du / a).powi(2) - (dv / b).powi(2),
            2.0 * (u0 * du / (a * a) - v0 * dv / (b * b)),
            (u0 / a).powi(2) - (v0 / b).powi(2) - 1.0,
        ),
        ConicKind::Parabola { focal } => (
            dv * dv,
            2.0 * v0 * dv - 4.0 * focal * du,
            v0 * v0 - 4.0 * focal * u0,
        ),
    };
    let magnitude = qa.abs().max(qb.abs()).max(qc.abs()).max(f64::MIN_POSITIVE);
    let tiny = 1e-12 * magnitude;
    let mut roots = Vec::with_capacity(2);
    if qa.abs() <= tiny {
        if qb.abs() > tiny {
            roots.push(-qc / qb);
        }
    } else {
        let discriminant = qb * qb - 4.0 * qa * qc;
        // A tangent line leaves a double root, whose discriminant can come
        // out a few round-off steps negative; the on-curve check below still
        // has the last word.
        if discriminant < -(CONFUSION * magnitude).powi(2) {
            return Ok(Vec::new());
        }
        let square = discriminant.max(0.0).sqrt();
        let stable = -0.5 * (qb + qb.signum() * square);
        roots.push(stable / qa);
        if stable.abs() > tiny {
            roots.push(qc / stable);
        }
    }
    let mut hits: Vec<CurveCurveHit> = Vec::with_capacity(roots.len());
    for t in roots {
        let point = line.point(t)?;
        let offset = point - frame.origin();
        let local_u = frame.x().dot(offset);
        let local_v = frame.y().dot(offset);
        let t2 = match kind {
            ConicKind::Ellipse { a, b } => (local_v / b).atan2(local_u / a),
            ConicKind::Hyperbola { a: _, b } => (local_v / b).asinh(),
            ConicKind::Parabola { .. } => local_v,
        };
        if curve.point(t2)?.distance(point) > CONFUSION {
            continue;
        }
        // A double root names one point, whichever of the two formulas
        // produced it.
        if hits
            .iter()
            .any(|hit: &CurveCurveHit| hit.point.distance(point) <= CONFUSION)
        {
            continue;
        }
        hits.push(CurveCurveHit { point, t1: t, t2 });
    }
    Ok(hits)
}

/// Whether `curve` is one of the planar conics.
fn is_conic(curve: &Curve) -> bool {
    matches!(
        curve,
        Curve::Circle(_) | Curve::Ellipse(_) | Curve::Hyperbola(_) | Curve::Parabola(_)
    )
}

/// Two planar conics: their planes meet in a line, and every common point is
/// where that line meets both conics.
///
/// The line-and-conic solve is closed form, so a tangency lands on the exact
/// double root instead of on a sampled band around it, and an unbounded conic
/// never sends the generic sampling search out to a huge parameter range.
fn conic_conic(one: &Curve, two: &Curve) -> Result<Vec<CurveCurveHit>, IntersectError> {
    let plane = |curve: &Curve| -> (Vec3, Vec3) {
        let frame = match curve {
            Curve::Circle(curve) => curve.frame(),
            Curve::Ellipse(curve) => curve.frame(),
            Curve::Hyperbola(curve) => curve.frame(),
            Curve::Parabola(curve) => curve.frame(),
            Curve::Line(_) => unreachable!("a line is not a conic"),
        };
        (frame.origin(), frame.z())
    };
    let (point_one, normal_one) = plane(one);
    let (point_two, normal_two) = plane(two);
    let across = normal_one.cross(normal_two);
    let Some(direction) = across.normalized() else {
        // Parallel planes: distinct ones do not meet; coplanar conics fall
        // back to the generic sampled search.
        let offset = point_two - point_one;
        if normal_one.dot(offset).abs() > CONFUSION {
            return Ok(Vec::new());
        }
        return generic_curve_curve(one, two);
    };
    let cosine = normal_one.dot(normal_two);
    let denominator = 1.0 - cosine * cosine;
    if denominator.abs() <= 1e-14 {
        return generic_curve_curve(one, two);
    }
    let first = normal_one.dot(point_one);
    let second = normal_two.dot(point_two);
    // A point on both planes: the normals are unit and the planes are
    // n . x = d, so x = ((d1 - c d2) n1 + (d2 - c d1) n2) / (1 - c^2).
    let origin = (normal_one * (first - cosine * second) + normal_two * (second - cosine * first))
        * (1.0 / denominator);
    let line = Line::new(origin, direction)?;
    let hits_one = line_conic(&line, one)?;
    let hits_two = line_conic(&line, two)?;
    let mut hits = Vec::new();
    for one in &hits_one {
        for two in &hits_two {
            if one.point.distance(two.point) <= 10.0 * CONFUSION {
                push_curve_curve(
                    &mut hits,
                    CurveCurveHit {
                        point: (one.point + two.point) * 0.5,
                        t1: one.t2,
                        t2: two.t2,
                    },
                );
            }
        }
    }
    Ok(hits)
}

/// The generic sampled curve/curve search for two elementary conics that lie
/// in one plane.
fn generic_curve_curve(one: &Curve, two: &Curve) -> Result<Vec<CurveCurveHit>, IntersectError> {
    let a = CurveRef::Elementary(one);
    let b = CurveRef::Elementary(two);
    let (center_a, radius_a) = curve_extent(a)?;
    let (center_b, radius_b) = curve_extent(b)?;
    let scale = radius_a.max(radius_b).max(1.0);
    let range_a = curve_search_range(a, center_b, scale);
    let range_b = curve_search_range(b, center_a, scale);
    let seeds_a = seeds(range_a, &a.breaks(), CURVE_SEEDS);
    let seeds_b = seeds(range_b, &b.breaks(), CURVE_SEEDS);
    let points_a = seeds_a
        .iter()
        .map(|&t| a.point(t))
        .collect::<Result<Vec<_>, _>>()?;
    let points_b = seeds_b
        .iter()
        .map(|&s| b.point(s))
        .collect::<Result<Vec<_>, _>>()?;
    // The same cell bound as the sampled search: a seed farther from the
    // other curve than its own cell plus the other sampling's cover cannot be
    // led by Newton to a meeting, so projecting and polishing it is needless.
    // Coplanar tangent ellipses otherwise spend milliseconds per seed on
    // projections and tangency refinement that land on points already found.
    let seed_bound = |points: &[Vec3], i: usize| -> f64 {
        let mut bound = 0.0_f64;
        if i > 0 {
            bound = bound.max(points[i].distance(points[i - 1]));
        }
        if i + 1 < points.len() {
            bound = bound.max(points[i].distance(points[i + 1]));
        }
        1.5 * bound
    };
    let sample_cover = |points: &[Vec3]| -> f64 {
        let mut cover = 0.0_f64;
        for pair in points.windows(2) {
            cover = cover.max(pair[0].distance(pair[1]));
        }
        cover
    };
    let cover_a = sample_cover(&points_a);
    let cover_b = sample_cover(&points_b);
    let nearest_sample = |point: Vec3, samples: &[Vec3]| -> f64 {
        samples
            .iter()
            .map(|&sample| point.distance(sample))
            .fold(f64::INFINITY, f64::min)
    };
    let mut already = 0;
    let mut hits = Vec::new();
    for (i, &t) in seeds_a.iter().enumerate() {
        let point = points_a[i];
        if nearest_sample(point, &points_b) - cover_b > seed_bound(&points_a, i) {
            continue;
        }
        let projection = seed_project(b, point)?;
        if projection.distance <= CONFUSION {
            already += 1;
        }
        if projection.distance > CONFUSION && projection.distance > seed_bound(&points_a, i) {
            continue;
        }
        let hit = polish_curves(a, b, range_a, range_b, t, projection.parameter)?;
        if hit.point.distance(a.point(hit.t1)?) <= CONFUSION
            && hit.point.distance(b.point(hit.t2)?) <= CONFUSION
        {
            push_curve_curve(&mut hits, hit);
        }
    }
    for (i, &s) in seeds_b.iter().enumerate() {
        let point = points_b[i];
        if nearest_sample(point, &points_a) - cover_a > seed_bound(&points_b, i) {
            continue;
        }
        let projection = seed_project(a, point)?;
        if projection.distance <= CONFUSION {
            already += 1;
        }
        if projection.distance > CONFUSION && projection.distance > seed_bound(&points_b, i) {
            continue;
        }
        let hit = polish_curves(a, b, range_a, range_b, projection.parameter, s)?;
        if hit.point.distance(a.point(hit.t1)?) <= CONFUSION
            && hit.point.distance(b.point(hit.t2)?) <= CONFUSION
        {
            push_curve_curve(&mut hits, hit);
        }
    }
    if already * 10 >= 9 * (seeds_a.len() + seeds_b.len()) {
        return Err(IntersectError::Coincident);
    }
    Ok(hits)
}

/// Two circles: their planes meet in the line that carries every common point.
///
/// Parallel planes leave a two-dimensional problem; otherwise the line of
/// intersection is cut by the second circle and each point is tested on the
/// first. Same plane and same centre is the `Coincident` refusal.
fn circle_circle(one: &Circle, two: &Circle) -> Result<Vec<CurveCurveHit>, IntersectError> {
    let first = one.frame();
    let second = two.frame();
    let center_one = first.origin();
    let center_two = second.origin();
    let axis_one = first.z();
    let axis_two = second.z();
    let radius_one = one.radius();
    let radius_two = two.radius();
    let across = axis_one.cross(axis_two);
    let mut points: Vec<Vec3> = Vec::new();
    if across.norm() <= 1e-12 {
        // Parallel planes. A non-zero gap leaves nothing in common.
        if (center_two - center_one).dot(axis_one).abs() > CONFUSION {
            return Ok(Vec::new());
        }
        if center_one.distance(center_two) <= CONFUSION {
            if (radius_one - radius_two).abs() <= CONFUSION {
                return Err(IntersectError::Coincident);
            }
            return Ok(Vec::new());
        }
        // In the first circle's frame this is the textbook two-circle case.
        let dx = (center_two - center_one).dot(first.x());
        let dy = (center_two - center_one).dot(first.y());
        let distance = dx.hypot(dy);
        // A tangency is decided by comparing the centre distance with the sum
        // and difference of the radii directly. Near tangency the textbook
        // `r^2 - along^2` subtracts two nearly equal squares and can turn a
        // nanometre gap into a pair of intersection points a hundred
        // micrometres apart; the product of the two gaps below has no such
        // cancellation. Within a nanometre-scale band around a tangency the
        // meeting is the single tangent point: two curves that close at one
        // point, not two crossings a sliver apart.
        let radius = radius_one.max(radius_two);
        let tangent_tolerance = 1e-9 * (1.0 + radius);
        let outer = radius_one + radius_two;
        let inner = (radius_one - radius_two).abs();
        if distance > outer + tangent_tolerance
            || distance < inner - tangent_tolerance
            || distance == 0.0
        {
            return Ok(Vec::new());
        }
        // Write `(d^2 + r1^2 - r2^2) / 2d` as `d/2 + (r1 - r2)(r1 + r2) / 2d`. For
        // equal radii a millimetre apart the literal form adds `d^2` to `r1^2`
        // before subtracting `r2^2`, which loses the low bits and moves the
        // intersection off the true centre plane.
        let along = 0.5 * distance
            + (radius_one - radius_two) * (radius_one + radius_two) / (2.0 * distance);
        let across_outer = outer * outer - distance * distance;
        let across_inner = distance * distance - inner * inner;
        let tangent = (distance - inner).abs() <= tangent_tolerance
            || (distance - outer).abs() <= tangent_tolerance;
        let height = if tangent || across_outer <= 0.0 || across_inner <= 0.0 {
            0.0
        } else {
            (across_outer * across_inner).sqrt() / (2.0 * distance)
        };
        let base =
            center_one + first.x() * (dx / distance * along) + first.y() * (dy / distance * along);
        let step = first.x() * (-dy / distance * height) + first.y() * (dx / distance * height);
        points.push(base + step);
        if height > tangent_tolerance {
            points.push(base - step);
        }
    } else {
        // The common points lie on the line where the two planes meet:
        // p0 = (d1 (n2 x u) + d2 (u x n1)) / |u|^2 for planes n . x = d.
        let span = across.dot(across);
        let d1 = axis_one.dot(center_one);
        let d2 = axis_two.dot(center_two);
        let origin = (axis_two.cross(across) * d1 + across.cross(axis_one) * d2) * (1.0 / span);
        let direction = across * (1.0 / span.sqrt());
        let offset = origin - center_two;
        let along = offset.dot(direction);
        let gap = (offset.dot(offset) - along * along).max(0.0);
        let square = radius_two * radius_two - gap;
        if square < -CONFUSION * radius_two.max(1.0) {
            return Ok(Vec::new());
        }
        let reach = square.max(0.0).sqrt();
        let first_s = -along - reach;
        let last_s = -along + reach;
        for s in [first_s, last_s] {
            let point = origin + direction * s;
            if (point.distance(center_one) - radius_one).abs() > CONFUSION {
                continue;
            }
            if points
                .iter()
                .any(|known| known.distance(point) <= CONFUSION)
            {
                continue;
            }
            points.push(point);
        }
    }
    let mut hits = Vec::with_capacity(points.len());
    for point in points {
        let t1 = circle_parameter(one, point);
        let t2 = circle_parameter(two, point);
        if one.point(t1)?.distance(point) <= CONFUSION
            && two.point(t2)?.distance(point) <= CONFUSION
        {
            hits.push(CurveCurveHit { point, t1, t2 });
        }
    }
    Ok(hits)
}

/// A free-form curve against a line, solved as a one-dimensional root problem.
///
/// A point is on the line when its perpendicular distance is zero. That squared
/// distance is cheap to evaluate and smooth, so a dense sample per smooth span
/// brackets every crossing and every tangent dip; only the bracketed minima are
/// polished, and a 2-D Newton start is never spent on a seed that cannot meet.
fn curve_line(curve: CurveRef<'_>, line: &Line) -> Result<Vec<CurveCurveHit>, IntersectError> {
    let (first, last) = curve.domain();
    if !(first.is_finite() && last.is_finite() && last > first) {
        return Ok(Vec::new());
    }
    let direction = line.direction();
    let origin = line.origin();
    let measure = |t: f64| -> Result<(f64, f64), IntersectError> {
        let (point, derivative) = curve.d1(t)?;
        let offset = point - origin;
        let along = offset.dot(direction);
        let radial = offset - direction * along;
        let slope = 2.0 * radial.dot(derivative - direction * derivative.dot(direction));
        Ok((radial.dot(radial), slope))
    };
    let mut bounds = Vec::with_capacity(4);
    bounds.push(first);
    bounds.extend(curve.breaks());
    bounds.push(last);
    let seeds = CURVE_SEEDS;
    let tolerance_squared = CONFUSION * CONFUSION;
    let mut hits: Vec<CurveCurveHit> = Vec::new();
    let mut on_line = 0usize;
    let mut sampled = 0usize;
    let accept = |t: f64, hits: &mut Vec<CurveCurveHit>| -> Result<(), IntersectError> {
        let (point, _) = curve.d1(t)?;
        let along = (point - origin).dot(direction);
        let hit_point = line.point(along)?;
        if hit_point.distance(point) <= CONFUSION
            && hits
                .iter()
                .all(|known| known.point.distance(hit_point) > CONFUSION)
        {
            hits.push(CurveCurveHit {
                point: hit_point,
                t1: t,
                t2: along,
            });
        }
        Ok(())
    };
    for span in bounds.windows(2) {
        let (low, high) = (span[0], span[1]);
        if high <= low {
            continue;
        }
        let mut previous = {
            let (squared, slope) = measure(low)?;
            sampled += 1;
            if squared <= tolerance_squared {
                on_line += 1;
                accept(low, &mut hits)?;
            }
            (low, slope)
        };
        for step in 1..=seeds {
            let t = low + (high - low) * step as f64 / seeds as f64;
            let (squared, slope) = measure(t)?;
            sampled += 1;
            if squared <= tolerance_squared {
                on_line += 1;
                accept(t, &mut hits)?;
            }
            // A local minimum of the squared distance has the slope going from
            // negative to positive. A crossing and a tangency both sit in such
            // a bracket; the sample gives a small enough interval for a
            // golden-section search to find the one minimum.
            if previous.1 < 0.0 && slope > 0.0 {
                let (mut left, mut right) = (previous.0, t);
                let golden = 0.618_033_988_749_894_9;
                let mut inner_left = right - golden * (right - left);
                let mut inner_right = left + golden * (right - left);
                let mut value_left = measure(inner_left)?.0;
                let mut value_right = measure(inner_right)?.0;
                for _ in 0..60 {
                    if value_left < value_right {
                        right = inner_right;
                        inner_right = inner_left;
                        value_right = value_left;
                        inner_left = right - golden * (right - left);
                        value_left = measure(inner_left)?.0;
                    } else {
                        left = inner_left;
                        inner_left = inner_right;
                        value_left = value_right;
                        inner_right = left + golden * (right - left);
                        value_right = measure(inner_right)?.0;
                    }
                }
                let t = 0.5 * (left + right);
                if measure(t)?.0 <= tolerance_squared {
                    accept(t, &mut hits)?;
                }
            }
            previous = (t, slope);
        }
    }
    if sampled > 0 && on_line * 10 >= 9 * sampled {
        return Err(IntersectError::Coincident);
    }
    Ok(hits)
}

/// A cheap closest-point query for seeding an intersection search.
///
/// The generic search samples a whole span to find the nearest point, which is
/// needless work for a circle whose nearest point is a closed form. This is
/// only used to seed Newton polishing, where a parameter a few round-off steps
/// from the generic answer converges to the same validated hit. Callers that
/// compare parameters (the boolean loop merger) keep using `CurveRef::project`,
/// whose answer must stay exactly the generic one.
fn seed_project(curve: CurveRef<'_>, query: Vec3) -> Result<Projection, MathError> {
    match curve {
        CurveRef::Elementary(Curve::Circle(circle)) => circle_seed_project(circle, query),
        CurveRef::Spline(spline) => spline_seed_project(spline, query),
        _ => project_point(&curve, query),
    }
}

/// A cheap closest-point query on a spline for seeding an intersection search.
///
/// Finds the nearest of a fixed set of samples on the stack and refines it
/// with Newton on `(C(s) - Q) . C'(s) = 0`, the first-order condition of the
/// closest point. The parameter only starts the curve-curve Newton polish,
/// which converges to the same validated hit; the arc-length style search of
/// `project_point` (which bisects every stationary bracket to full precision)
/// was most of the cost of seeding a traced-spline intersection.
fn spline_seed_project(spline: &BSplineCurve, query: Vec3) -> Result<Projection, MathError> {
    if !query.is_finite() {
        return Err(MathError::NotFinite);
    }
    let (first, last) = spline.domain();
    if !(first.is_finite() && last.is_finite() && last > first) {
        return Err(MathError::EmptyDomain);
    }
    const CELLS: usize = 24;
    let mut best_s = first;
    let mut best_point = spline.point(first)?;
    let mut best_distance = best_point.distance(query);
    for cell in 0..CELLS {
        let s = first + (last - first) * (cell as f64 + 0.5) / CELLS as f64;
        let (point, _) = spline.d1(s)?;
        let distance = point.distance(query);
        if distance < best_distance {
            best_distance = distance;
            best_s = s;
            best_point = point;
        }
    }
    let end_point = spline.point(last)?;
    let end_distance = end_point.distance(query);
    if end_distance < best_distance {
        best_distance = end_distance;
        best_s = last;
        best_point = end_point;
    }
    let mut s = best_s;
    let mut point = best_point;
    let mut distance = best_distance;
    for _ in 0..16 {
        let (sample, tangent, curvature) = spline.d2(s)?;
        let offset = sample - query;
        let slope = offset.dot(tangent);
        let bend = tangent.norm2() + offset.dot(curvature);
        if !(slope.is_finite() && bend.is_finite()) || bend <= 0.0 {
            break;
        }
        let step = -slope / bend;
        if !step.is_finite() {
            break;
        }
        let mut factor = 1.0;
        let mut accepted = false;
        let mut next_s = s;
        let mut next_point = sample;
        let mut next_distance = distance;
        for _ in 0..12 {
            let trial_s = (s + factor * step).clamp(first, last);
            let (trial_point, _) = spline.d1(trial_s)?;
            let trial_distance = trial_point.distance(query);
            if trial_distance <= next_distance {
                next_s = trial_s;
                next_point = trial_point;
                next_distance = trial_distance;
                accepted = true;
                break;
            }
            factor *= 0.5;
        }
        if !accepted {
            break;
        }
        let movement = (next_s - s).abs();
        s = next_s;
        point = next_point;
        distance = next_distance;
        if movement <= 1e-15 * (1.0 + s.abs()) {
            break;
        }
    }
    Ok(Projection {
        parameter: s,
        point,
        distance,
    })
}

/// An axis-aligned box that contains every point of a spline: the control
/// points' convex hull bounds the curve, since every basis function is
/// non-negative and the weights of a rational curve are positive.
fn pole_box(poles: &[Vec3], start: usize, end: usize) -> (Vec3, Vec3) {
    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for pole in &poles[start..end] {
        low.x = low.x.min(pole.x);
        low.y = low.y.min(pole.y);
        low.z = low.z.min(pole.z);
        high.x = high.x.max(pole.x);
        high.y = high.y.max(pole.y);
        high.z = high.z.max(pole.z);
    }
    (low, high)
}

fn boxes_meet(one: (Vec3, Vec3), two: (Vec3, Vec3), pad: f64) -> bool {
    one.0.x - pad <= two.1.x
        && two.0.x - pad <= one.1.x
        && one.0.y - pad <= two.1.y
        && two.0.y - pad <= one.1.y
        && one.0.z - pad <= two.1.z
        && two.0.z - pad <= one.1.z
}

/// Boxes of a spline cut into chunks of consecutive parameter spans. Each
/// chunk's box is the convex hull box of every control point of its spans.
fn spline_chunk_boxes(spline: &BSplineCurve) -> Vec<(Vec3, Vec3)> {
    const CHUNKS: usize = 32;
    let poles = spline.poles();
    let degree = spline.degree();
    let spans = poles.len().saturating_sub(degree);
    if spans == 0 || poles.len() < degree + 1 {
        return Vec::new();
    }
    let per_chunk = spans.div_ceil(CHUNKS).max(1);
    let mut boxes = Vec::with_capacity(spans.div_ceil(per_chunk));
    let mut start = 0;
    while start < spans {
        let end = (start + per_chunk).min(spans);
        let pole_end = (end + degree).min(poles.len());
        boxes.push(pole_box(poles, start, pole_end));
        start = end;
    }
    boxes
}

/// Bounding box of a bounded planar conic, or `None` for an unbounded one.
fn elementary_curve_box(curve: &Curve) -> Option<(Vec3, Vec3)> {
    let (frame, a, b) = match curve {
        Curve::Circle(circle) => (circle.frame(), circle.radius(), circle.radius()),
        Curve::Ellipse(ellipse) => {
            let (a, b) = ellipse.radii();
            (ellipse.frame(), a, b)
        }
        _ => return None,
    };
    let origin = frame.origin();
    let x = frame.x();
    let y = frame.y();
    let extent = |axis: Vec3| {
        let p = a * x.dot(axis);
        let q = b * y.dot(axis);
        (p * p + q * q).sqrt()
    };
    let ex = Vec3::new(extent(Vec3::X), extent(Vec3::Y), extent(Vec3::Z));
    Some((origin - ex, origin + ex))
}

/// A conservative rejection test: whether two curves can possibly share a
/// point, judged from bounding boxes that are guaranteed to contain them.
/// `true` means "maybe"; `false` proves the curves are farther apart than
/// `CONFUSION` and the sampled search would find nothing.
fn curves_may_meet(a: CurveRef<'_>, b: CurveRef<'_>) -> Option<bool> {
    let pad = CONFUSION * 2.0;
    match (a, b) {
        (CurveRef::Spline(one), CurveRef::Spline(two)) => {
            let one_boxes = spline_chunk_boxes(one);
            let two_boxes = spline_chunk_boxes(two);
            if one_boxes.is_empty() || two_boxes.is_empty() {
                return None;
            }
            Some(one_boxes.iter().any(|&first| {
                two_boxes
                    .iter()
                    .any(|&second| boxes_meet(first, second, pad))
            }))
        }
        (CurveRef::Spline(spline), CurveRef::Elementary(curve))
        | (CurveRef::Elementary(curve), CurveRef::Spline(spline)) => {
            let frame_box = elementary_curve_box(curve)?;
            let boxes = spline_chunk_boxes(spline);
            if boxes.is_empty() {
                return None;
            }
            Some(boxes.iter().any(|&boxed| boxes_meet(boxed, frame_box, pad)))
        }
        _ => None,
    }
}

/// A seed projection on `curve` for a query known to be near parameter
/// `hint`: a local Newton walk on a spline, the full search otherwise.
///
/// Only the golden-section tangency refinement asks for this, and it keeps the
/// parameter on the contact's own branch while moving a few steps around it.
/// The closest point is a local minimum of the squared distance, where the
/// derivative `(C(s) - q) . C'(s)` vanishes with a positive second derivative;
/// Newton on that equation converges in a few steps once started on the
/// branch. A spline with thousands of chords would otherwise be searched from
/// end to end on every one of the hundreds of refinements a tangency cluster
/// produces.
fn seed_project_near(curve: CurveRef<'_>, query: Vec3, hint: f64) -> Result<Projection, MathError> {
    let CurveRef::Spline(spline) = curve else {
        return seed_project(curve, query);
    };
    if !query.is_finite() {
        return Err(MathError::NotFinite);
    }
    let (first, last) = spline.domain();
    if !(first.is_finite() && last.is_finite() && last > first) {
        return seed_project(curve, query);
    }
    let mut s = hint.clamp(first, last);
    let mut best = {
        let point = spline.point(s)?;
        Projection {
            parameter: s,
            point,
            distance: point.distance(query),
        }
    };
    for _ in 0..24 {
        let (point, tangent, curvature) = spline.d2(s)?;
        let offset = point - query;
        let slope = offset.dot(tangent);
        let bend = tangent.norm2() + offset.dot(curvature);
        if !(slope.is_finite() && bend.is_finite()) || bend <= 0.0 {
            break;
        }
        let step = -slope / bend;
        if !step.is_finite() {
            break;
        }
        let mut factor = 1.0;
        let mut accepted = false;
        let mut next = s;
        for _ in 0..24 {
            let candidate_s = (s + factor * step).clamp(first, last);
            let candidate_point = spline.point(candidate_s)?;
            let distance = candidate_point.distance(query);
            if distance < best.distance {
                next = candidate_s;
                best = Projection {
                    parameter: candidate_s,
                    point: candidate_point,
                    distance,
                };
                accepted = true;
                break;
            }
            factor *= 0.5;
        }
        if !accepted {
            break;
        }
        let movement = (next - s).abs();
        s = next;
        if movement <= 1e-14 * (1.0 + s.abs()) {
            break;
        }
    }
    Ok(best)
}

/// The closest point on a circle, in closed form, for a seed only.
///
/// Squared distance to a circle point is `(rho - R)^2 + z^2 + 2 R rho
/// (1 - cos(angle - angle_of_query))`, so the closest point lies in the
/// direction of the query's in-plane offset. Points on the circle's axis are
/// all equally far away and a point a hair off the axis makes every direction
/// agree to the last bits of the distance; there the search would return an
/// angle that jitters with round-off, so this picks a stable `u = 0`. Only the
/// distance and the seed parameter are used downstream, so a point that is a
/// few round-off steps off the exact minimiser changes nothing that survives
/// the Newton polish and its on-curve check.
fn circle_seed_project(circle: &Circle, query: Vec3) -> Result<Projection, MathError> {
    if !query.is_finite() {
        return Err(MathError::NotFinite);
    }
    let frame = circle.frame();
    let radius = circle.radius();
    let offset = query - frame.origin();
    let x = offset.dot(frame.x());
    let y = offset.dot(frame.y());
    let radial = (x * x + y * y).sqrt();
    let on_axis = radius == 0.0
        || radial <= 1e-12 * radius.max(1.0)
        || radial <= 1e-15 * offset.norm()
        || radius <= 1e-15 * radial;
    let (sin, cos, parameter) = if !on_axis {
        let mut parameter = y.atan2(x);
        if parameter < 0.0 {
            parameter += TAU;
        }
        (y / radial, x / radial, parameter)
    } else {
        (0.0, 1.0, 0.0)
    };
    let point = frame.point(radius * cos, radius * sin, 0.0);
    Ok(Projection {
        parameter,
        point,
        distance: point.distance(query),
    })
}

/// The plane and quadratic form of an elementary conic, when it is one.
///
/// A zero-focal parabola is its axis line, which the quadratic form does not
/// describe, so it is left out and the generic search handles it.
fn planar_conic(curve: &Curve) -> Option<(Vec3, Vec3, ConicKind)> {
    match curve {
        Curve::Circle(circle) => {
            let frame = circle.frame();
            let radius = circle.radius();
            Some((
                frame.origin(),
                frame.z(),
                ConicKind::Ellipse {
                    a: radius,
                    b: radius,
                },
            ))
        }
        Curve::Ellipse(ellipse) => {
            let frame = ellipse.frame();
            let (a, b) = ellipse.radii();
            Some((frame.origin(), frame.z(), ConicKind::Ellipse { a, b }))
        }
        Curve::Hyperbola(hyperbola) => {
            let frame = hyperbola.frame();
            let (a, b) = hyperbola.radii();
            Some((frame.origin(), frame.z(), ConicKind::Hyperbola { a, b }))
        }
        Curve::Parabola(parabola) => {
            let focal = parabola.focal();
            if focal.is_nan() || focal <= 0.0 {
                return None;
            }
            let frame = parabola.frame();
            Some((frame.origin(), frame.z(), ConicKind::Parabola { focal }))
        }
        Curve::Line(_) => None,
    }
}

/// Two planar conics whose planes meet in a line.
///
/// Every common point lies on the planes' intersection line, so each conic is
/// cut by that exact line and the roots are matched up. This also finds a
/// tangency, which the sampled search can miss because a double root is not a
/// sign change. Coplanar and parallel planes return `None` (the caller falls
/// back to the generic search) and a parallel gap returns no hits.
#[allow(dead_code)]
fn conic_conic_planar(
    one: &Curve,
    two: &Curve,
) -> Result<Option<Vec<CurveCurveHit>>, IntersectError> {
    let (Some((origin_one, normal_one, _)), Some((origin_two, normal_two, _))) =
        (planar_conic(one), planar_conic(two))
    else {
        return Ok(None);
    };
    let across = normal_one.cross(normal_two);
    let parallel = across.norm();
    if parallel <= CONFUSION {
        // The planes are parallel to within the same angle `Vec3::normalized`
        // treats as a zero direction, so they have no usable intersection
        // line to cut the conics with. Two distinct planes are still disjoint
        // when the second conic is bounded and stays farther than the
        // tolerance from the first plane everywhere; anything closer goes to
        // the sampled search, which also recognizes coplanar conics.
        let gap = (origin_two - origin_one).dot(normal_one).abs();
        if gap > CONFUSION {
            if let Some((_, _, ConicKind::Ellipse { a, b })) = planar_conic(two) {
                let reach = a.max(b);
                let tilt = (normal_one - normal_two).norm();
                if gap > CONFUSION + reach * tilt {
                    return Ok(Some(Vec::new()));
                }
            }
        }
        return Ok(None);
    }
    let d1 = normal_one.dot(origin_one);
    let d2 = normal_two.dot(origin_two);
    let span = across.norm2();
    let origin = (normal_two.cross(across) * d1 + across.cross(normal_one) * d2) * (1.0 / span);
    let line = Line::new(origin, across).map_err(IntersectError::Math)?;
    let hits_one = line_conic(&line, one)?;
    let hits_two = line_conic(&line, two)?;
    let mut hits: Vec<CurveCurveHit> = Vec::new();
    for first in &hits_one {
        for second in &hits_two {
            if first.point.distance(second.point) > CONFUSION {
                continue;
            }
            let point = (first.point + second.point) * 0.5;
            if hits
                .iter()
                .any(|known: &CurveCurveHit| known.point.distance(point) <= CONFUSION)
            {
                continue;
            }
            hits.push(CurveCurveHit {
                point,
                t1: first.t2,
                t2: second.t2,
            });
        }
    }
    Ok(Some(hits))
}

/// The points where two curves meet, each within `CONFUSION` of both.
pub fn intersect_curves(
    a: CurveRef<'_>,
    b: CurveRef<'_>,
) -> Result<Vec<CurveCurveHit>, IntersectError> {
    match (a, b) {
        (CurveRef::Elementary(Curve::Line(one)), CurveRef::Elementary(Curve::Line(two))) => {
            return line_line(one, two);
        }
        (CurveRef::Elementary(Curve::Line(line)), CurveRef::Elementary(Curve::Circle(circle))) => {
            return line_circle(line, circle);
        }
        (CurveRef::Elementary(Curve::Circle(circle)), CurveRef::Elementary(Curve::Line(line))) => {
            let mut hits = line_circle(line, circle)?;
            for hit in &mut hits {
                std::mem::swap(&mut hit.t1, &mut hit.t2);
            }
            return Ok(hits);
        }
        (CurveRef::Elementary(Curve::Circle(one)), CurveRef::Elementary(Curve::Circle(two))) => {
            return circle_circle(one, two);
        }
        (CurveRef::Spline(spline), CurveRef::Elementary(Curve::Line(line))) => {
            return curve_line(CurveRef::Spline(spline), line);
        }
        (CurveRef::Elementary(Curve::Line(line)), CurveRef::Spline(spline)) => {
            let mut hits = curve_line(CurveRef::Spline(spline), line)?;
            for hit in &mut hits {
                std::mem::swap(&mut hit.t1, &mut hit.t2);
            }
            return Ok(hits);
        }
        (
            CurveRef::Elementary(Curve::Line(line)),
            CurveRef::Elementary(
                conic @ (Curve::Ellipse(_) | Curve::Hyperbola(_) | Curve::Parabola(_)),
            ),
        ) => {
            return line_conic(line, conic);
        }
        (
            CurveRef::Elementary(
                conic @ (Curve::Ellipse(_) | Curve::Hyperbola(_) | Curve::Parabola(_)),
            ),
            CurveRef::Elementary(Curve::Line(line)),
        ) => {
            let mut hits = line_conic(line, conic)?;
            for hit in &mut hits {
                std::mem::swap(&mut hit.t1, &mut hit.t2);
            }
            return Ok(hits);
        }
        (CurveRef::Elementary(one), CurveRef::Elementary(two))
            if is_conic(one) && is_conic(two) =>
        {
            return conic_conic(one, two);
        }
        _ => {}
    }
    if curves_may_meet(a, b) == Some(false) {
        return Ok(Vec::new());
    }
    let (center_a, radius_a) = curve_extent(a)?;
    let (center_b, radius_b) = curve_extent(b)?;
    let scale = radius_a.max(radius_b).max(1.0);
    let range_a = curve_search_range(a, center_b, scale);
    let range_b = curve_search_range(b, center_a, scale);
    let seeds_a = seeds(range_a, &a.breaks(), CURVE_SEEDS);
    let seeds_b = seeds(range_b, &b.breaks(), CURVE_SEEDS);

    let points_a = seeds_a
        .iter()
        .map(|&t| a.point(t))
        .collect::<Result<Vec<_>, _>>()?;
    let points_b = seeds_b
        .iter()
        .map(|&s| b.point(s))
        .collect::<Result<Vec<_>, _>>()?;
    // A seed can only lead Newton to a crossing inside its own sampling
    // cell; a crossing there is at most half a cell away along the curve,
    // which the neighbouring chords bound with room to spare. When the
    // seed is farther than that from the other curve no polish is needed.
    let seed_bound = |points: &[Vec3], i: usize| -> f64 {
        let mut bound = 0.0_f64;
        if i > 0 {
            bound = bound.max(points[i].distance(points[i - 1]));
        }
        if i + 1 < points.len() {
            bound = bound.max(points[i].distance(points[i + 1]));
        }
        1.5 * bound
    };
    // Every point of a curve is at most one neighbouring chord from the
    // nearest sample point, so a seed farther than that from every sample of
    // the other curve than its own cell bound cannot reach a crossing.
    let sample_cover = |points: &[Vec3]| -> f64 {
        let mut cover = 0.0_f64;
        for pair in points.windows(2) {
            cover = cover.max(pair[0].distance(pair[1]));
        }
        cover
    };
    let cover_a = sample_cover(&points_a);
    let cover_b = sample_cover(&points_b);
    let nearest_sample = |point: Vec3, samples: &[Vec3]| -> f64 {
        samples
            .iter()
            .map(|&sample| point.distance(sample))
            .fold(f64::INFINITY, f64::min)
    };
    let mut already = 0;
    let mut hits = Vec::new();
    for (i, &t) in seeds_a.iter().enumerate() {
        let point = points_a[i];
        if nearest_sample(point, &points_b) - cover_b > seed_bound(&points_a, i) {
            continue;
        }
        let projection = seed_project(b, point)?;
        if projection.distance <= CONFUSION {
            already += 1;
        }
        if projection.distance > CONFUSION && projection.distance > seed_bound(&points_a, i) {
            continue;
        }
        let hit = polish_curves(a, b, range_a, range_b, t, projection.parameter)?;
        if hit.point.distance(a.point(hit.t1)?) <= CONFUSION
            && hit.point.distance(b.point(hit.t2)?) <= CONFUSION
        {
            push_curve_curve(&mut hits, hit);
        }
    }
    // The other direction catches a crossing the first sampling stepped over.
    for (i, &s) in seeds_b.iter().enumerate() {
        let point = points_b[i];
        if nearest_sample(point, &points_a) - cover_a > seed_bound(&points_b, i) {
            continue;
        }
        let projection = seed_project(a, point)?;
        if projection.distance <= CONFUSION {
            already += 1;
        }
        if projection.distance > CONFUSION && projection.distance > seed_bound(&points_b, i) {
            continue;
        }
        let hit = polish_curves(a, b, range_a, range_b, projection.parameter, s)?;
        if hit.point.distance(a.point(hit.t1)?) <= CONFUSION
            && hit.point.distance(b.point(hit.t2)?) <= CONFUSION
        {
            push_curve_curve(&mut hits, hit);
        }
    }
    if already * 10 >= 9 * (seeds_a.len() + seeds_b.len()) {
        return Err(IntersectError::Coincident);
    }
    Ok(hits)
}

/// Newton on `C(t) = S(u, v)`, with a halving line search on the distance.
fn polish_curve_surface(
    curve: CurveRef<'_>,
    surface: SurfaceRef<'_>,
    range_t: (f64, f64),
    box_uv: ((f64, f64), (f64, f64)),
    mut t: f64,
    mut u: f64,
    mut v: f64,
) -> Result<CurveSurfaceHit, IntersectError> {
    let periodic = surface.periodic();
    let mut best = {
        let (point, _) = curve.d1(t)?;
        let (on_surface, _, _) = surface.d1(u, v)?;
        (point.distance(on_surface), t, u, v)
    };
    for _ in 0..MAX_NEWTON {
        let (point, tangent) = curve.d1(t)?;
        let (on_surface, du, dv) = surface.d1(u, v)?;
        let residual = point - on_surface;
        let determinant = tangent.dot(du.cross(dv));
        if determinant.abs() <= 1e-14 * tangent.norm() * du.norm() * dv.norm().max(1e-30) {
            break;
        }
        let neg = -residual;
        let step_t = neg.dot(du.cross(dv)) / determinant;
        // Cramer's rule on `T dt - du du_step - dv dv_step = -residual`; the
        // two minus signs on the surface columns flip the u and v formulas
        // relative to `dt`.
        let step_u = -tangent.dot(neg.cross(dv)) / determinant;
        let step_v = tangent.dot(neg.cross(du)) / determinant;
        if !(step_t.is_finite() && step_u.is_finite() && step_v.is_finite()) {
            break;
        }
        let current = residual.norm2();
        let mut factor = 1.0;
        let mut accepted = false;
        let mut next = (t, u, v);
        for _ in 0..MAX_HALVINGS {
            let nt = clamp(t + factor * step_t, range_t);
            let nu = adjust(u + factor * step_u, box_uv.0, periodic.0);
            let nv = adjust(v + factor * step_v, box_uv.1, periodic.1);
            let (next_point, _) = curve.d1(nt)?;
            let (next_surface, _, _) = surface.d1(nu, nv)?;
            if (next_point - next_surface).norm2() < current {
                next = (nt, nu, nv);
                accepted = true;
                break;
            }
            factor *= 0.5;
        }
        if !accepted {
            break;
        }
        let movement = (next.0 - t).abs() + (next.1 - u).abs() + (next.2 - v).abs();
        (t, u, v) = next;
        let (point, _) = curve.d1(t)?;
        let (on_surface, _, _) = surface.d1(u, v)?;
        let distance = point.distance(on_surface);
        if distance < best.0 {
            best = (distance, t, u, v);
        }
        if movement <= 1e-15 * (1.0 + t.abs() + u.abs() + v.abs()) {
            break;
        }
    }
    let (point, _) = curve.d1(best.1)?;
    let (on_surface, _, _) = surface.d1(best.2, best.3)?;
    Ok(CurveSurfaceHit {
        point: (point + on_surface) * 0.5,
        t: best.1,
        u: best.2,
        v: best.3,
    })
}

/// The points where a curve meets a surface, each within `CONFUSION` of both.
pub fn intersect_curve_surface(
    curve: CurveRef<'_>,
    surface: SurfaceRef<'_>,
) -> Result<Vec<CurveSurfaceHit>, IntersectError> {
    let (curve_center, curve_radius) = curve_extent(curve)?;
    let (surface_center, surface_radius) = surface.extent()?;
    let scale = curve_radius.max(surface_radius).max(1.0);
    let range_t = curve_search_range(curve, surface_center, scale);
    let box_uv = surface_box(surface, curve_center, scale);
    let seeds_t = seeds(range_t, &curve.breaks(), CURVE_SEEDS);

    let mut already = 0;
    let mut hits = Vec::new();
    for &t in &seeds_t {
        let point = curve.point(t)?;
        let projection = surface.project(point)?;
        if projection.distance <= CONFUSION {
            already += 1;
        }
        let hit = polish_curve_surface(
            curve,
            surface,
            range_t,
            box_uv,
            t,
            projection.u,
            projection.v,
        )?;
        if hit.point.distance(curve.point(hit.t)?) <= CONFUSION
            && hit.point.distance(surface.point(hit.u, hit.v)?) <= CONFUSION
        {
            push_curve_surface(&mut hits, hit);
        }
    }
    if already * 10 >= 9 * seeds_t.len() {
        return Err(IntersectError::Coincident);
    }
    Ok(hits)
}

/// Solve a 3x3 linear system by Gaussian elimination with partial pivoting.
pub(crate) fn solve3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let mut pivot = col;
        for row in (col + 1)..3 {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs().partial_cmp(&1e-300) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        if pivot != col {
            a.swap(pivot, col);
            b.swap(pivot, col);
        }
        let diagonal = a[col][col];
        for row in (col + 1)..3 {
            let factor = a[row][col] / diagonal;
            if factor != 0.0 {
                for k in col..3 {
                    a[row][k] -= factor * a[col][k];
                }
                b[row] -= factor * b[col];
            }
        }
    }
    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let mut sum = b[row];
        for k in (row + 1)..3 {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
    }
    if x.iter().all(|value| value.is_finite()) {
        Some(x)
    } else {
        None
    }
}

/// Pull one seed onto the intersection of the two patches, to within
/// `CONFUSION`.
///
/// The four parameters solve `S1(u1, v1) = S2(u2, v2)`, three equations in
/// four unknowns. The step is the minimum-norm Gauss-Newton solution of the
/// linearised system, which moves the pair to the nearest point of the
/// intersection and leaves the along-the-curve direction alone. A halving
/// line search on `|S1 - S2|` keeps every step a real improvement, so the
/// result is deterministic and never relies on the seed being on the curve.
fn polish_surfaces(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    box_a: ((f64, f64), (f64, f64)),
    box_b: ((f64, f64), (f64, f64)),
    start: [f64; 4],
) -> Result<Option<SurfaceSurfaceHit>, MathError> {
    polish_surfaces_within(a, b, box_a, box_b, start, CONFUSION)
}

/// The same pull, accepted only when the two surface points agree to
/// `target`.
///
/// The tracer needs a much tighter target than the sampling contract does:
/// every point it later marches must sit on both surfaces to `TRACE_TOLERANCE`
/// so that the written spline is a curve of the solid and not a near miss.
/// The Gauss-Newton step is quadratically convergent away from a tangency, so
/// the tighter target costs a step or two, not a different algorithm.
pub(crate) fn polish_surfaces_within(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
    box_a: ((f64, f64), (f64, f64)),
    box_b: ((f64, f64), (f64, f64)),
    start: [f64; 4],
    target: f64,
) -> Result<Option<SurfaceSurfaceHit>, MathError> {
    let [mut u1, mut v1, mut u2, mut v2] = start;
    let mut best = (f64::INFINITY, u1, v1, u2, v2);
    let periodic_a = a.periodic();
    let periodic_b = b.periodic();
    for _ in 0..MAX_SURFACE_NEWTON {
        let (p1, du1, dv1) = a.d1(u1, v1)?;
        let (p2, du2, dv2) = b.d1(u2, v2)?;
        let residual = p1 - p2;
        let distance = residual.norm();
        if distance < best.0 {
            best = (distance, u1, v1, u2, v2);
        }
        if distance <= 1e-15 * (1.0 + p1.norm()) {
            break;
        }
        let columns = [du1, dv1, -du2, -dv2];
        // `J J^T`, summed over all four parameter columns.
        let mut gram = [[0.0_f64; 3]; 3];
        for column in &columns {
            let parts = [column.x, column.y, column.z];
            for row in 0..3 {
                for col in 0..3 {
                    gram[row][col] += parts[row] * parts[col];
                }
            }
        }
        let Some(multipliers) = solve3(gram, [residual.x, residual.y, residual.z]) else {
            break;
        };
        let mut step = [0.0_f64; 4];
        for (index, column) in columns.iter().enumerate() {
            step[index] = -column.dot(Vec3::new(multipliers[0], multipliers[1], multipliers[2]));
        }
        if step.iter().any(|value| !value.is_finite()) {
            break;
        }
        let mut factor = 1.0;
        let mut accepted = false;
        let mut next = (u1, v1, u2, v2);
        for _ in 0..MAX_HALVINGS {
            let candidate = (
                adjust(u1 + factor * step[0], box_a.0, periodic_a.0),
                adjust(v1 + factor * step[1], box_a.1, periodic_a.1),
                adjust(u2 + factor * step[2], box_b.0, periodic_b.0),
                adjust(v2 + factor * step[3], box_b.1, periodic_b.1),
            );
            let q1 = a.d1_point(candidate.0, candidate.1)?;
            let q2 = b.d1_point(candidate.2, candidate.3)?;
            if (q1 - q2).norm() < distance {
                next = candidate;
                accepted = true;
                break;
            }
            factor *= 0.5;
        }
        if !accepted {
            break;
        }
        let movement =
            (next.0 - u1).abs() + (next.1 - v1).abs() + (next.2 - u2).abs() + (next.3 - v2).abs();
        (u1, v1, u2, v2) = next;
        if movement <= 1e-15 * (1.0 + u1.abs() + v1.abs() + u2.abs() + v2.abs()) {
            break;
        }
    }
    let (_, u1, v1, u2, v2) = best;
    if best.0 > target {
        return Ok(None);
    }
    let p1 = a.d1_point(u1, v1)?;
    let p2 = b.d1_point(u2, v2)?;
    Ok(Some(SurfaceSurfaceHit {
        point: (p1 + p2) * 0.5,
        u1,
        v1,
        u2,
        v2,
    }))
}

/// Sampled points where two surfaces meet, each within `CONFUSION` of both.
///
/// The grid is seeded on both surfaces, every seed is pulled onto the
/// intersection by a Gauss-Newton step on the four parameters, and only pairs
/// that meet within `CONFUSION` are kept. The result is a set of points, not
/// an ordered curve: that is what the phase-5 contract asks for.
pub fn sample_surface_surface(
    a: SurfaceRef<'_>,
    b: SurfaceRef<'_>,
) -> Result<Vec<SurfaceSurfaceHit>, IntersectError> {
    let (center_a, radius_a) = a.extent()?;
    let (center_b, radius_b) = b.extent()?;
    let scale = radius_a.max(radius_b).max(1.0);
    let box_a = surface_box(a, center_b, scale);
    let box_b = surface_box(b, center_a, scale);

    let mut hits = Vec::new();
    let mut tried = 0_usize;
    let mut checked = 0_usize;
    let mut already = 0_usize;
    for (first, surface, other, box_uv) in [(true, a, b, box_a), (false, b, a, box_b)] {
        let us = seeds(box_uv.0, &surface.breaks_u(), SURFACE_SEEDS);
        let vs = seeds(box_uv.1, &surface.breaks_v(), SURFACE_SEEDS);
        for &u in &us {
            for &v in &vs {
                let point = surface.point(u, v)?;
                tried += 1;
                let Ok(on_other) = other.project(point) else {
                    continue;
                };
                // The coincidence test only needs a thinned sample.
                if tried % 8 == 0 {
                    checked += 1;
                    if on_other.distance <= CONFUSION {
                        already += 1;
                    }
                }
                let (u1, v1, u2, v2) = if first {
                    (u, v, on_other.u, on_other.v)
                } else {
                    (on_other.u, on_other.v, u, v)
                };
                if let Some(hit) = polish_surfaces(a, b, box_a, box_b, [u1, v1, u2, v2])? {
                    push_surface_surface(&mut hits, hit);
                }
            }
        }
    }
    if checked > 0 && already * 10 >= 9 * checked {
        return Err(IntersectError::Coincident);
    }
    Ok(hits)
}

#[allow(clippy::unwrap_used, clippy::panic)]
#[cfg(test)]
mod seed_tests {
    use super::*;
    use crate::elementary::{Frame, Hyperbola};

    fn unit_circle() -> Circle {
        Circle::new(Frame::IDENTITY, 2.0).unwrap()
    }

    fn angular_gap(a: f64, b: f64) -> f64 {
        let gap = (a - b).rem_euclid(TAU);
        gap.min(TAU - gap)
    }

    #[test]
    fn a_circle_seed_matches_the_generic_projection_off_the_axis() {
        let circle = unit_circle();
        for query in [
            Vec3::new(3.0, -4.0, 5.0),
            Vec3::new(-0.5, 7.0, -2.0),
            Vec3::new(2.0, 0.0, 0.0),
        ] {
            let seed = circle_seed_project(&circle, query).unwrap();
            let exact = circle.project_point(query).unwrap();
            assert!(angular_gap(seed.parameter, exact.parameter) <= 1e-9);
            assert!((seed.distance - exact.distance).abs() <= 1e-12 * (1.0 + exact.distance));
        }
    }

    #[test]
    fn a_seed_on_the_circle_axis_is_the_stable_zero_angle() {
        let circle = unit_circle();
        let seed = circle_seed_project(&circle, Vec3::new(0.0, 0.0, 7.0)).unwrap();
        let exact = circle.project_point(Vec3::new(0.0, 0.0, 7.0)).unwrap();
        assert_eq!(seed.parameter, 0.0);
        assert!((seed.distance - exact.distance).abs() <= 1e-12);
        assert!(seed.point.is_finite());
    }

    #[test]
    fn a_seed_near_the_axis_keeps_the_distance_and_a_finite_point() {
        let circle = unit_circle();
        let query = Vec3::new(1e-14, 0.0, 50.0);
        let seed = circle_seed_project(&circle, query).unwrap();
        let exact = circle.project_point(query).unwrap();
        assert!(seed.point.is_finite());
        assert!((seed.distance - exact.distance).abs() <= 1e-9 * (1.0 + exact.distance));
    }

    #[test]
    fn a_zero_radius_seed_is_the_centre() {
        let circle = Circle::new(Frame::IDENTITY, 0.0).unwrap();
        let seed = circle_seed_project(&circle, Vec3::new(3.0, 4.0, 0.0)).unwrap();
        assert!(seed.point.distance(Vec3::ZERO) <= 1e-15);
        assert!((seed.distance - 5.0).abs() <= 1e-12);
    }

    #[test]
    fn a_circle_and_a_hyperbola_meet_where_the_quadratic_says() {
        // x = 2 cosh u, y = sinh u meets x^2 + y^2 = 9 at sinh^2 u = 1.
        let circle = Curve::Circle(Circle::new(Frame::IDENTITY, 3.0).unwrap());
        let hyperbola = Curve::Hyperbola(Hyperbola::new(Frame::IDENTITY, 2.0, 1.0).unwrap());
        let hits = intersect_curves(
            CurveRef::Elementary(&circle),
            CurveRef::Elementary(&hyperbola),
        )
        .unwrap();
        assert_eq!(hits.len(), 2);
        let root = 8.0_f64.sqrt();
        for (have, want) in [
            (&hits[0], Vec3::new(root, 1.0, 0.0)),
            (&hits[1], Vec3::new(root, -1.0, 0.0)),
        ] {
            assert!(
                have.point.distance(want) <= 1e-9,
                "{} vs {want}",
                have.point
            );
        }
    }

    #[test]
    fn coplanar_shifted_hyperbolas_do_not_overflow_the_search() {
        // Two hyperbolas in the same plane shifted along the transverse axis:
        // they never meet, and the sampled fallback must stay finite.
        let one = Curve::Hyperbola(Hyperbola::new(Frame::IDENTITY, 2.0, 1.0).unwrap());
        let frame = Frame::new(Vec3::new(1.5, 0.0, 0.0), Vec3::Z).unwrap();
        let two = Curve::Hyperbola(Hyperbola::new(frame, 2.0, 1.0).unwrap());
        let hits =
            intersect_curves(CurveRef::Elementary(&one), CurveRef::Elementary(&two)).unwrap();
        assert!(hits.is_empty());
        let range =
            curve_search_range(CurveRef::Elementary(&one), Vec3::new(4.0, 0.0, 0.0), 1000.0);
        assert!(range.0.is_finite() && range.1.is_finite());
        assert!(one.point(range.0).unwrap().is_finite());
        assert!(one.point(range.1).unwrap().is_finite());
    }
}
