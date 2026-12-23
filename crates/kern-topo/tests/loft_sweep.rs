//! Lofts through planar polygon sections and sweeps along straight or polyline
//! paths, checked against closed-form volumes, areas and bounds.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_math::Vec3;
use kern_topo::{
    BooleanOp, FaceSurface, ShapeError, boolean, bounds, make_circle_loft, make_loft,
    make_loft_general, make_round_sweep, make_sweep, make_sweep_twisted, measure, validate,
};

fn point(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn square(x0: f64, y0: f64, size: f64, z: f64) -> Vec<Vec3> {
    vec![
        point(x0, y0, z),
        point(x0 + size, y0, z),
        point(x0 + size, y0 + size, z),
        point(x0, y0 + size, z),
    ]
}

fn assert_close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} but expected {want}"
    );
}

fn bounds_close(shape: &kern_topo::Shape, min: [f64; 3], max: [f64; 3]) {
    let (low, high) = bounds(shape).unwrap();
    for (index, (got, want)) in [low.x, low.y, low.z].into_iter().zip(min).enumerate() {
        assert_close(got, want, 1e-9, &format!("min[{index}]"));
    }
    for (index, (got, want)) in [high.x, high.y, high.z].into_iter().zip(max).enumerate() {
        assert_close(got, want, 1e-9, &format!("max[{index}]"));
    }
}

#[test]
fn a_square_frustum_matches_the_prismoid_formula_and_the_tester_case() {
    // ub_01: a 10 x 10 square at z = 0 lofted to a concentric 6 x 6 square at
    // z = 10. Volume = h/3 * (A1 + A2 + sqrt(A1 A2)); the lateral trapezoids
    // have slant height sqrt(10^2 + 2^2) = sqrt(104).
    let shape = make_loft(&[square(0.0, 0.0, 10.0, 0.0), square(2.0, 2.0, 6.0, 10.0)]).unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();
    let volume = 10.0 / 3.0 * (100.0 + 36.0 + 60.0);
    assert_close(mass.volume, volume, 1e-9, "volume");
    assert_close(mass.volume, 653.333333333333, 1e-6, "FreeCAD volume");
    let area = 100.0 + 36.0 + 4.0 * (10.0 + 6.0) / 2.0 * 104.0_f64.sqrt();
    assert_close(mass.area, area, 1e-9, "area");
    assert_close(mass.area, 462.337248869938, 1e-6, "FreeCAD area");
    assert_close(mass.center.x, 5.0, 1e-9, "centre x");
    assert_close(mass.center.y, 5.0, 1e-9, "centre y");
    bounds_close(&shape, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
}

#[test]
fn a_three_section_loft_sums_its_two_frustum_pieces() {
    // 10 -> 8 -> 4 squares over two 10 mm stages; each stage is a frustum.
    let shape = make_loft(&[
        square(0.0, 0.0, 10.0, 0.0),
        square(1.0, 1.0, 8.0, 10.0),
        square(3.0, 3.0, 4.0, 20.0),
    ])
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    let lower = 10.0 / 3.0 * (100.0 + 64.0 + 80.0);
    let upper = 10.0 / 3.0 * (64.0 + 16.0 + 32.0);
    assert_close(mass.volume, lower + upper, 1e-9, "volume");
    assert_eq!(shape.faces().len(), 2 + 2 * 4);
    bounds_close(&shape, [0.0, 0.0, 0.0], [10.0, 10.0, 20.0]);
}

#[test]
fn a_sheared_square_loft_is_a_prism_with_the_same_area_and_volume() {
    let top: Vec<Vec3> = square(0.0, 0.0, 10.0, 0.0)
        .into_iter()
        .map(|p| point(p.x + 5.0, p.y, 10.0))
        .collect();
    let shape = make_loft(&[square(0.0, 0.0, 10.0, 0.0), top]).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 1000.0, 1e-9, "volume");
    // Two lateral faces stay 10 x 10; the other two are sheared by (5, 0, 10).
    let area = 200.0 + 200.0 + 100.0 * 5.0_f64.sqrt();
    assert_close(mass.area, area, 1e-9, "area");
    bounds_close(&shape, [0.0, 0.0, 0.0], [15.0, 10.0, 10.0]);
}

#[test]
fn a_loft_between_a_flat_and_a_tilted_section_is_exact() {
    // The top square is tilted about the x axis: z = 10 + y / 2. The solid is
    // a wedge of width 10 whose y-z cross-section is a trapezoid of area
    // integral_0^10 (10 + y/2) dy = 125, so the volume is 1250.
    let bottom = square(0.0, 0.0, 10.0, 0.0);
    let top = vec![
        point(0.0, 0.0, 10.0),
        point(10.0, 0.0, 10.0),
        point(10.0, 10.0, 15.0),
        point(0.0, 10.0, 15.0),
    ];
    let shape = make_loft(&[bottom, top]).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 1250.0, 1e-9, "volume");
    // Bottom 100, tilted top 10 * sqrt(125), x = 0 and x = 10 trapezoids
    // 125 each, y = 0 wall 100 and y = 10 wall 150.
    let area = 100.0 + 10.0 * 125.0_f64.sqrt() + 250.0 + 100.0 + 150.0;
    assert_close(mass.area, area, 1e-9, "area");
    bounds_close(&shape, [0.0, 0.0, 0.0], [10.0, 10.0, 15.0]);
}

#[test]
fn a_straight_sweep_matches_the_tester_case() {
    // ub_02: 4 x 4 square at the origin swept 20 mm along +z.
    let shape = make_sweep(
        &square(0.0, 0.0, 4.0, 0.0),
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, 20.0)],
    )
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 320.0, 1e-9, "volume");
    assert_close(mass.area, 352.0, 1e-9, "area");
    assert_close(mass.center.x, 2.0, 1e-9, "centre x");
    assert_close(mass.center.y, 2.0, 1e-9, "centre y");
    assert_close(mass.center.z, 10.0, 1e-9, "centre z");
    bounds_close(&shape, [0.0, 0.0, 0.0], [4.0, 4.0, 20.0]);
}

#[test]
fn a_straight_sweep_may_run_against_the_profile_normal() {
    let shape = make_sweep(
        &square(0.0, 0.0, 4.0, 0.0),
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, -20.0)],
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 320.0, 1e-9, "volume");
    bounds_close(&shape, [0.0, 0.0, -20.0], [4.0, 4.0, 0.0]);
}

#[test]
fn an_oblique_sweep_is_the_extrusion_of_its_oriented_profile() {
    // Profile in the x = 0 plane, 4 x 4, swept by (10, 2, 0): volume is the
    // area times the displacement across the profile plane, 16 * 10 = 160.
    let profile = vec![
        point(0.0, 0.0, 0.0),
        point(0.0, 4.0, 0.0),
        point(0.0, 4.0, 4.0),
        point(0.0, 0.0, 4.0),
    ];
    let shape = make_sweep(&profile, &[point(0.0, 0.0, 0.0), point(10.0, 2.0, 0.0)]).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 160.0, 1e-9, "volume");
    // Two yz-parallel side faces have edge x link = 40 each; the two
    // z-parallel faces have area |(0, 4, 0) x ...| -> 8 * sqrt(26) each.
    let area = 32.0 + 80.0 + 16.0 * 26.0_f64.sqrt();
    assert_close(mass.area, area, 1e-8, "area");
    bounds_close(&shape, [0.0, 0.0, 0.0], [10.0, 6.0, 4.0]);
}

#[test]
fn a_right_angle_elbow_has_the_mitre_volume_of_both_legs() {
    // A 4 x 4 square centred on the z axis runs 20 mm up, then 20 mm along +x.
    // The 45-degree mitre plane through the elbow makes the outer corner
    // longer and the inner corner shorter by the same amount, so the volume is
    // the section area times the 40 mm centre-line length.
    let profile = vec![
        point(-2.0, -2.0, 0.0),
        point(2.0, -2.0, 0.0),
        point(2.0, 2.0, 0.0),
        point(-2.0, 2.0, 0.0),
    ];
    let shape = make_sweep(
        &profile,
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 20.0),
            point(20.0, 0.0, 20.0),
        ],
    )
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 16.0 * 40.0, 1e-9, "volume");
    // Each of the four walls is a pair of trapezoids 80 + 80 = 160, plus two
    // 16 mm^2 caps.
    assert_close(mass.area, 4.0 * 160.0 + 32.0, 1e-9, "area");
    bounds_close(&shape, [-2.0, -2.0, 0.0], [20.0, 2.0, 22.0]);
}

#[test]
fn a_u_shaped_sweep_sums_three_mitred_legs() {
    // Up 20, right 20, down 20 with a centred 4 x 4 profile: three 90-degree
    // mitres, volume 16 * 60 and lateral area 16 * 60.
    let profile = vec![
        point(-2.0, -2.0, 0.0),
        point(2.0, -2.0, 0.0),
        point(2.0, 2.0, 0.0),
        point(-2.0, 2.0, 0.0),
    ];
    let path = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(20.0, 0.0, 20.0),
        point(20.0, 0.0, 0.0),
    ];
    let shape = make_sweep(&profile, &path).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 16.0 * 60.0, 1e-9, "volume");
    assert_close(mass.area, 16.0 * 60.0 + 32.0, 1e-9, "area");
    bounds_close(&shape, [-2.0, -2.0, 0.0], [22.0, 2.0, 22.0]);
}

#[test]
fn a_nonplanar_polyline_sweep_bends_out_of_plane() {
    // Straight 20 mm legs along +z, +x and +y with a 4 x 4 square at [0,4]^2.
    // The swept volume of a mitred polyline with an off-centre profile is not
    // simply area times length; this value is pinned against the exact
    // sums of the three ruled segments.
    let profile = square(0.0, 0.0, 4.0, 0.0);
    let path = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(20.0, 0.0, 20.0),
        point(20.0, 20.0, 20.0),
    ];
    let shape = make_sweep(&profile, &path).unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 832.0, 1e-9, "volume");
    assert_close(mass.area, 864.0, 1e-9, "area");
    bounds_close(&shape, [0.0, 0.0, 0.0], [20.0, 20.0, 20.0]);
}

