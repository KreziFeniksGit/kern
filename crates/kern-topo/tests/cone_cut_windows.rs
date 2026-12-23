//! Cone faces whose kept region is bounded by one wavy loop, and cone cuts
//! whose intersection with a plane is an open branch.
//!
//! Two shapes from one cause family. A cone face keeps a region that winds
//! once round the surface but is bounded above by a single loop that is not a
//! latitude circle: six spheres scallop the top rim of a knob (`xh08`). The
//! face builder used to demand two latitude caps for every cone and refused
//! it. And a plane parallel to the cone's axis cuts it in a hyperbola branch
//! with two loose ends, so the closed intersection walk never returns to its
//! seed and the cut of a flat onto a stub (`xm22`) was refused as unbounded.
//!
//! The knob's volume has no closed form (six spherical lenses into a cone), so
//! its test checks the build, the surface kinds and points, and measures the
//! same solid against a Simpson quadrature of the exact lens areas: the cone
//! face is closed across the surface's seam and the seam is what gives that
//! face its area. The stub's cut is a circular segment swept up the cylinder
//! and a short way up the cone; the expected volume is that segment's
//! hand-written integral, evaluated here by Simpson's rule, which is
//! independent of the kernel.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, Shape, boolean, face_area, is_inside, make_box, make_cone,
    make_cylinder, make_revolve, make_sphere, measure, validate,
};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn assert_inside(shape: &Shape, point: Vec3, what: &str) {
    assert!(is_inside(shape, point).unwrap(), "{what} must be material");
}

fn assert_outside(shape: &Shape, point: Vec3, what: &str) {
    assert!(!is_inside(shape, point).unwrap(), "{what} must be a void");
}

#[test]
fn a_knob_scalloped_by_six_spheres_is_a_valid_solid() {
    // A frustum r 22 at z = 0 to r 26 at z = 18, then six r = 9 spheres at
    // z = 12 on a circle of radius 32, each cutting a lens out of the slanted
    // side and the top rim.
    let polygon = [
        at(0.0, 0.0, 0.0),
        at(22.0, 0.0, 0.0),
        at(26.0, 0.0, 18.0),
        at(0.0, 0.0, 18.0),
    ];
    let body = make_revolve(&polygon, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    let mut spheres = Vec::with_capacity(6);
    for index in 0..6 {
        let angle = (17.19_f64 + 60.0 * index as f64).to_radians();
        spheres.push(make_sphere(9.0, at(32.0 * angle.cos(), 32.0 * angle.sin(), 12.0)).unwrap());
    }
    let knob = boolean(BooleanOp::Cut, &body, &spheres).unwrap();
    assert_eq!(knob.solid_count(), 1);
    validate(&knob).unwrap_or_else(|error| panic!("the knob is not a valid solid: {error}"));

    // The slanted side stays one exact cone, and a face for every sphere.
    let faces = knob.faces();
    assert_eq!(faces.len(), 9);
    assert_eq!(
        faces
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
            .count(),
        1
    );
    assert_eq!(
        faces
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Sphere(_)))
            .count(),
        6
    );

    assert_inside(&knob, at(0.0, 0.0, 9.0), "the axis");
    assert_inside(&knob, at(0.0, 0.0, 17.9), "just under the top");
    // A scallop at the first sphere's angle is cut into the side...
    assert_outside(&knob, at(22.45, 6.95, 12.0), "the first dimple");
    // ...while the side between two dimples is untouched.
    assert_inside(&knob, at(17.4, 18.6, 17.5), "the ridge between dimples");
    assert_outside(&knob, at(0.0, 0.0, 19.0), "above the knob");
}

