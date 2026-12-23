//! Regression: fuzz seed 10 sphere cuts/fuses/commons whose sphere patch
//! carries one winding graph loop plus contractible boundary loops.
//!
//! These are the `s10_0012`, `s10_0068` and `s10_2221` recipes: an oblique
//! torus meets a sphere, leaving a sphere face bounded by a graph loop that
//! winds once about a pole, a latitude circle and ordinary contractible loops.
//! The sphere patch is now split into the bands between the winding graph and
//! the latitude circles, with the ordinary loops kept as holes or islands in
//! the cell that contains them. The band mass integrates the exact chart
//! boundary, so volume and area match the FreeCAD reference within the fuzz
//! tolerance of 1e-6 relative.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use kern_script::{BuiltShape, Recipe, build_result};
use kern_topo::{measure, validate};

fn check(source: &str, volume: f64, area: f64) -> BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let built = build_result(&recipe).expect("the part builds");
    validate(&built.shape).expect("the part is a valid closed solid");
    assert_eq!(built.shape.solid_count(), 1, "the part is one solid");
    let mass = measure(&built.shape).expect("the part measures");
    assert!(
        (mass.volume - volume).abs() <= 1e-6 * volume,
        "volume {} should be {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-6 * area,
        "area {} should be {area}",
        mass.area
    );
    built
}

#[test]
fn sphere_cut_by_oblique_torus_builds_its_winding_band() {
    check(
        r#"{"ops": [
            {"id": "body", "op": "sphere", "radius": 15.837, "at": [0, 0, 0]},
            {"id": "tool", "op": "torus", "radius1": 12.2664, "radius2": 3.6744, "at": [0, 0, 0], "dir": [-0.102888746, 0.599286355, 0.793895314]},
            {"id": "o3", "op": "cut", "base": "body", "tools": ["tool"]}
        ], "result": "o3"}"#,
        13382.861464207763,
        4535.961409995057,
    );
}

#[test]
fn sphere_fused_with_oblique_torus_keeps_both_bands() {
    check(
        r#"{"ops": [
            {"id": "body", "op": "sphere", "radius": 12.5355, "at": [0, 0, 0]},
            {"id": "tool", "op": "torus", "radius1": 8.9167, "radius2": 4.0497, "at": [0, 0, 0], "dir": [0.391298393, 0.207139043, 0.896648752]},
            {"id": "o3", "op": "fuse", "base": "body", "tools": ["tool"]}
        ], "result": "o3"}"#,
        8351.583669503814,
        1999.2896795008453,
    );
}

#[test]
fn sphere_common_with_oblique_torus_builds_the_band_between() {
    check(
        r#"{"ops": [
            {"id": "body", "op": "sphere", "radius": 12.7845, "at": [0, 0, 0]},
            {"id": "tool", "op": "torus", "radius1": 11.7237, "radius2": 2.7866, "at": [0, 0, 0], "dir": [-0.448980487, 0.154622273, 0.880061632]},
            {"id": "o3", "op": "common", "base": "body", "tools": ["tool"]}
        ], "result": "o3"}"#,
        1213.537143186761,
        1097.1622837927302,
    );
}