#[test]
fn a_loft_refuses_nonplanar_sections_and_twisted_faces() {
    // A corner off the plane of its section.
    let skewed = vec![
        point(0.0, 0.0, 0.0),
        point(10.0, 0.0, 0.0),
        point(10.0, 10.0, 0.0),
        point(0.0, 10.0, 2.0),
    ];
    let error = make_loft(&[skewed, square(2.0, 2.0, 6.0, 10.0)]).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");

    // A square rotated by 45 degrees: the lateral quads are twisted, which
    // needs a ruled surface rather than a plane.
    let diamond = vec![
        point(5.0, 0.0, 10.0),
        point(10.0, 5.0, 10.0),
        point(5.0, 10.0, 10.0),
        point(0.0, 5.0, 10.0),
    ];
    let error = make_loft(&[square(0.0, 0.0, 10.0, 0.0), diamond]).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
}

#[test]
fn a_loft_refuses_bad_counts_winding_and_crossing_sections() {
    let good = square(0.0, 0.0, 10.0, 0.0);
    assert!(matches!(
        make_loft(std::slice::from_ref(&good)).unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    assert!(matches!(
        make_loft(&[
            good.clone(),
            square(2.0, 2.0, 4.0, 10.0).into_iter().take(3).collect()
        ])
        .unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    // Reversed winding on the second section.
    let mut reversed = square(2.0, 2.0, 6.0, 10.0);
    reversed.reverse();
    assert!(matches!(
        make_loft(&[good.clone(), reversed]).unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    // A bow-tie section.
    let bow_tie = vec![
        point(0.0, 0.0, 0.0),
        point(10.0, 10.0, 0.0),
        point(10.0, 0.0, 0.0),
        point(0.0, 10.0, 0.0),
    ];
    assert!(matches!(
        make_loft(&[bow_tie]).unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    // Section 2 lies behind section 1.
    assert!(matches!(
        make_loft(&[
            square(0.0, 0.0, 10.0, 0.0),
            square(2.0, 2.0, 6.0, -10.0).into_iter().rev().collect()
        ])
        .unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
}

#[test]
fn a_sweep_refuses_paths_that_leave_no_miter() {
    let profile = square(0.0, 0.0, 4.0, 0.0);
    // Path in the profile plane.
    assert!(matches!(
        make_sweep(&profile, &[point(0.0, 0.0, 0.0), point(10.0, 0.0, 0.0)]).unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    // Repeated path point.
    assert!(matches!(
        make_sweep(&profile, &[point(0.0, 0.0, 0.0), point(0.0, 0.0, 0.0)]).unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    // Fold back.
    assert!(matches!(
        make_sweep(
            &profile,
            &[
                point(0.0, 0.0, 0.0),
                point(0.0, 0.0, 10.0),
                point(0.0, 0.0, 0.0)
            ]
        )
        .unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    // Turn too sharply for the profile size: the mitre plane cuts behind a
    // corner of the first section.
    let wide = vec![
        point(-10.0, -10.0, 0.0),
        point(10.0, -10.0, 0.0),
        point(10.0, 10.0, 0.0),
        point(-10.0, 10.0, 0.0),
    ];
    assert!(matches!(
        make_sweep(
            &wide,
            &[
                point(0.0, 0.0, 0.0),
                point(0.0, 0.0, 5.0),
                point(20.0, 0.0, 5.0)
            ]
        )
        .unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
}

// ---------------------------------------------------------------------------
// Curved shapes: coaxial circle lofts, round sweeps with mitres and arcs.
// ---------------------------------------------------------------------------

type Loop = (Vec<Vec3>, Vec<Option<Vec3>>);

/// A full circle in a plane of constant z, written as two half arcs through
/// the bottom and top points.
fn circle_xy(radius: f64, cx: f64, cy: f64, cz: f64) -> Loop {
    (
        vec![point(cx - radius, cy, cz), point(cx + radius, cy, cz)],
        vec![
            Some(point(cx, cy - radius, cz)),
            Some(point(cx, cy + radius, cz)),
        ],
    )
}

/// The same circle written as four quarter arcs.
fn circle4_xy(radius: f64, cz: f64) -> Loop {
    let h = radius / 2.0_f64.sqrt();
    (
        vec![
            point(radius, 0.0, cz),
            point(0.0, radius, cz),
            point(-radius, 0.0, cz),
            point(0.0, -radius, cz),
        ],
        vec![
            Some(point(h, h, cz)),
            Some(point(-h, h, cz)),
            Some(point(-h, -h, cz)),
            Some(point(h, -h, cz)),
        ],
    )
}

fn sweep(
    profile: &Loop,
    holes: &[&Loop],
    path_corners: &[Vec3],
    path_through: &[Option<Vec3>],
) -> Result<kern_topo::Shape, ShapeError> {
    let holes: Vec<(&[Vec3], &[Option<Vec3>])> = holes
        .iter()
        .map(|(corners, through)| (corners.as_slice(), through.as_slice()))
        .collect();
    make_round_sweep(
        (&profile.0, &profile.1),
        &holes,
        (path_corners, path_through),
    )
}

#[test]
fn a_coaxial_circle_loft_is_an_exact_cone_frustum() {
    // Radius 10 to 5 over 20 mm.
    // Volume pi h / 3 (R^2 + R r + r^2); slant sqrt(20^2 + 5^2).
    let shape = make_circle_loft(&[
        circle_xy(10.0, 0.0, 0.0, 0.0),
        circle_xy(5.0, 0.0, 0.0, 20.0),
    ])
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    assert_eq!(shape.faces().len(), 3);
    let mass = measure(&shape).unwrap();
    let pi = std::f64::consts::PI;
    let volume = pi * 20.0 / 3.0 * (100.0 + 50.0 + 25.0);
    let slant = 425.0_f64.sqrt();
    let area = pi * 15.0 * slant + pi * 100.0 + pi * 25.0;
    assert_close(mass.volume, volume, 1e-8, "volume");
    assert_close(mass.area, area, 8e-6, "area");
    assert_close(mass.volume, 3665.1914288, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 1364.182957, 1e-5, "FreeCAD area");
    bounds_close(&shape, [-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]);

    // The same circles written as four arcs give the same exact solid.
    let four = make_circle_loft(&[circle4_xy(10.0, 0.0), circle4_xy(5.0, 20.0)]).unwrap();
    validate(&four).unwrap();
    assert_eq!(four.faces().len(), 3);
    let mass4 = measure(&four).unwrap();
    assert_close(mass4.volume, volume, 1e-8, "four-arc volume");
    assert_close(mass4.area, area, 1e-8, "four-arc area");
}

#[test]
fn a_three_section_circle_loft_sums_two_bands() {
    // 10 -> 6 over 10 mm, then 6 -> 4 over 10 mm.
    let shape = make_circle_loft(&[
        circle_xy(10.0, 0.0, 0.0, 0.0),
        circle_xy(6.0, 0.0, 0.0, 10.0),
        circle_xy(4.0, 0.0, 0.0, 20.0),
    ])
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 4);
    let pi = std::f64::consts::PI;
    let volume = pi * 10.0 / 3.0 * (100.0 + 60.0 + 36.0) + pi * 10.0 / 3.0 * (36.0 + 24.0 + 16.0);
    let area = pi * (10.0 + 6.0) * 116.0_f64.sqrt()
        + pi * (6.0 + 4.0) * 104.0_f64.sqrt()
        + pi * 100.0
        + pi * 16.0;
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, volume, 1e-8, "volume");
    assert_close(mass.area, area, 8e-6, "area");
    assert_close(mass.volume, 2848.377339, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 1226.181407, 1e-5, "FreeCAD area");

    // Equal radii make a cylinder band.
    let straight = make_circle_loft(&[
        circle_xy(5.0, 0.0, 0.0, 0.0),
        circle_xy(5.0, 0.0, 0.0, 10.0),
    ])
    .unwrap();
    validate(&straight).unwrap();
    let mass = measure(&straight).unwrap();
    assert_close(mass.volume, pi * 25.0 * 10.0, 1e-9, "cylinder volume");
    assert_close(
        mass.area,
        2.0 * pi * 5.0 * 10.0 + 2.0 * pi * 25.0,
        1e-8,
        "cylinder area",
    );
}

#[test]
fn a_circle_loft_refuses_what_would_need_a_b_spline() {
    // Shifted circle.
    let error = make_circle_loft(&[
        circle_xy(10.0, 0.0, 0.0, 0.0),
        circle_xy(5.0, 3.0, 0.0, 20.0),
    ])
    .unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    // Tilted circle: the top circle lies in a plane tilted 20 degrees.
    let top = {
        let angle = 20.0_f64.to_radians();
        let d = point(0.0, angle.sin(), angle.cos());
        let center = point(0.0, 0.0, 20.0);
        let u = point(1.0, 0.0, 0.0);
        let v = d.cross(u);
        let p = |a: f64| center + u * (5.0 * a.cos()) + v * (5.0 * a.sin());
        (
            vec![p(std::f64::consts::PI), p(0.0)],
            vec![
                Some(p(1.5 * std::f64::consts::PI)),
                Some(p(0.5 * std::f64::consts::PI)),
            ],
        )
    };
    let error = make_circle_loft(&[circle_xy(10.0, 0.0, 0.0, 0.0), top]).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    // Circle to square.
    let error = make_circle_loft(&[
        circle_xy(10.0, 0.0, 0.0, 0.0),
        (square(-5.0, -5.0, 10.0, 20.0), vec![None; 4]),
    ])
    .unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    // Non-circular arc section (here a D-shape: one arc and one line).
    let d_shape = (
        vec![point(-5.0, 0.0, 0.0), point(5.0, 0.0, 0.0)],
        vec![Some(point(0.0, 5.0, 0.0)), None],
    );
    let error = make_circle_loft(&[d_shape, circle_xy(5.0, 0.0, 0.0, 20.0)]).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("arc_through"), "{error}");
    // Reversed winding on the second section: its normal points down.
    let reversed = (
        vec![point(-5.0, 0.0, 20.0), point(5.0, 0.0, 20.0)],
        vec![Some(point(0.0, 5.0, 20.0)), Some(point(0.0, -5.0, 20.0))],
    );
    let error = make_circle_loft(&[circle_xy(10.0, 0.0, 0.0, 0.0), reversed]).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("wound the wrong way"), "{error}");
    // Sections at the same height, and behind the first.
    let error = make_circle_loft(&[circle_xy(5.0, 0.0, 0.0, 0.0), circle_xy(4.0, 0.0, 0.0, 0.0)])
        .unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    let error = make_circle_loft(&[
        circle_xy(10.0, 0.0, 0.0, 0.0),
        circle_xy(5.0, 0.0, 0.0, -10.0),
    ])
    .unwrap_err();
    assert!(
        matches!(
            error,
            ShapeError::UnsupportedFeature { .. } | ShapeError::BadProfile { .. }
        ),
        "{error}"
    );
    // Fewer than two sections, and an empty or degenerate circle.
    assert!(matches!(
        make_circle_loft(&[circle_xy(10.0, 0.0, 0.0, 0.0)]).unwrap_err(),
        ShapeError::BadProfile { .. }
    ));
    let not_circle = (
        vec![point(0.0, 0.0, 0.0), point(5.0, 0.0, 0.0)],
        vec![Some(point(2.5, 2.0, 0.0)), Some(point(2.5, -1.0, 0.0))],
    );
    let error = make_circle_loft(&[not_circle, circle_xy(5.0, 0.0, 0.0, 20.0)]).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
}

#[test]
fn a_round_straight_sweep_matches_freecad() {
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let pi = std::f64::consts::PI;
    let shape = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, 20.0)],
        &[None],
    )
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 3);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, pi * 4.0 * 20.0, 1e-9, "volume");
    assert_close(
        mass.area,
        2.0 * pi * 2.0 * 20.0 + 2.0 * pi * 4.0,
        1e-9,
        "area",
    );
    assert_close(mass.volume, 251.327412, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 276.460154, 1e-5, "FreeCAD area");
    bounds_close(&shape, [-2.0, -2.0, 0.0], [2.0, 2.0, 20.0]);

    // The same run against the profile normal.
    let down = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, -20.0)],
        &[None],
    )
    .unwrap();
    validate(&down).unwrap();
    let mass = measure(&down).unwrap();
    assert_close(mass.volume, 251.327412, 1e-5, "reversed volume");
    assert_close(mass.area, 276.460154, 1e-5, "reversed area");
    bounds_close(&down, [-2.0, -2.0, -20.0], [2.0, 2.0, 0.0]);

    // A circle in the yz plane swept along +x.
    let profile_x: Loop = (
        vec![point(0.0, -2.0, 0.0), point(0.0, 2.0, 0.0)],
        vec![Some(point(0.0, 0.0, -2.0)), Some(point(0.0, 0.0, 2.0))],
    );
    let shape = sweep(
        &profile_x,
        &[],
        &[point(0.0, 0.0, 0.0), point(20.0, 0.0, 0.0)],
        &[None],
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 251.327412, 1e-5, "x volume");
    bounds_close(&shape, [0.0, -2.0, -2.0], [20.0, 2.0, 2.0]);

    // An off-centre circle on a single straight run keeps its offset.
    let off = circle_xy(2.0, 5.0, 0.0, 0.0);
    let shape = sweep(
        &off,
        &[],
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, 20.0)],
        &[None],
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 251.327412, 1e-5, "off-centre volume");
    assert_close(mass.area, 276.460154, 1e-5, "off-centre area");
    bounds_close(&shape, [3.0, -2.0, 0.0], [7.0, 2.0, 20.0]);
}

#[test]
fn an_oblique_straight_round_sweep_matches_freecad() {
    let profile = circle_xy(12.0, 0.0, 0.0, 0.0);
    let pi = std::f64::consts::PI;
    let path = [point(0.0, 0.0, 0.0), point(30.0, 0.0, 60.0)];

    // A straight spine oblique to the profile plane: OCCT's makePipeShell
    // translates the circle along the spine, so horizontal sections stay
    // circles of radius 12 and the volume is pi * 144 * 60. The lateral area
    // is the shear integral int_0^2pi 12 sqrt(60^2 + 30^2 cos^2 t) dt plus
    // the two circular caps. FreeCAD 1.1.4/OCCT 7.8.1 reports volume
    // 27143.360527015815 (equal to 8640 pi within rounding) and area
    // 5699.37908231254 (1.4e-6, 2.5e-7 relative, below the exact integral).
    let shape = sweep(&profile, &[], &path, &[None]).unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.solid_count(), 1);
    assert_eq!(shape.faces().len(), 3);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 8640.0 * pi, 1e-8, "oblique volume");
    assert_close(
        mass.volume,
        27143.360527015815,
        1e-5,
        "FreeCAD oblique volume",
    );
    assert_close(mass.area, 5699.379083760911, 1e-8, "oblique area");
    assert_close(mass.area, 5699.37908231254, 1e-5, "FreeCAD oblique area");
    bounds_close(&shape, [-12.0, -12.0, 0.0], [42.0, 12.0, 60.0]);

    // The same shear against -z: same volume and area, mirrored bounds.
    let down = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(-30.0, 0.0, -60.0)],
        &[None],
    )
    .unwrap();
    validate(&down).unwrap();
    let mass = measure(&down).unwrap();
    assert_close(mass.volume, 8640.0 * pi, 1e-8, "downward volume");
    assert_close(mass.area, 5699.379083760911, 1e-8, "downward area");
    bounds_close(&down, [-42.0, -12.0, -60.0], [12.0, 12.0, 0.0]);

    // An off-centre profile on a single oblique run keeps its offset.
    let off = circle_xy(2.0, 5.0, 0.0, 0.0);
    let shifted = sweep(
        &off,
        &[],
        &[point(0.0, 0.0, 0.0), point(3.0, 0.0, 4.0)],
        &[None],
    )
    .unwrap();
    validate(&shifted).unwrap();
    let mass = measure(&shifted).unwrap();
    assert_close(mass.volume, 16.0 * pi, 1e-8, "shifted oblique volume");
    bounds_close(&shifted, [3.0, -2.0, 0.0], [10.0, 2.0, 4.0]);

    // Hollow oblique tube R12/r8: the inner wall is the same shear of a
    // radius-8 circle; the caps are annuli. FreeCAD gives 15079.643638129952 /
    // 8493.655380542692 for this through-cut shape (its volume is 1.1e-3 low
    // relative to the exact integral pi * 80 * 60); our exact area is
    // 4794.600399527015 + 3196.400266351407 + 2 pi * 80 = 8493.655490452790.
    let inner = circle_xy(8.0, 0.0, 0.0, 0.0);
    let hollow = sweep(&profile, &[&inner], &path, &[None]).unwrap();
    validate(&hollow).unwrap();
    assert_eq!(hollow.solid_count(), 1);
    assert_eq!(hollow.faces().len(), 4);
    let mass = measure(&hollow).unwrap();
    assert_close(mass.volume, 4800.0 * pi, 1e-8, "hollow oblique volume");
    assert_close(
        mass.volume,
        15079.643638129952,
        1e-2,
        "FreeCAD hollow volume",
    );
    assert_close(mass.area, 8493.65549045279, 1e-8, "hollow oblique area");
    assert_close(mass.area, 8493.655380542692, 1e-3, "FreeCAD hollow area");
    bounds_close(&hollow, [-12.0, -12.0, 0.0], [42.0, 12.0, 60.0]);
}