#[test]
fn a_scalloped_knob_measures_the_volume_of_its_lens_cut() {
    // The same knob, measured against a quadrature of the exact volume: the
    // frustum less six spherical lenses and the 8 x 8 x 12 socket. At height
    // `z <= 18` a sphere's cross-section is a disc of radius `sqrt(81 -
    // (z-12)^2)` centred 32 from the axis and the cone's is a disc of radius
    // `22 + 4z/18`, so the lens's area is the circle-circle overlap of those
    // two. The cone face's boundary is one wavy loop plus one latitude circle,
    // and the surface's seam between them is not an edge: the face's area and
    // volume come out short unless the seam is integrated too, which used to
    // make this solid measure 42 per cent light.
    let polygon = [
        at(0.0, 0.0, 0.0),
        at(22.0, 0.0, 0.0),
        at(26.0, 0.0, 18.0),
        at(0.0, 0.0, 18.0),
    ];
    let body = make_revolve(&polygon, Vec3::ZERO, Vec3::Z, 360.0).unwrap();
    let mut spheres = Vec::with_capacity(6);
    for index in 0..6 {
        let angle = (17.19_f64 + 60.0 * index as f64).to_radians();
        spheres.push(make_sphere(9.0, at(32.0 * angle.cos(), 32.0 * angle.sin(), 12.0)).unwrap());
    }
    let socket = make_box(at(8.0, 8.0, 13.0), at(-4.0, -4.0, -1.0)).unwrap();
    let mut tools = spheres;
    tools.push(socket);
    let knob = boolean(BooleanOp::Cut, &body, &tools).unwrap();
    validate(&knob).unwrap_or_else(|error| panic!("the knob is not a valid solid: {error}"));

    let overlap = |a: f64, b: f64, d: f64| -> f64 {
        if d >= a + b {
            return 0.0;
        }
        if d <= (a - b).abs() {
            return PI * a.min(b).powi(2);
        }
        let first = a * a * ((d * d + a * a - b * b) / (2.0 * d * a)).acos();
        let second = b * b * ((d * d + b * b - a * a) / (2.0 * d * b)).acos();
        let triangle = 0.5 * ((-d + a + b) * (d + a - b) * (d - a + b) * (d + a + b)).sqrt();
        first + second - triangle
    };
    let lens = |z: f64| -> f64 {
        let square = 81.0 - (z - 12.0) * (z - 12.0);
        let sphere = if square > 0.0 { square.sqrt() } else { 0.0 };
        overlap(sphere, 22.0 + 4.0 * z / 18.0, 32.0)
    };
    // Simpson over z = 0..18 with an even step: 20000 pieces put the rule
    // within 1e-11 of the converged value.
    let pieces = 20_000;
    let step = 18.0 / pieces as f64;
    let mut sum = lens(0.0) + lens(18.0);
    for index in 1..pieces {
        let weight = if index % 2 == 0 { 2.0 } else { 4.0 };
        sum += weight * lens(step * index as f64);
    }
    let frustum = PI * 18.0 / 3.0 * (22.0 * 22.0 + 22.0 * 26.0 + 26.0 * 26.0);
    let expected = frustum - 6.0 * sum * step / 3.0 - 8.0 * 8.0 * 12.0;

    let mass = measure(&knob).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-9 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );
}

#[test]
fn a_cone_cut_through_a_side_face_measures_its_scalloped_band() {
    // A cone whose top circle pokes through the box's side. The kept lateral
    // surface is one strip one turn wide, bounded below by the base circle and
    // above by a loop of the top circle and a hyperbola branch on the side
    // plane. The strip's chart polygon closes the region across the surface's
    // seam, so its area and volume come from the seam sides *and* the loop;
    // the loop used to be added with the wrong sign, which made the cone face
    // 19.7 too large in area and 38.4 too small in volume.
    //
    // The reference values are FreeCAD 1.1's (and a numeric slice integral of
    // box minus cone agrees): cone at (3, 10, 7) crosses x = 0 only; cone at
    // (3, 3, 7) crosses x = 0 and y = 0.
    let cases = [
        (at(3.0, 10.0, 7.0), 3912.1307709096286, 1614.104786175704),
        (at(3.0, 3.0, 7.0), 3916.147524419643, 1604.9052105397163),
    ];
    for (origin, volume, area) in cases {
        let block = make_box(at(20.0, 20.0, 10.0), Vec3::ZERO).unwrap();
        let cone = make_cone(1.5, 4.5, 3.0, origin, Vec3::Z).unwrap();
        let part = boolean(BooleanOp::Cut, &block, &[cone]).unwrap();
        assert_eq!(part.solid_count(), 1);
        validate(&part).unwrap_or_else(|error| panic!("the part is not a valid solid: {error}"));

        // The cone stays one exact face and the cropped side planes stay planes.
        assert_eq!(part.faces().len(), 8);
        assert_eq!(
            part.faces()
                .iter()
                .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
                .count(),
            1
        );

        assert_inside(&part, at(15.0, 15.0, 5.0), "the block away from the cone");
        assert_outside(
            &part,
            at(origin.x, origin.y, origin.z + 2.0),
            "the cone's core",
        );

        let mass = measure(&part).unwrap();
        assert!(
            (mass.volume - volume).abs() <= 1e-9 * volume,
            "volume: {} but expected {volume}",
            mass.volume
        );
        assert!(
            (mass.area - area).abs() <= 1e-9 * area,
            "area: {} but expected {area}",
            mass.area
        );
    }
}

