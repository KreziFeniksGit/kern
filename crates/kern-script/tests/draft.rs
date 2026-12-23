//! Draft on planar faces, cylindrical/coaxial revolved faces, planar loft
//! walls and prisms with holes.
//!
//! The reference volumes and areas are the FreeCAD 1.1.4 measurements in
//! `evidence/draft/refs.json` and `evidence/draft/round2/refs.json`; the
//! 50-case and 41-case comparisons are in `evidence/draft/results.json` and
//! `evidence/draft/round2/results.json`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{ErrorCode, Recipe, build_result};
use kern_topo::measure;

fn check(source: &str, volume: f64, area: f64) {
    let recipe = Recipe::parse(source).expect("the draft recipe parses");
    let built = build_result(&recipe).expect("the draft part is a valid solid");
    let mass = measure(&built.shape).expect("the draft part measures");
    let dv = (mass.volume - volume).abs() / volume.abs();
    let da = (mass.area - area).abs() / area.abs();
    assert!(
        dv <= 1e-6,
        "volume {:.12} vs FreeCAD {:.12} (relative {:.2e})",
        mass.volume,
        volume,
        dv
    );
    assert!(
        da <= 1e-6,
        "area {:.12} vs FreeCAD {:.12} (relative {:.2e})",
        mass.area,
        area,
        da
    );
}

fn refusal(source: &str, expected: ErrorCode) {
    let recipe = Recipe::parse(source).expect("the refusal recipe parses");
    let error = match build_result(&recipe) {
        Ok(_) => panic!("the recipe should be refused"),
        Err(error) => error,
    };
    assert_eq!(error.code, expected, "{error}");
}

#[test]
fn a_box_drafted_on_all_four_sides_matches_freecad() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [30, 18, 10], "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [0, 9, 5]}, {"face": [30, 9, 5]},
                       {"face": [15, 0, 5]}, {"face": [15, 18, 5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        4990.2601034029685,
        1927.6104911519562,
    );
}

#[test]
fn a_reversed_box_draft_flips_the_angle_sign() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [24, 16, 12], "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 6,
             "faces": [{"face": [0, 8, 6]}, {"face": [24, 8, 6]},
                       {"face": [12, 0, 6]}, {"face": [12, 16, 6]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "reversed": true, "line": 2}
        ], "result": "drafted"}"#,
        5238.852453354181,
        1901.4245397674504,
    );
}

#[test]
fn a_face_drafted_about_a_side_neutral_plane_matches_freecad() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [0, 5, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, -1, 0],
             "pull": [0, 1, 0], "line": 2}
        ], "result": "drafted"}"#,
        978.1278341185189,
        687.0676923482787,
    );
}

#[test]
fn a_draft_angle_is_the_final_angle_to_the_pull_direction() {
    // From blend fuzz round 4 case r4_0608: the selected face already makes
    // 45 degrees with the pull direction, and BRepOffsetAPI_DraftAngle sets
    // the final angle to the pull direction rather than adding the angle to
    // the original face.  The reference is the FreeCAD 1.1.4 measurement in
    // evidence/blend_fuzz/seed_20261223/refs.json.
    check(
        r#"{"ops": [
            {"id": "bar", "op": "box", "size": [100, 20, 10], "at": [0, 0, 0], "line": 1},
            {"id": "part", "op": "chamfer", "base": "bar", "distance": 2,
             "edges": [{"near": [50, 0, 10]}, {"near": [50, 20, 10]}], "line": 2},
            {"id": "drafted", "op": "draft", "base": "part", "angle_deg": -2.542644,
             "faces": [{"face": [33.333333, 0, 2.666667]}],
             "neutral_at": [33.333333, 1.333333, 9.333333],
             "neutral_normal": [0, -0.707107, 0.707107],
             "pull": [0, -0.707107, 0.707107], "line": 3}
        ], "result": "drafted"}"#,
        16102.590379388803,
        5598.497534427931,
    );
}

