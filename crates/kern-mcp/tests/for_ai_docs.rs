//! Every code block in `docs/for-ai.md` is run here.
//!
//! The page is the language reference an assistant reads; a recipe, rule or
//! tool example that no longer builds would teach a wrong language. Two
//! things are checked:
//!
//! - every `json recipe` block parses, validates and builds a solid, and the
//!   blocks together show every operation;
//! - every `json check` block passes its own rules;
//! - every `json mcp` block is sent to the real `kern-mcp` binary over stdio,
//!   and the blocks together show every tool.
//!
//! Input paths in the page are written relative to the repository root
//! (`examples/parts/...`), so the server is started there. Files the examples
//! write (`out`, `step_out`) are redirected to a temporary folder: the point
//! is to run the arguments, not to leave pictures in the tree.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use kern_script::{Recipe, build_result, run_checks};
use serde_json::{Value, json};

/// Every operation that builds. `knurl` is a named refusal, so it has no
/// `json recipe` block: a block is required to build, and it is documented as
/// a refusal instead.
const OPERATIONS: [&str; 27] = [
    "box",
    "cylinder",
    "sphere",
    "cone",
    "torus",
    "prism",
    "revolve",
    "loft",
    "sweep",
    "gear",
    "hole",
    "slot",
    "linear",
    "polar",
    "mirror",
    "translate",
    "rotate",
    "scale",
    "thread",
    "cut",
    "fuse",
    "common",
    "fillet",
    "chamfer",
    "shell",
    "draft",
    "import",
];

const TOOLS: [&str; 8] = [
    "run_model",
    "inspect",
    "measure",
    "check",
    "render",
    "export",
    "import_step",
    "help",
];

const RULE_TYPES: [&str; 7] = [
    "valid",
    "volume",
    "size",
    "solids",
    "hole",
    "distance",
    "min_wall_thickness",
];

fn reference() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/for-ai.md");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// The fenced blocks of the page, as `(info string, body)`.
fn code_blocks(text: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut info: Option<String> = None;
    let mut body: Vec<String> = Vec::new();
    for line in text.lines() {
        match info.take() {
            Some(current) => {
                if line.trim_start().starts_with("```") {
                    blocks.push((current, body.join("\n")));
                    body.clear();
                } else {
                    info = Some(current);
                    body.push(line.to_string());
                }
            }
            None => {
                if let Some(rest) = line.trim_start().strip_prefix("```") {
                    info = Some(rest.trim().to_string());
                }
            }
        }
    }
    assert!(info.is_none(), "the page ends inside a code block");
    blocks
}

fn blocks_of<'a>(blocks: &'a [(String, String)], info: &str) -> Vec<&'a str> {
    blocks
        .iter()
        .filter(|(kind, _)| kind == info)
        .map(|(_, body)| body.as_str())
        .collect()
}

/// Make a repository-relative path in the page absolute, so the test does not
/// depend on the process working directory. The page itself stays clean: a
/// reader runs it from the repository root.
fn absolutize(value: &mut Value, root: &Path) {
    match value {
        Value::String(text) if text.starts_with("examples/") => {
            *text = root.join(&*text).to_string_lossy().to_string();
        }
        Value::Array(items) => {
            for item in items {
                absolutize(item, root);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                absolutize(item, root);
            }
        }
        _ => {}
    }
}

/// Point every `out`/`step_out` at a temporary file, keeping the extension so
/// the format choice is still exercised.
fn redirect_outputs(value: &mut Value, folder: &Path, index: usize) {
    match value {
        Value::Object(map) => {
            for key in ["out", "step_out"] {
                if let Some(Value::String(path)) = map.get_mut(key) {
                    let extension = Path::new(&*path)
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .unwrap_or("out");
                    let name = format!("example_{index}_{key}.{extension}");
                    *path = folder.join(name).to_string_lossy().to_string();
                }
            }
            for item in map.values_mut() {
                redirect_outputs(item, folder, index);
            }
        }
        Value::Array(items) => {
            for item in items {
                redirect_outputs(item, folder, index);
            }
        }
        _ => {}
    }
}

