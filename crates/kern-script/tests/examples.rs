//! The five parts in `examples/` still build and still pass their own rules.
//!
//! Each folder holds a recipe, the rules it is measured against and the STEP
//! file written from the recipe, so this test is the one place that keeps the
//! three together: if a change breaks a part, the failing part is named.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kern_script::{Recipe, measure_result, run_checks};

const PARTS: [&str; 5] = [
    "mounting_plate",
    "l_bracket",
    "nema17_mount",
    "enclosure",
    "pipe_flange",
];

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[test]
fn every_example_builds_and_passes_its_rules() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    for part in PARTS {
        let recipe_path = format!("{root}/{part}/{part}.json");
        let rules_path = format!("{root}/{part}/rules.json");
        let step_path = format!("{root}/{part}/{part}.step");
        let recipe = Recipe::parse(&read(&recipe_path))
            .unwrap_or_else(|error| panic!("{recipe_path}: {}", error.message));
        let report = run_checks(&recipe, &read(&rules_path))
            .unwrap_or_else(|error| panic!("{part} does not build: {}", error.message));
        assert!(report.ok(), "{part} fails its rules:\n{}", report.text());
        let step = read(&step_path);
        assert!(
            step.starts_with("ISO-10303-21") && step.contains("END-ISO-10303-21"),
            "{step_path} is not a STEP file"
        );
    }
}

#[test]
fn v0_1_recipes_match_expected_volumes() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/v0.1");
    let manifest_path = format!("{root}/expected_volumes.json");
    let manifest: serde_json::Value =
        serde_json::from_str(&read(&manifest_path)).expect("expected_volumes.json is JSON");
    assert_eq!(
        manifest["version"].as_str(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    let tolerance = manifest["tolerance_rel"].as_f64().expect("tolerance_rel");
    assert!(
        tolerance > 0.0 && tolerance <= 1e-6,
        "tolerance_rel {tolerance} is too loose for exact volume checks"
    );
    let rows = manifest["recipes"].as_array().expect("recipes is a list");
    assert_eq!(rows.len(), 10, "expected ten v0.1 recipes");

    let mut names = Vec::new();
    for row in rows {
        let name = row["name"].as_str().expect("recipe name");
        let file = row["file"].as_str().expect("recipe file");
        assert_eq!(file, format!("{name}.json"), "file must match name");
        names.push(file.to_string());
        let recipe_path = format!("{root}/{file}");
        let recipe = Recipe::parse(&read(&recipe_path))
            .unwrap_or_else(|error| panic!("{recipe_path}: {}", error.message));
        let measured = measure_result(&recipe)
            .unwrap_or_else(|error| panic!("{name} does not measure: {}", error.message));
        let want_volume = row["volume"].as_f64().expect("volume");
        let want_area = row["area"].as_f64().expect("area");
        let volume_rel = (measured.volume - want_volume).abs() / want_volume;
        let area_rel = (measured.area - want_area).abs() / want_area;
        assert!(
            volume_rel <= tolerance,
            "{name}: volume {} vs expected {want_volume} (rel {volume_rel:e})",
            measured.volume
        );
        assert!(
            area_rel <= tolerance,
            "{name}: area {} vs expected {want_area} (rel {area_rel:e})",
            measured.area
        );
    }

    names.sort();
    let mut on_disk: Vec<String> = std::fs::read_dir(root)
        .expect("examples/v0.1")
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            (name.ends_with(".json") && name != "expected_volumes.json").then_some(name)
        })
        .collect();
    on_disk.sort();
    assert_eq!(
        on_disk, names,
        "every recipe in examples/v0.1 must be listed in expected_volumes.json once"
    );
}

#[test]
fn every_dogfooded_part_builds_and_passes_its_rules() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/parts");
    let mut parts: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            entry.file_type().unwrap().is_dir().then(|| {
                entry
                    .file_name()
                    .into_string()
                    .unwrap_or_else(|name| panic!("{name:?} is not a part name"))
            })
        })
        .collect();
    parts.sort();
    assert!(parts.len() >= 15, "found only {} parts", parts.len());
    for part in parts {
        let recipe_path = format!("{root}/{part}/{part}.json");
        let rules_path = format!("{root}/{part}/rules.json");
        let recipe = Recipe::parse(&read(&recipe_path))
            .unwrap_or_else(|error| panic!("{recipe_path}: {}", error.message));
        let report = run_checks(&recipe, &read(&rules_path))
            .unwrap_or_else(|error| panic!("{part} does not build: {}", error.message));
        assert!(report.ok(), "{part} fails its rules:\n{}", report.text());
        assert!(
            std::path::Path::new(&format!("{root}/{part}/{part}.png")).is_file(),
            "{part} has no render"
        );
    }
}
