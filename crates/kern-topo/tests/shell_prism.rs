//! Phase-10 gate: a shell of a prism that is not a plain box.
//!
//! A shell of a box is built from six offset planes. A prism whose end profile
//! is lines and circles cannot be shelled that way: the side walls stand on an
//! offset profile and the end faces lose a copy of it. The straight walls,
//! the rounded corners and the rim they leave must still be exact.
//!
//! Every number here is a closed form computed by hand, so a failure means the
//! topology or the trim is wrong, not that a tolerance drifted.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{Shape, ShapeError, fillet_edge, fillet_edges, make_box, measure, shell_face};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

/// A 75 x 55 x 25 box with all four vertical edges rounded by r = 5. Its
/// profile is a rounded rectangle: four lines and four quarter circles.
fn rounded_case() -> Shape {
    let mut shape = make_box(at(75.0, 55.0, 25.0), Vec3::ZERO).unwrap();
    for corner in [
        at(0.0, 0.0, 12.5),
        at(75.0, 0.0, 12.5),
        at(75.0, 55.0, 12.5),
        at(0.0, 55.0, 12.5),
    ] {
        shape = fillet_edge(&shape, 5.0, corner).unwrap();
    }
    shape
}

#[test]
fn a_case_open_at_the_top_is_shelled_from_its_profile() {
    let case = shell_face(&rounded_case(), 2.0, at(37.5, 27.5, 25.0)).unwrap();
    let mass = measure(&case).unwrap();
    // Outer 75 x 55 x 25 less four corner prisms r^2 (1 - pi/4) x 25 high.
    let outer = 103125.0 - 4.0 * 25.0 * (1.0 - PI / 4.0) * 25.0;
    // Cavity: the profile offset 2 inward is 71 x 51 with corner radius 3, so
    // its area is 71 x 51 less four corner prisms 3^2 (1 - pi/4), 23 high.
    let cavity = (71.0 * 51.0 - 4.0 * 9.0 * (1.0 - PI / 4.0)) * 23.0;
    assert_close(mass.volume, outer - cavity, "volume");
    // The rim is the top face minus the cavity mouth, the cavity walls stand on
    // the offset profile (2 (71 + 51) - 8 r + 2 pi r long, 23 high), and the
    // cavity floor closes it. The bottom loses the corner piece 25 (1 - pi/4)
    // where the fillet rounds the profile, and the side walls lose a 5 x 25
    // strip beside each rounded corner and gain the quarter cylinder band.
    let inner = 71.0 * 51.0 - 4.0 * 9.0 * (1.0 - PI / 4.0);
    let outer_bottom = 75.0 * 55.0 - 4.0 * 25.0 * (1.0 - PI / 4.0);
    let rim = outer_bottom - inner;
    let walls = (2.0 * (71.0 + 51.0) - 8.0 * 3.0 + 6.0 * PI) * 23.0;
    let outer_sides = 2.0 * 75.0 * 25.0 + 2.0 * 55.0 * 25.0 - 4.0 * 2.0 * 5.0 * 25.0
        + 4.0 * (PI / 2.0) * 5.0 * 25.0;
    assert_close(
        mass.area,
        outer_bottom + outer_sides + rim + walls + inner,
        "area",
    );
    // The rim keeps one face per profile edge, so the eight profile edges give
    // eight rim bands; the eight side walls (four flat, four rounded) come in
    // an outer and an inner copy, and the two caps are the outer bottom and the
    // cavity floor.
    assert_eq!(case.faces().len(), 8 + 8 + 8 + 2);
    assert_eq!(case.solids().len(), 1);
}

#[test]
fn a_rounded_rim_is_refused_by_name() {
    // The four top edges rounded by r = 3 leave a top face and four horizontal
    // blend cylinders. Shelling from that face would have to offset the blend,
    // which is not built; OCCT 7.8.1 does build it, so the limitation is real
    // and the refusal has to say what it is.
    let shape = make_box(at(40.0, 30.0, 20.0), Vec3::ZERO).unwrap();
    let shape = fillet_edges(
        &shape,
        3.0,
        &[
            at(20.0, 0.0, 20.0),
            at(40.0, 15.0, 20.0),
            at(20.0, 30.0, 20.0),
            at(0.0, 15.0, 20.0),
        ],
    )
    .unwrap();
    let error = shell_face(&shape, 1.0, at(20.0, 15.0, 20.0)).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { ref detail }
            if detail.contains("rounded rim") && detail.contains("offsetting the blend")),
        "unexpected error: {error:?}"
    );
}
