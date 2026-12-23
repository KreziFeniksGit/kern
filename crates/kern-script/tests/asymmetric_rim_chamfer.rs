//! Regression: an asymmetric chamfer on a closed tangent rim.
//!
//! A rounded-corner plate has a top outer rim made of straight edges joined
//! tangentially to corner arcs.  The recipe chamfers one straight edge with
//! `distance` along the reference (top) face and `distance2` down the wall.
//! The rim builder used to require one distance on both faces and refused
//! every two-distance chamfer on a tangent chain; it now passes the two
//! distances through to the plane strip and the cone strip.
//!
//! Reference: FreeCAD 1.1.4 / OCCT 7.8.1 built the same recipe with
//! `Shape.makeChamfer(0.252, 0.36, edge)` and reported volume
//! 5907.3149793752955 and area 3536.466011617379 (the other assignment of
//! the two distances is 5907.3252395655745 / 3536.5245612024682).
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const ROUNDED_PLATE_CHAMFER: &str = r#"{
 "ops": [
  {"id": "plate", "op": "box", "size": [50, 30, 4], "at": [0, 0, 0], "line": 1},
  {"id": "part", "op": "fillet", "base": "plate", "radius": 5,
   "edges": [
    {"near": [0, 0, 2]}, {"near": [50, 0, 2]},
    {"near": [50, 30, 2]}, {"near": [0, 30, 2]}
   ], "line": 2},
  {"id": "blend", "op": "chamfer", "base": "part",
   "edges": [{"near": [25, 0, 4], "reference": [18.292431, 20.000502, 4]}],
   "distance": 0.252, "distance2": 0.36, "line": 3}
 ],
 "result": "blend"
}"#;

#[test]
fn a_two_distance_chamfer_on_a_tangent_rim_matches_freecad() {
    let recipe = Recipe::parse(ROUNDED_PLATE_CHAMFER).expect("the chamfer recipe parses");
    let built = build_result(&recipe).expect("the asymmetric rim chamfer builds");
    let mass = measure(&built.shape).expect("the asymmetric rim chamfer measures");
    let volume = 5907.3149793752955;
    let area = 3536.466011617379;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-11,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-11,
        "area {} vs {area}",
        mass.area
    );
}
