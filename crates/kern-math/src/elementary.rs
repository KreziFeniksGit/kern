//! Elementary curves and surfaces: lines and conics, planes, cylinders,
//! cones, spheres and tori.
//!
//! Ported from OCCT `src/ElCLib/ElCLib.cxx`, `src/ElSLib/ElSLib.cxx`,
//! `src/gp/gp_Circ.hxx` and friends (tag V7_8_1). Changed for Rust on
//! 2026-12-14: a `Frame` instead of `gp_Ax2` / `gp_Ax3`, no gp_Pnt/gp_Vec
//! out-parameters, parameters are checked once, and every evaluation returns
//! a `Result` because a NaN parameter must not turn into a NaN point without
//! a word.
//!
//! The parameterization is exactly OCCT's, because trimmed curves and
//! surfaces carry parameter values:
//! - line: `P(u) = origin + u * direction`, `u` is a distance;
//! - circle: `P(u) = origin + R cos(u) X + R sin(u) Y`;
//! - ellipse: `P(u) = origin + major cos(u) X + minor sin(u) Y`;
//! - hyperbola: `P(u) = origin + major cosh(u) X + minor sinh(u) Y`;
//! - parabola: `P(u) = origin + (u^2 / 4F) X + u Y`;
//! - plane: `(u, v)` are distances along X and Y;
//! - cylinder: `(u, v)` are the angle and the height along Z;
//! - cone: `u` is the angle, `v` the distance along the sloping side, and
//!   the radius at `v` is `radius + v * sin(half_angle)`;
//! - sphere: `u` is the longitude, `v` the latitude from the equator;
//! - torus: `u` goes around the main axis, `v` around the tube.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::INFINITE;
use crate::error::MathError;
use crate::project::{ParametricCurve, Projection, SurfaceProjection, project_point};
use crate::vec::Vec3;

/// A right-handed orthonormal coordinate system, OCCT's `gp_Ax3` /
/// `gp_Ax2`: an origin plus X, Y and Z directions with `Z = X x Y`.
///
/// Directions are normalized on the way in, and X is made perpendicular to
/// Z, which is what `gp_Ax3` does too. Parallel or zero directions are
/// refused instead of being silently replaced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    origin: Vec3,
    x: Vec3,
    y: Vec3,
    z: Vec3,
}

impl Frame {
    /// The world frame: origin `(0, 0, 0)`, X, Y, Z as the axes.
    pub const IDENTITY: Frame = Frame {
        origin: Vec3::ZERO,
        x: Vec3::new(1.0, 0.0, 0.0),
        y: Vec3::new(0.0, 1.0, 0.0),
        z: Vec3::Z,
    };

    /// A frame with the given origin and Z direction; X is chosen the way
    /// `gp_Ax3(P, N)` chooses it: the largest component of Z is dropped, so
    /// the cross product is well conditioned.
    pub fn new(origin: Vec3, z_direction: Vec3) -> Result<Self, MathError> {
        if !origin.is_finite() {
            return Err(MathError::NotFinite);
        }
        let z = unit(z_direction)?;
        let (a, b, c) = (z.x.abs(), z.y.abs(), z.z.abs());
        let raw_x = if b <= a && b <= c {
            if a > c {
                Vec3::new(-z.z, 0.0, z.x)
            } else {
                Vec3::new(z.z, 0.0, -z.x)
            }
        } else if a <= b && a <= c {
            if b > c {
                Vec3::new(0.0, -z.z, z.y)
            } else {
                Vec3::new(0.0, z.z, -z.y)
            }
        } else if a > b {
            Vec3::new(-z.y, z.x, 0.0)
        } else {
            Vec3::new(z.y, -z.x, 0.0)
        };
        let x = unit(raw_x)?;
        Ok(Self::assemble(origin, x, z))
    }

    /// A frame with the given origin, Z direction and a hint for X.
    ///
    /// The X hint is projected onto the plane perpendicular to Z, as in
    /// `gp_Ax3(P, N, Vx)`. A hint parallel to Z leaves no X direction and is
    /// refused.
    pub fn with_x(origin: Vec3, z_direction: Vec3, x_hint: Vec3) -> Result<Self, MathError> {
        if !origin.is_finite() {
            return Err(MathError::NotFinite);
        }
        let z = unit(z_direction)?;
        let projected = x_hint - z * z.dot(x_hint);
        let x = unit(projected)?;
        Ok(Self::assemble(origin, x, z))
    }

    /// Build the rest from a normalized Z and a normalized X perpendicular
    /// to it.
    fn assemble(origin: Vec3, x: Vec3, z: Vec3) -> Self {
        Self {
            origin,
            x,
            y: z.cross(x),
            z,
        }
    }

    /// The origin.
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// The X direction (unit length).
    pub fn x(&self) -> Vec3 {
        self.x
    }

    /// The Y direction (unit length).
    pub fn y(&self) -> Vec3 {
        self.y
    }

    /// The Z (main) direction (unit length).
    pub fn z(&self) -> Vec3 {
        self.z
    }

    /// The point `origin + a X + b Y + c Z`.
    pub fn point(&self, a: f64, b: f64, c: f64) -> Vec3 {
        self.origin + self.x * a + self.y * b + self.z * c
    }
}

/// A normalized direction, or a clear error.
fn unit(direction: Vec3) -> Result<Vec3, MathError> {
    if !direction.is_finite() {
        return Err(MathError::NotFinite);
    }
    direction.normalized().ok_or(MathError::ZeroDirection)
}

/// A curve parameter must be a finite number.
fn parameter(value: f64) -> Result<(), MathError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(MathError::NonFiniteParameter { value })
    }
}

/// A line `P(u) = origin + u * direction`, with `u` measured as a distance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    origin: Vec3,
    direction: Vec3,
}

impl Line {
    /// A line through `origin` along `direction` (which is normalized).
    pub fn new(origin: Vec3, direction: Vec3) -> Result<Self, MathError> {
        if !origin.is_finite() {
            return Err(MathError::NotFinite);
        }
        Ok(Self {
            origin,
            direction: unit(direction)?,
        })
    }

    /// The point the line passes through at parameter zero.
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// The unit direction of the line.
    pub fn direction(&self) -> Vec3 {
        self.direction
    }

    /// Point at parameter `u`.
    pub fn point(&self, u: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        Ok(self.origin + self.direction * u)
    }

    /// Point and first derivative; the derivative is the unit direction.
    pub fn d1(&self, u: f64) -> Result<(Vec3, Vec3), MathError> {
        Ok((self.point(u)?, self.direction))
    }

    /// Point, first and second derivative; a line has no curvature.
    pub fn d2(&self, u: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        Ok((self.point(u)?, self.direction, Vec3::ZERO))
    }
}

/// A circle `P(u) = origin + R cos(u) X + R sin(u) Y`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    frame: Frame,
    radius: f64,
}

impl Circle {
    /// A circle in the XY plane of `frame` with the given radius (>= 0).
    pub fn new(frame: Frame, radius: f64) -> Result<Self, MathError> {
        if !radius.is_finite() {
            return Err(MathError::NotFinite);
        }
        if radius < 0.0 {
            return Err(MathError::NegativeRadius { radius });
        }
        Ok(Self { frame, radius })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// The radius.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// Point at angle `u` radians.
    pub fn point(&self, u: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        let (sin, cos) = u.sin_cos();
        Ok(self.frame.point(self.radius * cos, self.radius * sin, 0.0))
    }

    /// Point and first derivative. `dP/du` has length `R`.
    pub fn d1(&self, u: f64) -> Result<(Vec3, Vec3), MathError> {
        parameter(u)?;
        let (sin, cos) = u.sin_cos();
        let p = self.frame.point(self.radius * cos, self.radius * sin, 0.0);
        let d1 = self.frame.point(-self.radius * sin, self.radius * cos, 0.0) - self.frame.origin();
        Ok((p, d1))
    }

    /// Point, first and second derivative. `d2P/du2 = -(P - center)`.
    pub fn d2(&self, u: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        let (sin, cos) = u.sin_cos();
        let (p, d1) = self.d1(u)?;
        let d2 = self
            .frame
            .point(-self.radius * cos, -self.radius * sin, 0.0)
            - self.frame.origin();
        Ok((p, d1, d2))
    }
}

/// An ellipse `P(u) = origin + major cos(u) X + minor sin(u) Y`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipse {
    frame: Frame,
    major: f64,
    minor: f64,
}

