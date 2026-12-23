//! STEP winding-loop fixtures: faces whose boundary runs a whole turn in a
//! periodic chart parameter, or wraps the torus tube angle `v` over a compact
//! `u` strip.
//!
//! The fixtures in `evidence/step_import/winding/` are written by FreeCAD 1.1
//! with `tools/step_import_winding_make.py`.  Six have closed-form analytic
//! volume and area; the two parallel-axis torus slabs (x >= 3 and x >= 15)
//! are checked against independent adaptive quadrature of the same integrals.
//! Each shape is an exact cylinder, cone-free torus or plane solid: no
//! triangulation or spline approximation is accepted.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_step::read;
use kern_topo::measure;

const CYL_OBLIQUE_TOP: &str =
    include_str!("../../../evidence/step_import/winding/cyl_oblique_top.step");
const CYL_SLANT_CUT: &str =
    include_str!("../../../evidence/step_import/winding/cyl_slant_cut.step");
const CYL_TWO_OBLIQUE_NOSEAM: &str =
    include_str!("../../../evidence/step_import/winding/cyl_two_oblique_noseam.step");
const PIPE_TWO_OBLIQUE_NOSEAM: &str =
    include_str!("../../../evidence/step_import/winding/pipe_two_oblique_noseam.step");
const PIPE_OBLIQUE_TOP: &str =
    include_str!("../../../evidence/step_import/winding/pipe_oblique_top.step");
const TORUS_HALF_Z: &str = include_str!("../../../evidence/step_import/winding/torus_half_z.step");
const TORUS_TOP_FLAT: &str =
    include_str!("../../../evidence/step_import/winding/torus_top_flat.step");
const TORUS_TILTED_HALF: &str =
    include_str!("../../../evidence/step_import/winding/torus_tilted_half.step");
const TORUS_X_GE_3: &str = include_str!("../../../evidence/step_import/winding/torus_x_ge_3.step");
const TORUS_X_GE_15: &str =
    include_str!("../../../evidence/step_import/winding/torus_x_ge_15.step");

fn check(name: &str, text: &str, volume: f64, area: f64, tolerance: f64) {
    let shape = read(text).unwrap_or_else(|error| panic!("{name}: read failed: {error}"));
    assert_eq!(shape.solids().len(), 1, "{name}: one solid");
    let mass = measure(&shape).unwrap_or_else(|error| panic!("{name}: measure failed: {error}"));
    let vrel = (mass.volume - volume).abs() / volume;
    let arel = (mass.area - area).abs() / area;
    assert!(
        vrel <= tolerance,
        "{name}: volume {} vs {volume} (relative {vrel:e} > {tolerance:e})",
        mass.volume
    );
    assert!(
        arel <= tolerance,
        "{name}: area {} vs {area} (relative {arel:e} > {tolerance:e})",
        mass.area
    );
}

#[test]
fn an_oblique_plane_cut_of_a_cylinder_and_pipe_is_exact() {
    // Cylinder R=10 H=20 cut by z = 14 / cos 20 + y tan 20; the entire top
    // ellipse stays inside the side wall.  Volume pi R^2 h0; area is the
    // bottom disk, the lateral band 2 pi R h0 and the elliptical top
    // pi R^2 / cos 20.
    check(
        "cyl_oblique_top",
        CYL_OBLIQUE_TOP,
        4680.498300973426,
        1584.5802327660522,
        1e-9,
    );
    // Same cylinder cut by z = 10 + y tan 35, which crosses the side wall too.
    check(
        "cyl_slant_cut",
        CYL_SLANT_CUT,
        3141.592653589793,
        1325.9954440511472,
        1e-9,
    );
    // Hollow pipe R=10, r=6 cut by the same oblique 20 degree plane: both
    // cylinder walls keep the average height h0 and the top is an elliptical
    // annulus.
    check(
        "pipe_oblique_top",
        PIPE_OBLIQUE_TOP,
        2995.518912622993,
        1912.7870227571714,
        1e-9,
    );
}

#[test]
fn two_raw_winding_loops_on_a_cylinder_without_a_seam_are_exact() {
    // Cylinder R=10 between z = 15 - x tan 20 and z = 5 + x tan 20, with the
    // FreeCAD side-face seam split out: the face has two winding loops and no
    // seam edge.  Every vertical line has height 10, so the average height is
    // 10 and the volume is pi R^2 * 10; the lateral area is 2 pi R * 10 and
    // each oblique cap is an ellipse of area pi R^2 / cos 20.
    let tilt = 20.0_f64.to_radians();
    let volume = std::f64::consts::PI * 100.0 * 10.0;
    let area =
        2.0 * std::f64::consts::PI * 10.0 * 10.0 + 2.0 * std::f64::consts::PI * 100.0 / tilt.cos();
    check(
        "cyl_two_oblique_noseam",
        CYL_TWO_OBLIQUE_NOSEAM,
        volume,
        area,
        1e-9,
    );

    // The same two cuts through a hollow pipe R=10, r=6: outer and inner
    // cylinder side faces both arrive as two raw winding loops without seams.
    // A vertical fiber of the annulus also has height 10, so the same rule
    // gives pi (R^2 - r^2) 10, lateral 2 pi (R + r) 10 and two oblique annuli.
    let outer = 10.0_f64;
    let inner = 6.0_f64;
    let annulus = std::f64::consts::PI * (outer * outer - inner * inner);
    let pipe_volume = annulus * 10.0;
    let pipe_area =
        2.0 * std::f64::consts::PI * (outer + inner) * 10.0 + 2.0 * annulus / tilt.cos();
    check(
        "pipe_two_oblique_noseam",
        PIPE_TWO_OBLIQUE_NOSEAM,
        pipe_volume,
        pipe_area,
        1e-9,
    );
}

#[test]
fn tori_cut_by_planes_through_the_tube_are_exact() {
    // Half of a torus R=20 r=6: volume (2 pi^2 R r^2) / 2, area half the
    // torus surface plus the cut annulus pi ((R+r)^2 - (R-r)^2) = 4 pi R r.
    let half_volume = 7106.115168784338;
    let half_area = 3876.6695299845464;
    check("torus_half_z", TORUS_HALF_Z, half_volume, half_area, 1e-9);
    check(
        "torus_top_flat",
        TORUS_TOP_FLAT,
        half_volume,
        half_area,
        1e-9,
    );
    // The rotated box around the torus contains the whole torus: the complete
    // periodic torus face.
    check(
        "torus_tilted_half",
        TORUS_TILTED_HALF,
        14212.230337568675,
        4737.410112522892,
        1e-9,
    );
}

#[test]
fn parallel_axis_torus_slabs_with_full_v_strips_match_quadrature() {
    // Torus R=20 r=6 cut by x >= 3: two torus strips that each wrap the tube
    // angle v a whole turn (the boundary loop includes the full tube circle
    // and the full planar intersection oval).  Reference by adaptive
    // quadrature of the analytic volume and area integrals:
    //   V = int_0^r int_0^{2pi} 2 s (R + s cos v) u_max(s, v) dv ds,
    //   A = torus surface + cross-section area in the plane x = c.
    check(
        "torus_x_ge_3",
        TORUS_X_GE_3,
        6424.767521339128,
        2370.5002310609216,
        1e-8,
    );
    // Same torus cut by x >= 15: one cap oval, with part of the tube's inner
    // side absent where R + r cos v < 15.
    check(
        "torus_x_ge_15",
        TORUS_X_GE_15,
        3141.2169656235274,
        1401.1755401113214,
        1e-8,
    );
}
