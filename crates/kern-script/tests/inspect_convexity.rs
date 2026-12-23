//! `inspect` must tell a convex edge from a concave one.
//!
//! The old test probed along the bisector of the two outward normals, but that
//! bisector points into the air on *both* sides of a 90 degree edge, so every
//! inside corner came back `"convex": true` (review BUG 6). The probes below
//! are the two that separate the cases, and the shapes are the review's own L
//! and a plate with a pocket.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Detail, Recipe, inspect_report};
use serde_json::Value;

fn edges(recipe: &str) -> Vec<Value> {
    let recipe = Recipe::parse(recipe).expect("the recipe parses");
    let text = inspect_report(&recipe, Detail::Edges).expect("the shape inspects");
    let report: Value = serde_json::from_str(&text).expect("the report is JSON");
    report["edge_list"]
        .as_array()
        .expect("an edge list")
        .clone()
}

/// The edge whose reported `near` point is closest to `point`.
fn at(edges: &[Value], point: [f64; 3]) -> Value {
    let distance = |edge: &Value| {
        let near = edge["near"].as_array().expect("a near point");
        (0..3)
            .map(|index| near[index].as_f64().unwrap() - point[index])
            .map(|value| value * value)
            .sum::<f64>()
    };
    edges
        .iter()
        .min_by(|one, two| distance(one).total_cmp(&distance(two)))
        .expect("at least one edge")
        .clone()
}

#[test]
fn an_inside_corner_is_concave_and_the_outside_edges_are_convex() {
    // The review's BUG 6 shape: two boxes fused into an L. The corner at
    // (10, 10, 5) is an inside corner, so it is concave. Every other real
    // edge of the L is convex.
    let list = edges(
        r#"{"ops": [
            {"id": "a", "op": "box", "at": [0, 0, 0], "size": [10, 20, 10]},
            {"id": "b", "op": "box", "at": [0, 10, 0], "size": [20, 10, 10]},
            {"id": "L", "op": "fuse", "base": "a", "tools": ["b"]}
        ], "result": "L"}"#,
    );
    let inside = at(&list, [10.0, 10.0, 5.0]);
    assert_eq!(
        inside["convex"].as_bool(),
        Some(false),
        "the inside corner is concave: {inside}"
    );
    let outside = at(&list, [0.0, 10.0, 5.0]);
    assert_eq!(
        outside["convex"].as_bool(),
        Some(true),
        "the outside edge is convex: {outside}"
    );
    assert_eq!(
        at(&list, [10.0, 5.0, 10.0])["convex"].as_bool(),
        Some(true),
        "the top edge of the short leg is convex"
    );
    for edge in &list {
        if edge["convex"].as_bool() == Some(false) {
            assert_eq!(
                edge["faces"].as_array().unwrap().len(),
                2,
                "only the inside corner is concave: {edge}"
            );
        }
    }
}

#[test]
fn a_pocket_floor_rim_is_concave_and_a_hole_rim_is_convex() {
    // A 20 x 20 x 10 plate with a 10 x 10 pocket 5 deep: the rim where the
    // pocket wall meets the floor is an inside corner, so it is concave. A
    // drilled hole's top rim is the opposite: material rounds away from the
    // hole, so it is convex.
    let list = edges(
        r#"{"ops": [
            {"id": "p", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "pocket", "op": "box", "at": [5, 5, 5], "size": [10, 10, 5]},
            {"id": "cut", "op": "cut", "base": "p", "tools": ["pocket"]}
        ], "result": "cut"}"#,
    );
    let floor_rim = at(&list, [5.0, 10.0, 5.0]);
    assert_eq!(
        floor_rim["convex"].as_bool(),
        Some(false),
        "the pocket's floor rim is concave: {floor_rim}"
    );
    assert_eq!(
        at(&list, [5.0, 10.0, 10.0])["convex"].as_bool(),
        Some(true),
        "the pocket's top opening is a convex edge"
    );

    let hole = edges(
        r#"{"ops": [
            {"id": "p", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "h", "op": "cylinder", "radius": 3, "height": 14, "at": [10, 10, -2]},
            {"id": "cut", "op": "cut", "base": "p", "tools": ["h"]}
        ], "result": "cut"}"#,
    );
    // The bore leaves exactly two circular rims, at z = 10 and z = 0; both are
    // convex (the material rounds away from the hole).
    let rims: Vec<&Value> = hole
        .iter()
        .filter(|edge| edge["kind"].as_str() == Some("circle"))
        .collect();
    assert_eq!(rims.len(), 2, "the bore has two rims");
    for rim in rims {
        assert_eq!(
            rim["convex"].as_bool(),
            Some(true),
            "a hole rim is convex: {rim}"
        );
        assert_eq!(rim["angle_deg"].as_f64(), Some(90.0), "a rim is square");
    }
}
