//! The `hole` and `slot` operations, against closed-form volumes.
//!
//! Each `hole` is a cut with exact tools (a cylinder and, when asked, a wider
//! cylinder or a cone), so the volume is the base volume minus the tool
//! volume. The one case without a simple closed form is the review's
//! countersink 2.5 mm from a wall edge (BUG 2): its cone breaks out of the
//! side face, and the pinned number is the FreeCAD one to 2.6e-8 relative.
//! Every slot is a stadium prism, so its volume is the stadium area times the
//! depth.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use std::f64::consts::PI;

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
        "volume {} should be {want} (relative error {error:e})",
        mass.volume
    );
}

fn assert_area(built: &kern_script::BuiltShape, want: f64) {
    let mass = measure(&built.shape).expect("the part measures");
    let error = (mass.area - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "area {} should be {want} (relative error {error:e})",
        mass.area
    );
}

fn refuse(source: &str) -> kern_script::KernelError {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    build_result(&recipe).expect_err("the part is refused")
}

/// The radius of the circle at `height` in a countersink frustum that runs
/// from `top_radius` at the face down to `bottom_radius` at `height`.
fn frustum_volume(top_radius: f64, bottom_radius: f64, height: f64) -> f64 {
    PI * height / 3.0
        * (top_radius * top_radius + top_radius * bottom_radius + bottom_radius * bottom_radius)
}

#[test]
fn a_through_hole_is_a_cylinder_out_of_the_plate() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6, "at": [10, 10, 10]}
        ], "result": "bore"}"#,
    );
    assert_volume(&built, 4000.0 - PI * 9.0 * 10.0);
    // Four sides, two 20 x 20 faces less the bore's rims, and the bore wall.
    assert_area(
        &built,
        4.0 * 200.0 + 2.0 * (400.0 - PI * 9.0) + PI * 6.0 * 10.0,
    );
}

#[test]
fn a_blind_hole_stops_exactly_at_its_depth() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6,
             "at": [10, 10, 10], "depth": 4}
        ], "result": "bore"}"#,
    );
    assert_volume(&built, 4000.0 - PI * 9.0 * 4.0);
}

#[test]
fn a_blind_hole_from_the_bottom_face_grows_upward() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6,
             "at": [10, 10, 0], "depth": 3}
        ], "result": "bore"}"#,
    );
    assert_volume(&built, 4000.0 - PI * 9.0 * 3.0);
    let mass = measure(&built.shape).expect("the part measures");
    // Material is missing from the bottom, so the centre rises.
    assert!(
        mass.center.z > 5.0,
        "the bore is at the bottom: {}",
        mass.center.z
    );
}

#[test]
fn a_counterbore_removes_the_wider_ring_only_to_its_own_depth() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6, "at": [10, 10, 10],
             "counterbore": {"diameter": 12, "depth": 3}}
        ], "result": "bore"}"#,
    );
    let ring = PI * (36.0 - 9.0) * 3.0;
    assert_volume(&built, 4000.0 - PI * 9.0 * 10.0 - ring);
}

#[test]
fn a_countersink_is_a_frustum_over_the_bore() {
    // A 90 degree countersink 12 wide on a 6 wide bore: the cone drops 3 mm
    // and the bore runs 10 mm through.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6, "at": [10, 10, 10],
             "countersink": {"diameter": 12, "angle_deg": 90}}
        ], "result": "bore"}"#,
    );
    let frustum = frustum_volume(6.0, 3.0, 3.0);
    assert_volume(&built, 4000.0 - frustum - PI * 9.0 * 7.0);
}

#[test]
fn a_countersink_that_breaks_out_of_the_side_is_cut_exactly() {
    // The review's BUG 2: an M3 countersunk hole 2.5 mm from the edge of a
    // 20 x 20 x 5 plate. The 8 mm rim crosses x = 0, so the cone is trimmed
    // by the wall; FreeCAD measures 1920.1021 mm^3.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 5]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 3.2,
             "at": [2.5, 10, 5],
             "countersink": {"diameter": 8, "angle_deg": 90}}
        ], "result": "bore"}"#,
    );
    assert_volume(&built, 1920.1020507198314);
    let mass = measure(&built.shape).expect("the part measures");
    assert!(
        (mass.volume - 1920.1021).abs() < 1e-4,
        "FreeCAD's 1920.1021 agrees: {}",
        mass.volume
    );
}

