//! The closest point on a parametric curve or surface: projection and
//! distance.
//!
//! OCCT does this with `Extrema_ExtPC` and `Extrema_ExtPS` (subdivision with
//! interval tests). This port uses the same first-order conditions without
//! interval arithmetic. For curves, an interior closest point has
//! `(C(t) - Q) . C'(t) = 0`, and the sign of that dot product changes from
//! negative to positive there. For surfaces, both partial derivatives of the
//! squared distance vanish, and a two-variable Newton step solves that system.
//! The domain ends, knots and a grid of samples are candidates too. The result
//! is deterministic and does not depend on the order of the search.
//!
//! Limitation, stated plainly: a minimum that touches zero without changing
//! sign (a flat, fourfold minimum) can be missed if it falls between the
//! samples. Sampling is 24 cells per smooth piece for curves and 12 per piece
//! for surfaces, so for the kinds of curves and patches a B-rep carries this
//! does not happen; a later phase that needs a guarantee can replace the
//! sampling with interval bounds.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use crate::bspline::{BSplineCurve, BSplineSurface, SurfaceDerivatives};
use crate::error::MathError;
use crate::vec::Vec3;

/// How many cells one smooth piece of a curve is split into when looking for
/// extrema.
const CELLS_PER_SPAN: usize = 24;

/// How many cells one smooth piece of a surface is split into in each
/// direction when looking for extrema.
const SURFACE_CELLS_PER_SPAN: usize = 12;

/// How many bisections are allowed; enough to shrink any span to round-off.
const MAX_BISECTIONS: usize = 80;

/// How many Newton steps one surface projection may take.
const MAX_NEWTON_STEPS: usize = 60;

/// How many halvings a Newton step may use before it is abandoned.
const MAX_STEP_HALVINGS: usize = 40;

/// A Newton step shorter than this fraction of the patch counts as standing
/// still. All the steps a search may take, added up, stay far below one cell.
const STOPPED: f64 = 1e-9;

/// The closest point on a curve to a query point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    /// Parameter of the closest point.
    pub parameter: f64,
    /// The closest point itself, `C(parameter)`.
    pub point: Vec3,
    /// Distance from the query point to `point`.
    pub distance: f64,
}

/// The closest point on a surface to a query point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceProjection {
    /// First parameter of the closest point.
    pub u: f64,
    /// Second parameter of the closest point.
    pub v: f64,
    /// The closest point itself, `S(u, v)`.
    pub point: Vec3,
    /// Distance from the query point to `point`.
    pub distance: f64,
}

/// A curve that the projection search can walk: a parameter range, a point and
/// a first derivative.
///
/// `breaks` names parameters inside the range where the curve is not smooth
/// (B-spline knots); the search never brackets across one, because the
/// first-order condition can jump there. `projection_range` may narrow or widen
/// the domain for the search: an unbounded conic only has to be searched as far
/// as it can possibly beat the best distance found so far.
pub trait ParametricCurve {
    /// The parameter range `[first, last]`.
    fn domain(&self) -> (f64, f64);

    /// Point at `t`.
    fn point(&self, t: f64) -> Result<Vec3, MathError>;

    /// Point and first derivative at `t`.
    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError>;

    /// Parameters inside the domain where the curve is not smooth.
    fn breaks(&self) -> Vec<f64> {
        Vec::new()
    }

    /// A distance that no point of the smooth piece `[lo, hi]` can be closer
    /// to `query` than, or 0 when the curve has no cheap bound.
    ///
    /// The search skips a piece whose bound is above the best distance it
    /// already has. Every candidate there would have lost the comparison, so
    /// the answer is the same number with or without the bound.
    fn distance_bound(&self, _lo: f64, _hi: f64, _query: Vec3) -> f64 {
        0.0
    }

    /// The samples of the smooth piece number `index`, when they were kept
    /// from an earlier search.
    fn piece_samples(&self, _index: usize) -> Option<&PieceSamples> {
        None
    }

    /// The finite range the search must cover for this query.
    fn projection_range(&self, _query: Vec3) -> (f64, f64) {
        self.domain()
    }
}

impl ParametricCurve for BSplineCurve {
    fn domain(&self) -> (f64, f64) {
        BSplineCurve::domain(self)
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        BSplineCurve::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        BSplineCurve::d1(self, t)
    }

    fn distance_bound(&self, lo: f64, hi: f64, query: Vec3) -> f64 {
        BSplineCurve::distance_bound(self, lo, hi, query)
    }

    fn breaks(&self) -> Vec<f64> {
        let (first, last) = self.domain();
        let mut breaks = Vec::new();
        for &knot in self.expanded_knots() {
            if knot > first
                && knot < last
                && breaks.last().is_none_or(|&previous: &f64| knot > previous)
            {
                breaks.push(knot);
            }
        }
        breaks
    }
}

impl BSplineCurve {
    /// The closest point on this curve to `query`.
    ///
    /// The parameter is clamped to the curve's domain: the closest point of the
    /// unbounded curve may lie beyond the trimmed range, and a caller asking
    /// about this curve wants the piece that exists.
    pub fn project_point(&self, query: Vec3) -> Result<Projection, MathError> {
        project_point(self, query)
    }
}

/// The closest point on `curve` to `query`.
pub fn project_point(curve: &dyn ParametricCurve, query: Vec3) -> Result<Projection, MathError> {
    project_point_within(curve, query, f64::INFINITY)
}

