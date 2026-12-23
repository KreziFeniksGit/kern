//! STL encoding on the command line: small meshes stay ASCII, `--binary`
//! and `--ascii` force an encoding, and the flags are refused where they do
//! not apply.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-mesh-encoding-{}", std::process::id()));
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
fn mesh_defaults_to_ascii_and_binary_or_ascii_can_be_forced() {
    let dir = temp_dir("flags");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    let auto = dir.join("auto.stl");
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        auto.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let reply = sole_json(&output);
    assert_eq!(reply["format"], "stl");
    assert_eq!(reply["encoding"], "ascii");
    let auto_bytes = std::fs::read(&auto).unwrap();
    assert!(auto_bytes.starts_with(b"solid kern\n"));

    let forced_ascii = dir.join("ascii.stl");
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        forced_ascii.as_os_str(),
        "--ascii".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(sole_json(&output)["encoding"], "ascii");
    assert_eq!(std::fs::read(&forced_ascii).unwrap(), auto_bytes);

    let binary = dir.join("binary.stl");
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        binary.as_os_str(),
        "--binary".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let reply = sole_json(&output);
    assert_eq!(reply["encoding"], "binary");
    assert_eq!(reply["triangles"], 12);
    let bytes = std::fs::read(&binary).unwrap();
    assert_eq!(bytes.len() as u64, reply["bytes"].as_u64().unwrap());
    assert_eq!(bytes.len(), 84 + 50 * 12);
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    assert_eq!(count, 12);
    // The first facet stores finite float32 coordinates inside the box.
    let first: Vec<f32> = (0..12)
        .map(|k| {
            let at = 84 + 4 * k;
            f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
        })
        .collect();
    assert!(first.iter().all(|value| value.is_finite()), "{first:?}");
    assert!(
        first[3..].iter().any(|&v| (v - 40.0).abs() < 1e-6),
        "{first:?}"
    );
}

#[test]
fn build_stl_honours_binary_and_reports_the_encoding() {
    let dir = temp_dir("build");
    let recipe = dir.join("recipe.json");
    let stl = dir.join("part.stl");
    std::fs::write(&recipe, BOX).unwrap();
    let output = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "--stl".as_ref(),
        stl.as_os_str(),
        "--binary".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let reply = sole_json(&output);
    assert_eq!(reply["encoding"], "binary");
    assert_eq!(reply["format"], "stl");
    assert_eq!(reply["stl"]["encoding"], "binary");
    assert_eq!(reply["triangles"], 12);
    let bytes = std::fs::read(&stl).unwrap();
    assert_eq!(bytes.len(), 84 + 50 * 12);
}

#[test]
fn encoding_flags_are_refused_where_they_do_not_apply() {
    let dir = temp_dir("refusals");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();

    for args in [vec!["--ascii", "--binary"], vec!["--binary", "--binary"]] {
        let out = dir.join("clash.stl");
        let mut all: Vec<&OsStr> = vec!["mesh".as_ref(), recipe.as_os_str(), "--out".as_ref()];
        all.push(out.as_os_str());
        all.extend(args.iter().map(OsStr::new));
        let output = kern(&all);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(!out.exists(), "{args:?} must not write a file");
    }

    let pkg = dir.join("part.3mf");
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        pkg.as_os_str(),
        "--binary".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!pkg.exists());
    let output = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        pkg.as_os_str(),
        "--format".as_ref(),
        "3mf".as_ref(),
        "--ascii".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!pkg.exists());

    let step = dir.join("part.step");
    let output = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "-o".as_ref(),
        step.as_os_str(),
        "--binary".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!step.exists());
}

#[test]
fn help_documents_encoding_flags_and_the_auto_threshold() {
    let output = kern(&["help".as_ref(), "mesh".as_ref()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("--ascii"), "{text}");
    assert!(text.contains("--binary"), "{text}");
    assert!(text.contains("50,000"), "{text}");
    assert!(text.contains("--format stl|3mf"), "{text}");

    let output = kern(&["help".as_ref(), "build".as_ref()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("--ascii"), "{text}");
    assert!(text.contains("--binary"), "{text}");
    assert!(text.contains("50,000"), "{text}");
    assert!(text.contains("3MF"), "{text}");
}
