//! Exact 2D drawing curves and the 3D curves they are projected from.
//!
//! A planar outline or section is made of exact lines, circular arcs and
//! ellipses whenever the B-rep edge is a line or a conic. A B-spline edge or a
//! general torus silhouette is sampled into a polyline. Area and length are
//! integrated from the curve parameters, never from chords of conics.

use std::f64::consts::{FRAC_PI_2, TAU};

use kern_math::{Circle, Ellipse, Vec3};
use kern_topo::{Edge, EdgeCurve};

/// One 2D curve in millimetres, with a direction (start to end).
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// A straight segment.
    Line {
        /// Start point.
        a: [f64; 2],
        /// End point.
        b: [f64; 2],
    },
    /// A circular arc; `sweep` is signed radians, positive counter-clockwise.
    Arc {
        /// Centre.
        center: [f64; 2],
        /// Radius.
        radius: f64,
        /// Start angle in radians.
        start: f64,
        /// Signed sweep in radians.
        sweep: f64,
    },
    /// An elliptical arc. `rx >= ry > 0`, `rotation` turns the major axis from
    /// +X towards +Y, and `start`/`sweep` are the standard ellipse parameter.
    Ellipse {
        /// Centre.
        center: [f64; 2],
        /// Semi-major radius.
        rx: f64,
        /// Semi-minor radius.
        ry: f64,
        /// Rotation of the major axis in radians.
        rotation: f64,
        /// Start parameter in radians.
        start: f64,
        /// Signed sweep in radians.
        sweep: f64,
    },
    /// An open polyline (two or more points). Used for sampled B-splines,
    /// hyperbolas, parabolas and general torus silhouettes.
    Polyline {
        /// Points in order.
        points: Vec<[f64; 2]>,
    },
}

/// The 2D orthonormal axes and origin of a drawing plane (or projection).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Basis2 {
    /// Origin in 3D.
    pub origin: Vec3,
    /// Horizontal axis in 3D.
    pub u: Vec3,
    /// Vertical axis in 3D.
    pub v: Vec3,
}

impl Basis2 {
    /// The world XY projection, with origin at zero.
    pub const WORLD_XY: Basis2 = Basis2 {
        origin: Vec3::ZERO,
        u: Vec3::X,
        v: Vec3::Y,
    };

    /// Project a 3D point orthographically onto the plane axes.
    pub fn project(&self, point: Vec3) -> [f64; 2] {
        let offset = point - self.origin;
        [offset.dot(self.u), offset.dot(self.v)]
    }

    /// Project a 3D direction onto the plane axes.
    pub fn project_direction(&self, direction: Vec3) -> [f64; 2] {
        [direction.dot(self.u), direction.dot(self.v)]
    }
}

/// One 3D curve segment, with its own natural parameter range.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve3 {
    /// A straight segment.
    Line {
        /// Start.
        a: Vec3,
        /// End.
        b: Vec3,
    },
    /// A circular arc: `center + radius (cos t x + sin t y)` for `t` from `t0`
    /// to `t1`.
    Circle {
        /// Centre.
        center: Vec3,
        /// First unit axis of the circle.
        x: Vec3,
        /// Second unit axis of the circle.
        y: Vec3,
        /// Radius.
        radius: f64,
        /// Start parameter.
        t0: f64,
        /// End parameter.
        t1: f64,
    },
    /// An elliptical arc: `center + a cos t x + b sin t y`.
    Ellipse {
        /// Centre.
        center: Vec3,
        /// Unit axis of the major radius.
        x: Vec3,
        /// Unit axis of the minor radius.
        y: Vec3,
        /// First radius.
        a: f64,
        /// Second radius.
        b: f64,
        /// Start parameter.
        t0: f64,
        /// End parameter.
        t1: f64,
    },
    /// A sampled 3D curve, parameterised by chord length fraction.
    Sampled {
        /// Points along the curve.
        points: Vec<Vec3>,
    },
}

/// A 2D curve placed on one of the two drawing layers.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawingCurve {
    /// The geometry.
    pub curve: Curve,
    /// True for a hidden curve (only written when hidden lines are asked for).
    pub hidden: bool,
}

