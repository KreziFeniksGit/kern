//! The command line and the MCP server are two doors to the same kernel.
//!
//! This test drives both binaries over the same 30 recipes (27 that build and
//! 3 that are refused) and compares the JSON answer and the bytes written by
//! every matching pair of commands:
//!
//! - `kern run --json` and MCP `run_model` with `step_out`;
//! - `kern build -o FILE.step --json` and MCP `export` to `.step`;
//! - `kern mesh --json` and MCP `export` to `.stl`;
//! - `kern read --json` and MCP `import_step` with `out`;
//! - `kern measure --json` and MCP `measure`;
//! - `kern check --json` and MCP `check`;
//! - `kern inspect --json` and MCP `inspect` (`what: "summary"`): the frozen
//!   CLI reply lists entity names while the frozen MCP reply lists counts, so
//!   the test checks that the counts, result id, line, solids, size and bbox
//!   agree, and that refusals are byte-for-byte the same JSON;
//! - `kern render --out FILE.png --json` and MCP `render` with `out`: the
//!   transport differs (JSON line versus image content), so the test compares
//!   the written PNG bytes and refusals;
//! - `kern drawing` and MCP `drawing`: same JSON report and same SVG bytes.
//!
//! Paths differ between the two runs, so the comparison replaces each run's
//! output paths with the same placeholder before comparing the JSON values.
//!
//! Needs both binaries built, which `cargo test --workspace` does. Run alone
//! with `cargo test -p kern-cli --test parity` after `cargo build -p kern-mcp`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};

use serde_json::{Value, json};

/// 27 recipes that build and 3 that are refused, covering the operation set.
const RECIPES: [(&str, &str); 30] = [
    (
        "box",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[10,8,6]}],"result":"a"}"#,
    ),
    (
        "box_offset",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[4,5,6],"at":[2,-3,1]}],"result":"a"}"#,
    ),
    (
        "cylinder",
        r#"{"ops":[{"id":"c","line":1,"op":"cylinder","radius":3,"height":8}],"result":"c"}"#,
    ),
    (
        "sphere",
        r#"{"ops":[{"id":"s","line":1,"op":"sphere","radius":4}],"result":"s"}"#,
    ),
    (
        "cone",
        r#"{"ops":[{"id":"k","line":1,"op":"cone","radius1":4,"radius2":2,"height":6}],"result":"k"}"#,
    ),
    (
        "torus",
        r#"{"ops":[{"id":"t","line":1,"op":"torus","radius1":8,"radius2":2}],"result":"t"}"#,
    ),
    (
        "prism_rect",
        r#"{"ops":[{"id":"p","line":1,"op":"prism","polygon":[[0,0,0],[10,0,0],[10,6,0],[0,6,0]],"vector":[0,0,4]}],"result":"p"}"#,
    ),
    (
        "prism_tri",
        r#"{"ops":[{"id":"p","line":1,"op":"prism","polygon":[[0,0,0],[6,0,0],[0,6,0]],"vector":[0,0,5]}],"result":"p"}"#,
    ),
    (
        "revolve",
        r#"{"ops":[{"id":"r","line":1,"op":"revolve","angle_deg":360,"at":[0,0,0],"dir":[0,0,1],"polygon":[[0,0,0],[4,0,0],[4,0,4],[2,0,4],[2,0,6],[0,0,6]]}],"result":"r"}"#,
    ),
    (
        "gear",
        r#"{"ops":[{"id":"g","line":1,"op":"gear","module":1,"teeth":8,"thickness":3,"bore":3}],"result":"g"}"#,
    ),
    (
        "washer_cut",
        r#"{"ops":[{"id":"disc","line":1,"op":"cylinder","radius":10,"height":2},{"id":"bore","line":2,"op":"cylinder","radius":4.5,"height":6,"at":[0,0,-2]},{"id":"w","line":3,"op":"cut","base":"disc","tools":["bore"]}],"result":"w"}"#,
    ),
    (
        "fuse_cut",
        r#"{"ops":[{"id":"base","line":1,"op":"box","size":[20,12,3]},{"id":"upright","line":2,"op":"box","size":[3,12,10],"at":[17,0,3]},{"id":"body","line":3,"op":"fuse","base":"base","tools":["upright"]},{"id":"tool","line":4,"op":"cylinder","radius":3,"height":8,"at":[5,6,-1]},{"id":"part","line":5,"op":"cut","base":"body","tools":["tool"]}],"result":"part"}"#,
    ),
    (
        "hole_single",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[20,20,5]},{"id":"h","line":2,"op":"hole","base":"a","diameter":6,"face":[10,10,5],"at":[10,10,5]}],"result":"h"}"#,
    ),
    (
        "linear_pattern",
        r#"{"ops":[{"id":"plate","line":1,"op":"box","size":[20,12,4]},{"id":"hole","line":2,"op":"cylinder","radius":1.5,"height":4,"at":[4,6,0]},{"id":"drilled","line":3,"op":"linear","base":"plate","tool":"hole","count":3,"step":[6,0,0],"mode":"cut"}],"result":"drilled"}"#,
    ),
    (
        "polar_pattern",
        r#"{"ops":[{"id":"cyl","line":1,"op":"cylinder","radius":12,"height":5},{"id":"hole","line":2,"op":"cylinder","radius":1.5,"height":5,"at":[8,0,0]},{"id":"drilled","line":3,"op":"polar","base":"cyl","tool":"hole","count":4,"at":[0,0,0],"dir":[0,0,1],"angle_deg":360,"mode":"cut"}],"result":"drilled"}"#,
    ),
    (
        "slot",
        r#"{"ops":[{"id":"plate","line":1,"op":"box","size":[30,20,6]},{"id":"cut","line":2,"op":"slot","base":"plate","from":[10,10,6],"to":[20,10,6],"width":5,"depth":4}],"result":"cut"}"#,
    ),
    (
        "counterbore",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[20,20,8]},{"id":"h","line":2,"op":"hole","base":"a","diameter":3,"face":[10,10,8],"at":[10,10,8],"counterbore":{"diameter":6,"depth":3}}],"result":"h"}"#,
    ),
    (
        "countersink",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[20,20,8]},{"id":"h","line":2,"op":"hole","base":"a","diameter":3,"face":[10,10,8],"at":[10,10,8],"countersink":{"diameter":6,"angle_deg":90}}],"result":"h"}"#,
    ),
    (
        "fillet",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[20,20,10]},{"id":"f","line":2,"op":"fillet","base":"a","radius":2,"edges":[{"near":[10,0,10]}]}],"result":"f"}"#,
    ),
    (
        "chamfer",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[20,20,10]},{"id":"c","line":2,"op":"chamfer","base":"a","distance":2,"edges":[{"near":[10,0,10]}]}],"result":"c"}"#,
    ),
    (
        "shell",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[20,20,12]},{"id":"s","line":2,"op":"shell","base":"a","thickness":2,"open_faces":[{"near":[10,10,12]}]}],"result":"s"}"#,
    ),
    (
        "translate_rotate_fuse",
        r#"{"ops":[{"id":"plate","line":1,"op":"box","size":[30,20,4]},{"id":"boss","line":2,"op":"cylinder","radius":3,"height":8,"at":[0,0,0]},{"id":"placed","line":3,"op":"translate","base":"boss","offset":[15,10,4]},{"id":"tilted","line":4,"op":"rotate","base":"placed","angle_deg":20,"at":[15,10,4],"dir":[1,0,0]},{"id":"part","line":5,"op":"fuse","base":"plate","tools":["tilted"]}],"result":"part"}"#,
    ),
    (
        "scale",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[4,3,2]},{"id":"s","line":2,"op":"scale","base":"a","factor":1.5,"at":[0,0,0]}],"result":"s"}"#,
    ),
    (
        "mirror_fuse",
        r#"{"ops":[{"id":"b","line":1,"op":"box","size":[20,10,4]},{"id":"h","line":2,"op":"box","size":[3,4,4],"at":[18,3,2]},{"id":"u","line":3,"op":"mirror","base":"b","at":[10,0,0],"normal":[1,0,0],"tool":"h","mode":"fuse"}],"result":"u"}"#,
    ),
    (
        "common_boxes",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[10,10,10]},{"id":"b","line":2,"op":"box","size":[10,10,10],"at":[5,5,0]},{"id":"u","line":3,"op":"common","base":"a","tools":["b"]}],"result":"u"}"#,
    ),
    (
        "fuse_boxes",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[10,10,10]},{"id":"b","line":2,"op":"box","size":[6,6,6],"at":[7,2,2]},{"id":"u","line":3,"op":"fuse","base":"a","tools":["b"]}],"result":"u"}"#,
    ),
    (
        "rotate_cylinder",
        r#"{"ops":[{"id":"c","line":1,"op":"cylinder","radius":3,"height":6},{"id":"t","line":2,"op":"translate","base":"c","offset":[4,5,6]},{"id":"r","line":3,"op":"rotate","base":"t","angle_deg":30,"at":[4,5,6],"dir":[1,0,0]}],"result":"r"}"#,
    ),
    (
        "refusal_unknown_reference",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[10,10,10]},{"id":"part","line":2,"op":"cut","base":"a","tools":["nope"]}],"result":"part"}"#,
    ),
    (
        "refusal_knurl",
        r#"{"ops":[{"id":"shaft","line":1,"op":"cylinder","radius":4,"height":10},{"id":"part","line":2,"op":"knurl","base":"shaft","pitch":1,"depth":0.2}],"result":"part"}"#,
    ),
    (
        "refusal_selector",
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[10,10,10]},{"id":"f","line":2,"op":"fillet","base":"a","radius":2,"edges":[{"near":[100,100,100]}]}],"result":"f"}"#,
    ),
];

