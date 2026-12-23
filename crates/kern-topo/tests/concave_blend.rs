//! A blend on a concave edge adds material instead of removing it: the corner
//! is empty, so the ball rolls in the empty corner and the face it leaves is
//! the outside of the tube. The volume below is a closed form from Pappus'
//! theorem: the added section is a square minus a quarter disc, revolved about
//! the axis (a circular edge).
//!
//! The straight case is the same shape without the revolution: a fillet adds a
//! quarter-cylinder prism, and a chamfer adds a right-triangular prism plus a
//! triangle on each end face. Both are built now; the straight chamfer was the
//! one gap left when this file was written.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, chamfer_edge, fillet_edge, make_box, make_cylinder, validate};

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

/// The section of an added fillet: the square of side `r` in the empty corner
/// minus the quarter disc the ball takes out of it. `wall` is the radius of the
/// peg or the distance from the window's wall to the corner.
fn added_section(r: f64, wall: f64) -> f64 {
    let square = r * r;
    let disc = PI * r * r / 4.0;
    let centroid = wall + r - 4.0 * r / (3.0 * PI);
    square * (wall + r / 2.0) - disc * centroid
}

#[test]
fn fillet_a_peg_base_adds_a_quarter_torus() {
    let (side, thickness, peg, height, r) = (40.0, 6.0, 5.0, 20.0, 2.0);
    let plate = make_box(at(side, side, thickness), Vec3::ZERO).unwrap();
    let post = make_cylinder(peg, height, at(20.0, 20.0, thickness), Vec3::Z).unwrap();
    let joint = boolean(BooleanOp::Fuse, &plate, &[post]).unwrap();
    // The rim where the peg meets the plate's top face. The point sits between
    // the chord samples of the circle, at forty-five degrees.
    let diagonal = 5.0 * std::f64::consts::FRAC_1_SQRT_2;
    let filleted = fillet_edge(&joint, r, at(20.0 + diagonal, 20.0 + diagonal, thickness)).unwrap();
    let checked = validate(&filleted).unwrap();

    let added = 2.0 * PI * added_section(r, peg);
    let solid = side * side * thickness + PI * peg * peg * height;
    assert_close(checked.volume, solid + added, "volume");
    // The plate's top face ends on the blend's outer tangent circle, the peg's
    // wall starts at its upper one, and the blend band between them is
    // `2 pi r (major dv + r d sin v)` integrated over the quarter.
    let plates = 2.0 * side * side - PI * (peg + r).powi(2);
    let plate_walls = 4.0 * side * thickness;
    let peg_wall = 2.0 * PI * peg * (height - r);
    let peg_top = PI * peg * peg;
    let band = 2.0 * PI * r * ((peg + r) * PI / 2.0 - r);
    assert_close(
        checked.area,
        plates + plate_walls + peg_wall + peg_top + band,
        "area",
    );
    assert_eq!(filleted.faces().len(), 9);
    assert_eq!(filleted.solids().len(), 1);
}

#[test]
fn chamfer_a_window_corner_adds_a_triangular_prism() {
    // A 20 x 14 x 4 plate with a 16 x 10 window. The four vertical corners of
    // the window are concave edges; one of them is chamfered at distance 1.
    // The flat adds a right triangular prism of legs 1 along the 4 mm edge:
    // `V = 480 + 4 / 2`. The two window walls lose a `1 x 4` strip each, the
    // flat gains `sqrt 2 * 4`, and the top and bottom faces gain a triangle of
    // `1/2` each; the area before is `2(280 - 160) + 2(20 + 14)4 + 2(16 + 10)4
    // = 720`.
    let plate = make_box(at(20.0, 14.0, 4.0), Vec3::ZERO).unwrap();
    let window = make_box(at(16.0, 10.0, 6.0), at(2.0, 2.0, -1.0)).unwrap();
    let frame = boolean(BooleanOp::Cut, &plate, &[window]).unwrap();
    let chamfered = chamfer_edge(&frame, 1.0, at(2.0, 2.0, 2.0)).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(checked.volume, 482.0, "volume");
    assert_close(
        checked.area,
        720.0 - 8.0 + 4.0 * 2.0_f64.sqrt() + 1.0,
        "area",
    );
}

#[test]
fn chamfer_an_inside_corner_of_an_l_block() {
    // The same shape written the other way round: a 20 x 20 x 10 block with a
    // 10 x 10 notch at the corner, so the vertical edge at (10, 10) is concave.
    // At distance 2 the flat adds `10 * 2^2 / 2 = 20` of volume. The area
    // before is 1400: top and bottom `2 * 300`, outer walls `2 * 200`, and the
    // two window walls `2 * 100`. It loses `2 * 2 * 10`, gains the flat
    // `2 sqrt 2 * 10`, and gains `2 * 2^2 / 2` on the two end faces.
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let notch = make_box(at(10.0, 10.0, 12.0), at(10.0, 10.0, -1.0)).unwrap();
    let stepped = boolean(BooleanOp::Cut, &block, &[notch]).unwrap();
    let chamfered = chamfer_edge(&stepped, 2.0, at(10.0, 10.0, 5.0)).unwrap();
    let checked = validate(&chamfered).unwrap();
    assert_close(checked.volume, 3020.0, "volume");
    assert_close(
        checked.area,
        1400.0 - 40.0 + 20.0 * 2.0_f64.sqrt() + 4.0,
        "area",
    );
}