impl Curve {
    /// The start point.
    pub fn start(&self) -> [f64; 2] {
        match self {
            Self::Line { a, .. } => *a,
            Self::Arc {
                center,
                radius,
                start,
                ..
            } => [
                center[0] + radius * start.cos(),
                center[1] + radius * start.sin(),
            ],
            Self::Ellipse {
                center,
                rx,
                ry,
                rotation,
                start,
                ..
            } => ellipse_point(*center, *rx, *ry, *rotation, *start),
            Self::Polyline { points } => points.first().copied().unwrap_or([0.0; 2]),
        }
    }

    /// The end point.
    pub fn end(&self) -> [f64; 2] {
        match self {
            Self::Line { b, .. } => *b,
            Self::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let angle = start + sweep;
                [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                ]
            }
            Self::Ellipse {
                center,
                rx,
                ry,
                rotation,
                start,
                sweep,
            } => ellipse_point(*center, *rx, *ry, *rotation, start + sweep),
            Self::Polyline { points } => points.last().copied().unwrap_or([0.0; 2]),
        }
    }

    /// The same geometry walked the other way.
    pub fn reversed(&self) -> Self {
        match self {
            Self::Line { a, b } => Self::Line { a: *b, b: *a },
            Self::Arc {
                center,
                radius,
                start,
                sweep,
            } => Self::Arc {
                center: *center,
                radius: *radius,
                start: start + sweep,
                sweep: -sweep,
            },
            Self::Ellipse {
                center,
                rx,
                ry,
                rotation,
                start,
                sweep,
            } => Self::Ellipse {
                center: *center,
                rx: *rx,
                ry: *ry,
                rotation: *rotation,
                start: start + sweep,
                sweep: -sweep,
            },
            Self::Polyline { points } => Self::Polyline {
                points: points.iter().rev().copied().collect(),
            },
        }
    }

    /// The exact arc length in millimetres.
    pub fn length(&self) -> f64 {
        match self {
            Self::Line { a, b } => ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt(),
            Self::Arc { radius, sweep, .. } => radius.abs() * sweep.abs(),
            Self::Ellipse {
                rx,
                ry,
                start,
                sweep,
                ..
            } => ellipse_arc_length(*rx, *ry, *start, *sweep),
            Self::Polyline { points } => points
                .windows(2)
                .map(|pair| {
                    ((pair[1][0] - pair[0][0]).powi(2) + (pair[1][1] - pair[0][1]).powi(2)).sqrt()
                })
                .sum(),
        }
    }

    /// The contribution to `1/2 integral (x dy - y dx)` of a closed loop.
    ///
    /// For the closed curve this is the area enclosed with a sign; for an open
    /// segment it is the area of the triangle swept from the origin, which
    /// telescopes when the segments join into a loop.
    pub fn green_area(&self) -> f64 {
        match self {
            Self::Line { a, b } => 0.5 * (a[0] * b[1] - a[1] * b[0]),
            Self::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let first = [
                    center[0] + radius * start.cos(),
                    center[1] + radius * start.sin(),
                ];
                let last = [
                    center[0] + radius * (start + sweep).cos(),
                    center[1] + radius * (start + sweep).sin(),
                ];
                0.5 * (center[0] * (last[1] - first[1]) - center[1] * (last[0] - first[0])
                    + radius * radius * sweep)
            }
            Self::Ellipse {
                center,
                rx,
                ry,
                rotation,
                start,
                sweep,
            } => {
                let first = ellipse_point(*center, *rx, *ry, *rotation, *start);
                let last = ellipse_point(*center, *rx, *ry, *rotation, start + sweep);
                0.5 * (center[0] * (last[1] - first[1]) - center[1] * (last[0] - first[0])
                    + rx * ry * sweep)
            }
            Self::Polyline { points } => points
                .windows(2)
                .map(|pair| 0.5 * (pair[0][0] * pair[1][1] - pair[0][1] * pair[1][0]))
                .sum(),
        }
    }

    /// A point at parameter fraction `f in [0, 1]` (by arc length for a
    /// polyline, by parameter for a conic).
    pub fn point_at(&self, f: f64) -> [f64; 2] {
        match self {
            Self::Line { a, b } => [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f],
            Self::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let angle = start + sweep * f;
                [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                ]
            }
            Self::Ellipse {
                center,
                rx,
                ry,
                rotation,
                start,
                sweep,
            } => ellipse_point(*center, *rx, *ry, *rotation, start + sweep * f),
            Self::Polyline { points } => polyline_at(points, f),
        }
    }
}

