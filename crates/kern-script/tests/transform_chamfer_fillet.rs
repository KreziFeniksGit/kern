//! Regression: rigid and mirror transforms keep chamfered and filleted solids
//! valid, with volume and area unchanged to 1e-9.
//!
//! Worker 6's transform-invariance gate found three `INVALID_RESULT` refusals:
//! rotating `r9_standoff_round_knurl` 37 degrees about `[1,2,3]` failed its
//! boundary check on a chamfer face, and mirroring the plane faces of
//! `r9_standoff_round_knurl` (`[1,2,3]`, `[1,0,0]`, `[0,1,0]`) or
//! `r9_hinge_pin_headed` (`[1,2,3]`, `[0,1,0]`) failed the same way. The
//! chamfered knurl leaves several openings on its periodic cylindrical face
//! at negative `u`, while the outer loop spans `[0, 2 pi)`; the face-domain
//! test shifted only the outer loop into the query's turn, so each opening
//! fell a whole turn away and the material-side probes classified the face
//! wrongly. The transform just turned the chart, exposing that latent hole
//! shift bug; the domains themselves were exact.
//!
//! The random part of the test rebuilds every round-3 fillet recipe, every
//! round-4 chamfer recipe and the two round-9 chamfered knurl/pin parts with
//! two random rigid rotations plus translations and two random reflections,
//! checking both volume and area stay within 1e-9 relative of the base.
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

fn assert_invariant(label: &str, base: &Measured, got: &Measured) {
    let dv = (got.volume - base.volume).abs() / base.volume.abs().max(1.0);
    let da = (got.area - base.area).abs() / base.area.abs().max(1.0);
    assert!(
        dv <= TOLERANCE,
        "{label}: volume {} vs {} (rel {dv:.3e})",
        got.volume,
        base.volume
    );
    assert!(
        da <= TOLERANCE,
        "{label}: area {} vs {} (rel {da:.3e})",
        got.area,
        base.area
    );
}

/// Append one transform operation after the original result and measure it.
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
fn worker6_chamfer_transform_failures_keep_volume_and_area() {
    let knurl_path = "evidence/round9/recipes/r9_standoff_round_knurl.json";
    let knurl = recipe_json(knurl_path);
    let knurl_base = measure_relative("r9_standoff_round_knurl", &knurl);
    let knurl_cases = [
        json!({"id": "rot", "op": "rotate", "angle_deg": 37, "at": [0, 0, 0], "dir": [1, 2, 3], "line": 99}),
        json!({"id": "mir", "op": "mirror", "at": [0, 0, 0], "normal": [1, 2, 3], "line": 99}),
        json!({"id": "mir", "op": "mirror", "at": [0, 0, 0], "normal": [1, 0, 0], "line": 99}),
        json!({"id": "mir", "op": "mirror", "at": [0, 0, 0], "normal": [0, 1, 0], "line": 99}),
    ];
    for (index, op) in knurl_cases.into_iter().enumerate() {
        let got = transformed_measure(&format!("r9_standoff_round_knurl case {index}"), &knurl, op);
        assert_invariant(
            &format!("r9_standoff_round_knurl case {index}"),
            &knurl_base,
            &got,
        );
    }

    let pin_path = "evidence/round9/recipes/r9_hinge_pin_headed.json";
    let pin = recipe_json(pin_path);
    let pin_base = measure_relative("r9_hinge_pin_headed", &pin);
    let pin_cases = [
        json!({"id": "rot", "op": "rotate", "angle_deg": 37, "at": [0, 0, 0], "dir": [1, 2, 3], "line": 99}),
        json!({"id": "mir", "op": "mirror", "at": [0, 0, 0], "normal": [1, 2, 3], "line": 99}),
        json!({"id": "mir", "op": "mirror", "at": [0, 0, 0], "normal": [0, 1, 0], "line": 99}),
    ];
    for (index, op) in pin_cases.into_iter().enumerate() {
        let got = transformed_measure(&format!("r9_hinge_pin_headed case {index}"), &pin, op);
        assert_invariant(
            &format!("r9_hinge_pin_headed case {index}"),
            &pin_base,
            &got,
        );
    }
}

/// Deterministic SplitMix64 so the random transforms are reproducible without
/// a dependency on an external random-number crate.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn uniform(&mut self, low: f64, high: f64) -> f64 {
        let unit = (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64;
        low + (high - low) * unit
    }

    fn vector(&mut self, extent: f64) -> [f64; 3] {
        [
            self.uniform(-extent, extent),
            self.uniform(-extent, extent),
            self.uniform(-extent, extent),
        ]
    }
}

#[test]
fn random_rigid_and_mirror_transforms_preserve_chamfer_and_fillet_volume() {
    let mut parts: Vec<String> = (1..=8)
        .map(|index| format!("evidence/round3/recipes/fil_{index:02}.json"))
        .collect();
    parts.extend((1..=10).map(|index| format!("evidence/round4/recipes/ch_{index:02}.json")));
    parts.push("evidence/round9/recipes/r9_standoff_round_knurl.json".to_string());
    parts.push("evidence/round9/recipes/r9_hinge_pin_headed.json".to_string());
    assert_eq!(parts.len(), 20);

    let mut rng = Rng(0x2026_1220_5A17_0005);
    for part in &parts {
        let recipe = recipe_json(part);
        let base = measure_relative(part, &recipe);
        for index in 0..2 {
            let angle = rng.uniform(10.0, 350.0);
            let axis = rng.vector(1.0);
            let center = rng.vector(20.0);
            let offset = rng.vector(100.0);
            let mut copy = recipe.clone();
            let base_result = copy["result"]
                .as_str()
                .expect("the recipe names a result")
                .to_string();
            let rotated = format!("__rot{index}");
            let moved = format!("__move{index}");
            let ops = copy["ops"]
                .as_array_mut()
                .expect("the recipe has operations");
            ops.push(json!({
                "id": rotated, "op": "rotate", "base": base_result,
                "angle_deg": angle, "at": center, "dir": axis, "line": 98
            }));
            ops.push(json!({
                "id": moved, "op": "translate", "base": rotated,
                "offset": offset, "line": 99
            }));
            copy["result"] = Value::String(moved);
            let label = format!("{part} rigid {index}");
            let got = measure_relative(&label, &copy);
            assert_invariant(&label, &base, &got);
        }
        for index in 0..2 {
            let point = rng.vector(20.0);
            let normal = rng.vector(1.0);
            let op = json!({
                "id": format!("__mir{index}"), "op": "mirror",
                "at": point, "normal": normal, "line": 99
            });
            let label = format!("{part} mirror {index}");
            let got = transformed_measure(&label, &recipe, op);
            assert_invariant(&label, &base, &got);
        }
    }
}