#[test]
fn a_countersink_rim_crossing_onto_a_rising_ridge_is_cut_by_the_full_cone() {
    // Round 24 `repro_angled_edge_breakout.json`: the entry face slopes up to
    // a ridge at x = 20, where the neighbouring face rises more steeply above
    // the entry plane. The 8 mm rim crosses that ridge, and the full cone
    // keeps cutting on the higher face. FreeCAD measures volume 12664.295019
    // and area 3702.737673.
    let built = build(
        r#"{"ops": [
            {"id": "body", "op": "prism", "vector": [0, 20, 0],
             "polygon": [[0, 0, 0], [40, 0, 0], [40, 0, 24], [20, 0, 15], [0, 0, 10]]},
            {"id": "part", "op": "hole", "base": "body", "diameter": 4, "depth": 8,
             "at": [18, 10, 14.5],
             "countersink": {"diameter": 8, "angle_deg": 90}}
        ], "result": "part"}"#,
    );
    let mass = measure(&built.shape).expect("the part measures");
    let dv = (mass.volume - 12664.295019).abs() / 12664.295019;
    let da = (mass.area - 3702.737673).abs() / 3702.737673;
    assert!(
        dv <= 1e-6,
        "volume {} vs FreeCAD 12664.295019 ({dv:e})",
        mass.volume
    );
    assert!(
        da <= 1e-6,
        "area {} vs FreeCAD 3702.737673 ({da:e})",
        mass.area
    );
}

#[test]
fn a_countersink_whose_rim_stays_on_the_entry_face_leaves_a_nearby_rib_alone() {
    // Round 9 `r9_bracket_wall_gussets`: a countersink whose whole rim lies
    // on the shelf face must not extend its cone into a rib standing 8 mm
    // beside the hole (the rim radius is 5.5 mm, so the rib is outside the
    // rim but inside an unconditional rim-radius extension of the cone).
    let built = build(
        r#"{"ops": [
            {"id": "shelf", "op": "box", "size": [40, 30, 6]},
            {"id": "rib", "op": "box", "at": [10, 0, 0], "size": [6, 30, 30]},
            {"id": "body", "op": "fuse", "base": "shelf", "tools": ["rib"]},
            {"id": "part", "op": "hole", "base": "body", "diameter": 6,
             "at": [24, 15, 6], "depth": 5,
             "countersink": {"diameter": 11, "angle_deg": 90}}
        ], "result": "part"}"#,
    );
    let body = 40.0 * 30.0 * 6.0 + 6.0 * 30.0 * 30.0 - 6.0 * 30.0 * 6.0;
    let removed = frustum_volume(5.5, 3.0, 2.5) + PI * 9.0 * 2.5;
    assert_volume(&built, body - removed);
}

#[test]
fn a_countersink_rim_leaving_onto_a_curved_face_is_refused_by_name() {
    // Round 35 KB35-03: the leaf top is planar, and the countersink rim crosses
    // onto the rising cylindrical barrel. The full-cone extension and the
    // reference helper's cone capped 1 mm above the entry plane cut different
    // solids there, so the hole is refused by name rather than guessing.
    let error = refuse(
        r#"{"ops": [
            {"id": "barrel", "op": "cylinder", "radius": 11, "height": 48,
             "at": [0, 0, 0], "dir": [0, 1, 0]},
            {"id": "leaf", "op": "box", "size": [27.3, 48, 3.5], "at": [2.2, 0, -1.75]},
            {"id": "body", "op": "fuse", "base": "barrel", "tools": ["leaf"]},
            {"id": "part", "op": "hole", "base": "body", "diameter": 3.4,
             "positions": [[12.574, 7, 1.75]], "dir": [0, 0, -1], "depth": 3.5,
             "countersink": {"diameter": 6.6, "angle_deg": 90}}
        ], "result": "part"}"#,
    );
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert_eq!(error.op, "part");
    assert!(error.message.contains("countersink"), "{}", error.message);
    assert!(
        error.message.contains("curved cylinder face"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("full countersink cone"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("planar entry face"),
        "{}",
        error.message
    );
}

#[test]
fn several_positions_cut_several_holes() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 30, 10]},
            {"id": "bores", "op": "hole", "base": "plate", "diameter": 6,
             "face": [20, 15, 10],
             "positions": [[10, 10, 10], [30, 10, 10], [20, 20, 10]]}
        ], "result": "bores"}"#,
    );
    assert_volume(&built, 12000.0 - 3.0 * PI * 9.0 * 10.0);
}

