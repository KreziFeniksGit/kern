//! The `loft` and `sweep` recipe operations: measured numbers, named refusals
//! and STEP round trips.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, measure_result};
use serde_json::{Value, json};

fn recipe(value: Value) -> Recipe {
    Recipe::parse(&value.to_string())
        .unwrap_or_else(|error| panic!("recipe does not parse: {}", error.message))
}

fn failure(value: Value) -> kern_script::KernelError {
    let recipe = recipe(value);
    let built = kern_script::build_result(&recipe);
    match built {
        Err(error) => error,
        Ok(_) => panic!("recipe unexpectedly built a solid"),
    }
}

#[test]
fn a_square_loft_matches_the_tester_measurement() {
    let recipe = recipe(json!({
        "ops": [{
            "id": "frustum", "op": "loft", "line": 2,
            "sections": [
                [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
                [[2, 2, 10], [8, 2, 10], [8, 8, 10], [2, 8, 10]]
            ]
        }],
        "result": "frustum"
    }));
    let measured = measure_result(&recipe).unwrap();
    assert_eq!(measured.id, "frustum");
    assert!(
        (measured.volume - 653.333333333333).abs() < 1e-6,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 462.337248869938).abs() < 1e-6,
        "{}",
        measured.area
    );
}

#[test]
fn a_straight_sweep_matches_the_tester_measurement() {
    let recipe = recipe(json!({
        "ops": [{
            "id": "post", "op": "sweep", "line": 2,
            "profile": [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]],
            "path": [[0, 0, 0], [0, 0, 20]]
        }],
        "result": "post"
    }));
    let measured = measure_result(&recipe).unwrap();
    assert_eq!(measured.id, "post");
    assert!(
        (measured.volume - 320.0).abs() < 1e-9,
        "{}",
        measured.volume
    );
    assert!((measured.area - 352.0).abs() < 1e-9, "{}", measured.area);
}

#[test]
fn an_elbow_sweep_builds_and_round_trips_through_step() {
    let recipe = recipe(json!({
        "ops": [{
            "id": "elbow", "op": "sweep", "line": 3,
            "profile": [[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]],
            "path": [[0, 0, 0], [0, 0, 20], [20, 0, 20]]
        }],
        "result": "elbow"
    }));
    let built = kern_script::build_result(&recipe).unwrap();
    let before = kern_topo::measure(&built.shape).unwrap();
    assert!((before.volume - 640.0).abs() < 1e-9, "{}", before.volume);
    let text = kern_step::write(&built.shape).unwrap();
    let read = kern_step::read(&text).unwrap();
    let after = kern_topo::measure(&read).unwrap();
    assert!(
        (after.volume - before.volume).abs() < 1e-6,
        "{}",
        after.volume
    );
    assert!((after.area - before.area).abs() < 1e-6, "{}", after.area);
    assert!(kern_topo::validate(&read).is_ok());
}

#[test]
fn a_loft_can_be_cut_by_a_cylinder() {
    let recipe = recipe(json!({
        "ops": [
            {
                "id": "block", "op": "loft", "line": 2,
                "sections": [
                    [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
                    [[2, 2, 10], [8, 2, 10], [8, 8, 10], [2, 8, 10]]
                ]
            },
            {
                "id": "drill", "op": "cylinder", "radius": 1, "height": 12,
                "at": [5, 5, -1], "line": 3
            },
            {
                "id": "part", "op": "cut", "base": "block", "tools": ["drill"], "line": 4
            }
        ],
        "result": "part"
    }));
    let measured = measure_result(&recipe).unwrap();
    // A 10 mm deep hole of radius 1 inside both square faces.
    let removed = std::f64::consts::PI * 1.0 * 10.0;
    assert!(
        (measured.volume - (653.333333333333 - removed)).abs() < 1e-4,
        "{}",
        measured.volume
    );
}

#[test]
fn loft_and_sweep_refuse_bad_input_with_named_codes() {
    // Loft with too few sections.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 4, "sections": []}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert_eq!(error.op, "l");
    assert_eq!(error.line, 4);

    // Loft with mismatched corner counts.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            [[0, 0, 0], [10, 0, 0], [10, 10, 0]],
            [[0, 0, 10], [10, 0, 10], [10, 10, 10], [0, 10, 10]]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("same number of corners"),
        "{}",
        error.message
    );

    // Loft with a non-planar section.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
            [[2, 2, 10], [8, 2, 10], [8, 8, 11], [2, 8, 10]]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("plane"), "{}", error.message);

    // Loft whose second section lies behind the first.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
            [[2, 2, -10], [8, 2, -10], [8, 8, -10], [2, 8, -10]]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("behind")
            || error.message.contains("ordered")
            || error.message.contains("wound the wrong way")
            || error.message.contains("direction"),
        "{}",
        error.message
    );

    // A bow-tie section is self-intersecting.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            [[0, 0, 0], [10, 10, 0], [10, 0, 0], [0, 10, 0]],
            [[2, 2, 10], [8, 2, 10], [8, 8, 10], [2, 8, 10]]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);

    // Loft with reversed winding on a section.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
            [[2, 8, 10], [8, 8, 10], [8, 2, 10], [2, 2, 10]]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("wound the wrong way"),
        "{}",
        error.message
    );

    // Sweep with a single path point.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 4,
            "profile": [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]],
            "path": [[0, 0, 0]]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert_eq!(error.op, "s");
    assert_eq!(error.line, 4);

    // Sweep path along the profile plane.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]],
            "path": [[0, 0, 0], [10, 0, 0]]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("profile's plane"),
        "{}",
        error.message
    );

    // Sweep turn too tight for the profile size.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": [[-10, -10, 0], [10, -10, 0], [10, 10, 0], [-10, 10, 0]],
            "path": [[0, 0, 0], [0, 0, 5], [20, 0, 5]]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("mitre"), "{}", error.message);

    // Arc entries in a loft section or sweep profile are not built.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": [[0, 0, 0], [4, 0, 0], {"arc_through": [4, 2, 0]}, [4, 4, 0], [0, 4, 0]],
            "path": [[0, 0, 0], [0, 0, 20]]}]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);
    assert!(error.message.contains("arc_through"), "{}", error.message);

    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            [[0, 0, 0], [10, 0, 0], {"arc_through": [12, 5, 0]}, [10, 10, 0], [0, 10, 0]],
            [[2, 2, 10], [8, 2, 10], {"arc_through": [9, 5, 10]}, [8, 8, 10], [2, 8, 10]]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);
}