impl Ellipse {
    /// An ellipse in the XY plane of `frame`. OCCT requires
    /// `0 <= minor <= major`; zero radii are allowed and give a flat curve.
    pub fn new(frame: Frame, major: f64, minor: f64) -> Result<Self, MathError> {
        if !major.is_finite() || !minor.is_finite() {
            return Err(MathError::NotFinite);
        }
        if minor < 0.0 || major < minor {
            return Err(MathError::InvalidEllipseRadii { major, minor });
        }
        Ok(Self {
            frame,
            major,
            minor,
        })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Major and minor radius.
    pub fn radii(&self) -> (f64, f64) {
        (self.major, self.minor)
    }

    /// Point at parameter `u` radians.
    pub fn point(&self, u: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        let (sin, cos) = u.sin_cos();
        Ok(self.frame.point(self.major * cos, self.minor * sin, 0.0))
    }

    /// Point and first derivative.
    pub fn d1(&self, u: f64) -> Result<(Vec3, Vec3), MathError> {
        parameter(u)?;
        let (sin, cos) = u.sin_cos();
        let p = self.frame.point(self.major * cos, self.minor * sin, 0.0);
        let d1 = self.frame.point(-self.major * sin, self.minor * cos, 0.0) - self.frame.origin();
        Ok((p, d1))
    }

    /// Point, first and second derivative.
    pub fn d2(&self, u: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        let (sin, cos) = u.sin_cos();
        let (p, d1) = self.d1(u)?;
        let d2 = self.frame.point(-self.major * cos, -self.minor * sin, 0.0) - self.frame.origin();
        Ok((p, d1, d2))
    }
}

/// A hyperbola `P(u) = origin + major cosh(u) X + minor sinh(u) Y`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hyperbola {
    frame: Frame,
    major: f64,
    minor: f64,
}

impl Hyperbola {
    /// A hyperbola in the XY plane of `frame`; both radii must be >= 0, as
    /// in `gp_Hypr`.
    pub fn new(frame: Frame, major: f64, minor: f64) -> Result<Self, MathError> {
        if !major.is_finite() || !minor.is_finite() {
            return Err(MathError::NotFinite);
        }
        if major < 0.0 || minor < 0.0 {
            return Err(MathError::NegativeRadius {
                radius: if major < 0.0 { major } else { minor },
            });
        }
        Ok(Self {
            frame,
            major,
            minor,
        })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Major and minor radius.
    pub fn radii(&self) -> (f64, f64) {
        (self.major, self.minor)
    }

    /// Point at parameter `u`.
    pub fn point(&self, u: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        Ok(self
            .frame
            .point(self.major * u.cosh(), self.minor * u.sinh(), 0.0))
    }

    /// Point and first derivative.
    pub fn d1(&self, u: f64) -> Result<(Vec3, Vec3), MathError> {
        parameter(u)?;
        let (sinh, cosh) = (u.sinh(), u.cosh());
        let p = self.frame.point(self.major * cosh, self.minor * sinh, 0.0);
        let d1 = self.frame.point(self.major * sinh, self.minor * cosh, 0.0) - self.frame.origin();
        Ok((p, d1))
    }

    /// Point, first and second derivative; a hyperbola has `d2P/du2 = P - center`.
    pub fn d2(&self, u: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        let (sinh, cosh) = (u.sinh(), u.cosh());
        let (p, d1) = self.d1(u)?;
        let d2 = self.frame.point(self.major * cosh, self.minor * sinh, 0.0) - self.frame.origin();
        Ok((p, d1, d2))
    }
}

/// A parabola `P(u) = origin + (u^2 / 4F) X + u Y`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parabola {
    frame: Frame,
    focal: f64,
}

impl Parabola {
    /// A parabola in the XY plane of `frame`; `focal` (the focal length, not
    /// the focal distance) must be >= 0, as in `gp_Parab`. Zero gives the
    /// degenerate line along X, which OCCT also allows.
    pub fn new(frame: Frame, focal: f64) -> Result<Self, MathError> {
        if !focal.is_finite() {
            return Err(MathError::NotFinite);
        }
        if focal < 0.0 {
            return Err(MathError::NegativeRadius { radius: focal });
        }
        Ok(Self { frame, focal })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// The focal length.
    pub fn focal(&self) -> f64 {
        self.focal
    }

    /// Point at parameter `u`.
    pub fn point(&self, u: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        if self.focal == 0.0 {
            return Ok(self.frame.origin() + self.frame.x() * u);
        }
        Ok(self.frame.point(u * u / (4.0 * self.focal), u, 0.0))
    }

    /// Point and first derivative.
    pub fn d1(&self, u: f64) -> Result<(Vec3, Vec3), MathError> {
        parameter(u)?;
        if self.focal == 0.0 {
            return Ok((self.frame.origin() + self.frame.x() * u, self.frame.x()));
        }
        let p = self.frame.point(u * u / (4.0 * self.focal), u, 0.0);
        let d1 = self.frame.point(u / (2.0 * self.focal), 1.0, 0.0) - self.frame.origin();
        Ok((p, d1))
    }

    /// Point, first and second derivative.
    pub fn d2(&self, u: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        if self.focal == 0.0 {
            return Ok((
                self.frame.origin() + self.frame.x() * u,
                self.frame.x(),
                Vec3::ZERO,
            ));
        }
        let (p, d1) = self.d1(u)?;
        let d2 = self.frame.x() / (2.0 * self.focal);
        Ok((p, d1, d2))
    }
}

/// One of the elementary curves, so later layers can hold a single curve
/// value without a trait object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// A line.
    Line(Line),
    /// A circle.
    Circle(Circle),
    /// An ellipse.
    Ellipse(Ellipse),
    /// A hyperbola.
    Hyperbola(Hyperbola),
    /// A parabola.
    Parabola(Parabola),
}

impl Curve {
    /// Point at parameter `t`.
    pub fn point(&self, t: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Line(curve) => curve.point(t),
            Self::Circle(curve) => curve.point(t),
            Self::Ellipse(curve) => curve.point(t),
            Self::Hyperbola(curve) => curve.point(t),
            Self::Parabola(curve) => curve.point(t),
        }
    }

    /// Point and first derivative at `t`.
    pub fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        match self {
            Self::Line(curve) => curve.d1(t),
            Self::Circle(curve) => curve.d1(t),
            Self::Ellipse(curve) => curve.d1(t),
            Self::Hyperbola(curve) => curve.d1(t),
            Self::Parabola(curve) => curve.d1(t),
        }
    }

    /// Point, first and second derivative at `t`.
    pub fn d2(&self, t: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        match self {
            Self::Line(curve) => curve.d2(t),
            Self::Circle(curve) => curve.d2(t),
            Self::Ellipse(curve) => curve.d2(t),
            Self::Hyperbola(curve) => curve.d2(t),
            Self::Parabola(curve) => curve.d2(t),
        }
    }

    /// The closest point on the curve to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<Projection, MathError> {
        project_point(self, query)
    }
}

impl Line {
    /// The closest point on the line to `query`; a line is unbounded, so the
    /// closest point is always the perpendicular foot.
    pub fn project_point(&self, query: Vec3) -> Result<Projection, MathError> {
        // The search range is finite and centred on the foot, which the
        // bracket below finds in one step.
        project_point(self, query)
    }
}

impl Circle {
    /// The closest point on the circle to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<Projection, MathError> {
        project_point(self, query)
    }
}

impl Ellipse {
    /// The closest point on the ellipse to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<Projection, MathError> {
        project_point(self, query)
    }
}

impl Hyperbola {
    /// The closest point on the hyperbola to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<Projection, MathError> {
        project_point(self, query)
    }
}

impl Parabola {
    /// The closest point on the parabola to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<Projection, MathError> {
        project_point(self, query)
    }
}

/// How far a conic has to be searched: any point farther from the conic's
/// centre than `radius + best + 1` cannot beat `best`, so doubling the
/// parameter until the curve crosses that circle gives a finite range.
fn growing_range(
    centre: Vec3,
    query: Vec3,
    best: f64,
    point: impl Fn(f64) -> Option<Vec3>,
) -> (f64, f64) {
    let target = centre.distance(query) + best + 1.0;
    let mut bound = 1.0;
    for _ in 0..80 {
        match point(bound) {
            Some(p) if p.is_finite() => {
                if p.distance(centre) > target {
                    return (-bound, bound);
                }
            }
            _ => break,
        }
        bound *= 2.0;
    }
    (-bound, bound)
}

impl ParametricCurve for Line {
    fn domain(&self) -> (f64, f64) {
        (-INFINITE, INFINITE)
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        Line::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        Line::d1(self, t)
    }

    fn projection_range(&self, query: Vec3) -> (f64, f64) {
        let foot = (query - self.origin).dot(self.direction);
        let reach = self.origin.distance(query) + 1.0;
        (foot - reach, foot + reach)
    }
}

impl ParametricCurve for Circle {
    fn domain(&self) -> (f64, f64) {
        (0.0, TAU)
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        Circle::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        Circle::d1(self, t)
    }
}