const PASS_RULES: &str = r#"{"rules":[{"type":"valid"},{"type":"solids","count":1}]}"#;
const FAIL_RULES: &str = r#"{"rules":[{"type":"volume","max":0.001}]}"#;

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-cli-parity-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("creating the parity folder");
    dir
}

/// The `kern` binary Cargo built for this test.
fn kern(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kern"))
        .args(args)
        .output()
        .expect("the kern binary must start")
}

/// The `kern-mcp` binary next to `kern` in the same target profile.
fn mcp_binary() -> PathBuf {
    if let Some(path) = std::env::var_os("KERN_MCP_BIN") {
        return PathBuf::from(path);
    }
    let exe = std::env::current_exe().expect("current test executable");
    let name = format!("kern-mcp{}", std::env::consts::EXE_SUFFIX);
    if let Some(found) = exe
        .ancestors()
        .map(|folder| folder.join(&name))
        .find(|candidate| candidate.is_file())
    {
        return found;
    }
    panic!(
        "expected {name} beside the test executable in the target profile; run \
         'cargo test --workspace' or set KERN_MCP_BIN"
    );
}

/// One persistent MCP server over stdio.
struct Mcp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

struct Reply {
    is_error: bool,
    content: Value,
}

impl Mcp {
    fn start() -> Self {
        let mut child = Command::new(mcp_binary())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("starting kern-mcp");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            child,
            stdin,
            stdout,
            next: 0,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let request = json!({
            "jsonrpc": "2.0",
            "id": self.next,
            "method": method,
            "params": params
        });
        writeln!(self.stdin, "{request}").expect("writing to kern-mcp");
        self.stdin.flush().expect("flushing kern-mcp");
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .expect("reading from kern-mcp");
        serde_json::from_str(&line)
            .unwrap_or_else(|error| panic!("kern-mcp sent invalid JSON ({error}): {line:?}"))
    }

    fn call(&mut self, name: &str, arguments: Value) -> Reply {
        let reply = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let result = &reply["result"];
        let is_error = result.get("isError") == Some(&Value::Bool(true));
        Reply {
            is_error,
            content: result["content"].clone(),
        }
    }

    fn tools(&mut self) -> Value {
        self.request("tools/list", json!({}))["result"]["tools"].clone()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Reply {
    /// The text of the single text content block.
    fn text(&self) -> &str {
        self.content[0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("expected a text content block, got {}", self.content))
    }

    /// The single text block parsed as the kernel's JSON answer.
    fn json(&self) -> Value {
        serde_json::from_str(self.text())
            .unwrap_or_else(|error| panic!("tool error is not JSON ({error}): {:?}", self.text()))
    }
}

/// Exactly one JSON line on stdout.
fn sole_json(output: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 1, "expected one JSON line, got: {stdout:?}");
    serde_json::from_str(lines[0])
        .unwrap_or_else(|error| panic!("not JSON ({error}): {:?}", lines[0]))
}

/// Replace each path with a placeholder so two runs writing different files
/// can be compared field by field.
fn scrub(value: Value, into: &[(String, String)]) -> Value {
    match value {
        Value::String(text) => {
            let mut text = text;
            for (from, to) in into {
                if !from.is_empty() {
                    text = text.replace(from, to);
                }
            }
            Value::String(text)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(|v| scrub(v, into)).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, scrub(value, into)))
                .collect(),
        ),
        other => other,
    }
}