/// [`project_point`] for a caller that only uses an answer closer than
/// `limit`. When the closest point is nearer than that the result is exactly
/// the one of `project_point`; otherwise it is some point not nearer than
/// `limit`.
fn project_point_within(
    curve: &dyn ParametricCurve,
    query: Vec3,
    limit: f64,
) -> Result<Projection, MathError> {
    if !query.is_finite() {
        return Err(MathError::NotFinite);
    }
    let (first, last) = curve.projection_range(query);
    if !(first.is_finite() && last.is_finite() && last > first) {
        return Err(MathError::EmptyDomain);
    }
    let mut best = candidate(curve, first, query)?;
    keep_candidate(curve, last, query, &mut best)?;

    for (index, window) in piece_ends(first, last, &curve.breaks())
        .windows(2)
        .enumerate()
    {
        let (lo, hi) = (window[0], window[1]);
        if curve.distance_bound(lo, hi, query) > best.distance.min(limit) {
            continue;
        }
        let made;
        let samples = match curve.piece_samples(index) {
            Some(samples) if samples.lo == lo && samples.hi == hi => samples,
            _ => {
                made = PieceSamples::new(curve, lo, hi)?;
                &made
            }
        };
        let [low, cells @ .., end] = samples.values.as_slice() else {
            continue;
        };
        // A minimum can sit exactly on a break; the span search below only
        // looks inside the span, so the break itself is a candidate.
        keep_sample(curve, low, query, &mut best)?;
        // Sample cell midpoints. A break is a one-sided boundary: at a knot
        // the derivative may come from the right only, which would hide a
        // minimum just left of the knot. Midpoints stay inside the span.
        let mut previous_t = lo;
        let mut previous_value = stationary_at(low, query);
        for (cell, sample) in cells.iter().enumerate() {
            let t = sample.t;
            let value = stationary_at(sample, query);
            if value == 0.0 {
                keep_sample(curve, sample, query, &mut best)?;
            } else if (value < 0.0) != (previous_value < 0.0)
                && !samples.farther(
                    &samples.values[cell],
                    sample,
                    query,
                    best.distance.min(limit),
                )
            {
                let root = bisect(curve, previous_t, t, previous_value, query)?;
                keep_candidate(curve, root, query, &mut best)?;
            }
            // The samples themselves are cheap candidates; they help a nearly
            // flat minimum that the sign test alone cannot see.
            if is_candidate_cell(cell) {
                keep_sample(curve, sample, query, &mut best)?;
            }
            previous_t = t;
            previous_value = value;
        }
        // The left limit at `hi`, a hair inside the span. A minimum this close
        // to the break is also covered by the break candidate.
        if (stationary_at(end, query) < 0.0) != (previous_value < 0.0)
            && !samples.farther(
                &samples.values[CELLS_PER_SPAN],
                end,
                query,
                best.distance.min(limit),
            )
        {
            let root = bisect(curve, previous_t, end.t, previous_value, query)?;
            keep_candidate(curve, root, query, &mut best)?;
        }
    }
    Ok(best)
}

/// The ends of the smooth pieces of `[first, last]`.
fn piece_ends(first: f64, last: f64, breaks: &[f64]) -> Vec<f64> {
    let mut ends = vec![first];
    for &knot in breaks {
        if knot > first && knot < last && ends.last().is_some_and(|&previous| knot > previous) {
            ends.push(knot);
        }
    }
    ends.push(last);
    ends
}

/// The middle of cell number `cell` of the piece `[lo, hi]`.
fn cell_parameter(lo: f64, hi: f64, cell: usize) -> f64 {
    lo + (hi - lo) * (cell as f64 + 0.5) / CELLS_PER_SPAN as f64
}

/// Whether the sample of this cell is itself offered as the closest point.
fn is_candidate_cell(cell: usize) -> bool {
    cell % 4 == 0 || cell + 1 == CELLS_PER_SPAN
}

/// The left limit at the end of the piece `[lo, hi]`.
fn piece_end(lo: f64, hi: f64) -> f64 {
    hi - (hi - lo) * 1e-12
}

/// [`stationary_value`] at a sampled parameter.
fn stationary_at(sample: &CurveSample, query: Vec3) -> f64 {
    let (point, tangent) = sample.d1;
    (point - query).dot(tangent)
}

/// [`keep_candidate`] at a sampled parameter.
fn keep_sample(
    curve: &dyn ParametricCurve,
    sample: &CurveSample,
    query: Vec3,
    best: &mut Projection,
) -> Result<(), MathError> {
    let Some(point) = sample.point else {
        return keep_candidate(curve, sample.t, query, best);
    };
    let distance = point.distance(query);
    if distance < best.distance {
        *best = Projection {
            parameter: sample.t,
            point,
            distance,
        };
    }
    Ok(())
}

/// `(C(t) - Q) . C'(t)`, zero at every interior extremum of distance.
fn stationary_value(curve: &dyn ParametricCurve, t: f64, query: Vec3) -> Result<f64, MathError> {
    let (point, tangent) = curve.d1(t)?;
    Ok((point - query).dot(tangent))
}

