//! Regression: a tilted torus cut by box planes through its tube.
//!
//! Found by the differential tester (evidence/difftest). The plane/torus
//! curves are traced, and their loops on the torus chart either span more
//! than a turn of `u` and come back, wind around the axis, or cut the torus
//! into its surface minus a few discs. The face builder read all of them by
//! chart polygon area and the boolean came back with exit 0 but a volume off
//! by 1e-3 to 1e-1 (one fuse even gave a negative volume), most of them
//! invalid for OCCT. Until those faces get their seam edges the boolean must
//! refuse, naming the torus face.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, ShapeError, boolean, make_box, make_torus};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_refused(op: BooleanOp, size: Vec3, corner: Vec3, major: f64, minor: f64, dir: Vec3) {
    let block = make_box(size, corner).unwrap();
    let ring = make_torus(major, minor, Vec3::ZERO, dir).unwrap();
    let result = boolean(op, &block, &[ring]);
    let Err(ShapeError::UnsupportedFeature { detail }) = result else {
        panic!("expected a refusal, got {result:?}");
    };
    assert!(detail.contains("torus"), "{detail}");
}

#[test]
fn a_loop_spanning_more_than_a_turn_is_refused() {
    // OCCT: cut 271.405, common 1793.302, fuse 2789.581; kern gave 274.494
    // (invalid), 1790.076 (invalid) and 2792.611.
    let dir = at(-0.9837, -0.1509, -0.0974);
    for op in [BooleanOp::Cut, BooleanOp::Common, BooleanOp::Fuse] {
        assert_refused(
            op,
            at(7.5, 17.761, 15.5),
            at(-3.75, -8.88, -8.0),
            6.0,
            4.611,
            dir,
        );
    }
}

#[test]
fn a_torus_minus_two_crescents_is_refused() {
    // OCCT: 4549.255; kern gave 4538.990 and an invalid shape.
    let dir = at(-0.9837, -0.1509, -0.0974);
    assert_refused(
        BooleanOp::Cut,
        at(7.5, 30.0, 30.0),
        at(-3.75, -15.0, -15.0),
        6.0,
        4.611,
        dir,
    );
    // OCCT: 5691.010; kern gave 5690.722.
    assert_refused(
        BooleanOp::Cut,
        at(7.5, 30.0, 30.0),
        at(-3.75, -15.0, -15.0),
        6.0,
        3.0,
        dir,
    );
}

#[test]
fn a_fat_tilted_torus_fused_to_a_slab_is_refused() {
    // OCCT: 4099; kern gave a volume of -321.
    let dir = at(-0.9171, -0.0305, -0.3975);
    assert_refused(
        BooleanOp::Fuse,
        at(12.138, 16.455, 9.0),
        at(-6.069, -8.0, -4.5),
        8.0,
        4.5,
        dir,
    );
}
