//! A hollow cone, checked against the closed forms of its two frustums.
//!
//! The inner surface of a cone shell is the cone's parallel surface at the
//! wall thickness, so it is an exact cone of the same half angle whose radius
//! at one axial position is `t / cos(half angle)` smaller. Every volume and area
//! below is the outer frustum less/plus that inner one, written out, so the test
//! checks the shell against algebra and not against another copy of the code.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceDomain, FaceSurface, ShapeError, boolean, make_cone, make_cylinder, measure,
    shell_face, shell_faces, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn frustum_volume(r1: f64, r2: f64, height: f64) -> f64 {
    PI * height / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

fn frustum_lateral(r1: f64, r2: f64, height: f64) -> f64 {
    PI * (r1 + r2) * (height * height + (r2 - r1) * (r2 - r1)).sqrt()
}

fn assert_close(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

/// Eight-point Gauss-Legendre nodes and weights on `[-1, 1]`.
const GAUSS_8: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
];

/// `∫_{-a}^{a} 2 √(radius² - y²) dy` with `a = min(half, radius)`: the area of
/// the part of a disc of `radius` inside the strip `|y| ≤ half`.
fn chord_area(radius: f64, half: f64) -> f64 {
    if radius <= 0.0 || half <= 0.0 {
        return 0.0;
    }
    let a = half.min(radius);
    2.0 * (a * (radius * radius - a * a).max(0.0).sqrt() + radius * radius * (a / radius).asin())
}

/// Volume the cylinder `(radius, at height z0 along x)` takes out of a cone
/// shell open at the top, both sides of the axis.
///
/// At height `z` the cone is a disc of radius `R(z)` and the cylinder's
/// cross-section is the strip `|y| ≤ √(r² - (z - z0)²)`, so the intersection is
/// `chord_area(R(z), strip)`. The cavity is the inner cone from `t` to the top,
/// and the wall is the outer cone less it. The integral is written in
/// `z = z0 + r sin φ`, which makes the strip's ends smooth, and taken with a
/// composite Gauss rule: it does not use the kernel's mass code.
fn cylinder_takes(r1: f64, r2: f64, height: f64, thickness: f64, radius: f64, z0: f64) -> f64 {
    let slant = (height * height + (r2 - r1) * (r2 - r1)).sqrt();
    let inward = thickness * slant / height;
    let slope = (r2 - r1) / height;
    let outer = |z: f64| r1 + slope * z;
    let inner = |z: f64| r1 - inward + slope * z;
    const PANELS: usize = 2000;
    let step = PI / PANELS as f64;
    let mut total = 0.0;
    for panel in 0..PANELS {
        let a = -0.5 * PI + panel as f64 * step;
        let b = a + step;
        let half = 0.5 * (b - a);
        let middle = 0.5 * (a + b);
        for &(node, weight) in &GAUSS_8 {
            let phi = middle + half * node;
            let z = z0 + radius * phi.sin();
            let strip = radius * phi.cos();
            let dz = radius * phi.cos();
            let cavity = if z >= thickness { inner(z) } else { 0.0 };
            let cell = chord_area(outer(z), strip) - chord_area(cavity, strip);
            total += weight * half * cell * dz;
        }
    }
    total
}

#[test]
fn a_cone_open_at_the_top_is_one_thickness_thick() {
    let (r1, r2, height, t) = (40.0, 55.0, 90.0, 2.5);
    let cone = make_cone(r1, r2, height, Vec3::ZERO, Vec3::Z).unwrap();
    let shell = shell_face(&cone, t, at(0.0, 0.0, height)).unwrap();
    validate(&shell).unwrap_or_else(|error| panic!("the shell is not a valid solid: {error}"));

    let slant = (height * height + (r2 - r1) * (r2 - r1)).sqrt();
    let inward = t * slant / height;
    let slope = (r2 - r1) / height;
    let r_low = r1 - inward + slope * t;
    let r_high = r2 - inward;

    let volume = frustum_volume(r1, r2, height) - frustum_volume(r_low, r_high, height - t);
    let area = frustum_lateral(r1, r2, height)   // outer wall
        + PI * r1 * r1                            // bottom
        + PI * (r_low + r_high) * (slant - t * slant / height) // inner wall
        + PI * r_low * r_low                      // floor
        + PI * (r2 * r2 - r_high * r_high); // rim
    let mass = measure(&shell).unwrap();
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");

    // The wall is one inner cone, one rim, and the outer bottom and side.
    assert_eq!(shell.faces().len(), 5);
    assert_eq!(
        shell
            .faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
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
fn a_cone_open_at_both_ends_has_a_rim_at_each() {
    let (r1, r2, height, t) = (70.0, 25.0, 90.0, 2.0);
    let cone = make_cone(r1, r2, height, Vec3::ZERO, Vec3::Z).unwrap();
    let shell = shell_faces(&cone, t, &[at(10.0, 10.0, 0.0), at(5.0, 5.0, height)]).unwrap();
    validate(&shell).unwrap_or_else(|error| panic!("the shell is not a valid solid: {error}"));

    let slant = (height * height + (r2 - r1) * (r2 - r1)).sqrt();
    let inward = t * slant / height;
    let inner_low = r1 - inward;
    let inner_high = r2 - inward;

    let volume = frustum_volume(r1, r2, height) - frustum_volume(inner_low, inner_high, height);
    let area = frustum_lateral(r1, r2, height)
        + frustum_lateral(inner_low, inner_high, height)
        + PI * (r1 * r1 - inner_low * inner_low)
        + PI * (r2 * r2 - inner_high * inner_high);
    let mass = measure(&shell).unwrap();
    assert_close(mass.volume, volume, "volume");
    assert_close(mass.area, area, "area");
    assert_eq!(shell.faces().len(), 4);
}

#[test]
fn a_cone_shell_too_thick_is_a_clean_refusal() {
    let cone = make_cone(5.0, 20.0, 10.0, Vec3::ZERO, Vec3::Z).unwrap();
    let error = shell_face(&cone, 5.0, at(0.0, 0.0, 10.0)).unwrap_err();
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

#[test]
fn a_cylinder_through_the_wall_takes_exactly_its_volume() {
    let (r1, r2, height, t) = (40.0, 55.0, 90.0, 2.5);
    let cone = make_cone(r1, r2, height, Vec3::ZERO, Vec3::Z).unwrap();
    let shell = shell_face(&cone, t, at(0.0, 0.0, height)).unwrap();
    let cylinder = make_cylinder(5.0, 200.0, at(-100.0, 0.0, 45.0), Vec3::X).unwrap();
    let cut = boolean(BooleanOp::Cut, &shell, &[cylinder]).unwrap();
    validate(&cut).unwrap_or_else(|error| panic!("the cut shell is not a valid solid: {error}"));

    let before = measure(&shell).unwrap();
    let after = measure(&cut).unwrap();
    let taken = cylinder_takes(r1, r2, height, t, 5.0, 45.0);
    let error = ((after.volume - (before.volume - taken)) / before.volume).abs();
    assert!(
        error <= 1e-7,
        "volume after the cut: got {:.9}, want {:.9} (shell {:.9} less the cylinder's {:.9}), \
         relative error {error:.2e}",
        after.volume,
        before.volume - taken,
        before.volume,
        taken
    );
    // The cut opens a hole in the outer wall and one in the inner wall, and
    // the two hole loops join them.
    assert!(
        cut.faces().len() >= shell.faces().len(),
        "the cut removed faces instead of adding the hole walls"
    );
}
