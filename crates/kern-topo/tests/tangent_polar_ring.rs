#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_cylinder, validate};

/// Holes tangent to the rim touch the outer circle at one point each. Their
/// wires may touch there, but the solid is valid and its exact volume is the
/// disc minus the full holes.
#[test]
fn tangent_holes_around_a_disc_validate() {
    let disc = make_cylinder(10.0, 2.0, Vec3::ZERO, Vec3::Z).unwrap();
    let count = 8;
    let holes: Vec<_> = (0..count)
        .map(|index| {
            let angle = std::f64::consts::TAU * index as f64 / count as f64;
            let center = Vec3::new(9.0 * angle.cos(), 9.0 * angle.sin(), -1.0);
            make_cylinder(1.0, 4.0, center, Vec3::Z).unwrap()
        })
        .collect();
    let part = boolean(BooleanOp::Cut, &disc, &holes).unwrap();
    let checked = validate(&part).expect("tangent holes leave a valid solid");
    let expected = std::f64::consts::PI * 2.0 * (100.0 - count as f64);
    assert!(
        (checked.volume - expected).abs() <= 1e-9 * expected,
        "volume {} vs {expected}",
        checked.volume
    );
}
