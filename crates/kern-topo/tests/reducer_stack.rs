//! A reducer body: two coaxial cylinders joined by a cone between them, hollow.
//!
//! The cone's top rim is the bottom rim of the upper cylinder, so that circle
//! is found three times over: by the cone/cylinder pair and by the pairs each
//! of them makes with the cap plane at the same height. Every face that walks
//! the rim must start it from the same vertex, or the cylinder's seam meets the
//! closed circle at two different points and the wire cannot close. The rim is
//! also found twice by the same pair: once by the tracer and once as an exact
//! circle, and the two are one edge.
//!
//! This is the shape the reducer cut in the held-out benchmark builds on. Both
//! masses below are closed forms; the cut is the same stack with a narrower
//! stack taken out of it, so volume, area and centre are differences of exact
//! pieces.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, Shape, boolean, make_cone, make_cylinder, measure, validate};

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

/// The outside: r20 cylinder, a cone from r20 down to r12, an r12 cylinder.
fn outer_stack() -> Shape {
    let lower = make_cylinder(20.0, 15.0, Vec3::new(0.0, 0.0, -15.0), Vec3::Z).unwrap();
    let middle = make_cone(20.0, 12.0, 30.0, Vec3::ZERO, Vec3::Z).unwrap();
    let upper = make_cylinder(12.0, 15.0, Vec3::new(0.0, 0.0, 30.0), Vec3::Z).unwrap();
    boolean(BooleanOp::Fuse, &lower, &[middle, upper]).unwrap()
}

#[test]
fn a_coaxial_cylinder_cone_cylinder_fuse_is_one_closed_solid() {
    let shape = outer_stack();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap();

    let mass = measure(&shape).unwrap();
    // pi R^2 h for both cylinders and pi h (R^2 + R r + r^2) / 3 for the cone.
    let volume = PI * (400.0 * 15.0 + 144.0 * 15.0) + PI * 30.0 / 3.0 * (400.0 + 240.0 + 144.0);
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    // The two flat caps, both cylinder sides and the cone's slanted side.
    let slant = (30.0f64 * 30.0 + 8.0 * 8.0).sqrt();
    let area = PI * (400.0 + 600.0 + 360.0 + 144.0) + PI * (20.0 + 12.0) * slant;
    assert_close(mass.area, area, 1e-9 * area, "area");

    // The mass is symmetric about the axis, and the cone's centroid is
    // h (R^2 + 2 R r + 3 r^2) / (4 (R^2 + R r + r^2)) above its own base.
    let side = 400.0 + 240.0 + 144.0;
    let cone_volume = PI * 30.0 / 3.0 * side;
    let cone_centre = 30.0 * (400.0 + 2.0 * 240.0 + 3.0 * 144.0) / (4.0 * side);
    let lower_volume = PI * 400.0 * 15.0;
    let upper_volume = PI * 144.0 * 15.0;
    let cylinder_moment = lower_volume * -7.5 + upper_volume * 37.5;
    let centre =
        (cylinder_moment + cone_volume * cone_centre) / (lower_volume + upper_volume + cone_volume);
    assert_close(mass.center.x, 0.0, 1e-9, "centre x");
    assert_close(mass.center.y, 0.0, 1e-9, "centre y");
    assert_close(mass.center.z, centre, 1e-9, "centre z");
}

#[test]
fn cutting_a_narrower_stack_out_of_it_leaves_the_reducer_open() {
    let shape = boolean(
        BooleanOp::Cut,
        &outer_stack(),
        &[
            // Both cutters run past the part's own caps, so the boolean has to
            // trim them to it.
            make_cylinder(17.5, 16.0, Vec3::new(0.0, 0.0, -16.0), Vec3::Z).unwrap(),
            make_cone(17.5, 9.5, 30.0, Vec3::ZERO, Vec3::Z).unwrap(),
            make_cylinder(9.5, 16.0, Vec3::new(0.0, 0.0, 30.0), Vec3::Z).unwrap(),
        ],
    )
    .unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();

    // Both cones drop 8 over 30, so they share a slant length.
    let slant = (30.0f64 * 30.0 + 8.0 * 8.0).sqrt();
    let outer_volume = 400.0 * 15.0 + 144.0 * 15.0 + 30.0 / 3.0 * (400.0 + 240.0 + 144.0);
    let inner_volume = 306.25 * 15.0 + 90.25 * 15.0 + 30.0 / 3.0 * (306.25 + 166.25 + 90.25);
    let volume = PI * (outer_volume - inner_volume);
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");

    // The caps become rings, and the cavity adds two cylinder walls and the
    // inner cone's side.
    let outer_area = PI * (400.0 + 600.0 + 360.0 + 144.0) + PI * (20.0 + 12.0) * slant;
    let area = outer_area
        + PI * ((400.0 - 306.25) + (144.0 - 90.25) - 400.0 - 144.0)
        + PI * (2.0 * 17.5 * 15.0)
        + PI * (17.5 + 9.5) * slant
        + PI * (2.0 * 9.5 * 15.0);
    assert_close(mass.area, area, 1e-9 * area, "area");

    // The centre is the fused stack's moment less the cavity's, over what is
    // left; the cavity has the same shape family, narrower by 2.5 all round.
    let centre_of = |lower_volume: f64, radius: f64, upper_radius: f64, upper_volume: f64| {
        let side = radius * radius + radius * upper_radius + upper_radius * upper_radius;
        let cone = 30.0 / 3.0 * side;
        let cone_centre = 30.0
            * (radius * radius + 2.0 * radius * upper_radius + 3.0 * upper_radius * upper_radius)
            / (4.0 * side);
        (lower_volume * -7.5 + cone * cone_centre + upper_volume * 37.5)
            / (lower_volume + cone + upper_volume)
    };
    let outer_centre = centre_of(400.0 * 15.0, 20.0, 12.0, 144.0 * 15.0);
    let inner_centre = centre_of(306.25 * 15.0, 17.5, 9.5, 90.25 * 15.0);
    let centre =
        (outer_volume * outer_centre - inner_volume * inner_centre) / (outer_volume - inner_volume);
    assert_close(mass.center.x, 0.0, 1e-9, "centre x");
    assert_close(mass.center.y, 0.0, 1e-9, "centre y");
    assert_close(mass.center.z, centre, 1e-9, "centre z");
}
