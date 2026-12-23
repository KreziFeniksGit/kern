//! `inspect` must tell a convex edge from an inside corner, and a boolean must
//! keep each operand's face names even when it re-frames a shared plane.
//!
//! The convexity probe used to sit on the bisector of the two outward normals.
//! At a 90 degree inside corner that bisector points into the void just like it
//! does at a convex edge, so every concave edge of an L or a pocket came back
//! `convex: true`. A boolean also folds coplanar planes of two operands onto one
//! representative surface, whose frame origin belongs to just one of them, so
//! the other operand's faces inherited the first one's name (`cheek_bot` faces
//! called `cheek_top.*`).
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Detail, Recipe, inspect_report};
use serde_json::Value;

fn report(recipe: &str) -> Value {
    let recipe = Recipe::parse(recipe).expect("the recipe parses");
    let text = inspect_report(&recipe, Detail::All).expect("the recipe inspects");
    serde_json::from_str(&text).expect("the report is json")
}

fn edge_near(report: &Value, point: [f64; 3]) -> &Value {
    let wanted = |edge: &&Value| {
        let near = edge["near"].as_array().unwrap();
        (0..3).all(|axis| (near[axis].as_f64().unwrap() - point[axis]).abs() < 1e-9)
    };
    report["edge_list"]
        .as_array()
        .unwrap()
        .iter()
        .find(wanted)
        .unwrap_or_else(|| panic!("no edge near {point:?}"))
}

fn assert_unique(names: &[String]) {
    let mut sorted = names.to_vec();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "names must be unique: {names:?}");
}

const L: &str = r#"
{
 "ops": [
  {"id": "a", "op": "box", "at": [0, 0, 0], "size": [10, 20, 10], "line": 1},
  {"id": "b", "op": "box", "at": [0, 10, 0], "size": [20, 10, 10], "line": 2},
  {"id": "L", "op": "fuse", "base": "a", "tools": ["b"], "line": 3}
 ],
 "result": "L"
}
"#;

#[test]
fn an_inside_corner_is_not_convex() {
    let report = report(L);
    let edge = edge_near(&report, [10.0, 10.0, 5.0]);
    assert_eq!(edge["angle_deg"], 90.0);
    assert_eq!(edge["seam"], false);
    assert_eq!(
        edge["convex"], false,
        "the L's inner edge is an inside corner: {edge}"
    );
}

#[test]
fn a_box_has_only_convex_edges() {
    let report = report(
        r#"{"ops": [{"id": "a", "op": "box", "at": [0, 0, 0], "size": [10, 20, 30], "line": 1}],
            "result": "a"}"#,
    );
    for edge in report["edge_list"].as_array().unwrap() {
        assert_eq!(edge["convex"], true, "a box edge is convex: {edge}");
    }
}

#[test]
fn a_pocket_floor_is_concave_and_its_rim_is_convex() {
    let report = report(
        r#"
        {
         "ops": [
          {"id": "block", "op": "box", "at": [-10, -10, 0], "size": [20, 20, 10], "line": 1},
          {"id": "pocket", "op": "box", "at": [-5, -5, 5], "size": [10, 10, 10], "line": 2},
          {"id": "p", "op": "cut", "base": "block", "tools": ["pocket"], "line": 3}
         ],
         "result": "p"
        }
        "#,
    );
    // The floor meets the +x wall and the +y wall from inside the material.
    assert_eq!(edge_near(&report, [5.0, 0.0, 5.0])["convex"], false);
    assert_eq!(edge_near(&report, [0.0, 5.0, 5.0])["convex"], false);
    // The same walls meet the top face at an outside corner.
    assert_eq!(edge_near(&report, [5.0, 0.0, 10.0])["convex"], true);
    assert_eq!(edge_near(&report, [0.0, 5.0, 10.0])["convex"], true);
}

const SHARED_PLANES: &str = r#"
{
 "ops": [
  {"id": "low", "op": "box", "at": [0, 0, 0], "size": [10, 10, 10], "line": 1},
  {"id": "high", "op": "box", "at": [0, 0, 20], "size": [10, 10, 10], "line": 2},
  {"id": "both", "op": "fuse", "base": "low", "tools": ["high"], "line": 3},
  {"id": "bore", "op": "cylinder", "radius": 1, "height": 40, "at": [5, 5, -5], "line": 4},
  {"id": "part", "op": "cut", "base": "both", "tools": ["bore"], "line": 5}
 ],
 "result": "part"
}
"#;

#[test]
fn a_cut_keeps_the_name_of_the_box_each_face_came_from() {
    let report = report(SHARED_PLANES);
    let names: Vec<String> = report["face_list"]
        .as_array()
        .unwrap()
        .iter()
        .map(|face| face["name"].as_str().unwrap().to_string())
        .collect();
    assert_unique(&names);
    // Both boxes sit on the same four planes. The cut re-frames each plane to
    // one representative, but the faces are still 20 mm apart and must keep
    // the box they came from.
    let named = |prefix: &str| names.iter().any(|name| name.starts_with(prefix));
    for prefix in [
        "low.xmin",
        "low.xmax",
        "low.ymin",
        "low.ymax",
        "low.zmin",
        "low.zmax",
        "high.xmin",
        "high.xmax",
        "high.ymin",
        "high.ymax",
        "high.zmin",
        "high.zmax",
    ] {
        assert!(named(prefix), "missing {prefix} in {names:?}");
    }
    // The bottom face of the high box is 20 mm above the top of the low one;
    // if the names crossed, its nearest point would be the low box's.
    let high_bottom = report["face_list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|face| face["name"].as_str().unwrap() == "high.zmin")
        .expect("the high box keeps its bottom face");
    assert_eq!(high_bottom["near"][2], 20.0);
    let low_top = report["face_list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|face| face["name"].as_str().unwrap() == "low.zmax")
        .expect("the low box keeps its top face");
    assert_eq!(low_top["near"][2], 10.0);
}

#[test]
fn a_face_never_carries_the_name_of_a_disjoint_face_on_the_same_plane() {
    let report = report(SHARED_PLANES);
    for face in report["face_list"].as_array().unwrap() {
        let name = face["name"].as_str().unwrap();
        let z = face["near"][2].as_f64().unwrap();
        if name.starts_with("low.") {
            assert!(z <= 10.0, "{name} at z {z} belongs to the high box");
        }
        if name.starts_with("high.") {
            assert!(z >= 20.0, "{name} at z {z} belongs to the low box");
        }
    }
}
