//! Patterned boxes that are rotated or mirrored by the placement.
//!
//! A pattern copies its tool at each placement. A box under a rotation or a
//! reflection is a rectangular prism, so it is placed as one instead of being
//! refused. The volumes and areas below are the FreeCAD 1.1.4 references in
//! `evidence/round4/compare.json` (`mp_06`, `pp_07`, `pp_08`).
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::measure;

fn check(source: &str, volume: f64, area: f64) {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let built = build_result(&recipe).expect("the part is a valid closed solid");
    assert_eq!(built.shape.solids().len(), 1);
    let mass = measure(&built.shape).expect("the part measures");
    let volume_error = (mass.volume - volume).abs() / volume.abs().max(1.0);
    assert!(
        volume_error <= 1e-9,
        "volume {:.12} vs {:.12} (relative {:.2e})",
        mass.volume,
        volume,
        volume_error
    );
    let area_error = (mass.area - area).abs() / area.abs().max(1.0);
    assert!(
        area_error <= 1e-9,
        "area {:.12} vs {:.12} (relative {:.2e})",
        mass.area,
        area,
        area_error
    );
}

#[test]
fn a_mirrored_box_boss_fuses_on_the_mirror_plane() {
    check(
        r#"{"ops": [
            {"id": "b", "op": "box", "size": [40, 20, 6], "line": 1},
            {"id": "h", "op": "box", "size": [6, 8, 6], "at": [36, 6, 4], "line": 2},
            {"id": "u", "op": "mirror", "base": "b", "at": [20, 0, 0],
             "normal": [1, 0, 0], "tool": "h", "mode": "fuse", "line": 3}
        ], "result": "u"}"#,
        5248.0,
        2624.0,
    );
}

#[test]
fn a_polar_pattern_rotates_a_box_tool_into_a_cylinder() {
    check(
        r#"{"ops": [
            {"id": "b", "op": "cylinder", "radius": 20, "height": 10,
             "at": [0, 0, 0], "line": 1},
            {"id": "h", "op": "box", "size": [8, 6, 8], "at": [15, -3, 1], "line": 2},
            {"id": "u", "op": "polar", "base": "b", "tool": "h", "count": 4,
             "at": [0, 0, 0], "angle_deg": 360, "mode": "fuse",
             "dir": [0, 0, 1], "line": 3}
        ], "result": "u"}"#,
        13156.81960922221,
        4123.277968139102,
    );
}

#[test]
fn a_polar_pattern_cuts_rotated_box_slots() {
    check(
        r#"{"ops": [
            {"id": "b", "op": "cylinder", "radius": 30, "height": 8,
             "at": [0, 0, 0], "line": 1},
            {"id": "h", "op": "box", "size": [14, 3, 10], "at": [18, -1.5, -1], "line": 2},
            {"id": "u", "op": "polar", "base": "b", "tool": "h", "count": 4,
             "at": [0, 0, 0], "angle_deg": 360, "mode": "cut",
             "dir": [0, 0, 1], "line": 3}
        ], "result": "u"}"#,
        21468.66755624878,
        7640.689815840284,
    );
}
