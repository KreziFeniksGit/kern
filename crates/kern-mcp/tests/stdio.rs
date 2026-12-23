//! The real `kern-mcp` server, over the real stdio transport, building a part
//! that is saved in this repository.
//!
//! This is the integration test for the whole loop an assistant runs: start the
//! binary, initialize, list the tools, send a recipe from `examples/parts`, and
//! read the answer. Nothing here calls the kernel directly.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// One request line and one reply line, exactly as MCP stdio does it.
struct Server {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Server {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kern-mcp"))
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

    /// Send one line exactly as given and read the one reply, for messages
    /// that are not a well-formed request.
    fn raw(&mut self, line: &str) -> Value {
        writeln!(self.stdin, "{line}").expect("writing to the server");
        self.stdin.flush().expect("flushing the server");
        let mut reply = String::new();
        self.stdout
            .read_line(&mut reply)
            .expect("reading a reply from the server");
        assert!(!reply.is_empty(), "the server closed stdout after {line}");
        serde_json::from_str(&reply).expect("the reply is one JSON line")
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let reply = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        let content = reply["result"]["content"]
            .as_array()
            .unwrap_or_else(|| panic!("{tool} returned no content: {reply}"));
        let text = content
            .iter()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        json!({
            "is_error": reply["result"]["isError"].as_bool().unwrap_or(false),
            "text": text,
            "content": content,
        })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn the_saved_panel_builds_measures_and_exports_over_stdio() {
    let here = env!("CARGO_MANIFEST_DIR");
    let recipe = std::fs::read_to_string(format!("{here}/../../examples/parts/panel/panel.json"))
        .expect("the saved panel recipe");

    let mut server = Server::start();
    let reply = server.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "kern-mcp test", "version": "1" },
        }),
    );
    assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(reply["result"]["serverInfo"]["name"], "kern");
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let reply = server.request("tools/list", json!({}));
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    for tool in [
        "run_model",
        "inspect",
        "measure",
        "check",
        "render",
        "export",
    ] {
        assert!(names.contains(&tool), "{tool} is missing from {names:?}");
    }

    let built = server.call("run_model", json!({ "recipe": recipe }));
    assert!(!built["is_error"].as_bool().unwrap(), "{built}");
    let answer: Value = serde_json::from_str(built["text"].as_str().unwrap()).unwrap();
    assert_eq!(answer["ok"], true);
    assert_eq!(answer["result"], "panel");
    assert_eq!(answer["solids"], 1);
    assert_eq!(answer["size"], json!([80.0, 60.0, 4.0]));

    let measured = server.call("measure", json!({ "recipe": recipe }));
    assert!(!measured["is_error"].as_bool().unwrap(), "{measured}");
    let answer: Value = serde_json::from_str(measured["text"].as_str().unwrap()).unwrap();
    let volume = answer["volume"].as_f64().unwrap();
    assert!((volume - 15_158.938_070_170_261).abs() < 1e-6, "{volume}");

    let stl = std::env::temp_dir().join(format!("kern_mcp_stdio_{}.stl", std::process::id()));
    let exported = server.call(
        "export",
        json!({ "recipe": recipe, "out": stl.to_string_lossy() }),
    );
    assert!(!exported["is_error"].as_bool().unwrap(), "{exported}");
    let answer: Value = serde_json::from_str(exported["text"].as_str().unwrap()).unwrap();
    assert_eq!(answer["deflection"], 0.05, "the FDM default in mm");
    let written = std::fs::read_to_string(&stl).expect("the exported STL");
    let _ = std::fs::remove_file(&stl);
    assert!(written.starts_with("solid kern\n"), "{}", &written[..20]);
}

fn answer(reply: &Value) -> Value {
    assert!(
        !reply["is_error"].as_bool().unwrap_or(false),
        "unexpected refusal: {reply}"
    );
    serde_json::from_str(reply["text"].as_str().unwrap())
        .unwrap_or_else(|error| panic!("the answer is one JSON line: {error}: {reply}"))
}

