//! Blends that follow one smooth rim, as OCCT does.
//!
//! A prism whose outline is rounded (four straight edges and four corner arcs,
//! joined tangentially) has a top rim that is one smooth chain. Naming any one
//! edge of it makes OCCT blend the whole chain: a cylinder over each straight
//! edge, a torus over each arc, and a quarter circle at each tangent point.
//! Kern builds the same shape in one pass, and the chamfer is the flat version
//! (a plane over each straight edge and a 45 degree cone over each arc).
//!
//! The reference numbers are OCCT 7.8.1 (FreeCAD 1.1.4): for a 40 by 30 prism,
//! corner radius 5 and height 10, `makeFillet(1)` gives volume
//! 11757.497249759454 and area 3614.389873211291, `makeChamfer(1)` gives
//! volume 11720.737397680696 and area 3592.955940300997. The fillet volume is
//! also the closed form `(1100 + 25*pi)*10 - [100*(1 - pi/4) +
//! 2*pi*(5*(1 - pi/4) + pi/4 - 5/6)]`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    ChamferEdge, ChamferSize, Shape, ShapeError, chamfer_edges_with, face_edge_points,
    fillet_edges, make_prism_profile, measure, validate,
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

/// The 40 by 30 prism with corner radius 5 and height 10, whose outline is
/// the smooth chain this file is about.
fn rounded_prism() -> Shape {
    let r = 5.0;
    let corners = vec![
        at(5.0, 0.0, 0.0),
        at(35.0, 0.0, 0.0),
        at(40.0, 5.0, 0.0),
        at(40.0, 25.0, 0.0),
        at(35.0, 30.0, 0.0),
        at(5.0, 30.0, 0.0),
        at(0.0, 25.0, 0.0),
        at(0.0, 5.0, 0.0),
    ];
    // One arc through the middle of each quarter circle, in the same order as
    // the straight edges above.
    let mut through = vec![None; corners.len()];
    through[1] = Some(at(35.0 + r * 0.5_f64.sqrt(), 5.0 - r * 0.5_f64.sqrt(), 0.0));
    through[3] = Some(at(
        35.0 + r * 0.5_f64.sqrt(),
        25.0 + r * 0.5_f64.sqrt(),
        0.0,
    ));
    through[5] = Some(at(5.0 - r * 0.5_f64.sqrt(), 25.0 + r * 0.5_f64.sqrt(), 0.0));
    through[7] = Some(at(5.0 - r * 0.5_f64.sqrt(), 5.0 - r * 0.5_f64.sqrt(), 0.0));
    make_prism_profile(&corners, &through, at(0.0, 0.0, 10.0)).unwrap()
}

fn fillet(shape: &Shape, radius: f64, nears: &[Vec3]) -> Shape {
    let built = fillet_edges(shape, radius, nears).unwrap();
    validate(&built).unwrap();
    built
}

fn chamfer(shape: &Shape, size: ChamferSize, nears: &[Vec3]) -> Shape {
    let edges: Vec<ChamferEdge> = nears
        .iter()
        .map(|&near| ChamferEdge {
            near,
            reference: None,
        })
        .collect();
    let built = chamfer_edges_with(shape, size, &edges).unwrap();
    validate(&built).unwrap();
    built
}

const FILLET_VOLUME: f64 = 11757.497249759454;
const FILLET_AREA: f64 = 3614.389873211291;
const CHAMFER_VOLUME: f64 = 11720.737397680696;
const CHAMFER_AREA: f64 = 3592.955940300997;

#[test]
fn one_edge_fillets_the_whole_tangent_rim() {
    let prism = rounded_prism();
    let built = fillet(&prism, 1.0, &[at(20.0, 0.0, 10.0)]);
    let mass = measure(&built).unwrap();
    assert_close(mass.volume, FILLET_VOLUME, "volume");
    assert_close(mass.area, FILLET_AREA, "area");
    // Eight walls and the two planar caps, plus one patch per rim edge.
    assert_eq!(built.faces().len(), 18);
    // The closed form, independent of the OCCT numbers.
    let removal =
        100.0 * (1.0 - PI / 4.0) + 2.0 * PI * (5.0 * (1.0 - PI / 4.0) + (PI / 4.0 - 5.0 / 6.0));
    assert_close(
        mass.volume,
        (1100.0 + 25.0 * PI) * 10.0 - removal,
        "closed form",
    );
}

#[test]
fn naming_one_arc_of_the_rim_builds_the_same_shape() {
    let prism = rounded_prism();
    let from_line = fillet(&prism, 1.0, &[at(20.0, 0.0, 10.0)]);
    // A tangent point, where a straight edge meets a corner arc.
    let corner = at(38.53553390593274, 1.464466094067262, 10.0);
    let from_arc = fillet(&prism, 1.0, &[corner]);
    let one = measure(&from_line).unwrap();
    let other = measure(&from_arc).unwrap();
    assert_close(other.volume, one.volume, "volume");
    assert_close(other.area, one.area, "area");
    assert_close(one.volume, FILLET_VOLUME, "volume");
}

#[test]
fn the_whole_face_names_the_same_rim() {
    let prism = rounded_prism();
    let points = face_edge_points(&prism, at(20.0, 15.0, 10.0)).unwrap();
    assert_eq!(points.len(), 8);
    let built = fillet(&prism, 1.0, &points);
    let mass = measure(&built).unwrap();
    assert_close(mass.volume, FILLET_VOLUME, "volume");
    assert_close(mass.area, FILLET_AREA, "area");
}