fn arg(path: &Path) -> &OsStr {
    path.as_os_str()
}

fn text_of(path: &Path) -> String {
    path.to_str().expect("a UTF-8 temporary path").to_string()
}

/// Assert that the CLI succeeded with the same JSON and bytes as MCP.
#[allow(clippy::too_many_arguments)]
fn compare_written(
    cli_label: &str,
    output: &Output,
    reply: &Reply,
    cli_json: Value,
    cli_paths: &[(String, String)],
    mcp_paths: &[(String, String)],
    cli_file: &Path,
    mcp_file: &Path,
) {
    assert_eq!(
        output.status.code(),
        Some(0),
        "{cli_label} CLI failed: {output:?}"
    );
    assert!(!reply.is_error, "{cli_label} MCP failed: {}", reply.text());
    assert_eq!(
        scrub(cli_json, cli_paths),
        scrub(reply.json(), mcp_paths),
        "{cli_label}: JSON differs"
    );
    assert_eq!(
        std::fs::read(cli_file).expect("CLI output file"),
        std::fs::read(mcp_file).expect("MCP output file"),
        "{cli_label}: written bytes differ"
    );
}

/// Assert that both refuse with the same JSON and neither writes a file.
#[allow(clippy::too_many_arguments)]
fn compare_refusal(
    cli_label: &str,
    output: &Output,
    reply: &Reply,
    cli_paths: &[(String, String)],
    mcp_paths: &[(String, String)],
    cli_file: Option<&Path>,
    mcp_file: Option<&Path>,
) {
    assert_eq!(
        output.status.code(),
        Some(1),
        "{cli_label} CLI should refuse: {output:?}"
    );
    assert!(
        reply.is_error,
        "{cli_label} MCP should refuse: {}",
        reply.text()
    );
    assert_eq!(
        scrub(sole_json(output), cli_paths),
        scrub(reply.json(), mcp_paths),
        "{cli_label}: refusal JSON differs"
    );
    if let Some(path) = cli_file {
        assert!(!path.exists(), "{cli_label}: CLI wrote {}", path.display());
    }
    if let Some(path) = mcp_file {
        assert!(!path.exists(), "{cli_label}: MCP wrote {}", path.display());
    }
}

