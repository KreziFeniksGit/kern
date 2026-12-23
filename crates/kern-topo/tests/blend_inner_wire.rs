//! Blending an edge that bounds a hole in a face.
//!
//! Found by the blend stress runner (`t_plate_hole_fillet`): the top face of a
//! plate with a window keeps the window rim as an *inner* wire, and four rim
//! fillets were refused with "the faces around it would have to be trimmed".
//! The blend code only rewrote outer wires, so the blend edge stayed in the
//! top face's hole and the new face had nothing to meet. The same hole also
//! meant the side face's region could not be patched by copying its old loops:
//! the loop that changes is the hole itself, so every loop is re-sampled from
//! the rewritten wires now.
//!
//! Closed form. The plate is 20 x 14 x 4 less a 16 x 10 window: `480`. One rim
//! edge runs the full `16` between the window corners, and its end caps are
//! square sections inside the solid, so it removes `16 r^2 (1 - pi/4)`. Four
//! rim edges are a loop of perimeter `52`; each corner joins two rounding
//! cylinders the way four top edges of a cube do, but seen from the material
//! side the corner correction changes sign, so the volume is
//! `480 - 52 r^2 (1 - pi/4) - 4 r^3 (5/3 - pi/2)` at `r = 1`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, boolean, fillet_edge, fillet_edges, make_box, measure, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A 20 x 14 x 4 plate with a 16 x 10 window through it.
fn plate() -> Shape {
    let outer = make_box(at(20.0, 14.0, 4.0), Vec3::ZERO).unwrap();
    let window = make_box(at(16.0, 10.0, 6.0), at(2.0, 2.0, -1.0)).unwrap();
    boolean(BooleanOp::Cut, &outer, &[window]).unwrap()
}

const RIM: [Vec3; 4] = [
    Vec3::new(10.0, 2.0, 4.0),
    Vec3::new(18.0, 7.0, 4.0),
    Vec3::new(10.0, 12.0, 4.0),
    Vec3::new(2.0, 7.0, 4.0),
];

fn assert_close(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1.0),
        "{what}: {actual} but expected {expected}"
    );
}

#[test]
fn one_rim_fillet_trims_the_face_with_the_hole() {
    let plate = plate();
    assert_close(measure(&plate).unwrap().volume, 480.0, "plate volume");
    let shape = fillet_edge(&plate, 1.0, at(10.0, 2.0, 4.0)).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    let removed = 16.0 * (1.0 - PI / 4.0);
    assert_close(mass.volume, 480.0 - removed, "volume");
    // The top face is still one region with one hole: the rounded rim.
    assert_eq!(shape.solid_count(), 1);
}

#[test]
fn four_rim_fillets_in_one_call_close_the_loop() {
    let shape = fillet_edges(&plate(), 1.0, &RIM).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    let removed = 52.0 * (1.0 - PI / 4.0);
    let corner = 4.0 * (5.0 / 3.0 - PI / 2.0);
    assert_close(mass.volume, 480.0 - removed - corner, "volume");
    // OCCT gives the same shape (checked through `evidence/difftest` with the
    // `t_plate_loop_fillet` recipe); the area is pinned against its answer.
    assert_close(mass.area, 698.2477796076943, "area");
}
