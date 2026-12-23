//! Regression: a mirror keeps a solid with B-spline surface faces valid and
//! volume/area unchanged.
//!
//! Worker 6's invariance gate found that mirroring `round6:pipe_sweep_diagonal_round`
//! (a sweep with a tilted lead-in, whose walls are B-spline surfaces) refused
//! with "mirroring a B-spline surface face is not supported yet". Moving the
//! poles by the reflection and flipping `same_sense` keeps the exact surface,
//! the parameter chart and the boundary loops; the solid is the exact mirror
//! image.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Measured, Recipe, measure_result};
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const TOLERANCE: f64 = 1e-9;

fn recipe_json(relative: &str) -> Value {
    let path = format!("{ROOT}/{relative}");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn measure_relative(name: &str, recipe: &Value) -> Measured {
    let text = serde_json::to_string(recipe).expect("a JSON value serialises");
    let parsed = Recipe::parse(&text).unwrap_or_else(|error| panic!("{name}: {}", error.message));
    measure_result(&parsed).unwrap_or_else(|error| panic!("{name}: {}", error.message))
}

fn transformed_measure(name: &str, recipe: &Value, op: Value) -> Measured {
    let mut copy = recipe.clone();
    let base_result = copy["result"].as_str().expect("the recipe names a result");
    let mut op = op;
    op["base"] = Value::String(base_result.to_string());
    let id = op["id"]
        .as_str()
        .expect("the transform has an id")
        .to_string();
    copy["ops"]
        .as_array_mut()
        .expect("the recipe has operations")
        .push(op);
    copy["result"] = Value::String(id);
    measure_relative(name, &copy)
}

#[test]
fn mirroring_a_curved_sweep_keeps_exact_volume_and_area() {
    let recipe = recipe_json("evidence/round6/recipes/pipe_sweep_diagonal_round.json");
    let base = measure_relative("pipe_sweep_diagonal_round", &recipe);
    let cases = [
        json!({"id": "mir", "op": "mirror", "at": [0, 0, 0], "normal": [1, 2, 3], "line": 99}),
        json!({"id": "mir", "op": "mirror", "at": [0, 0, 0], "normal": [0, 1, 0], "line": 99}),
        json!({"id": "rot", "op": "rotate", "angle_deg": 37, "at": [0, 0, 0], "dir": [1, 2, 3], "line": 99}),
        json!({"id": "scl", "op": "scale", "factor": 2.5, "at": [0, 0, 0], "line": 99}),
    ];
    for (index, op) in cases.into_iter().enumerate() {
        let got = transformed_measure(&format!("case {index}"), &recipe, op.clone());
        let factor = if op["op"] == "scale" { 2.5 } else { 1.0 };
        let expected_volume = base.volume * factor * factor * factor;
        let expected_area = base.area * factor * factor;
        let dv = (got.volume - expected_volume).abs() / expected_volume.abs().max(1.0);
        let da = (got.area - expected_area).abs() / expected_area.abs().max(1.0);
        assert!(
            dv <= TOLERANCE,
            "case {index}: volume {} vs {expected_volume} (rel {dv:.3e})",
            got.volume
        );
        assert!(
            da <= TOLERANCE,
            "case {index}: area {} vs {expected_area} (rel {da:.3e})",
            got.area
        );
    }
}
