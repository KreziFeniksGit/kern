//! Round 35 regression tests: cylinder faces bored by cut windows on both
//! sides of the chart seam.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

#[test]
fn a_cylinder_bored_on_both_sides_of_its_chart_seam_keeps_both_holes() {
    // Round 35 `en03_cm_six_post_enclosure_base` at row `size[1]@0.1`: a
    // hollow enclosure with a round post on the inner wall, and a thin port
    // slot cut across the post. The slot meets the cylinder as two separate
    // patches, one on each side of the cylinder's parameter seam. The outer
    // loop unwraps past one turn while the far patch stays in the base turn,
    // so the far patch used to miss its containing outer and was dropped,
    // leaving its edges used by one face only.
    let recipe = Recipe::parse(
        r#"{"ops": [
            {"id": "outer", "op": "box", "size": [120, 80, 40], "at": [0, 0, 0]},
            {"id": "hollow", "op": "shell", "base": "outer", "thickness": 3.2,
             "open_faces": [{"near": [60, 40, 40]}]},
            {"id": "p4", "op": "cylinder", "radius": 4, "height": 37, "at": [60, 74.8, 0]},
            {"id": "posted", "op": "fuse", "base": "hollow", "tools": ["p4"]},
            {"id": "port", "op": "box", "size": [22, 0.5, 10], "at": [42, 75.8, 10]},
            {"id": "part", "op": "cut", "base": "posted", "tools": ["port"]}
        ], "result": "part"}"#,
    )
    .expect("the recipe parses");
    let built = build_result(&recipe).expect("the part is a valid closed solid");
    let mass = measure(&built.shape).expect("the part measures");
    let want = 77645.52784226986;
    let error = (mass.volume - want).abs() / want;
    assert!(
        error <= 1e-9,
        "volume {} should be {want} (relative error {error:e})",
        mass.volume
    );
}
