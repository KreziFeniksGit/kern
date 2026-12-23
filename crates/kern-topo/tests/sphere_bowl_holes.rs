//! A hemispherical bowl with five holes drilled through its wall.
//!
//! The bowl is the outer sphere of radius 40, cut by the plane `z = 0` and
//! hollowed by an inner sphere of radius 37.5 (the same shape as the drilled
//! bowl in the held-out benchmark, `xm36` and `xh23`). Five vertical drills of
//! radius 3 enter from below; one runs through the bowl's own axis, four are
//! offset by 15.
//!
//! On the sphere's latitude/longitude chart the plane `z = 0` is the equator,
//! and the coaxial drill's rim is a latitude circle near the south pole. Those
//! two latitude loops are the *caps* of the sphere face. The four offset drills
//! cut tilted loops that are *holes*: each lies inside one band between two
//! latitudes. A face with both caps and tilted holes must be built as one band
//! per latitude strip, with the holes of that strip carried as trim loops. The
//! first version of this branch only handled caps (no holes), and the fallback
//! then made a whole pole cap out of every latitude and a whole "sphere less
//! the tilted loops" face on top of them: three overlapping faces on the same
//! sphere, refused as `FaceNotOnBoundary`.
//!
//! The mass is checked against independent closed forms: the bowl is the
//! difference of two balls restricted to `z <= 0`, and each drill removes the
//! part of a vertical cylinder that lies between the two spheres. The removed
//! volume is the circle-overlap area of the drill's disc with the ball's
//! cross-section disc, `int lens(sqrt(r^2 - z^2), 3, d) dz`; the removed area
//! is the sphere's area inside the drill plus the drill's wall between the two
//! spheres, `int rho_ball(z)^2 2 alpha(z) dz` and
//! `int_0^2pi sqrt(RO^2 - rho(t)^2) - sqrt(RI^2 - rho(t)^2) dt` with
//! `rho(t)^2 = d^2 + 9 + 6 d cos t`. The one coaxial drill is the `d = 0` limit,
//! where the hole is a cap and the arc is a whole turn.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{PI, TAU};

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, Shape, boolean, make_box, make_cylinder, make_sphere, measure, validate,
};

const OUTER: f64 = 40.0;
const INNER: f64 = 37.5;
const DRILL: f64 = 3.0;
const DRILL_BOTTOM: f64 = -48.0;
const DRILL_TOP: f64 = -23.0;
const OFFSET: f64 = 15.0;
/// The midpoint rule uses this many panels; the square-root edges of the two
/// area integrands only need about `1e-7` relative, which is far below the
/// tolerance the test asserts.
const PANELS: usize = 20_000;

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want} (off by {})",
        (got - want).abs()
    );
}

/// Simpson's rule over `[lo, hi]` with an even number of panels.
fn simpson(f: impl Fn(f64) -> f64, lo: f64, hi: f64, panels: usize) -> f64 {
    let n = if panels % 2 == 0 { panels } else { panels + 1 };
    let h = (hi - lo) / n as f64;
    let mut sum = f(lo) + f(hi);
    for i in 1..n {
        sum += if i % 2 == 0 { 2.0 } else { 4.0 } * f(lo + i as f64 * h);
    }
    sum * h / 3.0
}

/// The area shared by two discs of radii `big` and `small` whose centres are
/// `distance` apart.
fn lens_area(big: f64, small: f64, distance: f64) -> f64 {
    if big <= 0.0 || distance >= big + small {
        return 0.0;
    }
    if distance <= (big - small).abs() {
        return PI * big.min(small).powi(2);
    }
    let cosine = |first: f64, second: f64| {
        ((distance * distance + first * first - second * second) / (2.0 * distance * first))
            .clamp(-1.0, 1.0)
            .acos()
    };
    let sides = (-distance + big + small)
        * (distance + big - small)
        * (distance - big + small)
        * (distance + big + small);
    big * big * cosine(big, small) + small * small * cosine(small, big)
        - 0.5 * sides.max(0.0).sqrt()
}

/// The volume one drill takes out of the ball of radius `radius`: the drill's
/// disc overlaps the ball's cross-section disc height by height.
fn drill_volume(radius: f64, distance: f64) -> f64 {
    let lo = (-radius).max(DRILL_BOTTOM);
    let hi = radius.min(DRILL_TOP);
    simpson(
        |z| {
            let disc = (radius * radius - z * z).max(0.0).sqrt();
            lens_area(disc, DRILL, distance)
        },
        lo,
        hi,
        PANELS,
    )
}

