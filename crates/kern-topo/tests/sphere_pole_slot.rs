//! A sphere slotted through its pole and truncated at the other end.
//!
//! Cutting a slot through the north pole leaves one boundary loop that winds
//! once about that pole. Cutting the south cap off with a plane adds a
//! latitude circle. On the sphere's chart the kept region is the strip between
//! the winding loop's graph and that latitude: neither loop alone bounds it,
//! and the old build refused the pair ("more than one boundary loop that winds
//! about a pole"). It is now closed with the latitude, exactly as a cone's
//! scalloped band is closed, and both real wires are kept.
//!
//! The mass is checked against closed forms. The sphere between `z = -h` and
//! the top has volume `pi (2 R^3 / 3 + R^2 h - h^3 / 3)`, and the slot removes
//! the half of the slab `|y| <= a` above the equator, which is
//! `2/3 pi R^3 - pi (R - a)^2 (2 R + a) / 3`. Its area is the sphere's kept
//! zone `2 pi R (R + h - a)`, the two halves of the slot's side discs
//! `pi (R^2 - a^2)`, the slot floor `2 a sqrt(R^2 - a^2) + 2 R^2 asin(a/R)`,
//! and the flat truncation disc `pi (R^2 - h^2)`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, FaceSurface, Shape, boolean, make_box, make_sphere, measure, validate};

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want} (off by {})",
        (got - want).abs()
    );
}

/// A ball of radius `radius` at the origin, slotted through the north pole and
/// cut flat at `z = -truncate`.
fn slotted_ball(radius: f64, half_width: f64, truncate: f64) -> Shape {
    let ball = make_sphere(radius, Vec3::ZERO).unwrap();
    let reach = radius + 1.0;
    // The slot removes `z >= 0, |y| <= half_width`: a lune through the pole.
    let slot = make_box(
        Vec3::new(2.0 * reach, 2.0 * half_width, reach),
        Vec3::new(-reach, -half_width, 0.0),
    )
    .unwrap();
    let slotted = boolean(BooleanOp::Cut, &ball, &[slot]).unwrap();
    // The truncation removes the cap `z < -truncate`.
    let lower = make_box(
        Vec3::new(2.0 * reach, 2.0 * reach, reach - truncate),
        Vec3::new(-reach, -reach, -reach),
    )
    .unwrap();
    boolean(BooleanOp::Cut, &slotted, &[lower]).unwrap()
}

#[test]
fn a_ball_slotted_through_a_pole_and_truncated_is_one_band() {
    let (radius, half_width, truncate) = (20.0, 4.0, 6.0);
    let shape = slotted_ball(radius, half_width, truncate);
    validate(&shape).expect("the slotted ball must be a valid closed solid");
    assert_eq!(shape.solid_count(), 1);
    assert_eq!(
        shape
            .faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Sphere(_)))
            .count(),
        1,
        "the kept sphere is one band, not a cap plus a body"
    );

    let mass = measure(&shape).unwrap();

    let zone =
        PI * (2.0 / 3.0 * radius.powi(3) + radius * radius * truncate - truncate.powi(3) / 3.0);
    let lune = 2.0 / 3.0 * PI * radius.powi(3)
        - PI * (radius - half_width).powi(2) * (2.0 * radius + half_width) / 3.0;
    let volume = zone - lune;
    let area = 2.0 * PI * radius * (radius + truncate - half_width)
        + PI * (radius * radius - half_width * half_width)
        + 2.0 * half_width * (radius * radius - half_width * half_width).sqrt()
        + 2.0 * radius * radius * (half_width / radius).asin()
        + PI * (radius * radius - truncate * truncate);
    assert_close(mass.volume, volume, 1e-8 * volume, "volume");
    assert_close(mass.area, area, 1e-8 * area, "area");
    // The slot and the truncation both keep the z axis, so the centre stays on
    // it, above the flat end.
    assert_close(mass.center.x, 0.0, 1e-9, "centre x");
    assert_close(mass.center.y, 0.0, 1e-9, "centre y");
    assert!(
        mass.center.z > -truncate,
        "the centre lies in the kept part"
    );
}