#[test]
fn the_bottom_rim_blends_the_same_way() {
    let prism = rounded_prism();
    let built = fillet(&prism, 1.0, &[at(20.0, 0.0, 0.0)]);
    let mass = measure(&built).unwrap();
    assert_close(mass.volume, FILLET_VOLUME, "volume");
    assert_close(mass.area, FILLET_AREA, "area");
    // The prism is symmetric, so the mass centre rises by exactly the amount
    // the top fillet lowers it.
    assert_close(mass.center.z, 10.0 - 4.988667272740413, "centre height");
}

#[test]
fn a_chamfer_follows_the_tangent_rim() {
    let prism = rounded_prism();
    let built = chamfer(&prism, ChamferSize::Equal(1.0), &[at(20.0, 0.0, 10.0)]);
    let mass = measure(&built).unwrap();
    assert_close(mass.volume, CHAMFER_VOLUME, "volume");
    assert_close(mass.area, CHAMFER_AREA, "area");
    assert_eq!(built.faces().len(), 18);
    // The cut through the top circle and the wall circle is a cone, not a
    // torus; the straight part is a plane.
    assert!(
        built
            .faces()
            .iter()
            .any(|face| matches!(face.surface, kern_topo::FaceSurface::Cone(_)))
    );
}

#[test]
fn a_chamfer_on_the_whole_face_cuts_the_same_rim() {
    let prism = rounded_prism();
    let points = face_edge_points(&prism, at(20.0, 15.0, 10.0)).unwrap();
    let built = chamfer(&prism, ChamferSize::Equal(2.0), &points);
    let mass = measure(&built).unwrap();
    // Doubling the distance removes eight times the volume of the triangles
    // on the straight edges and the ring cut at the corners; the OCCT value.
    assert_close(mass.volume, 11530.943890735225, "volume");
    assert_close(mass.area, 3512.07040199439, "area");
}

#[test]
fn a_chamfer_almost_to_the_corner_arc_is_exact() {
    // OCCT makeChamfer(4.9) on the same prism: volume 10330.951710034724,
    // area 3262.784747786754; the top face keeps a 0.2 wide strip at each
    // corner arc and the walls drop to 5.1.
    let prism = rounded_prism();
    let built = chamfer(&prism, ChamferSize::Equal(4.9), &[at(20.0, 0.0, 10.0)]);
    let mass = measure(&built).unwrap();
    assert_close(mass.volume, 10330.951710034724, "volume");
    assert_close(mass.area, 3262.784747786754, "area");
}

#[test]
fn a_chamfer_past_the_corner_arc_is_refused_by_name() {
    let prism = rounded_prism();
    let refused = chamfer_edges_with(
        &prism,
        ChamferSize::Equal(5.0),
        &[ChamferEdge {
            near: at(20.0, 0.0, 10.0),
            reference: None,
        }],
    );
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("not smaller than the rim arc"), "{detail}");
}

#[test]
fn a_two_distance_chamfer_on_a_tangent_chain_matches_occt() {
    // The reference is the top face: 1 mm off the top and 2 mm down the
    // vertical walls all around the smooth rim. OCCT 7.8.1 (FreeCAD 1.1.4,
    // PartDesign chamfer, two distances, flipped so the first distance is on
    // the top face) gives volume 11656.076631963944 and area
    // 3566.96284141371; the top face keeps area 1050.2654824574365.
    let prism = rounded_prism();
    let edges = [ChamferEdge {
        near: at(20.0, 0.0, 10.0),
        reference: Some(at(20.0, 15.0, 10.0)),
    }];
    let built = chamfer_edges_with(
        &prism,
        ChamferSize::TwoDist {
            first: 1.0,
            second: 2.0,
        },
        &edges,
    )
    .unwrap();
    validate(&built).unwrap();
    let mass = measure(&built).unwrap();
    assert_close(mass.volume, 11656.076631963944, "volume");
    assert_close(mass.area, 3566.96284141371, "area");
}

#[test]
fn a_radius_past_the_corner_arc_is_refused_by_name() {
    let prism = rounded_prism();
    let refused = fillet_edges(&prism, 5.5, &[at(20.0, 0.0, 10.0)]);
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("not smaller than the rim arc"), "{detail}");
}

#[test]
fn a_radius_past_the_wall_is_refused_by_name() {
    // A one-unit-tall prism whose corner radius is still 5: a radius of 1.5
    // reaches the bottom of the wall before it reaches the corner arc.
    let mut corners = Vec::new();
    for (x, y) in [
        (5.0, 0.0),
        (35.0, 0.0),
        (40.0, 5.0),
        (40.0, 25.0),
        (35.0, 30.0),
        (5.0, 30.0),
        (0.0, 25.0),
        (0.0, 5.0),
    ] {
        corners.push(at(x, y, 0.0));
    }
    let r = 5.0;
    let mut through = vec![None; corners.len()];
    through[1] = Some(at(35.0 + r * 0.5_f64.sqrt(), 5.0 - r * 0.5_f64.sqrt(), 0.0));
    through[3] = Some(at(
        35.0 + r * 0.5_f64.sqrt(),
        25.0 + r * 0.5_f64.sqrt(),
        0.0,
    ));
    through[5] = Some(at(5.0 - r * 0.5_f64.sqrt(), 25.0 + r * 0.5_f64.sqrt(), 0.0));
    through[7] = Some(at(5.0 - r * 0.5_f64.sqrt(), 5.0 - r * 0.5_f64.sqrt(), 0.0));
    let flat = make_prism_profile(&corners, &through, at(0.0, 0.0, 1.0)).unwrap();
    let refused = fillet_edges(&flat, 1.5, &[at(20.0, 0.0, 1.0)]);
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("reaches the far end of the wall"),
        "{detail}"
    );
}
