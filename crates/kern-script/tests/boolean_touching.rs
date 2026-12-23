//! Booleans on prisms that share an edge, share part of a face, or touch
//! corner to corner.
//!
//! Three surfaces run through a shared edge, so a probe beside it has to stay
//! inside the thinnest wedge any two of them form. Where two bodies touch
//! corner to corner, one plane carries a face on each side of the shared edge
//! and the two face opposite ways. Both used to end in "open chain" refusals.
//! Volumes, areas and solid counts agree with FreeCAD 1.1
//! (`evidence/touching/freecad_reference.json`).
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};
use serde_json::{Value, json};

const STROKE_LEFT: [[f64; 2]; 4] = [[-8.2, -6.0], [-5.8, -6.0], [-6.2, 6.0], [-8.6, 6.0]];
const STROKE_RIGHT: [[f64; 2]; 4] = [[-8.2, -6.0], [-5.8, -6.0], [-5.4, 6.0], [-7.8, 6.0]];
const SQUARE: [[f64; 2]; 4] = [[-10.0, -5.0], [-5.0, -5.0], [-5.0, 5.0], [-10.0, 5.0]];
/// Shares the upper half of the right side of `SQUARE`.
const BESIDE: [[f64; 2]; 4] = [[-5.0, 0.0], [0.0, 0.0], [0.0, 8.0], [-5.0, 8.0]];
/// Touches `SQUARE` at its upper right corner only.
const CORNER: [[f64; 2]; 4] = [[-5.0, 5.0], [0.0, 5.0], [0.0, 9.0], [-5.0, 9.0]];

fn prism(id: &str, outline: &[[f64; 2]], z: f64, height: f64) -> Value {
    let polygon: Vec<[f64; 3]> = outline.iter().map(|p| [p[0], p[1], z]).collect();
    json!({"id": id, "op": "prism", "polygon": polygon, "vector": [0.0, 0.0, height]})
}

fn plate() -> Value {
    json!({"id": "plate", "op": "box", "size": [40.0, 24.0, 5.0], "at": [-20.0, -12.0, 0.0]})
}

/// Both tools through the plate, or fused with each other.
fn pair(op: &str, a: &[[f64; 2]], b: &[[f64; 2]]) -> Vec<Value> {
    let mut ops = vec![prism("a", a, 0.0, 5.0), prism("b", b, 0.0, 5.0)];
    if op == "cut" {
        ops.push(plate());
        ops.push(json!({"id": "part", "op": "cut", "base": "plate", "tools": ["a", "b"]}));
    } else {
        ops.push(json!({"id": "part", "op": op, "base": "a", "tools": ["b"]}));
    }
    ops
}

fn assert_part(ops: &[Value], volume: f64, area: f64, solids: usize) {
    let recipe = json!({"ops": ops, "result": "part"});
    let parsed = Recipe::parse(&recipe.to_string()).expect("the recipe parses");
    let built = build_result(&parsed).unwrap_or_else(|error| panic!("{error:?}"));
    validate(&built.shape).expect("the part is a valid closed solid");
    let mass = measure(&built.shape).expect("the part measures");
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} vs {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} vs {area}",
        mass.area
    );
    assert_eq!(built.shape.solids().len(), solids);
}

#[test]
fn strokes_from_one_shared_end_face_cut_and_fuse() {
    let slant = 2640.866648158429;
    assert_part(&pair("cut", &STROKE_LEFT, &STROKE_RIGHT), 4632.0, slant, 1);
    assert_part(&pair("cut", &STROKE_RIGHT, &STROKE_LEFT), 4632.0, slant, 1);
    let union = 215.26664815842906;
    assert_part(&pair("fuse", &STROKE_LEFT, &STROKE_RIGHT), 168.0, union, 1);
    let overlap = 188.06664815842908;
    assert_part(
        &pair("common", &STROKE_LEFT, &STROKE_RIGHT),
        120.0,
        overlap,
        1,
    );
}

