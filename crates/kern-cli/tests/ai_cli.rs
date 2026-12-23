//! End-to-end tests of the three AI-learning CLI commands: `kern ops`,
//! `kern validate` and `kern batch`.
//!
//! `ops` must stay in step with the recipe parser in `kern-script` and every
//! example it prints must validate (and build when the op is one this build
//! makes). `validate` must report every problem in one pass with a hint and
//! exit 0/1 like the other commands. `batch` must print one JSON line per
//! recipe in order and keep going after a failure.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use kern_script::{OPERATIONS, Recipe, measure_result};
use serde_json::{Value, json};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-ai-{}", std::process::id()));
    let dir = dir.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn kern(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .args(args)
        .output()
        .expect("the kern binary must start")
}

fn kern_str(args: &[&str]) -> Output {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    kern(&args)
}

fn sole_json(output: &Output) -> Value {
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 1, "expected one JSON line, got: {stdout:?}");
    serde_json::from_str(lines[0])
        .unwrap_or_else(|error| panic!("stdout is not JSON ({error}): {:?}", lines[0]))
}

fn json_lines(output: &Output) -> Vec<Value> {
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("line is not JSON ({error}): {line:?}"))
        })
        .collect()
}

const BOX: &str =
    r#"{"ops": [{"id": "a", "line": 1, "op": "box", "size": [40, 30, 3]}], "result": "a"}"#;
const SPHERE: &str =
    r#"{"ops": [{"id": "b", "line": 1, "op": "sphere", "radius": 2}], "result": "b"}"#;
const BROKEN: &str = r#"{"ops": [
    {"id": "a", "line": 1, "op": "box", "size": [10, 10, 10]},
    {"id": "part", "line": 2, "op": "cut", "base": "a", "tools": ["nope"]}
], "result": "part"}"#;