#[test]
fn unknown_fields_in_a_sweep_profile_or_loft_section_are_refused() {
    let error = Recipe::parse(
        &json!({
            "ops": [{"id": "s", "op": "sweep", "line": 2,
                "profile": [[0, 0, 0], [4, 0, 0], {"arc_thru": [4, 2, 0]}, [0, 4, 0]],
                "path": [[0, 0, 0], [0, 0, 20]]}]
        })
        .to_string(),
    )
    .unwrap_err();
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("arc_thru"), "{}", error.message);

    let error = Recipe::parse(
        &json!({
            "ops": [{"id": "l", "op": "loft", "line": 2,
                "sections": [
                    [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
                    [[2, 2, 10], [8, 2, 10], {"through": [9, 8, 10]}, [2, 8, 10]]
                ]}]
        })
        .to_string(),
    )
    .unwrap_err();
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("through"), "{}", error.message);
}

// ---------------------------------------------------------------------------
// Curved shapes through the recipe layer: circular lofts and round sweeps.
// ---------------------------------------------------------------------------

fn circle(r: f64, z: f64) -> Value {
    json!([
        [-r, 0.0, z],
        {"arc_through": [0.0, -r, z]},
        [r, 0.0, z],
        {"arc_through": [0.0, r, z]}
    ])
}

fn circle_at(cx: f64, cy: f64, r: f64, z: f64) -> Value {
    json!([
        [cx - r, cy, z],
        {"arc_through": [cx, cy - r, z]},
        [cx + r, cy, z],
        {"arc_through": [cx, cy + r, z]}
    ])
}

fn rect_json(cx: f64, cy: f64, z: f64, w: f64, h: f64, rot_deg: f64) -> Value {
    let base = [
        (-w / 2.0, -h / 2.0),
        (w / 2.0, -h / 2.0),
        (w / 2.0, h / 2.0),
        (-w / 2.0, h / 2.0),
    ];
    let angle = rot_deg.to_radians();
    let (c, s) = (angle.cos(), angle.sin());
    Value::Array(
        base.iter()
            .map(|(x, y)| json!([cx + x * c - y * s, cy + x * s + y * c, z]))
            .collect(),
    )
}

fn step_round_trip(name: &str, shape: &kern_topo::Shape) {
    let before = kern_topo::measure(shape).unwrap();
    let text = kern_step::write(shape).unwrap_or_else(|error| panic!("{name}: write: {error:?}"));
    let read = kern_step::read(&text).unwrap_or_else(|error| panic!("{name}: read: {error}"));
    assert!(
        kern_topo::validate(&read).is_ok(),
        "{name}: invalid after STEP"
    );
    let after = kern_topo::measure(&read).unwrap();
    assert!(
        (after.volume - before.volume).abs() < 1e-6,
        "{name}: volume {} -> {}",
        before.volume,
        after.volume
    );
    assert!(
        (after.area - before.area).abs() < 1e-6,
        "{name}: area {} -> {}",
        before.area,
        after.area
    );
    assert_eq!(
        read.faces().len(),
        shape.faces().len(),
        "{name}: face count"
    );
}

#[test]
fn a_circle_loft_recipe_is_an_exact_frustum_and_round_trips() {
    let recipe = recipe(json!({
        "params": {"base": 10, "top": "base / 2", "height": 20},
        "ops": [{
            "id": "post", "op": "loft", "line": 2,
            "sections": [
                [[-10, 0, 0], {"arc_through": [0, -10, 0]}, [10, 0, 0], {"arc_through": [0, 10, 0]}],
                [[-5, 0, "height"], {"arc_through": [0, -5, "height"]}, [5, 0, "height"], {"arc_through": [0, 5, "height"]}]
            ]
        }],
        "result": "post"
    }));
    let measured = measure_result(&recipe).unwrap();
    assert_eq!(measured.id, "post");
    assert!(
        (measured.volume - 3665.1914288).abs() < 1e-5,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 1364.182957).abs() < 1e-5,
        "{}",
        measured.area
    );
    let built = kern_script::build_result(&recipe).unwrap();
    assert_eq!(built.shape.faces().len(), 3);
    step_round_trip("frustum", &built.shape);
}

fn check_loft_recipe(name: &str, recipe: &Recipe, volume: f64, area: f64, faces: usize) {
    let measured =
        measure_result(recipe).unwrap_or_else(|error| panic!("{name}: {}", error.message));
    assert!(
        (measured.volume - volume).abs() <= 1e-6 * volume.abs(),
        "{name}: volume {} but expected {volume}",
        measured.volume
    );
    assert!(
        (measured.area - area).abs() <= 1e-6 * area.abs(),
        "{name}: area {} but expected {area}",
        measured.area
    );
    let built = kern_script::build_result(recipe)
        .unwrap_or_else(|error| panic!("{name}: build: {}", error.message));
    assert_eq!(built.shape.faces().len(), faces, "{name}: face count");
    step_round_trip(name, &built.shape);
}

