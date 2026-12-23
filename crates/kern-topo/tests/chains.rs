//! Phase-10 gate: an operation's output is usable as a boolean operand.
//!
//! A fillet, chamfer or shell result carries `SolidClass::General`: there is no
//! closed formula for "is this point inside". The boolean therefore answers
//! membership by ray casting the operands' exact faces (`classify::inside_shape`)
//! and takes the surfaces it splits from those faces (`csg::build_operands`).
//!
//! Every number here is a closed form computed by hand from the primitives, so
//! a failure means the topology or the trim is wrong, not that a tolerance
//! drifted. `measure` integrates exact trimmed faces, so the reading matches
//! the closed form to round-off.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, ShapeError, boolean, chamfer_edge, fillet_edge, fillet_edges, make_box,
    make_cylinder, measure, shell_face,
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

/// A 60 x 40 x 4 plate with all four vertical edges rounded by r = 5.
fn rounded_plate() -> Shape {
    let mut shape = make_box(at(60.0, 40.0, 4.0), Vec3::ZERO).unwrap();
    for corner in [
        at(0.0, 0.0, 2.0),
        at(60.0, 0.0, 2.0),
        at(60.0, 40.0, 2.0),
        at(0.0, 40.0, 2.0),
    ] {
        shape = fillet_edge(&shape, 5.0, corner).unwrap();
    }
    shape
}

