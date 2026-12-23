//! Regression: a fuse whose shank is tangent to both end caps of the eye.
//!
//! The shank below is tangent to both flat end caps of the larger cylinder: the
//! r6 circle at (10, 0) around the x axis touches the r14 caps at (14, 0, 0)
//! and (14, 0, 12) on one side and the opposite points on the other. The union
//! is an ordinary solid. The seam of the shank's cylindrical face used to run
//! past the eye into the tangent contact along the top cap, and its wire then
//! walked the zero-width sliver out and back, so the kernel refused the part
//! with `NOT_IMPLEMENTED`.
//!
//! A patch's seam now stops at the places where the face's own curves cross it,
//! so the shank's wire closes at the eye's rim and the zero-width contact is
//! left to the cap that owns it. The union builds and validates, and its volume
//! is the sum of the two cylinders less the overlap of their material.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const CYLINDER_TANGENT_TO_CAPS: &str = r#"
{
 "ops": [
  {"id": "a", "op": "cylinder", "radius": 14, "height": 12, "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
  {"id": "b", "op": "cylinder", "radius": 6, "height": 50, "at": [10, 0, 6], "dir": [1, 0, 0], "line": 2},
  {"id": "p", "op": "fuse", "base": "a", "tools": ["b"], "line": 3}
 ],
 "result": "p"
}
"#;

#[test]
fn fuse_tangent_to_both_caps_builds_the_union() {
    let recipe = Recipe::parse(CYLINDER_TANGENT_TO_CAPS).expect("the recipe parses");
    let built = build_result(&recipe).expect("the tangent fuse builds");
    assert_eq!(built.id, "p");
    // The eye's two caps, its wall, the shank's wall and its far cap. The
    // shank's near cap is inside the eye, and the eye's wall loses the patch
    // where the shank passes through it.
    assert_eq!(built.shape.faces().len(), 5);
    let volume = measure(&built.shape).expect("the union measures").volume;
    // 196 pi * 12 + 36 pi * 50, less the overlap. A point of the eye that is
    // also in the shank has |y| <= 6 and z in [6 - h, 6 + h] with
    // h = sqrt(36 - y^2), and runs in x from 10 to sqrt(196 - y^2), so the
    // overlap is the integral over y of 2 h (sqrt(196 - y^2) - 10).
    // Simpson's rule on that integral gives 415.1498260776, and the union
    // 12628.7428716; the kernel agrees to the last few parts in a billion.
    let expected = 12628.7428716;
    assert!(
        (volume - expected).abs() <= 1e-6 * expected,
        "volume {volume} against {expected}"
    );
}

/// Round 35 KB35-02: a post fused over a corner fillet swallows the lower
/// part of the tangent seam between the fillet cylinder and the side plane.
/// The tangent arc used to stay in the patch because solid material lay on
/// both sides of it, so the fillet face walked a zero-width spike down to
/// z = 0 and the reported bounding box dipped below the part (z-min -0.33
/// after the hole cut).
const FILLET_UNDER_POST_THEN_HOLE: &str = r#"
{
 "ops": [
  {"id": "outer", "op": "box", "size": [20, 20, 10], "at": [0, 0, 0]},
  {"id": "rounded", "op": "fillet", "base": "outer", "radius": 2,
   "edges": [{"near": [0, 0, 5]}, {"near": [20, 0, 5]},
             {"near": [20, 20, 5]}, {"near": [0, 20, 5]}]},
  {"id": "hollow", "op": "shell", "base": "rounded", "thickness": 1,
   "open_faces": [{"near": [10, 10, 10]}]},
  {"id": "post", "op": "cylinder", "radius": 4, "height": 8, "at": [1.5, 1.5, 0]},
  {"id": "posted", "op": "fuse", "base": "hollow", "tools": ["post"]},
  {"id": "part", "op": "hole", "base": "posted", "diameter": 2.5,
   "positions": [[1.5, 1.5, 8]], "dir": [0, 0, -1], "depth": 5}
 ],
 "result": "part"
}
"#;

#[test]
fn a_fillet_swallowed_by_a_fused_post_reports_no_bbox_below_zero() {
    let recipe = Recipe::parse(FILLET_UNDER_POST_THEN_HOLE).expect("the recipe parses");
    let built = build_result(&recipe).expect("the fused and drilled part builds");
    assert_eq!(built.id, "part");
    let volume = measure(&built.shape).expect("the part measures").volume;
    let expected = 1345.7370418;
    assert!(
        (volume - expected).abs() <= 1e-5 * expected,
        "volume {volume} against {expected}"
    );
    let (low, high) = kern_topo::bounds(&built.shape).expect("the part has bounds");
    assert!(
        (low.z - 0.0).abs() <= 1e-9 && (high.z - 10.0).abs() <= 1e-9,
        "z bounds [{}, {}] against [0, 10]",
        low.z,
        high.z
    );
    assert_eq!(built.shape.faces().len(), 26);
}