#[test]
fn a_hole_is_params_aware() {
    let built = build(
        r#"{"params": {"d": 6, "plate": 20, "thick": 10, "deep": "thick / 2"},
            "ops": [
            {"id": "block", "op": "box", "at": [0, 0, 0],
             "size": ["plate", "plate", "thick"]},
            {"id": "bore", "op": "hole", "base": "block", "diameter": "d",
             "at": ["plate / 2", "plate / 2", "thick"], "depth": "deep"}
        ], "result": "bore"}"#,
    );
    assert_volume(&built, 4000.0 - PI * 9.0 * 5.0);
}

#[test]
fn a_through_slot_is_a_stadium_prism() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 20, 10]},
            {"id": "slot", "op": "slot", "base": "plate",
             "from": [10, 10, 10], "to": [30, 10, 10], "width": 8}
        ], "result": "slot"}"#,
    );
    let stadium = 20.0 * 8.0 + PI * 16.0;
    assert_volume(&built, 8000.0 - stadium * 10.0);
}

#[test]
fn a_blind_slot_stops_at_its_depth() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 20, 10]},
            {"id": "slot", "op": "slot", "base": "plate",
             "from": [10, 10, 10], "to": [30, 10, 10], "width": 8, "depth": 4}
        ], "result": "slot"}"#,
    );
    let stadium = 20.0 * 8.0 + PI * 16.0;
    assert_volume(&built, 8000.0 - stadium * 4.0);
}

#[test]
fn a_blind_slot_on_a_long_plate_closes_when_its_cap_extreme_falls_between_loop_samples() {
    // Regression for a rounded-prism fuzz blind slot (`rr_slot_008` and
    // siblings): the slot's round cap is small next to the long plate face,
    // and its extreme along the plate falls between two samples of the face's
    // stored trim loop. The face window used to miss the cap by the chord's
    // sagitta, drop the floor rim and leave the end cylinder open.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [75.449, 38.143, 14.494]},
            {"id": "slot", "op": "slot", "base": "plate",
             "from": [29.323, 22.432, 14.494], "to": [55.995, 22.432, 14.494],
             "width": 4.09, "depth": 2.828}
        ], "result": "slot"}"#,
    );
    let length = 55.995 - 29.323;
    let radius = 4.09 / 2.0;
    let stadium = length * 4.09 + PI * radius * radius;
    assert_volume(&built, 75.449 * 38.143 * 14.494 - stadium * 2.828);
}

#[test]
fn a_slot_may_run_diagonally_across_the_face() {
    // The stadium is the same shape wherever it points, so the volume does not
    // depend on the direction of `from -> to`.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 40, 10]},
            {"id": "slot", "op": "slot", "base": "plate",
             "from": [20, 20, 10], "to": [30, 30, 10], "width": 4, "depth": 5}
        ], "result": "slot"}"#,
    );
    let length = (200.0f64).sqrt();
    let stadium = length * 4.0 + PI * 4.0;
    assert_volume(&built, 16000.0 - stadium * 5.0);
}

#[test]
fn a_slot_may_enter_a_side_face() {
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 20, 10]},
            {"id": "slot", "op": "slot", "base": "plate",
             "from": [40, 5, 5], "to": [40, 15, 5], "width": 4}
        ], "result": "slot"}"#,
    );
    let stadium = 10.0 * 4.0 + PI * 4.0;
    assert_volume(&built, 8000.0 - stadium * 40.0);
}

#[test]
fn a_slot_is_params_aware() {
    let built = build(
        r#"{"params": {"w": 8, "half": "w / 2", "len": 20},
            "ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 20, 10]},
            {"id": "slot", "op": "slot", "base": "plate",
             "from": [10, 10, 10], "to": ["10 + len", 10, 10], "width": "w"}
        ], "result": "slot"}"#,
    );
    let stadium = 20.0 * 8.0 + PI * 16.0;
    assert_volume(&built, 8000.0 - stadium * 10.0);
}

