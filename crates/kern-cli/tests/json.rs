//! End-to-end tests of `kern --json`.
//!
//! Every command that writes or reports something has a JSON contract:
//! `--json` prints exactly one JSON object on stdout, with `ok: true` and the
//! facts the command knows, or the usual `ok: false` error line. Exit codes
//! stay 0 for success, 1 for a refused recipe or failed rule, and 2 for
//! command-line misuse.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// A fresh folder under the system temp directory, emptied first.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-json-{}", std::process::id()));
    let dir = dir.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Run the binary with the given arguments.
fn kern(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .args(args)
        .output()
        .expect("the kern binary must start")
}

/// Run the binary with string arguments.
fn kern_str(args: &[&str]) -> Output {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    kern(&args)
}

/// Parse stdout as the one JSON object the contract asks for.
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

/// The number of facets in an ASCII STL.
fn facet_count(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .unwrap()
        .matches("facet normal")
        .count()
}

const BOX: &str =
    r#"{"ops": [{"id": "a", "line": 1, "op": "box", "size": [40, 30, 3]}], "result": "a"}"#;

const BROKEN: &str = r#"{"ops": [
    {"id": "a", "line": 1, "op": "box", "size": [10, 10, 10]},
    {"id": "part", "line": 2, "op": "cut", "base": "a", "tools": ["nope"]}
], "result": "part"}"#;

const PASSING_RULES: &str = r#"{"rules": [
    {"type": "valid"},
    {"type": "solids", "count": 1},
    {"type": "volume", "min": 3500, "max": 3700}
]}"#;

const FAILING_RULES: &str = r#"{"rules": [
    {"type": "volume", "min": 10, "max": 20}
]}"#;

#[test]
fn measure_json_is_one_json_object_with_the_reply_fields() {
    let dir = temp_dir("measure");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    // The flag may come before or after the command and its arguments.
    for args in [
        vec!["--json".as_ref(), "measure".as_ref(), recipe.as_os_str()],
        vec!["measure".as_ref(), recipe.as_os_str(), "--json".as_ref()],
    ] {
        let output = kern(&args);
        assert_eq!(output.status.code(), Some(0), "{:?}", output);
        let reply = sole_json(&output);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["result"], "a");
        assert!((reply["volume"].as_f64().unwrap() - 3600.0).abs() < 1e-9);
        assert!((reply["area"].as_f64().unwrap() - 2820.0).abs() < 1e-9);
        assert_eq!(reply["center"].as_array().unwrap().len(), 3);
        assert_eq!(reply["inertia"].as_array().unwrap().len(), 6);
        assert_eq!(
            reply["bbox"],
            serde_json::json!({
                "min": [0.0, 0.0, 0.0],
                "max": [40.0, 30.0, 3.0],
                "size": [40.0, 30.0, 3.0]
            })
        );
    }
}

