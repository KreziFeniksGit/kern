//! Build every recipe in `docs/cookbook/` and run its rule file.
//!
//! The cookbook is only useful if every part in it still builds and passes the
//! small rule file shipped beside it. For each of the 42 recipes this test:
//!
//! - builds the recipe to a fresh STEP file and checks the build JSON, the one
//!   solid, the reported STEP size and the file on disk;
//! - runs `kern check` with the matching `.rules.json` and requires exit 0,
//!   `ok: true`, all six checks passed and no failures;
//! - runs `kern measure --json` and requires the measured volume to lie inside
//!   the rule file's volume window;
//! - requires the recipe JSON, the rule file JSON and the exact
//!   `kern measure --json` line to appear in `docs/COOKBOOK.md`, so the page
//!   cannot drift away from the files it documents.
//!
//! Outputs go into a fresh folder under the system temp directory, removed at
//! the end, so a passing run leaves the tree clean.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn output_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-cookbook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temp output folder");
    dir
}

fn build(recipe: &Path, step: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .arg("build")
        .arg(recipe)
        .arg("-o")
        .arg(step)
        .arg("--json")
        .output()
        .expect("the kern binary must start")
}

fn check(recipe: &Path, rules: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .arg("check")
        .arg(recipe)
        .arg("--rules")
        .arg(rules)
        .arg("--json")
        .output()
        .expect("the kern binary must start")
}

fn measure(recipe: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .arg("measure")
        .arg(recipe)
        .arg("--json")
        .output()
        .expect("the kern binary must start")
}

/// The one non-empty JSON line a command prints, both trimmed and parsed.
fn sole_json_line(output: &Output, what: &str) -> (String, Value) {
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let lines: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "{what}: expected one JSON line, got {stdout:?} (stderr {:?})",
        String::from_utf8_lossy(&output.stderr)
    );
    let line = lines[0].to_string();
    let value = serde_json::from_str(&line)
        .unwrap_or_else(|error| panic!("{what}: stdout is not JSON ({error}): {line:?}"));
    (line, value)
}

fn number(value: &Value, what: &str) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("{what} must be a finite number, got {value}"))
}