#[test]
fn a_countersink_on_a_curved_face_is_refused_by_name() {
    let error = refuse(
        r#"{"ops": [
            {"id": "peg", "op": "cylinder", "radius": 4, "height": 20, "at": [0, 0, 0]},
            {"id": "bore", "op": "hole", "base": "peg", "diameter": 2,
             "at": [4, 0, 10],
             "countersink": {"diameter": 4, "angle_deg": 90}}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("countersink") && error.message.contains("cylind"),
        "the refusal names the feature and the surface: {}",
        error.message
    );
}

#[test]
fn a_hole_along_a_slanted_axis_removes_the_whole_cylinder() {
    // The tool cap used to start a clearance above the entry point, so half
    // of the oblique opening lay above the cap and stayed uncut. The removed
    // volume of a blind cylinder is pi r^2 depth by symmetry about the entry
    // point, whatever the tilt. FreeCAD gives 3830.353996552955.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6,
             "at": [10, 10, 10], "dir": [0, 0.2, -1], "depth": 6}
        ], "result": "bore"}"#,
    );
    assert_volume(&built, 4000.0 - PI * 9.0 * 6.0);
}

#[test]
fn a_square_hole_starts_flush_on_its_entry_face() {
    // Round 35 KB35-01: the cutter used to start a clearance above the entry
    // plane, slicing a sliver off the boss that stands above the base face.
    // The boss above z = 6 stays whole at 8 x 8 x 9.
    let built = build(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 20, 6], "at": [0, 0, 0]},
            {"id": "boss", "op": "box", "size": [8, 8, 10], "at": [6, 6, 5]},
            {"id": "body", "op": "fuse", "base": "base", "tools": ["boss"]},
            {"id": "part", "op": "hole", "base": "body", "diameter": 60,
             "positions": [[1, 1, 6]], "dir": [0, 0, -1], "depth": 6}
        ], "result": "part"}"#,
    );
    assert_volume(&built, 576.0);
    assert_area(&built, 416.0);
    let (low, high) = kern_topo::bounds(&built.shape).expect("the part has bounds");
    assert!((low.z - 6.0).abs() < 1e-9, "z-min {} should be 6", low.z);
    assert!(
        (high.z - 15.0).abs() < 1e-9,
        "z-max {} should be 15",
        high.z
    );
}

#[test]
fn a_square_slot_starts_flush_on_its_entry_face() {
    // Round 35 KB35-01, slot flavour: the shifted stadium prism used to cut
    // the same sliver off a boss above the entry plane.
    let built = build(
        r#"{"ops": [
            {"id": "base", "op": "box", "size": [20, 20, 6], "at": [0, 0, 0]},
            {"id": "boss", "op": "box", "size": [8, 8, 10], "at": [6, 6, 5]},
            {"id": "body", "op": "fuse", "base": "base", "tools": ["boss"]},
            {"id": "part", "op": "slot", "base": "body",
             "from": [2, 10, 6], "to": [18, 10, 6], "width": 24, "depth": 6,
             "dir": [0, 0, -1]}
        ], "result": "part"}"#,
    );
    assert_volume(&built, 576.0);
    assert_area(&built, 416.0);
    let (low, _) = kern_topo::bounds(&built.shape).expect("the part has bounds");
    assert!((low.z - 6.0).abs() < 1e-9, "z-min {} should be 6", low.z);
}

#[test]
fn a_counterbore_on_a_slanted_face_removes_the_same_ring() {
    // The wider cylinder also enters through an ellipse on the slant face;
    // averaging over the circular cross-section cancels the tilt, so the ring
    // is pi (R^2 - r^2) depth. FreeCAD gives 3618.2964931441143.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6,
             "at": [10, 10, 10], "dir": [0, 0.2, -1], "depth": 6,
             "counterbore": {"diameter": 12, "depth": 2.5}}
        ], "result": "bore"}"#,
    );
    let ring = PI * (36.0 - 9.0) * 2.5;
    assert_volume(&built, 4000.0 - PI * 9.0 * 6.0 - ring);
}

