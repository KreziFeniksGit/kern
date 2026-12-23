//! Cone cuts whose boundary is tangent to an edge of the part.
//!
//! Two common pockets put a cone's rim on an edge of a block, where it touches
//! rather than crosses:
//!
//! * a countersunk screw hole 2.5 mm from the plate's edge, whose countersink
//!   breaks out of the side face (the cone's top circle crosses the edge
//!   transversally at its two ends), and
//! * a tapered groove from a cone lying along +Y whose small circle grazes the
//!   top face at exactly one point.
//!
//! Both used to be refused, and the groove was worse than refused: the build
//! finished and the validity check then called the result broken (an
//! `INVALID_RESULT`, which says kern built something wrong). The cause was the
//! same in both. Where a traced curve touches an edge curve, the trace reports
//! two roots a fraction of a micron apart, so the edge was split twice and the
//! face's wire ended at two vertices that no other piece reached. The fixes are
//! the tangency split merge in `csg.rs` and the rule that a boundary piece must
//! lie on both of its supporting surfaces.
//!
//! Reference values are FreeCAD 1.1.4's (OCCT 7.8.1) on the same recipes.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, Shape, boolean, is_inside, make_box, make_cone, make_cylinder, measure,
    validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_inside(shape: &Shape, point: Vec3, what: &str) {
    assert!(is_inside(shape, point).unwrap(), "{what} must be material");
}

fn assert_outside(shape: &Shape, point: Vec3, what: &str) {
    assert!(!is_inside(shape, point).unwrap(), "{what} must be a void");
}

#[test]
fn a_countersink_that_breaks_out_of_the_plate_edge_is_a_valid_solid() {
    // A 20 x 20 x 5 plate, an M3 hole 2.5 mm from the x = 0 edge, and its
    // countersink cone r 1.6 at z = 2.6 to r 4.0 at z = 5. The countersink's
    // top circle reaches 1.5 mm past the edge, so the cone face is bounded by
    // the top plane, the side plane and a hyperbola branch on the side plane.
    let plate = make_box(at(20.0, 20.0, 5.0), Vec3::ZERO).unwrap();
    let hole = make_cylinder(1.6, 7.0, at(2.5, 10.0, -1.0), Vec3::Z).unwrap();
    let countersink = make_cone(1.6, 4.0, 2.4, at(2.5, 10.0, 2.6), Vec3::Z).unwrap();
    let part = boolean(BooleanOp::Cut, &plate, &[countersink, hole]).unwrap();
    assert_eq!(part.solid_count(), 1);
    validate(&part).unwrap_or_else(|error| panic!("the part is not a valid solid: {error}"));

    // One exact cone, one exact cylinder, and the two side faces the
    // countersink broke through stay planes.
    assert_eq!(
        part.faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
            .count(),
        1
    );
    assert_eq!(
        part.faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
            .count(),
        1
    );

    assert_inside(&part, at(15.0, 5.0, 2.5), "the plate away from the hole");
    assert_outside(&part, at(2.5, 10.0, 1.0), "the drilled hole");
    assert_outside(&part, at(2.5, 10.0, 4.8), "the countersink");
    // The countersink's widest circle reaches past x = 0, so the void opens
    // through the side face here.
    assert_outside(&part, at(0.2, 10.0, 4.9), "the countersink's breakout");

    // FreeCAD 1.1.4: 1920.1020506980776 / 1218.8935008854594.
    let mass = measure(&part).unwrap();
    let (volume, area) = (1920.1020506980776, 1218.8935008854594);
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
}

#[test]
fn a_cone_that_grazes_the_top_face_cuts_a_tapered_groove() {
    // A cone r 2 to r 5 along +Y, 20 long, from (10, 0, 8): its small circle
    // touches z = 10 at exactly (10, 0, 10) and its wide end leaves the block
    // through y = 20. The top face is a square whose boundary passes through
    // that one tangency, and the cone face runs right up to the top plane's
    // edge.
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cone(2.0, 5.0, 20.0, at(10.0, 0.0, 8.0), Vec3::Y).unwrap();
    let part = boolean(BooleanOp::Cut, &block, &[groove]).unwrap();
    assert_eq!(part.solid_count(), 1);
    validate(&part).unwrap_or_else(|error| panic!("the part is not a valid solid: {error}"));

    // The cone stays exact; the groove's walls are one face.
    assert_eq!(
        part.faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
            .count(),
        1
    );

    assert_inside(&part, at(2.0, 2.0, 2.0), "the block away from the groove");
    assert_outside(&part, at(10.0, 10.0, 8.0), "the groove's axis");
    assert_outside(&part, at(12.0, 20.0, 8.0), "the groove's open end");
    // Beside the tangency the material is back: the bite only touches z = 10.
    assert_inside(&part, at(12.0, 2.0, 9.9), "the top face beside the groove");

    // FreeCAD 1.1.4: 3329.3921658275544 / 1728.892661931284.
    let mass = measure(&part).unwrap();
    let (volume, area) = (3329.3921658275544, 1728.892661931284);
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
}

#[test]
fn a_cone_crossing_a_side_face_keeps_the_hyperbola_on_its_own_nappe() {
    // A cone r 3 to r 1 standing on a 20 x 20 x 10 block, its axis 1 mm inside
    // the x = 20 face: the face cuts the cone in a hyperbola whose real branch
    // runs from the bottom edge up to the cone's top circle. The opposite
    // branch lies above the apex, off the cone's own nappe.
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let cone = make_cone(3.0, 1.0, 6.0, at(19.0, 10.0, 0.0), Vec3::Z).unwrap();
    let part = boolean(BooleanOp::Fuse, &block, &[cone]).unwrap();
    assert_eq!(part.solid_count(), 1);
    validate(&part).unwrap_or_else(|error| panic!("the part is not a valid solid: {error}"));

    assert_inside(&part, at(19.5, 10.0, 3.0), "the block and cone overlap");
    assert_inside(&part, at(20.5, 10.0, 1.0), "the cone outside the block");
    assert_outside(&part, at(20.5, 10.0, 7.0), "above the cone");

    // FreeCAD 1.1.4: 4018.0280887037793 / 1614.1720523239212.
    let mass = measure(&part).unwrap();
    let (volume, area) = (4018.0280887037793, 1614.1720523239212);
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
}