/// A point on an ellipse with centre, radii, rotation and parameter `t`.
pub fn ellipse_point(center: [f64; 2], rx: f64, ry: f64, rotation: f64, t: f64) -> [f64; 2] {
    let (sin_r, cos_r) = rotation.sin_cos();
    let (sin_t, cos_t) = t.sin_cos();
    let local_x = rx * cos_t;
    let local_y = ry * sin_t;
    [
        center[0] + local_x * cos_r - local_y * sin_r,
        center[1] + local_x * sin_r + local_y * cos_r,
    ]
}

/// A point on a polyline at an arc-length fraction `f`.
fn polyline_at(points: &[[f64; 2]], f: f64) -> [f64; 2] {
    let Some(first) = points.first() else {
        return [0.0; 2];
    };
    if points.len() == 1 {
        return *first;
    }
    let total: f64 = points
        .windows(2)
        .map(|pair| ((pair[1][0] - pair[0][0]).powi(2) + (pair[1][1] - pair[0][1]).powi(2)).sqrt())
        .sum();
    if total.is_nan() || total <= 0.0 {
        return *first;
    }
    let target = f.clamp(0.0, 1.0) * total;
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let length = ((pair[1][0] - pair[0][0]).powi(2) + (pair[1][1] - pair[0][1]).powi(2)).sqrt();
        if length > 0.0 && walked + length >= target {
            let local = ((target - walked) / length).clamp(0.0, 1.0);
            return [
                pair[0][0] + (pair[1][0] - pair[0][0]) * local,
                pair[0][1] + (pair[1][1] - pair[0][1]) * local,
            ];
        }
        walked += length;
    }
    *points.last().unwrap_or(first)
}

/// Eight-point Gauss-Legendre nodes and weights on `[-1, 1]`.
const GAUSS8: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
];

/// The exact arc length of an ellipse between parameter `start` and
/// `start + sweep`.
pub fn ellipse_arc_length(rx: f64, ry: f64, start: f64, sweep: f64) -> f64 {
    if sweep == 0.0 {
        return 0.0;
    }
    // Eight-point Gauss-Legendre on spans of at most pi/8 reaches full f64
    // precision for every aspect ratio of the ellipse.
    let pieces = ((sweep.abs() * (4.0 / FRAC_PI_2)).ceil().max(1.0)) as usize;
    let low = start.min(start + sweep);
    let span = sweep.abs() / pieces as f64;
    let mut length = 0.0;
    let mut piece_low = low;
    for _ in 0..pieces {
        let half = 0.5 * span;
        let middle = piece_low + half;
        for &(node, weight) in &GAUSS8 {
            let t = middle + half * node;
            let (sin_t, cos_t) = t.sin_cos();
            let speed = (rx * rx * sin_t * sin_t + ry * ry * cos_t * cos_t).sqrt();
            length += weight * half * speed;
        }
        piece_low += span;
    }
    length
}

/// Project a 3D curve onto the plane axes. Returns `None` when it collapses
/// to a point.
pub fn project_curve(curve: &Curve3, basis: &Basis2) -> Option<Curve> {
    match curve {
        Curve3::Line { a, b } => {
            let pa = basis.project(*a);
            let pb = basis.project(*b);
            if distance(pa, pb) <= 1e-12 {
                None
            } else {
                Some(Curve::Line { a: pa, b: pb })
            }
        }
        Curve3::Circle {
            center,
            x,
            y,
            radius,
            t0,
            t1,
        } => mapped_ellipse(
            basis.project(*center),
            basis.project_direction(*x * *radius),
            basis.project_direction(*y * *radius),
            *t0,
            *t1,
        ),
        Curve3::Ellipse {
            center,
            x,
            y,
            a,
            b,
            t0,
            t1,
        } => mapped_ellipse(
            basis.project(*center),
            basis.project_direction(*x * *a),
            basis.project_direction(*y * *b),
            *t0,
            *t1,
        ),
        Curve3::Sampled { points } => {
            let mut projected: Vec<[f64; 2]> = Vec::with_capacity(points.len());
            for &point in points {
                let p = basis.project(point);
                if projected
                    .last()
                    .is_none_or(|last| distance(*last, p) > 1e-12)
                {
                    projected.push(p);
                }
            }
            if projected.len() < 2 {
                None
            } else {
                Some(Curve::Polyline { points: projected })
            }
        }
    }
}

/// The 2D distance between two points.
pub fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