#[test]
fn general_loft_recipes_build_mixed_and_twisted_sections_and_round_trip() {
    let loft = |sections: Vec<Value>, ruled: Option<bool>| -> Recipe {
        let mut op = json!({"id": "l", "op": "loft", "line": 2, "sections": sections});
        if let Some(ruled) = ruled {
            op["ruled"] = json!(ruled);
        }
        recipe(json!({"ops": [op], "result": "l"}))
    };

    // Circle to rectangle: two sections are ruled whichever way ruled is set.
    let rect = rect_json(0.0, 0.0, 10.0, 12.0, 8.0, 0.0);
    check_loft_recipe(
        "circle to rectangle (default ruled)",
        &loft(vec![circle(5.0, 0.0), rect.clone()], None),
        876.9046739436066,
        526.721936750344,
        8,
    );
    check_loft_recipe(
        "circle to rectangle (ruled false)",
        &loft(vec![circle(5.0, 0.0), rect.clone()], Some(false)),
        876.9046739436066,
        526.721936750344,
        8,
    );
    check_loft_recipe(
        "circle to offset square",
        &loft(
            vec![circle(5.0, 0.0), rect_json(3.0, 2.0, 10.0, 8.0, 8.0, 0.0)],
            None,
        ),
        715.2170721800558,
        464.81217702401,
        8,
    );

    // Shifted and scaled circles need a general B-spline surface.
    check_loft_recipe(
        "shifted circles",
        &loft(vec![circle(5.0, 0.0), circle_at(3.0, 1.0, 5.0, 10.0)], None),
        785.3981640540685,
        478.95143785696644,
        4,
    );
    check_loft_recipe(
        "shifted and scaled circles",
        &loft(
            vec![circle(5.0, 0.0), circle_at(3.0, 1.0, 3.0, 10.0)],
            Some(true),
        ),
        513.1268005065697,
        368.9588426366437,
        4,
    );

    // Circle, offset rectangle, circle: ruled bands or one smooth skin.
    let rect_mid = rect_json(1.0, 0.0, 10.0, 12.0, 8.0, 0.0);
    let crc = vec![circle(5.0, 0.0), rect_mid.clone(), circle(3.0, 25.0)];
    check_loft_recipe(
        "circle rectangle circle ruled",
        &loft(crc.clone(), None),
        1763.8711008084656,
        899.7355469026439,
        14,
    );
    check_loft_recipe(
        "circle rectangle circle smooth",
        &loft(crc, Some(false)),
        1949.2617526166805,
        975.3138088361338,
        8,
    );

    // Three smooth circles: a free-form skin, not the legacy cone frusta.
    check_loft_recipe(
        "three smooth circles",
        &loft(
            vec![
                circle_at(0.0, 0.0, 5.0, 0.0),
                circle_at(1.0, 0.0, 4.0, 10.0),
                circle_at(1.0, 1.0, 3.0, 20.0),
            ],
            Some(false),
        ),
        1026.2536014586979,
        613.4167894927473,
        4,
    );

    // Four sections mixing circles with a rotated rectangle.
    let mixed = vec![
        circle(5.0, 0.0),
        rect_json(0.0, 0.0, 10.0, 12.0, 8.0, 0.0),
        rect_json(1.0, 0.0, 20.0, 8.0, 8.0, 30.0),
        circle(4.0, 30.0),
    ];
    check_loft_recipe(
        "circle rect rotated rect circle ruled",
        &loft(mixed.clone(), None),
        2254.1692167070278,
        1110.791248478615,
        32,
    );
    check_loft_recipe(
        "circle rect rotated rect circle smooth",
        &loft(mixed, Some(false)),
        2282.535853195356,
        1171.5887020870991,
        12,
    );

    // Four sections with two offset rectangles between the circles.
    check_loft_recipe(
        "circle offset rects circle smooth",
        &loft(
            vec![
                circle(5.0, 0.0),
                rect_json(0.0, 0.0, 10.0, 12.0, 8.0, 0.0),
                rect_json(2.0, 1.0, 20.0, 10.0, 6.0, 0.0),
                circle(4.0, 30.0),
            ],
            Some(false),
        ),
        2250.0528354381995,
        1160.763220655053,
        9,
    );

    // Offset rectangles only, smooth.
    check_loft_recipe(
        "three offset rectangles smooth",
        &loft(
            vec![
                rect_json(0.0, 0.0, 0.0, 10.0, 10.0, 0.0),
                rect_json(1.0, 0.0, 5.0, 9.0, 8.0, 0.0),
                rect_json(2.0, 1.0, 10.0, 7.0, 7.0, 0.0),
            ],
            Some(false),
        ),
        728.666254205492,
        498.26602862978143,
        6,
    );

    // Three twisted squares: ruled bilinear bands or a smooth skin.
    let twist = vec![
        rect_json(0.0, 0.0, 0.0, 4.0, 4.0, 0.0),
        rect_json(0.0, 0.0, 10.0, 4.0, 4.0, 45.0),
        rect_json(0.0, 0.0, 20.0, 4.0, 4.0, 90.0),
    ];
    check_loft_recipe(
        "twisted squares ruled",
        &loft(twist.clone(), Some(true)),
        288.75805665989844,
        337.1970032784006,
        10,
    );
    check_loft_recipe(
        "twisted squares smooth",
        &loft(twist, Some(false)),
        316.3397786612521,
        351.4634571407655,
        6,
    );
}