#[test]
fn a_concave_prism_drafts_all_of_its_side_faces() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "prism",
             "polygon": [[0, 0, 0], [20, 0, 0], [20, 8, 0], [8, 8, 0], [8, 18, 0], [0, 18, 0]],
             "vector": [0, 0, 10], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 3,
             "faces": [{"face": [10, 0, 5]}, {"face": [20, 4, 5]},
                       {"face": [14, 8, 5]}, {"face": [8, 13, 5]},
                       {"face": [4, 18, 5]}, {"face": [0, 9, 5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        2204.512539163618,
        1181.3198204793807,
    );
}

#[test]
fn a_cylinder_draft_becomes_an_exact_cone_or_frustum() {
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 10, "height": 5,
             "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [8.253356149, 5.646424734, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1503.0848322521072,
        909.8960328566855,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 10, "height": 5,
             "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [8.253356149, 5.646424734, 2.5]}],
             "neutral_at": [0, 0, 5], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1640.5117035548235,
        978.6619633402901,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 10, "height": 5,
             "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [8.253356149, 5.646424734, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "reversed": true, "line": 2}
        ], "result": "drafted"}"#,
        1640.5117035548233,
        978.6619633402902,
    );
}

#[test]
fn a_zero_draft_angle_returns_the_base_shape_unchanged() {
    let recipe = Recipe::parse(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 0,
             "faces": [{"face": [0, 5, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
    )
    .unwrap();
    let built = build_result(&recipe).unwrap();
    let mass = measure(&built.shape).unwrap();
    assert!((mass.volume - 1000.0).abs() <= 1e-9);
    assert!((mass.area - 700.0).abs() <= 1e-9);
}

#[test]
fn unsupported_draft_faces_are_refused_by_name() {
    // A sphere face is curved and not a plain cylinder.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "sphere", "radius": 10, "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [10, 0, 0]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::NotImplemented,
    );
    // A cylinder cap is parallel to the neutral plane and is not the lateral
    // face this build drafts.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 10, "height": 5, "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [0, 0, 5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::NotImplemented,
    );
}

#[test]
fn invalid_draft_requests_are_bad_input_not_invalid_results() {
    // Selected face parallel to the neutral plane.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [10, 5, 5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
    // Pull direction perpendicular to the cylinder axis.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "cylinder", "radius": 10, "height": 5, "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [10, 0, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [1, 0, 0], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
    // An angle of 90 degrees or more cannot be a draft.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 90,
             "faces": [{"face": [0, 5, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
    // A collapse that folds a face over itself is refused, not returned invalid.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 60,
             "faces": [{"face": [0, 5, 2.5]}, {"face": [20, 5, 2.5]},
                       {"face": [10, 0, 2.5]}, {"face": [10, 10, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
    // Selector and vector validation.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"all_edges": true}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [0, 5, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 0], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [0, 5, 2.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 0], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 10, 5], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::BadInput,
    );
}

#[test]
fn coaxial_revolved_tubes_and_shafts_draft_to_freecad_reference() {
    // FreeCAD 1.1.4 PartDesign::Draft on revolved side walls:
    // evidence/draft/round2/refs.json.
    check(
        r#"{"ops": [
            {"id": "base", "op": "revolve", "angle_deg": 360,
             "polygon": [[5, 0, 0], [10, 0, 0], [10, 0, 8], [5, 0, 8]],
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [7.648421873, 6.442176872, 4]},
                       {"face": [3.824210936, 3.221088436, 4]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1621.0959992526612,
        1162.1363263300966,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "revolve", "angle_deg": 360,
             "polygon": [[5, 0, 0], [10, 0, 0], [10, 0, 8], [5, 0, 8]],
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [7.648421873, 6.442176872, 4]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1713.1531476670966,
        1167.0457444841422,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "revolve", "angle_deg": 360,
             "polygon": [[4, 0, 0], [10, 0, 0], [10, 0, 4], [7, 0, 4], [7, 0, 8], [4, 0, 8]],
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [7.648421873, 6.442176872, 2]},
                       {"face": [5.353895311, 4.509523811, 6]},
                       {"face": [3.059368749, 2.576870749, 4]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1263.5753474407384,
        1103.535422712775,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "revolve", "angle_deg": 360,
             "polygon": [[0, 0, 0], [10, 0, 0], [10, 0, 4], [6, 0, 4], [6, 0, 8], [0, 0, 8]],
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [7.648421873, 6.442176872, 2]},
                       {"face": [4.589053124, 3.865306123, 6]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1589.9958776463113,
        980.678307770898,
    );
}

#[test]
fn a_drafted_cone_side_makes_the_final_angle_with_the_axis() {
    // Analytic frustum: base radius 10, top radius 10 -/+ 8*tan(5 deg),
    // height 8.  Drafting resets the side wall to 5 degrees from the axis.
    check(
        r#"{"ops": [
            {"id": "base", "op": "cone", "radius1": 10, "radius2": 4, "height": 8,
             "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [7, 0, 4]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        2341.4716783850554,
        1072.797964876448,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "cone", "radius1": 10, "radius2": 4, "height": 8,
             "at": [0, 0, 0], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": -5,
             "faces": [{"face": [7, 0, 4]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        2693.284468920009,
        1196.0668283342325,
    );
}

#[test]
fn planar_loft_walls_draft_to_freecad_reference() {
    // FreeCAD 1.1.4 PartDesign::Draft on the same planar polyhedron:
    // evidence/draft/round2/refs.json.  The walls are reset to the final
    // angle to the pull direction.
    check(
        r#"{"ops": [
            {"id": "base", "op": "loft", "ruled": true,
             "sections": [[[0, 0, 0], [20, 0, 0], [20, 10, 0], [0, 10, 0]],
                          [[0, 0, 6], [22, 0, 6], [22, 11, 6], [0, 11, 6]]],
             "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [10.5, 0, 3]}, {"face": [21, 5.25, 3]},
                       {"face": [10.5, 10.5, 3]}, {"face": [0, 5.25, 3]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1107.716672070721,
        718.3349457205551,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "loft", "ruled": true,
             "sections": [[[0, 0, 0], [20, 0, 0], [20, 10, 0], [0, 10, 0]],
                          [[0, 0, 6], [22, 0, 6], [22, 11, 6], [0, 11, 6]]],
             "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": -5,
             "faces": [{"face": [10.5, 0, 3]}, {"face": [21, 5.25, 3]},
                       {"face": [10.5, 10.5, 3]}, {"face": [0, 5.25, 3]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        1296.6921852867174,
        806.6197659893743,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "loft", "ruled": true,
             "sections": [[[0, 0, 0], [20, 0, 0], [26, 8, 0], [20, 16, 0], [0, 16, 0], [-4, 8, 0]],
                          [[0, 0, 6], [22, 0, 6], [28.6, 8.8, 6], [22, 17.6, 6], [0, 17.6, 6], [-4.4, 8.8, 6]]],
             "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [10.5, 0, 3]}, {"face": [24.15, 4.2, 3]},
                       {"face": [24.15, 12.6, 3]}, {"face": [10.5, 16.8, 3]},
                       {"face": [-2.1, 12.6, 3]}, {"face": [-2.1, 4.2, 3]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        2279.2626342061367,
        1218.169171277987,
    );
}

#[test]
fn prisms_with_round_and_polygonal_holes_draft_to_freecad_reference() {
    // FreeCAD 1.1.4 Part::Extrusion TaperAngle=-angle on the same face with
    // holes: evidence/draft/round2/refs.json.
    check(
        r#"{"ops": [
            {"id": "base", "op": "prism",
             "polygon": [[0, 0, 0], [20, 0, 0], [20, 20, 0], [0, 20, 0]],
             "vector": [0, 0, 10], "line": 1},
            {"id": "tool1", "op": "cylinder", "radius": 4, "height": 12,
             "at": [10, 10, -1], "line": 2},
            {"id": "cut", "op": "cut", "base": "base", "tools": ["tool1"], "line": 3},
            {"id": "drafted", "op": "draft", "base": "cut", "angle_deg": -5,
             "faces": [{"face": [10, 0, 5]}, {"face": [20, 10, 5]},
                       {"face": [10, 20, 5]}, {"face": [0, 10, 5]},
                       {"face": [13.059368749, 12.576870749, 5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 4}
        ], "result": "drafted"}"#,
        3959.4314860303566,
        1854.9874038368996,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "prism",
             "polygon": [[0, 0, 0], [20, 0, 0], [20, 20, 0], [0, 20, 0]],
             "vector": [0, 0, 10], "line": 1},
            {"id": "tool1", "op": "prism",
             "polygon": [[6, 6, -1], [14, 6, -1], [14, 14, -1], [6, 14, -1]],
             "vector": [0, 0, 12], "line": 2},
            {"id": "cut", "op": "cut", "base": "base", "tools": ["tool1"], "line": 3},
            {"id": "drafted", "op": "draft", "base": "cut", "angle_deg": -5,
             "faces": [{"face": [10, 0, 5]}, {"face": [20, 10, 5]},
                       {"face": [10, 20, 5]}, {"face": [0, 10, 5]},
                       {"face": [10, 6, 5]}, {"face": [14, 10, 5]},
                       {"face": [10, 14, 5]}, {"face": [6, 10, 5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 4}
        ], "result": "drafted"}"#,
        3849.9365157451743,
        1894.2655211975846,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "prism",
             "polygon": [[0, 0, 0], [30, 0, 0], [30, 12, 0], [12, 12, 0], [12, 24, 0], [0, 24, 0]],
             "vector": [0, 0, 10], "line": 1},
            {"id": "tool1", "op": "cylinder", "radius": 3, "height": 12,
             "at": [6, 6, -1], "line": 2},
            {"id": "cut", "op": "cut", "base": "base", "tools": ["tool1"], "line": 3},
            {"id": "drafted", "op": "draft", "base": "cut", "angle_deg": -5,
             "faces": [{"face": [15, 0, 5]}, {"face": [30, 6, 5]},
                       {"face": [21, 12, 5]}, {"face": [12, 18, 5]},
                       {"face": [6, 24, 5]}, {"face": [0, 12, 5]},
                       {"face": [8.294526562, 7.932653062, 5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 4}
        ], "result": "drafted"}"#,
        5314.3417264573945,
        2343.9671458913667,
    );
    check(
        r#"{"ops": [
            {"id": "base", "op": "prism",
             "polygon": [[0, 0, 0], [26, 0, 0], [26, 20, 0], [0, 20, 0]],
             "vector": [0, 0, 9], "line": 1},
            {"id": "tool1", "op": "cylinder", "radius": 3, "height": 11,
             "at": [7, 10, -1], "line": 2},
            {"id": "tool2", "op": "cylinder", "radius": 4.5, "height": 11,
             "at": [18, 10, -1], "line": 3},
            {"id": "cut", "op": "cut", "base": "base", "tools": ["tool1", "tool2"], "line": 4},
            {"id": "drafted", "op": "draft", "base": "cut", "angle_deg": -3,
             "faces": [{"face": [13, 0, 4.5]}, {"face": [26, 10, 4.5]},
                       {"face": [13, 20, 4.5]}, {"face": [0, 10, 4.5]},
                       {"face": [9.294526562, 11.932653062, 4.5]},
                       {"face": [21.441789843, 12.898979593, 4.5]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 5}
        ], "result": "drafted"}"#,
        4146.744446864716,
        2165.4573023916178,
    );
}

#[test]
fn split_coplanar_loft_bands_and_partial_revolves_are_refused_by_name() {
    // A three-section ruled loft splits each wall into two coplanar bands;
    // the corners no longer join three distinct planes.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "loft", "ruled": true,
             "sections": [[[0, 0, 0], [20, 0, 0], [20, 10, 0], [0, 10, 0]],
                          [[0, 0, 4], [16, 0, 4], [16, 8, 4], [0, 8, 4]],
                          [[0, 0, 8], [24, 0, 8], [24, 14, 8], [0, 14, 8]]],
             "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [9, 0, 2]}, {"face": [18, 4.5, 2]},
                       {"face": [9, 9, 2]}, {"face": [0, 4.5, 2]},
                       {"face": [10, 0, 6]}, {"face": [20, 5.5, 6]},
                       {"face": [10, 11, 6]}, {"face": [0, 5.5, 6]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::NotImplemented,
    );
    // A partial-turn revolve has trimmed cylindrical faces.
    refusal(
        r#"{"ops": [
            {"id": "base", "op": "revolve", "angle_deg": 180,
             "polygon": [[5, 0, 0], [10, 0, 0], [10, 0, 8], [5, 0, 8]],
             "at": [0, 0, 0], "dir": [0, 0, 1], "line": 1},
            {"id": "drafted", "op": "draft", "base": "base", "angle_deg": 5,
             "faces": [{"face": [7.648421873, 6.442176872, 4]}],
             "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1],
             "pull": [0, 0, 1], "line": 2}
        ], "result": "drafted"}"#,
        ErrorCode::NotImplemented,
    );
}
