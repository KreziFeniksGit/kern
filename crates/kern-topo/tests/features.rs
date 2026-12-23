//! Phase-7 gate: fillets, chamfers and shells are exact closed solids.
//!
//! Every number here is a closed form computed by hand from the box and the
//! rounding cylinder, so a test failure means the topology or the trim is
//! wrong, not that a tolerance drifted.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{ShapeError, chamfer_edge, fillet_edge, make_box, shell_face, validate};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-6,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn fillet_one_straight_edge_of_a_box() {
    let shape = make_box(at(40.0, 30.0, 3.0), at(0.0, 0.0, 0.0)).unwrap();
    let filleted = fillet_edge(&shape, 1.5, at(40.0, 0.0, 1.5)).unwrap();
    let checked = validate(&filleted).unwrap();
    // 3600 - (r^2 - pi r^2 / 4) * 3
    let removed = 1.5_f64.powi(2) * (1.0 - std::f64::consts::PI / 4.0) * 3.0;
    assert_close(checked.volume, 3600.0 - removed, "volume");
    // 2820 - 2 r L + (pi / 2) r L - 2 (r^2 - pi r^2 / 4)
    let area = 2820.0 - 2.0 * 1.5 * 3.0 + std::f64::consts::FRAC_PI_2 * 1.5 * 3.0
        - 2.0 * 1.5_f64.powi(2) * (1.0 - std::f64::consts::PI / 4.0);
    assert_close(checked.area, area, "area");
    assert_eq!(filleted.solids().len(), 1);
    assert_eq!(filleted.faces().len(), 7);
}

#[test]
fn chamfer_one_straight_edge_of_a_box() {
    let shape = make_box(at(40.0, 30.0, 3.0), at(0.0, 0.0, 0.0)).unwrap();
    let chamfered = chamfer_edge(&shape, 1.5, at(40.0, 0.0, 1.5)).unwrap();
    let checked = validate(&chamfered).unwrap();
    // 3600 - r^2 / 2 * L
    assert_close(
        checked.volume,
        3600.0 - 0.5 * 1.5_f64.powi(2) * 3.0,
        "volume",
    );
    // 2820 - 2 r L + sqrt(2) r L - 2 r^2 / 2
    let area = 2820.0 - 2.0 * 1.5 * 3.0 + 2.0_f64.sqrt() * 1.5 * 3.0 - 1.5_f64.powi(2);
    assert_close(checked.area, area, "area");
    assert_eq!(chamfered.solids().len(), 1);
    assert_eq!(chamfered.faces().len(), 7);
}

#[test]
fn shell_leaves_a_cup_with_one_closed_shell() {
    let shape = make_box(at(20.0, 20.0, 10.0), at(0.0, 0.0, 0.0)).unwrap();
    let cup = shell_face(&shape, 1.0, at(10.0, 10.0, 10.0)).unwrap();
    let checked = validate(&cup).unwrap();
    assert_close(checked.volume, 1084.0, "volume");
    assert_close(checked.area, 2248.0, "area");
    assert_eq!(cup.solids().len(), 1);
    assert_eq!(cup.faces().len(), 11);
    assert!(cup.solids()[0].voids.is_empty());
}

#[test]
fn a_fillet_that_reaches_the_far_edge_is_refused() {
    let shape = make_box(at(40.0, 30.0, 3.0), at(0.0, 0.0, 0.0)).unwrap();
    let error = fillet_edge(&shape, 30.0, at(40.0, 0.0, 1.5)).unwrap_err();
    assert!(matches!(
        error,
        ShapeError::InvalidParameter { name: "radius", .. }
    ));
}

#[test]
fn a_fillet_larger_than_the_face_is_refused() {
    let shape = make_box(at(40.0, 30.0, 3.0), at(0.0, 0.0, 0.0)).unwrap();
    let error = fillet_edge(&shape, 100.0, at(40.0, 0.0, 1.5)).unwrap_err();
    assert!(matches!(
        error,
        ShapeError::InvalidParameter { name: "radius", .. }
    ));
}