/// Bisect a bracket whose end values have opposite signs.
fn bisect(
    curve: &dyn ParametricCurve,
    mut lo: f64,
    mut hi: f64,
    mut value_at_lo: f64,
    query: Vec3,
) -> Result<f64, MathError> {
    for _ in 0..MAX_BISECTIONS {
        let mid = 0.5 * (lo + hi);
        let value = stationary_value(curve, mid, query)?;
        if value == 0.0 || hi - lo <= 1e-15 * (1.0 + mid.abs()) {
            return Ok(mid);
        }
        if (value < 0.0) == (value_at_lo < 0.0) {
            lo = mid;
            value_at_lo = value;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// The point at `t` together with its distance to the query.
fn candidate(curve: &dyn ParametricCurve, t: f64, query: Vec3) -> Result<Projection, MathError> {
    let point = curve.point(t)?;
    Ok(Projection {
        parameter: t,
        point,
        distance: point.distance(query),
    })
}

/// Replace `best` when the point at `t` is closer.
fn keep_candidate(
    curve: &dyn ParametricCurve,
    t: f64,
    query: Vec3,
    best: &mut Projection,
) -> Result<(), MathError> {
    let candidate = candidate(curve, t, query)?;
    if candidate.distance < best.distance {
        *best = candidate;
    }
    Ok(())
}

/// A surface that the projection search can walk: a rectangular parameter
/// range, a point and its first and second derivatives.
///
/// `breaks_u` and `breaks_v` name parameters inside the range where the patch
/// is not smooth (B-spline knots); the sample grid never steps across one.
pub trait ParametricSurface {
    /// The parameter range in u.
    fn domain_u(&self) -> (f64, f64);

    /// The parameter range in v.
    fn domain_v(&self) -> (f64, f64);

    /// Point and derivatives at `(u, v)`.
    fn derivatives(&self, u: f64, v: f64) -> Result<SurfaceDerivatives, MathError>;

    /// Point at `(u, v)`.
    fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        Ok(self.derivatives(u, v)?.point)
    }

    /// Point and first derivatives at `(u, v)`.
    fn first_derivatives(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        let derivatives = self.derivatives(u, v)?;
        Ok((derivatives.point, derivatives.du, derivatives.dv))
    }

    /// Parameters inside the domain where the patch is not smooth in u.
    fn breaks_u(&self) -> Vec<f64> {
        Vec::new()
    }

    /// Parameters inside the domain where the patch is not smooth in v.
    fn breaks_v(&self) -> Vec<f64> {
        Vec::new()
    }

    /// A distance that no point of `S(u, v)` for `u` and `v` in these ranges
    /// can be closer to `query` than, or 0 when the surface has no cheap
    /// bound. Each range lies inside one smooth piece or is a single value.
    fn distance_bound(&self, _u: (f64, f64), _v: (f64, f64), _query: Vec3) -> f64 {
        0.0
    }

    /// The samples of this surface that do not depend on the query, when it
    /// keeps them between projections; see [`SurfaceSamples`].
    fn samples(&self) -> Option<&SurfaceSamples> {
        None
    }
}

impl ParametricSurface for BSplineSurface {
    fn domain_u(&self) -> (f64, f64) {
        BSplineSurface::domain_u(self)
    }

    fn domain_v(&self) -> (f64, f64) {
        BSplineSurface::domain_v(self)
    }

    fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        BSplineSurface::point(self, u, v)
    }

    fn derivatives(&self, u: f64, v: f64) -> Result<SurfaceDerivatives, MathError> {
        BSplineSurface::derivatives(self, u, v)
    }

    fn first_derivatives(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        BSplineSurface::first_derivatives(self, u, v)
    }

    fn distance_bound(&self, u: (f64, f64), v: (f64, f64), query: Vec3) -> f64 {
        BSplineSurface::distance_bound(self, u, v, query)
    }

    fn breaks_u(&self) -> Vec<f64> {
        let (first, last) = self.domain_u();
        let mut breaks = Vec::new();
        for &knot in self.expanded_knots_u() {
            if knot > first
                && knot < last
                && breaks.last().is_none_or(|&previous: &f64| knot > previous)
            {
                breaks.push(knot);
            }
        }
        breaks
    }

    fn breaks_v(&self) -> Vec<f64> {
        let (first, last) = self.domain_v();
        let mut breaks = Vec::new();
        for &knot in self.expanded_knots_v() {
            if knot > first
                && knot < last
                && breaks.last().is_none_or(|&previous: &f64| knot > previous)
            {
                breaks.push(knot);
            }
        }
        breaks
    }

    fn samples(&self) -> Option<&SurfaceSamples> {
        self.samples
            .0
            .get_or_init(|| SurfaceSamples::new(self).ok())
            .as_ref()
    }
}

/// Everything a projection evaluates that does not depend on the query point.
///
/// A mesher or a mass integral projects thousands of points onto one patch,
/// and each search looked at the same grid and the same samples along the four
/// edges. They are evaluated once, by the very calls the search would make, so
/// a search that reads them computes the same digits.
#[derive(Debug)]
pub struct SurfaceSamples {
    us: Vec<f64>,
    vs: Vec<f64>,
    /// `grid[i][j]` is `S(us[i], vs[j])`.
    grid: Vec<Vec<Vec3>>,
    /// The smooth pieces of the edges `v = first`, `v = last`, `u = first`
    /// and `u = last`, in that order.
    edges: [Vec<PieceSamples>; 4],
}

/// The samples of one smooth piece of a curve, in search order: its low end,
/// the cell midpoints, and the left limit at its high end.
#[derive(Debug, Clone)]
pub struct PieceSamples {
    lo: f64,
    hi: f64,
    values: Vec<CurveSample>,
    /// The curve moves at most this far per unit of its parameter.
    speed: f64,
}

/// One parameter of a curve with what the search asks there. The point comes
/// from `point` and the one of the stationarity test from `d1`: the two may
/// round differently, and the search has always used each in its own place.
/// Most samples are never a candidate, so their `point` is left out.
#[derive(Debug, Clone, Copy)]
struct CurveSample {
    t: f64,
    point: Option<Vec3>,
    d1: (Vec3, Vec3),
}

impl CurveSample {
    fn new(curve: &dyn ParametricCurve, t: f64, candidate: bool) -> Result<Self, MathError> {
        Ok(Self {
            t,
            point: candidate.then(|| curve.point(t)).transpose()?,
            d1: curve.d1(t)?,
        })
    }
}

impl PieceSamples {
    fn new(curve: &dyn ParametricCurve, lo: f64, hi: f64) -> Result<Self, MathError> {
        let mut values = Vec::with_capacity(CELLS_PER_SPAN + 2);
        values.push(CurveSample::new(curve, lo, true)?);
        for cell in 0..CELLS_PER_SPAN {
            let t = cell_parameter(lo, hi, cell);
            values.push(CurveSample::new(curve, t, is_candidate_cell(cell))?);
        }
        values.push(CurveSample::new(curve, piece_end(lo, hi), false)?);
        Ok(Self {
            lo,
            hi,
            values,
            speed: f64::INFINITY,
        })
    }
}

impl PieceSamples {
    /// Whether every point between two neighbouring samples is farther from
    /// `query` than `limit`. A curve that comes within `d` of the query
    /// between them is at least `d0 - d` plus `d1 - d` long there.
    fn farther(&self, one: &CurveSample, two: &CurveSample, query: Vec3, limit: f64) -> bool {
        let (from, to) = (one.d1.0.distance(query), two.d1.0.distance(query));
        let length = self.speed * (two.t - one.t);
        let rounding = 1e-11 * (1.0 + from + to + query.norm());
        0.5 * (from + to - length) - rounding > limit
    }
}

impl SurfaceSamples {
    fn new(surface: &BSplineSurface) -> Result<Self, MathError> {
        let (u_first, u_last) = surface.domain_u();
        let (v_first, v_last) = surface.domain_v();
        let us = axis_breaks(u_first, u_last, &surface.breaks_u());
        let vs = axis_breaks(v_first, v_last, &surface.breaks_v());
        let grid = surface.grid_points(&us, &vs)?;
        let edge = |fixed: f64, along_u: bool| -> Result<Vec<PieceSamples>, MathError> {
            let edge = SurfaceEdge {
                surface,
                fixed,
                along_u,
                samples: None,
            };
            let (first, last) = edge.domain();
            piece_ends(first, last, &edge.breaks())
                .windows(2)
                .map(|piece| {
                    let mut samples = PieceSamples::new(&edge, piece[0], piece[1])?;
                    samples.speed = surface.edge_speed(along_u, fixed, (piece[0], piece[1]));
                    Ok(samples)
                })
                .collect()
        };
        let edges = [
            edge(v_first, true)?,
            edge(v_last, true)?,
            edge(u_first, false)?,
            edge(u_last, false)?,
        ];
        Ok(Self {
            us,
            vs,
            grid,
            edges,
        })
    }
}

/// A surface's own [`SurfaceSamples`], empty until the first projection.
///
/// A surface never changes after it is built, so its clones share one table.
/// Equality ignores it: it says nothing the poles and knots do not.
#[derive(Debug, Clone, Default)]
pub(crate) struct SampleCache(std::sync::Arc<std::sync::OnceLock<Option<SurfaceSamples>>>);

impl PartialEq for SampleCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl BSplineSurface {
    /// The closest point on this patch to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        if self.degrees() == (1, 1) && !self.is_rational() {
            if let Some(projection) = project_point_ruled_bilinear(self, query)? {
                return Ok(projection);
            }
        }
        project_point_on_surface(self, query)
    }
}

