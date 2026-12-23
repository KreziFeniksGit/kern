//! Regression: probe refinement near a face must stay above the classifier's
//! ray-cast resolution when the part sits far from the origin.
//!
//! The `foot_body` fuse (the prefix of the round-5 `post_foot` part that used
//! to refuse) builds a filleted flange at x ~ 170..222, y ~ 10..70 with a box
//! and four rib prisms fused onto its top face. The planar face on z = 74 is
//! made of several coplanar pieces whose shared interior seams are crossed by
//! probe arcs. `build_with` refines a probe offset down to a fixed absolute
//! floor of 1e-10 for a non-exact shape. A ray cast from a point at x ~ 184
//! rejects hits closer than `1e-12 * (1 + |origin|)` (~2e-10), so the probe
//! read both sides of an interior seam as opposite material states and kept a
//! boundary arc along the seam. That left an open one-arc chain and the fuse
//! was refused with an INVALID_RESULT instead of building the solid.
//!
//! The refinement floor now scales with the reach of the result, like the
//! classifier tolerance does. The volume below is an exact closed form:
//!   flange  53 * 60 * 6 minus four r4 vertical corner fillets:
//!           19080 - 4 * (16 - 4*PI) * 6 = 18696 + 96*PI
//!   box     adds 30.4 * 32.4 * (25 - 6) above the flange
//!   ribs    two 12.3 x 19.5 / 2 x 5 prisms and two 11.3 x 14.5 / 2 x 5
//!           prisms, each sitting fully on the top face z = 74.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const FOOT_BODY: &str = r#"{
 "ops": [
  {"id": "flange", "op": "box", "at": [169.0, 10.0, 68.0],
   "size": [53.0, 60.0, 6.0], "line": 1},
  {"id": "flange_r", "op": "fillet", "base": "flange", "radius": 4.0,
   "edges": [
    {"near": [169.0, 10.0, 71.0]},
    {"near": [222.0, 10.0, 71.0]},
    {"near": [222.0, 70.0, 71.0]},
    {"near": [169.0, 70.0, 71.0]}
   ], "line": 2},
  {"id": "o3", "op": "box", "at": [183.8, 23.8, 68.0],
   "size": [30.4, 32.4, 25.0], "line": 3},
  {"id": "o4", "op": "prism",
   "polygon": [[171.5, 26.0, 74.0], [183.8, 26.0, 74.0],
               [183.8, 26.0, 91.5], [171.5, 26.0, 76.0]],
   "vector": [0, 5.0, 0], "line": 4},
  {"id": "o5", "op": "prism",
   "polygon": [[171.5, 49.0, 74.0], [183.8, 49.0, 74.0],
               [183.8, 49.0, 91.5], [171.5, 49.0, 76.0]],
   "vector": [0, 5.0, 0], "line": 5},
  {"id": "o6", "op": "prism",
   "polygon": [[183.8, 12.5, 74.0], [183.8, 23.8, 74.0],
               [183.8, 23.8, 86.5], [183.8, 12.5, 76.0]],
   "vector": [5.0, 0, 0], "line": 6},
  {"id": "o7", "op": "prism",
   "polygon": [[183.8, 56.2, 74.0], [183.8, 67.5, 74.0],
               [183.8, 67.5, 76.0], [183.8, 56.2, 86.5]],
   "vector": [5.0, 0, 0], "line": 7},
  {"id": "foot_body", "op": "fuse", "base": "flange_r",
   "tools": ["o3", "o4", "o5", "o6", "o7"], "line": 8}
 ],
 "result": "foot_body"
}"#;

#[test]
fn a_fuse_with_coplanar_interior_seams_far_from_the_origin_builds() {
    let recipe = Recipe::parse(FOOT_BODY).expect("the foot_body prefix parses");
    let built = build_result(&recipe).expect("the foot_body fuse builds");
    let mass = measure(&built.shape).expect("the foot_body fuse measures");
    let flange = 53.0 * 60.0 * 6.0 - 4.0 * (16.0 - 4.0 * PI) * 6.0;
    let box_above_flange = 30.4 * 32.4 * (25.0 - 6.0);
    let ribs = 2.0 * (12.3 * 19.5 / 2.0 * 5.0) + 2.0 * (11.3 * 14.5 / 2.0 * 5.0);
    let want = flange + box_above_flange + ribs;
    let error = (mass.volume - want).abs() / want;
    assert!(
        error <= 1e-9,
        "volume {} vs closed form {want} (relative {error:.2e}); the fuse must keep \
         every face as one closed solid",
        mass.volume
    );
}
