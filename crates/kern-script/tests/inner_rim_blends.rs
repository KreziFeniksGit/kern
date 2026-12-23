//! Regression: tangent-rim blends on an inner opening and on a pocket floor.
//!
//! Naming one straight edge of a stadium slot makes OCCT propagate the blend
//! round the whole tangent loop, on the top opening and on the floor of a
//! blind slot alike. The top loop is a removal blend (its planar opening
//! grows); the floor loop is a concave, added blend (the floor shrinks and the
//! slot wall starts higher). The whole-rim builder now handles both: it grows
//! any selected inner rim edge to its tangent chain, and builds a concave rim
//! with the planar and wall trims on the material side of the edge.
//!
//! The expected volume and area were computed independently in FreeCAD 1.1.4
//! / OCCT 7.8.1 from the same recipes; each reference is one valid solid.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

const BASE: &str = r#"{"ops":[
 {"id":"b","op":"box","size":[10.0,5.0,1.0],"line":1},
 {"id":"u","op":"slot","base":"b","from":[2.5,2.5,1.0],"to":[6.25,2.5,1.0],
  "width":1.25,"depth":0.75,"line":2},
"#;

fn check(recipe: &str, volume: f64, area: f64) {
    let recipe = Recipe::parse(recipe).expect("the rim blend recipe parses");
    let built = build_result(&recipe).expect("the rim blend builds");
    let mass = measure(&built.shape).expect("the rim blend measures");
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

#[test]
fn chamfering_one_edge_of_a_slot_mouth_blends_the_whole_loop() {
    // The named straight edge propagates round both straight edges and both
    // end arcs. FreeCAD: volume 45.472667853793716, area 137.753853743002.
    let recipe = format!(
        r#"{BASE} {{"id":"c","op":"chamfer","base":"u","distance":0.125,
 "edges":[{{"near":[4.375,1.875,1.0]}}],"line":3}}],"result":"c"}}"#
    );
    check(&recipe, 45.472667853793716, 137.753853743002);
}

#[test]
fn filleting_one_edge_of_a_slot_mouth_blends_the_whole_loop() {
    // FreeCAD: volume 45.525081817728044, area 137.96413022182892.
    let recipe = format!(
        r#"{BASE} {{"id":"c","op":"fillet","base":"u","radius":0.125,
 "edges":[{{"near":[4.375,1.875,1.0]}}],"line":3}}],"result":"c"}}"#
    );
    check(&recipe, 45.525081817728044, 137.96413022182892);
}

#[test]
fn chamfering_the_floor_edge_of_a_blind_slot_adds_material_like_freecad() {
    // The floor rim is concave: the blend adds material in the slot corner.
    // FreeCAD: volume 45.65121458530915, area 137.71318842160923.
    let recipe = format!(
        r#"{BASE} {{"id":"c","op":"chamfer","base":"u","distance":0.125,
 "edges":[{{"near":[4.375,1.875,0.25]}}],"line":3}}],"result":"c"}}"#
    );
    check(&recipe, 45.65121458530915, 137.71318842160923);
}

#[test]
fn filleting_the_floor_edge_of_a_blind_slot_adds_material_like_freecad() {
    // FreeCAD: volume 45.601714730733235, area 137.95022939556893.
    let recipe = format!(
        r#"{BASE} {{"id":"c","op":"fillet","base":"u","radius":0.125,
 "edges":[{{"near":[4.375,1.875,0.25]}}],"line":3}}],"result":"c"}}"#
    );
    check(&recipe, 45.601714730733235, 137.95022939556893);
}
