//! Regression: an off-axis sphere cutting a torus and the trimmed band it leaves.
//!
//! The torus-sphere reach test measured the far side of the torus centre
//! circle with the near-side distance plus the tube radius. For a sphere whose
//! centre is off the torus axis and whose radius reaches past the near side of
//! the circle but not past the far side, the prefilter wrongly reported that
//! the surfaces miss, so the intersection curves were never traced and the
//! boolean kept the wrong torus and sphere patches.
//!
//! Once those curves are traced, cutting a torus that is also clipped by a box
//! plane leaves a tube-winding band with a contractible hole from the plane.
//! The ribbon's chart cut was taken at the first vertex of one winding loop,
//! which can pass through the hole and make the hole impossible to place in
//! the ribbon's one-turn window; the cut now goes in the widest gap between the
//! holes' winding coordinates.
//!
//! Expected volumes and areas are FreeCAD's BRep mass properties; the first
//! case's volume also matches a direct torus-chart quadrature to 5e-11
//! relative. The check below allows 1e-5 relative.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{BuiltShape, Recipe, build_result};
use kern_topo::{measure, validate};

const TORUS_SPHERE_COMMON: &str = r#"{
  "ops": [
    {"id": "t", "op": "torus", "radius1": 3, "radius2": 1, "at": [0, 0, 0], "dir": [0, 0, 1]},
    {"id": "s", "op": "sphere", "radius": 2.5, "at": [3, 0, 0]},
    {"id": "part", "op": "common", "base": "t", "tools": ["s"]}
  ],
  "result": "part"
}"#;

const CYLINDER_TORUS_SPHERE: &str = r#"{
  "ops": [
    {"id": "base", "op": "cylinder", "radius": 12.9439, "height": 35.381, "at": [0, 0, -17.6905], "dir": [0, 0, 1]},
    {"id": "o2", "op": "box", "size": [13.6929, 22.5278, 13.4183], "at": [-10.76965, -13.573, -11.44945]},
    {"id": "o3", "op": "fuse", "base": "base", "tools": ["o2"]},
    {"id": "o4", "op": "torus", "radius1": 9.0933, "radius2": 3.7618, "at": [5.7716, -0.7509, -1.9653], "dir": [0, 0, 1]},
    {"id": "o5", "op": "common", "base": "o3", "tools": ["o4"]},
    {"id": "o6", "op": "sphere", "radius": 10.9698, "at": [-4.0329, 0.2821, -4.3014]},
    {"id": "part", "op": "common", "base": "o5", "tools": ["o6"]}
  ],
  "result": "part"
}"#;

const BOX_SPHERE_TORUS: &str = r#"{
  "ops": [
    {"id": "base", "op": "box", "size": [29.1233, 31.7969, 27.1601], "at": [-14.56165, -15.89845, -13.58005]},
    {"id": "o4", "op": "sphere", "radius": 9.8546, "at": [-7.3329, -0.8403, -3.3947]},
    {"id": "c1", "op": "cut", "base": "base", "tools": ["o4"]},
    {"id": "o6", "op": "torus", "radius1": 8.2249, "radius2": 3.4751, "at": [0.9099, 6.6041, -2.4602], "dir": [0, 0, 1]},
    {"id": "part", "op": "cut", "base": "c1", "tools": ["o6"]}
  ],
  "result": "part"
}"#;

const BOX_CYLINDER_SPHERE_TORUS_CHAIN: &str = r#"{
  "ops": [
    {"id": "base", "op": "box", "size": [29.1233, 31.7969, 27.1601], "at": [-14.56165, -15.89845, -13.58005]},
    {"id": "o2", "op": "cylinder", "radius": 3.7966, "height": 37.4728, "at": [-4.9536, 2.9613, -25.3375], "dir": [0, 0, 1]},
    {"id": "o3", "op": "cut", "base": "base", "tools": ["o2"]},
    {"id": "o4", "op": "sphere", "radius": 9.8546, "at": [-7.3329, -0.8403, -3.3947]},
    {"id": "o5", "op": "cut", "base": "o3", "tools": ["o4"]},
    {"id": "o6", "op": "torus", "radius1": 8.2249, "radius2": 3.4751, "at": [0.9099, 6.6041, -2.4602], "dir": [0, 0, 1]},
    {"id": "o7", "op": "cut", "base": "o5", "tools": ["o6"]},
    {"id": "o8", "op": "sphere", "radius": 8.1122, "at": [-6.8816, 1.5859, -3.8663]},
    {"id": "part", "op": "cut", "base": "o7", "tools": ["o8"]}
  ],
  "result": "part"
}"#;

const CYLINDER_TORUS_SPHERE_FUSE_CHAIN: &str = r#"{
  "ops": [
    {"id": "base", "op": "cylinder", "radius": 12.9439, "height": 35.381, "at": [0, 0, -17.6905], "dir": [0, 0, 1]},
    {"id": "o2", "op": "box", "size": [13.6929, 22.5278, 13.4183], "at": [-10.76965, -13.573, -11.44945]},
    {"id": "o3", "op": "fuse", "base": "base", "tools": ["o2"]},
    {"id": "o4", "op": "torus", "radius1": 9.0933, "radius2": 3.7618, "at": [5.7716, -0.7509, -1.9653], "dir": [0, 0, 1]},
    {"id": "o5", "op": "common", "base": "o3", "tools": ["o4"]},
    {"id": "o6", "op": "sphere", "radius": 10.9698, "at": [-4.0329, 0.2821, -4.3014]},
    {"id": "o7", "op": "common", "base": "o5", "tools": ["o6"]},
    {"id": "o8", "op": "box", "size": [20.0013, 23.1664, 19.1402], "at": [-13.44015, -8.8833, -12.2667]},
    {"id": "part", "op": "fuse", "base": "o7", "tools": ["o8"]}
  ],
  "result": "part"
}"#;

fn build(source: &str) -> BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let built = build_result(&recipe).expect("the part builds");
    validate(&built.shape).expect("the part is a valid closed solid");
    assert_eq!(built.shape.solid_count(), 1, "the part is one solid");
    built
}

fn check(source: &str, volume: f64, area: f64) {
    let built = build(source);
    let mass = measure(&built.shape).expect("the part measures");
    assert!(
        (mass.volume - volume).abs() <= 1e-5 * volume,
        "volume {} should be {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-5 * area,
        "area {} should be {area}",
        mass.area
    );
}

#[test]
fn off_axis_sphere_cutting_torus_builds() {
    check(TORUS_SPHERE_COMMON, 15.4489690936, 36.4995073870);
}

#[test]
fn torus_cylinder_common_then_sphere_common_builds() {
    check(CYLINDER_TORUS_SPHERE, 932.45849155, 583.90548010);
}

#[test]
fn box_sphere_cut_then_torus_cut_builds() {
    check(BOX_SPHERE_TORUS, 20091.95064586, 6609.52052043);
}

#[test]
fn box_cylinder_sphere_torus_chain_builds() {
    check(
        BOX_CYLINDER_SPHERE_TORUS_CHAIN,
        19640.99735117,
        6743.41620232,
    );
}

#[test]
fn cylinder_torus_sphere_fuse_chain_builds() {
    check(
        CYLINDER_TORUS_SPHERE_FUSE_CHAIN,
        8892.31731338,
        2588.11600002,
    );
}
