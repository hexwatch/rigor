//! A Model Context Protocol server over stdio: newline-delimited JSON-RPC 2.0.

use crate::tools;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

/// Protocol versions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Rigor computes answers that language models tend to get wrong. \
Prefer it over working things out in your head: `calculate` for arithmetic, `count_text` before \
stating any count or length, `datetime` for the current date, weekdays, time zones and business \
days, `analyze_table` for totals and averages over data, `convert_units` for conversions, \
`regex` to test a pattern before recommending it, `diff_text` to compare texts, `json_query` to \
read values out of JSON, `encode` for hashes and base64, and `random` when a choice must be truly \
random. Quote the exact results.";

pub fn serve() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle_line(&line) {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Handle one line of input; None when nothing should be sent back.
pub fn handle_line(line: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
    };
    if let Value::Array(batch) = &msg {
        let replies: Vec<Value> = batch.iter().filter_map(handle_message).collect();
        return if replies.is_empty() {
            None
        } else {
            Some(Value::Array(replies))
        };
    }
    handle_message(&msg)
}

pub fn handle_message(msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        // A response to us, or something that is not a request at all.
        return match id {
            Some(id) if msg.get("result").is_none() && msg.get("error").is_none() => {
                Some(error(id, -32600, "invalid request: no method"))
            }
            _ => None,
        };
    };
    // Notifications (no id) never get a reply.
    let id = id?;
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_list() })),
        "tools/call" => call_tool(&params),
        "resources/list" => Ok(json!({ "resources": [] })),
        "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, m)) => error(id, code, &m),
    })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn initialize(params: &Value) -> Value {
    let asked = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or("");
    let version = PROTOCOL_VERSIONS
        .iter()
        .find(|v| **v == asked)
        .copied()
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "rigor", "title": "Rigor", "version": crate::VERSION},
        "instructions": INSTRUCTIONS,
    })
}

pub fn tool_list() -> Vec<Value> {
    tools::all()
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.description,
                "inputSchema": (t.schema)(),
                "annotations": {
                    "title": t.title,
                    "readOnlyHint": true,
                    "destructiveHint": false,
                    "idempotentHint": t.name != "random",
                    "openWorldHint": false
                }
            })
        })
        .collect()
}

fn call_tool(params: &Value) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call needs a tool name".to_string()))?;
    if tools::find(name).is_none() {
        return Err((-32602, format!("unknown tool: {name}")));
    }
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    Ok(match tools::call(name, &args) {
        Ok(v) => json!({"content": [{"type": "text", "text": v.to_string()}], "isError": false}),
        Err(e) => {
            json!({"content": [{"type": "text", "text": format!("Error: {e}")}], "isError": true})
        }
    })
}
