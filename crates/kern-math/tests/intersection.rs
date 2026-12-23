//! Phase-5 gate: every reported intersection point must lie on both inputs
//! within `CONFUSION` (1e-7). The pairs here are the simple ones first: lines
//! with planes, cylinders, cones, spheres, tori and conics, conics with
//! conics, and B-spline curves and patches.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::FRAC_PI_4;

use kern_math::{
    BSplineCurve, BSplineSurface, CONFUSION, Circle, Cone, Curve, CurveRef, Cylinder, Ellipse,
    Frame, Hyperbola, IntersectError, KnotData, Line, Parabola, Plane, Sphere, Surface, SurfaceRef,
    Torus, Vec3, intersect_curve_surface, intersect_curves, sample_surface_surface,
};

fn line(origin: Vec3, direction: Vec3) -> Curve {
    Curve::Line(Line::new(origin, direction).unwrap())
}

fn circle(center: Vec3, radius: f64) -> Curve {
    Curve::Circle(Circle::new(Frame::new(center, Vec3::Z).unwrap(), radius).unwrap())
}

fn plane(origin: Vec3, normal: Vec3) -> Surface {
    Surface::Plane(Plane::new(Frame::new(origin, normal).unwrap()))
}

fn sphere(center: Vec3, radius: f64) -> Surface {
    Surface::Sphere(Sphere::new(Frame::new(center, Vec3::Z).unwrap(), radius).unwrap())
}

fn cylinder(origin: Vec3, radius: f64) -> Surface {
    Surface::Cylinder(Cylinder::new(Frame::new(origin, Vec3::Z).unwrap(), radius).unwrap())
}

fn torus(center: Vec3, major: f64, minor: f64) -> Surface {
    Surface::Torus(Torus::new(Frame::new(center, Vec3::Z).unwrap(), major, minor).unwrap())
}

fn straight_bspline(from: Vec3, to: Vec3) -> BSplineCurve {
    BSplineCurve::new(
        1,
        vec![from, to],
        None,
        &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
    )
    .unwrap()
}

fn assert_curve_curve(a: &Curve, b: &Curve, expected: usize) {
    let hits = intersect_curves(CurveRef::Elementary(a), CurveRef::Elementary(b)).unwrap();
    assert_eq!(hits.len(), expected, "hits: {hits:?}");
    for hit in &hits {
        assert!(
            hit.point.distance(a.point(hit.t1).unwrap()) <= CONFUSION,
            "hit {hit:?} is not on the first curve"
        );
        assert!(
            hit.point.distance(b.point(hit.t2).unwrap()) <= CONFUSION,
            "hit {hit:?} is not on the second curve"
        );
    }
}

#[test]
fn lines_meet_lines_at_one_point_or_not_at_all() {
    let x_axis = line(Vec3::ZERO, Vec3::X);
    let y_axis = line(Vec3::ZERO, Vec3::Y);
    assert_curve_curve(&x_axis, &y_axis, 1);
    let offset = line(Vec3::new(0.0, 1.0, 0.0), Vec3::X);
    assert_curve_curve(&x_axis, &offset, 0);
    let skew = line(Vec3::new(0.0, 1.0, 1.0), Vec3::Y);
    assert_curve_curve(&x_axis, &skew, 0);
}

#[test]
fn a_line_crosses_circles_ellipses_and_a_bspline() {
    let x_axis = line(Vec3::ZERO, Vec3::X);
    assert_curve_curve(&x_axis, &circle(Vec3::ZERO, 5.0), 2);
    let ellipse =
        Curve::Ellipse(Ellipse::new(Frame::new(Vec3::ZERO, Vec3::Z).unwrap(), 5.0, 3.0).unwrap());
    assert_curve_curve(&x_axis, &ellipse, 2);
    let spline = CurveRef::Spline(&straight_bspline(
        Vec3::new(-10.0, -5.0, 0.0),
        Vec3::new(10.0, 5.0, 0.0),
    ));
    let hits = intersect_curves(CurveRef::Elementary(&x_axis), spline).unwrap();
    assert_eq!(hits.len(), 1, "the diagonal spline crosses the line once");
    assert!(hits[0].point.norm() <= CONFUSION);
}

