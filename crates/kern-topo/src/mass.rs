//! Volume, area, centre of mass and inertia of a closed boundary
//! representation, by integrating the divergence theorem over its faces.
//!
//! Ported from OCCT `src/BRepGProp/BRepGProp.cxx` and
//! `src/GProp/GProp_GProps.cxx` (tag V7_8_1): the same outward-normal
//! convention, density one, and the inertia matrix about the centre of mass
//! with the off-diagonals negated. Changed for Rust on 2026-12-14: a face with
//! a simple parameter region uses a tensor Gauss rule over it, while a trimmed
//! face (a boolean result) is integrated exactly along its boundary curves by
//! Green's theorem, so the chord polygon of the chart never enters the number.
//!
//! For a solid with outward normal `n`:
//!
//! * `V = (1/3) ∮ x·n dA`
//! * `∫ x_i dV = (1/4) ∮ x_i (x·n) dA`
//! * `∫ x_i x_j dV = (1/5) ∮ x_i x_j (x·n) dA`
//!
//! Each face integral is a two-dimensional integral over the face's parameter
//! region. On a rectangle, disk, annulus or whole elementary surface a tensor
//! Gauss rule integrates the low frequency trigonometric integrands to round
//! off. A trimmed region is not a rectangle, so its integral is turned into a
//! line integral along the exact edge curves: for a density `g(u, v)`, write
//! `∫∫ g du dv = ∮ G dv` with `G(u, v) = ∫ g(s, v) ds`. The boundary is the
//! face's own wires, so the exact circles, ellipses and traced splines decide
//! the number and no polygon approximation is involved.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::OnceLock;

use kern_math::Vec3;

use crate::error::ShapeError;
use crate::shape::{FaceDomain, FaceSurface, Shape, Solid, WireKind};

/// A solid's mass properties. The inertia components are about the centre of
/// mass, ordered `Ixx, Iyy, Izz, Ixy, Ixz, Iyz`, with the products of inertia
/// carrying the same sign as OCCT's `GProp_GProps::MatrixOfInertia`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassProperties {
    /// Volume enclosed by the boundary.
    pub volume: f64,
    /// Total area of the faces.
    pub area: f64,
    /// Centre of mass.
    pub center: Vec3,
    /// Inertia about the centre of mass.
    pub inertia: [f64; 6],
}

/// 16-point Gauss-Legendre nodes and weights on `[-1, 1]`.
const GAUSS_16: [(f64, f64); 16] = [
    (-0.989_400_934_991_649_9, 0.027_152_459_411_754_1),
    (-0.944_575_023_073_232_6, 0.062_253_523_938_647_9),
    (-0.865_631_202_387_831_8, 0.095_158_511_682_492_8),
    (-0.755_404_408_355_003, 0.124_628_971_255_533_9),
    (-0.617_876_244_402_643_8, 0.149_595_988_816_576_7),
    (-0.458_016_777_657_227_4, 0.169_156_519_395_002_5),
    (-0.281_603_550_779_258_9, 0.182_603_415_044_923_6),
    (-0.095_012_509_837_637_4, 0.189_450_610_455_068_5),
    (0.095_012_509_837_637_4, 0.189_450_610_455_068_5),
    (0.281_603_550_779_258_9, 0.182_603_415_044_923_6),
    (0.458_016_777_657_227_4, 0.169_156_519_395_002_5),
    (0.617_876_244_402_643_8, 0.149_595_988_816_576_7),
    (0.755_404_408_355_003, 0.124_628_971_255_533_9),
    (0.865_631_202_387_831_8, 0.095_158_511_682_492_8),
    (0.944_575_023_073_232_6, 0.062_253_523_938_647_9),
    (0.989_400_934_991_649_9, 0.027_152_459_411_754_1),
];

/// 8-point Gauss-Legendre nodes and weights on `[-1, 1]`.
const GAUSS_8: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
];

/// 4-point Gauss-Legendre nodes and weights on `[-1, 1]`.
const GAUSS_4: [(f64, f64); 4] = [
    (-0.861_136_311_594_052_6, 0.347_854_845_137_453_8),
    (-0.339_981_043_584_856_3, 0.652_145_154_862_546_1),
    (0.339_981_043_584_856_3, 0.652_145_154_862_546_1),
    (0.861_136_311_594_052_6, 0.347_854_845_137_453_8),
];

/// One quadrature point of one face: the surface parameters, the jacobian from
/// the unit square to those parameters, and the parameters themselves.
struct Station {
    u: f64,
    v: f64,
    weight: f64,
}

/// The surface parameter ranges and jacobian of a face region.
fn stations(shape: &Shape, face_id: usize) -> Result<Vec<Station>, ShapeError> {
    let face = shape.face(face_id);
    let mut out = Vec::with_capacity(GAUSS_16.len() * GAUSS_16.len());
    match &face.domain {
        FaceDomain::Rectangle { u0, u1, v0, v1 } => {
            let (u0, u1, v0, v1) = (*u0, *u1, *v0, *v1);
            if !(u0.is_finite() && u1.is_finite() && v0.is_finite() && v1.is_finite())
                || !(u1 > u0 && v1 > v0)
            {
                return Err(ShapeError::BadFaceDomain { face: face_id });
            }
            let du = u1 - u0;
            let dv = v1 - v0;
            for &(xa, wa) in &GAUSS_16 {
                for &(xb, wb) in &GAUSS_16 {
                    out.push(Station {
                        u: u0 + du * 0.5 * (xa + 1.0),
                        v: v0 + dv * 0.5 * (xb + 1.0),
                        weight: wa * wb * 0.25 * du * dv,
                    });
                }
            }
            Ok(out)
        }
        FaceDomain::Disk { radius } => {
            let radius = *radius;
            if !radius.is_finite() || radius <= 0.0 {
                return Err(ShapeError::BadFaceDomain { face: face_id });
            }
            for &(xa, wa) in &GAUSS_16 {
                for &(xb, wb) in &GAUSS_16 {
                    let rho = radius * 0.5 * (xa + 1.0);
                    let theta = TAU * 0.5 * (xb + 1.0);
                    out.push(Station {
                        u: rho * theta.cos(),
                        v: rho * theta.sin(),
                        weight: wa * wb * 0.25 * radius * TAU * rho,
                    });
                }
            }
            Ok(out)
        }
        FaceDomain::Annulus { inner, outer } => {
            let (inner, outer) = (*inner, *outer);
            if !(inner.is_finite() && outer.is_finite()) || inner < 0.0 || outer <= inner {
                return Err(ShapeError::BadFaceDomain { face: face_id });
            }
            let width = outer - inner;
            for &(xa, wa) in &GAUSS_16 {
                for &(xb, wb) in &GAUSS_16 {
                    let rho = inner + width * 0.5 * (xa + 1.0);
                    let theta = TAU * 0.5 * (xb + 1.0);
                    out.push(Station {
                        u: rho * theta.cos(),
                        v: rho * theta.sin(),
                        weight: wa * wb * 0.25 * width * TAU * rho,
                    });
                }
            }
            Ok(out)
        }
        FaceDomain::Polygon { points } => {
            let triangles =
                triangulate_polygon(points).ok_or(ShapeError::BadFaceDomain { face: face_id })?;
            for triangle in triangles {
                triangle_stations(&mut out, &triangle, 1.0)?;
            }
            Ok(out)
        }
        FaceDomain::Trimmed { loops } => {
            let triangles = crate::region::triangulate_region(loops);
            let triangles = triangles.ok_or(ShapeError::BadFaceDomain { face: face_id })?;
            for triangle in triangles {
                triangle_stations(&mut out, &triangle, 1.0)?;
            }
            Ok(out)
        }
        FaceDomain::Complement { loops } => {
            // The whole surface, less the removed pieces. The loops are in the
            // surface's own chart; a loop may straddle the periodic seam, and
            // subtracting it in its unwrapped coordinates removes each point
            // of the surface exactly once.
            whole_stations(&mut out, face, face_id)?;
            for loop_points in loops {
                let triangles = crate::mass::triangulate_polygon(loop_points)
                    .ok_or(ShapeError::BadFaceDomain { face: face_id })?;
                for triangle in triangles {
                    triangle_stations(&mut out, &triangle, -1.0)?;
                }
            }
            Ok(out)
        }
        FaceDomain::Whole => {
            whole_stations(&mut out, face, face_id)?;
            Ok(out)
        }
    }
}

/// The Gauss stations of the whole sphere or torus chart.
fn whole_stations(
    out: &mut Vec<Station>,
    face: &crate::shape::Face,
    face_id: usize,
) -> Result<(), ShapeError> {
    let (u0, u1, v0, v1) = match face.surface {
        FaceSurface::Sphere(_) => (0.0, TAU, -FRAC_PI_2, FRAC_PI_2),
        FaceSurface::Torus(_) => (0.0, TAU, 0.0, TAU),
        _ => return Err(ShapeError::UnsupportedFaceDomain { face: face_id }),
    };
    let du = u1 - u0;
    let dv = v1 - v0;
    for &(xa, wa) in &GAUSS_16 {
        for &(xb, wb) in &GAUSS_16 {
            out.push(Station {
                u: u0 + du * 0.5 * (xa + 1.0),
                v: v0 + dv * 0.5 * (xb + 1.0),
                weight: wa * wb * 0.25 * du * dv,
            });
        }
    }
    Ok(())
}

/// The ten integrals one face contributes to the mass properties.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Moment {
    /// Surface area.
    area: f64,
    /// Volume flux `(1/3) ∫ x·n dA`.
    volume: f64,
    /// First moments of volume.
    first: [f64; 3],
    /// Second moments of volume.
    second: [[f64; 3]; 3],
}

impl Moment {
    /// The surface area part.
    pub(crate) fn area(&self) -> f64 {
        self.area
    }

    /// Add `other * scale` to this moment.
    fn add_scaled(&mut self, other: &Moment, scale: f64) {
        self.area += other.area * scale;
        self.volume += other.volume * scale;
        for i in 0..3 {
            self.first[i] += other.first[i] * scale;
            for j in 0..3 {
                self.second[i][j] += other.second[i][j] * scale;
            }
        }
    }

    /// This moment multiplied by `scale`.
    fn scaled(mut self, scale: f64) -> Self {
        self.area *= scale;
        self.volume *= scale;
        for value in &mut self.first {
            *value *= scale;
        }
        for row in &mut self.second {
            for value in row {
                *value *= scale;
            }
        }
        self
    }
}

/// A point near the middle of the shape, used as the origin for the mass
/// integrals.
///
/// The divergence formulas are exact for any origin, but integrating about
/// the world origin makes every face's flux and moments carry the large
/// translation terms `origin . n`, `origin_i (origin . n)` and so on. Their
/// sum over the closed boundary cancels analytically, not numerically, so a
/// part built far from the origin loses most of its digits to cancellation.
/// Measuring every face relative to a point at the part keeps the integrands
/// of the order of the part's own size. The choice only affects rounding, and
/// a slightly different point would change the result by round off too; using
/// the exact box centre keeps the cached face moments and the full mass pass
/// on the same origin.
fn reference_point(shape: &Shape) -> Vec3 {
    match crate::csg::bounds(shape) {
        Ok((low, high))
            if low.x.is_finite()
                && low.y.is_finite()
                && low.z.is_finite()
                && high.x.is_finite()
                && high.y.is_finite()
                && high.z.is_finite() =>
        {
            low + (high - low) * 0.5
        }
        _ => Vec3::ZERO,
    }
}

/// The integrand of the mass integrals at one surface parameter, per unit of
/// `du dv`, about `reference`.
///
/// `sense` is the face's outward orientation: `+1` when the surface normal
/// `dS/du x dS/dv` is the outward normal, `-1` when it is reversed.
fn density(
    surface: &FaceSurface,
    u: f64,
    v: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let (point, du, dv) = surface.d1(u, v)?;
    let normal = du.cross(dv);
    let jacobian = normal.norm();
    if !jacobian.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    // `normal` already carries the jacobian, so `relative . normal` is the
    // flux per unit parameter area about the reference point.
    let relative = point - reference;
    let flux = sense * relative.dot(normal);
    let p = [relative.x, relative.y, relative.z];
    let mut second = [[0.0_f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            second[i][j] = 0.2 * p[i] * p[j] * flux;
        }
    }
    Ok(Moment {
        area: jacobian,
        volume: flux / 3.0,
        first: [0.25 * p[0] * flux, 0.25 * p[1] * flux, 0.25 * p[2] * flux],
        second,
    })
}

/// The area and volume components of [`density`], with the same arithmetic.
/// The chart-tensor cross-check only consumes these two numbers, so it skips
/// the first and second volume moments of every quadrature station.
fn density_area_volume(
    surface: &FaceSurface,
    u: f64,
    v: f64,
    sense: f64,
    reference: Vec3,
) -> Result<(f64, f64), ShapeError> {
    let (point, du, dv) = surface.d1(u, v)?;
    let normal = du.cross(dv);
    let jacobian = normal.norm();
    if !jacobian.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let relative = point - reference;
    let flux = sense * relative.dot(normal);
    Ok((jacobian, flux / 3.0))
}

/// [`density`] for a bare B-spline surface, so the antiderivative integral
/// does not have to rewrap the surface on every node.
fn density_spline(
    spline: &kern_math::BSplineSurface,
    u: f64,
    v: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let (point, du, dv) = spline.first_derivatives(u, v)?;
    let normal = du.cross(dv);
    let jacobian = normal.norm();
    if !jacobian.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let relative = point - reference;
    let flux = sense * relative.dot(normal);
    let p = [relative.x, relative.y, relative.z];
    let mut second = [[0.0_f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            second[i][j] = 0.2 * p[i] * p[j] * flux;
        }
    }
    Ok(Moment {
        area: jacobian,
        volume: flux / 3.0,
        first: [0.25 * p[0] * flux, 0.25 * p[1] * flux, 0.25 * p[2] * flux],
        second,
    })
}

/// The mass integrals of one B-spline rectangle, by a composite tensor Gauss
/// rule over every knot span, with the panels doubled until two levels agree.
fn bspline_rectangle_moment(
    shape: &Shape,
    face_id: usize,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let face = shape.face(face_id);
    let FaceSurface::BSpline(_) = &face.surface else {
        return Err(ShapeError::UnsupportedFaceDomain { face: face_id });
    };
    let FaceDomain::Rectangle { u0, u1, v0, v1 } = face.domain else {
        return Err(ShapeError::UnsupportedFaceDomain { face: face_id });
    };
    if !(u0.is_finite() && u1.is_finite() && v0.is_finite() && v1.is_finite())
        || !(u1 > u0 && v1 > v0)
    {
        return Err(ShapeError::BadFaceDomain { face: face_id });
    }
    let sense = if face.same_sense { 1.0 } else { -1.0 };
    if let FaceSurface::BSpline(spline) = &face.surface {
        if let Some(moment) =
            bspline_rectangle_moment_ruled(spline, u0, u1, v0, v1, sense, reference)?
        {
            return Ok(moment);
        }
    }
    let mut previous: Option<Moment> = None;
    for panels in [1usize, 2, 4, 8] {
        let moment = bspline_rectangle_moment_panels(
            &face.surface,
            u0,
            u1,
            v0,
            v1,
            sense,
            panels,
            reference,
        )?;
        if let Some(old) = previous {
            if moment_converged(&old, &moment) {
                return Ok(moment);
            }
        }
        previous = Some(moment);
    }
    bspline_rectangle_moment_adaptive(&face.surface, u0, u1, v0, v1, sense, reference)
}

/// A parameter rectangle of a B-spline face.
#[derive(Debug, Clone, Copy)]
struct PanelRect {
    ua: f64,
    ub: f64,
    va: f64,
    vb: f64,
}

/// A rectangle of a B-spline face waiting to be refined, with its moment from
/// the fine Gauss rule and the estimated error from the coarse rule.
#[derive(Debug, Clone, Copy)]
struct AdaptivePanel {
    rect: PanelRect,
    moment: Moment,
    error: f64,
}

