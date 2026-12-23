//! The `thread` recipe operation: external and internal threads, partial
//! length, profiles and hands, bad-input errors and STEP round trips.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_script::{Recipe, build_result, measure_result};
use serde_json::{Value, json};

fn recipe(value: Value) -> Recipe {
    Recipe::parse(&value.to_string())
        .unwrap_or_else(|error| panic!("recipe does not parse: {}", error.message))
}

fn failure(value: Value) -> kern_script::KernelError {
    let recipe = recipe(value);
    match build_result(&recipe) {
        Err(error) => error,
        Ok(_) => panic!("recipe unexpectedly built a solid"),
    }
}

const M6_DEPTH: f64 = 0.541_265_877_365_274_1;

#[test]
fn a_threaded_rod_recipe_matches_freecad() {
    let recipe = recipe(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 10, "line": 1},
            {"id": "rod", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": M6_DEPTH, "line": 2}
        ],
        "result": "rod"
    }));
    let measured = measure_result(&recipe).unwrap();
    assert_eq!(measured.id, "rod");
    let volume_error = (measured.volume - 252.778_068_872_453_67).abs() / 252.778_068_872_453_67;
    let area_error = (measured.area - 335.879_782_377_669_76).abs() / 335.879_782_377_669_76;
    assert!(volume_error <= 1e-4, "volume error {volume_error:e}");
    assert!(area_error <= 1e-4, "area error {area_error:e}");
}

#[test]
fn a_thread_can_be_partial_left_handed_or_square() {
    let recipe = recipe(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 20, "line": 1},
            {"id": "part", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": M6_DEPTH, "length": 10, "hand": "left", "profile": "square",
             "line": 2}
        ],
        "result": "part"
    }));
    let measured = measure_result(&recipe).unwrap();
    // Ideal square-groove volume for 10 mm of thread on a 20 mm shaft.
    let ideal = PI * 9.0 * 20.0 - PI * M6_DEPTH * (3.0 - M6_DEPTH / 2.0) * 10.0;
    let error = (measured.volume - ideal).abs() / ideal;
    assert!(error < 1e-6, "partial square volume error {error:e}");
}

#[test]
fn an_internal_thread_in_a_revolved_tube_matches_freecad() {
    let recipe = recipe(json!({
        "ops": [
            {"id": "ring", "op": "revolve", "angle_deg": 360,
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1,
             "polygon": [[3, 0, 0], [5, 0, 0], [5, 0, 10], [3, 0, 10]]},
            {"id": "nut", "op": "thread", "base": "ring", "pitch": 1.0,
             "depth": M6_DEPTH, "internal": true, "line": 5}
        ],
        "result": "nut"
    }));
    let measured = measure_result(&recipe).unwrap();
    let volume_error = (measured.volume - 468.854_360_345_479_8).abs() / 468.854_360_345_479_8;
    let area_error = (measured.area - 735.719_424_400_000_1).abs() / 735.719_424_400_000_1;
    assert!(volume_error <= 1e-4, "volume error {volume_error:e}");
    assert!(area_error <= 1e-4, "area error {area_error:e}");
}

#[test]
fn a_threaded_rod_round_trips_through_step() {
    let recipe = recipe(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 10, "line": 1},
            {"id": "rod", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": M6_DEPTH, "line": 2}
        ],
        "result": "rod"
    }));
    let built = build_result(&recipe).unwrap();
    let text = kern_step::write(&built.shape)
        .unwrap_or_else(|error| panic!("STEP write failed: {error:?}"));
    assert!(
        text.contains("B_SPLINE_SURFACE"),
        "no B-spline face in STEP"
    );
    let read = kern_step::read(&text).unwrap_or_else(|error| panic!("STEP read: {error}"));
    let measured =
        kern_topo::measure(&read).unwrap_or_else(|error| panic!("read measure: {error}"));
    let volume_error = (measured.volume - 252.778_068_872_453_67).abs() / 252.778_068_872_453_67;
    assert!(
        volume_error <= 1e-4,
        "round-trip volume error {volume_error:e}"
    );
}

