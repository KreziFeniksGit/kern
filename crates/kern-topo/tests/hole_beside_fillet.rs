//! A hole cut close to a fillet band leaves a closed solid.
//!
//! The differential tester calls this `b1_0028`: a cylinder `r5 h6` with one
//! bottom rim filleted at `r2.25`, cut by a vertical hole `r0.6` at
//! `(1.5, 1.5)`. The hole's farthest point from the axis is `2.721`, just
//! `0.029` short of the band's inner circle at `2.75`. The cut used to leave
//! `edge 5 used 1 times`: the intersection of the hole wall with the tube's
//! unused inner half (inside the material, where the torus is not a face of
//! the solid) was traced because the torus face's full-turn window had been
//! dropped, and that piece became an edge only the hole wall walked.
//!
//! The volume and area are OpenCASCADE 7.8.1's, measured on the same recipe the
//! differential tester hands both kernels.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, fillet_edges, make_cylinder, measure, validate};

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
fn a_hole_beside_a_fillet_band_keeps_the_cut_closed() {
    let base = make_cylinder(5.0, 6.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let filleted = fillet_edges(&base, 2.25, &[at(-5.0, 0.0, 0.0)]).unwrap();

    let hole = make_cylinder(0.6, 20.0, at(1.5, 1.5, -5.0), at(0.0, 0.0, 1.0)).unwrap();
    let part = boolean(BooleanOp::Cut, &filleted, &[hole]).unwrap();

    validate(&part).unwrap();
    assert_eq!(part.solids().len(), 1);
    assert_eq!(part.faces().len(), 5);

    // OpenCASCADE 7.8.1 on the same recipe.
    let mass = measure(&part).unwrap();
    assert_close(mass.volume, 433.752_802_237_433_5, "volume");
    assert_close(mass.area, 333.342_158_536_733_85, "area");
}
