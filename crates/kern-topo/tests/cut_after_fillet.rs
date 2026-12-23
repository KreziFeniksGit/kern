//! Phase-10 gate: a cut into a solid that already carries a fillet.
//!
//! A fillet is tangent to the two faces it joins, so a cutting plane can touch
//! the fillet's cylinder without crossing the trimmed face. A chain that walks
//! an arc backwards must leave the arc along the travel direction, or a tangent
//! junction bounces and the loop never closes. That mistake showed up as a
//! refusal, never as a wrong solid, but a refusal of a plain notch cut is still
//! a missing feature.
//!
//! A plane tangent to the cylinder outside the quarter the face keeps is not a
//! boundary of that face. A probe that steps too far along the face can cross
//! the notch and take the gap beyond it for material, which keeps a phantom
//! piece of an edge the cut has already removed.
//!
//! Every number here is a closed form computed by hand, so a failure means the
//! topology or the trim is wrong, not that a tolerance drifted.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, Shape, boolean, fillet_edge, make_box, measure};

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

/// A 75 x 55 x 25 box with the (0, 0) vertical edge rounded by r = 5.
fn box_with_one_rounded_corner() -> Shape {
    fillet_edge(
        &make_box(at(75.0, 55.0, 25.0), Vec3::ZERO).unwrap(),
        5.0,
        at(0.0, 0.0, 12.5),
    )
    .unwrap()
}

#[test]
fn a_notch_cut_beside_a_fillet_has_the_exact_volume() {
    let shape = box_with_one_rounded_corner();
    // The tool's plane y = 10 is tangent to the fillet's cylinder (centre
    // (5, 5), radius 5) at (5, 10), which is beyond the quarter of the cylinder
    // the face keeps. The clearance still cuts a plain 4 x 12 x 11 notch out of
    // the flat x = 0 wall, so none of the fillet is removed.
    let tool = make_box(at(5.0, 12.0, 11.0), at(-1.0, 10.0, 5.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &shape, &[tool]).unwrap();
    let mass = measure(&cut).unwrap();
    // Box 75 x 55 x 25, less the corner prism r^2 (1 - pi/4) x 25 high, less
    // the notch inside the wall 4 x 12 x 11.
    let volume = 103125.0 - 625.0 * (1.0 - PI / 4.0) - 528.0;
    assert_close(mass.volume, volume, "volume");
    // 14750 of box surface, less two 5 x 25 strips beside the fillet, less the
    // corner piece 25 (1 - pi/4) on each cap, plus the quarter cylinder band
    // (pi/2) r h, less the 12 x 11 window cut out of the x = 0 wall, plus the
    // five notch walls 132 + 44 + 44 + 48 + 48.
    let area = 14750.0 - 250.0 - 2.0 * 25.0 * (1.0 - PI / 4.0) + 62.5 * PI - 132.0 + 316.0;
    assert_close(mass.area, area, "area");
    assert_eq!(cut.faces().len(), 12);
    assert_eq!(cut.solids().len(), 1);
}

#[test]
fn a_corner_notch_cut_clear_of_a_fillet_has_the_exact_volume() {
    let shape = box_with_one_rounded_corner();
    // A 10 x 10 x 10 tool hung on the top face over the (75, 55) corner, which
    // is square: it removes the top 5 mm of that corner and touches neither the
    // fillet nor any side face.
    let tool = make_box(at(10.0, 10.0, 10.0), at(60.0, 40.0, 20.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &shape, &[tool]).unwrap();
    let mass = measure(&cut).unwrap();
    let volume = 103125.0 - 625.0 * (1.0 - PI / 4.0) - 500.0;
    assert_close(mass.volume, volume, "volume");
    // The top face loses the 10 x 10 mouth, the notch adds four 10 x 5 walls
    // and its 10 x 10 floor at z = 20, and the base is the box less the strips
    // and cap corners the fillet eats.
    let area = 14750.0 - 250.0 - 2.0 * 25.0 * (1.0 - PI / 4.0) + 62.5 * PI - 100.0 + 200.0 + 100.0;
    assert_close(mass.area, area, "area");
    assert_eq!(cut.faces().len(), 12);
    assert_eq!(cut.solids().len(), 1);
}
