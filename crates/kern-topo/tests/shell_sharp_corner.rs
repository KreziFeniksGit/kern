//! Phase-10 gate: shelling a prism whose moved lines meet at a sharp corner.
//!
//! Moving an end-profile line inward by the wall thickness keeps it a line, but
//! two moved lines meet at a point the profile never had: the inner corner is
//! sharp, exactly the erosion of the profile. A corner rounded by less than the
//! wall is eaten whole, and its piece of the rim runs from the old arc to that
//! same sharp corner. Every number here is a closed form.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{fillet_edge, make_box, measure, shell_face, validate};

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

#[test]
fn a_wall_thicker_than_one_fillet_leaves_a_sharp_inner_corner() {
    // 20 x 20 x 10, one vertical edge rounded by 1, then hollowed by 2 and
    // opened at the top. The 1 mm rounding has no radius left after the 2 mm
    // wall, so the inner profile is simply 16 x 16: the moved lines meet at
    // the four sharp corners.
    let box_ = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    let rounded = fillet_edge(&box_, 1.0, at(0.0, 0.0, 5.0)).unwrap();
    let shell = shell_face(&rounded, 2.0, at(10.0, 10.0, 10.0)).unwrap();
    validate(&shell).unwrap();
    let mass = measure(&shell).unwrap();

    // Outer profile: 400 less the corner piece 1 - pi/4. The cavity is the
    // 16 x 16 square from z = 2 to the open top.
    let outer_area = 400.0 - 1.0 + PI / 4.0;
    let volume = outer_area * 10.0 - 16.0 * 16.0 * 8.0;
    assert_close(mass.volume, volume, "volume");

    // Outer surface kept (no top) = 1578 + 5.5 pi - top; four inner walls of
    // 16 x 8, the inner floor, and the rim between the two profiles.
    let kept_outer = 1578.0 + 5.5 * PI - (399.0 + PI / 4.0);
    let area = kept_outer + 4.0 * 16.0 * 8.0 + 16.0 * 16.0 + (outer_area - 256.0);
    assert_close(mass.area, area, "area");

    // Two caps (one open), five outer sides, four inner walls, the inner floor
    // and five rim pieces (four over the lines, one over the eaten arc).
    assert_eq!(shell.faces().len(), 16);
    assert_eq!(shell.solids().len(), 1);
}

#[test]
fn walls_thicker_than_four_fillets_leave_a_square_cavity() {
    // The same box rounded on every vertical edge by 1, hollowed by 2: all four
    // arcs are eaten and the cavity is the 16 x 16 square.
    let mut rounded = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
    for corner in [
        at(0.0, 0.0, 5.0),
        at(20.0, 0.0, 5.0),
        at(20.0, 20.0, 5.0),
        at(0.0, 20.0, 5.0),
    ] {
        rounded = fillet_edge(&rounded, 1.0, corner).unwrap();
    }
    let shell = shell_face(&rounded, 2.0, at(10.0, 10.0, 10.0)).unwrap();
    validate(&shell).unwrap();
    let mass = measure(&shell).unwrap();

    let outer_area = 400.0 - 4.0 * (1.0 - PI / 4.0);
    let volume = outer_area * 10.0 - 16.0 * 16.0 * 8.0;
    assert_close(mass.volume, volume, "volume");

    let kept_outer = 1512.0 + 22.0 * PI - outer_area;
    let area = kept_outer + 4.0 * 16.0 * 8.0 + 16.0 * 16.0 + (outer_area - 256.0);
    assert_close(mass.area, area, "area");

    // Nine kept outer faces (ten with four rounds, less the open top), four
    // inner walls, the floor and eight rim pieces.
    assert_eq!(shell.faces().len(), 22);
    assert_eq!(shell.solids().len(), 1);
}