#[test]
fn thread_signature_errors_are_bad_input() {
    let mouth = failure(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 10, "line": 1},
            {"id": "part", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": 1.0, "line": 2}
        ],
        "result": "part"
    }));
    assert_eq!(mouth.code.as_str(), "BAD_INPUT");
    assert_eq!(mouth.op, "part");
    assert_eq!(mouth.line, 2);

    let length = failure(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 10, "line": 1},
            {"id": "part", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": M6_DEPTH, "length": 20, "line": 2}
        ],
        "result": "part"
    }));
    assert_eq!(length.code.as_str(), "BAD_INPUT");
    assert!(length.message.contains("longer"), "{}", length.message);

    let internal = failure(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 10, "line": 1},
            {"id": "part", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": M6_DEPTH, "internal": true, "line": 2}
        ],
        "result": "part"
    }));
    assert_eq!(internal.code.as_str(), "BAD_INPUT");
    assert!(internal.message.contains("bore"), "{}", internal.message);
}

/// A hexagonal prism of this corner radius from `z` up by `height`.
fn hex_ops(id: &str, corner: f64, z: f64, height: f64) -> Value {
    let points: Vec<[f64; 3]> = (0..6)
        .map(|k| {
            let angle = f64::from(k) * PI / 3.0;
            [corner * angle.cos(), corner * angle.sin(), z]
        })
        .collect();
    json!({"id": id, "op": "prism", "vector": [0, 0, height], "polygon": points})
}

fn volume_of(value: Value) -> f64 {
    measure_result(&recipe(value)).unwrap().volume
}

fn assert_close(value: f64, expected: f64) {
    assert!(
        (value - expected).abs() <= 1e-7 * expected.abs(),
        "{value} is not {expected}"
    );
}

fn hexagon_area(corner: f64) -> f64 {
    1.5 * 3.0_f64.sqrt() * corner * corner
}

#[test]
fn a_bolt_head_flush_with_the_thread_adds_its_own_volume() {
    let shaft = json!({"id": "shaft", "op": "cylinder", "radius": 4, "height": 25});
    let rod = json!({"id": "rod", "op": "thread", "base": "shaft", "pitch": 1.25, "depth": 0.7668});
    let alone = volume_of(json!({"ops": [shaft, rod]}));
    let bolt = volume_of(json!({"ops": [shaft, rod, hex_ops("head", 7.5, -5.0, 5.0),
        {"id": "bolt", "op": "fuse", "base": "rod", "tools": ["head"]}]}));
    assert_close(bolt, alone + hexagon_area(7.5) * 5.0);
}

#[test]
fn a_bolt_head_over_the_first_turn_keeps_the_helix_where_it_was() {
    // Two whole turns are hidden by the head, so what is left of the groove is
    // the same thread over a length two pitches shorter.
    for (hand, profile, length) in [
        ("right", "iso", 20.0),
        ("left", "iso", 30.0),
        ("left", "square", 20.0),
    ] {
        let thread = |low: f64, height: f64, length: f64| {
            json!([{"id": "shaft", "op": "cylinder", "radius": 6, "height": height,
                    "at": [0, 0, low]},
                   {"id": "rod", "op": "thread", "base": "shaft", "pitch": 2, "depth": 0.9,
                    "length": length, "hand": hand, "profile": profile}])
        };
        let mut ops = thread(0.0, 30.0, length);
        let rest = volume_of(json!({"ops": thread(4.0, 26.0, length - 4.0)}));
        let list = ops.as_array_mut().unwrap();
        list.push(
            json!({"id": "head", "op": "cylinder", "radius": 12, "height": 7,
                         "at": [0, 0, -3]}),
        );
        list.push(json!({"id": "bolt", "op": "fuse", "base": "head", "tools": ["rod"]}));
        assert_close(volume_of(json!({"ops": ops})), rest + PI * 144.0 * 7.0);
    }
}

#[test]
fn a_threaded_flange_can_be_moved_and_bored() {
    let ops = json!([
        {"id": "shaft", "op": "cylinder", "radius": 9, "height": 14},
        {"id": "rod", "op": "thread", "base": "shaft", "pitch": 2, "depth": 1.1},
        {"id": "plate", "op": "cylinder", "radius": 22, "height": 5, "at": [0, 0, -5]},
        {"id": "body", "op": "fuse", "base": "plate", "tools": ["rod"]},
        {"id": "moved", "op": "rotate", "base": "body", "angle_deg": 90, "dir": [0, 1, 0]},
        {"id": "bore", "op": "cylinder", "radius": 5, "height": 21, "at": [-6, 0, 0],
         "dir": [1, 0, 0]},
        {"id": "part", "op": "cut", "base": "moved", "tools": ["bore"]}
    ]);
    let rod = volume_of(json!({"ops": ops.clone(), "result": "rod"}));
    assert_close(
        volume_of(json!({"ops": ops})),
        rod + PI * 484.0 * 5.0 - PI * 25.0 * 19.0,
    );
}

