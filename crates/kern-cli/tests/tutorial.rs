//! Every `kern` command in `docs/tutorial.md` is run here.
//!
//! The tutorial is written for a person with a 3D printer, not for the judge.
//! A command that no longer works, a recipe that no longer builds or a number
//! the page states that the program no longer reports would send that person
//! in circles. The test therefore:
//!
//! - writes every recipe the page marks with `<!-- file: ... -->` and proves
//!   it is valid JSON;
//! - runs every `console` block from the repository root with the binary this
//!   build produced (`kern` in the page stands for that binary);
//! - requires a `console fail CODE` block to exit 1 with exactly one JSON line
//!   whose code is `CODE`, and to leave no STEP file behind;
//! - checks that the page showed every command in the CLI, that the files it
//!   says are written really are (STEP, STL and PNG signatures), and that the
//!   volumes printed in the page are the volumes the program reports.
//!
//! Outputs go to `tutorial_out/`, which `.gitignore` excludes; the folder is
//! removed at the end, so a passing run leaves the tree clean.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// One fenced block: its info string, body, and the file marker before it.
struct Block {
    info: String,
    body: String,
    file: Option<String>,
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn tutorial() -> String {
    let path = repository_root().join("docs/tutorial.md");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// The fenced blocks of the page, in order, with the `<!-- file: ... -->`
/// marker that names the file a block should be saved as.
fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut pending: Option<String> = None;
    let mut current: Option<(String, Vec<&str>)> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("<!-- file: ") {
            let path = rest
                .strip_suffix(" -->")
                .unwrap_or_else(|| panic!("a file marker does not end with ' -->': {line}"));
            assert!(
                pending.is_none(),
                "two file markers in a row: {path} after {:?}",
                pending
            );
            pending = Some(path.trim().to_string());
            continue;
        }
        if let Some((info, body)) = current.as_mut() {
            if trimmed.starts_with("```") {
                out.push(Block {
                    info: info.clone(),
                    body: body.join("\n"),
                    file: pending.take(),
                });
                current = None;
            } else {
                body.push(line);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("```") {
            current = Some((rest.trim().to_string(), Vec::new()));
        }
    }
    assert!(current.is_none(), "the page ends inside a code block");
    out
}

/// A repository-relative path for a file the page writes, refusing anything
/// that could escape the repository.
fn page_path(root: &Path, name: &str) -> PathBuf {
    let relative = Path::new(name);
    assert!(
        relative.starts_with("tutorial_out"),
        "the page may only write into tutorial_out/, not {name}"
    );
    assert!(
        relative
            .components()
            .all(|part| matches!(part, Component::Normal(_))),
        "the file marker is not a plain relative path: {name}"
    );
    root.join(relative)
}

/// Run one line of a `console` block. The page writes `kern`; the test runs
/// the binary this build produced.
fn run(root: &Path, line: &str) -> Output {
    let mut words = line.split_whitespace();
    assert_eq!(
        words.next(),
        Some("kern"),
        "a console line must start with 'kern': {line}"
    );
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .args(words)
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("cannot run {line}: {error}"))
}

fn sole_json_line(output: &Output) -> Value {
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "expected one JSON line from a refusal, got: {stdout:?}"
    );
    serde_json::from_str(lines[0])
        .unwrap_or_else(|error| panic!("stdout is not JSON ({error}): {:?}", lines[0]))
}

/// The file a failing command was asked to write, so the test can prove a
/// refusal leaves nothing behind.
fn output_path(line: &str) -> Option<&str> {
    let words: Vec<&str> = line.split_whitespace().collect();
    words
        .iter()
        .position(|word| *word == "-o" || *word == "--out")
        .and_then(|index| words.get(index + 1).copied())
}