#[test]
fn ops_lists_every_parser_operation_with_parameters_and_valid_examples() {
    let output = kern_str(&["ops", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    let ops = reply["ops"].as_array().unwrap();

    // The parser's table is the source of truth: every operation it has is
    // described once, in the same order, with exactly its fields, and nothing
    // else is claimed to be an operation. A new parser op or field without a
    // description fails here.
    let names: Vec<&str> = ops
        .iter()
        .map(|entry| entry["op"].as_str().unwrap())
        .collect();
    let parser_names: Vec<&str> = OPERATIONS.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names, parser_names,
        "kern ops must match the parser's op table"
    );
    assert_eq!(reply["total"].as_u64().unwrap() as usize, OPERATIONS.len());
    assert_eq!(reply["refused"], 1);
    assert_eq!(reply["build"], OPERATIONS.len() as u64 - 1);

    let common = reply["common_parameters"].as_array().unwrap();
    let common_names: Vec<&str> = common
        .iter()
        .map(|param| param["name"].as_str().unwrap())
        .collect();
    assert_eq!(common_names, ["id", "line"]);
    assert_eq!(common[0]["required"], true);
    assert_eq!(common[1]["required"], false);
    let selectors = reply["selector_fields"].as_array().unwrap();
    let selector_names: Vec<&str> = selectors
        .iter()
        .map(|param| param["name"].as_str().unwrap())
        .collect();
    assert_eq!(selector_names, ["near", "face", "all_edges", "reference"]);

    for ((parser_name, parser_fields), entry) in OPERATIONS.iter().zip(ops) {
        assert_eq!(entry["op"], *parser_name);
        let summary = entry["summary"].as_str().unwrap();
        assert!(!summary.trim().is_empty(), "{parser_name} has no summary");
        let status = entry["status"].as_str().unwrap();
        assert!(
            status == "build" || status == "refusal",
            "{parser_name}: bad status {status}"
        );
        if matches!(*parser_name, "knurl") {
            assert_eq!(status, "refusal", "{parser_name}");
        } else {
            assert_eq!(status, "build", "{parser_name}");
        }

        let parameters = entry["parameters"].as_array().unwrap();
        let field_names: Vec<&str> = parameters
            .iter()
            .map(|param| param["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            field_names, *parser_fields,
            "{parser_name}: parameters must match the parser's field list"
        );
        for param in parameters {
            let name = param["name"].as_str().unwrap();
            for key in ["type", "units", "meaning"] {
                let text = param[key].as_str().unwrap_or_else(|| {
                    panic!("{parser_name}.{name} has no {key}: {param}");
                });
                assert!(
                    !text.trim().is_empty(),
                    "{parser_name}.{name} has an empty {key}"
                );
            }
            let required = param["required"].as_bool().unwrap_or_else(|| {
                panic!("{parser_name}.{name} has no boolean required flag: {param}");
            });
            if required {
                assert!(
                    param.get("default").is_none(),
                    "{parser_name}.{name} is required but has a default"
                );
            }
        }

        let example = &entry["example"];
        assert!(
            example.is_object(),
            "{parser_name}: example is not a recipe object"
        );
        let examples = entry["examples"].as_array().unwrap_or_else(|| {
            panic!("{parser_name}: examples is not a list");
        });
        assert!(!examples.is_empty(), "{parser_name}: no examples");
        assert_eq!(
            &examples[0], example,
            "{parser_name}: examples[0] != example"
        );
        for example in examples {
            assert!(
                example.is_object(),
                "{parser_name}: example is not a recipe object"
            );
            let example_text = example.to_string();
            let recipe = Recipe::parse(&example_text)
                .unwrap_or_else(|error| panic!("{parser_name} example does not parse: {error}"));
            recipe
                .validate()
                .unwrap_or_else(|error| panic!("{parser_name} example does not validate: {error}"));
            match (status, *parser_name) {
                ("build", "import") => {
                    // No STEP file is shipped for the generic examples; parsing and
                    // validation are what a recipe fragment can prove on its own.
                }
                ("build", _) => {
                    let measured = measure_result(&recipe).unwrap_or_else(|error| {
                        panic!("{parser_name} example does not build: {error}")
                    });
                    assert!(!measured.id.is_empty());
                    assert!(measured.volume > 0.0, "{parser_name}: empty volume");
                }
                ("refusal", _) => {
                    let error = measure_result(&recipe)
                        .err()
                        .unwrap_or_else(|| panic!("{parser_name} must be refused by name"));
                    assert_eq!(error.code.as_str(), "NOT_IMPLEMENTED");
                }
                _ => panic!("{parser_name}: unexpected status {status}"),
            }
        }
    }

    // The text form names every operation and shows its example.
    let text = kern_str(&["ops"]);
    assert_eq!(text.status.code(), Some(0));
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("28 total (27 build, 1 named refusals)"),
        "{text}"
    );
    for (name, _) in OPERATIONS {
        assert!(
            text.contains(&format!("{name} — ")),
            "{name} missing from text ops"
        );
    }
    assert!(
        text.contains("example: {\"ops\":[{\"id\":\"block\""),
        "{text}"
    );
}

#[test]
fn validate_reports_every_problem_at_once_in_json_and_text() {
    let dir = temp_dir("validate-multi");
    let recipe = dir.join("bad.json");
    let bad = r#"{
      "ops": [
        {"id": "a", "line": 2, "op": "box", "size": [10, 10, 10], "radus": 2},
        {"id": "a", "line": 3, "op": "sphere", "radius": "nope"},
        {"id": "b", "line": 4, "op": "cut", "base": "a", "tools": ["zz"]},
        {"id": "c", "line": 5, "op": "prism", "vector": [0, 0, 1],
         "polygon": [[0, 0, 0], [1, 0, 0]]},
        {"id": "d", "line": 6, "op": "cylindr", "radius": 1, "height": 1},
        {"id": "e", "line": 7, "op": "loft", "sections": []},
        {"id": "f", "line": 8, "op": "hole", "base": "a", "diameter": -1}
      ],
      "result": "missing"
    }"#;
    std::fs::write(&recipe, bad).unwrap();

    let output = kern(&["validate".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(1), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], false);
    let problems = reply["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 9, "{problems:#?}");
    for problem in problems {
        for key in ["op", "code", "message", "hint"] {
            assert!(
                problem.get(key).is_some(),
                "problem misses {key}: {problem}"
            );
        }
        assert!(problem["op"].is_string());
        // Problems on a recipe line carry that line; document-level problems
        // (such as a missing result) omit the key instead of reporting 0.
        if let Some(line) = problem.get("line") {
            assert!(line.is_u64(), "{problem}");
        }
        assert!(!problem["code"].as_str().unwrap().is_empty());
        assert!(!problem["message"].as_str().unwrap().is_empty());
        assert!(!problem["hint"].as_str().unwrap().is_empty());
    }

    let find = |op: &str, code: &str, needle: &str| {
        problems.iter().find(|problem| {
            problem["op"] == op
                && problem["code"] == code
                && problem["message"].as_str().unwrap().contains(needle)
        })
    };
    // One problem per kind, from different operations, all in one pass.
    assert!(find("a", "BAD_INPUT", "radus").is_some());
    assert!(find("a", "BAD_INPUT", "used twice").is_some());
    assert!(find("a", "BAD_INPUT", "nope").is_some());
    assert!(find("b", "UNKNOWN_REFERENCE", "zz").is_some());
    assert!(find("c", "BAD_INPUT", "polygon").is_some());
    assert!(find("d", "BAD_INPUT", "did you mean 'cylinder'").is_some());
    assert!(find("e", "BAD_INPUT", "loft").is_some());
    assert!(find("f", "BAD_INPUT", "diameter").is_some());
    let missing = find("missing", "UNKNOWN_REFERENCE", "result").unwrap();
    assert!(missing.get("line").is_none(), "{missing}");

    // The line of each operation is carried on its problems.
    let radus = find("a", "BAD_INPUT", "radus").unwrap();
    assert_eq!(radus["line"], 2);
    let polygon = find("c", "BAD_INPUT", "polygon").unwrap();
    assert_eq!(polygon["line"], 5);
    let hint = radus["hint"].as_str().unwrap();
    assert!(hint.contains("radus"), "{hint}");
    assert!(hint.contains("kern ops"), "{hint}");

    let text = kern(&["validate".as_ref(), recipe.as_os_str()]);
    assert_eq!(text.status.code(), Some(1));
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.starts_with("9 problems:"), "{text}");
    for needle in [
        "line 2, op 'a', BAD_INPUT",
        "line 4, op 'b', UNKNOWN_REFERENCE",
        "line 6, op 'd', BAD_INPUT",
        "line 7, op 'e', BAD_INPUT",
        "- op 'missing', UNKNOWN_REFERENCE",
        "hint: Remove 'radus'",
        "hint: Set \"result\"",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
    }
}

#[test]
fn validate_reports_missing_and_wrong_typed_fields_and_nested_keys_together() {
    let dir = temp_dir("validate-types");
    let recipe = dir.join("types.json");
    let text = r#"{"ops": [
      {"id": "box", "line": 1, "op": "box", "radus": 1},
      {"id": "vec", "line": 2, "op": "box", "size": [10, 10]},
      {"id": "mode", "line": 3, "op": "linear", "base": "box", "tool": "box",
       "count": 2, "step": [1, 0, 0], "mode": "xor"},
      {"id": "nest", "line": 4, "op": "hole", "base": "box", "diameter": 2,
       "at": [5, 5, 10], "counterbore": {"diameter": 3, "dep": 1}},
      {"id": "sel", "line": 5, "op": "fillet", "base": "box", "radius": 1,
       "edges": [{"near": [20, 20, 5], "wat": 1}]}
    ]}"#;
    std::fs::write(&recipe, text).unwrap();
    let output = kern(&["validate".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], false);
    let problems = reply["problems"].as_array().unwrap();
    let has = |op: &str, needle: &str| {
        problems.iter().any(|problem| {
            problem["op"] == op && problem["message"].as_str().unwrap().contains(needle)
        })
    };
    // Same op reports its unknown field and its missing required field at once.
    assert!(has("box", "radus"), "{problems:#?}");
    assert!(has("box", "missing field `size`"), "{problems:#?}");
    assert!(has("vec", "invalid length 2"), "{problems:#?}");
    assert!(has("mode", "unknown variant `xor`"), "{problems:#?}");
    assert!(has("nest", "'dep'"), "{problems:#?}");
    assert!(has("nest", "missing field `depth`"), "{problems:#?}");
    assert!(has("sel", "'wat'"), "{problems:#?}");
    for problem in problems {
        assert!(!problem["hint"].as_str().unwrap().is_empty(), "{problem}");
    }
}

