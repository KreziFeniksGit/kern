//! A cylinder whose axis lies in a planar face of the other operand.
//!
//! The face plane cuts the cylinder in two generator lines through its diameter
//! rather than in a circle, and the cylinder's parameter seam can run outside
//! the result altogether. A slot and a half-round groove are the two everyday
//! shapes; the closed forms below are exact.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_box, make_cylinder, measure};

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

#[test]
fn a_half_round_groove_is_the_box_less_half_a_cylinder() {
    let plate = make_box(Vec3::new(30.0, 12.0, 10.0), Vec3::ZERO).unwrap();
    // The axis is the centre line of the top face, so the lower half of the
    // cylinder is inside the plate and the upper half is outside it.
    let groove = make_cylinder(4.0, 32.0, Vec3::new(-1.0, 6.0, 10.0), Vec3::X).unwrap();
    let shape = boolean(BooleanOp::Cut, &plate, &[groove]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();

    let volume = 30.0 * 12.0 * 10.0 - 0.5 * PI * 16.0 * 30.0;
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    // The top face loses the 30 x 8 opening, each end face loses a half disk,
    // and the groove adds its half cylinder of wall.
    let area = 1560.0 - 240.0 - 2.0 * 0.5 * PI * 16.0 + PI * 4.0 * 30.0;
    assert_close(mass.area, area, 1e-6 * area, "area");
    assert_close(mass.center.x, 15.0, 1e-9, "centre x");
    assert_close(mass.center.y, 6.0, 1e-9, "centre y");
    // The removed half cylinder's centre is 4r/(3 pi) below the diameter.
    let removed_centre = 10.0 - 16.0 / (3.0 * PI);
    let z = (3600.0 * 5.0 - 0.5 * PI * 16.0 * 30.0 * removed_centre) / volume;
    assert_close(mass.center.z, z, 1e-9, "centre z");
}

#[test]
fn a_slot_through_a_face_keeps_the_half_of_the_cylinder_that_sticks_out() {
    let bar = make_box(Vec3::new(20.0, 6.0, 8.0), Vec3::ZERO).unwrap();
    // The axis lies in the bar's x = 0 face, so the half at x < 0 is added.
    let pin = make_cylinder(3.0, 8.0, Vec3::new(0.0, 3.0, 0.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Fuse, &bar, &[pin]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();

    let volume = 20.0 * 6.0 * 8.0 + 0.5 * PI * 9.0 * 8.0;
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    // The bar's x = 0 face goes away entirely (the pin covers all of it), the
    // two z faces grow a half disk each, and the half barrel is new.
    let area = 608.0 + 9.0 * PI + 24.0 * PI;
    assert_close(mass.area, area, 1e-6 * area, "area");
    assert_close(mass.center.y, 3.0, 1e-9, "centre y");
    assert_close(mass.center.z, 4.0, 1e-9, "centre z");
}
