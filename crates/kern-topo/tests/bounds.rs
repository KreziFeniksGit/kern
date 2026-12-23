//! The box a shape occupies, which is what `kern check` measures a size with.
//!
//! A cylinder has no vertex at its widest point, so a box taken from vertices
//! alone reports a zero width. These tests pin the exact width of curved
//! primitives and check that a hole stays inside the plate's box.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, bounds, make_box, make_cylinder, make_sphere};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_point(got: Vec3, want: Vec3, what: &str) {
    assert!(
        got.distance(want) <= 1e-12,
        "{what}: ({}, {}, {}) but expected ({}, {}, {})",
        got.x,
        got.y,
        got.z,
        want.x,
        want.y,
        want.z
    );
}

#[test]
fn a_cylinder_spans_its_diameter() {
    let shape = make_cylinder(50.0, 10.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let (low, high) = bounds(&shape).unwrap();
    assert_point(low, at(-50.0, -50.0, 0.0), "low corner");
    assert_point(high, at(50.0, 50.0, 10.0), "high corner");
}

#[test]
fn a_cylinder_along_y_spans_its_diameter_sideways() {
    let shape = make_cylinder(3.0, 12.0, Vec3::ZERO, at(0.0, 1.0, 0.0)).unwrap();
    let (low, high) = bounds(&shape).unwrap();
    assert_point(low, at(-3.0, 0.0, -3.0), "low corner");
    assert_point(high, at(3.0, 12.0, 3.0), "high corner");
}

#[test]
fn a_sphere_spans_its_diameter_around_its_centre() {
    let shape = make_sphere(5.0, at(2.0, 3.0, 4.0)).unwrap();
    let (low, high) = bounds(&shape).unwrap();
    assert_point(low, at(-3.0, -2.0, -1.0), "low corner");
    assert_point(high, at(7.0, 8.0, 9.0), "high corner");
}

#[test]
fn a_hole_inside_a_plate_does_not_shrink_its_box() {
    let plate = make_box(at(20.0, 30.0, 4.0), Vec3::ZERO).unwrap();
    let bore = make_cylinder(2.0, 8.0, at(5.0, 5.0, -2.0), at(0.0, 0.0, 1.0)).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[bore]).unwrap();
    let (low, high) = bounds(&drilled).unwrap();
    assert_point(low, at(0.0, 0.0, 0.0), "low corner");
    assert_point(high, at(20.0, 30.0, 4.0), "high corner");
}
