//! Regression: a ball cut by a box, then cut down to its common with a second
//! ball, is exactly the lens of the two spheres.
//!
//! Found by the differential tester (`evidence/difftest/findings/s1_0077.json`).
//! The ball `a` (r 8.337 at the origin) loses a corner of the box `b`; the ball
//! `c` (r 11.189 at (-4.5, 8, -3)) then cuts `u = a - b`. The box cannot touch
//! `c`: its nearest point to c's centre is 11.230034772875817 from that centre,
//! 0.041034772875817 past c's radius, so `b ∩ c` is empty and `u ∩ c` is the
//! plain `a ∩ c` lens. The boolean has to notice that the box's three kept
//! planar faces contribute no area and keep the two spherical caps alone.
//!
//! The lens is exact in closed form: with `d` the distance between the centres,
//! the cap heights are `k_a = r_a - (d^2 + r_a^2 - r_c^2) / 2d` and the mirror
//! `k_c`, so the volume is 1177.6583217025764, the area is 579.2992713108678
//! and the tight box is [-8.337, -3.189, -8.337, 6.266598048730136,
//! 8.337, 7.101615338823479].
//!
//! OpenCASCADE 7.8.1 builds the same lens and agrees with those numbers to
//! 1e-9, and it reads the STEP this kernel writes back as the same lens with
//! `bop_ok`. The finding's recorded "expected" numbers (volume 1177.58224,
//! area 579.689843, zmax 7.099019437) are *not* that shape: they are what
//! OpenCASCADE measures after writing its own version of the lens to STEP and
//! reading it back, where one pole-containing cap's area inflates from
//! 334.83794 to 335.21984 and its own `BOPAlgo_InvalidCurveOnSurface` check
//! fails. There is no kernel change that can match them without writing a
//! wrong file, so nothing here was "fixed" to do so; this test pins the true
//! lens instead.
//!
//! The mass properties of the lens are exact too. The earlier `kern measure`
//! reported 1155.6785847 because the boundary integral of a loop that winds
//! around a sphere chart without being a latitude circle dropped the chart's
//! seam term; `mass`'s boundary integral now adds that period, and
//! `sphere_winding_measure.rs` pins the cap integral on both chart poles, both
//! loop orientations and many rotations. This test keeps the boundary curve and
//! the topology, which is what the boolean builds, and checks the finding's
//! volume, area, centre and inertia against the two-cap closed form.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_script::{Recipe, build_result};
use kern_topo::{FaceSurface, Shape, WireKind};

const S1_0077: &str = r#"
{
 "ops": [
  {"id": "a", "op": "sphere", "radius": 8.337, "at": [0, 0, 0], "line": 1},
  {"id": "b", "op": "box", "size": [9, 10, 7], "at": [-9, -11.791, 2.5], "line": 2},
  {"id": "u", "op": "cut", "base": "a", "tools": ["b"], "line": 3},
  {"id": "c", "op": "sphere", "radius": 11.189, "at": [-4.5, 8, -3], "line": 4},
  {"id": "v", "op": "common", "base": "u", "tools": ["c"], "line": 5}
 ],
 "result": "v"
}
"#;

const RA: f64 = 8.337;
const RC: f64 = 11.189;

fn build(ops: &str) -> Shape {
    let recipe = Recipe::parse(ops).expect("the recipe parses");
    build_result(&recipe).expect("the recipe builds").shape
}

fn centre() -> Vec3 {
    Vec3::new(-4.5, 8.0, -3.0)
}