#[test]
fn measure_bbox_reports_the_offsets_of_a_placed_shape() {
    let dir = temp_dir("measure-bbox");
    let recipe = dir.join("recipe.json");
    std::fs::write(
        &recipe,
        r#"{"ops": [{"id": "a", "line": 1, "op": "box", "size": [10, 20, 5], "at": [100, -50, 7]}], "result": "a"}"#,
    )
    .unwrap();
    let output = kern(&["measure".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["bbox"]["min"], serde_json::json!([100.0, -50.0, 7.0]));
    assert_eq!(
        reply["bbox"]["max"],
        serde_json::json!([110.0, -30.0, 12.0])
    );
    assert_eq!(reply["bbox"]["size"], serde_json::json!([10.0, 20.0, 5.0]));
}

#[test]
fn inspect_json_lists_names_history_and_bbox() {
    let dir = temp_dir("inspect");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern_str(&["inspect", recipe.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["result"], "a");
    assert_eq!(reply["line"], 1);
    assert_eq!(reply["solids"], 1);

    let faces = reply["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 6);
    assert!(faces.iter().any(|name| name == "a.xmin"), "{faces:?}");
    let edges = reply["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 12);
    let vertices = reply["vertices"].as_array().unwrap();
    assert_eq!(vertices.len(), 8);
    assert_eq!(vertices[0].as_str().unwrap(), "a.vertex");

    let history = reply["history"].as_array().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["op"], "box");
    assert_eq!(history[0]["id"], "a");
    assert_eq!(history[0]["line"], 1);
    assert_eq!(history[0]["new_faces"], 6);

    assert_eq!(reply["bbox"]["min"], serde_json::json!([0.0, 0.0, 0.0]));
    assert_eq!(reply["bbox"]["max"], serde_json::json!([40.0, 30.0, 3.0]));
    assert_eq!(reply["size"], serde_json::json!([40.0, 30.0, 3.0]));
}

#[test]
fn check_json_has_a_generic_rule_list_for_pass_and_fail() {
    let dir = temp_dir("check");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let passing = dir.join("pass.json");
    std::fs::write(&passing, PASSING_RULES).unwrap();
    let output = kern(&[
        "check".as_ref(),
        recipe.as_os_str(),
        "--rules".as_ref(),
        passing.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["passed"], 3);
    assert_eq!(reply["failed"], 0);
    assert_eq!(reply["total"], 3);
    let rules = reply["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 3);
    assert_eq!(rules[0]["name"], "valid");
    assert_eq!(rules[0]["passed"], true);
    assert_eq!(rules[1]["name"], "solids");
    assert_eq!(rules[1]["measured"], 1);
    assert_eq!(rules[1]["limit"]["count"], 1);
    assert_eq!(rules[2]["name"], "volume");
    assert_eq!(rules[2]["passed"], true);
    assert!((rules[2]["measured"].as_f64().unwrap() - 3600.0).abs() < 1e-9);
    assert_eq!(rules[2]["limit"]["min"], 3500.0);
    assert_eq!(rules[2]["limit"]["max"], 3700.0);
    for rule in rules {
        for key in ["name", "passed", "measured", "limit"] {
            assert!(rule.get(key).is_some(), "rule misses {key}: {rule}");
        }
    }

    let failing = dir.join("fail.json");
    std::fs::write(&failing, FAILING_RULES).unwrap();
    let output = kern(&[
        "check".as_ref(),
        recipe.as_os_str(),
        "--rules".as_ref(),
        failing.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["passed"], 0);
    assert_eq!(reply["failed"], 1);
    assert_eq!(reply["total"], 1);
    let rules = reply["rules"].as_array().unwrap();
    assert_eq!(rules[0]["name"], "volume");
    assert_eq!(rules[0]["passed"], false);
    assert!((rules[0]["measured"].as_f64().unwrap() - 3600.0).abs() < 1e-9);
    assert_eq!(rules[0]["limit"]["min"], 10.0);
    assert_eq!(rules[0]["limit"]["max"], 20.0);
    assert_eq!(reply["failures"].as_array().unwrap().len(), 1);
    assert!(reply["failures"][0].as_str().unwrap().contains("volume"));
}

#[test]
fn run_json_reports_the_step_path_size_and_face_count() {
    let dir = temp_dir("run");
    let recipe = dir.join("recipe.json");
    let step = dir.join("out.step");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&[
        "run".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        step.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["result"], "a");
    assert_eq!(reply["format"], "step");
    assert_eq!(reply["path"], step.to_str().unwrap());
    assert_eq!(
        reply["bytes"].as_u64().unwrap(),
        std::fs::metadata(&step).unwrap().len()
    );
    assert_eq!(reply["faces"], 6);
    assert_eq!(reply["edges"], 12);
    assert_eq!(reply["vertices"], 8);
    assert_eq!(reply["solids"], 1);
    assert!(
        std::fs::read_to_string(&step)
            .unwrap()
            .starts_with("ISO-10303-21;")
    );
}

#[test]
fn build_json_reports_both_outputs_with_sizes_and_triangles() {
    let dir = temp_dir("build");
    let recipe = dir.join("recipe.json");
    let step = dir.join("part.step");
    let stl = dir.join("part.stl");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "-o".as_ref(),
        step.as_os_str(),
        "--stl".as_ref(),
        stl.as_os_str(),
        "--deflection".as_ref(),
        "0.01".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["result"], "a");
    assert_eq!(reply["faces"], 6);
    assert_eq!(reply["edges"], 12);
    assert_eq!(reply["vertices"], 8);
    assert_eq!(reply["solids"], 1);
    assert_eq!(reply["step"]["path"], step.to_str().unwrap());
    assert_eq!(
        reply["step"]["bytes"].as_u64().unwrap(),
        std::fs::metadata(&step).unwrap().len()
    );
    assert_eq!(reply["stl"]["path"], stl.to_str().unwrap());
    assert_eq!(
        reply["stl"]["bytes"].as_u64().unwrap(),
        std::fs::metadata(&stl).unwrap().len()
    );
    assert_eq!(reply["stl"]["triangles"], facet_count(&stl) as u64);
    assert_eq!(reply["stl"]["deflection"], 0.01);
}

#[test]
fn mesh_json_reports_path_size_faces_triangles_and_deflection() {
    let dir = temp_dir("mesh");
    let recipe = dir.join("recipe.json");
    let stl = dir.join("out.stl");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        stl.as_os_str(),
        "--deflection".as_ref(),
        "0.02".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["result"], "a");
    assert_eq!(reply["format"], "stl");
    assert_eq!(reply["path"], stl.to_str().unwrap());
    assert_eq!(
        reply["bytes"].as_u64().unwrap(),
        std::fs::metadata(&stl).unwrap().len()
    );
    assert_eq!(reply["faces"], 6);
    assert_eq!(reply["triangles"], 12);
    assert_eq!(reply["triangles"], facet_count(&stl) as u64);
    assert_eq!(reply["deflection"], 0.02);
}

#[test]
fn mesh_json_reports_angle_and_max_edge_options() {
    let dir = temp_dir("mesh-options");
    let recipe = dir.join("recipe.json");
    let plain = dir.join("plain.stl");
    let fine = dir.join("fine.stl");
    let sphere =
        r#"{"ops": [{"id": "s", "line": 1, "op": "sphere", "radius": 10}], "result": "s"}"#;
    std::fs::write(&recipe, sphere).unwrap();
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        plain.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let plain_reply = sole_json(&output);
    assert_eq!(plain_reply["angle_deg"], serde_json::Value::Null);
    assert_eq!(plain_reply["max_edge"], serde_json::Value::Null);
    assert_eq!(plain_reply["volume_tolerance"], 0.001);
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        fine.as_os_str(),
        "--angle".as_ref(),
        "3".as_ref(),
        "--max-edge".as_ref(),
        "0.5".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert!((reply["angle_deg"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    assert_eq!(reply["max_edge"], 0.5);
    assert!(
        reply["triangles"].as_u64().unwrap() > plain_reply["triangles"].as_u64().unwrap(),
        "{reply:?} against {plain_reply:?}"
    );
    let text = std::fs::read_to_string(&fine).unwrap();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if words.next() == Some("vertex") {
            let x: f64 = words.next().unwrap().parse().unwrap();
            let y: f64 = words.next().unwrap().parse().unwrap();
            let z: f64 = words.next().unwrap().parse().unwrap();
            assert!(x.is_finite() && y.is_finite() && z.is_finite());
        }
    }
}

#[test]
fn read_json_reports_the_output_path_size_and_face_count() {
    let dir = temp_dir("read");
    let recipe = dir.join("recipe.json");
    let first = dir.join("first.step");
    let second = dir.join("second.step");
    std::fs::write(&recipe, BOX).unwrap();
    assert_eq!(
        kern(&[
            "run".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            first.as_os_str(),
        ])
        .status
        .code(),
        Some(0)
    );
    let output = kern(&[
        "read".as_ref(),
        first.as_os_str(),
        "--out".as_ref(),
        second.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["format"], "step");
    assert_eq!(reply["input"], first.to_str().unwrap());
    assert_eq!(reply["path"], second.to_str().unwrap());
    assert_eq!(
        reply["bytes"].as_u64().unwrap(),
        std::fs::metadata(&second).unwrap().len()
    );
    assert_eq!(reply["faces"], 6);
    assert_eq!(reply["solids"], 1);
    assert!(
        std::fs::read_to_string(&second)
            .unwrap()
            .contains("MANIFOLD_SOLID_BREP")
    );
}

#[test]
fn render_json_reports_png_path_size_bbox_and_views() {
    let dir = temp_dir("render");
    let recipe = dir.join("recipe.json");
    let png = dir.join("out.png");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&[
        "render".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        png.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["result"], "a");
    assert_eq!(reply["format"], "png");
    assert_eq!(reply["path"], png.to_str().unwrap());
    assert_eq!(
        reply["bytes"].as_u64().unwrap(),
        std::fs::metadata(&png).unwrap().len()
    );
    assert!(reply["width"].as_u64().unwrap() > 0);
    assert!(reply["height"].as_u64().unwrap() > 0);
    assert_eq!(reply["bbox"]["min"], serde_json::json!([0.0, 0.0, 0.0]));
    assert_eq!(reply["bbox"]["max"], serde_json::json!([40.0, 30.0, 3.0]));
    let views = reply["views"].as_array().unwrap();
    assert_eq!(views.len(), 4);
    for name in ["top", "front", "right", "isometric"] {
        assert!(views.iter().any(|view| view == name), "{views:?}");
    }
    let bytes = std::fs::read(&png).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn a_refused_recipe_is_ok_false_and_exits_one_with_json() {
    let dir = temp_dir("refused");
    let recipe = dir.join("recipe.json");
    let rules = dir.join("rules.json");
    std::fs::write(&recipe, BROKEN).unwrap();
    std::fs::write(&rules, PASSING_RULES).unwrap();
    let out_step = dir.join("out.step");
    let out_stl = dir.join("out.stl");
    let out_png = dir.join("out.png");
    let out_read = dir.join("out2.step");

    let cases: Vec<Vec<&OsStr>> = vec![
        vec![
            "run".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            out_step.as_os_str(),
            "--json".as_ref(),
        ],
        vec!["measure".as_ref(), recipe.as_os_str(), "--json".as_ref()],
        vec!["inspect".as_ref(), recipe.as_os_str(), "--json".as_ref()],
        vec![
            "check".as_ref(),
            recipe.as_os_str(),
            "--rules".as_ref(),
            rules.as_os_str(),
            "--json".as_ref(),
        ],
        vec![
            "mesh".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            out_stl.as_os_str(),
            "--json".as_ref(),
        ],
        vec![
            "render".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            out_png.as_os_str(),
            "--json".as_ref(),
        ],
        vec![
            "build".as_ref(),
            recipe.as_os_str(),
            "-o".as_ref(),
            out_step.as_os_str(),
            "--json".as_ref(),
        ],
    ];
    for args in cases {
        let output = kern(&args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {:?}", output);
        let reply = sole_json(&output);
        assert_eq!(reply["ok"], false, "{reply}");
        assert_eq!(reply["error"]["code"], "UNKNOWN_REFERENCE", "{reply}");
        assert_eq!(reply["error"]["op"], "part", "{reply}");
        assert_eq!(reply["error"]["line"], 2, "{reply}");
        assert!(
            reply["error"]["message"].as_str().unwrap().contains("nope"),
            "{reply}"
        );
    }
    assert!(!out_step.exists());
    assert!(!out_stl.exists());
    assert!(!out_png.exists());

    // `read` refuses a file that is not STEP the same way.
    let bad_step = dir.join("bad.step");
    std::fs::write(&bad_step, "not a step file").unwrap();
    let output = kern(&[
        "read".as_ref(),
        bad_step.as_os_str(),
        "--out".as_ref(),
        out_read.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    assert!(!out_read.exists());
}

#[test]
fn command_line_misuse_exits_two_and_still_prints_json_error() {
    let dir = temp_dir("misuse");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    let no_command = kern_str(&["--json"]);
    assert_eq!(no_command.status.code(), Some(2));
    let reply = sole_json(&no_command);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("usage")
    );

    let bad_flag = kern(&[
        "run".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        dir.join("out.step").as_os_str(),
        "--wat".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(bad_flag.status.code(), Some(2));
    assert_eq!(sole_json(&bad_flag)["error"]["code"], "BAD_INPUT");

    let missing_out = kern(&["--json".as_ref(), "run".as_ref(), recipe.as_os_str()]);
    assert_eq!(missing_out.status.code(), Some(2));
    let reply = sole_json(&missing_out);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");

    let unknown = kern_str(&["--json", "bulid"]);
    assert_eq!(unknown.status.code(), Some(2));
    let reply = sole_json(&unknown);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("did you mean 'build'")
    );
}

#[test]
fn run_refuses_an_stl_output_path_in_text_and_json() {
    let dir = temp_dir("run-stl");
    let recipe = dir.join("recipe.json");
    let stl = dir.join("out.stl");
    std::fs::write(&recipe, BOX).unwrap();
    for with_json in [false, true] {
        let mut args: Vec<&OsStr> = vec![
            "run".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            stl.as_os_str(),
        ];
        if with_json {
            args.push("--json".as_ref());
        }
        let output = kern(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {:?}", output);
        let reply = sole_json(&output);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["code"], "BAD_INPUT");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("kern mesh"), "{message}");
        assert!(message.contains("STL"), "{message}");
        assert!(!stl.exists(), "run must not write STEP into an .stl path");
    }
    // Help for run also names the command that writes STL.
    let help = kern_str(&["run", "--help"]);
    assert_eq!(help.status.code(), Some(0));
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("kern mesh"), "{text}");
    assert!(text.contains("--json"), "{text}");
}

/// The error texts send a caller to `inspect` for a selector point, so the
/// command line has to give one: copy it, and the fillet builds.
#[test]
fn inspect_json_gives_near_points_that_work_as_selectors() {
    let dir = temp_dir("inspect-near");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let reply = sole_json(&kern_str(&["inspect", recipe.to_str().unwrap(), "--json"]));
    assert_eq!(reply["face_list"].as_array().unwrap().len(), 6);
    let edges = reply["edge_list"].as_array().unwrap();
    assert_eq!(edges.len(), 12);
    let mut part: serde_json::Value = serde_json::from_str(BOX).unwrap();
    let base = part["ops"][0]["id"].clone();
    part["ops"].as_array_mut().unwrap().push(serde_json::json!({
        "id": "f", "op": "fillet", "base": base, "radius": 1,
        "edges": [{"near": edges[0]["near"]}]
    }));
    part.as_object_mut().unwrap().remove("result");
    std::fs::write(&recipe, part.to_string()).unwrap();
    let output = kern_str(&["measure", recipe.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn a_wrong_option_or_file_type_names_the_right_one() {
    let dir = temp_dir("wrong-option");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let recipe = recipe.to_str().unwrap();
    let out = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let obj = out("x.obj");
    let jpg = out("x.jpg");
    let png = out("x.png");
    for (args, code, text) in [
        (
            vec!["run", recipe, "--output", &png],
            2,
            "did you mean '--out'?",
        ),
        (vec!["mesh", recipe, "-o", &obj], 2, "did you mean '--out'?"),
        (
            vec!["mesh", recipe, "--tolerance", "1"],
            2,
            "did you mean '--deflection'?",
        ),
        (vec!["mesh", recipe, "--deflection", "0.1mm"], 2, "'0.1mm'"),
        (vec!["mesh", recipe, "--asci"], 2, "did you mean '--ascii'?"),
        (
            vec!["build", recipe, "--binry"],
            2,
            "did you mean '--binary'?",
        ),
        (vec!["export", recipe], 2, "use 'run' to write STEP"),
        (vec!["mesh", recipe, "--out", &obj], 1, ".stl or .3mf"),
        (vec!["render", recipe, "--out", &jpg], 1, ".png"),
        (vec!["run", recipe, "--out", &png], 1, ".step or .stp"),
        // The recipe itself must never be overwritten by the model.
        (vec!["run", recipe, "--out", recipe], 1, ".step or .stp"),
    ] {
        let output = kern_str(&args);
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
        let reply = sole_json(&output);
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains(text), "{args:?}: {message}");
    }
    assert_eq!(std::fs::read_to_string(recipe).unwrap(), BOX);
    for name in ["x.obj", "x.jpg", "x.png"] {
        assert!(!dir.join(name).exists(), "{name} was written");
    }
}

/// `validate` had its own list of what an operation reads, without `draft`.
#[test]
fn validate_checks_the_base_of_a_draft() {
    let dir = temp_dir("validate-draft");
    let recipe = dir.join("recipe.json");
    std::fs::write(
        &recipe,
        r#"{"ops": [{"id": "plate", "op": "box", "size": [9, 9, 9]},
            {"id": "d", "op": "draft", "base": "plat", "angle_deg": 5,
             "faces": [{"near": [0, 4, 4]}], "neutral_at": [0, 0, 0], "neutral_normal": [0, 0, 1]}]}"#,
    )
    .unwrap();
    let output = kern_str(&["validate", recipe.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let problem = &sole_json(&output)["problems"][0];
    assert_eq!(problem["code"], "UNKNOWN_REFERENCE");
    assert!(
        problem["message"]
            .as_str()
            .unwrap()
            .contains("Did you mean 'plate'?")
    );
}