#[test]
fn an_oblique_tube_cut_matches_freecad() {
    let pi = std::f64::consts::PI;
    let outer = sweep(
        &circle_xy(12.0, 0.0, 0.0, 0.0),
        &[],
        &[point(0.0, 0.0, 0.0), point(30.0, 0.0, 60.0)],
        &[None],
    )
    .unwrap();
    let bore = sweep(
        &circle_xy(8.0, 0.0, 0.0, 0.0),
        &[],
        &[point(-0.5, 0.0, -1.0), point(30.5, 0.0, 61.0)],
        &[None],
    )
    .unwrap();

    // The two cap planes are z = -1 and z = 61, so the bore starts and ends
    // outside the outer tube's z = 0..60 range while sharing its axis x = z/2.
    // The cut is an exact oblique tube with two annular caps: volume
    // pi * (144 - 64) * 60 = 4800 pi, area 8493.655490452790. FreeCAD's
    // Boolean cut reports 15079.643638129952 / 8493.655380542692 (7.3e-8 low
    // in volume, 1.3e-8 low in area).
    let cut = boolean(BooleanOp::Cut, &outer, &[bore]).unwrap();
    validate(&cut).unwrap();
    assert_eq!(cut.solid_count(), 1);
    assert_eq!(cut.faces().len(), 4);
    let mass = measure(&cut).unwrap();
    assert_close(mass.volume, 4800.0 * pi, 1e-8, "cut volume");
    assert_close(mass.volume, 15079.643638129952, 1e-2, "FreeCAD cut volume");
    assert_close(mass.area, 8493.65549045279, 1e-8, "cut area");
    assert_close(mass.area, 8493.655380542692, 1e-3, "FreeCAD cut area");
    assert_close(mass.center.x, 15.0, 1e-8, "cut centre x");
    assert_close(mass.center.y, 0.0, 1e-8, "cut centre y");
    assert_close(mass.center.z, 30.0, 1e-8, "cut centre z");
    bounds_close(&cut, [-12.0, -12.0, 0.0], [42.0, 12.0, 60.0]);

    // A blind oblique bore opening only at the z = 60 end: the tool runs
    // z = 20..80 on the same axis x = z/2, removing pi * 64 * 40 and leaving
    // a circular floor at z = 20. Volume = (8640 - 2560) pi = 6080 pi.
    let blind = sweep(
        &circle_xy(8.0, 0.0, 0.0, 0.0),
        &[],
        &[point(10.0, 0.0, 20.0), point(40.0, 0.0, 80.0)],
        &[None],
    )
    .unwrap();
    let cut = boolean(BooleanOp::Cut, &outer, &[blind]).unwrap();
    validate(&cut).unwrap();
    assert_eq!(cut.solid_count(), 1);
    assert_eq!(cut.faces().len(), 5);
    let mass = measure(&cut).unwrap();
    assert_close(mass.volume, 6080.0 * pi, 1e-8, "blind cut volume");
    bounds_close(&cut, [-12.0, -12.0, 0.0], [42.0, 12.0, 60.0]);
}

