//! Triangulation of one face, between boundary points that are already fixed.
//!
//! Every edge of a solid is sampled once, and both faces that meet at it get
//! the same vertex ids, so the faces join without gaps whatever happens inside
//! them. A face's job here is only to fill its own boundary: the boundary
//! segments are laid into a flat chart of the surface, triangulated there with
//! a constrained Delaunay triangulation, and points are added inside until no
//! triangle strays from the surface by more than the deflection.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

use kern_math::{Torus, Vec3};
use kern_topo::{Face, FaceSurface, WireKind};

use crate::cdt::{Cdt, Failure};
use crate::{Builder, CHORD_FRACTION, MeshOptions, WHOLE_FRACTION, circle_segments_with};

/// The most points one face may add. A face that wants more is refused.
const POINT_LIMIT: usize = 2_000_000;

const TOO_MANY: Failure = "a face needs more triangles than the mesher allows";

/// The boundary of a face as directed segments between vertex ids, without
/// its seams: a seam is walked once each way by the same face, and is not a
/// border of anything.
fn boundary(face: &Face, edges: &[Vec<u32>]) -> Result<Vec<(u32, u32)>, Failure> {
    let mut count: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for wire in &face.wires {
        let WireKind::Edges(oriented) = &wire.kind else {
            continue;
        };
        for use_of in oriented {
            let samples = edges
                .get(use_of.edge)
                .ok_or("a wire names an edge that does not exist")?;
            for pair in samples.windows(2) {
                let (a, b) = if use_of.forward {
                    (pair[0], pair[1])
                } else {
                    (pair[1], pair[0])
                };
                if a == b {
                    continue;
                }
                if a < b {
                    *count.entry((a, b)).or_insert(0) += 1;
                } else {
                    *count.entry((b, a)).or_insert(0) -= 1;
                }
            }
        }
    }
    let mut out = Vec::new();
    for ((a, b), n) in count {
        match n {
            0 => {}
            1 => out.push((a, b)),
            -1 => out.push((b, a)),
            _ => return Err("a face walks the same boundary segment twice"),
        }
    }
    Ok(out)
}

/// Chain directed segments into closed loops of vertex ids.
fn loops_of(segments: &[(u32, u32)]) -> Result<Vec<Vec<u32>>, Failure> {
    let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &(a, b) in segments {
        next.entry(a).or_default().push(b);
    }
    let mut loops = Vec::new();
    // Vertices used up stay used up, so the search for the next start goes on
    // from the last one: a plate with thousands of holes has as many loops.
    let starts: Vec<u32> = next.keys().copied().collect();
    let mut at = 0;
    while let Some(&start) = starts.get(at) {
        if next[&start].is_empty() {
            at += 1;
            continue;
        }
        let mut ring = vec![start];
        let mut here = start;
        loop {
            here = next
                .get_mut(&here)
                .and_then(Vec::pop)
                .ok_or("the boundary of a face does not close")?;
            if here == start {
                break;
            }
            ring.push(here);
        }
        loops.push(ring);
    }
    Ok(loops)
}

/// An angle moved by whole turns into `[low, low + 2 pi)`.
fn wrap_from(angle: f64, low: f64) -> f64 {
    low + (angle - low).rem_euclid(TAU)
}

/// The signed shortest turn from angle `a` to angle `b`.
fn turn(a: f64, b: f64) -> f64 {
    (b - a + PI).rem_euclid(TAU) - PI
}

/// How a curved direction of a surface becomes the radius of a polar chart.
enum Radial {
    /// `exp(k (w - mid))`: a band becomes a ring.
    Ring { mid: f64, k: f64 },
    /// `|w - apex| / scale`: a cone's apex becomes the centre.
    Disk { apex: f64, sign: f64, scale: f64 },
}

/// A flat, seam-free picture of the part of a surface one face covers.
enum Chart {
    Plane,
    /// One parameter is the polar angle and the other sets the radius.
    Polar {
        /// The angle is `v` instead of `u` (a torus band round the tube).
        swap: bool,
        /// For a periodic radial parameter, the value to unwrap it from.
        cut: Option<f64>,
        radial: Radial,
    },
    /// Stereographic projection of a sphere from a point outside the face.
    Stereo {
        centre: Vec3,
        radius: f64,
        x: Vec3,
        y: Vec3,
        pole: Vec3,
    },
    /// The torus's own parameters, unwrapped from a cut in each direction.
    Torus {
        cut_u: f64,
        cut_v: f64,
        su: f64,
        sv: f64,
    },
    /// A cylinder, cone or torus band unrolled to a strip: the angle times a
    /// typical radius against the distance along the axis, slant or tube.
    /// Unlike a polar ring chart this stays close to isometric, so a triangle
    /// in the chart is a triangle of similar shape on the surface. A torus
    /// tube angle wraps around the inner equator, so `cut_v` is where that
    /// direction is opened.
    Developable {
        cut_u: f64,
        su: f64,
        cut_v: Option<f64>,
        sv: f64,
    },
    /// A B-spline patch's own parameters, unwrapped from a cut in each closed
    /// direction. A cut carries the parameter to unwrap from and the length of
    /// one full period, which may be 1 for a normalised control net or 2 pi for
    /// an angular one.
    Params {
        cut_u: Option<(f64, f64)>,
        cut_v: Option<(f64, f64)>,
        su: f64,
        sv: f64,
    },
}

impl Chart {
    fn to_flat(&self, surface: &FaceSurface, p: Vec3) -> Result<(f64, f64), Failure> {
        match self {
            Self::Plane => {
                let FaceSurface::Plane(plane) = surface else {
                    return Err("a plane chart on a curved face");
                };
                let d = p - plane.frame().origin();
                Ok((d.dot(plane.frame().x()), d.dot(plane.frame().y())))
            }
            Self::Polar { swap, cut, radial } => {
                let (u, v) = parameters(surface, p)?;
                let (angle, mut w) = if *swap { (v, u) } else { (u, v) };
                if let Some(low) = cut {
                    w = wrap_from(w, *low);
                }
                let rho = match radial {
                    Radial::Ring { mid, k } => (k * (w - mid)).exp(),
                    Radial::Disk { apex, sign, scale } => (sign * (w - apex) / scale).max(0.0),
                };
                Ok((rho * angle.cos(), rho * angle.sin()))
            }
            Self::Stereo {
                centre, x, y, pole, ..
            } => {
                let d = (p - *centre)
                    .normalized()
                    .ok_or("a boundary point sits at the centre of its sphere")?;
                let k = 1.0 / (1.0 - d.dot(*pole));
                Ok((k * d.dot(*x), k * d.dot(*y)))
            }
            Self::Torus {
                cut_u,
                cut_v,
                su,
                sv,
            } => {
                let (u, v) = parameters(surface, p)?;
                Ok((su * wrap_from(u, *cut_u), sv * wrap_from(v, *cut_v)))
            }
            Self::Developable {
                cut_u,
                su,
                cut_v,
                sv,
            } => {
                let (u, v) = parameters(surface, p)?;
                let along = match cut_v {
                    Some(cut) => wrap_from(v, *cut),
                    None => v,
                };
                Ok((su * wrap_from(u, *cut_u), sv * along))
            }
            Self::Params {
                cut_u,
                cut_v,
                su,
                sv,
            } => {
                let (u, v) = parameters(surface, p)?;
                Ok(unwrap_params((u, v), *cut_u, *cut_v, (*su, *sv)))
            }
        }
    }

    /// [`Self::to_flat`] for a boundary point whose surface parameters may
    /// already be known, so a B-spline is not searched for it a second time.
    fn vertex_to_flat(
        &self,
        surface: &FaceSurface,
        p: Vec3,
        known: Option<&(f64, f64)>,
    ) -> Result<(f64, f64), Failure> {
        match (self, known) {
            (
                Self::Params {
                    cut_u,
                    cut_v,
                    su,
                    sv,
                },
                Some(&uv),
            ) => Ok(unwrap_params(uv, *cut_u, *cut_v, (*su, *sv))),
            _ => self.to_flat(surface, p),
        }
    }

    fn lift(&self, surface: &FaceSurface, (a, b): (f64, f64)) -> Result<Vec3, Failure> {
        let at = |u: f64, v: f64| {
            surface
                .point(u, v)
                .map_err(|_| "a surface point could not be evaluated")
        };
        match self {
            Self::Plane => at(a, b),
            Self::Polar { swap, radial, .. } => {
                let angle = b.atan2(a);
                let rho = a.hypot(b);
                let w = match radial {
                    Radial::Ring { mid, k } => mid + rho.ln() / k,
                    Radial::Disk { apex, sign, scale } => apex + sign * rho * scale,
                };
                if *swap { at(w, angle) } else { at(angle, w) }
            }
            Self::Stereo {
                centre,
                radius,
                x,
                y,
                pole,
            } => {
                let s = a * a + b * b;
                let d = (*x * (2.0 * a) + *y * (2.0 * b) + *pole * (s - 1.0)) * (1.0 / (s + 1.0));
                Ok(*centre + d * *radius)
            }
            Self::Torus { su, sv, .. } => at(a / su, b / sv),
            Self::Developable { su, sv, .. } => at(a / su, b / sv),
            Self::Params { su, sv, .. } => {
                let (u, v) = match surface {
                    FaceSurface::BSpline(patch) => self.patch_parameters(patch, (a, b)),
                    _ => (a / su, b / sv),
                };
                at(u, v)
            }
        }
    }

    /// The parameters inside a B-spline patch's own domain of a chart point.
    fn patch_parameters(
        &self,
        patch: &kern_math::BSplineSurface,
        (a, b): (f64, f64),
    ) -> (f64, f64) {
        let Self::Params {
            cut_u,
            cut_v,
            su,
            sv,
        } = self
        else {
            return (a, b);
        };
        let (mut u, mut v) = (a / su, b / sv);
        if let Some((_, period)) = cut_u {
            let (u0, _) = patch.domain_u();
            u = u0 + (u - u0).rem_euclid(*period);
        }
        if let Some((_, period)) = cut_v {
            let (v0, _) = patch.domain_v();
            v = v0 + (v - v0).rem_euclid(*period);
        }
        (u, v)
    }
}

/// Parameters moved by whole periods to the right of their cuts, and scaled.
fn unwrap_params(
    (mut u, mut v): (f64, f64),
    cut_u: Option<(f64, f64)>,
    cut_v: Option<(f64, f64)>,
    (su, sv): (f64, f64),
) -> (f64, f64) {
    if let Some((cut, period)) = cut_u {
        u = cut + (u - cut).rem_euclid(period);
    }
    if let Some((cut, period)) = cut_v {
        v = cut + (v - cut).rem_euclid(period);
    }
    (su * u, sv * v)
}

/// The point of a B-spline patch nearest to `query` that Gauss-Newton reaches
/// from `start`: its parameters, its distance, and whether the parameters are
/// well determined there (they are not at a pole, where a side of the patch
/// has collapsed). Parameters stay inside the patch. The distance is that of a
/// real surface point, so it is never less than the exact one.
///
/// The global `project_point` samples the whole patch and searches its four
/// sides for every query. On a degree-13 thread ribbon that is thousands of
/// evaluations, and refining one face asks it tens of thousands of times,
/// always about points whose place on the patch is already nearly known.
///
/// Not for a `piecewise_flat` patch: a Newton step cannot see across its
/// creases, and `project_point` is exact and fast there.
fn nearest_from(
    surface: &kern_math::BSplineSurface,
    query: Vec3,
    start: (f64, f64),
) -> Option<((f64, f64), f64, bool)> {
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let (mut u, mut v) = (start.0.clamp(u0, u1), start.1.clamp(v0, v1));
    let mut best: Option<((f64, f64), f64, bool)> = None;
    for _ in 0..12 {
        let (p, du, dv) = surface.first_derivatives(u, v).ok()?;
        let away = query - p;
        let distance = away.norm();
        let (e, f, g) = (du.norm2(), du.dot(dv), dv.norm2());
        let det = e * g - f * f;
        let regular = det > 1e-8 * e * g && e > 0.0 && g > 0.0;
        if !distance.is_finite() {
            return best;
        }
        if best.is_none_or(|(_, known, _)| distance <= known) {
            best = Some(((u, v), distance, regular));
        } else {
            break;
        }
        if !regular {
            break;
        }
        let (a, b) = (away.dot(du), away.dot(dv));
        let next_u = (u + (a * g - b * f) / det).clamp(u0, u1);
        let next_v = (v + (b * e - a * f) / det).clamp(v0, v1);
        let still =
            (next_u - u).abs() <= 1e-15 * (u1 - u0) && (next_v - v).abs() <= 1e-15 * (v1 - v0);
        // The step's own length bounds what is left to gain.
        let slide = (du * (next_u - u) + dv * (next_v - v)).norm();
        if still || slide <= 1e-14 * (1.0 + p.norm()) {
            break;
        }
        (u, v) = (next_u, next_v);
    }
    best
}

/// A degree-(1, 1) patch whose every cell is a parallelogram, such as a gear
/// flank: the patches `project_point` answers in closed form. A twisted
/// (bilinear) cell is not one of them.
fn piecewise_flat(surface: &kern_math::BSplineSurface) -> bool {
    if surface.degrees() != (1, 1) || surface.is_rational() {
        return false;
    }
    let poles = surface.poles();
    let scale = poles.iter().flatten().fold(1.0_f64, |size, p| {
        size.max(p.x.abs()).max(p.y.abs()).max(p.z.abs())
    });
    poles.windows(2).all(|rows| {
        rows[0]
            .windows(2)
            .zip(rows[1].windows(2))
            .all(|(low, high)| (high[1] - high[0] - low[1] + low[0]).norm() <= 1e-12 * scale)
    })
}