/// The moment of one parameter rectangle by a tensor Gauss rule.
fn bspline_panel_moment(
    surface: &FaceSurface,
    rect: PanelRect,
    nodes: &[(f64, f64)],
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let half_u = 0.5 * (rect.ub - rect.ua);
    let middle_u = 0.5 * (rect.ua + rect.ub);
    let half_v = 0.5 * (rect.vb - rect.va);
    let middle_v = 0.5 * (rect.va + rect.vb);
    let mut total = Moment::default();
    for &(xa, wa) in nodes {
        let u = middle_u + half_u * xa;
        let weight_u = wa * half_u;
        for &(xb, wb) in nodes {
            let v = middle_v + half_v * xb;
            let cell = density(surface, u, v, sense, reference)?;
            total.add_scaled(&cell, weight_u * wb * half_v);
        }
    }
    Ok(total)
}

/// Adaptive fallback for a B-spline face whose uniform panel refinement has not
/// settled: a face can have a small region where its parameter chart nearly
/// folds, so the Jacobian varies on a much smaller scale than the rest of the
/// face. Panels are split only where the 8- and 16-point rules disagree, until
/// the sum of their differences meets the same relative tolerance as
/// [`moment_converged`].
fn bspline_rectangle_moment_adaptive(
    surface: &FaceSurface,
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let FaceSurface::BSpline(spline) = surface else {
        return Err(ShapeError::UnsupportedFaceDomain { face: 0 });
    };
    let (domain_u0, domain_u1) = spline.domain_u();
    let (domain_v0, domain_v1) = spline.domain_v();
    let u0 = u0.max(domain_u0);
    let u1 = u1.min(domain_u1);
    let v0 = v0.max(domain_v0);
    let v1 = v1.min(domain_v1);
    if !(u1 > u0 && v1 > v0) {
        return Err(ShapeError::BadFaceDomain { face: 0 });
    }
    let u_panels = bspline_panels(spline.expanded_knots_u(), u0, u1, 8);
    let v_panels = bspline_panels(spline.expanded_knots_v(), v0, v1, 8);
    let mut leaves = Vec::with_capacity(u_panels.len() * v_panels.len());
    let mut total = Moment::default();
    let mut error = 0.0_f64;
    for &(ua, ub) in &u_panels {
        for &(va, vb) in &v_panels {
            let rect = PanelRect { ua, ub, va, vb };
            let fine = bspline_panel_moment(surface, rect, &GAUSS_16, sense, reference)?;
            let coarse = bspline_panel_moment(surface, rect, &GAUSS_8, sense, reference)?;
            let panel_error = moment_delta(&fine, &coarse);
            total.add_scaled(&fine, 1.0);
            error += panel_error;
            leaves.push(AdaptivePanel {
                rect,
                moment: fine,
                error: panel_error,
            });
        }
    }
    let max_splits = 4096;
    let mut splits = 0;
    while error > 1e-11 * moment_magnitude(&total) {
        if splits >= max_splits {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the mass quadrature of a b-spline surface face did not converge"
                    .to_string(),
            });
        }
        let Some(index) = leaves
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.error.total_cmp(&b.1.error))
            .map(|(index, _)| index)
        else {
            break;
        };
        let old = leaves[index];
        let rect = old.rect;
        if old.error <= 0.0
            || !(rect.ub > rect.ua && rect.vb > rect.va)
            || (rect.ub - rect.ua) <= 1e-14 * (1.0 + rect.ua.abs().max(rect.ub.abs()))
            || (rect.vb - rect.va) <= 1e-14 * (1.0 + rect.va.abs().max(rect.vb.abs()))
        {
            return Err(ShapeError::UnsupportedFeature {
                detail: "the mass quadrature of a b-spline surface face did not converge"
                    .to_string(),
            });
        }
        let middle_u = 0.5 * (rect.ua + rect.ub);
        let middle_v = 0.5 * (rect.va + rect.vb);
        let children: [PanelRect; 4] = [
            PanelRect {
                ua: rect.ua,
                ub: middle_u,
                va: rect.va,
                vb: middle_v,
            },
            PanelRect {
                ua: middle_u,
                ub: rect.ub,
                va: rect.va,
                vb: middle_v,
            },
            PanelRect {
                ua: rect.ua,
                ub: middle_u,
                va: middle_v,
                vb: rect.vb,
            },
            PanelRect {
                ua: middle_u,
                ub: rect.ub,
                va: middle_v,
                vb: rect.vb,
            },
        ];
        leaves.swap_remove(index);
        total.add_scaled(&old.moment, -1.0);
        error -= old.error;
        for &rect in &children {
            let fine = bspline_panel_moment(surface, rect, &GAUSS_16, sense, reference)?;
            let coarse = bspline_panel_moment(surface, rect, &GAUSS_8, sense, reference)?;
            let panel_error = moment_delta(&fine, &coarse);
            total.add_scaled(&fine, 1.0);
            error += panel_error;
            leaves.push(AdaptivePanel {
                rect,
                moment: fine,
                error: panel_error,
            });
        }
        if error < 0.0 {
            error = 0.0;
        }
        splits += 1;
    }
    Ok(total)
}

/// The exact mass integrals of a ruled degree-(1, 1) B-spline rectangle, or
/// `None` when the surface is not such a strip.
///
/// A ruled strip has every pole rectangle a parallelogram, so on each knot
/// span the surface is `A + fu U + fv V` with constant vectors `U` and `V`.
/// Its normal and area element are constant on the span, the density is a
/// polynomial of degree at most three in each of `u` and `v`, and a four
/// point Gauss rule per span integrates it exactly. This is the same solid as
/// the individual planar strips it replaces, at a small fraction of the cost
/// of the adaptive composite rule.
fn bspline_rectangle_moment_ruled(
    spline: &kern_math::BSplineSurface,
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Option<Moment>, ShapeError> {
    if spline.degrees() != (1, 1) || spline.is_rational() {
        return Ok(None);
    }
    let poles = spline.poles();
    let (rows, columns) = spline.pole_counts();
    let scale = poles
        .iter()
        .flat_map(|row| row.iter())
        .fold(1.0_f64, |largest, pole| {
            largest
                .max(pole.x.abs())
                .max(pole.y.abs())
                .max(pole.z.abs())
        });
    for i in 0..rows - 1 {
        for j in 0..columns - 1 {
            let twist = poles[i + 1][j + 1] - poles[i + 1][j] - poles[i][j + 1] + poles[i][j];
            if twist.norm() > 1e-12 * scale {
                return Ok(None);
            }
        }
    }
    let (domain_u0, domain_u1) = spline.domain_u();
    let (domain_v0, domain_v1) = spline.domain_v();
    let u0 = u0.max(domain_u0);
    let u1 = u1.min(domain_u1);
    let v0 = v0.max(domain_v0);
    let v1 = v1.min(domain_v1);
    if !(u1 > u0 && v1 > v0) {
        return Err(ShapeError::BadFaceDomain { face: 0 });
    }
    let expanded_u = spline.expanded_knots_u();
    let expanded_v = spline.expanded_knots_v();
    let mut total = Moment::default();
    for i in 0..rows - 1 {
        let (span_u0, span_u1) = (expanded_u[i + 1], expanded_u[i + 2]);
        // Only the part of the span inside the face's rectangle contributes.
        let (ua, ub) = (span_u0.max(u0), span_u1.min(u1));
        if ub <= ua {
            continue;
        }
        let span_u = span_u1 - span_u0;
        let fraction_u = (ub - ua) / span_u;
        let middle_u = (0.5 * (ua + ub) - span_u0) / span_u;
        for j in 0..columns - 1 {
            let (span_v0, span_v1) = (expanded_v[j + 1], expanded_v[j + 2]);
            let (va, vb) = (span_v0.max(v0), span_v1.min(v1));
            if vb <= va {
                continue;
            }
            let span_v = span_v1 - span_v0;
            let fraction_v = (vb - va) / span_v;
            let middle_v = (0.5 * (va + vb) - span_v0) / span_v;
            let a = poles[i][j];
            let full_u = poles[i + 1][j] - a;
            let full_v = poles[i][j + 1] - a;
            // The clipped rectangle is itself one affine cell: its edge
            // vectors are the span's scaled by the clipped fractions, and its
            // corner is the full cell's corner moved to that sub-rectangle.
            let u_vec = full_u * fraction_u;
            let v_vec = full_v * fraction_v;
            let corner =
                a + full_u * (middle_u - 0.5 * fraction_u) + full_v * (middle_v - 0.5 * fraction_v);
            let normal = u_vec.cross(v_vec);
            let area_element = normal.norm();
            let r = corner - reference;
            // `u_vec` and `v_vec` lie in the span's plane, so the flux is the
            // same everywhere on it: only the centroid and the spread of the
            // linear map enter the moments.
            let flux = sense * r.dot(normal);
            let centre = r + (u_vec + v_vec) * 0.5;
            let p = [centre.x, centre.y, centre.z];
            let u_value = [u_vec.x, u_vec.y, u_vec.z];
            let v_value = [v_vec.x, v_vec.y, v_vec.z];
            let mut moment = Moment {
                area: area_element,
                volume: flux / 3.0,
                first: [0.25 * p[0] * flux, 0.25 * p[1] * flux, 0.25 * p[2] * flux],
                second: [[0.0; 3]; 3],
            };
            for row in 0..3 {
                for column in 0..3 {
                    let covariance =
                        (u_value[row] * u_value[column] + v_value[row] * v_value[column]) / 12.0;
                    moment.second[row][column] = 0.2 * flux * (p[row] * p[column] + covariance);
                }
            }
            total.add_scaled(&moment, 1.0);
        }
    }
    Ok(Some(total))
}

/// The total size of a moment, used as the scale for convergence.
fn moment_magnitude(moment: &Moment) -> f64 {
    let mut total = moment.area.abs() + moment.volume.abs();
    for value in moment.first {
        total += value.abs();
    }
    for row in moment.second {
        for value in row {
            total += value.abs();
        }
    }
    total
}

/// The absolute difference between two moments, summed over every component.
fn moment_delta(one: &Moment, other: &Moment) -> f64 {
    let difference = |a: f64, b: f64| (a - b).abs();
    let mut delta = difference(one.area, other.area) + difference(one.volume, other.volume);
    for index in 0..3 {
        delta += difference(one.first[index], other.first[index]);
        for column in 0..3 {
            delta += difference(one.second[index][column], other.second[index][column]);
        }
    }
    delta
}

/// Whether two levels of the adaptive quadrature agree to a tight relative
/// tolerance over every moment component.
fn moment_converged(one: &Moment, other: &Moment) -> bool {
    let scale = moment_magnitude(one).max(moment_magnitude(other));
    moment_delta(one, other) <= 1e-11 * scale
}

/// The panel intervals of `[low, high]` split at the distinct interior knots
/// and then into `panels` equal pieces per span.
fn bspline_panels(knots: &[f64], low: f64, high: f64, panels: usize) -> Vec<(f64, f64)> {
    let mut breaks = vec![low];
    for &knot in knots {
        if knot > low && knot < high && breaks.last().is_none_or(|&previous| knot > previous) {
            breaks.push(knot);
        }
    }
    if high > *breaks.last().unwrap_or(&low) {
        breaks.push(high);
    }
    let mut out = Vec::with_capacity((breaks.len() - 1) * panels);
    for pair in breaks.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b <= a {
            continue;
        }
        let step = (b - a) / panels as f64;
        for panel in 0..panels {
            let lo = a + step * panel as f64;
            let hi = if panel + 1 == panels {
                b
            } else {
                a + step * (panel + 1) as f64
            };
            out.push((lo, hi));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn bspline_rectangle_moment_panels(
    surface: &FaceSurface,
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
    sense: f64,
    panels: usize,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let FaceSurface::BSpline(spline) = surface else {
        return Err(ShapeError::UnsupportedFaceDomain { face: 0 });
    };
    let (domain_u0, domain_u1) = spline.domain_u();
    let (domain_v0, domain_v1) = spline.domain_v();
    let u0 = u0.max(domain_u0);
    let u1 = u1.min(domain_u1);
    let v0 = v0.max(domain_v0);
    let v1 = v1.min(domain_v1);
    if !(u1 > u0 && v1 > v0) {
        return Err(ShapeError::BadFaceDomain { face: 0 });
    }
    let u_panels = bspline_panels(spline.expanded_knots_u(), u0, u1, panels);
    let v_panels = bspline_panels(spline.expanded_knots_v(), v0, v1, panels);
    let mut total = Moment::default();
    for &(ua, ub) in &u_panels {
        let half_u = 0.5 * (ub - ua);
        let middle_u = 0.5 * (ua + ub);
        for &(xa, wa) in &GAUSS_16 {
            let u = middle_u + half_u * xa;
            let weight_u = wa * half_u;
            for &(va, vb) in &v_panels {
                let half_v = 0.5 * (vb - va);
                let middle_v = 0.5 * (va + vb);
                for &(xb, wb) in &GAUSS_16 {
                    let v = middle_v + half_v * xb;
                    let cell = density(surface, u, v, sense, reference)?;
                    total.add_scaled(&cell, weight_u * wb * half_v);
                }
            }
        }
    }
    Ok(total)
}

/// The antiderivative `G(u, v) = ∫_0^u g(s, v) ds` of a B-spline surface density,
/// by a Gauss rule over each knot span below `u`.
fn bspline_antiderivative(
    surface: &FaceSurface,
    u: f64,
    v: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    if !u.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let FaceSurface::BSpline(spline) = surface else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let (first, last) = spline.domain_u();
    if u <= first {
        return Ok(Moment::default());
    }
    if u <= last {
        return bspline_integral(spline, u, v, sense, reference);
    }
    // A closed chart walks the seam edge at `u = last` after the same edge
    // at `u = first`, so the unwrapped boundary parameter runs past the
    // domain by whole periods. Going once round the closed direction adds the
    // full-period integral `bspline_integral(last)` to the antiderivative.
    let period = last - first;
    if !(period.is_finite() && period > 0.0) {
        return Err(ShapeError::UnsupportedSolid);
    }
    let turns = ((u - first) / period).floor();
    let remainder = u - turns * period;
    let mut total = Moment::default();
    if turns != 0.0 {
        let whole = bspline_integral(spline, last, v, sense, reference)?;
        total.add_scaled(&whole, turns);
    }
    if remainder > first {
        let partial = bspline_integral(spline, remainder.min(last), v, sense, reference)?;
        total.add_scaled(&partial, 1.0);
    }
    Ok(total)
}

/// The antiderivative integral over `[first, u]` inside the surface's own
/// domain, split at every interior knot.
fn bspline_integral(
    spline: &kern_math::BSplineSurface,
    u: f64,
    v: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let (first, last) = spline.domain_u();
    let u = u.clamp(first, last);
    if u <= first {
        return Ok(Moment::default());
    }
    let mut bounds = vec![first];
    for &knot in spline.expanded_knots_u() {
        if knot > first && knot < u && bounds.last().is_none_or(|&previous| knot > previous) {
            bounds.push(knot);
        }
    }
    if u > *bounds.last().unwrap_or(&first) {
        bounds.push(u);
    }
    let mut total = Moment::default();
    for pair in bounds.windows(2) {
        let (low, high) = (pair[0], pair[1]);
        if high <= low {
            continue;
        }
        // Two panels per knot span keep the tensor Gauss rule well past
        // the accuracy the corpus checks; the integrand is analytic on
        // each span.
        let step = (high - low) * 0.5;
        for panel in 0..2 {
            let lo = low + step * panel as f64;
            let hi = lo + step;
            let half = 0.5 * (hi - lo);
            let middle = 0.5 * (lo + hi);
            for &(node, weight) in &GAUSS_16 {
                let s = middle + half * node;
                let cell = density_spline(spline, s, v, sense, reference)?;
                total.add_scaled(&cell, weight * half);
            }
        }
    }
    Ok(total)
}

// The antiderivative `G(u, v) = ∫_0^u g(s, v) ds` of the density.
//
// A plane's density is a polynomial in `u` of degree at most three, so one
// eight node Gauss rule integrates it exactly. On a surface of revolution
// every density component is a trigonometric polynomial whose harmonics stop
// at three; twelve equally spaced samples recover its Fourier series exactly,
// and the series integrates term by term for any `u`, not just a short one.
// The boundary pieces therefore stay free of the step size that a plain Gauss
// rule would need when a loop winds several turns.
//
// Number of equally spaced samples and harmonics of the `u` trigonometric
// polynomial on a surface of revolution.
const REV_SAMPLES: usize = 12;
const REV_HARMONICS: usize = 5;

/// The `cos(s * h)` and `sin(s * h)` values at the twelve fixed sample angles
/// and five harmonics. The angles never change, so evaluating them on every
/// boundary station spent most of the trimmed-surface integration in libm.
fn rev_trig() -> &'static [[(f64, f64); REV_HARMONICS + 1]; REV_SAMPLES] {
    static TABLE: OnceLock<[[(f64, f64); REV_HARMONICS + 1]; REV_SAMPLES]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let step = TAU / REV_SAMPLES as f64;
        let mut table = [[(0.0, 0.0); REV_HARMONICS + 1]; REV_SAMPLES];
        for (sample, row) in table.iter_mut().enumerate() {
            let angle_step = step * sample as f64;
            for (harmonic, slot) in row.iter_mut().enumerate().skip(1) {
                let angle = angle_step * harmonic as f64;
                *slot = (angle.cos(), angle.sin());
            }
        }
        table
    })
}