impl ParametricCurve for Ellipse {
    fn domain(&self) -> (f64, f64) {
        (0.0, TAU)
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        Ellipse::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        Ellipse::d1(self, t)
    }
}

impl ParametricCurve for Hyperbola {
    fn domain(&self) -> (f64, f64) {
        (-INFINITE, INFINITE)
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        Hyperbola::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        Hyperbola::d1(self, t)
    }

    fn breaks(&self) -> Vec<f64> {
        vec![0.0]
    }

    fn projection_range(&self, query: Vec3) -> (f64, f64) {
        let best = Hyperbola::point(self, 0.0).map_or(f64::INFINITY, |point| point.distance(query));
        growing_range(self.frame.origin(), query, best, |t| {
            Hyperbola::point(self, t).ok()
        })
    }
}

impl ParametricCurve for Parabola {
    fn domain(&self) -> (f64, f64) {
        (-INFINITE, INFINITE)
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        Parabola::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        Parabola::d1(self, t)
    }

    fn breaks(&self) -> Vec<f64> {
        vec![0.0]
    }

    fn projection_range(&self, query: Vec3) -> (f64, f64) {
        let best = Parabola::point(self, 0.0).map_or(f64::INFINITY, |point| point.distance(query));
        growing_range(self.frame.origin(), query, best, |t| {
            Parabola::point(self, t).ok()
        })
    }
}

impl ParametricCurve for Curve {
    fn domain(&self) -> (f64, f64) {
        match self {
            Self::Line(curve) => curve.domain(),
            Self::Circle(curve) => curve.domain(),
            Self::Ellipse(curve) => curve.domain(),
            Self::Hyperbola(curve) => curve.domain(),
            Self::Parabola(curve) => curve.domain(),
        }
    }

    fn point(&self, t: f64) -> Result<Vec3, MathError> {
        Curve::point(self, t)
    }

    fn d1(&self, t: f64) -> Result<(Vec3, Vec3), MathError> {
        Curve::d1(self, t)
    }

    fn breaks(&self) -> Vec<f64> {
        match self {
            Self::Line(curve) => curve.breaks(),
            Self::Circle(curve) => curve.breaks(),
            Self::Ellipse(curve) => curve.breaks(),
            Self::Hyperbola(curve) => curve.breaks(),
            Self::Parabola(curve) => curve.breaks(),
        }
    }

    fn projection_range(&self, query: Vec3) -> (f64, f64) {
        match self {
            Self::Line(curve) => curve.projection_range(query),
            Self::Circle(curve) => curve.projection_range(query),
            Self::Ellipse(curve) => curve.projection_range(query),
            Self::Hyperbola(curve) => curve.projection_range(query),
            Self::Parabola(curve) => curve.projection_range(query),
        }
    }
}

/// A plane `P(u, v) = origin + u X + v Y`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    frame: Frame,
}

impl Plane {
    /// A plane through the origin of `frame`, spanned by X and Y.
    pub fn new(frame: Frame) -> Self {
        Self { frame }
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        Ok(self.frame.point(u, v, 0.0))
    }

    /// Point and first derivatives. The unit normal is `frame.z()`.
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        Ok((self.point(u, v)?, self.frame.x(), self.frame.y()))
    }

    /// Point, first and second derivatives; a plane is flat.
    pub fn d2(&self, u: f64, v: f64) -> Result<SurfaceD2, MathError> {
        let (point, du, dv) = self.d1(u, v)?;
        Ok(SurfaceD2 {
            point,
            du,
            dv,
            duu: Vec3::ZERO,
            duv: Vec3::ZERO,
            dvv: Vec3::ZERO,
        })
    }

    /// The unit normal, the same at every parameter.
    pub fn normal(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        Ok(self.frame.z())
    }
}

/// A cylinder `P(u, v) = origin + R cos(u) X + R sin(u) Y + v Z`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cylinder {
    frame: Frame,
    radius: f64,
}

impl Cylinder {
    /// A cylinder around the Z axis of `frame`; the radius must be >= 0.
    pub fn new(frame: Frame, radius: f64) -> Result<Self, MathError> {
        if !radius.is_finite() {
            return Err(MathError::NotFinite);
        }
        if radius < 0.0 {
            return Err(MathError::NegativeRadius { radius });
        }
        Ok(Self { frame, radius })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// The radius.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        Ok(self.frame.point(self.radius * cos, self.radius * sin, v))
    }

    /// Point, `dP/du` (length `R`) and `dP/dv` (the axis direction).
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        let p = self.frame.point(self.radius * cos, self.radius * sin, v);
        let du = self.frame.point(-self.radius * sin, self.radius * cos, 0.0) - self.frame.origin();
        Ok((p, du, self.frame.z()))
    }

    /// Point and first and second derivatives.
    pub fn d2(&self, u: f64, v: f64) -> Result<SurfaceD2, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        let (point, du, dv) = self.d1(u, v)?;
        let duu = self
            .frame
            .point(-self.radius * cos, -self.radius * sin, 0.0)
            - self.frame.origin();
        Ok(SurfaceD2 {
            point,
            du,
            dv,
            duu,
            duv: Vec3::ZERO,
            dvv: Vec3::ZERO,
        })
    }

    /// The outward unit normal at `(u, v)`: the radial direction, which the
    /// cross product of the derivatives only reproduces when `radius > 0`.
    pub fn normal(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        Ok(self.frame.x() * cos + self.frame.y() * sin)
    }
}

/// A cone around the Z axis of its frame. At height `v` along the sloping
/// side the radius is `radius + v sin(half_angle)` and the height is
/// `v cos(half_angle)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cone {
    frame: Frame,
    radius: f64,
    half_angle: f64,
}

impl Cone {
    /// A cone around the Z axis of `frame`. OCCT requires radius >= 0 and a
    /// half-angle strictly between `-pi/2` and `pi/2`, but not zero; a
    /// negative angle flips the cone, as in `gp_Cone`.
    pub fn new(frame: Frame, radius: f64, half_angle: f64) -> Result<Self, MathError> {
        if !radius.is_finite() || !half_angle.is_finite() {
            return Err(MathError::NotFinite);
        }
        if radius < 0.0 {
            return Err(MathError::NegativeRadius { radius });
        }
        if half_angle == 0.0 || half_angle.abs() >= FRAC_PI_2 {
            return Err(MathError::InvalidConeAngle { angle: half_angle });
        }
        Ok(Self {
            frame,
            radius,
            half_angle,
        })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Reference radius and half-angle.
    pub fn shape(&self) -> (f64, f64) {
        (self.radius, self.half_angle)
    }

    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        let (sin_angle, cos_angle) = self.half_angle.sin_cos();
        let radius = self.radius + v * sin_angle;
        Ok(self.frame.point(radius * cos, radius * sin, v * cos_angle))
    }

    /// Point, `dP/du` and `dP/dv`.
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        let (sin_angle, cos_angle) = self.half_angle.sin_cos();
        let radius = self.radius + v * sin_angle;
        let point = self.frame.point(radius * cos, radius * sin, v * cos_angle);
        let du = self.frame.point(-radius * sin, radius * cos, 0.0) - self.frame.origin();
        let dv = self.frame.x() * (sin_angle * cos)
            + self.frame.y() * (sin_angle * sin)
            + self.frame.z() * cos_angle;
        Ok((point, du, dv))
    }

    /// Point and first and second derivatives.
    pub fn d2(&self, u: f64, v: f64) -> Result<SurfaceD2, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        let sin_angle = self.half_angle.sin();
        let radius = self.radius + v * sin_angle;
        let (point, du, dv) = self.d1(u, v)?;
        let duu = self.frame.point(-radius * cos, -radius * sin, 0.0) - self.frame.origin();
        let duv = self.frame.x() * (-sin_angle * sin) + self.frame.y() * (sin_angle * cos);
        Ok(SurfaceD2 {
            point,
            du,
            dv,
            duu,
            duv,
            dvv: Vec3::ZERO,
        })
    }

    /// The unit normal of the sheet at `(u, v)`, in the direction of
    /// `dP/du x dP/dv`.
    ///
    /// At the apex that cross product vanishes: this returns the limit along
    /// the generator `u`, which is not a unique tangent plane. A caller that
    /// needs a tangent plane has to refuse the apex itself.
    pub fn normal(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin, cos) = u.sin_cos();
        let (sin_angle, cos_angle) = self.half_angle.sin_cos();
        Ok(
            self.frame.x() * (cos_angle * cos) + self.frame.y() * (cos_angle * sin)
                - self.frame.z() * sin_angle,
        )
    }
}

/// A sphere `P(u, v) = origin + R cos(v) (cos(u) X + sin(u) Y) + R sin(v) Z`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sphere {
    frame: Frame,
    radius: f64,
}