#[test]
fn a_mitred_round_elbow_matches_freecad() {
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let pi = std::f64::consts::PI;
    // Right-angle elbow, legs 20 and 10.
    let shape = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 20.0),
            point(10.0, 0.0, 20.0),
        ],
        &[None, None],
    )
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 4);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, pi * 4.0 * 30.0, 1e-9, "elbow volume");
    assert_close(
        mass.area,
        2.0 * pi * 2.0 * 30.0 + 2.0 * pi * 4.0,
        1e-9,
        "elbow area",
    );
    assert_close(mass.volume, 376.991118, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 402.123860, 1e-5, "FreeCAD area");
    bounds_close(&shape, [-2.0, -2.0, 0.0], [10.0, 2.0, 22.0]);

    // A 60-degree turn: the mitre is an ellipse; volume and area are still
    // the section times centre-line length plus the two circular caps.
    let angle = 60.0_f64.to_radians();
    let oblique = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 20.0),
            point(20.0 * angle.sin(), 0.0, 20.0 + 20.0 * angle.cos()),
        ],
        &[None, None],
    )
    .unwrap();
    validate(&oblique).unwrap();
    let mass = measure(&oblique).unwrap();
    assert_close(mass.volume, 502.654825, 1e-5, "oblique volume");
    assert_close(mass.area, 527.787566, 1e-5, "oblique area");

    // A path that bends out of plane: three 90-degree mitres in two planes,
    // pinned against OCCT's right-corner transition (314.159265 / 339.292007).
    let bent = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(10.0, 0.0, 10.0),
            point(10.0, 5.0, 10.0),
        ],
        &[None, None, None],
    )
    .unwrap();
    validate(&bent).unwrap();
    assert_eq!(bent.faces().len(), 5);
    let mass = measure(&bent).unwrap();
    assert_close(mass.volume, 314.159265, 1e-5, "3D bend volume");
    assert_close(mass.area, 339.292007, 1e-5, "3D bend area");
    bounds_close(&bent, [-2.0, -2.0, 0.0], [12.0, 5.0, 12.0]);
}

#[test]
fn a_hollow_round_sweep_matches_freecad() {
    let outer = circle_xy(3.0, 0.0, 0.0, 0.0);
    let inner = circle_xy(2.0, 0.0, 0.0, 0.0);
    let pi = std::f64::consts::PI;

    // Straight tube R3 / r2, L20.
    let shape = sweep(
        &outer,
        &[&inner],
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, 20.0)],
        &[None],
    )
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 4);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, pi * 5.0 * 20.0, 1e-9, "tube volume");
    assert_close(
        mass.area,
        2.0 * pi * 3.0 * 20.0 + 2.0 * pi * 2.0 * 20.0 + 2.0 * pi * 5.0,
        1e-8,
        "tube area",
    );
    assert_close(mass.volume, 314.159265, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 659.734457, 1e-5, "FreeCAD area");

    // Hollow right-angle elbow, legs 20 and 10.
    let shape = sweep(
        &outer,
        &[&inner],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 20.0),
            point(10.0, 0.0, 20.0),
        ],
        &[None, None],
    )
    .unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 6);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, pi * 5.0 * 30.0, 1e-9, "hollow elbow volume");
    assert_close(
        mass.area,
        2.0 * pi * 5.0 * 30.0 + 2.0 * pi * 5.0,
        1e-8,
        "hollow elbow area",
    );
    assert_close(mass.volume, 471.238898, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 973.893723, 1e-5, "FreeCAD area");
    bounds_close(&shape, [-3.0, -3.0, 0.0], [10.0, 3.0, 23.0]);

    // Hollow 60-degree bend too.
    let angle = 60.0_f64.to_radians();
    let shape = sweep(
        &outer,
        &[&inner],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 20.0),
            point(20.0 * angle.sin(), 0.0, 20.0 + 20.0 * angle.cos()),
        ],
        &[None, None],
    )
    .unwrap();
    validate(&shape).unwrap();
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 628.318531, 1e-5, "hollow oblique volume");
    assert_close(mass.area, 1288.052988, 1e-5, "hollow oblique area");
}

#[test]
fn a_circular_arc_sweep_is_an_exact_torus_patch() {
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let pi = std::f64::consts::PI;
    let s = 0.5_f64.sqrt();

    // Quarter arc, R10, r2: from (0,0,0) to (10,0,10), centre (0,0,10).
    let quarter = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(10.0, 0.0, 10.0)],
        &[Some(point(10.0 - 10.0 * s, 0.0, 10.0 * s))],
    )
    .unwrap();
    validate(&quarter).unwrap();
    assert_eq!(quarter.faces().len(), 3);
    let mass = measure(&quarter).unwrap();
    // Pappus: centre-line length pi R / 2; volume = area * length.
    let length = pi * 10.0 / 2.0;
    assert_close(mass.volume, pi * 4.0 * length, 1e-9, "quarter volume");
    assert_close(
        mass.area,
        2.0 * pi * 2.0 * length + 2.0 * pi * 4.0,
        1e-8,
        "quarter area",
    );
    assert_close(mass.volume, 197.392088, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 222.524829, 1e-5, "FreeCAD area");
    bounds_close(&quarter, [-2.0, -2.0, 0.0], [10.0, 2.0, 12.0]);

    // Half arc, R10, r2: from (0,0,0) to (20,0,0) through (10,0,10).
    let half = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(20.0, 0.0, 0.0)],
        &[Some(point(10.0, 0.0, 10.0))],
    )
    .unwrap();
    validate(&half).unwrap();
    assert_eq!(half.faces().len(), 3);
    let mass = measure(&half).unwrap();
    assert_close(mass.volume, pi * 4.0 * pi * 10.0, 1e-8, "half volume");
    assert_close(mass.volume, 394.784176, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 419.916917, 1e-5, "FreeCAD area");
    bounds_close(&half, [-2.0, -2.0, 0.0], [22.0, 2.0, 12.0]);

    // Three-quarter arc, R10, r2: 270 degrees.
    let three_quarter = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(10.0, 0.0, -10.0)],
        &[Some(point(10.0 + 10.0 * s, 0.0, 10.0 * s))],
    )
    .unwrap();
    validate(&three_quarter).unwrap();
    assert_eq!(three_quarter.faces().len(), 3);
    let mass = measure(&three_quarter).unwrap();
    assert_close(mass.volume, pi * 4.0 * 1.5 * pi * 10.0, 1e-8, "3/4 volume");
    assert_close(mass.volume, 592.176264, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 617.309005, 1e-5, "FreeCAD area");
    bounds_close(&three_quarter, [-2.0, -2.0, -12.0], [22.0, 2.0, 12.0]);

    // Hollow quarter arc R10, R3 / r2.
    let outer = circle_xy(3.0, 0.0, 0.0, 0.0);
    let inner = circle_xy(2.0, 0.0, 0.0, 0.0);
    let hollow = sweep(
        &outer,
        &[&inner],
        &[point(0.0, 0.0, 0.0), point(10.0, 0.0, 10.0)],
        &[Some(point(10.0 - 10.0 * s, 0.0, 10.0 * s))],
    )
    .unwrap();
    validate(&hollow).unwrap();
    assert_eq!(hollow.faces().len(), 4);
    let mass = measure(&hollow).unwrap();
    assert_close(mass.volume, pi * 5.0 * length, 1e-8, "hollow arc volume");
    assert_close(mass.volume, 246.740110, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 524.896147, 1e-5, "FreeCAD area");
}

#[test]
fn tangent_lines_and_an_arc_form_one_straight_smooth_sweep() {
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let pi = std::f64::consts::PI;
    let s = 0.5_f64.sqrt();

    // Line 10 mm up, then a quarter arc R5: centre-line length 10 + 5 pi / 2.
    let line_arc = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(5.0, 0.0, 15.0),
        ],
        &[None, Some(point(5.0 - 5.0 * s, 0.0, 10.0 + 5.0 * s))],
    )
    .unwrap();
    validate(&line_arc).unwrap();
    assert_eq!(line_arc.faces().len(), 4);
    let mass = measure(&line_arc).unwrap();
    let length = 10.0 + 5.0 * pi / 2.0;
    assert_close(mass.volume, pi * 4.0 * length, 1e-8, "line-arc volume");
    assert_close(
        mass.area,
        2.0 * pi * 2.0 * length + 2.0 * pi * 4.0,
        1e-8,
        "line-arc area",
    );
    assert_close(mass.volume, 224.359750, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 249.492491, 1e-5, "FreeCAD area");
    bounds_close(&line_arc, [-2.0, -2.0, 0.0], [5.0, 2.0, 17.0]);

    // Line 10, quarter arc R10, line 10.
    let with_two_lines = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(10.0, 0.0, 20.0),
            point(20.0, 0.0, 20.0),
        ],
        &[
            None,
            Some(point(10.0 - 10.0 * s, 0.0, 10.0 + 10.0 * s)),
            None,
        ],
    )
    .unwrap();
    validate(&with_two_lines).unwrap();
    assert_eq!(with_two_lines.faces().len(), 5);
    let mass = measure(&with_two_lines).unwrap();
    let length = 20.0 + 10.0 * pi / 2.0;
    assert_close(mass.volume, pi * 4.0 * length, 1e-8, "line-arc-line volume");
    assert_close(mass.volume, 448.719500, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 473.852242, 1e-5, "FreeCAD area");
    bounds_close(&with_two_lines, [-2.0, -2.0, 0.0], [20.0, 2.0, 22.0]);

    // U-bend: line 10, half arc R10, line 10 back down.
    let u_bend = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(20.0, 0.0, 10.0),
            point(20.0, 0.0, 0.0),
        ],
        &[None, Some(point(10.0, 0.0, 20.0)), None],
    )
    .unwrap();
    validate(&u_bend).unwrap();
    assert_eq!(u_bend.faces().len(), 5);
    let mass = measure(&u_bend).unwrap();
    let length = 20.0 + 10.0 * pi;
    assert_close(mass.volume, pi * 4.0 * length, 1e-8, "U-bend volume");
    assert_close(mass.volume, 646.111588, 1e-5, "FreeCAD volume");
    assert_close(mass.area, 671.244330, 1e-5, "FreeCAD area");
    bounds_close(&u_bend, [-2.0, -2.0, 0.0], [22.0, 2.0, 22.0]);

    // Hollow U-bend, R3 / r2.
    let outer = circle_xy(3.0, 0.0, 0.0, 0.0);
    let inner = circle_xy(2.0, 0.0, 0.0, 0.0);
    let hollow = sweep(
        &outer,
        &[&inner],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(20.0, 0.0, 10.0),
            point(20.0, 0.0, 0.0),
        ],
        &[None, Some(point(10.0, 0.0, 20.0)), None],
    )
    .unwrap();
    validate(&hollow).unwrap();
    assert_eq!(hollow.faces().len(), 8);
    let mass = measure(&hollow).unwrap();
    assert_close(mass.volume, pi * 5.0 * length, 1e-8, "hollow U volume");
    assert_close(
        mass.area,
        2.0 * pi * 5.0 * length + 2.0 * pi * 5.0,
        1e-8,
        "hollow U area",
    );
    assert_close(mass.volume, 807.639485, 1e-5, "hollow U volume value");
    assert_close(mass.area, 1646.694897, 1e-5, "hollow U area value");
}