/// The Fourier coefficients of the density in `u`, at one fixed `v`.
#[derive(Clone, Copy)]
struct RevCoefficients {
    mean: Moment,
    cosine: [Moment; REV_HARMONICS + 1],
    sine: [Moment; REV_HARMONICS + 1],
}

impl RevCoefficients {
    fn compute(
        surface: &FaceSurface,
        v: f64,
        sense: f64,
        reference: Vec3,
    ) -> Result<Self, ShapeError> {
        let step = TAU / REV_SAMPLES as f64;
        let trig = rev_trig();
        let mut mean = Moment::default();
        let mut cosine = [Moment::default(); REV_HARMONICS + 1];
        let mut sine = [Moment::default(); REV_HARMONICS + 1];
        for (sample, row) in trig.iter().enumerate() {
            let s = step * sample as f64;
            let cell = density(surface, s, v, sense, reference)?;
            mean.add_scaled(&cell, 1.0 / REV_SAMPLES as f64);
            for harmonic in 1..=REV_HARMONICS {
                let (cos, sin) = row[harmonic];
                cosine[harmonic].add_scaled(&cell, 2.0 * cos / REV_SAMPLES as f64);
                sine[harmonic].add_scaled(&cell, 2.0 * sin / REV_SAMPLES as f64);
            }
        }
        Ok(Self { mean, cosine, sine })
    }

    fn at(&self, u: f64) -> Moment {
        let mut total = Moment::default();
        total.add_scaled(&self.mean, u);
        for harmonic in 1..=REV_HARMONICS {
            let angle = u * harmonic as f64;
            let order = harmonic as f64;
            total.add_scaled(&self.cosine[harmonic], angle.sin() / order);
            total.add_scaled(&self.sine[harmonic], (1.0 - angle.cos()) / order);
        }
        total
    }
}

/// `G(u, v)` with the constant terms of repeated face work hoisted.
///
/// On a plane the normal, jacobian and frame stay fixed for every station; on
/// a surface of revolution the Fourier coefficients depend on `v` and not on
/// `u`, so a circle boundary at constant `v` computes them once instead of
/// once per Gauss node. Every value keeps the original arithmetic.
enum AntiderivativeCache<'a> {
    Plane {
        plane: &'a kern_math::Plane,
        sense: f64,
        reference: Vec3,
        data: Option<(Vec3, f64)>,
    },
    Revolution {
        surface: &'a FaceSurface,
        sense: f64,
        reference: Vec3,
        last: Option<(u64, Box<RevCoefficients>)>,
    },
    Spline {
        surface: &'a FaceSurface,
        sense: f64,
        reference: Vec3,
    },
}

impl<'a> AntiderivativeCache<'a> {
    fn new(surface: &'a FaceSurface, sense: f64, reference: Vec3) -> Self {
        match surface {
            FaceSurface::Plane(plane) => Self::Plane {
                plane,
                sense,
                reference,
                data: None,
            },
            FaceSurface::BSpline(_) => Self::Spline {
                surface,
                sense,
                reference,
            },
            _ => Self::Revolution {
                surface,
                sense,
                reference,
                last: None,
            },
        }
    }

    fn value(&mut self, u: f64, v: f64) -> Result<Moment, ShapeError> {
        if !u.is_finite() {
            return Err(ShapeError::NotFinite);
        }
        match self {
            Self::Plane {
                plane,
                sense,
                reference,
                data,
            } => {
                let (normal, jacobian) = match *data {
                    Some(known) => known,
                    None => {
                        let frame = plane.frame();
                        let normal = frame.x().cross(frame.y());
                        let jacobian = normal.norm();
                        if !jacobian.is_finite() {
                            return Err(ShapeError::NotFinite);
                        }
                        *data = Some((normal, jacobian));
                        (normal, jacobian)
                    }
                };
                let half = 0.5 * u;
                let mut total = Moment::default();
                for &(node, weight) in &GAUSS_8 {
                    let s = half + half * node;
                    let point = plane.point(s, v)? - *reference;
                    let flux = *sense * point.dot(normal);
                    let p = [point.x, point.y, point.z];
                    let mut second = [[0.0_f64; 3]; 3];
                    for i in 0..3 {
                        for j in 0..3 {
                            second[i][j] = 0.2 * p[i] * p[j] * flux;
                        }
                    }
                    let cell = Moment {
                        area: jacobian,
                        volume: flux / 3.0,
                        first: [0.25 * p[0] * flux, 0.25 * p[1] * flux, 0.25 * p[2] * flux],
                        second,
                    };
                    total.add_scaled(&cell, weight * half);
                }
                Ok(total)
            }
            Self::Spline {
                surface,
                sense,
                reference,
            } => bspline_antiderivative(surface, u, v, *sense, *reference),
            Self::Revolution {
                surface,
                sense,
                reference,
                last,
            } => {
                let key = v.to_bits();
                let needs = match last {
                    Some((known, _)) => *known != key,
                    None => true,
                };
                if needs {
                    let coefficients = RevCoefficients::compute(surface, v, *sense, *reference)?;
                    *last = Some((key, Box::new(coefficients)));
                }
                match last.as_ref() {
                    Some((_, coefficients)) => Ok(coefficients.at(u)),
                    None => Err(ShapeError::UnsupportedSolid),
                }
            }
        }
    }
}

/// The antiderivative `F(u, v) = ∫_0^v g(u, s) ds` of the density.
///
/// Where `antiderivative` integrates in `u`, this one integrates in `v`. The
/// band between two loops that wind the axis is a difference of the caps under
/// its two graphs, and a cap is this function along one wire: the wire's `u`
/// moves by a whole turn, so the seam of the difference runs at constant `u`
/// and drops out of `∮ F du`.
fn antiderivative_v(
    surface: &FaceSurface,
    u: f64,
    v: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    if !v.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    if matches!(
        surface,
        FaceSurface::Plane(_) | FaceSurface::Cylinder(_) | FaceSurface::Cone(_)
    ) {
        // `v` is a length there, so every density component is a polynomial in
        // it of degree at most three; one eight node Gauss rule integrates it
        // exactly.
        let half = 0.5 * v;
        let mut total = Moment::default();
        for &(node, weight) in &GAUSS_8 {
            let s = half + half * node;
            total.add_scaled(&density(surface, u, s, sense, reference)?, weight * half);
        }
        return Ok(total);
    }
    // On a sphere or a torus `v` is an angle, and the density is a
    // trigonometric polynomial whose harmonics stop at three. Twelve equally
    // spaced samples recover the series exactly; it integrates term by term
    // for any `v`.
    const SAMPLES: usize = 12;
    const HARMONICS: usize = 5;
    let step = TAU / SAMPLES as f64;
    // The area of a torus is integrated on its own below: where the tube is
    // wider than its centre circle the density folds and has no short series.
    let torus = match surface {
        FaceSurface::Torus(torus) => Some(torus.radii()),
        _ => None,
    };
    let mut mean = Moment::default();
    let mut cosine = [Moment::default(); HARMONICS + 1];
    let mut sine = [Moment::default(); HARMONICS + 1];
    for sample in 0..SAMPLES {
        let s = step * sample as f64;
        let mut cell = density(surface, u, s, sense, reference)?;
        if torus.is_some() {
            cell.area = 0.0;
        }
        mean.add_scaled(&cell, 1.0 / SAMPLES as f64);
        for harmonic in 1..=HARMONICS {
            let angle = s * harmonic as f64;
            cosine[harmonic].add_scaled(&cell, 2.0 * angle.cos() / SAMPLES as f64);
            sine[harmonic].add_scaled(&cell, 2.0 * angle.sin() / SAMPLES as f64);
        }
    }
    let mut total = Moment::default();
    total.add_scaled(&mean, v);
    if let Some((major, minor)) = torus {
        total.area = torus_strip_area(major, minor, v);
    }
    for harmonic in 1..=HARMONICS {
        let angle = v * harmonic as f64;
        let order = harmonic as f64;
        total.add_scaled(&cosine[harmonic], angle.sin() / order);
        total.add_scaled(&sine[harmonic], (1.0 - angle.cos()) / order);
    }
    if let FaceSurface::Sphere(sphere) = surface {
        // The area density is the norm of `dS/du x dS/dv`, which folds the
        // signed cosine outside `[-pi/2, pi/2]` onto its absolute value and so
        // is not a trigonometric polynomial over the full turn sampled above.
        // On the sphere's own `v` range the jacobian is `r^2 cos v`; integrate
        // that directly. The volume moments stay on the smooth flux density.
        let radius = sphere.radius();
        total.area = radius * radius * v.sin();
    }
    Ok(total)
}

/// `∫_0^v r |R + r cos s| ds`: the area per unit `u` of a torus from the outer
/// equator to the tube angle `v`.
///
/// A rounded shoulder whose arc is wider than its distance to the axis lies on
/// a torus that crosses its own axis (`r > R`). The density then changes sign
/// at `cos s = -R / r`, so its absolute value is summed piece by piece.
fn torus_strip_area(major: f64, minor: f64, v: f64) -> f64 {
    let signed = |s: f64| minor * (major * s + minor * s.sin());
    if minor <= major {
        return signed(v);
    }
    let fold = (-major / minor).acos();
    let within = |s: f64| {
        if s <= fold {
            signed(s)
        } else if s <= TAU - fold {
            2.0 * signed(fold) - signed(s)
        } else {
            2.0 * signed(fold) - 2.0 * signed(TAU - fold) + signed(s)
        }
    };
    let turns = (v / TAU).floor();
    turns * within(TAU) + within(v - turns * TAU)
}

/// The chart period of one boundary loop on a sphere, from the seam to `pole`.
///
/// `G(u, v) = ∫_0^u g(s, v) ds` is single valued on the chart but not on a
/// closed surface: going once round `u` adds `A(v) = ∫_0^(2π) g du` to it. A
/// loop that winds once about a chart pole therefore misses the seam segment
/// between its two copies, and its line integral falls short by exactly
/// `k ∫ A(v) dv` from the loop's `v` to the pole that closes the region.
///
/// `A(v)` is a trigonometric polynomial in `v` of degree at most four (the
/// second moments multiply two position factors by the flux), but its true
/// `v` harmonics reach the seventh once the products of the position
/// components are carried; sixteen samples recover it exactly to that degree.
/// Its antiderivative then gives the seam integral for any start and pole in
/// closed form, for a sphere anywhere in space, without a special formula per
/// moment component.
fn sphere_period_seam(
    surface: &FaceSurface,
    v_start: f64,
    north: bool,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    if !matches!(surface, FaceSurface::Sphere(_)) || !v_start.is_finite() {
        return Err(ShapeError::UnsupportedSolid);
    }
    // Sixteen samples resolve harmonics up to seven; twelve (up to five) left
    // the second moments of a cap a part in 10^9 short.
    const SAMPLES: usize = 16;
    const HARMONICS: usize = 7;
    let step = TAU / SAMPLES as f64;
    // `period[v]` is the average of the density over one turn of `u`, so
    // `A(v) = TAU * period[v]`.
    let mut period = [Moment::default(); SAMPLES];
    for (index, slot) in period.iter_mut().enumerate() {
        let v = step * index as f64;
        for sample in 0..SAMPLES {
            let u = step * sample as f64;
            slot.add_scaled(
                &density(surface, u, v, sense, reference)?,
                1.0 / SAMPLES as f64,
            );
        }
    }
    let mut mean = Moment::default();
    let mut cosine = [Moment::default(); HARMONICS + 1];
    let mut sine = [Moment::default(); HARMONICS + 1];
    for (index, cell) in period.iter().enumerate() {
        let angle = step * index as f64;
        mean.add_scaled(cell, 1.0 / SAMPLES as f64);
        for harmonic in 1..=HARMONICS {
            let multiple = angle * harmonic as f64;
            cosine[harmonic].add_scaled(cell, 2.0 * multiple.cos() / SAMPLES as f64);
            sine[harmonic].add_scaled(cell, 2.0 * multiple.sin() / SAMPLES as f64);
        }
    }
    let pole = if north { FRAC_PI_2 } else { -FRAC_PI_2 };
    let mut total = Moment::default();
    total.add_scaled(&mean, pole - v_start);
    for harmonic in 1..=HARMONICS {
        let order = harmonic as f64;
        let at_pole = order * pole;
        let at_start = order * v_start;
        total.add_scaled(&cosine[harmonic], (at_pole.sin() - at_start.sin()) / order);
        total.add_scaled(&sine[harmonic], -(at_pole.cos() - at_start.cos()) / order);
    }
    let mut total = total.scaled(TAU);
    // The area density uses the jacobian's absolute value, which is `r^2 cos v`
    // only on the chart's own `v` range; sampling it over a full turn would
    // fold the negative half onto the positive one. The seam stays inside
    // `[-pi/2, pi/2]`, where the area period is the plain `2 pi r^2 cos v`.
    let FaceSurface::Sphere(sphere) = surface else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let radius = sphere.radius();
    total.area = TAU * radius * radius * (pole.sin() - v_start.sin());
    Ok(total)
}

/// The cap seam on a cone: the missing integral from a winding loop at
/// `v_start` to the apex at `v_apex`.
///
/// As on a sphere, going once round `u` changes the antiderivative `G` by
/// `A(v) = integral over u of the density`. Closing the loop along the
/// generator to the apex subtracts that jump over the full `v` span; the
/// cone's density is a polynomial in `v` of degree at most three, so one
/// eight-node Gauss rule integrates the mean coefficients exactly.
fn cone_period_seam(
    surface: &FaceSurface,
    v_start: f64,
    v_apex: f64,
    sense: f64,
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    if !matches!(surface, FaceSurface::Cone(_)) || !v_start.is_finite() || !v_apex.is_finite() {
        return Err(ShapeError::UnsupportedSolid);
    }
    let half = 0.5 * (v_apex - v_start);
    let middle = 0.5 * (v_apex + v_start);
    let mut total = Moment::default();
    for &(node, weight) in &GAUSS_8 {
        let v = middle + half * node;
        let coefficients = RevCoefficients::compute(surface, v, sense, reference)?;
        // The mean Fourier coefficient is the average over one turn, so the
        // full-turn integral is `TAU` times it.
        total.add_scaled(&coefficients.mean, TAU * weight * half);
    }
    Ok(total)
}

/// The `v` at the start of a wire's traversal.
fn wire_start_v(
    shape: &Shape,
    edges: &[crate::shape::OrientedEdge],
    surface: &FaceSurface,
) -> Result<f64, ShapeError> {
    let Some(oriented) = edges.first() else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let edge = shape.edge(oriented.edge);
    let t = if oriented.forward {
        edge.first
    } else {
        edge.last
    };
    if !t.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let point = edge.curve.point(t)?;
    Ok(surface.project_point(point)?.v)
}