#[test]
fn a_bracket_a_flanged_pipe_and_a_gear_build_over_stdio() {
    let folder = std::env::temp_dir().join(format!("kern_mcp_session_{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the session files");

    let mut server = Server::start();
    server.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "kern-mcp bracket session", "version": "1" },
        }),
    );
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    // A bracket: two boxes fused, two mounting holes cut, two corners rounded.
    let bracket = json!({
        "ops": [
            {"id": "base", "op": "box", "size": [60, 40, 8], "line": 1},
            {"id": "wall", "op": "box", "size": [8, 40, 32], "at": [0, 0, 8], "line": 2},
            {"id": "body", "op": "fuse", "base": "base", "tools": ["wall"], "line": 3},
            {"id": "hole_a", "op": "cylinder", "radius": 3, "height": 10,
             "at": [18, 20, -1], "line": 4},
            {"id": "hole_b", "op": "cylinder", "radius": 3, "height": 10,
             "at": [48, 20, -1], "line": 5},
            {"id": "drilled", "op": "cut", "base": "body",
             "tools": ["hole_a", "hole_b"], "line": 6},
            {"id": "bracket", "op": "fillet", "base": "drilled", "radius": 3,
             "edges": [{"near": [60, 0, 4]}, {"near": [60, 40, 4]}], "line": 7}
        ],
        "result": "bracket"
    });
    let built = server.call("run_model", json!({ "recipe": bracket }));
    let built = answer(&built);
    assert_eq!(built["result"], "bracket", "{built}");
    assert_eq!(built["solids"], 1, "{built}");
    let measured = server.call("measure", json!({ "recipe": bracket }));
    let measured = answer(&measured);
    let volume = measured["volume"].as_f64().unwrap();
    let expected = 60.0 * 40.0 * 8.0 + 8.0 * 40.0 * 32.0
        - 2.0 * std::f64::consts::PI * 9.0 * 8.0
        - 2.0 * (9.0 - 9.0 * std::f64::consts::PI / 4.0) * 8.0;
    assert!(
        (volume - expected).abs() < 1e-6,
        "{volume} against {expected}"
    );

    let png = folder.join("bracket.png");
    let rendered = server.call(
        "render",
        json!({ "recipe": bracket, "out": png.to_string_lossy() }),
    );
    assert!(!rendered["is_error"].as_bool().unwrap(), "{rendered}");
    assert_eq!(rendered["content"][0]["type"], "image");
    assert!(
        std::fs::read(&png)
            .expect("the rendered PNG")
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );

    let bracket_step = folder.join("bracket.step");
    let exported = server.call(
        "export",
        json!({ "recipe": bracket, "out": bracket_step.to_string_lossy() }),
    );
    assert_eq!(answer(&exported)["format"], "step");
    let imported = server.call(
        "import_step",
        json!({ "path": bracket_step.to_string_lossy() }),
    );
    let imported = answer(&imported);
    assert_eq!(imported["solids"], 1, "{imported}");
    assert!(
        (imported["volume"].as_f64().unwrap() - volume).abs() < 1e-6,
        "{imported}"
    );

    // A flanged pipe: ask `inspect` for a point on the flange's top rim, round
    // that rim, fuse the neck, then drill the bore and four bolt holes. This is
    // the inspect -> near -> fillet loop an assistant uses.
    let flange = json!({
        "ops": [{"id": "flange", "op": "cylinder", "radius": 45, "height": 10,
                 "line": 1}],
        "result": "flange"
    });
    let inspected = answer(&server.call("inspect", json!({ "recipe": flange, "what": "edges" })));
    let near = inspected["edge_list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| {
            edge["kind"] == "circle"
                && edge["faces"]
                    .as_array()
                    .is_some_and(|faces| faces.iter().any(|face| face == "flange.side"))
                && edge["faces"]
                    .as_array()
                    .is_some_and(|faces| faces.iter().any(|face| face == "flange.top"))
        })
        .unwrap_or_else(|| panic!("no top rim in {inspected}"))["near"]
        .clone();
    let pipe = json!({
        "ops": [
            {"id": "flange", "op": "cylinder", "radius": 45, "height": 10, "line": 1},
            {"id": "rounded", "op": "fillet", "base": "flange", "radius": 2,
             "edges": [{"near": near}], "line": 2},
            {"id": "neck", "op": "cylinder", "radius": 22, "height": 30,
             "at": [0, 0, 10], "line": 3},
            {"id": "body", "op": "fuse", "base": "rounded", "tools": ["neck"], "line": 4},
            {"id": "bore", "op": "cylinder", "radius": 15, "height": 50,
             "at": [0, 0, -2], "line": 5},
            {"id": "bolt1", "op": "cylinder", "radius": 4, "height": 14,
             "at": [34, 0, -2], "line": 6},
            {"id": "bolt2", "op": "cylinder", "radius": 4, "height": 14,
             "at": [-34, 0, -2], "line": 7},
            {"id": "bolt3", "op": "cylinder", "radius": 4, "height": 14,
             "at": [0, 34, -2], "line": 8},
            {"id": "bolt4", "op": "cylinder", "radius": 4, "height": 14,
             "at": [0, -34, -2], "line": 9},
            {"id": "pipe", "op": "cut", "base": "body",
             "tools": ["bore", "bolt1", "bolt2", "bolt3", "bolt4"], "line": 10}
        ],
        "result": "pipe"
    });
    let built = answer(&server.call("run_model", json!({ "recipe": pipe })));
    assert_eq!(built["result"], "pipe", "{built}");
    let measured = answer(&server.call("measure", json!({ "recipe": pipe })));
    let ring = 2.0
        * std::f64::consts::PI
        * (45.0 * (4.0 - std::f64::consts::PI) - 8.0 * (5.0 / 6.0 - std::f64::consts::PI / 4.0));
    let expected = std::f64::consts::PI * 45.0 * 45.0 * 10.0
        + std::f64::consts::PI * 22.0 * 22.0 * 30.0
        - ring
        - std::f64::consts::PI * 15.0 * 15.0 * 40.0
        - 4.0 * std::f64::consts::PI * 16.0 * 10.0;
    let volume = measured["volume"].as_f64().unwrap();
    assert!(
        (volume - expected).abs() < 1e-6,
        "{volume} against {expected}"
    );
    let pipe_step = folder.join("pipe.step");
    let exported = server.call(
        "export",
        json!({ "recipe": pipe, "out": pipe_step.to_string_lossy() }),
    );
    assert_eq!(answer(&exported)["format"], "step");
    let imported = answer(&server.call(
        "import_step",
        json!({ "path": pipe_step.to_string_lossy() }),
    ));
    assert!(
        (imported["volume"].as_f64().unwrap() - volume).abs() < 1e-6,
        "{imported}"
    );

    // A gear-like part: a 16-tooth star profile extruded, then bored.
    let gear = json!({
        "ops": [
            {"id": "blank", "op": "prism", "vector": [0, 0, 10],
             "polygon": [[24,0,0],[19.6,7.2,0],[12,12,0],[7.2,19.6,0],
                         [0,24,0],[-7.2,19.6,0],[-12,12,0],[-19.6,7.2,0],
                         [-24,0,0],[-19.6,-7.2,0],[-12,-12,0],[-7.2,-19.6,0],
                         [0,-24,0],[7.2,-19.6,0],[12,-12,0],[19.6,-7.2,0]], "line": 1},
            {"id": "bore", "op": "cylinder", "radius": 8, "height": 16,
             "at": [0, 0, -3], "line": 2},
            {"id": "gear", "op": "cut", "base": "blank", "tools": ["bore"], "line": 3}
        ],
        "result": "gear"
    });
    let built = answer(&server.call("run_model", json!({ "recipe": gear })));
    assert_eq!(built["result"], "gear", "{built}");
    let measured = answer(&server.call("measure", json!({ "recipe": gear })));
    let volume = measured["volume"].as_f64().unwrap();
    let expected = 1286.4 * 10.0 - std::f64::consts::PI * 64.0 * 10.0;
    assert!(
        (volume - expected).abs() < 1e-6,
        "{volume} against {expected}"
    );
    let gear_step = folder.join("gear.step");
    let exported = server.call(
        "export",
        json!({ "recipe": gear, "out": gear_step.to_string_lossy() }),
    );
    assert_eq!(answer(&exported)["format"], "step");

    // A bad selector must send the caller back to `inspect`, not just fail.
    let refusal = server.call(
        "run_model",
        json!({
            "recipe": {
                "ops": [
                    {"id": "a", "op": "box", "size": [10, 10, 10], "line": 1},
                    {"id": "f", "op": "fillet", "base": "a", "radius": 1,
                     "edges": [{"near": [500, 500, 500]}], "line": 2}
                ],
                "result": "f"
            }
        }),
    );
    assert!(refusal["is_error"].as_bool().unwrap(), "{refusal}");
    let text = refusal["text"].as_str().unwrap();
    assert!(
        text.contains("inspect") && text.contains("near"),
        "the selector refusal must name inspect and near: {text}"
    );

    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn mcp_replies_warn_when_a_result_has_separate_solids() {
    let mut server = Server::start();
    server.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "kern-mcp solids warning test", "version": "1" },
        }),
    );
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let edge_touching = r#"{"ops": [
        {"id": "a", "op": "box", "size": [10, 10, 10]},
        {"id": "b", "op": "box", "size": [10, 10, 10], "at": [10, 10, 0]},
        {"id": "f", "op": "fuse", "base": "a", "tools": ["b"]}
    ], "result": "f"}"#;

    let built = answer(&server.call("run_model", json!({ "recipe": edge_touching })));
    assert_eq!(built["ok"], true, "{built}");
    assert_eq!(built["solids"], 2, "{built}");
    assert!(
        built["warnings"][0]
            .as_str()
            .unwrap()
            .contains("2 separate solids"),
        "run_model should warn about the two solids: {built}"
    );

    let inspected = answer(&server.call(
        "inspect",
        json!({ "recipe": edge_touching, "what": "summary" }),
    ));
    assert_eq!(inspected["solids"], 2, "{inspected}");
    assert!(
        inspected["warnings"][0]
            .as_str()
            .unwrap()
            .contains("2 separate solids"),
        "inspect should warn about the two solids: {inspected}"
    );

    let checked = answer(&server.call(
        "check",
        json!({
            "recipe": edge_touching,
            "rules": {"rules": [{"type": "valid"}, {"type": "solids", "min": 1}]}
        }),
    ));
    assert_eq!(checked["ok"], true, "{checked}");
    assert!(
        checked["warnings"][0]
            .as_str()
            .unwrap()
            .contains("2 separate solids"),
        "check should warn about the two solids: {checked}"
    );
    assert!(
        checked["summary"]
            .as_str()
            .unwrap()
            .contains("warning: the result has 2 separate solids"),
        "check text summary should carry the warning: {checked}"
    );

    let split_cut = r#"{"ops": [
        {"id": "a", "op": "box", "size": [40, 10, 10]},
        {"id": "c", "op": "box", "size": [2, 12, 12], "at": [19, -1, -1]},
        {"id": "s", "op": "cut", "base": "a", "tools": ["c"]}
    ], "result": "s"}"#;
    let cut = answer(&server.call("run_model", json!({ "recipe": split_cut })));
    assert_eq!(cut["solids"], 2, "{cut}");
    assert!(
        cut["warnings"][0]
            .as_str()
            .unwrap()
            .contains("2 separate solids"),
        "a split cut should also warn: {cut}"
    );

    let one_box = r#"{"result": "a", "ops": [{"id": "a", "op": "box", "size": [10, 10, 10]}]}"#;
    let plain = answer(&server.call("run_model", json!({ "recipe": one_box })));
    assert_eq!(plain["solids"], 1, "{plain}");
    assert!(
        plain.get("warnings").is_none(),
        "a one-solid result should have no warnings key: {plain}"
    );
}