#[test]
fn a_round_sweep_refuses_unsupported_profiles_paths_and_holes() {
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let outer = circle_xy(3.0, 0.0, 0.0, 0.0);
    let inner = circle_xy(2.0, 0.0, 0.0, 0.0);
    let s = 0.5_f64.sqrt();
    let straight = [point(0.0, 0.0, 0.0), point(0.0, 0.0, 20.0)];
    let no_through = [None];
    let quarter_corners = [point(0.0, 0.0, 0.0), point(10.0, 0.0, 10.0)];
    let quarter_through = [Some(point(10.0 - 10.0 * s, 0.0, 10.0 * s))];

    // A plain polygon is not a round profile.
    let polygon: Loop = (
        vec![
            point(-2.0, -2.0, 0.0),
            point(2.0, -2.0, 0.0),
            point(2.0, 2.0, 0.0),
            point(-2.0, 2.0, 0.0),
        ],
        vec![None; 4],
    );
    let error = sweep(&polygon, &[], &straight, &no_through).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("circle"), "{error}");

    // An arc profile that is a rounded square, not a circle.
    let rounded: Loop = (
        vec![
            point(0.0, 0.0, 0.0),
            point(4.0, 0.0, 0.0),
            point(4.0, 4.0, 0.0),
            point(0.0, 4.0, 0.0),
        ],
        vec![
            None,
            Some(point(5.0, 2.0, 0.0)),
            None,
            Some(point(-1.0, 2.0, 0.0)),
        ],
    );
    let error = sweep(&rounded, &[], &straight, &no_through).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("arc_through"), "{error}");

    // Path in the profile plane.
    let error = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(10.0, 0.0, 0.0)],
        &[None],
    )
    .unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("profile's plane"), "{error}");

    // A 180-degree fold has no mitre plane.
    let error = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(0.0, 0.0, 0.0),
        ],
        &[None, None],
    )
    .unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(
        error.to_string().contains("mitre") || error.to_string().contains("fold"),
        "{error}"
    );

    // A run too short for the mitres at its ends.
    let error = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 1.0),
            point(20.0, 0.0, 1.0),
            point(20.0, 0.0, 20.0),
        ],
        &[None, None, None],
    )
    .unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("mitre"), "{error}");

    // Non-tangent line-to-arc join.
    let error = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(10.0, 0.0, 20.0),
        ],
        &[None, Some(point(6.0, 0.0, 12.0))],
    )
    .unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("tangent"), "{error}");

    // A sharp mitre joined to an arc.
    let error = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(0.0, 0.0, 10.0),
            point(10.0, 0.0, 10.0),
            point(10.0, 0.0, 20.0),
        ],
        &[
            None,
            None,
            Some(point(10.0 - 10.0 * s, 0.0, 10.0 + 10.0 * s)),
        ],
    )
    .unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("tangent"), "{error}");

    // Two arc segments in one path.
    let error = sweep(
        &profile,
        &[],
        &[
            point(0.0, 0.0, 0.0),
            point(10.0, 0.0, 10.0),
            point(0.0, 0.0, 20.0),
        ],
        &[
            Some(point(10.0 - 10.0 * s, 0.0, 10.0 * s)),
            Some(point(10.0 - 10.0 * s, 0.0, 20.0 - 10.0 * s)),
        ],
    )
    .unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("arc"), "{error}");

    // Full-circle path: same start and end corner.
    let error = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, 0.0)],
        &[Some(point(10.0, 0.0, 0.0))],
    )
    .unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("full circle"), "{error}");

    // Tube as fat as the bend R5.
    let fat = circle_xy(10.0, 0.0, 0.0, 0.0);
    let error = sweep(&fat, &[], &quarter_corners, &quarter_through).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(
        error.to_string().contains("smaller than the arc radius"),
        "{error}"
    );

    // Off-centre circle on a curved or mitred path.
    let off = circle_xy(2.0, 1.0, 0.0, 0.0);
    let error = sweep(&off, &[], &quarter_corners, &quarter_through).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    let off_path = sweep(
        &off,
        &[],
        &[
            point(1.0, 0.0, 0.0),
            point(1.0, 0.0, 20.0),
            point(11.0, 0.0, 20.0),
        ],
        &[None, None],
    )
    .unwrap_err();
    assert!(
        matches!(off_path, ShapeError::UnsupportedFeature { .. }),
        "{off_path}"
    );

    // Hole problems: off-centre, too big, wrong plane, more than one.
    let off_hole = circle_xy(1.0, 0.5, 0.0, 0.0);
    let error = sweep(&outer, &[&off_hole], &straight, &no_through).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    let big_hole = circle_xy(3.5, 0.0, 0.0, 0.0);
    let error = sweep(&outer, &[&big_hole], &straight, &no_through).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    let tilted_hole = (
        vec![point(-1.0, 0.0, 0.0), point(1.0, 0.0, 0.0)],
        vec![Some(point(0.0, 0.0, -1.0)), Some(point(0.0, 0.0, 1.0))],
    );
    let error = sweep(&outer, &[&tilted_hole], &straight, &no_through).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    let tiny_hole = circle_xy(1.0, 0.0, 0.0, 0.0);
    let error = sweep(&outer, &[&inner, &tiny_hole], &straight, &no_through).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("holes"), "{error}");
    // A polygon hole is refused as unsupported.
    let error = sweep(&outer, &[&polygon], &straight, &no_through).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );

    // Repeated path point and non-finite path.
    let error = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(0.0, 0.0, 0.0)],
        &[None],
    )
    .unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    let error = sweep(
        &profile,
        &[],
        &[point(0.0, 0.0, 0.0), point(f64::NAN, 0.0, 1.0)],
        &[None],
    )
    .unwrap_err();
    assert!(matches!(error, ShapeError::NotFinite), "{error}");
}

fn circle_yz(radius: f64, cx: f64, cy: f64, cz: f64) -> Loop {
    (
        vec![point(cx, cy - radius, cz), point(cx, cy + radius, cz)],
        vec![
            Some(point(cx, cy, cz - radius)),
            Some(point(cx, cy, cz + radius)),
        ],
    )
}

fn circle_xz(radius: f64, cx: f64, cy: f64, cz: f64) -> Loop {
    (
        vec![point(cx + radius, cy, cz), point(cx - radius, cy, cz)],
        vec![
            Some(point(cx, cy, cz + radius)),
            Some(point(cx, cy, cz - radius)),
        ],
    )
}

#[test]
fn a_mixed_line_arc_round_sweep_matches_freecad() {
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let c = 10.0 * 0.5_f64.sqrt();
    let path = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 10.0),
        point(10.0, 0.0, 20.0),
        point(25.0, 0.0, 20.0),
        point(35.0, 0.0, 10.0),
        point(35.0, 0.0, 0.0),
    ];
    let through = [
        None,
        Some(point(10.0 - c, 0.0, 10.0 + c)),
        None,
        Some(point(25.0 + c, 0.0, 10.0 + c)),
        None,
    ];
    let shape = sweep(&profile, &[], &path, &through).unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 7);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 834.607147546145, 1e-6, "S-bend volume");
    assert_close(mass.area, 859.739888774864, 1e-6, "S-bend area");
    bounds_close(&shape, [-2.0, -2.0, 0.0], [37.0, 2.0, 22.0]);

    // A closed tangent stadium loop in the XZ plane: two 10 mm straights and
    // two radius-10 semicircles. Its centre line is 20 + 20 pi mm long, so
    // Pappus gives volume and lateral area 4 pi (20 + 20 pi).
    let pi = std::f64::consts::PI;
    let stadium = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 10.0),
        point(20.0, 0.0, 10.0),
        point(20.0, 0.0, 0.0),
        point(0.0, 0.0, 0.0),
    ];
    let stadium_through = [
        None,
        Some(point(10.0, 0.0, 20.0)),
        None,
        Some(point(10.0, 0.0, -10.0)),
    ];
    let ring = sweep(&profile, &[], &stadium, &stadium_through).unwrap();
    validate(&ring).unwrap();
    assert_eq!(ring.faces().len(), 4);
    let mass = measure(&ring).unwrap();
    let expected = 4.0 * pi * (20.0 + 20.0 * pi);
    assert_close(mass.volume, expected, 1e-7, "stadium volume");
    assert_close(mass.area, expected, 1e-7, "stadium area");
    bounds_close(&ring, [-2.0, -2.0, -12.0], [22.0, 2.0, 22.0]);
}

#[test]
fn a_closed_round_sweep_along_a_square_ring_sums_its_runs() {
    let profile = circle_yz(2.0, 0.0, 0.0, 0.0);
    let path = [
        point(0.0, 0.0, 0.0),
        point(20.0, 0.0, 0.0),
        point(20.0, 20.0, 0.0),
        point(0.0, 20.0, 0.0),
        point(0.0, 0.0, 0.0),
    ];
    let through = [None, None, None, None];
    let shape = sweep(&profile, &[], &path, &through).unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 4);
    let mass = measure(&shape).unwrap();
    let pi = std::f64::consts::PI;
    let expected = 4.0 * pi * 80.0;
    assert_close(mass.volume, expected, 1e-7, "square ring volume");
    assert_close(mass.area, expected, 1e-7, "square ring area");
    bounds_close(&shape, [-2.0, -2.0, -2.0], [22.0, 22.0, 2.0]);
}