/// The boundary integral of a trimmed face: `∮ G dv` along its exact wires.
///
/// The wires run counter-clockwise about the face's outward normal; the
/// surface's chart is counter-clockwise about `dS/du x dS/dv`, so reversing
/// the surface normal also reverses the chart boundary. `sense` is exactly
/// that reversal.
///
/// The second value is true when the face has a wire that winds a whole turn
/// about a chart pole: its integral needs the seam term of
/// [`sphere_period_seam`], and a caller that wanted the *removed* cap (a
/// `Complement`) must refuse rather than subtract the material side.
fn boundary_moment(
    shape: &Shape,
    face_id: usize,
    reference: Vec3,
) -> Result<(Moment, bool), ShapeError> {
    let face = shape.face(face_id);
    // Integrate the chart density: the region is oriented by its own area, not
    // by the order of the wire's edges. A boolean may hand a face a wire that
    // runs either way round, and the surface's `dS/du x dS/dv` is the only
    // fixed orientation. The area is the chart area, so it must come out
    // positive; if the wire ran the other way, the whole integral flips.
    let chart_sense = 1.0;
    // A plane's parameters are plain coordinates and a B-spline's are too
    // unless its chart closes on itself (a revolved B-spline face). Only a
    // closed chart wraps its `u`.
    let bspline_period = match &face.surface {
        FaceSurface::BSpline(spline) if face.surface.periodic().0 => {
            let (first, last) = spline.domain_u();
            Some(last - first)
        }
        _ => None,
    };
    let periodic_u = match &face.surface {
        FaceSurface::Plane(_) => false,
        FaceSurface::BSpline(_) => bspline_period.is_some(),
        _ => true,
    };
    let edge_wires: Vec<&crate::shape::Wire> = face
        .wires
        .iter()
        .filter(|wire| matches!(wire.kind, WireKind::Edges(_)))
        .collect();
    let mut total = Moment::default();
    let mut material: Option<Moment> = None;
    let mut winding_wires = 0;
    // A region kept as one strip one turn wide is closed across the surface's
    // seam by its chart polygon's sides (`seam_sides`). Its outer wire does run
    // a whole turn in `u`, but that turn is the strip's width, not a pole cap:
    // the seam sides below make the wire integral whole, so the winding rule
    // below must not treat the strip as a cap.
    let seam = seam_sides(shape, face_id)?;
    let strip = seam.is_some();
    let seam_sides = seam.unwrap_or_default();
    let mut boundary_antiderivative =
        AntiderivativeCache::new(&face.surface, chart_sense, reference);
    for wire in &edge_wires {
        let WireKind::Edges(edges) = &wire.kind else {
            // A degenerate wire is one point: it bounds no area.
            continue;
        };
        // A writer may cut a closed periodic chart open along a seam and walk
        // that seam edge once each way (a sphere meridian, a cone's generator
        // to its apex). In space the two walks cancel, so the face's trim is
        // what is left; reading the doubled wire would make a cap look like the
        // thin chart band (or, for a great circle, nothing).
        // A closed B-spline chart keeps its seam walks: unwrapping `u` turns
        // the return walk into the chart's far side and recovers the band
        // between the two copies of the seam.
        let stripped = if bspline_period.is_some() {
            None
        } else {
            Some(crate::region::without_seam_pairs(edges))
        };
        let edges: &[crate::shape::OrientedEdge] = match &stripped {
            Some(stripped)
                if !stripped.is_empty()
                    && stripped.len() != edges.len()
                    && crate::region::wire_closes(shape, stripped) =>
            {
                stripped.as_slice()
            }
            _ => edges.as_slice(),
        };
        let mut previous_u: Option<f64> = None;
        let mut first_u: Option<f64> = None;
        let mut last_u = 0.0;
        let mut raw = Moment::default();
        let mut wire_has_seam = false;
        for oriented in edges {
            let edge = shape.edge(oriented.edge);
            let (t0, t1) = if oriented.forward {
                (edge.first, edge.last)
            } else {
                (edge.last, edge.first)
            };
            if !t0.is_finite() || !t1.is_finite() || t0 == t1 {
                continue;
            }
            let mut edge_u_low = f64::INFINITY;
            let mut edge_u_high = f64::NEG_INFINITY;
            let mut edge_v_low = f64::INFINITY;
            let mut edge_v_high = f64::NEG_INFINITY;
            let fine = matches!(face.surface, FaceSurface::Sphere(_));
            // On a plane, a degree-1 B-spline edge is a straight polyline and
            // its spans are straight segments. The boundary integrand is a
            // polynomial of degree at most four along each segment, which
            // the four point rule integrates exactly.
            let rule: &[(f64, f64)] = if matches!(face.surface, FaceSurface::Plane(_))
                && matches!(&edge.curve, crate::shape::EdgeCurve::BSpline(spline) if spline.degree() == 1)
            {
                &GAUSS_4
            } else {
                &GAUSS_16
            };
            for (low, high) in edge_spans(&edge.curve, t0, t1, fine) {
                let half = 0.5 * (high - low);
                let middle = 0.5 * (low + high);
                for &(node, weight) in rule {
                    let t = middle + half * node;
                    let (point, tangent) = edge.curve.d1(t)?;
                    let projection = face.surface.project_point(point)?;
                    let u = if let Some(period) = bspline_period {
                        unwrap_period(projection.u, &mut previous_u, period)
                    } else if periodic_u {
                        unwrap_u(projection.u, &mut previous_u)
                    } else {
                        projection.u
                    };
                    if first_u.is_none() {
                        first_u = Some(u);
                    }
                    last_u = u;
                    edge_u_low = edge_u_low.min(u);
                    edge_u_high = edge_u_high.max(u);
                    edge_v_low = edge_v_low.min(projection.v);
                    edge_v_high = edge_v_high.max(projection.v);
                    let dv = chart_dv(
                        &face.surface,
                        point,
                        tangent,
                        Some((projection.u, projection.v)),
                    )?;
                    let value = boundary_antiderivative.value(u, projection.v)?;
                    raw.add_scaled(&value, weight * half * dv);
                }
            }
            // A wire that stores its own seam has an edge at constant `u` that
            // runs in `v` (a meridian on a sphere, a cone's apex seam). The
            // chart polygon already closes the region there; only a bare closed
            // loop that winds in `u` is missing the seam.
            if edge_u_high - edge_u_low <= 1e-7 && edge_v_high - edge_v_low > 1e-9 {
                wire_has_seam = true;
            }
        }
        let turn = first_u.map_or(0.0, |first| last_u - first);
        let k = (turn / TAU).round();
        let winds = periodic_u
            && !wire_has_seam
            && !strip
            && k.abs() == 1.0
            && (turn - k * TAU).abs() <= crate::region::WINDING_TURNS * TAU;
        if winds && !matches!(face.surface, FaceSurface::Sphere(_) | FaceSurface::Cone(_)) {
            // A winding loop on a cylinder or torus has no seam term here;
            // refuse instead of returning the thin chart band.
            return Err(ShapeError::UnsupportedSolid);
        }
        if winds {
            let v_start = wire_start_v(shape, edges, &face.surface)?;
            let north = (turn > 0.0) == face.same_sense;
            let seam = match &face.surface {
                FaceSurface::Sphere(_) => {
                    // At a pole the chart is singular: the seam has no length
                    // and the loop itself runs through the point where `u` is
                    // undefined. The boolean refuses such a face before it is
                    // built; refuse here too rather than integrate a loop the
                    // seam cannot close.
                    if (v_start.abs() - FRAC_PI_2).abs() <= 1e-9 {
                        return Err(ShapeError::UnsupportedSolid);
                    }
                    sphere_period_seam(&face.surface, v_start, north, chart_sense, reference)?
                }
                FaceSurface::Cone(cone) => {
                    let (radius, half_angle) = cone.shape();
                    let v_apex = -radius / half_angle.sin();
                    if !v_apex.is_finite() {
                        return Err(ShapeError::NotFinite);
                    }
                    // The seam closes the cap only when the material lies on
                    // the side of the loop that contains the apex; the other
                    // side opens out without a pole to close it.
                    let apex_on_material_side = if north {
                        v_apex > v_start
                    } else {
                        v_apex < v_start
                    };
                    if !apex_on_material_side {
                        return Err(ShapeError::UnsupportedSolid);
                    }
                    cone_period_seam(&face.surface, v_start, v_apex, chart_sense, reference)?
                }
                _ => return Err(ShapeError::UnsupportedSolid),
            };
            raw.add_scaled(&seam, k);
            winding_wires += 1;
            material = Some(raw);
        } else {
            total.add_scaled(&raw, 1.0);
        }
    }
    if winding_wires > 0 {
        // One winding wire is a pole cap; two or more would need the seam
        // between them chained, which this build does not do. Any other wires
        // of the face are contractible holes inside that cap: their closed
        // line integrals already carry the face's orientation, so adding them
        // subtracts the holes from the cap.
        if winding_wires != 1 {
            return Err(ShapeError::UnsupportedSolid);
        }
        let mut material = material.ok_or(ShapeError::UnsupportedSolid)?;
        material.add_scaled(&total, 1.0);
        // The closed integral already follows the wire, so it is the face's
        // own outward integral; its area is the magnitude of the chart area and
        // needs no sense flip. A negative area only means the material side sits
        // on the chart's negative side (a face whose outward normal is
        // reversed), and the wire's direction carried that sign into the
        // volume moments already.
        material.area = material.area.abs();
        if !material.area.is_finite() || material.area <= 0.0 {
            return Err(ShapeError::UnsupportedSolid);
        }
        return Ok((material, true));
    }
    // A region kept as one strip one turn wide is closed across the surface's
    // seam, and the seam's two sides are chart-polygon sides, not wires: the
    // wires alone would give a band of a latitude circle no area at all. Add
    // them with the same `∮ G dv` rule; a side holds `u` fixed, so its chart
    // distance is just the change in `v`.
    //
    // The sides come from the chart polygon, which runs counter-clockwise
    // about `dS/du x dS/dv`; the wires run counter-clockwise about the face's
    // outward normal, and `outward` is the reversal between the two. A face
    // whose outward normal is the chart's reverse (a cone pocket, a bored
    // cylinder) would otherwise get its wires and its seam sides added with
    // opposite signs, and the band would come out as the whole chart plus the
    // removed cap instead of the band between them.
    let outward = if face.same_sense { 1.0 } else { -1.0 };
    // A complement's loop polygon bounds the removed band in the chart's own
    // orientation, while the face's wires run round the kept material: the
    // chart's boundary is the reverse of the wires when the face's outward
    // normal is the chart normal, and the same direction when it is reversed.
    // A trimmed strip's polygon follows the face's outward normal.
    let side_sense = if matches!(face.domain, FaceDomain::Complement { .. }) {
        -outward
    } else {
        outward
    };
    for (u, v0, v1) in seam_sides {
        let half = 0.5 * (v1 - v0);
        let middle = 0.5 * (v1 + v0);
        for &(node, weight) in &GAUSS_16 {
            let v = middle + half * node;
            let value = boundary_antiderivative.value(u, v)?.scaled(side_sense);
            total.add_scaled(&value, weight * half);
        }
    }
    // The region's area is non-negative, and its boundary must run
    // counter-clockwise about `dS/du x dS/dv`; a wire that runs the other way
    // gets the whole integral reversed.
    let flip = if total.area < 0.0 { -1.0 } else { 1.0 };
    // The area is a magnitude and keeps its sign. The volume and the volume
    // moments are signed by the face's own sense, exactly as the tensor rule
    // over an untrimmed region signs them.
    total = total.scaled(flip);
    total.volume *= outward;
    for value in &mut total.first {
        *value *= outward;
    }
    for row in &mut total.second {
        for value in row {
            *value *= outward;
        }
    }
    Ok((total, false))
}

/// Whether a face is a band one full turn between two latitude circles of a
/// cone, sphere or torus, with closed holes cut through it.
///
/// The band is stored as a trim whose first loop is the chart rectangle one
/// turn wide, and whose other loops are the holes. The band's own wires are
/// the latitude circles, which have no chart area, so the rectangle is
/// written out explicitly. A sphere band bored by a tilted hole (`xm36`, a
/// bowl with drilled holes) and a torus fillet band bored by a hole are the
/// same region on the same kind of chart.
fn band_with_holes_face(face: &crate::shape::Face) -> bool {
    if !matches!(
        face.surface,
        FaceSurface::Cone(_) | FaceSurface::Sphere(_) | FaceSurface::Torus(_)
    ) {
        return false;
    }
    let FaceDomain::Trimmed { loops } = &face.domain else {
        return false;
    };
    let Some(band) = loops.first() else {
        return false;
    };
    if loops.len() < 2 || band.len() != 4 {
        return false;
    }
    let mut u0 = f64::INFINITY;
    let mut u1 = f64::NEG_INFINITY;
    let mut v0 = f64::INFINITY;
    let mut v1 = f64::NEG_INFINITY;
    for &(u, v) in band {
        u0 = u0.min(u);
        u1 = u1.max(u);
        v0 = v0.min(v);
        v1 = v1.max(v);
    }
    if !(u1 - u0).is_finite() || (u1 - u0 - TAU).abs() > 1e-6 || v1 <= v0 {
        return false;
    }
    let scale = 1.0 + u0.abs().max(u1.abs()).max(v0.abs()).max(v1.abs());
    let tolerance = 1e-9 * scale;
    band.iter().all(|&(u, v)| {
        let on_u = (u - u0).abs() <= tolerance || (u - u1).abs() <= tolerance;
        let on_v = (v - v0).abs() <= tolerance || (v - v1).abs() <= tolerance;
        on_u && on_v
    })
}

/// The mass integrals of a band with holes: the tensor rule over the band's
/// rectangle chart, less the boundary integral of each hole's loop.
///
/// The `∮ G dv` integral of a closed loop is the region it encloses, signed by
/// the loop's direction. A hole runs the other way round the face, so its
/// integral is negative once the face's own sense is applied, and adding it is
/// the subtraction. The latitude circles are skipped: their chart is a line at
/// constant `v`, so they contribute nothing (and the winding rule, which
/// refuses a loop that winds on a cone, must not see them).
fn band_holes_moment(shape: &Shape, face_id: usize, reference: Vec3) -> Result<Moment, ShapeError> {
    let face = shape.face(face_id);
    let FaceDomain::Trimmed { loops } = &face.domain else {
        return Err(ShapeError::UnsupportedSolid);
    };
    let band = loops.first().ok_or(ShapeError::UnsupportedSolid)?;
    let mut u0 = f64::INFINITY;
    let mut u1 = f64::NEG_INFINITY;
    let mut v0 = f64::INFINITY;
    let mut v1 = f64::NEG_INFINITY;
    for &(u, v) in band {
        u0 = u0.min(u);
        u1 = u1.max(u);
        v0 = v0.min(v);
        v1 = v1.max(v);
    }
    if !(u1 > u0 && v1 > v0) {
        return Err(ShapeError::BadFaceDomain { face: face_id });
    }
    let sense = if face.same_sense { 1.0 } else { -1.0 };
    let du = u1 - u0;
    let dv = v1 - v0;
    let mut total = Moment::default();
    for &(xa, wa) in &GAUSS_16 {
        for &(xb, wb) in &GAUSS_16 {
            let u = u0 + du * 0.5 * (xa + 1.0);
            let v = v0 + dv * 0.5 * (xb + 1.0);
            let cell = density(&face.surface, u, v, sense, reference)?;
            total.add_scaled(&cell, wa * wb * 0.25 * du * dv);
        }
    }
    for wire in &face.wires {
        let WireKind::Edges(edges) = &wire.kind else {
            continue;
        };
        if wire_is_latitude(shape, &face.surface, edges)? {
            continue;
        }
        let hole = wire_chart_moment(shape, &face.surface, edges, reference)?;
        // The loop's own direction is the sign: a hole turns the other way
        // round the face, so on a face whose chart is flipped the integral
        // already comes out positive, and it is subtracted either way. The
        // area is a magnitude, so it is always taken off.
        let mut correction = hole;
        correction.area = -correction.area.abs();
        total.add_scaled(&correction, 1.0);
    }
    Ok(total)
}

/// Whether every point of a wire has one `v` in the face's chart: a latitude
/// circle of a surface of revolution. Such a loop adds nothing to `∮ G dv`.
fn wire_is_latitude(
    shape: &Shape,
    surface: &FaceSurface,
    edges: &[crate::shape::OrientedEdge],
) -> Result<bool, ShapeError> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut scale = 1.0_f64;
    for oriented in edges {
        let edge = shape.edge(oriented.edge);
        if !edge.first.is_finite() || !edge.last.is_finite() {
            return Err(ShapeError::NotFinite);
        }
        let middle = 0.5 * (edge.first + edge.last);
        for t in [edge.first, middle, edge.last] {
            let point = edge.curve.point(t)?;
            let v = surface.project_point(point)?.v;
            low = low.min(v);
            high = high.max(v);
            scale = scale.max(v.abs());
        }
    }
    Ok(high - low <= 1e-6 * scale)
}