/// The closest point on a degree-(1, 1) B-spline surface whose every pole
/// rectangle is a parallelogram (a ruled strip between two polylines, a planar
/// patch, or any piecewise-linear surface with parallel sides).
///
/// On such a piece the surface is `S(fu, fv) = A + fu U + fv V` with
/// `(fu, fv)` in the unit square, so the squared distance to the query is a
/// convex quadratic in `(fu, fv)`. The minimum over the square is found in
/// closed form: the unconstrained stationary point when it lies inside, and
/// the four edge minima and four corners otherwise. Taking the nearest piece
/// is then the exact global projection, without the generic grid search whose
/// cost grows with the number of spans.
///
/// Returns `None` when some piece is a genuine bilinear patch (non-parallel
/// sides); the caller then runs the general projection.
fn project_point_ruled_bilinear(
    surface: &BSplineSurface,
    query: Vec3,
) -> Result<Option<SurfaceProjection>, MathError> {
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let expanded_u = surface.expanded_knots_u();
    let expanded_v = surface.expanded_knots_v();
    let poles = surface.poles();
    let (rows, columns) = surface.pole_counts();
    if rows < 2 || columns < 2 || expanded_u.len() < rows + 1 || expanded_v.len() < columns + 1 {
        return Ok(None);
    }
    let scale = poles
        .iter()
        .flat_map(|row| row.iter())
        .fold(1.0_f64, |largest, pole| {
            largest
                .max(pole.x.abs())
                .max(pole.y.abs())
                .max(pole.z.abs())
        });
    let flat_limit = 1e-12 * scale;
    for i in 0..rows - 1 {
        for j in 0..columns - 1 {
            let a = poles[i][j];
            let b = poles[i + 1][j];
            let c = poles[i][j + 1];
            let d = poles[i + 1][j + 1];
            let w = d - b - c + a;
            if w.norm() > flat_limit {
                return Ok(None);
            }
        }
    }
    // The surface is a polyline swept by constant vectors, so every span is
    // a planar parallelogram and the closest point on it is in closed form.
    // A point that lies on the surface (the common case: a boundary point or
    // a mesh vertex being projected back to its parameters) ends the search
    // as soon as its span is reached, since no distance can beat zero. The
    // bounding box of a span is the box of its four corners, so a first pass
    // visits only the span whose box holds the query and returns at once when
    // the query lies on it; only a query off the surface pays for the full
    // span scan.
    let instant = 1e-11 * scale;
    let instant2 = instant * instant;
    let mut best: Option<SurfaceProjection> = None;
    let mut best_distance2 = f64::INFINITY;
    let evaluate_span = |i: usize,
                         j: usize,
                         best: &mut Option<SurfaceProjection>,
                         best_distance2: &mut f64|
     -> bool {
        let u_lo = expanded_u[i + 1];
        let u_hi = expanded_u[i + 2];
        let v_lo = expanded_v[j + 1];
        let v_hi = expanded_v[j + 2];
        let u_width = u_hi - u_lo;
        let v_width = v_hi - v_lo;
        let a = poles[i][j];
        let u_vec = poles[i + 1][j] - a;
        let v_vec = poles[i][j + 1] - a;
        let r = a - query;
        let g11 = u_vec.dot(u_vec);
        let g12 = u_vec.dot(v_vec);
        let g22 = v_vec.dot(v_vec);
        let r1 = u_vec.dot(r);
        let r2 = v_vec.dot(r);
        let mut candidates = [(0.0_f64, 0.0_f64); 12];
        let mut count = 0usize;
        let mut push = |fu: f64, fv: f64| {
            if count < candidates.len() {
                candidates[count] = (fu, fv);
                count += 1;
            }
        };
        if g11 <= 0.0 || g22 <= 0.0 {
            // A collapsed span (a repeated pole): check its corners only.
            push(0.0, 0.0);
            push(1.0, 0.0);
            push(0.0, 1.0);
            push(1.0, 1.0);
        } else {
            let det = g11 * g22 - g12 * g12;
            if det > 1e-14 * (g11 * g22).max(1.0) {
                let fu = (-g22 * r1 + g12 * r2) / det;
                let fv = (g12 * r1 - g11 * r2) / det;
                if (0.0..=1.0).contains(&fu) && (0.0..=1.0).contains(&fv) {
                    push(fu, fv);
                }
            }
            push(0.0, 0.0);
            push(1.0, 0.0);
            push(0.0, 1.0);
            push(1.0, 1.0);
            let fv0 = (-(v_vec.dot(r))) / g22;
            let fv1 = (-(v_vec.dot(r + u_vec))) / g22;
            push(0.0, fv0.clamp(0.0, 1.0));
            push(1.0, fv1.clamp(0.0, 1.0));
            let fu0 = (-(u_vec.dot(r))) / g11;
            let fu1 = (-(u_vec.dot(r + v_vec))) / g11;
            push(fu0.clamp(0.0, 1.0), 0.0);
            push(fu1.clamp(0.0, 1.0), 1.0);
        }
        for &(fu, fv) in &candidates[..count] {
            let u = (u_lo + u_width * fu).clamp(u0, u1);
            let v = (v_lo + v_width * fv).clamp(v0, v1);
            let point = a + u_vec * fu + v_vec * fv;
            let distance2 = (point - query).norm2();
            if distance2 < *best_distance2 {
                *best_distance2 = distance2;
                *best = Some(SurfaceProjection {
                    u,
                    v,
                    point,
                    distance: distance2.sqrt(),
                });
            }
            if distance2 <= instant2 {
                return true;
            }
        }
        false
    };
    // Pass 1: spans whose corner box holds the query, in order; stop at the
    // first with the query on it.
    for i in 0..rows - 1 {
        let u_lo = expanded_u[i + 1];
        let u_hi = expanded_u[i + 2];
        if u_hi.partial_cmp(&u_lo) != Some(std::cmp::Ordering::Greater) {
            continue;
        }
        let mut lo = poles[i][0];
        let mut hi = poles[i][0];
        for (row, j) in [(i, 0..columns), (i + 1, 0..columns)] {
            for column in j {
                let pole = poles[row][column];
                lo.x = lo.x.min(pole.x);
                lo.y = lo.y.min(pole.y);
                lo.z = lo.z.min(pole.z);
                hi.x = hi.x.max(pole.x);
                hi.y = hi.y.max(pole.y);
                hi.z = hi.z.max(pole.z);
            }
        }
        if query.x < lo.x - instant
            || query.x > hi.x + instant
            || query.y < lo.y - instant
            || query.y > hi.y + instant
            || query.z < lo.z - instant
            || query.z > hi.z + instant
        {
            continue;
        }
        for j in 0..columns - 1 {
            if expanded_v[j + 2].partial_cmp(&expanded_v[j + 1])
                != Some(std::cmp::Ordering::Greater)
            {
                continue;
            }
            if evaluate_span(i, j, &mut best, &mut best_distance2) {
                return Ok(best);
            }
        }
    }
    // Pass 2: every span, for a query that does not lie on the surface.
    for i in 0..rows - 1 {
        if expanded_u[i + 2].partial_cmp(&expanded_u[i + 1]) != Some(std::cmp::Ordering::Greater) {
            continue;
        }
        for j in 0..columns - 1 {
            if expanded_v[j + 2].partial_cmp(&expanded_v[j + 1])
                != Some(std::cmp::Ordering::Greater)
            {
                continue;
            }
            if evaluate_span(i, j, &mut best, &mut best_distance2) {
                return Ok(best);
            }
        }
    }
    Ok(best)
}

