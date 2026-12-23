//! The mathematics every later phase stands on: vectors, matrices,
//! placements, knot vectors, and B-spline/NURBS evaluation.
//!
//! The accuracy gate for phase 1 is oracle/golden/math.json: points and
//! derivatives produced by OCCT (through FreeCAD) for 40 curves and 24
//! surfaces, to be matched to 1e-9 relative. The test that does this lives in
//! tests/golden_math.rs.
//!
//! Ported files start with the OCCT file they came from, that they were
//! changed, and the date; the project is licensed under GNU LGPL 2.1
//! (LICENSE_LGPL_21.txt), which is what OCCT asks of a straight port.

pub mod bspline;
pub mod elementary;
pub mod error;
pub mod intersect;
pub mod knots;
pub mod project;
pub mod trace;
pub mod transform;
pub mod vec;

pub use bspline::{BSplineCurve, BSplineSurface, MAX_DEGREE, SurfaceDerivatives};
pub use elementary::{
    Circle, Cone, Curve, Cylinder, Ellipse, Frame, Hyperbola, Line, Parabola, Plane, Sphere,
    Surface, SurfaceD2, Torus,
};
pub use error::MathError;
pub use intersect::{
    CurveCurveHit, CurveRef, CurveSurfaceHit, IntersectError, SurfaceRef, SurfaceSurfaceHit,
    intersect_curve_surface, intersect_curves, sample_surface_surface,
};
pub use knots::KnotData;
pub use project::{
    ParametricCurve, ParametricSurface, Projection, SurfaceProjection, project_point,
    project_point_on_surface,
};
pub use trace::{
    Chain, TANGENT_SINE, TRACE_TOLERANCE, TraceError, TracePoint, UvWindow, refine_point,
    seed_points, seed_points_within, trace_chains, trace_chains_within,
};
pub use transform::Transform;
pub use vec::{Mat3, Vec3};
/// Two points closer than this are the same point (Precision::Confusion).
pub const CONFUSION: f64 = 1e-7;

/// The smallest usable angle (Precision::Angular).
pub const ANGULAR: f64 = 1e-12;

/// "Far away" for unbounded geometry (Precision::Infinite).
pub const INFINITE: f64 = 1e100;
