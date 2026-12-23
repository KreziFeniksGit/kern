//! B-spline and surface-of-revolution STEP import: exact evaluation,
//! projection and mass properties against FreeCAD 1.1.4 / OCCT 7.8.1.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use kern_math::Vec3;
use kern_step::{read, write};
use kern_topo::{FaceDomain, FaceSurface, face_area, measure};
use serde_json::Value;

const REFERENCE: &str = include_str!("data/nurbs_reference.json");

struct CorpusFile {
    name: &'static str,
    text: &'static str,
    face_count: usize,
}

const CORPUS: &[CorpusFile] = &[
    CorpusFile {
        name: "x_plotter_wrist_lift_sector",
        text: include_str!("../../../evidence/stepimport/corpus/x_plotter_wrist_lift_sector.step"),
        face_count: 55,
    },
    CorpusFile {
        name: "x_plotter_wrist_wrist_carriage",
        text: include_str!(
            "../../../evidence/stepimport/corpus/x_plotter_wrist_wrist_carriage.step"
        ),
        face_count: 234,
    },
    CorpusFile {
        name: "x_plotter_y_idler_bracket",
        text: include_str!("../../../evidence/stepimport/corpus/x_plotter_y_idler_bracket.step"),
        face_count: 93,
    },
    CorpusFile {
        name: "x_plotter_wrist_wrist_hub",
        text: include_str!("../../../evidence/stepimport/corpus/x_plotter_wrist_wrist_hub.step"),
        face_count: 38,
    },
    CorpusFile {
        name: "x_loft_circle_square",
        text: include_str!("../../../evidence/stepimport/corpus/x_loft_circle_square.step"),
        face_count: 7,
    },
    CorpusFile {
        name: "x_spline_revolve",
        text: include_str!("../../../evidence/stepimport/corpus/x_spline_revolve.step"),
        face_count: 3,
    },
];

fn vec3(value: &Value) -> Vec3 {
    let list = value.as_array().unwrap();
    Vec3::new(
        list[0].as_f64().unwrap(),
        list[1].as_f64().unwrap(),
        list[2].as_f64().unwrap(),
    )
}

fn normalized(vector: Vec3) -> Vec3 {
    let length = vector.norm();
    assert!(length > 0.0, "zero tangent");
    vector * (1.0 / length)
}

fn references() -> Value {
    serde_json::from_str(REFERENCE).unwrap()
}