/// The `∮ G dv` integral of one closed wire, with the chart's own sense.
///
/// This is `boundary_moment`'s per-wire rule without the winding guard: a hole
/// loop does not wind, and its caller only passes loops that lie in the chart.
fn wire_chart_moment(
    shape: &Shape,
    surface: &FaceSurface,
    edges: &[crate::shape::OrientedEdge],
    reference: Vec3,
) -> Result<Moment, ShapeError> {
    let periodic_u = !matches!(surface, FaceSurface::Plane(_) | FaceSurface::BSpline(_));
    let mut previous_u: Option<f64> = None;
    let mut total = Moment::default();
    let mut antiderivative_cache = AntiderivativeCache::new(surface, 1.0, reference);
    for oriented in edges {
        let edge = shape.edge(oriented.edge);
        let (t0, t1) = if oriented.forward {
            (edge.first, edge.last)
        } else {
            (edge.last, edge.first)
        };
        if !t0.is_finite() || !t1.is_finite() || t0 == t1 {
            continue;
        }
        let fine = matches!(surface, FaceSurface::Sphere(_));
        for (low, high) in edge_spans(&edge.curve, t0, t1, fine) {
            let half = 0.5 * (high - low);
            let middle = 0.5 * (low + high);
            for &(node, weight) in &GAUSS_16 {
                let t = middle + half * node;
                let (point, tangent) = edge.curve.d1(t)?;
                let projection = surface.project_point(point)?;
                let u = if periodic_u {
                    unwrap_u(projection.u, &mut previous_u)
                } else {
                    projection.u
                };
                let dv = chart_dv(surface, point, tangent, Some((projection.u, projection.v)))?;
                let value = antiderivative_cache.value(u, projection.v)?;
                total.add_scaled(&value, weight * half * dv);
            }
        }
    }
    Ok(total)
}

/// Whether a face is a strip between two loops that each wind one turn about
/// the axis, stored as a chart ribbon one turn wide: a torus strip (with its
/// transverse angle inside one turn) or a cone band between two tilted cuts
/// (whose transverse coordinate is a generator length, not periodic).
///
/// Its chart ribbon spans a whole turn in `u`; an ordinary trimmed torus face
/// (a handle cut across its axis) keeps its loops inside one turn of `u`.
fn axis_band(face: &crate::shape::Face) -> bool {
    if !matches!(
        face.surface,
        FaceSurface::Torus(_) | FaceSurface::Cone(_) | FaceSurface::Cylinder(_)
    ) || face.wires.len() != 2
    {
        return false;
    }
    let FaceDomain::Trimmed { loops } = &face.domain else {
        return false;
    };
    if loops.len() != 1 {
        return false;
    }
    let (mut u0, mut u1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut v0, mut v1) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(u, v) in &loops[0] {
        u0 = u0.min(u);
        u1 = u1.max(u);
        v0 = v0.min(v);
        v1 = v1.max(v);
    }
    u1 - u0 >= TAU - 1e-6
        && (!matches!(face.surface, FaceSurface::Torus(_)) || v1 - v0 < TAU - 1e-6)
}

/// The cap integral `∮ F du` along one exact wire, and the turn its `u` makes.
///
/// `F(u, v) = ∫_0^v g(u, s) ds`; a whole turn of `u` with `v` running along the
/// wire is the region under the wire's graph, so the difference of the two
/// wires' caps is the strip between them. The cut of the strip runs at constant
/// `u`, where `du` vanishes, so no seam term is left over.
fn cap_moment(
    shape: &Shape,
    face: &crate::shape::Face,
    wire: &crate::shape::Wire,
    reference: Vec3,
    v_center: Option<f64>,
) -> Result<(Moment, f64), ShapeError> {
    let WireKind::Edges(edges) = &wire.kind else {
        return Ok((Moment::default(), 0.0));
    };
    let torus = matches!(face.surface, FaceSurface::Torus(_));
    let mut total = Moment::default();
    let mut turn = 0.0;
    let mut previous_v: Option<f64> = None;
    let mut base_shift: Option<f64> = None;
    for oriented in edges {
        let edge = shape.edge(oriented.edge);
        let (t0, t1) = if oriented.forward {
            (edge.first, edge.last)
        } else {
            (edge.last, edge.first)
        };
        if !t0.is_finite() || !t1.is_finite() || t0 == t1 {
            continue;
        }
        let fine = matches!(face.surface, FaceSurface::Sphere(_));
        for (low, high) in edge_spans(&edge.curve, t0, t1, fine) {
            let half = 0.5 * (high - low);
            let middle = 0.5 * (low + high);
            for &(node, weight) in &GAUSS_16 {
                let t = middle + half * node;
                let (point, tangent) = edge.curve.d1(t)?;
                let projection = face.surface.project_point(point)?;
                let du = chart_du(&face.surface, point, tangent)?;
                // A torus tube angle is periodic. The two wires of an axis
                // band may sit on different copies of the tube angle (one at
                // the top of the tube, the other near zero); put each wire on
                // the copy next to the face's stored chart loop, and unwrap
                // along the wire so it cannot jump seam halfway.
                let mut v = projection.v;
                if torus {
                    let shift = *base_shift.get_or_insert_with(|| {
                        let k = match v_center {
                            Some(center) => ((center - v) / TAU).round(),
                            None => 0.0,
                        };
                        k * TAU
                    });
                    v += shift;
                    if let Some(previous) = previous_v {
                        v += ((previous - v) / TAU).round() * TAU;
                    }
                    previous_v = Some(v);
                }
                let value = antiderivative_v(&face.surface, projection.u, v, 1.0, reference)?;
                total.add_scaled(&value, weight * half * du);
                turn += weight * half * du;
            }
        }
    }
    Ok((total, turn))
}

/// The mass of a strip (torus or cone) between two loops that each wind the
/// axis, from the difference of the caps under its two wires.
fn axis_band_moment(
    shape: &Shape,
    face_id: usize,
    reference: Vec3,
) -> Result<Option<Moment>, ShapeError> {
    let face = shape.face(face_id);
    let v_center = match &face.domain {
        FaceDomain::Trimmed { loops } => loops.first().map(|points| {
            // The stored chart loop already lives on the face's own copy of
            // the periodic tube angle (its `v` may run past one turn), so its
            // plain mid-range is the band the two boundary wires must match.
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            for &(_, v) in points {
                low = low.min(v);
                high = high.max(v);
            }
            0.5 * (low + high)
        }),
        _ => None,
    };
    let (mut first, first_turn) = cap_moment(shape, face, &face.wires[0], reference, v_center)?;
    let (mut second, second_turn) = cap_moment(shape, face, &face.wires[1], reference, v_center)?;
    // A wire that does not turn once about the axis does not bound a cap; the
    // caller then reads the chord ribbon instead.
    let one_turn = |turn: f64| (turn.abs() - TAU).abs() <= 1e-6;
    if !one_turn(first_turn) || !one_turn(second_turn) {
        return Ok(None);
    }
    // Both caps read in the direction their wire runs; bring them to the same
    // turn before subtracting. Which wire is the upper graph does not matter:
    // the caps are nested, so one difference of them is the strip and the
    // other is its negative.
    if first_turn < 0.0 {
        first = first.scaled(-1.0);
    }
    if second_turn < 0.0 {
        second = second.scaled(-1.0);
    }
    let mut band = first;
    band.add_scaled(&second, -1.0);
    if band.area < 0.0 {
        band = band.scaled(-1.0);
    }
    let outward = if face.same_sense { 1.0 } else { -1.0 };
    band.volume *= outward;
    for value in &mut band.first {
        *value *= outward;
    }
    for row in &mut band.second {
        for value in row {
            *value *= outward;
        }
    }
    Ok(Some(band))
}

/// The mass of a sphere band whose kept region is the chart ribbon between
/// two boundary wires that each turn once about the pole (a winding graph loop
/// or a latitude circle), optionally bored by contractible hole wires.
///
/// The band moment is the difference of the caps under the two graphs, read
/// with `antiderivative_v` along the exact wires; the cut of the band runs at
/// constant `u`, where `du` vanishes, so no seam term is left. A two-latitude
/// band is left to `band_with_holes_face`; this rule requires at least one
/// non-latitude boundary wire. Contractible holes are subtracted by their own
/// chart line integral, signed so the subtraction holds on either face sense.
fn sphere_graph_band_moment(
    shape: &Shape,
    face_id: usize,
    reference: Vec3,
) -> Result<Option<Moment>, ShapeError> {
    let face = shape.face(face_id);
    if !matches!(face.surface, FaceSurface::Sphere(_)) {
        return Ok(None);
    }
    let FaceDomain::Trimmed { loops } = &face.domain else {
        return Ok(None);
    };
    let Some(outer) = loops.first() else {
        return Ok(None);
    };
    let (mut low_u, mut high_u) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(u, _) in outer {
        low_u = low_u.min(u);
        high_u = high_u.max(u);
    }
    let span_u = high_u - low_u;
    if !span_u.is_finite() || span_u < TAU - 1e-6 {
        return Ok(None);
    }
    let mut turns: Vec<(Moment, f64, bool)> = Vec::new();
    let mut holes: Vec<&crate::shape::Wire> = Vec::new();
    for wire in &face.wires {
        if !matches!(wire.kind, WireKind::Edges(_)) {
            continue;
        }
        let (moment, turn) = cap_moment(shape, face, wire, reference, None)?;
        if (turn.abs() - TAU).abs() <= 1e-6 {
            let WireKind::Edges(edges) = &wire.kind else {
                continue;
            };
            let latitude = wire_is_latitude(shape, &face.surface, edges)?;
            turns.push((moment, turn, latitude));
        } else if turn.abs() <= 1e-3 {
            holes.push(wire);
        } else {
            return Ok(None);
        }
    }
    if turns.len() != 2 || turns.iter().all(|&(_, _, latitude)| latitude) {
        return Ok(None);
    }
    let (mut first, first_turn, _) = turns[0];
    let (mut second, second_turn, _) = turns[1];
    if first_turn < 0.0 {
        first = first.scaled(-1.0);
    }
    if second_turn < 0.0 {
        second = second.scaled(-1.0);
    }
    let mut band = first;
    band.add_scaled(&second, -1.0);
    if band.area < 0.0 {
        band = band.scaled(-1.0);
    }
    let outward = if face.same_sense { 1.0 } else { -1.0 };
    for hole in holes {
        let WireKind::Edges(edges) = &hole.kind else {
            continue;
        };
        let raw = wire_chart_moment(shape, &face.surface, edges, reference)?;
        band.add_scaled(&raw, outward);
    }
    if !band.area.is_finite() || band.area <= 0.0 {
        return Ok(None);
    }
    band.volume *= outward;
    for value in &mut band.first {
        *value *= outward;
    }
    for row in &mut band.second {
        for value in row {
            *value *= outward;
        }
    }
    Ok(Some(band))
}

/// A face's chart region that spans a whole turn of a periodic parameter.
///
/// Such a region is kept as one strip one turn wide, closed across the
/// surface's seam; its wires are the real boundary loops and the two halves of
/// the seam are polygon sides only.
fn chart_winds(face: &crate::shape::Face) -> bool {
    let loops = match &face.domain {
        FaceDomain::Trimmed { loops } | FaceDomain::Complement { loops } => loops,
        _ => return false,
    };
    loops.iter().any(|points| {
        let low = points
            .iter()
            .fold(f64::INFINITY, |low, point| low.min(point.0));
        let high = points
            .iter()
            .fold(f64::NEG_INFINITY, |high, point| high.max(point.0));
        high - low >= TAU * (1.0 - 1e-9)
    })
}

/// The two sides of the surface's seam that a one-turn strip is closed with.
///
/// A region kept as one strip one turn wide (`chart_winds`) is closed across
/// the seam, and the chart polygon carries that seam as two sides at constant
/// `u`; the face's wires do not. The sides come back as `(u, v0, v1)`, or an
/// empty list for any other face.
///
/// Only the strip is treated: its second wire is a latitude circle whose level
/// lies beyond the scalloped wire's `v` range, because the strip runs from the
/// wavy edge to the other end of the face. A face whose wires already carry
/// their own seam edge has its hole inside the outer loop, and adding the
/// polygon's seam sides there would count the band twice.
/// One side of the seam: constant chart `u` from `v0` to `v1`.
type SeamSide = (f64, f64, f64);

fn seam_sides(shape: &Shape, face_id: usize) -> Result<Option<Vec<SeamSide>>, ShapeError> {
    let face = shape.face(face_id);
    if face.wires.len() != 2
        || matches!(
            face.surface,
            FaceSurface::Plane(_) | FaceSurface::BSpline(_)
        )
        || !chart_winds(face)
    {
        return Ok(None);
    }
    let loops = crate::region::face_loops(shape, face_id)?;
    let [outer, cap] = loops.as_slice() else {
        return Ok(None);
    };
    let low = outer
        .iter()
        .fold(f64::INFINITY, |low, point| low.min(point.1));
    let high = outer
        .iter()
        .fold(f64::NEG_INFINITY, |high, point| high.max(point.1));
    let cap_low = cap
        .iter()
        .fold(f64::INFINITY, |low, point| low.min(point.1));
    let cap_high = cap
        .iter()
        .fold(f64::NEG_INFINITY, |high, point| high.max(point.1));
    let scale = low.abs().max(high.abs()).max(1.0);
    let flat = (cap_high - cap_low).abs() <= 1e-6 * scale;
    // The cap can sit strictly beyond the scalloped wire's range or touch it
    // at one extreme (a groove tangent to the rim vertex); either way the
    // region between the wires is the strip one turn wide.
    let touch = 1e-6 * scale;
    let beyond = cap_high <= low + touch || cap_low >= high - touch;
    if !flat || !beyond {
        return Ok(None);
    }
    let loops = match &face.domain {
        FaceDomain::Trimmed { loops } | FaceDomain::Complement { loops } => loops,
        _ => return Ok(None),
    };
    let mut sides = Vec::new();
    for points in loops {
        for index in 0..points.len() {
            let (u0, v0) = points[index];
            let (u1, v1) = points[(index + 1) % points.len()];
            if u0 == u1 && v0 != v1 && u0.is_finite() && v0.is_finite() && v1.is_finite() {
                sides.push((u0, v0, v1));
            }
        }
    }
    Ok(Some(sides))
}

