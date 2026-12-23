//! Exact conics recovered for B-spline edges that sit on a plane and a cone.
//!
//! The boolean's tracer keeps a cone-plane crossing as a cubic B-spline
//! through hundreds of traced points. That spline is accurate, but a STEP file
//! carrying it is half a megabyte, and OpenCASCADE's mass properties integrate
//! a face bounded by a spline that long inaccurately (the cone-breakout case
//! `p63_00006` came back 3.5 mm^3 too heavy). The intersection of a plane and
//! a cone is an exact circle, ellipse, hyperbola or parabola, so when a
//! B-spline edge borders exactly one plane face and one cone face and its
//! points all lie on that intersection, the writer emits the exact conic
//! instead. The check is geometric and general: any edge on a cone and a plane
//! qualifies, and an edge that does not follow the intersection stays a
//! B-spline.
//!
//! Cone frame: `P(u, v) = O + (r0 + v sin a)(cos u X + sin u Y) + v cos a Z`,
//! so with `t = tan a` and the apex `A = O - Z r0 / t`, the implicit equation
//! is `|P - A|^2 = (1 + t^2) ((P - A) . Z)^2`.
//!
//! For a plane `n . (P - A) = delta` with `m = n . Z`, `k = sqrt(1 - m^2)`,
//! `e1 = (Z - m n) / k` and `e2 = n x e1`, a point of the plane is
//! `P = A + delta n + xi e1 + eta e2` and the cone equation becomes
//!
//! ```text
//! Aq xi^2 + L xi + eta^2 + C = 0
//! Aq = m^2 - t^2 k^2,  L = -2 (1 + t^2) delta m k,
//! C = delta^2 (k^2 - t^2 m^2)
//! ```
//!
//! which classifies as a parabola when `Aq = 0`, an ellipse or hyperbola
//! otherwise.

use kern_math::{BSplineCurve, Cone, Frame, Plane, Vec3};

