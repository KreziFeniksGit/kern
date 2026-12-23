//! A fillet whose radius changes from one end of a straight edge to the other.
//!
//! OCCT (and FreeCAD) builds the blend as a rational B-spline surface whose
//! cross-sections are circular arcs following the cubic radius law
//! `r(s) = r0 + (r1 - r0) (3s + 12s^2 - 8s^3) / 7` in normalized arclength.
//! The reference volumes and areas below are FreeCAD 1.1's for the same
//! recipes; the box closed form agrees with them to 1e-11.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, ShapeError, boolean, face_area, fillet_edge, fillet_edge_variable,
    fillet_edges_variable, make_box, make_prism, mass_properties, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn relative(actual: f64, expected: f64) -> f64 {
    (actual - expected).abs() / expected.abs().max(1.0)
}

fn blend_faces(shape: &kern_topo::Shape) -> Vec<usize> {
    shape
        .faces()
        .iter()
        .enumerate()
        .filter(|(_, face)| matches!(face.surface, FaceSurface::BSpline(_)))
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn a_variable_fillet_on_a_box_matches_freecad_volume_area_and_blend_area() {
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let blended = fillet_edge_variable(&block, 1.0, 3.0, at(20.0, 20.0, 5.0)).unwrap();
    validate(&blended).unwrap();
    assert_eq!(blended.faces().len(), block.faces().len() + 1);
    let bsplines = blend_faces(&blended);
    assert_eq!(bsplines.len(), 1);
    let blend_area = face_area(&blended, bsplines[0]).unwrap();
    let mass = mass_properties(&blended).unwrap();
    // FreeCAD 1.1: volume 3990.5237335047427, area 1589.330144226653,
    // blend face area 31.476162576394223.
    assert!(
        relative(mass.volume, 3990.5237335047427) < 1e-8,
        "{}",
        mass.volume
    );
    assert!(
        relative(mass.area, 1589.330144226653) < 1e-8,
        "{}",
        mass.area
    );
    assert!(
        relative(blend_area, 31.476162576394223) < 1e-8,
        "{blend_area}"
    );
}

#[test]
fn a_variable_fillet_on_an_oblique_prism_matches_freecad_volume_and_area() {
    // Triangle (0,0), (30,0), (10,20) extruded 12 in z; the vertical edge at
    // the origin goes from r = 0.8 at z = 0 to r = 2.2 at z = 12.
    let prism = make_prism(
        &[at(0.0, 0.0, 0.0), at(30.0, 0.0, 0.0), at(10.0, 20.0, 0.0)],
        at(0.0, 0.0, 12.0),
    )
    .unwrap();
    let blended = fillet_edge_variable(&prism, 0.8, 2.2, at(0.0, 0.0, 6.0)).unwrap();
    validate(&blended).unwrap();
    let bsplines = blend_faces(&blended);
    assert_eq!(bsplines.len(), 1);
    let blend_area = face_area(&blended, bsplines[0]).unwrap();
    let mass = mass_properties(&blended).unwrap();
    // FreeCAD 1.1: volume 3582.3093482880213, area 1542.9297512611413. The
    // blend face area 36.732012085... comes from integrating
    // r(s) sqrt((L |q'(u)|)^2 + (r'(s) (q'(u) x q(u)))^2) over the chart,
    // where q is the rational quadratic cross-section curve.
    assert!(
        relative(mass.volume, 3582.3093482880213) < 1e-8,
        "volume {}",
        mass.volume
    );
    assert!(
        relative(mass.area, 1542.9297512611413) < 1e-8,
        "area {}",
        mass.area
    );
    assert!(
        relative(blend_area, 36.732012085317535) < 1e-8,
        "blend {blend_area}"
    );
}

#[test]
fn a_concave_variable_fillet_on_an_l_bar_matches_freecad() {
    // An L-shaped prism (10 by 10 with the 6 by 6 upper corner missing) with
    // the re-entrant vertical edge at (4, 4) rounded from r = 1 to r = 2.
    let bar = make_prism(
        &[
            at(0.0, 0.0, 0.0),
            at(10.0, 0.0, 0.0),
            at(10.0, 4.0, 0.0),
            at(4.0, 4.0, 0.0),
            at(4.0, 10.0, 0.0),
            at(0.0, 10.0, 0.0),
        ],
        at(0.0, 0.0, 10.0),
    )
    .unwrap();
    let blended = fillet_edge_variable(&bar, 1.0, 2.0, at(4.0, 4.0, 5.0)).unwrap();
    validate(&blended).unwrap();
    let bsplines = blend_faces(&blended);
    assert_eq!(bsplines.len(), 1);
    let blend_area = face_area(&blended, bsplines[0]).unwrap();
    let mass = mass_properties(&blended).unwrap();
    // FreeCAD 1.1: volume 645.051589200981, area 522.6462621261271, blend
    // face area 23.57325317540443. Reversing the two radii gives the same
    // volume and area.
    assert!(
        relative(mass.volume, 645.051589200981) < 1e-8,
        "volume {}",
        mass.volume
    );
    assert!(
        relative(mass.area, 522.6462621261271) < 1e-8,
        "area {}",
        mass.area
    );
    assert!(
        relative(blend_area, 23.57325317540443) < 1e-8,
        "blend {blend_area}"
    );
    let reversed = fillet_edge_variable(&bar, 2.0, 1.0, at(4.0, 4.0, 5.0)).unwrap();
    let other = mass_properties(&reversed).unwrap();
    assert!(
        relative(other.volume, mass.volume) < 1e-9,
        "{}",
        other.volume
    );
    assert!(relative(other.area, mass.area) < 1e-9, "{}", other.area);
}

#[test]
fn an_equal_second_radius_is_the_exact_constant_cylinder() {
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let near = at(20.0, 20.0, 5.0);
    let constant = fillet_edge(&block, 2.0, near).unwrap();
    let variable = fillet_edge_variable(&block, 2.0, 2.0, near).unwrap();
    let from_edges = fillet_edges_variable(&block, 2.0, 2.0, &[near]).unwrap();
    let a = mass_properties(&constant).unwrap();
    for other in [&variable, &from_edges] {
        assert_eq!(other.faces().len(), constant.faces().len());
        assert!(blend_faces(other).is_empty());
        let b = mass_properties(other).unwrap();
        assert_eq!(a.volume, b.volume);
        assert_eq!(a.area, b.area);
    }
}

#[test]
fn a_variable_fillet_refuses_a_slanted_end_by_name() {
    let block = make_box(at(10.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let wedge = make_prism(
        &[at(0.0, 0.0, -1.0), at(2.0, 0.0, -1.0), at(0.0, 2.0, -1.0)],
        at(0.0, 0.0, 12.0),
    )
    .unwrap();
    let cut = boolean(BooleanOp::Cut, &block, &[wedge]).unwrap();
    let refused = fillet_edge_variable(&cut, 0.4, 0.8, at(6.0, 0.0, 10.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("square"), "{detail}");
    assert!(detail.contains("variable-radius"), "{detail}");
}

#[test]
fn a_variable_fillet_refuses_a_curved_side_face_by_name() {
    // A box with its corner cut by a cylinder: the vertical edge at (3, 0, z)
    // is a straight line between the cylindrical wall and the planar face y = 0.
    let block = make_box(at(10.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let cutter =
        kern_topo::make_cylinder(3.0, 12.0, at(0.0, 0.0, -1.0), at(0.0, 0.0, 1.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &block, &[cutter]).unwrap();
    let refused = fillet_edge_variable(&cut, 0.5, 1.0, at(3.0, 0.0, 5.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(detail.contains("planar"), "{detail}");
    assert!(detail.contains("variable-radius"), "{detail}");
}

#[test]
fn a_variable_fillet_refuses_a_missing_or_non_positive_radius_by_name() {
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let near = at(20.0, 20.0, 5.0);
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let refused = fillet_edge_variable(&block, 1.0, bad, near);
        let Err(ShapeError::InvalidParameter { name, .. }) = refused else {
            panic!("{bad}: {refused:?}");
        };
        assert_eq!(name, "radius2");
    }
    let refused = fillet_edge_variable(&block, 0.0, 1.0, near);
    let Err(ShapeError::InvalidParameter { name, .. }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(name, "radius");
}

#[test]
fn a_variable_fillet_that_does_not_fit_is_refused() {
    let block = make_box(at(4.0, 4.0, 10.0), Vec3::ZERO).unwrap();
    let refused = fillet_edge_variable(&block, 0.5, 4.5, at(4.0, 4.0, 5.0));
    assert!(refused.is_err(), "{refused:?}");
    if let Err(error) = refused {
        match error {
            ShapeError::InvalidParameter { name, .. } => assert_eq!(name, "radius2"),
            other => panic!("{other:?}"),
        }
    }
}
