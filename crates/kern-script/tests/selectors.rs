//! Whole-face and whole-part selectors, and asymmetric chamfers, in recipes.
//!
//! `"face": [x, y, z]` names a face: a fillet or chamfer then blends every
//! real edge of that face, and a shell opens the face itself. `"all_edges":
//! true` blends every edge of the shape. A chamfer may also give `distance2`
//! or `angle_deg`, measured from a reference face named by `reference` (with
//! `near`) or by `face` itself. Every number below is a closed form, and the
//! box numbers are the OCCT values pinned in `kern-topo`'s blend tests.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{FRAC_PI_6, PI};

use kern_script::{Recipe, build_result};
use kern_topo::measure;

fn build(source: &str) -> kern_script::BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect("the part is a valid closed solid")
}

fn assert_volume(built: &kern_script::BuiltShape, want: f64) {
    let mass = measure(&built.shape).expect("the part measures");
    let error = (mass.volume - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "volume {:.12} vs {:.12} (relative {:.2e})",
        mass.volume,
        want,
        error
    );
}

#[test]
fn all_edges_chamfers_the_whole_cube() {
    let built = build(
        r#"{"ops": [
            {"id": "c", "op": "box", "size": [10, 10, 10], "line": 1},
            {"id": "x", "op": "chamfer", "base": "c", "distance": 0.5,
             "edges": [{"all_edges": true}], "line": 2}
        ], "result": "x"}"#,
    );
    let d = 0.5;
    let volume = 1000.0 - 60.0 * d * d + 16.0 * d * d * d / 3.0;
    assert_volume(&built, volume);
    assert_eq!(built.shape.faces().len(), 26);
}

#[test]
fn all_edges_fillets_a_thin_plate() {
    // A 50 x 50 x 4 plate rounded all round at radius 1.4. The fillets at
    // one end cut the tangent points of the next edge off its end plane;
    // the wedge check must compare only the across-edge offsets, or it
    // reports the opposite face's fillet ridge as a conflict. Closed form by
    // Steiner's formula for a box rounded by a ball of radius r.
    let built = build(
        r#"{"ops": [
            {"id": "p", "op": "box", "size": [50, 50, 4], "line": 1},
            {"id": "f", "op": "fillet", "base": "p", "radius": 1.4,
             "edges": [{"all_edges": true}], "line": 2}
        ], "result": "f"}"#,
    );
    let r = 1.4;
    let (a, b, c) = (50.0 - 2.0 * r, 50.0 - 2.0 * r, 4.0 - 2.0 * r);
    let volume = a * b * c
        + 2.0 * (a * b + b * c + c * a) * r
        + PI * (a + b + c) * r * r
        + 4.0 * PI / 3.0 * r * r * r;
    let area = 2.0 * (a * b + b * c + c * a) + 2.0 * PI * (a + b + c) * r + 4.0 * PI * r * r;
    let mass = measure(&built.shape).expect("the plate measures");
    let volume_error = (mass.volume - volume).abs() / volume;
    let area_error = (mass.area - area).abs() / area;
    assert!(
        volume_error <= 1e-9 && area_error <= 1e-9,
        "volume {:.12} (want {volume:.12}), area {:.12} (want {area:.12})",
        mass.volume,
        mass.area
    );
    assert_eq!(built.shape.faces().len(), 26);
}

#[test]
fn a_face_fillet_rounds_every_edge_of_the_face() {
    let built = build(
        r#"{"ops": [
            {"id": "c", "op": "box", "size": [10, 10, 10], "line": 1},
            {"id": "f", "op": "fillet", "base": "c", "radius": 1,
             "edges": [{"face": [5, 5, 10]}], "line": 2}
        ], "result": "f"}"#,
    );
    let volume = 1000.0 - 40.0 * (1.0 - PI / 4.0) + 4.0 * (5.0 / 3.0 - PI / 2.0);
    assert_volume(&built, volume);
    assert_eq!(built.shape.faces().len(), 10);
}

#[test]
fn a_face_shell_opens_that_face() {
    let built = build(
        r#"{"ops": [
            {"id": "p", "op": "box", "size": [40, 30, 3], "line": 1},
            {"id": "s", "op": "shell", "base": "p", "thickness": 1,
             "open_faces": [{"face": [20, 15, 3]}], "line": 2}
        ], "result": "s"}"#,
    );
    assert_volume(&built, 3600.0 - 38.0 * 28.0 * 2.0);
}

#[test]
fn a_face_selector_ignores_another_faces_unbounded_plane() {
    // The U-shaped prism's top face reaches the point (-7.5, -7, 16.5), and
    // the plane of the arm's side face x = -7.5 passes through it too, though
    // the side face itself stops at y = -13.5. OCCT shells this part: volume
    // 7781.866452903169, area 9300.286534194947, with the top open.
    let built = build(
        r#"{"ops": [
            {"id": "body", "op": "prism", "line": 1,
             "polygon": [[-0.0, 0.0, 0.0], [-60.0, 0.0, 0.0], [-60.0, -35.0, 0.0],
                         [-52.5, -35.0, 0.0], [-52.5, -13.5, 0.0], [-7.5, -13.5, 0.0],
                         [-7.5, -35.0, 0.0], [-0.0, -35.0, 0.0]],
             "vector": [0.0, 0.0, 16.5]},
            {"id": "blended", "op": "chamfer", "base": "body", "distance": 1.0,
             "edges": [{"near": [-52.5, -13.5, 8.25]}], "line": 2},
            {"id": "part", "op": "shell", "base": "blended", "thickness": 1.75,
             "open_faces": [{"near": [-7.5, -7.0, 16.5]}], "line": 3}
        ], "result": "part"}"#,
    );
    assert_volume(&built, 7781.866452903169);
    let mass = measure(&built.shape).unwrap();
    let error = (mass.area - 9300.286534194947).abs() / 9300.286534194947;
    assert!(error <= 1e-9, "area {:.12}", mass.area);
}

