//! Regression: three uses of one edge are not the two of a manifold edge.
//!
//! The shared-edge pass used to remember only whether an edge had been walked
//! forward and backward, not how often. An edge used once forward and twice
//! backward therefore looked exactly like the two opposite uses of a manifold
//! edge, and the shell passed. That is how the hole-belongs-to-two-faces bug
//! reached the writer: the ring face, the island face and the bore wall shared
//! one edge, three uses in all, and `INVALID_RESULT` stayed quiet.
//!
//! The pass now counts the uses in each direction and requires a balanced pair.
//! This shape is three coincident plane faces around one circle: one walks the
//! circle forward, two walk it backward. `validate` must name the edge and its
//! three uses.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::TAU;

use kern_math::{Circle, Frame, Plane, Vec3};
use kern_topo::{
    EdgeCurve, FaceDomain, FaceSurface, OrientedEdge, Shape, ShapeError, Shell, SolidClass, Wire,
    WireKind, validate,
};

#[test]
fn an_edge_used_three_times_is_reported() {
    let mut shape = Shape::new();
    let start = shape.add_vertex(Vec3::new(1.0, 0.0, 0.0));
    let circle = Circle::new(Frame::IDENTITY, 1.0).expect("a unit circle");
    let edge = shape.add_edge(EdgeCurve::Circle(circle), 0.0, TAU, start, start);
    let surface = || FaceSurface::Plane(Plane::new(Frame::IDENTITY));
    let wire = |forward: bool| {
        vec![Wire {
            outer: true,
            kind: WireKind::Edges(vec![OrientedEdge { edge, forward }]),
        }]
    };
    // The circle's start and end are the same vertex, so a single walk closes.
    let forward_face = shape.add_face(surface(), FaceDomain::Whole, true, wire(true));
    let backward_face = shape.add_face(surface(), FaceDomain::Whole, true, wire(false));
    let another_backward = shape.add_face(surface(), FaceDomain::Whole, true, wire(false));
    shape.add_solid(
        Shell {
            faces: vec![forward_face, backward_face, another_backward],
        },
        SolidClass::General,
    );

    let error = validate(&shape).expect_err("one forward and two backward uses do not pair up");
    assert_eq!(error, ShapeError::EdgeUseCount { edge, uses: 3 });
}