/// The parameter pieces of one edge that the boundary rule integrates on its
/// own.
///
/// A spline is only smooth inside one knot span, so one Gauss rule over the
/// whole edge would average away its shape. Traced intersection curves are
/// dense (a knot per traced point), so the piece count is capped: past a few
/// dozen pieces the rule has resolved the curve and more pieces only cost
/// time. A circle or ellipse is split at quarter turns, which keeps the rule's
/// promise that a low frequency trigonometric integrand comes out exact; on a
/// sphere `fine` asks for finer pieces, because the chart latitude of a tilted
/// loop changes fast near a pole. A line needs no split.
fn edge_spans(curve: &crate::shape::EdgeCurve, t0: f64, t1: f64, fine: bool) -> Vec<(f64, f64)> {
    use crate::shape::EdgeCurve;
    let (low, high) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
    let mut bounds = vec![low];
    match curve {
        EdgeCurve::BSpline(spline) => {
            // A spline is smooth between knots, so put a piece boundary on
            // every distinct interior knot. Repeated knot entries multiply
            // the count by the degree; splitting on each of those copies
            // wasted most of the quadrature on a high-degree traced curve.
            let scale = 1.0 + low.abs().max(high.abs());
            let interior: Vec<f64> = spline
                .expanded_knots()
                .iter()
                .copied()
                .filter(|&knot| knot > low && knot < high)
                .collect();
            let mut distinct = interior.clone();
            distinct.sort_by(|a, b| a.total_cmp(b));
            distinct.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * scale);
            if spline.degree() == 1 {
                // A degree-1 spline is a polyline: its integrand jumps in
                // slope at every knot, so each span is its own piece however
                // many there are. Finer subdivision inside a span adds
                // nothing, and a coarser one integrates across corners.
                bounds.extend(distinct);
            } else if interior.len() > distinct.len() && distinct.len() < 64 {
                // Repeated knot entries would otherwise multiply the
                // subdivision count by the multiplicity; split once per
                // distinct interior knot instead.
                bounds.extend(distinct);
            } else {
                // A knot with no repeated entries keeps the original uniform
                // subdivision so existing measurements stay bit-identical.
                let pieces = interior.len().clamp(1, 64);
                for piece in 1..pieces {
                    bounds.push(low + (high - low) * piece as f64 / pieces as f64);
                }
            }
        }
        EdgeCurve::Circle(_) | EdgeCurve::Ellipse(_) => {
            // A quarter is not enough for a tilted loop on a sphere: its chart
            // coordinates near a pole change fast enough that sixteen Gauss
            // nodes per quarter leave a few parts in 10^8 in the cap's second
            // moments. A thirty-second of a turn keeps the same nodes per
            // piece and resolves the loop. The extra evaluations are cheap
            // beside the boolean itself.
            let step = if fine {
                std::f64::consts::PI / 32.0
            } else {
                std::f64::consts::FRAC_PI_2
            };
            let pieces = ((high - low) / step).ceil().max(1.0);
            let pieces = pieces as usize;
            for piece in 1..pieces {
                bounds.push(low + (high - low) * piece as f64 / pieces as f64);
            }
        }
        // A hyperbola's and a parabola's parameter is not an angle. Split the
        // arc into a fixed number of even pieces instead: enough for the
        // quadrature to follow the curve, and bounded so a long imported edge
        // cannot make the mass pass unbounded.
        EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) => {
            let pieces = if fine { 64 } else { 16 };
            for piece in 1..pieces {
                bounds.push(low + (high - low) * piece as f64 / pieces as f64);
            }
        }
        EdgeCurve::Line(_) => {}
    }
    bounds.push(high);
    let mut spans: Vec<(f64, f64)> = bounds.windows(2).map(|pair| (pair[0], pair[1])).collect();
    if t0 > t1 {
        // A reversed edge is walked from `last` down to `first`: run the
        // pieces in reverse too, so the samples stay in one continuous order.
        spans.reverse();
        for span in &mut spans {
            *span = (span.1, span.0);
        }
    }
    spans
}

/// Unwrap a periodic surface parameter next to the previous boundary sample.
pub(crate) fn unwrap_u(u: f64, previous: &mut Option<f64>) -> f64 {
    unwrap_period(u, previous, TAU)
}

/// Unwrap a parameter that repeats with `period`, choosing the copy nearest
/// the previous boundary sample. A B-spline surface of revolution repeats
/// with the width of its own chart instead of `2 pi`.
fn unwrap_period(mut u: f64, previous: &mut Option<f64>, period: f64) -> f64 {
    if let Some(previous) = *previous {
        let half = 0.5 * period;
        while u - previous > half {
            u -= period;
        }
        while previous - u > half {
            u += period;
        }
    }
    *previous = Some(u);
    u
}

/// `dv/dt` of the branch of the surface parameter along a boundary curve.
///
/// The surface parameters of a point are fixed by the surface, and the point
/// moves along `tangent`, so the chain rule gives `dv` in closed form. A
/// sphere's `v` is its latitude and a torus's is its tube angle; both are
/// `atan2` of two local coordinates, differentiated here without a finite
/// difference so the boundary integral keeps its full accuracy.
fn chart_dv(
    surface: &FaceSurface,
    point: Vec3,
    tangent: Vec3,
    known: Option<(f64, f64)>,
) -> Result<f64, ShapeError> {
    let (frame, kind) = match surface {
        FaceSurface::Plane(plane) => (plane.frame(), ChartKind::Plane),
        FaceSurface::Cylinder(cylinder) => (cylinder.frame(), ChartKind::Cylinder),
        FaceSurface::Cone(cone) => (cone.frame(), ChartKind::Cone(cone.shape().1)),
        FaceSurface::Sphere(sphere) => (sphere.frame(), ChartKind::Sphere(sphere.radius())),
        FaceSurface::Torus(torus) => {
            let (major, minor) = torus.radii();
            (torus.frame(), ChartKind::Torus { major, minor })
        }
        FaceSurface::BSpline(spline) => {
            let (u, v) = match known {
                Some(parameters) => parameters,
                None => {
                    let projection = spline.project_point(point)?;
                    (projection.u, projection.v)
                }
            };
            let (_, du, dv) = spline.first_derivatives(u, v)?;
            let e = du.dot(du);
            let f = du.dot(dv);
            let g = dv.dot(dv);
            let det = e * g - f * f;
            let scale = e * g + f * f;
            if !det.is_finite() || !scale.is_finite() || scale <= 0.0 || det.abs() <= 1e-24 * scale
            {
                return Err(ShapeError::UnsupportedFeature {
                    detail: "a degenerate b-spline surface chart at a boundary point".to_string(),
                });
            }
            let rhs_u = du.dot(tangent);
            let rhs_v = dv.dot(tangent);
            let chart_dv = (e * rhs_v - f * rhs_u) / det;
            if !chart_dv.is_finite() {
                return Err(ShapeError::NotFinite);
            }
            return Ok(chart_dv);
        }
    };
    let offset = point - frame.origin();
    let (x, y, z) = (
        offset.dot(frame.x()),
        offset.dot(frame.y()),
        offset.dot(frame.z()),
    );
    let (dx, dy, dz) = (
        tangent.dot(frame.x()),
        tangent.dot(frame.y()),
        tangent.dot(frame.z()),
    );
    let radial = (x * x + y * y).sqrt();
    let d_radial = if radial > 0.0 {
        (x * dx + y * dy) / radial
    } else {
        0.0
    };
    let dv = match kind {
        ChartKind::Plane => dy,
        ChartKind::Cylinder => dz,
        ChartKind::Cone(half_angle) => dz / half_angle.cos(),
        ChartKind::Sphere(radius) => {
            let denominator = radius * radius;
            if denominator <= 0.0 {
                0.0
            } else {
                (radial * dz - z * d_radial) / denominator
            }
        }
        ChartKind::Torus { major, minor } => {
            let tube = radial - major;
            let denominator = tube * tube + z * z;
            if denominator <= minor * minor * 1e-24 || denominator <= 0.0 {
                0.0
            } else {
                (tube * dz - z * d_radial) / denominator
            }
        }
    };
    Ok(dv)
}

/// `du/dt` of the branch of the surface parameter along a boundary curve.
///
/// Every surface of revolution measures `u` about its own axis, so `u` is
/// `atan2` of the two local coordinates and `du` is their cross product over
/// the squared radius. A plane's `u` is a plain coordinate.
fn chart_du(surface: &FaceSurface, point: Vec3, tangent: Vec3) -> Result<f64, ShapeError> {
    let frame = match surface {
        FaceSurface::Plane(plane) => plane.frame(),
        FaceSurface::Cylinder(cylinder) => cylinder.frame(),
        FaceSurface::Cone(cone) => cone.frame(),
        FaceSurface::Sphere(sphere) => sphere.frame(),
        FaceSurface::Torus(torus) => torus.frame(),
        FaceSurface::BSpline(_) => {
            return Err(ShapeError::UnsupportedFeature {
                detail: "mass properties of a b-spline surface face are not built yet".to_string(),
            });
        }
    };
    let offset = point - frame.origin();
    let x = offset.dot(frame.x());
    let y = offset.dot(frame.y());
    if matches!(surface, FaceSurface::Plane(_)) {
        return Ok(tangent.dot(frame.x()));
    }
    let radial_sq = x * x + y * y;
    if radial_sq <= 0.0 {
        return Ok(0.0);
    }
    let dx = tangent.dot(frame.x());
    let dy = tangent.dot(frame.y());
    Ok((x * dy - y * dx) / radial_sq)
}

/// Which surface parameter the boundary derivative is for.
#[derive(Debug, Clone, Copy)]
enum ChartKind {
    Plane,
    Cylinder,
    Cone(f64),
    Sphere(f64),
    Torus { major: f64, minor: f64 },
}

/// The exact area of one face, in square millimetres.
///
/// This is the same integral the surface area of the whole solid is built
/// from, so the face areas of a solid add up to its total area.
pub fn face_area(shape: &Shape, face_id: usize) -> Result<f64, ShapeError> {
    if let Some(area) = shape.known_face_area(face_id) {
        return Ok(area);
    }
    let reference = reference_point(shape);
    face_moment(shape, face_id, reference).map(|moment| moment.area)
}

/// The mass integrals of one face about `reference`.
fn face_moment(shape: &Shape, face_id: usize, reference: Vec3) -> Result<Moment, ShapeError> {
    face_moment_on_chart(shape, face_id, reference).map(|(moment, _)| moment)
}

/// The mass integrals of one face, and whether its chart polygon is the
/// material region.
///
/// The second value is false where the face is not integrated over the chart
/// polygon: a winding cap on a sphere, whose polygon is the thin band between
/// the loop's two copies; a band with holes; a torus axis band; and a closed
/// surface's complement. The independent estimate in [`mass_properties`] needs
/// a true here.
pub(crate) fn face_moment_on_chart(
    shape: &Shape,
    face_id: usize,
    reference: Vec3,
) -> Result<(Moment, bool), ShapeError> {
    let face = shape.face(face_id);
    // A cone or sphere band that is a full turn between two latitude circles
    // and has a hole cut through it (a lamp shade bored by a cylinder, a bowl
    // with drilled holes): the band itself is the tensor rule over its
    // rectangle chart, exactly, and each hole is the boundary integral of its
    // own closed loop. The latitude circles wind a whole turn, but their chart
    // is a line at constant `v`, so they add nothing and the winding rule does
    // not apply to them.
    if band_with_holes_face(face) {
        return band_holes_moment(shape, face_id, reference).map(|moment| (moment, false));
    }
    if let Some(moment) = sphere_graph_band_moment(shape, face_id, reference)? {
        return Ok((moment, false));
    }
    // A B-spline face is only built from a chart rectangle or a traced trim;
    // whole or complement regions have no exact chart integral yet.
    if matches!(face.surface, FaceSurface::BSpline(_))
        && !matches!(
            face.domain,
            FaceDomain::Rectangle { .. } | FaceDomain::Trimmed { .. }
        )
    {
        return Err(ShapeError::UnsupportedFaceDomain { face: face_id });
    }
    // A trim whose loops come from exact traced curves is integrated along
    // those wires. That also covers a strip of a torus between two loops that
    // each wind a whole turn round the chart: the boundary integral along the
    // wires lands on the band between them, and the rest of the torus is the
    // same face stored as a complement below.
    if matches!(face.domain, FaceDomain::Trimmed { .. }) {
        // A trimmed B-spline face is integrated along its exact wires with
        // the surface's own chart antiderivative. The triangulated chart
        // estimate below is skipped: a chord triangulation of a curved trim
        // is not a second opinion here.
        if matches!(face.surface, FaceSurface::BSpline(_)) {
            let (moment, winding) = boundary_moment(shape, face_id, reference)?;
            if winding {
                return Err(ShapeError::UnsupportedSolid);
            }
            return Ok((moment, false));
        }
        // A strip of a torus between two loops that wind the axis has no
        // ordinary chart area: its wires' `v` only runs over the notch arcs, so
        // the `∮ G dv` rule cancels to the notches alone. The strip is the
        // difference of the caps under its two graphs, which `∮ F du` reads
        // exactly along the same wires.
        if axis_band(face) {
            if let Some(moment) = axis_band_moment(shape, face_id, reference)? {
                return Ok((moment, false));
            }
            // The exact caps need both wires to turn once about the axis; when
            // they do not, fall through to the chord ribbon, which is the same
            // region.
        } else {
            // A winding wire is a pole cap: the wire integral is closed with a
            // seam to the pole, not with the chart polygon, so the polygon is
            // the thin band and cannot be the estimate's region.
            let (moment, winding) = boundary_moment(shape, face_id, reference)?;
            return Ok((moment, !winding));
        }
    }
    // A closed surface's complement is the whole chart less the cap inside
    // each loop. The whole chart comes out of the tensor rule exactly (its
    // integrand is a low frequency trigonometric polynomial), and each loop is
    // an exact traced curve, so subtracting its boundary integral keeps the
    // chord polygon of the loop out of the number as well.
    if matches!(face.domain, FaceDomain::Complement { .. }) {
        let mut whole = Moment::default();
        let mut chart = Vec::new();
        whole_stations(&mut chart, face, face_id)?;
        for station in chart {
            let cell = density(&face.surface, station.u, station.v, 1.0, reference)?;
            whole.add_scaled(&cell, station.weight);
        }
        // The tensor rule over the chart is signed by the chart orientation;
        // the boundary integral is signed by the face's own sense.
        let outward = if face.same_sense { 1.0 } else { -1.0 };
        whole.volume *= outward;
        for value in &mut whole.first {
            *value *= outward;
        }
        for row in &mut whole.second {
            for value in row {
                *value *= outward;
            }
        }
        let (removed, winding) = boundary_moment(shape, face_id, reference)?;
        if winding {
            // `boundary_moment` returns the material side of a winding loop,
            // not the cap to subtract; subtracting it would flip the face.
            return Err(ShapeError::UnsupportedSolid);
        }
        whole.add_scaled(&removed, -1.0);
        return Ok((whole, false));
    }
    if matches!(face.surface, FaceSurface::BSpline(_)) {
        let FaceDomain::Rectangle { .. } = face.domain else {
            return Err(ShapeError::UnsupportedFaceDomain { face: face_id });
        };
        return bspline_rectangle_moment(shape, face_id, reference).map(|moment| (moment, false));
    }
    let sense = if face.same_sense { 1.0 } else { -1.0 };
    let mut moment = Moment::default();
    for station in stations(shape, face_id)? {
        let cell = density(&face.surface, station.u, station.v, sense, reference)?;
        moment.add_scaled(&cell, station.weight);
    }
    Ok((moment, false))
}

/// The 16x16 tensor Gauss stations of one triangle, by the Duffy map.
fn triangle_stations(
    out: &mut Vec<Station>,
    triangle: &[(f64, f64); 3],
    sign: f64,
) -> Result<(), ShapeError> {
    triangle_stations_with(out, triangle, sign, &GAUSS_16)
}

/// [`triangle_stations`] with an explicit one-dimensional Gauss rule.
fn triangle_stations_with(
    out: &mut Vec<Station>,
    &[a, b, c]: &[(f64, f64); 3],
    sign: f64,
    rule: &[(f64, f64)],
) -> Result<(), ShapeError> {
    let ab = (b.0 - a.0, b.1 - a.1);
    let ac = (c.0 - a.0, c.1 - a.1);
    let jacobian = (ab.0 * ac.1 - ab.1 * ac.0).abs();
    if !jacobian.is_finite() || jacobian == 0.0 {
        return Err(ShapeError::BadFaceDomain { face: 0 });
    }
    for &(xs, ws) in rule {
        let s = 0.5 * (xs + 1.0);
        for &(xt, wt) in rule {
            // The Duffy map from the unit square to the reference triangle:
            // `t` shrinks towards the `a` corner as `s` grows, and the
            // jacobian carries the same factor.
            let t = 0.5 * (xt + 1.0) * (1.0 - s);
            out.push(Station {
                u: a.0 + s * ab.0 + t * ac.0,
                v: a.1 + s * ab.1 + t * ac.1,
                weight: sign * ws * wt * 0.25 * jacobian * (1.0 - s),
            });
        }
    }
    Ok(())
}

