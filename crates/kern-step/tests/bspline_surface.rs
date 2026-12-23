//! B-spline and NURBS surface faces: OCCT-written patches are read exactly,
//! measured exactly enough for the corpus tolerance, and written back without
//! approximating them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kern_step::{read, write};
use kern_topo::{Shape, measure};

fn corpus(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("evidence")
        .join("stepimport")
        .join("corpus")
        .join(format!("{name}.step"));
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn relative(got: f64, expected: f64) -> f64 {
    (got - expected).abs() / expected.abs().max(1e-12)
}

fn check_mass(shape: &Shape, volume: f64, area: f64, faces: usize, name: &str) {
    assert_eq!(shape.faces().len(), faces, "{name}: face count");
    let measured = measure(shape).unwrap();
    assert!(
        relative(measured.volume, volume) <= 1e-6,
        "{name}: volume {} expected {volume}",
        measured.volume
    );
    assert!(
        relative(measured.area, area) <= 1e-6,
        "{name}: area {} expected {area}",
        measured.area
    );
}

fn round_trip_and_check(name: &str, volume: f64, area: f64, faces: usize) -> (Shape, String) {
    let text = corpus(name);
    let shape = read(&text).unwrap();
    check_mass(&shape, volume, area, faces, name);

    let written = write(&shape).unwrap();
    let again = read(&written).unwrap();
    check_mass(&again, volume, area, faces, &format!("{name} after write"));
    let before = measure(&shape).unwrap();
    let after = measure(&again).unwrap();
    assert!(
        relative(after.volume, before.volume) <= 1e-7,
        "{name}: round-trip volume {} vs {}",
        after.volume,
        before.volume
    );
    assert!(
        relative(after.area, before.area) <= 1e-7,
        "{name}: round-trip area {} vs {}",
        after.area,
        before.area
    );
    assert!(
        before.center.distance(after.center) <= 1e-7 * (1.0 + before.center.norm()),
        "{name}: centre moved from {} to {}",
        before.center,
        after.center
    );
    (shape, written)
}

#[test]
fn a_loft_of_simple_b_spline_surfaces_round_trips() {
    // OCCT writes this loft's five walls as plain (non-rational) degree 6/8 by
    // degree 1 `B_SPLINE_SURFACE_WITH_KNOTS` patches.
    let (_, written) = round_trip_and_check(
        "x_loft_circle_square",
        715.217_072_114_968_2,
        454.945_332_371_362_8,
        7,
    );
    assert!(
        written.contains("B_SPLINE_SURFACE_WITH_KNOTS"),
        "plain B-spline surface record"
    );
}

#[test]
fn a_lift_sector_with_rational_patches_round_trips() {
    let (_, written) = round_trip_and_check(
        "x_plotter_wrist_lift_sector",
        10_844.955_600_070_523,
        4_383.855_318_796_358,
        55,
    );
    assert!(
        written.contains("RATIONAL_B_SPLINE_SURFACE"),
        "rational B-spline surface record"
    );
}

#[test]
fn a_wrist_carriage_with_a_rational_patch_round_trips() {
    round_trip_and_check(
        "x_plotter_wrist_wrist_carriage",
        45_577.555_809_671_365,
        21_302.145_584_632_573,
        234,
    );
}

#[test]
fn an_idler_bracket_with_rational_patches_round_trips() {
    round_trip_and_check(
        "x_plotter_y_idler_bracket",
        23_050.731_031_387_568,
        10_931.759_165_422_081,
        93,
    );
}

#[test]
fn a_revolved_spline_profile_is_written_as_a_surface_of_revolution() {
    // OCCT writes the wrist hub's two spline-revolved faces as
    // `SURFACE_OF_REVOLUTION` of a degree-6 Bezier profile. They are read as
    // exact rational NURBS patches and written back as surfaces of revolution
    // so OCCT sees the same exact surface kind it wrote.
    let (shape, written) = round_trip_and_check(
        "x_plotter_wrist_wrist_hub",
        4_374.899_696_858_235,
        2_145.589_722_464_103_5,
        38,
    );
    assert!(
        written.contains("SURFACE_OF_REVOLUTION"),
        "the revolved faces should be written as surfaces of revolution"
    );
    // Only the two revolved faces use B-spline-backed surfaces; no generic
    // B-spline surface record should replace them.
    let generic = written.matches("B_SPLINE_SURFACE").count();
    assert_eq!(generic, 0, "unexpected generic B-spline surface records");
    assert_eq!(shape.faces().len(), 38);
}