#[test]
fn strokes_cut_one_after_the_other_match_the_single_cut() {
    let ops = [
        plate(),
        prism("a", &STROKE_LEFT, 0.0, 5.0),
        prism("b", &STROKE_RIGHT, 0.0, 5.0),
        json!({"id": "first", "op": "cut", "base": "plate", "tools": ["a"]}),
        json!({"id": "part", "op": "cut", "base": "first", "tools": ["b"]}),
    ];
    assert_part(&ops, 4632.0, 2640.866648158429, 1);
}

#[test]
fn prisms_sharing_part_of_a_face_cut_and_fuse() {
    assert_part(&pair("cut", &SQUARE, &BESIDE), 4350.0, 2610.0, 1);
    assert_part(&pair("fuse", &SQUARE, &BESIDE), 450.0, 410.0, 1);
}

#[test]
fn prisms_touching_corner_to_corner_cut_and_fuse() {
    assert_part(&pair("cut", &SQUARE, &CORNER), 4450.0, 2660.0, 1);
    assert_part(&pair("fuse", &SQUARE, &CORNER), 350.0, 380.0, 2);
}

/// Four different planes meet at the shared edge, and the empty wedges are
/// thinner than the solid ones: each solid keeps its own two faces.
#[test]
fn obtuse_tips_touching_stay_two_solids() {
    let left = [[0.0, 0.0], [-3.0, 10.0], [-12.0, 0.0], [-3.0, -10.0]];
    let right = [[0.0, 0.0], [3.0, -10.0], [12.0, 0.0], [3.0, 10.0]];
    assert_part(&pair("fuse", &left, &right), 1200.0, 957.8786111196853, 2);
    assert_part(&pair("cut", &left, &right), 3600.0, 2557.878611119685, 1);
}

/// The outlines of the two pockets touch at a vertex where no two edges line
/// up.
#[test]
fn sharp_tips_touching_cut_one_plate() {
    let left = [[0.0, 0.0], [-10.0, 3.0], [-10.0, -2.0]];
    let right = [[0.0, 0.0], [8.0, -4.0], [9.0, 5.0]];
    assert_part(&pair("cut", &left, &right), 4485.0, 2703.6681636260982, 1);
}

/// The prisms share the corner edge over part of their heights only.
#[test]
fn corner_touch_over_part_of_the_height() {
    let ops = [
        prism("a", &SQUARE, 0.0, 5.0),
        prism("b", &CORNER, 3.0, 5.0),
        json!({"id": "part", "op": "fuse", "base": "a", "tools": ["b"]}),
    ];
    assert_part(&ops, 350.0, 380.0, 2);
}

/// The wedge between the two walls at the shared edge is a twentieth of a
/// degree wide.
#[test]
fn a_barely_open_wedge_at_the_shared_edge_is_cut() {
    let straight = [[-1.0, -6.0], [1.0, -6.0], [1.0, 6.0], [-1.0, 6.0]];
    let leaning = [[-1.0, -6.0], [1.0, -6.0], [1.01, 6.0], [-0.99, 6.0]];
    assert_part(
        &pair("cut", &straight, &leaning),
        4679.7,
        2651.9300208333293,
        1,
    );
}

/// One sector fills the cylinder, the next one stands outside the same wall,
/// so the wall carries faces that look both ways.
#[test]
fn sectors_inside_and_outside_one_cylinder_touch_at_an_edge() {
    let ops = [
        json!({"id": "c1", "op": "cylinder", "radius": 5, "height": 5, "at": [0, 0, 0]}),
        prism(
            "q1",
            &[[0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 9.0]],
            0.0,
            5.0,
        ),
        json!({"id": "a", "op": "common", "base": "c1", "tools": ["q1"]}),
        json!({"id": "c2", "op": "cylinder", "radius": 5, "height": 5, "at": [0, 0, 0]}),
        prism(
            "q2",
            &[[-9.0, 0.0], [0.0, 0.0], [0.0, 9.0], [-9.0, 9.0]],
            0.0,
            5.0,
        ),
        json!({"id": "b", "op": "cut", "base": "q2", "tools": ["c2"]}),
        json!({"id": "part", "op": "fuse", "base": "a", "tools": ["b"]}),
    ];
    assert_part(&ops, 405.0, 420.5398163397448, 2);
}
