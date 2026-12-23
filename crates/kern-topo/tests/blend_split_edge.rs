//! A blend on a piece of an edge that an earlier cut split.
//!
//! A block with a slot cut across its top has its top rim edge split into
//! pieces at the slot's walls. The piece from x = 0 to x = 8 ends at a wall, so
//! both ends of the blend are planar faces square to the edge and the blend is
//! the plain one: a quarter cylinder (or a chamfer plane) along the piece.
//!
//! The closed form for the fillet of radius `r` and edge length `L`: the
//! volume falls by `L r^2 (1 - pi/4)`; the two side faces lose a strip each
//! (`-2 L r`), the two end faces lose the corner square less the quarter disc
//! (`-2 r^2 (1 - pi/4)`) and the quarter cylinder adds `L r pi/2`. The chamfer
//! of distance `d` takes `L d^2 / 2` of material, loses `2 L d` off the side
//! faces, `d^2` off the two end faces and gains `sqrt(2) L d` on the flat.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, boolean, chamfer_edge, fillet_edge, make_box, measure, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A 20 x 12 x 8 block with a 4 wide, 4 deep slot cut across its top at
/// x = 8 .. 12. The top rim edge along y = 0 is split at (8, 0, 8), and the
/// piece from x = 0 to x = 8 is a plain convex edge between two planes.
fn slotted_block() -> Shape {
    let block = make_box(at(20.0, 12.0, 8.0), Vec3::ZERO).unwrap();
    let slot = make_box(at(4.0, 14.0, 5.0), at(8.0, -1.0, 4.0)).unwrap();
    boolean(BooleanOp::Cut, &block, &[slot]).unwrap()
}

/// How many edges of `shape` end at `point`.
fn edges_at(shape: &Shape, point: Vec3) -> usize {
    shape
        .edges()
        .iter()
        .filter(|edge| {
            shape.vertex(edge.start).point.distance(point) <= 0.0
                || shape.vertex(edge.end).point.distance(point) <= 0.0
        })
        .count()
}

#[test]
fn the_slot_stops_the_rim_edge_at_the_wall() {
    // The slot cuts through the side face, so the rim edge does not run on past
    // the wall: at (8, 0, 8) there is the blended edge and exactly the two
    // edges the blend trims against, nothing more.
    assert_eq!(edges_at(&slotted_block(), at(8.0, 0.0, 8.0)), 3);
}

#[test]
fn a_rim_piece_is_rounded() {
    let shape = slotted_block();
    let built = fillet_edge(&shape, 1.0, at(4.0, 0.0, 8.0)).unwrap();
    validate(&built).unwrap();
    let (before, after) = (measure(&shape).unwrap(), measure(&built).unwrap());
    let length = 8.0;
    let volume = before.volume - length * (1.0 - FRAC_PI_4);
    let area = before.area - 2.0 * length - 2.0 * (1.0 - FRAC_PI_4) + length * FRAC_PI_2;
    assert!(
        (after.volume - volume).abs() <= 1e-9 * volume,
        "volume {} against {volume}",
        after.volume
    );
    assert!(
        (after.area - area).abs() <= 1e-9 * area,
        "area {} against {area}",
        after.area
    );
}

#[test]
fn a_rim_piece_is_chamfered() {
    let shape = slotted_block();
    let built = chamfer_edge(&shape, 1.0, at(4.0, 0.0, 8.0)).unwrap();
    validate(&built).unwrap();
    let (before, after) = (measure(&shape).unwrap(), measure(&built).unwrap());
    let length = 8.0;
    let volume = before.volume - 0.5 * length;
    let area = before.area - 2.0 * length - 1.0 + length * 2.0_f64.sqrt();
    assert!(
        (after.volume - volume).abs() <= 1e-9 * volume,
        "volume {} against {volume}",
        after.volume
    );
    assert!(
        (after.area - area).abs() <= 1e-9 * area,
        "area {} against {area}",
        after.area
    );
}
