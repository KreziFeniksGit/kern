//! Two coaxial bands of one cylinder, charted from different bases.
//!
//! A V-pulley's two outer flanges lie on the same radius-12 cylinder, but the
//! revolve charts the upper flange from its own base, ten and a half units up
//! the axis. Merging the two faces into one patch kept the first window,
//! `0..1.5`, for the whole surface, so the upper cone's top circle was outside
//! its face and the keyway cut refused with "the kept region of the cone face
//! is bounded by a number of latitude circles this build does not chain".
//! Moving each window into the kept surface's chart fixed it; the volume of
//! the result below is closed form.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, is_inside, make_box, make_revolve, measure, validate};

/// The pulley's half-section, in `(radius, height)`: a 12-wide flange, the V
/// groove down to radius 9, and a second flange, around a radius-2.5 bore.
const PROFILE: [[f64; 3]; 8] = [
    [2.5, 0.0, 0.0],
    [12.0, 0.0, 0.0],
    [12.0, 0.0, 1.5],
    [9.0, 0.0, 3.0],
    [9.0, 0.0, 9.0],
    [12.0, 0.0, 10.5],
    [12.0, 0.0, 12.0],
    [2.5, 0.0, 12.0],
];

#[test]
fn a_keyway_cut_through_both_flange_bands_reaches_the_upper_cone() {
    let polygon: Vec<Vec3> = PROFILE
        .iter()
        .map(|point| Vec3::new(point[0], point[1], point[2]))
        .collect();
    let pulley = make_revolve(&polygon, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    // A 2 x 2 slot along +x that runs past both ends, so it opens the bore.
    let key = make_box(Vec3::new(2.0, 2.0, 14.0), Vec3::new(2.0, -1.0, -1.0)).unwrap();
    let shape = boolean(BooleanOp::Cut, &pulley, &[key]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the keyway cuts an invalid solid: {error}"));

    // The pulley is the solid of revolution of the half-section: the outer
    // profile encloses 1251 pi, and the bore removes 75 pi of it.
    // The slot removes the part of the rectangle `2 <= x <= 4`, `|y| <= 1`
    // outside the bore, over the whole 12-unit height. The bore's boundary is
    // `x = sqrt(6.25 - y^2)`, so its area inside the rectangle is
    // `integral(sqrt(6.25 - y^2), -1..1) - 4` and the removed area is
    // `4 - that = 8 - integral`.
    let chord_area = 5.25_f64.sqrt() + 6.25 * 0.4_f64.asin();
    let removed = 12.0 * (8.0 - chord_area);
    let expected = 1176.0 * PI - removed;
    let mass = measure(&shape).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-6 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );

    // The middle of the slot is open; the material beside it is not.
    assert!(
        !is_inside(&shape, Vec3::new(3.0, 0.0, 6.0)).unwrap(),
        "slot centre"
    );
    assert!(
        is_inside(&shape, Vec3::new(3.0, 2.0, 6.0)).unwrap(),
        "material at y = 2"
    );
}
