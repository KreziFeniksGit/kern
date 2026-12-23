//! Shells of a plate with round through-holes.
//!
//! A hole leaves a boss of material round itself in the hollow: its wall is the
//! hole surface, the cavity stops at `radius + thickness` from the hole's axis,
//! and the open end gets a ring between the two. The volume and area below are
//! closed forms, so a failure means the boss, its wall or its ring is wrong.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, Shape, ShapeError, boolean, make_box, make_cylinder, measure, shell_face,
    shell_faces,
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

/// A plate `width x depth x height` at `origin`, cut through by each
/// `(x, y, radius)` hole. The holes run the full height and overshoot it.
fn drilled_plate(
    width: f64,
    depth: f64,
    height: f64,
    origin: Vec3,
    holes: &[(f64, f64, f64)],
) -> Shape {
    let plate = make_box(at(width, depth, height), origin).unwrap();
    let tools: Vec<Shape> = holes
        .iter()
        .map(|&(x, y, radius)| {
            make_cylinder(radius, height + 2.0, at(x, y, origin.z - 1.0), Vec3::Z).unwrap()
        })
        .collect();
    boolean(BooleanOp::Cut, &plate, &tools).unwrap()
}

/// The volume and area of a drilled plate shelled from one end.
fn closed_forms(
    width: f64,
    depth: f64,
    height: f64,
    thickness: f64,
    holes: &[(f64, f64, f64)],
) -> (f64, f64) {
    let t = thickness;
    let outer = width * depth;
    let outer_perimeter = 2.0 * (width + depth);
    let inner = (width - 2.0 * t) * (depth - 2.0 * t);
    let inner_perimeter = 2.0 * ((width - 2.0 * t) + (depth - 2.0 * t));
    let hole_area: f64 = holes.iter().map(|&(_, _, r)| PI * r * r).sum();
    let hole_wall: f64 = holes.iter().map(|&(_, _, r)| 2.0 * PI * r * height).sum();
    let dilated_area: f64 = holes.iter().map(|&(_, _, r)| PI * (r + t) * (r + t)).sum();
    let dilated_wall: f64 = holes
        .iter()
        .map(|&(_, _, r)| 2.0 * PI * (r + t) * (height - t))
        .sum();
    let rim_holes: f64 = holes
        .iter()
        .map(|&(_, _, r)| PI * ((r + t) * (r + t) - r * r))
        .sum();
    let volume = outer * height - hole_area * height - (inner - dilated_area) * (height - t);
    let area = outer_perimeter * height
        + (outer - hole_area)
        + hole_wall
        + inner_perimeter * (height - t)
        + (inner - dilated_area)
        + dilated_wall
        + (outer - inner)
        + rim_holes;
    (volume, area)
}