impl Sphere {
    /// A sphere around the Z axis of `frame`; the radius must be >= 0.
    pub fn new(frame: Frame, radius: f64) -> Result<Self, MathError> {
        if !radius.is_finite() {
            return Err(MathError::NotFinite);
        }
        if radius < 0.0 {
            return Err(MathError::NegativeRadius { radius });
        }
        Ok(Self { frame, radius })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// The radius.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        let radius_v = self.radius * cos_v;
        Ok(self
            .frame
            .point(radius_v * cos_u, radius_v * sin_u, self.radius * sin_v))
    }

    /// Point, `dP/du` and `dP/dv`.
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        let radius_v = self.radius * cos_v;
        let height = self.radius * sin_v;
        let point = self.frame.point(radius_v * cos_u, radius_v * sin_u, height);
        let du = self.frame.point(-radius_v * sin_u, radius_v * cos_u, 0.0) - self.frame.origin();
        let dv = self.frame.x() * (-height * cos_u)
            + self.frame.y() * (-height * sin_u)
            + self.frame.z() * radius_v;
        Ok((point, du, dv))
    }

    /// Point and first and second derivatives.
    pub fn d2(&self, u: f64, v: f64) -> Result<SurfaceD2, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        let radius_v = self.radius * cos_v;
        let height = self.radius * sin_v;
        let (point, du, dv) = self.d1(u, v)?;
        let duu = self.frame.point(-radius_v * cos_u, -radius_v * sin_u, 0.0) - self.frame.origin();
        let dvv = self
            .frame
            .point(-radius_v * cos_u, -radius_v * sin_u, -height)
            - self.frame.origin();
        let duv = self.frame.x() * (height * sin_u) + self.frame.y() * (-height * cos_u);
        Ok(SurfaceD2 {
            point,
            du,
            dv,
            duu,
            duv,
            dvv,
        })
    }

    /// The outward unit normal at `(u, v)`: the radius direction. It stays
    /// exact at the poles, where `dP/du` vanishes and the cross product of the
    /// derivatives is zero.
    pub fn normal(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        Ok(self.frame.x() * (cos_v * cos_u)
            + self.frame.y() * (cos_v * sin_u)
            + self.frame.z() * sin_v)
    }
}

/// A torus around the Z axis of its frame: a tube of radius `minor` whose
/// centre circle has radius `major`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Torus {
    frame: Frame,
    major: f64,
    minor: f64,
}

impl Torus {
    /// A torus around the Z axis of `frame`; both radii must be >= 0, as in
    /// `gp_Torus`.
    pub fn new(frame: Frame, major: f64, minor: f64) -> Result<Self, MathError> {
        if !major.is_finite() || !minor.is_finite() {
            return Err(MathError::NotFinite);
        }
        if major < 0.0 || minor < 0.0 {
            return Err(MathError::NegativeRadius {
                radius: if major < 0.0 { major } else { minor },
            });
        }
        Ok(Self {
            frame,
            major,
            minor,
        })
    }

    /// The placement.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Major and minor radius.
    pub fn radii(&self) -> (f64, f64) {
        (self.major, self.minor)
    }

    /// OCCT snaps tiny components to zero near the poles (OCC620), so that
    /// later topology code does not see a cloud of 1e-16 noise.
    fn snap(&self, value: f64) -> f64 {
        let epsilon = 10.0 * (self.minor + self.major) * f64::EPSILON;
        if value.abs() <= epsilon { 0.0 } else { value }
    }

    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        let ring = self.major + self.minor * cos_v;
        let height = self.minor * sin_v;
        let a1 = self.snap(ring * cos_u);
        let a2 = self.snap(ring * sin_u);
        let a3 = self.snap(height);
        Ok(self.frame.point(a1, a2, a3))
    }

    /// Point, `dP/du` and `dP/dv`.
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        let tube_radial = self.minor * cos_v;
        let tube_axial = self.minor * sin_v;
        let ring = self.major + tube_radial;
        let a1 = self.snap(ring * cos_u);
        let a2 = self.snap(ring * sin_u);
        let a3 = self.snap(tube_axial * cos_u);
        let a4 = self.snap(tube_axial * sin_u);
        let p = self.frame.point(a1, a2, tube_axial);
        let du = self.frame.point(-a2, a1, 0.0) - self.frame.origin();
        let dv = self.frame.point(-a3, -a4, tube_radial) - self.frame.origin();
        Ok((p, du, dv))
    }

    /// The point of [`Torus::d1`], without its derivatives.
    fn d1_point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        let tube_radial = self.minor * cos_v;
        let tube_axial = self.minor * sin_v;
        let ring = self.major + tube_radial;
        let a1 = self.snap(ring * cos_u);
        let a2 = self.snap(ring * sin_u);
        Ok(self.frame.point(a1, a2, tube_axial))
    }

    /// Point and first and second derivatives.
    pub fn d2(&self, u: f64, v: f64) -> Result<SurfaceD2, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        let tube_radial = self.minor * cos_v;
        let tube_axial = self.minor * sin_v;
        let ring = self.major + tube_radial;
        let a1 = self.snap(ring * cos_u);
        let a2 = self.snap(ring * sin_u);
        let a3 = self.snap(tube_axial * cos_u);
        let a4 = self.snap(tube_axial * sin_u);
        let a5 = self.snap(tube_radial * cos_u);
        let a6 = self.snap(tube_radial * sin_u);
        let (point, du, dv) = self.d1(u, v)?;
        let duu = self.frame.point(-a1, -a2, 0.0) - self.frame.origin();
        let dvv = self.frame.point(-a5, -a6, -tube_axial) - self.frame.origin();
        let duv = self.frame.point(a4, -a3, 0.0) - self.frame.origin();
        Ok(SurfaceD2 {
            point,
            du,
            dv,
            duu,
            duv,
            dvv,
        })
    }

    /// The outward unit normal at `(u, v)`: the direction from the centre of
    /// the tube to the point.
    pub fn normal(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        parameter(u)?;
        parameter(v)?;
        let (sin_u, cos_u) = u.sin_cos();
        let (sin_v, cos_v) = v.sin_cos();
        Ok(self.frame.x() * (cos_v * cos_u)
            + self.frame.y() * (cos_v * sin_u)
            + self.frame.z() * sin_v)
    }
}

/// Point and first and second derivatives of an elementary surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceD2 {
    /// `S(u, v)`.
    pub point: Vec3,
    /// `dS/du`.
    pub du: Vec3,
    /// `dS/dv`.
    pub dv: Vec3,
    /// `d2S/du2`.
    pub duu: Vec3,
    /// `d2S/dudv`.
    pub duv: Vec3,
    /// `d2S/dv2`.
    pub dvv: Vec3,
}

/// One of the elementary surfaces, the exact geometry a B-rep face can
/// carry without becoming a spline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Surface {
    /// A plane.
    Plane(Plane),
    /// A cylinder.
    Cylinder(Cylinder),
    /// A cone.
    Cone(Cone),
    /// A sphere.
    Sphere(Sphere),
    /// A torus.
    Torus(Torus),
}

impl Surface {
    /// Point at `(u, v)`.
    pub fn point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Plane(surface) => surface.point(u, v),
            Self::Cylinder(surface) => surface.point(u, v),
            Self::Cone(surface) => surface.point(u, v),
            Self::Sphere(surface) => surface.point(u, v),
            Self::Torus(surface) => surface.point(u, v),
        }
    }

    /// Point, `dS/du` and `dS/dv` at `(u, v)`.
    pub fn d1(&self, u: f64, v: f64) -> Result<(Vec3, Vec3, Vec3), MathError> {
        match self {
            Self::Plane(surface) => surface.d1(u, v),
            Self::Cylinder(surface) => surface.d1(u, v),
            Self::Cone(surface) => surface.d1(u, v),
            Self::Sphere(surface) => surface.d1(u, v),
            Self::Torus(surface) => surface.d1(u, v),
        }
    }

    /// The point of `d1(u, v)` without building its derivatives, digit for
    /// digit the same point `d1` returns (a torus snaps its two radial
    /// components in `point` but not in `d1`, so this follows `d1`).
    pub(crate) fn d1_point(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Plane(surface) => surface.point(u, v),
            Self::Cylinder(surface) => surface.point(u, v),
            Self::Cone(surface) => surface.point(u, v),
            Self::Sphere(surface) => surface.point(u, v),
            Self::Torus(surface) => surface.d1_point(u, v),
        }
    }

    /// Point and first and second derivatives at `(u, v)`.
    pub fn d2(&self, u: f64, v: f64) -> Result<SurfaceD2, MathError> {
        match self {
            Self::Plane(surface) => surface.d2(u, v),
            Self::Cylinder(surface) => surface.d2(u, v),
            Self::Cone(surface) => surface.d2(u, v),
            Self::Sphere(surface) => surface.d2(u, v),
            Self::Torus(surface) => surface.d2(u, v),
        }
    }

    /// The unit normal at `(u, v)`, from the surface's own formula.
    ///
    /// The cross product of `dP/du` and `dP/dv` is zero wherever the
    /// parameterization degenerates (a sphere's poles, a cone's apex, a plane
    /// is fine); the normal itself is still defined there for a sphere, so
    /// each surface carries it directly instead of dividing a zero vector.
    pub fn normal(&self, u: f64, v: f64) -> Result<Vec3, MathError> {
        match self {
            Self::Plane(surface) => surface.normal(u, v),
            Self::Cylinder(surface) => surface.normal(u, v),
            Self::Cone(surface) => surface.normal(u, v),
            Self::Sphere(surface) => surface.normal(u, v),
            Self::Torus(surface) => surface.normal(u, v),
        }
    }

    /// The closest point on the surface to `query`.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        match self {
            Self::Plane(surface) => surface.project_point(query),
            Self::Cylinder(surface) => surface.project_point(query),
            Self::Cone(surface) => surface.project_point(query),
            Self::Sphere(surface) => surface.project_point(query),
            Self::Torus(surface) => surface.project_point(query),
        }
    }
}

