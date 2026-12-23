//! Regression: a closed tool face (sphere, torus) that no kept edge touches.
//!
//! Found by the differential tester (evidence/difftest). Before the fix a
//! torus wholly inside a box was dropped by cut, fuse and common alike, and a
//! sphere wholly inside an L-shaped prism was dropped when the extended plane
//! of the inner corner crossed it: the base came back unchanged, exit 0.
//!
//! Every number is a closed form: a torus has volume 2 pi^2 R r^2 and area
//! 4 pi^2 R r; a sphere 4/3 pi r^3 and 4 pi r^2.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_box, make_prism, make_sphere, make_torus, measure};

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

const TORUS_VOLUME: f64 = 2.0 * PI * PI * 4.0 * 4.0;
const TORUS_AREA: f64 = 4.0 * PI * PI * 4.0 * 2.0;

fn cube() -> kern_topo::Shape {
    make_box(at(20.0, 20.0, 20.0), at(-10.0, -10.0, -10.0)).unwrap()
}

#[test]
fn a_torus_inside_a_box_cuts_a_cavity() {
    for dir in [at(0.0, 0.0, 1.0), at(0.684, -0.572, 0.4527)] {
        let tube = make_torus(4.0, 2.0, Vec3::ZERO, dir).unwrap();
        let cut = boolean(BooleanOp::Cut, &cube(), &[tube]).unwrap();
        let mass = measure(&cut).unwrap();
        assert_close(mass.volume, 8000.0 - TORUS_VOLUME, "volume");
        assert_close(mass.area, 2400.0 + TORUS_AREA, "area");
    }
}

#[test]
fn a_torus_inside_a_box_is_the_common_part() {
    let tube = make_torus(4.0, 2.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let common = boolean(BooleanOp::Common, &cube(), &[tube]).unwrap();
    let mass = measure(&common).unwrap();
    assert_close(mass.volume, TORUS_VOLUME, "volume");
    assert_close(mass.area, TORUS_AREA, "area");
}

#[test]
fn a_sphere_inside_an_l_prism_cuts_a_cavity() {
    // The inner corner's plane y = 10 runs through the sphere's centre, so the
    // pair has a candidate circle but no kept arc.
    let l = [
        at(0.0, 0.0, 0.0),
        at(30.0, 0.0, 0.0),
        at(30.0, 10.0, 0.0),
        at(10.0, 10.0, 0.0),
        at(10.0, 30.0, 0.0),
        at(0.0, 30.0, 0.0),
    ];
    let prism = make_prism(&l, at(0.0, 0.0, 10.0)).unwrap();
    let ball = make_sphere(3.0, at(5.0, 10.0, 5.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &prism, &[ball]).unwrap();
    let mass = measure(&cut).unwrap();
    assert_close(mass.volume, 5000.0 - 4.0 / 3.0 * PI * 27.0, "volume");
    assert_close(mass.area, 2200.0 + 4.0 * PI * 9.0, "area");
}