#[test]
fn cli_and_mcp_agree_on_thirty_recipes() {
    let dir = temp_dir();
    let pass_rules = dir.join("pass.rules.json");
    let fail_rules = dir.join("fail.rules.json");
    std::fs::write(&pass_rules, PASS_RULES).expect("writing passing rules");
    std::fs::write(&fail_rules, FAIL_RULES).expect("writing failing rules");
    let mut mcp = Mcp::start();

    for (index, (name, recipe)) in RECIPES.iter().enumerate() {
        let refused = name.starts_with("refusal_");
        let recipe_path = dir.join(format!("{name}.json"));
        std::fs::write(&recipe_path, recipe).expect("writing recipe");
        let recipe_text = text_of(&recipe_path);

        // run <-> run_model
        let cli_step = dir.join(format!("{name}.run.cli.step"));
        let mcp_step = dir.join(format!("{name}.run.mcp.step"));
        let output = kern(&[
            "run".as_ref(),
            arg(&recipe_path),
            "--out".as_ref(),
            arg(&cli_step),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "run_model",
            json!({ "recipe_path": recipe_text, "step_out": text_of(&mcp_step) }),
        );
        let cli_paths = vec![
            (text_of(&cli_step), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        let mcp_paths = vec![
            (text_of(&mcp_step), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        if refused {
            compare_refusal(
                &format!("{name}:run"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_step),
                Some(&mcp_step),
            );
        } else {
            compare_written(
                &format!("{name}:run"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_step,
                &mcp_step,
            );
        }

        // build -o <-> export STEP
        let cli_build = dir.join(format!("{name}.build.cli.step"));
        let mcp_export_step = dir.join(format!("{name}.export.mcp.step"));
        let output = kern(&[
            "build".as_ref(),
            arg(&recipe_path),
            "-o".as_ref(),
            arg(&cli_build),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "export",
            json!({ "recipe_path": recipe_text, "out": text_of(&mcp_export_step) }),
        );
        let cli_paths = vec![
            (text_of(&cli_build), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        let mcp_paths = vec![
            (text_of(&mcp_export_step), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        if refused {
            compare_refusal(
                &format!("{name}:build"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_build),
                Some(&mcp_export_step),
            );
        } else {
            compare_written(
                &format!("{name}:build"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_build,
                &mcp_export_step,
            );
        }

        // mesh <-> export STL
        let cli_stl = dir.join(format!("{name}.mesh.cli.stl"));
        let mcp_stl = dir.join(format!("{name}.export.mcp.stl"));
        let output = kern(&[
            "mesh".as_ref(),
            arg(&recipe_path),
            "--out".as_ref(),
            arg(&cli_stl),
            "--deflection".as_ref(),
            "0.25".as_ref(),
            "--angle".as_ref(),
            "30".as_ref(),
            "--max-edge".as_ref(),
            "4".as_ref(),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "export",
            json!({
                "recipe_path": recipe_text,
                "out": text_of(&mcp_stl),
                "deflection": 0.25,
                "angle": 30,
                "max_edge": 4.0
            }),
        );
        let cli_paths = vec![
            (text_of(&cli_stl), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        let mcp_paths = vec![
            (text_of(&mcp_stl), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        if refused {
            compare_refusal(
                &format!("{name}:mesh"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_stl),
                Some(&mcp_stl),
            );
        } else {
            compare_written(
                &format!("{name}:mesh"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_stl,
                &mcp_stl,
            );
        }

        // mesh --format 3mf <-> export 3MF
        let cli_3mf = dir.join(format!("{name}.mesh.cli.3mf"));
        let mcp_3mf = dir.join(format!("{name}.export.mcp.3mf"));
        let output = kern(&[
            "mesh".as_ref(),
            arg(&recipe_path),
            "--out".as_ref(),
            arg(&cli_3mf),
            "--format".as_ref(),
            "3mf".as_ref(),
            "--deflection".as_ref(),
            "0.5".as_ref(),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "export",
            json!({
                "recipe_path": recipe_text,
                "out": text_of(&mcp_3mf),
                "deflection": 0.5
            }),
        );
        let cli_paths = vec![
            (text_of(&cli_3mf), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        let mcp_paths = vec![
            (text_of(&mcp_3mf), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        if refused {
            compare_refusal(
                &format!("{name}:3mf"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_3mf),
                Some(&mcp_3mf),
            );
        } else {
            compare_written(
                &format!("{name}:3mf"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_3mf,
                &mcp_3mf,
            );
        }

        // read <-> import_step (only a STEP file exists when the recipe built)
        let cli_read = dir.join(format!("{name}.read.cli.step"));
        let mcp_read = dir.join(format!("{name}.import.mcp.step"));
        if !refused {
            let output = kern(&[
                "read".as_ref(),
                arg(&cli_step),
                "--out".as_ref(),
                arg(&cli_read),
                "--json".as_ref(),
            ]);
            let reply = mcp.call(
                "import_step",
                json!({ "path": text_of(&mcp_step), "out": text_of(&mcp_read) }),
            );
            let cli_paths = vec![
                (text_of(&cli_step), "<in>".to_string()),
                (text_of(&cli_read), "<out>".to_string()),
            ];
            let mcp_paths = vec![
                (text_of(&mcp_step), "<in>".to_string()),
                (text_of(&mcp_read), "<out>".to_string()),
            ];
            compare_written(
                &format!("{name}:read"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_read,
                &mcp_read,
            );

            // measure FILE.step <-> measure { path: FILE.step }
            let output = kern(&["measure".as_ref(), arg(&cli_step), "--json".as_ref()]);
            let reply = mcp.call("measure", json!({ "path": text_of(&mcp_step) }));
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:measure-step CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:measure-step MCP: {}", reply.text());
            assert_eq!(
                sole_json(&output),
                reply.json(),
                "{name}:measure-step JSON differs"
            );

            // measure FILE.json <-> measure { path: FILE.json }
            let output = kern(&["measure".as_ref(), arg(&recipe_path), "--json".as_ref()]);
            let reply = mcp.call("measure", json!({ "path": recipe_text }));
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:measure-recipe-path CLI: {output:?}"
            );
            assert!(
                !reply.is_error,
                "{name}:measure-recipe-path MCP: {}",
                reply.text()
            );
            assert_eq!(
                sole_json(&output),
                reply.json(),
                "{name}:measure-recipe-path JSON differs"
            );

            // drawing FILE.step <-> drawing { path: FILE.step }
            let cli_step_svg = dir.join(format!("{name}.drawing-step.cli.svg"));
            let mcp_step_svg = dir.join(format!("{name}.drawing-step.mcp.svg"));
            let output = kern(&[
                "drawing".as_ref(),
                arg(&cli_step),
                "--section".as_ref(),
                "z=0".as_ref(),
                "--out".as_ref(),
                arg(&cli_step_svg),
            ]);
            let reply = mcp.call(
                "drawing",
                json!({
                    "path": text_of(&mcp_step),
                    "section": "z=0",
                    "out": text_of(&mcp_step_svg)
                }),
            );
            let cli_paths = vec![
                (text_of(&cli_step), "<in>".to_string()),
                (text_of(&cli_step_svg), "<out>".to_string()),
            ];
            let mcp_paths = vec![
                (text_of(&mcp_step), "<in>".to_string()),
                (text_of(&mcp_step_svg), "<out>".to_string()),
            ];
            if output.status.code() == Some(0) {
                compare_written(
                    &format!("{name}:drawing-step"),
                    &output,
                    &reply,
                    sole_json(&output),
                    &cli_paths,
                    &mcp_paths,
                    &cli_step_svg,
                    &mcp_step_svg,
                );
            } else {
                // A section plane that misses the solid is refused the same way.
                compare_refusal(
                    &format!("{name}:drawing-step"),
                    &output,
                    &reply,
                    &cli_paths,
                    &mcp_paths,
                    Some(&cli_step_svg),
                    Some(&mcp_step_svg),
                );
            }
        }

        // measure <-> measure
        let output = kern(&["measure".as_ref(), arg(&recipe_path), "--json".as_ref()]);
        let reply = mcp.call("measure", json!({ "recipe_path": recipe_text }));
        if refused {
            compare_refusal(
                &format!("{name}:measure"),
                &output,
                &reply,
                &[],
                &[],
                None,
                None,
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:measure CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:measure MCP: {}", reply.text());
            assert_eq!(
                sole_json(&output),
                reply.json(),
                "{name}:measure JSON differs"
            );
        }

        // check <-> check
        let failing_rules = index == 6;
        let rules_path = if failing_rules {
            &fail_rules
        } else {
            &pass_rules
        };
        let output = kern(&[
            "check".as_ref(),
            arg(&recipe_path),
            "--rules".as_ref(),
            arg(rules_path),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "check",
            json!({ "recipe_path": recipe_text, "rules_path": text_of(rules_path) }),
        );
        if refused || failing_rules {
            compare_refusal(
                &format!("{name}:check"),
                &output,
                &reply,
                &[],
                &[],
                None,
                None,
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:check CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:check MCP: {}", reply.text());
            assert_eq!(
                sole_json(&output),
                reply.json(),
                "{name}:check JSON differs"
            );
        }

        // inspect --json <-> inspect summary: same facts, frozen shapes differ.
        let output = kern(&["inspect".as_ref(), arg(&recipe_path), "--json".as_ref()]);
        let reply = mcp.call(
            "inspect",
            json!({ "recipe_path": recipe_text, "what": "summary" }),
        );
        if refused {
            compare_refusal(
                &format!("{name}:inspect"),
                &output,
                &reply,
                &[],
                &[],
                None,
                None,
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:inspect CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:inspect MCP: {}", reply.text());
            let cli = sole_json(&output);
            let mcp = reply.json();
            assert_eq!(mcp["ok"], true, "{name}:inspect MCP: {mcp}");
            assert_eq!(mcp["result"], cli["result"], "{name}:inspect result");
            assert_eq!(mcp["line"], cli["line"], "{name}:inspect line");
            assert_eq!(mcp["solids"], cli["solids"], "{name}:inspect solids");
            assert_eq!(mcp["size"], cli["size"], "{name}:inspect size");
            assert_eq!(mcp["bbox"], cli["bbox"], "{name}:inspect bbox");
            assert_eq!(mcp["valid"], cli["valid"], "{name}:inspect valid");
            assert_eq!(mcp["volume"], cli["volume"], "{name}:inspect volume");
            assert_eq!(mcp["area"], cli["area"], "{name}:inspect area");
            assert_eq!(
                mcp["faces"].as_u64().unwrap(),
                cli["faces"].as_array().unwrap().len() as u64,
                "{name}:inspect face count"
            );
            assert_eq!(
                mcp["edges"].as_u64().unwrap(),
                cli["edges"].as_array().unwrap().len() as u64,
                "{name}:inspect edge count"
            );
            assert_eq!(
                mcp["vertices"].as_u64().unwrap(),
                cli["vertices"].as_array().unwrap().len() as u64,
                "{name}:inspect vertex count"
            );
            assert!(
                !cli["history"].as_array().unwrap().is_empty(),
                "{name}:history"
            );
            assert!(mcp.get("face_list").is_none(), "{name}:summary lists faces");
        }

        // render <-> render: transport differs, files and refusals agree.
        let cli_png = dir.join(format!("{name}.render.cli.png"));
        let mcp_png = dir.join(format!("{name}.render.mcp.png"));
        let output = kern(&[
            "render".as_ref(),
            arg(&recipe_path),
            "--out".as_ref(),
            arg(&cli_png),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "render",
            json!({ "recipe_path": recipe_text, "out": text_of(&mcp_png) }),
        );
        if refused || output.status.code() == Some(1) {
            assert_eq!(
                output.status.code(),
                Some(1),
                "{name}:render CLI: {output:?}"
            );
            assert!(reply.is_error, "{name}:render MCP should refuse");
            assert_eq!(
                sole_json(&output),
                reply.json(),
                "{name}:render refusal JSON differs"
            );
            assert!(
                !cli_png.exists() && !mcp_png.exists(),
                "{name}:render wrote a PNG"
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:render CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:render MCP: {}", reply.text());
            let cli = sole_json(&output);
            assert_eq!(cli["ok"], true);
            assert_eq!(cli["format"], "png");
            assert!(cli["width"].as_u64().unwrap() > 0 && cli["height"].as_u64().unwrap() > 0);
            let content = reply.content.as_array().unwrap();
            assert_eq!(content.len(), 2, "{name}:render content blocks");
            assert_eq!(content[0]["type"], "image");
            assert_eq!(content[0]["mimeType"], "image/png");
            assert!(content[0]["data"].as_str().unwrap().len() > 100);
            let summary = content[1]["text"].as_str().unwrap();
            assert!(
                summary.contains("size X "),
                "{name}:render summary: {summary}"
            );
            let cli_bytes = std::fs::read(&cli_png).expect("CLI PNG");
            let mcp_bytes = std::fs::read(&mcp_png).expect("MCP PNG");
            assert_eq!(cli_bytes, mcp_bytes, "{name}: render PNG bytes differ");
            assert_eq!(cli["bytes"].as_u64().unwrap(), cli_bytes.len() as u64);
        }

        // drawing <-> drawing
        let cli_svg = dir.join(format!("{name}.drawing.cli.svg"));
        let mcp_svg = dir.join(format!("{name}.drawing.mcp.svg"));
        let output = kern(&[
            "drawing".as_ref(),
            arg(&recipe_path),
            "--view".as_ref(),
            "top".as_ref(),
            "--out".as_ref(),
            arg(&cli_svg),
        ]);
        let reply = mcp.call(
            "drawing",
            json!({ "recipe_path": recipe_text, "view": "top", "out": text_of(&mcp_svg) }),
        );
        let cli_paths = vec![(text_of(&cli_svg), "<out>".to_string())];
        let mcp_paths = vec![(text_of(&mcp_svg), "<out>".to_string())];
        if refused {
            compare_refusal(
                &format!("{name}:drawing"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_svg),
                Some(&mcp_svg),
            );
        } else {
            compare_written(
                &format!("{name}:drawing"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_svg,
                &mcp_svg,
            );
        }
    }

    // A file that is not STEP is refused with the same JSON line, except for
    // the path embedded in the message.
    let cli_bad = dir.join("bad.cli.step");
    let mcp_bad = dir.join("bad.mcp.step");
    let cli_out = dir.join("bad.cli.out.step");
    std::fs::write(&cli_bad, "not a step file").unwrap();
    std::fs::write(&mcp_bad, "not a step file").unwrap();
    let output = kern(&[
        "read".as_ref(),
        arg(&cli_bad),
        "--out".as_ref(),
        arg(&cli_out),
        "--json".as_ref(),
    ]);
    let reply = mcp.call("import_step", json!({ "path": text_of(&mcp_bad) }));
    compare_refusal(
        "bad-read",
        &output,
        &reply,
        &[(text_of(&cli_bad), "<in>".to_string())],
        &[(text_of(&mcp_bad), "<in>".to_string())],
        Some(&cli_out),
        None,
    );

    // A missing recipe file is refused the same way by both doors.
    let missing = dir.join("does-not-exist.json");
    let missing_out = dir.join("missing.cli.step");
    let output = kern(&[
        "run".as_ref(),
        arg(&missing),
        "--out".as_ref(),
        arg(&missing_out),
        "--json".as_ref(),
    ]);
    let reply = mcp.call(
        "run_model",
        json!({"recipe_path": text_of(&missing), "step_out": text_of(&missing_out)}),
    );
    compare_refusal(
        "missing-recipe",
        &output,
        &reply,
        &[(text_of(&missing), "<recipe>".to_string())],
        &[(text_of(&missing), "<recipe>".to_string())],
        Some(&missing_out),
        Some(&missing_out),
    );

    // A recipe that is not JSON gives the same refusal and writes nothing.
    let bad_recipe = dir.join("bad-recipe.json");
    std::fs::write(&bad_recipe, "{not json").unwrap();
    let bad_recipe_out = dir.join("bad-recipe.cli.step");
    let bad_recipe_mcp_out = dir.join("bad-recipe.mcp.step");
    let output = kern(&[
        "run".as_ref(),
        arg(&bad_recipe),
        "--out".as_ref(),
        arg(&bad_recipe_out),
        "--json".as_ref(),
    ]);
    let reply = mcp.call(
        "run_model",
        json!({
            "recipe_path": text_of(&bad_recipe),
            "step_out": text_of(&bad_recipe_mcp_out)
        }),
    );
    compare_refusal(
        "bad-recipe",
        &output,
        &reply,
        &[(text_of(&bad_recipe), "<recipe>".to_string())],
        &[(text_of(&bad_recipe), "<recipe>".to_string())],
        Some(&bad_recipe_out),
        Some(&bad_recipe_mcp_out),
    );

    // An STL mesh has no exact mass properties: both refuse it with one line.
    let mesh_file = dir.join("plain.stl");
    std::fs::write(&mesh_file, "solid x\nendsolid x\n").unwrap();
    let output = kern(&["measure".as_ref(), arg(&mesh_file), "--json".as_ref()]);
    let reply = mcp.call("measure", json!({"path": text_of(&mesh_file)}));
    compare_refusal("measure-stl", &output, &reply, &[], &[], None, None);

    // run --out file.stl is command-line misuse on the CLI (exit 2); MCP has
    // no exit code, so it returns the same BAD_INPUT refusal as isError. The
    // CLI appends its usage line to the message; the code, op and line match.
    let cli_stl_out = dir.join("run-cli.stl");
    let mcp_stl_out = dir.join("run-mcp.stl");
    let good_recipe = dir.join("good.json");
    std::fs::write(
        &good_recipe,
        r#"{"ops":[{"id":"a","line":1,"op":"box","size":[1,1,1]}],"result":"a"}"#,
    )
    .unwrap();
    let output_good = kern(&[
        "run".as_ref(),
        arg(&good_recipe),
        "--out".as_ref(),
        arg(&cli_stl_out),
        "--json".as_ref(),
    ]);
    let reply = mcp.call(
        "run_model",
        json!({"recipe_path": text_of(&good_recipe), "step_out": text_of(&mcp_stl_out)}),
    );
    assert_eq!(
        output_good.status.code(),
        Some(2),
        "run --out .stl CLI: {output_good:?}"
    );
    assert!(reply.is_error, "run_model step_out .stl MCP should refuse");
    let cli_error = sole_json(&output_good);
    let mcp_error = reply.json();
    assert_eq!(cli_error["ok"], false);
    assert_eq!(mcp_error["ok"], false);
    for field in ["op", "line", "code"] {
        assert_eq!(
            cli_error["error"][field], mcp_error["error"][field],
            "run --out .stl error.{field} differs"
        );
    }
    let cli_message = cli_error["error"]["message"].as_str().unwrap();
    let mcp_message = mcp_error["error"]["message"].as_str().unwrap();
    let cli_shared = scrub(
        Value::String(cli_message.to_string()),
        &[(text_of(&cli_stl_out), "<out>".to_string())],
    );
    let mcp_shared = scrub(
        Value::String(mcp_message.to_string()),
        &[(text_of(&mcp_stl_out), "<out>".to_string())],
    );
    assert!(
        cli_shared
            .as_str()
            .unwrap()
            .starts_with(mcp_shared.as_str().unwrap()),
        "CLI message should start with the shared refusal:\nCLI: {cli_shared}\nMCP: {mcp_shared}"
    );
    assert!(cli_message.contains("usage:"), "{cli_message}");
    assert!(!cli_stl_out.exists() && !mcp_stl_out.exists());

    // Command-line misuse and MCP argument misuse share the same error
    // envelope (ok:false, error with op, line, code, message).
    let output = kern(&["run".as_ref(), "--wat".as_ref(), "--json".as_ref()]);
    let reply = mcp.call(
        "run_model",
        json!({"recipe_path": text_of(&good_recipe), "rule": "volume"}),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "unknown option should be exit 2"
    );
    assert!(reply.is_error, "unknown argument should be an error");
    let cli_error = sole_json(&output);
    let mcp_error = reply.json();
    assert_eq!(cli_error["ok"], false);
    assert_eq!(mcp_error["ok"], false);
    for field in ["op", "line", "code"] {
        assert_eq!(cli_error["error"][field], mcp_error["error"][field]);
    }
    assert_eq!(mcp_error["error"]["code"], "BAD_INPUT");

    // An unknown command and an unknown tool are both BAD_INPUT JSON, each
    // naming the thing that was unknown.
    let output = kern(&["bulid".as_ref(), "--json".as_ref()]);
    let reply = mcp.call("bulid", json!({}));
    assert_eq!(output.status.code(), Some(2));
    assert!(reply.is_error);
    let cli_error = sole_json(&output);
    let mcp_error = reply.json();
    assert_eq!(cli_error["error"]["code"], "BAD_INPUT");
    assert_eq!(mcp_error["error"]["code"], "BAD_INPUT");
    assert!(
        cli_error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unknown command 'bulid'")
    );
    assert!(
        mcp_error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unknown tool 'bulid'")
    );

    // A wrongly typed MCP argument is BAD_INPUT JSON, like a bad CLI option.
    let reply = mcp.call(
        "export",
        json!({"recipe_path": text_of(&good_recipe), "out": 5}),
    );
    assert!(reply.is_error);
    let error = reply.json();
    assert_eq!(error["ok"], false);
    assert_eq!(error["error"]["code"], "BAD_INPUT");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("'out' must be a string")
    );

    drop(mcp);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every CLI command has a documented MCP counterpart, except the three
/// in-process helpers that only make sense on a command line, and the help
/// text of each door is its own (the CLI lists commands, MCP lists topics).
#[test]
fn help_lists_every_command_and_mcp_lists_every_tool() {
    let output = kern(&["help".as_ref()]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout);
    let commands = [
        "build", "run", "measure", "inspect", "check", "mesh", "read", "render", "drawing", "ops",
        "validate", "batch", "help",
    ];
    for command in commands {
        assert!(
            help.contains(&format!("\n  {command}")) || help.contains(&format!("\n  {command} ")),
            "kern help should list '{command}':\n{help}"
        );
    }
    let mut mcp = Mcp::start();
    let tools = mcp.tools();
    let names: Vec<&str> = tools
        .as_array()
        .expect("tools/list returns an array")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    // The MCP tools that mirror CLI commands (in the same order as
    // TOOL_NAMES); ops, validate, batch and help are CLI-only entry points.
    for paired in [
        "run_model",
        "inspect",
        "measure",
        "check",
        "render",
        "export",
        "import_step",
        "drawing",
    ] {
        assert!(
            names.contains(&paired),
            "MCP tools should include '{paired}': {names:?}"
        );
    }
    assert_eq!(names.len(), 9, "MCP keeps its nine tools: {names:?}");
    assert!(names.contains(&"help"));
    drop(mcp);
}

/// Recipes added for the 100-recipe parity sweep: parameter expressions,
/// lofts, sweeps, hole positions, a slot cut from another face, a partial
/// polar pattern that leaves 3 solids, variable fillets, two-open-face
/// shells, mirror cuts, an enclosure lid and two refusals.
const EXTENDED_RECIPES: [(&str, &str, bool); 12] = [
    (
        "params_box",
        r#"{"ops":[{"id":"a","op":"box","size":["w","w / 2","h"]}],"params":{"w":20,"h":"w * 0.3"},"result":"a"}"#,
        false,
    ),
    (
        "params_expr_cyl",
        r#"{"ops":[{"id":"c","op":"cylinder","radius":"sqrt(16)","height":"$h + 1"}],"params":{"h":7},"result":"c"}"#,
        false,
    ),
    (
        "loft_two_rects",
        r#"{"ops":[{"id":"l","op":"loft","sections":[[[0,0,0],[20,0,0],[20,10,0],[0,10,0]],[[4,2,15],[16,2,15],[16,8,15],[4,8,15]]]}],"result":"l"}"#,
        false,
    ),
    (
        "sweep_square_mitre",
        r#"{"ops":[{"id":"s","op":"sweep","profile":[[-4,-4,0],[4,-4,0],[4,4,0],[-4,4,0]],"path":[[0,0,0],[0,0,20],[25,0,20]]}],"result":"s"}"#,
        false,
    ),
    (
        "hole_positions",
        r#"{"ops":[{"id":"a","op":"box","size":[30,20,4]},{"id":"h","op":"hole","base":"a","diameter":3,"positions":[[5,5,4],[25,5,4],[25,15,4],[5,15,4]]}],"result":"h"}"#,
        false,
    ),
    (
        "slot_side_face",
        r#"{"ops":[{"id":"plate","op":"box","size":[30,20,12]},{"id":"cut","op":"slot","base":"plate","from":[30,6,6],"to":[30,14,6],"width":5,"depth":8,"dir":[-1,0,0]}],"result":"cut"}"#,
        false,
    ),
    (
        "polar_partial",
        r#"{"ops":[{"id":"bar","op":"box","size":[12,4,3]},{"id":"tooth","op":"box","size":[3,2,3],"at":[10,0,0]},{"id":"u","op":"polar","base":"bar","tool":"tooth","count":3,"at":[0,0,1.5],"dir":[0,0,1],"angle_deg":90,"mode":"fuse"}],"result":"u"}"#,
        false,
    ),
    (
        "fillet_variable",
        r#"{"ops":[{"id":"a","op":"box","size":[20,20,10]},{"id":"f","op":"fillet","base":"a","radius":1,"radius2":3,"edges":[{"near":[10,0,10]}]}],"result":"f"}"#,
        false,
    ),
    (
        "shell_two_open",
        r#"{"ops":[{"id":"a","op":"box","size":[20,20,12]},{"id":"s","op":"shell","base":"a","thickness":2,"open_faces":[{"near":[10,10,12]},{"near":[20,10,6]}]}],"result":"s"}"#,
        false,
    ),
    (
        "mirror_cut_tool",
        r#"{"ops":[{"id":"b","op":"box","size":[20,10,4]},{"id":"h","op":"box","size":[3,4,4],"at":[18,3,0]},{"id":"u","op":"mirror","base":"b","at":[10,0,0],"normal":[1,0,0],"tool":"h","mode":"cut"}],"result":"u"}"#,
        false,
    ),
    (
        "enclosure_lid",
        r#"{"ops":[{"id":"base","op":"box","size":[40,30,20]},{"id":"shell","op":"shell","base":"base","thickness":2,"open_faces":[{"near":[20,15,20]}]},{"id":"lid","op":"box","size":[44,34,3],"at":[-2,-2,20]},{"id":"part","op":"fuse","base":"shell","tools":["lid"]}],"result":"part"}"#,
        false,
    ),
    (
        "refusal_fillet_too_large",
        r#"{"ops":[{"id":"a","op":"box","size":[10,10,10]},{"id":"f","op":"fillet","base":"a","radius":20,"edges":[{"near":[10,0,10]}]}],"result":"f"}"#,
        true,
    ),
];

/// A `solids` rule with `min: 1` passes for one or more valid solids. The
/// extended `polar_partial` recipe deliberately leaves three solids, which
/// the original `count: 1` rule rejected on both doors.
const MULTI_SOLID_RULES: &str = r#"{"rules":[{"type":"valid"},{"type":"solids","min":1}]}"#;

#[test]
fn cli_and_mcp_agree_on_extended_recipes_and_multi_solid_checks() {
    let dir = std::env::temp_dir().join(format!("kern-cli-parity-ext-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("creating the extended parity folder");
    let rules = dir.join("multi.rules.json");
    std::fs::write(&rules, MULTI_SOLID_RULES).expect("writing multi-solid rules");
    let mut mcp = Mcp::start();

    for (name, recipe, refused) in EXTENDED_RECIPES.iter() {
        let refused = *refused;
        let name = *name;
        let recipe_path = dir.join(format!("{name}.json"));
        std::fs::write(&recipe_path, recipe).expect("writing recipe");
        let recipe_text = text_of(&recipe_path);

        // run <-> run_model
        let cli_step = dir.join(format!("{name}.run.cli.step"));
        let mcp_step = dir.join(format!("{name}.run.mcp.step"));
        let output = kern(&[
            "run".as_ref(),
            arg(&recipe_path),
            "--out".as_ref(),
            arg(&cli_step),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "run_model",
            json!({ "recipe_path": recipe_text, "step_out": text_of(&mcp_step) }),
        );
        let cli_paths = vec![
            (text_of(&cli_step), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        let mcp_paths = vec![
            (text_of(&mcp_step), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        if refused {
            compare_refusal(
                &format!("{name}:run"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_step),
                Some(&mcp_step),
            );
        } else {
            compare_written(
                &format!("{name}:run"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_step,
                &mcp_step,
            );
        }

        // build -o <-> export STEP
        let cli_build = dir.join(format!("{name}.build.cli.step"));
        let mcp_build = dir.join(format!("{name}.export.mcp.step"));
        let output = kern(&[
            "build".as_ref(),
            arg(&recipe_path),
            "-o".as_ref(),
            arg(&cli_build),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "export",
            json!({ "recipe_path": recipe_text, "out": text_of(&mcp_build) }),
        );
        let cli_paths = vec![
            (text_of(&cli_build), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        let mcp_paths = vec![
            (text_of(&mcp_build), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        if refused {
            compare_refusal(
                &format!("{name}:build"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_build),
                Some(&mcp_build),
            );
        } else {
            compare_written(
                &format!("{name}:build"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_build,
                &mcp_build,
            );
        }

        // mesh STL <-> export STL
        let cli_stl = dir.join(format!("{name}.mesh.cli.stl"));
        let mcp_stl = dir.join(format!("{name}.export.mcp.stl"));
        let output = kern(&[
            "mesh".as_ref(),
            arg(&recipe_path),
            "--out".as_ref(),
            arg(&cli_stl),
            "--deflection".as_ref(),
            "0.5".as_ref(),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "export",
            json!({
                "recipe_path": recipe_text,
                "out": text_of(&mcp_stl),
                "deflection": 0.5
            }),
        );
        let cli_paths = vec![
            (text_of(&cli_stl), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        let mcp_paths = vec![
            (text_of(&mcp_stl), "<out>".to_string()),
            (text_of(&recipe_path), "<recipe>".to_string()),
        ];
        if refused {
            compare_refusal(
                &format!("{name}:mesh"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_stl),
                Some(&mcp_stl),
            );
        } else {
            compare_written(
                &format!("{name}:mesh"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_stl,
                &mcp_stl,
            );
        }

        // measure <-> measure
        let output = kern(&["measure".as_ref(), arg(&recipe_path), "--json".as_ref()]);
        let reply = mcp.call("measure", json!({ "recipe_path": recipe_text }));
        if refused {
            compare_refusal(
                &format!("{name}:measure"),
                &output,
                &reply,
                &[],
                &[],
                None,
                None,
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:measure CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:measure MCP: {}", reply.text());
            assert_eq!(
                sole_json(&output),
                reply.json(),
                "{name}:measure JSON differs"
            );
        }

        // check <-> check: the `solids min: 1` rule must pass on both doors.
        let output = kern(&[
            "check".as_ref(),
            arg(&recipe_path),
            "--rules".as_ref(),
            arg(&rules),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "check",
            json!({ "recipe_path": recipe_text, "rules_path": text_of(&rules) }),
        );
        if refused {
            compare_refusal(
                &format!("{name}:check"),
                &output,
                &reply,
                &[],
                &[],
                None,
                None,
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:check CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:check MCP: {}", reply.text());
            let cli = sole_json(&output);
            let solids = cli["rules"]
                .as_array()
                .expect("rules array")
                .iter()
                .find(|rule| rule["name"] == "solids")
                .expect("a solids rule");
            assert_eq!(solids["passed"], true, "{name}:solids rule: {cli}");
            if name == "polar_partial" {
                assert_eq!(solids["measured"], 3, "{name}:solids measured: {cli}");
            }
            assert_eq!(cli, reply.json(), "{name}:check JSON differs");
        }

        // inspect --json <-> inspect summary: same facts, frozen shapes differ.
        let output = kern(&["inspect".as_ref(), arg(&recipe_path), "--json".as_ref()]);
        let reply = mcp.call(
            "inspect",
            json!({ "recipe_path": recipe_text, "what": "summary" }),
        );
        if refused {
            compare_refusal(
                &format!("{name}:inspect"),
                &output,
                &reply,
                &[],
                &[],
                None,
                None,
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:inspect CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:inspect MCP: {}", reply.text());
            let cli = sole_json(&output);
            let mcp = reply.json();
            assert_eq!(mcp["ok"], true, "{name}:inspect MCP: {mcp}");
            for field in [
                "result", "line", "solids", "valid", "volume", "area", "size", "bbox",
            ] {
                assert_eq!(mcp[field], cli[field], "{name}:inspect {field}");
            }
            assert_eq!(
                mcp["faces"].as_u64().unwrap(),
                cli["faces"].as_array().unwrap().len() as u64,
                "{name}:inspect face count"
            );
            assert_eq!(
                mcp["edges"].as_u64().unwrap(),
                cli["edges"].as_array().unwrap().len() as u64,
                "{name}:inspect edge count"
            );
        }

        // render <-> render: transport differs, files and refusals agree.
        let cli_png = dir.join(format!("{name}.render.cli.png"));
        let mcp_png = dir.join(format!("{name}.render.mcp.png"));
        let output = kern(&[
            "render".as_ref(),
            arg(&recipe_path),
            "--out".as_ref(),
            arg(&cli_png),
            "--json".as_ref(),
        ]);
        let reply = mcp.call(
            "render",
            json!({ "recipe_path": recipe_text, "out": text_of(&mcp_png) }),
        );
        if refused || output.status.code() == Some(1) {
            compare_refusal(
                &format!("{name}:render"),
                &output,
                &reply,
                &[],
                &[],
                Some(&cli_png),
                Some(&mcp_png),
            );
        } else {
            assert_eq!(
                output.status.code(),
                Some(0),
                "{name}:render CLI: {output:?}"
            );
            assert!(!reply.is_error, "{name}:render MCP: {}", reply.text());
            let cli = sole_json(&output);
            let content = reply.content.as_array().expect("content array");
            assert_eq!(content.len(), 2, "{name}:render content blocks");
            assert_eq!(content[0]["type"], "image");
            assert_eq!(content[0]["mimeType"], "image/png");
            let cli_bytes = std::fs::read(&cli_png).expect("CLI PNG");
            let mcp_bytes = std::fs::read(&mcp_png).expect("MCP PNG");
            assert_eq!(cli_bytes, mcp_bytes, "{name}:render PNG bytes differ");
            assert_eq!(cli["bytes"].as_u64().unwrap(), cli_bytes.len() as u64);
        }

        // drawing <-> drawing
        let cli_svg = dir.join(format!("{name}.drawing.cli.svg"));
        let mcp_svg = dir.join(format!("{name}.drawing.mcp.svg"));
        let output = kern(&[
            "drawing".as_ref(),
            arg(&recipe_path),
            "--view".as_ref(),
            "top".as_ref(),
            "--out".as_ref(),
            arg(&cli_svg),
        ]);
        let reply = mcp.call(
            "drawing",
            json!({ "recipe_path": recipe_text, "view": "top", "out": text_of(&mcp_svg) }),
        );
        let cli_paths = vec![(text_of(&cli_svg), "<out>".to_string())];
        let mcp_paths = vec![(text_of(&mcp_svg), "<out>".to_string())];
        if refused {
            compare_refusal(
                &format!("{name}:drawing"),
                &output,
                &reply,
                &cli_paths,
                &mcp_paths,
                Some(&cli_svg),
                Some(&mcp_svg),
            );
        } else {
            compare_written(
                &format!("{name}:drawing"),
                &output,
                &reply,
                sole_json(&output),
                &cli_paths,
                &mcp_paths,
                &cli_svg,
                &mcp_svg,
            );
        }
    }

    drop(mcp);
    let _ = std::fs::remove_dir_all(&dir);
}