#[test]
fn a_line_grazing_an_ellipse_plane_reports_only_the_piercing_point() {
    let ellipse =
        Curve::Ellipse(Ellipse::new(Frame::new(Vec3::ZERO, Vec3::Z).unwrap(), 2.0, 1.0).unwrap());
    // The line pierces z = 0 at the ellipse vertex (2, 0, 0). Its projection
    // grazes the ellipse there; the true line meets the plane only once.
    let grazing = line(Vec3::new(2.0, 0.0, 0.0), Vec3::new(1.0e-7, 1.0, 1.0e-7));
    let hits = intersect_curves(
        CurveRef::Elementary(&grazing),
        CurveRef::Elementary(&ellipse),
    )
    .unwrap();
    assert_eq!(hits.len(), 1, "hits: {hits:?}");
    assert!(hits[0].point.distance(Vec3::new(2.0, 0.0, 0.0)) <= CONFUSION);
}

#[test]
fn a_line_crosses_hyperbolas_and_parabolas() {
    let plane = Frame::new(Vec3::ZERO, Vec3::Z).unwrap();
    // x^2/4 - y^2/9 = 1: the x axis cuts both sides of the right branch in
    // its vertex, a line one unit off the plane misses even though its
    // projection crosses, and the y axis misses the curve completely.
    let hyperbola = Curve::Hyperbola(Hyperbola::new(plane, 4.0, 3.0).unwrap());
    let level = |height: f64| line(Vec3::new(0.0, 0.0, height), Vec3::X);
    assert_curve_curve(&level(0.0), &hyperbola, 1);
    assert_curve_curve(&level(1.0), &hyperbola, 0);
    assert_curve_curve(&line(Vec3::ZERO, Vec3::Y), &hyperbola, 0);
    // y = 3 meets the branch once, at (4*sqrt(2), 3).
    let across = line(Vec3::new(0.0, 3.0, 0.0), Vec3::X);
    let hits = intersect_curves(
        CurveRef::Elementary(&across),
        CurveRef::Elementary(&hyperbola),
    )
    .unwrap();
    assert_eq!(hits.len(), 1, "hits: {hits:?}");
    assert!((hits[0].point.x - 4.0 * 2.0_f64.sqrt()).abs() <= CONFUSION);

    // y = x^2/4: the x axis touches the vertex, the line x = 1 crosses twice.
    let parabola = Curve::Parabola(Parabola::new(plane, 1.0).unwrap());
    assert_curve_curve(&level(0.0), &parabola, 1);
    assert_curve_curve(&level(1.0), &parabola, 0);
    let upright = line(Vec3::new(1.0, 0.0, 0.0), Vec3::Y);
    let hits = intersect_curves(
        CurveRef::Elementary(&upright),
        CurveRef::Elementary(&parabola),
    )
    .unwrap();
    assert_eq!(hits.len(), 2, "hits: {hits:?}");
    for hit in &hits {
        assert!((hit.point.x - 1.0).abs() <= CONFUSION);
        assert!((hit.point.y.abs() - 2.0).abs() <= CONFUSION);
    }
}