#[test]
fn a_bent_tube_recipe_builds_hollow_and_solid_and_round_trips() {
    // Quarter arc R10, tube R3 / r2.
    let bend_recipe = recipe(json!({
        "ops": [{
            "id": "bend", "op": "sweep", "line": 2,
            "profile": circle(3.0, 0.0),
            "holes": [circle(2.0, 0.0)],
            "path": [
                [0, 0, 0],
                {"arc_through": [10.0 - 10.0 * 0.5_f64.sqrt(), 0, 10.0 * 0.5_f64.sqrt()]},
                [10, 0, 10]
            ]
        }],
        "result": "bend"
    }));
    let measured = measure_result(&bend_recipe).unwrap();
    assert!(
        (measured.volume - 246.740110).abs() < 1e-5,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 524.896147).abs() < 1e-5,
        "{}",
        measured.area
    );
    let built = kern_script::build_result(&bend_recipe).unwrap();
    assert_eq!(built.shape.faces().len(), 4);
    step_round_trip("hollow quarter arc", &built.shape);

    // Hollow mitred elbow, legs 20 and 10.
    let bend_recipe = recipe(json!({
        "ops": [{
            "id": "elbow", "op": "sweep", "line": 3,
            "profile": circle(3.0, 0.0),
            "holes": [circle(2.0, 0.0)],
            "path": [[0, 0, 0], [0, 0, 20], [10, 0, 20]]
        }],
        "result": "elbow"
    }));
    let measured = measure_result(&bend_recipe).unwrap();
    assert!(
        (measured.volume - 471.238898).abs() < 1e-5,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 973.893723).abs() < 1e-5,
        "{}",
        measured.area
    );

    // Solid round elbow with a 60-degree mitre.
    let angle = 60.0_f64.to_radians();
    let bend_recipe = recipe(json!({
        "ops": [{
            "id": "oblique", "op": "sweep", "line": 2,
            "profile": circle(2.0, 0.0),
            "path": [[0, 0, 0], [0, 0, 20], [20.0 * angle.sin(), 0, 20.0 + 20.0 * angle.cos()]]
        }],
        "result": "oblique"
    }));
    let measured = measure_result(&bend_recipe).unwrap();
    assert!(
        (measured.volume - 502.654825).abs() < 1e-5,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 527.787566).abs() < 1e-5,
        "{}",
        measured.area
    );
}

#[test]
fn oblique_round_sweeps_and_their_coaxial_cut_match_freecad() {
    let pi = std::f64::consts::PI;

    // Straight oblique extrusion of a radius-12 circle along (30, 0, 60).
    let solid_recipe = recipe(json!({
        "ops": [{
            "id": "pipe", "op": "sweep", "line": 2,
            "profile": circle(12.0, 0.0),
            "path": [[0, 0, 0], [30, 0, 60]]
        }],
        "result": "pipe"
    }));
    let measured = measure_result(&solid_recipe).unwrap();
    assert!(
        (measured.volume - 8640.0 * pi).abs() < 1e-8,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 5699.379083760911).abs() < 1e-8,
        "{}",
        measured.area
    );
    assert!(
        (measured.volume - 27143.360527015815).abs() < 1e-5,
        "FreeCAD volume {}",
        measured.volume
    );
    assert!(
        (measured.area - 5699.37908231254).abs() < 1e-5,
        "FreeCAD area {}",
        measured.area
    );
    let built = kern_script::build_result(&solid_recipe).unwrap();
    assert_eq!(built.shape.faces().len(), 3);
    step_round_trip("oblique round sweep", &built.shape);

    // The same outer tube with a concentric round hole.
    let hollow_recipe = recipe(json!({
        "ops": [{
            "id": "pipe", "op": "sweep", "line": 2,
            "profile": circle(12.0, 0.0),
            "holes": [circle(8.0, 0.0)],
            "path": [[0, 0, 0], [30, 0, 60]]
        }],
        "result": "pipe"
    }));
    let measured = measure_result(&hollow_recipe).unwrap();
    assert!(
        (measured.volume - 4800.0 * pi).abs() < 1e-8,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 8493.65549045279).abs() < 1e-8,
        "{}",
        measured.area
    );
    let built = kern_script::build_result(&hollow_recipe).unwrap();
    assert_eq!(built.shape.faces().len(), 4);
    step_round_trip("hollow oblique round sweep", &built.shape);

    // Two oblique tubes sharing axis x = z/2, cut through: the benchmark's
    // pipe_sweep_diagonal_round geometry.
    let cut_recipe = recipe(json!({
        "ops": [
            {
                "id": "tube", "op": "sweep", "line": 2,
                "profile": circle(12.0, 0.0),
                "path": [[0, 0, 0], [30, 0, 60]]
            },
            {
                "id": "bore", "op": "sweep", "line": 8,
                "profile": circle(8.0, 0.0),
                "path": [[-0.5, 0, -1], [30.5, 0, 61]]
            },
            {"id": "pipe", "op": "cut", "base": "tube", "tools": ["bore"], "line": 14}
        ],
        "result": "pipe"
    }));
    let measured = measure_result(&cut_recipe).unwrap();
    assert!(
        (measured.volume - 4800.0 * pi).abs() < 1e-8,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 8493.65549045279).abs() < 1e-8,
        "{}",
        measured.area
    );
    assert!(
        (measured.volume - 15079.643638129952).abs() < 2e-3,
        "FreeCAD volume {}",
        measured.volume
    );
    assert!(
        (measured.area - 8493.655380542692).abs() < 1e-3,
        "FreeCAD area {}",
        measured.area
    );
    let built = kern_script::build_result(&cut_recipe).unwrap();
    assert_eq!(built.shape.solid_count(), 1);
    assert_eq!(built.shape.faces().len(), 4);
    let (low, high) = kern_topo::bounds(&built.shape).unwrap();
    for (got, want) in [
        (low.x, -12.0),
        (low.y, -12.0),
        (low.z, 0.0),
        (high.x, 42.0),
        (high.y, 12.0),
        (high.z, 60.0),
    ] {
        assert!((got - want).abs() < 1e-8, "{got} vs {want}");
    }
    step_round_trip("oblique tube cut", &built.shape);
}