/// The surface parameters of every boundary point of a B-spline face. Each is
/// looked for from its neighbour on the loop first; the whole patch is only
/// searched when that does not land on the point itself, or lands where the
/// parameters are ambiguous (a pole, or a side that may be a seam).
fn boundary_parameters(
    face: &Face,
    surface: &kern_math::BSplineSurface,
    loops: &[Vec<u32>],
    points: &[Vec3],
) -> Result<BTreeMap<u32, (f64, f64)>, Failure> {
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let flat = piecewise_flat(surface);
    let seam_u = closes(surface, true);
    let seam_v = closes(surface, false);
    let on_side = |t: f64, low: f64, high: f64| (t - low).min(high - t) <= 1e-9 * (high - low);
    let mut out = BTreeMap::new();
    for ring in loops {
        let mut last: Option<(f64, f64)> = None;
        for &id in ring {
            if let Some(&uv) = out.get(&id) {
                last = Some(uv);
                continue;
            }
            let p = points[id as usize];
            let near = last
                .filter(|_| !flat)
                .and_then(|start| nearest_from(surface, p, start))
                .filter(|&((u, v), distance, regular)| {
                    regular
                        && distance <= 1e-8 * (1.0 + p.norm())
                        && !(seam_u && on_side(u, u0, u1))
                        && !(seam_v && on_side(v, v0, v1))
                });
            let uv = match near {
                Some((uv, _, _)) => uv,
                None => parameters(&face.surface, p)?,
            };
            out.insert(id, uv);
            last = Some(uv);
        }
    }
    Ok(out)
}

/// Whether the two opposite sides of a patch across `u` (or `v`) coincide.
fn closes(surface: &kern_math::BSplineSurface, by_u: bool) -> bool {
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let (fixed, other_low, other_high) = if by_u { (u0, v0, v1) } else { (v0, u0, u1) };
    if !fixed.is_finite()
        || !other_low.is_finite()
        || !other_high.is_finite()
        || other_high <= other_low
    {
        return false;
    }
    (0..=4).all(|k| {
        let other = other_low + (other_high - other_low) * k as f64 / 4.0;
        let (a, b) = if by_u {
            (surface.point(u0, other), surface.point(u1, other))
        } else {
            (surface.point(other, v0), surface.point(other, v1))
        };
        match (a, b) {
            (Ok(a), Ok(b)) => {
                a.is_finite()
                    && b.is_finite()
                    && a.distance(b) <= 1e-7 * (1.0 + a.norm().max(b.norm()))
            }
            _ => false,
        }
    })
}

/// The unit normal of a B-spline patch at known parameters.
fn normal_of(surface: &kern_math::BSplineSurface, (u, v): (f64, f64)) -> Option<Vec3> {
    let (_, du, dv) = surface.first_derivatives(u, v).ok()?;
    du.cross(dv).normalized()
}

fn parameters(surface: &FaceSurface, p: Vec3) -> Result<(f64, f64), Failure> {
    if matches!(surface, FaceSurface::BSpline(_)) {
        let q = surface
            .project_point(p)
            .map_err(|_| "a point could not be projected on its surface")?;
        return Ok((q.u, q.v));
    }
    let frame = match surface {
        FaceSurface::Plane(s) => s.frame(),
        FaceSurface::Cylinder(s) => s.frame(),
        FaceSurface::Cone(s) => s.frame(),
        FaceSurface::Sphere(s) => s.frame(),
        FaceSurface::Torus(s) => s.frame(),
        FaceSurface::BSpline(_) => return Err("this surface has no angle chart"),
    };
    let d = p - frame.origin();
    let (x, y, z) = (d.dot(frame.x()), d.dot(frame.y()), d.dot(frame.z()));
    let u = y.atan2(x);
    Ok(match surface {
        FaceSurface::Cylinder(_) => (u, z),
        FaceSurface::Cone(cone) => {
            let (r0, half) = cone.shape();
            // Along the slope through this point's own meridian.
            (u, (x.hypot(y) - r0) * half.sin() + z * half.cos())
        }
        FaceSurface::Torus(torus) => (u, z.atan2(x.hypot(y) - torus.radii().0)),
        _ => return Err("this surface has no angle chart"),
    })
}

/// The physical distance per unit of each B-spline parameter, estimated from
/// the surface derivatives over the patch. A control net's parameters can be
/// normalised (0 to 1) whichever way the geometry runs, so raw parameters can
/// differ by a large aspect ratio; scaling the chart to millimetres keeps the
/// Delaunay triangulation's angles and midpoints close to the surface's own.
fn bspline_scales(surface: &kern_math::BSplineSurface) -> (f64, f64) {
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let mut su = Vec::new();
    let mut sv = Vec::new();
    for iu in 0..5 {
        let u = u0 + (u1 - u0) * (iu as f64 + 0.5) / 5.0;
        for iv in 0..5 {
            let v = v0 + (v1 - v0) * (iv as f64 + 0.5) / 5.0;
            if let Ok(d) = surface.derivatives(u, v) {
                let (a, b) = (d.du.norm(), d.dv.norm());
                if a.is_finite() && a > 1e-12 {
                    su.push(a);
                }
                if b.is_finite() && b > 1e-12 {
                    sv.push(b);
                }
            }
        }
    }
    let median = |values: &mut Vec<f64>| -> f64 {
        if values.is_empty() {
            return 1.0;
        }
        values.sort_by(|a, b| a.total_cmp(b));
        let mid = values.len() / 2;
        if values.len() % 2 == 0 {
            0.5 * (values[mid - 1] + values[mid])
        } else {
            values[mid]
        }
    };
    (median(&mut su), median(&mut sv))
}

/// A B-spline face's planar chart: its own parameters, with a cut in each
/// closed direction chosen inside a gap of the boundary so no loop crosses it.
/// A face whose boundary winds all the way round a closed direction is cut
/// open along a line through a boundary vertex, with the cut seam walked twice
/// (once on each side) using the same mesh vertices.
fn bspline_chart(
    surface: &kern_math::BSplineSurface,
    loops: &[Vec<u32>],
    located: &BTreeMap<u32, (f64, f64)>,
) -> Result<TorusPlan, Failure> {
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let period_u = u1 - u0;
    let period_v = v1 - v0;
    let (su, sv) = bspline_scales(surface);
    let closed_u = closes(surface, true) && period_u.abs() > 1e-12;
    let closed_v = closes(surface, false) && period_v.abs() > 1e-12;
    let mut spans_u: Vec<(f64, f64)> = Vec::new();
    let mut spans_v: Vec<(f64, f64)> = Vec::new();
    let mut winding_u = false;
    let mut winding_v = false;
    for ring in loops {
        if ring.is_empty() {
            continue;
        }
        let mut uv = Vec::with_capacity(ring.len());
        let first = located[&ring[0]];
        uv.push(first);
        for &id in &ring[1..] {
            let q = located[&id];
            let prev = uv[uv.len() - 1];
            let u = if closed_u {
                prev.0 + turn_by(prev.0, q.0, period_u)
            } else {
                q.0
            };
            let v = if closed_v {
                prev.1 + turn_by(prev.1, q.1, period_v)
            } else {
                q.1
            };
            uv.push((u, v));
        }
        let n = uv.len();
        if n < 2 {
            continue;
        }
        let mut turn_u = 0.0;
        let mut turn_v = 0.0;
        for k in 0..n {
            let a = uv[k];
            let b = uv[(k + 1) % n];
            let du = if closed_u {
                turn_by(a.0, b.0, period_u)
            } else {
                b.0 - a.0
            };
            let dv = if closed_v {
                turn_by(a.1, b.1, period_v)
            } else {
                b.1 - a.1
            };
            if closed_u {
                spans_u.push((a.0, a.0 + du));
                turn_u += du;
            } else {
                spans_u.push((a.0, b.0));
            }
            if closed_v {
                spans_v.push((a.1, a.1 + dv));
                turn_v += dv;
            } else {
                spans_v.push((a.1, b.1));
            }
        }
        if closed_u && turn_u.abs() > 0.5 * period_u {
            winding_u = true;
        }
        if closed_v && turn_v.abs() > 0.5 * period_v {
            winding_v = true;
        }
    }
    let gap_cut = |closed: bool, spans: &[(f64, f64)], low: f64, period: f64| {
        if !closed {
            return None;
        }
        Some(
            low + gaps_with(spans, period)
                .first()
                .map_or(0.0, |&middle| middle.rem_euclid(period)),
        )
    };
    if winding_u || winding_v {
        if winding_u && winding_v {
            return Err("a B-spline face that winds round both directions is not triangulated yet");
        }
        let (axis_u, period, low) = if winding_u {
            (true, period_u, u0)
        } else {
            (false, period_v, v0)
        };
        // A cut for a winding boundary has to pass through one existing
        // boundary vertex of every winding loop; otherwise it would split a
        // boundary edge that the neighbouring face shares.
        let axis_of = |uv: (f64, f64)| if axis_u { uv.0 } else { uv.1 };
        let tolerance = 1e-6 * period;
        let offset = |value: f64| (value - low).rem_euclid(period);
        let mut candidates: Vec<f64> = Vec::new();
        for ring in loops {
            if ring.len() < 2 {
                continue;
            }
            let coords = ring
                .iter()
                .map(|id| axis_of(located[id]))
                .collect::<Vec<_>>();
            let mut total = 0.0;
            for k in 0..coords.len() {
                total += turn_by(coords[k], coords[(k + 1) % coords.len()], period);
            }
            let winding = (total / period).round() as i64;
            if winding == 0 {
                continue;
            }
            if winding.abs() != 1 {
                return Err("a B-spline face boundary winds more than once round its surface");
            }
            let mut offsets = coords.iter().map(|&c| offset(c)).collect::<Vec<_>>();
            offsets.sort_by(|a, b| a.total_cmp(b));
            offsets.dedup_by(|a, b| (*a - *b).abs() <= tolerance);
            if candidates.is_empty() {
                candidates = offsets;
            } else {
                candidates.retain(|&c| {
                    offsets.iter().any(|&o| {
                        let d = (o - c).abs();
                        d.min(period - d) <= tolerance
                    })
                });
            }
            if candidates.is_empty() {
                return Err("a winding B-spline face has no vertex its loops share at a cut");
            }
        }
        if candidates.is_empty() {
            return Err("a B-spline face has a boundary that winds without a cut vertex");
        }
        // Prefer the surface's own seam (offset zero) when it is a candidate.
        let chosen = candidates
            .iter()
            .copied()
            .min_by(|a, b| {
                let da = a.min(period - a);
                let db = b.min(period - b);
                da.total_cmp(&db)
            })
            .unwrap_or_else(|| candidates[0]);
        let offset_cut = if (chosen - period).abs() <= tolerance || chosen <= tolerance {
            0.0
        } else {
            chosen
        };
        let cut = low + offset_cut;
        let cut_u = if axis_u {
            Some((cut, period_u))
        } else {
            gap_cut(closed_u, &spans_u, u0, period_u).map(|c| (c, period_u))
        };
        let cut_v = if axis_u {
            gap_cut(closed_v, &spans_v, v0, period_v).map(|c| (c, period_v))
        } else {
            Some((cut, period_v))
        };
        return Ok(TorusPlan::PeriodicCut {
            chart: Chart::Params {
                cut_u,
                cut_v,
                su,
                sv,
            },
            axis_u,
            cut,
            period,
            axis_scale: if axis_u { su } else { sv },
        });
    }
    let cut_u = gap_cut(closed_u, &spans_u, u0, period_u);
    let cut_v = gap_cut(closed_v, &spans_v, v0, period_v);
    Ok(TorusPlan::Chart(Chart::Params {
        cut_u: cut_u.map(|c| (c, period_u)),
        cut_v: cut_v.map(|c| (c, period_v)),
        su,
        sv,
    }))
}

/// The unit normal of the surface at (or nearest to) a point.
fn normal_at(surface: &FaceSurface, p: Vec3) -> Option<Vec3> {
    let q = surface.project_point(p).ok()?;
    let (_, du, dv) = surface.d1(q.u, q.v).ok()?;
    du.cross(dv).normalized()
}

/// The signed shortest turn from `a` to `b` in a direction with period `period`.
fn turn_by(a: f64, b: f64, period: f64) -> f64 {
    (b - a + 0.5 * period).rem_euclid(period) - 0.5 * period
}

/// The midways of the stretches of a period that no segment covers, the
/// widest first.
fn gaps_with(spans: &[(f64, f64)], period: f64) -> Vec<f64> {
    let mut pieces: Vec<(f64, f64)> = Vec::with_capacity(spans.len() + 1);
    for &(a, b) in spans {
        let d = turn_by(a, b, period);
        let low = if d < 0.0 { b } else { a }.rem_euclid(period);
        let high = low + d.abs();
        if high > period {
            pieces.push((low, period));
            pieces.push((0.0, high - period));
        } else {
            pieces.push((low, high));
        }
    }
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(&(first, _)) = pieces.first() else {
        return Vec::new();
    };
    let mut reach = first;
    let mut found: Vec<(f64, f64)> = Vec::new();
    for &(low, high) in &pieces {
        if low > reach {
            found.push((low - reach, 0.5 * (low + reach)));
        }
        reach = reach.max(high);
    }
    let around = first + period - reach;
    found.push((around, reach + 0.5 * around));
    found.retain(|&(width, _)| width > 1e-7 * period);
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().map(|(_, middle)| middle).collect()
}

/// The midways of the stretches of a full turn that no segment covers.
fn gaps(spans: &[(f64, f64)]) -> Vec<f64> {
    gaps_with(spans, TAU)
}

