//! `kern batch` robustness: 500 recipes with 10% bad recipes, a per-recipe
//! timeout that kills a slow worker, and a recipe that crashes its worker.
//! In every case one bad recipe produces its own JSON failure line, the rest
//! are still measured in order, and the exit code is 1.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use serde_json::Value;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-batch-{}", std::process::id()));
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

fn json_lines(output: &Output) -> Vec<Value> {
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    assert!(
        stdout.is_empty() || stdout.ends_with('\n'),
        "every JSON line must end with a newline"
    );
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("line is not JSON ({error}): {line:?}"))
        })
        .collect()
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

fn box_recipe(width: u32, height: u32, depth: u32) -> String {
    format!(
        r#"{{"ops":[{{"id":"a","line":1,"op":"box","size":[{width},{height},{depth}]}}],"result":"a"}}"#
    )
}

fn write_recipe(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn batch_of_500_with_ten_percent_bad_reports_every_recipe_in_order() {
    let dir = temp_dir("500");
    let mut list_text = String::new();
    let mut expected: Vec<(PathBuf, Result<f64, &'static str>)> = Vec::new();
    let mut bad_count = 0;
    for index in 0..500u32 {
        let name = format!("recipe_{index:03}.json");
        let path = dir.join(&name);
        list_text.push_str(&name);
        list_text.push('\n');
        if index % 10 == 9 {
            bad_count += 1;
            let kind = bad_count % 4;
            let code = match kind {
                0 => {
                    // Malformed JSON.
                    write_recipe(&dir, &name, r#"{"ops": [{"id": "a", "op": "box""#);
                    "BAD_INPUT"
                }
                1 => {
                    // Unknown reference.
                    write_recipe(
                        &dir,
                        &name,
                        r#"{"ops":[{"id":"a","op":"box","size":[2,2,2]},{"id":"b","op":"fuse","base":"a","tools":["ghost"]}],"result":"b"}"#,
                    );
                    "UNKNOWN_REFERENCE"
                }
                2 => {
                    // Listed but not created: unreadable path.
                    "BAD_INPUT"
                }
                _ => {
                    // Unknown field: parser refusal with line number.
                    write_recipe(
                        &dir,
                        &name,
                        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[2,2,2],"radus":3}],"result":"a"}"#,
                    );
                    "BAD_INPUT"
                }
            };
            expected.push((path, Err(code)));
        } else {
            let width = index % 7 + 2;
            let depth = index % 5 + 3;
            let text = box_recipe(width, 4, depth);
            write_recipe(&dir, &name, &text);
            expected.push((path, Ok(f64::from(width * 4 * depth))));
        }
    }
    assert_eq!(bad_count, 50);
    let list = dir.join("recipes list.txt");
    std::fs::write(&list, list_text).unwrap();

    let started = Instant::now();
    let output = kern(&[
        "batch".as_ref(),
        "--list".as_ref(),
        list.as_os_str(),
        "--timeout".as_ref(),
        "30".as_ref(),
    ]);
    let elapsed = started.elapsed();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        output.stderr.is_empty(),
        "batch stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines = json_lines(&output);
    assert_eq!(lines.len(), 500, "one line per recipe");
    for (index, ((path, want), line)) in expected.iter().zip(&lines).enumerate() {
        let shown = path.to_str().unwrap();
        assert_eq!(line["recipe"], shown, "order at line {index}");
        match want {
            Ok(volume) => {
                assert_eq!(line["ok"], true, "line {index}: {line}");
                let got = line["volume"].as_f64().unwrap();
                assert!(
                    (got - volume).abs() < 1e-9,
                    "line {index}: volume {got} != {volume}"
                );
                assert!(line.get("timed_out").is_none(), "line {index}");
                assert!(line.get("crashed").is_none(), "line {index}");
                assert!(line["error"].is_null(), "line {index}");
            }
            Err(code) => {
                assert_eq!(line["ok"], false, "line {index}: {line}");
                assert_eq!(line["error"]["code"], *code, "line {index}: {line}");
                let message = line["error"]["message"].as_str().unwrap();
                assert!(!message.trim().is_empty(), "line {index}");
                assert!(line.get("timed_out").is_none(), "line {index}");
                assert!(line.get("crashed").is_none(), "line {index}");
            }
        }
    }
    assert_eq!(lines.iter().filter(|line| line["ok"] == false).count(), 50);
    // The whole 500-recipe batch should finish in well under the 30 s
    // per-recipe limit even if the machine is busy.
    assert!(
        elapsed < Duration::from_secs(120),
        "500-recipe batch took {elapsed:?}"
    );
}