#[test]
fn a_bent_pipe_path_accepts_expressions_and_unknown_fields_are_refused() {
    let recipe = recipe(json!({
        "params": {"height": 10, "reach": "height * 2"},
        "ops": [{
            "id": "post", "op": "sweep", "line": 2,
            "profile": circle(2.0, 0.0),
            "path": [[0, 0, 0], [0, 0, "height"], ["reach", 0, "height"]]
        }],
        "result": "post"
    }));
    let measured = measure_result(&recipe).unwrap();
    assert!(
        (measured.volume - 376.991118).abs() < 1e-5,
        "{}",
        measured.volume
    );

    let error = Recipe::parse(
        &json!({
            "ops": [{"id": "s", "op": "sweep", "line": 2,
                "profile": circle(2.0, 0.0),
                "path": [[0, 0, 0], {"through": [5, 0, 5]}, [10, 0, 10]]}]
        })
        .to_string(),
    )
    .unwrap_err();
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("through"), "{}", error.message);

    let error = Recipe::parse(
        &json!({
            "ops": [{"id": "s", "op": "sweep", "line": 2,
                "profile": circle(2.0, 0.0),
                "holes": [[[0, 0, 0], {"arc_thru": [0, -1, 0]}, [2, 0, 0], {"arc_through": [0, 1, 0]}]],
                "path": [[0, 0, 0], [0, 0, 20]]}]
        })
        .to_string(),
    )
    .unwrap_err();
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("arc_thru"), "{}", error.message);
}

