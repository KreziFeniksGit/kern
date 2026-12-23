//! The MCP `export` tool's STL `encoding` argument over the real stdio
//! transport: auto stays ASCII for a small part, ascii and binary can be
//! forced, and the argument is refused where it does not apply.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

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

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        writeln!(
            self.stdin,
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": self.next,
                "method": method,
                "params": params,
            })
        )
        .expect("writing to the server");
        self.stdin.flush().expect("flushing the server");
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .expect("reading a reply from the server");
        assert!(!line.is_empty(), "the server closed stdout");
        serde_json::from_str(&line).expect("the reply is one JSON line")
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
        })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kern-mcp-mesh-encoding-{}", std::process::id()));
    let dir = dir.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const BOX: &str =
    r#"{"ops": [{"id": "a", "line": 1, "op": "box", "size": [40, 30, 3]}], "result": "a"}"#;

#[test]
fn export_encoding_controls_the_stl_bytes_and_is_refused_elsewhere() {
    let dir = temp_dir("export");
    let mut server = Server::start();

    let listed = server.request("tools/list", json!({}));
    let export = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "export")
        .unwrap();
    assert_eq!(
        export["inputSchema"]["properties"]["encoding"]["enum"],
        json!(["auto", "ascii", "binary"])
    );

    let auto = dir.join("auto.stl");
    let reply = server.call(
        "export",
        json!({"recipe": BOX, "out": auto.to_str().unwrap()}),
    );
    assert!(!reply["is_error"].as_bool().unwrap(), "{reply}");
    let answer: Value = serde_json::from_str(reply["text"].as_str().unwrap()).unwrap();
    assert_eq!(answer["format"], "stl");
    assert_eq!(answer["encoding"], "ascii");
    assert!(std::fs::read(&auto).unwrap().starts_with(b"solid kern\n"));

    let binary = dir.join("binary.stl");
    let reply = server.call(
        "export",
        json!({"recipe": BOX, "out": binary.to_str().unwrap(), "encoding": "binary"}),
    );
    assert!(!reply["is_error"].as_bool().unwrap(), "{reply}");
    let answer: Value = serde_json::from_str(reply["text"].as_str().unwrap()).unwrap();
    assert_eq!(answer["encoding"], "binary");
    assert_eq!(answer["triangles"], 12);
    let bytes = std::fs::read(&binary).unwrap();
    assert_eq!(bytes.len(), 84 + 50 * 12);
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    assert_eq!(count, 12);

    let ascii = dir.join("ascii.stl");
    let reply = server.call(
        "export",
        json!({"recipe": BOX, "out": ascii.to_str().unwrap(), "encoding": "ascii"}),
    );
    assert!(!reply["is_error"].as_bool().unwrap(), "{reply}");
    assert!(std::fs::read(&ascii).unwrap().starts_with(b"solid kern\n"));

    // Wrong values and wrong formats are clean tool errors, not files.
    for arguments in [
        json!({"recipe": BOX, "out": dir.join("bad.stl").to_str().unwrap(), "encoding": "zip"}),
        json!({"recipe": BOX, "out": dir.join("num.stl").to_str().unwrap(), "encoding": 3}),
        json!({"recipe": BOX, "out": dir.join("bad.3mf").to_str().unwrap(), "encoding": "binary"}),
        json!({"recipe": BOX, "out": dir.join("bad.step").to_str().unwrap(), "encoding": "ascii"}),
    ] {
        let out = PathBuf::from(arguments["out"].as_str().unwrap());
        let reply = server.call("export", arguments);
        assert!(reply["is_error"].as_bool().unwrap(), "{reply}");
        assert!(!out.exists(), "{} must not be written", out.display());
    }

    // 3MF with "auto" is accepted and still writes the package.
    let pkg = dir.join("part.3mf");
    let reply = server.call(
        "export",
        json!({"recipe": BOX, "out": pkg.to_str().unwrap(), "encoding": "auto"}),
    );
    assert!(!reply["is_error"].as_bool().unwrap(), "{reply}");
    let answer: Value = serde_json::from_str(reply["text"].as_str().unwrap()).unwrap();
    assert_eq!(answer["format"], "3mf");
    assert!(answer.get("encoding").is_none(), "{answer}");
    assert_eq!(&std::fs::read(&pkg).unwrap()[..4], b"PK\x03\x04");
}
