//! The flat shoulder between steps of a shaft, and a hole that misses it.
//!
//! Fusing a radius-4 cylinder, a radius-6 one and a radius-5 one leaves a
//! wide flat ring at x = 20. A cross hole placed clear of the shaft still has
//! flat end faces at z = ±6, and the supporting planes of those faces cross
//! the shoulder ring. Their crossing lines run across the whole result box,
//! but they are no part of the result: the trace used to keep them because
//! the material of the radius-6 step lies just beside them, and then the
//! shoulder's boundary did not close ("the boundary left on the plane face
//! does not close into a loop"). Candidate curves are now kept only where
//! both faces that meet on them actually live, so the cut changes nothing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, is_inside, make_cylinder, measure, validate};

#[test]
fn a_hole_clear_of_the_shaft_does_not_put_a_line_across_its_shoulder() {
    let first = make_cylinder(4.0, 20.0, Vec3::ZERO, Vec3::X).unwrap();
    let second = make_cylinder(6.0, 30.0, Vec3::new(20.0, 0.0, 0.0), Vec3::X).unwrap();
    let third = make_cylinder(5.0, 15.0, Vec3::new(50.0, 0.0, 0.0), Vec3::X).unwrap();
    let shaft = boolean(BooleanOp::Fuse, &first, &[second, third]).unwrap();
    // Radius 1 at y = 8: the hole touches no step (the widest is radius 6),
    // but its caps at z = ±6 are level with the widest step's silhouette.
    let hole = make_cylinder(1.0, 12.0, Vec3::new(35.0, 8.0, -6.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &shaft, &[hole]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the cut shaft is invalid: {error}"));

    // The steps meet on planes, so their volumes add, and the hole removes
    // nothing. The widest step's side is a radius-6 cylinder 30 long, and the
    // first and third are 20 at radius 4 and 15 at radius 5.
    let expected = PI * (16.0 * 20.0 + 36.0 * 30.0 + 25.0 * 15.0);
    let mass = measure(&shape).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-9 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );

    // The material beside the shoulder and all three steps is solid; the
    // empty hole leaves the material alone.
    assert!(
        is_inside(&shape, Vec3::new(20.5, 5.0, 0.0)).unwrap(),
        "shoulder of the wide step"
    );
    assert!(
        is_inside(&shape, Vec3::new(35.0, 5.0, 0.0)).unwrap(),
        "wide step"
    );
    assert!(
        is_inside(&shape, Vec3::new(57.0, 4.0, 0.0)).unwrap(),
        "narrow end"
    );
    assert!(
        !is_inside(&shape, Vec3::new(35.0, 8.0, 0.0)).unwrap(),
        "hole centre"
    );
}