#[test]
fn a_spline_tangent_to_a_line_gives_one_point() {
    // A quadratic arc y = 1 - 2t + 2t^2 (control points (-5,1,0), (0,-1,0),
    // (5,1,0)) dips to y = 0 at its vertex: it touches the x-axis once.
    let arc = BSplineCurve::new(
        2,
        vec![
            Vec3::new(-5.0, 1.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(5.0, 1.0, 0.0),
        ],
        None,
        &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
    )
    .unwrap();
    let x_axis = line(Vec3::ZERO, Vec3::X);
    let hits = intersect_curves(CurveRef::Elementary(&x_axis), CurveRef::Spline(&arc)).unwrap();
    assert_eq!(hits.len(), 1, "hits: {hits:?}");
    assert!(hits[0].point.norm() <= CONFUSION);
    // Raised to a clear gap the same arc misses the line entirely.
    let above = BSplineCurve::new(
        2,
        vec![
            Vec3::new(-5.0, 3.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(5.0, 3.0, 0.0),
        ],
        None,
        &KnotData::new(vec![0.0, 1.0], vec![3, 3]),
    )
    .unwrap();
    assert!(
        intersect_curves(CurveRef::Elementary(&x_axis), CurveRef::Spline(&above))
            .unwrap()
            .is_empty()
    );
    // A spline that runs along the line shares a whole curve with it.
    let along = straight_bspline(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0));
    let error =
        intersect_curves(CurveRef::Elementary(&x_axis), CurveRef::Spline(&along)).unwrap_err();
    assert_eq!(error, IntersectError::Coincident);
}

#[test]
fn two_circles_meet_in_two_points() {
    let first = circle(Vec3::ZERO, 5.0);
    let second = circle(Vec3::new(6.0, 0.0, 0.0), 5.0);
    let hits =
        intersect_curves(CurveRef::Elementary(&first), CurveRef::Elementary(&second)).unwrap();
    assert_eq!(hits.len(), 2);
    for hit in &hits {
        assert!((hit.point.x - 3.0).abs() <= CONFUSION);
        assert!((hit.point.y.abs() - 4.0).abs() <= CONFUSION);
        assert!(hit.point.z.abs() <= CONFUSION);
    }
}

#[test]
fn a_line_tangent_to_a_circle_gives_one_point() {
    let tangent = line(Vec3::new(0.0, 5.0, 0.0), Vec3::X);
    assert_curve_curve(&tangent, &circle(Vec3::ZERO, 5.0), 1);
    let missing = line(Vec3::new(0.0, 6.0, 0.0), Vec3::X);
    assert_curve_curve(&missing, &circle(Vec3::ZERO, 5.0), 0);
    // A line across the circle's plane, not in it: one crossing of the disk.
    let upright = line(Vec3::new(5.0, 0.0, -3.0), Vec3::Z);
    assert_curve_curve(&upright, &circle(Vec3::ZERO, 5.0), 1);
    let beside = line(Vec3::new(4.0, 0.0, -3.0), Vec3::Z);
    assert_curve_curve(&beside, &circle(Vec3::ZERO, 5.0), 0);
}

#[test]
fn two_circles_in_crossing_planes_meet_on_their_plane_line() {
    let flat = circle(Vec3::ZERO, 5.0);
    // A circle in the plane x = 1 with radius sqrt(24): its points at z = 0
    // are (1, +-sqrt(24), 0), which lie on the flat circle too.
    let upright = Curve::Circle(
        Circle::new(
            Frame::new(Vec3::new(1.0, 0.0, 0.0), Vec3::X).unwrap(),
            24.0_f64.sqrt(),
        )
        .unwrap(),
    );
    let hits =
        intersect_curves(CurveRef::Elementary(&flat), CurveRef::Elementary(&upright)).unwrap();
    assert_eq!(hits.len(), 2, "hits: {hits:?}");
    for hit in &hits {
        assert!((hit.point.x - 1.0).abs() <= CONFUSION);
        assert!((hit.point.y.abs() - 24.0_f64.sqrt()).abs() <= CONFUSION);
        assert!(hit.point.z.abs() <= CONFUSION);
        assert!(hit.point.distance(flat.point(hit.t1).unwrap()) <= CONFUSION);
        assert!(hit.point.distance(upright.point(hit.t2).unwrap()) <= CONFUSION);
    }
    // The same circle moved off the flat plane misses it.
    let clear = Curve::Circle(
        Circle::new(
            Frame::new(Vec3::new(2.0, 0.0, 0.0), Vec3::X).unwrap(),
            24.0_f64.sqrt(),
        )
        .unwrap(),
    );
    assert_curve_curve(&flat, &clear, 0);
}

#[test]
fn nearly_parallel_ellipses_are_decided_without_a_zero_line() {
    // Two ellipses carried by nearly antiparallel planes 0.4046 apart, as
    // met by two offset flanks of a gear and a perpendicular cylinder. The
    // cross product of the plane normals is far below `CONFUSION`, so it
    // cannot name an intersection line; the gap still proves them disjoint.
    let first = Curve::Ellipse(
        Ellipse::new(
            Frame::with_x(
                Vec3::new(3.236_580_277_881_441_4, 0.0, 9.0),
                Vec3::new(-0.062_456_020_207_260_86, -0.998_047_717_065_607_1, 0.0),
                Vec3::new(0.998_047_717_065_607_2, -0.062_456_020_207_260_87, 0.0),
            )
            .unwrap(),
            20.014_083_443_867_6,
            1.25,
        )
        .unwrap(),
    );
    let second = Curve::Ellipse(
        Ellipse::new(
            Frame::with_x(
                Vec3::new(-3.236_580_277_506_196_7, 0.0, 9.0),
                Vec3::new(0.062_456_020_205_551_81, 0.998_047_717_065_714_2, 0.0),
                Vec3::new(-0.998_047_717_065_714_2, 0.062_456_020_205_551_81, 0.0),
            )
            .unwrap(),
            20.014_083_444_415_27,
            1.25,
        )
        .unwrap(),
    );
    assert_curve_curve(&first, &second, 0);
    // The same pair in truly parallel planes (one flipped normal): still no
    // meeting, and still no zero direction from the plane line.
    let flipped = Curve::Ellipse(
        Ellipse::new(
            Frame::with_x(
                Vec3::new(-3.236_580_277_506_196_7, 0.0, 9.0),
                Vec3::new(-0.062_456_020_205_551_81, -0.998_047_717_065_714_2, 0.0),
                Vec3::new(-0.998_047_717_065_714_2, 0.062_456_020_205_551_81, 0.0),
            )
            .unwrap(),
            20.014_083_444_415_27,
            1.25,
        )
        .unwrap(),
    );
    assert_curve_curve(&first, &flipped, 0);
}

#[test]
fn tangent_and_concentric_circles_are_decided() {
    let first = circle(Vec3::ZERO, 5.0);
    let touching = circle(Vec3::new(10.0, 0.0, 0.0), 5.0);
    assert_curve_curve(&first, &touching, 1);
    let apart = circle(Vec3::new(11.0, 0.0, 0.0), 5.0);
    assert_curve_curve(&first, &apart, 0);
    let inside = circle(Vec3::new(1.0, 0.0, 0.0), 2.0);
    assert_curve_curve(&first, &inside, 0);
    let same = circle(Vec3::ZERO, 5.0);
    let error =
        intersect_curves(CurveRef::Elementary(&first), CurveRef::Elementary(&same)).unwrap_err();
    assert_eq!(error, IntersectError::Coincident);
    let other = circle(Vec3::ZERO, 4.0);
    assert_curve_curve(&first, &other, 0);
}

fn assert_curve_surface(curve: &Curve, surface: &Surface, expected: usize) {
    let hits =
        intersect_curve_surface(CurveRef::Elementary(curve), SurfaceRef::Elementary(surface))
            .unwrap();
    assert_eq!(hits.len(), expected, "hits: {hits:?}");
    for hit in &hits {
        assert!(
            hit.point.distance(curve.point(hit.t).unwrap()) <= CONFUSION,
            "hit {hit:?} is not on the curve"
        );
        assert!(
            hit.point.distance(surface.point(hit.u, hit.v).unwrap()) <= CONFUSION,
            "hit {hit:?} is not on the surface"
        );
    }
}

#[test]
fn a_line_meets_a_plane_at_one_point() {
    let z_line = line(Vec3::new(0.0, 0.0, -10.0), Vec3::Z);
    assert_curve_surface(&z_line, &plane(Vec3::new(0.0, 0.0, 3.0), Vec3::Z), 1);
}

#[test]
fn a_line_crosses_a_sphere_at_two_points() {
    let x_line = line(Vec3::ZERO, Vec3::X);
    assert_curve_surface(&x_line, &sphere(Vec3::ZERO, 5.0), 2);
}

#[test]
fn a_line_tangent_to_a_sphere_reports_one_point() {
    let tangent = line(Vec3::new(0.0, 0.0, 5.0), Vec3::X);
    let hits = intersect_curve_surface(
        CurveRef::Elementary(&tangent),
        SurfaceRef::Elementary(&sphere(Vec3::ZERO, 5.0)),
    )
    .unwrap();
    assert_eq!(hits.len(), 1, "hits: {hits:?}");
    assert!(hits[0].point.distance(Vec3::new(0.0, 0.0, 5.0)) <= CONFUSION);
}

#[test]
fn a_line_crosses_a_cylinder_and_a_cone() {
    let y_line = line(Vec3::ZERO, Vec3::Y);
    assert_curve_surface(&y_line, &cylinder(Vec3::ZERO, 2.0), 2);
    let x_at_one = line(Vec3::new(0.0, 0.0, 1.0), Vec3::X);
    let cone =
        Surface::Cone(Cone::new(Frame::new(Vec3::ZERO, Vec3::Z).unwrap(), 2.0, FRAC_PI_4).unwrap());
    assert_curve_surface(&x_at_one, &cone, 2);
}

#[test]
fn a_line_through_the_tube_of_a_torus_crosses_twice() {
    let z_line = line(Vec3::new(5.0, 0.0, -5.0), Vec3::Z);
    assert_curve_surface(&z_line, &torus(Vec3::ZERO, 5.0, 1.0), 2);
}

#[test]
fn a_curve_that_lies_on_a_surface_is_called_coincident() {
    let equator = circle(Vec3::ZERO, 5.0);
    let error = intersect_curve_surface(
        CurveRef::Elementary(&equator),
        SurfaceRef::Elementary(&sphere(Vec3::ZERO, 5.0)),
    )
    .unwrap_err();
    assert_eq!(error, IntersectError::Coincident);

    let x_axis = line(Vec3::ZERO, Vec3::X);
    let error = intersect_curve_surface(
        CurveRef::Elementary(&x_axis),
        SurfaceRef::Elementary(&plane(Vec3::ZERO, Vec3::Z)),
    )
    .unwrap_err();
    assert_eq!(error, IntersectError::Coincident);
}

#[test]
fn a_bspline_curve_meets_a_plane() {
    let spline = straight_bspline(Vec3::new(0.0, -5.0, -2.0), Vec3::new(0.0, 5.0, 2.0));
    let hits = intersect_curve_surface(
        CurveRef::Spline(&spline),
        SurfaceRef::Elementary(&plane(Vec3::ZERO, Vec3::Z)),
    )
    .unwrap();
    assert_eq!(hits.len(), 1, "hits: {hits:?}");
    assert!(hits[0].point.z.abs() <= CONFUSION);
}

fn assert_on_both(hits: &[kern_math::SurfaceSurfaceHit], a: &Surface, b: &Surface, minimum: usize) {
    assert!(
        hits.len() >= minimum,
        "only {} surface/surface hits",
        hits.len()
    );
    for hit in hits {
        assert!(
            hit.point.distance(a.point(hit.u1, hit.v1).unwrap()) <= CONFUSION,
            "hit {hit:?} is not on the first surface"
        );
        assert!(
            hit.point.distance(b.point(hit.u2, hit.v2).unwrap()) <= CONFUSION,
            "hit {hit:?} is not on the second surface"
        );
    }
}

#[test]
fn planes_meet_in_a_line() {
    let first = plane(Vec3::ZERO, Vec3::Z);
    let second = plane(Vec3::ZERO, Vec3::X);
    let hits = sample_surface_surface(
        SurfaceRef::Elementary(&first),
        SurfaceRef::Elementary(&second),
    )
    .unwrap();
    assert_on_both(&hits, &first, &second, 4);
    for hit in &hits {
        assert!(hit.point.z.abs() <= CONFUSION);
        assert!(hit.point.x.abs() <= CONFUSION);
    }
}

#[test]
fn a_plane_cuts_a_sphere_in_a_circle() {
    let cutting = plane(Vec3::ZERO, Vec3::Z);
    let ball = sphere(Vec3::ZERO, 5.0);
    let hits = sample_surface_surface(
        SurfaceRef::Elementary(&cutting),
        SurfaceRef::Elementary(&ball),
    )
    .unwrap();
    assert_on_both(&hits, &cutting, &ball, 8);
    for hit in &hits {
        assert!((hit.point.norm() - 5.0).abs() <= CONFUSION);
    }
}

#[test]
fn a_plane_cuts_a_cylinder_in_two_lines() {
    let cutting = plane(Vec3::ZERO, Vec3::Y);
    let tube = cylinder(Vec3::ZERO, 2.0);
    let hits = sample_surface_surface(
        SurfaceRef::Elementary(&cutting),
        SurfaceRef::Elementary(&tube),
    )
    .unwrap();
    assert_on_both(&hits, &cutting, &tube, 4);
    for hit in &hits {
        assert!(hit.point.y.abs() <= CONFUSION);
        assert!((hit.point.x.abs() - 2.0).abs() <= CONFUSION);
    }
}

#[test]
fn a_sphere_and_a_cylinder_cross_in_two_circles() {
    let ball = sphere(Vec3::ZERO, 5.0);
    let tube = cylinder(Vec3::ZERO, 3.0);
    let hits = sample_surface_surface(SurfaceRef::Elementary(&ball), SurfaceRef::Elementary(&tube))
        .unwrap();
    assert_on_both(&hits, &ball, &tube, 4);
    let mut up = false;
    let mut down = false;
    for hit in &hits {
        assert!((hit.point.norm() - 5.0).abs() <= CONFUSION);
        let radial = (hit.point.x * hit.point.x + hit.point.y * hit.point.y).sqrt();
        assert!((radial - 3.0).abs() <= CONFUSION);
        assert!((hit.point.z.abs() - 4.0).abs() <= CONFUSION);
        if hit.point.z > 0.0 {
            up = true;
        } else {
            down = true;
        }
    }
    assert!(up && down, "only one of the two circles was found");
}

#[test]
fn a_plane_cuts_a_torus_in_two_circles() {
    let cutting = plane(Vec3::ZERO, Vec3::Z);
    let ring = torus(Vec3::ZERO, 5.0, 1.0);
    let hits = sample_surface_surface(
        SurfaceRef::Elementary(&cutting),
        SurfaceRef::Elementary(&ring),
    )
    .unwrap();
    assert_on_both(&hits, &cutting, &ring, 4);
    for hit in &hits {
        let radial = (hit.point.x * hit.point.x + hit.point.y * hit.point.y).sqrt();
        assert!(
            (radial - 4.0).abs() <= 10.0 * CONFUSION || (radial - 6.0).abs() <= 10.0 * CONFUSION,
            "radial {radial}"
        );
        assert!(hit.point.z.abs() <= 10.0 * CONFUSION);
    }
}

#[test]
fn a_bspline_patch_meets_a_plane() {
    let patch = BSplineSurface::new(
        1,
        1,
        vec![
            vec![Vec3::new(-2.5, -2.5, -1.0), Vec3::new(-2.5, 2.5, -1.0)],
            vec![Vec3::new(2.5, -2.5, 1.0), Vec3::new(2.5, 2.5, 1.0)],
        ],
        None,
        &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
        &KnotData::new(vec![0.0, 1.0], vec![2, 2]),
    )
    .unwrap();
    let cutting = plane(Vec3::ZERO, Vec3::Z);
    let hits = sample_surface_surface(SurfaceRef::Spline(&patch), SurfaceRef::Elementary(&cutting))
        .unwrap();
    assert!(hits.len() >= 4, "only {} hits", hits.len());
    for hit in &hits {
        assert!(hit.point.z.abs() <= CONFUSION);
        assert!(hit.point.distance(patch.point(hit.u1, hit.v1).unwrap()) <= CONFUSION);
    }
}

#[test]
fn the_same_plane_twice_is_called_coincident() {
    let first = plane(Vec3::ZERO, Vec3::Z);
    let second = plane(Vec3::new(0.0, 0.0, 0.0), Vec3::Z);
    let error = sample_surface_surface(
        SurfaceRef::Elementary(&first),
        SurfaceRef::Elementary(&second),
    )
    .unwrap_err();
    assert_eq!(error, IntersectError::Coincident);
}