#[test]
fn batch_timeout_kills_a_slow_recipe_and_keeps_measuring() {
    let dir = temp_dir("timeout");
    let first = write_recipe(&dir, "first.json", &box_recipe(10, 2, 3));
    // A 120-tooth gear with a hub, bore, keyway and set-screw hole is
    // intentionally slow (several seconds even in a release build), so a
    // 1 s limit reliably kills this worker.
    let slow = write_recipe(
        &dir,
        "slow.json",
        r#"{"ops":[{"id":"gear","op":"gear","module":2,"teeth":120,"thickness":16,"pressure_angle_deg":20,"at":[0,0,0]},{"id":"hub","op":"cylinder","radius":12,"height":24,"at":[0,0,-4]},{"id":"blank","op":"fuse","base":"gear","tools":["hub"]},{"id":"bore","op":"cylinder","radius":4,"height":28,"at":[0,0,-5]},{"id":"keyway","op":"box","size":[4,3,28],"at":[3,-1.5,-5]},{"id":"cut_bore","op":"cut","base":"blank","tools":["bore","keyway"]},{"id":"set","op":"cylinder","radius":1.5,"height":14,"at":[0,0,20],"dir":[0,1,0]},{"id":"part","op":"cut","base":"cut_bore","tools":["set"]}],"result":"part"}"#,
    );
    let last = write_recipe(&dir, "last.json", &box_recipe(5, 2, 2));

    let started = Instant::now();
    let output = kern(&[
        "batch".as_ref(),
        first.as_os_str(),
        slow.as_os_str(),
        last.as_os_str(),
        "--timeout".as_ref(),
        "1".as_ref(),
    ]);
    let elapsed = started.elapsed();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let lines = json_lines(&output);
    assert_eq!(lines.len(), 3, "{lines:?}");

    assert_eq!(lines[0]["ok"], true, "first recipe");
    assert_eq!(lines[0]["recipe"], first.to_str().unwrap());
    assert!((lines[0]["volume"].as_f64().unwrap() - 60.0).abs() < 1e-9);

    assert_eq!(lines[1]["ok"], false, "slow recipe");
    assert_eq!(lines[1]["recipe"], slow.to_str().unwrap());
    assert_eq!(lines[1]["timed_out"], true, "{lines:?}");
    assert!(lines[1].get("crashed").is_none());
    assert_eq!(lines[1]["error"]["code"], "BAD_INPUT");
    let message = lines[1]["error"]["message"].as_str().unwrap();
    assert!(message.contains("timed out"), "{message}");
    assert!(message.contains("--timeout"), "{message}");

    assert_eq!(lines[2]["ok"], true, "last recipe");
    assert_eq!(lines[2]["recipe"], last.to_str().unwrap());
    assert!((lines[2]["volume"].as_f64().unwrap() - 20.0).abs() < 1e-9);
    assert!(
        elapsed < Duration::from_secs(20),
        "timeout should kill the slow worker, took {elapsed:?}"
    );

    // A generous limit and the --timeout=SECONDS form keep the normal path.
    let list = dir.join("good.txt");
    std::fs::write(&list, "first.json\nlast.json\n").unwrap();
    let timeout_arg = "--timeout=60";
    let output = kern(&[
        "batch".as_ref(),
        timeout_arg.as_ref(),
        "--list".as_ref(),
        list.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(json_lines(&output).len(), 2);

    // Bad timeout values are command-line misuse: exit 2, one error line.
    for extra in [
        vec!["--timeout"],
        vec!["--timeout", "0"],
        vec!["--timeout=0"],
        vec!["--timeout", "-1"],
        vec!["--timeout", "nan"],
        vec!["--timeout", "inf"],
        vec!["--timeout", "abc"],
        vec!["--timeout="],
        vec!["--timeout", "1", "--timeout", "2"],
    ] {
        let mut args: Vec<&OsStr> = vec!["batch".as_ref(), first.as_os_str()];
        args.extend(extra.iter().map(OsStr::new));
        args.push("--json".as_ref());
        let output = kern(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{extra:?}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        let reply = sole_json(&output);
        assert_eq!(reply["ok"], false, "{extra:?}");
        assert_eq!(reply["error"]["code"], "BAD_INPUT", "{extra:?}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("timeout"),
            "{extra:?}: message should name --timeout: {message}"
        );
    }
}

#[test]
fn batch_survives_a_worker_that_crashes() {
    let dir = temp_dir("crash");
    let first = write_recipe(&dir, "first.json", &box_recipe(10, 2, 3));
    // Valid recipe; the KERN_TEST_CRASH_RECIPE fault-injection hook makes the
    // worker measuring this path call abort().
    let crash = write_recipe(&dir, "crashme.json", &box_recipe(7, 2, 2));
    let last = write_recipe(&dir, "last.json", &box_recipe(5, 2, 2));

    let output = Command::new(env!("CARGO_BIN_EXE_kern"))
        .args([
            "batch".as_ref(),
            first.as_os_str(),
            crash.as_os_str(),
            last.as_os_str(),
            "--timeout".as_ref(),
            "30".as_ref(),
        ])
        .env("KERN_TEST_CRASH_RECIPE", "crashme")
        .output()
        .expect("the kern binary must start");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        output.stderr.is_empty(),
        "batch stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines = json_lines(&output);
    assert_eq!(lines.len(), 3, "{lines:?}");

    assert_eq!(lines[0]["ok"], true, "first recipe");
    assert_eq!(lines[0]["recipe"], first.to_str().unwrap());
    assert!((lines[0]["volume"].as_f64().unwrap() - 60.0).abs() < 1e-9);

    assert_eq!(lines[1]["ok"], false, "crashing recipe");
    assert_eq!(lines[1]["recipe"], crash.to_str().unwrap());
    assert_eq!(lines[1]["crashed"], true, "{lines:?}");
    assert!(lines[1].get("timed_out").is_none());
    assert_eq!(lines[1]["error"]["code"], "BAD_INPUT");
    let message = lines[1]["error"]["message"].as_str().unwrap();
    assert!(message.contains("crash"), "{message}");
    assert!(message.contains("worker"), "{message}");

    assert_eq!(lines[2]["ok"], true, "last recipe");
    assert_eq!(lines[2]["recipe"], last.to_str().unwrap());
    assert!((lines[2]["volume"].as_f64().unwrap() - 20.0).abs() < 1e-9);
}

#[test]
fn batch_without_json_flag_still_prints_json_lines_and_reports_exit_codes() {
    // Exit 0 when every recipe measured; one JSON line per recipe; no stderr.
    let dir = temp_dir("exit-codes");
    let one = write_recipe(&dir, "one.json", &box_recipe(3, 3, 3));
    let two = write_recipe(&dir, "two.json", &box_recipe(2, 2, 2));
    let ok = kern(&["batch".as_ref(), one.as_os_str(), two.as_os_str()]);
    assert_eq!(ok.status.code(), Some(0), "{ok:?}");
    assert!(ok.stderr.is_empty());
    let lines = json_lines(&ok);
    assert_eq!(lines.len(), 2);
    assert!((lines[0]["volume"].as_f64().unwrap() - 27.0).abs() < 1e-9);
    assert!((lines[1]["volume"].as_f64().unwrap() - 8.0).abs() < 1e-9);
    assert!(lines[0].get("timed_out").is_none());
    assert!(lines[0].get("crashed").is_none());
    assert!(lines[0].get("error").is_none());

    // Exit 1 when any recipe failed, even with --json anywhere.
    let bad = write_recipe(&dir, "bad.json", r#"{"ops": ["#);
    for args in [
        vec!["batch", one.to_str().unwrap(), bad.to_str().unwrap()],
        vec![
            "--json",
            "batch",
            one.to_str().unwrap(),
            bad.to_str().unwrap(),
        ],
    ] {
        let output = kern_str(&args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stderr.is_empty());
        let lines = json_lines(&output);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["ok"], true);
        assert_eq!(lines[1]["ok"], false);
        assert_eq!(lines[1]["error"]["code"], "BAD_INPUT");
    }

    // Exit 2 for command-line misuse, one error line and no recipe lines.
    let output = kern_str(&["batch", "--wat", one.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let reply = sole_json(&output);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "BAD_INPUT");
}
