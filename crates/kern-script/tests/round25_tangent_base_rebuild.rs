//! Regression: a later cut or hole on a fused solid with a tangent boss.
//!
//! A radius-2.8 cylinder at (5, 5, 0) is exactly tangent to both inner cavity
//! walls (x = 2.2 and y = 2.2) of a 20 x 20 x 10 open-top shell 2.2 thick. The
//! fuse builds, with the zero-width tangent seam carried by the cylinder face
//! while the planar cavity wall has no seam edge of its own. A later boolean
//! reuses that fused solid as one operand; its two same-owner faces are not
//! topologically adjacent, so patch pruning dropped the tangent line candidate
//! and left the boss rim as one unsplit circle. Probing that circle at its
//! midpoint landed on the tangency and flipped the face orientation, which
//! refused both later operations with `NOT_IMPLEMENTED`.
//!
//! The expected volumes and areas are closed-form:
//! - tray: floor 20*20*2.2 plus rim walls (20*20 - 15.6*15.6) * 7.8,
//!   area 20*20 + 4*20*10 + (20*20 - 15.6*15.6) + 4*15.6*7.8 + 15.6*15.6;
//! - boss above the floor: `pi * 2.8^2 * 3.8` of volume and `2 pi * 2.8 * 3.8`
//!   of side area (the disk it adds on top replaces the floor disk it covers);
//! - cut window: it removes the wall block 2.2*6*5 plus a floor strip
//!   0.8*6*0.2, and changes area by +54.72 added reveal faces - 63.6 removed
//!   wall/floor face patches = -8.88;
//! - hole: it removes `pi * 1.5^2 * 2` and adds only the cylindrical wall
//!   `2 pi * 1.5 * 2` (the two end disks cancel).
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{BuiltShape, Recipe, build_result};
use kern_topo::{measure, validate};
use std::f64::consts::PI;

const BODY_AND_TANGENT_BOSS: &str = r#"
  {"id": "body", "op": "box", "size": [20, 20, 10], "at": [0, 0, 0]},
  {"id": "tray", "op": "shell", "base": "body", "thickness": 2.2,
   "open_faces": [{"near": [10, 10, 10]}]},
  {"id": "boss", "op": "cylinder", "radius": 2.8, "height": 6, "at": [5, 5, 0]},
  {"id": "fused", "op": "fuse", "base": "tray", "tools": ["boss"]}
"#;

const CUT_TAIL: &str = r#",
  {"id": "win", "op": "box", "size": [4, 6, 5], "at": [-1, 7, 2]},
  {"id": "part", "op": "cut", "base": "fused", "tools": ["win"]}
"#;

const HOLE_TAIL: &str = r#",
  {"id": "part", "op": "hole", "base": "fused", "diameter": 3, "depth": 2,
   "positions": [[20, 10, 5]], "dir": [-1, 0, 0]}
"#;

fn recipe(body_and_boss: &str, tail: &str) -> String {
    format!("{{\"ops\": [{body_and_boss}{tail}], \"result\": \"part\"}}")
}

fn build(source: &str) -> BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let built = build_result(&recipe).expect("the part builds");
    validate(&built.shape).expect("the part is a valid closed solid");
    assert_eq!(built.shape.solid_count(), 1, "the part is one solid");
    built
}

fn check(built: &BuiltShape, volume: f64, area: f64) {
    let mass = measure(&built.shape).expect("the part measures");
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} should be {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} should be {area}",
        mass.area
    );
}

fn fused_properties() -> (f64, f64) {
    let tray_volume = 20.0 * 20.0 * 2.2 + (20.0 * 20.0 - 15.6 * 15.6) * 7.8;
    let tray_area = 20.0 * 20.0
        + 4.0 * 20.0 * 10.0
        + (20.0 * 20.0 - 15.6 * 15.6)
        + 4.0 * 15.6 * 7.8
        + 15.6 * 15.6;
    let boss_volume = PI * 2.8 * 2.8 * 3.8;
    let boss_area = 2.0 * PI * 2.8 * 3.8;
    (tray_volume + boss_volume, tray_area + boss_area)
}

#[test]
fn cut_after_fusing_a_tangent_boss_builds() {
    let built = build(&recipe(BODY_AND_TANGENT_BOSS, CUT_TAIL));
    let (volume, area) = fused_properties();
    let removed = 2.2 * 6.0 * 5.0 + 0.8 * 6.0 * 0.2;
    let added = 1.2 + 11.16 + 11.16 + 13.2 + 18.0;
    let removed_faces = 30.0 + 28.8 + 4.8;
    check(&built, volume - removed, area + added - removed_faces);
}

#[test]
fn hole_after_fusing_a_tangent_boss_builds() {
    let built = build(&recipe(BODY_AND_TANGENT_BOSS, HOLE_TAIL));
    let (volume, area) = fused_properties();
    let removed = PI * 1.5 * 1.5 * 2.0;
    let added = 2.0 * PI * 1.5 * 2.0;
    check(&built, volume - removed, area + added);
}

#[test]
fn clear_and_overlapping_boss_controls_still_build() {
    // Boss moved 0.2 mm clear of both cavity walls: same cut geometry.
    let clear = BODY_AND_TANGENT_BOSS.replace(
        r#""radius": 2.8, "height": 6, "at": [5, 5, 0]"#,
        r#""radius": 2.8, "height": 6, "at": [5.2, 5.2, 0]"#,
    );
    let clear_cut = build(&recipe(&clear, CUT_TAIL));
    let (volume, area) = fused_properties();
    let removed = 2.2 * 6.0 * 5.0 + 0.8 * 6.0 * 0.2;
    let added = 1.2 + 11.16 + 11.16 + 13.2 + 18.0;
    let removed_faces = 30.0 + 28.8 + 4.8;
    check(&clear_cut, volume - removed, area + added - removed_faces);

    // Boss radius 3.0 overlapping both cavity walls by 0.2 mm: the cut window
    // nicks the boss, so only the build/validity is asserted here.
    let overlap = BODY_AND_TANGENT_BOSS.replace(
        r#""radius": 2.8, "height": 6, "at": [5, 5, 0]"#,
        r#""radius": 3, "height": 6, "at": [5, 5, 0]"#,
    );
    let overlap_cut = build(&recipe(&overlap, CUT_TAIL));
    let mass = measure(&overlap_cut.shape).expect("the overlapping boss part measures");
    assert!(
        mass.volume > 2000.0 && mass.volume < 2300.0,
        "volume {}",
        mass.volume
    );

    let overlap_hole = build(&recipe(&overlap, HOLE_TAIL));
    let mass = measure(&overlap_hole.shape).expect("the overlapping boss hole part measures");
    assert!(
        mass.volume > 2000.0 && mass.volume < 2300.0,
        "volume {}",
        mass.volume
    );
}