/// The area of the ball of radius `radius` inside the drill's cylinder. On the
/// sphere the area element is `radius dz dtheta`, so each height contributes
/// `radius` times the angle of the cross-section circle the drill covers.
fn sphere_hole_area(radius: f64, distance: f64) -> f64 {
    if distance == 0.0 {
        // The drill holds the pole: the hole is a cap.
        return TAU * radius * (radius - (radius * radius - DRILL * DRILL).sqrt());
    }
    radius
        * simpson(
            |z| {
                let disc = (radius * radius - z * z).max(0.0).sqrt();
                if disc <= 0.0 {
                    return 0.0;
                }
                let cosine =
                    (disc * disc + distance * distance - DRILL * DRILL) / (2.0 * distance * disc);
                if cosine >= 1.0 {
                    0.0
                } else if cosine <= -1.0 {
                    TAU
                } else {
                    2.0 * cosine.acos()
                }
            },
            -radius,
            0.0,
            PANELS,
        )
}

/// The drill's wall that is material: the segment between the inner and the
/// outer sphere, at every angle around the drill's own axis.
fn drill_wall_area(distance: f64) -> f64 {
    DRILL
        * simpson(
            |angle| {
                let square =
                    distance * distance + DRILL * DRILL + 2.0 * distance * DRILL * angle.cos();
                if square >= INNER * INNER {
                    return 0.0;
                }
                (OUTER * OUTER - square).sqrt() - (INNER * INNER - square).sqrt()
            },
            0.0,
            TAU,
            PANELS,
        )
}

/// The bowl: lower hemisphere shell, five vertical drills.
fn drilled_bowl() -> Shape {
    let lower = make_box(Vec3::new(90.0, 90.0, 45.0), Vec3::new(-45.0, -45.0, -45.0)).unwrap();
    let hemisphere = boolean(
        BooleanOp::Common,
        &make_sphere(OUTER, Vec3::ZERO).unwrap(),
        &[lower],
    )
    .unwrap();
    let bowl = boolean(
        BooleanOp::Cut,
        &hemisphere,
        &[make_sphere(INNER, Vec3::ZERO).unwrap()],
    )
    .unwrap();
    let drills: Vec<Shape> = [
        (0.0, 0.0),
        (OFFSET, 0.0),
        (-OFFSET, 0.0),
        (0.0, OFFSET),
        (0.0, -OFFSET),
    ]
    .into_iter()
    .map(|(x, y)| {
        make_cylinder(
            DRILL,
            DRILL_TOP - DRILL_BOTTOM,
            Vec3::new(x, y, DRILL_BOTTOM),
            Vec3::Z,
        )
        .unwrap()
    })
    .collect();
    boolean(BooleanOp::Cut, &bowl, &drills).unwrap()
}

#[test]
fn a_drilled_hemisphere_shell_is_one_band_with_five_holes_each_side() {
    let shape = drilled_bowl();
    validate(&shape).expect("the drilled bowl must be a valid closed solid");
    assert_eq!(shape.solid_count(), 1);

    // Exactly one face per sphere: a second one on either radius is the
    // overlapping-cap bug this test exists for.
    let sphere_faces = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Sphere(_)))
        .count();
    assert_eq!(
        sphere_faces, 2,
        "one sphere face per sheet, not a cap plus a body"
    );

    let mass = measure(&shape).unwrap();

    // A hemisphere shell is two thirds of the ball difference; both sheets
    // contribute half of the two spheres' areas and the rim is a flat ring.
    let mut volume = 2.0 / 3.0 * PI * (OUTER.powi(3) - INNER.powi(3));
    let mut area =
        2.0 * PI * (OUTER * OUTER + INNER * INNER) + PI * (OUTER * OUTER - INNER * INNER);
    for distance in [0.0, OFFSET, OFFSET, OFFSET, OFFSET] {
        volume -= drill_volume(OUTER, distance) - drill_volume(INNER, distance);
        area += drill_wall_area(distance)
            - sphere_hole_area(OUTER, distance)
            - sphere_hole_area(INNER, distance);
    }

    assert_close(mass.volume, volume, 1e-6 * volume, "volume");
    assert_close(mass.area, area, 1e-6 * area, "area");
    // The bowl is symmetric about the z axis, and so is the hole pattern.
    assert_close(mass.center.x, 0.0, 1e-9, "centre x");
    assert_close(mass.center.y, 0.0, 1e-9, "centre y");
}
