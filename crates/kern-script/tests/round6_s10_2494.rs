//! Regression: fuzz seed 10 `s10_2494`, a cone/sphere/box chain.
//!
//! Two boundary-extraction bugs met in this chain:
//!
//! - A cone patch with a hole showed each closed loop in its own copy of the
//!   periodic chart window. The outer loop landed in `[-2*pi, 0]` while its
//!   hole landed in `[0, 2*pi]`, so containment failed and the hole was
//!   silently dropped. The patch then had edges used once and the raw shape
//!   stayed invalid. Hole loops on a periodic-u surface are now shifted by
//!   whole turns into the outer loop's window before containment is tested.
//! - On a sphere patch, one loop wound around the pole (negative area) while
//!   a separate, ordinary positive-area sliver shared the same surface. The
//!   sliver was treated as a hole of the winding cap and the whole patch was
//!   refused. The patch now splits non-winding loops by their sign: negative
//!   loops may still be holes of the winding cap, and positive loops are
//!   independent trimmed faces on the same sphere.
//!
//! Expected volumes and areas are the fixed kernel's measurements. The final
//! volume matches an independent integrator to 5.6e-10 relative. The checks
//! below allow 1e-9 relative.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::excessive_precision
)]

use kern_script::{BuiltShape, Recipe, build_result};
use kern_topo::{measure, validate};

const PROLOGUE: &str = r#"
    {"id": "base", "op": "cone", "radius1": 12.4712, "radius2": 5.6836, "height": 33.4019, "at": [0, 0, -16.70095], "dir": [0, 0, 1]},
    {"id": "o2", "op": "sphere", "radius": 10.2746, "at": [-1.1704, 4.6811, 4.7701]},
    {"id": "o3", "op": "common", "base": "base", "tools": ["o2"]},
    {"id": "o4", "op": "box", "size": [15.1698, 16.8026, 16.6398], "at": [-9.679, -10.0001, -5.6613]},
"#;

fn o5_source(reversed: bool) -> String {
    let fuse = if reversed {
        r#"{"id": "o5", "op": "fuse", "base": "o4", "tools": ["o3"]}"#
    } else {
        r#"{"id": "o5", "op": "fuse", "base": "o3", "tools": ["o4"]}"#
    };
    format!("{{\"ops\": [{PROLOGUE}{fuse}], \"result\": \"o5\"}}")
}

fn o7_source() -> String {
    format!(
        "{{\"ops\": [{PROLOGUE}{{\"id\": \"o5\", \"op\": \"fuse\", \"base\": \"o3\", \"tools\": [\"o4\"]}}, \
         {{\"id\": \"o6\", \"op\": \"box\", \"size\": [15.2544, 16.4667, 12.1406], \"at\": [-6.888, -5.25925, -9.7177]}}, \
         {{\"id\": \"o7\", \"op\": \"cut\", \"base\": \"o5\", \"tools\": [\"o6\"]}}], \"result\": \"o7\"}}"
    )
}

fn o9_source() -> String {
    format!(
        "{{\"ops\": [{PROLOGUE}{{\"id\": \"o5\", \"op\": \"fuse\", \"base\": \"o3\", \"tools\": [\"o4\"]}}, \
         {{\"id\": \"o6\", \"op\": \"box\", \"size\": [15.2544, 16.4667, 12.1406], \"at\": [-6.888, -5.25925, -9.7177]}}, \
         {{\"id\": \"o7\", \"op\": \"cut\", \"base\": \"o5\", \"tools\": [\"o6\"]}}, \
         {{\"id\": \"o8\", \"op\": \"cylinder\", \"radius\": 9.4097, \"height\": 21.5102, \"at\": [-4.2182, -4.1077, -8.0311], \"dir\": [0, 0, 1]}}, \
         {{\"id\": \"o9\", \"op\": \"cut\", \"base\": \"o7\", \"tools\": [\"o8\"]}}], \"result\": \"o9\"}}"
    )
}

fn check(source: &str, volume: f64, area: f64) -> BuiltShape {
    let recipe = Recipe::parse(source).expect("the recipe parses");
    let built = build_result(&recipe).expect("the part builds");
    validate(&built.shape).expect("the part is a valid closed solid");
    assert_eq!(built.shape.solid_count(), 1, "the part is one solid");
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
    built
}

#[test]
fn cone_hole_aligns_with_its_outer_loop_across_the_periodic_chart() {
    check(&o5_source(false), 4834.874180052203, 1702.960635418074);
}

#[test]
fn fusing_the_box_into_the_common_keeps_the_same_solid_in_either_order() {
    check(&o5_source(true), 4834.874180414640, 1702.960635533438);
}

#[test]
fn sphere_winding_cap_and_separate_sliver_are_both_emitted() {
    check(&o7_source(), 3424.019255009652, 1688.276967953031);
}

#[test]
fn s10_2494_full_chain_builds_one_solid() {
    check(&o9_source(), 800.7521636545506, 1041.5974425449367);
}
