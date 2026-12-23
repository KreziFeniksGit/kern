//! Small CLI papercut fixes: `mesh` picks 3MF from a `.3mf` output path and
//! refuses a `.step` output path; `build` and `run` refuse output extensions
//! that belong to another command instead of writing the wrong format.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-papercuts-{}", std::process::id()));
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

fn sole_json(output: &Output) -> Value {
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 1, "expected one JSON line, got: {stdout:?}");
    serde_json::from_str(lines[0]).unwrap()
}

const BOX: &str =
    r#"{"ops": [{"id": "a", "line": 1, "op": "box", "size": [40, 30, 3]}], "result": "a"}"#;

#[test]
fn mesh_uses_3mf_when_the_output_ends_in_3mf_unless_format_says_otherwise() {
    let dir = temp_dir("mesh-auto");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    for name in ["part.3mf", "PART.3MF"] {
        let out = dir.join(name);
        let output = kern(&[
            "mesh".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
            "--json".as_ref(),
        ]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let reply = sole_json(&output);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["format"], "3mf", "{name}");
        assert_eq!(&std::fs::read(&out).unwrap()[..4], b"PK\x03\x04", "{name}");
    }

    // Without --json the extension alone still chooses 3MF.
    let out = dir.join("quiet.3mf");
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(&std::fs::read(&out).unwrap()[..4], b"PK\x03\x04");

    // Explicit --format still wins.
    let explicit = dir.join("explicit.3mf");
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        explicit.as_os_str(),
        "--format".as_ref(),
        "stl".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(sole_json(&output)["format"], "stl");
    assert!(
        std::fs::read_to_string(&explicit)
            .unwrap()
            .starts_with("solid kern\n")
    );

    // A plain .stl path is still ASCII STL.
    let stl = dir.join("plain.stl");
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        stl.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(sole_json(&output)["format"], "stl");
    assert!(
        std::fs::read_to_string(&stl)
            .unwrap()
            .starts_with("solid kern\n")
    );
}

#[test]
fn mesh_refuses_a_step_output_path_and_points_to_build() {
    let dir = temp_dir("mesh-step");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    for name in ["part.step", "part.STP"] {
        let out = dir.join(name);
        let output = kern(&[
            "mesh".as_ref(),
            recipe.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
            "--json".as_ref(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let reply = sole_json(&output);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["code"], "BAD_INPUT");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("kern build"), "{message}");
        assert!(message.contains("STL"), "{message}");
        assert!(!out.exists(), "{name} must not be written");
    }
}

#[test]
fn build_refuses_a_3mf_step_output_or_stl_in_a_step_path() {
    let dir = temp_dir("build-mismatch");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    for name in ["part.3mf", "part.3MF"] {
        let out = dir.join(name);
        let output = kern(&[
            "build".as_ref(),
            recipe.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let reply = sole_json(&output);
        assert_eq!(reply["error"]["code"], "BAD_INPUT");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("kern mesh"), "{message}");
        assert!(message.contains("3MF"), "{message}");
        assert!(!out.exists(), "{name} must not be written");
    }

    for name in ["part.step", "part.STP"] {
        let out = dir.join(name);
        let output = kern(&[
            "build".as_ref(),
            recipe.as_os_str(),
            "--stl".as_ref(),
            out.as_os_str(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let reply = sole_json(&output);
        assert_eq!(reply["error"]["code"], "BAD_INPUT");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("-o"), "{message}");
        assert!(message.contains("STL"), "{message}");
        assert!(!out.exists(), "{name} must not be written");
    }

    for name in ["part.3mf", "part.3MF"] {
        let out = dir.join(name);
        let output = kern(&[
            "build".as_ref(),
            recipe.as_os_str(),
            "--stl".as_ref(),
            out.as_os_str(),
        ]);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let reply = sole_json(&output);
        assert_eq!(reply["error"]["code"], "BAD_INPUT");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("kern mesh"), "{message}");
        assert!(message.contains("3MF"), "{message}");
        assert!(!message.contains(".."), "{message}");
        assert!(!out.exists(), "{name} must not be written");
    }
}

#[test]
fn run_refuses_a_3mf_output_and_points_to_mesh() {
    let dir = temp_dir("run-3mf");
    let recipe = dir.join("recipe.json");
    let out = dir.join("part.3mf");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&[
        "run".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let reply = sole_json(&output);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("kern mesh"), "{message}");
    assert!(message.contains("3MF"), "{message}");
    assert!(
        !message.contains(".. usage:"),
        "no doubled period: {message}"
    );
    assert!(
        message.contains(". usage:"),
        "one period before usage: {message}"
    );
    assert!(!out.exists());
}
