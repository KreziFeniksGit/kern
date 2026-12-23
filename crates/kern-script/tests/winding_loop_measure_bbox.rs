//! Measure bounding boxes of fuzz parts whose winding-loop chart crossed its
//! own periodic cut more than once.
//!
//! Before the recut in `kern_topo`'s `winding_region`, the loop wrapped around
//! the seamless chart and included area outside the part, so `measure`
//! reported extreme coordinates that the STL never touched. The 3D geometry
//! (volume, area, STL) was already right; these parts pin the fixed bbox.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, measure_result};

fn assert_bbox(source: &str, want_min: [f64; 3], want_max: [f64; 3]) {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let measured = measure_result(&recipe).expect("the part measures");
    for i in 0..3 {
        assert!(
            (measured.bbox.min[i] - want_min[i]).abs() <= 1e-9
                && (measured.bbox.max[i] - want_max[i]).abs() <= 1e-9,
            "axis {i}: got [{}, {}], want [{}, {}]",
            measured.bbox.min[i],
            measured.bbox.max[i],
            want_min[i],
            want_max[i]
        );
    }
}

#[test]
fn a_doubly_crossed_winding_loop_on_a_sphere_part_keeps_its_bbox() {
    // evidence/fuzz/seed10/recipes/s10_2764.json
    assert_bbox(
        include_str!("../../../evidence/fuzz/seed10/recipes/s10_2764.json"),
        [-3.408776706012149, -8.3817, -8.701033645393728],
        [10.752997248964679, 7.686300000000001, 7.212000000000001],
    );
}

#[test]
fn a_doubly_crossed_winding_loop_on_a_cylinder_part_keeps_its_bbox() {
    // evidence/fuzz/seed9/recipes/s9_2032.json
    assert_bbox(
        include_str!("../../../evidence/fuzz/seed9/recipes/s9_2032.json"),
        [-6.000622234796003, -1.971737252673911, -3.3423000000000003],
        [0.42229649975978834, 8.049788771615347, 9.081890425235649],
    );
}

#[test]
fn a_doubly_crossed_winding_loop_on_a_cone_part_keeps_its_bbox() {
    // evidence/fuzz/seed7/recipes/s7_0298.json
    assert_bbox(
        include_str!("../../../evidence/fuzz/seed7/recipes/s7_0298.json"),
        [-14.16185, -5.2305, -17.6822],
        [10.3585, 14.778300000000002, 18.067100000000003],
    );
}
