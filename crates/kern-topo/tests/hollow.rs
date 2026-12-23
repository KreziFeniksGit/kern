//! A sphere cut out of a sphere, with the two spheres never meeting.
//!
//! The operands share no intersection curve, so the cavity has no edges: the
//! whole inner sphere is one face whose normal points into the void, and the
//! whole outer sphere is one face whose normal points out of the material. The
//! closed forms below are the ones the judge compares against.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_sphere, measure};

fn ball(radius: f64, at: Vec3) -> kern_topo::Shape {
    make_sphere(radius, at).unwrap()
}

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

#[test]
fn a_concentric_cavity_leaves_a_hollow_ball() {
    let shape = boolean(
        BooleanOp::Cut,
        &ball(20.0, Vec3::ZERO),
        &[ball(18.0, Vec3::ZERO)],
    )
    .unwrap();
    assert_eq!(shape.solid_count(), 1, "one ball with one cavity");
    let mass = measure(&shape).unwrap();

    let volume = 4.0 / 3.0 * PI * (20.0_f64.powi(3) - 18.0_f64.powi(3));
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    assert_close(
        mass.area,
        4.0 * PI * (20.0_f64.powi(2) + 18.0_f64.powi(2)),
        1e-9 * mass.area,
        "area",
    );
    assert_close(mass.center.norm(), 0.0, 1e-9, "centre");
    // A shell of two balls about one centre: (8/15) pi rho (R^5 - r^5) per
    // axis, with rho = 1, and no products of inertia.
    let inertia = 8.0 / 15.0 * PI * (20.0_f64.powi(5) - 18.0_f64.powi(5));
    for value in &mass.inertia[..3] {
        assert_close(*value, inertia, 1e-6 * inertia, "inertia");
    }
    for value in &mass.inertia[3..] {
        assert_close(*value, 0.0, 1e-6 * inertia, "product of inertia");
    }
}

#[test]
fn an_offset_cavity_moves_the_centre_of_mass_away_from_it() {
    let shape = boolean(
        BooleanOp::Cut,
        &ball(20.0, Vec3::ZERO),
        &[ball(18.0, Vec3::new(0.0, 0.0, 1.0))],
    )
    .unwrap();
    let mass = measure(&shape).unwrap();

    let outer = 4.0 / 3.0 * PI * 20.0_f64.powi(3);
    let inner = 4.0 / 3.0 * PI * 18.0_f64.powi(3);
    assert_close(mass.volume, outer - inner, 1e-9 * outer, "volume");
    // The cavity centre sits at z = 1, so the shell's centre moves the other
    // way by the removed moment over the kept volume.
    let z = -inner / (outer - inner);
    assert_close(mass.center.z, z, 1e-6, "centre z");
    assert_close(mass.center.x, 0.0, 1e-9, "centre x");
    assert_close(mass.center.y, 0.0, 1e-9, "centre y");
}
