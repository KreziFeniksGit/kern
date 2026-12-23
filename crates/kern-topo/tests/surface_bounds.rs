//! Exact boxes of B-spline faces: convex-hull bounds must cover the surface
//! without trimming errors, and interior extremes must be found tightly for
//! polynomial and rational surfaces, refined and unclamped knots, and trimmed
//! or complementary domains.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::{BSplineSurface, KnotData, Vec3};
use kern_topo::{FaceDomain, FaceSurface, Shape, bounds, bspline_extreme_parameters};

fn surface_shape(surface: BSplineSurface, domain: FaceDomain) -> Shape {
    let mut shape = Shape::new();
    shape.add_face(FaceSurface::BSpline(surface), domain, true, Vec::new());
    shape
}

fn rectangle() -> FaceDomain {
    FaceDomain::Rectangle {
        u0: 0.0,
        u1: 1.0,
        v0: 0.0,
        v1: 1.0,
    }
}

fn assert_bounds(shape: &Shape, low: Vec3, high: Vec3, tolerance: f64, what: &str) {
    let (got_low, got_high) = bounds(shape).expect("the face bounds");
    for axis in 0..3 {
        let got = [got_low.x, got_low.y, got_low.z][axis];
        let want = [low.x, low.y, low.z][axis];
        assert!(
            got <= want + tolerance && got >= want - tolerance,
            "{what}: low axis {axis} is {got}, expected about {want}"
        );
        let got = [got_high.x, got_high.y, got_high.z][axis];
        let want = [high.x, high.y, high.z][axis];
        assert!(
            got >= want - tolerance && got <= want + tolerance,
            "{what}: high axis {axis} is {got}, expected about {want}"
        );
    }
}

/// `x = 10u`, `y = 10v`, `z = 16 u (1-u) v (1-v)`: a quadratic bump with
/// its only maximum at the interior point `(0.5, 0.5)`.
fn bump_surface() -> BSplineSurface {
    let xs = [0.0, 5.0, 10.0];
    let ys = [0.0, 5.0, 10.0];
    let zs = [0.0, 2.0, 0.0];
    let poles = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| Vec3::new(xs[i], ys[j], zs[i] * zs[j]))
                .collect()
        })
        .collect();
    let knots = |degree: usize| KnotData::new(vec![0.0, 1.0], vec![degree + 1, degree + 1]);
    BSplineSurface::new(2, 2, poles, None, &knots(2), &knots(2)).expect("the bump surface")
}

#[test]
fn interior_polynomial_peak_is_bounded_tightly_and_reported() {
    let shape = surface_shape(bump_surface(), rectangle());
    assert_bounds(
        &shape,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(10.0, 10.0, 1.0),
        1e-7,
        "quadratic bump",
    );
    let face = shape.faces()[0].clone();
    let params = bspline_extreme_parameters(&face);
    let surface = match &face.surface {
        FaceSurface::BSpline(surface) => surface,
        _ => panic!("the face is a B-spline"),
    };
    let peak = params
        .iter()
        .map(|&(u, v)| surface.point(u, v).unwrap().z)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        peak >= 1.0 - 1e-9,
        "the interior peak is among the extreme parameters (best z {peak})"
    );
}

#[test]
fn rational_surface_peak_is_bounded_tightly() {
    let xs = [0.0, 5.0, 10.0];
    let ys = [0.0, 5.0];
    let zs = [0.0, 2.0, 0.0];
    let ws = [1.0, 2.0, 0.75];
    let poles = (0..3)
        .map(|i| (0..2).map(|j| Vec3::new(xs[i], ys[j], zs[i])).collect())
        .collect();
    let weights = (0..3).map(|i| vec![ws[i], ws[i]]).collect();
    let knots_u = KnotData::new(vec![0.0, 1.0], vec![3, 3]);
    let knots_v = KnotData::new(vec![0.0, 1.0], vec![2, 2]);
    let surface = BSplineSurface::new(2, 1, poles, Some(weights), &knots_u, &knots_v)
        .expect("the rational surface");
    let shape = surface_shape(surface, rectangle());
    let (got_low, got_high) = bounds(&shape).unwrap();
    let surface = match &shape.faces()[0].surface {
        FaceSurface::BSpline(surface) => surface,
        _ => panic!("the face is a B-spline"),
    };
    // A dense scan gives both a lower bound on the true maximum (so the
    // reported box must cover it) and a close reference value for tightness.
    let mut scan_max = f64::NEG_INFINITY;
    let mut scan_min = f64::INFINITY;
    for k in 0..=20_000 {
        let u = k as f64 / 20_000.0;
        for v in [0.0, 0.5, 1.0] {
            let z = surface.point(u, v).unwrap().z;
            scan_max = scan_max.max(z);
            scan_min = scan_min.min(z);
        }
    }
    assert!(
        got_high.z >= scan_max && got_low.z <= scan_min,
        "the box z range {}..{} must cover the scan {}..{}",
        got_low.z,
        got_high.z,
        scan_min,
        scan_max
    );
    assert!(
        got_high.z - scan_max <= 1e-6,
        "the box top {} is looser than the scan maximum {}",
        got_high.z,
        scan_max
    );
    assert!(
        scan_min - got_low.z <= 1e-6,
        "the box bottom {} is looser than the scan minimum {}",
        got_low.z,
        scan_min
    );
}

