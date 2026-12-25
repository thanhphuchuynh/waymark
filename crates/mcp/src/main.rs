//! `waymark-mcp`: MCP server over stdio (newline-delimited JSON-RPC 2.0) for coding agents.
//! Tool calls go to the running Waymark app if there is one, else straight to the vault on disk.
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use waymark_core::{Vault, agent, tools};

fn data_dir() -> PathBuf {
    let args: Vec<String> = std::env::args().collect();
    if let Some(d) = args
        .iter()
        .position(|a| a == "--data-dir")
        .and_then(|i| args.get(i + 1))
    {
        return PathBuf::from(d);
    }
    std::env::var_os("WAYMARK_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(agent::default_data_dir)
}

/// The MCP client's own name from `initialize` (e.g. "Claude Code"); edits are recorded under it.
static CLIENT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn run_tool(dir: &std::path::Path, name: &str, args: &Value) -> Result<String, String> {
    let client = CLIENT.lock().unwrap().clone();
    if let Ok(reply) = agent::call_app(dir, &client, name, args) {
        return reply;
    }
    // No app listening: open the vault ourselves, holding the lock for this one call.
    let _lock = agent::lock_vault_waiting(dir, Duration::from_secs(3))
        .map_err(|e| format!("{e} (try again in a moment)"))?;
    let mut v = Vault::open(dir).map_err(|e| e.to_string())?;
    let out = tools::call_as(&mut v, &client, name, args).map_err(|e| e.to_string());
    v.flush().map_err(|e| e.to_string())?;
    out
}

fn handle(dir: &std::path::Path, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        return Some(
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32600, "message": "invalid request" } }),
        );
    };
    let result = match method {
        "initialize" => {
            if let Some(n) = msg["params"]["clientInfo"]["name"].as_str() {
                *CLIENT.lock().unwrap() = n.trim().chars().take(60).collect();
            }
            json!({
                // Echo a version we speak; otherwise offer our newest and let the client decide.
                "protocolVersion": msg["params"]["protocolVersion"].as_str()
                    .filter(|v| ["2025-06-18", "2025-03-26", "2024-11-05"].contains(v)).unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "waymark", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Waymark is the user's Markdown notes app. Search before creating; notes you change are marked as edited by an agent.",
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::definitions() }),
        "tools/call" => {
            let p = &msg["params"];
            let name = p["name"].as_str().unwrap_or("");
            if !tools::definitions()
                .as_array()
                .expect("list")
                .iter()
                .any(|t| t["name"] == name)
            {
                return Some(
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602, "message": format!("unknown tool {name}") } }),
                );
            }
            let (text, is_error) =
                match run_tool(dir, p["name"].as_str().unwrap_or(""), &p["arguments"]) {
                    Ok(t) => (t, false),
                    Err(e) => (e, true),
                };
            json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
        }
        _ if id.is_none() => return None, // notifications need no reply
        _ => {
            return Some(
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("unknown method {method}") } }),
            );
        }
    };
    id.map(|id| json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn main() {
    let dir = data_dir();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) if msg.is_object() => handle(&dir, &msg),
            Ok(_) => Some(
                json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32600, "message": "invalid request" } }),
            ),
            Err(_) => Some(
                json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "parse error" } }),
            ),
        };
        if let Some(r) = reply {
            let _ = writeln!(out, "{r}");
            let _ = out.flush();
        }
    }
}
