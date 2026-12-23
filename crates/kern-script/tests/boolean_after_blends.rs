//! Regression: booleans after fillets whose blend surfaces meet the tool.
//!
//! The six recipes below are from the 100-case suite in
//! `evidence/blend_boolean/cases.json`. Before the fixes in `csg.rs` and
//! `region.rs` they were refused as invalid solids:
//!
//! - five fuses/commons of a filleted cylinder with a box produced a planar
//!   face whose outer wire and hole wire shared a chord edge, first as a
//!   zero-area face and then as touching wires; and
//! - the cut of a filleted box by a sphere produced a sphere loop with two
//!   neighbouring samples at the same azimuth, which was mistaken for a chart
//!   seam and left the face area unbounded.
//!
//! The volumes and areas are the FreeCAD 1.1.4 references in
//! `evidence/blend_boolean/refs.json`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

fn check(source: &str, volume: f64, area: f64) {
    let recipe = Recipe::parse(source).expect("the boolean-after-blend recipe parses");
    let built = build_result(&recipe).expect("the boolean-after-blend part is a valid solid");
    let mass = measure(&built.shape).expect("the boolean-after-blend part measures");
    let dv = (mass.volume - volume).abs() / volume.abs();
    let da = (mass.area - area).abs() / area.abs();
    assert!(
        dv <= 1e-6,
        "volume {:.12} vs FreeCAD {:.12} (relative {:.2e})",
        mass.volume,
        volume,
        dv
    );
    assert!(
        da <= 1e-6,
        "area {:.12} vs FreeCAD {:.12} (relative {:.2e})",
        mass.area,
        area,
        da
    );
}

#[test]
fn a_sphere_cut_into_a_filleted_box_does_not_treat_an_azimuth_extreme_as_a_seam() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [53.340076, 30.961612, 13.845348],
             "at": [0, 0, 0], "line": 1},
            {"id": "blend", "op": "fillet", "base": "base", "radius": 3.266297,
             "edges": [
                {"near": [0, 0, 6.922674]},
                {"near": [53.340076, 0, 6.922674]},
                {"near": [53.340076, 30.961612, 6.922674]},
                {"near": [0, 30.961612, 6.922674]}
             ], "line": 2},
            {"id": "tool", "op": "sphere", "radius": 5.446203,
             "at": [51.098477, 28.720013, 8.867528], "line": 3},
            {"id": "part", "op": "cut", "base": "blend", "tools": ["tool"], "line": 4}
        ], "result": "part"}"#,
        22347.128905729405,
        5579.202631367647,
    );
}

#[test]
fn a_fused_cylinder_after_a_bottom_rim_fillet_cancels_the_shared_chord() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 13.506942, "height": 19.69836,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "blend", "op": "fillet", "base": "base", "radius": 1.328552,
             "edges": [{"near": [10.065027, 9.007369, 0]}], "line": 2},
            {"id": "tool", "op": "cylinder", "radius": 3.642791, "height": 15.197206,
             "at": [-5.441519, -12.518299, -10.118411], "dir": [0, 0, 1], "line": 3},
            {"id": "part", "op": "fuse", "base": "blend", "tools": ["tool"], "line": 4}
        ], "result": "part"}"#,
        11800.24064264783,
        3079.1785731944224,
    );
}

#[test]
fn a_fused_box_after_a_bottom_rim_fillet_merges_the_touching_plane_wire() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 15.129077, "height": 11.723988,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "blend", "op": "fillet", "base": "base", "radius": 1.903057,
             "edges": [{"near": [11.273801, 10.089122, 0]}], "line": 2},
            {"id": "tool", "op": "box", "size": [4.491921, 5.790743, 9.824818],
             "at": [4.880122, -16.042501, -2.969349], "line": 3},
            {"id": "part", "op": "fuse", "base": "blend", "tools": ["tool"], "line": 4}
        ], "result": "part"}"#,
        8525.460217190286,
        2601.3355522336624,
    );
}

#[test]
fn a_fused_box_after_a_top_rim_fillet_merges_the_touching_plane_wire() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 14.085687, "height": 16.944176,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "blend", "op": "fillet", "base": "base", "radius": 1.68386,
             "edges": [{"near": [10.496293, 9.393317, 16.944176]}], "line": 2},
            {"id": "tool", "op": "box", "size": [5.092652, 5.347652, 12.228177],
             "at": [-0.585661, -16.247641, 9.342048], "line": 3},
            {"id": "part", "op": "fuse", "base": "blend", "tools": ["tool"], "line": 4}
        ], "result": "part"}"#,
        10730.325273416887,
        2844.8002817477764,
    );
}

#[test]
fn a_second_fused_box_after_a_bottom_rim_fillet_merges_the_touching_plane_wire() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 16.144721, "height": 22.237538,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "blend", "op": "fillet", "base": "base", "radius": 2.059833,
             "edges": [{"near": [12.030633, 10.766424, 0]}], "line": 2},
            {"id": "tool", "op": "box", "size": [5.96389, 5.769794, 17.573572],
             "at": [-9.478107, 11.444475, -5.304475], "line": 3},
            {"id": "part", "op": "fuse", "base": "blend", "tools": ["tool"], "line": 4}
        ], "result": "part"}"#,
        18495.281326469598,
        4025.862115569463,
    );
}

#[test]
fn a_common_box_after_a_top_rim_fillet_cancels_the_shared_chord() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 24.378337, "height": 15.665086,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "blend", "op": "fillet", "base": "base", "radius": 1.171941,
             "edges": [{"near": [18.166113, 16.257173, 15.665086]}], "line": 2},
            {"id": "tool", "op": "box", "size": [34.03087, 34.03087, 11.68669],
             "at": [5.113016, -6.786312, 6.900069], "line": 3},
            {"id": "part", "op": "common", "base": "blend", "tools": ["tool"], "line": 4}
        ], "result": "part"}"#,
        4122.048497942665,
        1701.93212858912,
    );
}
