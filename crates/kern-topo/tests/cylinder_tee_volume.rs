//! The exact volume of a tee of perpendicular cylinders with different radii.
//!
//! A pipe elbow is a foot, a riser and an arm fused together. The arm's axis
//! crosses the riser's axis at right angles and the radii differ, so their
//! common region is the quartic-cylinder lens that a B-rep has to trim with a
//! traced curve. OpenCASCADE reads 70849.4724 from the STEP of this shape,
//! 0.3125 mm^3 low; the closed form below says kern's 70849.7849 is right.
//!
//! The foot (r 29, h 7.5) and the riser (r 17.5, h 37) are stacked and only
//! share a plane, and the arm (r 15.5, h 37 from x = -1) never reaches the
//! foot, so the union is the three cylinder volumes minus the arm/riser
//! intersection. At a fixed x the intersection is the disk of radius 15.5
//! around (y, z) = (0, 28.5) clipped to |y| <= sqrt(17.5^2 - x^2); its area is
//!
//!     A(x) = 2 (a sqrt(r^2 - a^2) + r^2 asin(a / r)),  a = sqrt(R^2 - x^2),
//!
//! or the whole disk once a >= r. Integrating A from x = -1 (the arm's flat
//! end) to x = R gives 12490.3849967 mm^3 for the intersection, which is the
//! constant below. It agrees with a 400 000-step Simpson rule and a 40-million
//! point Monte Carlo of the same membership test.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_cylinder, measure};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

#[test]
fn a_tee_of_unequal_cylinders_has_its_closed_form_volume() {
    let foot = make_cylinder(29.0, 7.5, Vec3::ZERO, Vec3::Z).unwrap();
    let riser = make_cylinder(17.5, 37.0, at(0.0, 0.0, 7.5), Vec3::Z).unwrap();
    let arm = make_cylinder(15.5, 37.0, at(-1.0, 0.0, 28.5), Vec3::X).unwrap();
    let body = boolean(BooleanOp::Fuse, &foot, &[riser, arm]).unwrap();
    assert_eq!(body.solid_count(), 1);

    let intersection = 12_490.384_996_713_f64;
    let expected =
        PI * 29.0 * 29.0 * 7.5 + PI * 17.5 * 17.5 * 37.0 + PI * 15.5 * 15.5 * 37.0 - intersection;
    let mass = measure(&body).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-8 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );
}
