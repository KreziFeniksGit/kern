//! Regression tests for the tiny-feature and far-origin suites
//! (`evidence/tiny_features`, `evidence/far_origin`).
//!
//! * 0.05 mm diameter holes and 0.1 mm chamfers on a micro orifice plate,
//!   including the same plate translated to 1e4 mm.
//! * 0.05 mm radial holes and 0.1 mm rim chamfers on a tiny nozzle ring.
//! * A tee of cylinders with a cross hole and a notch cut at coordinates
//!   around 1e4 mm, where mass integrals about the world origin used to lose
//!   their inertia digits to cancellation.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect("the part is a valid closed solid")
}

fn assert_properties(built: &kern_script::BuiltShape, volume: f64, area: f64, tolerance: f64) {
    validate(&built.shape).expect("the part is a valid closed solid");
    let mass = measure(&built.shape).expect("the part measures");
    let volume_error = (mass.volume - volume).abs() / volume;
    assert!(
        volume_error <= tolerance,
        "volume {} should be {volume} (relative error {volume_error:e})",
        mass.volume
    );
    let area_error = (mass.area - area).abs() / area;
    assert!(
        area_error <= tolerance,
        "area {} should be {area} (relative error {area_error:e})",
        mass.area
    );
}

const T01_MICRO_ORIFICE_PLATE: &str = r#"{
 "ops": [
  {"id": "plate", "op": "box", "size": [12, 8, 2], "at": [0, 0, 0]},
  {"id": "orifices", "op": "hole", "base": "plate", "diameter": 0.05,
   "face": [6, 4, 2],
   "positions": [[2, 2, 2], [6, 2, 2], [10, 2, 2],
                 [2, 6, 2], [6, 6, 2], [10, 6, 2]]},
  {"id": "edge", "op": "chamfer", "base": "orifices", "distance": 0.1,
   "edges": [{"near": [6, 0, 2]}, {"near": [12, 4, 2]},
             {"near": [6, 8, 2]}, {"near": [0, 4, 2]}]}
 ],
 "result": "edge"
}"#;

#[test]
fn tiny_orifice_plate_cuts_half_tenth_holes_and_chamfers() {
    let built = build(T01_MICRO_ORIFICE_PLATE);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // FreeCAD reference, exact agreement (see evidence/tiny_features).
    assert_properties(&built, 191.77777138843138, 271.5016793542494, 1e-9);
}

#[test]
fn tiny_orifice_plate_far_from_the_origin_keeps_its_mass_properties() {
    let shifted = T01_MICRO_ORIFICE_PLATE
        .replace("[0, 0, 0]", "[10000, -10000, 10000]")
        .replace("[6, 4, 2]", "[10006, -9996, 10002]")
        .replace(
            "[[2, 2, 2], [6, 2, 2], [10, 2, 2],\n                 [2, 6, 2], [6, 6, 2], [10, 6, 2]]",
            "[[10002, -9998, 10002], [10006, -9998, 10002], [10010, -9998, 10002],\n                 [10002, -9994, 10002], [10006, -9994, 10002], [10010, -9994, 10002]]",
        )
        .replace("[6, 0, 2]", "[10006, -10000, 10002]")
        .replace("[12, 4, 2]", "[10012, -9996, 10002]")
        .replace("[6, 8, 2]", "[10006, -9992, 10002]")
        .replace("[0, 4, 2]", "[10000, -9996, 10002]");
    let built = build(&shifted);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    assert_properties(&built, 191.77777138843138, 271.5016793542494, 1e-9);
    let mass = measure(&built.shape).expect("the far micro plate measures");
    assert!((mass.center.x - 10006.0).abs() < 1e-7, "{}", mass.center.x);
    assert!((mass.center.y + 9996.0).abs() < 1e-7, "{}", mass.center.y);
    assert!(
        (mass.center.z - 10000.9989986674058).abs() < 1e-7,
        "{}",
        mass.center.z
    );
    // Central inertia is translation invariant.
    let want = [1085.4180396013007, 2363.3141599686214, 3321.119756111664];
    for (got, expected) in mass.inertia.iter().zip(want) {
        assert!(
            (got - expected).abs() <= 1e-8 * expected,
            "{got} vs {expected}"
        );
    }
}

const T18_TINY_NOZZLE_RING: &str = r#"{
 "ops": [
  {"id": "outer", "op": "cylinder", "radius": 4, "height": 3, "at": [0, 0, 0]},
  {"id": "inner", "op": "cylinder", "radius": 2, "height": 4, "at": [0, 0, -0.5]},
  {"id": "ring", "op": "cut", "base": "outer", "tools": ["inner"]},
  {"id": "radial_x", "op": "hole", "base": "ring", "diameter": 0.05,
   "at": [4, 0, 1.5], "dir": [-1, 0, 0]},
  {"id": "radial_y", "op": "hole", "base": "radial_x", "diameter": 0.05,
   "at": [0, 4, 1.5], "dir": [0, -1, 0]},
  {"id": "rims", "op": "chamfer", "base": "radial_y", "distance": 0.1,
   "edges": [{"near": [0, 4, 3]}, {"near": [0, 2, 3]}]}
 ],
 "result": "rims"
}"#;

