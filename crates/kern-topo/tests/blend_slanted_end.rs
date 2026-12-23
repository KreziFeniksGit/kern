//! A blend that runs out on a face that is not square to the edge.
//!
//! A 10-cube with its vertical corner cut off by the plane `x + y = 2` has a
//! top edge along `y = 0` that runs from `x = 2` to `x = 10`. At `x = 2` it
//! ends on that slanted wall, at 45 degrees to the edge; at `x = 10` on the
//! square end face. OCCT does not stop such a blend at the corner: it runs the
//! rounding on past it, and the blend ends where the rounding cylinder meets
//! the slanted wall, which is an exact ellipse (documented in PROGRESS.md).
//! The blend is checked against a closed form here, and against OCCT in the
//! evidence run that found the case.
//!
//! Closed form, for the fillet of radius `r = 1`: the corner section at a
//! point of the top face `y` from the edge is `h(y) = 1 - sqrt(2y - y^2)`
//! deep, over `[0, 1]`, with area `1 - pi/4`. At `x < 2` the material starts at
//! `y = 2 - x`, so the removed volume is `8 (1 - pi/4) + int y h(y) dy` over
//! that section, and `int y h(y) dy = 5/6 - pi/4`. Total `1.7647499...`.
//! The chamfer of distance `d = 1` takes the triangle under `h(y) = 1 - y`,
//! area `1/2`, with `int y (1-y) dy = 1/6`: `4 + 1/6`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::FRAC_PI_4;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, EdgeCurve, Shape, boolean, chamfer_edge, fillet_edge, make_box, make_prism, measure,
    validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The 10-cube with the corner `x = y = 0` cut off by `x + y = 2`.
