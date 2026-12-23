//! Regression: a torus face bounded by two loops that each wind a whole turn.
//!
//! Two real parts found by the 50-part benchmark (h13 and h14) keep a strip of
//! a torus whose boundary loops do not close in the torus chart: each one winds
//! a whole turn around the tube (`h13`, a mug handle cut from a ring) or around
//! the axis (`h14`, the fillet band scalloped by eight grip cuts). Read as flat
//! chart polygons those loops are slivers at the seam, so the face builder used
//! to refuse the boolean. They are now resampled onto one cut of the winding
//! coordinate and trimmed as an ordinary ribbon.
//!
//! The numbers below are OpenCASCADE's, measured after writing its own answer to
//! STEP and reading it back (`bench/occt_reference.json`, sample seed 1), so
//! they carry the accuracy of a STEP round trip and not of the in-memory shape.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, boolean, bounds, fillet_edge, make_box, make_cylinder, make_torus,
    mass_properties, shell_face,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A mug: a shelled cup with a torus handle clipped by a box beyond `x = 38`.
///
/// The kept half of the ring is the band *outside* the two loops on the
/// clipping plane, so its torus face is stored as a complement. Both loops wind
/// the tube angle `v` once and the material sits on the far side.
fn mug() -> Shape {
    let body = make_cylinder(40.0, 90.0, Vec3::ZERO, Vec3::Z).unwrap();
    let cup = shell_face(&body, 3.0, at(0.0, 0.0, 90.0)).unwrap();
    let ring = make_torus(25.0, 5.0, at(40.0, 0.0, 45.0), Vec3::Y).unwrap();
    let keep = make_box(at(40.0, 20.0, 90.0), at(38.0, -10.0, 0.0)).unwrap();
    let handle = boolean(BooleanOp::Common, &ring, &[keep]).unwrap();
    boolean(BooleanOp::Fuse, &cup, &[handle]).unwrap()
}

/// A grip knob: a rim-filleted cylinder with eight grip cuts, a bore and a
/// keyway.
///
/// The top-rim fillet is a quarter torus; the eight grip cylinders cut notches
/// into it, so its kept band is bounded by two loops that each wind the ring
/// angle `u` once and the material is the band between them.
fn grip_knob() -> Shape {
    let body = make_cylinder(15.0, 12.0, Vec3::ZERO, Vec3::Z).unwrap();
    let filleted = fillet_edge(&body, 2.0, at(8.104534588022, 12.622064772118, 12.0)).unwrap();
    let grips = [
        at(15.877078561028, 3.21844315888, -2.0),
        at(8.951006933427, 13.502572898442, -2.0),
        at(-3.21844315888, 15.877078561028, -2.0),
        at(-13.502572898442, 8.951006933427, -2.0),
        at(-15.877078561028, -3.21844315888, -2.0),
        at(-8.951006933427, -13.502572898442, -2.0),
        at(3.21844315888, -15.877078561028, -2.0),
        at(13.502572898442, -8.951006933427, -2.0),
    ];
    let tools: Vec<Shape> = grips
        .iter()
        .map(|&corner| make_cylinder(2.0, 20.0, corner, Vec3::Z).unwrap())
        .collect();
    let scalloped = boolean(BooleanOp::Cut, &filleted, &tools).unwrap();
    let bore = make_cylinder(3.0, 10.0, at(0.0, 0.0, -1.0), Vec3::Z).unwrap();
    let keyway = make_box(at(8.0, 6.4, 14.0), at(-4.0, -4.0, -2.0)).unwrap();
    let hole = boolean(BooleanOp::Common, &bore, &[keyway]).unwrap();
    boolean(BooleanOp::Cut, &scalloped, &[hole]).unwrap()
}

/// Compare volume, area and axis-aligned bounds of one part with OCCT.
fn assert_against_occt(part: &Shape, volume: f64, area: f64, low: Vec3, high: Vec3, name: &str) {
    let mass = mass_properties(part).unwrap();
    let relative = |want: f64, got: f64| (got - want).abs() / want.abs().max(1.0);
    assert!(
        relative(volume, mass.volume) < 1e-6,
        "{name}: volume {} vs OCCT {volume}",
        mass.volume
    );
    assert!(
        relative(area, mass.area) < 1e-6,
        "{name}: area {} vs OCCT {area}",
        mass.area
    );
    let (got_low, got_high) = bounds(part).unwrap();
    let close = |label: &str, got: Vec3, want: Vec3| {
        let got = [got.x, got.y, got.z];
        let want = [want.x, want.y, want.z];
        for axis in 0..3 {
            assert!(
                (got[axis] - want[axis]).abs() < 1e-4,
                "{name}: {label} axis {axis} is {} vs OCCT {}",
                got[axis],
                want[axis]
            );
        }
    };
    close("low", got_low, low);
    close("high", got_high, high);
}

#[test]
fn a_mug_handle_band_that_winds_the_tube_matches_occt() {
    let part = mug();
    assert_against_occt(
        &part,
        84397.02930322601,
        55217.99490907043,
        at(-40.0000001, -40.0000001, -1e-7),
        at(70.0000001, 40.0000001, 90.0000001),
        "mug",
    );
}

#[test]
fn a_grip_band_that_winds_the_axis_matches_occt() {
    let part = grip_knob();
    assert_against_occt(
        &part,
        8012.596516897192,
        2649.390438595992,
        at(-15.0000001, -15.0000001, -1e-7),
        at(15.0000001, 15.0000001, 12.0000001),
        "grip knob",
    );
}