/// A curve the writer can put in a STEP conic entity, oriented so that its
/// increasing parameter runs from the edge's first vertex to its last.
#[derive(Debug, Clone, Copy)]
pub(crate) enum StepConic {
    Circle {
        frame: Frame,
        radius: f64,
    },
    Ellipse {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    Hyperbola {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    Parabola {
        frame: Frame,
        focal: f64,
    },
}

impl StepConic {
    /// The parameter of `point` along an open conic, or `None` when the conic
    /// is closed.
    fn open_parameter(&self, point: Vec3) -> Option<f64> {
        match self {
            StepConic::Hyperbola { frame, minor, .. } => {
                if *minor == 0.0 {
                    return None;
                }
                let across = (point - frame.origin()).dot(frame.y()) / *minor;
                across.is_finite().then(|| across.asinh())
            }
            StepConic::Parabola { frame, .. } => {
                let along = (point - frame.origin()).dot(frame.y());
                along.is_finite().then_some(along)
            }
            StepConic::Circle { .. } | StepConic::Ellipse { .. } => None,
        }
    }

    /// The parameter range of an open conic edge from its end points.
    pub(crate) fn open_range(&self, start: Vec3, end: Vec3) -> Option<(f64, f64)> {
        Some((self.open_parameter(start)?, self.open_parameter(end)?))
    }

    /// The vertex of a hyperbola or parabola edge whose parameter range runs
    /// across parameter zero. Export splits such an edge at the vertex: a
    /// reader like OCCT turns the whole 3D conic into a 2D curve on the cone
    /// face, and across the vertex that conversion drifts further from the
    /// surface than the file's tolerance allows (`xh03_feed_scoop`), while
    /// each half stays well inside it. OCCT's own STEP writer splits the same
    /// edges at the vertex.
    pub(crate) fn split_point(&self, first: f64, last: f64) -> Option<Vec3> {
        let (low, high) = if first <= last {
            (first, last)
        } else {
            (last, first)
        };
        let margin = 1e-7 * (1.0 + low.abs().max(high.abs()));
        if !low.is_finite() || !high.is_finite() || !(low < -margin && high > margin) {
            return None;
        }
        match self {
            StepConic::Hyperbola { frame, major, .. } => Some(frame.origin() + frame.x() * *major),
            StepConic::Parabola { frame, .. } => Some(frame.origin()),
            StepConic::Circle { .. } | StepConic::Ellipse { .. } => None,
        }
    }
}

/// The exact intersection curve of a plane and a cone, before it is oriented
/// to an edge. `e1 x e2 = normal` in every variant.
enum RawConic {
    Circle {
        center: Vec3,
        normal: Vec3,
        radius: f64,
    },
    Ellipse {
        center: Vec3,
        normal: Vec3,
        e1: Vec3,
        e2: Vec3,
        a1: f64,
        a2: f64,
    },
    Hyperbola {
        center: Vec3,
        normal: Vec3,
        /// The transverse axis (the branch lies on `+e1` or `-e1`).
        e1: Vec3,
        /// The conjugate axis, with `e1 x e2 = normal`.
        e2: Vec3,
        a: f64,
        b: f64,
    },
    Parabola {
        vertex: Vec3,
        normal: Vec3,
        e1: Vec3,
        e2: Vec3,
        /// The opening direction is `beta * e1`.
        beta: f64,
        focal: f64,
    },
}

impl RawConic {
    /// Distance from a point to this conic. Only used to confirm that the
    /// spline's points really follow the intersection.
    fn distance(&self, point: Vec3) -> f64 {
        match self {
            RawConic::Circle {
                center,
                normal,
                radius,
            } => {
                let offset = point - *center;
                let out_of_plane = offset.dot(*normal).abs();
                let radial = offset - *normal * offset.dot(*normal);
                ((radial.norm() - radius).powi(2) + out_of_plane * out_of_plane).sqrt()
            }
            RawConic::Ellipse {
                center,
                normal,
                e1,
                e2,
                a1,
                a2,
            } => {
                let offset = point - *center;
                let out_of_plane = offset.dot(*normal).abs();
                let angle = (offset.dot(*e2) / a2).atan2(offset.dot(*e1) / a1);
                let (sin, cos) = angle.sin_cos();
                let target = *center + *e1 * (a1 * cos) + *e2 * (a2 * sin);
                (point.distance(target).powi(2) + out_of_plane * out_of_plane).sqrt()
            }
            RawConic::Hyperbola {
                center,
                normal,
                e1,
                e2,
                a,
                b,
            } => {
                let offset = point - *center;
                let out_of_plane = offset.dot(*normal).abs();
                let side = if offset.dot(*e1) >= 0.0 { 1.0 } else { -1.0 };
                let across = offset.dot(*e2) / b;
                let u = across.asinh();
                let target = *center + *e1 * (side * a * u.cosh()) + *e2 * (b * u.sinh());
                (point.distance(target).powi(2) + out_of_plane * out_of_plane).sqrt()
            }
            RawConic::Parabola {
                vertex,
                normal,
                e1,
                e2,
                beta,
                focal,
            } => {
                let offset = point - *vertex;
                let out_of_plane = offset.dot(*normal).abs();
                let u = offset.dot(*e2);
                let target = *vertex + *e1 * (*beta * u * u / (4.0 * focal)) + *e2 * u;
                (point.distance(target).powi(2) + out_of_plane * out_of_plane).sqrt()
            }
        }
    }
}

/// The exact conic where `plane` cuts `cone`, or `None` when the two meet only
/// at the apex, along lines, or not in a conic this writer can name.
fn plane_cone(plane: &Plane, cone: &Cone) -> Option<RawConic> {
    let n = plane.frame().z();
    let plane_point = plane.frame().origin();
    let (r0, alpha) = cone.shape();
    let t = alpha.tan();
    if !t.is_finite() || t == 0.0 {
        return None;
    }
    let frame = cone.frame();
    let apex = frame.origin() - frame.z() * (r0 / t);
    let reach = 1.0 + apex.norm() + plane_point.norm();
    let floor = 1e-12 * reach;

    let m = n.dot(frame.z());
    let in_plane = frame.z() - n * m;
    let k = in_plane.norm();
    let delta = n.dot(plane_point - apex);
    if delta.abs() <= floor {
        // The plane goes through the apex: a point or a pair of lines.
        return None;
    }
    if k <= 1e-12 {
        // A plane across the axis cuts a circle.
        let radius = (t * delta).abs();
        if radius <= floor {
            return None;
        }
        return Some(RawConic::Circle {
            center: apex + n * delta,
            normal: n,
            radius,
        });
    }
    let e1 = in_plane * (1.0 / k);
    let e2 = n.cross(e1);
    let foot = apex + n * delta;
    let aq = m * m - t * t * k * k;
    let scale = (m * m + t * t * k * k).max(f64::MIN_POSITIVE);
    let linear = -2.0 * (1.0 + t * t) * delta * m * k;
    let constant = delta * delta * (k * k - t * t * m * m);

    if aq.abs() <= 1e-12 * scale {
        // Parallel to a generator: a parabola `xi - xi_v = -eta^2 / L`.
        if linear.abs() <= floor {
            return None;
        }
        let vertex = foot + e1 * (-constant / linear);
        let focal = 0.25 * linear.abs();
        if focal <= floor {
            return None;
        }
        return Some(RawConic::Parabola {
            vertex,
            normal: n,
            e1,
            e2,
            beta: -linear.signum(),
            focal,
        });
    }
    let center = foot + e1 * (-linear / (2.0 * aq));
    let d = linear * linear / (4.0 * aq) - constant;
    if aq > 0.0 {
        if d <= 0.0 {
            return None;
        }
        let a1 = (d / aq).sqrt();
        let a2 = d.sqrt();
        if !a1.is_finite() || !a2.is_finite() || a1 <= floor || a2 <= floor {
            return None;
        }
        if (a1 - a2).abs() <= 1e-12 * a1.max(a2) {
            return Some(RawConic::Circle {
                center,
                normal: n,
                radius: 0.5 * (a1 + a2),
            });
        }
        return Some(RawConic::Ellipse {
            center,
            normal: n,
            e1,
            e2,
            a1,
            a2,
        });
    }
    // `aq < 0`: a hyperbola. `d < 0` opens along `e1`, `d > 0` along `e2`.
    if d < 0.0 {
        let a = (d / aq).sqrt();
        let b = (-d).sqrt();
        if !a.is_finite() || !b.is_finite() || a <= floor || b <= floor {
            return None;
        }
        return Some(RawConic::Hyperbola {
            center,
            normal: n,
            e1,
            e2,
            a,
            b,
        });
    }
    if d > 0.0 {
        let a = d.sqrt();
        let b = (d / (-aq)).sqrt();
        if !a.is_finite() || !b.is_finite() || a <= floor || b <= floor {
            return None;
        }
        return Some(RawConic::Hyperbola {
            center,
            normal: n,
            e1: e2,
            e2: -e1,
            a,
            b,
        });
    }
    None
}

/// Angle of `point` on an ellipse `center + major cos u X + minor sin u Y`.
fn ellipse_angle(frame: &Frame, center: Vec3, major: f64, minor: f64, point: Vec3) -> f64 {
    let offset = point - center;
    (offset.dot(frame.y()) / minor).atan2(offset.dot(frame.x()) / major)
}

/// The signed angle from `from` to `to` in `(-pi, pi]`.
fn signed_delta(from: f64, to: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let mut delta = (to - from) % tau;
    if delta > std::f64::consts::PI {
        delta -= tau;
    }
    if delta <= -std::f64::consts::PI {
        delta += tau;
    }
    delta
}

/// The positive angle from `from` to `to` in `[0, 2 pi)`.
fn forward_delta(from: f64, to: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let mut delta = (to - from) % tau;
    if delta < 0.0 {
        delta += tau;
    }
    delta
}

/// Whether the angles of a closed loop turn once in the positive direction.
fn closed_turn(angles: &[f64]) -> bool {
    let tau = std::f64::consts::TAU;
    let mut total = 0.0;
    for pair in angles.windows(2) {
        let delta = signed_delta(pair[0], pair[1]);
        if delta < -1e-6 {
            return false;
        }
        total += delta;
    }
    (total - tau).abs() <= 0.01 * tau
}

/// Whether the angles of an open arc advance monotonically along the positive
/// direction from the first sample to the last.
fn open_forward(angles: &[f64]) -> bool {
    let tau = std::f64::consts::TAU;
    let start = angles[0];
    let end = forward_delta(start, angles[angles.len() - 1]);
    if !(end > 1e-12 && end < tau - 1e-9) {
        return false;
    }
    let thin = 1e-7 * tau;
    let mut previous = 0.0_f64;
    for &angle in &angles[1..] {
        let delta = forward_delta(start, angle);
        if delta < previous - thin || delta > end + thin {
            return false;
        }
        previous = delta;
    }
    true
}

/// Whether `values` increase from first to last by a non-trivial amount.
fn increases(values: &[f64]) -> bool {
    let first = values[0];
    let last = values[values.len() - 1];
    let reach = 1.0 + first.abs().max(last.abs());
    if !first.is_finite() || !last.is_finite() || last <= first + 1e-12 * reach {
        return false;
    }
    for pair in values.windows(2) {
        if pair[1] < pair[0] - 1e-9 * reach {
            return false;
        }
        if !pair[1].is_finite() {
            return false;
        }
    }
    true
}

impl RawConic {
    /// Check that `spline` follows this conic and give a STEP conic whose
    /// parameter runs from the spline's first point to its last. `closed` says
    /// whether the edge starts and ends at the same vertex.
    fn oriented(
        &self,
        spline: &BSplineCurve,
        first: f64,
        last: f64,
        closed: bool,
    ) -> Option<StepConic> {
        const SAMPLES: usize = 64;
        let mut samples = Vec::with_capacity(SAMPLES + 1);
        let mut reach = 1.0_f64;
        for step in 0..=SAMPLES {
            let t = first + (last - first) * step as f64 / SAMPLES as f64;
            let point = spline.point(t).ok()?;
            samples.push(point);
        }
        let origin = samples[0];
        for &point in &samples[1..] {
            reach = reach.max(origin.distance(point));
        }
        let p_start = samples[0];
        let p_end = samples[SAMPLES];
        let p_mid = samples[SAMPLES / 2];
        let tolerance = 1e-7 * (1.0 + reach);
        for &point in &samples {
            if self.distance(point) > tolerance {
                return None;
            }
        }
        if closed && p_start.distance(p_end) > 10.0 * tolerance {
            return None;
        }

        match self {
            RawConic::Circle {
                center,
                normal,
                radius,
            } => {
                let radial = p_start - *center;
                if radial.norm() <= 0.5 * *radius {
                    return None;
                }
                let frames = |axis: Vec3| Frame::with_x(*center, axis, radial).ok();
                for axis in [*normal, -*normal] {
                    let frame = frames(axis)?;
                    let angles: Vec<f64> = samples
                        .iter()
                        .map(|&point| ellipse_angle(&frame, *center, *radius, *radius, point))
                        .collect();
                    let fits = if closed {
                        closed_turn(&angles)
                    } else {
                        open_forward(&angles)
                    };
                    if fits {
                        return Some(StepConic::Circle {
                            frame,
                            radius: *radius,
                        });
                    }
                }
                None
            }
            RawConic::Ellipse {
                center,
                normal,
                e1,
                e2,
                a1,
                a2,
            } => {
                let (major, minor, x_axis, z_axis) = if a1 >= a2 {
                    (*a1, *a2, *e1, *normal)
                } else {
                    (*a2, *a1, *e2, -*normal)
                };
                for axis in [z_axis, -z_axis] {
                    let frame = Frame::with_x(*center, axis, x_axis).ok()?;
                    let angles: Vec<f64> = samples
                        .iter()
                        .map(|&point| ellipse_angle(&frame, *center, major, minor, point))
                        .collect();
                    let fits = if closed {
                        closed_turn(&angles)
                    } else {
                        open_forward(&angles)
                    };
                    if fits {
                        return Some(StepConic::Ellipse {
                            frame,
                            major,
                            minor,
                        });
                    }
                }
                None
            }
            RawConic::Hyperbola {
                center,
                normal,
                e1,
                e2,
                a,
                b,
            } => {
                if closed {
                    return None;
                }
                let side_value = (p_mid - *center).dot(*e1);
                if side_value == 0.0 {
                    return None;
                }
                let side = side_value.signum();
                for &point in &samples {
                    if (point - *center).dot(*e1) * side < *a - tolerance {
                        return None;
                    }
                }
                let x_axis = *e1 * side;
                for tau in [1.0_f64, -1.0] {
                    let y_axis = *e2 * tau;
                    let parameters: Vec<f64> = samples
                        .iter()
                        .map(|&point| ((point - *center).dot(y_axis) / b).asinh())
                        .collect();
                    if !increases(&parameters) {
                        continue;
                    }
                    let z_axis = *normal * (side * tau);
                    let frame = Frame::with_x(*center, z_axis, x_axis).ok()?;
                    if frame.y().dot(y_axis) <= 0.5 {
                        continue;
                    }
                    return Some(StepConic::Hyperbola {
                        frame,
                        major: *a,
                        minor: *b,
                    });
                }
                None
            }
            RawConic::Parabola {
                vertex,
                normal,
                e1,
                e2,
                beta,
                focal,
            } => {
                if closed {
                    return None;
                }
                let x_axis = *e1 * *beta;
                for tau in [1.0_f64, -1.0] {
                    let y_axis = *e2 * tau;
                    let parameters: Vec<f64> = samples
                        .iter()
                        .map(|&point| (point - *vertex).dot(y_axis))
                        .collect();
                    if !increases(&parameters) {
                        continue;
                    }
                    let z_axis = *normal * (*beta * tau);
                    let frame = Frame::with_x(*vertex, z_axis, x_axis).ok()?;
                    if frame.y().dot(y_axis) <= 0.5 {
                        continue;
                    }
                    return Some(StepConic::Parabola {
                        frame,
                        focal: *focal,
                    });
                }
                None
            }
        }
    }
}

/// Recover the exact conic for a B-spline edge on a plane and a cone, if the
/// spline follows their intersection.
pub(crate) fn exact_plane_cone(
    plane: &Plane,
    cone: &Cone,
    spline: &BSplineCurve,
    first: f64,
    last: f64,
    closed: bool,
) -> Option<StepConic> {
    plane_cone(plane, cone)?.oriented(spline, first, last, closed)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use kern_math::Vec3;

    fn cone_along_y() -> Cone {
        let frame = Frame::with_x(Vec3::new(26.5, -1.0, 6.0), Vec3::Y, Vec3::Z).unwrap();
        let alpha = (3.5_f64 / 32.0).atan();
        Cone::new(frame, 2.0, alpha).unwrap()
    }

    #[test]
    fn a_plane_across_a_cone_cuts_a_circle() {
        let cone = cone_along_y();
        let plane = Plane::new(Frame::with_x(Vec3::ZERO, Vec3::Y, Vec3::X).unwrap());
        // Plane y = 0, one unit before the cone's origin at y = -1.
        let Some(RawConic::Circle { radius, .. }) = plane_cone(&plane, &cone) else {
            panic!("expected a circle");
        };
        assert!((radius - 2.109375).abs() < 1e-12, "radius {radius}");
    }

    #[test]
    fn an_axial_plane_cuts_a_hyperbola_with_the_closed_form_axes() {
        // Plane x = 30 through the cone above. Apex at y = -1 - 2/t and
        // x = 26.5; the plane is 3.5 from the apex along x, so with a cone
        // slope t = 3.5/32 the transverse semi-axis is 3.5 / t = 32 and the
        // conjugate semi-axis is the half-chord of the plane at the axis,
        // 3.5 * ... = 3.5.
        let cone = cone_along_y();
        let plane = Plane::new(Frame::with_x(Vec3::new(30.0, 0.0, 0.0), Vec3::X, Vec3::Y).unwrap());
        let Some(RawConic::Hyperbola { a, b, center, .. }) = plane_cone(&plane, &cone) else {
            panic!("expected a hyperbola");
        };
        assert!((a - 32.0).abs() < 1e-9, "a {a}");
        assert!((b - 3.5).abs() < 1e-9, "b {b}");
        assert!((center.x - 30.0).abs() < 1e-12, "center {center:?}");
    }

    #[test]
    fn a_plane_parallel_to_a_generator_cuts_a_parabola() {
        // Cone along Z with apex at the origin and t = 1: x^2 + y^2 = z^2.
        let cone = Cone::new(Frame::IDENTITY, 0.0, std::f64::consts::FRAC_PI_4).unwrap();
        // Plane x + z = 2 has normal (1,0,1)/sqrt2, so m = 1/sqrt2 = sin(45),
        // the parabolic position: Aq = m^2 - t^2 k^2 = 1/2 - 1/2 = 0.
        let normal = Vec3::new(1.0, 0.0, 1.0).normalized().unwrap();
        let plane = Plane::new(Frame::with_x(normal * 2.0, normal, Vec3::X).unwrap());
        let Some(RawConic::Parabola {
            beta,
            focal,
            vertex,
            ..
        }) = plane_cone(&plane, &cone)
        else {
            panic!("expected a parabola");
        };
        // delta = n . plane_point = 2/sqrt2 * sqrt2? n unit (1/sqrt2,0,1/sqrt2)
        // dotted with 2 n = 2. L = -2 * 2 * delta * m * k = -4 * 2 * 1/2 = -4,
        // so focal = 1 and beta = +1.
        assert!((focal - 1.0).abs() < 1e-9, "focal {focal}");
        assert!((beta - 1.0).abs() < 1e-12, "beta {beta}");
        assert!(vertex.is_finite());
        let _ = Vec3::ZERO;
    }

    #[test]
    fn an_oblique_plane_cuts_an_ellipse_whose_axes_are_the_closed_forms() {
        // Cone x^2 + y^2 - t^2 z^2 = 0 with t = 0.5, plane n . p = 2 where
        // n . Z = 0.6 and k = 0.8. From the derivation:
        // Aq = 0.36 - 0.25*0.64 = 0.2, L = -2*1.25*2*0.6*0.8 = -2.4,
        // C = 4*(0.64 - 0.25*0.36) = 2.2,
        // D = L^2/(4 Aq) - C = 5.0, semi-axes sqrt(D/Aq) = 5 and sqrt(D) = sqrt(5).
        let cone = Cone::new(Frame::IDENTITY, 0.0, 0.5_f64.atan()).unwrap();
        let n = Vec3::new(0.8, 0.0, 0.6);
        let plane = Plane::new(Frame::with_x(n * 2.0, n, Vec3::X).unwrap());
        let Some(RawConic::Ellipse { a1, a2, .. }) = plane_cone(&plane, &cone) else {
            panic!("expected an ellipse");
        };
        assert!((a1 - 5.0).abs() < 1e-9, "a1 {a1}");
        assert!((a2 - 5.0_f64.sqrt()).abs() < 1e-9, "a2 {a2}");
    }

    fn spline_through(points: &[Vec3]) -> BSplineCurve {
        BSplineCurve::interpolate(points, 3).unwrap()
    }

    fn plane_x_30() -> Plane {
        Plane::new(Frame::with_x(Vec3::new(30.0, 0.0, 0.0), Vec3::X, Vec3::Y).unwrap())
    }

    #[test]
    fn a_hyperbola_spline_is_recovered_with_its_orientation() {
        let cone = cone_along_y();
        let plane = plane_x_30();
        let Some(RawConic::Hyperbola {
            center,
            e1,
            e2,
            a,
            b,
            ..
        }) = plane_cone(&plane, &cone)
        else {
            panic!("expected a hyperbola");
        };
        let samples: Vec<Vec3> = (-128..=128)
            .map(|step| {
                let parameter = step as f64 * 0.5 / 128.0;
                center + e1 * (a * parameter.cosh()) + e2 * (b * parameter.sinh())
            })
            .collect();
        for reversed in [false, true] {
            let mut points = samples.clone();
            if reversed {
                points.reverse();
            }
            let spline = spline_through(&points);
            let Some(StepConic::Hyperbola {
                frame,
                major,
                minor,
            }) = exact_plane_cone(&plane, &cone, &spline, 0.0, 1.0, false)
            else {
                panic!("the hyperbola spline was not recovered (reversed {reversed})");
            };
            assert!((major - 32.0).abs() < 1e-9, "major {major}");
            assert!((minor - 3.5).abs() < 1e-9, "minor {minor}");
            assert!(frame.origin().distance(center) < 1e-8);
            // The kernel parameter runs from the first sample to the last.
            assert!(frame.x().dot(e1) > 0.99);
            let expected_y = if reversed { -e2 } else { e2 };
            assert!(frame.y().dot(expected_y) > 0.99, "y axis {:?}", frame.y());
        }
    }

    #[test]
    fn a_circle_arc_spline_is_recovered_running_from_first_to_last() {
        let cone = cone_along_y();
        let plane = Plane::new(Frame::with_x(Vec3::ZERO, Vec3::Y, Vec3::X).unwrap());
        let Some(RawConic::Circle { center, radius, .. }) = plane_cone(&plane, &cone) else {
            panic!("expected a circle");
        };
        let radial = Vec3::X;
        let points: Vec<Vec3> = (0..=48)
            .map(|step| {
                let angle = 0.3 + 1.7 * step as f64 / 48.0;
                center + (radial * angle.cos() + Vec3::Z * angle.sin()) * radius
            })
            .collect();
        let spline = spline_through(&points);
        let Some(StepConic::Circle { frame, radius: got }) =
            exact_plane_cone(&plane, &cone, &spline, 0.0, 1.0, false)
        else {
            panic!("the circle arc was not recovered");
        };
        assert!((got - radius).abs() < 1e-12, "radius {got}");
        assert!(frame.origin().distance(center) < 1e-10);
        let offset = points[48] - center;
        let start_angle = (points[0] - center)
            .dot(frame.y())
            .atan2((points[0] - center).dot(frame.x()));
        let end_angle = offset.dot(frame.y()).atan2(offset.dot(frame.x()));
        assert!(
            (forward_delta(start_angle, end_angle) - 1.7).abs() < 1e-3,
            "arc angle {}",
            forward_delta(start_angle, end_angle)
        );
    }

    #[test]
    fn a_closed_circle_spline_is_recovered_as_a_whole_circle() {
        let cone = cone_along_y();
        let plane = Plane::new(Frame::with_x(Vec3::ZERO, Vec3::Y, Vec3::X).unwrap());
        let Some(RawConic::Circle { center, radius, .. }) = plane_cone(&plane, &cone) else {
            panic!("expected a circle");
        };
        let mut points: Vec<Vec3> = (0..=96)
            .map(|step| {
                let angle = std::f64::consts::TAU * step as f64 / 96.0;
                center + (Vec3::X * angle.cos() + Vec3::Z * angle.sin()) * radius
            })
            .collect();
        points[96] = points[0];
        let spline = spline_through(&points);
        let Some(StepConic::Circle { frame, radius: got }) =
            exact_plane_cone(&plane, &cone, &spline, 0.0, 1.0, true)
        else {
            panic!("the closed circle spline was not recovered");
        };
        assert!((got - radius).abs() < 1e-12, "radius {got}");
        assert!(frame.origin().distance(center) < 1e-10);
    }

    #[test]
    fn an_ellipse_spline_is_recovered_with_its_major_axis_first() {
        let cone = Cone::new(Frame::IDENTITY, 0.0, 0.5_f64.atan()).unwrap();
        let n = Vec3::new(0.8, 0.0, 0.6);
        let plane = Plane::new(Frame::with_x(n * 2.0, n, Vec3::X).unwrap());
        let Some(RawConic::Ellipse {
            center,
            e1,
            e2,
            a1,
            a2,
            ..
        }) = plane_cone(&plane, &cone)
        else {
            panic!("expected an ellipse");
        };
        let points: Vec<Vec3> = (0..=48)
            .map(|step| {
                let angle = -0.4 + 1.5 * step as f64 / 48.0;
                center + e1 * (a1 * angle.cos()) + e2 * (a2 * angle.sin())
            })
            .collect();
        let spline = spline_through(&points);
        let Some(StepConic::Ellipse {
            frame,
            major,
            minor,
        }) = exact_plane_cone(&plane, &cone, &spline, 0.0, 1.0, false)
        else {
            panic!("the ellipse spline was not recovered");
        };
        assert!((major - 5.0).abs() < 1e-8, "major {major}");
        assert!((minor - 5.0_f64.sqrt()).abs() < 1e-8, "minor {minor}");
        assert!(frame.origin().distance(center) < 1e-8);
        let start_angle = ellipse_angle(&frame, center, major, minor, points[0]);
        let end_angle = ellipse_angle(&frame, center, major, minor, points[48]);
        assert!(
            (forward_delta(start_angle, end_angle) - 1.5).abs() < 1e-3,
            "arc angle {}",
            forward_delta(start_angle, end_angle)
        );
    }

    #[test]
    fn a_parabola_spline_is_recovered_with_its_opening_axis() {
        let cone = Cone::new(Frame::IDENTITY, 0.0, std::f64::consts::FRAC_PI_4).unwrap();
        let normal = Vec3::new(1.0, 0.0, 1.0).normalized().unwrap();
        let plane = Plane::new(Frame::with_x(normal * 2.0, normal, Vec3::X).unwrap());
        let Some(RawConic::Parabola {
            vertex,
            e1,
            e2,
            beta,
            focal,
            ..
        }) = plane_cone(&plane, &cone)
        else {
            panic!("expected a parabola");
        };
        let points: Vec<Vec3> = (0..=48)
            .map(|step| {
                let across = -2.0 + 4.0 * step as f64 / 48.0;
                vertex + e1 * (beta * across * across / (4.0 * focal)) + e2 * across
            })
            .collect();
        let spline = spline_through(&points);
        let Some(StepConic::Parabola { frame, focal: got }) =
            exact_plane_cone(&plane, &cone, &spline, 0.0, 1.0, false)
        else {
            panic!("the parabola spline was not recovered");
        };
        assert!((got - focal).abs() < 1e-8, "focal {got}");
        assert!(frame.origin().distance(vertex) < 1e-8);
        assert!(frame.x().dot(e1 * beta) > 0.99);
        assert!(frame.y().dot(e2) > 0.99);
    }

    #[test]
    fn a_spline_that_does_not_follow_the_intersection_stays_a_spline() {
        let cone = cone_along_y();
        let plane = plane_x_30();
        let points: Vec<Vec3> = (0..=32)
            .map(|step| {
                let u = step as f64 / 32.0;
                Vec3::new(30.0, -10.0 + 30.0 * u, 6.0 + 2.0 * (u * 5.0).sin())
            })
            .collect();
        let spline = spline_through(&points);
        assert!(exact_plane_cone(&plane, &cone, &spline, 0.0, 1.0, false).is_none());
    }

    #[test]
    fn only_an_open_conic_that_crosses_its_vertex_is_split() {
        let frame = Frame::with_x(Vec3::new(1.0, 2.0, 3.0), Vec3::Z, Vec3::X).unwrap();
        let hyperbola = StepConic::Hyperbola {
            frame,
            major: 5.0,
            minor: 2.0,
        };
        let at =
            |t: f64| frame.origin() + frame.x() * (5.0 * t.cosh()) + frame.y() * (2.0 * t.sinh());
        let (low, high) = hyperbola.open_range(at(-1.0), at(1.0)).unwrap();
        assert!((low + 1.0).abs() < 1e-12 && (high - 1.0).abs() < 1e-12);
        let vertex = hyperbola.split_point(low, high).unwrap();
        assert!(vertex.distance(frame.origin() + frame.x() * 5.0) < 1e-12);
        assert!(hyperbola.split_point(0.2, 1.0).is_none());
        assert!(hyperbola.split_point(0.0, 1.0).is_none());
        assert!(hyperbola.split_point(1.0, 0.0).is_none());

        let parabola = StepConic::Parabola { frame, focal: 2.0 };
        let along = |u: f64| frame.origin() + frame.x() * (u * u / 8.0) + frame.y() * u;
        let (low, high) = parabola.open_range(along(-1.0), along(1.0)).unwrap();
        assert!((low + 1.0).abs() < 1e-12 && (high - 1.0).abs() < 1e-12);
        let vertex = parabola.split_point(low, high).unwrap();
        assert!(vertex.distance(frame.origin()) < 1e-12);
        assert!(parabola.split_point(0.0, 1.0).is_none());

        let circle = StepConic::Circle { frame, radius: 1.0 };
        assert!(circle.open_range(at(-1.0), at(1.0)).is_none());
        assert!(circle.split_point(-1.0, 1.0).is_none());
    }
}