#[test]
fn a_flat_cut_that_leaves_an_open_hyperbola_is_a_valid_solid() {
    // A stub: a cylinder r = 9.5 up to z = 60 and a cone r = 9.5 to 7 up to
    // z = 64, with a box x = 6.5 cut through its side from z = 35 up.
    let post = make_cylinder(9.5, 60.0, Vec3::ZERO, Vec3::Z).unwrap();
    let tip = make_cone(9.5, 7.0, 4.0, at(0.0, 0.0, 60.0), Vec3::Z).unwrap();
    let fused = boolean(BooleanOp::Fuse, &post, &[tip]).unwrap();
    let flat = make_box(at(10.0, 24.0, 40.0), at(6.5, -12.0, 35.0)).unwrap();
    let part = boolean(BooleanOp::Cut, &fused, &[flat]).unwrap();
    assert_eq!(part.solid_count(), 1);
    validate(&part).unwrap_or_else(|error| panic!("the stub is not a valid solid: {error}"));

    // The box's z = 35 and x = 6.5 planes are the only new faces, and the
    // cylinder and the cone stay exact.
    assert_eq!(part.faces().len(), 6);
    assert_eq!(
        part.faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cylinder(_)))
            .count(),
        1
    );
    assert_eq!(
        part.faces()
            .iter()
            .filter(|face| matches!(face.surface, FaceSurface::Cone(_)))
            .count(),
        1
    );

    assert_inside(&part, at(0.0, 0.0, 50.0), "the stub below the cut");
    assert_inside(&part, at(0.0, 0.0, 62.0), "the tip on the far side");
    assert_outside(&part, at(8.0, 0.0, 50.0), "the cut side");
    assert_outside(&part, at(8.0, 0.0, 62.0), "the cut tip");
    assert_outside(&part, at(0.0, 0.0, 65.0), "above the tip");

    // The cut removes the part of each circular cross-section beyond x = 6.5:
    // a segment of area r^2 acos(c/r) - c sqrt(r^2 - c^2), c = 6.5, swept from
    // z = 35 to 60 at r = 9.5 and from 60 to 64 along the cone's taper.
    let segment = |r: f64| r * r * (6.5 / r).acos() - 6.5 * (r * r - 6.5 * 6.5).sqrt();
    let taper = |z: f64| 9.5 - 0.625 * (z - 60.0);
    let steps = 20_000;
    let (low, high) = (60.0, 64.0);
    let width = (high - low) / steps as f64;
    let mut removed = 25.0 * segment(9.5);
    for step in 0..=steps {
        // Simpson's rule: ends once, odd samples four, even samples two.
        let weight = if step == 0 || step == steps {
            1.0
        } else if step % 2 == 1 {
            4.0
        } else {
            2.0
        };
        removed += weight * width / 3.0 * segment(taper(low + step as f64 * width));
    }
    let cylinder = PI * 9.5 * 9.5 * 60.0;
    let cone = PI * 4.0 / 3.0 * (9.5 * 9.5 + 9.5 * 7.0 + 7.0 * 7.0);
    let expected = cylinder + cone - removed;
    let mass = measure(&part).unwrap();
    assert!(
        (mass.volume - expected).abs() <= 1e-9 * expected,
        "volume: {} but expected {expected}",
        mass.volume
    );
}