#[test]
fn every_cookbook_recipe_builds_and_passes_its_rule_file() {
    let root = repository_root();
    let cookbook_dir = root.join("docs/cookbook");
    let page_path = root.join("docs/COOKBOOK.md");
    let page = std::fs::read_to_string(&page_path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", page_path.display()));

    let mut recipes: Vec<PathBuf> = std::fs::read_dir(&cookbook_dir)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", cookbook_dir.display()))
        .map(|entry| entry.expect("a readable cookbook entry").path())
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            name.ends_with(".json") && !name.ends_with(".rules.json")
        })
        .collect();
    recipes.sort();
    assert_eq!(
        recipes.len(),
        42,
        "the cookbook must contain exactly 42 recipes, found {} in {}",
        recipes.len(),
        cookbook_dir.display()
    );

    let out_dir = output_dir();

    for recipe_path in &recipes {
        let name = recipe_path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("a UTF-8 recipe name")
            .to_string();
        let rules_path = cookbook_dir.join(format!("{name}.rules.json"));
        assert!(
            rules_path.is_file(),
            "{name}: missing rule file {}",
            rules_path.display()
        );

        let recipe_text = std::fs::read_to_string(recipe_path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", recipe_path.display()));
        let recipe_json: Value = serde_json::from_str(&recipe_text)
            .unwrap_or_else(|error| panic!("{name}: recipe is not valid JSON: {error}"));
        let expected_result = recipe_json["result"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: recipe has no string 'result'"));

        // 1. Build to a real STEP file.
        let step_path = out_dir.join(format!("{name}.step"));
        let output = build(recipe_path, &step_path);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{name}: build failed\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let (_, built) = sole_json_line(&output, &format!("{name} build"));
        assert_eq!(built["ok"], true, "{name}: build reply {built}");
        assert_eq!(
            built["result"].as_str(),
            Some(expected_result),
            "{name}: build result"
        );
        assert_eq!(built["solids"], 1, "{name}: build must make one solid");
        let step_bytes = built["step"]["bytes"]
            .as_u64()
            .unwrap_or_else(|| panic!("{name}: build reply has no step.bytes: {built}"));
        assert!(step_bytes > 0, "{name}: empty STEP report");
        let on_disk = std::fs::metadata(&step_path)
            .unwrap_or_else(|error| panic!("{name}: no STEP file written: {error}"))
            .len();
        assert_eq!(
            on_disk, step_bytes,
            "{name}: STEP file on disk differs from the reported size"
        );

        // 2. Read and sanity-check the small rule file.
        let rules_text = std::fs::read_to_string(&rules_path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", rules_path.display()));
        let rules_json: Value = serde_json::from_str(&rules_text)
            .unwrap_or_else(|error| panic!("{name}: rules are not valid JSON: {error}"));
        let rules = rules_json["rules"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: rules JSON has no 'rules' list"));
        assert_eq!(rules.len(), 6, "{name}: expected six rules, got {rules:?}");
        let kinds: Vec<&str> = rules
            .iter()
            .map(|rule| rule["type"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(
            kinds,
            ["valid", "solids", "volume", "size", "size", "size"],
            "{name}: unexpected rule kinds"
        );
        assert_eq!(rules[0].get("type"), Some(&Value::from("valid")));
        assert_eq!(rules[1]["count"], 1, "{name}: solids rule must ask for 1");
        let volume_min = number(&rules[2]["min"], &format!("{name} volume min"));
        let volume_max = number(&rules[2]["max"], &format!("{name} volume max"));
        assert!(
            volume_min < volume_max,
            "{name}: volume window {volume_min}..{volume_max}"
        );
        for (rule, axis) in rules[3..].iter().zip(["x", "y", "z"]) {
            assert_eq!(rule["axis"], axis, "{name}: size rule axis");
            let min = number(&rule["min"], &format!("{name} size {axis} min"));
            let max = number(&rule["max"], &format!("{name} size {axis} max"));
            assert!(min < max, "{name}: size {axis} window {min}..{max}");
        }

        // 3. Run the rule file through the real checker.
        let output = check(recipe_path, &rules_path);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{name}: check failed\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let (_, checked) = sole_json_line(&output, &format!("{name} check"));
        assert_eq!(checked["ok"], true, "{name}: check reply {checked}");
        assert_eq!(checked["total"], 6, "{name}: check total");
        assert_eq!(checked["passed"], 6, "{name}: check passed");
        assert_eq!(checked["failed"], 0, "{name}: check failed count");
        assert_eq!(
            checked["failures"].as_array().map(Vec::len),
            Some(0),
            "{name}: check failures"
        );
        let checked_rules = checked["rules"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: check reply has no rules list"));
        assert_eq!(checked_rules.len(), 6, "{name}: check rule results");
        for result in checked_rules {
            assert_eq!(
                result["passed"], true,
                "{name}: rule did not pass: {result}"
            );
        }
        let checked_volume = checked_rules
            .iter()
            .find(|rule| rule["name"] == "volume")
            .map(|rule| number(&rule["measured"], &format!("{name} checked volume")))
            .unwrap_or_else(|| panic!("{name}: no volume entry in check reply"));
        assert!(
            (volume_min..=volume_max).contains(&checked_volume),
            "{name}: checked volume {checked_volume} outside {volume_min}..{volume_max}"
        );

        // 4. Measure independently and compare with the rule window.
        let output = measure(recipe_path);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{name}: measure failed\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let (measure_line, measured) = sole_json_line(&output, &format!("{name} measure"));
        assert_eq!(measured["ok"], true, "{name}: measure reply {measured}");
        let volume = number(&measured["volume"], &format!("{name} measured volume"));
        let area = number(&measured["area"], &format!("{name} measured area"));
        assert!(volume > 0.0, "{name}: measured volume {volume}");
        assert!(area > 0.0, "{name}: measured area {area}");
        assert!(
            (volume - checked_volume).abs() <= 1e-9 * volume.max(1.0),
            "{name}: measure volume {volume} disagrees with check volume {checked_volume}"
        );
        assert!(
            (volume_min..=volume_max).contains(&volume),
            "{name}: measured volume {volume} outside rule window {volume_min}..{volume_max}"
        );

        // 5. The page must carry the exact files and the exact measured line.
        assert!(
            page.contains(recipe_text.trim()),
            "{name}: recipe JSON is not reproduced in {}",
            page_path.display()
        );
        assert!(
            page.contains(rules_text.trim()),
            "{name}: rule file JSON is not reproduced in {}",
            page_path.display()
        );
        assert!(
            page.contains(&measure_line),
            "{name}: exact `kern measure --json` line is not reproduced in {}",
            page_path.display()
        );
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}
