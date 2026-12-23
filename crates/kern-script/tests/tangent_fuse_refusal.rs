//! Round 25: a boss fused tangent to a shelled box wall, then cut or drilled.
//!
//! The fuse itself is valid: a 20 x 20 x 10 box shelled 2.2 mm open at the top
//! with a r2.8 boss centred at (5, 5) touches the inner walls x = 2.2 and
//! y = 2.2 exactly along generator lines. A later cut window or hole into a
//! wall splits the solid across those zero-width contact lines. The merged
//! kernel carries the tangent seams through the rebuilt base and builds both
//! operations as one valid solid with the exact closed-form mass (worker 1's
//! round-25 candidate-curve fix). Moving the boss 0.2 mm clear or letting it
//! overlap the walls by 0.2 mm still builds the same later cut as one valid
//! solid.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{BuiltShape, Recipe, build_result};
use kern_topo::{measure, validate};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn base_ops(boss_at: [f64; 3], boss_radius: f64) -> Vec<Value> {
    vec![
        json!({"id": "body", "op": "box", "size": [20, 20, 10], "at": [0, 0, 0], "line": 1}),
        json!({"id": "tray", "op": "shell", "base": "body", "thickness": 2.2,
               "open_faces": [{"near": [10, 10, 10]}], "line": 2}),
        json!({"id": "boss", "op": "cylinder", "radius": boss_radius, "height": 6,
               "at": boss_at, "line": 3}),
        json!({"id": "fused", "op": "fuse", "base": "tray", "tools": ["boss"], "line": 4}),
    ]
}

fn cut_with_window(boss_at: [f64; 3], boss_radius: f64) -> Recipe {
    let mut ops = base_ops(boss_at, boss_radius);
    ops.push(json!({"id": "win", "op": "box", "size": [4, 6, 5], "at": [-1, 7, 2], "line": 5}));
    ops.push(json!({"id": "part", "op": "cut", "base": "fused", "tools": ["win"], "line": 6}));
    Recipe::parse(&json!({"ops": ops, "result": "part"}).to_string()).expect("the recipe parses")
}

fn hole_recipe(boss_at: [f64; 3], boss_radius: f64) -> Recipe {
    let mut ops = base_ops(boss_at, boss_radius);
    ops.push(
        json!({"id": "part", "op": "hole", "base": "fused", "diameter": 3, "depth": 2,
                    "positions": [[20, 10, 5]], "dir": [-1, 0, 0], "line": 5}),
    );
    Recipe::parse(&json!({"ops": ops, "result": "part"}).to_string()).expect("the recipe parses")
}

fn fused_properties() -> (f64, f64) {
    let tray_volume = 20.0 * 20.0 * 2.2 + (20.0 * 20.0 - 15.6 * 15.6) * 7.8;
    let tray_area = 20.0 * 20.0
        + 4.0 * 20.0 * 10.0
        + (20.0 * 20.0 - 15.6 * 15.6)
        + 4.0 * 15.6 * 7.8
        + 15.6 * 15.6;
    let boss_volume = PI * 2.8 * 2.8 * 3.8;
    let boss_area = 2.0 * PI * 2.8 * 3.8;
    (tray_volume + boss_volume, tray_area + boss_area)
}

fn assert_tangent_build(recipe: &Recipe, removed_volume: f64, area_change: f64) {
    let built: BuiltShape = build_result(recipe).expect("the tangent-contact boolean builds");
    assert_eq!(built.id, "part");
    validate(&built.shape).expect("the tangent-contact result is a closed valid solid");
    assert_eq!(built.shape.solid_count(), 1, "the result is one solid");
    let mass = measure(&built.shape).expect("the part measures");
    let (fused_volume, fused_area) = fused_properties();
    let expected_volume = fused_volume - removed_volume;
    let expected_area = fused_area + area_change;
    assert!(
        (mass.volume - expected_volume).abs() <= 1e-9 * expected_volume,
        "volume {} should be {expected_volume}",
        mass.volume
    );
    assert!(
        (mass.area - expected_area).abs() <= 1e-9 * expected_area,
        "area {} should be {expected_area}",
        mass.area
    );
}

#[test]
fn a_cut_on_a_tangent_fused_boss_builds_a_valid_solid() {
    let removed = 2.2 * 6.0 * 5.0 + 0.8 * 6.0 * 0.2;
    let added = 1.2 + 11.16 + 11.16 + 13.2 + 18.0;
    let removed_faces = 30.0 + 28.8 + 4.8;
    assert_tangent_build(
        &cut_with_window([5.0, 5.0, 0.0], 2.8),
        removed,
        added - removed_faces,
    );
}

#[test]
fn a_hole_on_a_tangent_fused_boss_builds_a_valid_solid() {
    assert_tangent_build(
        &hole_recipe([5.0, 5.0, 0.0], 2.8),
        PI * 1.5 * 1.5 * 2.0,
        2.0 * PI * 1.5 * 2.0,
    );
}

#[test]
fn a_boss_clear_of_or_overlapping_the_walls_still_builds_the_cut() {
    for (at, radius) in [([5.2, 5.2, 0.0], 2.8), ([5.0, 5.0, 0.0], 3.0)] {
        let recipe = cut_with_window(at, radius);
        let built = build_result(&recipe).expect("the control cut builds");
        assert_eq!(built.id, "part");
        validate(&built.shape).expect("the control cut is a valid solid");
        let mass = measure(&built.shape).expect("the control cut measures");
        assert!(mass.volume > 0.0 && mass.volume.is_finite());
    }
}
