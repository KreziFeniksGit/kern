//! Regression tests for FreeCAD-written solids that exposed kernel bugs:
//! a double cone wound to its axis, and a periodic trimmed B-spline face (the
//! helical pipe shell of a groove shaft) whose seam must stay in the boundary
//! integral. Also checks that the geometric uncertainty declared by the file
//! is what loosens the edge-on-surface tolerance, not a blanket change.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_step::{ReadError, read, read_shape};
use kern_topo::{ShapeError, validate_mass_with_uncertainty};

const DOUBLE_CONE: &str =
    include_str!("../../../evidence/step_import/corpus/revolve_double_cone.step");
const GROOVE: &str =
    include_str!("../../../evidence/step_import/corpus/thread_helical_groove_shaft.step");

fn assert_rel(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let error = (actual - expected).abs() / expected.abs().max(1e-12);
    assert!(
        error <= tolerance,
        "{what}: {actual} vs {expected} (relative {error:e} > {tolerance:e})"
    );
}

#[test]
fn a_step_double_cone_matches_its_closed_form() {
    let shape = read(DOUBLE_CONE).unwrap();
    assert_eq!(shape.solids().len(), 1);
    assert_eq!(shape.faces().len(), 2);
    let mass = kern_topo::measure(&shape).unwrap();
    assert_rel(mass.volume, 270.0 * PI, 1e-12, "volume");
    let area = 2.0 * PI * 9.0 * 106.0_f64.sqrt();
    assert_rel(mass.area, area, 1e-12, "area");
}

#[test]
fn a_periodic_trimmed_bspline_face_keeps_its_seam() {
    let (shape, uncertainty) = read_shape(GROOVE).unwrap();
    assert!(
        (uncertainty - 2e-5).abs() <= 1e-12,
        "uncertainty {uncertainty}"
    );
    assert_eq!(shape.solids().len(), 1);
    let mass = validate_mass_with_uncertainty(&shape, uncertainty).unwrap();
    // FreeCAD 1.1.4 reference for this file (audit reference value); FreeCAD's
    // own BRepGProp varies by about 1e-6 relative between runs here, so this
    // regression bound is 1e-5 while kern stays below 1e-6.
    assert_rel(mass.volume, 3_778.337_784_764_56, 1e-5, "volume");
    assert_rel(mass.area, 2_347.183_293_464_52, 1e-6, "area");
}

#[test]
fn the_file_declared_uncertainty_controls_the_edge_gap_tolerance() {
    // The groove's helical pipe shell leaves a B-spline edge about 7.3e-5 mm
    // off its face. With the file's declared 2e-5 mm uncertainty it is valid;
    // claiming 1e-6 mm in the same file makes the same shape fail validation.
    assert!(read(GROOVE).is_ok());
    let tightened = GROOVE.replace("LENGTH_MEASURE(2.E-05)", "LENGTH_MEASURE(1.E-06)");
    assert_ne!(tightened, GROOVE, "the test must change the uncertainty");
    let (shape, uncertainty) = read_shape(&tightened).unwrap();
    assert_eq!(shape.solids().len(), 1);
    assert!(
        (uncertainty - 1e-6).abs() <= 1e-12,
        "uncertainty {uncertainty}"
    );
    let error = read(&tightened).unwrap_err();
    assert!(
        matches!(error, ReadError::Shape(ShapeError::EdgeOffSurface { .. })),
        "expected an edge-off-surface refusal, got {error:?}"
    );
}