#[test]
fn nurbs_and_revolution_faces_match_freecad_evaluation_and_projection() {
    let reference = references();
    for file in CORPUS {
        let shape = read(file.text).unwrap();
        let entry = &reference[file.name];
        for face_ref in entry["faces"].as_array().unwrap() {
            let index = face_ref["index"].as_u64().unwrap() as usize;
            let kind = face_ref["kind"].as_str().unwrap();
            let FaceSurface::BSpline(spline) = &shape.faces()[index].surface else {
                panic!("{} face {index} is not a B-spline surface", file.name);
            };
            if kind == "SurfaceOfRevolution" {
                assert_eq!(spline.degrees().0, 2, "{} face {index}", file.name);
                assert_eq!(spline.pole_counts().0, 9, "{} face {index}", file.name);
                let knots_u = spline.expanded_knots_u();
                assert_eq!(
                    knots_u,
                    &[
                        0.0,
                        0.0,
                        0.0,
                        FRAC_PI_2,
                        FRAC_PI_2,
                        PI,
                        PI,
                        3.0 * FRAC_PI_2,
                        3.0 * FRAC_PI_2,
                        TAU,
                        TAU,
                        TAU,
                    ],
                    "{} face {index} revolution knots",
                    file.name
                );
                let basis_poles = face_ref["basis_poles"].as_array().unwrap();
                let basis_weights = face_ref["basis_weights"].as_array().unwrap();
                assert_eq!(spline.poles()[0].len(), basis_poles.len());
                for (column, (pole, expected)) in
                    spline.poles()[0].iter().zip(basis_poles).enumerate()
                {
                    let expected = vec3(expected);
                    assert!(
                        pole.distance(expected) <= 1e-12 * (1.0 + expected.norm()),
                        "{} face {index} profile pole {column}",
                        file.name
                    );
                    let weight = spline.weights().unwrap()[0][column];
                    let expected_weight = basis_weights[column].as_f64().unwrap();
                    assert!(
                        (weight - expected_weight).abs() <= 1e-12 * expected_weight.max(1.0),
                        "{} face {index} profile weight {column}",
                        file.name
                    );
                }
                assert_eq!(
                    spline.degrees().1,
                    face_ref["basis_degree"].as_u64().unwrap() as usize
                );
                let bounds = face_ref["basis_bounds"].as_array().unwrap();
                let (v0, v1) = spline.domain_v();
                assert!((v0 - bounds[0].as_f64().unwrap()).abs() <= 1e-12);
                assert!((v1 - bounds[1].as_f64().unwrap()).abs() <= 1e-12);
            }

            for sample in face_ref["samples"].as_array().unwrap() {
                let u = sample["u"].as_f64().unwrap();
                let v = sample["v"].as_f64().unwrap();
                let expected = vec3(&sample["point"]);
                let expected_du = normalized(vec3(&sample["du"]));
                let expected_dv = normalized(vec3(&sample["dv"]));
                let (u, v) = if kind == "SurfaceOfRevolution" {
                    // The reader converts a revolution surface to an exact
                    // rational B-spline whose u reparameterizes each quarter
                    // turn; project the OCCT sample point to find that
                    // parameter, then compare the geometry there.
                    let projection = spline.project_point(expected).unwrap();
                    let scale = 1.0 + expected.norm();
                    assert!(
                        projection.point.distance(expected) <= 1e-12 * scale,
                        "{} face {index} revolution sample projection residual {:e}",
                        file.name,
                        projection.point.distance(expected)
                    );
                    assert!(
                        (projection.v - v).abs() <= 1e-9 * (1.0 + v.abs()),
                        "{} face {index} revolution sample v {} vs {}",
                        file.name,
                        projection.v,
                        v
                    );
                    (projection.u, projection.v)
                } else {
                    (u, v)
                };
                let derivatives = spline.derivatives(u, v).unwrap();
                let scale = 1.0 + expected.norm();
                assert!(
                    derivatives.point.distance(expected) <= 1e-12 * scale,
                    "{} face {index} point error {:e}",
                    file.name,
                    derivatives.point.distance(expected)
                );
                let tangent_error = normalized(derivatives.du).distance(expected_du);
                assert!(
                    tangent_error <= 1e-12,
                    "{} face {index} du error {tangent_error:e}",
                    file.name
                );
                let tangent_error = normalized(derivatives.dv).distance(expected_dv);
                assert!(
                    tangent_error <= 1e-12,
                    "{} face {index} dv error {tangent_error:e}",
                    file.name
                );
            }

            // Projection: move each OCCT sample point along its OCCT normal
            // by a fixed distance and ask for the closest surface point back.
            // The expected point and distance are the OCCT values, so the
            // comparison is exact to 1e-12 rather than to OCCT's iterative
            // projection tolerance.
            for sample in face_ref["samples"].as_array().unwrap() {
                let u = sample["u"].as_f64().unwrap();
                let v = sample["v"].as_f64().unwrap();
                let point = vec3(&sample["point"]);
                let du = normalized(vec3(&sample["du"]));
                let dv = normalized(vec3(&sample["dv"]));
                let normal = normalized(du.cross(dv));
                let scale = 1.0 + point.norm();
                for offset in [0.1, -0.1] {
                    let query = point + normal * offset;
                    let projection = spline.project_point(query).unwrap();
                    let point_error = projection.point.distance(point);
                    assert!(
                        point_error <= 1e-12 * scale,
                        "{} face {index} sample ({u}, {v}) projection point error {point_error:e}",
                        file.name
                    );
                    let distance_error = (projection.distance - offset.abs()).abs();
                    assert!(
                        distance_error <= 1e-12 * scale,
                        "{} face {index} sample ({u}, {v}) projection distance error {distance_error:e}",
                        file.name
                    );
                    if kind != "SurfaceOfRevolution" {
                        assert!(
                            (projection.u - u).abs() <= 1e-12 * (1.0 + u.abs()),
                            "{} face {index} sample ({u}, {v}) projected u {}",
                            file.name,
                            projection.u
                        );
                        assert!(
                            (projection.v - v).abs() <= 1e-12 * (1.0 + v.abs()),
                            "{} face {index} sample ({u}, {v}) projected v {}",
                            file.name,
                            projection.v
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn nurbs_faces_measure_and_keep_their_chart_domains() {
    let reference = references();
    for file in CORPUS {
        let shape = read(file.text).unwrap();
        assert_eq!(
            shape.faces().len(),
            file.face_count,
            "{} face count",
            file.name
        );
        let entry = &reference[file.name];
        for face_ref in entry["faces"].as_array().unwrap() {
            let index = face_ref["index"].as_u64().unwrap() as usize;
            let expected = face_ref["area"].as_f64().unwrap();
            let actual = face_area(&shape, index).unwrap();
            // OCCT's own face area quadrature on the two idler bands reports
            // a few parts in 10^7; the kernel's composite rule is converged.
            let tolerance =
                if file.name == "x_plotter_y_idler_bracket" && (index == 75 || index == 76) {
                    2e-6
                } else {
                    1e-9
                };
            let error = (actual - expected).abs() / expected.max(1.0);
            assert!(
                error <= tolerance,
                "{} face {index} area {actual} expected {expected} (off by {error:e})",
                file.name
            );
            let face = &shape.faces()[index];
            match (file.name, index) {
                ("x_plotter_wrist_lift_sector", 4 | 50) => {
                    assert!(
                        matches!(face.domain, FaceDomain::Trimmed { .. }),
                        "{} face {index} should be trimmed",
                        file.name
                    );
                }
                _ => {
                    let FaceDomain::Rectangle { u0, u1, v0, v1 } = face.domain else {
                        panic!("{} face {index} should be a chart rectangle", file.name);
                    };
                    match (file.name, index) {
                        ("x_plotter_wrist_wrist_hub", 20 | 28) => {
                            assert!((u0 - 3.0 * FRAC_PI_2).abs() <= 1e-9);
                            assert!((u1 - TAU).abs() <= 1e-9);
                            assert!((v0 - 3.0 * FRAC_PI_2).abs() <= 1e-9);
                            assert!((v1 - TAU).abs() <= 1e-9);
                        }
                        ("x_spline_revolve", 1) => {
                            assert_eq!(u0, 0.0);
                            assert!((u1 - TAU).abs() <= 1e-12);
                            assert_eq!(v0, 0.0);
                            assert!((v1 - 11.971297588201).abs() <= 1e-12);
                        }
                        ("x_loft_circle_square", 0) => {
                            assert!((u0 - 4.0).abs() <= 1e-9);
                            assert!((u1 - 8.0).abs() <= 1e-9);
                            assert!((v0 - 0.0).abs() <= 1e-9);
                            assert!((v1 - 1.0).abs() <= 1e-9);
                        }
                        _ => {}
                    }
                }
            }
        }
        let mass = measure(&shape).unwrap();
        let expected_volume = entry["volume"].as_f64().unwrap();
        let expected_area = entry["area"].as_f64().unwrap();
        // OCCT's BRepGProp on the whole solid differs from the converged
        // integrals by up to about 1.5e-9 relative on the large plotter parts.
        let volume_error = (mass.volume - expected_volume).abs() / expected_volume;
        let area_error = (mass.area - expected_area).abs() / expected_area;
        assert!(
            volume_error <= 1e-8,
            "{} volume {} expected {expected_volume} (off by {volume_error:e})",
            file.name,
            mass.volume
        );
        assert!(
            area_error <= 1e-8,
            "{} area {} expected {expected_area} (off by {area_error:e})",
            file.name,
            mass.area
        );
    }
}

#[test]
fn nurbs_faces_round_trip_through_the_step_writer() {
    let reference = references();
    for file in CORPUS {
        let shape = read(file.text).unwrap();
        let text = write(&shape).unwrap();
        let again = read(&text).unwrap();
        assert_eq!(again.faces().len(), shape.faces().len(), "{}", file.name);
        assert_eq!(again.edges().len(), shape.edges().len(), "{}", file.name);
        if file.name == "x_plotter_wrist_wrist_hub" || file.name == "x_spline_revolve" {
            assert!(
                text.contains("SURFACE_OF_REVOLUTION('',"),
                "{} writer must keep the surface of revolution",
                file.name
            );
            assert!(
                !text.contains("B_SPLINE_SURFACE"),
                "{} writer must not turn the revolution surface into a B-spline surface",
                file.name
            );
        } else {
            assert!(
                text.contains("B_SPLINE_SURFACE"),
                "{} writer must keep the B-spline surface",
                file.name
            );
        }
        let before = measure(&shape).unwrap();
        let after = measure(&again).unwrap();
        let volume_error = (after.volume - before.volume).abs() / before.volume;
        let area_error = (after.area - before.area).abs() / before.area;
        assert!(
            volume_error <= 1e-9,
            "{} round-trip volume {} became {} ({volume_error:e})",
            file.name,
            before.volume,
            after.volume
        );
        assert!(
            area_error <= 1e-9,
            "{} round-trip area {} became {} ({area_error:e})",
            file.name,
            before.area,
            after.area
        );
        let entry = &reference[file.name];
        let expected_volume = entry["volume"].as_f64().unwrap();
        let expected_area = entry["area"].as_f64().unwrap();
        let volume_error = (after.volume - expected_volume).abs() / expected_volume;
        let area_error = (after.area - expected_area).abs() / expected_area;
        assert!(
            volume_error <= 1e-8,
            "{} round-trip volume {} expected {expected_volume} ({volume_error:e})",
            file.name,
            after.volume
        );
        assert!(
            area_error <= 1e-8,
            "{} round-trip area {} expected {expected_area} ({area_error:e})",
            file.name,
            after.area
        );
    }
}
