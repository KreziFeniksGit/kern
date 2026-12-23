//! A lid: a rounded plate fused onto an open rim underneath it.
//!
//! The plate's bottom and the rim's top both lie on z = 0 and merge into one
//! planar patch. The kept part of that patch has two disjoint regions: the
//! frame around the rim, and the rectangle inside the rim's bore. The rim's
//! own top edges are interior to the plate's bottom (there is material on
//! both sides of the surface there), so they must not cut the frame. Building
//! the patch from every closed loop made one face whose wires overlapped, and
//! the shell was invalid ("Invalid imbrication of wires"). The patch now
//! splits into one face per region, and a hole belongs to the smallest outer
//! wire that holds it.
//!
//! The numbers are those of a small enclosure lid: four rounded corners, a
//! rim 2.2 wide under the plate, and four screw holes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, boolean, fillet_edge, is_inside, make_box, make_cylinder, measure, validate,
};

#[test]
fn a_rim_fused_under_a_rounded_plate_closes_its_bottom_face() {
    let mut plate = make_box(Vec3::new(80.0, 50.0, 3.0), Vec3::ZERO).unwrap();
    for corner in [
        Vec3::new(0.0, 0.0, 1.5),
        Vec3::new(80.0, 0.0, 1.5),
        Vec3::new(80.0, 50.0, 1.5),
        Vec3::new(0.0, 50.0, 1.5),
    ] {
        plate = fillet_edge(&plate, 4.0, corner).unwrap();
    }
    let outer = make_box(Vec3::new(75.6, 45.6, 4.0), Vec3::new(2.2, 2.2, -4.0)).unwrap();
    let bore = make_box(Vec3::new(71.6, 41.6, 5.5), Vec3::new(4.2, 4.2, -5.0)).unwrap();
    let rim = boolean(BooleanOp::Cut, &outer, &[bore]).unwrap();
    let lid = boolean(BooleanOp::Fuse, &plate, &[rim]).unwrap();

    let holes: Vec<_> = [(6.0, 6.0), (74.0, 6.0), (74.0, 44.0), (6.0, 44.0)]
        .into_iter()
        .map(|(x, y)| make_cylinder(1.6, 7.0, Vec3::new(x, y, -2.0), Vec3::Z).unwrap())
        .collect();
    let shape = boolean(BooleanOp::Cut, &lid, &holes).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the lid is invalid: {error}"));

    // Plate: 80 x 50 x 3 less one 4 x 4 square minus a quarter disc at each
    // vertical corner. Rim: the 2.2-wide wall under it. Each screw hole is a
    // radius-1.6, 3-deep cylinder through the plate.
    let plate = 80.0 * 50.0 * 3.0 - 4.0 * (16.0 - 4.0 * PI) * 3.0;
    let rim = (75.6 * 45.6 - 71.6 * 41.6) * 4.0;
    let holes = 4.0 * PI * 1.6 * 1.6 * 3.0;
    let expected = plate + rim - holes;
    let mass = measure(&shape).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-6 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );

    assert!(
        is_inside(&shape, Vec3::new(1.0, 25.0, 1.5)).unwrap(),
        "frame"
    );
    assert!(
        is_inside(&shape, Vec3::new(3.2, 25.0, -2.0)).unwrap(),
        "rim wall"
    );
    assert!(
        !is_inside(&shape, Vec3::new(40.0, 25.0, -1.0)).unwrap(),
        "rim bore"
    );
    assert!(
        !is_inside(&shape, Vec3::new(6.0, 6.0, 1.5)).unwrap(),
        "screw hole"
    );
}
