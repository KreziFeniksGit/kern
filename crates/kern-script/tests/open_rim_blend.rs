//! Regression: blending the open tangent rim of a D-shaped prism.
//!
//! The bottom face of `dshape_01` is D-shaped: a straight edge, a 180-degree
//! arc and a second straight edge form one smooth chain, and the chain ends
//! at two square corners against the straight back edge.  A blend selected on
//! the arc propagates along the chain, so the exact blend is a cylinder, a
//! half torus (fillet) or half cone (chamfer) and a second cylinder/plane,
//! with quarter-circle or straight end seams lying in the flat back face.
//! This used to be refused as a partial circular rim.
//!
//! The FreeCAD 1.1.4 / OCCT 7.8.1 references for the same recipes are in
//! `evidence/fillet-real-parts/refs.json`:
//!   fillet  volume 8590.489932502114, area 3287.745577111611
//!   chamfer volume 8576.259637130988, area 3276.2779733144152
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const DSHAPE_RIM: &str = r#"{
 "ops": [
  {"id": "p", "op": "prism",
   "polygon": [
    [0, 0, 0], [25, 0, 0],
    {"arc_through": [35.60660171779821, 4.3933982822017885, 0]},
    [25, 30, 0], [0, 30, 0]
   ],
   "vector": [0, 0, 8], "line": 1},
  {"id": "u", "op": "hole", "base": "p", "diameter": 6, "at": [15, 15, 8], "line": 2},
  {"id": "blend", "op": "OP", "base": "u", "edges": [{"near": [40, 15, 0]}],
   "SIZE": 0.72, "line": 3}
 ],
 "result": "blend"
}"#;

fn check(recipe: &str, volume: f64, area: f64) {
    let recipe = Recipe::parse(recipe).expect("the open-rim recipe parses");
    let built = build_result(&recipe).expect("the open-rim blend builds");
    let mass = measure(&built.shape).expect("the open-rim blend measures");
    assert!(
        (mass.volume - volume).abs() / volume < 1e-11,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-11,
        "area {} vs {area}",
        mass.area
    );
}

#[test]
fn a_dshape_open_tangent_rim_fillet_matches_freecad() {
    check(
        &DSHAPE_RIM
            .replace("\"OP\"", "\"fillet\"")
            .replace("\"SIZE\"", "\"radius\""),
        8590.489932502114,
        3287.745577111611,
    );
}

#[test]
fn a_dshape_open_tangent_rim_chamfer_matches_freecad() {
    check(
        &DSHAPE_RIM
            .replace("\"OP\"", "\"chamfer\"")
            .replace("\"SIZE\"", "\"distance\""),
        8576.259637130988,
        3276.2779733144152,
    );
}