#[test]
fn a_closed_circle_sweep_revolves_its_profile() {
    let pi = std::f64::consts::PI;
    let profile = circle_xz(2.0, 20.0, 0.0, 0.0);
    let path = [
        point(20.0, 0.0, 0.0),
        point(-20.0, 0.0, 0.0),
        point(20.0, 0.0, 0.0),
    ];
    let through = [Some(point(0.0, 20.0, 0.0)), Some(point(0.0, -20.0, 0.0))];
    let torus = sweep(&profile, &[], &path, &through).unwrap();
    validate(&torus).unwrap();
    let mass = measure(&torus).unwrap();
    let volume = 2.0 * pi * pi * 20.0 * 4.0;
    let area = 4.0 * pi * pi * 20.0 * 2.0;
    assert_close(mass.volume, volume, 1e-7, "torus volume");
    assert_close(mass.area, area, 1e-7, "torus area");
    assert_close(mass.volume, 1579.136704174298, 1e-6, "FreeCAD torus volume");
    assert_close(mass.area, 1579.136704174297, 1e-6, "FreeCAD torus area");
    bounds_close(&torus, [-22.0, -22.0, -2.0], [22.0, 22.0, 2.0]);

    // The same full circle written as four quarter arcs.
    let quarter_path = [
        point(20.0, 0.0, 0.0),
        point(0.0, 20.0, 0.0),
        point(-20.0, 0.0, 0.0),
        point(0.0, -20.0, 0.0),
        point(20.0, 0.0, 0.0),
    ];
    let h = 20.0 * 0.5_f64.sqrt();
    let quarter_through = [
        Some(point(h, h, 0.0)),
        Some(point(-h, h, 0.0)),
        Some(point(-h, -h, 0.0)),
        Some(point(h, -h, 0.0)),
    ];
    let quarter = sweep(&profile, &[], &quarter_path, &quarter_through).unwrap();
    validate(&quarter).unwrap();
    let mass = measure(&quarter).unwrap();
    assert_close(mass.volume, volume, 1e-7, "four-arc torus volume");
    assert_close(mass.area, area, 1e-7, "four-arc torus area");

    // A 4 x 6 rectangle revolved about the z axis: Pappus with centroid at
    // radius 20 and area 24 gives volume 2 pi 20 24; the surface is two
    // cylindrical bands (r 18 and 22, height 6) and two annular flats.
    let rect = (
        vec![
            point(18.0, 0.0, -3.0),
            point(22.0, 0.0, -3.0),
            point(22.0, 0.0, 3.0),
            point(18.0, 0.0, 3.0),
        ],
        vec![None, None, None, None],
    );
    let ring = sweep(&rect, &[], &path, &through).unwrap();
    validate(&ring).unwrap();
    let mass = measure(&ring).unwrap();
    assert_close(
        mass.volume,
        2.0 * pi * 20.0 * 24.0,
        1e-7,
        "revolved ring volume",
    );
    let area =
        2.0 * pi * 18.0 * 6.0 + 2.0 * pi * 22.0 * 6.0 + 2.0 * pi * (22.0 * 22.0 - 18.0 * 18.0);
    assert_close(mass.area, area, 1e-7, "revolved ring area");
    assert_close(mass.volume, 3015.928947446201, 1e-6, "FreeCAD ring volume");
    assert_close(mass.area, 2513.274122871835, 1e-6, "FreeCAD ring area");
    bounds_close(&ring, [-22.0, -22.0, -3.0], [22.0, 22.0, 3.0]);

    // A hole on a closed circle path is cleanly refused.
    let hole = circle_xz(1.0, 20.0, 0.0, 0.0);
    let error = sweep(&profile, &[&hole], &path, &through).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
}

#[test]
fn a_closed_polygon_sweep_around_a_square_ring_sums_its_prisms() {
    let profile = vec![
        point(0.0, -2.0, -2.0),
        point(0.0, 2.0, -2.0),
        point(0.0, 2.0, 2.0),
        point(0.0, -2.0, 2.0),
    ];
    let path = [
        point(0.0, 0.0, 0.0),
        point(20.0, 0.0, 0.0),
        point(20.0, 20.0, 0.0),
        point(0.0, 20.0, 0.0),
        point(0.0, 0.0, 0.0),
    ];
    let shape = make_sweep(&profile, &path).unwrap();
    validate(&shape).unwrap();
    assert_eq!(shape.faces().len(), 16);
    let mass = measure(&shape).unwrap();
    assert_close(mass.volume, 16.0 * 80.0, 1e-7, "closed square sweep volume");
    assert_close(mass.area, 16.0 * 80.0, 1e-7, "closed square sweep area");
    bounds_close(&shape, [-2.0, -2.0, -2.0], [22.0, 22.0, 2.0]);

    // The profile must be perpendicular to the first run.
    let tilted = vec![
        point(0.0, -2.0, -2.0),
        point(1.0, 2.0, -2.0),
        point(1.0, 2.0, 2.0),
        point(0.0, -2.0, 2.0),
    ];
    let error = make_sweep(&tilted, &path).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    // A non-planar closed path is cleanly refused.
    let nonplanar = [
        point(0.0, 0.0, 0.0),
        point(20.0, 0.0, 0.0),
        point(20.0, 20.0, 5.0),
        point(0.0, 20.0, 0.0),
        point(0.0, 0.0, 0.0),
    ];
    let error = make_sweep(&profile, &nonplanar).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
}

#[test]
fn a_polygon_sweep_twists_with_ruled_faces_matches_freecad() {
    let profile = vec![
        point(-2.0, -2.0, 0.0),
        point(2.0, -2.0, 0.0),
        point(2.0, 2.0, 0.0),
        point(-2.0, 2.0, 0.0),
    ];
    let path = [point(0.0, 0.0, 0.0), point(0.0, 0.0, 20.0)];
    let quarter = make_sweep_twisted(&profile, &path, 45.0).unwrap();
    validate(&quarter).unwrap();
    assert_eq!(quarter.faces().len(), 6);
    let mass = measure(&quarter).unwrap();
    assert_close(
        mass.volume,
        288.758056659898,
        1e-5,
        "45 degree twist volume",
    );
    assert_close(mass.area, 336.217988590574, 1e-5, "45 degree twist area");

    // A 6 x 4 rectangle twisted 30 degrees matches FreeCAD makeLoft.
    let rectangle = vec![
        point(-3.0, -2.0, 0.0),
        point(3.0, -2.0, 0.0),
        point(3.0, 2.0, 0.0),
        point(-3.0, 2.0, 0.0),
    ];
    let rect30 = make_sweep_twisted(&rectangle, &path, 30.0).unwrap();
    validate(&rect30).unwrap();
    let mass = measure(&rect30).unwrap();
    assert_close(
        mass.volume,
        458.564064605510,
        1e-5,
        "rectangle 30 twist volume",
    );
    assert_close(mass.area, 439.261515564938, 1e-5, "rectangle 30 twist area");
    // At 90 degrees every cross-section is M(t) times the base rectangle with
    // M(t) = (1-t) I + t R90 and det M(t) = (1-t)^2 + t^2. Integrating over
    // the 20 mm length gives 24 * 20 * 2/3 = 320 mm^3.
    let rect90 = make_sweep_twisted(&rectangle, &path, 90.0).unwrap();
    validate(&rect90).unwrap();
    let mass = measure(&rect90).unwrap();
    assert_close(mass.volume, 320.0, 1e-6, "rectangle 90 twist volume");

    // Zero twist reproduces the straight prism.
    let straight = make_sweep_twisted(&profile, &path, 0.0).unwrap();
    let mass = measure(&straight).unwrap();
    assert_close(mass.volume, 16.0 * 20.0, 1e-8, "zero twist volume");
    assert_close(mass.area, 16.0 * 20.0 + 32.0, 1e-8, "zero twist area");

    // Twist needs one straight perpendicular run.
    let elbow = [path[0], path[1], point(10.0, 0.0, 20.0)];
    let error = make_sweep_twisted(&profile, &elbow, 45.0).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    let oblique = [path[0], point(5.0, 0.0, 20.0)];
    let error = make_sweep_twisted(&profile, &oblique, 45.0).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
}

// ---------------------------------------------------------------------------
// General lofts: planar polygons, full circles and mixed circle/polygon
// sequences, ruled or smooth, compared with FreeCAD Part.makeLoft.
// ---------------------------------------------------------------------------

/// A rectangle in a plane of constant z, centred at (cx, cy), rotated about
/// its centre by `rot_deg` degrees.
fn rect_loop(cx: f64, cy: f64, z: f64, w: f64, h: f64, rot_deg: f64) -> Loop {
    let base = [
        (-w / 2.0, -h / 2.0),
        (w / 2.0, -h / 2.0),
        (w / 2.0, h / 2.0),
        (-w / 2.0, h / 2.0),
    ];
    let angle = rot_deg.to_radians();
    let (c, s) = (angle.cos(), angle.sin());
    let corners = base
        .iter()
        .map(|(x, y)| point(cx + x * c - y * s, cy + x * s + y * c, z))
        .collect();
    (corners, vec![None; 4])
}

fn b_spline_degrees(shape: &kern_topo::Shape) -> Vec<(usize, usize)> {
    let mut degrees: Vec<(usize, usize)> = shape
        .faces()
        .iter()
        .filter_map(|face| match &face.surface {
            FaceSurface::BSpline(surface) => Some(surface.degrees()),
            _ => None,
        })
        .collect();
    degrees.sort_unstable();
    degrees
}

fn check_general_loft(
    name: &str,
    sections: &[Loop],
    ruled: bool,
    volume: f64,
    area: f64,
    faces: usize,
    degrees: &[(usize, usize)],
) {
    let shape =
        make_loft_general(sections, ruled).unwrap_or_else(|error| panic!("{name}: {error}"));
    validate(&shape).unwrap_or_else(|error| panic!("{name}: validate: {error}"));
    assert_eq!(shape.solid_count(), 1, "{name}: solid count");
    assert_eq!(shape.faces().len(), faces, "{name}: face count");
    let planes = shape
        .faces()
        .iter()
        .filter(|face| matches!(face.surface, FaceSurface::Plane(_)))
        .count();
    assert_eq!(planes, 2, "{name}: cap faces");
    let mut expected = degrees.to_vec();
    expected.sort_unstable();
    assert_eq!(
        b_spline_degrees(&shape),
        expected,
        "{name}: surface degrees"
    );
    let mass = measure(&shape).unwrap_or_else(|error| panic!("{name}: measure: {error}"));
    assert!(
        (mass.volume - volume).abs() <= 1e-6 * volume.abs(),
        "{name}: volume {} but expected {volume}",
        mass.volume
    );
    assert!(
        (mass.area - area).abs() <= 1e-6 * area.abs(),
        "{name}: area {} but expected {area}",
        mass.area
    );
}