#[test]
fn a_countersink_on_a_slanted_face_matches_the_closed_form() {
    // A 90 degree cone (slope m = 1) with radius R at the entry point's axial
    // plane meets the face, tilted by tan(t) = 0.2, in an ellipse. Let
    // k = m tan(t). Integrating the cone-minus-bore flare over the plane
    // gives pi / m * (R^3 / (3 (1 - k^2)^(3/2)) - R r^2 + 2 r^3 / 3)
    // = 127.380757626117 mm^3, plus the bore 54 pi. FreeCAD gives
    // 3702.973239013145 mm^3.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6,
             "at": [10, 10, 10], "dir": [0, 0.2, -1], "depth": 6,
             "countersink": {"diameter": 12, "angle_deg": 90}}
        ], "result": "bore"}"#,
    );
    let (r, big_r, slope, tan_tilt, depth) = (3.0_f64, 6.0_f64, 1.0_f64, 0.2_f64, 6.0_f64);
    let k = slope * tan_tilt;
    let flare = PI / slope
        * (big_r.powi(3) / (3.0 * (1.0 - k * k).powf(1.5)) - big_r * r * r + 2.0 * r.powi(3) / 3.0);
    assert_volume(&built, 4000.0 - PI * r * r * depth - flare);
}

#[test]
fn a_countersink_too_shallow_for_a_slanted_face_is_refused_by_name() {
    let error = refuse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6,
             "at": [10, 10, 10], "dir": [0, 0.2, -1], "depth": 6,
             "countersink": {"diameter": 12, "angle_deg": 160}}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("countersink")
            && error.message.contains("not steeper")
            && error.message.contains("would not close"),
        "{}",
        error.message
    );
}

#[test]
fn a_counterbore_and_countersink_on_a_rotated_face_are_exact() {
    // The same plate and hole, turned 30 degrees about X: the face is no
    // longer square to any coordinate axis, but the cut is unchanged.
    let at = "[10, 3.660254037844386, 13.660254037844386]";
    let counterbore = build(&format!(
        r#"{{"ops": [
            {{"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]}},
            {{"id": "tilted", "op": "rotate", "base": "plate", "angle_deg": 30,
             "at": [0, 0, 0], "dir": [1, 0, 0]}},
            {{"id": "bore", "op": "hole", "base": "tilted", "diameter": 4,
             "at": {at}, "depth": 4,
             "counterbore": {{"diameter": 8, "depth": 1.5}}}}
        ], "result": "bore"}}"#
    ));
    assert_volume(&counterbore, 4000.0 - PI * 4.0 * 4.0 - PI * 12.0 * 1.5);
    let countersink = build(&format!(
        r#"{{"ops": [
            {{"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]}},
            {{"id": "tilted", "op": "rotate", "base": "plate", "angle_deg": 30,
             "at": [0, 0, 0], "dir": [1, 0, 0]}},
            {{"id": "bore", "op": "hole", "base": "tilted", "diameter": 4,
             "at": {at}, "depth": 4,
             "countersink": {{"diameter": 8, "angle_deg": 90}}}}
        ], "result": "bore"}}"#
    ));
    assert_volume(&countersink, 4000.0 - 80.0 / 3.0 * PI);
}

#[test]
fn a_hole_point_off_every_face_is_refused() {
    let error = refuse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6, "at": [10, 10, 5]}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "BAD_INPUT");
    assert!(error.message.contains("not on a face"), "{}", error.message);
}

#[test]
fn a_hole_given_both_at_and_positions_is_refused() {
    let error = refuse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6,
             "at": [10, 10, 10], "positions": [[5, 5, 10]]}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "BAD_INPUT");
    assert!(error.message.contains("exactly one"), "{}", error.message);
}

#[test]
fn a_slot_with_one_end_point_is_refused() {
    let error = refuse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 20, 10]},
            {"id": "slot", "op": "slot", "base": "plate",
             "from": [10, 10, 10], "to": [10, 10, 10], "width": 8}
        ], "result": "slot"}"#,
    );
    assert_eq!(error.code.as_str(), "BAD_INPUT");
    assert!(error.message.contains("hole"), "{}", error.message);
}

#[test]
fn a_slot_on_a_curved_face_is_refused_by_name() {
    let error = refuse(
        r#"{"ops": [
            {"id": "peg", "op": "cylinder", "radius": 6, "height": 30, "at": [0, 0, 0]},
            {"id": "slot", "op": "slot", "base": "peg",
             "from": [6, 0, 10], "to": [6, 0, 20], "width": 4}
        ], "result": "slot"}"#,
    );
    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
    assert!(
        error.message.contains("slot") && error.message.contains("cylind"),
        "{}",
        error.message
    );
}

