//! Regression: the tangent/near-tangent boolean family, the round-7 guard
//! recipes that used to refuse or mismatch, the tangent hex-prism fuse and
//! the twenty random primitive recipes.
//!
//! Expected values come from the checked-in evidence folders:
//! - `evidence/tangent_family/fc_ref.json` (FreeCAD 1.1.4 / OCCT 7.8.1),
//! - `evidence/round7/fc_ref.json` overlaid by `analytic_ref.json` for the six
//!   cylinder/cylinder recipes where OCCT's stored boolean result is less
//!   accurate than the independent integral,
//! - `evidence/round6/minimal/fc_ref.json` for `hex_tangent_cyl_fuse`,
//! - `evidence/random20/fc_ref.json` overlaid by its `analytic_ref.json` for
//!   `r09_t_bar_cyl`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, build_result};
use kern_topo::{WireKind, measure};
use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn read_json(relative: &str) -> Value {
    let path = format!("{ROOT}/{relative}");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn recipe_text(relative: &str) -> String {
    let path = format!("{ROOT}/{relative}");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn check_recipe(
    name: &str,
    recipe_relative: &str,
    reference: &Value,
    tolerance: f64,
    inertia_tolerance: f64,
) {
    let recipe = Recipe::parse(&recipe_text(recipe_relative))
        .unwrap_or_else(|error| panic!("{name}: {}", error.message));
    let built = build_result(&recipe).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    let mass = measure(&built.shape).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    let want_volume = reference["volume"].as_f64().unwrap();
    let want_area = reference["area"].as_f64().unwrap();
    let rel_volume = (mass.volume - want_volume).abs() / want_volume.abs().max(1.0);
    let rel_area = (mass.area - want_area).abs() / want_area.abs().max(1.0);
    assert!(
        rel_volume <= tolerance,
        "{name}: volume {} vs {want_volume} (rel {rel_volume:.2e})",
        mass.volume
    );
    assert!(
        rel_area <= tolerance,
        "{name}: area {} vs {want_area} (rel {rel_area:.2e})",
        mass.area
    );
    if let Some(want_solids) = reference["solids"].as_u64() {
        assert_eq!(
            built.shape.solids().len() as u64,
            want_solids,
            "{name}: solid count"
        );
    }
    if let Some(want_center) = reference["center"].as_array() {
        let got = [mass.center.x, mass.center.y, mass.center.z];
        let bbox = reference["bbox"].as_array().unwrap();
        let extent = (0..3)
            .map(|axis| (bbox[axis + 3].as_f64().unwrap() - bbox[axis].as_f64().unwrap()).abs())
            .fold(1.0_f64, f64::max);
        for (axis, (&got, want)) in got.iter().zip(want_center).enumerate() {
            let want = want.as_f64().unwrap();
            let error = (got - want).abs() / extent;
            assert!(
                error <= tolerance,
                "{name}: centre axis {axis} {got} vs {want} (rel {error:.2e})"
            );
        }
    }
    if let Some(want_inertia) = reference["inertia"].as_array() {
        let scale = want_inertia
            .iter()
            .map(|value| value.as_f64().unwrap().abs())
            .fold(1.0_f64, f64::max);
        let largest = mass
            .inertia
            .iter()
            .zip(want_inertia)
            .map(|(got, want)| (got - want.as_f64().unwrap()).abs())
            .fold(0.0_f64, f64::max);
        let relative = largest / scale;
        assert!(
            relative <= inertia_tolerance,
            "{name}: inertia max abs {largest:.3e} (rel {relative:.2e})"
        );
    }
}

#[test]
fn tangent_family_matches_freecad_references() {
    let refs = read_json("evidence/tangent_family/fc_ref.json");
    let results = refs["results"].as_object().unwrap();
    assert_eq!(results.len(), 12);
    for (name, entry) in results {
        check_recipe(
            name,
            entry["recipe"].as_str().unwrap(),
            &entry["fc"],
            1e-9,
            1e-8,
        );
    }
}

#[test]
fn round7_cylinder_intersections_match_analytic_references() {
    let refs = read_json("evidence/round7/fc_ref.json");
    let analytic = read_json("evidence/round7/analytic_ref.json");
    let results = analytic["results"].as_object().unwrap();
    assert_eq!(results.len(), 6);
    for (name, entry) in results {
        let mut reference = refs["results"][name]["fc"].clone();
        for key in ["volume", "area", "center", "inertia"] {
            reference[key] = entry[key].clone();
        }
        let recipe = format!("evidence/round7/recipes/{name}.json");
        check_recipe(name, &recipe, &reference, 1e-8, 1e-7);
    }
}

#[test]
fn common_oblique_cylinders_split_into_simple_faces() {
    let refs = read_json("evidence/round7/fc_ref.json");
    let entry = &refs["results"]["common_cyl_oblique45"];
    let path = "evidence/round7/recipes/common_cyl_oblique45.json";
    check_recipe("common_cyl_oblique45", path, &entry["fc"], 1e-8, 1e-7);
    // The common region of two equal-radius cylinders is the same four simple
    // faces OCCT builds; a self-touching wire is rejected on STEP readback.
    let recipe = Recipe::parse(&recipe_text(path)).unwrap();
    let built = build_result(&recipe).unwrap();
    assert_eq!(built.shape.solids().len(), 1);
    assert_eq!(built.shape.faces().len(), 4);
    assert_eq!(built.shape.edges().len(), 7);
    assert_eq!(built.shape.vertices().len(), 5);
    for face in built.shape.faces() {
        assert_eq!(face.wires.len(), 1);
        let WireKind::Edges(edges) = &face.wires[0].kind else {
            panic!("edge wire");
        };
        let mut starts = Vec::new();
        for oriented in edges {
            let edge = built.shape.edge(oriented.edge);
            let start = if oriented.forward {
                edge.start
            } else {
                edge.end
            };
            assert!(!starts.contains(&start), "wire revisits a vertex");
            starts.push(start);
        }
    }
}

#[test]
fn round7_formerly_refused_recipes_match_freecad() {
    let refs = read_json("evidence/round7/fc_ref.json");
    for name in [
        "hole_tangent_two_sides",
        "slot_blind_cross_hole",
        "fuse_T_three_cyl",
    ] {
        let entry = &refs["results"][name];
        let recipe = format!("evidence/round7/recipes/{name}.json");
        check_recipe(name, &recipe, &entry["fc"], 1e-8, 1e-7);
    }
}

#[test]
fn tangent_hex_prism_fuse_matches_freecad() {
    let refs = read_json("evidence/round6/minimal/fc_ref.json");
    let entry = &refs["results"]["hex_tangent_cyl_fuse"];
    check_recipe(
        "hex_tangent_cyl_fuse",
        "evidence/round6/minimal/hex_tangent_cyl_fuse.json",
        &entry["fc"],
        1e-10,
        1e-9,
    );
}

#[test]
fn random_twenty_recipes_match_references() {
    let refs = read_json("evidence/random20/fc_ref.json");
    let analytic = read_json("evidence/random20/analytic_ref.json");
    let results = refs["results"].as_object().unwrap();
    assert_eq!(results.len(), 20);
    for (name, entry) in results {
        let mut reference = entry["fc"].clone();
        if let Some(extra) = analytic["results"].get(name) {
            for key in ["volume", "area", "center", "inertia"] {
                reference[key] = extra[key].clone();
            }
        }
        check_recipe(
            name,
            entry["recipe"].as_str().unwrap(),
            &reference,
            1e-6,
            1e-5,
        );
    }
}
