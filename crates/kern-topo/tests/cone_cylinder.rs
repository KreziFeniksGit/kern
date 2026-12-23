//! A cone fused with a coaxial cylinder that swallows its base.
//!
//! The cone's own cap and both cylinder caps meet it in circles, and the cone
//! meets the cylinder's side in another; every one of those pairs is either a
//! traced curve or a closed-form circle, so the boolean has to split a
//! thousands-of-chords traced spline against exact circles without treating
//! each chord as a separate smooth piece. The closed forms below are exact.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_cone, make_cylinder, measure};

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

#[test]
fn a_cone_on_a_wider_cylinder_keeps_the_cone_above_the_cylinder() {
    // Radius 3 at z = 0 and 2.5 at z = 20: the radius at height z is
    // 3 - 0.025 z.
    let cone = make_cone(3.0, 2.5, 20.0, Vec3::ZERO, Vec3::Z).unwrap();
    // The cylinder spans z = -2 to 1 and is wider than the cone everywhere,
    // so it swallows the cone's bottom cap and everything below z = 1.
    let body = make_cylinder(5.0, 3.0, Vec3::new(0.0, 0.0, -2.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Fuse, &cone, &[body]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();

    let cylinder = 75.0 * PI; // pi * 5^2 * 3
    let (low, high) = (2.975, 2.5); // the cone's radii at z = 1 and z = 20
    let frustum = PI * 19.0 / 3.0 * (low * low + low * high + high * high);
    assert_close(
        mass.volume,
        cylinder + frustum,
        1e-9 * mass.volume,
        "volume",
    );

    // The frustum's centroid sits
    // h (R^2 + 2 R r + 3 r^2) / (4 (R^2 + R r + r^2))
    // above its wider base, and the cylinder's is at the middle of its height.
    let side = low * low + low * high + high * high;
    let cone_centre =
        1.0 + 19.0 * (low * low + 2.0 * low * high + 3.0 * high * high) / (4.0 * side);
    let cylinder_centre = -0.5;
    let centre = (cylinder * cylinder_centre + frustum * cone_centre) / (cylinder + frustum);
    assert_close(mass.center.x, 0.0, 1e-9, "centre x");
    assert_close(mass.center.y, 0.0, 1e-9, "centre y");
    assert_close(mass.center.z, centre, 1e-9, "centre z");
}