#[test]
fn every_recipe_example_in_the_reference_builds_and_uses_every_operation() {
    let root = repository_root();
    let text = reference();
    let blocks = code_blocks(&text);
    let recipes = blocks_of(&blocks, "json recipe");
    assert!(
        recipes.len() >= OPERATIONS.len(),
        "the page needs at least one example per operation, found {}",
        recipes.len()
    );

    let mut seen = BTreeSet::new();
    for (index, body) in recipes.iter().enumerate() {
        let mut value: Value = serde_json::from_str(body)
            .unwrap_or_else(|error| panic!("recipe block {index} is not JSON: {error}\n{body}"));
        absolutize(&mut value, &root);
        for op in value["ops"]
            .as_array()
            .unwrap_or_else(|| panic!("recipe block {index} has no ops: {body}"))
        {
            seen.insert(
                op["op"]
                    .as_str()
                    .unwrap_or_else(|| panic!("an op in block {index} has no name: {op}"))
                    .to_string(),
            );
        }
        let recipe = Recipe::parse(&value.to_string())
            .unwrap_or_else(|error| panic!("recipe block {index} is refused: {error}\n{body}"));
        let built = build_result(&recipe)
            .unwrap_or_else(|error| panic!("recipe block {index} does not build: {error}\n{body}"));
        let mass = kern_topo::measure(&built.shape)
            .unwrap_or_else(|error| panic!("recipe block {index} cannot be measured: {error}"));
        assert!(mass.volume > 0.0, "recipe block {index} builds no material");
    }

    let mut expected = OPERATIONS.to_vec();
    expected.sort_unstable();
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        expected,
        "the page must have one example for every operation"
    );
}

#[test]
fn the_check_example_in_the_reference_passes_and_uses_every_rule() {
    let text = reference();
    let blocks = code_blocks(&text);
    let examples = blocks_of(&blocks, "json check");
    assert!(!examples.is_empty(), "the page has no check example");

    let mut seen = BTreeSet::new();
    for body in examples {
        let value: Value = serde_json::from_str(body)
            .unwrap_or_else(|error| panic!("a check block is not JSON: {error}\n{body}"));
        let recipe = Recipe::parse(&value["recipe"].to_string())
            .unwrap_or_else(|error| panic!("the check recipe is refused: {error}\n{body}"));
        let report = run_checks(&recipe, &value["rules"].to_string())
            .unwrap_or_else(|error| panic!("the check rules are refused: {error}\n{body}"));
        assert!(
            report.ok(),
            "the check example must pass:\n{}",
            report.text()
        );
        for rule in value["rules"]["rules"]
            .as_array()
            .unwrap_or_else(|| panic!("the check block has no rules: {body}"))
        {
            seen.insert(rule["type"].as_str().unwrap_or("?").to_string());
        }
    }

    let mut expected = RULE_TYPES.to_vec();
    expected.sort_unstable();
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        expected,
        "the page must have one example for every rule type"
    );
}

/// One MCP server over stdio, started in the repository root.
struct Server {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Server {
    fn start(root: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kern-mcp"))
            .current_dir(root)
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

    fn send(&mut self, message: Value) {
        writeln!(self.stdin, "{message}").expect("writing to the server");
        self.stdin.flush().expect("flushing the server");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        self.send(json!({
            "jsonrpc": "2.0",
            "id": self.next,
            "method": method,
            "params": params,
        }));
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .expect("reading a reply from the server");
        assert!(!line.is_empty(), "the server closed stdout");
        serde_json::from_str(&line).expect("the reply is one JSON line")
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        reply["result"].clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn every_mcp_example_in_the_reference_runs_and_uses_every_tool() {
    let root = repository_root();
    let text = reference();
    let blocks = code_blocks(&text);
    let examples = blocks_of(&blocks, "json mcp");
    assert!(
        examples.len() >= TOOLS.len(),
        "the page needs one example per tool, found {}",
        examples.len()
    );

    let folder = std::env::temp_dir().join(format!("kern_for_ai_{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the example outputs");

    let mut server = Server::start(&root);
    server.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "kern for-ai docs test", "version": "1" },
        }),
    );
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let mut seen = BTreeSet::new();
    for (index, body) in examples.iter().enumerate() {
        let example: Value = serde_json::from_str(body)
            .unwrap_or_else(|error| panic!("MCP block {index} is not JSON: {error}\n{body}"));
        let name = example["name"]
            .as_str()
            .unwrap_or_else(|| panic!("MCP block {index} has no tool name: {body}"));
        let mut arguments = example["arguments"].clone();
        assert!(arguments.is_object(), "MCP block {index} has no arguments");
        absolutize(&mut arguments, &root);
        redirect_outputs(&mut arguments, &folder, index);

        let result = server.call(name, arguments);
        assert_ne!(
            result["isError"].as_bool(),
            Some(true),
            "MCP example {index} ({name}) was refused: {result}"
        );
        let content = result["content"]
            .as_array()
            .unwrap_or_else(|| panic!("MCP example {index} ({name}) has no content: {result}"));
        assert!(!content.is_empty(), "MCP example {index} ({name}) is empty");
        let text = content
            .iter()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.is_empty(), "MCP example {index} ({name}) has no text");
        if !matches!(name, "help" | "render") {
            let _: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
                panic!("MCP example {index} ({name}) is not JSON: {error}\n{text}")
            });
        }
        seen.insert(name.to_string());
    }

    let _ = std::fs::remove_dir_all(&folder);

    let mut expected = TOOLS.to_vec();
    expected.sort_unstable();
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        expected,
        "the page must have one example for every tool"
    );
}
