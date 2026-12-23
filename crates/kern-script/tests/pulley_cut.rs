//! A set-screw hole cut across a V-groove pulley's outer cylinder.
//!
//! The hole's cylinder and the outer cylinder have perpendicular, intersecting
//! axes of unequal radius, so their intersection is two closed quartics. The
//! cut needs those quartics split where they meet the rim circles and the
//! cone, which means the curve/curve search must see the oval itself rather
//! than only its seam crossings. Before that the outer cylinder face could not
//! chain its boundary and the whole cut was refused with the vague
//! "this solid type is not supported yet".
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const V_PULLEY: &str = r#"
{
 "ops": [
  {"id": "p", "op": "revolve", "angle_deg": 360, "at": [0, 0, 0], "dir": [0, 0, 1],
   "polygon": [[2.5, 0, 0], [15, 0, 0], [15, 0, 1], [12, 0, 4],
               [15, 0, 7], [15, 0, 8], [2.5, 0, 8]], "line": 1},
  {"id": "set", "op": "hole", "base": "p", "diameter": 2,
   "at": [0, 15, 0.5], "dir": [0, -1, 0], "depth": 13, "line": 2}
 ],
 "result": "set"
}
"#;

const V_PULLEY_CYLINDER_CUT: &str = r#"
{
 "ops": [
  {"id": "b", "op": "revolve", "angle_deg": 360, "at": [0, 0, 0], "dir": [0, 0, 1],
   "polygon": [[2.5, 0, 0], [15, 0, 0], [15, 0, 1], [12, 0, 4],
               [15, 0, 7], [15, 0, 8], [2.5, 0, 8]], "line": 1},
  {"id": "p", "op": "cylinder", "radius": 1, "height": 13,
   "at": [0, 16, 0.5], "dir": [0, -1, 0], "line": 2},
  {"id": "u", "op": "cut", "base": "b", "tools": ["p"], "line": 3}
 ],
 "result": "u"
}
"#;

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-7,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_v_pulley_with_a_radial_setscrew_hole_builds() {
    let recipe = Recipe::parse(V_PULLEY).expect("the pulley recipe parses");
    let built = build_result(&recipe).expect("the pulley solid is built");
    let mass = measure(&built.shape).expect("the pulley measures");
    // OpenCASCADE 7.8.1 on the same recipe.
    assert_close(mass.volume, 4_674.521_832_635_991, "volume");
    assert_close(mass.area, 2_433.372_799_043_376, "area");
}

#[test]
fn a_cylinder_cut_across_the_v_pulley_builds() {
    let recipe = Recipe::parse(V_PULLEY_CYLINDER_CUT).expect("the pulley recipe parses");
    let built = build_result(&recipe).expect("the pulley solid is built");
    let mass = measure(&built.shape).expect("the pulley measures");
    // OpenCASCADE 7.8.1 on the same recipe.
    assert_close(mass.volume, 4_675.925_760_442_573, "volume");
    assert_close(mass.area, 2_436.822_920_813_278_4, "area");
}
