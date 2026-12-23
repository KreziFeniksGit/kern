//! Concave fillets, and a cut that meets a fillet.
//!
//! A concave edge is filled by its rounding instead of cut back, and a box
//! that crosses a fillet surface has to sew the two surfaces together. The
//! numbers below are the closed forms of the parts.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{Recipe, build_result};
use kern_topo::measure;

/// The L-shaped bracket of the real-parts set: a 40 x 25 x 4 foot with a
/// 4 x 25 x 30 wall on its left.
const L_BRACKET: &str = r#"
{
 "ops": [
  {"id": "l", "op": "prism",
   "polygon": [[0, 0, 0], [40, 0, 0], [40, 0, 4], [4, 0, 4], [4, 0, 30], [0, 0, 30]],
   "vector": [0, 25, 0], "line": 1},
  {"id": "f", "op": "fillet", "base": "l", "radius": 3,
   "edges": [{"near": [4, 12.5, 4]}], "line": 2}
 ],
 "result": "f"
}
"#;

/// The bracket with both of its corner roundings: the inner corner filled and
/// the outer bottom corner rounded back.
const ROUNDED_BRACKET: &str = r#"
{
 "ops": [
  {"id": "l", "op": "prism",
   "polygon": [[0, 0, 0], [40, 0, 0], [40, 0, 4], [4, 0, 4], [4, 0, 30], [0, 0, 30]],
   "vector": [0, 25, 0], "line": 1},
  {"id": "f", "op": "fillet", "base": "l", "radius": 3,
   "edges": [{"near": [4, 12.5, 4]}], "line": 2},
  {"id": "g", "op": "fillet", "base": "f", "radius": 5,
   "edges": [{"near": [0, 12.5, 0]}], "line": 3}
 ],
 "result": "g"
}
"#;

/// A box with two rounded vertical corners and a slot cut down the middle.
/// The slot's walls cross both fillet surfaces, so the cut has to split them.
const BOX_TWO_FILLETS_SLOT: &str = r#"
{
 "ops": [
  {"id": "b", "op": "box", "size": [40, 25, 30], "at": [0, 0, 0], "line": 1},
  {"id": "f1", "op": "fillet", "base": "b", "radius": 3,
   "edges": [{"near": [40, 0, 15]}], "line": 2},
  {"id": "f2", "op": "fillet", "base": "f1", "radius": 3,
   "edges": [{"near": [40, 25, 15]}], "line": 3},
  {"id": "t", "op": "box", "size": [4, 4, 40], "at": [18, 10, -1], "line": 4},
  {"id": "x", "op": "cut", "base": "f2", "tools": ["t"], "line": 5}
 ],
 "result": "x"
}
"#;

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect("the part is a valid closed solid")
}

fn assert_volume(built: &kern_script::BuiltShape, volume: f64) {
    let mass = measure(&built.shape).expect("the part measures");
    assert!(
        (mass.volume - volume).abs() / volume <= 1e-9,
        "volume {} vs {}",
        mass.volume,
        volume
    );
}

#[test]
fn a_concave_corner_is_filled_by_its_fillet() {
    // The rounding of a reflex edge adds the part of the r x r square that lies
    // outside the quarter circle: `r^2 (1 - pi/4)` over the edge's length.
    let built = build(L_BRACKET);
    let volume = 40.0 * 4.0 * 25.0 + 4.0 * 26.0 * 25.0 + 9.0 * (1.0 - PI / 4.0) * 25.0;
    assert_volume(&built, volume);
}

#[test]
fn a_concave_and_a_convex_rounding_meet_on_one_part() {
    // The inner corner adds and the outer corner removes a quarter square over
    // 25 mm of edge.
    let built = build(ROUNDED_BRACKET);
    let volume = 40.0 * 4.0 * 25.0 + 4.0 * 26.0 * 25.0 + 9.0 * (1.0 - PI / 4.0) * 25.0
        - 25.0 * (1.0 - PI / 4.0) * 25.0;
    assert_volume(&built, volume);
}

#[test]
fn a_slot_through_two_fillets_closes() {
    // Two rounded corners, each cutting `r^2 (1 - pi/4)` over the full height,
    // then a 4 x 4 slot through the box.
    let built = build(BOX_TWO_FILLETS_SLOT);
    let volume = 40.0 * 25.0 * 30.0 - 2.0 * 9.0 * (1.0 - PI / 4.0) * 30.0 - 4.0 * 4.0 * 30.0;
    assert_volume(&built, volume);
}
