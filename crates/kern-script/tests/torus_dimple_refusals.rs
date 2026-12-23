//! Regression: a torus cutting a box-and-prism solid is refused, not mis-boxed.
//!
//! Found by the differential tester (`evidence/difftest/findings/s100_0017.json`).
//! The block `a` (16.88 x 15 x 23 at (-8.5, -7.5, -11.5)) and the prism `b`
//! fuse to a stepped plate; the torus `c` (R 6.5, r 2 at (-1.256, -4.07, 9)
//! about z) then cuts `u` over its top. The volume always came out right to
//! 3e-8, but the box came out with `ymin = -10.548888994` instead of the
//! block's own `-7.5000001`: the kept band of the torus face is bounded by
//! loops that wind around the torus and cross its tube seam, and the
//! chart-area face builder read those loops as an over-wide parameter box, so
//! the STEP face (and with it the box) reached past the solid.
//!
//! The winding/tube-seam check in `build_patch_faces` now names that band and
//! refuses the boolean before any face is built, so this recipe is refused
//! instead of written wrong. Torus placements and sizes around it were searched
//! (translate the torus by up to 1.5, R by 1, r by 0.5): every one either
//! builds as the same band and is refused, or misses the solid, so no nearby
//! recipe still produces the bad box. A plain torus still builds, and a small
//! dimple cut into a plate still builds, which is what the last two tests
//! guard: the refusal must stay about the winding band, not about the torus.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{ErrorCode, KernelError, Recipe, build_result};
use kern_topo::{Shape, measure};
use serde_json::{Value, json};

/// The finding's recipe, with the torus's placement and radii as arguments.
fn finding(torus_at: [f64; 3], major: f64, minor: f64) -> Value {
    json!({
        "ops": [
            {"id": "a", "op": "box", "size": [16.88, 15.0, 23.0],
             "at": [-8.5, -7.5, -11.5], "line": 1},
            {"id": "b", "op": "prism",
             "polygon": [[6.0, 3.75, -8.754], [6.0, 12.25, -5.254],
                         [6.0, 9.394, 7.754], [6.0, 3.75, 7.754]],
             "vector": [-19.0, 0, 0], "line": 2},
            {"id": "u", "op": "fuse", "base": "a", "tools": ["b"], "line": 3},
            {"id": "c", "op": "torus", "radius1": major, "radius2": minor,
             "at": torus_at, "dir": [0, 0, 1], "line": 4},
            {"id": "v", "op": "cut", "base": "u", "tools": ["c"], "line": 5}
        ],
        "result": "v"
    })
}

fn build(recipe: &Value) -> Result<Shape, KernelError> {
    let parsed = Recipe::parse(&recipe.to_string())?;
    Ok(build_result(&parsed)?.shape)
}

fn refusal(recipe: &Value) -> KernelError {
    match build(recipe) {
        Ok(_) => panic!("the winding torus band must be refused, not built"),
        Err(error) => error,
    }
}

fn assert_winding_refusal(recipe: &Value) {
    let error = refusal(recipe);
    assert_eq!(error.code, ErrorCode::NotImplemented, "{}", error.message);
    assert_eq!(error.op, "v");
    assert_eq!(error.line, 5);
    assert!(error.message.contains("torus"), "{}", error.message);
}

#[test]
fn the_finding_is_refused_naming_the_torus_band() {
    assert_winding_refusal(&finding([-1.256, -4.07, 9.0], 6.5, 2.0));
}

#[test]
fn nearby_torus_placements_are_refused_too() {
    // The same band, moved or resized by less than the feature itself: each
    // still winds around the torus, so each is still refused rather than
    // written with the over-wide box the finding recorded.
    let base = [-1.256, -4.07, 9.0];
    let moves = [
        ([base[0] + 1.0, base[1], base[2]], 6.5, 2.0),
        ([base[0] - 1.0, base[1], base[2]], 6.5, 2.0),
        ([base[0], base[1] + 1.0, base[2]], 6.5, 2.0),
        ([base[0], base[1] - 1.0, base[2]], 6.5, 2.0),
        ([base[0], base[1], base[2] - 1.5], 6.5, 2.0),
        ([base[0], base[1], base[2] + 1.5], 6.5, 2.0),
        (base, 7.5, 2.0),
        (base, 5.5, 2.0),
        (base, 6.5, 1.5),
    ];
    for (at, major, minor) in moves {
        assert_winding_refusal(&finding(at, major, minor));
    }
}

#[test]
fn a_plain_torus_still_builds() {
    // A cut whose tool misses the solid leaves the torus whole: 2 pi^2 R r^2
    // = 52 pi^2 for R 6.5, r 2, and 4 pi^2 R r for the area, which is the same
    // number at r = 2.
    let recipe = json!({
        "ops": [
            {"id": "a", "op": "torus", "radius1": 6.5, "radius2": 2.0,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "b", "op": "box", "size": [2, 2, 2], "at": [20, 20, 20], "line": 2},
            {"id": "v", "op": "cut", "base": "a", "tools": ["b"], "line": 3}
        ],
        "result": "v"
    });
    let shape = build(&recipe).expect("a torus away from the box still builds");
    let mass = measure(&shape).unwrap();
    let volume = 52.0 * PI * PI;
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} vs 52 pi^2 = {volume}",
        mass.volume
    );
    assert!(
        (mass.area - volume).abs() <= 1e-9 * volume,
        "area {} vs 4 pi^2 R r = {volume}",
        mass.area
    );
}

#[test]
fn a_small_dimple_in_a_plate_still_builds() {
    // The top of the same torus takes one corner off a small plate. That band
    // is bounded by a latitude-like loop the face builder can read, so it
    // builds; the block's own 2 x 2 x 1 = 4 has to shrink, and it cannot lose
    // more than the tube reaches into it.
    let recipe = json!({
        "ops": [
            {"id": "a", "op": "box", "size": [2, 2, 1], "at": [-1, 5.5, 1.5], "line": 1},
            {"id": "c", "op": "torus", "radius1": 6.5, "radius2": 2.0,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 2},
            {"id": "v", "op": "cut", "base": "a", "tools": ["c"], "line": 3}
        ],
        "result": "v"
    });
    let shape = build(&recipe).expect("a small dimple still builds");
    let mass = measure(&shape).unwrap();
    assert!(
        mass.volume > 0.0 && mass.volume < 4.0,
        "the 4 unit block lost {} to the torus",
        4.0 - mass.volume
    );
    assert!(mass.area > 0.0);
}