#[test]
fn two_holes_cut_into_a_filleted_plate_have_the_exact_volume() {
    let plate = rounded_plate();
    let one = make_cylinder(2.0, 10.0, at(8.0, 8.0, -3.0), at(0.0, 0.0, 1.0)).unwrap();
    let two = make_cylinder(2.0, 10.0, at(52.0, 32.0, -3.0), at(0.0, 0.0, 1.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[one, two]).unwrap();
    let mass = measure(&cut).unwrap();
    // Plate 60 x 40 x 4, less the four corner prisms r^2 (1 - pi/4) x 4 high,
    // less two bores pi r^2 h = 16 pi each.
    let volume = 9600.0 - (4.0 - PI) * 100.0 - 32.0 * PI;
    assert_close(mass.volume, volume, "volume");
    // 5600 of box surface, less two r x 4 strips a corner and the four corner
    // caps on top and bottom, plus a quarter cylinder a corner, plus the two
    // bore walls (2 pi r h = 16 pi each) less their four end discs.
    let area = 5240.0 + 106.0 * PI;
    assert_close(mass.area, area, "area");
    assert_eq!(cut.solids().len(), 1);
}

#[test]
fn a_hole_cut_through_a_shell_wall_has_the_exact_volume() {
    let shell = shell_face(
        &make_box(at(80.0, 50.0, 30.0), Vec3::ZERO).unwrap(),
        2.0,
        at(40.0, 25.0, 30.0),
    )
    .unwrap();
    // One bore r = 4 along +X has to cross the x = 0 wall only, so it removes
    // pi r^2 t = 32 pi of the two-millimetre wall and nothing of the cavity.
    let bore = make_cylinder(4.0, 10.0, at(-5.0, 25.0, 15.0), at(1.0, 0.0, 0.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &shell, &[bore]).unwrap();
    let mass = measure(&cut).unwrap();
    // Box 80 x 50 x 30, less the cavity 76 x 46 x 28 (open top).
    let volume = 22112.0 - 32.0 * PI;
    assert_close(mass.volume, volume, "volume");
    assert_eq!(cut.solids().len(), 1);
}

#[test]
fn a_fillet_after_a_shell_is_built() {
    let shell = shell_face(
        &make_box(at(40.0, 30.0, 20.0), Vec3::ZERO).unwrap(),
        2.0,
        at(20.0, 15.0, 20.0),
    )
    .unwrap();
    let filleted = fillet_edge(&shell, 3.0, at(0.0, 0.0, 10.0)).unwrap();
    let mass = measure(&filleted).unwrap();
    // Cup 24000 - 36 x 26 x 18, less the corner prism r^2 (1 - pi/4) x 20 high.
    // The radius is larger than the wall, but the removed corner lies entirely
    // in the two-millimetre wall, so no cavity is opened.
    let volume = 7152.0 - 9.0 * (1.0 - PI / 4.0) * 20.0;
    assert_close(mass.volume, volume, "volume");
    assert_eq!(filleted.solids().len(), 1);
}

#[test]
fn a_fillet_after_a_fillet_is_built() {
    let once = fillet_edge(
        &make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap(),
        2.0,
        at(0.0, 0.0, 5.0),
    )
    .unwrap();
    let twice = fillet_edge(&once, 2.0, at(40.0, 0.0, 5.0)).unwrap();
    let mass = measure(&twice).unwrap();
    // Two untouched corners of the 40 x 30 x 10 box, each losing
    // r^2 (1 - pi/4) x 10.
    let volume = 12000.0 - 2.0 * 4.0 * (1.0 - PI / 4.0) * 10.0;
    assert_close(mass.volume, volume, "volume");
    assert_eq!(twice.solids().len(), 1);
}

#[test]
fn a_shell_after_a_cut_builds_the_drilled_plate() {
    let plate = make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap();
    let bore = make_cylinder(2.0, 20.0, at(10.0, 10.0, -5.0), at(0.0, 0.0, 1.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[bore]).unwrap();
    let shell = shell_face(&cut, 1.0, at(20.0, 15.0, 10.0)).unwrap();
    let mass = measure(&shell).unwrap();
    // The cavity is 38 x 28 less the ring out to r + t = 3, over the 9 high it
    // keeps; the bore itself still runs the full 10.
    let volume = 12000.0 - 40.0 * PI - (38.0 * 28.0 - 9.0 * PI) * 9.0;
    assert_close(mass.volume, volume, "volume");
    assert_eq!(shell.solids().len(), 1);
}

#[test]
fn a_shell_after_cut_with_a_slot_is_refused_and_says_why() {
    let plate = make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap();
    let slot = make_box(at(6.0, 4.0, 20.0), at(15.0, 13.0, -5.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &plate, &[slot]).unwrap();
    // A slot leaves a hole in the end face bounded by four lines. Only a round
    // through-hole has a boss this shell knows how to build, and a silent
    // hollow would be a wrong shape, so the refusal is the honest answer.
    let refused = shell_face(&cut, 1.0, at(20.0, 15.0, 10.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("bounded by several edges") && detail.contains("inner wall"),
        "{detail}"
    );
}

#[test]
fn a_blend_after_a_fuse_reaches_the_untouched_corner() {
    // The boss's bottom plane crosses the plate's corner edge, but the fuse's
    // faces are merged, so the corner is still one straight edge between two
    // end faces and the chamfer builds. Before the merge this was refused.
    let plate = make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap();
    let boss = make_box(at(10.0, 10.0, 8.0), at(10.0, 10.0, 8.0)).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let chamfered = chamfer_edge(&fused, 1.0, at(0.0, 0.0, 5.0)).unwrap();
    let mass = measure(&chamfered).unwrap();
    // Plate and boss less the 10 x 10 x 2 they share, less the corner prism.
    let volume = 12000.0 + 800.0 - 200.0 - 0.5 * 1.0 * 1.0 * 10.0;
    assert_close(mass.volume, volume, "volume");
    assert_eq!(chamfered.solids().len(), 1);
}

#[test]
fn a_refused_blend_names_the_edge_and_why() {
    // A concave rim rounding and a convex rounding on the boss's vertical edge
    // meet at the corner (10, 10, 10), where one blend's cap arc ends on a face
    // the other blend does not share; OCCT closes that with a B-spline blend
    // surface, which is not built. The refusal has to name the edge and say
    // why the two blends cannot meet.
    let plate = make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap();
    let boss = make_box(at(10.0, 10.0, 8.0), at(10.0, 10.0, 8.0)).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let refused = fillet_edges(&fused, 1.0, &[at(10.0, 15.0, 10.0), at(10.0, 10.0, 13.0)]);
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("(10.000, 10.000, 11.000)")
            && detail.contains("(10.000, 10.000, 16.000)")
            && detail.contains("line of tangency"),
        "{detail}"
    );
}

#[test]
fn a_blend_that_runs_into_a_groove_names_the_edge_and_the_groove() {
    // A groove parallel to the edge cuts the face beside it, leaving a 0.14 mm
    // strip. The rounding's tangent point falls in the groove, so ending the
    // blend there needs a patch this kernel does not build. This used to be
    // reported as FILLET_TOO_LARGE with no edge named (BUG 7).
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cylinder(3.4, 22.0, at(3.5, -1.0, 9.5), at(0.0, 1.0, 0.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &block, &[groove]).unwrap();
    let refused = fillet_edge(&cut, 1.0, at(0.0, 10.0, 10.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("(0.000, 0.000, 10.000)")
            && detail.contains("run past the end")
            && detail.contains("cylinder"),
        "{detail}"
    );

    // A radius larger than the whole block is still a size refusal, not a
    // missing blend shape: no curved face cuts that corner.
    let too_big = fillet_edge(&block, 12.0, at(0.0, 10.0, 10.0));
    let Err(ShapeError::InvalidParameter { name, .. }) = too_big else {
        panic!("{too_big:?}");
    };
    assert_eq!(name, "radius");
}

#[test]
fn a_blend_that_ends_on_a_groove_wall_names_the_edge_and_the_wall() {
    // A round groove crosses the top corner of the block, so the top edge ends
    // on the groove's cylinder. The cylinder crosses the corner instead of
    // running tangentially into a face beside the edge, so this is a missing
    // blend shape, not a radius that is too large; it used to be reported as
    // FILLET_TOO_LARGE without an edge (BUG 7).
    let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let groove = make_cylinder(1.5, 30.0, at(10.0, -5.0, 9.0), at(0.0, 1.0, 0.0)).unwrap();
    let cut = boolean(BooleanOp::Cut, &block, &[groove]).unwrap();
    let refused = fillet_edge(&cut, 1.0, at(4.0, 0.0, 10.0));
    let Err(ShapeError::UnsupportedFeature { detail }) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        detail.contains("edge from (0.000, 0.000, 10.000)")
            && detail.contains("cuts across the corner")
            && detail.contains("cylinder"),
        "{detail}"
    );
}

#[test]
fn a_concave_chamfer_fills_the_corner_between_a_boss_and_a_plate() {
    // The corner where the boss wall meets the plate's top face is concave:
    // the chamfer adds material there instead of cutting it away. The flat
    // spans 1 mm into each face, and its triangular cross-section adds
    // `10 * 1 / 2` over the 10 mm edge: `V = 12600 + 5`.
    // The fused shape's area is 4040 (plate 3800 less the 10 x 10 footprint,
    // plus the boss top 100 and its four walls `2(10 x 6) + 2(10 x 6)`); the
    // blend takes a `1 x 10` strip from each of the two faces beside the edge,
    // adds the `10 sqrt 2` flat, and a `1/2` triangle on each end face.
    let plate = make_box(at(40.0, 30.0, 10.0), Vec3::ZERO).unwrap();
    let boss = make_box(at(10.0, 10.0, 8.0), at(10.0, 10.0, 8.0)).unwrap();
    let fused = boolean(BooleanOp::Fuse, &plate, &[boss]).unwrap();
    let chamfered = chamfer_edge(&fused, 1.0, at(10.0, 15.0, 10.0)).unwrap();
    let mass = measure(&chamfered).unwrap();
    assert_close(mass.volume, 12605.0, "volume");
    assert_close(
        mass.area,
        4040.0 - 20.0 + 10.0 * 2.0_f64.sqrt() + 1.0,
        "area",
    );
    assert_eq!(chamfered.solids().len(), 1);
}
