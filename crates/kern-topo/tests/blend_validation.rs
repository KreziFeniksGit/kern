//! A blend never hands back a shape its own check rejects.
//!
//! Three chamfers in a row on a box with a notch used to build a solid whose
//! edge 31 was 0.283 (the chamfer distance over the square root of two) away
//! from face 12: one chamfer had moved a boundary edge but not the face it was
//! supposed to close against. The command line check refused the shape, so no
//! wrong file was ever written, but the library returned it and a later
//! operation could have consumed it. Every blend is now validated before it is
//! returned, so an unusual case is a clean refusal and a caller can trust an
//! `Ok`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{Shape, chamfer_edge, fillet_edge, make_box, validate};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The notched block from the stress run: a 20 x 12 x 8 box with a slot cut
/// across its top half, which leaves concave edges where the slot walls meet
/// the back face.
fn notched_block() -> Shape {
    let base = make_box(at(20.0, 12.0, 8.0), Vec3::ZERO).unwrap();
    let slot = make_box(at(8.0, 14.0, 4.0), at(6.0, -1.0, 5.0)).unwrap();
    kern_topo::boolean(kern_topo::BooleanOp::Cut, &base, &[slot]).unwrap()
}

#[test]
fn three_chamfers_never_return_an_invalid_solid() {
    let mut shape = notched_block();
    let mut built_count = 0;
    let mut refused = false;
    for near in [at(10.0, 12.0, 0.0), at(17.0, 0.0, 8.0), at(6.0, 12.0, 6.5)] {
        match chamfer_edge(&shape, 0.4, near) {
            Ok(built) => {
                assert!(
                    validate(&built).is_ok(),
                    "a chamfer returned a shape that does not validate"
                );
                shape = built;
                built_count += 1;
            }
            Err(_) => {
                // The last chamfer has a split planar face beside it, from the
                // chamfer before it, so refusing is the honest answer. Before
                // the check in `build` it came back as Ok with an invalid solid
                // that only the command line caught, so an `Err` here is the
                // whole point of this test.
                refused = true;
                break;
            }
        }
    }
    assert!(built_count >= 1, "the first chamfer should be built");
    assert!(refused || validate(&shape).is_ok());
}

#[test]
fn a_valid_fillet_still_comes_back() {
    let shape = make_box(at(10.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let filleted = fillet_edge(&shape, 1.0, at(5.0, 0.0, 10.0)).unwrap();
    validate(&filleted).unwrap();
    assert_eq!(filleted.faces().len(), 7);
}
