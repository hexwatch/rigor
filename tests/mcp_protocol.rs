//! Talks to the real `rigor` binary over stdio, the way an AI app does.

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

fn session(input: &[String]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rigor"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start rigor");
    {
        let mut stdin = child.stdin.take().unwrap();
        for line in input {
            writeln!(stdin, "{line}").unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).expect("every output line is JSON"))
        .collect()
}

fn req(id: i64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn call(id: i64, tool: &str, args: Value) -> String {
    req(id, "tools/call", json!({"name": tool, "arguments": args}))
}

fn text_of(reply: &Value) -> Value {
    let t = reply["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    serde_json::from_str(t).unwrap_or(Value::String(t.to_string()))
}

#[test]
fn handshake_list_and_call() {
    let replies = session(&[
        req(
            1,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
        ),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        req(2, "tools/list", json!({})),
        call(3, "calculate", json!({"expression": "2^64 + 0.1 + 0.2"})),
        call(
            4,
            "count_text",
            json!({"text": "strawberry", "find": ["r"]}),
        ),
        req(5, "ping", json!({})),
    ]);
    assert_eq!(
        replies.len(),
        5,
        "the notification must not get a reply: {replies:?}"
    );

    let init = &replies[0]["result"];
    assert_eq!(init["protocolVersion"], "2025-06-18");
    assert_eq!(init["serverInfo"]["name"], "rigor");
    assert!(init["capabilities"]["tools"].is_object());

    let list = replies[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(list.len(), 10);
    for t in list {
        assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        assert!(
            t["description"].as_str().unwrap().len() > 80,
            "{}",
            t["name"]
        );
        assert_eq!(t["annotations"]["readOnlyHint"], true);
    }

    assert_eq!(replies[2]["result"]["isError"], false);
    assert_eq!(text_of(&replies[2])["result"], "18446744073709551616.3");
    assert_eq!(text_of(&replies[3])["occurrences"][0]["count"], 3);
    assert_eq!(replies[4]["id"], 5);
    assert_eq!(replies[4]["result"], json!({}));
}

#[test]
fn errors_follow_the_protocol() {
    let replies = session(&[
        "{this is not json".to_string(),
        req(1, "no/such/method", json!({})),
        call(2, "no_such_tool", json!({})),
        call(3, "calculate", json!({"expression": "1/0"})),
        call(4, "calculate", json!({})),
        req(5, "initialize", json!({"protocolVersion": "1999-01-01"})),
    ]);
    assert_eq!(replies.len(), 6);
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[0]["id"], Value::Null);
    assert_eq!(replies[1]["error"]["code"], -32601);
    assert_eq!(replies[2]["error"]["code"], -32602);
    assert_eq!(replies[3]["result"]["isError"], true);
    assert!(text_of(&replies[3])
        .as_str()
        .unwrap()
        .contains("division by zero"));
    assert_eq!(replies[4]["result"]["isError"], true);
    assert_eq!(replies[5]["result"]["protocolVersion"], "2025-06-18");
}

#[test]
fn every_tool_example_succeeds_through_the_server() {
    let tools = rigor::tools::all();
    let input: Vec<String> = tools
        .iter()
        .enumerate()
        .map(|(i, t)| call(i as i64 + 1, t.name, (t.example)()))
        .collect();
    let replies = session(&input);
    assert_eq!(replies.len(), tools.len());
    for (t, r) in tools.iter().zip(&replies) {
        assert_eq!(r["result"]["isError"], false, "{}: {}", t.name, r);
    }
}

#[test]
fn command_line() {
    let out = Command::new(env!("CARGO_BIN_EXE_rigor"))
        .args(["calc", "0.1 + 0.2"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["result"], "0.3");

    let out = Command::new(env!("CARGO_BIN_EXE_rigor"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("rigor "));

    let out = Command::new(env!("CARGO_BIN_EXE_rigor"))
        .arg("examples")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}
