//! Phase-10 gate: a torus cut by a cylinder about the same axis.
//!
//! About the same axis the trace is two circles in closed form, and a groove
//! turned into a shaft is a plain cut. A cylinder that meets the tube off the
//! axis cuts the torus quartic; the tracer walks that, but the coaxial case
//! below stays exact.
//!
//! Every number here is a closed form computed by hand, so a failure means the
//! topology or the trim is wrong, not that a tolerance drifted.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, inside_shape, make_cylinder, make_torus, measure};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_coaxial_torus_cuts_a_round_groove_into_a_shaft() {
    // A shaft r = 10, 20 long, with a torus whose ring radius is exactly the
    // shaft radius and whose tube r = 2, so the tube is half buried.
    let shaft = make_cylinder(10.0, 20.0, at(0.0, 0.0, -10.0), at(0.0, 0.0, 1.0)).unwrap();
    let tube = make_torus(10.0, 2.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &shaft, &[tube]).unwrap();
    let mass = measure(&cut).unwrap();
    // The groove is the half of the tube on the axis side, s < 10: a disc of
    // radius 2 with centroid 10 - 4 r / (3 pi) from the axis, swept once
    // around. V = 2 pi * (pi r^2 / 2) * (10 - 4 r / (3 pi)).
    let removed = PI * PI * 4.0 * (10.0 - 8.0 / (3.0 * PI));
    assert_close(mass.volume, 2000.0 * PI - removed, "volume");
    // The shaft loses the 2 pi * 10 * 4 band the groove replaces, and the
    // groove adds the inner half of the tube: 2 pi r * (10 pi - 4) with r = 2.
    let groove = 2.0 * PI * 2.0 * (10.0 * PI - 4.0);
    let area = 600.0 * PI - 2.0 * PI * 10.0 * 4.0 + groove;
    assert_close(mass.area, area, "area");
    // Two caps, the two shaft bands either side of the groove, and the groove.
    assert_eq!(cut.faces().len(), 5);
    assert_eq!(cut.solids().len(), 1);
}

#[test]
fn points_through_the_groove_are_classified_by_the_torus_faces() {
    // A point-in-solid test on this cut casts rays through the groove's torus
    // face, so the analytic ray/torus quartic must answer on the right sheet.
    let shaft = make_cylinder(10.0, 20.0, at(0.0, 0.0, -10.0), at(0.0, 0.0, 1.0)).unwrap();
    let tube = make_torus(10.0, 2.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &shaft, &[tube]).unwrap();
    assert!(
        inside_shape(&cut, at(0.0, 0.0, -8.0)).unwrap(),
        "the shaft below the groove is solid"
    );
    assert!(
        inside_shape(&cut, at(0.0, 0.0, 0.0)).unwrap(),
        "the shaft axis at the groove height is solid"
    );
    assert!(
        !inside_shape(&cut, at(9.0, 0.0, 0.0)).unwrap(),
        "the inner half of the tube was cut away"
    );
    assert!(
        !inside_shape(&cut, at(0.0, 0.0, 20.0)).unwrap(),
        "above the shaft is outside"
    );
}
