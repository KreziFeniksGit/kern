//! A coaxial bore through a cylinder.
//!
//! A cylinder face's window is written on `[0, TAU]`, while projecting a
//! point onto the cylinder answers the angle in `[-pi, pi]`. A window test
//! that compares the two directly rejects one half of every round face, so a
//! plain tube cut refused with "this solid type is not supported yet" even
//! though every candidate curve lies on both faces. The angle is now tested
//! on the nearest whole turn, and both halves of the wall are kept.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, is_inside, make_box, make_cylinder, measure, validate};

#[test]
fn a_coaxial_bore_keeps_the_whole_wall_of_the_outer_cylinder() {
    let body = make_cylinder(6.0, 12.0, Vec3::ZERO, Vec3::Z).unwrap();
    let bore = make_cylinder(3.2, 16.0, Vec3::new(0.0, 0.0, -2.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &body, &[bore]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the tube is invalid: {error}"));

    let expected = PI * (36.0 - 10.24) * 12.0;
    let mass = measure(&shape).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-9 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );

    assert!(
        is_inside(&shape, Vec3::new(5.0, 0.0, 6.0)).unwrap(),
        "wall at +x"
    );
    assert!(
        is_inside(&shape, Vec3::new(-5.0, 0.0, 6.0)).unwrap(),
        "wall at -x"
    );
    assert!(
        !is_inside(&shape, Vec3::new(0.0, 0.0, 6.0)).unwrap(),
        "bore centre"
    );
}

#[test]
fn a_seam_that_lies_in_the_base_face_is_a_trim_edge() {
    // The groove's cylinder has its axis in the block's face y = 10, so its
    // chart seam is one of the two generator lines where the half-round
    // groove meets that face. The seam bounds the groove face on one side
    // only, and the plane found the very same line as its own candidate
    // curve. That piece owns the edge; the seam must not refuse the cut.
    let block = make_box(Vec3::new(20.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cylinder(1.0, 12.0, Vec3::new(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &block, &[groove]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the grooved block is invalid: {error}"));

    // 2000 less half a tube of radius 1 through the 10-high block; FreeCAD
    // 1.1 builds the same recipe and measures the same area.
    let volume = 2000.0 - 5.0 * PI;
    let area = 1008.274333882308;
    let mass = measure(&shape).unwrap();
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume: {} but expected {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area: {} but expected {area}",
        mass.area
    );

    assert!(
        is_inside(&shape, Vec3::new(5.0, 5.0, 5.0)).unwrap(),
        "the block away from the groove"
    );
    assert!(
        !is_inside(&shape, Vec3::new(10.0, 9.5, 5.0)).unwrap(),
        "the half-round groove"
    );
    assert!(
        is_inside(&shape, Vec3::new(10.0, 9.0, 5.0)).unwrap(),
        "the block just past the groove"
    );
}

#[test]
fn a_seam_on_the_inside_corner_of_an_l_is_a_trim_edge() {
    // The same groove on an L's inside corner: the base is a fuse, and the
    // seam line lies in the arm's face y = 10. Three quarters of the tube is
    // removed, so the volume is 3000 - 7.5 pi. FreeCAD 1.1.4 builds the same
    // recipe natively and measures 2976.4380550980763 / 1422.4115008234621.
    let cheek = make_box(Vec3::new(10.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let arm = make_box(Vec3::new(20.0, 10.0, 10.0), Vec3::new(0.0, 10.0, 0.0)).unwrap();
    let corner = boolean(BooleanOp::Fuse, &cheek, &[arm]).unwrap();
    let groove = make_cylinder(1.0, 12.0, Vec3::new(10.0, 10.0, -1.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Cut, &corner, &[groove]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the grooved L is invalid: {error}"));

    let volume = 2976.4380550980763;
    let area = 1422.4115008234621;
    let mass = measure(&shape).unwrap();
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume: {} but expected {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area: {} but expected {area}",
        mass.area
    );

    assert!(
        is_inside(&shape, Vec3::new(5.0, 5.0, 5.0)).unwrap(),
        "the cheek"
    );
    assert!(
        is_inside(&shape, Vec3::new(15.0, 15.0, 5.0)).unwrap(),
        "the arm"
    );
    assert!(
        !is_inside(&shape, Vec3::new(10.5, 10.5, 5.0)).unwrap(),
        "the groove"
    );
}