/// The volume and area of a plate `width x depth x height` with round
/// through-holes of radius `r`, each widened into a counterbore of radius `big`
/// from `step` to the open high end, shelled inward by `t` from that end.
/// `step` is measured from the closed end, so a counterbore at the other end of
/// the plate uses `height - step` after turning the plate over.
fn counterbores_closed_forms(
    width: f64,
    depth: f64,
    height: f64,
    holes: &[(f64, f64, f64)],
    thickness: f64,
) -> (f64, f64) {
    let t = thickness;
    let outer = width * depth;
    let inner_w = width - 2.0 * t;
    let inner_d = depth - 2.0 * t;
    let inner = inner_w * inner_d;
    let inner_perimeter = 2.0 * (inner_w + inner_d);
    let mut solid = outer * height;
    let mut boss = 0.0;
    let mut hole_faces = 0.0;
    let mut narrow_walls = 0.0;
    let mut step_rings = 0.0;
    let mut tori = 0.0;
    let mut wide_walls = 0.0;
    let mut floor_holes = 0.0;
    let mut bottom_holes = 0.0;
    let mut top_rings = 0.0;
    for &(hole, big, step) in holes {
        let narrow = hole + t;
        let wide = big + t;
        solid -= PI * hole * hole * height + PI * (big * big - hole * hole) * (height - step);
        // The boss of material kept round the hole inside the hollow: the
        // narrow part below the offset step, the slab and quarter tube round
        // the step, and the wide part above it.
        boss += PI * narrow * narrow * (step - 2.0 * t)
            + PI * big * big * t
            + PI * PI * big / 2.0
            + 2.0 * PI / 3.0
            + PI * wide * wide * (height - step);
        hole_faces += 2.0 * PI * hole * step
            + 2.0 * PI * big * (height - step)
            + PI * (big * big - hole * hole);
        narrow_walls += 2.0 * PI * narrow * (step - 2.0 * t);
        step_rings += PI * (big * big - narrow * narrow);
        tori += PI * PI * big * t + 2.0 * PI * t * t;
        wide_walls += 2.0 * PI * wide * (height - step);
        floor_holes += PI * narrow * narrow;
        bottom_holes += PI * hole * hole;
        top_rings += PI * (wide * wide - big * big);
    }
    let cavity = inner * (height - t) - boss;
    let volume = solid - cavity;
    let area = 2.0 * (width + depth) * height
        + (outer - bottom_holes)
        + inner_perimeter * (height - t)
        + (inner - floor_holes)
        + hole_faces
        + narrow_walls
        + step_rings
        + tori
        + wide_walls
        + (outer - inner + top_rings);
    (volume, area)
}

fn counterbore_closed_forms(
    width: f64,
    depth: f64,
    height: f64,
    hole: f64,
    big: f64,
    step: f64,
    thickness: f64,
) -> (f64, f64) {
    counterbores_closed_forms(width, depth, height, &[(hole, big, step)], thickness)
}

fn check_counterbore(open_hi: bool) -> Shape {
    let plate = make_box(at(30.0, 20.0, 8.0), Vec3::ZERO).unwrap();
    let through = make_cylinder(1.5, 10.0, at(15.0, 10.0, -1.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[through]).unwrap();
    let (z, near) = if open_hi {
        (6.0, at(5.0, 5.0, 8.0))
    } else {
        (-1.0, at(5.0, 5.0, 0.0))
    };
    let wide = make_cylinder(3.0, 3.0, at(15.0, 10.0, z), Vec3::Z).unwrap();
    let counterbored = boolean(BooleanOp::Cut, &drilled, &[wide]).unwrap();
    let shape = shell_face(&counterbored, 1.0, near).unwrap();
    let mass = measure(&shape).unwrap();
    let (volume, area) = counterbore_closed_forms(30.0, 20.0, 8.0, 1.5, 3.0, 6.0, 1.0);
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
    assert_eq!(shape.solids().len(), 1);
    shape
}

fn check_one_end(
    width: f64,
    depth: f64,
    height: f64,
    thickness: f64,
    holes: &[(f64, f64, f64)],
    near: Vec3,
) -> Shape {
    let plate = drilled_plate(width, depth, height, Vec3::ZERO, holes);
    let shape = shell_face(&plate, thickness, near).unwrap();
    let mass = measure(&shape).unwrap();
    let (volume, area) = closed_forms(width, depth, height, thickness, holes);
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
    assert_eq!(shape.solids().len(), 1);
    shape
}

#[test]
fn a_drilled_plate_shells_from_its_open_top() {
    let shape = check_one_end(
        30.0,
        20.0,
        8.0,
        1.0,
        &[(15.0, 10.0, 3.0)],
        at(5.0, 5.0, 8.0),
    );
    // Six outer faces (the top is gone), four inner walls, the boss wall, the
    // inner floor, four rim pieces and the ring round the hole.
    assert_eq!(shape.faces().len(), 6 + 4 + 1 + 1 + 4 + 1);
}

#[test]
fn a_drilled_plate_shells_from_its_open_bottom() {
    let shape = check_one_end(
        30.0,
        20.0,
        8.0,
        1.0,
        &[(15.0, 10.0, 3.0)],
        at(5.0, 5.0, 0.0),
    );
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_drilled_plate_with_a_thicker_wall_keeps_the_boss_exact() {
    check_one_end(
        30.0,
        20.0,
        8.0,
        2.0,
        &[(15.0, 10.0, 3.0)],
        at(5.0, 5.0, 8.0),
    );
}

#[test]
fn a_plate_with_two_holes_shells() {
    let shape = check_one_end(
        30.0,
        20.0,
        8.0,
        1.0,
        &[(10.0, 10.0, 2.0), (20.0, 10.0, 2.0)],
        at(5.0, 5.0, 8.0),
    );
    // Five copied faces and two hole walls, four inner walls, two boss walls,
    // the inner floor, four rim pieces and two rings.
    assert_eq!(shape.faces().len(), 7 + 4 + 2 + 1 + 4 + 2);
}

#[test]
fn a_drilled_plate_away_from_the_origin_shells_the_same() {
    // The same 30 x 20 x 8 plate and hole as the top-open test, moved, so the
    // shell must give the same volume and area.
    let plate = drilled_plate(30.0, 20.0, 8.0, at(5.0, -3.0, 2.0), &[(20.0, 7.0, 3.0)]);
    let shape = shell_face(&plate, 1.0, at(6.0, -2.0, 10.0)).unwrap();
    let mass = measure(&shape).unwrap();
    let (volume, area) = closed_forms(30.0, 20.0, 8.0, 1.0, &[(15.0, 10.0, 3.0)]);
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
}

#[test]
fn a_hole_too_close_to_the_side_refuses() {
    let plate = drilled_plate(20.0, 20.0, 8.0, Vec3::ZERO, &[(2.0, 10.0, 1.0)]);
    let error = shell_face(&plate, 1.0, at(10.0, 2.0, 8.0)).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { ref detail }
            if detail.contains("too close to the side")),
        "unexpected error: {error:?}"
    );
}

