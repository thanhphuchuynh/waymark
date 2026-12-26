use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn session(data: &std::path::Path, requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_waymark-mcp"))
        .arg("--data-dir")
        .arg(data)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for r in requests {
        writeln!(stdin, "{r}").unwrap();
    }
    drop(stdin); // EOF ends the session
    let out = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    assert!(child.wait().unwrap().success());
    out
}

fn text(r: &Value) -> &str {
    r["result"]["content"][0]["text"].as_str().unwrap()
}

#[test]
fn agent_session_over_stdio() {
    let dir = tempfile::tempdir().unwrap();
    let call = |id: i64, name: &str, args: Value| json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let out = session(
        dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            call(
                3,
                "create_note",
                json!({ "title": "From the agent", "body": "remember to rotate keys", "tags": ["ops"] }),
            ),
            call(4, "search_notes", json!({ "query": "rotate" })),
            call(5, "read_note", json!({ "id": "missing" })),
            json!({ "jsonrpc": "2.0", "id": 6, "method": "no/such" }),
            json!("not even an object"),
        ],
    );
    assert_eq!(out.len(), 7, "the notification gets no reply: {out:#?}");
    assert_eq!(out[0]["id"], 1);
    assert_eq!(out[0]["result"]["serverInfo"]["name"], "waymark");
    assert!(out[0]["result"]["capabilities"]["tools"].is_object());
    assert_eq!(out[1]["result"]["tools"].as_array().unwrap().len(), 11);
    assert!(text(&out[2]).starts_with("Created note"));
    assert!(text(&out[3]).contains("From the agent"));
    assert_eq!(out[4]["result"]["isError"], true);
    assert_eq!(out[5]["error"]["code"], -32601);
    assert_eq!(out[6]["error"]["code"], -32600);

    let v = waymark_core::Vault::open(dir.path()).unwrap();
    assert_eq!(
        v.search("rotate").unwrap().len(),
        1,
        "written to the vault on disk"
    );
}

#[test]
fn a_locked_vault_is_waited_for_then_reported() {
    let dir = tempfile::tempdir().unwrap();
    let _held = waymark_core::agent::lock_vault(dir.path()).unwrap(); // e.g. the app is starting up
    let out = session(
        dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_tags", "arguments": {} } }),
        ],
    );
    assert_eq!(out[0]["result"]["isError"], true);
    assert!(text(&out[0]).contains("in use"), "{}", text(&out[0]));
}

#[test]
fn stale_app_endpoint_falls_back_to_the_vault() {
    let dir = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port(); // closed again at once
    std::fs::write(
        dir.path().join("app-endpoint.json"),
        json!({ "port": port, "token": "t" }).to_string(),
    )
    .unwrap();
    let out = session(
        dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "create_note", "arguments": { "title": "offline" } } }),
        ],
    );
    assert!(
        text(&out[0]).starts_with("Created note"),
        "{}",
        text(&out[0])
    );
}

#[test]
fn unknown_tools_and_protocol_versions_follow_the_spec() {
    let dir = tempfile::tempdir().unwrap();
    let out = session(
        dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "nope", "arguments": {} } }),
        ],
    );
    assert_eq!(
        out[0]["result"]["protocolVersion"], "2025-06-18",
        "unknown versions get the server's own"
    );
    assert_eq!(out[1]["error"]["code"], -32602);
}

#[test]
fn edits_are_recorded_under_the_clients_name() {
    let dir = tempfile::tempdir().unwrap();
    let out = session(
        dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "  Claude Code ", "version": "1" } } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "create_note", "arguments": { "title": "named" } } }),
        ],
    );
    let id = text(&out[1])
        .trim_start_matches("Created note ")
        .to_string();
    let mut v = waymark_core::Vault::open(dir.path()).unwrap();
    assert_eq!(v.agent_edits(&id).unwrap()[0].agent, "Claude Code");
}