/// Split a simple polygon into triangles by ear clipping. The polygon may be
/// clockwise or counter-clockwise and may be concave; it must not cross itself.
pub fn triangulate_polygon(points: &[(f64, f64)]) -> Option<Vec<[(f64, f64); 3]>> {
    let mut points = points.to_vec();
    if points.len() >= 2 {
        let last = points[points.len() - 1];
        let first = points[0];
        if (last.0 - first.0).abs() <= f64::EPSILON && (last.1 - first.1).abs() <= f64::EPSILON {
            points.pop();
        }
    }
    if points.len() < 3 {
        return None;
    }
    let scale = points
        .iter()
        .fold(1.0_f64, |acc, p| acc.max(p.0.abs()).max(p.1.abs()));
    let epsilon = 1e-12 * scale;

    let signed_area = {
        let mut sum = 0.0;
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            sum += a.0 * b.1 - b.0 * a.1;
        }
        sum * 0.5
    };
    if signed_area.abs() <= epsilon {
        return None;
    }
    if signed_area < 0.0 {
        points.reverse();
    }

    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    };
    // Only a reflex vertex can lie inside an ear. Testing every vertex would
    // also find the other side of a zero-width bridge slit, whose vertices are
    // convex but geometrically inside the ear on the near side; that would
    // refuse every ear around a bridged hole. This is the usual ear test: an
    // ear is convex, and no reflex vertex of the polygon falls inside it.
    // Repeated vertices of a pinched ring (two tangent holes meeting at one
    // point, or the two sides of a bridge) come from different curve
    // projections and can differ by a few tens of nanometres at this scale, so
    // point identity uses a wider tolerance than the area epsilon.
    let point_tolerance = 1e-9 * scale;
    let same_point = |p: (f64, f64), q: (f64, f64)| {
        (p.0 - q.0).abs() <= point_tolerance && (p.1 - q.1).abs() <= point_tolerance
    };
    let inside = |p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        let d1 = cross(a, b, p);
        let d2 = cross(b, c, p);
        let d3 = cross(c, a, p);
        d1 >= -epsilon && d2 >= -epsilon && d3 >= -epsilon
    };

    // The ear test is the same greedy scan as before: always try the first
    // remaining vertex, clip the first ear whose triangle holds no reflex
    // vertex and whose diagonal meets no other edge. The naive loop is
    // quadratic in the point count for the point-in-ear scan and in the
    // segment check for the diagonal scan, which dominated validation on
    // faces with hundreds of sampled chords (a knob rim with 18 grooves has
    // over four thousand). Spatial grids answer both queries with the exact
    // same predicates over a superset of the candidates, so the chosen ears,
    // their order and the resulting triangles are unchanged.
    let n = points.len();
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(x, y) in &points {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let span = (max_x - min_x).max(max_y - min_y);
    if !span.is_finite() || span <= 0.0 {
        return None;
    }
    let side = (n as f64).sqrt().ceil().max(1.0) as usize;
    let side = side.min(256);
    let cell = span / side as f64;
    let cell_of = |p: (f64, f64)| -> (usize, usize) {
        let cx = ((p.0 - min_x) / cell).floor();
        let cy = ((p.1 - min_y) / cell).floor();
        (
            cx.clamp(0.0, (side - 1) as f64) as usize,
            cy.clamp(0.0, (side - 1) as f64) as usize,
        )
    };
    let cell_span_x = |lo: f64, hi: f64| -> (usize, usize) {
        let a = ((lo - min_x) / cell).floor().clamp(0.0, (side - 1) as f64) as usize;
        let b = ((hi - min_x) / cell).floor().clamp(0.0, (side - 1) as f64) as usize;
        (a, b)
    };
    let cell_span_y = |lo: f64, hi: f64| -> (usize, usize) {
        let a = ((lo - min_y) / cell).floor().clamp(0.0, (side - 1) as f64) as usize;
        let b = ((hi - min_y) / cell).floor().clamp(0.0, (side - 1) as f64) as usize;
        (a, b)
    };

    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    let mut alive = vec![true; n];
    // Active convex vertices as a cyclic ordered bitset. The ear scan only
    // ever clips a convex vertex (a reflex one fails the cross test), so
    // stepping through convex vertices skips long runs of reflex points
    // without changing which ear is tried first.
    let words = n.div_ceil(64);
    let mut convex_mask = vec![0_u64; words];
    let set_convex = |mask: &mut Vec<u64>, prev: &[usize], next: &[usize], index: usize| {
        let value = cross(points[prev[index]], points[index], points[next[index]]) > epsilon;
        if value {
            mask[index / 64] |= 1_u64 << (index % 64);
        } else {
            mask[index / 64] &= !(1_u64 << (index % 64));
        }
    };
    for i in 0..n {
        set_convex(&mut convex_mask, &prev, &next, i);
    }
    let is_convex =
        |mask: &[u64], index: usize| -> bool { (mask[index / 64] >> (index % 64)) & 1 != 0 };
    let next_convex = |mask: &[u64], from: usize| -> Option<usize> {
        let word = from / 64;
        let bit = from % 64;
        let first = mask[word] & (!0_u64 << bit);
        if first != 0 {
            return Some(word * 64 + first.trailing_zeros() as usize);
        }
        for (offset, &bits) in mask.iter().enumerate().take(words).skip(word + 1) {
            if bits != 0 {
                return Some(offset * 64 + bits.trailing_zeros() as usize);
            }
        }
        for (offset, &bits) in mask.iter().enumerate().take(word) {
            if bits != 0 {
                return Some(offset * 64 + bits.trailing_zeros() as usize);
            }
        }
        None
    };

    // Static grid of every vertex, by position: a query rectangle yields the
    // points that can possibly fall in an ear.
    let mut point_cells: Vec<Vec<usize>> = vec![Vec::new(); side * side];
    for (i, &p) in points.iter().enumerate() {
        let (cx, cy) = cell_of(p);
        point_cells[cy * side + cx].push(i);
    }

    // Dynamic grid of the polygon's current edges, keyed by the edge's start
    // vertex: `next[u]` is its end.
    let mut edge_cells: Vec<Vec<usize>> = vec![Vec::new(); side * side];
    let insert_edge = |edge_cells: &mut Vec<Vec<usize>>, u: usize, v: usize| {
        let (x0, x1) = cell_span_x(points[u].0.min(points[v].0), points[u].0.max(points[v].0));
        let (y0, y1) = cell_span_y(points[u].1.min(points[v].1), points[u].1.max(points[v].1));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                edge_cells[cy * side + cx].push(u);
            }
        }
    };
    let remove_edge = |edge_cells: &mut Vec<Vec<usize>>, u: usize, v: usize| {
        let (x0, x1) = cell_span_x(points[u].0.min(points[v].0), points[u].0.max(points[v].0));
        let (y0, y1) = cell_span_y(points[u].1.min(points[v].1), points[u].1.max(points[v].1));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                let cell_edges = &mut edge_cells[cy * side + cx];
                if let Some(index) = cell_edges.iter().position(|&known| known == u) {
                    cell_edges.swap_remove(index);
                }
            }
        }
    };
    for (u, &next_u) in next.iter().enumerate() {
        insert_edge(&mut edge_cells, u, next_u);
    }

    let mut start = 0usize;
    let mut remaining = n;
    let mut triangles = Vec::with_capacity(n.saturating_sub(2));
    while remaining > 3 {
        let mut clipped = false;
        let first_candidate = next_convex(&convex_mask, start)?;
        let mut j = first_candidate;
        loop {
            let i = prev[j];
            let l = next[j];
            let (a, b, c) = (points[i], points[j], points[l]);
            {
                let mut blocked = false;
                // A point inside the triangle (allowing the same epsilon slack)
                // cannot lie farther than `epsilon / |edge|` from any edge's
                // line. Expand the triangle by that distance (plus a rounding
                // allowance) so the grid query is a superset.
                let ab = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
                let bc = ((c.0 - b.0).powi(2) + (c.1 - b.1).powi(2)).sqrt();
                let ca = ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt();
                let shortest = ab.min(bc).min(ca);
                let (query_margin, row_first, row_last) = if shortest > 1e-300 {
                    let margin = ((epsilon + 1e-12 * scale * scale) * 8.0) / shortest;
                    let rows = cell_span_y(
                        a.1.min(b.1).min(c.1) - margin,
                        a.1.max(b.1).max(c.1) + margin,
                    );
                    (margin, rows.0, rows.1)
                } else {
                    (span, 0, side - 1)
                };
                'points: for cy in row_first..=row_last {
                    // The horizontal extent of the triangle (expanded by
                    // `query_margin`) inside this grid row. A fan ear is a
                    // long, thin wedge whose bounding box covers most of the
                    // polygon; querying only the rows and columns the triangle
                    // actually reaches keeps the candidate set small.
                    let row_low = min_y + cy as f64 * cell - query_margin;
                    let row_high = min_y + (cy + 1) as f64 * cell + query_margin;
                    let mut lo_x = f64::INFINITY;
                    let mut hi_x = f64::NEG_INFINITY;
                    let mut any = false;
                    for vertex in [a, b, c] {
                        if vertex.1 >= row_low && vertex.1 <= row_high {
                            lo_x = lo_x.min(vertex.0);
                            hi_x = hi_x.max(vertex.0);
                            any = true;
                        }
                    }
                    for (p, q) in [(a, b), (b, c), (c, a)] {
                        let dy = q.1 - p.1;
                        if dy == 0.0 {
                            continue;
                        }
                        for target in [row_low, row_high] {
                            if (p.1 - target) * (q.1 - target) <= 0.0 {
                                let t = (target - p.1) / dy;
                                if (0.0..=1.0).contains(&t) {
                                    let x = p.0 + t * (q.0 - p.0);
                                    lo_x = lo_x.min(x);
                                    hi_x = hi_x.max(x);
                                    any = true;
                                }
                            }
                        }
                    }
                    if !any {
                        continue;
                    }
                    let (cx0, cx1) = cell_span_x(lo_x - query_margin, hi_x + query_margin);
                    for cx in cx0..=cx1 {
                        for &m in &point_cells[cy * side + cx] {
                            if m == i || m == j || m == l || !alive[m] || is_convex(&convex_mask, m)
                            {
                                continue;
                            }
                            // A bridged hole repeats two points; those copies
                            // sit on the ear's boundary and must not count as
                            // points inside it.
                            let p = points[m];
                            let same = |q: (f64, f64)| same_point(p, q);
                            if same(a) || same(b) || same(c) {
                                continue;
                            }
                            if inside(p, a, b, c) {
                                blocked = true;
                                break 'points;
                            }
                        }
                    }
                }
                if !blocked {
                    // The diagonal has to stay inside the polygon. Around a
                    // bridged hole the ring is only weakly simple: an ear can
                    // be locally convex and hold no reflex vertex, yet its
                    // diagonal crosses the zero-width bridge slit and would cut
                    // across the hole.
                    let mut clear = true;
                    let pad = 1e-11 * scale;
                    let (ey0, ey1) = cell_span_y(a.1.min(c.1) - pad, a.1.max(c.1) + pad);
                    'edges: for cy in ey0..=ey1 {
                        // The portion of the diagonal inside this grid row:
                        // a diagonal across the polygon covers only one or
                        // two columns per row, not its whole bounding box.
                        let row_low = min_y + cy as f64 * cell - pad;
                        let row_high = min_y + (cy + 1) as f64 * cell + pad;
                        let dy = c.1 - a.1;
                        let mut lo_x = f64::INFINITY;
                        let mut hi_x = f64::NEG_INFINITY;
                        let mut any = false;
                        for vertex in [a, c] {
                            if vertex.1 >= row_low && vertex.1 <= row_high {
                                lo_x = lo_x.min(vertex.0);
                                hi_x = hi_x.max(vertex.0);
                                any = true;
                            }
                        }
                        if dy != 0.0 {
                            for target in [row_low, row_high] {
                                if (a.1 - target) * (c.1 - target) <= 0.0 {
                                    let t = (target - a.1) / dy;
                                    if (0.0..=1.0).contains(&t) {
                                        let x = a.0 + t * (c.0 - a.0);
                                        lo_x = lo_x.min(x);
                                        hi_x = hi_x.max(x);
                                        any = true;
                                    }
                                }
                            }
                        }
                        if !any {
                            continue;
                        }
                        let (ex0, ex1) = cell_span_x(lo_x - pad, hi_x + pad);
                        for cx in ex0..=ex1 {
                            for &u in &edge_cells[cy * side + cx] {
                                if !alive[u] {
                                    continue;
                                }
                                let v = next[u];
                                if u == i || v == i || u == l || v == l {
                                    continue;
                                }
                                // A pinched region repeats a point, as two
                                // tangent holes do at their contact. An edge
                                // that meets the ear only at that same
                                // repeated vertex does not cross the diagonal.
                                let (pu, pv) = (points[u], points[v]);
                                if [a, b, c]
                                    .iter()
                                    .any(|&end| same_point(end, pu) || same_point(end, pv))
                                {
                                    continue;
                                }
                                if crate::region::segments_meet(a, c, pu, pv) {
                                    clear = false;
                                    break 'edges;
                                }
                            }
                        }
                    }
                    if clear {
                        triangles.push([a, b, c]);
                        remove_edge(&mut edge_cells, i, j);
                        remove_edge(&mut edge_cells, j, l);
                        next[i] = l;
                        prev[l] = i;
                        alive[j] = false;
                        convex_mask[j / 64] &= !(1_u64 << (j % 64));
                        insert_edge(&mut edge_cells, i, l);
                        set_convex(&mut convex_mask, &prev, &next, i);
                        set_convex(&mut convex_mask, &prev, &next, l);
                        if j == start {
                            start = l;
                        }
                        remaining -= 1;
                        clipped = true;
                        break;
                    }
                }
            }
            let Some(advance) = next_convex(&convex_mask, (j + 1) % n) else {
                break;
            };
            if advance == first_candidate {
                break;
            }
            j = advance;
        }
        if !clipped {
            return None;
        }
    }
    // The last three may be collinear: a hole touching the outer wire splices
    // in at a shared vertex, which leaves a zero-area sliver behind.
    let last = [
        points[start],
        points[next[start]],
        points[next[next[start]]],
    ];
    if cross(last[0], last[1], last[2]) > epsilon {
        triangles.push(last);
    }
    Some(triangles)
}

/// A triangulation for the chart estimate only.
///
/// Trimmed faces on hole-heavy parts are mostly convex loops: sampled round
/// holes and rims with hundreds of chords. Ear clipping handles them, but it
/// tests every ear against the remaining polygon, so many convex loops make
/// the estimate cost grow with the square of the chord count; a loop with a
/// few hundred points is already several milliseconds, and a plate with two
/// hundred holes has hundreds of those loops. Any triangulation of a convex
/// polygon integrates the same region, so a convex loop is fanned here in one
/// pass. Collinear boundary samples are dropped to the corners first (a
/// rectangular chart loop sampled along its sides is weakly convex). Loops
/// with a reflex corner still go through the exact ear clipper.
fn for_each_estimate_triangle(
    points: &[(f64, f64)],
    corners: &mut Vec<(f64, f64)>,
    mut each: impl FnMut([(f64, f64); 3]) -> Option<()>,
) -> Option<()> {
    let mut n = points.len();
    if n >= 2 {
        let last = points[n - 1];
        let first = points[0];
        if (last.0 - first.0).abs() <= f64::EPSILON && (last.1 - first.1).abs() <= f64::EPSILON {
            n -= 1;
        }
    }
    if n < 3 {
        return None;
    }
    let source = &points[..n];
    let scale = source.iter().fold(1.0_f64, |acc, point| {
        acc.max(point.0.abs()).max(point.1.abs())
    });
    let epsilon = 1e-12 * scale;
    let signed_area = {
        let mut sum = 0.0;
        for i in 0..n {
            let a = source[i];
            let b = source[(i + 1) % n];
            sum += a.0 * b.1 - b.0 * a.1;
        }
        sum * 0.5
    };
    if signed_area.abs() <= epsilon {
        return None;
    }
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    };
    let direction = if signed_area < 0.0 { -1.0 } else { 1.0 };
    corners.clear();
    for i in 0..n {
        let a = source[(i + n - 1) % n];
        let b = source[i];
        let c = source[(i + 1) % n];
        let turn = direction * cross(a, b, c);
        if turn > epsilon {
            corners.push(b);
        } else if turn >= -epsilon {
            // A point in the middle of a straight chart side is not a corner.
            // Reversing back along the same line is a spike, not a convex
            // boundary, and is left to the general clipper.
            let along = (b.0 - a.0) * (c.0 - b.0) + (b.1 - a.1) * (c.1 - b.1);
            if along <= 0.0 {
                for triangle in triangulate_polygon(points)? {
                    each(triangle)?;
                }
                return Some(());
            }
        } else {
            for triangle in triangulate_polygon(points)? {
                each(triangle)?;
            }
            return Some(());
        }
    }
    if corners.len() < 3 {
        for triangle in triangulate_polygon(points)? {
            each(triangle)?;
        }
        return Some(());
    }
    if signed_area < 0.0 {
        corners.reverse();
    }
    let m = corners.len();
    for i in 0..m {
        let a = corners[(i + m - 1) % m];
        let b = corners[i];
        let c = corners[(i + 1) % m];
        if cross(a, b, c) <= epsilon {
            for triangle in triangulate_polygon(points)? {
                each(triangle)?;
            }
            return Some(());
        }
    }
    for k in 0..m - 3 {
        each([corners[m - 1], corners[k], corners[k + 1]])?;
    }
    each([corners[m - 3], corners[m - 2], corners[m - 1]])?;
    Some(())
}