#[test]
fn unclamped_knots_are_refined_and_bounded() {
    let rows = [
        [Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 5.0, 0.0)],
        [Vec3::new(4.0, 0.0, 3.0), Vec3::new(4.0, 5.0, 3.0)],
        [Vec3::new(9.0, 0.0, 2.0), Vec3::new(9.0, 5.0, 2.0)],
        [Vec3::new(12.0, 0.0, 1.0), Vec3::new(12.0, 5.0, 1.0)],
    ];
    let knots_u = KnotData::new(vec![-1.0, 0.0, 0.5, 1.0, 2.0], vec![1, 2, 1, 2, 1]);
    let knots_v = KnotData::new(vec![0.0, 1.0], vec![2, 2]);
    let surface = BSplineSurface::new(
        2,
        1,
        rows.into_iter().map(Vec::from).collect(),
        None,
        &knots_u,
        &knots_v,
    )
    .expect("the unclamped surface");
    let shape = surface_shape(surface, rectangle());
    let (got_low, got_high) = bounds(&shape).unwrap();
    let surface = match &shape.faces()[0].surface {
        FaceSurface::BSpline(surface) => surface,
        _ => panic!("the face is a B-spline"),
    };
    let mut scan_low = [f64::INFINITY; 3];
    let mut scan_high = [f64::NEG_INFINITY; 3];
    for k in 0..=20_000 {
        let u = k as f64 / 20_000.0;
        for v in [0.0, 0.5, 1.0] {
            let point = surface.point(u, v).unwrap();
            for (axis, value) in [point.x, point.y, point.z].into_iter().enumerate() {
                scan_low[axis] = scan_low[axis].min(value);
                scan_high[axis] = scan_high[axis].max(value);
            }
        }
    }
    let got_low = [got_low.x, got_low.y, got_low.z];
    let got_high = [got_high.x, got_high.y, got_high.z];
    for axis in 0..3 {
        assert!(
            got_low[axis] <= scan_low[axis] && got_high[axis] >= scan_high[axis],
            "axis {axis}: box {}..{} must cover scan {}..{}",
            got_low[axis],
            got_high[axis],
            scan_low[axis],
            scan_high[axis]
        );
        assert!(
            scan_low[axis] - got_low[axis] <= 1e-6 && got_high[axis] - scan_high[axis] <= 1e-6,
            "axis {axis}: box {}..{} is loose against scan {}..{}",
            got_low[axis],
            got_high[axis],
            scan_low[axis],
            scan_high[axis]
        );
    }
}

#[test]
fn trimmed_domain_ignores_surface_outside_its_outer_loop() {
    let outer = vec![(0.0, 0.0), (0.25, 0.0), (0.25, 1.0), (0.0, 1.0)];
    let domain = FaceDomain::Trimmed { loops: vec![outer] };
    let shape = surface_shape(bump_surface(), domain);
    // On u <= 0.25 the bump peaks at u = 0.25: z = 16*0.25*0.75*v*(1-v),
    // whose maximum is 3/4 at v = 1/2.
    assert_bounds(
        &shape,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(2.5, 10.0, 0.75),
        1e-7,
        "trimmed strip",
    );
}

#[test]
fn a_hole_removes_the_peak_inside_it() {
    let outer = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let hole = vec![(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)];
    let domain = FaceDomain::Trimmed {
        loops: vec![outer, hole],
    };
    let shape = surface_shape(bump_surface(), domain);
    // The removed square contains the peak at (0.5, 0.5). On its boundary
    // `z = 16*u*(1-u)*v*(1-v)` reaches 3/4 at the edge midpoints.
    assert_bounds(
        &shape,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(10.0, 10.0, 0.75),
        1e-6,
        "trimmed with hole",
    );
    let face = shape.faces()[0].clone();
    for (u, v) in bspline_extreme_parameters(&face) {
        assert!(
            kern_topo::face_domain_contains(&face, u, v),
            "extreme parameter ({u}, {v}) must stay inside the kept region"
        );
        let surface = match &face.surface {
            FaceSurface::BSpline(surface) => surface,
            _ => panic!("the face is a B-spline"),
        };
        assert!(
            surface.point(u, v).unwrap().z <= 0.75 + 1e-6,
            "extreme parameter ({u}, {v}) lies in the removed hole"
        );
    }
}

#[test]
fn complementary_domain_keeps_the_chart_outside_its_loops() {
    let loop_ring = vec![(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)];
    let domain = FaceDomain::Complement {
        loops: vec![loop_ring],
    };
    let shape = surface_shape(bump_surface(), domain);
    // Complementary domains keep the chart outside their loops, so the
    // squared-off removed region again hides the bump's peak.
    assert_bounds(
        &shape,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(10.0, 10.0, 0.75),
        1e-6,
        "complementary domain",
    );
}
