//! OCCT-written surfaces of linear extrusion: an ellipse swept in any
//! direction is imported as its exact rational tensor-product B-spline, measured
//! in closed form, and written back as the native `SURFACE_OF_LINEAR_EXTRUSION`
//! of an `ELLIPSE` (the representation OCCT itself uses).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::PI;

use kern_math::Vec3;
use kern_step::{ReadError, read, write};
use kern_topo::{FaceSurface, measure};

const PRISM: &str = include_str!("../../../evidence/stepimport/corpus/x_ellipse_prism.step");
const TILTED: &str =
    include_str!("../../../evidence/stepimport/corpus/x_ellipse_prism_tilted.step");
const SPLINE_EXTRUDE: &str =
    include_str!("../../../evidence/stepimport/corpus/x_spline_extrude.step");

/// Two identical ellipse caps, `2 pi a b`, plus the lateral area: the ellipse
/// perimeter `4 a E(1 - b^2/a^2)` times the sweep length 4.
const PERIMETER: f64 = 36.366_862_783_168_59;
const VOLUME: f64 = 301.592_894_744_620_14; // 2 pi 8 3 4

fn assert_rel(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let error = (actual - expected).abs() / expected.abs().max(1e-12);
    assert!(
        error <= tolerance,
        "{what}: {actual} vs {expected} (relative {error:e})"
    );
}

fn surface_kinds(shape: &kern_topo::Shape) -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = shape
        .faces()
        .iter()
        .map(|face| face.surface.kind())
        .collect();
    kinds.sort_unstable();
    kinds
}

#[test]
fn an_extruded_ellipse_is_imported_exactly() {
    let cases = [
        (PRISM, Vec3::new(0.0, 0.0, 2.0)),
        (TILTED, Vec3::new(4.0, 2.0, 1.0 + 1.732_050_807_568_877_2)),
    ];
    for (text, center) in cases {
        let shape = read(text).unwrap();
        assert_eq!(shape.solid_count(), 1);
        assert_eq!(shape.faces().len(), 3);
        assert_eq!(
            surface_kinds(&shape),
            ["b-spline surface", "plane", "plane"]
        );
        assert!(matches!(
            shape
                .faces()
                .iter()
                .find(|face| matches!(face.surface, FaceSurface::BSpline(_)))
                .map(|face| &face.surface),
            Some(FaceSurface::BSpline(_))
        ));

        let mass = measure(&shape).unwrap();
        assert_rel(mass.volume, VOLUME, 1e-12, "volume");
        let expected_area = 2.0 * PI * 24.0 + 4.0 * PERIMETER;
        assert_rel(mass.area, expected_area, 1e-12, "area");
        assert!(
            mass.center.distance(center) < 1e-9,
            "centre of mass {} vs {center}",
            mass.center
        );
    }
}

#[test]
fn an_extruded_ellipse_round_trips_as_a_native_extrusion() {
    for text in [PRISM, TILTED] {
        let shape = read(text).unwrap();
        let before = measure(&shape).unwrap();
        let written = write(&shape).unwrap();
        assert!(
            written.contains("SURFACE_OF_LINEAR_EXTRUSION("),
            "the ellipse extrusion must be written as the native surface"
        );
        assert!(
            !written.contains("B_SPLINE_SURFACE("),
            "no B-spline surface should remain after exact recognition"
        );
        assert!(
            written.contains("ELLIPSE("),
            "the extrusion profile must be an exact ELLIPSE"
        );

        let back = read(&written).unwrap();
        assert_eq!(back.solid_count(), 1);
        assert_eq!(back.faces().len(), 3);
        assert_eq!(surface_kinds(&back), ["b-spline surface", "plane", "plane"]);
        let after = measure(&back).unwrap();
        assert_rel(after.volume, before.volume, 1e-12, "volume");
        assert_rel(after.area, before.area, 1e-12, "area");
        assert!(
            after.center.distance(before.center) < 1e-9,
            "centre of mass {} vs {}",
            after.center,
            before.center
        );
        let inertia_scale = before
            .inertia
            .iter()
            .fold(0.0_f64, |scale, value| scale.max(value.abs()));
        for (a, b) in after.inertia.iter().zip(before.inertia) {
            assert!((*a - b).abs() <= 1e-9 * inertia_scale, "inertia {a} vs {b}");
        }
    }
}

/// A round bar swept along a diagonal segment: the kernel stores the
/// lateral face as a rational quadratic sweep with unit knots `0..1`. The
/// writer must recognize the exact circle profile and emit the native
/// extrusion of a `CIRCLE`, which STEP readers measure exactly.
#[test]
fn a_diagonal_round_sweep_round_trips_as_a_circle_extrusion() {
    let corners = [Vec3::new(-12.0, 0.0, 0.0), Vec3::new(12.0, 0.0, 0.0)];
    let through = [
        Some(Vec3::new(0.0, -12.0, 0.0)),
        Some(Vec3::new(0.0, 12.0, 0.0)),
    ];
    let path = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(30.0, 0.0, 60.0)];
    let path_through = [None];
    let shape =
        kern_topo::make_round_sweep((&corners, &through), &[], (&path, &path_through)).unwrap();
    let before = measure(&shape).unwrap();
    // The circular profile stays in its XY plane and is swept by the path
    // vector (30, 0, 60), so the volume is the base area times the height 60.
    let expected_volume = PI * 144.0 * 60.0;
    assert_rel(before.volume, expected_volume, 1e-12, "exact volume");

    let written = write(&shape).unwrap();
    assert!(
        written.contains("SURFACE_OF_LINEAR_EXTRUSION("),
        "the round sweep must be written as a native extrusion"
    );
    assert!(
        written.contains("CIRCLE("),
        "the extrusion profile must be an exact CIRCLE"
    );
    assert!(
        !written.contains("B_SPLINE_SURFACE("),
        "no B-spline surface should remain"
    );

    let back = read(&written).unwrap();
    assert_eq!(back.solid_count(), 1);
    let after = measure(&back).unwrap();
    assert_rel(after.volume, before.volume, 1e-12, "volume");
    assert_rel(after.area, before.area, 1e-12, "area");
    assert!(after.center.distance(before.center) < 1e-9, "centre");
}

#[test]
fn an_in_plane_spline_extrusion_is_still_refused() {
    // OCCT's own file is an open six-face shell (no solid, zero volume): the
    // profile lies in the XZ plane and the sweep lies in that same plane, so
    // the extrusion is degenerate. It cannot be an exact closed solid.
    match read(SPLINE_EXTRUDE) {
        Err(ReadError::Unsupported(message)) => {
            assert!(
                message.contains("linear extrusion of a line"),
                "unexpected refusal: {message}"
            );
        }
        Err(other) => panic!("unexpected error: {other}"),
        Ok(_) => panic!("the degenerate open shell must not be accepted"),
    }
}