fn polar_chart(
    surface: &FaceSurface,
    segments: &[(u32, u32)],
    points: &[Vec3],
    swap: bool,
    cut: Option<f64>,
) -> Result<(Chart, Option<Vec3>), Failure> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for &(a, _) in segments {
        let (u, v) = parameters(surface, points[a as usize])?;
        let mut w = if swap { u } else { v };
        if let Some(from) = cut {
            w = wrap_from(w, from);
        }
        low = low.min(w);
        high = high.max(w);
    }
    let ring = |k_max: f64| {
        let span = high - low;
        Radial::Ring {
            mid: 0.5 * (low + high),
            k: if span > 0.0 {
                k_max.min(0.7 / span)
            } else {
                k_max
            },
        }
    };
    let radial = match surface {
        FaceSurface::Cylinder(c) => ring(1.0 / c.radius()),
        FaceSurface::Cone(cone) => {
            let (r0, half) = cone.shape();
            let apex = -r0 / half.sin();
            let far = if (high - apex).abs() > (low - apex).abs() {
                high
            } else {
                low
            };
            let sign = if far >= apex { 1.0 } else { -1.0 };
            // A face whose boundary goes round the axis once in total has the
            // apex inside it; a band goes round once each way and does not.
            let mut winding = 0.0;
            let mut touches = false;
            let scale = (far - apex).abs();
            for &(a, b) in segments {
                let (ua, va) = parameters(surface, points[a as usize])?;
                let (ub, vb) = parameters(surface, points[b as usize])?;
                if (va - apex).abs() <= 1e-7 * scale || (vb - apex).abs() <= 1e-7 * scale {
                    touches = true;
                } else {
                    winding += turn(ua, ub);
                }
            }
            let disk = Radial::Disk { apex, sign, scale };
            if touches {
                return Ok((
                    Chart::Polar {
                        swap,
                        cut,
                        radial: disk,
                    },
                    None,
                ));
            }
            if winding.abs() > PI {
                let tip = surface
                    .point(0.0, apex)
                    .map_err(|_| "a cone apex could not be evaluated")?;
                return Ok((
                    Chart::Polar {
                        swap,
                        cut,
                        radial: disk,
                    },
                    Some(tip),
                ));
            }
            disk
        }
        _ => ring(f64::INFINITY),
    };
    Ok((Chart::Polar { swap, cut, radial }, None))
}