#[test]
fn an_unknown_tool_is_refused_with_the_tool_list() {
    let mut server = Server::start();
    server.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "kern-mcp test", "version": "1" },
        }),
    );
    let reply = server.call("weld", json!({}));
    assert!(reply["is_error"].as_bool().unwrap());
    let text = reply["text"].as_str().unwrap();
    assert!(
        text.contains("run_model") && text.contains("inspect"),
        "{text}"
    );
}

/// Everything a confused client does: malformed lines, a batch, an unknown
/// method, missing and misspelt arguments, recipes that name a shape that does
/// not exist, rules that name a face that does not exist, and then a good call
/// and a two-hundred-operation recipe in the same session. Every one of them
/// must get an answer, the good ones must still work afterwards, and the server
/// must stay up throughout.
#[test]
fn an_adversarial_session_keeps_answering() {
    let mut server = Server::start();
    server.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "kern-mcp adversarial", "version": "1" },
        }),
    );
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let text_of = |reply: &Value| -> String {
        // `Server::call` flattens the answer to `{"text": ..., "content": ...}`;
        // `raw` and `request` hand back the JSON-RPC reply itself.
        if let Some(text) = reply.get("text").and_then(Value::as_str) {
            return text.to_string();
        }
        reply["result"]["content"]
            .as_array()
            .map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|block| block.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    };

    // A line that is not JSON.
    let reply = server.raw("this is not a request");
    assert_eq!(reply["error"]["code"], -32700, "{reply}");

    // A batch, which this server does not implement.
    let reply = server.raw(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#);
    assert_eq!(reply["error"]["code"], -32600, "{reply}");

    // A method that does not exist.
    let reply = server.request("tools/call/nope", json!({}));
    assert_eq!(reply["error"]["code"], -32601, "{reply}");

    // tools/call with no tool name.
    let reply = server.raw(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{}}"#);
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert!(text_of(&reply).contains("run_model"), "{reply}");

    // Arguments that are null, and arguments that are not an object.
    let reply = server.raw(
        r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"measure","arguments":null}}"#,
    );
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert!(text_of(&reply).contains("JSON object"), "{reply}");

    // A recipe given as a number, and no recipe at all.
    let reply = server.call("measure", json!({ "recipe": 42 }));
    assert_eq!(reply["is_error"], true, "{reply}");
    assert!(text_of(&reply).contains("number"), "{reply}");
    let reply = server.call("measure", json!({}));
    assert_eq!(reply["is_error"], true, "{reply}");
    assert!(text_of(&reply).contains("recipe"), "{reply}");

    // A misspelt argument is refused with the tool's own list.
    let reply = server.call(
        "measure",
        json!({ "recipe": r#"{"result":"a","ops":[]}"#, "rules": "{}" }),
    );
    assert_eq!(reply["is_error"], true, "{reply}");
    assert!(text_of(&reply).contains("does not take 'rules'"), "{reply}");

    // A recipe that names an operation that does not exist, and duplicate ids.
    let reply = server.call(
        "measure",
        json!({ "recipe": r#"{"result":"p","ops":[{"id":"p","line":1,"op":"cut","base":"ghost","tools":[]}]}"# }),
    );
    assert_eq!(reply["is_error"], true, "{reply}");
    assert!(text_of(&reply).contains("ghost"), "{reply}");
    let reply = server.call(
        "measure",
        json!({ "recipe": r#"{"result":"a","ops":[{"id":"a","line":1,"op":"box","size":[1,1,1]},{"id":"a","line":2,"op":"box","size":[1,1,1]}]}"# }),
    );
    assert_eq!(reply["is_error"], true, "{reply}");

    // A rule that names a face the part does not have.
    let reply = server.call(
        "check",
        json!({
            "recipe": r#"{"result":"a","ops":[{"id":"a","line":1,"op":"box","size":[2,2,2]}]}"#,
            "rules": {"rules": [{"type": "distance", "from": "face.ghost", "to": "face.ghost", "min": 1}]}
        }),
    );
    assert_eq!(reply["is_error"], true, "{reply}");
    assert!(
        text_of(&reply).contains("no face named 'face.ghost'"),
        "{reply}"
    );

    // After all of that, a good part still builds, measures and checks.
    let box_recipe = r#"{"result":"a","ops":[{"id":"a","line":1,"op":"box","size":[2,2,2]}]}"#;
    let measured = answer(&server.call("measure", json!({ "recipe": box_recipe })));
    assert!(
        (measured["volume"].as_f64().unwrap() - 8.0).abs() < 1e-9,
        "{measured}"
    );
    let checked = answer(&server.call(
        "check",
        json!({ "recipe": box_recipe, "rules": {"rules": [{"type": "valid"}, {"type": "solids", "count": 1}]} }),
    ));
    assert_eq!(checked["checks"]["passed"], 2, "{checked}");
    assert!(
        (checked["volume"].as_f64().unwrap() - 8.0).abs() < 1e-9,
        "{checked}"
    );

    // Two hundred operations in one recipe, in the same session.
    let mut ops = Vec::new();
    for i in 0..200 {
        ops.push(json!({
            "id": format!("b{i}"),
            "line": i + 1,
            "op": "box",
            "size": [10, 10, 10],
            "at": [10.0 * i as f64, 0.0, 0.0],
        }));
    }
    let long = json!({ "result": "b199", "ops": ops }).to_string();
    let measured = answer(&server.call("measure", json!({ "recipe": long })));
    assert!(
        (measured["volume"].as_f64().unwrap() - 1000.0).abs() < 1e-9,
        "{measured}"
    );
    let checked = answer(&server.call(
        "check",
        json!({ "recipe": long, "rules": {"rules": [{"type": "solids", "count": 1}]} }),
    ));
    assert_eq!(checked["result"], "b199", "{checked}");
    assert_eq!(checked["checks"]["passed"], 1, "{checked}");

    // And the protocol still answers a ping.
    let reply = server.request("ping", json!({}));
    assert_eq!(reply["result"], json!({}), "{reply}");
}