fn component(v: Vec3, index: usize) -> f64 {
    match index {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

fn surfaces(shape: &Shape) -> (usize, usize, usize, usize, usize) {
    let mut count = (0, 0, 0, 0, 0);
    for face in shape.faces() {
        match face.surface {
            FaceSurface::Plane(_) => count.0 += 1,
            FaceSurface::Cylinder(_) => count.1 += 1,
            FaceSurface::Sphere(_) => count.2 += 1,
            FaceSurface::Torus(_) => count.3 += 1,
            FaceSurface::Cone(_) => count.4 += 1,
            FaceSurface::BSpline(_) => {}
        }
    }
    count
}

#[test]
fn the_box_cannot_reach_the_second_ball() {
    // The nearest point of the box to c's centre is its corner (-4.5, -1.791,
    // 2.5); it is 0.041 beyond c's surface, so the common is the plain lens and
    // the box must contribute nothing to it.
    let low = Vec3::new(-9.0, -11.791, 2.5);
    let high = Vec3::new(0.0, -1.791, 9.5);
    let c = centre();
    let nearest = Vec3::new(
        c.x.clamp(low.x, high.x),
        c.y.clamp(low.y, high.y),
        c.z.clamp(low.z, high.z),
    );
    let gap = nearest.distance(c) - RC;
    assert!(
        (gap - 0.041034772875817).abs() < 1e-12,
        "the box is {gap} from the ball, not 0.041034772875817"
    );
    assert!(gap > 0.0);
}

#[test]
fn the_cut_keeps_one_spherical_face_and_three_planar_ones() {
    let cut = build(&S1_0077.replace(r#""result": "v""#, r#""result": "u""#));
    assert_eq!(surfaces(&cut), (3, 0, 1, 0, 0));
}

#[test]
fn the_common_is_the_two_spheres_and_nothing_else() {
    let shape = build(S1_0077);
    assert_eq!(shape.solids().len(), 1, "one lens");
    assert_eq!(surfaces(&shape), (0, 0, 2, 0, 0), "two caps, no plane left");
    assert_eq!(shape.edges().len(), 1, "the caps share one boundary");
    assert_eq!(shape.vertices().len(), 1);

    let mut radii: Vec<f64> = shape
        .faces()
        .iter()
        .map(|face| match face.surface {
            FaceSurface::Sphere(sphere) => sphere.radius(),
            ref other => panic!("a plane face survived the common: {other:?}"),
        })
        .collect();
    radii.sort_by(f64::total_cmp);
    assert_eq!(radii, vec![RA, RC]);

    // Both caps are trimmed by the same closed circle, and neither is a
    // whole-surface or complement domain: the box's planar faces are gone and
    // did not leave a hole behind.
    let mut edges = Vec::new();
    for face in shape.faces() {
        assert_eq!(face.wires.len(), 1, "one wire per cap");
        let wire = &face.wires[0];
        assert!(wire.outer);
        let WireKind::Edges(oriented) = &wire.kind else {
            panic!("a cap fell back to a degenerate point wire");
        };
        assert_eq!(oriented.len(), 1, "one closed edge per cap");
        edges.push(oriented[0].edge);
    }
    assert_eq!(edges[0], edges[1], "the caps share the same edge");
}

#[test]
fn the_boundary_is_the_lens_circle_on_both_spheres() {
    let shape = build(S1_0077);
    let edge = &shape.edges()[0];
    assert!(
        edge.point(edge.first)
            .unwrap()
            .distance(edge.point(edge.last).unwrap())
            < 1e-9,
        "the traced lens circle is closed"
    );

    // The lens circle: centre `h_a` along the axis between the centres, radius
    // `sqrt(r_a^2 - h_a^2)`, in a plane whose normal is that axis.
    let c = centre();
    let d = c.norm();
    let h_a = (d * d + RA * RA - RC * RC) / (2.0 * d);
    let axis = c * (1.0 / d);
    let middle = axis * h_a;
    let radius = (RA * RA - h_a * h_a).sqrt();

    let mut low = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut high = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let steps = 4096;
    for step in 0..=steps {
        let t = edge.first + (edge.last - edge.first) * step as f64 / steps as f64;
        let point = edge.point(t).unwrap();
        // Every sample is on both spheres: it is their intersection circle.
        assert!(
            (point.norm() - RA).abs() < 1e-6,
            "a boundary point is {} from a's centre, not {RA}",
            point.norm()
        );
        assert!(
            (point.distance(c) - RC).abs() < 1e-6,
            "a boundary point is {} from c's centre, not {RC}",
            point.distance(c)
        );
        low = Vec3::new(low.x.min(point.x), low.y.min(point.y), low.z.min(point.z));
        high = Vec3::new(
            high.x.max(point.x),
            high.y.max(point.y),
            high.z.max(point.z),
        );
    }
    // The circle's own extremes per axis: P_i +/- rho * sqrt(1 - n_i^2).
    for axis_index in 0..3 {
        let n = component(axis, axis_index);
        let p = component(middle, axis_index);
        let spread = radius * (1.0 - n * n).sqrt();
        let (want_low, want_high) = (p - spread, p + spread);
        let (got_low, got_high) = (component(low, axis_index), component(high, axis_index));
        assert!(
            (got_low - want_low).abs() < 1e-6 && (got_high - want_high).abs() < 1e-6,
            "axis {axis_index}: the boundary spans [{got_low}, {got_high}], \
             the lens circle [{want_low}, {want_high}]"
        );
    }
    // And a closed form for the length, for the record.
    let circumference = 2.0 * PI * radius;
    let mut measured = 0.0;
    let mut previous = edge.point(edge.first).unwrap();
    for step in 1..=steps {
        let t = edge.first + (edge.last - edge.first) * step as f64 / steps as f64;
        let point = edge.point(t).unwrap();
        measured += point.distance(previous);
        previous = point;
    }
    assert!(
        (measured - circumference).abs() < 1e-5 * circumference,
        "the lens circle measures {measured}, closed form {circumference}"
    );
}

#[test]
fn the_lens_measures_the_two_cap_closed_form() {
    // The common is two spherical caps sharing the radical plane. Integrating
    // volume, first moment and the second moments over each cap (not over the
    // chart band the wire would otherwise describe) gives these numbers. They
    // are independent of the kernel's boundary integral: the volume and area
    // are the two cap volumes and surfaces, and the axis of symmetry is the
    // line between the centres.
    let shape = build(S1_0077);
    let mass = kern_topo::measure(&shape).expect("the lens is a valid solid");

    let volume = 1177.6583217025764;
    let area = 579.2992713108678;
    assert!(
        (mass.volume - volume).abs() <= 1e-9 * volume,
        "volume {} but the caps measure {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-9 * area,
        "area {} but the caps measure {area}",
        mass.area
    );

    let c = centre();
    let d = c.norm();
    let axis = c * (1.0 / d);
    let com = 3.124136371493407;
    for (name, got, want) in [
        ("centre x", mass.center.x, com * axis.x),
        ("centre y", mass.center.y, com * axis.y),
        ("centre z", mass.center.z, com * axis.z),
    ] {
        assert!(
            (got - want).abs() <= 1e-9 * d,
            "{name}: {got} but the caps measure {want}"
        );
    }

    // Inertia about the lens centre: the cap integrals rotated onto `axis`.
    let expected = [
        21292.861277067237,
        25387.006396469278,
        20240.081103506713,
        -3368.8965553936778,
        1263.3362082726292,
        -2245.931036929119,
    ];
    for (index, want) in expected.iter().enumerate() {
        assert!(
            (mass.inertia[index] - want).abs() <= 1e-9 * want.abs().max(1.0),
            "inertia {index}: {} but the caps measure {want}",
            mass.inertia[index]
        );
    }
}