#[test]
fn curved_shapes_refuse_bad_input_with_named_codes() {
    // A tilted circle section is not parallel to the first section.
    let (s, c) = 20.0_f64.to_radians().sin_cos();
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 7, "sections": [
            circle(5.0, 0.0),
            [
                [-5.0, 0.0, 20.0],
                {"arc_through": [0.0, -5.0 * c, 20.0 + 5.0 * s]},
                [5.0, 0.0, 20.0],
                {"arc_through": [0.0, 5.0 * c, 20.0 - 5.0 * s]}
            ]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);
    assert_eq!(error.op, "l");
    assert_eq!(error.line, 7);
    assert!(error.message.contains("tilted"), "{}", error.message);
    assert!(error.message.contains("parallel"), "{}", error.message);

    // Reversed winding on a circle section.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            circle(5.0, 0.0),
            [[-5.0, 0.0, 20.0], {"arc_through": [0.0, 5.0, 20.0]},
             [5.0, 0.0, 20.0], {"arc_through": [0.0, -5.0, 20.0]}]
        ]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("wound the wrong way"),
        "{}",
        error.message
    );

    // Sections touching at the same height or running backwards.
    for z in [0.0, -10.0] {
        let error = failure(json!({
            "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
                circle(5.0, 0.0),
                circle(4.0, z)
            ]}]
        }));
        assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
        assert!(
            error.message.contains("ahead") || error.message.contains("ordered"),
            "{}",
            error.message
        );
    }

    // Square profile swept round an arc.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 3,
            "profile": [[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]],
            "path": [[0, 0, 0], {"arc_through": [3, 0, 7]}, [10, 0, 10]]}]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // Path arc after the last corner.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": circle(2.0, 0.0),
            "path": [[0, 0, 0], [0, 0, 20], {"arc_through": [5, 0, 25]}]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);

    // Tube as fat as the bend.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": circle(10.0, 0.0),
            "path": [[0, 0, 0], {"arc_through": [10.0 - 10.0 * 0.5_f64.sqrt(), 0, 10.0 * 0.5_f64.sqrt()]}, [10, 0, 10]]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("arc radius"), "{}", error.message);

    // Hole that is not concentric.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": circle(3.0, 0.0),
            "holes": [[[0.5, 0, 0], {"arc_through": [1, -0.5, 0]}, [1.5, 0, 0], {"arc_through": [1, 0.5, 0]}]],
            "path": [[0, 0, 0], [0, 0, 20]]}]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // Hole bigger than the profile.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": circle(3.0, 0.0),
            "holes": [circle(4.0, 0.0)],
            "path": [[0, 0, 0], [0, 0, 20]]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("hole"), "{}", error.message);

    // Two holes are more than a round tube takes.
    let error = failure(json!({
        "ops": [{"id": "s", "op": "sweep", "line": 2,
            "profile": circle(4.0, 0.0),
            "holes": [circle(2.0, 0.0), circle(1.0, 0.0)],
            "path": [[0, 0, 0], [0, 0, 20]]}]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(error.message.contains("hole"), "{}", error.message);

    // Half circle section: an arc outline that is not a closed circle.
    let error = failure(json!({
        "ops": [{"id": "l", "op": "loft", "line": 2, "sections": [
            [[-5, 0, 0], {"arc_through": [0, 5, 0]}, [5, 0, 0]],
            circle(5.0, 20.0)
        ]}]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);
    assert!(error.message.contains("full circle"), "{}", error.message);
}

fn circle_yz_json(radius: f64, cx: f64, cy: f64, cz: f64) -> Value {
    json!([
        [cx, cy - radius, cz],
        {"arc_through": [cx, cy, cz - radius]},
        [cx, cy + radius, cz],
        {"arc_through": [cx, cy, cz + radius]}
    ])
}

fn circle_xz_json(radius: f64, cx: f64, cy: f64, cz: f64) -> Value {
    json!([
        [cx + radius, cy, cz],
        {"arc_through": [cx, cy, cz + radius]},
        [cx - radius, cy, cz],
        {"arc_through": [cx, cy, cz - radius]}
    ])
}

#[test]
fn mixed_arc_closed_and_twisted_sweeps_build_and_round_trip() {
    let c = 10.0 * 0.5_f64.sqrt();
    let sbend = recipe(json!({
        "ops": [{
            "id": "pipe", "op": "sweep", "line": 2,
            "profile": circle(2.0, 0.0),
            "path": [
                [0, 0, 0], [0, 0, 10],
                {"arc_through": [10.0 - c, 0, 10.0 + c]}, [10, 0, 20],
                [25, 0, 20],
                {"arc_through": [25.0 + c, 0, 10.0 + c]}, [35, 0, 10],
                [35, 0, 0]
            ]
        }],
        "result": "pipe"
    }));
    let measured = measure_result(&sbend).unwrap();
    assert!(
        (measured.volume - 834.607147546145).abs() < 1e-5,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 859.739888774864).abs() < 1e-5,
        "{}",
        measured.area
    );
    let built = kern_script::build_result(&sbend).unwrap();
    assert_eq!(built.shape.faces().len(), 7);
    step_round_trip("S-bend pipe", &built.shape);

    // Closed tangent stadium loop: two straights and two semicircles.
    let stadium = recipe(json!({
        "ops": [{
            "id": "loop", "op": "sweep", "line": 2,
            "profile": circle(2.0, 0.0),
            "path": [
                [0, 0, 0], [0, 0, 10],
                {"arc_through": [10, 0, 20]}, [20, 0, 10],
                [20, 0, 0],
                {"arc_through": [10, 0, -10]}, [0, 0, 0]
            ]
        }],
        "result": "loop"
    }));
    let measured = measure_result(&stadium).unwrap();
    let pi = std::f64::consts::PI;
    let expected = 4.0 * pi * (20.0 + 20.0 * pi);
    assert!(
        (measured.volume - expected).abs() < 1e-6,
        "{}",
        measured.volume
    );
    assert!((measured.area - expected).abs() < 1e-6, "{}", measured.area);
    let built = kern_script::build_result(&stadium).unwrap();
    step_round_trip("stadium loop", &built.shape);

    // Closed square round ring.
    let square_ring = recipe(json!({
        "ops": [{
            "id": "ring", "op": "sweep", "line": 2,
            "profile": circle_yz_json(2.0, 0.0, 0.0, 0.0),
            "path": [[0, 0, 0], [20, 0, 0], [20, 20, 0], [0, 20, 0], [0, 0, 0]]
        }],
        "result": "ring"
    }));
    let measured = measure_result(&square_ring).unwrap();
    assert!(
        (measured.volume - 4.0 * pi * 80.0).abs() < 1e-6,
        "{}",
        measured.volume
    );
    let built = kern_script::build_result(&square_ring).unwrap();
    step_round_trip("square round ring", &built.shape);

    // Closed full-circle path with a circular profile: a torus.
    let torus = recipe(json!({
        "ops": [{
            "id": "torus", "op": "sweep", "line": 2,
            "profile": circle_xz_json(2.0, 20.0, 0.0, 0.0),
            "path": [
                [20, 0, 0],
                {"arc_through": [0, 20, 0]}, [-20, 0, 0],
                {"arc_through": [0, -20, 0]}, [20, 0, 0]
            ]
        }],
        "result": "torus"
    }));
    let measured = measure_result(&torus).unwrap();
    assert!(
        (measured.volume - 1579.136704174298).abs() < 1e-5,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 1579.136704174297).abs() < 1e-5,
        "{}",
        measured.area
    );
    let built = kern_script::build_result(&torus).unwrap();
    step_round_trip("swept torus", &built.shape);

    // Closed full-circle path with a rectangle profile: a revolved ring.
    let revolved = recipe(json!({
        "ops": [{
            "id": "collar", "op": "sweep", "line": 2,
            "profile": [[18, 0, -3], [22, 0, -3], [22, 0, 3], [18, 0, 3]],
            "path": [
                [20, 0, 0],
                {"arc_through": [0, 20, 0]}, [-20, 0, 0],
                {"arc_through": [0, -20, 0]}, [20, 0, 0]
            ]
        }],
        "result": "collar"
    }));
    let measured = measure_result(&revolved).unwrap();
    assert!(
        (measured.volume - 3015.928947446201).abs() < 1e-4,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 2513.274122871835).abs() < 1e-4,
        "{}",
        measured.area
    );
    let built = kern_script::build_result(&revolved).unwrap();
    step_round_trip("revolved collar", &built.shape);

    // Closed square polygon ring.
    let square_outline = recipe(json!({
        "ops": [{
            "id": "frame", "op": "sweep", "line": 2,
            "profile": [[0, -2, -2], [0, 2, -2], [0, 2, 2], [0, -2, 2]],
            "path": [[0, 0, 0], [20, 0, 0], [20, 20, 0], [0, 20, 0], [0, 0, 0]]
        }],
        "result": "frame"
    }));
    let measured = measure_result(&square_outline).unwrap();
    assert!(
        (measured.volume - 1280.0).abs() < 1e-6,
        "{}",
        measured.volume
    );
    assert!((measured.area - 1280.0).abs() < 1e-6, "{}", measured.area);
    let built = kern_script::build_result(&square_outline).unwrap();
    step_round_trip("polygon square ring", &built.shape);

    // Twisted straight sweep: square 4 x 4 over 20 mm turns 45 degrees.
    let twisted = recipe(json!({
        "ops": [{
            "id": "twist", "op": "sweep", "line": 2,
            "profile": [[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]],
            "path": [[0, 0, 0], [0, 0, 20]],
            "twist_deg": 45
        }],
        "result": "twist"
    }));
    let measured = measure_result(&twisted).unwrap();
    assert!(
        (measured.volume - 288.758056659898).abs() < 1e-5,
        "{}",
        measured.volume
    );
    assert!(
        (measured.area - 336.217988590574).abs() < 1e-5,
        "{}",
        measured.area
    );
    let built = kern_script::build_result(&twisted).unwrap();
    assert_eq!(built.shape.faces().len(), 6);
    step_round_trip("twisted sweep", &built.shape);
}

#[test]
fn twisted_and_closed_sweeps_refuse_unsupported_cases_with_named_codes() {
    // A closed circular path with a hole is not built.
    let error = failure(json!({
        "ops": [{
            "id": "ring", "op": "sweep", "line": 2,
            "profile": circle_xz_json(3.0, 20.0, 0.0, 0.0),
            "holes": [circle_xz_json(2.0, 20.0, 0.0, 0.0)],
            "path": [
                [20, 0, 0],
                {"arc_through": [0, 20, 0]}, [-20, 0, 0],
                {"arc_through": [0, -20, 0]}, [20, 0, 0]
            ]
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // A closed square round ring with a hole is not built.
    let error = failure(json!({
        "ops": [{
            "id": "ring", "op": "sweep", "line": 2,
            "profile": circle_yz_json(3.0, 0.0, 0.0, 0.0),
            "holes": [circle_yz_json(2.0, 0.0, 0.0, 0.0)],
            "path": [[0, 0, 0], [20, 0, 0], [20, 20, 0], [0, 20, 0], [0, 0, 0]]
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // A closed circular path with a twist is not built.
    let error = failure(json!({
        "ops": [{
            "id": "ring", "op": "sweep", "line": 2,
            "profile": circle_xz_json(2.0, 20.0, 0.0, 0.0),
            "path": [
                [20, 0, 0],
                {"arc_through": [0, 20, 0]}, [-20, 0, 0],
                {"arc_through": [0, -20, 0]}, [20, 0, 0]
            ],
            "twist_deg": 30
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // A twisted sweep needs one straight perpendicular open run.
    let error = failure(json!({
        "ops": [{
            "id": "elbow", "op": "sweep", "line": 2,
            "profile": [[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]],
            "path": [[0, 0, 0], [0, 0, 20], [10, 0, 20]],
            "twist_deg": 45
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);
    let error = failure(json!({
        "ops": [{
            "id": "oblique", "op": "sweep", "line": 2,
            "profile": [[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]],
            "path": [[0, 0, 0], [5, 0, 20]],
            "twist_deg": 45
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // A round profile with twist must be concentric and perpendicular.
    let error = failure(json!({
        "ops": [{
            "id": "round", "op": "sweep", "line": 2,
            "profile": circle(2.0, 0.0),
            "path": [[0, 0, 0], {"arc_through": [10.0 - 10.0 * 0.5_f64.sqrt(), 0, 10.0 * 0.5_f64.sqrt()]}, [10, 0, 10]],
            "twist_deg": 30
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);
    let off_centre = json!([
        [0.5, -2, 0],
        {"arc_through": [0.5, 0, -2]},
        [0.5, 2, 0],
        {"arc_through": [0.5, 0, 2]}
    ]);
    let error = failure(json!({
        "ops": [{
            "id": "round", "op": "sweep", "line": 2,
            "profile": off_centre,
            "path": [[0, 0, 0], [0, 0, 20]],
            "twist_deg": 30
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // Closed polygon ring must be planar.
    let error = failure(json!({
        "ops": [{
            "id": "frame", "op": "sweep", "line": 2,
            "profile": [[0, -2, -2], [0, 2, -2], [0, 2, 2], [0, -2, 2]],
            "path": [[0, 0, 0], [20, 0, 0], [20, 20, 5], [0, 20, 0], [0, 0, 0]]
        }]
    }));
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);

    // Non finite twist is bad input.
    let parsed = Recipe::parse(
        &json!({
            "ops": [{
                "id": "s", "op": "sweep", "line": 2,
                "profile": [[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]],
                "path": [[0, 0, 0], [0, 0, 20]],
                "twist_deg": "ninety"
            }]
        })
        .to_string(),
    );
    assert!(parsed.is_err());
}

#[test]
fn sweeps_that_overlap_or_pinch_themselves_are_refused_as_bad_input() {
    // Open polygon sweep whose last run crosses its first: used to build
    // with the overlap counted twice (1760 instead of 1696).
    let square = json!([[-2, -2, 0], [2, -2, 0], [2, 2, 0], [-2, 2, 0]]);
    let error = failure(json!({
        "ops": [{
            "id": "s", "op": "sweep", "line": 2,
            "profile": square,
            "path": [[0, 0, 0], [0, 0, 30], [20, 0, 30], [20, 0, 10], [-20, 0, 10]]
        }]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert_eq!(error.op, "s");
    assert_eq!(error.line, 2);
    assert!(
        error.message.contains("crosses or overlaps itself")
            && error.message.contains("segment 1")
            && error.message.contains("segment 4"),
        "{}",
        error.message
    );

    // Closed polygon path that crosses itself.
    let error = failure(json!({
        "ops": [{
            "id": "s", "op": "sweep", "line": 2,
            "profile": [[-0.5, -0.5, 0], [0.5, -0.5, 0], [0.5, 0.5, 0], [-0.5, 0.5, 0]],
            "path": [[0, 0, 0], [0, 0, 20], [20, 0, 20], [-5, 0, 5], [20, 0, 0], [0, 0, 0]]
        }]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("closed run 1") && error.message.contains("closed run 3"),
        "{}",
        error.message
    );

    // Round profile with a crossing path.
    let error = failure(json!({
        "ops": [{
            "id": "r", "op": "sweep", "line": 3,
            "profile": [[-1, 0, 0], {"arc_through": [0, -1, 0]}, [1, 0, 0], {"arc_through": [0, 1, 0]}],
            "path": [[0, 0, 0], [0, 0, 30], [20, 0, 30], [20, 0, 10], [-20, 0, 10]]
        }]
    }));
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("runs 1 and 4") && error.message.contains("diameter"),
        "{}",
        error.message
    );

    // A 180-degree twist (mod 360) pinches the profile and crosses itself.
    for angle in [180, -180, 540] {
        let error = failure(json!({
            "ops": [{
                "id": "t", "op": "sweep", "line": 2,
                "profile": square,
                "path": [[0, 0, 0], [0, 0, 10]],
                "twist_deg": angle
            }]
        }));
        assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
        assert_eq!(error.op, "t");
        assert!(
            error.message.contains("180") && error.message.contains("pinch"),
            "{}",
            error.message
        );
    }

    // Controls: clear U bends, the rectangular ring and non-pinching twists
    // still build with their exact volumes.
    let cases = [
        (
            json!({"id": "u", "op": "sweep",
                "profile": square,
                "path": [[0, 0, 0], [0, 0, 20], [4.1, 0, 20], [4.1, 0, 0]]}),
            705.6,
        ),
        (
            json!({"id": "ring", "op": "sweep",
                "profile": square,
                "path": [[0, 0, 0], [0, 0, 20], [20, 0, 20], [20, 0, 0], [20, 0, -10],
                         [0, 0, -10], [0, 0, 0]]}),
            1600.0,
        ),
        (
            json!({"id": "tw", "op": "sweep",
                "profile": square,
                "path": [[0, 0, 0], [0, 0, 10]],
                "twist_deg": 200}),
            56.54972689141813,
        ),
    ];
    for (op, volume) in cases {
        let measured = measure_result(&recipe(json!({"ops": [op]}))).unwrap();
        assert!(
            (measured.volume - volume).abs() < 1e-6,
            "{}: {} but expected {volume}",
            measured.id,
            measured.volume
        );
    }

    // Round profile U with 2.1 mm clearance between legs and a 2 mm diameter
    // tube builds as three mitred legs.
    let measured = measure_result(&recipe(json!({
        "ops": [{
            "id": "ru", "op": "sweep",
            "profile": [[-1, 0, 0], {"arc_through": [0, -1, 0]}, [1, 0, 0], {"arc_through": [0, 1, 0]}],
            "path": [[0, 0, 0], [0, 0, 20], [2.1, 0, 20], [2.1, 0, 0]]
        }]
    })))
    .unwrap();
    assert!(
        (measured.volume - std::f64::consts::PI * 42.1).abs() < 1e-6,
        "{}",
        measured.volume
    );
}

#[test]
fn full_turn_ellipses_of_a_bent_round_sweep_are_written_as_quarter_arcs() {
    // The grab handle is a round profile swept along a two-bend path. Its two
    // end faces are ellipses on the adjoining cylinders. A closed ellipse edge
    // crosses the cylinder's parameter seam and OCCT's reader lost 1.9e-6 of
    // the volume reading it; four open arcs on the same ELLIPSE curve keep the
    // OCCT readback within 1e-8 while the geometry is unchanged.
    let recipe = recipe(json!({
        "ops": [{
            "id": "handle", "op": "sweep", "line": 1,
            "profile": [
                [-4, 0, 0], {"arc_through": [0, -4, 0]},
                [4, 0, 0], {"arc_through": [0, 4, 0]}
            ],
            "path": [[0, 0, 0], [0, 0, 30], [60, 0, 30], [60, 0, 0]]
        }],
        "result": "handle"
    }));
    let built = kern_script::build_result(&recipe).unwrap();
    let shape = &built.shape;
    let full_ellipses = shape
        .edges()
        .iter()
        .filter(|edge| {
            matches!(edge.curve, kern_topo::EdgeCurve::Ellipse(_))
                && ((edge.last - edge.first).abs() - std::f64::consts::TAU).abs() <= 1e-9
        })
        .count();
    assert_eq!(
        full_ellipses, 2,
        "the handle has two full-turn ellipse edges"
    );
    let text = kern_step::write(shape).unwrap();
    assert_eq!(
        text.matches("ELLIPSE('',").count(),
        2,
        "the quarter arcs share the two exact ELLIPSE curves"
    );
    assert_eq!(
        text.matches("EDGE_CURVE('',").count(),
        shape.edges().len() + 6,
        "each full ellipse is split into four arcs (three extra edges each)"
    );
    let before = kern_topo::measure(shape).unwrap();
    let read = kern_step::read(&text).unwrap();
    kern_topo::validate(&read).unwrap();
    let after = kern_topo::measure(&read).unwrap();
    assert!((after.volume - before.volume).abs() <= 1e-9 * before.volume);
    assert!((after.area - before.area).abs() <= 1e-9 * before.area);
}