#[test]
fn tiny_nozzle_ring_cuts_radial_micro_holes_and_chamfers_its_rims() {
    let built = build(T18_TINY_NOZZLE_RING);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // FreeCAD reference agrees within 3.6e-7 relative; pin ker's exact values.
    assert_properties(&built, 112.89313185335071, 187.52814982393758, 1e-9);
}

const FAR_M29_T_Y_CYL: &str = r#"{
 "ops": [
  {"id": "c1", "op": "cylinder", "radius": 6, "height": 50,
   "at": [9988.5, 10000, -10059.25], "dir": [1, 0, 0]},
  {"id": "c2", "op": "cylinder", "radius": 5, "height": 40,
   "at": [10013.5, 10000, -10079.25], "dir": [0, 0, 1]},
  {"id": "fused", "op": "fuse", "base": "c1", "tools": ["c2"]},
  {"id": "hy", "op": "cylinder", "radius": 3, "height": 50,
   "at": [10013.5, 9975, -10059.25], "dir": [0, 1, 0]},
  {"id": "notch", "op": "box", "size": [10, 8, 8],
   "at": [10023.5, 10000, -10059.25]},
  {"id": "body", "op": "cut", "base": "fused", "tools": ["hy", "notch"]}
 ],
 "result": "body"
}"#;

#[test]
fn a_far_origin_tee_of_cylinders_keeps_its_volume_and_central_inertia() {
    let built = build(FAR_M29_T_Y_CYL);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // Original m29 reference translated by [10013.5, 10000, -10059.25].
    assert_properties(&built, 7334.134326511292, 3284.5500300566096, 1e-7);
    let mass = measure(&built.shape).expect("the far tee measures");
    let want_center = [10012.921724515318, 9999.901828904687, -10059.348171095313];
    let got_center = [mass.center.x, mass.center.y, mass.center.z];
    for (got, expected) in got_center.iter().zip(want_center) {
        assert!((got - expected).abs() < 1e-7, "{got} vs {expected}");
    }
    let want_inertia = [
        517296.71185522946,
        1580837.459443628,
        1182533.266169908,
        11216.358349156277,
        11216.358348970814,
        1690.6831886254843,
    ];
    for (got, expected) in mass.inertia.iter().zip(want_inertia) {
        assert!(
            (got - expected).abs() <= 1e-7 * expected.max(1.0),
            "{got} vs {expected}"
        );
    }
}

const T10_FAR_MINI_FLANGE: &str = r#"{
 "ops": [
  {"id": "flange", "op": "cylinder", "radius": 6, "height": 1, "at": [-10022.5, 10070, 10023.75]},
  {"id": "hub", "op": "cylinder", "radius": 2, "height": 3, "at": [-10022.5, 10070, 10024.75]},
  {"id": "fused", "op": "fuse", "base": "flange", "tools": ["hub"]},
  {"id": "bolts", "op": "hole", "base": "fused", "diameter": 0.05,
   "face": [-10018.5, 10070, 10024.75], "dir": [0, 0, -1],
   "positions": [[-10018.5, 10070, 10024.75], [-10026.5, 10070, 10024.75],
                 [-10022.5, 10074, 10024.75], [-10022.5, 10066, 10024.75]]},
  {"id": "bore", "op": "hole", "base": "bolts", "diameter": 0.4,
   "at": [-10022.5, 10070, 10027.75], "dir": [0, 0, -1]},
  {"id": "edge", "op": "chamfer", "base": "bore", "distance": 0.1,
   "edges": [{"near": [-10022.5, 10076, 10024.75]}]}
 ],
 "result": "edge"
}"#;

#[test]
fn a_far_origin_mini_flange_with_micro_bolts_and_a_rim_chamfer_measures_right() {
    let built = build(T10_FAR_MINI_FLANGE);
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    // FreeCAD reference for t10 translated by [-10022.5, 10070, 10023.75].
    assert_properties(&built, 150.09849020443752, 304.7593503998556, 1e-7);
    let mass = measure(&built.shape).expect("the far mini flange measures");
    let got_center = [mass.center.x, mass.center.y, mass.center.z];
    let want_center = [-10022.5, 10070.0, 10024.746719015443];
    for (got, expected) in got_center.iter().zip(want_center) {
        assert!((got - expected).abs() < 1e-7, "{got} vs {expected}");
    }
    let want_inertia = [1201.7894701313128, 1201.7894701312896, 2104.34086182292];
    for (got, expected) in mass.inertia.iter().zip(want_inertia) {
        assert!(
            (got - expected).abs() <= 1e-6 * expected,
            "{got} vs {expected}"
        );
    }
}