/// Map the affine image of a circle or ellipse arc to an exact 2D circle arc,
/// ellipse arc, or line segment when the plane is edge-on.
fn mapped_ellipse(
    center: [f64; 2],
    col_u: [f64; 2],
    col_v: [f64; 2],
    t0: f64,
    t1: f64,
) -> Option<Curve> {
    let a = col_u[0] * col_u[0] + col_v[0] * col_v[0];
    let b = col_u[0] * col_u[1] + col_v[0] * col_v[1];
    let d = col_u[1] * col_u[1] + col_v[1] * col_v[1];
    let trace = a + d;
    let diff = ((a - d) * (a - d) + 4.0 * b * b).sqrt();
    let lambda1 = 0.5 * (trace + diff);
    let lambda2 = 0.5 * (trace - diff).max(0.0);
    if !lambda1.is_finite() || lambda1 <= 1e-24 {
        return None;
    }
    let rx = lambda1.sqrt();
    let ry = lambda2.sqrt();
    // The larger eigenvector of the symmetric 2x2 matrix [[a, b], [b, d]].
    let (e1, e2) = if b.abs() <= 1e-15 * trace && (a - d).abs() <= 1e-15 * trace {
        ([1.0, 0.0], [0.0, 1.0])
    } else if (a - d).abs() <= 1e-15 * trace && b.abs() > 0.0 {
        let norm = std::f64::consts::FRAC_1_SQRT_2;
        ([norm, norm], [-norm, norm])
    } else {
        let vx = b;
        let vy = lambda1 - a;
        let norm = (vx * vx + vy * vy).sqrt();
        if norm > 0.0 {
            let e1 = [vx / norm, vy / norm];
            (e1, [-e1[1], e1[0]])
        } else {
            ([1.0, 0.0], [0.0, 1.0])
        }
    };
    let rotation = e1[1].atan2(e1[0]);
    // A plane that sees a circle edge-on maps it to a line segment. The
    // extremes of `s(t) = (col_u . e1) cos t + (col_v . e1) sin t` are found
    // exactly, including any interior turning point of the arc.
    if ry <= 1e-9 * rx {
        let alpha = col_u[0] * e1[0] + col_u[1] * e1[1];
        let beta = col_v[0] * e1[0] + col_v[1] * e1[1];
        let low_t = t0.min(t1);
        let high_t = t0.max(t1);
        let mut candidates = vec![t0, t1];
        if high_t - low_t >= TAU - 1e-12 {
            candidates.push(0.0);
            candidates.push(FRAC_PI_2);
            candidates.push(std::f64::consts::PI);
            candidates.push(3.0 * FRAC_PI_2);
        } else if alpha.hypot(beta) > 0.0 {
            let turn = beta.atan2(alpha);
            for k in -4..=4 {
                let t = turn + k as f64 * std::f64::consts::PI;
                if t > low_t && t < high_t {
                    candidates.push(t);
                }
            }
        }
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        let mut low_point = center;
        let mut high_point = center;
        for t in candidates {
            let (sin_t, cos_t) = t.sin_cos();
            let p = [
                center[0] + col_u[0] * cos_t + col_v[0] * sin_t,
                center[1] + col_u[1] * cos_t + col_v[1] * sin_t,
            ];
            let s = p[0] * e1[0] + p[1] * e1[1];
            if s < low {
                low = s;
                low_point = p;
            }
            if s > high {
                high = s;
                high_point = p;
            }
        }
        if high - low <= 1e-12 {
            return None;
        }
        return Some(Curve::Line {
            a: low_point,
            b: high_point,
        });
    }
    // Q = diag(1/rx, 1/ry) R^T M, with R = [e1 e2].
    let m00 = e1[0] * col_u[0] + e1[1] * col_u[1];
    let m01 = e1[0] * col_v[0] + e1[1] * col_v[1];
    let m10 = e2[0] * col_u[0] + e2[1] * col_u[1];
    let m11 = e2[0] * col_v[0] + e2[1] * col_v[1];
    let q00 = m00 / rx;
    let q01 = m01 / rx;
    let q10 = m10 / ry;
    let q11 = m11 / ry;
    let det_q = q00 * q11 - q01 * q10;
    let delta = q10.atan2(q00);
    let (s0, s1) = if det_q >= 0.0 {
        (t0 + delta, t1 + delta)
    } else {
        (delta - t0, delta - t1)
    };
    let sweep = s1 - s0;
    if sweep.abs() <= 1e-14 {
        return None;
    }
    if (rx - ry).abs() <= 1e-9 * rx {
        let radius = 0.5 * (rx + ry);
        return Some(Curve::Arc {
            center,
            radius,
            start: rotation + s0,
            sweep,
        });
    }
    Some(Curve::Ellipse {
        center,
        rx,
        ry,
        rotation,
        start: s0,
        sweep,
    })
}

