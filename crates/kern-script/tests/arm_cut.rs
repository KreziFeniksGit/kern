//! Cutting a box notch and a pin hole out of an imported STEP arm.
//!
//! The arm has fillet tori whose boundary curves are tangent seams, and a
//! notch plane cuts through the tori and the slot-end cylinder. The STEP file
//! lists some face loops with the hole first, so containment has to trust each
//! loop's own outer flag; torus loops can also sit in a negative chart turn.
//! Before those fixes the cut refused or produced an unclosed shell.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

fn arm_recipe() -> String {
    let path = format!(
        "{}/tests/data/wrist_arm_bottom.step",
        env!("CARGO_MANIFEST_DIR")
    )
    .replace('\\', "/");
    format!(
        r#"{{
 "ops": [
  {{"id": "arm", "op": "import", "path": "{path}", "line": 1}},
  {{"id": "pin", "op": "cylinder", "radius": 1.5, "height": 10,
   "at": [20, 0, -1], "line": 2}},
  {{"id": "notch", "op": "box", "size": [8, 4, 10],
   "at": [-30, -2, -1], "line": 3}},
  {{"id": "cut", "op": "cut", "base": "arm", "tools": ["pin", "notch"], "line": 4}}
 ],
 "result": "cut"
}}"#
    )
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-7,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_notch_and_pin_cut_through_the_imported_arm_builds() {
    let recipe = Recipe::parse(&arm_recipe()).expect("the arm recipe parses");
    let built = build_result(&recipe).expect("the arm cut is built");
    let mass = measure(&built.shape).expect("the cut arm measures");
    // OpenCASCADE 7.8.1 on the same recipe.
    assert_close(mass.volume, 6_121.965_084_730_743, "volume");
    assert_close(mass.area, 4_230.273_168_442_445, "area");
}

#[test]
fn a_pin_inside_the_slot_void_removes_nothing() {
    let path = format!(
        "{}/tests/data/wrist_arm_bottom.step",
        env!("CARGO_MANIFEST_DIR")
    )
    .replace('\\', "/");
    let text = format!(
        r#"{{
 "ops": [
  {{"id": "arm", "op": "import", "path": "{path}", "line": 1}},
  {{"id": "pin", "op": "cylinder", "radius": 1.5, "height": 10,
   "at": [20, 0, -1], "line": 2}},
  {{"id": "cut", "op": "cut", "base": "arm", "tools": ["pin"], "line": 3}}
 ],
 "result": "cut"
}}"#
    );
    let recipe = Recipe::parse(&text).expect("the pin recipe parses");
    let built = build_result(&recipe).expect("the pin cut is built");
    let mass = measure(&built.shape).expect("the cut arm measures");
    // The pin lies wholly in the open slot, so the arm is unchanged.
    assert_close(mass.volume, 6_309.740_817_993_858, "volume");
    assert_close(mass.area, 4_188.112_925_437_987, "area");
}
