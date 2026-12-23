//! Adversarial recipes through the MCP stdio server.
//!
//! A model (or anything else on the other end of the pipe) can send any bytes
//! it likes. The server must answer every request with one JSON-RPC reply, keep
//! serving after a bad message, never panic and never hang: a recipe that this
//! build cannot understand comes back as a structured refusal, not as a dead
//! process. These tests drive the real binary over its real stdin/stdout so a
//! panic in any layer (JSON, recipe checks, geometry, export) is visible.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Write every line, close stdin, and collect one line of output per reply.
/// Panics if the server takes longer than `budget` to close its output, after
/// killing it by its own handle so no process is left behind.
fn serve(lines: &[String], budget: Duration) -> (Vec<Value>, Duration) {
    let raw: Vec<Vec<u8>> = lines.iter().map(|line| line.as_bytes().to_vec()).collect();
    serve_raw(&raw, budget)
}

/// Like `serve`, but each entry is one raw line so invalid UTF-8 bytes can be
/// sent exactly as written.
fn serve_raw(lines: &[Vec<u8>], budget: Duration) -> (Vec<Value>, Duration) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kern-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server binary starts");
    {
        let stdin = child.stdin.as_mut().expect("stdin is piped");
        for line in lines {
            stdin.write_all(line).expect("a request is written");
            stdin.write_all(b"\n").expect("a request is ended");
        }
    }
    drop(child.stdin.take());
    let stdout = child.stdout.take().expect("stdout is piped");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { return };
            if sender.send(line).is_err() {
                return;
            }
        }
    });

    let start = Instant::now();
    let mut replies = Vec::new();
    loop {
        let left = budget.saturating_sub(start.elapsed());
        match receiver.recv_timeout(left) {
            Ok(line) => {
                let reply: Value =
                    serde_json::from_str(&line).expect("every reply line is one JSON object");
                replies.push(reply);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                child
                    .kill()
                    .expect("the hung server is killed by its handle");
                panic!("the server did not answer within {budget:?}; it was killed");
            }
        }
    }
    let status = child.wait().expect("the server is reaped");
    assert!(status.success(), "the server exited with {status}");
    (replies, start.elapsed())
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn tool_call(id: u64, name: &str, arguments: Value) -> String {
    request(
        id,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
}

fn recipe(body: &str) -> String {
    format!("{{\"ops\":[{{\"id\":\"a\",\"line\":1,\"op\":\"box\",\"size\":[{body}]}}]}}")
}

/// Check the shape every reply must have; returns the error text when it is one.
fn check_reply(reply: &Value) -> Option<String> {
    assert_eq!(reply["jsonrpc"], "2.0", "a reply says jsonrpc 2.0: {reply}");
    assert!(
        reply.get("result").is_some() != reply.get("error").is_some(),
        "a reply has exactly one of result and error: {reply}"
    );
    if let Some(error) = reply.get("error") {
        assert!(
            error["code"].is_i64() && error["message"].is_string(),
            "an error is a code and a message: {reply}"
        );
        return Some(error["message"].as_str().unwrap_or_default().to_string());
    }
    let result = &reply["result"];
    if result.get("content").is_some() {
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"].as_bool().unwrap_or(false) {
            return Some(text.to_string());
        }
    }
    None
}

