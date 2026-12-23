//! Windows-specific file and pipe handling:
//!
//! * paths with spaces and non-ASCII names for recipes, rules, lists and
//!   every output file;
//! * paths longer than the old 260-character MAX_PATH limit;
//! * CRLF recipe, rules and list files;
//! * a UTF-8 byte-order mark (BOM) in JSON recipes, rules and lists;
//! * stdout closed early by a reader (`kern ops | head`), which must not panic.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-win-{}", std::process::id()));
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
    serde_json::from_str(lines[0]).unwrap()
}

const BOX: &str =
    r#"{"ops": [{"id": "a", "line": 1, "op": "box", "size": [40, 30, 3]}], "result": "a"}"#;
const RULES: &str = r#"{"rules": [{"type": "valid"}, {"type": "solids", "count": 1}, {"type": "volume", "min": 3599, "max": 3601}]}"#;

#[test]
fn paths_with_spaces_and_unicode_work_for_every_file_kind() {
    let base = temp_dir("space-unicode");
    let dir = base.join("kern part ü 模型");
    std::fs::create_dir_all(&dir).unwrap();
    let recipe = dir.join("my recipe é.json");
    let rules = dir.join("rules ü.json");
    let step = dir.join("output part.step");
    let stl = dir.join("output mesh.stl");
    let package = dir.join("output mesh 模型.3mf");
    let list = dir.join("recipes list 列表.txt");
    std::fs::write(&recipe, BOX).unwrap();
    std::fs::write(&rules, RULES).unwrap();
    std::fs::write(&list, "my recipe é.json\n").unwrap();

    let recipe_s = recipe.to_str().unwrap();
    let measured = kern(&["measure".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(measured.status.code(), Some(0), "{measured:?}");
    let reply = sole_json(&measured);
    assert_eq!(reply["ok"], true);
    assert!((reply["volume"].as_f64().unwrap() - 3600.0).abs() < 1e-9);

    let checked = kern(&[
        "check".as_ref(),
        recipe.as_os_str(),
        "--rules".as_ref(),
        rules.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(
        checked.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&checked.stdout)
    );
    assert_eq!(sole_json(&checked)["ok"], true);

    let validated = kern(&["validate".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(validated.status.code(), Some(0));
    assert_eq!(sole_json(&validated)["ok"], true);

    let built = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "-o".as_ref(),
        step.as_os_str(),
        "--stl".as_ref(),
        stl.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(
        built.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&built.stdout)
    );
    let reply = sole_json(&built);
    assert_eq!(reply["step"]["path"], step.to_str().unwrap());
    assert_eq!(reply["stl"]["path"], stl.to_str().unwrap());
    assert!(
        std::fs::read_to_string(&step)
            .unwrap()
            .starts_with("ISO-10303-21;")
    );
    assert!(
        std::fs::read_to_string(&stl)
            .unwrap()
            .starts_with("solid kern\n")
    );

    let meshed = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        package.as_os_str(),
        "--format=3mf".as_ref(),
        "--json".as_ref(),
    ]);
    assert_eq!(meshed.status.code(), Some(0), "{meshed:?}");
    assert_eq!(sole_json(&meshed)["format"], "3mf");
    assert_eq!(&std::fs::read(&package).unwrap()[..4], b"PK\x03\x04");

    let batched = kern(&[
        "batch".as_ref(),
        "--list".as_ref(),
        list.as_os_str(),
        "--timeout".as_ref(),
        "30".as_ref(),
    ]);
    assert_eq!(batched.status.code(), Some(0), "{batched:?}");
    let lines: Vec<Value> = String::from_utf8(batched.stdout.clone())
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["ok"], true);
    assert_eq!(lines[0]["recipe"], recipe_s);
}

#[test]
fn paths_longer_than_260_characters_work_for_inputs_and_outputs() {
    let mut dir = temp_dir("long-path");
    for index in 0..9 {
        dir.push(format!("segment {index:02} with spaces and letters"));
    }
    // Make sure the test really crosses the legacy Windows MAX_PATH limit.
    assert!(
        dir.as_os_str().len() > 260,
        "test path is only {} chars",
        dir.as_os_str().len()
    );
    std::fs::create_dir_all(&dir).unwrap();
    let recipe = dir.join("long recipe ü.json");
    let step = dir.join("long output.step");
    let stl = dir.join("long output.stl");
    let package = dir.join("long output 模型.3mf");
    let list = dir.join("long list.txt");
    std::fs::write(&recipe, BOX).unwrap();
    std::fs::write(&list, "long recipe ü.json\n").unwrap();

    let measured = kern(&["measure".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(
        measured.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&measured.stdout)
    );
    assert_eq!(sole_json(&measured)["result"], "a");

    let built = kern(&[
        "build".as_ref(),
        recipe.as_os_str(),
        "-o".as_ref(),
        step.as_os_str(),
        "--stl".as_ref(),
        stl.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(
        built.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&built.stdout)
    );
    assert!(step.exists());
    assert!(stl.exists());

    let meshed = kern(&[
        "mesh".as_ref(),
        recipe.as_os_str(),
        "--out".as_ref(),
        package.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(
        meshed.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&meshed.stdout)
    );
    // The .3mf extension alone selects 3MF.
    assert_eq!(sole_json(&meshed)["format"], "3mf");
    assert_eq!(&std::fs::read(&package).unwrap()[..4], b"PK\x03\x04");

    let batched = kern(&["batch".as_ref(), "--list".as_ref(), list.as_os_str()]);
    assert_eq!(
        batched.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&batched.stdout)
    );
    assert_eq!(sole_json(&batched)["result"], "a");

    // The long STEP is readable again by kern.
    let remeasured = kern(&["measure".as_ref(), step.as_os_str(), "--json".as_ref()]);
    assert_eq!(remeasured.status.code(), Some(0), "{remeasured:?}");
    assert_eq!(sole_json(&remeasured)["result"], "step");
}

#[test]
fn crlf_recipe_rules_and_list_files_work() {
    let dir = temp_dir("crlf");
    let recipe = dir.join("crlf recipe.json");
    let rules = dir.join("crlf rules.json");
    let list = dir.join("crlf list.txt");
    let recipe_text = "{\r\n  \"ops\": [\r\n    {\"id\": \"a\", \"line\": 1, \"op\": \"box\", \"size\": [40, 30, 3]}\r\n  ],\r\n  \"result\": \"a\"\r\n}\r\n";
    let rules_text = "{\r\n  \"rules\": [\r\n    {\"type\": \"valid\"},\r\n    {\"type\": \"solids\", \"count\": 1},\r\n    {\"type\": \"volume\", \"min\": 3599, \"max\": 3601}\r\n  ]\r\n}\r\n";
    std::fs::write(&recipe, recipe_text).unwrap();
    std::fs::write(&rules, rules_text).unwrap();
    std::fs::write(&list, "# comment\r\n\r\ncrlf recipe.json\r\n").unwrap();

    let measured = kern(&["measure".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(measured.status.code(), Some(0), "{measured:?}");
    assert!((sole_json(&measured)["volume"].as_f64().unwrap() - 3600.0).abs() < 1e-9);

    let validated = kern(&["validate".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(validated.status.code(), Some(0), "{validated:?}");
    assert_eq!(sole_json(&validated)["ok"], true);

    let checked = kern(&[
        "check".as_ref(),
        recipe.as_os_str(),
        "--rules".as_ref(),
        rules.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(
        checked.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&checked.stdout)
    );
    assert_eq!(sole_json(&checked)["ok"], true);

    let batched = kern(&["batch".as_ref(), "--list".as_ref(), list.as_os_str()]);
    assert_eq!(batched.status.code(), Some(0), "{batched:?}");
    let reply = String::from_utf8(batched.stdout.clone()).unwrap();
    let line: Value = serde_json::from_str(reply.lines().next().unwrap()).unwrap();
    assert_eq!(line["ok"], true);
    assert_eq!(line["recipe"], recipe.to_str().unwrap());
}

#[test]
fn utf8_bom_in_recipes_rules_and_lists_is_accepted() {
    let dir = temp_dir("bom");
    let recipe = dir.join("bom recipe.json");
    let rules = dir.join("bom rules.json");
    let list = dir.join("bom list.txt");
    let with_bom = |text: &str| {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(text.as_bytes());
        bytes
    };
    std::fs::write(&recipe, with_bom(BOX)).unwrap();
    std::fs::write(&rules, with_bom(RULES)).unwrap();
    std::fs::write(&list, with_bom("bom recipe.json\n")).unwrap();

    let measured = kern(&["measure".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(
        measured.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&measured.stdout)
    );
    assert!((sole_json(&measured)["volume"].as_f64().unwrap() - 3600.0).abs() < 1e-9);

    let validated = kern(&["validate".as_ref(), recipe.as_os_str(), "--json".as_ref()]);
    assert_eq!(
        validated.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&validated.stdout)
    );
    assert_eq!(sole_json(&validated)["ok"], true);

    let checked = kern(&[
        "check".as_ref(),
        recipe.as_os_str(),
        "--rules".as_ref(),
        rules.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(
        checked.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&checked.stdout)
    );
    assert_eq!(sole_json(&checked)["ok"], true);

    let batched = kern(&["batch".as_ref(), "--list".as_ref(), list.as_os_str()]);
    assert_eq!(
        batched.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&batched.stdout)
    );
    let line: Value = serde_json::from_slice(
        batched
            .stdout
            .split(|byte| *byte == b'\n')
            .find(|line| !line.is_empty())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(line["ok"], true);
    assert_eq!(line["recipe"], recipe.to_str().unwrap());
}

#[test]
fn a_closed_stdout_pipe_ends_quietly_without_a_panic() {
    let dir = temp_dir("pipe");
    let recipe = dir.join("recipe.json");
    std::fs::write(&recipe, BOX).unwrap();
    let cases: Vec<(Vec<&OsStr>, i32)> = vec![
        (vec![OsStr::new("ops"), OsStr::new("--json")], 0),
        (vec![OsStr::new("ops")], 0),
        (vec![OsStr::new("help")], 0),
        (
            vec![
                OsStr::new("measure"),
                recipe.as_os_str(),
                OsStr::new("--json"),
            ],
            0,
        ),
        (
            vec![OsStr::new("measure"), OsStr::new("no-such-recipe.json")],
            1,
        ),
        (
            vec![OsStr::new("batch"), recipe.as_os_str(), recipe.as_os_str()],
            0,
        ),
    ];
    for (args, expected_exit) in cases {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kern"))
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("kern starts");
        // Close the read end before the child finishes writing.
        drop(child.stdout.take());
        let output = child.wait_with_output().expect("kern finishes");
        let shown: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            output.status.code(),
            Some(expected_exit),
            "closed pipe changed the exit code for {shown:?}: {:?}",
            output
        );
        assert!(
            output.stderr.is_empty(),
            "closed pipe produced stderr for {shown:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    // A reader that takes only the first bytes and closes is also quiet.
    let mut child = Command::new(env!("CARGO_BIN_EXE_kern"))
        .args(["ops", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("kern starts");
    if let Some(mut stdout) = child.stdout.take() {
        use std::io::Read;
        let mut first = [0u8; 64];
        let _ = stdout.read(&mut first);
        drop(stdout);
    }
    let output = child.wait_with_output().expect("kern finishes");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");

    // Sanity: an open pipe still receives the complete JSON line.
    let full = kern_str(&["ops", "--json"]);
    assert_eq!(full.status.code(), Some(0));
    assert!(full.stdout.ends_with(b"\n"));
}