#[test]
fn a_hex_nut_is_a_threaded_tube_fused_into_a_hexagon() {
    let mut ops = vec![
        json!({"id": "blank", "op": "cylinder", "radius": 6, "height": 6.5}),
        json!({"id": "bore", "op": "cylinder", "radius": 3.4, "height": 6.5}),
        json!({"id": "tube", "op": "cut", "base": "blank", "tools": ["bore"]}),
        json!({"id": "threaded", "op": "thread", "base": "tube", "pitch": 1.25, "depth": 0.7,
               "internal": true}),
    ];
    let threaded = volume_of(json!({"ops": ops.clone()}));
    ops.push(hex_ops("hex", 7.5, 0.0, 6.5));
    ops.push(json!({"id": "room", "op": "cylinder", "radius": 5, "height": 6.5}));
    ops.push(json!({"id": "ring", "op": "cut", "base": "hex", "tools": ["room"]}));
    ops.push(json!({"id": "nut", "op": "fuse", "base": "threaded", "tools": ["ring"]}));
    assert_close(
        volume_of(json!({"ops": ops})),
        threaded + (hexagon_area(7.5) - PI * 36.0) * 6.5,
    );
}

#[test]
fn a_body_that_meets_the_groove_is_still_refused() {
    let part = |kind: &str, tool: Value| {
        json!({"ops": [
            {"id": "shaft", "op": "cylinder", "radius": 6, "height": 20},
            {"id": "rod", "op": "thread", "base": "shaft", "pitch": 2, "depth": 1},
            tool,
            {"id": "part", "op": kind, "base": "rod", "tools": ["tool"]}
        ]})
    };
    let core = |radius: f64| {
        json!({"id": "tool", "op": "cylinder", "radius": radius, "height": 26,
               "at": [0, 0, -3]})
    };
    let cross = json!({"id": "tool", "op": "cylinder", "radius": 1, "height": 20,
                       "at": [-10, 0, 10], "dir": [1, 0, 0]});
    let half_head = json!({"id": "tool", "op": "box", "size": [20, 20, 6], "at": [0, -10, -3]});
    for value in [
        part("fuse", core(5.5)),
        part("cut", core(5.3)),
        part("cut", cross.clone()),
        part("fuse", cross),
        part("fuse", half_head),
    ] {
        let error = failure(value);
        assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED", "{}", error.message);
        assert!(error.message.contains("grooves"), "{}", error.message);
    }
}

#[test]
fn a_thread_over_five_hundred_turns_is_refused_as_bad_input() {
    // 501 turns at pitch 1: the limit is 500; the message names both numbers.
    let over = failure(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 501, "line": 1},
            {"id": "part", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": M6_DEPTH, "line": 2}
        ],
        "result": "part"
    }));
    assert_eq!(over.code.as_str(), "BAD_INPUT");
    assert_eq!(over.op, "part");
    assert!(over.message.contains("501 turns"), "{}", over.message);
    assert!(over.message.contains("500-turn limit"), "{}", over.message);

    // A fractional turn count over the limit is refused the same way, and a
    // partial thread is judged by its threaded length, not the base height.
    let partial = failure(json!({
        "ops": [
            {"id": "shaft", "op": "cylinder", "radius": 3, "height": 800, "line": 1},
            {"id": "part", "op": "thread", "base": "shaft", "pitch": 1.0,
             "depth": M6_DEPTH, "length": 500.5, "line": 2}
        ],
        "result": "part"
    }));
    assert_eq!(partial.code.as_str(), "BAD_INPUT");
    assert!(
        partial.message.contains("500.5 turns"),
        "{}",
        partial.message
    );
    assert!(
        partial.message.contains("500-turn limit"),
        "{}",
        partial.message
    );
}
