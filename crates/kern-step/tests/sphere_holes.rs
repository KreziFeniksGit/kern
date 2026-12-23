//! A full turn of a circle on a sphere has an exact image in the sphere's own
//! parameters only when it is a circle of latitude (a horizontal chart line) or
//! a meridian-type great circle (a vertical chart line). Any other full circle
//! winds through the whole `u` range, so a STEP reader cuts it at the seam and
//! rebuilds the parameter-space curve end to end; the ends miss by a sliver and
//! the face loses area along the hole (0.2 mm^3 of the valve body). The writer
//! hands such an edge the interpolating spline of the exact circle instead,
//! which the reader projects to the file's declared accuracy. An open arc has
//! real vertices at both ends, which a reader projects without a seam, and
//! stays a `CIRCLE`; so does a chart-line circle.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::f64::consts::TAU;

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, EdgeCurve, FaceSurface, Shape, WireKind, boolean, make_box, make_cylinder,
    make_sphere, measure,
};

fn sphere_with_side_hole() -> Shape {
    let sphere = make_sphere(28.0, Vec3::ZERO).unwrap();
    let pipe = make_cylinder(16.0, 110.0, Vec3::new(-55.0, 0.0, 0.0), Vec3::X).unwrap();
    boolean(BooleanOp::Cut, &sphere, &[pipe]).unwrap()
}

fn sphere_with_top_boss() -> Shape {
    let sphere = make_sphere(28.0, Vec3::ZERO).unwrap();
    let boss = make_cylinder(12.0, 45.0, Vec3::ZERO, Vec3::Z).unwrap();
    boolean(BooleanOp::Fuse, &sphere, &[boss]).unwrap()
}

fn sphere_with_side_slot() -> Shape {
    let sphere = make_sphere(16.0, Vec3::ZERO).unwrap();
    let slot = make_box(Vec3::new(40.0, 5.0, 20.0), Vec3::new(-20.0, -2.5, 0.0)).unwrap();
    boolean(BooleanOp::Cut, &sphere, &[slot]).unwrap()
}

fn sphere_face(shape: &Shape) -> &kern_topo::Face {
    shape
        .faces()
        .iter()
        .find(|face| matches!(&face.surface, FaceSurface::Sphere(_)))
        .unwrap()
}

/// Every edge of the sphere face, as read back from the file.
fn sphere_edges(shape: &Shape) -> Vec<&kern_topo::Edge> {
    let face = sphere_face(shape);
    let mut edges = Vec::new();
    for wire in &face.wires {
        let WireKind::Edges(oriented) = &wire.kind else {
            continue;
        };
        for item in oriented {
            edges.push(shape.edge(item.edge));
        }
    }
    edges
}

fn is_chart_line(circle: &kern_math::Circle, sphere: &kern_math::Sphere) -> bool {
    let normal = circle.frame().z();
    let axis = sphere.frame().z();
    let offset = circle.frame().origin() - sphere.frame().origin();
    let scale = sphere.radius().max(1.0);
    // A latitude: level with the equator, centred on the axis.
    let latitude = normal.cross(axis).norm() <= 1e-9
        && (offset - axis * offset.dot(axis)).norm() <= 1e-9 * scale;
    // A meridian: its plane holds the axis.
    let meridian = normal.dot(axis).abs() <= 1e-9 && offset.dot(normal).abs() <= 1e-9 * scale;
    latitude || meridian
}

fn assert_round_trip(shape: &Shape, back: &Shape) {
    let before = measure(shape).unwrap();
    let after = measure(back).unwrap();
    assert!((before.volume - after.volume).abs() <= 1e-9 * before.volume);
    assert!((before.area - after.area).abs() <= 1e-9 * before.area);
}

#[test]
fn a_side_hole_is_written_as_a_spline_on_the_exact_sphere() {
    let shape = sphere_with_side_hole();
    let text = kern_step::write(&shape).unwrap();
    let back = kern_step::read(&text).unwrap();

    let face = sphere_face(&back);
    let sphere = match &face.surface {
        FaceSurface::Sphere(sphere) => sphere,
        _ => unreachable!(),
    };
    let mut splines = 0;
    for edge in sphere_edges(&back) {
        match &edge.curve {
            EdgeCurve::Circle(circle) => {
                // The far end of the pipe leaves a full circle and is splined.
                // The near end crosses the sphere's seam, so it is traced as
                // two open arcs; those stay exact circles.
                assert!(
                    is_chart_line(circle, sphere) || (edge.last - edge.first).abs() < TAU - 1e-9,
                    "a full non-chart circle on the sphere stayed a circle"
                );
            }
            EdgeCurve::BSpline(spline) => {
                splines += 1;
                for step in 0..=64 {
                    let t = edge.first + (edge.last - edge.first) * f64::from(step) / 64.0;
                    let point = spline.point(t).unwrap();
                    assert!(
                        (point.norm() - 28.0).abs() <= 1e-9,
                        "a hole sample is {} off the sphere",
                        point.norm() - 28.0
                    );
                }
            }
            other => panic!("a sphere face edge is a {other:?}"),
        }
    }
    assert!(
        splines >= 1,
        "the pipe's closed hole winds about the seam and must be splined"
    );

    assert_round_trip(&shape, &back);
}

#[test]
fn a_latitude_hole_stays_a_circle() {
    let shape = sphere_with_top_boss();
    let text = kern_step::write(&shape).unwrap();
    assert!(
        !text.contains("B_SPLINE_CURVE"),
        "a chart line was written as a spline"
    );
    let back = kern_step::read(&text).unwrap();

    let face = sphere_face(&back);
    let sphere = match &face.surface {
        FaceSurface::Sphere(sphere) => sphere,
        _ => unreachable!(),
    };
    let mut circles = 0;
    for edge in sphere_edges(&back) {
        match &edge.curve {
            EdgeCurve::Circle(circle) => {
                circles += 1;
                assert!(
                    is_chart_line(circle, sphere),
                    "a circle on the sphere is not a chart line"
                );
            }
            other => panic!("a latitude hole was written as a {other:?}"),
        }
    }
    assert!(circles >= 1, "the boss leaves a hole in the sphere");

    assert_round_trip(&shape, &back);
}

/// The ball head's slot leaves open arcs of non-chart circles on the sphere:
/// they have real vertices and must stay exact `CIRCLE`s.
#[test]
fn an_open_arc_on_a_sphere_stays_a_circle() {
    let shape = sphere_with_side_slot();
    let text = kern_step::write(&shape).unwrap();
    assert!(
        !text.contains("B_SPLINE_CURVE"),
        "an open arc was written as a spline"
    );
    let back = kern_step::read(&text).unwrap();

    let mut edges = 0;
    for edge in sphere_edges(&back) {
        edges += 1;
        assert!(
            matches!(edge.curve, EdgeCurve::Circle(_)),
            "an open arc on the sphere is a {:?}",
            edge.curve
        );
    }
    assert!(edges >= 4, "the slot leaves four arcs, found {edges}");

    assert_round_trip(&shape, &back);
}
