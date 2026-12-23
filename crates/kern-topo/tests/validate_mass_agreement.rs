//! The final validity check and the mass numbers come from the same solid.
//!
//! A fused boss and a drilled plate are ordinary results whose shells are not
//! simple boxes; they must pass, and the mass returned by the cheap topology
//! path must be the mass the full report gives. The two volume sums inside
//! `validate_with_mass` are independent, so these also pin that they agree on
//! legitimate shapes instead of refusing them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, boolean, make_box, make_cylinder, make_torus, mass_properties, validate,
    validate_with_mass,
};

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

#[test]
fn a_fused_boss_passes_and_the_two_volume_sums_agree() {
    let block = make_box(Vec3::new(20.0, 10.0, 6.0), Vec3::ZERO).unwrap();
    let boss = make_cylinder(
        3.0,
        8.0,
        Vec3::new(10.0, 5.0, 6.0),
        Vec3::new(0.0, 0.0, 1.0),
    )
    .unwrap();
    let shape = boolean(BooleanOp::Fuse, &block, &[boss]).unwrap();

    let (validation, mass) = validate_with_mass(&shape).unwrap();
    // The boss stands on the top face: the two solids share a face, not a
    // volume, so the union is the sum.
    let expected = 20.0 * 10.0 * 6.0 + PI * 3.0 * 3.0 * 8.0;
    assert_close(mass.volume, expected, 1e-9, "volume");
    assert_eq!(validation.volume, mass.volume);
    assert_eq!(validation.area, mass.area);
    assert_eq!(validate(&shape).unwrap().volume, mass.volume);
}

#[test]
fn a_drilled_plate_passes_and_the_two_volume_sums_agree() {
    let plate = make_box(Vec3::new(30.0, 20.0, 4.0), Vec3::ZERO).unwrap();
    let drill = make_cylinder(
        4.0,
        10.0,
        Vec3::new(15.0, 10.0, -3.0),
        Vec3::new(0.0, 0.0, 1.0),
    )
    .unwrap();
    let shape = boolean(BooleanOp::Cut, &plate, &[drill]).unwrap();

    let (validation, mass) = validate_with_mass(&shape).unwrap();
    let expected = 30.0 * 20.0 * 4.0 - PI * 4.0 * 4.0 * 4.0;
    assert_close(mass.volume, expected, 1e-9, "volume");
    assert_eq!(validation.volume, mass.volume);
    assert_eq!(mass_properties(&shape).unwrap().volume, mass.volume);
}

#[test]
fn a_torus_shell_is_accepted() {
    let torus = make_torus(10.0, 3.0, Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0)).unwrap();

    let (validation, mass) = validate_with_mass(&torus).unwrap();
    let expected = 2.0 * PI * PI * 10.0 * 3.0 * 3.0;
    assert_close(mass.volume, expected, 1e-9, "volume");
    assert_eq!(validation.volume, mass.volume);
    assert_eq!(validation.area, mass.area);
}