/// A cone pocket in a 20 x 20 x 10 block, its wide end crossing a side face.
///
/// The bug report's two cases (`bugs/bp_cone_edge.json`, `cone_edge_x.json`):
/// a frustum r 1.5 at z = 7 to r 4.5 at z = 10 on `(3, side_y)`. At `(3, 3)`
/// the wide end crosses the block's x = 0 and y = 0 faces; at `(3, 10)` it
/// crosses only x = 0. The kept cone side is then one turn wide and has to be
/// closed across its own seam.
fn cone_pocket(side_y: f64) -> Shape {
    let block = make_box(at(20.0, 20.0, 10.0), at(0.0, 0.0, 0.0)).unwrap();
    let cone = make_cone(1.5, 4.5, 3.0, at(3.0, side_y, 7.0), Vec3::Z).unwrap();
    let part = boolean(BooleanOp::Cut, &block, &[cone]).unwrap();
    assert_eq!(part.solid_count(), 1);
    validate(&part).unwrap_or_else(|error| panic!("the pocket is not a valid solid: {error}"));
    part
}

fn cone_side_area(part: &Shape) -> f64 {
    let cone_face = part
        .faces()
        .iter()
        .position(|face| matches!(face.surface, FaceSurface::Cone(_)))
        .expect("the pocket keeps one cone face");
    face_area(part, cone_face).unwrap()
}

#[test]
fn a_cone_pocket_that_breaks_out_of_two_sides_measures_its_cone_band() {
    // The kept cone side is the full frustum band less the part above the
    // material on the two cut planes: Pi (1.5 + 4.5) sqrt(3^2 + 3^2) = 79.9649
    // for the whole band, less 19.6133, is 60.3515924680 mm^2. The seam sides
    // of a one-turn strip are chart-polygon sides; adding them with the chart's
    // sign instead of the face's (a pocket's outward normal is the chart's
    // reverse) gave 79.9649 + 19.6203 = 99.5922 here and measured 3992.5603
    // mm^3 instead of 3916.1475.
    let part = cone_pocket(3.0);
    let side = cone_side_area(&part);
    assert!(
        (side - 60.351592468).abs() <= 1e-6,
        "cone side: {side} but expected 60.351592468"
    );

    // Volume and area of the whole part, from an independent quadrature of the
    // block less the frustum clipped to the block, and from FreeCAD's read of
    // kern's own STEP: 3916.1475 mm^3 and 1604.9052 mm^2.
    let mass = measure(&part).unwrap();
    assert!(
        (mass.volume - 3916.1475245).abs() <= 1e-6 * 3916.1475245,
        "volume: {} but expected 3916.1475",
        mass.volume
    );
    assert!(
        (mass.area - 1604.9052106).abs() <= 1e-6 * 1604.9052106,
        "area: {} but expected 1604.9052",
        mass.area
    );
}

#[test]
fn a_cone_pocket_that_breaks_out_of_one_side_measures_its_cone_band() {
    // The same pocket at (3, 10) crosses only the x = 0 face, so its cone band
    // is 70.1157652724 mm^2 and the part measures 3912.1308 mm^3 and
    // 1614.1048 mm^2 (FreeCAD: 3912.1308 and 1614.105).
    let part = cone_pocket(10.0);
    let side = cone_side_area(&part);
    assert!(
        (side - 70.115765272).abs() <= 1e-6,
        "cone side: {side} but expected 70.115765272"
    );
    let mass = measure(&part).unwrap();
    assert!(
        (mass.volume - 3912.1307709).abs() <= 1e-6 * 3912.1307709,
        "volume: {} but expected 3912.1308",
        mass.volume
    );
    assert!(
        (mass.area - 1614.1047862).abs() <= 1e-6 * 1614.1047862,
        "area: {} but expected 1614.1048",
        mass.area
    );
}
