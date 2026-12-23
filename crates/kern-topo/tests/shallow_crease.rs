//! A prism whose side faces meet at a shallow crease must still cut.
//!
//! A straight-flank gear saved as one 100-corner prism, cut by a bore, was
//! refused: "the boundary left on the plane face does not close into a loop".
//! On a tooth tip the outline turns by only a few degrees, so the neighbouring
//! side faces form a thin wedge. The tangential arc probe steps off one face
//! just past the crease, and when the normal offset used to read the material
//! is wider than the wedge, that probe lands within the offset of the next
//! face's boundary. Both sides of the crease then look like material, the
//! crease is dropped, and the face cannot close.
//!
//! The probe now asks first whether its point is still in the patch's own
//! parameter window. Outside it the surface is not this face, whatever the
//! solid does just across the crease, so that side cannot keep the arc. This
//! test pins the 100-corner gear prism with its bore, against the shoelace and
//! perimeter closed forms.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{PI, TAU};

use kern_math::Vec3;
use kern_topo::{BooleanOp, Shape, boolean, make_cylinder, make_prism, measure, validate};

const TEETH: usize = 20;
const ROOT: f64 = 17.0;
const TIP: f64 = 22.0;
const HEIGHT: f64 = 10.0;
const BORE_RADIUS: f64 = 4.0;

fn assert_relative(got: f64, want: f64, what: &str) {
    let error = (got - want).abs() / want.abs().max(1.0);
    assert!(
        error <= 1e-9,
        "{what}: got {got:.12}, want {want:.12}, relative error {error:.2e}"
    );
}

#[test]
fn a_gear_prism_with_shallow_tooth_corners_cuts_its_bore() {
    // Five corners per tooth: root, two flank tips, and a tip land split into
    // two chords by a middle point on the tip circle. That middle corner turns
    // by 3 degrees for 20 teeth, the shallow case the old probe dropped.
    let step = TAU / TEETH as f64;
    let mut polygon = Vec::with_capacity(TEETH * 5);
    for tooth in 0..TEETH {
        let center = step * tooth as f64;
        for (radius, angle) in [
            (ROOT, center - step / 3.0),
            (TIP, center - step / 6.0),
            (TIP, center),
            (TIP, center + step / 6.0),
            (ROOT, center + step / 3.0),
        ] {
            polygon.push(Vec3::new(radius * angle.cos(), radius * angle.sin(), 0.0));
        }
    }
    assert_eq!(polygon.len(), 100, "a 100-corner outline");

    let prism = make_prism(&polygon, Vec3::new(0.0, 0.0, HEIGHT)).unwrap();
    let bore = make_cylinder(
        BORE_RADIUS,
        HEIGHT + 4.0,
        Vec3::new(0.0, 0.0, -2.0),
        Vec3::Z,
    )
    .unwrap();
    let part: Shape = boolean(BooleanOp::Cut, &prism, &[bore]).unwrap();
    validate(&part).unwrap();

    // The polygon is one closed straight-edged loop, so its area is the
    // shoelace sum and its side area is perimeter times height. The bore is
    // well inside the root circle, so it takes two disks and one lateral band.
    let mut twice_area = 0.0;
    let mut perimeter = 0.0;
    for index in 0..polygon.len() {
        let a = polygon[index];
        let b = polygon[(index + 1) % polygon.len()];
        twice_area += a.x * b.y - b.x * a.y;
        perimeter += (b - a).norm();
    }
    let area = twice_area.abs() / 2.0;
    let bore_area = PI * BORE_RADIUS * BORE_RADIUS;
    let volume = (area - bore_area) * HEIGHT;
    let surface = perimeter * HEIGHT + 2.0 * (area - bore_area) + TAU * BORE_RADIUS * HEIGHT;

    let mass = measure(&part).unwrap();
    assert_relative(mass.volume, volume, "volume");
    assert_relative(mass.area, surface, "area");
    assert_relative(mass.center.z, HEIGHT / 2.0, "centre z");
}
