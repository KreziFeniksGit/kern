//! Blends between two parallel cylinders: overlapping bosses fused on a plate
//! (concave seam) and overlapping holes cut through a plate (convex seam).
//! The middle face is an exact cylinder (fillet) or plane (chamfer) tangent to
//! both cylinders, and the cap trims are the cylinder rims shortened along
//! their circles.
//!
//! The chamfer test is the regression for a trim arc that runs across the
//! cylinder face's own parameter seam: the exposed hole-wall arc on `c1` runs
//! from the seam vertex at angle `-atan2(1, sqrt(24))` through angle `0` to the
//! other seam vertex. A 1.5 mm chamfer on a radius-5 wall rotates its tangent
//! point by `2 asin(1.5 / 10) = 0.301 rad`, past angle `0` onto the next arc
//! of the same circle, so the trim must follow the circle across the split
//! vertex instead of stopping at the short arc's end.
//!
//! Every expected number is FreeCAD 1.1.4 / OCCT 7.8.1 `makeChamfer` /
//! `makeFillet` on the same base solid (relative tolerance 1e-6; measured
//! agreement is better than 1e-11).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, chamfer_edge, fillet_edge, make_box, make_cylinder, validate};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-6,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

/// A 40 x 30 x 10 plate with two radius-5 vertical holes through it, their
/// axes 2 mm apart along y. The exposed wall of `c1` runs from angle
/// `-atan2(1, sqrt(24)) = -0.2014` through the cylinder parameter seam at
/// angle 0 to `pi + 0.2014`.
fn plate_with_overlapping_holes() -> kern_topo::Shape {
    let plate = make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap();
    let first = make_cylinder(5.0, 12.0, at(20.0, 15.0, -1.0), Vec3::Z).unwrap();
    let second = make_cylinder(5.0, 12.0, at(20.0, 13.0, -1.0), Vec3::Z).unwrap();
    boolean(BooleanOp::Cut, &plate, &[first, second]).unwrap()
}

#[test]
fn chamfer_an_overlapping_hole_seam_across_the_cylinder_parameter_seam() {
    let body = plate_with_overlapping_holes();
    // The seam line through the top intersection of the two hole circles,
    // (20 + sqrt(24), 14), at mid-height.
    let near = at(20.0 + 24.0_f64.sqrt(), 14.0, 5.0);
    let blended = chamfer_edge(&body, 1.5, near).unwrap();
    let checked = validate(&blended).unwrap();
    assert_close(checked.volume, 11015.935170286381, "volume");
    assert_close(checked.area, 3957.465543510933, "area");
    assert_eq!(blended.solids().len(), 1);
}

#[test]
fn fillet_an_overlapping_hole_seam_between_two_cylinders() {
    let body = plate_with_overlapping_holes();
    let near = at(20.0 + 24.0_f64.sqrt(), 14.0, 5.0);
    let blended = fillet_edge(&body, 2.0, near).unwrap();
    let checked = validate(&blended).unwrap();
    assert_close(checked.volume, 11015.887539804586, "volume");
    assert_close(checked.area, 3957.541225056944, "area");
    assert_eq!(blended.solids().len(), 1);
}
