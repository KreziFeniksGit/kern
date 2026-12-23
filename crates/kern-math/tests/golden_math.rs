//! Phase 1 accuracy gate: every point and derivative in
//! `oracle/golden/math.json` must match ours to 1e-9 relative.
//!
//! The golden values come from OCCT 7.8.1 through FreeCAD; nothing here is
//! compared against numbers we produced ourselves. The file is read where it
//! lives in the project, so a changed golden file is picked up immediately.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kern_math::{BSplineCurve, BSplineSurface, KnotData, Vec3};
use serde::Deserialize;

/// 1e-9 relative, as the phase table asks.
const RELATIVE: f64 = 1e-9;
/// Floor so that an exactly-zero value is compared in absolute terms.
const ABSOLUTE_FLOOR: f64 = 1e-12;

#[derive(Debug, Deserialize)]
struct Golden {
    curves: Vec<CurveCase>,
    surfaces: Vec<SurfaceCase>,
}

#[derive(Debug, Deserialize)]
struct CurveCase {
    degree: usize,
    knots: Vec<f64>,
    mults: Vec<usize>,
    poles: Vec<[f64; 3]>,
    weights: Option<Vec<f64>>,
    samples: Vec<CurveSample>,
    distances: Vec<DistanceSample>,
}

#[derive(Debug, Deserialize)]
struct DistanceSample {
    point: [f64; 3],
    distance: f64,
}

#[derive(Debug, Deserialize)]
struct CurveSample {
    t: f64,
    point: [f64; 3],
    d1: [f64; 3],
    d2: [f64; 3],
}

#[derive(Debug, Deserialize)]
struct SurfaceCase {
    degree_u: usize,
    degree_v: usize,
    knots_u: Vec<f64>,
    mults_u: Vec<usize>,
    knots_v: Vec<f64>,
    mults_v: Vec<usize>,
    poles: Vec<Vec<[f64; 3]>>,
    weights: Option<Vec<Vec<f64>>>,
    samples: Vec<SurfaceSample>,
}

#[derive(Debug, Deserialize)]
struct SurfaceSample {
    u: f64,
    v: f64,
    point: [f64; 3],
    du: [f64; 3],
    dv: [f64; 3],
    duv: [f64; 3],
}

fn golden() -> Golden {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("oracle")
        .join("golden")
        .join("math.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is not the expected JSON: {error}", path.display()))
}

fn v3(point: [f64; 3]) -> Vec3 {
    Vec3::new(point[0], point[1], point[2])
}

fn build_curve(index: usize, case: &CurveCase) -> BSplineCurve {
    let poles = case.poles.iter().map(|&p| v3(p)).collect();
    let knots = KnotData::new(case.knots.clone(), case.mults.clone());
    BSplineCurve::new(case.degree, poles, case.weights.clone(), &knots).unwrap_or_else(|error| {
        panic!(
            "curve {index} (degree {}) was refused: {error}",
            case.degree
        )
    })
}

/// Compare one value and, instead of stopping, push a readable problem.
fn check(failures: &mut Vec<String>, what: &str, got: Vec3, want: [f64; 3]) {
    let want = v3(want);
    let error = got.distance(want);
    let allowed = RELATIVE * want.norm().max(1.0) + ABSOLUTE_FLOOR;
    if error > allowed {
        failures.push(format!(
            "{what}: got {got}, expected {want} (off by {error:.3e}, allowed {allowed:.1e})"
        ));
    }
}