fn corner_cut() -> Shape {
    let block = make_box(at(10.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let wedge = make_prism(
        &[at(0.0, 0.0, -1.0), at(2.0, 0.0, -1.0), at(0.0, 2.0, -1.0)],
        at(0.0, 0.0, 12.0),
    )
    .unwrap();
    boolean(BooleanOp::Cut, &block, &[wedge]).unwrap()
}

#[test]
fn the_edge_really_ends_on_a_slanted_wall() {
    let shape = corner_cut();
    // The top edge along y = 0 runs from the slanted wall to the square end
    // face: 8 long, and the wall is 45 degrees to it.
    assert_eq!(shape.faces().len(), 7);
}

#[test]
fn a_fillet_runs_out_on_a_slanted_wall() {
    let shape = corner_cut();
    let built = fillet_edge(&shape, 1.0, at(5.0, 0.0, 10.0)).unwrap();
    validate(&built).unwrap();
    let before = measure(&shape).unwrap();
    let after = measure(&built).unwrap();
    let removed = 8.0 * (1.0 - FRAC_PI_4) + 5.0 / 6.0 - FRAC_PI_4;
    let expected = before.volume - removed;
    assert!(
        (after.volume - expected).abs() <= 1e-9 * expected,
        "volume {} against {expected}",
        after.volume
    );
    // One face is added and the slanted end is an exact ellipse, not a chord.
    assert_eq!(built.faces().len(), 8);
    let ellipses = built
        .edges()
        .iter()
        .filter(|edge| matches!(edge.curve, EdgeCurve::Ellipse(_)))
        .count();
    assert_eq!(ellipses, 1);
}

#[test]
fn a_chamfer_runs_out_on_a_slanted_wall() {
    let shape = corner_cut();
    let built = chamfer_edge(&shape, 1.0, at(5.0, 0.0, 10.0)).unwrap();
    validate(&built).unwrap();
    let before = measure(&shape).unwrap();
    let after = measure(&built).unwrap();
    let expected = before.volume - (4.0 + 1.0 / 6.0);
    assert!(
        (after.volume - expected).abs() <= 1e-9 * expected,
        "volume {} against {expected}",
        after.volume
    );
    // A chamfer's end is the straight line where its flat meets the wall, so
    // no curve is added.
    let curves = built
        .edges()
        .iter()
        .filter(|edge| !matches!(edge.curve, EdgeCurve::Line(_)))
        .count();
    assert_eq!(curves, 0);
}

#[test]
fn a_square_end_is_unchanged() {
    // The same edge on the plain cube still gets the plain blend: one extra
    // face, no ellipse, and the form `L r^2 (1 - pi/4)` for the removed
    // volume.
    let block = make_box(at(10.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let built = fillet_edge(&block, 1.0, at(5.0, 0.0, 10.0)).unwrap();
    validate(&built).unwrap();
    let after = measure(&built).unwrap();
    let expected = 1000.0 - 10.0 * (1.0 - FRAC_PI_4);
    assert!(
        (after.volume - expected).abs() <= 1e-9 * expected,
        "volume {} against {expected}",
        after.volume
    );
    let ellipses = built
        .edges()
        .iter()
        .filter(|edge| matches!(edge.curve, EdgeCurve::Ellipse(_)))
        .count();
    assert_eq!(ellipses, 0);
}

/// An L-bar: the concave edge between the two arms runs along `y` at
/// `x = 4`, `z = 4`, from `y = 0` to `y = 10`. The slanted plane `x + y = 8`
/// cuts the bar back, so that edge ends on it at `y = 4`, at 45 degrees to the
/// edge, while its other end is the square face `y = 0`.
fn l_bar_slant() -> Shape {
    let bar = make_prism(
        &[
            at(0.0, 0.0, 0.0),
            at(10.0, 0.0, 0.0),
            at(10.0, 0.0, 4.0),
            at(4.0, 0.0, 4.0),
            at(4.0, 0.0, 10.0),
            at(0.0, 0.0, 10.0),
        ],
        at(0.0, 10.0, 0.0),
    )
    .unwrap();
    let wedge = make_prism(
        &[
            at(8.0, 0.0, -1.0),
            at(20.0, 0.0, -1.0),
            at(20.0, 48.0, -1.0),
            at(-40.0, 48.0, -1.0),
        ],
        at(0.0, 0.0, 12.0),
    )
    .unwrap();
    boolean(BooleanOp::Cut, &bar, &[wedge]).unwrap()
}

#[test]
fn a_concave_fillet_runs_out_on_a_slanted_wall() {
    // A concave blend adds material in the corner. With a square end it adds
    // `r^2 (1 - pi/4)` per unit of length. Where the end is slanted, the two
    // tangent points slide onto the end face by different amounts and the
    // section is clipped; the last `r` of the edge adds
    // `int_0^r (r - u) h(u) du` with `h(u) = r - sqrt(2 r u - u^2)`, which is
    // `r^3 / 6` for every radius. Here `r = 1` and the full section runs from
    // `y = 0` to `y = C - 4 - r = 3`, so the added volume is
    // `3 (1 - pi/4) + 1/6`.
    let shape = l_bar_slant();
    let built = fillet_edge(&shape, 1.0, at(4.0, 2.0, 4.0)).unwrap();
    validate(&built).unwrap();
    let before = measure(&shape).unwrap();
    let after = measure(&built).unwrap();
    let added = 3.0 * (1.0 - FRAC_PI_4) + 1.0 / 6.0;
    let expected = before.volume + added;
    assert!(
        (after.volume - expected).abs() <= 1e-9 * expected,
        "volume {} against {expected}",
        after.volume
    );
    let ellipses = built
        .edges()
        .iter()
        .filter(|edge| matches!(edge.curve, EdgeCurve::Ellipse(_)))
        .count();
    assert_eq!(ellipses, 1);
}

/// A gusset: an L-bar with a triangular rib standing on its floor and against
/// its wall, so the rib's own end faces sit inside the bar's length and each
/// of the four concave edges left around the rib runs out on the rib's slant
/// (`x + z = 24`) at one end and on a square face at the other. This is the
/// shape behind `bench/recipes/h07_gusset_fillet.json`, and the case OCCT was
/// measured on: its fillet on the edge at `y = 11`, `z = 4` adds
/// `15 (1 - pi/4) + 1/6`.
fn gusset() -> Shape {
    let bar = make_prism(
        &[
            at(0.0, 0.0, 0.0),
            at(40.0, 0.0, 0.0),
            at(40.0, 0.0, 4.0),
            at(4.0, 0.0, 4.0),
            at(4.0, 0.0, 30.0),
            at(0.0, 0.0, 30.0),
        ],
        at(0.0, 25.0, 0.0),
    )
    .unwrap();
    let rib = make_prism(
        &[at(4.0, 11.0, 4.0), at(20.0, 11.0, 4.0), at(4.0, 11.0, 20.0)],
        at(0.0, 3.0, 0.0),
    )
    .unwrap();
    boolean(BooleanOp::Fuse, &bar, &[rib]).unwrap()
}

#[test]
fn a_gusset_fillet_runs_out_on_the_rib_slant() {
    let shape = gusset();
    // The blend is full-sized from the square face at `x = 4` to `x = 19`,
    // where the tangency line meets the slant, and the last unit of the edge
    // is the elliptic run-out: `15 (1 - pi/4) + 1/6`.
    let built = fillet_edge(&shape, 1.0, at(12.0, 11.0, 4.0)).unwrap();
    validate(&built).unwrap();
    let before = measure(&shape).unwrap();
    let after = measure(&built).unwrap();
    let added = 15.0 * (1.0 - FRAC_PI_4) + 1.0 / 6.0;
    let expected = before.volume + added;
    assert!(
        (after.volume - expected).abs() <= 1e-9 * expected,
        "volume {} against {expected}",
        after.volume
    );
    let ellipses = built
        .edges()
        .iter()
        .filter(|edge| matches!(edge.curve, EdgeCurve::Ellipse(_)))
        .count();
    assert_eq!(ellipses, 1);
    // Each of the four edges around the rib can be blended on its own; the
    // stored direction of the edge differs between them, which used to decide
    // whether the elliptic end came out the short way round.
    for near in [
        at(12.0, 11.0, 4.0),
        at(12.0, 14.0, 4.0),
        at(4.0, 11.0, 12.0),
        at(4.0, 14.0, 12.0),
    ] {
        let one = fillet_edge(&shape, 1.0, near).unwrap();
        validate(&one).unwrap();
        assert_eq!(one.faces().len(), shape.faces().len() + 1);
    }
}
