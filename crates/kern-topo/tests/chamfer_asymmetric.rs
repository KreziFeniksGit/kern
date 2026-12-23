//! Two-distance and distance-angle chamfers against closed forms.
//!
//! A chamfer can be cut with a different distance on each of the two faces
//! beside an edge (OCCT's `Add(Dis1, Dis2, E, F)`), or with one distance on a
//! reference face and an angle from it (`AddDA`). The flat of a 90-degree box
//! edge is a plane through the two tangent lines; on a round rim it is a cone.
//! Every number here is a closed form, so a failure means the trim is wrong,
//! not that a tolerance drifted.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{FRAC_PI_6, PI};

use kern_math::Vec3;
use kern_topo::{
    ChamferEdge, ChamferSize, Shape, ShapeError, chamfer_edges_with, make_box, make_cylinder,
    measure, validate,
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

fn box_shape() -> Shape {
    make_box(at(40.0, 30.0, 3.0), Vec3::ZERO).unwrap()
}

fn top_edge(reference: Vec3) -> ChamferEdge {
    ChamferEdge {
        near: at(20.0, 0.0, 3.0),
        reference: Some(reference),
    }
}

fn has_vertex(shape: &Shape, point: Vec3) -> bool {
    shape
        .vertices()
        .iter()
        .any(|vertex| vertex.point.distance(point) <= 1e-9)
}

#[test]
fn two_distances_put_each_one_on_its_face() {
    let built = chamfer_edges_with(
        &box_shape(),
        ChamferSize::TwoDist {
            first: 1.0,
            second: 2.0,
        },
        &[top_edge(at(20.0, 15.0, 3.0))],
    )
    .unwrap();
    validate(&built).unwrap();
    // First distance 1 measured on the top face: its tangent line is y = 1.
    // Second distance 2 on the wall: its tangent line is z = 1.
    assert!(has_vertex(&built, at(0.0, 1.0, 3.0)));
    assert!(has_vertex(&built, at(0.0, 0.0, 1.0)));
    let mass = measure(&built).unwrap();
    // The removed wedge is a triangle 1 by 2 over the 40 long edge, and the
    // end faces each lose that triangle.
    assert_close(mass.volume, 3600.0 - 40.0, "volume");
    let area = 2820.0 - 40.0 - 80.0 + 40.0 * 5.0_f64.sqrt() - 2.0;
    assert_close(mass.area, area, "area");
}

#[test]
fn swapping_the_reference_face_swaps_the_distances() {
    let built = chamfer_edges_with(
        &box_shape(),
        ChamferSize::TwoDist {
            first: 1.0,
            second: 2.0,
        },
        // Reference is the wall now, so 1 goes along the wall and 2 along the
        // top: the chamfer plane is the other way round.
        &[top_edge(at(20.0, 0.0, 1.5))],
    )
    .unwrap();
    validate(&built).unwrap();
    assert!(has_vertex(&built, at(0.0, 0.0, 2.0)));
    assert!(has_vertex(&built, at(0.0, 2.0, 3.0)));
    let mass = measure(&built).unwrap();
    assert_close(mass.volume, 3600.0 - 40.0, "volume");
    let area = 2820.0 - 80.0 - 40.0 + 40.0 * 5.0_f64.sqrt() - 2.0;
    assert_close(mass.area, area, "area");
}

#[test]
fn a_distance_and_an_angle_solve_the_other_distance() {
    let built = chamfer_edges_with(
        &box_shape(),
        ChamferSize::DistAngle {
            distance: 1.0,
            angle: FRAC_PI_6,
        },
        &[top_edge(at(20.0, 15.0, 3.0))],
    )
    .unwrap();
    validate(&built).unwrap();
    // On a square corner the other distance is d * tan(30 degrees).
    let second = FRAC_PI_6.tan();
    let mass = measure(&built).unwrap();
    let volume = 3600.0 - 40.0 * 0.5 * second;
    let area =
        2820.0 - 40.0 - 40.0 * second + 40.0 * (1.0 + second * second).sqrt() - 2.0 * 0.5 * second;
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
}

#[test]
fn two_distances_on_a_circular_rim_make_a_cone() {
    let shape = make_cylinder(10.0, 10.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let rim = ChamferEdge {
        near: at(0.0, 10.0, 10.0),
        reference: Some(at(0.0, 0.0, 10.0)),
    };
    let built = chamfer_edges_with(
        &shape,
        ChamferSize::TwoDist {
            first: 1.0,
            second: 2.0,
        },
        &[rim],
    )
    .unwrap();
    validate(&built).unwrap();
    let mass = measure(&built).unwrap();
    // Radius 10 at z = 8 runs to radius 9 at z = 10. The removed volume is
    // the cylinder shell between the old wall and that cone.
    let volume = 1000.0 * PI - 58.0 * PI / 3.0;
    let area = 341.0 * PI + 19.0 * PI * 5.0_f64.sqrt();
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
}

#[test]
fn a_circular_rim_can_measure_from_the_wall_instead() {
    let shape = make_cylinder(10.0, 10.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let rim = ChamferEdge {
        near: at(0.0, 10.0, 10.0),
        reference: Some(at(0.0, 10.0, 5.0)),
    };
    let built = chamfer_edges_with(
        &shape,
        ChamferSize::TwoDist {
            first: 1.0,
            second: 2.0,
        },
        &[rim],
    )
    .unwrap();
    validate(&built).unwrap();
    let mass = measure(&built).unwrap();
    // One down the wall (to z = 9) and two across the top (to radius 8).
    let volume = 1000.0 * PI - 56.0 * PI / 3.0;
    let area = 344.0 * PI + 18.0 * PI * 5.0_f64.sqrt();
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
}

#[test]
fn a_distance_and_angle_on_a_circular_rim() {
    let shape = make_cylinder(10.0, 10.0, Vec3::ZERO, at(0.0, 0.0, 1.0)).unwrap();
    let rim = ChamferEdge {
        near: at(0.0, 10.0, 10.0),
        reference: Some(at(0.0, 0.0, 10.0)),
    };
    let built = chamfer_edges_with(
        &shape,
        ChamferSize::DistAngle {
            distance: 1.0,
            angle: FRAC_PI_6,
        },
        &[rim],
    )
    .unwrap();
    validate(&built).unwrap();
    let mass = measure(&built).unwrap();
    let height = FRAC_PI_6.tan();
    // At 30 degrees from the top, the wall distance is tan(30); the removed
    // ring is a frustum, and the chamfer is a 10-to-9 cone of slant 2/sqrt(3).
    let volume = 1000.0 * PI - 29.0 * PI / (3.0 * 3.0_f64.sqrt());
    let area = 381.0 * PI + 6.0 * PI * 3.0_f64.sqrt();
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
    assert!(height > 0.0);
}

#[test]
fn two_distances_need_a_reference_face() {
    let refused = chamfer_edges_with(
        &box_shape(),
        ChamferSize::TwoDist {
            first: 1.0,
            second: 2.0,
        },
        &[ChamferEdge {
            near: at(20.0, 0.0, 3.0),
            reference: None,
        }],
    );
    let Err(ShapeError::InvalidParameter { name, .. }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(name, "reference");
}

#[test]
fn a_reference_point_away_from_the_edge_is_refused() {
    let refused = chamfer_edges_with(
        &box_shape(),
        ChamferSize::TwoDist {
            first: 1.0,
            second: 2.0,
        },
        &[top_edge(at(20.0, 15.0, 0.0))],
    );
    let Err(ShapeError::InvalidParameter { name, reason, .. }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(name, "reference");
    assert!(reason.contains("not on one of the two faces"), "{reason}");
}
