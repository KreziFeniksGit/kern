//! A blend on a straight edge that a fuse split into collinear pieces at a bare
//! vertex inside the two side faces.
//!
//! A block fused with a slab and a small triangular prism keeps one boundary
//! line split into a 68 mm piece and a 6 mm piece at a vertex where only the
//! two side faces meet. OCCT propagates any blend of either piece over the
//! whole 74 mm line. For a constant fillet or chamfer that is a uniform strip;
//! for a two-radius fillet the 6 mm extension stays at the selected piece's
//! end radius, and the radius law on the 68 mm piece is the cubic OCCT builds
//! for a tangent chain (the start slope is clamped where it meets the
//! constant extension).
//!
//! The FreeCAD 1.1 references below are for the 68 mm edge with its first
//! parameter at the extension junction, so kernel radius 0.55 is at that
//! junction and radius2 1.0 at the free end.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, boolean, chamfer_edge, fillet_edge, fillet_edge_variable, make_box,
    make_prism, mass_properties, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn relative(actual: f64, expected: f64) -> f64 {
    (actual - expected).abs() / expected.abs().max(1.0)
}

/// The split-line fixture: the edge at x = 8, y = 0 runs from z = 0 to z = 74
/// but is two edges, 68 mm and 6 mm, meeting at z = 68.
fn split_line() -> Shape {
    let block = make_box(at(8.0, 23.0, 74.0), Vec3::ZERO).unwrap();
    let slab = make_box(at(72.0, 23.0, 6.0), at(-64.0, 0.0, 68.0)).unwrap();
    let prism = make_prism(
        &[at(0.0, 0.0, 68.0), at(-6.0, 0.0, 68.0), at(0.0, 0.0, 62.0)],
        at(0.0, 23.0, 0.0),
    )
    .unwrap();
    boolean(BooleanOp::Fuse, &block, &[slab, prism]).unwrap()
}

#[test]
fn the_fixture_leaves_the_line_split_at_a_bare_vertex() {
    let shape = split_line();
    let mut pieces: Vec<(f64, f64, f64)> = shape
        .edges()
        .iter()
        .filter_map(|edge| {
            let a = shape.vertex(edge.start).point;
            let b = shape.vertex(edge.end).point;
            (a.x == 8.0 && a.y == 0.0 && b.x == 8.0 && b.y == 0.0).then_some((
                a.distance(b),
                a.z.min(b.z),
                a.z.max(b.z),
            ))
        })
        .collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].0, 6.0);
    assert_eq!(pieces[1].0, 68.0);
}

#[test]
fn a_constant_fillet_on_a_split_line_rounds_the_whole_line() {
    let shape = split_line();
    let built = fillet_edge(&shape, 1.0, at(8.0, 0.0, 34.0)).unwrap();
    validate(&built).unwrap();
    let mass = mass_properties(&built).unwrap();
    // FreeCAD 1.1 fillet radius 1 on the 68 mm edge propagates over 74 mm.
    assert!(
        relative(mass.volume, 22846.119464091407) < 1e-10,
        "volume {}",
        mass.volume
    );
    assert!(
        relative(mass.area, 8590.971196117105) < 1e-10,
        "area {}",
        mass.area
    );
}

#[test]
fn a_chamfer_on_a_split_line_chamfers_the_whole_line() {
    let shape = split_line();
    let built = chamfer_edge(&shape, 1.0, at(8.0, 0.0, 34.0)).unwrap();
    validate(&built).unwrap();
    let mass = mass_properties(&built).unwrap();
    // FreeCAD 1.1 chamfer distance 1 on the 68 mm edge propagates over 74 mm.
    assert!(
        relative(mass.volume, 22825.0) < 1e-10,
        "volume {}",
        mass.volume
    );
    assert!(
        relative(mass.area, 8578.813275223096) < 1e-10,
        "area {}",
        mass.area
    );
}

#[test]
fn a_variable_fillet_on_a_split_line_matches_freecad() {
    let shape = split_line();
    let built = fillet_edge_variable(&shape, 0.55, 1.0, at(8.0, 0.0, 34.0)).unwrap();
    validate(&built).unwrap();
    let mass = mass_properties(&built).unwrap();
    // FreeCAD 1.1: radius 0.55 at the z = 68 junction (constant along the 6 mm
    // extension) to radius 1.0 at z = 0.
    assert!(
        relative(mass.volume, 22852.960741674586) < 1e-10,
        "volume {}",
        mass.volume
    );
    assert!(
        relative(mass.area, 8599.425238335836) < 1e-10,
        "area {}",
        mass.area
    );
}
