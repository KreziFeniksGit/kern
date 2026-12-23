//! A hollow pot: a cylinder with a rounded bottom, hollowed through the top.
//!
//! The outer profile is a flat bottom disk, a quarter torus (the fillet) and a
//! cylinder; the inner profile is the same meridian moved three millimetres
//! inward: a disk lifted to `z = 3`, a torus of minor radius `9` about the same
//! tube centre, and a cylinder of radius `52`. Every volume and area below is
//! that wall written out with Pappus' theorem and the corner pieces by hand, so
//! the test checks the shell against algebra and not against another copy of
//! the kernel.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceDomain, FaceSurface, ShapeError, boolean, fillet_edge, make_cylinder, measure,
    shell_face, validate,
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

/// Pappus' first moment `∫ r dA` of the corner that a quarter disk of `radius`
/// centred at `(inner, radius)` leaves behind inside its bounding square.
///
/// Writing `a = r - inner` and `b = radius - z`, the square is `0 <= a, b <=
/// radius` and the corner is the part outside `a² + b² <= radius²`; the quarter
/// disk contributes `radius³ / 3` to `∫ a dA` and `π radius² / 4` to the area.
fn corner_moment(inner: f64, radius: f64) -> f64 {
    if radius <= 0.0 {
        return 0.0;
    }
    let area = radius * radius - PI * radius * radius / 4.0;
    inner * area + radius * radius * radius / 6.0
}

/// The outer pot: a full cylinder less the corner its bottom rim rounding
/// takes away, by Pappus.
fn pot_volume(radius: f64, height: f64, inner: f64, round: f64) -> f64 {
    PI * radius * radius * height - 2.0 * PI * corner_moment(inner, round)
}

/// The cavity: the cylinder of the moved wall less the corner the moved
/// rounding leaves, both lifted one thickness off the floor.
fn cavity_volume(inner_radius: f64, height: f64, inner: f64, round: f64, thickness: f64) -> f64 {
    PI * inner_radius * inner_radius * (height - thickness)
        - 2.0 * PI * corner_moment(inner, round - thickness)
}

#[test]
fn a_rounded_pot_open_at_the_top_is_one_thickness_thick() {
    let (radius, height, round, t) = (55.0, 100.0, 12.0, 3.0);
    let inner = radius - round;
    let cylinder = make_cylinder(radius, height, Vec3::ZERO, Vec3::Z).unwrap();
    // The bottom rim circle, named away from its seam.
    let filleted =
        fillet_edge(&cylinder, round, at(29.716626822748, 46.280904164434, 0.0)).unwrap();
    let shell = shell_face(&filleted, t, at(0.0, 0.0, height)).unwrap();
    validate(&shell).unwrap_or_else(|error| panic!("the shell is not a valid solid: {error}"));

    let volume = pot_volume(radius, height, inner, round)
        - cavity_volume(radius - t, height, inner, round, t);

    // A torus band swept by an arc from `-π/2` to `0` has area
    // `2π ∫ (major + minor cos θ) minor dθ` = `2π (major minor π/2 + minor²)`.
    let outer_round = 2.0 * PI * (inner * round * (PI / 2.0) + round * round);
    let inner_round = 2.0 * PI * (inner * (round - t) * (PI / 2.0) + (round - t) * (round - t));
    let area = 2.0 * PI * inner * inner          // the two flat floors
        + outer_round
        + inner_round
        + 2.0 * PI * radius * (height - round)   // the two cylinder walls
        + 2.0 * PI * (radius - t) * (height - round)
        + PI * (radius * radius - (radius - t) * (radius - t));

    let mass = measure(&shell).unwrap();
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");

    // The wall is the two flat floors, two tori, two cylinders and the rim.
    assert_eq!(shell.faces().len(), 7);
    assert_eq!(
        shell
            .faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Torus(_)))
            .count(),
        2
    );
    assert_eq!(
        shell
            .faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
            .count(),
        2
    );
    assert!(
        shell
            .faces()
            .iter()
            .any(|face| matches!(face.domain, FaceDomain::Annulus { .. }))
    );
}

#[test]
fn a_hole_through_the_flat_floor_takes_its_exact_cylinder() {
    let (radius, height, round, t) = (55.0, 100.0, 12.0, 3.0);
    let cylinder = make_cylinder(radius, height, Vec3::ZERO, Vec3::Z).unwrap();
    let filleted =
        fillet_edge(&cylinder, round, at(29.716626822748, 46.280904164434, 0.0)).unwrap();
    let shell = shell_face(&filleted, t, at(0.0, 0.0, height)).unwrap();
    let before = measure(&shell).unwrap();

    let hole = make_cylinder(4.0, 8.0, at(25.0, 0.0, -2.0), Vec3::Z).unwrap();
    let cut = boolean(BooleanOp::Cut, &shell, &[hole]).unwrap();
    validate(&cut).unwrap_or_else(|error| panic!("the cut shell is not a valid solid: {error}"));
    let after = measure(&cut).unwrap();

    // The hole crosses the flat floor, which is exactly `t` thick, so it
    // removes a cylinder of that height and opens a wall of the same height.
    assert_close(before.volume - after.volume, PI * 16.0 * t, "volume taken");
    assert_close(
        after.area - before.area,
        2.0 * PI * 4.0 * t - 2.0 * PI * 16.0,
        "area change",
    );
}

#[test]
fn a_pot_thicker_than_its_rounding_is_a_clean_refusal() {
    let cylinder = make_cylinder(55.0, 100.0, Vec3::ZERO, Vec3::Z).unwrap();
    let filleted = fillet_edge(&cylinder, 12.0, at(29.716626822748, 46.280904164434, 0.0)).unwrap();
    let error = shell_face(&filleted, 12.0, at(0.0, 0.0, 100.0)).unwrap_err();
    assert!(
        matches!(
            error,
            ShapeError::InvalidParameter {
                name: "thickness",
                ..
            }
        ),
        "expected a thickness refusal, got {error}"
    );
}
