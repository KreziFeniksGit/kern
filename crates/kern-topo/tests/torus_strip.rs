//! Regression: the ribbon rebuilt from two torus loops that each wind a whole
//! turn.
//!
//! The STEP reader gets a torus band as two closed wires, one along each edge
//! of the band; on the chart each wire winds one periodic angle once, so as a
//! flat polygon it is a sliver at the seam. `torus_strip` resamples both wires
//! over one cut of the winding angle and joins them into one ribbon polygon.
//! These tests build such wires synthetically, for the tube angle (a handle
//! band, h13) and the ring angle (a grip band, h14), and check the ribbon area
//! and the material side.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::TAU;

use kern_topo::{signed_area, torus_strip};

const SAMPLES: usize = 128;

/// A wire walking a chart graph `across = f(winding)` from `start` to
/// `start + TAU`, with `winding` increasing.
fn graph_loop(start: f64, across: impl Fn(f64) -> f64, axis_v: bool) -> Vec<(f64, f64)> {
    (0..=SAMPLES)
        .map(|index| {
            let g = start + TAU * index as f64 / SAMPLES as f64;
            if axis_v {
                (across(g), g)
            } else {
                (g, across(g))
            }
        })
        .collect()
}

/// A wire walking the same graph the other way, so it winds negatively.
fn reversed(mut points: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    points.reverse();
    points
}

fn assert_ribbon_area(loops: &[Vec<(f64, f64)>], same_sense: bool, want: f64, between: bool) {
    let (ribbon, got_between) = torus_strip(loops, same_sense).expect("the band is a strip");
    assert_eq!(got_between, between, "material side");
    let area = signed_area(&ribbon).abs();
    assert!(
        (area - want).abs() <= 1e-6 * want,
        "ribbon area {area} instead of {want}"
    );
}

#[test]
fn a_band_that_winds_the_axis_is_joined_at_the_seam() {
    // Ring angle `u` free over one turn, tube angle `v` between a wavy lower
    // edge and a flat upper edge. With `+u` on the left of `+v`, the lower wire
    // walks `-u` (it keeps the material above it on its left) and the upper
    // wire walks `+u`.
    let lower = graph_loop(0.0, |u| 0.4 + 0.1 * u.sin(), false);
    let upper = graph_loop(0.0, |_| 1.2, false);
    let loops = [lower, reversed(upper)];
    assert_ribbon_area(&loops, true, TAU * 0.8, true);
}

#[test]
fn a_band_that_winds_the_tube_is_joined_at_the_seam() {
    // Tube angle `v` free over one turn, ring angle `u` between a wavy left
    // edge and a flat right edge. Moving with `-v` keeps `+u` on the left, so
    // the low-`u` wire walks `-v` to keep the band on its left, and the
    // high-`u` wire walks `+v`.
    let left = graph_loop(0.0, |v| 0.4 + 0.1 * v.sin(), true);
    let right = graph_loop(0.0, |_| 1.2, true);
    let loops = [reversed(left), right];
    assert_ribbon_area(&loops, true, TAU * 0.8, true);
}

#[test]
fn bars_that_walk_in_the_same_direction_bound_the_complement() {
    // Both wires keep the material away from the band, so the face is the rest
    // of the torus, not the strip.
    let lower = graph_loop(0.0, |u| 0.4 + 0.1 * u.sin(), false);
    let upper = graph_loop(0.0, |_| 1.2, false);
    let loops = [reversed(lower), upper];
    let (_, between) = torus_strip(&loops, true).expect("the band is a strip");
    assert!(!between, "the material is outside the band");
}

#[test]
fn loops_that_wind_different_angles_are_not_a_strip() {
    let along_u = graph_loop(0.0, |_| 0.5, false);
    let along_v = graph_loop(0.0, |_| 0.5, true);
    assert!(torus_strip(&[along_u, along_v], true).is_none());
}

#[test]
fn loops_that_cross_are_not_a_strip() {
    let lower = graph_loop(0.0, |u| 0.4 + 0.9 * (2.0 * u).sin(), false);
    let upper = graph_loop(0.0, |_| 1.0, false);
    assert!(torus_strip(&[reversed(lower), upper], true).is_none());
}