#[test]
fn two_holes_too_close_refuse() {
    let plate = drilled_plate(
        30.0,
        20.0,
        8.0,
        Vec3::ZERO,
        &[(10.0, 10.0, 2.0), (14.5, 10.0, 2.0)],
    );
    let error = shell_face(&plate, 1.0, at(5.0, 5.0, 8.0)).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { ref detail }
            if detail.contains("two holes")),
        "unexpected error: {error:?}"
    );
}

#[test]
fn a_slot_is_refused_by_name() {
    // A slot leaves a hole in the end face bounded by four lines: only a round
    // through-hole has an inner wall this shell knows how to stand on.
    let plate = make_box(at(30.0, 20.0, 8.0), Vec3::ZERO).unwrap();
    let slot = make_box(at(6.0, 4.0, 10.0), at(12.0, 8.0, -1.0)).unwrap();
    let slotted = boolean(BooleanOp::Cut, &plate, &[slot]).unwrap();
    let error = shell_face(&slotted, 1.0, at(2.0, 2.0, 8.0)).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "unexpected error: {error:?}"
    );
}

#[test]
fn a_through_hole_with_both_ends_open_refuses() {
    let plate = drilled_plate(30.0, 20.0, 8.0, Vec3::ZERO, &[(15.0, 10.0, 3.0)]);
    let error = shell_faces(&plate, 1.0, &[at(5.0, 5.0, 8.0), at(5.0, 5.0, 0.0)]).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { ref detail }
            if detail.contains("two separate solids")),
        "unexpected error: {error:?}"
    );
}

#[test]
fn a_counterbored_plate_shells_from_its_open_top() {
    let shape = check_counterbore(true);
    // Five copied side faces (the top is gone), four inner walls, the narrow
    // boss wall, the offset step, the torus, the wide boss wall, the inner
    // floor, four rim pieces, the top ring and the kept hole surfaces: the two
    // hole walls and the step annulus are exact surfaces of the hollow too.
    assert_eq!(shape.faces().len(), 5 + 4 + 1 + 1 + 1 + 1 + 1 + 4 + 1 + 3);
}

