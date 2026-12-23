//! A ruled wall and its two planar caps over a degree-1 profile whose first
//! span is much longer than the rest. OCCT's default face and solid mass
//! integration samples a degree-1 B-spline p-curve with one fixed-order uniform
//! Gauss rule over the trim range, ignoring interior knots. If the knot vector
//! spaces spans by geometric length, the long span takes almost the whole range
//! and the many short chords fall between Gauss nodes; on an undercut gear this
//! cost about 2.5e-5 of the volume. Spacing the knots uniformly per span keeps
//! each span weighted alike, without moving a single pole.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_step::{read, write};
use kern_topo::{EdgeCurve, make_prism_profile_chained, measure};

fn uniform_spacing(knots: &[f64]) -> bool {
    let mut distinct: Vec<f64> = Vec::new();
    for &knot in knots {
        if distinct.last().is_none_or(|last| *last != knot) {
            distinct.push(knot);
        }
    }
    if distinct.len() < 2 {
        return true;
    }
    let first = distinct[1] - distinct[0];
    let tolerance = 1e-9 * first.abs().max(1.0);
    distinct
        .windows(2)
        .all(|pair| ((pair[1] - pair[0]) - first).abs() <= tolerance)
}

#[test]
fn a_ruled_polyline_with_one_long_span_writes_uniform_knots() {
    // One 3 mm radial span then forty 0.02 mm chords, closed by three straight
    // sides; the long span plus the chords form one chained B-spline edge and
    // one ruled B-spline wall.
    let mut corners = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
    for step in 1..=40 {
        let x = 3.0 + 0.8 * f64::from(step) / 40.0;
        let y = 0.02 * (f64::from(step) * 0.25).sin();
        corners.push(Vec3::new(x, y, 0.0));
    }
    corners.push(Vec3::new(3.8, 1.0, 0.0));
    corners.push(Vec3::new(0.0, 1.0, 0.0));
    let arcs = vec![None; corners.len()];
    let chain = 0..41;
    let chains = [chain];
    let shape =
        make_prism_profile_chained(&corners, &arcs, &chains, Vec3::new(0.0, 0.0, 2.0)).unwrap();
    let before = measure(&shape).unwrap();
    let text = write(&shape).unwrap();
    assert!(
        text.contains("B_SPLINE_CURVE_WITH_KNOTS"),
        "the chained polyline should be written as a B-spline curve"
    );
    let again = read(&text).unwrap();
    let after = measure(&again).unwrap();
    let relative = |got: f64, expected: f64| (got - expected).abs() / expected.abs().max(1e-12);
    assert!(
        relative(after.volume, before.volume) <= 1e-6,
        "volume {} vs {}",
        after.volume,
        before.volume
    );
    assert!(
        relative(after.area, before.area) <= 1e-6,
        "area {} vs {}",
        after.area,
        before.area
    );
    let mut checked = 0usize;
    for edge in again.edges() {
        if let EdgeCurve::BSpline(spline) = &edge.curve {
            if spline.degree() == 1 && spline.weights().is_none() {
                checked += 1;
                assert!(
                    uniform_spacing(spline.expanded_knots()),
                    "degree-1 polyline knots are not uniformly spaced: {:?}",
                    spline.expanded_knots()
                );
            }
        }
    }
    assert!(checked > 0, "no degree-1 polyline edge was read back");
}

#[test]
fn a_span_three_times_the_median_is_split_into_its_own_strip() {
    // A 0.06 mm first span followed by forty 0.02 mm chords: the long span is
    // only three times the median, but it must still be its own one-span strip
    // so its Gauss nodes do not share a chunk with the tiny chords.
    let mut corners = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.06, 0.0, 0.0)];
    for step in 1..=40 {
        let x = 0.06 + 0.02 * f64::from(step);
        let y = 0.004 * (f64::from(step) * 0.25).sin();
        corners.push(Vec3::new(x, y, 0.0));
    }
    corners.push(Vec3::new(0.86, 0.2, 0.0));
    corners.push(Vec3::new(0.0, 0.2, 0.0));
    let arcs = vec![None; corners.len()];
    let chain = 0..41;
    let chains = [chain];
    let shape =
        make_prism_profile_chained(&corners, &arcs, &chains, Vec3::new(0.0, 0.0, 1.0)).unwrap();
    let before = measure(&shape).unwrap();
    let text = write(&shape).unwrap();
    assert!(
        text.contains("(2,2),(2,2)"),
        "the long span should be written as a single-span strip"
    );
    let again = read(&text).unwrap();
    let after = measure(&again).unwrap();
    let relative = |got: f64, expected: f64| (got - expected).abs() / expected.abs().max(1e-12);
    assert!(
        relative(after.volume, before.volume) <= 1e-6,
        "volume {} vs {}",
        after.volume,
        before.volume
    );
    assert!(
        relative(after.area, before.area) <= 1e-6,
        "area {} vs {}",
        after.area,
        before.area
    );
}
