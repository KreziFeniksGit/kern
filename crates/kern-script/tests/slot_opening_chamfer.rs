//! Regression: chamfering the top face of a plate around a stadium slot.
//!
//! Selecting the top face names its outer box rim (square corners, built edge
//! by edge) and the slot opening's tangent loop of two straight edges and two
//! half-circle arcs. Blending that inner loop opens the slot at the top:
//! the planar rim grows by the chamfer distance and each straight edge gets a
//! flat while each arc gets a 45-degree cone, matching OCCT. The opening used
//! to be refused because its straight edges end on the slot's cylindrical end
//! walls, which the per-edge builder mistook for an earlier fillet's rounding.
//!
//! The expected volume and area were computed independently in FreeCAD 1.1.4
//! / OCCT 7.8.1 from the same recipe; its reference is one valid solid.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

#[test]
fn chamfering_a_slot_opening_on_the_top_face_matches_freecad() {
    let recipe = Recipe::parse(
        r#"{"ops":[
 {"id":"b","op":"box","size":[10.0,5.0,1.0],"line":1},
 {"id":"u","op":"slot","base":"b","from":[2.5,2.5,1.0],"to":[6.25,2.5,1.0],
  "width":1.25,"line":2},
 {"id":"c","op":"chamfer","base":"u","distance":0.125,"edges":[{"face":[1.25,1.25,1.0]}],"line":3}
],"result":"c"}"#,
    )
    .expect("the slot chamfer recipe parses");
    let built = build_result(&recipe).expect("the chamfered slot builds");
    let mass = measure(&built.shape).expect("the chamfered slot measures");
    // FreeCAD 1.1.4 / OCCT 7.8.1: volume 43.762225862883255, area
    // 126.55864469788258, 19 faces (one cone split at its seam; the same
    // volume and area with kern's two half-cones).
    let volume = 43.762225862883255;
    let area = 126.55864469788258;
    assert!(
        (mass.volume - volume).abs() / volume < 1e-9,
        "volume {} vs FreeCAD {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() / area < 1e-9,
        "area {} vs FreeCAD {area}",
        mass.area
    );
}
