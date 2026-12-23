//! A circular rim that a boolean has rebuilt as a trimmed face.
//!
//! The shell of a cone open at the top has an exact annulus for its rim: the
//! face is a `FaceDomain::Annulus`, so every point in it is known exactly.
//! One boolean rebuilds that face from its boundary loops, which are polygons
//! inscribed in the rim circles, and every later boolean then uses those
//! polygons to decide what is inside the face. A probe a few thousandths of
//! the part size away from the rim must still land on the right side of the
//! stored boundary; when the polygon was too coarse the rim stopped reading
//! as a boundary of the result and the face was refused (the bench feed scoop
//! failed exactly this way).
//!
//! The test keeps every piece disjoint, so the expected volume and area are
//! the shell's closed forms plus two cubes, computed here from the cone's
//! algebra and not from the kernel.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{BooleanOp, boolean, make_box, make_cone, measure, shell_face, validate};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn cuboid(size: f64, at: Vec3) -> kern_topo::Shape {
    make_box(Vec3::new(size, size, size), at).unwrap()
}

fn frustum_volume(r1: f64, r2: f64, height: f64) -> f64 {
    PI * height / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

fn frustum_lateral(r1: f64, r2: f64, height: f64) -> f64 {
    PI * (r1 + r2) * (height * height + (r2 - r1) * (r2 - r1)).sqrt()
}

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= tolerance,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_rim_rebuilt_by_one_boolean_still_bounds_the_next() {
    let (r1, r2, height, t) = (30.0, 45.0, 50.0, 2.0);
    let cone = make_cone(r1, r2, height, Vec3::ZERO, Vec3::Z).unwrap();
    let shell = shell_face(&cone, t, at(0.0, 0.0, height)).unwrap();

    // Two cubes far from the shell, one fuse at a time. The first hands the
    // rim back as a trimmed polygon; the second has to probe it again.
    let one = cuboid(5.0, at(100.0, 0.0, 0.0));
    let two = cuboid(5.0, at(0.0, 100.0, 0.0));
    let first = boolean(BooleanOp::Fuse, &shell, &[one]).unwrap();
    let second = boolean(BooleanOp::Fuse, &first, &[two]).unwrap();
    validate(&second).unwrap_or_else(|error| panic!("the fused shell is not valid: {error}"));

    // The rim face is now a polygon inscribed in the true circles. Material
    // `1.5e-3` inside the true rim, at the height a later boolean probes at,
    // must read as material all the way round: at a vertex of the polygon it
    // does, halfway between two it does not unless the chords are fine enough.
    let inward = 1.5e-3;
    for index in 0..128 {
        let angle = std::f64::consts::TAU * index as f64 / 128.0;
        let point = at(
            (r2 - inward) * angle.cos(),
            (r2 - inward) * angle.sin(),
            height - 1e-4,
        );
        assert!(
            kern_topo::is_inside(&first, point).unwrap(),
            "the rim at angle {angle:.4} must be material"
        );
    }

    let slant = (height * height + (r2 - r1) * (r2 - r1)).sqrt();
    let inward = t * slant / height;
    let slope = (r2 - r1) / height;
    let r_low = r1 - inward + slope * t;
    let r_high = r2 - inward;

    let volume =
        frustum_volume(r1, r2, height) - frustum_volume(r_low, r_high, height - t) + 2.0 * 125.0;
    let area = frustum_lateral(r1, r2, height)  // outer wall
        + PI * r1 * r1                          // bottom
        + frustum_lateral(r_low, r_high, height - t) // inner wall
        + PI * r_low * r_low                    // floor
        + PI * (r2 * r2 - r_high * r_high)      // rim
        + 2.0 * 150.0; // two cubes

    // The kernel's own measure integrates the trimmed polygons; at the chord
    // rate those are a few parts per million off the exact circles.
    let mass = measure(&second).unwrap();
    assert_close(mass.volume, volume, 1e-5, "volume");
    assert_close(mass.area, area, 1e-5, "area");
}
