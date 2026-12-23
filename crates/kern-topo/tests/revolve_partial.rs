//! Revolving a profile through less than a full turn.
//!
//! A partial revolve is the same sweep of the profile, closed by two plane
//! copies of it at the start and the end angle. The straight segments still
//! make planes, cylinders and cones, but their angular windows are narrower
//! than a turn, so every circle is an arc and a horizontal segment makes a
//! plane sector rather than a whole annulus. The two ends are faces of their
//! own, and the solid is valid only when every arc, radial side and seam is
//! shared by the right pair of faces.
//!
//! The mass is checked against closed forms. A profile band `[r0, r1] x
//! [z0, z1]` revolved through `t` has volume `t (r1^2 - r0^2) (z1 - z0) / 2`,
//! area `t (z1 - z0) (r1 + r0) + t (r1^2 - r0^2) + 2 (r1 - r0) (z1 - z0)` (the
//! outer and inner cylinder, the two plane sectors and the two caps), and its
//! centroid is `sin(t) / t` and `(1 - cos(t)) / t` times the area moment of the
//! band about the axis.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{ShapeError, make_revolve, measure, validate};

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want} (off by {})",
        (got - want).abs()
    );
}

/// The rectangle `[inner, outer] x [low, high]` in the plane `y = plane`, with
/// the axis through `at` along Z.
fn band_polygon(inner: f64, outer: f64, low: f64, high: f64, at: Vec3) -> Vec<Vec3> {
    let corner = |radius: f64, height: f64| Vec3::new(at.x + radius, at.y, at.z + height);
    vec![
        corner(inner, low),
        corner(outer, low),
        corner(outer, high),
        corner(inner, high),
    ]
}

#[test]
fn a_band_revolved_through_a_quarter_turn_matches_the_closed_form() {
    let at = Vec3::new(1.0, 2.0, -1.0);
    let (inner, outer) = (5.0, 9.0);
    let (low, high) = (-2.0, 3.0);
    let angle = 135.0_f64.to_radians();
    let polygon = band_polygon(inner, outer, low, high, at);

    let shape = make_revolve(&polygon, at, Vec3::Z, 135.0).expect("the sector must build");
    validate(&shape).expect("the sector must be a valid closed solid");
    assert_eq!(shape.solid_count(), 1);

    let mass = measure(&shape).unwrap();

    let band_area = outer * outer - inner * inner;
    let height = high - low;
    let volume = 0.5 * angle * band_area * height;
    let area =
        angle * height * (inner + outer) + angle * band_area + 2.0 * (outer - inner) * height;
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    assert_close(mass.area, area, 1e-9 * area, "area");

    // The moment about the axis: `int r^2 dr = (r1^3 - r0^3) / 3` per angle.
    let moment = height * (outer.powi(3) - inner.powi(3)) / 3.0;
    let want = Vec3::new(
        at.x + moment * angle.sin() / volume,
        at.y + moment * (1.0 - angle.cos()) / volume,
        at.z + 0.5 * (low + high),
    );
    assert_close(mass.center.x, want.x, 1e-9 * want.norm(), "centre x");
    assert_close(mass.center.y, want.y, 1e-9 * want.norm(), "centre y");
    assert_close(mass.center.z, want.z, 1e-9 * want.norm(), "centre z");
}