// The five projections below are closed forms of the first-order condition;
// they match what `Extrema_ExtPS` converges to, but without a search. Their
// unit tests check them against a dense sampling, so the formulas are never
// trusted just because they look right.

impl Plane {
    /// The closest point on the plane to `query`: the perpendicular foot.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        if !query.is_finite() {
            return Err(MathError::NotFinite);
        }
        let offset = query - self.frame.origin();
        let u = offset.dot(self.frame.x());
        let v = offset.dot(self.frame.y());
        Ok(SurfaceProjection {
            u,
            v,
            point: self.frame.point(u, v, 0.0),
            distance: offset.dot(self.frame.z()).abs(),
        })
    }
}

impl Cylinder {
    /// The closest point on the cylinder to `query`. The height is free, so
    /// the foot keeps the query's height and sits at the same angle.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        if !query.is_finite() {
            return Err(MathError::NotFinite);
        }
        let offset = query - self.frame.origin();
        let height = offset.dot(self.frame.z());
        let radial = offset - self.frame.z() * height;
        let radius = radial.norm();
        let u = radial.dot(self.frame.y()).atan2(radial.dot(self.frame.x()));
        let (sin, cos) = u.sin_cos();
        let point = self
            .frame
            .point(self.radius * cos, self.radius * sin, height);
        Ok(SurfaceProjection {
            u,
            v: height,
            point,
            distance: (radius - self.radius).abs(),
        })
    }
}

impl Cone {
    /// The closest point on the (double) cone to `query`.
    ///
    /// A closest point `P` on the sheet through the apex has `Q - P` along the
    /// surface normal `cos(a) (cos u X + sin u Y) - sin(a) Z`. Writing the query
    /// in the frame's cylindrical coordinates `(r, u, z)` turns that into a
    /// linear equation for the slope parameter `v`, and the distance is the
    /// length of the normal offset. The second sheet is the reflection of the
    /// first about the plane through the apex, so the same formula on the
    /// reflected query gives its foot; the nearer of the two is the answer.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        if !query.is_finite() {
            return Err(MathError::NotFinite);
        }
        let offset = query - self.frame.origin();
        let x = offset.dot(self.frame.x());
        let y = offset.dot(self.frame.y());
        let z = offset.dot(self.frame.z());
        let radius = x.hypot(y);
        let (sin_angle, cos_angle) = self.half_angle.sin_cos();
        let u = y.atan2(x);
        // Slope parameter of the foot on the sheet through the apex, and the
        // signed distance along the unit normal.
        let v = (radius - self.radius) * sin_angle + z * cos_angle;
        let distance = ((radius - self.radius) * cos_angle - z * sin_angle).abs();
        // The other sheet is the reflection about the plane through the apex,
        // so the foot there is the reflected foot of the reflected query. The
        // reflection maps `point(u, v)` to `point(u + pi, -2 radius / sin - v)`.
        let reflected = -2.0 * self.radius * cos_angle / sin_angle - z;
        let reflected_v = (radius - self.radius) * sin_angle + reflected * cos_angle;
        let reflected_distance = ((radius - self.radius) * cos_angle - reflected * sin_angle).abs();
        if reflected_distance < distance {
            let v = -2.0 * self.radius / sin_angle - reflected_v;
            return Ok(SurfaceProjection {
                u: u + PI,
                v,
                point: self.point(u + PI, v)?,
                distance: reflected_distance,
            });
        }
        Ok(SurfaceProjection {
            u,
            v,
            point: self.point(u, v)?,
            distance,
        })
    }
}

impl Sphere {
    /// The closest point on the sphere to `query`: along the radius through
    /// the query. The centre itself has no preferred direction, so angle zero
    /// is chosen there and every point is at the same distance.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        if !query.is_finite() {
            return Err(MathError::NotFinite);
        }
        let offset = query - self.frame.origin();
        let length = offset.norm();
        let (u, v) = if length <= f64::MIN_POSITIVE {
            (0.0, 0.0)
        } else {
            let x = offset.dot(self.frame.x());
            let y = offset.dot(self.frame.y());
            let z = offset.dot(self.frame.z());
            ((y.atan2(x)), (z / length).clamp(-1.0, 1.0).asin())
        };
        Ok(SurfaceProjection {
            u,
            v,
            point: self.point(u, v)?,
            distance: (length - self.radius).abs(),
        })
    }
}

impl Torus {
    /// The closest point on the torus to `query`.
    ///
    /// The torus is a tube of radius `minor` around the circle of radius
    /// `major` in the frame's XY plane. The nearest point on that circle is
    /// found first (the same angle as the query), then the foot is the tube
    /// point on the segment from the circle to the query. The distance is
    /// `| |Q - circle point| - minor |`.
    pub fn project_point(&self, query: Vec3) -> Result<SurfaceProjection, MathError> {
        if !query.is_finite() {
            return Err(MathError::NotFinite);
        }
        let offset = query - self.frame.origin();
        let x = offset.dot(self.frame.x());
        let y = offset.dot(self.frame.y());
        let z = offset.dot(self.frame.z());
        let ring_radius = x.hypot(y);
        let u = y.atan2(x);
        let radial = ring_radius - self.major;
        let tube_distance = radial.hypot(z);
        let v = if tube_distance <= f64::MIN_POSITIVE {
            0.0
        } else {
            z.atan2(radial)
        };
        Ok(SurfaceProjection {
            u,
            v,
            point: self.point(u, v)?,
            distance: (tube_distance - self.minor).abs(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn close(a: Vec3, b: Vec3, tolerance: f64) -> bool {
        a.distance(b) <= tolerance * (1.0 + b.norm())
    }

    fn slanted_frame() -> Frame {
        Frame::with_x(
            Vec3::new(1.0, -2.0, 0.5),
            Vec3::new(0.3, 0.4, 0.866),
            Vec3::new(1.0, 0.0, 0.0),
        )
        .unwrap()
    }

    #[test]
    fn a_frame_is_right_handed_and_orthonormal() {
        for frame in [
            Frame::new(Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.0, 2.0)).unwrap(),
            Frame::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)).unwrap(),
            slanted_frame(),
        ] {
            assert!((frame.x().norm() - 1.0).abs() < 1e-15);
            assert!((frame.y().norm() - 1.0).abs() < 1e-15);
            assert!((frame.z().norm() - 1.0).abs() < 1e-15);
            assert!(frame.x().dot(frame.y()).abs() < 1e-15);
            assert!(frame.y().dot(frame.z()).abs() < 1e-15);
            assert!(frame.z().dot(frame.x()).abs() < 1e-15);
            assert!(close(frame.z().cross(frame.x()), frame.y(), 1e-15));
        }
        assert_eq!(Frame::IDENTITY.origin(), Vec3::ZERO);
        assert_eq!(Frame::IDENTITY.z(), Vec3::Z);
    }

    #[test]
    fn a_frame_refuses_what_has_no_direction() {
        assert_eq!(
            Frame::new(Vec3::ZERO, Vec3::ZERO),
            Err(MathError::ZeroDirection)
        );
        assert_eq!(
            Frame::with_x(Vec3::ZERO, Vec3::Z, Vec3::Z),
            Err(MathError::ZeroDirection)
        );
        assert_eq!(
            Frame::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::Z),
            Err(MathError::NotFinite)
        );
    }

