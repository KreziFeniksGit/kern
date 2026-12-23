//! A revolve whose profile has conical walls builds a closed solid.
//!
//! The profile runs down the axis at the top, so its lower circle is created
//! after its upper one. A straight edge is stored from the lower vertex id to
//! the higher one, so the seam of the outer cone came out pointing the wrong
//! way and its wire did not close. The seam now carries the direction the wire
//! needs, and the funnel below is a valid solid; its volume is closed form.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{is_inside, make_revolve, measure, validate};

/// The funnel's half-section, `(radius, y, height)`: a 4-wide foot, a 1.5 wall
/// up to 30, then an inner cone out to 40 and an outer one back to 4 at 31.
const PROFILE: [[f64; 3]; 6] = [
    [4.0, 0.0, 0.0],
    [5.5, 0.0, 0.0],
    [5.5, 0.0, 30.0],
    [40.0, 0.0, 70.0],
    [38.0, 0.0, 70.0],
    [4.0, 0.0, 31.0],
];

/// The integral of `a z^2 + b z + c` from `low` to `high`.
fn integral(a: f64, b: f64, c: f64, low: f64, high: f64) -> f64 {
    a * (high.powi(3) - low.powi(3)) / 3.0
        + b * (high.powi(2) - low.powi(2)) / 2.0
        + c * (high - low)
}

#[test]
fn a_funnel_with_conical_walls_is_a_closed_solid() {
    let polygon: Vec<Vec3> = PROFILE
        .iter()
        .map(|point| Vec3::new(point[0], point[1], point[2]))
        .collect();
    let funnel = make_revolve(&polygon, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    assert_eq!(funnel.solid_count(), 1);
    validate(&funnel).unwrap_or_else(|error| panic!("the funnel is not a valid solid: {error}"));

    // Volume = pi * integral over z of (inner^2 - outer^2) dz, split where the
    // profile's walls change: 0..30 is the straight 4..5.5 wall, 30..31 grows
    // into the inner cone, and 31..70 has both cones.
    let inner_a = 34.5 / 40.0;
    let inner_b = 5.5 - 30.0 * inner_a;
    let outer_a = 34.0 / 39.0;
    let outer_b = 4.0 - 31.0 * outer_a;
    let foot = (5.5 * 5.5 - 4.0 * 4.0) * 30.0;
    let grow = integral(
        inner_a * inner_a,
        2.0 * inner_a * inner_b,
        inner_b * inner_b,
        30.0,
        31.0,
    ) - 16.0;
    let cone = integral(
        inner_a * inner_a,
        2.0 * inner_a * inner_b,
        inner_b * inner_b,
        31.0,
        70.0,
    ) - integral(
        outer_a * outer_a,
        2.0 * outer_a * outer_b,
        outer_b * outer_b,
        31.0,
        70.0,
    );
    let expected = PI * (foot + grow + cone);
    let mass = measure(&funnel).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-9 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );

    // The bore is open and the wall between the two cones is material.
    assert!(
        !is_inside(&funnel, Vec3::new(0.0, 0.0, 20.0)).unwrap(),
        "bore"
    );
    assert!(
        is_inside(&funnel, Vec3::new(4.75, 0.0, 10.0)).unwrap(),
        "foot wall"
    );
    assert!(
        is_inside(&funnel, Vec3::new(32.0, 0.0, 62.0)).unwrap(),
        "funnel wall at z = 62"
    );
}
