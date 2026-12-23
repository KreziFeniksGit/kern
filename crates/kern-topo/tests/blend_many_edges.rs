//! Several edges in one fillet or chamfer call, and the numbers they give.
//!
//! The recipe applies a selector list one edge at a time, so this is the path
//! that has to carry more than one edge. Four vertical edges of a cube never
//! touch each other, so each blend is the plain one-edge blend and the whole
//! solid is an exact closed form: the corner strip is removed four times and
//! four quarter cylinders (or four chamfer planes) take its place.
//!
//! A cube of side `a` with four vertical edges rounded by `r` loses
//! `4 a r^2 (1 - pi/4)` of volume. Its area changes by `-8 a r` (the strips off
//! the four side faces), `-8 r^2 (1 - pi/4)` (the corner squares off the top
//! and bottom faces, one at each end of each edge) and `+4 (pi/2) r a` (the
//! quarter cylinders). A chamfer of distance `d` removes `2 a d^2`, replaces
//! `8 a d` of side face with `4 sqrt(2) a d` of chamfer plane, and takes eight
//! triangles of `d^2/2` off the two end faces, four `d^2` in all.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{FRAC_PI_2, PI};

use kern_math::Vec3;
use kern_topo::{Shape, chamfer_edge, fillet_edge, make_box, measure};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn four_vertical<F>(mut blend: F) -> Shape
where
    F: FnMut(&Shape, Vec3) -> Result<Shape, kern_topo::ShapeError>,
{
    let mut shape = make_box(at(10.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    for near in [
        at(0.0, 0.0, 5.0),
        at(10.0, 0.0, 5.0),
        at(10.0, 10.0, 5.0),
        at(0.0, 10.0, 5.0),
    ] {
        shape = blend(&shape, near).unwrap();
    }
    shape
}

#[test]
fn four_disjoint_vertical_edges_rounded() {
    let shape = four_vertical(|shape, near| fillet_edge(shape, 1.0, near));
    let mass = measure(&shape).unwrap();
    let volume = 1000.0 - 4.0 * 10.0 * (1.0 - PI / 4.0);
    let area = 600.0 - 8.0 * 10.0 - 8.0 * (1.0 - PI / 4.0) + 4.0 * FRAC_PI_2 * 10.0;
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} against {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} against {area}",
        mass.area
    );
    assert_eq!(shape.faces().len(), 6 + 4);
    // The cube's own corners survive: every new vertex is a tangent point at
    // distance one from an original corner, so the bounds do not move.
    let mut low = at(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = at(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for vertex in shape.vertices() {
        low = at(
            low.x.min(vertex.point.x),
            low.y.min(vertex.point.y),
            low.z.min(vertex.point.z),
        );
        high = at(
            high.x.max(vertex.point.x),
            high.y.max(vertex.point.y),
            high.z.max(vertex.point.z),
        );
    }
    assert!(low.distance(Vec3::ZERO) <= 1e-12);
    assert!(high.distance(at(10.0, 10.0, 10.0)) <= 1e-12);
}

#[test]
fn four_disjoint_vertical_edges_chamfered() {
    let shape = four_vertical(|shape, near| chamfer_edge(shape, 1.0, near));
    let mass = measure(&shape).unwrap();
    let volume = 1000.0 - 4.0 * 0.5 * 10.0;
    let area = 600.0 - 8.0 * 10.0 - 4.0 + 4.0 * 2.0_f64.sqrt() * 10.0;
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} against {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} against {area}",
        mass.area
    );
    assert_eq!(shape.faces().len(), 6 + 4);
}