/// The area and volume of the chart-polygon estimate. The cross-check in
/// [`mass_properties`] compares only these two totals, so the estimate never
/// accumulates the first and second moments.
#[derive(Debug, Clone, Copy, Default)]
struct ChartEstimate {
    area: f64,
    volume: f64,
}

/// The chart-tensor estimate of one face's moments, for the cross-check in
/// [`mass_properties`].
///
/// A trimmed face is integrated along its exact wires, and a one-turn strip
/// also needs the chart polygon's seam sides; that path is exact but intricate.
/// The same region has a plain Gauss rule over its triangulated chart (a
/// six-point exact rule per triangle on a plane, the 16x16 tensor rule on a
/// curved surface). That rule touches no wire, antiderivative or seam, so it
/// is a cheap second opinion: a mistake on either side shows up as a
/// disagreement of more than a fraction of a percent.
///
/// A face whose chart polygon is not the material region is never asked for:
/// `face_moment_on_chart` reports a winding loop (a thin band on a sphere), a
/// band with holes, a torus axis band and a complement as not on the chart, and
/// the caller keeps the exact path for them.
fn chart_estimate(shape: &Shape, face_id: usize, reference: Vec3) -> Option<ChartEstimate> {
    let face = shape.face(face_id);
    let FaceDomain::Trimmed { loops } = &face.domain else {
        return None;
    };
    if loops.is_empty() {
        return None;
    }
    let sense = if face.same_sense { 1.0 } else { -1.0 };
    let mut estimate = ChartEstimate::default();
    let mut stations = Vec::with_capacity(GAUSS_16.len() * GAUSS_16.len());
    // Stored trimmed loops are the outer boundary first and its holes after,
    // all simple closed chart loops. Triangulate each loop on its own and add
    // the outer region while subtracting each hole. Splicing every hole into
    // the outer wire first makes one weakly simple polygon whose ear clipping
    // scans all its bridges and reflex vertices per ear: with hundreds of
    // sampled chords per round hole that is quadratic in the whole chord count
    // and was the bulk of validation time on parts with many holes. The loops
    // cover the same chart region as disjoint triangles, under the same plain
    // tensor Gauss rule over each triangle.
    // On a cylinder or cone the chart density is a low-degree polynomial in
    //  and trigonometric in u over one tiny chord step, so 4x4 points
    // integrate a chord triangle to round-off; a sphere or torus bends its
    // chart in both directions and keeps 8x8.
    let curved_rule: &[(f64, f64)] = match &face.surface {
        FaceSurface::Sphere(_) | FaceSurface::Torus(_) => &GAUSS_8,
        _ => &GAUSS_4,
    };
    let plane_data = match &face.surface {
        FaceSurface::Plane(plane) => {
            let frame = *plane.frame();
            let normal = frame.x().cross(frame.y());
            let jacobian = normal.norm();
            if !jacobian.is_finite() {
                return None;
            }
            Some((frame, normal, jacobian))
        }
        _ => None,
    };
    if let Some((frame, normal, jacobian)) = plane_data {
        // On a plane the density of both the area and the volume flux is
        // linear in the chart coordinates, so the six-point rule over each
        // triangle equals the exact integral over the polygon. Summing the
        // polygon's shoelace area and first moments directly gives the same
        // integral without triangulating every sampled hole first.
        let origin = frame.origin() - reference;
        let axis_u = frame.x();
        let axis_v = frame.y();
        for (index, loop_points) in loops.iter().enumerate() {
            let sign = if index == 0 { 1.0 } else { -1.0 };
            let mut n = loop_points.len();
            if n >= 2 {
                let last = loop_points[n - 1];
                let first = loop_points[0];
                if (last.0 - first.0).abs() <= f64::EPSILON
                    && (last.1 - first.1).abs() <= f64::EPSILON
                {
                    n -= 1;
                }
            }
            if n < 3 {
                return None;
            }
            let mut scale = 1.0_f64;
            let mut cross_sum = 0.0_f64;
            let mut moment_u = 0.0_f64;
            let mut moment_v = 0.0_f64;
            for i in 0..n {
                let a = loop_points[i];
                let b = loop_points[(i + 1) % n];
                scale = scale.max(a.0.abs()).max(a.1.abs());
                let cross = a.0 * b.1 - b.0 * a.1;
                cross_sum += cross;
                moment_u += (a.0 + b.0) * cross;
                moment_v += (a.1 + b.1) * cross;
            }
            let signed_area = 0.5 * cross_sum;
            if !signed_area.is_finite() || signed_area.abs() <= 1e-12 * scale {
                return None;
            }
            // Normalise the winding so the area is positive and the first
            // moments carry the same orientation.
            let orientation = if signed_area < 0.0 { -1.0 } else { 1.0 };
            let area = signed_area * orientation;
            let mu = moment_u * orientation / 6.0;
            let mv = moment_v * orientation / 6.0;
            if !area.is_finite() || !mu.is_finite() || !mv.is_finite() {
                return None;
            }
            let integral_x = origin.x * area + axis_u.x * mu + axis_v.x * mv;
            let integral_y = origin.y * area + axis_u.y * mu + axis_v.y * mv;
            let integral_z = origin.z * area + axis_u.z * mu + axis_v.z * mv;
            let relative_dot_normal =
                integral_x * normal.x + integral_y * normal.y + integral_z * normal.z;
            estimate.area += jacobian * sign * area;
            estimate.volume += (sense * relative_dot_normal / 3.0) * sign;
        }
        return Some(estimate);
    }
    let mut corners: Vec<(f64, f64)> = Vec::new();
    for (index, loop_points) in loops.iter().enumerate() {
        let sign = if index == 0 { 1.0 } else { -1.0 };
        for_each_estimate_triangle(loop_points, &mut corners, |triangle| {
            let [a, b, c] = triangle;
            let ab = (b.0 - a.0, b.1 - a.1);
            let ac = (c.0 - a.0, c.1 - a.1);
            let tri_jacobian = (ab.0 * ac.1 - ab.1 * ac.0).abs();
            if !tri_jacobian.is_finite() || tri_jacobian == 0.0 {
                return None;
            }
            stations.clear();
            triangle_stations_with(&mut stations, &triangle, sign, curved_rule).ok()?;
            for station in &stations {
                let (area, volume) =
                    density_area_volume(&face.surface, station.u, station.v, sense, reference)
                        .ok()?;
                estimate.area += area * station.weight;
                estimate.volume += volume * station.weight;
            }
            Some(())
        })?;
    }
    Some(estimate)
}

/// The largest disagreement between the exact face integrals and the
/// independent chart-tensor estimate that is still accepted, as a fraction of
/// the total.
///
/// The two rules integrate the same region in different ways, so on a correct
/// face they agree to round off (the estimate's only error is the chart
/// polygon's chord approximation of a curved boundary, which is far below this
/// on the sampled loops this build writes). A larger gap means one of them is
/// wrong, and a wrong number with an `ok` is the one outcome the contract does
/// not allow: refuse instead.
const MASS_CROSS_CHECK_TOLERANCE: f64 = 5e-3;

/// Signed volume and total area of a set of faces, integrating each face
/// once in the same order and about the same reference point as
/// [`face_area`] separately. Used when a boolean result has to tell its
/// separate solids from its cavities.
pub(crate) fn shell_signed_volume_and_area(
    shape: &Shape,
    faces: &[usize],
) -> Result<(f64, f64), ShapeError> {
    let reference = reference_point(shape);
    let integrate = |&face_id: &usize| -> Result<Moment, ShapeError> {
        Ok(face_moment_on_chart(shape, face_id, reference)?.0)
    };
    // A small face set finishes serially faster than starting the worker pool.
    const PARALLEL_MIN_FACES: usize = 32;
    let moments: Vec<Result<Moment, ShapeError>> =
        if faces.len() >= PARALLEL_MIN_FACES && crate::thread_count() > 1 {
            use rayon::prelude::*;
            faces.par_iter().map(integrate).collect()
        } else {
            faces.iter().map(integrate).collect()
        };
    let mut volume = 0.0;
    let mut area = 0.0;
    for moment in moments {
        let moment = moment?;
        volume += moment.volume;
        area += moment.area;
    }
    Ok((volume, area))
}

/// Volume, area, centre of mass and inertia of every solid of `shape`. A void
/// shell subtracts the moment of the hollow it bounds.
pub fn mass_properties(shape: &Shape) -> Result<MassProperties, ShapeError> {
    mass_properties_with(shape, None)
}

/// The same mass pass, reusing face moments that validation already integrated.
///
/// Every face moment in `moments` was computed by [`face_moment_on_chart`] for
/// the same shape and face, so the sums are the same numbers; the pass only
/// skips repeating the boundary integrals and still runs the independent chart
/// estimate for every face that reports one.
pub(crate) fn mass_properties_cached(
    shape: &Shape,
    moments: &[Option<(Moment, bool)>],
) -> Result<MassProperties, ShapeError> {
    mass_properties_with(shape, Some(moments))
}

fn mass_properties_with(
    shape: &Shape,
    cached: Option<&[Option<(Moment, bool)>]>,
) -> Result<MassProperties, ShapeError> {
    if shape.solids().is_empty() {
        return Err(ShapeError::NoSolid);
    }
    let reference = reference_point(shape);
    let mut area = 0.0;
    let mut volume = 0.0;
    let mut first = Vec3::ZERO;
    let mut second = [[0.0_f64; 3]; 3];
    // The independent second opinion over the trimmed faces, and how many
    // faces it covers. Faces without an estimate add their exact moment, so
    // the estimate is always the same total as the exact one wherever the
    // chart rule does not apply.
    let mut estimate_area = 0.0;
    let mut estimate_volume = 0.0;
    let mut estimates = 0_usize;

    // Collect the faces in the exact order the serial walk visits them, then
    // integrate each face. Every face's integrals depend only on the
    // (unchanged) shape, so they run in parallel, and the moments are summed
    // below in this original order: the floating-point result is
    // bit-for-bit the same as the serial walk.
    let mut face_ids = Vec::new();
    for solid in shape.solids() {
        // A void shell is walked with the orientation its file gives it, which
        // points into the hollow, away from the material. Its face moments
        // therefore come out negative: the hollow's volume, moment and inertia
        // subtract themselves, and its surface area still adds.
        for shell in std::iter::once(&solid.outer).chain(solid.voids.iter()) {
            face_ids.extend_from_slice(&shell.faces);
        }
    }
    let integrate = |&face_id: &usize| {
        let (moment, on_chart) = match cached.and_then(|all| all.get(face_id).copied().flatten()) {
            Some(known) => known,
            None => face_moment_on_chart(shape, face_id, reference)?,
        };
        let estimate = if on_chart {
            chart_estimate(shape, face_id, reference)
        } else {
            None
        };
        Ok::<_, ShapeError>((moment, estimate))
    };
    const PARALLEL_MIN_FACES: usize = 64;
    let results: Vec<Result<(Moment, Option<ChartEstimate>), ShapeError>> =
        if face_ids.len() >= PARALLEL_MIN_FACES && crate::thread_count() > 1 {
            use rayon::prelude::*;
            face_ids.par_iter().map(integrate).collect()
        } else {
            face_ids.iter().map(integrate).collect()
        };
    for result in results {
        let (moment, estimate) = result?;
        area += moment.area;
        volume += moment.volume;
        first = first + Vec3::new(moment.first[0], moment.first[1], moment.first[2]);
        for i in 0..3 {
            for j in 0..3 {
                second[i][j] += moment.second[i][j];
            }
        }
        if let Some(estimate) = estimate {
            estimate_area += estimate.area;
            estimate_volume += estimate.volume;
            estimates += 1;
        } else {
            estimate_area += moment.area;
            estimate_volume += moment.volume;
        }
    }

    if !area.is_finite() || !volume.is_finite() || !first.is_finite() {
        return Err(ShapeError::NotFinite);
    }

    if estimates > 0 {
        let volume_scale = volume.abs().max(estimate_volume.abs());
        let area_scale = area.abs().max(estimate_area.abs());
        let wrong = (volume - estimate_volume).abs() > MASS_CROSS_CHECK_TOLERANCE * volume_scale
            || (area - estimate_area).abs() > MASS_CROSS_CHECK_TOLERANCE * area_scale;
        if wrong {
            return Err(ShapeError::UnsupportedSolid);
        }
    }

    if !volume.is_finite() || volume <= 0.0 {
        return Err(ShapeError::BadVolume { volume });
    }
    // The moments are about `reference`; move the second moments from there
    // to the centre of mass and report the centre in world coordinates.
    let relative_center = first * (1.0 / volume);
    let center = reference + relative_center;
    let c = [relative_center.x, relative_center.y, relative_center.z];
    for i in 0..3 {
        for j in 0..3 {
            second[i][j] -= volume * c[i] * c[j];
        }
    }
    let trace = second[0][0] + second[1][1] + second[2][2];
    let inertia = [
        trace - second[0][0],
        trace - second[1][1],
        trace - second[2][2],
        -second[0][1],
        -second[0][2],
        -second[1][2],
    ];
    Ok(MassProperties {
        volume,
        area,
        center,
        inertia,
    })
}

/// The volume of one solid, useful for the validity check. A void's signed
/// moments subtract, so a hollow leaves a positive volume of material.
pub fn solid_volume(shape: &Shape, solid: &Solid) -> Result<f64, ShapeError> {
    let reference = reference_point(shape);
    let mut face_ids = Vec::new();
    for shell in std::iter::once(&solid.outer).chain(solid.voids.iter()) {
        face_ids.extend_from_slice(&shell.faces);
    }
    let volumes: Vec<Result<f64, ShapeError>> = if face_ids.len() >= 64 && crate::thread_count() > 1
    {
        use rayon::prelude::*;
        face_ids
            .par_iter()
            .map(|&face_id| face_moment(shape, face_id, reference).map(|moment| moment.volume))
            .collect()
    } else {
        face_ids
            .iter()
            .map(|&face_id| face_moment(shape, face_id, reference).map(|moment| moment.volume))
            .collect()
    };
    let mut volume = 0.0;
    for result in volumes {
        volume += result?;
    }
    Ok(volume)
}

/// [`solid_volume`], also recording each face's full moment for the mass pass
/// that follows validation.
pub(crate) fn solid_volume_recording(
    shape: &Shape,
    solid: &Solid,
    moments: &mut [Option<(Moment, bool)>],
) -> Result<f64, ShapeError> {
    let reference = reference_point(shape);
    let mut face_ids = Vec::new();
    for shell in std::iter::once(&solid.outer).chain(solid.voids.iter()) {
        face_ids.extend_from_slice(&shell.faces);
    }
    // Every face's moment depends only on the unchanged shape and reference
    // point, so large face sets are integrated in parallel; the moments are
    // stored and summed in the original face order, so the result is
    // bit-for-bit the serial one.
    const PARALLEL_MIN_FACES: usize = 64;
    let results: Vec<Result<(Moment, bool), ShapeError>> =
        if face_ids.len() >= PARALLEL_MIN_FACES && crate::thread_count() > 1 {
            use rayon::prelude::*;
            face_ids
                .par_iter()
                .map(|&face_id| face_moment_on_chart(shape, face_id, reference))
                .collect()
        } else {
            face_ids
                .iter()
                .map(|&face_id| face_moment_on_chart(shape, face_id, reference))
                .collect()
        };
    let mut volume = 0.0;
    for (&face_id, result) in face_ids.iter().zip(results) {
        let (moment, on_chart) = result?;
        volume += moment.volume;
        moments[face_id] = Some((moment, on_chart));
    }
    Ok(volume)
}