#[test]
fn a_counterbored_plate_shells_from_its_open_bottom() {
    check_counterbore(false);
}

#[test]
fn two_counterbores_with_different_steps_shell() {
    let plate = make_box(at(30.0, 20.0, 8.0), Vec3::ZERO).unwrap();
    let narrow = [
        make_cylinder(1.5, 10.0, at(10.0, 10.0, -1.0), Vec3::Z).unwrap(),
        make_cylinder(1.2, 10.0, at(20.0, 10.0, -1.0), Vec3::Z).unwrap(),
    ];
    let drilled = boolean(BooleanOp::Cut, &plate, &narrow).unwrap();
    let wide = [
        make_cylinder(3.0, 3.0, at(10.0, 10.0, 6.0), Vec3::Z).unwrap(),
        make_cylinder(2.5, 4.0, at(20.0, 10.0, 5.0), Vec3::Z).unwrap(),
    ];
    let counterbored = boolean(BooleanOp::Cut, &drilled, &wide).unwrap();
    let shape = shell_face(&counterbored, 1.0, at(2.0, 2.0, 8.0)).unwrap();
    let mass = measure(&shape).unwrap();
    let (volume, area) =
        counterbores_closed_forms(30.0, 20.0, 8.0, &[(1.5, 3.0, 6.0), (1.2, 2.5, 5.0)], 1.0);
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_counterbore_that_opens_at_the_closed_end_is_refused() {
    // The wide part is at the top but the top stays closed: the cavity would
    // have to wall round the step from the far side.
    let plate = make_box(at(30.0, 20.0, 8.0), Vec3::ZERO).unwrap();
    let through = make_cylinder(1.5, 10.0, at(15.0, 10.0, -1.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[through]).unwrap();
    let wide = make_cylinder(3.0, 3.0, at(15.0, 10.0, 6.0), Vec3::Z).unwrap();
    let counterbored = boolean(BooleanOp::Cut, &drilled, &[wide]).unwrap();
    let error = shell_face(&counterbored, 1.0, at(5.0, 5.0, 0.0)).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { ref detail }
            if detail.contains("opens at an end that stays closed")),
        "unexpected error: {error:?}"
    );
}

#[test]
fn a_counterbore_narrower_than_the_wall_is_refused() {
    // R = 2 is less than the boss radius r + t = 2.5, so the step leaves no
    // ring of material and there is no wall to stand the wide part on.
    let plate = make_box(at(30.0, 20.0, 8.0), Vec3::ZERO).unwrap();
    let through = make_cylinder(1.5, 10.0, at(15.0, 10.0, -1.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[through]).unwrap();
    let wide = make_cylinder(2.0, 3.0, at(15.0, 10.0, 6.0), Vec3::Z).unwrap();
    let counterbored = boolean(BooleanOp::Cut, &drilled, &[wide]).unwrap();
    let error = shell_face(&counterbored, 1.0, at(5.0, 5.0, 8.0)).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { ref detail }
            if detail.contains("thicker than its counterbore is wide")),
        "unexpected error: {error:?}"
    );
}

#[test]
fn a_blind_hole_plate_is_refused_by_name() {
    let plate = make_box(at(30.0, 20.0, 8.0), Vec3::ZERO).unwrap();
    let blind = make_cylinder(2.0, 5.0, at(15.0, 10.0, 4.0), Vec3::Z).unwrap();
    let drilled = boolean(BooleanOp::Cut, &plate, &[blind]).unwrap();
    let error = shell_face(&drilled, 1.0, at(2.0, 2.0, 8.0)).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { ref detail }
            if detail.contains("blind hole")),
        "unexpected error: {error:?}"
    );
}
