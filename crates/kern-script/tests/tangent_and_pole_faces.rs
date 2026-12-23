//! Regression: a ball tangent to two box faces, a cylinder tangent to two box
//! faces, and a STEP solid whose spherical corner patches have a pole vertex
//! at their boundary.
//!
//! - `evidence/round3/recipes/sphere_03.json`: box 20 x 20 x 10 minus a sphere
//!   r 5 centred on the x = 0 face and tangent to the top and bottom faces.
//!   The result is one valid solid of volume `4000 - 250 pi / 3` and area
//!   `1600 + 25 pi`.
//! - `evidence/round3/recipes/tan_08.json`: box 20 x 20 x 5 minus a cylinder
//!   r 3 spanning its full height and tangent to the x = 0 and y = 0 faces.
//!   The tangent lines pinch the corner off, so the result is two valid
//!   solids (the small corner sliver `5 * (9 - 9 pi / 4)` and the rest; the
//!   same two solids FreeCAD reports) with total volume `2000 - 45 pi` and
//!   area `1200 + 12 pi`.
//! - `evidence/round4/recipes/im4_12.json`: the imported `wrist_shelf.step`
//!   cut by a box away from its four corner spheres. Rebuilding the spherical
//!   octant faces used to unwrap the longitude at a pole into the wrong chart
//!   branch, turning one octant into a complement domain that failed the
//!   boundary check. The rebuilt corner faces must keep their small trimmed
//!   octant patch instead, and the cut matches FreeCAD 1.1.4 (OCCT 7.8.1):
//!   volume 6430.365626926296, area 4602.169922265214, bbox
//!   [-37, -21, 0] .. [37, 5, 14].
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_script::{Recipe, build_result};
use kern_topo::{Shape, mass_properties, validate_topology};

const SPHERE_03: &str = r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [20, 20, 10], "line": 1},
  {"id": "s", "op": "sphere", "radius": 5, "at": [0, 10, 5], "line": 2},
  {"id": "u", "op": "cut", "base": "b", "tools": ["s"], "line": 3}
 ],
 "result": "u"
}
"#;

const TAN_08: &str = r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [20, 20, 5], "line": 1},
  {"id": "h", "op": "cylinder", "radius": 3, "height": 7, "at": [3, 3, -1], "line": 2},
  {"id": "u", "op": "cut", "base": "b", "tools": ["h"], "line": 3}
 ],
 "result": "u"
}
"#;

fn build(text: &str) -> Shape {
    let recipe = Recipe::parse(text).expect("the recipe parses");
    build_result(&recipe).expect("the recipe builds").shape
}

fn close(actual: f64, expected: f64, what: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= 1e-7 * scale,
        "{what}: got {actual}, expected {expected}"
    );
}

fn check_solid(shape: &Shape, volume: f64, area: f64) {
    assert_eq!(shape.solids().len(), 1, "one solid");
    validate_topology(shape).expect("a valid closed solid");
    let mass = mass_properties(shape).expect("mass properties");
    close(mass.volume, volume, "volume");
    close(mass.area, area, "area");
}

#[test]
fn sphere_tangent_to_two_box_faces_is_a_valid_solid() {
    let shape = build(SPHERE_03);
    check_solid(&shape, 4000.0 - 250.0 * PI / 3.0, 1600.0 + 25.0 * PI);
}

#[test]
fn cylinder_tangent_to_two_box_faces_is_two_valid_solids() {
    let shape = build(TAN_08);
    assert_eq!(shape.solids().len(), 2, "corner sliver and the rest");
    validate_topology(&shape).expect("a valid closed shape");
    let mass = mass_properties(&shape).expect("mass properties");
    close(mass.volume, 2000.0 - 45.0 * PI, "volume");
    close(mass.area, 1200.0 + 12.0 * PI, "area");
    let mut solids: Vec<f64> = shape
        .solids()
        .iter()
        .map(|solid| kern_topo::solid_volume(&shape, solid).expect("solid volume"))
        .collect();
    solids.sort_by(f64::total_cmp);
    close(solids[0], 45.0 - 45.0 * PI / 4.0, "corner sliver volume");
    close(solids[1], 1955.0 - 135.0 * PI / 4.0, "rest volume");
}

#[test]
fn step_sphere_pole_patches_survive_an_unrelated_cut() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let path = format!("{root}/evidence/round4/parts/wrist_shelf.step").replace('\\', "/");
    let text = format!(
        r#"{{
 "ops": [
  {{"id": "p", "op": "import", "path": "{path}", "line": 1}},
  {{"id": "c", "op": "box", "size": [80, 25, 20], "at": [-40, 5, -2], "line": 2}},
  {{"id": "u", "op": "cut", "base": "p", "tools": ["c"], "line": 3}}
 ],
 "result": "u"
}}"#
    );
    let shape = build(&text);
    check_solid(&shape, 6430.365626926296, 4602.169922265214);
    let (low, high) = kern_topo::bounds(&shape).expect("bounds");
    let expected_low = Vec3::new(-37.0, -21.0, 0.0);
    let expected_high = Vec3::new(37.0, 5.0, 14.0);
    for (actual, expected) in [(low, expected_low), (high, expected_high)] {
        assert!(
            actual.distance(expected) <= 1e-9,
            "bbox corner: got {actual:?}, expected {expected:?}"
        );
    }
}