#[test]
fn general_polygon_lofts_smooth_and_twisted_match_freecad() {
    let rs = vec![
        rect_loop(0.0, 0.0, 0.0, 10.0, 10.0, 0.0),
        rect_loop(1.0, 0.0, 5.0, 9.0, 8.0, 0.0),
        rect_loop(2.0, 1.0, 10.0, 7.0, 7.0, 0.0),
        rect_loop(1.0, 2.0, 15.0, 6.0, 5.0, 0.0),
        rect_loop(0.0, 0.0, 20.0, 4.0, 4.0, 0.0),
    ];
    check_general_loft(
        "five_smooth",
        &rs,
        false,
        1036.362761654971,
        699.3695621996528,
        6,
        &[(1, 4); 4],
    );
    check_general_loft(
        "three_smooth",
        &rs[..3],
        false,
        728.666254205492,
        498.26602862978143,
        6,
        &[(1, 2); 4],
    );
    check_general_loft(
        "four_smooth",
        &rs[..4],
        false,
        924.698138359064,
        609.5732664633933,
        6,
        &[(1, 3); 4],
    );
    let uneven = vec![
        rect_loop(0.0, 0.0, 0.0, 10.0, 10.0, 0.0),
        rect_loop(1.0, 0.0, 1.0, 9.0, 9.0, 0.0),
        rect_loop(2.0, 0.0, 10.0, 5.0, 5.0, 0.0),
    ];
    check_general_loft(
        "three_smooth_uneven",
        &uneven,
        false,
        486.49146061983294,
        422.58485170505605,
        6,
        &[(1, 2); 4],
    );

    let twist3 = vec![
        rect_loop(0.0, 0.0, 0.0, 4.0, 4.0, 0.0),
        rect_loop(0.0, 0.0, 10.0, 4.0, 4.0, 45.0),
        rect_loop(0.0, 0.0, 20.0, 4.0, 4.0, 90.0),
    ];
    check_general_loft(
        "twist3_ruled",
        &twist3,
        true,
        288.75805665989844,
        337.1970032784006,
        10,
        &[(1, 1); 8],
    );
    check_general_loft(
        "twist3_smooth",
        &twist3,
        false,
        316.3397786612521,
        351.4634571407655,
        6,
        &[(1, 2); 4],
    );
    let twist2 = vec![
        rect_loop(0.0, 0.0, 0.0, 4.0, 4.0, 0.0),
        rect_loop(0.0, 0.0, 10.0, 4.0, 4.0, 45.0),
    ];
    check_general_loft(
        "twist2_ruled",
        &twist2,
        true,
        144.37902832994922,
        184.5985016392003,
        6,
        &[(1, 1); 4],
    );
}

#[test]
fn general_circle_and_mixed_lofts_match_freecad() {
    let circle_r5 = circle_xy(5.0, 0.0, 0.0, 0.0);
    let circle_r5_30 = {
        let a0 = 30.0_f64.to_radians();
        let p = |a: f64| point(5.0 * a.cos(), 5.0 * a.sin(), 0.0);
        (
            vec![p(a0), p(a0 + std::f64::consts::PI)],
            vec![
                Some(p(a0 + 0.5 * std::f64::consts::PI)),
                Some(p(a0 + 1.5 * std::f64::consts::PI)),
            ],
        )
    };
    let rect10 = rect_loop(0.0, 0.0, 10.0, 12.0, 8.0, 0.0);
    check_general_loft(
        "c2_rect",
        &[circle_r5.clone(), rect10.clone()],
        true,
        876.9046739436066,
        526.721936750344,
        8,
        &[(6, 1), (6, 1), (6, 1), (6, 1), (9, 1), (9, 1)],
    );
    check_general_loft(
        "c2_rect_smooth",
        &[circle_r5.clone(), rect10.clone()],
        false,
        876.9046739436066,
        526.721936750344,
        8,
        &[(6, 1), (6, 1), (6, 1), (6, 1), (9, 1), (9, 1)],
    );
    check_general_loft(
        "c30_rect",
        &[circle_r5_30, rect10.clone()],
        true,
        875.6064080417588,
        526.3741577771679,
        6,
        &[(7, 1), (7, 1), (9, 1), (9, 1)],
    );
    check_general_loft(
        "c_offrect",
        &[circle_r5.clone(), rect_loop(3.0, 2.0, 10.0, 8.0, 8.0, 0.0)],
        true,
        715.2170721800558,
        464.81217702401,
        8,
        &[(6, 1), (6, 1), (6, 1), (6, 1), (8, 1), (8, 1)],
    );

    let circle_top = circle_xy(5.0, 3.0, 1.0, 10.0);
    check_general_loft(
        "shift_c2",
        &[circle_r5.clone(), circle_top.clone()],
        true,
        785.3981640540685,
        478.95143785696644,
        4,
        &[(10, 1), (10, 1)],
    );
    check_general_loft(
        "shift_c2_smooth",
        &[circle_r5.clone(), circle_top],
        false,
        785.3981640540685,
        478.95143785696644,
        4,
        &[(10, 1), (10, 1)],
    );
    check_general_loft(
        "shift_scale_c2",
        &[circle_r5.clone(), circle_xy(3.0, 3.0, 1.0, 10.0)],
        true,
        513.1268005065697,
        368.9588426366437,
        4,
        &[(10, 1), (10, 1)],
    );

    let rect10_mid = rect_loop(1.0, 0.0, 10.0, 12.0, 8.0, 0.0);
    let circle_top_r3 = circle_xy(3.0, 0.0, 0.0, 25.0);
    check_general_loft(
        "crc2_ruled",
        &[circle_r5.clone(), rect10_mid.clone(), circle_top_r3.clone()],
        true,
        1763.8711008084656,
        899.7355469026439,
        14,
        &[
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (8, 1),
            (8, 1),
            (9, 1),
            (9, 1),
        ],
    );
    check_general_loft(
        "crc2_smooth",
        &[circle_r5.clone(), rect10_mid, circle_top_r3],
        false,
        1949.2617526166805,
        975.3138088361338,
        8,
        &[(9, 2); 6],
    );

    let rect20_rot = rect_loop(1.0, 0.0, 20.0, 8.0, 8.0, 30.0);
    let circle_top_r4 = circle_xy(4.0, 0.0, 0.0, 30.0);
    check_general_loft(
        "cre_sq_c2_smooth",
        &[
            circle_r5.clone(),
            rect10.clone(),
            rect20_rot.clone(),
            circle_top_r4.clone(),
        ],
        false,
        2282.535853195356,
        1171.5887020870991,
        12,
        &[(7, 3); 10],
    );
    check_general_loft(
        "cre_sq_c2_ruled",
        &[circle_r5.clone(), rect10, rect20_rot, circle_top_r4.clone()],
        true,
        2254.1692167070278,
        1110.791248478615,
        32,
        &[
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (5, 1),
            (5, 1),
            (5, 1),
            (5, 1),
            (5, 1),
            (5, 1),
            (5, 1),
            (5, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (7, 1),
            (7, 1),
            (7, 1),
            (7, 1),
        ],
    );

    let rect10_crrc = rect_loop(0.0, 0.0, 10.0, 12.0, 8.0, 0.0);
    let rect20_crrc = rect_loop(2.0, 1.0, 20.0, 10.0, 6.0, 0.0);
    check_general_loft(
        "crrc2_smooth",
        &[
            circle_r5.clone(),
            rect10_crrc.clone(),
            rect20_crrc.clone(),
            circle_top_r4,
        ],
        false,
        2250.0528354381995,
        1160.763220655053,
        9,
        &[(9, 3); 7],
    );
    check_general_loft(
        "crrc2_ruled",
        &[
            circle_r5,
            rect10_crrc,
            rect20_crrc,
            circle_xy(4.0, 0.0, 0.0, 30.0),
        ],
        true,
        2204.1326440986386,
        1129.7053632706297,
        23,
        &[
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (1, 1),
            (3, 1),
            (3, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (6, 1),
            (9, 1),
            (9, 1),
            (9, 1),
            (9, 1),
        ],
    );

    check_general_loft(
        "three_circles_c2_smooth",
        &[
            circle_xy(5.0, 0.0, 0.0, 0.0),
            circle_xy(4.0, 1.0, 0.0, 10.0),
            circle_xy(3.0, 1.0, 1.0, 20.0),
        ],
        false,
        1026.2536014586979,
        613.4167894927473,
        4,
        &[(10, 2), (10, 2)],
    );
}

#[test]
fn a_general_loft_refuses_unsupported_sections_with_named_errors() {
    let circle = circle_xy(5.0, 0.0, 0.0, 0.0);

    // A tilted circle is not parallel to the first section.
    let tilted = {
        let angle = 20.0_f64.to_radians();
        let d = point(0.0, angle.sin(), angle.cos());
        let center = point(0.0, 0.0, 20.0);
        let u = point(1.0, 0.0, 0.0);
        let v = d.cross(u);
        let p = |a: f64| center + u * (5.0 * a.cos()) + v * (5.0 * a.sin());
        (
            vec![p(std::f64::consts::PI), p(0.0)],
            vec![
                Some(p(1.5 * std::f64::consts::PI)),
                Some(p(0.5 * std::f64::consts::PI)),
            ],
        )
    };
    let error = make_loft_general(&[circle.clone(), tilted], true).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("tilted"), "{error}");
    assert!(error.to_string().contains("parallel"), "{error}");

    // A D-shape and a rounded outline are arcs that are not a full circle.
    let d_shape = (
        vec![point(-5.0, 0.0, 0.0), point(5.0, 0.0, 0.0)],
        vec![Some(point(0.0, 5.0, 0.0)), None],
    );
    let error = make_loft_general(&[d_shape, circle.clone()], true).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("arc_through"), "{error}");
    assert!(error.to_string().contains("full circle"), "{error}");
    let rounded = (
        vec![
            point(-5.0, -3.0, 0.0),
            point(5.0, -3.0, 0.0),
            point(5.0, 3.0, 0.0),
            point(-5.0, 3.0, 0.0),
        ],
        vec![None, None, Some(point(6.0, 0.0, 0.0)), None],
    );
    let error = make_loft_general(&[rounded, circle.clone()], false).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );

    // Reversed winding, coincident planes and sections behind the first.
    let reversed = (
        vec![point(-5.0, 0.0, 20.0), point(5.0, 0.0, 20.0)],
        vec![Some(point(0.0, 5.0, 20.0)), Some(point(0.0, -5.0, 20.0))],
    );
    let error = make_loft_general(&[circle.clone(), reversed], true).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("wound the wrong way"), "{error}");
    let same_height = circle_xy(4.0, 0.0, 0.0, 0.0);
    let error = make_loft_general(&[circle.clone(), same_height], true).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("strictly ahead"), "{error}");
    let behind = circle_xy(4.0, 0.0, 0.0, -10.0);
    let error = make_loft_general(&[circle.clone(), behind], false).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("ordered"), "{error}");

    // Polygon smooth path: mismatched corner counts and a bow-tie section.
    let tri = (
        vec![
            point(0.0, 0.0, 0.0),
            point(10.0, 0.0, 0.0),
            point(5.0, 8.0, 0.0),
        ],
        vec![None; 3],
    );
    let quad = (square(0.0, 0.0, 10.0, 10.0), vec![None; 4]);
    let error = make_loft_general(&[tri, quad.clone()], false).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    let bow_tie = (
        vec![
            point(0.0, 0.0, 0.0),
            point(10.0, 10.0, 0.0),
            point(10.0, 0.0, 0.0),
            point(0.0, 10.0, 0.0),
        ],
        vec![None; 4],
    );
    let error = make_loft_general(&[bow_tie, quad], false).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
}