    #[test]
    fn the_line_parameter_is_a_distance() {
        let line = Line::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.0, 5.0)).unwrap();
        let (point, d1, d2) = line.d2(4.0).unwrap();
        assert!(close(point, Vec3::new(1.0, 2.0, 7.0), 1e-15));
        assert!(close(d1, Vec3::Z, 1e-15));
        assert_eq!(d2, Vec3::ZERO);
    }

    #[test]
    fn a_circle_keeps_its_radius_and_turns_by_90_degrees() {
        let circle = Circle::new(Frame::IDENTITY, 2.0).unwrap();
        let point = circle.point(PI / 2.0).unwrap();
        assert!(close(point, Vec3::new(0.0, 2.0, 0.0), 1e-15));
        let (start, d1, d2) = circle.d2(0.0).unwrap();
        assert!(close(start, Vec3::new(2.0, 0.0, 0.0), 1e-15));
        assert!(close(d1, Vec3::new(0.0, 2.0, 0.0), 1e-15));
        assert!(close(d2, Vec3::new(-2.0, 0.0, 0.0), 1e-15));
        for step in 0..12 {
            let angle = step as f64;
            let point = circle.point(angle).unwrap();
            assert!((point.norm() - 2.0).abs() < 1e-15);
        }
    }

    #[test]
    fn an_ellipse_has_two_different_semi_axes() {
        let ellipse = Ellipse::new(Frame::IDENTITY, 3.0, 2.0).unwrap();
        assert!(close(
            ellipse.point(PI / 2.0).unwrap(),
            Vec3::new(0.0, 2.0, 0.0),
            1e-15
        ));
        let (_, d1, d2) = ellipse.d2(0.0).unwrap();
        assert!(close(d1, Vec3::new(0.0, 2.0, 0.0), 1e-15));
        assert!(close(d2, Vec3::new(-3.0, 0.0, 0.0), 1e-15));
    }

    #[test]
    fn a_hyperbola_starts_at_its_vertex() {
        let hyperbola = Hyperbola::new(Frame::IDENTITY, 3.0, 2.0).unwrap();
        let (point, d1, d2) = hyperbola.d2(0.0).unwrap();
        assert!(close(point, Vec3::new(3.0, 0.0, 0.0), 1e-15));
        assert!(close(d1, Vec3::new(0.0, 2.0, 0.0), 1e-15));
        assert!(close(d2, Vec3::new(3.0, 0.0, 0.0), 1e-15));
        // x^2 / a^2 - y^2 / b^2 = 1 everywhere.
        let point = hyperbola.point(0.7).unwrap();
        let value = point.x * point.x / 9.0 - point.y * point.y / 4.0;
        assert!((value - 1.0).abs() < 1e-14);
    }

    #[test]
    fn a_parabola_follows_its_focal_length() {
        let parabola = Parabola::new(Frame::IDENTITY, 0.5).unwrap();
        let (point, d1, d2) = parabola.d2(1.0).unwrap();
        assert!(close(point, Vec3::new(0.5, 1.0, 0.0), 1e-15));
        assert!(close(d1, Vec3::new(1.0, 1.0, 0.0), 1e-15));
        assert!(close(d2, Vec3::new(1.0, 0.0, 0.0), 1e-15));
        let point = parabola.point(-1.0).unwrap();
        assert!(close(point, Vec3::new(0.5, -1.0, 0.0), 1e-15));
        // A zero focal length degenerates to the line along X, as in OCCT.
        let flat = Parabola::new(Frame::IDENTITY, 0.0).unwrap();
        let (point, d1, d2) = flat.d2(2.5).unwrap();
        assert!(close(point, Vec3::new(2.5, 0.0, 0.0), 1e-15));
        assert!(close(d1, Vec3::new(1.0, 0.0, 0.0), 1e-15));
        assert_eq!(d2, Vec3::ZERO);
    }

    #[test]
    fn elementary_curves_refuse_bad_sizes() {
        assert_eq!(
            Circle::new(Frame::IDENTITY, -1.0),
            Err(MathError::NegativeRadius { radius: -1.0 })
        );
        assert_eq!(
            Ellipse::new(Frame::IDENTITY, 1.0, 2.0),
            Err(MathError::InvalidEllipseRadii {
                major: 1.0,
                minor: 2.0
            })
        );
        assert_eq!(
            Cone::new(Frame::IDENTITY, 1.0, 0.0),
            Err(MathError::InvalidConeAngle { angle: 0.0 })
        );
        assert!(matches!(
            Cone::new(Frame::IDENTITY, 1.0, FRAC_PI_2),
            Err(MathError::InvalidConeAngle { .. })
        ));
        assert_eq!(
            Cylinder::new(Frame::IDENTITY, -2.0),
            Err(MathError::NegativeRadius { radius: -2.0 })
        );
        assert_eq!(
            Sphere::new(Frame::IDENTITY, f64::INFINITY),
            Err(MathError::NotFinite)
        );
        assert_eq!(
            Torus::new(Frame::IDENTITY, 1.0, -1.0),
            Err(MathError::NegativeRadius { radius: -1.0 })
        );
        assert_eq!(
            Line::new(Vec3::ZERO, Vec3::ZERO),
            Err(MathError::ZeroDirection)
        );
        assert!(matches!(
            Circle::new(Frame::IDENTITY, 1.0).unwrap().point(f64::NAN),
            Err(MathError::NonFiniteParameter { value }) if value.is_nan()
        ));
    }

    #[test]
    fn the_frame_is_used_by_every_elementary_curve() {
        let curve = Curve::Circle(Circle::new(slanted_frame(), 1.5).unwrap());
        let (point, d1, _) = curve.d2(0.3).unwrap();
        let normal = slanted_frame().z();
        assert!(point.distance(slanted_frame().origin()) > 1.4);
        assert!((point - slanted_frame().origin()).dot(normal).abs() < 1e-15);
        assert!(d1.dot(normal).abs() < 1e-15);
        assert!((d1.norm() - 1.5).abs() < 1e-14);
    }

    #[test]
    fn a_plane_is_flat() {
        let plane = Plane::new(slanted_frame());
        let (point, du, dv) = plane.d1(2.0, -3.0).unwrap();
        assert!(close(point, slanted_frame().point(2.0, -3.0, 0.0), 1e-15));
        assert!(close(du, slanted_frame().x(), 1e-15));
        assert!(close(dv, slanted_frame().y(), 1e-15));
        let values = plane.d2(2.0, -3.0).unwrap();
        assert_eq!(values.duu + values.duv + values.dvv, Vec3::ZERO);
    }

    #[test]
    fn a_cylinder_has_constant_radius_and_straight_generators() {
        let cylinder = Cylinder::new(Frame::IDENTITY, 2.0).unwrap();
        let (point, du, dv) = cylinder.d1(0.4, 5.0).unwrap();
        assert!((point.x * point.x + point.y * point.y - 4.0).abs() < 1e-14);
        assert!((point.z - 5.0).abs() < 1e-15);
        assert!(close(dv, Vec3::Z, 1e-15));
        assert!((du.norm() - 2.0).abs() < 1e-14);
        assert!(du.dot(dv).abs() < 1e-15);
        let values = cylinder.d2(0.4, 5.0).unwrap();
        assert!(close(values.duu, -Vec3::new(point.x, point.y, 0.0), 1e-14));
        assert_eq!(values.duv, Vec3::ZERO);
        assert_eq!(values.dvv, Vec3::ZERO);
    }

    #[test]
    fn a_cone_radius_grows_with_height() {
        let angle = PI / 4.0;
        let cone = Cone::new(Frame::IDENTITY, 1.0, angle).unwrap();
        let (point, du, dv) = cone.d1(0.0, 1.0).unwrap();
        let radius = 1.0 + angle.sin();
        assert!(close(point, Vec3::new(radius, 0.0, angle.cos()), 1e-15));
        assert!(close(du, Vec3::new(0.0, radius, 0.0), 1e-15));
        assert!(close(dv, Vec3::new(angle.sin(), 0.0, angle.cos()), 1e-15));
        let values = cone.d2(0.0, 1.0).unwrap();
        assert!(close(values.duu, Vec3::new(-radius, 0.0, 0.0), 1e-15));
        assert!(close(values.duv, Vec3::new(0.0, angle.sin(), 0.0), 1e-15));
        assert_eq!(values.dvv, Vec3::ZERO);
    }

    #[test]
    fn a_sphere_keeps_its_radius() {
        let sphere = Sphere::new(Frame::IDENTITY, 2.0).unwrap();
        for (u, v) in [(0.0, 0.0), (0.7, 0.3), (-2.0, 0.9), (3.0, -1.1)] {
            let point = sphere.point(u, v).unwrap();
            assert!((point.norm() - 2.0).abs() < 1e-14, "at ({u}, {v})");
        }
        let values = sphere.d2(0.7, 0.3).unwrap();
        assert!(values.du.dot(values.dv).abs() < 1e-14);
        assert!((values.du.norm() - 2.0 * 0.3f64.cos()).abs() < 1e-14);
    }

    #[test]
    fn a_torus_keeps_its_tube() {
        let torus = Torus::new(Frame::IDENTITY, 3.0, 1.0).unwrap();
        for (u, v) in [(0.0, 0.0), (1.0, 2.0), (PI, PI / 2.0), (-0.5, 0.4)] {
            let point = torus.point(u, v).unwrap();
            let ring = (point.x * point.x + point.y * point.y).sqrt();
            let distance = (ring - 3.0) * (ring - 3.0) + point.z * point.z;
            assert!((distance - 1.0).abs() < 1e-14, "at ({u}, {v})");
        }
    }

    /// Every first and second derivative must agree with a centred
    /// difference of the points themselves; that is an independent check
    /// that does not repeat the formulas.
    #[test]
    fn every_derivative_agrees_with_finite_differences() {
        let curves = [
            Curve::Line(Line::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, -2.0, 0.5)).unwrap()),
            Curve::Circle(Circle::new(slanted_frame(), 1.7).unwrap()),
            Curve::Ellipse(Ellipse::new(slanted_frame(), 2.5, 0.8).unwrap()),
            Curve::Hyperbola(Hyperbola::new(slanted_frame(), 1.3, 0.6).unwrap()),
            Curve::Parabola(Parabola::new(slanted_frame(), 0.9).unwrap()),
        ];
        let h = 1e-6;
        for curve in curves {
            let t = 0.37;
            let (_, d1, d2) = curve.d2(t).unwrap();
            let numeric_d1 =
                (curve.point(t + h).unwrap() - curve.point(t - h).unwrap()) / (2.0 * h);
            let numeric_d2 = (curve.d1(t + h).unwrap().1 - curve.d1(t - h).unwrap().1) / (2.0 * h);
            assert!(
                close(d1, numeric_d1, 1e-8),
                "{curve:?}: {d1} vs {numeric_d1}"
            );
            assert!(
                close(d2, numeric_d2, 1e-7),
                "{curve:?}: {d2} vs {numeric_d2}"
            );
        }

        let surfaces = [
            Surface::Plane(Plane::new(slanted_frame())),
            Surface::Cylinder(Cylinder::new(slanted_frame(), 1.7).unwrap()),
            Surface::Cone(Cone::new(slanted_frame(), 1.2, -0.4).unwrap()),
            Surface::Sphere(Sphere::new(slanted_frame(), 2.3).unwrap()),
            Surface::Torus(Torus::new(slanted_frame(), 3.0, 0.8).unwrap()),
        ];
        let (u, v) = (0.41, -0.23);
        for surface in surfaces {
            let values = surface.d2(u, v).unwrap();
            let p = |du: f64, dv: f64| surface.point(u + du, v + dv).unwrap();
            let d1 = |du: f64, dv: f64| surface.d1(u + du, v + dv).unwrap();
            let numeric_du = (p(h, 0.0) - p(-h, 0.0)) / (2.0 * h);
            let numeric_dv = (p(0.0, h) - p(0.0, -h)) / (2.0 * h);
            let numeric_duu = (d1(h, 0.0).1 - d1(-h, 0.0).1) / (2.0 * h);
            let numeric_dvv = (d1(0.0, h).2 - d1(0.0, -h).2) / (2.0 * h);
            let numeric_duv = (d1(0.0, h).1 - d1(0.0, -h).1) / (2.0 * h);
            assert!(close(values.du, numeric_du, 1e-8), "{surface:?}: du");
            assert!(close(values.dv, numeric_dv, 1e-8), "{surface:?}: dv");
            assert!(close(values.duu, numeric_duu, 1e-7), "{surface:?}: duu");
            assert!(close(values.dvv, numeric_dvv, 1e-7), "{surface:?}: dvv");
            assert!(close(values.duv, numeric_duv, 1e-7), "{surface:?}: duv");
        }
    }

    #[test]
    fn a_line_projects_onto_its_perpendicular_foot() {
        let line = Line::new(Vec3::new(1.0, 2.0, 3.0), Vec3::Z).unwrap();
        let projection = line.project_point(Vec3::new(4.0, -1.0, -2.0)).unwrap();
        assert!(close(projection.point, Vec3::new(1.0, 2.0, -2.0), 1e-14));
        assert!((projection.distance - 18.0f64.sqrt()).abs() < 1e-14);
        assert!((projection.parameter + 5.0).abs() < 1e-14);
    }

    #[test]
    fn a_circle_projects_radially() {
        let circle = Circle::new(Frame::IDENTITY, 2.0).unwrap();
        let projection = circle.project_point(Vec3::new(0.0, 5.0, 3.0)).unwrap();
        assert!(close(projection.point, Vec3::new(0.0, 2.0, 0.0), 1e-14));
        assert!((projection.distance - 18.0f64.sqrt()).abs() < 1e-14);
        let projection = circle.project_point(Vec3::new(0.0, 0.0, 0.0)).unwrap();
        assert!((projection.distance - 2.0).abs() < 1e-14);
    }

    #[test]
    fn an_ellipse_projects_inside_to_its_minor_vertex() {
        let ellipse = Ellipse::new(Frame::IDENTITY, 5.0, 2.0).unwrap();
        let projection = ellipse.project_point(Vec3::new(0.0, 0.0, 0.0)).unwrap();
        assert!(close(projection.point, Vec3::new(0.0, 2.0, 0.0), 1e-12));
        assert!((projection.distance - 2.0).abs() < 1e-14);
        let projection = ellipse.project_point(Vec3::new(9.0, 0.0, 0.0)).unwrap();
        assert!(close(projection.point, Vec3::new(5.0, 0.0, 0.0), 1e-14));
        assert!((projection.distance - 4.0).abs() < 1e-14);
    }

    /// The conics with an unbounded parameter must still find the global
    /// minimum; a dense scan over a much wider range is the independent check.
    #[test]
    fn unbounded_conics_find_the_global_minimum() {
        let curves = [
            Curve::Hyperbola(Hyperbola::new(Frame::IDENTITY, 3.0, 2.0).unwrap()),
            Curve::Parabola(Parabola::new(Frame::IDENTITY, 0.7).unwrap()),
        ];
        let queries = [
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(0.5, 1.0, -2.0),
            Vec3::new(-8.0, 6.0, 3.0),
            Vec3::new(20.0, 20.0, 0.0),
        ];
        for curve in curves {
            for query in queries {
                let projection = curve.project_point(query).unwrap();
                for step in -2000..=2000 {
                    let t = step as f64 * 0.01;
                    let sampled = curve.point(t).unwrap().distance(query);
                    assert!(
                        projection.distance <= sampled + 1e-9,
                        "{curve:?} from {query}: sample at {t} is closer ({sampled} < {})",
                        projection.distance
                    );
                }
            }
        }
    }

    #[test]
    fn a_plane_projects_onto_its_perpendicular_foot() {
        let plane = Plane::new(slanted_frame());
        let query = Vec3::new(4.0, -1.0, 3.0);
        let projection = plane.project_point(query).unwrap();
        let frame = plane.frame();
        let offset = query - frame.origin();
        assert!((projection.u - offset.dot(frame.x())).abs() < 1e-15);
        assert!((projection.v - offset.dot(frame.y())).abs() < 1e-15);
        assert!(close(
            projection.point,
            query - frame.z() * offset.dot(frame.z()),
            1e-15
        ));
        assert!((projection.distance - offset.dot(frame.z()).abs()).abs() < 1e-15);
    }

    #[test]
    fn a_cylinder_keeps_height_and_angle() {
        let cylinder = Cylinder::new(Frame::IDENTITY, 2.0).unwrap();
        let projection = cylinder.project_point(Vec3::new(5.0, 0.0, 3.0)).unwrap();
        assert!(close(projection.point, Vec3::new(2.0, 0.0, 3.0), 1e-15));
        assert!((projection.distance - 3.0).abs() < 1e-15);
        assert!((projection.u).abs() < 1e-15);
        assert!((projection.v - 3.0).abs() < 1e-15);
        // A point on the axis is at distance R from every side, and the chosen
        // foot sits at angle zero.
        let projection = cylinder.project_point(Vec3::new(0.0, 0.0, 7.0)).unwrap();
        assert!(close(projection.point, Vec3::new(2.0, 0.0, 7.0), 1e-15));
        assert!((projection.distance - 2.0).abs() < 1e-15);
    }

    #[test]
    fn a_cone_projects_along_its_normal() {
        let cone = Cone::new(Frame::IDENTITY, 2.0, PI / 4.0).unwrap();
        // A query on the surface projects to itself.
        let (u, v) = (1.1, -0.7);
        let on_surface = cone.point(u, v).unwrap();
        let projection = cone.project_point(on_surface).unwrap();
        assert!(projection.distance < 1e-14);
        assert!(close(projection.point, on_surface, 1e-14));
        // Moving a point a little way along the normal changes the distance by
        // exactly the move. (A long move outward would fall nearer the other
        // nappe of the double cone, and the projection is the global nearest
        // point, not the foot on this sheet.)
        let (_, du, dv) = cone.d1(u, v).unwrap();
        let normal = du.cross(dv);
        let unit_normal = normal / normal.norm();
        let moved = on_surface + unit_normal * 0.25;
        let projection = cone.project_point(moved).unwrap();
        assert!(
            (projection.distance - 0.25).abs() < 1e-12,
            "{}",
            projection.distance
        );
        // A query on the surface with a non-horizontal axis still projects
        // back onto it.
        let cone = Cone::new(slanted_frame(), 1.2, -0.3).unwrap();
        let on_surface = cone.point(2.0, 1.4).unwrap();
        let projection = cone.project_point(on_surface).unwrap();
        assert!(projection.distance < 1e-14, "{}", projection.distance);
        assert!(close(projection.point, on_surface, 1e-14));
    }

    #[test]
    fn a_cone_projects_onto_the_lower_nappe_too() {
        // With radius zero the apex is at the origin and the whole lower
        // nappe is written with a negative signed radius. Its nearest point
        // must still be found: the projection may not jump to the apex or to
        // the opposite side of the cone.
        let cone = Cone::new(Frame::IDENTITY, 0.0, PI / 4.0).unwrap();
        let (u, v) = (0.13, -2.0 * 2.0_f64.sqrt());
        let on_surface = cone.point(u, v).unwrap();
        let projection = cone.project_point(on_surface).unwrap();
        assert!(projection.distance < 1e-13, "{}", projection.distance);
        assert!(close(projection.point, on_surface, 1e-13));
        // Moving along the normal changes the distance by exactly the move.
        let normal = cone.normal(projection.u, projection.v).unwrap();
        let moved = on_surface + normal * 0.75;
        let projection = cone.project_point(moved).unwrap();
        assert!(
            (projection.distance - 0.75).abs() < 1e-12,
            "{}",
            projection.distance
        );
        // A positive reference radius puts the apex below the origin; the
        // lower nappe is the part below the apex plane.
        let cone = Cone::new(Frame::IDENTITY, 2.0, PI / 4.0).unwrap();
        let (u, v) = (2.0, -5.0);
        let on_surface = cone.point(u, v).unwrap();
        let projection = cone.project_point(on_surface).unwrap();
        assert!(projection.distance < 1e-13, "{}", projection.distance);
        assert!(close(projection.point, on_surface, 1e-13));
    }

    #[test]
    fn a_cone_projection_beats_a_dense_scan_of_both_nappes() {
        // The closed form has to be the global nearest point on the double
        // cone, not just a stationary point on one sheet.
        let cone = Cone::new(Frame::IDENTITY, 1.0, 0.6).unwrap();
        let queries = [
            Vec3::new(2.0, -0.5, -3.0),
            Vec3::new(-1.0, 1.5, -1.0),
            Vec3::new(0.3, 0.2, 4.0),
            Vec3::new(-3.0, -3.0, 0.5),
        ];
        for query in queries {
            let projection = cone.project_point(query).unwrap();
            for iu in 0..120 {
                let u = std::f64::consts::TAU * iu as f64 / 120.0;
                for iv in -120..=120 {
                    let v = iv as f64 * 0.075;
                    let sampled = cone.point(u, v).unwrap().distance(query);
                    assert!(
                        projection.distance <= sampled + 1e-9,
                        "sample at ({u}, {v}) is {sampled} from {query:?}, closer than the projection at {}",
                        projection.distance
                    );
                }
            }
        }
    }

    #[test]
    fn a_surface_normal_survives_a_degenerate_parameterization() {
        // A sphere's poles have a vanishing `dP/du`, but the sphere still has
        // a normal there: the radius direction.
        let sphere = Sphere::new(Frame::IDENTITY, 3.0).unwrap();
        for v in [FRAC_PI_2, -FRAC_PI_2] {
            let normal = sphere.normal(1.0, v).unwrap();
            assert!(close(normal, Vec3::new(0.0, 0.0, v.signum()), 1e-12));
        }
        // Every elementary normal agrees with the cross product where that is
        // not degenerate.
        let surfaces = [
            Surface::Plane(Plane::new(Frame::IDENTITY)),
            Surface::Cylinder(Cylinder::new(Frame::IDENTITY, 2.0).unwrap()),
            Surface::Cone(Cone::new(Frame::IDENTITY, 1.0, 0.5).unwrap()),
            Surface::Sphere(Sphere::new(Frame::IDENTITY, 2.0).unwrap()),
            Surface::Torus(Torus::new(Frame::IDENTITY, 4.0, 1.0).unwrap()),
        ];
        for surface in surfaces {
            for &(u, v) in &[(0.3, 0.2), (1.7, -0.4), (4.0, 0.9)] {
                let (_, du, dv) = surface.d1(u, v).unwrap();
                let normal = surface.normal(u, v).unwrap();
                let cross = du.cross(dv).normalized().unwrap();
                assert!(
                    close(normal, cross, 1e-12),
                    "{surface:?} at ({u}, {v}): {normal:?} against {cross:?}"
                );
            }
        }
    }

    #[test]
    fn a_sphere_projects_along_the_radius() {
        let sphere = Sphere::new(slanted_frame(), 2.0).unwrap();
        let frame = sphere.frame();
        let centre = frame.origin();
        let projection = sphere.project_point(centre).unwrap();
        assert!((projection.distance - 2.0).abs() < 1e-15);
        let query = centre + frame.z() * 5.0;
        let projection = sphere.project_point(query).unwrap();
        assert!(close(projection.point, centre + frame.z() * 2.0, 1e-14));
        assert!((projection.distance - 3.0).abs() < 1e-14);
        // The surface point at (u, v) projects back to itself.
        let on_surface = sphere.point(0.8, -0.3).unwrap();
        let projection = sphere.project_point(on_surface).unwrap();
        assert!(projection.distance < 1e-14, "{}", projection.distance);
    }

    #[test]
    fn a_torus_projects_through_the_tube() {
        let torus = Torus::new(Frame::IDENTITY, 10.0, 2.0).unwrap();
        let projection = torus.project_point(Vec3::new(13.0, 0.0, 0.0)).unwrap();
        assert!(close(projection.point, Vec3::new(12.0, 0.0, 0.0), 1e-14));
        assert!((projection.distance - 1.0).abs() < 1e-14);
        // The centre of the tube is at distance minor from the whole circle.
        let projection = torus.project_point(Vec3::new(10.0, 0.0, 0.0)).unwrap();
        assert!((projection.distance - 2.0).abs() < 1e-14);
        assert!((projection.point.distance(Vec3::new(10.0, 0.0, 0.0)) - 2.0).abs() < 1e-14);
        // On the axis, the closest circle point is arbitrary; the distance is
        // the distance to the tube circle minus the tube radius.
        let projection = torus.project_point(Vec3::ZERO).unwrap();
        assert!((projection.distance - 8.0).abs() < 1e-14);
        assert!((projection.point.norm() - 8.0).abs() < 1e-14);
        // A surface point projects back to itself.
        let on_surface = torus.point(0.4, 1.7).unwrap();
        let projection = torus.project_point(on_surface).unwrap();
        assert!(projection.distance < 1e-14, "{}", projection.distance);
    }

    /// The closed forms must beat every point of a dense sample on a slanted
    /// frame, where a sign or an axis swap would show up.
    #[test]
    fn elementary_surface_projections_beat_a_dense_sample() {
        let frame = slanted_frame();
        let surfaces = [
            Surface::Plane(Plane::new(frame)),
            Surface::Cylinder(Cylinder::new(frame, 2.0).unwrap()),
            Surface::Cone(Cone::new(frame, 1.5, 0.4).unwrap()),
            Surface::Sphere(Sphere::new(frame, 2.0).unwrap()),
            Surface::Torus(Torus::new(frame, 4.0, 0.8).unwrap()),
        ];
        let queries = [
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(-3.0, 0.5, -1.0),
            Vec3::new(6.0, -4.0, 2.5),
            Vec3::new(0.1, 0.2, 0.3),
        ];
        for surface in surfaces {
            for query in queries {
                let projection = surface.project_point(query).unwrap();
                for u_step in 0..120 {
                    let u = u_step as f64 * TAU / 120.0;
                    for v_step in -120..=120 {
                        let v = v_step as f64 * 0.1;
                        let sampled = surface.point(u, v).unwrap().distance(query);
                        assert!(
                            projection.distance <= sampled + 1e-9,
                            "{surface:?} from {query}: sample at ({u}, {v}) is closer ({sampled} < {})",
                            projection.distance
                        );
                    }
                }
            }
        }
    }
}