fn sphere_chart(
    face: &Face,
    centre: Vec3,
    radius: f64,
    loops: &[Vec<u32>],
    points: &[Vec3],
) -> Result<Chart, Failure> {
    let mut boundary = Vec::new();
    for ring in loops {
        for &id in ring {
            if let Some(d) = (points[id as usize] - centre).normalized() {
                boundary.push(d);
            }
        }
    }
    // Poles to project from, the ones farthest from the boundary first.
    let count = 400;
    let golden = PI * (3.0 - 5.0_f64.sqrt());
    let mut candidates: Vec<(f64, Vec3)> = (0..count)
        .map(|i| {
            let z = 1.0 - (2.0 * i as f64 + 1.0) / count as f64;
            let r = (1.0 - z * z).sqrt();
            let a = golden * i as f64;
            let d = Vec3::new(r * a.cos(), r * a.sin(), z);
            let nearest = boundary.iter().fold(-1.0_f64, |best, b| best.max(b.dot(d)));
            (nearest, d)
        })
        .collect();
    // A small hole may hold none of the spread-out candidates, so also try
    // the middle of each loop, on both sides of the sphere.
    for ring in loops {
        let mut sum = Vec3::ZERO;
        for &id in ring {
            sum = sum + (points[id as usize] - centre);
        }
        if let Some(d) = sum.normalized() {
            for d in [d, -d] {
                let nearest = boundary.iter().fold(-1.0_f64, |best, b| best.max(b.dot(d)));
                candidates.push((nearest, d));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let want = if face.same_sense { 1.0 } else { -1.0 };
    for (nearest, pole) in candidates {
        if nearest > 1.0 - 1e-10 {
            break;
        }
        let helper = if pole.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        let Some(x) = helper.cross(pole).normalized() else {
            continue;
        };
        // `x cross y = -pole`: counter-clockwise in the chart is
        // counter-clockwise seen from outside the sphere.
        let y = x.cross(pole);
        let chart = Chart::Stereo {
            centre,
            radius,
            x,
            y,
            pole,
        };
        let mut area = 0.0;
        for ring in loops {
            for (k, &id) in ring.iter().enumerate() {
                let a = (points[id as usize] - centre) * (1.0 / radius);
                let b = (points[ring[(k + 1) % ring.len()] as usize] - centre) * (1.0 / radius);
                let (ka, kb) = (1.0 / (1.0 - a.dot(pole)), 1.0 / (1.0 - b.dot(pole)));
                area += ka * kb * (a.dot(x) * b.dot(y) - b.dot(x) * a.dot(y));
            }
        }
        // With the pole outside the face the face is the bounded side, so its
        // boundary encloses a positive area.
        if area * want > 0.0 {
            return Ok(chart);
        }
    }
    Err("no point outside a spherical face was found to flatten it from")
}

/// What a torus or B-spline face needs before it can be laid flat.
enum TorusPlan {
    Chart(Chart),
    /// The face wraps the torus both ways: it has to be cut open first.
    CutOpen {
        cut_u: f64,
        cut_v: f64,
    },
    /// A B-spline face whose boundary winds round one closed direction: laid
    /// out on a strip cut along a line through a boundary vertex, with the seam
    /// on both sides welded to the same mesh vertices.
    PeriodicCut {
        chart: Chart,
        axis_u: bool,
        cut: f64,
        period: f64,
        axis_scale: f64,
    },
}

/// Plan a cylinder or cone face as a flat strip when its boundary allows it.
/// A face whose boundary does not wind round the axis is cut in a gap between
/// boundary angles; one whose boundary winds round (a full barrel or a band)
/// is cut through a vertex all its winding loops share, like a closed B-spline
/// face. Returns `None` when the boundary is too irregular for a strip, and
/// the caller keeps the polar ring chart.
fn developable_plan(
    face: &Face,
    loops: &[Vec<u32>],
    points: &[Vec3],
) -> Result<Option<TorusPlan>, Failure> {
    let scale = match &face.surface {
        FaceSurface::Cylinder(c) => c.radius(),
        FaceSurface::Cone(cone) => {
            let (r0, half) = cone.shape();
            let apex = -r0 / half.sin();
            let mut sum = 0.0;
            let mut count = 0_usize;
            for ring in loops {
                for &id in ring {
                    let (_, w) = parameters(&face.surface, points[id as usize])?;
                    let radius = ((w - apex) * half.sin()).abs();
                    sum += radius;
                    count += 1;
                }
            }
            if count == 0 {
                return Ok(None);
            }
            sum / count as f64
        }
        _ => return Ok(None),
    };
    if !(scale.is_finite() && scale > 0.0) {
        return Ok(None);
    }
    let mut rings: Vec<(Vec<f64>, i64)> = Vec::with_capacity(loops.len());
    let mut winding_count = 0_usize;
    let mut widest_turn = 0.0_f64;
    let (mut lowest, mut highest) = (f64::INFINITY, f64::NEG_INFINITY);
    for ring in loops {
        if ring.len() < 2 {
            return Ok(None);
        }
        let mut coords = Vec::with_capacity(ring.len());
        for &id in ring {
            let (u, v) = parameters(&face.surface, points[id as usize])?;
            coords.push(u);
            lowest = lowest.min(v);
            highest = highest.max(v);
        }
        let mut total = 0.0;
        for k in 0..coords.len() {
            let turn = turn_by(coords[k], coords[(k + 1) % coords.len()], TAU);
            widest_turn = widest_turn.max(turn.abs());
            total += turn;
        }
        let winding = (total / TAU).round() as i64;
        if winding != 0 {
            if winding.abs() != 1 {
                return Ok(None);
            }
            winding_count += 1;
        }
        rings.push((coords, winding));
    }
    // On a true-to-scale strip of a long thin face, one point off the regular
    // rows has every column nearby inside its empty circle: Delaunay joins it
    // across the bend, and the splits that repair that spread over the whole
    // length until the triangles are as short as they are wide (millions on a
    // 1 m wire). The surface is straight that way, so such a strip is shortened
    // until `ROW_LIMIT` rows make cells twice as tall as they are wide.
    let across = scale * widest_turn;
    let height = highest - lowest;
    let along = if across > 0.0 && height > ROW_LIMIT * QUALITY_FACTOR * across {
        2.0 * ROW_LIMIT * across / height
    } else {
        1.0
    };
    if winding_count == 0 {
        // Cut in the widest gap between the boundary angles.
        let mut angles: Vec<f64> = rings
            .iter()
            .flat_map(|(coords, _)| coords.iter().map(|&u| u.rem_euclid(TAU)))
            .collect();
        angles.sort_by(|a, b| a.total_cmp(b));
        angles.dedup_by(|a, b| (*a - *b).abs() <= 1e-12);
        if angles.is_empty() {
            return Ok(None);
        }
        let mut gap = -1.0;
        let mut cut = 0.0;
        for k in 0..angles.len() {
            let a = angles[k];
            let b = if k + 1 < angles.len() {
                angles[k + 1]
            } else {
                angles[0] + TAU
            };
            if b - a > gap {
                gap = b - a;
                cut = 0.5 * (a + b);
            }
        }
        if gap < 1e-6 {
            return Ok(None);
        }
        // A patch that winds up and back down the cylinder (a helical band)
        // covers every angle while its boundary as a whole winds zero times.
        // Opening it along one meridian would tear an edge across the strip;
        // leave it to the polar ring chart, which separates the seam by height.
        for (coords, _) in &rings {
            let n = coords.len();
            for k in 0..n {
                let a = wrap_from(coords[k], cut);
                let b = wrap_from(coords[(k + 1) % n], cut);
                if (b - a).abs() > PI {
                    return Ok(None);
                }
            }
        }
        return Ok(Some(TorusPlan::Chart(Chart::Developable {
            cut_u: cut,
            su: scale,
            cut_v: None,
            sv: along,
        })));
    }
    if winding_count != rings.len() || rings.len() != 2 {
        return Ok(None);
    }
    let tolerance = 1e-6 * TAU;
    let offset = |value: f64| (value + PI).rem_euclid(TAU);
    let mut candidates: Vec<f64> = Vec::new();
    for (coords, _) in &rings {
        let mut offsets = coords.iter().map(|&c| offset(c)).collect::<Vec<_>>();
        offsets.sort_by(|a, b| a.total_cmp(b));
        offsets.dedup_by(|a, b| (*a - *b).abs() <= tolerance);
        if candidates.is_empty() {
            candidates = offsets;
        } else {
            candidates.retain(|&c| {
                offsets.iter().any(|&o| {
                    let d = (o - c).abs();
                    d.min(TAU - d) <= tolerance
                })
            });
        }
        if candidates.is_empty() {
            return Ok(None);
        }
    }
    let chosen = candidates
        .iter()
        .copied()
        .min_by(|a, b| {
            let da = a.min(TAU - a);
            let db = b.min(TAU - b);
            da.total_cmp(&db)
        })
        .unwrap_or(0.0);
    let cut = -PI + chosen;
    Ok(Some(TorusPlan::PeriodicCut {
        chart: Chart::Developable {
            cut_u: cut,
            su: scale,
            cut_v: None,
            sv: along,
        },
        axis_u: true,
        cut,
        period: TAU,
        axis_scale: scale,
    }))
}

fn torus_plan(
    face: &Face,
    torus: &Torus,
    loops: &[Vec<u32>],
    points: &[Vec3],
) -> Result<TorusPlan, Failure> {
    let surface = &face.surface;
    let (major, minor) = torus.radii();
    let sense = if face.same_sense { 1.0 } else { -1.0 };
    let mut spans_u = Vec::new();
    let mut spans_v = Vec::new();
    let mut around_u: Vec<(i64, f64)> = Vec::new();
    let mut around_v: Vec<(i64, f64)> = Vec::new();
    let mut area = 0.0;
    let mut rings = Vec::new();
    for ring in loops {
        let uv = ring
            .iter()
            .map(|&id| parameters(surface, points[id as usize]))
            .collect::<Result<Vec<_>, _>>()?;
        let Some(&(mut u, mut v)) = uv.first() else {
            continue;
        };
        let start = (u, v);
        for k in 0..uv.len() {
            let (a, b) = (uv[k], uv[(k + 1) % uv.len()]);
            spans_u.push((a.0, b.0));
            spans_v.push((a.1, b.1));
            let (du, dv) = (turn(a.0, b.0), turn(a.1, b.1));
            let (pu, pv) = (u - start.0, v - start.1);
            area += pu * (pv + dv) - (pu + du) * pv;
            u += du;
            v += dv;
        }
        let wu = ((u - start.0) / TAU).round() as i64;
        let wv = ((v - start.1) / TAU).round() as i64;
        match (wu, wv) {
            (0, 0) => {}
            (w, 0) => around_u.push((w, start.1)),
            (0, w) => around_v.push((w, start.0)),
            _ => return Err("a torus face has a boundary that winds both ways at once"),
        }
        rings.push(uv);
    }
    let gaps_u = gaps(&spans_u);
    let gaps_v = gaps(&spans_v);
    let gap_u = gaps_u.first().copied();
    let gap_v = gaps_v.first().copied();
    // Two circles split a torus into two bands, and either could be opened up
    // and filled. The face is the one its boundary goes round anticlockwise.
    let band = |cuts: &[f64], swap: bool| {
        cuts.iter().copied().find(|&cut| {
            let mut area = 0.0;
            for uv in &rings {
                for (k, &a) in uv.iter().enumerate() {
                    let b = uv[(k + 1) % uv.len()];
                    let (a, b, sign) = if swap {
                        ((a.1, a.0), (b.1, b.0), 1.0)
                    } else {
                        (a, b, -1.0)
                    };
                    let w = wrap_from(a.1, cut);
                    let step = turn(a.1, b.1);
                    area += sign * (w + 0.5 * step) * turn(a.0, b.0);
                }
            }
            area * sense > 0.0
        })
    };
    match (around_u.is_empty(), around_v.is_empty()) {
        (true, true) => {
            let (Some(cut_u), Some(cut_v)) = (gap_u, gap_v) else {
                return Err("the holes of a torus face leave no line to cut it along");
            };
            if area * sense > 0.0 {
                Ok(TorusPlan::Chart(Chart::Torus {
                    cut_u,
                    cut_v,
                    su: major,
                    sv: minor,
                }))
            } else {
                Ok(TorusPlan::CutOpen { cut_u, cut_v })
            }
        }
        (false, true) => {
            let cut = band(&gaps_v, false).ok_or("a torus band has no line to open it along")?;
            // A band that wraps the axis (a ring cut from the tube, or most of
            // the tube) unrolls to a strip, just as a cylinder does: the axis
            // angle times the major radius against the tube angle times the
            // minor radius. Unlike a polar ring it stays close to isometric.
            // It needs a cut along an angle where every boundary loop has a
            // vertex; otherwise fall back to the polar chart.
            let tolerance = 1e-6 * TAU;
            let mut cut_u = None;
            if let Some(first) = rings.first() {
                'candidates: for &(u, _) in first {
                    let u = u.rem_euclid(TAU);
                    let at = if u <= tolerance || TAU - u <= tolerance {
                        0.0
                    } else {
                        u
                    };
                    for ring in rings.iter().skip(1) {
                        let shares = ring.iter().any(|&(v, _)| {
                            let v = v.rem_euclid(TAU);
                            let d = (v - at).abs();
                            d.min(TAU - d) <= tolerance
                        });
                        if !shares {
                            continue 'candidates;
                        }
                    }
                    cut_u = Some(at);
                    break;
                }
            }
            if let Some(cut_u) = cut_u {
                Ok(TorusPlan::PeriodicCut {
                    chart: Chart::Developable {
                        cut_u,
                        su: major,
                        cut_v: Some(cut),
                        sv: minor,
                    },
                    axis_u: true,
                    cut: cut_u,
                    period: TAU,
                    axis_scale: major,
                })
            } else {
                Ok(TorusPlan::Chart(Chart::Polar {
                    swap: false,
                    cut: Some(cut),
                    radial: Radial::Ring { mid: 0.0, k: 1.0 },
                }))
            }
        }
        (true, false) => {
            let cut = band(&gaps_u, true).ok_or("a torus band has no line to open it along")?;
            // The other kind of band wraps the tube: the elbow of a swept
            // pipe, for instance. It also unrolls to a strip, with the tube
            // angle welded shut along a cut through a vertex every boundary
            // loop shares, and the open angle unfolded from the gap where the
            // face is not.
            let tolerance = 1e-6 * TAU;
            let mut cut_v = None;
            if let Some(first) = rings.first() {
                'candidates: for &(_, v) in first {
                    let v = v.rem_euclid(TAU);
                    let at = if v <= tolerance || TAU - v <= tolerance {
                        0.0
                    } else {
                        v
                    };
                    for ring in rings.iter().skip(1) {
                        let shares = ring.iter().any(|&(_, w)| {
                            let w = w.rem_euclid(TAU);
                            let d = (w - at).abs();
                            d.min(TAU - d) <= tolerance
                        });
                        if !shares {
                            continue 'candidates;
                        }
                    }
                    cut_v = Some(at);
                    break;
                }
            }
            if let Some(cut_v) = cut_v {
                Ok(TorusPlan::PeriodicCut {
                    chart: Chart::Developable {
                        cut_u: cut,
                        su: major,
                        cut_v: Some(cut_v),
                        sv: minor,
                    },
                    axis_u: false,
                    cut: cut_v,
                    period: TAU,
                    axis_scale: minor,
                })
            } else {
                Ok(TorusPlan::Chart(Chart::Polar {
                    swap: true,
                    cut: Some(cut),
                    radial: Radial::Ring { mid: 0.0, k: 1.0 },
                }))
            }
        }
        (false, false) => Err("a torus face wraps both ways"),
    }
}

/// One period of parameter values: an even grid plus the critical values
/// where a world coordinate of the surface peaks. Sorted and deduplicated in
/// `[0, period)`, so the closed grid still joins its last row to its first.
fn period_grid(count: usize, period: f64, critical: impl IntoIterator<Item = f64>) -> Vec<f64> {
    let mut values: Vec<f64> = (0..count)
        .map(|i| period * i as f64 / count as f64)
        .collect();
    for value in critical {
        if value.is_finite() {
            values.push(value.rem_euclid(period));
        }
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f64> = Vec::with_capacity(values.len());
    for value in values {
        if let Some(last) = out.last() {
            if (value - *last).abs() <= 1e-12 * (1.0 + value.abs()) {
                continue;
            }
        }
        out.push(value);
    }
    // A critical value that rounded to just below `period` duplicates zero.
    if out.len() > 1 {
        let first = out[0];
        let last = *out.last().unwrap_or(&first);
        if (last - period - first).abs() <= 1e-12 * (1.0 + last.abs()) {
            out.pop();
        }
    }
    out
}

/// An even grid over one period with critical values merged in. A critical
/// value close to an even sample replaces it instead of sitting beside it,
/// which would leave a nearly zero chord in the mesh. Zero is kept as the
/// seam corner.
fn cut_stops(count: usize, critical: Vec<f64>) -> Vec<f64> {
    let step = TAU / count as f64;
    let mut stops: Vec<f64> = (0..count).map(|i| step * i as f64).collect();
    for value in critical {
        if !value.is_finite() {
            continue;
        }
        let value = value.rem_euclid(TAU);
        if value <= 1e-9 || TAU - value <= 1e-9 {
            continue;
        }
        if stops.iter().any(|&s| (s - value).abs() <= 1e-9) {
            continue;
        }
        let nearest = stops
            .iter()
            .enumerate()
            .min_by(|a, b| (*a.1 - value).abs().total_cmp(&(*b.1 - value).abs()))
            .map_or(0, |(index, _)| index);
        if nearest != 0 && (stops[nearest] - value).abs() <= 0.5 * step {
            stops[nearest] = value;
        } else {
            stops.push(value);
        }
    }
    stops.sort_by(|a, b| a.total_cmp(b));
    stops.dedup_by(|a, b| (*a - *b).abs() <= 1e-9);
    stops
}

/// A closed grid over a whole sphere or torus, which has no boundary at all.
fn whole(face: &Face, out: &mut Builder<'_>, options: &MeshOptions) -> Result<(), Failure> {
    let mut triangles = Vec::new();
    let at = |u: f64, v: f64| {
        face.surface
            .point(u, v)
            .map_err(|_| "a surface point could not be evaluated")
    };
    // A grid edge across one quad joins a step in each parameter direction, so
    // each direction's chord is held to `max_edge / sqrt(2)` and the diagonal
    // of the quad stays within `max_edge`.
    let grid_edge = options
        .max_edge
        .map(|limit| limit / std::f64::consts::SQRT_2);
    match &face.surface {
        FaceSurface::Sphere(sphere) => {
            let n = circle_segments_with(
                sphere.radius(),
                WHOLE_FRACTION * options.deflection,
                options.angle,
                grid_edge,
            )
            .div_ceil(4)
            .saturating_mul(4);
            let rings = n.div_ceil(2).max(4);
            let rings = if rings % 2 == 0 { rings } else { rings + 1 };
            if n.saturating_mul(rings) > POINT_LIMIT {
                return Err(TOO_MANY);
            }
            let radius = sphere.radius();
            let center = sphere.frame().origin();
            // World-aligned latitude and longitude: both poles, the equator
            // and the four cardinal meridians are grid lines, so the mesh
            // reaches the exact bounding box of the sphere in every axis.
            let world = |u: f64, v: f64| {
                let (sin_u, cos_u) = u.sin_cos();
                let (sin_v, cos_v) = v.sin_cos();
                Ok::<Vec3, Failure>(
                    center
                        + Vec3::new(
                            radius * cos_v * cos_u,
                            radius * cos_v * sin_u,
                            radius * sin_v,
                        ),
                )
            };
            let south = out.add(world(0.0, -0.5 * PI)?)?;
            let first = out.points.len() as u32;
            for j in 1..rings {
                let v = -0.5 * PI + PI * j as f64 / rings as f64;
                for i in 0..n {
                    out.add(world(TAU * i as f64 / n as f64, v)?)?;
                }
            }
            let north = out.add(world(0.0, 0.5 * PI)?)?;
            let id = |i: usize, j: usize| first + ((j - 1) * n + i % n) as u32;
            for i in 0..n {
                triangles.push([south, id(i + 1, 1), id(i, 1)]);
                triangles.push([north, id(i, rings - 1), id(i + 1, rings - 1)]);
                for j in 1..rings - 1 {
                    triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
                    triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
                }
            }
            let _ = at;
        }
        FaceSurface::Torus(torus) => {
            let (major, minor) = torus.radii();
            if minor >= major {
                return Err("a torus whose tube reaches its axis crosses itself");
            }
            let nu = circle_segments_with(
                major + minor,
                WHOLE_FRACTION * options.deflection,
                options.angle,
                grid_edge,
            )
            .div_ceil(4)
            .saturating_mul(4);
            let nv = circle_segments_with(
                minor,
                WHOLE_FRACTION * options.deflection,
                options.angle,
                grid_edge,
            )
            .div_ceil(4)
            .saturating_mul(4);
            if nu.saturating_mul(nv) > POINT_LIMIT {
                return Err(TOO_MANY);
            }
            let frame = torus.frame();
            let (ex, ey, ez) = (frame.x(), frame.y(), frame.z());
            let mut crit_u = Vec::new();
            let mut crit_v = Vec::new();
            for axis in 0..3 {
                let pick = |v: Vec3| match axis {
                    0 => v.x,
                    1 => v.y,
                    _ => v.z,
                };
                let (xa, ya, za) = (pick(ex), pick(ey), pick(ez));
                let across = xa.hypot(ya);
                if across > 0.0 {
                    let turn = ya.atan2(xa);
                    crit_u.push(turn);
                    crit_u.push(turn + PI);
                }
                if across > 0.0 || za != 0.0 {
                    let base = za.atan2(across);
                    crit_v.push(base);
                    crit_v.push(base + PI);
                }
            }
            let us = period_grid(nu, TAU, crit_u);
            let vs = period_grid(nv, TAU, crit_v);
            if us.len().saturating_mul(vs.len()) > POINT_LIMIT {
                return Err(TOO_MANY);
            }
            let (lu, lv) = (us.len(), vs.len());
            let first = out.points.len() as u32;
            for &v in &vs {
                for &u in &us {
                    out.add(at(u, v)?)?;
                }
            }
            let id = |i: usize, j: usize| first + ((j % lv) * lu + i % lu) as u32;
            for i in 0..lu {
                for j in 0..lv {
                    triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
                    triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
                }
            }
        }
        _ => {
            return Err(match &face.surface {
                FaceSurface::Plane(_) => "a plane face has no boundary segments to fill",
                FaceSurface::Cylinder(_) => "a cylinder face has no boundary segments to fill",
                FaceSurface::Cone(_) => "a cone face has no boundary segments to fill",
                FaceSurface::BSpline(_) => "a B-spline face has no boundary segments to fill",
                FaceSurface::Sphere(_) | FaceSurface::Torus(_) => {
                    "a closed surface face with no boundary could not be filled"
                }
            });
        }
    }
    for mut t in triangles {
        if !face.same_sense {
            t.swap(1, 2);
        }
        out.triangles.push(t);
    }
    Ok(())
}

/// Parameters inside a curved face where a world coordinate of the surface
/// reaches an exact extreme. The boundary edges already carry their own
/// extremes; these are the points in the face's interior, such as the top of
/// a spherical cap or the widest point of a drilled ball. The exact bounds in
/// `kern_topo` include the same points, so the mesh has to include them too.
fn critical_parameters(face: &Face) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    match &face.surface {
        FaceSurface::Sphere(sphere) => {
            let frame = sphere.frame();
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                for sign in [-1.0, 1.0] {
                    let d = axis * sign;
                    let dz = d.dot(frame.z()).clamp(-1.0, 1.0);
                    let dx = d.dot(frame.x());
                    let dy = d.dot(frame.y());
                    let v = dz.asin();
                    let u = if dx == 0.0 && dy == 0.0 {
                        0.0
                    } else {
                        dy.atan2(dx)
                    };
                    if kern_topo::face_domain_contains(face, u, v) {
                        out.push((u, v));
                    }
                }
            }
        }
        FaceSurface::Torus(torus) => {
            let frame = torus.frame();
            let ex = frame.x();
            let ey = frame.y();
            let ez = frame.z();
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                let (xa, ya, za) = (ex.dot(axis), ey.dot(axis), ez.dot(axis));
                let across = xa.hypot(ya);
                let turn = ya.atan2(xa);
                for u in [turn, turn + PI] {
                    let towards = xa * u.cos() + ya * u.sin();
                    let base = za.atan2(towards);
                    for v in [base, base + PI] {
                        if kern_topo::face_domain_contains(face, u, v) {
                            out.push((u, v));
                        }
                    }
                }
                let _ = across;
            }
        }
        FaceSurface::Cone(cone) => {
            let (radius, half_angle) = cone.shape();
            let sin_angle = half_angle.sin();
            if sin_angle != 0.0 {
                let apex = -radius / sin_angle;
                for u in [0.0, PI] {
                    if kern_topo::face_domain_contains(face, u, apex) {
                        out.push((u, apex));
                    }
                }
            }
        }
        FaceSurface::BSpline(surface) => {
            out.extend(kern_topo::bspline_extreme_parameters(face));
            if let Ok(points) = surface.coordinate_critical_points() {
                for (u, v) in points {
                    if kern_topo::face_domain_contains(face, u, v) {
                        out.push((u, v));
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// Flat boundary points, their mesh vertex ids, constrained boundary edges and
/// the number of constrained edges that make up the cut seam.
type PeriodicBoundary = (Vec<(f64, f64)>, Vec<u32>, Vec<(usize, usize)>, usize);

/// Lay out a B-spline face that winds round one closed direction on a flat
/// strip. The boundary loops are unwrapped from a cut through a vertex they
/// all share; the cut seam is sampled on the surface and walked once on each
/// side of the strip, both sides using the same mesh vertices, so the welded
/// mesh closes across the seam.
#[allow(clippy::too_many_arguments)]
fn periodic_cut_boundary(
    face: &Face,
    chart: &Chart,
    axis_u: bool,
    cut: f64,
    period: f64,
    axis_scale: f64,
    spacing: Option<f64>,
    loops: &[Vec<u32>],
    params: &BTreeMap<u32, (f64, f64)>,
    out: &mut Builder<'_>,
    options: &MeshOptions,
) -> Result<PeriodicBoundary, Failure> {
    let surface = &face.surface;
    let tolerance = 1e-6 * period;
    // Flat coordinates of a point on the cut axis at parameter `axis_coord`.
    let pair = |axis_coord: f64, open_coord: f64| {
        let axis_flat = axis_scale * axis_coord;
        if axis_u {
            (axis_flat, open_coord)
        } else {
            (open_coord, axis_flat)
        }
    };
    // Flat coordinates already scaled by the chart.
    let orient = |x: f64, y: f64| if axis_u { (x, y) } else { (y, x) };
    let axis_of = |uv: (f64, f64)| if axis_u { uv.0 } else { uv.1 };
    let at_cut = |value: f64| {
        let w = (value - cut).rem_euclid(period);
        w <= tolerance || period - w <= tolerance
    };
    let mut flat: Vec<(f64, f64)> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    let mut fixed: Vec<(usize, usize)> = Vec::new();
    let mut located: BTreeMap<u32, usize> = BTreeMap::new();
    // Cut vertices have two places on the strip, left and right, with one id.
    let mut cut_vertices: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    let mut cut_points: Vec<(f64, usize, usize)> = Vec::new();
    let spot_of = |id: u32, p: Vec3| chart.vertex_to_flat(surface, p, params.get(&id));
    let open_of = |id: u32, p: Vec3| -> Result<f64, Failure> {
        let f = spot_of(id, p)?;
        Ok(if axis_u { f.1 } else { f.0 })
    };
    for ring in loops {
        let n = ring.len();
        if n < 2 {
            continue;
        }
        let coords = ring
            .iter()
            .map(|id| match params.get(id) {
                Some(&uv) => Ok(axis_of(uv)),
                None => parameters(surface, out.points[*id as usize]).map(axis_of),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut total = 0.0;
        for k in 0..n {
            total += turn_by(coords[k], coords[(k + 1) % n], period);
        }
        let winding = (total / period).round() as i64;
        if winding == 0 {
            let mut ring_flat = Vec::with_capacity(n);
            let mut closed = Vec::with_capacity(n);
            for &id in ring {
                let point = out.points[id as usize];
                let spot = spot_of(id, point)?;
                closed.push(orient(spot.0, spot.1));
                let index = if let Some(&index) = located.get(&id) {
                    index
                } else {
                    let index = flat.len();
                    flat.push(spot);
                    ids.push(id);
                    located.insert(id, index);
                    index
                };
                ring_flat.push(index);
            }
            let axis_flat = |spot: (f64, f64)| if axis_u { spot.0 } else { spot.1 };
            for k in 0..n {
                let a = closed[k];
                let b = closed[(k + 1) % n];
                if (axis_flat(a) - axis_flat(b)).abs() > 0.5 * period * axis_scale {
                    return Err("a B-spline face boundary crosses its cut");
                }
                fixed.push((ring_flat[k], ring_flat[(k + 1) % n]));
            }
            continue;
        }
        if winding.abs() != 1 {
            return Err("a B-spline face boundary winds more than once round its surface");
        }
        let k0 = (0..n)
            .find(|&k| at_cut(coords[k]))
            .ok_or("a winding B-spline boundary has no vertex at its cut")?;
        let opens = ring
            .iter()
            .map(|&id| open_of(id, out.points[id as usize]))
            .collect::<Result<Vec<_>, _>>()?;
        let mut order = Vec::with_capacity(n);
        let mut w = Vec::with_capacity(n);
        for j in 0..n {
            let k = (k0 + j) % n;
            order.push(k);
            if j == 0 {
                w.push(cut);
            } else {
                let prev = k0 + j - 1;
                w.push(w[j - 1] + turn_by(coords[prev % n], coords[k], period));
            }
        }
        let tail = (k0 + n - 1) % n;
        let end = w[n - 1] + turn_by(coords[tail], coords[k0], period);
        let sign = (end - cut) / period;
        if (sign - sign.round()).abs() > 1e-6 || sign.round() == 0.0 {
            return Err("a winding B-spline boundary did not close after one turn");
        }
        let sign = sign.round() as i64;
        if sign < 0 {
            for value in &mut w {
                *value += period;
            }
        }
        let first_id = ring[order[0]];
        let first_open = opens[order[0]];
        let (start_copy, end_copy) = if let Some(&(left, right)) = cut_vertices.get(&first_id) {
            (left, right)
        } else {
            let left = flat.len();
            flat.push(pair(cut, first_open));
            ids.push(first_id);
            let right = flat.len();
            flat.push(pair(cut + period, first_open));
            ids.push(first_id);
            cut_vertices.insert(first_id, (left, right));
            cut_points.push((first_open, left, right));
            (left, right)
        };
        let (mut prev_idx, end_idx) = if sign > 0 {
            (start_copy, end_copy)
        } else {
            (end_copy, start_copy)
        };
        for j in 1..n {
            let k = order[j];
            let id = ring[k];
            let open = opens[k];
            let index = if let Some(&(left, right)) = cut_vertices.get(&id) {
                let wj = w[j];
                if (wj - cut).abs() <= (wj - (cut + period)).abs() {
                    left
                } else {
                    right
                }
            } else if let Some(&index) = located.get(&id) {
                index
            } else if at_cut(coords[k]) {
                let left = flat.len();
                flat.push(pair(cut, open));
                ids.push(id);
                let right = flat.len();
                flat.push(pair(cut + period, open));
                ids.push(id);
                cut_vertices.insert(id, (left, right));
                cut_points.push((open, left, right));
                if (w[j] - cut).abs() <= (w[j] - (cut + period)).abs() {
                    left
                } else {
                    right
                }
            } else {
                let index = flat.len();
                flat.push(pair(w[j], open));
                ids.push(id);
                located.insert(id, index);
                index
            };
            fixed.push((prev_idx, index));
            prev_idx = index;
        }
        fixed.push((prev_idx, end_idx));
    }
    if cut_points.len() != 2 {
        return Err("a winding B-spline face does not have exactly two boundary loops at its cut");
    }
    cut_points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (open_low, left_low, right_low) = cut_points[0];
    let (open_high, left_high, right_high) = cut_points[1];
    if open_low.is_nan() || open_high.is_nan() || open_high <= open_low {
        return Err("the two boundary loops of a winding B-spline face meet at its cut");
    }
    let surface_point = |t: f64| chart.lift(surface, pair(cut, t));
    let mut stops = vec![open_low, open_high];
    // A world extreme that lies on the cut seam (such as the widest point of
    // a torus band) has to be one of the seam's samples, or the mesh stops
    // one chord short of the exact bounding box.
    let open_span = open_high - open_low;
    for (u, v) in critical_parameters(face) {
        let Ok(point) = surface.point(u, v) else {
            continue;
        };
        let Ok(uv) = parameters(surface, point) else {
            continue;
        };
        let axis = if axis_u { uv.0 } else { uv.1 };
        if !at_cut(axis) {
            continue;
        }
        let Ok(spot) = chart.to_flat(surface, point) else {
            continue;
        };
        let open = if axis_u { spot.1 } else { spot.0 };
        if open > open_low + 1e-9 * open_span && open < open_high - 1e-9 * open_span {
            stops.push(open);
        }
    }
    stops.sort_by(|a, b| a.total_cmp(b));
    stops.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * open_span.abs().max(1.0));
    for _ in 0..24 {
        let mut finer = Vec::with_capacity(stops.len() * 2);
        let mut split = false;
        for window in stops.windows(2) {
            let (t0, t1) = (window[0], window[1]);
            let (p0, p1) = (surface_point(t0)?, surface_point(t1)?);
            let length = (p1 - p0).norm();
            let mid = 0.5 * (t0 + t1);
            let pm = surface_point(mid)?;
            let mut need = (pm - (p0 + p1) * 0.5).norm() > CHORD_FRACTION * options.deflection;
            if let Some(limit) = options.max_edge {
                need |= length > limit;
            }
            if need {
                finer.push(t0);
                finer.push(mid);
                split = true;
                continue;
            }
            // A straight seam only needs evenly spaced samples for the
            // triangle-size limit. Dividing it into equal steps (rather than
            // halving) lets the seam samples line up with the interior rows of
            // the face, so the two sides of the strip triangulate as a regular
            // grid instead of a cascade of midpoint splits.
            if let Some(limit) = spacing {
                if length > limit {
                    let pieces = (length / limit).ceil().max(2.0) as usize;
                    for j in 0..pieces {
                        finer.push(t0 + (t1 - t0) * (j as f64 / pieces as f64));
                    }
                    split = true;
                    continue;
                }
            }
            finer.push(t0);
        }
        finer.push(open_high);
        stops = finer;
        if !split {
            break;
        }
        if stops.len() > 100_000 {
            return Err(TOO_MANY);
        }
    }
    let mut left_chain = vec![left_low];
    let mut right_chain = vec![right_low];
    for &t in &stops[1..stops.len() - 1] {
        let point = surface_point(t)?;
        let id = out.add(point)?;
        let left = flat.len();
        flat.push(pair(cut, t));
        ids.push(id);
        let right = flat.len();
        flat.push(pair(cut + period, t));
        ids.push(id);
        left_chain.push(left);
        right_chain.push(right);
    }
    left_chain.push(left_high);
    right_chain.push(right_high);
    let mut seam_edges = 0_usize;
    for chain in [&left_chain, &right_chain] {
        for window in chain.windows(2) {
            fixed.push((window[0], window[1]));
            seam_edges += 1;
        }
    }
    Ok((flat, ids, fixed, seam_edges))
}

/// Where the vertices of one loop lie, followed without a jump.
type FlatLoop = Vec<(f64, f64)>;

/// A band laid out flat between two copies of a slanted cut.
struct Strip {
    chart: Chart,
    flat: Vec<(f64, f64)>,
    ids: Vec<u32>,
    fixed: Vec<(usize, usize)>,
    cut_lines: usize,
    /// How far apart the two copies of the cut are: one turn of the surface.
    turn: (f64, f64),
}

/// Whether `p` is inside the closed outlines made of `fixed` segments.
fn encloses(flat: &[(f64, f64)], fixed: &[(usize, usize)], p: (f64, f64)) -> bool {
    let mut inside = false;
    for &(a, b) in fixed {
        let (a, b) = (flat[a], flat[b]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (b.0 - a.0) * ((p.1 - a.1) / (b.1 - a.1)) {
            inside = !inside;
        }
    }
    inside
}

/// The distance between two flat segments, zero when they cross.
fn segment_gap(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> f64 {
    let side = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 {
        return 0.0;
    }
    let from = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        let (dx, dy) = (r.0 - q.0, r.1 - q.1);
        let square = dx * dx + dy * dy;
        let t = if square > 0.0 {
            (((p.0 - q.0) * dx + (p.1 - q.1) * dy) / square).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (q.0 + t * dx - p.0).hypot(q.1 + t * dy - p.1)
    };
    from(a, c, d)
        .min(from(b, c, d))
        .min(from(c, a, b))
        .min(from(d, a, b))
}

/// Lay a band out on a strip cut along a straight chart line between any
/// vertex of one winding loop and any vertex of the other.
///
/// The other layouts need a meridian that meets each loop at one shared vertex
/// and no hole, or bend the boundary into a ring, where the chord of a circle
/// may cut across a curve that only touches the circle. On this strip the
/// circles are straight, the cut only has to miss the boundary, and holes go
/// wherever they lie between the two copies of the cut.
fn strip_layout(
    face: &Face,
    plan: TorusPlan,
    loops: &[Vec<u32>],
    out: &mut Builder<'_>,
    options: &MeshOptions,
) -> Result<Strip, Failure> {
    /// The most vertices of either loop tried as an end of the cut.
    const ENDS: usize = 256;
    /// The most cuts tested against the boundary, shortest first.
    const TRIES: usize = 4096;
    const NO_STRIP: Failure = "a face does not unroll to a strip";
    let surface = &face.surface;
    // Which angle goes all the way round, the chart, and its scale.
    let (axis_u, chart) = match (surface, plan) {
        (FaceSurface::Cylinder(c), _) => (
            true,
            Chart::Developable {
                cut_u: 0.0,
                su: c.radius(),
                cut_v: None,
                sv: 1.0,
            },
        ),
        (FaceSurface::Cone(cone), _) => {
            let (r0, half) = cone.shape();
            let mut sum = 0.0;
            let mut count = 0_usize;
            for &id in loops.iter().flatten() {
                let (_, w) = parameters(surface, out.points[id as usize])?;
                sum += (r0 + w * half.sin()).abs();
                count += 1;
            }
            (
                true,
                Chart::Developable {
                    cut_u: 0.0,
                    su: sum / count as f64,
                    cut_v: None,
                    sv: 1.0,
                },
            )
        }
        (FaceSurface::Torus(_), TorusPlan::PeriodicCut { chart, axis_u, .. }) => (axis_u, chart),
        (
            FaceSurface::Torus(torus),
            TorusPlan::Chart(Chart::Polar {
                swap,
                cut: Some(cut),
                ..
            }),
        ) => {
            let (su, sv) = torus.radii();
            let (cut_u, cut_v) = if swap { (cut, 0.0) } else { (0.0, cut) };
            (
                !swap,
                Chart::Developable {
                    cut_u,
                    su,
                    cut_v: Some(cut_v),
                    sv,
                },
            )
        }
        _ => return Err(NO_STRIP),
    };
    let Chart::Developable { su, sv, .. } = chart else {
        return Err(NO_STRIP);
    };
    // Work with the winding direction first and swap back on the way out.
    let turn = TAU * if axis_u { su } else { sv };
    if !(turn.is_finite() && turn > 0.0) {
        return Err(NO_STRIP);
    }
    let swap = |p: (f64, f64)| if axis_u { p } else { (p.1, p.0) };
    let mut winding: Vec<(Vec<u32>, FlatLoop, f64)> = Vec::new();
    let mut holes: Vec<(Vec<u32>, FlatLoop)> = Vec::new();
    let mut uses: BTreeMap<u32, usize> = BTreeMap::new();
    for ring in loops {
        let mut spots: Vec<(f64, f64)> = Vec::with_capacity(ring.len());
        for &id in ring {
            *uses.entry(id).or_default() += 1;
            let mut p = swap(chart.to_flat(surface, out.points[id as usize])?);
            if let Some(last) = spots.last() {
                p.0 = last.0 + turn_by(last.0, p.0, turn);
            }
            spots.push(p);
        }
        let (Some(&first), Some(&last)) = (spots.first(), spots.last()) else {
            continue;
        };
        let total = last.0 + turn_by(last.0, first.0, turn) - first.0;
        match (total / turn).round() as i64 {
            0 => holes.push((ring.clone(), spots)),
            way @ (1 | -1) => winding.push((ring.clone(), spots, way as f64)),
            _ => return Err(NO_STRIP),
        }
    }
    let [low, high] = winding.as_slice() else {
        return Err(NO_STRIP);
    };
    if low.2 + high.2 != 0.0 {
        return Err(NO_STRIP);
    }
    // Every boundary segment, starting within one turn from zero.
    let mut walls: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for (spots, way) in winding
        .iter()
        .map(|w| (&w.1, w.2))
        .chain(holes.iter().map(|h| (&h.1, 0.0)))
    {
        for k in 0..spots.len() {
            let a = spots[k];
            let b = match spots.get(k + 1) {
                Some(&b) => b,
                None => (spots[0].0 + way * turn, spots[0].1),
            };
            let shift = a.0.rem_euclid(turn) - a.0;
            walls.push(((a.0 + shift, a.1), (b.0 + shift, b.1)));
        }
    }
    // A vertex the boundary visits twice is no place to cut.
    let ends = |ring: &[u32]| {
        let step = ring.len().div_ceil(ENDS).max(1);
        (0..ring.len())
            .step_by(step)
            .filter(|&k| uses[&ring[k]] == 1)
            .collect::<Vec<_>>()
    };
    let mut cuts: Vec<(f64, usize, usize)> = Vec::new();
    let high_ends = ends(&high.0);
    for i in ends(&low.0) {
        for &j in &high_ends {
            let across = turn_by(low.1[i].0, high.1[j].0, turn);
            cuts.push((across.hypot(high.1[j].1 - low.1[i].1), i, j));
        }
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let clear = 1e-6 * turn;
    let cut = cuts.iter().take(TRIES).find(|&&(length, i, j)| {
        if length <= 4.0 * clear {
            return false;
        }
        let a = (low.1[i].0.rem_euclid(turn), low.1[i].1);
        let b = (a.0 + turn_by(a.0, high.1[j].0, turn), high.1[j].1);
        // The two segments at each end of the cut touch it there, so only
        // look at the cut a little away from its ends.
        let inset = (0.5_f64).min(4.0 * clear / length);
        let along = |t: f64| (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        let (p, q) = (along(inset), along(1.0 - inset));
        walls.iter().all(|&(c, d)| {
            [-turn, 0.0, turn].into_iter().all(|shift| {
                let (c, d) = ((c.0 + shift, c.1), (d.0 + shift, d.1));
                let apart =
                    c.0.min(d.0) > p.0.max(q.0) + clear || c.0.max(d.0) < p.0.min(q.0) - clear;
                apart || segment_gap(p, q, c, d) > clear
            })
        })
    });
    let &(_, from, to) = cut.ok_or("a band has no straight line to cut it along")?;

    let mut flat: Vec<(f64, f64)> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    let mut fixed: Vec<(usize, usize)> = Vec::new();
    let mut known: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    // A vertex has one place, or two on the copies of the cut.
    let mut place = |flat: &mut Vec<(f64, f64)>, id: u32, p: (f64, f64)| -> usize {
        let there = known.entry(id).or_default();
        let found = there.iter().copied().find(|&k| {
            let q = flat[k];
            (q.0 - p.0).hypot(q.1 - p.1) <= clear
        });
        found.unwrap_or_else(|| {
            flat.push(p);
            ids.push(id);
            there.push(flat.len() - 1);
            flat.len() - 1
        })
    };
    // Walk each winding loop from its end of the cut, one whole turn.
    let start = low.1[from];
    let end = (start.0 + turn_by(start.0, high.1[to].0, turn), high.1[to].1);
    let mut corners = [[0_usize; 2]; 2];
    for (side, ((ring, spots, way), (at, origin))) in [(low, (from, start)), (high, (to, end))]
        .into_iter()
        .enumerate()
    {
        let n = ring.len();
        // Against the turn, the walk starts at the far copy of the cut.
        let base = if *way > 0.0 { 0.0 } else { turn };
        let shift = origin.0 + base - spots[at].0;
        let mut last = place(&mut flat, ring[at], (origin.0 + base, origin.1));
        let begin = last;
        for j in 1..=n {
            let k = (at + j) % n;
            let wrapped = if at + j >= n { way * turn } else { 0.0 };
            let next = place(
                &mut flat,
                ring[k],
                (spots[k].0 + shift + wrapped, spots[k].1),
            );
            fixed.push((last, next));
            last = next;
        }
        corners[side] = if *way > 0.0 {
            [begin, last]
        } else {
            [last, begin]
        };
    }
    // The cut itself, sampled until its chords follow the surface.
    let along = |t: f64| {
        (
            start.0 + t * (end.0 - start.0),
            start.1 + t * (end.1 - start.1),
        )
    };
    let at = |t: f64| chart.lift(surface, swap(along(t)));
    let mut stops = vec![(0.0, at(0.0)?), (1.0, at(1.0)?)];
    for _ in 0..24 {
        let mut finer = Vec::with_capacity(2 * stops.len());
        for pair in stops.windows(2) {
            let ((t0, p0), (t1, p1)) = (pair[0], pair[1]);
            let middle = 0.5 * (t0 + t1);
            let point = at(middle)?;
            finer.push((t0, p0));
            let sag = (point - (p0 + p1) * 0.5).norm();
            let long = options.max_edge.is_some_and(|most| (p1 - p0).norm() > most);
            if sag > CHORD_FRACTION * options.deflection || long {
                finer.push((middle, point));
            }
        }
        finer.push(stops[stops.len() - 1]);
        let settled = finer.len() == stops.len();
        stops = finer;
        if settled {
            break;
        }
        if stops.len() > 100_000 {
            return Err(TOO_MANY);
        }
    }
    let mut last = [corners[0][0], corners[0][1]];
    let mut cut_lines = 0_usize;
    let mut seams: Vec<(usize, usize)> = Vec::new();
    for &(t, point) in &stops[1..stops.len() - 1] {
        let id = out.add(point)?;
        let p = along(t);
        let next = [
            place(&mut flat, id, p),
            place(&mut flat, id, (p.0 + turn, p.1)),
        ];
        for side in 0..2 {
            seams.push((last[side], next[side]));
            cut_lines += 1;
        }
        last = next;
    }
    for side in 0..2 {
        seams.push((last[side], corners[1][side]));
        cut_lines += 1;
    }
    fixed.extend(seams);
    // Every hole goes to the turn where it lies between the two cuts. One of
    // its points may sit on the outline, so ask the middles of its segments.
    let outline = fixed.clone();
    for (ring, spots) in &holes {
        let n = ring.len();
        let best = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0]
            .into_iter()
            .map(|k| {
                let shift = k * turn;
                let inside = (0..n)
                    .filter(|&k| {
                        let (a, b) = (spots[k], spots[(k + 1) % n]);
                        let middle = (0.5 * (a.0 + b.0) + shift, 0.5 * (a.1 + b.1));
                        encloses(&flat, &outline, middle)
                    })
                    .count();
                (inside, shift)
            })
            .max_by_key(|&(inside, _)| inside);
        let Some((inside, shift)) = best else {
            return Err(NO_STRIP);
        };
        if 2 * inside <= n {
            return Err("a hole of a band lies outside its strip");
        }
        let placed: Vec<usize> = ring
            .iter()
            .zip(spots)
            .map(|(&id, &p)| place(&mut flat, id, (p.0 + shift, p.1)))
            .collect();
        for k in 0..n {
            fixed.push((placed[k], placed[(k + 1) % n]));
        }
    }
    for p in &mut flat {
        *p = swap(*p);
    }
    Ok(Strip {
        chart,
        flat,
        ids,
        fixed,
        cut_lines,
        turn: swap((turn, 0.0)),
    })
}

/// How much longer than its shortest boundary chord an interior triangle edge
/// of a curved face may be. A triangle with a chord `c` on its boundary and
/// height `h` has a corner angle of about `c / h`, so up to this factor the
/// corner stays above about `1 / QUALITY_FACTOR` radians (well over 1 degree
/// for smooth curves, whose smallest chords are within a small factor of the
/// longest). Larger factors make shorter, fatter rows; smaller ones would
/// multiply the triangle count of tall faces without making better angles.
pub(crate) const QUALITY_FACTOR: f64 = 8.0;

/// How much longer than the shortest boundary chord a straight boundary edge
/// of a flat face may be. A flat face gets no interior rows from its surface,
/// so a narrow strip would otherwise be split only by its diagonal into
/// triangles whose small corner is `atan(width / length)`. Keeping the ratio
/// at 45 or below keeps that corner above about 1.27 degrees.
pub(crate) const PLANAR_FACTOR: f64 = 45.0;

/// Whether the face boundary is a single rectangle with four corners and four
/// straight sides. Such a face needs no interior quality rows: its constrained
/// triangulation is two well-shaped triangles and splitting its sides only
/// multiplies triangles on boxes and thin plates.
fn is_plain_rectangle(segments: &[(u32, u32)], points: &[Vec3]) -> bool {
    if segments.len() != 4 {
        return false;
    }
    let mut next = BTreeMap::new();
    let mut incoming = BTreeSet::new();
    for &(a, b) in segments {
        if a == b || next.insert(a, b).is_some() || !incoming.insert(b) {
            return false;
        }
    }
    if next.len() != 4 || incoming.len() != 4 {
        return false;
    }
    let first = *next.keys().next().unwrap_or(&0);
    let mut ids = Vec::with_capacity(4);
    let mut at = first;
    for _ in 0..4 {
        ids.push(at);
        let Some(&to) = next.get(&at) else {
            return false;
        };
        at = to;
    }
    if at != first {
        return false;
    }
    let mut corners = Vec::with_capacity(4);
    for &id in &ids {
        let Some(&point) = points.get(id as usize) else {
            return false;
        };
        corners.push(point);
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

/// Above this chord tolerance (in model units) the mesh is a coarse,
/// macro-scale or explicitly relaxed preview rather than a printer-scale
/// part. Interior quality rows spaced by `curved_spacing` would multiply
/// triangles on large faces without changing what the requested deflection
/// already promises, so only the boundary and the sag guard apply. The
/// default printer tolerance is 0.05 mm, and the curved-part audit's coarse
/// probe is 0.1 mm, so both keep the full quality path.
fn coarse_mesh(deflection: f64) -> bool {
    deflection > 0.1
}

/// The most rows of triangles the spacing puts along a curved face. Rows only
/// improve corner angles; the shape itself asks for its own points. Without a
/// limit a 1 m rod 1 mm thick, whose chords are a few hundredths of a
/// millimetre, was cut into thousands of rows, again in every volume pass. A
/// face so long for its chords keeps corners below one degree instead.
const ROW_LIMIT: f64 = 128.0;

/// The longest edge allowed inside a curved face whose longest boundary chord
/// is `longest` and whose boundary spans `extent`, so that its triangles are
/// roughly even. Never below the chord a circle of the surface's own curvature
/// needs for this deflection, nor below one of `ROW_LIMIT` rows.
pub(crate) fn curved_spacing(
    surface: &FaceSurface,
    deflection: f64,
    longest: f64,
    extent: f64,
) -> f64 {
    let round = match surface {
        FaceSurface::Cylinder(c) => 1.095 * (deflection * c.radius()).sqrt(),
        FaceSurface::Sphere(s) => 1.095 * (deflection * s.radius()).sqrt(),
        FaceSurface::Torus(t) => {
            let (major, minor) = t.radii();
            1.095 * (deflection * (major + minor)).sqrt()
        }
        FaceSurface::Plane(_) | FaceSurface::Cone(_) | FaceSurface::BSpline(_) => 0.0,
    };
    (QUALITY_FACTOR * longest.max(round)).max(extent / ROW_LIMIT)
}

/// The edge length at which a curved face's triangles are roughly even: the
/// longest chord along its sampled boundary. Boundary edges are fixed and
/// cannot be split later, so the target must be at least as long as every one
/// of them; otherwise triangles beside a long boundary edge would be split
/// forever without bringing it below the target. It is also no smaller than
/// the chord a circle of the surface's own curvature needs for this deflection
/// (so a small hole in a big sphere does not force the whole sphere fine).
/// On a developable strip (cylinder or cone unrolled along its axis), straight
/// generator edges of the strip are already sampled by the shared-edge spacing
/// and say nothing about the chord size along the curved direction; counting
/// one of them as the longest chord would space the rows further apart than
/// the face is tall and leave the grid unseeded.
fn quality_spacing(
    surface: &FaceSurface,
    chart: &Chart,
    deflection: f64,
    segments: &[(u32, u32)],
    points: &[Vec3],
) -> Option<f64> {
    if coarse_mesh(deflection) {
        return None;
    }
    if matches!(surface, FaceSurface::Plane(_)) && is_plain_rectangle(segments, points) {
        return None;
    }
    let mut shortest = f64::INFINITY;
    let mut longest = 0.0_f64;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for &(a, b) in segments {
        let (Some(&p), Some(&q)) = (points.get(a as usize), points.get(b as usize)) else {
            continue;
        };
        let length = (q - p).norm();
        if length > 0.0 {
            shortest = shortest.min(length);
            let generator = matches!(chart, Chart::Developable { cut_v: None, .. })
                && matches!(surface, FaceSurface::Cylinder(_) | FaceSurface::Cone(_))
                && match (chart.to_flat(surface, p), chart.to_flat(surface, q)) {
                    (Ok((xa, _)), Ok((xb, _))) => (xb - xa).abs() <= 1e-9 * length.max(1.0),
                    _ => false,
                };
            if !generator {
                longest = longest.max(length);
            }
        }
        for point in [p, q] {
            let coords = [point.x, point.y, point.z];
            for axis in 0..3 {
                min[axis] = min[axis].min(coords[axis]);
                max[axis] = max[axis].max(coords[axis]);
            }
        }
    }
    if longest <= 0.0 {
        return None;
    }
    let extent = (max[0] - min[0])
        .max(max[1] - min[1])
        .max(max[2] - min[2])
        .max(0.0);
    let spacing = if matches!(surface, FaceSurface::Plane(_)) {
        // A flat face has no rows of its own, so dense boundary samples next
        // to an empty interior give thin triangles along the boundary. Space
        // the interior rows by the shortest boundary chord, but never finer
        // than about 1/60 of the face extent so a single tiny notch cannot
        // flood a large face with points. The divisor must stay above the
        // quality factor: the largest corner angle of a boundary fan is about
        // `atan(chord / spacing)`, and a coarser floor than `PLANAR_FACTOR`
        // would let that corner drop below the one-degree sliver line.
        (PLANAR_FACTOR * shortest).max(extent / 60.0)
    } else {
        curved_spacing(surface, deflection, longest, extent)
    };
    (spacing.is_finite() && spacing > 0.0).then_some(spacing)
}

/// Seed the interior of a developable strip chart with a regular grid whose
/// columns follow the boundary samples and whose rows are one spacing apart.
/// Without these points the constrained triangulation starts as long strips
/// between opposite boundaries, and splitting those free edges at midpoints
/// cascades into many irregular rows along a hole wall. The grid points are
/// only seeded when the chart spans a rectangle-like strip; anything else
/// keeps the plain boundary triangulation.
fn seed_developable_grid(
    face: &Face,
    chart: &Chart,
    flat: &mut Vec<(f64, f64)>,
    ids: &mut Vec<u32>,
    fixed: &[(usize, usize)],
    out: &mut Builder<'_>,
    spacing: Option<f64>,
) -> Result<(), Failure> {
    let Chart::Developable {
        cut_v: None, sv, ..
    } = chart
    else {
        return Ok(());
    };
    let Some(spacing) = spacing else {
        return Ok(());
    };
    if !(spacing.is_finite() && spacing > 0.0) || flat.is_empty() {
        return Ok(());
    }
    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for &(x, y) in flat.iter() {
        if !(x.is_finite() && y.is_finite()) {
            return Ok(());
        }
        x_min = x_min.min(x);
        x_max = x_max.max(x);
        y_min = y_min.min(y);
        y_max = y_max.max(y);
    }
    let (width, height) = (x_max - x_min, y_max - y_min);
    if !(width > 0.0 && height > 0.0) {
        return Ok(());
    }
    let rows = (height / (sv * spacing)).ceil();
    if !rows.is_finite() || rows < 2.0 || rows > 10_000.0 {
        return Ok(());
    }
    let rows = rows as usize;
    let interior_rows = rows - 1;
    let tolerance = 1e-6 * width.max(height).max(1.0);
    let mut columns: Vec<f64> = flat
        .iter()
        .map(|&(x, _)| x)
        .filter(|&x| x > x_min + tolerance && x < x_max - tolerance)
        .collect();
    columns.sort_by(|a, b| a.total_cmp(b));
    columns.dedup_by(|a, b| (*a - *b).abs() <= tolerance);
    if columns.is_empty()
        || columns.len() > 2048
        || columns.len().saturating_mul(interior_rows) > 50_000
    {
        return Ok(());
    }
    // Only seed a clean strip: every boundary point must sit on the two end
    // rows or on the two cut seams, and both end rows must carry the same
    // columns. A cone frustum, for example, samples its two rings at
    // different radii with different chord counts; seeding between mismatched
    // rings would put grid columns almost on top of each other and make
    // sliver triangles. Such faces keep the plain boundary triangulation.
    let x_tolerance = 1e-9 * width.max(1.0);
    let mut top: Vec<f64> = Vec::new();
    let mut bottom: Vec<f64> = Vec::new();
    for &(x, y) in flat.iter() {
        if (y - y_min).abs() <= tolerance {
            top.push(x);
        } else if (y - y_max).abs() <= tolerance {
            bottom.push(x);
        } else if (x - x_min).abs() > x_tolerance && (x - x_max).abs() > x_tolerance {
            return Ok(());
        }
    }
    top.sort_by(|a, b| a.total_cmp(b));
    bottom.sort_by(|a, b| a.total_cmp(b));
    top.dedup_by(|a, b| (*a - *b).abs() <= x_tolerance);
    bottom.dedup_by(|a, b| (*a - *b).abs() <= x_tolerance);
    if top.len() < 2
        || top.len() != bottom.len()
        || top
            .iter()
            .zip(&bottom)
            .any(|(a, b)| (a - b).abs() > x_tolerance)
    {
        return Ok(());
    }
    let cell = tolerance;
    let cell_of = |x: f64, y: f64| -> (i64, i64) {
        (
            ((x - x_min) / cell).floor() as i64,
            ((y - y_min) / cell).floor() as i64,
        )
    };
    let mut occupied: BTreeSet<(i64, i64)> = BTreeSet::new();
    for &(x, y) in flat.iter() {
        occupied.insert(cell_of(x, y));
    }
    let mut crossings: Vec<f64> = Vec::new();
    for k in 1..rows {
        let y = y_min + height * (k as f64 / rows as f64);
        if !(y > y_min + tolerance && y < y_max - tolerance) {
            continue;
        }
        // Where a horizontal line at this row crosses the boundary, so grid
        // points are only put inside the face, never in a hole outside it.
        crossings.clear();
        for &(a, b) in fixed {
            let (x0, y0) = flat[a];
            let (x1, y1) = flat[b];
            if (y0 <= y && y1 > y) || (y1 <= y && y0 > y) {
                crossings.push(x0 + (y - y0) * (x1 - x0) / (y1 - y0));
            }
        }
        crossings.sort_by(|a, b| a.total_cmp(b));
        for &x in &columns {
            let before = crossings.partition_point(|&c| c < x);
            if before % 2 == 0
                || (crossings[before] - x).abs() <= tolerance
                || (x - crossings[before - 1]).abs() <= tolerance
            {
                continue;
            }
            let (cx, cy) = cell_of(x, y);
            let mut near = false;
            'cells: for dx in -1..=1 {
                for dy in -1..=1 {
                    if occupied.contains(&(cx + dx, cy + dy)) {
                        near = true;
                        break 'cells;
                    }
                }
            }
            if near {
                continue;
            }
            let point = chart.lift(&face.surface, (x, y))?;
            let id = out.add(point)?;
            flat.push((x, y));
            ids.push(id);
            occupied.insert((cx, cy));
        }
    }
    Ok(())
}

/// Triangulate one face into `out`. `edges` holds the vertex ids along every
/// edge of the shape, from its first parameter to its last.
///
/// A band round a cylinder, cone or torus whose usual chart does not work out
/// is laid out once more on a strip cut along a slanted line (see
/// [`strip_layout`]); if that fails too, the first reason is the one reported.
pub(crate) fn mesh_face(
    face: &Face,
    edges: &[Vec<u32>],
    out: &mut Builder<'_>,
    options: &MeshOptions,
) -> Result<(), Failure> {
    let (points, triangles) = (out.points.len(), out.triangles.len());
    let Err(reason) = mesh_face_on(face, edges, out, options, false) else {
        return Ok(());
    };
    out.points.truncate(points);
    out.triangles.truncate(triangles);
    if !matches!(
        face.surface,
        FaceSurface::Cylinder(_) | FaceSurface::Cone(_) | FaceSurface::Torus(_)
    ) {
        return Err(reason);
    }
    mesh_face_on(face, edges, out, options, true).map_err(|_| reason)
}

/// Triangulate one face on its usual chart, or on a slanted `strip`.
fn mesh_face_on(
    face: &Face,
    edges: &[Vec<u32>],
    out: &mut Builder<'_>,
    options: &MeshOptions,
    strip: bool,
) -> Result<(), Failure> {
    let deflection = options.deflection;
    let segments = boundary(face, edges)?;
    if segments.is_empty() {
        return whole(face, out, options);
    }
    let loops = loops_of(&segments)?;
    // Every chart point: where it lies flat and which vertex it is. A vertex
    // is in the list once, except on the cut lines of a torus opened up, whose
    // two sides are the same vertices.
    let mut flat: Vec<(f64, f64)> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    let mut fixed: Vec<(usize, usize)> = Vec::new();
    // Segments that belong to the boundary of the face itself, which decide
    // the orientation; the rest of `fixed` are cut lines.
    let real = segments.len();

    // Where every boundary point lies on a B-spline patch, found once.
    let located = match &face.surface {
        FaceSurface::BSpline(surface) => {
            boundary_parameters(face, surface, &loops, out.points.shared)?
        }
        _ => BTreeMap::new(),
    };

    let plan = match &face.surface {
        FaceSurface::Torus(torus) => torus_plan(face, torus, &loops, out.points.shared)?,
        FaceSurface::Plane(_) => TorusPlan::Chart(Chart::Plane),
        FaceSurface::Sphere(sphere) => TorusPlan::Chart(sphere_chart(
            face,
            sphere.frame().origin(),
            sphere.radius(),
            &loops,
            out.points.shared,
        )?),
        FaceSurface::Cylinder(_) | FaceSurface::Cone(_) => {
            if let Some(plan) = developable_plan(face, &loops, out.points.shared)? {
                plan
            } else {
                let (chart, tip) =
                    polar_chart(&face.surface, &segments, out.points.shared, false, None)?;
                if let Some(tip) = tip {
                    ids.push(out.add(tip)?);
                    flat.push((0.0, 0.0));
                }
                TorusPlan::Chart(chart)
            }
        }
        FaceSurface::BSpline(surface) => bspline_chart(surface, &loops, &located)?,
    };
    let mut prebuilt = false;
    let mut cut_lines = 0_usize;
    // On a slanted strip, one whole turn of the chart.
    let mut turn_step: Option<(f64, f64)> = None;
    let plan = if strip {
        let layout = strip_layout(face, plan, &loops, out, options)?;
        flat = layout.flat;
        ids = layout.ids;
        fixed = layout.fixed;
        cut_lines = layout.cut_lines;
        turn_step = Some(layout.turn);
        prebuilt = true;
        TorusPlan::Chart(layout.chart)
    } else {
        plan
    };
    let chart = match plan {
        TorusPlan::Chart(chart) => chart,
        TorusPlan::PeriodicCut {
            chart,
            axis_u,
            cut,
            period,
            axis_scale,
        } => {
            let spacing = quality_spacing(
                &face.surface,
                &chart,
                deflection,
                &segments,
                out.points.shared,
            )
            .filter(|_| out.even);
            let (cut_flat, cut_ids, cut_fixed, seam) = periodic_cut_boundary(
                face, &chart, axis_u, cut, period, axis_scale, spacing, &loops, &located, out,
                options,
            )?;
            flat = cut_flat;
            ids = cut_ids;
            fixed = cut_fixed;
            cut_lines = seam;
            prebuilt = true;
            chart
        }
        TorusPlan::CutOpen { cut_u, cut_v } => {
            let FaceSurface::Torus(torus) = &face.surface else {
                return Err("only a torus is cut open");
            };
            let (major, minor) = torus.radii();
            let nu = circle_segments_with(
                major + minor,
                CHORD_FRACTION * deflection,
                options.angle,
                options.max_edge,
            );
            let nv = circle_segments_with(
                minor,
                CHORD_FRACTION * deflection,
                options.angle,
                options.max_edge,
            );
            let at = |u: f64, v: f64| {
                face.surface
                    .point(u, v)
                    .map_err(|_| "a surface point could not be evaluated")
            };
            // An artificial cut seam is part of the mesh too: a world
            // coordinate of the torus may reach its exact extreme on that
            // seam, where an interior critical point would be skipped as
            // lying on a fixed edge. Put the seam samples there.
            let frame = torus.frame();
            let (ex, ey, ez) = (frame.x(), frame.y(), frame.z());
            let mut critical_u: Vec<f64> = Vec::new();
            let mut critical_v: Vec<f64> = Vec::new();
            let seam_u = |u: f64| {
                (u - cut_u).rem_euclid(TAU) <= 1e-9
                    || ((u - cut_u).rem_euclid(TAU) - TAU).abs() <= 1e-9
            };
            let seam_v = |v: f64| {
                (v - cut_v).rem_euclid(TAU) <= 1e-9
                    || ((v - cut_v).rem_euclid(TAU) - TAU).abs() <= 1e-9
            };
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                let (xa, ya, za) = (ex.dot(axis), ey.dot(axis), ez.dot(axis));
                let across = xa.hypot(ya);
                if across > 0.0 {
                    let turn = ya.atan2(xa);
                    for u in [turn, turn + PI] {
                        let along = xa * u.cos() + ya * u.sin();
                        let base = za.atan2(along);
                        for v in [base, base + PI] {
                            if seam_u(u) {
                                critical_v.push((v - cut_v).rem_euclid(TAU));
                            }
                            if seam_v(v) {
                                critical_u.push((u - cut_u).rem_euclid(TAU));
                            }
                        }
                    }
                } else if za != 0.0 {
                    // The world axis runs along the torus axis: every point at
                    // these v values is an extreme, the seam ones included.
                    for v in [0.5 * PI, -0.5 * PI] {
                        critical_v.push((v - cut_v).rem_euclid(TAU));
                    }
                }
            }
            let u_stops = cut_stops(nu, critical_u);
            let v_stops = cut_stops(nv, critical_v);
            let corner = out.add(at(cut_u, cut_v)?)?;
            let mut u_ids = Vec::with_capacity(u_stops.len());
            for &rel in &u_stops {
                if rel == 0.0 {
                    u_ids.push(corner);
                } else {
                    u_ids.push(out.add(at(cut_u + rel, cut_v)?)?);
                }
            }
            let mut v_ids = Vec::with_capacity(v_stops.len());
            for &rel in &v_stops {
                if rel == 0.0 {
                    v_ids.push(corner);
                } else {
                    v_ids.push(out.add(at(cut_u, cut_v + rel)?)?);
                }
            }
            let (w, h) = (major * TAU, minor * TAU);
            let (x0, y0) = (major * cut_u, minor * cut_v);
            let mut frame: Vec<((f64, f64), u32)> = Vec::new();
            // Bottom edge left to right, starting at the cut corner.
            for (&rel, &id) in u_stops.iter().zip(&u_ids) {
                frame.push(((x0 + major * rel, y0), id));
            }
            // Right edge bottom to top; its bottom corner is the cut corner.
            frame.push(((x0 + w, y0), corner));
            for (&rel, &id) in v_stops.iter().zip(&v_ids).skip(1) {
                frame.push(((x0 + w, y0 + minor * rel), id));
            }
            // Top edge right to left, ending at the top-left cut corner.
            frame.push(((x0 + w, y0 + h), corner));
            for (&rel, &id) in u_stops.iter().zip(&u_ids).skip(1).rev() {
                frame.push(((x0 + major * rel, y0 + h), id));
            }
            frame.push(((x0, y0 + h), corner));
            // Left edge top to bottom, back to the starting cut corner.
            for (&rel, &id) in v_stops.iter().zip(&v_ids).skip(1).rev() {
                frame.push(((x0, y0 + minor * rel), id));
            }
            for (k, &(p, id)) in frame.iter().enumerate() {
                flat.push(p);
                ids.push(id);
                fixed.push((k, (k + 1) % frame.len()));
            }
            Chart::Torus {
                cut_u,
                cut_v,
                su: major,
                sv: minor,
            }
        }
    };
    if !prebuilt {
        cut_lines = fixed.len();
        let mut local: BTreeMap<u32, usize> = BTreeMap::new();
        for ring in &loops {
            for &id in ring {
                if let std::collections::btree_map::Entry::Vacant(slot) = local.entry(id) {
                    slot.insert(flat.len());
                    flat.push(chart.vertex_to_flat(
                        &face.surface,
                        out.points[id as usize],
                        located.get(&id),
                    )?);
                    ids.push(id);
                }
            }
        }
        for &(a, b) in &segments {
            fixed.push((local[&a], local[&b]));
        }
    }
    let spacing = quality_spacing(
        &face.surface,
        &chart,
        deflection,
        &segments,
        out.points.shared,
    )
    .filter(|_| out.even);
    if !strip && matches!(chart, Chart::Developable { cut_v: None, .. }) {
        seed_developable_grid(face, &chart, &mut flat, &mut ids, &fixed, out, spacing)?;
    }

    // Points in the face's interior where the surface itself reaches a world
    // bounding-box extreme. They are kept a little away from every existing
    // chart point, since one already there (a boundary point, usually) has the
    // same coordinates and the triangulation's grid would merge the two.
    if !matches!(face.surface, FaceSurface::Plane(_)) {
        let extent = flat
            .iter()
            .fold(0.0_f64, |acc, &(x, y)| acc.max(x.abs()).max(y.abs()));
        let separation = 1e-6 * extent.max(1.0);
        for (u, v) in critical_parameters(face) {
            let Ok(point) = face.surface.point(u, v) else {
                continue;
            };
            let Ok(mut spot) = chart.to_flat(&face.surface, point) else {
                continue;
            };
            if let Some(step) = turn_step {
                // The slanted strip does not start at the chart's own cut.
                let places = [0.0, 1.0, -1.0, 2.0, -2.0];
                let place = places
                    .into_iter()
                    .map(|k| (spot.0 + k * step.0, spot.1 + k * step.1))
                    .find(|&p| encloses(&flat, &fixed, p));
                let Some(place) = place else { continue };
                spot = place;
            }
            let near = flat
                .iter()
                .any(|&(x, y)| (x - spot.0).hypot(y - spot.1) <= separation);
            let on_edge = fixed.iter().any(|&(a, b)| {
                let (p, q) = (flat[a], flat[b]);
                let (dx, dy) = (q.0 - p.0, q.1 - p.1);
                let length_squared = dx * dx + dy * dy;
                let t = if length_squared <= 0.0 {
                    0.0
                } else {
                    (((spot.0 - p.0) * dx + (spot.1 - p.1) * dy) / length_squared).clamp(0.0, 1.0)
                };
                (p.0 + t * dx - spot.0).hypot(p.1 + t * dy - spot.1) <= separation
            });
            if near || on_edge {
                continue;
            }
            let id = out.add(point)?;
            flat.push(spot);
            ids.push(id);
        }
    }

    let mut cdt = Cdt::new(&flat)?;
    for &p in &flat {
        cdt.insert(p)?;
    }
    // The triangulation numbers its points from 3.
    for &(a, b) in &fixed {
        cdt.constrain(a + 3, b + 3)?;
    }
    cdt.make_delaunay()?;
    let mut inside = cdt.inside();

    {
        let surface = &face.surface;
        let ids = std::cell::RefCell::new(&mut ids);
        let out_cell = std::cell::RefCell::new(&mut *out);
        // A B-spline patch is asked about places it is already known to be
        // near: every chart point's own parameters are kept beside it, and the
        // middle of an edge starts from the middle of its ends' parameters.
        let patch = match surface {
            FaceSurface::BSpline(patch) if !piecewise_flat(patch) => Some(patch),
            _ => None,
        };
        let spots = std::cell::RefCell::new(if patch.is_some() {
            flat.clone()
        } else {
            Vec::new()
        });
        let mut add_point = |p: (f64, f64)| -> Result<(), Failure> {
            let point = chart.lift(surface, p)?;
            let id = out_cell.borrow_mut().add(point)?;
            ids.borrow_mut().push(id);
            if patch.is_some() {
                spots.borrow_mut().push(p);
            }
            Ok(())
        };
        // A triangle whose long edge spans far more than the spacing of the
        // chords around it is a strip of slivers, even when its edges lie
        // exactly on the surface or the surface is flat. Split those long
        // free edges too, so the face is filled with rows of roughly even
        // triangles.
        if let Some(spacing) = spacing {
            cdt.refine(
                &mut inside,
                POINT_LIMIT,
                |x, y| {
                    let (ids, out) = (ids.borrow(), out_cell.borrow());
                    let a = out.points[ids[x - 3] as usize];
                    let b = out.points[ids[y - 3] as usize];
                    Ok((b - a).norm() > spacing)
                },
                &mut add_point,
            )?;
        }
        if matches!(face.surface, FaceSurface::Plane(_)) && options.max_edge.is_none() {
            // A flat face only needs the sag and angle pass when max_edge asks
            // for it; keep the old lean triangle count otherwise.
        } else {
            let mut fine: BTreeSet<(usize, usize)> = BTreeSet::new();
            // The chord test on an edge bounds its own sag; a triangle's interior
            // can sag more (up to about eight thirds of the edge sag for an
            // equilateral triangle), so keep the edge target below the tolerance
            // the mesh promises over whole triangles.
            // A developable chart is an isometric strip, so the sagitta of a
            // free chord is the deviation of the triangle built on it.
            // Boundary chords are sampled to 0.15 of the deflection; holding
            // free chords to the same tight 0.15 makes the CDT split Delaunay
            // diagonals that are barely longer than a boundary chord and
            // stagger the next row. Allow 0.35 of the deflection instead:
            // still under the 0.4 the default-curved-part test checks
            // (0.02 mm at deflection 0.05), but with enough room that the
            // coarse rows beside the boundary survive.
            let surface_tolerance = if matches!(chart, Chart::Developable { .. }) {
                0.30 * deflection
            } else {
                0.6 * CHORD_FRACTION * deflection
            };
            let turn_cosine = options.angle.map_or(0.55_f64.cos(), f64::cos);
            cdt.refine(
                &mut inside,
                POINT_LIMIT,
                |x, y| {
                    let key = (x.min(y), x.max(y));
                    if fine.contains(&key) {
                        return Ok(false);
                    }
                    let (a, b) = {
                        let (ids, out) = (ids.borrow(), out_cell.borrow());
                        (
                            out.points[ids[x - 3] as usize],
                            out.points[ids[y - 3] as usize],
                        )
                    };
                    let middle = (a + b) * 0.5;
                    let ends = patch.map(|patch| {
                        let spots = spots.borrow();
                        (patch, spots[x - 3], spots[y - 3])
                    });
                    let local = ends.and_then(|(patch, p, q)| {
                        let start = (0.5 * (p.0 + q.0), 0.5 * (p.1 + q.1));
                        nearest_from(patch, middle, chart.patch_parameters(patch, start))
                    });
                    let off = match local {
                        Some((_, distance, _)) => distance,
                        None => {
                            surface
                                .project_point(middle)
                                .map_err(|_| "a point could not be projected on its surface")?
                                .distance
                        }
                    };
                    let normals = || match ends {
                        Some((patch, p, q)) => (
                            normal_of(patch, chart.patch_parameters(patch, p)),
                            normal_of(patch, chart.patch_parameters(patch, q)),
                        ),
                        None => (normal_at(surface, a), normal_at(surface, b)),
                    };
                    let length = (b - a).norm();
                    let ruled_bilinear = matches!(
                        surface,
                        FaceSurface::BSpline(s) if s.degrees() == (1, 1)
                    );
                    // A rotated normal across an edge usually means the surface bends along it,
                    // but a straight ruling of a twisted (doubly ruled) face turns its normal with
                    // almost no sagitta; splitting such a ruling cannot bring the normals
                    // together near a fixed boundary edge. Only count a normal turn as bending
                    // when the chord really leaves the surface (a curved arc of this turn has a
                    // sagitta of order length / 8).
                    let bent = off > 1e-4 * length
                        && match normals() {
                            // Near an apex the normal turns however short the edge is.
                            (Some(m), Some(n)) => {
                                !matches!(surface, FaceSurface::Cone(_))
                                    && !ruled_bilinear
                                    && m.dot(n) < turn_cosine
                            }
                            _ => false,
                        };
                    let long = options.max_edge.is_some_and(|limit| length > limit);
                    let split = off > surface_tolerance || bent || long;
                    if !split {
                        fine.insert(key);
                    }
                    Ok(split)
                },
                &mut add_point,
            )?;
        }
    }

    let mut triangles: Vec<[u32; 3]> = cdt
        .triangles(&inside)
        .into_iter()
        .map(|t| t.map(|corner| ids.get(corner.wrapping_sub(3)).copied().unwrap_or(u32::MAX)))
        .collect();
    if triangles.iter().flatten().any(|&id| id == u32::MAX) {
        return Err("a face boundary encloses no bounded region");
    }

    // The boundary says which way is out: the face lies on the left of every
    // boundary segment, seen from outside the solid.
    let mut directed: BTreeSet<(u32, u32)> = BTreeSet::new();
    for t in &triangles {
        for k in 0..3 {
            directed.insert((t[k], t[(k + 1) % 3]));
        }
    }
    let mut along = 0_usize;
    let mut against = 0_usize;
    for &(a, b) in &segments {
        match (directed.contains(&(a, b)), directed.contains(&(b, a))) {
            (true, false) => along += 1,
            (false, true) => against += 1,
            _ => return Err("the triangles of a face do not fill its boundary"),
        }
    }
    debug_assert_eq!(fixed.len(), cut_lines + real);
    if against == real {
        for t in &mut triangles {
            t.swap(1, 2);
        }
    } else if along != real {
        return Err("the boundary of a face does not agree on which side the face is");
    }
    out.triangles.extend(triangles);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Only the patches with a closed-form projection skip the local search; a
    /// twisted cell sent to the global one took seconds per face.
    #[test]
    fn a_twisted_cell_is_not_piecewise_flat() {
        let patch = |lift: f64| {
            let poles = vec![
                vec![Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0)],
                vec![Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 1.0, lift)],
            ];
            let knots = kern_math::KnotData::new(vec![0.0, 1.0], vec![2, 2]);
            kern_math::BSplineSurface::new(1, 1, poles, None, &knots, &knots).unwrap()
        };
        assert!(piecewise_flat(&patch(0.0)));
        assert!(!piecewise_flat(&patch(0.5)));
    }

    fn thread_ribbons() -> Vec<kern_math::BSplineSurface> {
        let shaft = kern_topo::make_cylinder(4.0, 5.0, Vec3::ZERO, Vec3::Z).unwrap();
        let rod = kern_topo::make_thread(
            &shaft,
            1.25,
            0.7668,
            None,
            false,
            kern_topo::ThreadHand::Right,
            kern_topo::ThreadProfile::Iso,
        )
        .unwrap();
        rod.faces()
            .iter()
            .filter_map(|face| match &face.surface {
                FaceSurface::BSpline(patch) => Some(patch.clone()),
                _ => None,
            })
            .collect()
    }

    /// The local search the mesher uses gives the whole-patch answer for the
    /// middle of a chord, which is what decides whether an edge is split.
    #[test]
    fn the_local_search_agrees_with_the_whole_patch_search() {
        let ribbons = thread_ribbons();
        assert!(!ribbons.is_empty());
        for patch in ribbons.iter().take(2) {
            for k in 0..12 {
                let u = 0.02 + 0.075 * f64::from(k);
                let (p, q) = ((u, 0.1), (u + 0.04, 0.9));
                let (a, b) = (
                    patch.point(p.0, p.1).unwrap(),
                    patch.point(q.0, q.1).unwrap(),
                );
                let middle = (a + b) * 0.5;
                let start = (0.5 * (p.0 + q.0), 0.5 * (p.1 + q.1));
                let (uv, distance, regular) = nearest_from(patch, middle, start).unwrap();
                let whole = patch.project_point(middle).unwrap();
                assert!(regular);
                assert!((distance - whole.distance).abs() <= 1e-9);
                assert!((uv.0 - whole.u).abs() <= 1e-5 && (uv.1 - whole.v).abs() <= 1e-5);
            }
        }
    }

    /// Whatever the start, the distance belongs to a real point of the patch,
    /// so an edge is never left unsplit because the search went astray.
    #[test]
    fn a_bad_start_never_reports_too_small_a_distance() {
        for patch in &thread_ribbons()[..2] {
            let query = patch.point(0.3, 0.5).unwrap() + Vec3::new(0.1, -0.05, 0.02);
            let least = patch.project_point(query).unwrap().distance;
            for start in [(0.0, 0.0), (1.0, 1.0), (0.8, 0.2), (-3.0, 7.0)] {
                let ((u, v), distance, _) = nearest_from(patch, query, start).unwrap();
                assert!(distance >= least - 1e-9);
                assert!((patch.point(u, v).unwrap().distance(query) - distance).abs() <= 1e-9);
            }
        }
    }
}