#[test]
fn every_curve_point_and_derivative_matches_occt() {
    let golden = golden();
    assert!(
        !golden.curves.is_empty(),
        "math.json holds no curves; the test would prove nothing"
    );
    let mut failures = Vec::new();
    let mut samples = 0usize;
    for (index, case) in golden.curves.iter().enumerate() {
        let curve = build_curve(index, case);
        for sample in &case.samples {
            samples += 1;
            let (point, d1, d2) = curve
                .d2(sample.t)
                .unwrap_or_else(|error| panic!("curve {index} at t={}: {error}", sample.t));
            let where_ = format!(
                "curve {index} (degree {}, {} poles) at t={}",
                case.degree,
                case.poles.len(),
                sample.t
            );
            check(
                &mut failures,
                &format!("{where_} point"),
                point,
                sample.point,
            );
            check(&mut failures, &format!("{where_} d1"), d1, sample.d1);
            check(&mut failures, &format!("{where_} d2"), d2, sample.d2);
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} curve samples are off:\n{}",
        failures.len(),
        samples * 3,
        failures.join("\n")
    );
    println!("{samples} curve samples match OCCT to {RELATIVE:e} relative");
}

#[test]
fn every_curve_distance_matches_occt() {
    let golden = golden();
    assert!(
        golden.curves.iter().any(|case| !case.distances.is_empty()),
        "math.json holds no distances; the test would prove nothing"
    );
    let mut failures = Vec::new();
    let mut samples = 0usize;
    for (index, case) in golden.curves.iter().enumerate() {
        let curve = build_curve(index, case);
        for sample in &case.distances {
            samples += 1;
            let query = v3(sample.point);
            let projection = curve
                .project_point(query)
                .unwrap_or_else(|error| panic!("curve {index}, query {query}: {error}"));
            let error = (projection.distance - sample.distance).abs();
            let allowed = RELATIVE * sample.distance.max(1.0) + ABSOLUTE_FLOOR;
            if error > allowed {
                failures.push(format!(
                    "curve {index} (degree {}, {} poles) from {query}: got distance {:.12}, expected {:.12} (off by {error:.3e}, allowed {allowed:.1e}, parameter {})",
                    case.degree,
                    case.poles.len(),
                    projection.distance,
                    sample.distance,
                    projection.parameter
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {samples} curve distances are off:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!("{samples} curve distances match OCCT to {RELATIVE:e} relative");
}

#[test]
fn every_surface_point_and_derivative_matches_occt() {
    let golden = golden();
    assert!(
        !golden.surfaces.is_empty(),
        "math.json holds no surfaces; the test would prove nothing"
    );
    let mut failures = Vec::new();
    let mut samples = 0usize;
    for (index, case) in golden.surfaces.iter().enumerate() {
        let poles = case
            .poles
            .iter()
            .map(|row| row.iter().map(|&p| v3(p)).collect())
            .collect();
        let surface = BSplineSurface::new(
            case.degree_u,
            case.degree_v,
            poles,
            case.weights.clone(),
            &KnotData::new(case.knots_u.clone(), case.mults_u.clone()),
            &KnotData::new(case.knots_v.clone(), case.mults_v.clone()),
        )
        .unwrap_or_else(|error| {
            panic!(
                "surface {index} (degree {}x{}) was refused: {error}",
                case.degree_u, case.degree_v
            )
        });
        for sample in &case.samples {
            samples += 1;
            let values = surface
                .derivatives(sample.u, sample.v)
                .unwrap_or_else(|error| {
                    panic!("surface {index} at ({}, {}): {error}", sample.u, sample.v)
                });
            let where_ = format!(
                "surface {index} (degree {}x{}, {}x{} poles) at u={} v={}",
                case.degree_u,
                case.degree_v,
                case.poles.len(),
                case.poles[0].len(),
                sample.u,
                sample.v
            );
            check(
                &mut failures,
                &format!("{where_} point"),
                values.point,
                sample.point,
            );
            check(&mut failures, &format!("{where_} du"), values.du, sample.du);
            check(&mut failures, &format!("{where_} dv"), values.dv, sample.dv);
            check(
                &mut failures,
                &format!("{where_} duv"),
                values.duv,
                sample.duv,
            );
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} surface samples are off:\n{}",
        failures.len(),
        samples * 4,
        failures.join("\n")
    );
    println!("{samples} surface samples match OCCT to {RELATIVE:e} relative");
}
