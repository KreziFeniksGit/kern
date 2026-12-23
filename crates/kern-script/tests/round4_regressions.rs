//! Round-4 fuzz regressions: tangent sphere cavities, named refusals for
//! classes whose reference is unreliable, and boundary-validation refusals.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{ErrorCode, Recipe, build_result, measure_result};

fn parse(ops: &str, result: &str) -> Recipe {
    let text = format!(r#"{{"ops": [{ops}], "result": "{result}"}}"#);
    Recipe::parse(&text).expect("the test recipe parses")
}

fn assert_close(actual: f64, expected: f64, what: &str) {
    let relative = (actual - expected).abs() / expected.abs().max(1.0);
    assert!(
        relative <= 1e-9,
        "{what}: got {actual}, expected {expected} (relative {relative:e})"
    );
}

/// A sphere inside a cylinder, touching the side wall at one point. All three
/// booleans used to refuse this pair or fail validation on the tangency point;
/// FreeCAD 1.1.4 matches these closed forms.
#[test]
fn sphere_inside_cylinder_tangent_to_the_side_builds_all_three_booleans() {
    let pi = std::f64::consts::PI;
    let sphere = 4.0 / 3.0 * pi * 8.0;
    let cylinder = 250.0 * pi;
    let cylinder_area = 150.0 * pi;
    let sphere_area = 16.0 * pi;
    let cases = [
        (
            "cut",
            cylinder - sphere,
            cylinder_area + sphere_area,
            "the cylindrical cavity",
        ),
        ("common", sphere, sphere_area, "the sphere"),
        (
            "fuse",
            cylinder,
            cylinder_area,
            "the cylinder with an interior sphere",
        ),
    ];
    for (op, volume, area, what) in cases {
        let recipe = parse(
            &format!(
                r#"{{"id":"body","op":"cylinder","radius":5,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1}},
                   {{"id":"tool","op":"sphere","radius":2,"at":[3,0,5],"line":2}},
                   {{"id":"r","op":"{op}","base":"body","tools":["tool"],"line":3}}"#
            ),
            "r",
        );
        let measured =
            measure_result(&recipe).unwrap_or_else(|error| panic!("{what} is refused: {error}"));
        assert_close(measured.volume, volume, &format!("{what} volume"));
        assert_close(measured.area, area, &format!("{what} area"));
    }
}

fn expect_not_implemented(recipe: &Recipe, contains: &str) {
    let error = match build_result(recipe) {
        Ok(_) => panic!("the recipe built but should be refused"),
        Err(error) => error,
    };
    assert_eq!(
        error.code,
        ErrorCode::NotImplemented,
        "wrong refusal code: {error}"
    );
    assert!(
        error.message.contains(contains),
        "message {:?} does not contain {contains:?}",
        error.message
    );
}

#[test]
fn a_torus_far_from_the_origin_is_a_named_refusal() {
    let far = parse(
        r#"{"id":"t","op":"torus","radius1":10,"radius2":2,"at":[5000,0,0],"dir":[0,0,1],"line":1},
           {"id":"c","op":"cylinder","radius":3,"height":10,"at":[5000,0,-5],"dir":[0,0,1],"line":2},
           {"id":"r","op":"cut","base":"t","tools":["c"],"line":3}"#,
        "r",
    );
    expect_not_implemented(&far, "far outside");
    let near = parse(
        r#"{"id":"t","op":"torus","radius1":10,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":1},
           {"id":"b","op":"box","size":[30,30,30],"at":[-15,-15,0],"line":2},
           {"id":"r","op":"cut","base":"t","tools":["b"],"line":3}"#,
        "r",
    );
    assert!(
        build_result(&near).is_ok(),
        "a torus at the origin still builds"
    );
}

#[test]
fn a_long_aligned_curved_cut_chain_is_a_named_refusal() {
    let recipe = parse(
        r#"{"id":"a","op":"cylinder","radius":10,"height":10,"at":[0,0,0],"dir":[0,0,1],"line":1},
           {"id":"b","op":"cylinder","radius":1,"height":20,"at":[0,0,-5],"dir":[0,0,1],"line":2},
           {"id":"c","op":"cylinder","radius":1.5,"height":20,"at":[4,0,-5],"dir":[0,0,1],"line":3},
           {"id":"d","op":"cylinder","radius":2,"height":20,"at":[-4,0,-5],"dir":[0,0,1],"line":4},
           {"id":"e","op":"cylinder","radius":0.5,"height":20,"at":[0,4,-5],"dir":[0,0,1],"line":5},
           {"id":"t1","op":"cut","base":"a","tools":["b"],"line":6},
           {"id":"t2","op":"cut","base":"t1","tools":["c"],"line":7},
           {"id":"t3","op":"cut","base":"t2","tools":["d"],"line":8},
           {"id":"r","op":"cut","base":"t3","tools":["e"],"line":9}"#,
        "r",
    );
    expect_not_implemented(&recipe, "chain of 4 booleans");
}

#[test]
fn an_oblique_cone_and_origin_centred_cylinder_is_a_named_refusal() {
    let crossing = parse(
        r#"{"id":"body","op":"cone","radius1":5,"radius2":2,"height":10,"at":[0,0,-5],"dir":[0,0,1],"line":1},
           {"id":"tool","op":"cylinder","radius":1,"height":12,"at":[3,0,-2],"dir":[0.6,0,0.8],"line":2},
           {"id":"r","op":"cut","base":"body","tools":["tool"],"line":3}"#,
        "r",
    );
    expect_not_implemented(&crossing, "oblique cone");
    let contained = parse(
        r#"{"id":"body","op":"cylinder","radius":10,"height":20,"at":[0,0,0],"dir":[0,0,1],"line":1},
           {"id":"tool","op":"cone","radius1":0.5,"radius2":0.2,"height":2,"at":[0,0,5],"dir":[0.6,0,0.8],"line":2},
           {"id":"r","op":"common","base":"body","tools":["tool"],"line":3}"#,
        "r",
    );
    let measured = measure_result(&contained).expect("a contained cone still builds");
    let expected = std::f64::consts::PI / 3.0 * 2.0 * (0.25 + 0.1 + 0.04);
    assert_close(measured.volume, expected, "contained cone volume");
}

#[test]
fn a_tilted_plane_cutting_a_coordinate_torus_is_a_named_refusal() {
    let recipe = parse(
        r#"{"id":"b0","op":"box","size":[30,30,30],"at":[10,0,0],"line":1},
           {"id":"b","op":"rotate","base":"b0","angle_deg":30,"at":[0,0,0],"dir":[1,1,1],"line":2},
           {"id":"t","op":"torus","radius1":8,"radius2":2,"at":[0,0,0],"dir":[0,0,1],"line":3},
           {"id":"r","op":"common","base":"b","tools":["t"],"line":4}"#,
        "r",
    );
    expect_not_implemented(&recipe, "tilted off every coordinate axis");
}

#[test]
fn an_oblique_torus_and_axis_centred_cylinder_is_a_named_refusal() {
    let recipe = parse(
        r#"{"id":"c","op":"cylinder","radius":6,"height":20,"at":[0,0,-10],"dir":[0,0,1],"line":1},
           {"id":"t","op":"torus","radius1":5,"radius2":1.5,"at":[0,0,0],"dir":[0.3,0.4,0.8660254],"line":2},
           {"id":"r","op":"common","base":"c","tools":["t"],"line":3}"#,
        "r",
    );
    expect_not_implemented(&recipe, "oblique torus and cylinder");
}

/// The fuzz case s7_0164: a sphere cut by an oblique cone leaves an edge used
/// once; that is a named unsupported boundary configuration, not a broken
/// shape blamed on the caller.
#[test]
fn an_open_boundary_from_boolean_sewing_is_a_named_refusal() {
    let recipe = parse(
        r#"{"id":"body","op":"sphere","radius":14.641,"at":[0,0,0],"line":1},
           {"id":"tool","op":"cone","radius1":7.1808,"radius2":5.8953,"height":26.7316,
             "at":[-10.41779987,0.253741119,-8.369568141],
             "dir":[0.779437061,-0.018984357,0.626192831],"line":2},
           {"id":"o3","op":"cut","base":"body","tools":["tool"],"line":3}"#,
        "o3",
    );
    expect_not_implemented(&recipe, "cannot be closed into a valid solid");
}

/// The fuzz case s8_0141: an eleven-step curved chain leaves a face without
/// material behind it; that is likewise a named unsupported boundary, not an
/// invalid result to blame on the caller.
#[test]
fn a_face_without_material_behind_it_is_a_named_refusal() {
    let recipe = parse(
        r#"{"id":"base","op":"cone","radius1":15.8904,"radius2":10.2356,"height":24.024,"at":[0,0,-12.012],"dir":[0,0,1],"line":1},
           {"id":"o2","op":"sphere","radius":7.6134,"at":[-4.0795,4.5325,-2.3077],"line":2},
           {"id":"o3","op":"fuse","base":"base","tools":["o2"],"line":3},
           {"id":"o4","op":"sphere","radius":6.1003,"at":[1.7141,2.9514,-2.2622],"line":4},
           {"id":"o5","op":"common","base":"o3","tools":["o4"],"line":5},
           {"id":"o6","op":"torus","radius1":8.7041,"radius2":2.7185,"at":[-1.4028,5.4706,6.5595],"dir":[0,0,1],"line":6},
           {"id":"o7","op":"fuse","base":"o5","tools":["o6"],"line":7},
           {"id":"o8","op":"cylinder","radius":4.7657,"height":25.9381,"at":[-5.9397,-2.4599,-6.64545],"dir":[0,0,1],"line":8},
           {"id":"o9","op":"cut","base":"o7","tools":["o8"],"line":9},
           {"id":"o10","op":"cone","radius1":9.2088,"radius2":1.1303,"height":34.3299,"at":[-4.6384,0.1067,-16.99115],"dir":[0,0,1],"line":10},
           {"id":"o11","op":"fuse","base":"o9","tools":["o10"],"line":11}"#,
        "o11",
    );
    expect_not_implemented(&recipe, "does not lie on the boundary");
}