#[test]
fn a_two_distance_chamfer_measures_from_the_named_face() {
    let built = build(
        r#"{"ops": [
            {"id": "p", "op": "box", "size": [40, 30, 3], "line": 1},
            {"id": "c", "op": "chamfer", "base": "p", "distance": 1,
             "distance2": 2,
             "edges": [{"near": [20, 0, 3], "reference": [20, 15, 3]}], "line": 2}
        ], "result": "c"}"#,
    );
    assert_volume(&built, 3600.0 - 40.0);
}

#[test]
fn a_distance_and_angle_chamfer_solves_the_other_side() {
    let built = build(
        r#"{"ops": [
            {"id": "p", "op": "box", "size": [40, 30, 3], "line": 1},
            {"id": "c", "op": "chamfer", "base": "p", "distance": 1,
             "angle_deg": 30,
             "edges": [{"near": [20, 0, 3], "reference": [20, 15, 3]}], "line": 2}
        ], "result": "c"}"#,
    );
    let second = FRAC_PI_6.tan();
    assert_volume(&built, 3600.0 - 40.0 * 0.5 * second);
}

#[test]
fn a_face_reference_chamfers_a_cylinders_rim() {
    let built = build(
        r#"{"ops": [
            {"id": "c", "op": "cylinder", "radius": 10, "height": 10, "line": 1},
            {"id": "x", "op": "chamfer", "base": "c", "distance": 1,
             "distance2": 2, "edges": [{"face": [0, 0, 10]}], "line": 2}
        ], "result": "x"}"#,
    );
    assert_volume(&built, 1000.0 * PI - 58.0 * PI / 3.0);
}

#[test]
fn an_asymmetric_chamfer_without_a_reference_is_named() {
    let recipe = Recipe::parse(
        r#"{"ops": [
            {"id": "p", "op": "box", "size": [40, 30, 3], "line": 1},
            {"id": "c", "op": "chamfer", "base": "p", "distance": 1,
             "distance2": 2, "edges": [{"near": [20, 0, 3]}], "line": 2}
        ], "result": "c"}"#,
    )
    .unwrap();
    let error = recipe.validate().unwrap_err();
    assert_eq!(error.code.as_str(), "BAD_INPUT");
    assert_eq!(error.line, 2);
    assert!(error.message.contains("reference"), "{}", error.message);
}

/// A 40 x 30 rounded rectangle (corner radius 5) extruded 10 high. Its top
/// rim is a tangent chain of four straight edges and four arcs; OCCT blends
/// the whole chain when any one of them is named.
const ROUNDED_PRISM: &str = r#"
{
 "ops": [
  {"id": "p", "op": "prism", "vector": [0, 0, 10], "line": 1,
   "polygon": [
    [5, 0, 0], [35, 0, 0], {"arc_through": [38.53553390593274, 1.464466094067262, 0]}, [40, 5, 0],
    [40, 25, 0], {"arc_through": [38.53553390593274, 28.535533905932738, 0]}, [35, 30, 0],
    [5, 30, 0], {"arc_through": [1.464466094067262, 28.535533905932738, 0]}, [0, 25, 0],
    [0, 5, 0], {"arc_through": [1.464466094067262, 1.464466094067262, 0]}
   ]},
  {"id": "f", "op": "fillet", "base": "p", "radius": 1, "line": 2,
   "edges": [{"near": [20, 0, 10]}]}
 ],
 "result": "f"
}
"#;

#[test]
fn one_named_rim_edge_fillets_the_whole_tangent_chain() {
    // OCCT's spine is C1 by default, so one named rim edge blends the whole
    // tangent loop. Kern builds that loop in one pass; the reference is OCCT's
    // makeFillet(1) on this prism: volume 11757.497249759454, area
    // 3614.389873211291, 18 faces.
    let built = build(ROUNDED_PRISM);
    assert_volume(&built, 11757.497249759454);
    assert_eq!(built.shape.faces().len(), 18);
}

#[test]
fn a_face_selector_on_that_chain_builds_the_same_rim() {
    let source = ROUNDED_PRISM.replace("\"near\": [20, 0, 10]", "\"face\": [20, 15, 10]");
    let built = build(&source);
    assert_volume(&built, 11757.497249759454);
    let mass = measure(&built.shape).unwrap();
    let error = (mass.area - 3614.389873211291).abs() / 3614.389873211291;
    assert!(error <= 1e-9, "area {:.12}", mass.area);
}

#[test]
fn a_chamfer_follows_the_same_tangent_chain() {
    // OCCT's makeChamfer(1) on the same prism: volume 11720.737397680696,
    // area 3592.955940300997.
    let source = ROUNDED_PRISM.replace(
        "\"op\": \"fillet\", \"base\": \"p\", \"radius\": 1",
        "\"op\": \"chamfer\", \"base\": \"p\", \"distance\": 1",
    );
    let built = build(&source);
    assert_volume(&built, 11720.737397680696);
}