impl Curve3 {
    /// The point at fraction `f in [0, 1]`.
    pub fn point(&self, f: f64) -> Vec3 {
        match self {
            Self::Line { a, b } => *a + (*b - *a) * f,
            Self::Circle {
                center,
                x,
                y,
                radius,
                t0,
                t1,
            } => {
                let t = t0 + (t1 - t0) * f;
                let (sin_t, cos_t) = t.sin_cos();
                *center + *x * (radius * cos_t) + *y * (radius * sin_t)
            }
            Self::Ellipse {
                center,
                x,
                y,
                a,
                b,
                t0,
                t1,
            } => {
                let t = t0 + (t1 - t0) * f;
                let (sin_t, cos_t) = t.sin_cos();
                *center + *x * (a * cos_t) + *y * (b * sin_t)
            }
            Self::Sampled { points } => sampled_point(points, f),
        }
    }

    /// The sub-curve between fractions `f0` and `f1`.
    pub fn sub(&self, f0: f64, f1: f64) -> Self {
        match self {
            Self::Line { .. } => Self::Line {
                a: self.point(f0),
                b: self.point(f1),
            },
            Self::Circle {
                center,
                x,
                y,
                radius,
                t0,
                t1,
            } => {
                let span = t1 - t0;
                Self::Circle {
                    center: *center,
                    x: *x,
                    y: *y,
                    radius: *radius,
                    t0: t0 + span * f0,
                    t1: t0 + span * f1,
                }
            }
            Self::Ellipse {
                center,
                x,
                y,
                a,
                b,
                t0,
                t1,
            } => {
                let span = t1 - t0;
                Self::Ellipse {
                    center: *center,
                    x: *x,
                    y: *y,
                    a: *a,
                    b: *b,
                    t0: t0 + span * f0,
                    t1: t0 + span * f1,
                }
            }
            Self::Sampled { points } => sampled_sub(points, f0, f1),
        }
    }

    /// The part of the curve between two points that lie on it, by mapping the
    /// points back to the curve's natural parameter.
    pub fn between(&self, start: Vec3, end: Vec3) -> Self {
        match self {
            Self::Sampled { points } => sampled_between(points, start, end),
            Self::Line { .. } => {
                let f0 = self.fraction_near(start);
                let f1 = self.fraction_near(end);
                self.sub(f0, f1)
            }
            Self::Circle {
                center,
                x,
                y,
                radius: _,
                t0,
                t1,
            } => {
                let angle_start = (start - *center).dot(*y).atan2((start - *center).dot(*x));
                let angle_end = (end - *center).dot(*y).atan2((end - *center).dot(*x));
                let f0 = angle_fraction(*t0, *t1, angle_start);
                let f1 = angle_fraction(*t0, *t1, angle_end);
                self.sub(f0, f1)
            }
            Self::Ellipse {
                center,
                x,
                y,
                a,
                b,
                t0,
                t1,
            } => {
                let offset_start = start - *center;
                let offset_end = end - *center;
                let angle_start = (offset_start.dot(*y) / *b).atan2(offset_start.dot(*x) / *a);
                let angle_end = (offset_end.dot(*y) / *b).atan2(offset_end.dot(*x) / *a);
                let f0 = angle_fraction(*t0, *t1, angle_start);
                let f1 = angle_fraction(*t0, *t1, angle_end);
                self.sub(f0, f1)
            }
        }
    }

