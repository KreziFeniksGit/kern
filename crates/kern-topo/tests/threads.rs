//! Helical threads cut into a plain cylinder or a tube's bore, checked against
//! FreeCAD 1.1.4 reference solids and the exact axial-groove integrals.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    Shape, ShapeError, ThreadHand, ThreadProfile, bounds, make_cylinder, make_revolve_profile,
    make_thread, measure, validate,
};

const ORIGIN: Vec3 = Vec3::ZERO;
const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

fn shaft(radius: f64, height: f64) -> Shape {
    make_cylinder(radius, height, ORIGIN, Z).unwrap()
}

fn tube(inner: f64, outer: f64, height: f64) -> Shape {
    let corners = [
        Vec3::new(inner, 0.0, 0.0),
        Vec3::new(outer, 0.0, 0.0),
        Vec3::new(outer, 0.0, height),
        Vec3::new(inner, 0.0, height),
    ];
    make_revolve_profile(&corners, &[None, None, None, None], ORIGIN, Z, 360.0).unwrap()
}

fn assert_relative(got: f64, want: f64, limit: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1e-12);
    assert!(
        error <= limit,
        "{what}: got {got}, expected {want}, relative error {error:e} exceeds {limit:e}"
    );
}

fn check_bounds(shape: &Shape, min: [f64; 3], max: [f64; 3]) {
    let (low, high) = bounds(shape).unwrap();
    for (index, (got, want)) in [low.x, low.y, low.z].into_iter().zip(min).enumerate() {
        assert!(
            (got - want).abs() <= 1e-9,
            "min[{index}]: got {got}, expected {want}"
        );
    }
    for (index, (got, want)) in [high.x, high.y, high.z].into_iter().zip(max).enumerate() {
        assert!(
            (got - want).abs() <= 1e-9,
            "max[{index}]: got {got}, expected {want}"
        );
    }
}

fn iso_external_ideal(radius: f64, height: f64, pitch: f64, depth: f64, length: f64) -> f64 {
    PI * radius * radius * height
        - (2.0 * PI / 3.0_f64.sqrt()) * depth * depth * (radius - depth / 3.0) * length / pitch
}

fn iso_internal_ideal(
    outer: f64,
    radius: f64,
    height: f64,
    pitch: f64,
    depth: f64,
    length: f64,
) -> f64 {
    PI * (outer * outer - radius * radius) * height
        - (2.0 * PI / 3.0_f64.sqrt()) * depth * depth * (radius + depth / 3.0) * length / pitch
}

const M6_DEPTH: f64 = 0.541_265_877_365_274_1;
const M8_DEPTH: f64 = 0.676_582_346_706_592_6;