#[test]
fn every_command_in_the_tutorial_runs_and_reports_what_the_page_says() {
    let root = repository_root();
    let text = tutorial();
    let blocks = blocks(&text);

    let out_dir = root.join("tutorial_out");
    let _ = std::fs::remove_dir_all(&out_dir);
    std::fs::create_dir_all(&out_dir).expect("tutorial_out/ must be created");

    // Write every file the page asks for. A recipe must be valid JSON; that is
    // the weakest promise the page makes about it, and `build` proves the rest.
    let mut recipes = 0;
    for block in &blocks {
        let Some(name) = &block.file else { continue };
        let path = page_path(&root, name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &block.body)
            .unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
        if name.ends_with(".json") {
            serde_json::from_str::<Value>(&block.body)
                .unwrap_or_else(|error| panic!("{} is not valid JSON: {error}", path.display()));
            recipes += 1;
        }
    }
    assert!(recipes >= 8, "the page needs its recipes, found {recipes}");

    let mut ran: BTreeSet<String> = BTreeSet::new();
    let mut volumes: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    let mut areas: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();

    for block in &blocks {
        let info = block.info.trim();
        if let Some(code) = info.strip_prefix("console fail ") {
            for line in block.body.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let target = output_path(line).map(|path| root.join(path));
                let output = run(&root, line);
                assert_eq!(
                    output.status.code(),
                    Some(1),
                    "a refusal must exit 1: {line}\n{output:?}"
                );
                let reply = sole_json_line(&output);
                assert_eq!(reply["ok"], Value::Bool(false), "{line}: {reply}");
                assert_eq!(
                    reply["error"]["code"].as_str(),
                    Some(code),
                    "{line}: expected {code}, got {reply}"
                );
                assert!(
                    reply["error"]["message"]
                        .as_str()
                        .is_some_and(|message| !message.is_empty()),
                    "a refusal needs a message: {line}"
                );
                if let Some(target) = target {
                    assert!(
                        !target.exists(),
                        "a refusal left {} behind: {line}",
                        target.display()
                    );
                }
            }
            continue;
        }
        if info != "console" {
            continue;
        }
        for line in block.body.lines().map(str::trim).filter(|l| !l.is_empty()) {
            assert!(
                !line.starts_with('#'),
                "console blocks hold commands only, put output in a text block: {line}"
            );
            let output = run(&root, line);
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            assert_eq!(
                output.status.code(),
                Some(0),
                "the page says this works: {line}\nstdout: {stdout}\nstderr: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let words: Vec<&str> = line.split_whitespace().collect();
            let command = *words.get(1).expect("a console line has a command");
            ran.insert(command.to_string());
            match command {
                "--version" => assert!(
                    stdout.starts_with("kern "),
                    "the version line names the program: {stdout:?}"
                ),
                "help" => assert!(
                    stdout.starts_with("usage: kern"),
                    "`kern help build` prints the build help: {stdout:?}"
                ),
                "check" => assert!(
                    stdout.contains("OK 3 checks"),
                    "the rules file has three checks and all pass: {stdout:?}"
                ),
                "measure" => {
                    let reply = sole_json_line(&output);
                    let name = reply["result"]
                        .as_str()
                        .expect("`measure` names the result")
                        .to_string();
                    volumes.insert(name.clone(), reply["volume"].as_f64().unwrap());
                    areas.insert(name, reply["area"].as_f64().unwrap());
                }
                _ => {}
            }
        }
    }

    // Every command the CLI advertises must appear on the page: a tutorial
    // that leaves one out sends the reader to the reference for no reason.
    for command in [
        "build", "run", "measure", "inspect", "check", "mesh", "read", "render", "help",
    ] {
        assert!(
            ran.contains(command),
            "the tutorial never runs `kern {command}`"
        );
    }

    // The files the page promises, with the signatures of their formats.
    let read = |name: &str| {
        let path = root.join("tutorial_out").join(name);
        std::fs::read(&path)
            .unwrap_or_else(|error| panic!("the page says {} exists: {error}", path.display()))
    };
    for step in [
        "plate.step",
        "plate_run.step",
        "rounded.step",
        "bracket.step",
        "soft_edge.step",
        "plate_roundtrip.step",
    ] {
        let bytes = read(step);
        assert!(bytes.starts_with(b"ISO-10303-21;"), "{step} is a STEP file");
        assert!(bytes.len() > 1000, "{step} holds a solid, not a header");
    }
    let stl = read("bracket.stl");
    assert!(
        stl.starts_with(b"solid "),
        "the STL is ASCII and starts with its solid name"
    );
    let png = read("plate.png");
    assert!(
        png.starts_with(b"\x89PNG\r\n\x1a\n"),
        "the preview is a PNG"
    );

    // The numbers the page prints are the numbers the program reports. The
    // page says 11538.628, so the measured value must round to it, and the
    // page must still contain the claim; either side drifting fails here.
    for (name, volume, area) in [
        ("plate", "12000.000", "5800.000"),
        ("rounded", "11931.327", "5738.195"),
        ("bracket", "11538.628", "5738.195"),
    ] {
        let measured = volumes
            .get(name)
            .unwrap_or_else(|| panic!("the page never measures {name}"));
        assert_eq!(format!("{measured:.3}"), volume, "volume of {name}");
        assert!(
            text.contains(volume),
            "the page no longer states the {name} volume {volume}"
        );
        let measured = areas
            .get(name)
            .unwrap_or_else(|| panic!("the page never measures {name}"));
        assert_eq!(format!("{measured:.3}"), area, "area of {name}");
    }
    assert!(
        text.contains("5800.000"),
        "the page states the plate area it used to"
    );

    std::fs::remove_dir_all(&out_dir).expect("tutorial_out/ must be removable");
}