    /// The fraction nearest a point of the curve.
    pub fn fraction_near(&self, point: Vec3) -> f64 {
        match self {
            Self::Line { a, b } => {
                let d = *b - *a;
                let length2 = d.dot(d);
                if length2 > 0.0 {
                    ((point - *a).dot(d) / length2).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
            Self::Circle {
                center,
                x,
                y,
                t0,
                t1,
                ..
            } => {
                let offset = point - *center;
                let angle = offset.dot(*y).atan2(offset.dot(*x));
                angle_fraction(*t0, *t1, angle)
            }
            Self::Ellipse {
                center,
                x,
                y,
                a,
                b,
                t0,
                t1,
            } => {
                let offset = point - *center;
                let angle = (offset.dot(*y) / *b).atan2(offset.dot(*x) / *a);
                angle_fraction(*t0, *t1, angle)
            }
            Self::Sampled { points } => {
                let mut best = f64::INFINITY;
                let mut best_fraction = 0.0;
                let mut walked = 0.0;
                let total: f64 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
                for pair in points.windows(2) {
                    let length = pair[0].distance(pair[1]);
                    if length > 0.0 {
                        let local = ((point - pair[0]).dot(pair[1] - pair[0]) / (length * length))
                            .clamp(0.0, 1.0);
                        let nearest = pair[0] + (pair[1] - pair[0]) * local;
                        let d = point.distance(nearest);
                        if d < best {
                            best = d;
                            best_fraction = (walked + local * length) / total.max(1e-300);
                        }
                    }
                    walked += length;
                }
                best_fraction.clamp(0.0, 1.0)
            }
        }
    }
}

/// The fraction of an angular parameter range nearest a given angle.
fn angle_fraction(t0: f64, t1: f64, angle: f64) -> f64 {
    let span = t1 - t0;
    if span.abs() <= 1e-15 {
        return 0.0;
    }
    let low = t0.min(t1);
    let high = t0.max(t1);
    let center = 0.5 * (low + high);
    let k0 = ((center - angle) / TAU).round() as i64;
    let mut best_t = low;
    let mut best_distance = f64::INFINITY;
    for k in (k0 - 1)..=(k0 + 1) {
        let t = angle + k as f64 * TAU;
        let clamped = t.clamp(low, high);
        let distance = (t - clamped).abs();
        if distance < best_distance {
            best_distance = distance;
            best_t = clamped;
        }
    }
    ((best_t - t0) / span).clamp(0.0, 1.0)
}

/// A point on a sampled polyline at an arc-length fraction.
fn sampled_point(points: &[Vec3], f: f64) -> Vec3 {
    let Some(first) = points.first() else {
        return Vec3::ZERO;
    };
    if points.len() == 1 {
        return *first;
    }
    let total: f64 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    if total.is_nan() || total <= 0.0 {
        return *first;
    }
    let target = f.clamp(0.0, 1.0) * total;
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);
        if length > 0.0 && walked + length >= target {
            let local = ((target - walked) / length).clamp(0.0, 1.0);
            return pair[0] + (pair[1] - pair[0]) * local;
        }
        walked += length;
    }
    points.last().copied().unwrap_or(*first)
}

/// The part of a sampled polyline between two arc-length fractions.
fn sampled_sub(points: &[Vec3], f0: f64, f1: f64) -> Curve3 {
    if points.len() < 2 {
        return Curve3::Sampled {
            points: points.to_vec(),
        };
    }
    let total: f64 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    if total.is_nan() || total <= 0.0 {
        return Curve3::Sampled {
            points: points.to_vec(),
        };
    }
    let a = f0.clamp(0.0, 1.0);
    let b = f1.clamp(0.0, 1.0);
    let low = a.min(b) * total;
    let high = a.max(b) * total;
    let mut out = Vec::new();
    out.push(sampled_point(points, a.min(b)));
    let mut walked = 0.0;
    for pair in points.windows(2) {
        walked += pair[0].distance(pair[1]);
        if walked > low + 1e-12 && walked < high - 1e-12 {
            out.push(pair[1]);
        }
    }
    out.push(sampled_point(points, a.max(b)));
    if b < a {
        out.reverse();
    }
    Curve3::Sampled { points: out }
}

/// The part of a sampled polyline between two points on it.
fn sampled_between(points: &[Vec3], start: Vec3, end: Vec3) -> Curve3 {
    if points.len() < 2 {
        return Curve3::Sampled {
            points: points.to_vec(),
        };
    }
    let total: f64 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    if total.is_nan() || total <= 0.0 {
        return Curve3::Sampled {
            points: points.to_vec(),
        };
    }
    let locate = |query: Vec3| -> (f64, f64) {
        let mut best = f64::INFINITY;
        let mut arc = 0.0;
        let mut walked = 0.0;
        for pair in points.windows(2) {
            let length = pair[0].distance(pair[1]);
            if length > 0.0 {
                let local =
                    ((query - pair[0]).dot(pair[1] - pair[0]) / (length * length)).clamp(0.0, 1.0);
                let nearest = pair[0] + (pair[1] - pair[0]) * local;
                let d = query.distance(nearest);
                if d < best {
                    best = d;
                    arc = walked + local * length;
                }
            }
            walked += length;
        }
        (arc / total, best)
    };
    let (fa, _) = locate(start);
    let (fb, _) = locate(end);
    sampled_sub(points, fa, fb)
}