#[test]
fn a_counterbore_wider_than_its_hole_is_refused() {
    let error = refuse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [20, 20, 10]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 6, "at": [10, 10, 10],
             "counterbore": {"diameter": 6, "depth": 3}}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "BAD_INPUT");
    assert!(
        error.message.contains("greater than the hole diameter"),
        "{}",
        error.message
    );
}

#[test]
fn a_counterbore_as_deep_as_the_plate_is_refused_by_name() {
    // 40 x 30 x 5 plate, d3 hole, d6 counterbore 9 deep: used to build a
    // wide through hole in place of a blind counterbore.
    let error = refuse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 30, 5]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 3,
             "at": [20, 15, 5], "counterbore": {"diameter": 6, "depth": 9}}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("counterbore")
            && error.message.contains("depth")
            && error.message.contains("thickness"),
        "{}",
        error.message
    );

    // Depth equal to the plate thickness leaves no counterbore seat.
    let error = refuse(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 30, 5]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 3,
             "at": [20, 15, 5], "counterbore": {"diameter": 6, "depth": 5}}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);

    // A counterbore just short of the far face builds its exact volume.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 30, 5]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 3,
             "at": [20, 15, 5], "counterbore": {"diameter": 6, "depth": 4.9}}
        ], "result": "bore"}"#,
    );
    assert_volume(
        &built,
        40.0 * 30.0 * 5.0 - PI * 1.5 * 1.5 * 5.0 - PI * (3.0 * 3.0 - 1.5 * 1.5) * 4.9,
    );
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 30, 5]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 3,
             "at": [20, 15, 5], "counterbore": {"diameter": 6, "depth": 2}}
        ], "result": "bore"}"#,
    );
    assert_volume(
        &built,
        40.0 * 30.0 * 5.0 - PI * 1.5 * 1.5 * 5.0 - PI * (3.0 * 3.0 - 1.5 * 1.5) * 2.0,
    );

    // A plain through hole with a depth longer than the plate still builds.
    let built = build(
        r#"{"ops": [
            {"id": "plate", "op": "box", "at": [0, 0, 0], "size": [40, 30, 5]},
            {"id": "bore", "op": "hole", "base": "plate", "diameter": 3,
             "at": [20, 15, 5], "depth": 50}
        ], "result": "bore"}"#,
    );
    assert_volume(&built, 40.0 * 30.0 * 5.0 - PI * 1.5 * 1.5 * 5.0);

    // On a sphere the material under the pole is the 20 mm diameter: a 30 mm
    // deep counterbore must be refused, a 3 mm deep one builds its exact
    // volume.
    let error = refuse(
        r#"{"ops": [
            {"id": "ball", "op": "sphere", "radius": 10, "at": [0, 0, 0]},
            {"id": "bore", "op": "hole", "base": "ball", "diameter": 2,
             "at": [0, 0, 10], "dir": [0, 0, -1],
             "counterbore": {"diameter": 4, "depth": 30}}
        ], "result": "bore"}"#,
    );
    assert_eq!(error.code.as_str(), "BAD_INPUT", "{}", error.message);
    assert!(
        error.message.contains("depth")
            && error.message.contains("30")
            && error.message.contains("thickness")
            && error.message.contains("20"),
        "{}",
        error.message
    );
    let built = build(
        r#"{"ops": [
            {"id": "ball", "op": "sphere", "radius": 10, "at": [0, 0, 0]},
            {"id": "bore", "op": "hole", "base": "ball", "diameter": 2,
             "at": [0, 0, 10], "dir": [0, 0, -1],
             "counterbore": {"diameter": 4, "depth": 3}}
        ], "result": "bore"}"#,
    );
    // The counterbore reaches the sphere surface for r <= 2 from z = 7 up;
    // the 1 mm bore then runs from z = 7 down to the sphere surface.
    let step = 2.0 * PI * ((1000.0_f64 - 96.0_f64.powf(1.5)) / 3.0 - 14.0);
    let barrel = 2.0 * PI * (3.5 + (1000.0_f64 - 99.0_f64.powf(1.5)) / 3.0);
    assert_volume(&built, 4.0 / 3.0 * PI * 1000.0 - step - barrel);
}
