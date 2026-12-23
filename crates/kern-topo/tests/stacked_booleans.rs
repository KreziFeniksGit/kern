//! A chain of booleans that stacks primitives must keep every cylinder face.
//!
//! This is the shape the differential tester calls `stacked_chain`: a plate
//! with two bosses, a bore and a slot cut through it, and a boss fused onto the
//! plate afterwards. The final fuse once failed with "the kept region of the
//! cylinder face is the complement of its boundary loop": the strip chaining
//! compared raw step vectors when it rejected a walk doubling straight back,
//! so a long piece beside a short one could read as a reversal at a right
//! angle and the wire lost a real piece. `unit_chart` compares unit
//! directions, and the volume below is the closed form.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, boolean, make_box, make_cylinder, make_prism, measure, validate,
};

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

#[test]
fn a_stacked_chain_of_booleans_keeps_the_cylinder_faces() {
    // Plate 105 x 65 x 6.5, top at z = 6.5.
    let plate = make_box(at(105.0, 65.0, 6.5), at(-52.5, -32.5, 0.0)).unwrap();
    let boss = make_cylinder(5.0, 9.0, at(26.25, 13.0, 6.5), Vec3::Z).unwrap();
    let peg = make_cylinder(4.0, 9.5, at(26.25, -13.0, 6.5), Vec3::Z).unwrap();
    let body: Shape = boolean(BooleanOp::Fuse, &plate, &[boss, peg]).unwrap();

    // A bore through the boss and the plate, and a capsule slot through the
    // plate at the far end: a 9-wide rectangle with a radius-4.5 half-round at
    // each end.
    let bore = make_cylinder(2.0, 17.5, at(26.25, 13.0, -1.0), Vec3::Z).unwrap();
    let slot = make_prism(
        &[
            at(-30.75, -10.0, -1.0),
            at(-21.75, -10.0, -1.0),
            at(-21.75, 10.0, -1.0),
            at(-30.75, 10.0, -1.0),
        ],
        at(0.0, 0.0, 8.5),
    )
    .unwrap();
    let round_low = make_cylinder(4.5, 8.5, at(-26.25, -10.0, -1.0), Vec3::Z).unwrap();
    let round_high = make_cylinder(4.5, 8.5, at(-26.25, 10.0, -1.0), Vec3::Z).unwrap();
    let part: Shape = boolean(BooleanOp::Cut, &body, &[bore, slot, round_low, round_high]).unwrap();

    // The final fuse that used to be refused: a boss standing on the plate.
    let top = make_cylinder(4.5, 9.0, at(0.0, -16.25, 6.5), Vec3::Z).unwrap();
    let done: Shape = boolean(BooleanOp::Fuse, &part, &[top]).unwrap();

    validate(&done).unwrap();
    assert_eq!(done.solids().len(), 1);

    // Plate 105 x 65 x 6.5, plus the two bosses pi*5^2*9 and pi*4^2*9.5.
    // Cut out the bore pi*2^2*15.5, the capsule (9 x 20 + pi*4.5^2) through
    // the 6.5 plate, and add the top boss pi*4.5^2*9. Collected, the pi terms
    // are 225 + 152 - 62 - 131.625 + 182.25 = 365.625.
    let volume = 43192.5 + 365.625 * PI;
    let mass = measure(&done).unwrap();
    assert_close(mass.volume, volume, "volume");
    // OCCT's area for the same recipe, from the differential tester's finding.
    assert_close(mass.area, 16762.168056495146, "area");
}