#[test]
fn invalid_utf8_lines_are_refused_and_the_server_keeps_serving() {
    let raw = vec![
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"params\":\"\xff\"}".to_vec(),
        b"\xff\xfe".to_vec(),
        request(2, "ping", json!({})).into_bytes(),
    ];
    let (replies, elapsed) = serve_raw(&raw, Duration::from_secs(10));
    assert_eq!(replies.len(), 3, "{replies:?}");
    for reply in &replies[..2] {
        assert_eq!(reply["jsonrpc"], "2.0", "{reply}");
        assert_eq!(reply["id"], Value::Null, "{reply}");
        assert_eq!(reply["error"]["code"], -32700, "{reply}");
        let message = reply["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("UTF-8"), "{reply}");
    }
    assert_eq!(replies[2]["id"], 2, "{:?}", replies[2]);
    assert_eq!(replies[2]["result"], json!({}), "{:?}", replies[2]);
    assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
}

#[test]
fn every_adversarial_message_gets_one_reply_and_the_server_keeps_serving() {
    let mut lines: Vec<String> = Vec::new();
    let mut silent = 0_usize; // messages without an id or a method are notifications
    let mut id = 0_u64;
    macro_rules! ask {
        ($make:expr) => {{
            id += 1;
            lines.push($make(id));
        }};
    }

    // The handshake and a good call, so a refusal later cannot be blamed on a
    // server that never started.
    ask!(|id| request(id, "initialize", json!({})));
    ask!(|id| tool_call(id, "ping", json!({})));
    ask!(|id| tool_call(id, "run_model", json!({"recipe": recipe("10,10,10")})));

    // Malformed JSON and malformed envelopes. `null`, `42`, a bare string and
    // `{}` are JSON-RPC notifications with neither an id nor a method, so the
    // server is right to stay silent; every other line must be answered.
    for text in [
        "null",
        "42",
        "\"a string\"",
        "{}",
        "{",
        "not json at all",
        "[]",
        "[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}]",
        "{\"jsonrpc\":\"2.0\",\"id\":1}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":42}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"nope\"}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":\"x\"}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":[]}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{}}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":3}}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"measure\",\"arguments\":[]}}",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"measure\",\"arguments\":{\"recipe\":3}}}",
    ] {
        if matches!(text, "null" | "42" | "\"a string\"" | "{}") {
            silent += 1;
        }
        ask!(|_| text.to_string());
    }

    // Recipes that cannot be built, each wrapped in a tool call that must answer
    // with a structured refusal rather than a panic.
    let bad_recipes = [
        "{}",
        "{\"ops\":[]}",
        "{\"ops\":3}",
        "{\"ops\":[{\"id\":\"a\"}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\"}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[0,1,1]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[-1,1,1]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[NaN,1,1]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[Infinity,1,1]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[1e999,1,1]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[1e308,1e308,1e308]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[1,1,1]},{\"id\":\"a\",\"op\":\"box\",\"size\":[2,2,2]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[1,1,1]},{\"id\":\"f\",\"op\":\"fillet\",\"base\":\"nope\",\"radius\":1,\"edges\":[]}]}",
        "{\"ops\":[{\"id\":\"f\",\"op\":\"fillet\",\"base\":\"a\",\"radius\":1,\"edges\":[]},{\"id\":\"a\",\"op\":\"box\",\"size\":[1,1,1]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[1,1,1]},{\"id\":\"f\",\"op\":\"fillet\",\"base\":\"a\",\"radius\":1,\"edges\":[{\"near\":[0,0,0]}]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"box\",\"size\":[1,1,1]},{\"id\":\"f\",\"op\":\"shell\",\"base\":\"a\",\"thickness\":1e6,\"open_faces\":[{\"near\":[0,0,1]}]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"cylinder\",\"radius\":-1,\"height\":1}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"torus\",\"radius1\":1,\"radius2\":5}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"revolve\",\"angle_deg\":0,\"polygon\":[[1,0,0],[2,0,0],[2,0,1]]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"prism\",\"polygon\":[[0,0,0],[1,0,0]],\"vector\":[0,0,1]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"prism\",\"polygon\":[[0,0,0],[1,0,0],[0,1,0]],\"vector\":[0,0,0]}]}",
        "{\"ops\":[{\"id\":\"a\",\"op\":\"bend\",\"radius\":1}]}",
    ];
    for text in bad_recipes {
        ask!(|id| tool_call(id, "run_model", json!({"recipe": text})));
    }

    // Deep nesting: the JSON parser must return an error, not overflow the
    // stack. Both inside the recipe string and in the outer message.
    let deep_value = "[".repeat(400) + &"]".repeat(400);
    ask!(|id| tool_call(
        id,
        "measure",
        json!({"recipe": format!("{{\"ops\":{deep_value}}}")})
    ));
    ask!(|id| format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"initialize\",\"params\":{deep_value}}}"
    ));

    // Wrong types and wrong fields on every tool, then a good call again.
    for name in [
        "run_model",
        "measure",
        "inspect",
        "check",
        "export",
        "render",
        "import_step",
        "help",
    ] {
        ask!(|id| tool_call(
            id,
            name,
            json!({"recipe": recipe("1,1,1"), "what": 7, "out": 9,
                   "rules": 3, "path": 4})
        ));
    }
    ask!(|id| tool_call(id, "run_model", json!({"recipe": recipe("1,1,1")})));

    // A deterministic pseudo-random fuzz of the recipe text: insert, delete and
    // replace bytes, and splice in JSON metacharacters. Every one must answer.
    let base = recipe("10,10,10");
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let alphabet: &[u8] = b"{}[],:\"0123456789eE+-. \t\\/abcNaN";
    for _ in 0..120 {
        let mut bytes = base.clone().into_bytes();
        for _ in 0..(next() % 4 + 1) {
            let at = (next() as usize) % bytes.len();
            match next() % 3 {
                0 => {
                    bytes.remove(at);
                }
                1 => bytes.insert(at, alphabet[(next() as usize) % alphabet.len()]),
                _ => bytes[at] = alphabet[(next() as usize) % alphabet.len()],
            }
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        ask!(|id| tool_call(id, "run_model", json!({"recipe": text})));
    }

    let (replies, elapsed) = serve(&lines, Duration::from_secs(120));

    assert_eq!(
        replies.len() + silent,
        lines.len(),
        "one reply per request ({} silent notifications), in {:?}",
        silent,
        elapsed
    );
    for reply in &replies {
        check_reply(reply);
    }

    // After all of that, a good request still works on a fresh server.
    let good = tool_call(1, "measure", json!({"recipe": recipe("10,10,10")}));
    let (replies, _) = serve(&[good], Duration::from_secs(30));
    assert_eq!(replies.len(), 1);
    assert!(
        check_reply(&replies[0]).is_none(),
        "the box measures: {}",
        replies[0]
    );
}

