//! Triangles for drawing, made face by face from the B-rep.
//!
//! A picture does not need a closed mesh, so this is simpler than a mesher: a
//! trimmed face is cut into horizontal slabs of its `(u, v)` chart and each
//! slab into trapezoids by the even-odd rule. That takes any set of loops
//! (holes, bridges, loops across the seam) and needs no ear clipping.

use std::f64::consts::{FRAC_PI_2, TAU};

use kern_math::{BSplineSurface, Vec3};
use kern_topo::{Face, FaceDomain, FaceId, FaceSurface};

use crate::RenderError;

/// The largest angle one triangle spans on a curved surface, in radians.
pub(crate) const ANGLE_STEP: f64 = TAU / 144.0;

/// How many B-spline cells one unit of `u`, or `v`, needs.
///
/// A spline patch is not an angular chart, so a single quad across it is a
/// chord across every bend in the curve and the drawn solid comes out too
/// small (or too large for a hole) even though the faces are all there. Walk
/// a few iso-lines of the patch, add up how far the tangent turns, and keep
/// the turn of one cell within [`ANGLE_STEP`], the same chord error as a
/// cylinder. One cell per knot span is the floor, so a polyline spline never
/// skips a corner.
fn bspline_step(surface: &BSplineSurface, along_u: bool) -> f64 {
    let (degree_u, degree_v) = surface.degrees();
    let (poles_u, poles_v) = surface.pole_counts();
    let (degree, poles) = if along_u {
        (degree_u, poles_u)
    } else {
        (degree_v, poles_v)
    };
    let ((a, b), (c, d)) = if along_u {
        (surface.domain_u(), surface.domain_v())
    } else {
        (surface.domain_v(), surface.domain_u())
    };
    let span = b - a;
    if !(span > 0.0 && span.is_finite()) {
        return 1.0;
    }
    let spans = poles.saturating_sub(degree).max(1);
    let samples = (16 * spans).clamp(64, 512);
    let mut worst = 0.0_f64;
    for line in 0..=4 {
        let fixed = c + (d - c) * line as f64 / 4.0;
        let mut before: Option<Vec3> = None;
        let mut first_dir: Option<Vec3> = None;
        let mut previous_dir: Option<Vec3> = None;
        let mut turn = 0.0;
        for index in 0..=samples {
            let t = a + span * index as f64 / samples as f64;
            let point = if along_u {
                surface.point(t, fixed)
            } else {
                surface.point(fixed, t)
            };
            let Ok(point) = point else {
                continue;
            };
            if let Some(previous) = before {
                let delta = point - previous;
                let length = delta.norm();
                if length > 1e-12 * (1.0 + point.norm()) {
                    let direction = delta / length;
                    first_dir.get_or_insert(direction);
                    if let Some(previous_dir) = previous_dir {
                        turn += previous_dir
                            .cross(direction)
                            .norm()
                            .atan2(previous_dir.dot(direction));
                    }
                    previous_dir = Some(direction);
                }
            }
            before = Some(point);
        }
        if let (Some(first), Some(last)) = (first_dir, previous_dir) {
            turn += last.cross(first).norm().atan2(last.dot(first));
        }
        worst = worst.max(turn);
    }
    let needed = (worst / ANGLE_STEP).ceil().max(spans as f64).max(1.0);
    needed.min(4096.0) / span
}

/// One triangle with the solid's outward normal at each corner.
pub(crate) struct Triangle {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    /// Whether the face is curved, which is where silhouettes can appear.
    pub curved: bool,
}

/// Whether `u`, and whether `v`, is an angle on this surface.
fn angular(surface: &FaceSurface) -> (bool, bool) {
    match surface {
        FaceSurface::Plane(_) => (false, false),
        FaceSurface::Cylinder(_) | FaceSurface::Cone(_) => (true, false),
        FaceSurface::Sphere(_) | FaceSurface::Torus(_) => (true, true),
        FaceSurface::BSpline(_) => (false, false),
    }
}

