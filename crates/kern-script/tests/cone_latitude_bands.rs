//! Regression tests for cones whose kept face is bounded by several latitude
//! circles (round-26 item 3, museum recipe `s3_0349`) and for the outer-wire
//! order of a two-circle cone face when the cone narrows upward.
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

/// Museum recipe `evidence/fuzz/seed3/recipes/s3_0349.json`: a cone fused to
/// a coaxial torus, cut by one coaxial sphere and intersected with a second
/// one. Its cone face is bounded by more than two latitude circles; the
/// coaxial solids leave one material band on the upper part of the cone.
/// Baseline commit `7f2996e` measures volume 4.604033282962108 and area
/// 45.94956997490487.
const S3_0349: &str = r#"{
 "ops": [
  {"id": "a", "op": "cone", "radius1": 4.9277, "radius2": 2.7979, "height": 4.3751,
   "at": [0.0, 0.0, -2.18755], "dir": [0.0, 0.0, 1.0]},
  {"id": "b", "op": "torus", "radius1": 4.7947, "radius2": 1.6046,
   "at": [0.0, 0.0, 0.0], "dir": [0.0, 0.0, 1.0]},
  {"id": "c", "op": "sphere", "radius": 3.3293, "at": [0.0, 0.0, -0.55717]},
  {"id": "d", "op": "sphere", "radius": 2.8002, "at": [0.0, 0.0, 1.10748]},
  {"id": "t1", "op": "fuse", "base": "a", "tools": ["b"]},
  {"id": "t2", "op": "cut", "base": "t1", "tools": ["c"]},
  {"id": "t3", "op": "common", "base": "t2", "tools": ["d"]}
 ],
 "result": "t3"
}"#;

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect("the part builds")
}

fn assert_mass(built: &kern_script::BuiltShape, volume: f64, area: f64, tol: f64) {
    validate(&built.shape).expect("the part is a valid closed solid");
    assert_eq!(built.shape.solid_count(), 1, "one solid");
    let mass = measure(&built.shape).expect("the part measures");
    let volume_error = (mass.volume - volume).abs() / volume;
    assert!(
        volume_error <= tol,
        "volume {} should be {volume} (relative error {volume_error:e})",
        mass.volume
    );
    let area_error = (mass.area - area).abs() / area;
    assert!(
        area_error <= tol,
        "area {} should be {area} (relative error {area_error:e})",
        mass.area
    );
}

#[test]
fn a_cone_bounded_by_more_than_two_latitude_circles_builds_its_kept_band() {
    let built = build(S3_0349);
    assert_mass(&built, 4.604033282962108, 45.94956997490487, 1e-10);
}

#[test]
fn a_frustum_cut_from_a_narrowing_cone_keeps_the_wider_circle_as_outer() {
    // A cone radius 5 at z=0 narrowing to radius 2 at z=6, cut flat at z=4
    // where its radius is 3. The two-circle cone face is rebuilt by the
    // boolean; its bottom rim is the wider circle even though its `v` is 0
    // and the narrowing cone's radius falls with `v`.
    let built = build(
        r#"{
 "ops": [
  {"id": "c", "op": "cone", "radius1": 5, "radius2": 2, "height": 6, "at": [0, 0, 0]},
  {"id": "b", "op": "box", "size": [20, 20, 10], "at": [-10, -10, 4]},
  {"id": "f", "op": "cut", "base": "c", "tools": ["b"]}
 ],
 "result": "f"
}"#,
    );
    let volume = std::f64::consts::PI * 4.0 / 3.0 * (25.0 + 15.0 + 9.0);
    let slant = 20.0_f64.sqrt();
    let area = std::f64::consts::PI * (8.0 * slant + 25.0 + 9.0);
    assert_mass(&built, volume, area, 1e-12);
}