/// Build a `Curve3` from a B-rep edge walked from parameter `t0` to `t1`.
pub fn curve3_from_edge(edge: &Edge, t0: f64, t1: f64) -> Curve3 {
    match &edge.curve {
        EdgeCurve::Line(_) => {
            let a = edge.curve.point(t0).unwrap_or(Vec3::ZERO);
            let b = edge.curve.point(t1).unwrap_or(Vec3::ZERO);
            Curve3::Line { a, b }
        }
        EdgeCurve::Circle(circle) => curve3_from_circle(circle, t0, t1),
        EdgeCurve::Ellipse(ellipse) => curve3_from_ellipse(ellipse, t0, t1),
        EdgeCurve::Hyperbola(_) | EdgeCurve::Parabola(_) | EdgeCurve::BSpline(_) => {
            let points = sample_edge_curve(edge, t0, t1);
            Curve3::Sampled { points }
        }
    }
}

/// Adaptively sample a non-conic edge into a 3D polyline.
fn sample_edge_curve(edge: &Edge, t0: f64, t1: f64) -> Vec<Vec3> {
    let mut points = Vec::new();
    let Ok(first) = edge.curve.point(t0) else {
        return points;
    };
    points.push(first);
    let mut previous = first;
    const STEPS: usize = 16;
    let mut a = t0;
    for k in 1..=STEPS {
        let b = t0 + (t1 - t0) * k as f64 / STEPS as f64;
        let Ok(pb) = edge.curve.point(b) else {
            break;
        };
        let mut local = Vec::new();
        subdivide_edge(edge, a, previous, b, pb, 0, &mut local);
        points.extend(local);
        previous = pb;
        a = b;
    }
    if points.len() < 2 {
        let end = edge.curve.point(t1).unwrap_or(Vec3::ZERO);
        points.push(end);
    }
    points
}

fn subdivide_edge(
    edge: &Edge,
    a: f64,
    pa: Vec3,
    b: f64,
    pb: Vec3,
    depth: u32,
    out: &mut Vec<Vec3>,
) {
    let middle = 0.5 * (a + b);
    let Ok(pm) = edge.curve.point(middle) else {
        out.push(pb);
        return;
    };
    let chord_middle = (pa + pb) * 0.5;
    let deviation = pm.distance(chord_middle);
    let scale = pa.distance(pb).max(1.0);
    if depth >= 8 || deviation <= 2e-5 * scale || (b - a).abs() <= 1e-14 {
        out.push(pb);
        return;
    }
    subdivide_edge(edge, a, pa, middle, pm, depth + 1, out);
    subdivide_edge(edge, middle, pm, b, pb, depth + 1, out);
}

/// A 3D circle from a kern circle and parameter range.
pub fn curve3_from_circle(circle: &Circle, t0: f64, t1: f64) -> Curve3 {
    let frame = circle.frame();
    Curve3::Circle {
        center: frame.origin(),
        x: frame.x(),
        y: frame.y(),
        radius: circle.radius(),
        t0,
        t1,
    }
}

/// A 3D ellipse from a kern ellipse and parameter range.
pub fn curve3_from_ellipse(ellipse: &Ellipse, t0: f64, t1: f64) -> Curve3 {
    let frame = ellipse.frame();
    let (a, b) = ellipse.radii();
    Curve3::Ellipse {
        center: frame.origin(),
        x: frame.x(),
        y: frame.y(),
        a,
        b,
        t0,
        t1,
    }
}

/// Angles kept in `[0, TAU)`.
pub fn wrap_angle(angle: f64) -> f64 {
    let wrapped = angle.rem_euclid(TAU);
    if (wrapped - TAU).abs() <= 1e-14 {
        0.0
    } else {
        wrapped
    }
}

/// The full turn constant, re-exported for callers building circles.
pub const FULL_TURN: f64 = TAU;
