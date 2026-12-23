//! Regression: a blend wider than the wall it sits on.
//!
//! Found by the differential tester (evidence/difftest). A box shelled to a
//! 1.25 mm wall and then chamfered 3 mm on an outer edge came back with exit 0
//! and the chamfer face running through the cavity (OCCT's self-check found
//! the faces intersecting; OCCT itself refuses the chamfer). The blend must be
//! refused when the material it removes holds other vertices of the solid,
//! and a blend that fits inside the wall must still be built.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{ShapeError, chamfer_edge, fillet_edge, make_box, measure, shell_face};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

const SIZE: [f64; 3] = [24.0, 20.084, 31.926];

fn shelled() -> kern_topo::Shape {
    let block = make_box(at(SIZE[0], SIZE[1], SIZE[2]), Vec3::ZERO).unwrap();
    shell_face(&block, 1.25, at(12.0, SIZE[1], 15.963)).unwrap()
}

fn top_edge() -> Vec3 {
    at(0.0, 0.5 * SIZE[1], SIZE[2])
}

#[test]
fn a_chamfer_through_the_wall_is_refused() {
    let result = chamfer_edge(&shelled(), 3.0, top_edge());
    let Err(ShapeError::UnsupportedFeature { detail }) = result else {
        panic!("expected a refusal, got {result:?}");
    };
    assert!(detail.contains("cut through other geometry"), "{detail}");
}

#[test]
fn a_fillet_through_the_wall_is_refused() {
    let result = fillet_edge(&shelled(), 3.0, top_edge());
    assert!(
        matches!(result, Err(ShapeError::UnsupportedFeature { .. })),
        "{result:?}"
    );
}

#[test]
fn a_chamfer_inside_the_wall_is_built() {
    let shell = shelled();
    let before = measure(&shell).unwrap().volume;
    let chamfered = chamfer_edge(&shell, 1.0, top_edge()).unwrap();
    let after = measure(&chamfered).unwrap().volume;
    // The chamfer removes a right triangle of legs 1 along the whole edge.
    let removed = 0.5 * SIZE[1];
    assert!(
        ((before - after) - removed).abs() < 1e-6 * removed,
        "removed {}",
        before - after
    );
}
