//! Shells of prisms whose end profile turns inward: the inner corner of a
//! reflex profile corner is a rounded arc of radius `thickness`, not a sharp
//! corner. The walls, the arc, its piece of the rim, and the inner floor must
//! all be exact.
//!
//! The profiles here are rectilinear, so the eroded profile has a closed form:
//! an inward offset of `t` shortens every convex corner by `t` on both sides
//! and rounds every reflex corner with a quarter arc of radius `t`. The area
//! and perimeter below follow from that, and the volume and area of the shell
//! follow from them, so a failure means the topology or the trim is wrong.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{Shape, make_prism, measure, shell_face, shell_faces};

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

/// The area, perimeter and corner counts of a simple rectilinear polygon.
/// `convex` plus `reflex` is its number of vertices; for a closed simple
/// polygon `convex - reflex` is four.
fn rectilinear(profile: &[(f64, f64)]) -> (f64, f64, usize, usize) {
    let n = profile.len();
    let mut area = 0.0;
    let mut perimeter = 0.0;
    for index in 0..n {
        let (x0, z0) = profile[index];
        let (x1, z1) = profile[(index + 1) % n];
        area += x0 * z1 - x1 * z0;
        perimeter += ((x1 - x0).powi(2) + (z1 - z0).powi(2)).sqrt();
    }
    let area = area.abs() / 2.0;
    // Walk the profile counter-clockwise whatever order it came in, so a left
    // turn is convex and a right turn is reflex.
    let mut signed = 0.0;
    for index in 0..n {
        let (x0, z0) = profile[index];
        let (x1, z1) = profile[(index + 1) % n];
        signed += x0 * z1 - x1 * z0;
    }
    let reverse = signed < 0.0;
    let point = |index: usize| {
        if reverse {
            profile[(n - index) % n]
        } else {
            profile[index]
        }
    };
    let mut convex = 0;
    let mut reflex = 0;
    for index in 0..n {
        let before = point((index + n - 1) % n);
        let here = point(index);
        let next = point((index + 1) % n);
        let ax = here.0 - before.0;
        let az = here.1 - before.1;
        let bx = next.0 - here.0;
        let bz = next.1 - here.1;
        let cross = ax * bz - az * bx;
        if cross > 0.0 {
            convex += 1;
        } else if cross < 0.0 {
            reflex += 1;
        }
    }
    (area, perimeter, convex, reflex)
}

/// The cavity the shell leaves: the profile eroded by `t`.
struct Inner {
    area: f64,
    perimeter: f64,
}

fn eroded(profile: &[(f64, f64)], t: f64) -> Inner {
    let (area, perimeter, convex, reflex) = rectilinear(profile);
    // Every corner's sharp offset shares `4 t^2` with the original polygon; a
    // reflex corner adds the square between its sharp offset corner and the
    // arc, less the quarter disk the arc cuts out.
    let area = area - perimeter * t + 4.0 * t * t + (reflex as f64) * (1.0 - PI / 4.0) * t * t;
    // Each convex corner shortens both its edges by `t`; each reflex corner
    // keeps its edges and adds a quarter arc.
    let perimeter = perimeter - 2.0 * (convex as f64) * t + (reflex as f64) * (PI / 2.0) * t;
    Inner { area, perimeter }
}

/// The profile in its own plane, extruded along `vector`.
fn solid(profile: &[(f64, f64)], vector: Vec3) -> Vec<Vec3> {
    if vector.z.abs() > vector.y.abs() {
        profile.iter().map(|&(x, z)| at(x, z, 0.0)).collect()
    } else {
        profile.iter().map(|&(x, z)| at(x, 0.0, z)).collect()
    }
}

/// Shell a prism open at the far end of `vector` and check the closed form.
fn check_one_end(profile: &[(f64, f64)], vector: Vec3, thickness: f64, near: Vec3) -> Shape {
    let height = vector.norm();
    let (area, perimeter, ..) = rectilinear(profile);
    let inner = eroded(profile, thickness);
    let closed = height - thickness;
    assert!(closed > 0.0);
    let prism = make_prism(&solid(profile, vector), vector).unwrap();
    let shape = shell_face(&prism, thickness, near).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, area * height - inner.area * closed, "volume");
    let want_area = perimeter * height + 2.0 * area + inner.perimeter * closed;
    assert_close(mass.area, want_area, "area");
    assert_eq!(shape.solids().len(), 1);
    shape
}