#[test]
fn m6_iso_right_matches_freecad() {
    let base = shaft(3.0, 10.0);
    let shape = make_thread(
        &base,
        1.0,
        M6_DEPTH,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();
    assert_relative(
        mass.volume,
        252.778_068_872_453_67,
        1e-4,
        "volume vs FreeCAD",
    );
    assert_relative(mass.area, 335.879_782_377_669_76, 1e-4, "area vs FreeCAD");
    assert_relative(
        mass.volume,
        iso_external_ideal(3.0, 10.0, 1.0, M6_DEPTH, 10.0),
        1e-6,
        "volume vs exact integral",
    );
    check_bounds(&shape, [-3.0, -3.0, 0.0], [3.0, 3.0, 10.0]);
}

#[test]
fn m6_iso_left_has_the_same_mass_as_right() {
    let base = shaft(3.0, 10.0);
    let right = make_thread(
        &base,
        1.0,
        M6_DEPTH,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap();
    let left = make_thread(
        &base,
        1.0,
        M6_DEPTH,
        None,
        false,
        ThreadHand::Left,
        ThreadProfile::Iso,
    )
    .unwrap();
    validate(&left).unwrap();
    let right_mass = measure(&right).unwrap();
    let left_mass = measure(&left).unwrap();
    assert_relative(
        left_mass.volume,
        252.777_424_022_655_34,
        1e-4,
        "left volume vs FreeCAD",
    );
    assert_relative(
        left_mass.area,
        335.879_120_191_430_33,
        1e-4,
        "left area vs FreeCAD",
    );
    assert_relative(
        left_mass.volume,
        right_mass.volume,
        1e-6,
        "left vs right volume",
    );
    assert_relative(left_mass.area, right_mass.area, 1e-6, "left vs right area");
}

#[test]
fn m8_iso_right_matches_freecad() {
    let base = shaft(4.0, 20.0);
    let shape = make_thread(
        &base,
        1.25,
        M8_DEPTH,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_relative(
        mass.volume,
        905.026_831_632_043_2,
        1e-4,
        "volume vs FreeCAD",
    );
    assert_relative(mass.area, 854.817_647_760_782_3, 1e-4, "area vs FreeCAD");
    assert_relative(
        mass.volume,
        iso_external_ideal(4.0, 20.0, 1.25, M8_DEPTH, 20.0),
        1e-6,
        "volume vs exact integral",
    );
}

#[test]
fn square_profile_matches_freecad() {
    let base = shaft(3.0, 10.0);
    let shape = make_thread(
        &base,
        1.0,
        0.5,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Square,
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_relative(mass.volume, 239.546_595_536_52, 1e-4, "volume vs FreeCAD");
    assert_relative(mass.area, 393.774_412_598_190_4, 1e-4, "area vs FreeCAD");
    let ideal = PI * 9.0 * 10.0 - PI * 0.5 * (3.0 - 0.25) * 10.0;
    assert_relative(mass.volume, ideal, 1e-6, "volume vs exact integral");
}

#[test]
fn internal_iso_matches_freecad() {
    let base = tube(3.0, 5.0, 10.0);
    let shape = make_thread(
        &base,
        1.0,
        M6_DEPTH,
        None,
        true,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_relative(
        mass.volume,
        468.854_360_345_479_8,
        1e-4,
        "volume vs FreeCAD",
    );
    assert_relative(mass.area, 735.719_424_400_000_1, 1e-4, "area vs FreeCAD");
    assert_relative(
        mass.volume,
        iso_internal_ideal(5.0, 3.0, 10.0, 1.0, M6_DEPTH, 10.0),
        1e-6,
        "volume vs exact integral",
    );
    check_bounds(&shape, [-5.0, -5.0, 0.0], [5.0, 5.0, 10.0]);
}

#[test]
fn partial_external_thread_leaves_a_plain_shank() {
    let base = shaft(3.0, 20.0);
    let shape = make_thread(
        &base,
        1.0,
        M6_DEPTH,
        Some(10.0),
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    let ideal = iso_external_ideal(3.0, 20.0, 1.0, M6_DEPTH, 10.0);
    assert_relative(mass.volume, ideal, 1e-6, "volume vs exact integral");
    check_bounds(&shape, [-3.0, -3.0, 0.0], [3.0, 3.0, 20.0]);
}

#[test]
fn partial_internal_thread_leaves_a_plain_bore() {
    let base = tube(3.0, 5.0, 20.0);
    let shape = make_thread(
        &base,
        1.0,
        M6_DEPTH,
        Some(8.0),
        true,
        ThreadHand::Left,
        ThreadProfile::Iso,
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    let ideal = iso_internal_ideal(5.0, 3.0, 20.0, 1.0, M6_DEPTH, 8.0);
    assert_relative(mass.volume, ideal, 1e-6, "volume vs exact integral");
    check_bounds(&shape, [-5.0, -5.0, 0.0], [5.0, 5.0, 20.0]);
}

#[test]
fn square_partial_length_on_a_wall_seam_builds() {
    // Pitch 4 with wall corners at 3 and 5 (shifted by the profile phase);
    // this length used to land on a wall seam before the phase shift.
    let base = shaft(6.0, 10.0);
    for length in [3.0, 5.0, 7.0] {
        let shape = make_thread(
            &base,
            4.0,
            1.0,
            Some(length),
            false,
            ThreadHand::Right,
            ThreadProfile::Square,
        )
        .unwrap();
        validate(&shape).unwrap();
    }
    // Full length 9 is also a wall corner height for pitch 4.
    let base = shaft(6.0, 9.0);
    let shape = make_thread(
        &base,
        4.0,
        1.0,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Square,
    )
    .unwrap();
    validate(&shape).unwrap();
}

#[test]
fn thread_follows_an_arbitrary_axis_and_position() {
    let direction = Vec3::new(1.0, 2.0, 2.0);
    let at = Vec3::new(4.0, -3.0, 7.0);
    let base = make_cylinder(3.0, 10.0, at, direction).unwrap();
    let shape = make_thread(
        &base,
        1.0,
        M6_DEPTH,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_relative(
        mass.volume,
        252.778_068_872_453_67,
        1e-4,
        "volume vs FreeCAD",
    );
    let unit = direction.normalized().unwrap();
    let radius = 3.0;
    // Every vertex lies within radius of the axis and within the axial span.
    for vertex in shape.vertices() {
        let offset = vertex.point - at;
        let along = offset.dot(unit);
        assert!(
            (-1e-9..=10.0 + 1e-9).contains(&along),
            "vertex outside the axis span: {along}"
        );
        let across = (offset - unit * along).norm();
        assert!(
            across <= radius + 1e-9,
            "vertex outside the radius: {across}"
        );
    }
}

#[test]
fn thread_refuses_unsupported_bases_and_values() {
    let plain = shaft(3.0, 10.0);
    let hollow = tube(3.0, 5.0, 10.0);
    let internal_on_plain = make_thread(
        &plain,
        1.0,
        M6_DEPTH,
        None,
        true,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap_err();
    assert!(matches!(internal_on_plain, ShapeError::BadThread { .. }));
    let external_on_tube = make_thread(
        &hollow,
        1.0,
        M6_DEPTH,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap_err();
    assert!(matches!(external_on_tube, ShapeError::BadThread { .. }));
    let too_deep = make_thread(
        &plain,
        1.0,
        3.0,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap_err();
    assert!(matches!(too_deep, ShapeError::BadThread { .. }));
    let too_long = make_thread(
        &plain,
        1.0,
        M6_DEPTH,
        Some(12.0),
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap_err();
    assert!(matches!(too_long, ShapeError::BadThread { .. }));
    let mouth_too_wide = make_thread(
        &plain,
        1.0,
        1.0,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Iso,
    )
    .unwrap_err();
    assert!(matches!(mouth_too_wide, ShapeError::BadThread { .. }));
    let box_base = kern_topo::make_box(Vec3::new(1.0, 1.0, 1.0), Vec3::ZERO).unwrap();
    let bad_base = make_thread(
        &box_base,
        1.0,
        0.5,
        None,
        false,
        ThreadHand::Right,
        ThreadProfile::Square,
    )
    .unwrap_err();
    assert!(matches!(bad_base, ShapeError::UnsupportedFeature { .. }));
}