#[test]
fn a_polygon_sweep_that_crosses_or_retraces_itself_is_refused() {
    let profile = vec![
        point(-2.0, -2.0, 0.0),
        point(2.0, -2.0, 0.0),
        point(2.0, 2.0, 0.0),
        point(-2.0, 2.0, 0.0),
    ];
    // The last run passes through the first run: counting both would double
    // the overlapping volume (1760 instead of the 1696 union).
    let open = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 30.0),
        point(20.0, 0.0, 30.0),
        point(20.0, 0.0, 10.0),
        point(-20.0, 0.0, 10.0),
    ];
    let error = make_sweep(&profile, &open).unwrap_err();
    assert!(matches!(error, ShapeError::BadSweep { .. }), "{error}");
    assert!(error.to_string().contains("intersects"), "{error}");
    assert!(error.to_string().contains("segment 1"), "{error}");
    assert!(error.to_string().contains("segment 4"), "{error}");

    // An open path that loops back and retraces its first run.
    let retrace = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 10.0),
        point(10.0, 0.0, 10.0),
        point(10.0, 0.0, 0.0),
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 10.0),
    ];
    let error = make_sweep(&profile, &retrace).unwrap_err();
    assert!(matches!(error, ShapeError::BadSweep { .. }), "{error}");

    // A closed path whose runs cross each other.
    let small = vec![
        point(-0.5, -0.5, 0.0),
        point(0.5, -0.5, 0.0),
        point(0.5, 0.5, 0.0),
        point(-0.5, 0.5, 0.0),
    ];
    let crossing_closed = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(20.0, 0.0, 20.0),
        point(-5.0, 0.0, 5.0),
        point(20.0, 0.0, 0.0),
        point(0.0, 0.0, 0.0),
    ];
    let error = make_sweep(&small, &crossing_closed).unwrap_err();
    assert!(matches!(error, ShapeError::BadSweep { .. }), "{error}");
    assert!(error.to_string().contains("closed run 1"), "{error}");
    assert!(error.to_string().contains("closed run 3"), "{error}");

    let bow_tie = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(20.0, 0.0, 0.0),
        point(20.0, 0.0, 20.0),
        point(0.0, 0.0, 0.0),
    ];
    // A bow-tie ring has zero signed area, so it is refused even earlier.
    let error = make_sweep(&small, &bow_tie).unwrap_err();
    assert!(matches!(error, ShapeError::BadProfile { .. }), "{error}");
    assert!(error.to_string().contains("encloses no area"), "{error}");

    // Control: a U whose parallel legs are 4.1 apart clears the 4 wide
    // profile, and a closed 20 x 30 rectangular ring is simple.
    let clear_u = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(4.1, 0.0, 20.0),
        point(4.1, 0.0, 0.0),
    ];
    let shape = make_sweep(&profile, &clear_u).unwrap();
    validate(&shape).unwrap();
    assert_close(
        measure(&shape).unwrap().volume,
        705.6,
        1e-7,
        "clear U volume",
    );

    let ring_path = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(20.0, 0.0, 20.0),
        point(20.0, 0.0, 0.0),
        point(20.0, 0.0, -10.0),
        point(0.0, 0.0, -10.0),
        point(0.0, 0.0, 0.0),
    ];
    let ring = make_sweep(&profile, &ring_path).unwrap();
    validate(&ring).unwrap();
    assert_close(measure(&ring).unwrap().volume, 1600.0, 1e-7, "ring volume");
}

#[test]
fn a_round_sweep_whose_path_crosses_itself_is_refused() {
    let profile = circle_xy(1.0, 0.0, 0.0, 0.0);
    let open = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 30.0),
        point(20.0, 0.0, 30.0),
        point(20.0, 0.0, 10.0),
        point(-20.0, 0.0, 10.0),
    ];
    let error = sweep(&profile, &[], &open, &[None; 4]).unwrap_err();
    assert!(matches!(error, ShapeError::BadSweep { .. }), "{error}");
    assert!(error.to_string().contains("runs 1 and 4"), "{error}");
    assert!(error.to_string().contains("diameter"), "{error}");

    let closed = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(20.0, 0.0, 20.0),
        point(0.0, 0.0, 0.0),
        point(20.0, 0.0, 0.0),
        point(0.0, 0.0, 0.0),
    ];
    let error = sweep(&profile, &[], &closed, &[None; 5]).unwrap_err();
    assert!(matches!(error, ShapeError::BadSweep { .. }), "{error}");
    assert!(error.to_string().contains("runs 1 and 3"), "{error}");

    // Control: two parallel legs 2.1 apart with a 2.0 diameter profile clear
    // one another and build the three mitred legs.
    let clear_u = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(2.1, 0.0, 20.0),
        point(2.1, 0.0, 0.0),
    ];
    let shape = sweep(&profile, &[], &clear_u, &[None; 3]).unwrap();
    validate(&shape).unwrap();
    let pi = std::f64::consts::PI;
    assert_close(
        measure(&shape).unwrap().volume,
        pi * 42.1,
        1e-7,
        "clear round U volume",
    );
}

#[test]
fn a_round_sweep_through_a_tangent_arc_bend_is_not_refused_as_overlapping() {
    // The fan duct elbow `r9_fan_duct_elbow_sweep`: two straight legs joined by
    // a tangent 90-degree arc of radius 24 with a profile radius of 18. The
    // straight runs' tangent points are sqrt(2) * 24 = 33.94 apart, less than
    // the 36 diameter, but the arc between them keeps the tube regular.
    let profile = circle_xy(18.0, 0.0, 0.0, 0.0);
    let path = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 30.0),
        point(24.0, 0.0, 54.0),
        point(60.0, 0.0, 54.0),
    ];
    let through = [
        None,
        Some(point(7.029437251522859, 0.0, 46.97056274847714)),
        None,
    ];
    let shape = sweep(&profile, &[], &path, &through).unwrap();
    validate(&shape).unwrap();
    let pi = std::f64::consts::PI;
    let expected = pi * 18.0 * 18.0 * (66.0 + 12.0 * pi);
    assert_close(
        measure(&shape).unwrap().volume,
        expected,
        1e-7,
        "tangent arc elbow volume",
    );
}

#[test]
fn a_twisted_sweep_at_half_a_turn_is_refused_and_other_twists_build() {
    let profile = vec![
        point(-2.0, -2.0, 0.0),
        point(2.0, -2.0, 0.0),
        point(2.0, 2.0, 0.0),
        point(-2.0, 2.0, 0.0),
    ];
    let path = [point(0.0, 0.0, 0.0), point(0.0, 0.0, 10.0)];
    for angle in [180.0, -180.0, 540.0, 900.0] {
        let error = make_sweep_twisted(&profile, &path, angle).unwrap_err();
        assert!(matches!(error, ShapeError::BadSweep { .. }), "{error}");
        assert!(error.to_string().contains("180"), "{error}");
    }
    // Controls: twists away from an odd multiple of 180 degrees still build,
    // and 200 degrees has a smaller volume than 180 + 20 would suggest because
    // the bilinear sides narrow toward the middle.
    let shape = make_sweep_twisted(&profile, &path, 200.0).unwrap();
    validate(&shape).unwrap();
    assert_close(
        measure(&shape).unwrap().volume,
        56.54972689141813,
        1e-9,
        "200 degree twist volume",
    );
    for angle in [90.0, 270.0, 360.0, 720.0] {
        let shape = make_sweep_twisted(&profile, &path, angle).unwrap();
        validate(&shape).unwrap();
    }
    assert_close(
        measure(&make_sweep_twisted(&profile, &path, 360.0).unwrap())
            .unwrap()
            .volume,
        160.0,
        1e-8,
        "360 degree twist volume",
    );
}

#[test]
fn rounded_arc_through_points_snap_to_the_exact_tangent_arc() {
    // The 90-degree elbow centreline: 20 mm up, a radius-25 quarter circle,
    // then 20 mm along +x. A user who rounds the arc_through point to a few
    // decimals still has a tangent path; the fitted circle must snap to the
    // exact tangent arc instead of leaving two slightly different circles at
    // the join (which made the sweep fail as a wire that does not close).
    let profile = circle_xy(10.0, 0.0, 0.0, 0.0);
    let path = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(25.0, 0.0, 45.0),
        point(45.0, 0.0, 45.0),
    ];
    let pi = std::f64::consts::PI;
    let expected = 100.0 * pi * (40.0 + 12.5 * pi);
    for (x, z) in [
        (7.322330470336311, 37.67766952966369),
        (7.32233047, 37.67766953),
        (7.322330, 37.677670),
        (7.3223, 37.6777),
        (7.32, 37.68),
    ] {
        let through = [None, Some(point(x, 0.0, z)), None];
        let shape = sweep(&profile, &[], &path, &through).unwrap();
        validate(&shape).unwrap();
        let mass = measure(&shape).unwrap();
        assert_close(mass.volume, expected, 1e-6, "rounded elbow volume");
    }

    // The S-bend has two arcs, each meeting a straight run at both ends.
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let s_bend = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 10.0),
        point(10.0, 0.0, 20.0),
        point(25.0, 0.0, 20.0),
        point(35.0, 0.0, 10.0),
        point(35.0, 0.0, 0.0),
    ];
    let s_through = [
        None,
        Some(point(2.928932, 0.0, 17.071068)),
        None,
        Some(point(32.071068, 0.0, 17.071068)),
        None,
    ];
    let shape = sweep(&profile, &[], &s_bend, &s_through).unwrap();
    validate(&shape).unwrap();
    assert_close(
        measure(&shape).unwrap().volume,
        834.607147546145,
        1e-6,
        "rounded S-bend volume",
    );
}

#[test]
fn a_path_arc_that_is_not_tangent_to_its_run_is_refused_by_name() {
    let profile = circle_xy(2.0, 0.0, 0.0, 0.0);
    let path = [
        point(0.0, 0.0, 0.0),
        point(0.0, 0.0, 20.0),
        point(20.0, 0.0, 35.0),
        point(40.0, 0.0, 35.0),
    ];
    // The arc through this point leaves the vertical run at a visibly
    // different angle, far beyond coordinate rounding.
    let through = [None, Some(point(10.0, 0.0, 30.0)), None];
    let error = sweep(&profile, &[], &path, &through).unwrap_err();
    assert!(
        matches!(error, ShapeError::UnsupportedFeature { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("not tangent"), "{error}");
}