const L: [(f64, f64); 6] = [
    (0.0, 0.0),
    (20.0, 0.0),
    (20.0, 8.0),
    (8.0, 8.0),
    (8.0, 16.0),
    (0.0, 16.0),
];

const U: [(f64, f64); 8] = [
    (0.0, 0.0),
    (30.0, 0.0),
    (30.0, 20.0),
    (27.0, 20.0),
    (27.0, 3.0),
    (3.0, 3.0),
    (3.0, 20.0),
    (0.0, 20.0),
];

const PLUS: [(f64, f64); 12] = [
    (2.0, 0.0),
    (6.0, 0.0),
    (6.0, 2.0),
    (8.0, 2.0),
    (8.0, 6.0),
    (6.0, 6.0),
    (6.0, 8.0),
    (2.0, 8.0),
    (2.0, 6.0),
    (0.0, 6.0),
    (0.0, 2.0),
    (2.0, 2.0),
];

#[test]
fn an_l_bracket_shells_from_its_open_top() {
    check_one_end(&L, at(0.0, 12.0, 0.0), 1.0, at(4.0, 12.0, 12.0));
}

#[test]
fn an_l_bracket_shells_from_its_open_bottom() {
    check_one_end(&L, at(0.0, 12.0, 0.0), 1.0, at(4.0, 0.0, 12.0));
}

#[test]
fn an_l_bracket_open_at_both_ends_is_a_sleeve() {
    let height = 12.0;
    let thickness = 1.0;
    let (area, perimeter, ..) = rectilinear(&L);
    let inner = eroded(&L, thickness);
    let prism = make_prism(&solid(&L, at(0.0, height, 0.0)), at(0.0, height, 0.0)).unwrap();
    let shape = shell_faces(
        &prism,
        thickness,
        &[at(4.0, height, 12.0), at(4.0, 0.0, 12.0)],
    )
    .unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, (area - inner.area) * height, "volume");
    assert_close(
        mass.area,
        perimeter * height + inner.perimeter * height + 2.0 * (area - inner.area),
        "area",
    );
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn an_l_bracket_with_a_thicker_wall_keeps_the_arc_exact() {
    // t = 2 leaves arms 8 wide with a 4-wide cavity, so the quadratic term of
    // the eroded area is not negligible.
    check_one_end(&L, at(0.0, 12.0, 0.0), 2.0, at(4.0, 12.0, 12.0));
}

#[test]
fn a_u_channel_shells_from_its_open_top() {
    check_one_end(&U, at(0.0, 8.0, 0.0), 1.0, at(15.0, 8.0, 1.0));
}

#[test]
fn a_u_channel_open_at_both_ends_is_a_sleeve() {
    let height = 8.0;
    let thickness = 1.0;
    let (area, perimeter, ..) = rectilinear(&U);
    let inner = eroded(&U, thickness);
    let prism = make_prism(&solid(&U, at(0.0, height, 0.0)), at(0.0, height, 0.0)).unwrap();
    let shape = shell_faces(
        &prism,
        thickness,
        &[at(15.0, height, 1.0), at(15.0, 0.0, 1.0)],
    )
    .unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, (area - inner.area) * height, "volume");
    assert_close(
        mass.area,
        perimeter * height + inner.perimeter * height + 2.0 * (area - inner.area),
        "area",
    );
    assert_eq!(shape.solids().len(), 1);
}

#[test]
fn a_plus_profile_with_four_reflex_corners_shells() {
    check_one_end(&PLUS, at(0.0, 5.0, 0.0), 1.0, at(4.0, 5.0, 4.0));
}

#[test]
fn an_l_profile_extruded_along_z_shells_the_same() {
    check_one_end(&L, at(0.0, 0.0, 12.0), 1.0, at(4.0, 12.0, 12.0));
}

#[test]
fn a_wall_thicker_than_half_the_arm_refuses() {
    // The u channel's arms are three wide; a wall of two eats them whole, so
    // the erosion has no inner profile to stand on and must refuse.
    let prism = make_prism(&solid(&U, at(0.0, 8.0, 0.0)), at(0.0, 8.0, 0.0)).unwrap();
    assert!(shell_face(&prism, 2.0, at(15.0, 8.0, 1.0)).is_err());
}
