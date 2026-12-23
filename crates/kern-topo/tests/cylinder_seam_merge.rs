//! A kept region that runs across a cylinder's chart seam.
//!
//! The strip `0 <= u <= TAU` writes such a region as two boundary chains, one
//! on each side of the cut, and the two copies of the seam are the same edge.
//! They are two halves of one face: the seam is dropped from both and the
//! remaining paths are joined. A region that keeps both sides and still forms
//! one wire (a band round the cylinder) is unchanged, so the seam edge of a
//! tube stays.
//!
//! Without the join the half cylinder came out as two quarter faces meeting on
//! an edge that is not on the solid at all; the extra face and edge survived
//! every later boolean and made the result differ from OCCT's.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, Shape, WireKind, boolean, make_box, make_cylinder, measure, validate,
};

/// Distance from `point` to the line through `at` along the unit `direction`.
fn distance_to_line(point: Vec3, at: Vec3, direction: Vec3) -> f64 {
    let offset = point - at;
    (offset - direction * offset.dot(direction)).norm()
}

/// Whether any edge lies wholly on the line through `at`, i.e. whether the
/// line is a real edge of the shape.
fn has_edge_on_line(shape: &Shape, at: Vec3, direction: Vec3) -> bool {
    let on_line = |point: Vec3| distance_to_line(point, at, direction) <= 1e-9;
    shape.faces().iter().any(|face| {
        face.wires.iter().any(|wire| match &wire.kind {
            WireKind::Edges(edges) => edges.iter().any(|oriented| {
                let edge = shape.edge(oriented.edge);
                on_line(shape.vertex(edge.start).point) && on_line(shape.vertex(edge.end).point)
            }),
            WireKind::Vertex(_) => false,
        })
    })
}

/// Edges and vertices that no wire uses. A boolean that drops both copies of a
/// seam must not leave the seam behind as free geometry.
fn unused_topology(shape: &Shape) -> (usize, usize) {
    let mut edge_used = vec![false; shape.edges().len()];
    let mut vertex_used = vec![false; shape.vertices().len()];
    for face in shape.faces() {
        for wire in &face.wires {
            match &wire.kind {
                WireKind::Edges(edges) => {
                    for oriented in edges {
                        edge_used[oriented.edge] = true;
                        let edge = shape.edge(oriented.edge);
                        vertex_used[edge.start] = true;
                        vertex_used[edge.end] = true;
                    }
                }
                WireKind::Vertex(vertex) => vertex_used[*vertex] = true,
            }
        }
    }
    (
        edge_used.iter().filter(|used| !**used).count(),
        vertex_used.iter().filter(|used| !**used).count(),
    )
}

#[test]
fn a_half_cylinder_that_straddles_the_chart_seam_is_one_face() {
    // The cylinder's axis lies in the block's face x = 20, so the kept half is
    // `x > 20` and its chart seam, the generator at `(23, 5)`, runs through the
    // middle of that half. FreeCAD 1.1 builds the same recipe and measures the
    // same volume, area, face count and edge and vertex counts.
    let block = make_box(Vec3::new(20.0, 10.0, 10.0), Vec3::ZERO).unwrap();
    let boss = make_cylinder(3.0, 10.0, Vec3::new(20.0, 5.0, 0.0), Vec3::Z).unwrap();
    let shape = boolean(BooleanOp::Fuse, &block, &[boss]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the block and boss are invalid: {error}"));
    assert_eq!(
        unused_topology(&shape),
        (0, 0),
        "the dropped seam edge must not stay in the shape as free geometry"
    );
    assert_eq!(shape.edges().len(), 20, "edge count");
    assert_eq!(shape.vertices().len(), 14, "vertex count");

    // The block is 2000; the part of the cylinder outside it is half of
    // `pi * 3^2 * 10`. On the surface, the shared 6 x 10 rectangle at x = 20
    // is the flat side of the half cylinder and is inside the block, so the
    // block's face loses it and the half cylinder does not add it back.
    let volume = 2000.0 + 45.0 * PI;
    let area = 940.0 + 39.0 * PI;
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

    let cylinders: Vec<_> = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
        .collect();
    assert_eq!(
        cylinders.len(),
        1,
        "the kept half of the cylinder must be one face, not one per side of the chart cut"
    );
    assert!(
        !has_edge_on_line(&shape, Vec3::new(23.0, 5.0, 0.0), Vec3::Z),
        "the chart seam at (23, 5) is inside the face and must not be an edge"
    );
}

#[test]
fn a_slot_bulge_with_its_seam_in_the_middle_matches_the_plate_it_cuts() {
    // The slot of `e06_slotted_plate`: a 20 x 6 bar with a 3-radius cylinder on
    // each end. The cylinder at x = 40 keeps the half `x > 40`, so its seam at
    // `(43, 15)` is in the middle of the kept half. FreeCAD 1.1 builds the same
    // recipe and measures the same volume and area (the 50-part bench holds
    // them too).
    let plate = make_box(Vec3::new(60.0, 30.0, 4.0), Vec3::ZERO).unwrap();
    let bar = make_box(Vec3::new(20.0, 6.0, 8.0), Vec3::new(20.0, 12.0, -2.0)).unwrap();
    let left = make_cylinder(3.0, 8.0, Vec3::new(20.0, 15.0, -2.0), Vec3::Z).unwrap();
    let right = make_cylinder(3.0, 8.0, Vec3::new(40.0, 15.0, -2.0), Vec3::Z).unwrap();
    let slot = boolean(BooleanOp::Fuse, &bar, &[left, right]).unwrap();
    let shape = boolean(BooleanOp::Cut, &plate, &[slot]).unwrap();
    assert_eq!(shape.solid_count(), 1);
    validate(&shape).unwrap_or_else(|error| panic!("the slotted plate is invalid: {error}"));

    let volume = 6606.902664470768;
    let area = 4258.849555921539;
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

    // Six block faces, the two sides of the slot bar, two half cylinders and
    // the plate top and bottom: ten in all, which is OCCT's count as well.
    assert_eq!(shape.faces().len(), 10, "face count");
    let cylinders: Vec<_> = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
        .collect();
    assert_eq!(
        cylinders.len(),
        2,
        "one face per end of the slot, not two for the end whose seam is inside"
    );
    assert!(
        !has_edge_on_line(&shape, Vec3::new(43.0, 15.0, 0.0), Vec3::Z),
        "the right cylinder's chart seam must not be an edge"
    );
    assert_eq!(
        unused_topology(&shape),
        (0, 0),
        "the dropped seam edge must not stay in the shape as free geometry"
    );
}
