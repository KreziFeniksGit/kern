//! Round 14: a vertical hole through a torus tube.
//!
//! Worker 6's adversarial round 14 (`evidence/round14/`, recipe
//! `torus_vertical_hole.json`) used to answer only "this solid type is not
//! supported yet". A later worker 1 general torus/cylinder trimming fix made
//! the same recipe build as one exact valid solid, matching the closed-form
//! integral of the torus less the cylindrical cutter; this test keeps that
//! result pinned. FreeCAD's refined build is 58967.693892 / 12067.089042, off
//! the exact integral by ~2e-6 relative.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};
use serde_json::json;

#[test]
fn a_vertical_hole_through_a_torus_tube_builds_exactly() {
    let recipe = json!({
        "ops": [
            {"id": "ring", "op": "torus", "radius1": 30.0, "radius2": 10.0, "line": 1},
            {"id": "drilled", "op": "hole", "base": "ring", "diameter": 4.0,
             "at": [30.0, 0.0, 10.0], "depth": 20.0, "line": 2}
        ],
        "result": "drilled"
    });
    let parsed = Recipe::parse(&recipe.to_string()).unwrap();
    let built = build_result(&parsed).expect("a vertical hole through a torus tube builds");
    validate(&built.shape).expect("the drilled torus is a valid solid");
    let mass = measure(&built.shape).expect("the drilled torus measures");
    let volume = 58967.56175976107_f64;
    let area = 12067.06064841624_f64;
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
}