/// The closest point on `surface` to `query`.
///
/// The patch is covered by a sample grid, every grid point that is a local
/// minimum becomes a seed, and each seed is polished by Newton's method on the
/// two stationarity equations. The best result over all seeds wins, so a
/// surface with several local minima still finds its global one.
pub fn project_point_on_surface(
    surface: &dyn ParametricSurface,
    query: Vec3,
) -> Result<SurfaceProjection, MathError> {
    if !query.is_finite() {
        return Err(MathError::NotFinite);
    }
    let (u_first, u_last) = surface.domain_u();
    let (v_first, v_last) = surface.domain_v();
    if !(u_first.is_finite() && u_last.is_finite() && v_first.is_finite() && v_last.is_finite()) {
        return Err(MathError::EmptyDomain);
    }
    if !(u_last > u_first && v_last > v_first) {
        return Err(MathError::EmptyDomain);
    }

    // Distance at every grid point; the grid includes the domain boundary.
    let samples = surface.samples();
    let (u_owned, v_owned);
    let (u_breaks, v_breaks, grid): (&[f64], &[f64], Vec<Vec<f64>>) = match samples {
        Some(samples) => {
            let distances = |row: &Vec<Vec3>| row.iter().map(|&p| (p - query).norm2()).collect();
            let grid = samples.grid.iter().map(distances).collect();
            (&samples.us, &samples.vs, grid)
        }
        None => {
            u_owned = axis_breaks(u_first, u_last, &surface.breaks_u());
            v_owned = axis_breaks(v_first, v_last, &surface.breaks_v());
            let mut grid = Vec::with_capacity(u_owned.len());
            for &u in &u_owned {
                let mut row = Vec::with_capacity(v_owned.len());
                for &v in &v_owned {
                    row.push((surface.point(u, v)? - query).norm2());
                }
                grid.push(row);
            }
            (&u_owned, &v_owned, grid)
        }
    };

    // The nearest grid point is a candidate below, so the answer is at least
    // this close and a seed that stays farther away cannot be the answer.
    let reached = grid
        .iter()
        .flatten()
        .fold(f64::INFINITY, |low, &value| low.min(value));

    let mut best = surface_candidate(surface, query, u_first, v_first)?;
    for (i, &u) in u_breaks.iter().enumerate() {
        for (j, &v) in v_breaks.iter().enumerate() {
            if grid[i][j] < best.distance * best.distance
                || best.distance.is_nan()
                || !best.distance.is_finite()
            {
                best = surface_candidate(surface, query, u, v)?;
            }
            if is_local_minimum(&grid, i, j) {
                let polished = polish_surface(surface, query, u, v, reached)?;
                if polished.distance <= best.distance {
                    best = polished;
                }
            }
        }
    }

    // Newton's step can point out of the patch at a boundary minimum, where
    // clamping leaves only the tangential direction. Running the one-variable
    // search along each of the four edges is exact and covers that case.
    // `(fixed, along_u)`: an edge with `u` varying holds `v` fixed.
    let edges = [
        (v_first, true),
        (v_last, true),
        (u_first, false),
        (u_last, false),
    ];
    for (index, (fixed, along_u)) in edges.into_iter().enumerate() {
        let edge = SurfaceEdge {
            surface,
            fixed,
            along_u,
            samples: samples.map(|samples| samples.edges[index].as_slice()),
        };
        let projection = project_point_within(&edge, query, best.distance)?;
        let candidate = SurfaceProjection {
            u: if along_u { projection.parameter } else { fixed },
            v: if along_u { fixed } else { projection.parameter },
            point: projection.point,
            distance: projection.distance,
        };
        if candidate.distance < best.distance {
            best = candidate;
        }
    }
    Ok(best)
}

/// One edge of a patch, seen as a curve: `S(u, v)` with one parameter fixed.
struct SurfaceEdge<'a> {
    surface: &'a dyn ParametricSurface,
    fixed: f64,
    along_u: bool,
    samples: Option<&'a [PieceSamples]>,
}

