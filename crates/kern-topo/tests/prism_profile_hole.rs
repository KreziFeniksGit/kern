//! A prism whose profile has a round hole, built as one solid.
//!
//! The hole is a second outline of the same planar profile, not a boolean cut.
//! Its wall faces into the hole and both caps carry an inner wire. The volume
//! and area below are closed forms, so a failure means the inner wire, wall or
//! cap is wrong.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{make_prism_profile_hole, measure};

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

#[test]
fn a_square_with_a_round_hole_is_one_exact_solid() {
    let side = 20.0;
    let radius = 3.0;
    let height = 10.0;
    let corners = vec![
        at(0.0, 0.0, 0.0),
        at(side, 0.0, 0.0),
        at(side, side, 0.0),
        at(0.0, side, 0.0),
    ];
    let through = vec![None; corners.len()];
    // Clockwise about +Z: through the bottom half, then the top half.
    let centre = 0.5 * side;
    let hole_corners = vec![
        at(centre + radius, centre, 0.0),
        at(centre - radius, centre, 0.0),
    ];
    let hole_through = vec![
        Some(at(centre, centre - radius, 0.0)),
        Some(at(centre, centre + radius, 0.0)),
    ];

    let shape = make_prism_profile_hole(
        &corners,
        &through,
        &hole_corners,
        &hole_through,
        at(0.0, 0.0, height),
    )
    .unwrap();

    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();
    let face_area = side * side - PI * radius * radius;
    assert_close(mass.volume, face_area * height, "volume");
    assert_close(
        mass.area,
        2.0 * face_area + 4.0 * side * height + 2.0 * PI * radius * height,
        "surface area",
    );
}