#[test]
fn a_ten_thousand_operation_recipe_answers_quickly() {
    // 10k boxes are cheap to build; the shape wanted is the last one.
    let mut ops = Vec::with_capacity(10_000);
    for i in 0..10_000 {
        ops.push(json!({"id": format!("b{i}"), "line": i + 1, "op": "box",
                        "size": [1, 1, 1], "at": [i % 100, i / 100, 0]}));
    }
    let text = json!({"ops": ops, "result": "b9999"}).to_string();
    let line = tool_call(1, "measure", json!({"recipe": text}));
    let (replies, elapsed) = serve(&[line], Duration::from_secs(120));
    assert_eq!(replies.len(), 1);
    assert!(
        check_reply(&replies[0]).is_none(),
        "the last box is a valid solid: {}",
        replies[0]
    );
    assert!(
        elapsed < Duration::from_secs(120),
        "answered in {elapsed:?}"
    );

    // The same size, but the result names an id that never existed: the recipe
    // layer must refuse it with UNKNOWN_REFERENCE instead of building anything.
    let mut ops = Vec::with_capacity(10_000);
    for i in 0..10_000 {
        ops.push(json!({"id": format!("b{i}"), "line": i + 1, "op": "box",
                        "size": [1, 1, 1]}));
    }
    let text = json!({"ops": ops, "result": "missing"}).to_string();
    let line = tool_call(1, "measure", json!({"recipe": text}));
    let (replies, elapsed) = serve(&[line], Duration::from_secs(120));
    assert_eq!(replies.len(), 1);
    let error = check_reply(&replies[0]).expect("an unknown result id is refused");
    assert!(
        error.contains("UNKNOWN_REFERENCE"),
        "the refusal names UNKNOWN_REFERENCE: {error}"
    );
    assert!(elapsed < Duration::from_secs(120), "refused in {elapsed:?}");
}

#[test]
fn a_hung_up_client_leaves_no_server_behind() {
    // Closing stdin without reading is how an editor closes the panel. The
    // server reads EOF, exits 0 and writes nothing.
    let mut child = Command::new(env!("CARGO_BIN_EXE_kern-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server starts");
    drop(child.stdin.take());
    let status = child.wait().expect("the server exits on EOF");
    assert!(status.success(), "exit on EOF is a success: {status}");
}
