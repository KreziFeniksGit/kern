//! Regression: hole-heavy linear and polar patterns stay exact.
//!
//! Plates with a linear row of holes and cylinders/flanges with a polar ring
//! of holes are the slow case for validation and the boolean face builder:
//! the cap faces have one outer wire and one wire per hole, and the sampled
//! chart loops have hundreds of chords each. The speed-ups there (convex chart
//! triangulation for the estimate, bucketed hole-in-loop tests, a bounded
//! scanline sample search and a closed form for parallel full circles) must
//! keep the reported volume and area equal to the closed-form values.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Measured, Recipe, measure_result};
use serde_json::{Value, json};
use std::f64::consts::PI;

const TOLERANCE: f64 = 1e-9;

fn measure(name: &str, recipe: Value) -> Measured {
    let text = serde_json::to_string(&recipe).expect("a JSON value serialises");
    let parsed = Recipe::parse(&text).unwrap_or_else(|error| panic!("{name}: {}", error.message));
    measure_result(&parsed).unwrap_or_else(|error| panic!("{name}: {}", error.message))
}

fn check(name: &str, measured: &Measured, volume: f64, area: f64) {
    let dv = (measured.volume - volume).abs() / volume.abs().max(1.0);
    let da = (measured.area - area).abs() / area.abs().max(1.0);
    assert!(
        dv <= TOLERANCE,
        "{name}: volume {} vs closed form {volume} (rel {dv:.3e})",
        measured.volume
    );
    assert!(
        da <= TOLERANCE,
        "{name}: area {} vs closed form {area} (rel {da:.3e})",
        measured.area
    );
}

fn plate_recipe(count: usize) -> (Value, f64, f64) {
    let length = (count as f64) * 2.0 + 10.0;
    let width = 40.0_f64;
    let height = 5.0_f64;
    let radius = 0.5_f64;
    let hole_area = PI * radius * radius;
    let holes = count as f64;
    let volume = length * width * height - holes * hole_area * height;
    let area = 2.0 * (length * width - holes * hole_area)
        + 2.0 * (length + width) * height
        + holes * 2.0 * PI * radius * height;
    let recipe = json!({
        "ops": [
            {"id": "plate", "op": "box", "size": [length, width, height], "at": [0, 0, 0], "line": 1},
            {"id": "hole", "op": "cylinder", "radius": radius, "height": height, "at": [5, 20, 0], "line": 2},
            {"id": "drilled", "op": "linear", "base": "plate", "tool": "hole",
             "count": count, "step": [2, 0, 0], "mode": "cut", "line": 3}
        ],
        "result": "drilled"
    });
    (recipe, volume, area)
}

fn cylinder_recipe(count: usize) -> (Value, f64, f64) {
    let outer = 60.0_f64;
    let ring = 50.0_f64;
    let height = 8.0_f64;
    let radius = 0.5_f64;
    let hole_area = PI * radius * radius;
    let holes = count as f64;
    let volume = PI * (outer * outer - holes * radius * radius) * height;
    let area = 2.0 * (PI * outer * outer - holes * hole_area)
        + 2.0 * PI * outer * height
        + holes * 2.0 * PI * radius * height;
    let recipe = json!({
        "ops": [
            {"id": "cyl", "op": "cylinder", "radius": outer, "height": height, "at": [0, 0, 0], "line": 1},
            {"id": "hole", "op": "cylinder", "radius": radius, "height": height, "at": [ring, 0, 0], "line": 2},
            {"id": "drilled", "op": "polar", "base": "cyl", "tool": "hole",
             "count": count, "at": [0, 0, 0], "dir": [0, 0, 1], "angle_deg": 360,
             "mode": "cut", "line": 3}
        ],
        "result": "drilled"
    });
    (recipe, volume, area)
}

fn flange_recipe(count: usize) -> (Value, f64, f64) {
    let outer = 65.0_f64;
    let bore = 20.0_f64;
    let ring = 52.0_f64;
    let height = 8.0_f64;
    let radius = 0.5_f64;
    let hole_area = PI * radius * radius;
    let holes = count as f64;
    let volume = PI * (outer * outer - bore * bore - holes * radius * radius) * height;
    let area = 2.0 * (PI * outer * outer - PI * bore * bore - holes * hole_area)
        + 2.0 * PI * outer * height
        + 2.0 * PI * bore * height
        + holes * 2.0 * PI * radius * height;
    let recipe = json!({
        "ops": [
            {"id": "disk", "op": "cylinder", "radius": outer, "height": height, "at": [0, 0, 0], "line": 1},
            {"id": "bore", "op": "cylinder", "radius": bore, "height": height, "at": [0, 0, 0], "line": 2},
            {"id": "flange", "op": "cut", "base": "disk", "tools": ["bore"], "line": 3},
            {"id": "bolt", "op": "cylinder", "radius": radius, "height": height, "at": [ring, 0, 0], "line": 4},
            {"id": "drilled", "op": "polar", "base": "flange", "tool": "bolt",
             "count": count, "at": [0, 0, 0], "dir": [0, 0, 1], "angle_deg": 360,
             "mode": "cut", "line": 5}
        ],
        "result": "drilled"
    });
    (recipe, volume, area)
}

#[test]
fn linear_plate_hole_rows_match_closed_form() {
    for count in [50, 100, 200] {
        let name = format!("plate_linear_{count}");
        let (recipe, volume, area) = plate_recipe(count);
        let measured = measure(&name, recipe);
        check(&name, &measured, volume, area);
    }
}

#[test]
fn polar_cylinder_hole_rings_match_closed_form() {
    for count in [50, 100, 200] {
        let name = format!("cylinder_polar_{count}");
        let (recipe, volume, area) = cylinder_recipe(count);
        let measured = measure(&name, recipe);
        check(&name, &measured, volume, area);
    }
}

#[test]
fn polar_flange_hole_rings_match_closed_form() {
    for count in [50, 100, 200] {
        let name = format!("flange_polar_{count}");
        let (recipe, volume, area) = flange_recipe(count);
        let measured = measure(&name, recipe);
        check(&name, &measured, volume, area);
    }
}
