//! Regression: round-26 wrong result on an oversized circular-rim chamfer,
//! and the matching axis-crossing refusal for rim fillets.
//!
//! On a cylinder end rim of radius R a 45-degree chamfer with distance
//! `d > R` used to build a funnel: the builder kept the unsigned distance of
//! the planar trim point from the axis, so a trim that crossed the axis came
//! back as radius `|R - d|` on the far side. On a radius 6, height 10
//! cylinder that was +15.74 % volume at d 7, +46.30 % at d 8 and +108.33 %
//! at d 9 (closed forms in `evidence/round26/analytic_checks.json`). A trim
//! that reaches or passes the rim axis is now refused by name instead.
//!
//! A concave rim is unaffected: a chamfer on a hole's top rim moves the
//! planar trim outward, so a distance larger than the hole radius still
//! builds the exact countersink-like cone and matches FreeCAD.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{ErrorCode, Recipe, build_result};
use kern_topo::measure;
use serde_json::{Value, json};

fn parse(value: &Value) -> Recipe {
    Recipe::parse(&value.to_string()).expect("the recipe parses")
}

fn rim_blend(op: &str, field: &str, size: f64) -> Value {
    json!({
        "ops": [
            {"id": "c", "op": "cylinder", "radius": 6, "height": 10, "line": 1},
            {"id": "s", "op": op, "base": "c", field: size,
             "edges": [{"near": [6, 0, 10]}], "line": 2}
        ],
        "result": "s"
    })
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn an_oversized_chamfer_on_a_circular_rim_is_refused() {
    // d = 5 < R = 6 still builds the exact chamfer. FreeCAD 1.1.4:
    // volume 790.6341511534313, area 460.23539023375275.
    let built = build_result(&parse(&rim_blend("chamfer", "distance", 5.0)))
        .expect("a chamfer that fits the rim builds");
    let mass = measure(&built.shape).expect("the chamfer measures");
    assert_close(mass.volume, 790.6341511534313, "d=5 volume");
    assert_close(mass.area, 460.2353902337528, "d=5 area");

    // d >= R reaches or passes the axis: refused, never a funnel.
    for d in [6.0, 7.0, 8.0, 9.0, 20.0] {
        let error = build_result(&parse(&rim_blend("chamfer", "distance", d)))
            .expect_err("a chamfer at or past the rim radius is refused");
        assert_eq!(error.code, ErrorCode::NotImplemented, "d={d}");
        assert_eq!(error.op, "s", "d={d}");
        assert!(
            error.message.contains("reaches the edge's axis"),
            "d={d}: the refusal names the axis crossing: {}",
            error.message
        );
    }
}

#[test]
fn the_round_26_stepped_shaft_oversized_chamfer_is_refused() {
    let mut recipe: Value = serde_json::from_str(include_str!(
        "../../../evidence/round22/recipes/w22_blend_stepped_shaft_fillet_chamfer.json"
    ))
    .expect("the round-22 recipe is valid JSON");
    recipe["ops"][4]["distance"] = json!(8.0);
    let error = build_result(&parse(&recipe))
        .expect_err("chamfer_d=8 larger than the upper radius 6 is refused");
    assert_eq!(error.code, ErrorCode::NotImplemented);
    assert_eq!(error.op, "shaft");
    assert!(
        error.message.contains("reaches the edge's axis"),
        "the refusal names the axis crossing: {}",
        error.message
    );

    // The same recipe with a distance that fits still builds.
    recipe["ops"][4]["distance"] = json!(5.0);
    let built = build_result(&parse(&recipe)).expect("chamfer_d=5 builds");
    let mass = measure(&built.shape).expect("the stepped shaft measures");
    assert_close(mass.volume, 9370.536847920415, "stepped shaft d=5 volume");
    assert_close(mass.area, 2842.3966593927566, "stepped shaft d=5 area");
}

#[test]
fn an_oversized_fillet_on_a_circular_rim_is_refused() {
    // r = 5 < R = 6 builds and matches FreeCAD 1.1.4 (966.3640837268781 /
    // 511.16214208314636); only STEP export refuses a folded torus patch.
    let built = build_result(&parse(&rim_blend("fillet", "radius", 5.0)))
        .expect("a fillet that fits the rim builds");
    let mass = measure(&built.shape).expect("the fillet measures");
    assert_close(mass.volume, 966.3640837268781, "r=5 volume");
    assert_close(mass.area, 511.16214208314636, "r=5 area");

    for r in [6.0, 7.0, 9.0, 20.0] {
        let error = build_result(&parse(&rim_blend("fillet", "radius", r)))
            .expect_err("a fillet at or past the rim radius is refused");
        assert_eq!(error.code, ErrorCode::NotImplemented, "r={r}");
        assert_eq!(error.op, "s", "r={r}");
        assert!(
            error.message.contains("fillet"),
            "r={r}: the refusal names the fillet: {}",
            error.message
        );
    }
}

#[test]
fn a_chamfer_on_a_cone_rim_that_passes_the_apex_is_refused() {
    // Small end of a cone (r1 = 8 at the bottom, r2 = 4 at the top, h = 10).
    let cone = |d: f64| {
        json!({
            "ops": [
                {"id": "c", "op": "cone", "radius1": 8, "radius2": 4, "height": 10, "line": 1},
                {"id": "s", "op": "chamfer", "base": "c", "distance": d,
                 "edges": [{"near": [4, 0, 10]}], "line": 2}
            ],
            "result": "s"
        })
    };
    build_result(&parse(&cone(3.9))).expect("a distance below the top radius builds");
    for d in [4.0, 5.0] {
        let error = build_result(&parse(&cone(d)))
            .expect_err("a distance at or past the top radius crosses the axis");
        assert_eq!(error.code, ErrorCode::NotImplemented, "d={d}");
        assert!(
            error.message.contains("reaches the edge's axis"),
            "{}",
            error.message
        );
    }
}

#[test]
fn a_chamfer_on_a_hole_rim_may_exceed_the_hole_radius() {
    // The planar trim on a hole rim moves radially outward, so d = 5 > r = 3
    // is a valid 45-degree widening of the hole mouth. FreeCAD 1.1.4:
    // volume 3350.737518258109, area 1709.270077494349.
    let recipe: Value = json!({
        "ops": [
            {"id": "b", "op": "box", "size": [20, 20, 10], "line": 1},
            {"id": "h", "op": "cylinder", "radius": 3, "height": 10,
             "at": [10, 10, 0], "line": 2},
            {"id": "c", "op": "cut", "base": "b", "tools": ["h"], "line": 3},
            {"id": "s", "op": "chamfer", "base": "c", "distance": 5,
             "edges": [{"near": [13, 10, 10]}], "line": 4}
        ],
        "result": "s"
    });
    let built = build_result(&parse(&recipe)).expect("the widened hole mouth builds");
    let mass = measure(&built.shape).expect("the widened hole mouth measures");
    assert_close(mass.volume, 3350.737518258109, "hole d=5 volume");
    assert_close(mass.area, 1709.270077494349, "hole d=5 area");
}
