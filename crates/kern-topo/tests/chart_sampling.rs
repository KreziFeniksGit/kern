//! A face bounded by a traced intersection curve is charted on that curve.
//!
//! Two cylinders that cross meet in a traced spline. The chart of a cylinder
//! face that carries such a curve needs a polygon that follows it closely: a
//! later boolean probes across the chart boundary to decide which side of it
//! is material. The sampling rate is per turn of a curve's own parameter, and
//! an interpolating spline runs chord-length over one edge, so its whole span
//! is one edge and must get the full rate. Reading that span as an angle gave
//! a full loop about twenty chords: the boundary sat 0.02 off the curve, a
//! probe that should have been inside the face was rejected, and the chain of
//! cylinder boundary pieces dead-ended in a refusal (`xh25`).
//!
//! The check is geometric and needs no closed form: every chart polygon of a
//! face must pass within a chord's sagitta of the edges it follows.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{BooleanOp, WireKind, boolean, face_loops, make_cylinder};

fn at(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// Distance from `point` to the nearest segment of `polyline`.
fn distance_to_polyline(point: Vec3, polyline: &[Vec3]) -> f64 {
    let mut best = f64::INFINITY;
    for pair in polyline.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let along = b - a;
        let squared = along.dot(along);
        let t = if squared <= 0.0 {
            0.0
        } else {
            ((point - a).dot(along) / squared).clamp(0.0, 1.0)
        };
        best = best.min(point.distance(a + along * t));
    }
    best
}

#[test]
fn the_chart_of_a_traced_boundary_stays_on_the_curve() {
    // A post with a bar through it: the two cylinders cross, so the post's
    // side face is bounded in part by a traced spline.
    let post = make_cylinder(9.0, 40.0, Vec3::ZERO, Vec3::Z).unwrap();
    let bar = make_cylinder(6.0, 100.0, at(-50.0, 0.0, 30.0), Vec3::X).unwrap();
    let shape = boolean(BooleanOp::Fuse, &post, &[bar]).unwrap();

    let mut worst = 0.0_f64;
    let mut curves = 0_usize;
    for (face_id, face) in shape.faces().iter().enumerate() {
        let loops = face_loops(&shape, face_id).unwrap();
        if loops.is_empty() {
            continue;
        }
        let outlines: Vec<Vec<Vec3>> = loops
            .iter()
            .map(|points| {
                points
                    .iter()
                    .map(|&(u, v)| face.surface.point(u, v).unwrap())
                    .collect()
            })
            .collect();
        for wire in &face.wires {
            let WireKind::Edges(edges) = &wire.kind else {
                continue;
            };
            for oriented in edges {
                let edge = shape.edge(oriented.edge);
                let span = edge.last - edge.first;
                curves += 1;
                for step in 0..=64 {
                    let parameter = edge.first + span * step as f64 / 64.0;
                    let point = edge.curve.point(parameter).unwrap();
                    let nearest = outlines
                        .iter()
                        .map(|outline| distance_to_polyline(point, outline))
                        .fold(f64::INFINITY, f64::min);
                    worst = worst.max(nearest);
                }
            }
        }
    }
    assert!(curves > 0, "the fuse has no boundary edges to check");
    // A full turn of the chart is 257 chords, so a radius-9 loop's sagitta is
    // under a thousandth; a tenth of that is still far below the 0.02 error
    // the coarse rate made.
    assert!(
        worst <= 1e-4,
        "a chart boundary is {worst:.6} off its edge; it must follow the curve"
    );
}
