//! Area of a rounded shoulder whose arc is wider than its distance to the
//! axis, after a hole bites its rim: the band lies on a torus that crosses its
//! own axis, where the area density folds.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used)]

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use kern_script::{Recipe, measure_result};
use serde_json::json;

#[test]
fn a_hole_through_the_rim_of_a_round_shoulder_keeps_the_exact_area() {
    let arc = 10.0 * FRAC_1_SQRT_2;
    let recipe = Recipe::parse(
        &json!({"ops": [
            {"id": "body", "op": "revolve", "angle_deg": 360, "polygon": [[0, 0, 0],
             [18, 0, 0], [18, 0, 30], {"arc_through": [8.0 + arc, 0, 30.0 + arc]},
             [8, 0, 40], [0, 0, 40]]},
            {"id": "drill", "op": "cylinder", "at": [7.2, 6.12, -1], "radius": 2.52,
             "height": 54},
            {"id": "part", "op": "cut", "base": "body", "tools": ["drill"]}
        ]})
        .to_string(),
    )
    .unwrap();
    let measured = measure_result(&recipe).unwrap();
    // The shoulder (1400.29501) and the top (198.28912) come from a polar
    // quadrature of the bitten region; the hole wall is FreeCAD's 628.7771,
    // and the rest is elementary.
    let expected = 1_400.295_010_1
        + 198.289_124_7
        + 628.777_10
        + 2.0 * PI * 18.0 * 30.0
        + PI * (18.0 * 18.0 - 2.52 * 2.52);
    assert!(
        (measured.area - expected).abs() < 1e-4,
        "{} is not {expected}",
        measured.area
    );
}
