//! Regression tests for worker 4 round-31 kernel fixes.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{measure, validate};

fn build(recipe: &str) -> kern_script::BuiltShape {
    let parsed = Recipe::parse(recipe).expect("recipe parses");
    build_result(&parsed).expect("recipe builds")
}

fn close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{what}: {actual} vs {expected}"
    );
}

/// Point the fixtures' repo-relative `evidence/...` imports at the source tree.
fn root_paths(recipe: &str) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..").replace('\\', "/");
    recipe.replace("evidence/", &format!("{root}/evidence/"))
}

fn expect_measure(recipe: &str, volume: f64, area: Option<f64>, solids: usize, tolerance: f64) {
    let built = build(recipe);
    validate(&built.shape).expect("result is a valid solid");
    assert_eq!(built.shape.solids().len(), solids, "solid count");
    let mass = measure(&built.shape).expect("result measures");
    close(mass.volume, volume, tolerance, "volume");
    if let Some(area) = area {
        close(mass.area, area, tolerance, "area");
    }
}

#[test]
fn plane_through_a_cone_apex_cuts_exact_generator_lines() {
    // The plane/cone seam of the filleted and chamfered base meets the cone's
    // apex. Its section is two exact generator lines, not a degenerate trace.
    expect_measure(
        include_str!("../../../evidence/round31/repros/r02_tangent_seam_fuse_far_box.json"),
        1205.5604596163269,
        Some(705.2078143373292),
        2,
        1e-9,
    );
    expect_measure(
        include_str!("../../../evidence/round31/repros/r02b_tangent_seam_cut_far_box.json"),
        1141.5604596163269,
        Some(609.2078143373292),
        1,
        1e-9,
    );
    expect_measure(
        include_str!("../../../evidence/round31/repros/r03_p13_polar_boss_fuse.json"),
        34643.484205809225,
        Some(17740.48451799966),
        1,
        1e-9,
    );
    expect_measure(
        &root_paths(include_str!(
            "../../../evidence/round31/repros/r04_i13_imported_block_hole.json"
        )),
        22861.00102353126,
        Some(5187.440209743978),
        1,
        1e-9,
    );
}

#[test]
fn revolve_accepts_arcs_whose_supporting_circle_reaches_the_axis() {
    expect_measure(
        include_str!("../../../evidence/round31/repros/r06_o06_knob_shell.json"),
        3822.1412220309035,
        Some(4019.0143667839957),
        1,
        1e-8,
    );
    expect_measure(
        include_str!("../../../evidence/round31/repros/r07_r09_circle_touching_axis.json"),
        1263.3093633394378,
        Some(631.6546816697189),
        1,
        1e-8,
    );
}

#[test]
fn shell_of_a_revolved_shoulder_rounds_its_reflex_corner() {
    expect_measure(
        include_str!("../../../evidence/round31/repros/r14_o10_revolve_shoulder_shell.json"),
        8299.3849849036,
        Some(8572.270768646866),
        1,
        1e-9,
    );
}

#[test]
fn import_integrates_the_singular_loft_face_with_adaptive_panels() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let step = format!("{root}/evidence/round31/step/bspline_loft_5ell.step").replace('\\', "/");
    let recipe =
        format!(r#"{{"ops":[{{"id":"body","op":"import","path":"{step}"}}],"result":"body"}}"#);
    let built = build(&recipe);
    validate(&built.shape).expect("the imported loft is a valid solid");
    assert_eq!(built.shape.solids().len(), 1);
    let mass = measure(&built.shape).expect("the loft measures");
    // The B-spline lateral faces have an isolated point where the chart folds
    // (dS/du = 0), so the area integrand varies on a tiny scale. The adaptive
    // panels integrate all moments to the same tight relative tolerance.
    close(mass.volume, 6395.715329790687, 1e-7, "volume");
    close(mass.area, 3483.205560790085, 1e-6, "area");
}