/// The outward unit normal of the face at `(u, v)`. At a pole or an apex the
/// derivatives vanish, so the point is moved a little towards `inside`.
pub(crate) fn outward(face: &Face, u: f64, v: f64, inside: (f64, f64)) -> Option<Vec3> {
    let sense = if face.same_sense { 1.0 } else { -1.0 };
    for blend in [0.0, 1e-6, 1e-4, 1e-2] {
        let (a, b) = (u + (inside.0 - u) * blend, v + (inside.1 - v) * blend);
        let Ok((_, du, dv)) = face.surface.d1(a, b) else {
            continue;
        };
        let cross = du.cross(dv);
        let size = cross.norm();
        if size.is_finite() && size > 1e-10 * du.norm2().max(dv.norm2()).max(1e-12) {
            return Some(cross * (sense / size));
        }
    }
    None
}

struct Builder<'a> {
    face: &'a Face,
    id: FaceId,
    out: &'a mut Vec<Triangle>,
}

impl Builder<'_> {
    fn failure(&self) -> RenderError {
        RenderError::Face {
            face: self.id,
            kind: self.face.surface.kind(),
        }
    }

    fn triangle(&mut self, uv: [(f64, f64); 3]) -> Result<(), RenderError> {
        let inside = (
            (uv[0].0 + uv[1].0 + uv[2].0) / 3.0,
            (uv[0].1 + uv[1].1 + uv[2].1) / 3.0,
        );
        let mut p = [Vec3::ZERO; 3];
        let mut n = [Vec3::ZERO; 3];
        for (slot, &(u, v)) in uv.iter().enumerate() {
            p[slot] = self.face.surface.point(u, v).map_err(|_| self.failure())?;
            if !p[slot].is_finite() {
                return Err(self.failure());
            }
        }
        // A sliver with no area draws nothing.
        if (p[1] - p[0]).cross(p[2] - p[0]).norm2() <= 0.0 {
            return Ok(());
        }
        for (slot, &(u, v)) in uv.iter().enumerate() {
            n[slot] = outward(self.face, u, v, inside).ok_or_else(|| self.failure())?;
        }
        self.out.push(Triangle {
            p,
            n,
            curved: !matches!(self.face.surface, FaceSurface::Plane(_)),
        });
        Ok(())
    }

    fn quad(&mut self, corners: [(f64, f64); 4]) -> Result<(), RenderError> {
        let [a, b, c, d] = corners;
        self.triangle([a, b, c])?;
        self.triangle([a, c, d])
    }

    fn grid(
        &mut self,
        u: (f64, f64),
        nu: usize,
        v: (f64, f64),
        nv: usize,
    ) -> Result<(), RenderError> {
        let at = |i: usize, n: usize, range: (f64, f64)| {
            range.0 + (range.1 - range.0) * i as f64 / n as f64
        };
        for j in 0..nv {
            for i in 0..nu {
                let (ua, ub) = (at(i, nu, u), at(i + 1, nu, u));
                let (va, vb) = (at(j, nv, v), at(j + 1, nv, v));
                self.quad([(ua, va), (ub, va), (ub, vb), (ua, vb)])?;
            }
        }
        Ok(())
    }

    /// Fill the even-odd interior of `loops`. With `outside` set, fill what is
    /// outside them instead, within that range of `u`.
    fn fill(
        &mut self,
        loops: &[Vec<(f64, f64)>],
        outside: Option<(f64, f64)>,
        v_range: Option<(f64, f64)>,
    ) -> Result<(), RenderError> {
        let (curved_u, curved_v) = angular(&self.face.surface);
        let (spline_u, spline_v) = match &self.face.surface {
            FaceSurface::BSpline(surface) => (
                Some(bspline_step(surface, true)),
                Some(bspline_step(surface, false)),
            ),
            _ => (None, None),
        };
        // Every loop segment that is not level, lower end first.
        let mut segments: Vec<((f64, f64), (f64, f64))> = Vec::new();
        let mut levels: Vec<f64> = Vec::new();
        for points in loops {
            for (index, &a) in points.iter().enumerate() {
                let b = points[(index + 1) % points.len()];
                if !(a.0.is_finite() && a.1.is_finite()) {
                    return Err(self.failure());
                }
                levels.push(a.1);
                if a.1 < b.1 {
                    segments.push((a, b));
                } else if a.1 > b.1 {
                    segments.push((b, a));
                }
            }
        }
        if let Some((low, high)) = v_range {
            levels.retain(|v| *v > low && *v < high);
            levels.push(low);
            levels.push(high);
        }
        if let Some((left, right)) = outside {
            // A slab must not contain a point where a loop crosses the chart's
            // border, or clamping to the border would bend its side.
            for &(a, b) in &segments {
                for border in [left, right] {
                    if (a.0 - border) * (b.0 - border) < 0.0 {
                        let v = a.1 + (b.1 - a.1) * (border - a.0) / (b.0 - a.0);
                        if v_range.is_none_or(|(low, high)| v > low && v < high) {
                            levels.push(v);
                        }
                    }
                }
            }
        }
        levels.sort_by(f64::total_cmp);
        levels.dedup();
        segments.sort_by(|x, y| x.0.1.total_cmp(&y.0.1));
        let mut next = 0;
        let mut active: Vec<((f64, f64), (f64, f64))> = Vec::new();
        for pair in levels.windows(2) {
            let (low, high) = (pair[0], pair[1]);
            if high - low <= 1e-13 * (1.0 + low.abs()) {
                continue;
            }
            let middle = 0.5 * (low + high);
            while next < segments.len() && segments[next].0.1 < middle {
                active.push(segments[next]);
                next += 1;
            }
            active.retain(|(_, b)| b.1 > middle);
            let u_at = |s: &((f64, f64), (f64, f64)), v: f64| {
                s.0.0 + (s.1.0 - s.0.0) * ((v - s.0.1) / (s.1.1 - s.0.1)).clamp(0.0, 1.0)
            };
            let mut sides: Vec<[f64; 3]> = active
                .iter()
                .map(|s| [u_at(s, low), u_at(s, middle), u_at(s, high)])
                .collect();
            sides.sort_by(|x, y| x[1].total_cmp(&y[1]));
            if let Some((left, right)) = outside {
                let clamped = sides.iter().map(|s| {
                    [
                        s[0].clamp(left, right),
                        s[1].clamp(left, right),
                        s[2].clamp(left, right),
                    ]
                });
                // Loops left of the border still count for the parity.
                let mut bounded = vec![[left; 3]];
                bounded.extend(clamped);
                bounded.push([right; 3]);
                sides = bounded;
            }
            let bend_bands = if curved_v {
                (((high - low) / ANGLE_STEP).ceil() as usize).clamp(1, 4096)
            } else if let Some(step) = spline_v {
                (((high - low) * step).ceil() as usize).clamp(1, 4096)
            } else {
                1
            };
            let across_step = if curved_u {
                Some(1.0 / ANGLE_STEP)
            } else {
                spline_u
            };
            for span in sides.chunks_exact(2) {
                let (l, r) = (span[0], span[1]);
                if r[1] - l[1] <= 0.0 {
                    continue;
                }
                let width = (r[0] - l[0]).max(r[2] - l[2]);
                let cells = if curved_u {
                    ((width / ANGLE_STEP).ceil() as usize).clamp(1, 4096)
                } else if let Some(step) = spline_u {
                    ((width * step).ceil() as usize).clamp(1, 4096)
                } else {
                    1
                };
                // A trimmed chart edge can slope in `u` as it crosses the slab
                // (a helix cut on a cylinder, a slanted end on a thread ribbon).
                // Dividing only along `u` would then run each cell's side
                // straight across that slope, a chord across the bend of the
                // surface; split `v` enough that one band's slope is no wider
                // than one cell.
                let slant = (l[2] - l[0]).abs().max((r[2] - r[0]).abs());
                let bands = match across_step {
                    Some(step) if slant > 0.0 => {
                        bend_bands.max(((slant * step).ceil() as usize).clamp(1, 4096))
                    }
                    _ => bend_bands,
                };
                for band in 0..bands {
                    let t0 = band as f64 / bands as f64;
                    let t1 = (band + 1) as f64 / bands as f64;
                    let (va, vb) = (low + (high - low) * t0, low + (high - low) * t1);
                    let (la, lb) = (l[0] + (l[2] - l[0]) * t0, l[0] + (l[2] - l[0]) * t1);
                    let (ra, rb) = (r[0] + (r[2] - r[0]) * t0, r[0] + (r[2] - r[0]) * t1);
                    for cell in 0..cells {
                        let s0 = cell as f64 / cells as f64;
                        let s1 = (cell + 1) as f64 / cells as f64;
                        self.quad([
                            (la + (ra - la) * s0, va),
                            (la + (ra - la) * s1, va),
                            (lb + (rb - lb) * s1, vb),
                            (lb + (rb - lb) * s0, vb),
                        ])?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Append the triangles of one face.
pub(crate) fn face(face: &Face, id: FaceId, out: &mut Vec<Triangle>) -> Result<(), RenderError> {
    let before = out.len();
    let mut builder = Builder { face, id, out };
    let (curved_u, curved_v) = angular(&face.surface);
    let (spline_u, spline_v) = match &face.surface {
        FaceSurface::BSpline(surface) => (
            Some(bspline_step(surface, true)),
            Some(bspline_step(surface, false)),
        ),
        _ => (None, None),
    };
    let steps = |span: f64, curved: bool, spline: Option<f64>| {
        if curved {
            ((span.abs() / ANGLE_STEP).ceil() as usize).clamp(1, 4096)
        } else if let Some(step) = spline {
            ((span.abs() * step).ceil() as usize).clamp(1, 4096)
        } else {
            1
        }
    };
    match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            builder.grid(
                (*u0, *u1),
                steps(u1 - u0, curved_u, spline_u),
                (*v0, *v1),
                steps(v1 - v0, curved_v, spline_v),
            )?;
        }
        FaceDomain::Disk { radius } => ring(&mut builder, 0.0, *radius)?,
        FaceDomain::Annulus { inner, outer } => ring(&mut builder, *inner, *outer)?,
        FaceDomain::Polygon { points } => builder.fill(std::slice::from_ref(points), None, None)?,
        FaceDomain::Trimmed { loops } => builder.fill(loops, None, None)?,
        FaceDomain::Whole => match face.surface {
            FaceSurface::Sphere(_) => {
                builder.grid((0.0, TAU), 144, (-FRAC_PI_2, FRAC_PI_2), 72)?;
            }
            FaceSurface::Torus(_) => builder.grid((0.0, TAU), 144, (0.0, TAU), 96)?,
            _ => return Err(builder.failure()),
        },
        FaceDomain::Complement { loops } => {
            let (v_range, v_shifts): ((f64, f64), &[f64]) = match face.surface {
                FaceSurface::Sphere(_) => ((-FRAC_PI_2, FRAC_PI_2), &[0.0]),
                FaceSurface::Torus(_) => ((0.0, TAU), &[-TAU, 0.0, TAU]),
                _ => return Err(builder.failure()),
            };
            // The chart is one turn of `u`; a loop across its border is also
            // needed one turn to each side.
            let mut copies = Vec::new();
            for points in loops {
                for du in [-TAU, 0.0, TAU] {
                    for &dv in v_shifts {
                        let moved: Vec<(f64, f64)> =
                            points.iter().map(|&(u, v)| (u + du, v + dv)).collect();
                        let touches =
                            moved.iter().any(|p| p.0 > 0.0) && moved.iter().any(|p| p.0 < TAU);
                        let reaches = moved.iter().any(|p| p.1 > v_range.0)
                            && moved.iter().any(|p| p.1 < v_range.1);
                        if touches && reaches {
                            copies.push(moved);
                        }
                    }
                }
            }
            builder.fill(&copies, Some((0.0, TAU)), Some(v_range))?;
        }
    }
    if builder.out.len() == before {
        return Err(builder.failure());
    }
    Ok(())
}

/// A disk or an annulus of a plane, as rings of quads around its origin.
fn ring(builder: &mut Builder<'_>, inner: f64, outer: f64) -> Result<(), RenderError> {
    let count = 144;
    let at = |radius: f64, i: usize| {
        let angle = TAU * i as f64 / count as f64;
        (radius * angle.cos(), radius * angle.sin())
    };
    for i in 0..count {
        if inner > 0.0 {
            builder.quad([
                at(inner, i),
                at(outer, i),
                at(outer, i + 1),
                at(inner, i + 1),
            ])?;
        } else {
            builder.triangle([(0.0, 0.0), at(outer, i), at(outer, i + 1)])?;
        }
    }
    Ok(())
}