impl ParametricCurve for SurfaceEdge<'_> {
    fn domain(&self) -> (f64, f64) {
        if self.along_u {
            self.surface.domain_u()
        } else {
            self.surface.domain_v()
        }
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        if self.along_u {
            self.surface.point(t, self.fixed)
        } else {
            self.surface.point(self.fixed, t)
        }
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        let (point, du, dv) = if self.along_u {
            self.surface.first_derivatives(t, self.fixed)?
        } else {
            self.surface.first_derivatives(self.fixed, t)?
        };
        let tangent = if self.along_u { du } else { dv };
        Ok((point, tangent))
    }

    fn piece_samples(&self, index: usize) -> Option<&PieceSamples> {
        self.samples?.get(index)
    }

    fn distance_bound(&self, lo: f64, hi: f64, query: Vec3) -> f64 {
        let fixed = (self.fixed, self.fixed);
        if self.along_u {
            self.surface.distance_bound((lo, hi), fixed, query)
        } else {
            self.surface.distance_bound(fixed, (lo, hi), query)
        }
    }

    fn breaks(&self) -> Vec<f64> {
        if self.along_u {
            self.surface.breaks_u()
        } else {
            self.surface.breaks_v()
        }
    }
}

/// Split `[first, last]` at the interior breaks and sample each piece.
fn axis_breaks(first: f64, last: f64, breaks: &[f64]) -> Vec<f64> {
    let mut pieces = vec![first];
    for &value in breaks {
        if value > first && value < last && pieces.last().is_none_or(|&previous| value > previous) {
            pieces.push(value);
        }
    }
    pieces.push(last);
    let mut samples = Vec::with_capacity(pieces.len() * SURFACE_CELLS_PER_SPAN + 1);
    samples.push(first);
    for pair in pieces.windows(2) {
        let (lo, hi) = (pair[0], pair[1]);
        for cell in 1..=SURFACE_CELLS_PER_SPAN {
            samples.push(lo + (hi - lo) * cell as f64 / SURFACE_CELLS_PER_SPAN as f64);
        }
    }
    samples
}

fn is_local_minimum(grid: &[Vec<f64>], i: usize, j: usize) -> bool {
    let value = grid[i][j];
    let rows = grid.len();
    let columns = grid[0].len();
    for di in -1..=1 {
        for dj in -1..=1 {
            if di == 0 && dj == 0 {
                continue;
            }
            let ni = i as isize + di;
            let nj = j as isize + dj;
            if ni < 0 || nj < 0 || ni >= rows as isize || nj >= columns as isize {
                continue;
            }
            if grid[ni as usize][nj as usize] < value {
                return false;
            }
        }
    }
    true
}

fn surface_candidate(
    surface: &dyn ParametricSurface,
    query: Vec3,
    u: f64,
    v: f64,
) -> Result<SurfaceProjection, MathError> {
    let point = surface.point(u, v)?;
    Ok(SurfaceProjection {
        u,
        v,
        point,
        distance: point.distance(query),
    })
}