#[test]
fn validate_accepts_valid_recipes_expressions_and_reports_problems_with_exit_codes() {
    let dir = temp_dir("validate-ok");
    let good = dir.join("good.json");
    std::fs::write(
        &good,
        r#"{"params": {"w": 20, "half": "w / 2"},
            "ops": [{"id": "a", "line": 1, "op": "box", "size": ["w", "half", 3]}],
            "result": "a"}"#,
    )
    .unwrap();
    let output = kern(&["validate".as_ref(), good.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply, json!({"ok": true, "problems": []}));
    let text = kern(&["validate".as_ref(), good.as_os_str()]);
    assert_eq!(text.status.code(), Some(0));
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("OK: recipe is valid")
    );

    // Validation checks the recipe, not geometry: a selector point that selects
    // no edge is reported by measure, not by validate.
    let geometry = dir.join("geometry.json");
    std::fs::write(
        &geometry,
        r#"{"ops": [
          {"id": "block", "op": "box", "size": [20, 20, 10]},
          {"id": "bad", "op": "fillet", "base": "block", "radius": 1,
           "edges": [{"near": [100, 100, 100]}]}
        ], "result": "bad"}"#,
    )
    .unwrap();
    let validated = kern(&["validate".as_ref(), geometry.as_os_str(), "--json".as_ref()]);
    assert_eq!(validated.status.code(), Some(0), "{:?}", validated);
    assert_eq!(sole_json(&validated)["ok"], true);
    let measured = kern(&["measure".as_ref(), geometry.as_os_str()]);
    assert_eq!(measured.status.code(), Some(1));
    assert_eq!(sole_json(&measured)["error"]["code"], "SELECTOR_NO_MATCH");

    // JSON syntax and params problems become problems with a line and a hint.
    let syntax = dir.join("syntax.json");
    std::fs::write(&syntax, "{\"ops\": [}").unwrap();
    let output = kern(&["validate".as_ref(), syntax.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], false);
    let problem = &reply["problems"][0];
    assert_eq!(problem["code"], "BAD_INPUT");
    assert!(problem["line"].as_u64().unwrap() >= 1);
    assert!(problem["hint"].as_str().unwrap().contains("JSON"));

    let params = dir.join("params.json");
    std::fs::write(
        &params,
        r#"{"params": {"w": "missing + 1"},
            "ops": [{"id": "a", "op": "box", "size": ["w", 1, 1]}]}"#,
    )
    .unwrap();
    let output = kern(&["validate".as_ref(), params.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json(&output);
    let problems = reply["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap()
            .contains("parameter 'w'")
    );
    assert!(!problems[0]["hint"].as_str().unwrap().is_empty());

    // A missing recipe file is a recipe problem (exit 1, one problem).
    let missing = dir.join("nope.json");
    let output = kern(&["validate".as_ref(), missing.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["problems"][0]["code"], "BAD_INPUT");
    assert!(!reply["problems"][0]["hint"].as_str().unwrap().is_empty());

    // Command-line misuse is exit 2 with the usual error line.
    let no_file = kern_str(&["validate", "--json"]);
    assert_eq!(no_file.status.code(), Some(2));
    assert_eq!(sole_json(&no_file)["error"]["code"], "BAD_INPUT");
    let two_files = kern(&[
        "validate".as_ref(),
        good.as_os_str(),
        good.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(two_files.status.code(), Some(2));
    let bad_flag = kern(&[
        "validate".as_ref(),
        good.as_os_str(),
        "--wat".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(bad_flag.status.code(), Some(2));
}

#[test]
fn validate_warns_about_multiple_solids_without_failing() {
    let dir = temp_dir("validate-solids");
    let cases = [
        (
            "separate",
            r#"{"ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10]},
                {"id": "b", "op": "box", "size": [10, 10, 10], "at": [50, 0, 0]},
                {"id": "f", "op": "fuse", "base": "a", "tools": ["b"]}
            ], "result": "f"}"#,
        ),
        (
            "edge_touching",
            r#"{"ops": [
                {"id": "a", "op": "box", "size": [10, 10, 10]},
                {"id": "b", "op": "box", "size": [10, 10, 10], "at": [10, 10, 0]},
                {"id": "f", "op": "fuse", "base": "a", "tools": ["b"]}
            ], "result": "f"}"#,
        ),
        (
            "split_cut",
            r#"{"ops": [
                {"id": "a", "op": "box", "size": [40, 10, 10]},
                {"id": "c", "op": "box", "size": [2, 12, 12], "at": [19, -1, -1]},
                {"id": "s", "op": "cut", "base": "a", "tools": ["c"]}
            ], "result": "s"}"#,
        ),
    ];
    for (name, recipe) in cases {
        let path = dir.join(format!("{name}.json"));
        std::fs::write(&path, recipe).unwrap();
        let json_output = kern(&["validate".as_ref(), path.as_os_str(), "--json".as_ref()]);
        assert_eq!(
            json_output.status.code(),
            Some(0),
            "{name}: {json_output:?}"
        );
        let reply = sole_json(&json_output);
        assert_eq!(reply["ok"], true, "{name}: {reply}");
        assert_eq!(reply["problems"], json!([]), "{name}: {reply}");
        let warnings = reply["warnings"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: no warnings in {reply}"));
        assert_eq!(warnings.len(), 1, "{name}: {reply}");
        let warning = warnings[0].as_str().unwrap();
        assert!(
            warning.contains("2 separate solids"),
            "{name}: warning should name the count: {warning}"
        );

        let text = kern(&["validate".as_ref(), path.as_os_str()]);
        assert_eq!(text.status.code(), Some(0), "{name}: {text:?}");
        let text = String::from_utf8(text.stdout).unwrap();
        assert!(
            text.contains("OK: recipe is valid (no problems)"),
            "{name}: {text}"
        );
        assert!(
            text.contains("warning: the result has 2 separate solids"),
            "{name}: {text}"
        );

        // The same warnings reach the other validation-style replies: check,
        // inspect and run, so an MCP caller sees them too.
        let rules = dir.join("rules.json");
        std::fs::write(&rules, r#"{"rules": [{"type": "valid"}]}"#).unwrap();
        let checked = kern(&[
            "check".as_ref(),
            path.as_os_str(),
            "--rules".as_ref(),
            rules.as_os_str(),
            "--json".as_ref(),
        ]);
        assert_eq!(checked.status.code(), Some(0), "{name}: {checked:?}");
        let checked = sole_json(&checked);
        assert_eq!(checked["ok"], true, "{name}: {checked}");
        assert!(
            checked["warnings"][0]
                .as_str()
                .unwrap()
                .contains("2 separate solids"),
            "{name}: {checked}"
        );
        let inspected = kern(&["inspect".as_ref(), path.as_os_str(), "--json".as_ref()]);
        assert_eq!(inspected.status.code(), Some(0), "{name}: {inspected:?}");
        let inspected = sole_json(&inspected);
        assert_eq!(inspected["solids"], 2, "{name}: {inspected}");
        assert!(
            inspected["warnings"][0]
                .as_str()
                .unwrap()
                .contains("2 separate solids"),
            "{name}: {inspected}"
        );
        let step = dir.join(format!("{name}.step"));
        let ran = kern(&[
            "run".as_ref(),
            path.as_os_str(),
            "--out".as_ref(),
            step.as_os_str(),
            "--json".as_ref(),
        ]);
        assert_eq!(ran.status.code(), Some(0), "{name}: {ran:?}");
        let ran = sole_json(&ran);
        assert_eq!(ran["solids"], 2, "{name}: {ran}");
        assert!(
            ran["warnings"][0]
                .as_str()
                .unwrap()
                .contains("2 separate solids"),
            "{name}: {ran}"
        );
    }

    // One connected solid keeps the old reply shape with no warning key.
    let one = dir.join("one.json");
    std::fs::write(
        &one,
        r#"{"ops": [{"id": "a", "op": "box", "size": [10, 10, 10]}], "result": "a"}"#,
    )
    .unwrap();
    let output = kern(&["validate".as_ref(), one.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(sole_json(&output), json!({"ok": true, "problems": []}));
}

#[test]
fn batch_measures_in_order_and_continues_after_a_failure() {
    let dir = temp_dir("batch");
    let first = dir.join("first.json");
    let broken = dir.join("broken.json");
    let second = dir.join("second.json");
    std::fs::write(&first, BOX).unwrap();
    std::fs::write(&broken, BROKEN).unwrap();
    std::fs::write(&second, SPHERE).unwrap();

    let output = kern(&[
        "batch".as_ref(),
        first.as_os_str(),
        broken.as_os_str(),
        second.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{:?}", output);
    assert!(output.stderr.is_empty());
    let lines = json_lines(&output);
    assert_eq!(lines.len(), 3);

    assert_eq!(lines[0]["ok"], true);
    assert_eq!(lines[0]["recipe"], first.to_str().unwrap());
    assert_eq!(lines[0]["result"], "a");
    assert!((lines[0]["volume"].as_f64().unwrap() - 3600.0).abs() < 1e-9);
    assert!((lines[0]["area"].as_f64().unwrap() - 2820.0).abs() < 1e-9);
    assert_eq!(lines[0]["center"].as_array().unwrap().len(), 3);
    assert_eq!(lines[0]["inertia"].as_array().unwrap().len(), 6);
    assert_eq!(
        lines[0]["bbox"],
        json!({"min": [0.0, 0.0, 0.0], "max": [40.0, 30.0, 3.0], "size": [40.0, 30.0, 3.0]})
    );

    assert_eq!(lines[1]["ok"], false);
    assert_eq!(lines[1]["recipe"], broken.to_str().unwrap());
    assert_eq!(lines[1]["error"]["code"], "UNKNOWN_REFERENCE");
    assert_eq!(lines[1]["error"]["op"], "part");
    assert_eq!(lines[1]["error"]["line"], 2);
    assert!(
        lines[1]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("nope")
    );

    assert_eq!(lines[2]["ok"], true);
    assert_eq!(lines[2]["recipe"], second.to_str().unwrap());
    assert_eq!(lines[2]["result"], "b");
    let sphere_volume = 4.0 / 3.0 * std::f64::consts::PI * 8.0;
    assert!((lines[2]["volume"].as_f64().unwrap() - sphere_volume).abs() < 1e-9);

    // --json gives the same lines (already JSON); success exits 0, and each
    // success line carries the same fields as `kern measure`.
    let passed = kern(&[
        "batch".as_ref(),
        "--json".as_ref(),
        first.as_os_str(),
        second.as_os_str(),
    ]);
    assert_eq!(passed.status.code(), Some(0), "{:?}", passed);
    let lines = json_lines(&passed);
    assert_eq!(lines.len(), 2);
    let measured = kern(&["measure".as_ref(), first.as_os_str()]);
    let mut line = lines[0].clone();
    line.as_object_mut().unwrap().remove("recipe");
    assert_eq!(line, sole_json(&measured));
    assert_eq!(lines[0]["recipe"], first.to_str().unwrap());
    assert_eq!(lines[1]["recipe"], second.to_str().unwrap());
}

#[test]
fn batch_reads_a_file_list_and_reports_unreadable_recipes_per_line() {
    let dir = temp_dir("batch-list");
    let first = dir.join("first.json");
    let broken = dir.join("broken.json");
    let missing = dir.join("missing.json");
    let list = dir.join("recipes.txt");
    std::fs::write(&first, BOX).unwrap();
    std::fs::write(&broken, BROKEN).unwrap();
    std::fs::write(
        &list,
        format!(
            "# recipes to measure\n\nfirst.json\nbroken.json\n{}\n",
            missing.display()
        ),
    )
    .unwrap();
    // A missing path is one failing recipe line, not a command-line error.
    let output = kern(&["batch".as_ref(), "--list".as_ref(), list.as_os_str()]);
    assert_eq!(output.status.code(), Some(1), "{:?}", output);
    let lines = json_lines(&output);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["ok"], true);
    assert_eq!(lines[0]["result"], "a");
    assert_eq!(lines[0]["recipe"], first.to_str().unwrap());
    assert_eq!(lines[1]["ok"], false);
    assert_eq!(lines[1]["error"]["code"], "UNKNOWN_REFERENCE");
    assert_eq!(lines[2]["ok"], false);
    assert_eq!(lines[2]["recipe"], missing.to_str().unwrap());
    assert_eq!(lines[2]["error"]["code"], "BAD_INPUT");
    assert!(
        lines[2]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("cannot read")
    );

    // --list=FILE and a direct path together keep args first, then list order.
    let good_list = dir.join("good.txt");
    std::fs::write(&good_list, "first.json\n").unwrap();
    let equal_form = format!("--list={}", good_list.display());
    let second = dir.join("second.json");
    std::fs::write(&second, SPHERE).unwrap();
    let output = kern(&["batch".as_ref(), equal_form.as_ref(), second.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let lines = json_lines(&output);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["recipe"], second.to_str().unwrap());
    assert_eq!(lines[1]["recipe"], first.to_str().unwrap());

    // Misuse exits 2 with the usual JSON error line.
    for args in [
        vec!["batch", "--json"],
        vec!["batch", "--wat", "--json"],
        vec!["batch", "--list", "--json"],
    ] {
        let output = kern_str(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {:?}", output);
        assert_eq!(sole_json(&output)["ok"], false);
        assert_eq!(sole_json(&output)["error"]["code"], "BAD_INPUT");
    }
    let empty_list = dir.join("empty.txt");
    std::fs::write(&empty_list, "# nothing here\n\n").unwrap();
    let output = kern(&[
        "batch".as_ref(),
        "--list".as_ref(),
        empty_list.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(2), "{:?}", output);
    assert_eq!(sole_json(&output)["error"]["code"], "BAD_INPUT");
}

#[test]
fn new_commands_have_help_and_general_usage() {
    let general = kern_str(&["--help"]);
    assert_eq!(general.status.code(), Some(0));
    let general = String::from_utf8(general.stdout).unwrap();
    for command in ["ops", "validate", "batch"] {
        assert!(
            general.contains(command),
            "{command} missing from general help"
        );
        let help = kern_str(&["help", command]);
        assert_eq!(help.status.code(), Some(0), "{command}");
        let help = String::from_utf8(help.stdout).unwrap();
        assert!(help.contains(&format!("usage: kern {command}")), "{help}");
        assert!(help.contains("--json"), "{help}");
        let direct = kern_str(&[command, "--help"]);
        assert_eq!(direct.status.code(), Some(0), "{command}");
        assert_eq!(String::from_utf8(direct.stdout).unwrap(), help);
    }
    let ops_bad = kern_str(&["ops", "extra"]);
    assert_eq!(ops_bad.status.code(), Some(2));
    assert_eq!(sole_json(&ops_bad)["error"]["code"], "BAD_INPUT");
    let missing_file = kern(&[
        "validate".as_ref(),
        Path::new("no-such-recipe.json").as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(missing_file.status.code(), Some(1));
}