#[test]
fn a_profile_touching_the_axis_makes_a_cone_sector() {
    // A right triangle revolved through 200 degrees: a cone whose apex and base
    // centre sit on the axis, with a pie-slice of each end as its caps.
    let at = Vec3::new(-3.0, 4.0, 2.0);
    let (radius, height) = (7.0, 11.0);
    let angle = 200.0_f64.to_radians();
    let polygon = vec![
        Vec3::new(at.x, at.y, at.z),
        Vec3::new(at.x + radius, at.y, at.z),
        Vec3::new(at.x, at.y, at.z + height),
    ];

    let shape = make_revolve(&polygon, at, Vec3::Z, 200.0).expect("the cone sector must build");
    validate(&shape).expect("the cone sector must be a valid closed solid");
    let mass = measure(&shape).unwrap();

    // Pappus: the triangle's area times its centroid radius (r/3) times the
    // swept angle.
    let volume = angle * radius * radius * height / 6.0;
    let slant = (radius * radius + height * height).sqrt();
    let area = 0.5 * angle * radius * slant + 0.5 * angle * radius * radius + radius * height;
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    assert_close(mass.area, area, 1e-9 * area, "area");

    let hop = angle.sin() * radius / (2.0 * angle);
    let side = (1.0 - angle.cos()) * radius / (2.0 * angle);
    assert_close(mass.center.x, at.x + hop, 1e-9 * radius, "centre x");
    assert_close(mass.center.y, at.y + side, 1e-9 * radius, "centre y");
    assert_close(
        mass.center.z,
        at.z + height / 4.0,
        1e-9 * radius,
        "centre z",
    );
}

#[test]
fn a_sector_about_a_tilted_axis_uses_the_same_closed_form() {
    // The same band about the axis through the origin along (1, 1, 1): the
    // frame is arbitrary, so the answer must not depend on it.
    let dir = Vec3::new(1.0, 1.0, 1.0).normalized().unwrap();
    let radial = dir.cross(Vec3::Z).normalized().unwrap();
    let tangent = dir.cross(radial);
    let (inner, outer) = (4.0, 8.0);
    let (low, high) = (-2.0, 3.0);
    let angle = 110.0_f64.to_radians();
    let corner = |radius: f64, height: f64| dir * height + radial * radius;
    let polygon = vec![
        corner(inner, low),
        corner(outer, low),
        corner(outer, high),
        corner(inner, high),
    ];

    let shape =
        make_revolve(&polygon, Vec3::ZERO, dir, 110.0).expect("the tilted sector must build");
    validate(&shape).expect("the tilted sector must be a valid closed solid");
    let mass = measure(&shape).unwrap();

    let band_area = outer * outer - inner * inner;
    let height = high - low;
    let volume = 0.5 * angle * band_area * height;
    let area =
        angle * height * (inner + outer) + angle * band_area + 2.0 * (outer - inner) * height;
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
    assert_close(mass.area, area, 1e-9 * area, "area");

    let moment = height * (outer.powi(3) - inner.powi(3)) / 3.0;
    let want = radial * (moment * angle.sin() / volume)
        + tangent * (moment * (1.0 - angle.cos()) / volume)
        + dir * (0.5 * (low + high));
    assert_close(
        mass.center.distance(want),
        0.0,
        1e-9 * want.norm(),
        "centre",
    );
}

#[test]
fn a_full_turn_still_builds_and_has_no_caps() {
    let at = Vec3::new(0.5, -2.0, 1.0);
    let polygon = band_polygon(2.0, 6.0, -1.0, 4.0, at);
    let shape = make_revolve(&polygon, at, Vec3::Z, 360.0).expect("the tube must build");
    validate(&shape).expect("the tube must be a valid closed solid");
    assert_eq!(
        shape
            .faces()
            .iter()
            .filter(|face| matches!(face.surface, kern_topo::FaceSurface::Plane(_)))
            .count(),
        2,
        "a full turn has only the two annuli, no end caps"
    );
    let mass = measure(&shape).unwrap();
    let volume = std::f64::consts::PI * (36.0 - 4.0) * 5.0;
    assert_close(mass.volume, volume, 1e-9 * volume, "volume");
}

#[test]
fn a_profile_that_crosses_the_axis_is_refused() {
    let polygon = vec![
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 2.0),
        Vec3::new(-1.0, 0.0, 2.0),
    ];
    assert!(matches!(
        make_revolve(&polygon, Vec3::ZERO, Vec3::Z, 90.0),
        Err(ShapeError::InvalidParameter { .. })
    ));
}