/// Newton's method on the two stationarity equations, with a step-halving
/// line search so that a bad step can never increase the distance.
///
/// `reached` is a squared distance some other candidate already has. A seed on
/// another turn of a helix often has a saddle nearby: every Newton step then
/// points uphill, the line search halves it until nothing moves, and all of
/// the allowed steps go by that way. Such a seed is given up once it has
/// stopped moving while it is still farther away than `reached`; its result
/// would lose against that candidate wherever in this spot it ended.
fn polish_surface(
    surface: &dyn ParametricSurface,
    query: Vec3,
    mut u: f64,
    mut v: f64,
    reached: f64,
) -> Result<SurfaceProjection, MathError> {
    let (u_first, u_last) = surface.domain_u();
    let (v_first, v_last) = surface.domain_v();
    let mut best = surface_candidate(surface, query, u, v)?;
    for _ in 0..MAX_NEWTON_STEPS {
        let derivatives = surface.derivatives(u, v)?;
        let offset = derivatives.point - query;
        let g1 = offset.dot(derivatives.du);
        let g2 = offset.dot(derivatives.dv);
        let a = derivatives.du.norm2() + offset.dot(derivatives.duu);
        let b = derivatives.du.dot(derivatives.dv) + offset.dot(derivatives.duv);
        let c = derivatives.dv.norm2() + offset.dot(derivatives.dvv);
        let determinant = a * c - b * b;
        let (step_u, step_v) = if determinant.abs() > 1e-14 * a.abs().max(c.abs()).max(1.0) {
            (
                (-g1 * c + g2 * b) / determinant,
                (g1 * b - g2 * a) / determinant,
            )
        } else {
            // A singular Hessian means a flat or degenerate patch: fall back
            // to a diagonal Newton step, which the line search still guards.
            (-g1 / a.abs().max(1e-12), -g2 / c.abs().max(1e-12))
        };
        if !(step_u.is_finite() && step_v.is_finite()) {
            break;
        }
        let current = offset.norm2();
        let mut factor = 1.0;
        let mut improved = false;
        let mut next_u = u;
        let mut next_v = v;
        for _ in 0..MAX_STEP_HALVINGS {
            next_u = (u + factor * step_u).clamp(u_first, u_last);
            next_v = (v + factor * step_v).clamp(v_first, v_last);
            let next = (surface.point(next_u, next_v)? - query).norm2();
            // Near a minimum the squared distance changes by less than its
            // own rounding error, so a genuine Newton step can leave the
            // measured distance a hair larger; take it anyway, or the
            // parameter would stop at the grid's rounding floor instead of
            // converging to the stationarity point.
            if next <= current + 1e-13 * current.max(1.0) {
                improved = true;
                break;
            }
            factor *= 0.5;
        }
        if !improved {
            break;
        }
        let movement = (next_u - u).abs() + (next_v - v).abs();
        u = next_u;
        v = next_v;
        let candidate = surface_candidate(surface, query, u, v)?;
        // Near the minimum the squared distance rounds to the same double
        // while the parameter converges; keep the later, more stationary one.
        if candidate.distance <= best.distance + 1e-13 * best.distance.max(1.0) {
            best = candidate;
        }
        if movement <= 1e-15 * (1.0 + u.abs() + v.abs()) {
            break;
        }
        let stopped = movement <= STOPPED * ((u_last - u_first) + (v_last - v_first));
        if stopped && candidate.distance * candidate.distance > reached * (1.0 + 1e-6) + 1e-9 {
            break;
        }
    }
    Ok(best)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::knots::KnotData;
    use std::f64::consts::SQRT_2;

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance * (1.0 + b.abs())
    }

    fn quarter_circle() -> BSplineCurve {
        BSplineCurve::new(
            2,
            vec![
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            Some(vec![1.0, SQRT_2 / 2.0, 1.0]),
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
        )
        .unwrap()
    }

    #[test]
    fn a_point_on_the_curve_has_distance_zero() {
        let curve = quarter_circle();
        for t in [0.0, 0.2, 0.5, 0.9, 1.0] {
            let point = curve.point(t).unwrap();
            let projection = curve.project_point(point).unwrap();
            assert!(projection.distance < 1e-12, "at {t}");
        }
    }

    #[test]
    fn the_quarter_circle_projects_the_origin_to_the_arc() {
        let curve = quarter_circle();
        let projection = curve.project_point(Vec3::ZERO).unwrap();
        assert!(close(projection.distance, 1.0, 1e-12));
        // Every point of the arc is at distance 1 from the centre, so only
        // the distance is unique; check that the point lies on the arc.
        assert!((projection.point.norm() - 1.0).abs() < 1e-12);
        assert!(projection.point.x >= 0.0 && projection.point.y >= 0.0);
    }

    #[test]
    fn a_line_projects_perpendicularly() {
        let line = BSplineCurve::new(
            1,
            vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 0.0, 0.0)],
            None,
            &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
        )
        .unwrap();
        let projection = line.project_point(Vec3::new(1.0, 3.0, 0.0)).unwrap();
        assert!(close(projection.distance, 3.0, 1e-14));
        assert!(close(projection.point.x, 1.0, 1e-14));
        // Beyond the end, the nearest point is the end itself.
        let projection = line.project_point(Vec3::new(9.0, 3.0, 0.0)).unwrap();
        assert!(projection.point.distance(Vec3::new(4.0, 0.0, 0.0)) < 1e-14);
    }

    #[test]
    fn no_sampled_point_is_closer_than_the_projection() {
        let curve = BSplineCurve::new(
            3,
            vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 3.0, -1.0),
                Vec3::new(3.0, -1.0, 2.0),
                Vec3::new(5.0, 2.0, 1.0),
                Vec3::new(6.0, 0.0, 0.0),
            ],
            Some(vec![1.0, 0.7, 1.4, 0.9, 1.2]),
            &KnotData::new(vec![0.0, 0.5, 1.0], vec![4, 1, 4]),
        )
        .unwrap();
        let queries = [
            Vec3::new(0.25, 1.0, -2.0),
            Vec3::new(3.0, 3.0, 3.0),
            Vec3::new(-4.0, -4.0, -4.0),
            Vec3::new(7.0, 0.5, 0.5),
        ];
        for query in queries {
            let projection = curve.project_point(query).unwrap();
            for step in 0..=4000 {
                let t = step as f64 / 4000.0;
                let sampled = curve.point(t).unwrap().distance(query);
                assert!(
                    projection.distance <= sampled + 1e-9,
                    "dense sample at {t} is closer: {} < {}",
                    sampled,
                    projection.distance
                );
            }
        }
    }

    #[test]
    fn a_bad_query_is_refused() {
        let curve = quarter_circle();
        assert_eq!(
            curve.project_point(Vec3::new(f64::NAN, 0.0, 0.0)),
            Err(MathError::NotFinite)
        );
    }

    fn curved_patch() -> BSplineSurface {
        // A 2x2 patch whose middle row is lifted: clearly curved in both
        // directions, no symmetry that could hide a coordinate swap.
        let poles = vec![
            vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.8),
                Vec3::new(0.0, 2.0, 0.0),
            ],
            vec![
                Vec3::new(1.0, 0.0, 0.9),
                Vec3::new(1.0, 1.0, 2.4),
                Vec3::new(1.0, 2.0, 0.7),
            ],
            vec![
                Vec3::new(2.0, 0.0, 0.0),
                Vec3::new(2.0, 1.0, 1.1),
                Vec3::new(2.0, 2.0, 0.2),
            ],
        ];
        BSplineSurface::new(
            2,
            2,
            poles,
            None,
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
        )
        .unwrap()
    }

    #[test]
    fn a_point_on_the_patch_projects_to_itself() {
        let surface = curved_patch();
        for (u, v) in [(0.0, 0.0), (0.1, 0.9), (0.5, 0.5), (0.93, 0.2), (1.0, 1.0)] {
            let point = surface.point(u, v).unwrap();
            let projection = surface.project_point(point).unwrap();
            assert!(
                projection.distance < 1e-10,
                "at ({u}, {v}): distance {}",
                projection.distance
            );
            assert!(
                projection.point.distance(point) < 1e-10,
                "at ({u}, {v}): {} vs {point}",
                projection.point
            );
        }
    }

    #[test]
    fn an_edge_projection_stays_in_a_shifted_domain() {
        // A patch whose u domain is [4, 8] and v domain is [0, 1]: a point on
        // its u = 4 edge must come back as (4, v), not (0, v).
        let base = curved_patch();
        let poles: Vec<Vec<Vec3>> = base
            .poles()
            .iter()
            .map(|row| {
                row.iter()
                    .map(|&pole| Vec3::new(pole.x * 4.0 + 4.0, pole.y, pole.z))
                    .collect()
            })
            .collect();
        let surface = BSplineSurface::new(
            2,
            2,
            poles,
            None,
            &KnotData::new(vec![4.0, 8.0], vec![3, 3]),
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
        )
        .unwrap();
        for v in [0.0, 0.5, 0.9, 1.0] {
            let point = surface.point(4.0, v).unwrap();
            let projection = surface.project_point(point).unwrap();
            assert!(
                (projection.u - 4.0).abs() < 1e-12 && (projection.v - v).abs() < 1e-12,
                "at v {v}: projected to ({}, {})",
                projection.u,
                projection.v
            );
        }
    }

    #[test]
    fn no_sampled_patch_point_is_closer_than_the_projection() {
        let surface = curved_patch();
        let queries = [
            Vec3::new(1.0, 1.0, 5.0),
            Vec3::new(-2.0, 0.5, 0.5),
            Vec3::new(4.0, 3.0, -1.0),
            Vec3::new(1.0, 1.0, -3.0),
            Vec3::new(0.5, 2.5, 1.0),
        ];
        for query in queries {
            let projection = surface.project_point(query).unwrap();
            for u_step in 0..=120 {
                let u = u_step as f64 / 120.0;
                for v_step in 0..=120 {
                    let v = v_step as f64 / 120.0;
                    let sampled = surface.point(u, v).unwrap().distance(query);
                    assert!(
                        projection.distance <= sampled + 1e-9,
                        "from {query}: sample at ({u}, {v}) is closer ({} < {})",
                        sampled,
                        projection.distance
                    );
                }
            }
        }
    }

    #[test]
    fn the_surface_second_derivatives_agree_with_finite_differences() {
        let surface = curved_patch();
        let (u, v) = (0.37, 0.61);
        let h = 1e-5;
        let d = surface.derivatives(u, v).unwrap();
        let du_num = (surface.derivatives(u + h, v).unwrap().du
            - surface.derivatives(u - h, v).unwrap().du)
            / (2.0 * h);
        let dv_num = (surface.derivatives(u, v + h).unwrap().dv
            - surface.derivatives(u, v - h).unwrap().dv)
            / (2.0 * h);
        let duv_num = (surface.derivatives(u + h, v).unwrap().dv
            - surface.derivatives(u - h, v).unwrap().dv)
            / (2.0 * h);
        let magnitude = d.du.norm() + d.dv.norm() + 1.0;
        assert!(
            d.duu.distance(du_num) < 1e-6 * magnitude,
            "duu {} vs {du_num}",
            d.duu
        );
        assert!(
            d.dvv.distance(dv_num) < 1e-6 * magnitude,
            "dvv {} vs {dv_num}",
            d.dvv
        );
        assert!(
            d.duv.distance(duv_num) < 1e-6 * magnitude,
            "duv {} vs {duv_num}",
            d.duv
        );
    }

    #[test]
    fn a_bad_surface_query_is_refused() {
        let surface = curved_patch();
        assert_eq!(
            surface.project_point(Vec3::new(0.0, f64::INFINITY, 0.0)),
            Err(MathError::NotFinite)
        );
    }

    /// The same surface without its shortcuts: no kept samples and no bound.
    struct Plain<'a>(&'a BSplineSurface);

    impl ParametricSurface for Plain<'_> {
        fn domain_u(&self) -> (f64, f64) {
            self.0.domain_u()
        }
        fn domain_v(&self) -> (f64, f64) {
            self.0.domain_v()
        }
        fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
            self.0.point(u, v)
        }
        fn derivatives(&self, u: f64, v: f64) -> Result<SurfaceDerivatives, MathError> {
            self.0.derivatives(u, v)
        }
        fn first_derivatives(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
            self.0.first_derivatives(u, v)
        }
        fn breaks_u(&self) -> Vec<f64> {
            self.0.breaks_u()
        }
        fn breaks_v(&self) -> Vec<f64> {
            self.0.breaks_v()
        }
    }

    struct PlainCurve<'a>(&'a BSplineCurve);

    impl ParametricCurve for PlainCurve<'_> {
        fn domain(&self) -> (f64, f64) {
            self.0.domain()
        }
        fn point(&self, t: f64) -> Result<Vec3, MathError> {
            self.0.point(t)
        }
        fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
            self.0.d1(t)
        }
        fn breaks(&self) -> Vec<f64> {
            ParametricCurve::breaks(self.0)
        }
    }

    /// A helical ramp of several turns, like a thread flank, plain or rational.
    fn helix_patch(rational: bool) -> BSplineSurface {
        let count = 26;
        let ring = |radius: f64, lift: f64| -> Vec<Vec3> {
            (0..count)
                .map(|i| {
                    let turn = i as f64 * 0.7;
                    Vec3::new(radius * turn.cos(), radius * turn.sin(), 0.25 * turn + lift)
                })
                .collect()
        };
        let (inner, middle, outer) = (ring(4.0, 0.0), ring(4.6, 0.3), ring(5.0, 0.7));
        let poles: Vec<Vec<Vec3>> = (0..count)
            .map(|i| vec![inner[i], middle[i], outer[i]])
            .collect();
        let weights = rational.then(|| {
            (0..count)
                .map(|i| vec![1.0, 0.7 + 0.02 * i as f64, 1.1])
                .collect()
        });
        let pieces = count - 3;
        let mut mults = vec![1; pieces + 1];
        mults[0] = 4;
        mults[pieces] = 4;
        BSplineSurface::new(
            3,
            2,
            poles,
            weights,
            &KnotData::new((0..=pieces).map(|k| k as f64).collect(), mults),
            &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
        )
        .unwrap()
    }

    #[test]
    fn the_shortcuts_give_the_plain_answer_bit_for_bit() {
        for surface in [curved_patch(), helix_patch(false), helix_patch(true)] {
            let ((u0, u1), (v0, v1)) = (surface.domain_u(), surface.domain_v());
            for step in 0..240 {
                // Low-discrepancy points on, near and away from the patch,
                // every fourth one exactly on an edge.
                let mix = |factor: f64| (step as f64 * factor).fract();
                let u = u0 + (u1 - u0) * mix(0.618_033_988_7);
                let v = match step % 4 {
                    0 => [v0, v1][step / 4 % 2],
                    _ => v0 + (v1 - v0) * mix(0.754_877_666_2),
                };
                let away = [0.0, 1e-9, 1e-3, 0.4, 7.0][step % 5];
                let offset = Vec3::new(mix(0.3) - 0.5, mix(0.7) - 0.5, mix(0.9) - 0.5) * away;
                let query = surface.point(u, v).unwrap() + offset;
                let fast = surface.project_point(query).unwrap();
                let plain = project_point_on_surface(&Plain(&surface), query).unwrap();
                assert_eq!(fast, plain, "step {step}");
                assert_eq!(fast.u.to_bits(), plain.u.to_bits());
                assert_eq!(fast.v.to_bits(), plain.v.to_bits());
            }
        }
    }

    #[test]
    fn a_curve_bound_never_changes_the_projection() {
        let poles: Vec<Vec3> = (0..24)
            .map(|i| {
                let turn = i as f64 * 0.8;
                Vec3::new(3.0 * turn.cos(), 3.0 * turn.sin(), 0.1 * turn)
            })
            .collect();
        let mut mults = vec![1; 22];
        mults[0] = 4;
        mults[21] = 4;
        let knots = KnotData::new((0..22).map(|k| k as f64).collect(), mults);
        let curve = BSplineCurve::new(3, poles, None, &knots).unwrap();
        for step in 0..200 {
            let t = 21.0 * (step as f64 * 0.618_033_988_7).fract();
            let query = curve.point(t).unwrap() * [1.0, 1.001, 0.6, 2.0][step % 4];
            let fast = curve.project_point(query).unwrap();
            assert_eq!(fast, project_point(&PlainCurve(&curve), query).unwrap());
        }
    }
}
