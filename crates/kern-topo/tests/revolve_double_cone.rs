//! A profile that touches the revolve axis at both ends makes two cones joined
//! at their bases. The caps are degenerate (one point at each pole) and both
//! bands wind a full turn around the axis; the mass integrals must include
//! both cones rather than the thin band between two copies of the seam.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{bounds, make_revolve_profile, measure, validate};

fn assert_rel(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let error = (actual - expected).abs() / expected.abs().max(1e-12);
    assert!(
        error <= tolerance,
        "{what}: {actual} vs {expected} (relative {error:e})"
    );
}

#[test]
fn a_double_cone_revolved_from_its_axis_has_both_cones() {
    let corners = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(9.0, 0.0, 5.0),
        Vec3::new(0.0, 0.0, 10.0),
    ];
    let shape =
        make_revolve_profile(&corners, &[None, None, None], Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    assert_eq!(shape.faces().len(), 2);
    assert_eq!(shape.solids().len(), 1);

    // Two cones of radius 9 and height 5: 2 * (1/3) pi r^2 h = 270 pi.
    let volume = 270.0 * PI;
    // Lateral area only: two times pi r l, l = sqrt(9^2 + 5^2) = sqrt(106).
    let area = 2.0 * PI * 9.0 * 106.0_f64.sqrt();

    let checked = validate(&shape).unwrap();
    assert_rel(checked.volume, volume, 1e-12, "validate volume");
    assert_rel(checked.area, area, 1e-12, "validate area");

    let mass = measure(&shape).unwrap();
    assert_rel(mass.volume, volume, 1e-12, "measure volume");
    assert_rel(mass.area, area, 1e-12, "measure area");
    assert!(
        mass.center.distance(Vec3::new(0.0, 0.0, 5.0)) < 1e-12,
        "centre of mass {} is not the join between the cones",
        mass.center
    );

    let (low, high) = bounds(&shape).unwrap();
    assert!((low.z - 0.0).abs() < 1e-12 && (high.z - 10.0).abs() < 1e-12);
    assert!((low.x + 9.0).abs() < 1e-9 && (high.x - 9.0).abs() < 1e-9);
}
