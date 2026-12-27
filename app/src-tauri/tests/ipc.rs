//! Calls commands the way the webview does: JSON args with camelCase keys.
use serde_json::{Value, json};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;

fn invoke(w: &tauri::WebviewWindow<tauri::test::MockRuntime>, cmd: &str, args: Value) -> Value {
    try_invoke(w, cmd, args).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

type App = (
    tauri::App<tauri::test::MockRuntime>,
    tauri::WebviewWindow<tauri::test::MockRuntime>,
);

fn app(dir: &std::path::Path) -> App {
    let app = waymark_app_lib::builder(mock_builder(), Some(dir.to_path_buf()))
        .build(tauri::generate_context!())
        .unwrap();
    let w = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    (app, w)
}

#[test]
fn commands_accept_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());

    let nb = invoke(
        &w,
        "create_notebook",
        json!({ "name": "Work", "parent": null }),
    );
    let m = invoke(&w, "create_note", json!({ "notebookId": nb }));
    let id = m["id"].as_str().unwrap().to_string();
    invoke(
        &w,
        "apply_edit",
        json!({ "id": id, "changes": [{ "from": 0, "to": 0, "insert": "hello 😀" }] }),
    );
    invoke(
        &w,
        "update_meta",
        json!({ "id": id, "patch": { "tags": ["rust"], "status": "active", "notebookId": nb } }),
    );
    let n = invoke(&w, "note", json!({ "id": id }));
    assert_eq!(n["body"], "hello 😀");
    assert_eq!(n["meta"]["status"], "active");
    let found = invoke(&w, "search", json!({ "query": "hel tag:rust" }));
    assert_eq!(found.as_array().unwrap().len(), 1);
    let listed = invoke(
        &w,
        "list_notes",
        json!({ "filter": { "notebookId": nb, "trashed": false } }),
    );
    assert_eq!(listed.as_array().unwrap().len(), 1);
}

#[test]
fn exit_writes_edits_still_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let (app, w) = app(dir.path());
    let id = invoke(&w, "create_note", json!({ "notebookId": null }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    invoke(
        &w,
        "apply_edit",
        json!({ "id": id, "changes": [{ "from": 0, "to": 0, "insert": "typed then ⌘Q" }] }),
    );
    waymark_app_lib::on_exit(app.handle());
    std::mem::forget(app); // a quit does not run destructors
    let mut v = waymark_core::Vault::open(dir.path()).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "typed then ⌘Q");
}

fn try_invoke(
    w: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    args: Value,
) -> Result<Value, String> {
    let req = InvokeRequest {
        cmd: cmd.into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: tauri::ipc::InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(w, req)
        .map(|b| b.deserialize::<Value>().unwrap())
        .map_err(|e| format!("{e:?}"))
}

#[test]
fn two_devices_sync_through_a_shared_folder() {
    let (da, db, shared) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let folder = shared.path().to_str().unwrap();
    let (_a, wa) = app(da.path());
    let (_b, wb) = app(db.path());

    assert_eq!(
        invoke(&wa, "sync_inspect", json!({ "folder": folder })),
        json!(false)
    );
    assert!(
        try_invoke(
            &wa,
            "sync_setup",
            json!({ "folder": folder, "passphrase": "short" })
        )
        .is_err(),
        "8+ chars"
    );
    let rk = invoke(
        &wa,
        "sync_setup",
        json!({ "folder": folder, "passphrase": "correct horse" }),
    );
    assert!(rk.as_str().unwrap().contains('-'));
    let id = invoke(&wa, "create_note", json!({ "notebookId": null }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    invoke(&wa, "set_title", json!({ "id": id, "title": "From A" }));
    invoke(&wa, "sync_now", json!({}));
    assert_eq!(invoke(&wa, "sync_status", json!({}))["folder"], folder);

    assert_eq!(
        invoke(&wb, "sync_inspect", json!({ "folder": folder })),
        json!(true)
    );
    assert!(
        try_invoke(
            &wb,
            "sync_unlock",
            json!({ "folder": folder, "secret": "wrong pass" })
        )
        .is_err()
    );
    invoke(
        &wb,
        "sync_unlock",
        json!({ "folder": folder, "secret": rk }),
    );
    invoke(
        &wb,
        "sync_unlock",
        json!({ "folder": folder, "secret": "correct horse" }),
    ); // passphrase works too
    assert_eq!(
        invoke(&wb, "sync_now", json!({}))["received"],
        0,
        "unlocking already synced"
    );
    let notes = invoke(&wb, "list_notes", json!({ "filter": { "trashed": false } }));
    assert_eq!(notes[0]["meta"]["title"], "From A");
    assert_eq!(invoke(&wb, "sync_status", json!({}))["locked"], false);

    let devices = invoke(&wb, "sync_devices", json!({}));
    assert_eq!(devices.as_array().unwrap().len(), 2, "{devices}");
    assert!(
        devices[0]["name"]
            .as_str()
            .is_some_and(|n| !n.starts_with("Waymark on")),
        "the computer's own name: {devices}"
    );
    let other = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["thisDevice"] == false)
        .unwrap()["id"]
        .clone();
    invoke(&wb, "sync_forget_device", json!({ "id": other }));
    assert_eq!(
        invoke(&wb, "sync_devices", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn pasted_image_bytes_are_stored_and_served() {
    let dir = tempfile::tempdir().unwrap();
    let (app, w) = app(dir.path());
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7u8; 32]].concat();
    let note = invoke(&w, "create_note", json!({ "notebookId": null }));
    let mut headers = tauri::http::HeaderMap::new();
    headers.insert("note-id", note["id"].as_str().unwrap().parse().unwrap());
    let req = InvokeRequest {
        cmd: "add_image".into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: tauri::ipc::InvokeBody::Raw(png.clone()),
        headers,
        invoke_key: INVOKE_KEY.to_string(),
    };
    let hash: String = get_ipc_response(&w, req).unwrap().deserialize().unwrap();
    let ok = waymark_app_lib::serve_image(app.handle(), &format!("/{hash}"));
    assert_eq!(ok.status(), 200);
    assert_eq!(ok.headers()["content-type"], "image/png");
    assert_eq!(ok.body(), &png);
    assert_eq!(
        waymark_app_lib::serve_image(app.handle(), "/../../secret").status(),
        404
    );
}

#[test]
fn agents_reach_the_running_app_and_need_its_token() {
    use std::io::{BufRead, BufReader, Write};
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let reply = waymark_core::agent::call_app(
        dir.path(),
        "test-agent",
        "create_note",
        &json!({ "title": "via app" }),
    )
    .expect("app listening");
    assert!(reply.unwrap().starts_with("Created note"));
    let notes = invoke(&w, "list_notes", json!({ "filter": { "trashed": false } }));
    assert_eq!(notes[0]["meta"]["title"], "via app");
    assert_eq!(notes[0]["meta"]["agent"], true);
    assert!(
        waymark_core::agent::lock_vault(dir.path()).is_err(),
        "the app holds the vault lock"
    );

    let ep: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("app-endpoint.json")).unwrap())
            .unwrap();
    let s =
        std::net::TcpStream::connect(("127.0.0.1", ep["port"].as_u64().unwrap() as u16)).unwrap();
    writeln!(
        &s,
        "{}",
        json!({ "token": "guess", "tool": "list_tags", "args": {} })
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(&s).read_line(&mut line).unwrap();
    assert!(line.contains("bad token"), "{line}");
}

#[test]
fn export_writes_markdown_and_mirror_follows_edits() {
    let (dir, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (_app, w) = app(dir.path());
    let id = invoke(&w, "create_note", json!({ "notebookId": null }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    invoke(&w, "set_title", json!({ "id": id, "title": "Hello" }));
    let r = invoke(
        &w,
        "export_markdown",
        json!({ "folder": out.path(), "mirror": true }),
    );
    assert_eq!(r["written"], 1);
    assert!(out.path().join("Hello.md").exists());
    assert_eq!(
        invoke(&w, "export_status", json!({}))["mirror"],
        out.path().to_string_lossy().as_ref()
    );

    invoke(&w, "set_title", json!({ "id": id, "title": "Renamed" }));
    waymark_app_lib::export::tick_now(&_app.handle().clone()); // what the background loop does after edits settle
    assert!(out.path().join("Renamed.md").exists() && !out.path().join("Hello.md").exists());
}

#[test]
fn setup_refuses_a_folder_with_waymark_data_whose_vault_file_isnt_downloaded() {
    let (dir, shared) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::create_dir_all(shared.path().join("devices/abc")).unwrap();
    std::fs::write(shared.path().join(".vault.json.icloud"), b"placeholder").unwrap();
    let (_app, w) = app(dir.path());
    let r = try_invoke(
        &w,
        "sync_setup",
        json!({ "folder": shared.path(), "passphrase": "long enough" }),
    );
    assert!(r.unwrap_err().contains("already holds Waymark"));
    assert!(!shared.path().join("vault.json").exists());
}

#[cfg(unix)]
#[test]
fn a_failing_autosave_is_reported_not_swallowed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (app, w) = app(dir.path());
    let id = invoke(&w, "create_note", json!({ "notebookId": null }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let notes = dir.path().join("notes");
    std::fs::set_permissions(&notes, std::fs::Permissions::from_mode(0o500)).unwrap();
    invoke(
        &w,
        "apply_edit",
        json!({ "id": id, "changes": [{ "from": 0, "to": 0, "insert": "hi" }] }),
    );
    waymark_app_lib::autosave(&app.handle().clone());
    let err = invoke(&w, "save_status", json!({}));
    std::fs::set_permissions(&notes, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(err.as_str().is_some_and(|e| !e.is_empty()), "{err}");
    waymark_app_lib::autosave(&app.handle().clone());
    assert_eq!(
        invoke(&w, "save_status", json!({})),
        Value::Null,
        "cleared once saving works again"
    );
}

#[test]
fn only_agent_writes_tell_the_ui_to_refresh() {
    use tauri::Listener;
    let dir = tempfile::tempdir().unwrap();
    let (app, _w) = app(dir.path());
    let n = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = n.clone();
    app.listen_any("waymark://synced", move |_| {
        c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    tauri::Emitter::emit(&app, "waymark://synced", ()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(
        n.swap(0, std::sync::atomic::Ordering::SeqCst),
        1,
        "listener works"
    );
    let call = |tool: &str, args: Value| {
        waymark_core::agent::call_app(dir.path(), "test-agent", tool, &args)
            .unwrap()
            .unwrap()
    };
    call("search_notes", json!({ "query": "x" }));
    call("list_tags", json!({}));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(
        n.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "reads change nothing"
    );
    call("create_note", json!({ "title": "t" }));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn unreadable_notes_are_reported_to_the_ui() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("notes")).unwrap();
    std::fs::write(dir.path().join("notes/0198-bad.loro"), b"garbage").unwrap();
    let (_app, w) = app(dir.path());
    assert_eq!(invoke(&w, "vault_problems", json!({})), json!(["0198-bad"]));
}

#[test]
fn in_this_app_the_users_own_edit_clears_the_agent_dot() {
    // The Tauri app has no Keep / Undo review yet, so editing a note accepts the agent's change.
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let id = |r: Result<String, String>| r.unwrap().trim_start_matches("Created note ").to_string();
    let a = id(waymark_core::agent::call_app(
        dir.path(),
        "test-agent",
        "create_note",
        &json!({ "title": "a" }),
    )
    .unwrap());
    let b = id(waymark_core::agent::call_app(
        dir.path(),
        "test-agent",
        "create_note",
        &json!({ "title": "b" }),
    )
    .unwrap());
    let c = id(waymark_core::agent::call_app(
        dir.path(),
        "test-agent",
        "create_note",
        &json!({ "title": "c" }),
    )
    .unwrap());
    let e = invoke(
        &w,
        "apply_edit",
        json!({ "id": a, "changes": [{ "from": 0, "to": 0, "insert": "x" }] }),
    );
    assert_eq!(e["meta"]["agent"], false);
    assert_eq!(
        invoke(&w, "set_title", json!({ "id": b, "title": "B" }))["agent"],
        false
    );
    assert_eq!(
        invoke(
            &w,
            "update_meta",
            json!({ "id": c, "patch": { "pinned": true } })
        )["agent"],
        false
    );
}

#[test]
fn server_commands_accept_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let url = "http://127.0.0.1:9";
    // Each error comes from the runtime, before any network call: the args arrived.
    let fails = |cmd: &str, args: Value, with: &str| {
        let e = try_invoke(&w, cmd, args).unwrap_err();
        assert!(e.contains(with), "{cmd}: {e}");
    };
    let short = "use a password of at least 12 characters";
    fails(
        "server_sign_in",
        json!({ "url": url, "user": "a", "password": "short", "setupCode": "c" }),
        short,
    );
    fails(
        "server_change_password",
        json!({ "old": "o", "new": "short", "signOutOthers": true }),
        short,
    );
    fails(
        "server_reset_password",
        json!({ "url": url, "user": "a", "recoveryKey": "k", "new": "short", "code": null }),
        short,
    );
    let signed_out = "not signed in to a Waymark server";
    fails("server_devices", json!({}), signed_out);
    fails("server_revoke_device", json!({ "id": "x" }), signed_out);
}

#[test]
fn reminder_commands_accept_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let m = invoke(&w, "create_note", json!({ "notebookId": null }));
    let id = m["id"].as_str().unwrap();
    let m = invoke(
        &w,
        "set_reminder",
        json!({ "id": id, "at": "2099-01-01T09:00", "zone": "UTC", "repeat": "weekly", "message": "hi" }),
    );
    assert_eq!(m["reminder"]["repeat"], "weekly");
    let key = format!(
        "{}/2099-01-01T09:00",
        m["reminder"]["gen"].as_str().unwrap()
    );
    invoke(
        &w,
        "snooze_reminder",
        json!({ "id": id, "until": 4_070_908_800_000_i64 }),
    );
    invoke(&w, "mark_reminder_done", json!({ "id": id, "key": key }));
    let m = invoke(&w, "clear_reminder", json!({ "id": id }));
    assert!(m["reminder"].is_null());
    let m = invoke(
        &w,
        "set_due",
        json!({ "id": id, "due": "2099-01-01", "remind": true }),
    );
    assert_eq!(m["due"], "2099-01-01");
    assert_eq!(m["reminder"]["at"], "2099-01-01T09:00");
    let m = invoke(
        &w,
        "set_due",
        json!({ "id": id, "due": null, "remind": null }),
    );
    assert!(m["due"].is_null() && m["reminder"].is_null());
}

/// The image bytes are the request body, so the note they go into travels as a header:
/// without it a locked note's image could be written plain.
#[test]
fn a_locked_notes_image_is_only_written_sealed() {
    let dir = tempfile::tempdir().unwrap();
    let (app, w) = app(dir.path());
    let id = invoke(&w, "create_note", json!({ "notebookId": null }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    invoke(
        &w,
        "set_up_lock",
        json!({ "password": "password1", "hint": null, "vaultRecoveryKey": null }),
    );
    invoke(&w, "lock_note", json!({ "id": id }));
    let png = b"\x89PNG\r\n\x1a\nsecret pixels".to_vec();
    let add = |headers: &[(&'static str, &str)], bytes: Vec<u8>| {
        let mut map = tauri::http::HeaderMap::new();
        for (name, value) in headers {
            map.insert(*name, value.parse().unwrap());
        }
        get_ipc_response(
            &w,
            InvokeRequest {
                cmd: "add_image".into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: tauri::ipc::InvokeBody::Raw(bytes),
                headers: map,
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
    };
    assert!(add(&[], png.clone()).is_err(), "no note named");
    assert!(add(&[("note-id", &id)], b"not an image".to_vec()).is_err());
    let hash = add(&[("note-id", &id)], png)
        .unwrap()
        .deserialize::<String>()
        .unwrap();
    assert!(!dir.path().join(format!("images/{hash}.png")).exists());

    let served = waymark_app_lib::serve_image(app.handle(), &hash);
    assert_eq!(served.status(), 200);
    // The webview must not keep a copy of what was opened from a sealed file.
    assert_eq!(served.headers()["cache-control"], "no-store");
    invoke(&w, "lock_now", json!({}));
    assert_eq!(
        waymark_app_lib::serve_image(app.handle(), &hash).status(),
        404
    );
}

#[test]
fn link_and_history_commands_take_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let agent = |tool: &str, args: Value| {
        waymark_core::agent::call_app(dir.path(), "test-agent", tool, &args)
            .unwrap()
            .unwrap()
    };
    let note = |id: &str| invoke(&w, "note", json!({ "id": id }));
    let target = invoke(&w, "create_note", json!({ "notebookId": null }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    invoke(&w, "set_title", json!({ "id": target, "title": "Target" }));
    let src = agent("create_note", json!({ "title": "Source" }))
        .trim_start_matches("Created note ")
        .to_string();
    agent("update_note", json!({ "id": src, "body": "see Target" }));

    let found = invoke(&w, "unlinked_mentions", json!({ "id": target }));
    assert_eq!(found[0]["id"], src.as_str());
    assert_eq!(found[0]["notebookId"], Value::Null);
    assert!(found[0]["updatedAt"].is_i64(), "{found}");
    assert_eq!(note(&src)["meta"]["agent"], true);
    let linked = invoke(&w, "link_mention", json!({ "src": src, "target": target }));
    assert_eq!(linked, true);
    assert_eq!(note(&src)["meta"]["agent"], false, "linking accepts");
    let found = invoke(&w, "backlinks", json!({ "id": target }));
    assert_eq!(found[0]["hit"], "Target");

    agent(
        "update_note",
        json!({ "id": src, "append": "by the agent" }),
    );
    let all = invoke(&w, "history", json!({ "id": src, "before": null }));
    let older = all[1]["version"].clone();
    let args = json!({ "id": src, "version": older });
    let text = invoke(&w, "version_text", args.clone());
    let changes = invoke(&w, "version_changes", args.clone());
    assert!(
        changes
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["kind"] == "added"),
        "{changes}"
    );
    assert_eq!(note(&src)["meta"]["agent"], true);
    let m = invoke(&w, "restore_version", args);
    assert_eq!(m["agent"], false, "restoring accepts");
    assert_eq!(note(&src)["body"], text);
}

#[test]
fn rename_commands_take_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let agent = |tool: &str, args: Value| {
        waymark_core::agent::call_app(dir.path(), "test-agent", tool, &args)
            .unwrap()
            .unwrap()
    };
    let note = |id: &str| invoke(&w, "note", json!({ "id": id }));
    let title = |id: &str, t: &str| invoke(&w, "set_title", json!({ "id": id, "title": t }));
    let id = invoke(&w, "create_note", json!({ "notebookId": null }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    title(&id, "Old");
    let src = agent("create_note", json!({ "title": "Source" }))
        .trim_start_matches("Created note ")
        .to_string();
    agent(
        "update_note",
        json!({ "id": src, "body": "see [[old]] and [[Old]]" }),
    );
    title(&id, "New");

    assert_eq!(invoke(&w, "on_rename", json!({})), "ask");
    let old = json!({ "id": id, "oldTitle": "Old" });
    let asked = invoke(&w, "renamed", old.clone());
    assert_eq!(asked, json!({ "ask": 1, "edits": [] }));
    let edits = invoke(&w, "rename_links", old.clone());
    assert_eq!(edits[0]["id"], src.as_str());
    assert_eq!(edits[0]["title"], "New");
    assert_eq!(
        edits[0]["undo"][1],
        json!({ "from": 18, "to": 21, "insert": "Old" })
    );
    assert_eq!(note(&src)["body"], "see [[New]] and [[New]]");
    assert_eq!(note(&src)["meta"]["agent"], true, "nobody looked at it");

    let undone = invoke(&w, "undo_rename_links", json!({ "edits": edits }));
    assert_eq!(undone, json!([src]));
    assert_eq!(note(&src)["body"], "see [[old]] and [[Old]]");
    assert_eq!(note(&src)["meta"]["agent"], true, "nor at this");

    // A link can't hold this title.
    title(&id, "a ]] b");
    assert_eq!(invoke(&w, "renamed", old.clone()), Value::Null);
    title(&id, "New");
    invoke(&w, "set_on_rename", json!({ "on": "always" }));
    assert_eq!(invoke(&w, "on_rename", json!({})), "always");
    let done = invoke(&w, "renamed", old);
    assert_eq!(done["ask"], 0);
    assert_eq!(done["edits"][0]["undo"].as_array().unwrap().len(), 2);
}

#[test]
fn template_commands_take_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let new_note = || {
        invoke(&w, "create_note", json!({ "notebookId": null }))["id"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let id = new_note();
    invoke(&w, "set_title", json!({ "id": id, "title": "Standup" }));
    invoke(
        &w,
        "apply_edit",
        json!({ "id": id, "changes": [{ "from": 0, "to": 0, "insert": "{{date}} {{time}} {{cursor}}." }] }),
    );
    let m = invoke(&w, "set_template", json!({ "id": id, "on": true }));
    assert_eq!(m["template"], true);

    let from = |date: &str, time: &str| {
        let args = json!({ "templateId": id, "title": null, "notebookId": null, "date": date, "time": time });
        try_invoke(&w, "new_from_template", args)
    };
    let made = from("2026-12-25", "09:05").unwrap();
    assert_eq!(made["cursor"], 17);
    assert_eq!(made["created"], true);
    let n = invoke(&w, "note", json!({ "id": made["id"] }));
    assert_eq!(n["body"], "2026-12-25 09:05 .");

    let nb = invoke(
        &w,
        "create_notebook",
        json!({ "name": "Work", "parent": null }),
    );
    let made = invoke(
        &w,
        "new_from_template",
        json!({ "templateId": id, "title": "Monday", "notebookId": nb, "date": "2026-12-25", "time": "09:05" }),
    );
    let n = invoke(&w, "note", json!({ "id": made["id"] }));
    assert_eq!(n["meta"]["title"], "Monday");
    assert_eq!(n["meta"]["notebookId"], nb);
    let made = invoke(
        &w,
        "daily_note",
        json!({ "date": "2026-12-24", "time": "09:05", "notebookId": nb }),
    );
    let n = invoke(&w, "note", json!({ "id": made["id"] }));
    assert_eq!(n["meta"]["notebookId"], nb);

    assert_eq!(invoke(&w, "daily_template", json!({})), Value::Null);
    invoke(&w, "set_daily_template", json!({ "id": id }));
    assert_eq!(invoke(&w, "daily_template", json!({})), id.as_str());
    let daily = |date: &str, time: &str| {
        let args = json!({ "date": date, "time": time, "notebookId": null });
        try_invoke(&w, "daily_note", args)
    };
    for (date, time) in [
        ("yesterday", "09:05"),
        ("2026-02-30", "09:05"),
        ("2026-12-25", "9:05"),
        ("2026-12-25", "25:00"),
        ("2026-12-25", ""),
    ] {
        assert!(daily(date, time).is_err(), "daily_note took {date} {time}");
        assert!(
            from(date, time).is_err(),
            "new_from_template took {date} {time}"
        );
    }
    let first = daily("2026-12-26", "09:05").unwrap();
    let again = daily("2026-12-26", "10:00").unwrap();
    assert_eq!(first["created"], true);
    assert_eq!(again["created"], false);
    assert_eq!(again["cursor"], Value::Null);
    assert_eq!(again["id"], first["id"]);

    invoke(
        &w,
        "set_up_lock",
        json!({ "password": "password1", "hint": null, "vaultRecoveryKey": null }),
    );
    let refused = |cmd: &str, args: Value, why: &str| {
        let e = try_invoke(&w, cmd, args).unwrap_err();
        assert!(e.contains(why), "{cmd}: {e}");
    };
    refused(
        "lock_note",
        json!({ "id": id }),
        "Stop using this note as a template before locking it",
    );

    // A daily template in Trash, then no template, then locked: the setting stays, the daily
    // note is blank, and nothing is made from it or set to it.
    let unusable = |date: &str| {
        assert_eq!(invoke(&w, "daily_template", json!({})), id.as_str());
        let made = daily(date, "09:05").unwrap();
        let n = invoke(&w, "note", json!({ "id": made["id"] }));
        assert_eq!(n["body"], "");
        for e in [
            from("2026-12-25", "09:05"),
            try_invoke(&w, "set_daily_template", json!({ "id": id })),
        ] {
            let e = e.unwrap_err();
            assert!(e.contains("That note isn't a template"), "{e}");
        }
    };
    invoke(&w, "trash_note", json!({ "id": id }));
    unusable("2026-12-27");
    invoke(&w, "restore_note", json!({ "id": id }));
    invoke(&w, "set_template", json!({ "id": id, "on": false }));
    unusable("2026-12-28");
    invoke(&w, "lock_note", json!({ "id": id }));
    unusable("2026-12-29");
    refused(
        "set_template",
        json!({ "id": id, "on": true }),
        "A locked note can't be a template",
    );

    invoke(&w, "set_daily_template", json!({ "id": null }));
    assert_eq!(invoke(&w, "daily_template", json!({})), Value::Null);

    // Like the app's other edits, it accepts an agent's.
    let agents = waymark_core::agent::call_app(
        dir.path(),
        "test-agent",
        "create_note",
        &json!({ "title": "By an agent" }),
    )
    .unwrap()
    .unwrap();
    let agents = agents.trim_start_matches("Created note ");
    let m = invoke(&w, "set_template", json!({ "id": agents, "on": true }));
    assert_eq!(m["agent"], false);
}

/// Ends an app as a quit would, so the next one can take the vault lock.
#[allow(deprecated)] // unmanage: unsafe only while a `State` is borrowed, and none is here
fn close(app: tauri::App<tauri::test::MockRuntime>) {
    use tauri::Manager;
    drop(app.unmanage::<waymark_app_lib::Rt>());
}

fn settings(w: &tauri::WebviewWindow<tauri::test::MockRuntime>) -> Value {
    invoke(w, "settings_get", json!({}))
}

fn set(w: &tauri::WebviewWindow<tauri::test::MockRuntime>, patch: Value) -> Value {
    invoke(w, "settings_set", json!({ "patch": patch }))
}

fn on_disk(dir: &std::path::Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap()
}

fn defaults() -> Value {
    json!({
        "version": 1,
        "editor": { "fontSize": 13, "lineWidth": "wide", "tabSize": 2, "useSpaces": true,
                    "lineNumbers": false, "spellCheck": false, "vim": false },
        "appearance": { "accent": "amber" },
        "layout": { "sidebarWidth": 260, "infoWidth": 232, "split": 0.5,
                    "sidebarHidden": false, "infoHidden": false },
    })
}

const BROKEN: &str = "Waymark couldn't read settings.json, so it uses the default settings. Your file is kept as settings.json.broken.";

#[test]
fn settings_start_at_the_defaults_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let (first, w) = app(dir.path());
    assert_eq!(
        settings(&w),
        json!({ "settings": defaults(), "notice": null })
    );
    assert_eq!(
        set(&w, json!({ "editor": { "fontSize": 15 } })),
        json!(null)
    );
    close(first);
    let (_app, w) = app(dir.path());
    let mut want = defaults();
    want["editor"]["fontSize"] = json!(15);
    assert_eq!(settings(&w), json!({ "settings": want, "notice": null }));
}

#[test]
fn bad_values_fall_back_one_by_one() {
    let read = |file: &str| {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), file).unwrap();
        let (app, w) = app(dir.path());
        let got = settings(&w);
        assert_eq!(got["notice"], json!(null));
        (dir, app, w, got["settings"].clone())
    };
    let (dir, _app, w, got) = read(
        r#"{"version":1,"editor":{"fontSize":"big","tabSize":3,"vim":true,"mine":7},"layout":[],"appearance":{"accent":"pink"},"extra":{"keep":1}}"#,
    );
    let mut want = defaults();
    want["editor"]["vim"] = json!(true);
    want["editor"]["mine"] = json!(7);
    want["extra"] = json!({ "keep": 1 });
    assert_eq!(got, want);
    set(&w, json!({ "editor": { "lineNumbers": true } }));
    assert_eq!(on_disk(dir.path())["extra"], json!({ "keep": 1 }));
    assert_eq!(on_disk(dir.path())["editor"]["mine"], 7);
    for size in ["24", "13.5"] {
        let (.., got) = read(&format!(
            r#"{{"editor":{{"fontSize":{size}}},"layout":{{"split":7,"sidebarWidth":9000}}}}"#
        ));
        assert_eq!(got, defaults(), "{size}");
    }
}

#[test]
fn a_broken_settings_file_is_set_aside() {
    for broken in [&b"{\"editor\":"[..], b"[1]", b"{\"a\":\"\xff\"}"] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), broken).unwrap();
        let (_app, w) = app(dir.path());
        assert_eq!(
            settings(&w),
            json!({ "settings": defaults(), "notice": BROKEN })
        );
        let kept = std::fs::read(dir.path().join("settings.json.broken")).unwrap();
        assert_eq!(kept, broken);
        assert_eq!(settings(&w)["notice"], json!(null));
    }
}

#[test]
fn a_file_saved_by_notepad_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = "\u{feff}{\"editor\":{\"vim\":true}}";
    std::fs::write(dir.path().join("settings.json"), file).unwrap();
    let (_app, w) = app(dir.path());
    let got = settings(&w);
    assert_eq!(got["settings"]["editor"]["vim"], true);
    assert_eq!(got["notice"], json!(null));
}

#[test]
fn an_edit_made_while_waymark_is_open_survives() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    let file = dir.path().join("settings.json");
    std::fs::write(&file, r#"{"editor":{"tabSize":4}}"#).unwrap();
    set(&w, json!({ "editor": { "fontSize": 15 } }));
    let editor = on_disk(dir.path())["editor"].clone();
    assert_eq!(
        (&editor["tabSize"], &editor["fontSize"]),
        (&json!(4), &json!(15))
    );
    std::fs::write(&file, r#"{"editor":"#).unwrap();
    assert_eq!(set(&w, json!({ "editor": { "fontSize": 16 } })), BROKEN);
    let editor = on_disk(dir.path())["editor"].clone();
    assert_eq!(
        (&editor["tabSize"], &editor["fontSize"]),
        (&json!(4), &json!(16))
    );
    assert_eq!(settings(&w)["notice"], json!(null));
}

#[test]
fn settings_that_cannot_be_written_say_so() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    set(&w, json!({ "editor": { "fontSize": 15 } }));
    let before = std::fs::read(dir.path().join("settings.json")).unwrap();
    std::fs::create_dir(dir.path().join("settings.json.tmp")).unwrap();
    let patch = json!({ "patch": { "editor": { "fontSize": 16 } } });
    assert!(try_invoke(&w, "settings_set", patch).is_err());
    assert_eq!(
        std::fs::read(dir.path().join("settings.json")).unwrap(),
        before
    );
}

#[test]
fn a_settings_file_that_cannot_be_read_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::create_dir(&file).unwrap();
    let (_app, w) = app(dir.path());
    let got = settings(&w);
    assert_eq!(got["settings"], defaults());
    let notice = got["notice"].as_str().unwrap_or_default();
    let why = notice
        .strip_prefix("Waymark couldn't read settings.json, so it uses the default settings: ")
        .and_then(|w| w.strip_suffix('.')); // another notice may follow it
    assert!(why.is_some_and(|w| !w.is_empty()), "{got}");
    let patch = json!({ "patch": { "editor": { "vim": true } } });
    assert!(try_invoke(&w, "settings_set", patch).is_err());
    assert!(file.is_dir());
    assert!(!dir.path().join("settings.json.broken").exists());
}

#[test]
fn a_read_only_settings_file_is_not_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, "{}").unwrap();
    let mut perms = std::fs::metadata(&file).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&file, perms).unwrap();
    let (_app, w) = app(dir.path());
    let patch = json!({ "patch": { "editor": { "vim": true } } });
    assert!(try_invoke(&w, "settings_set", patch).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"{}");
}

#[cfg(unix)]
#[test]
fn a_symlinked_settings_file_stays_a_link() {
    let (dir, dotfiles) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (real, file) = (
        dotfiles.path().join("w.json"),
        dir.path().join("settings.json"),
    );
    std::fs::write(&real, "{}").unwrap();
    std::os::unix::fs::symlink(&real, &file).unwrap();
    let (_app, w) = app(dir.path());
    set(&w, json!({ "editor": { "vim": true } }));
    assert!(file.is_symlink());
    assert_eq!(on_disk(dir.path())["editor"]["vim"], true);
    // Half a file, through the link: kept aside, and the link is still there.
    std::fs::write(&real, "{").unwrap();
    assert_eq!(set(&w, json!({ "editor": { "vim": false } })), BROKEN);
    assert!(file.is_symlink());
    assert_eq!(
        std::fs::read(dir.path().join("settings.json.broken")).unwrap(),
        b"{"
    );
    let written: Value = serde_json::from_slice(&std::fs::read(&real).unwrap()).unwrap();
    assert_eq!(written["editor"]["vim"], false);
}

#[test]
fn agent_status_reports_the_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());
    assert_eq!(
        invoke(&w, "agent_status", json!({})),
        json!({ "running": true })
    );
}

#[test]
fn closing_asks_about_a_recovery_key_before_it_ends_anything() {
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};
    use tauri::Listener;
    let dir = tempfile::tempdir().unwrap();
    let (app, w) = app(dir.path());
    // F5, Ctrl+R and Ctrl+P are the web view's own on Windows: a reload would lose the key too.
    assert!(!app.config().app.windows[0].browser_accelerator_keys);

    // The webview answers that all typing is saved.
    let steps = Arc::new(Mutex::new(Vec::<String>::new()));
    let (webview, seen) = (w.clone(), steps.clone());
    app.listen_any("waymark://quit", move |_| {
        seen.lock().unwrap().push("saving".into());
        invoke(&webview, "quit_ready", json!({ "lost": null }));
    });
    let close = |answer: bool| {
        steps.lock().unwrap().clear();
        let may = waymark_app_lib::may_close(app.handle(), |_, text, button| {
            steps.lock().unwrap().push(format!("{text} {button}"));
            answer
        });
        (may, steps.lock().unwrap().clone())
    };
    let question =
        "Your recovery key is still on the screen. Close Waymark without saving it? Close";

    assert_eq!(close(false), (true, vec!["saving".into()]));
    invoke(&w, "recovery_key_shown", json!({ "on": true }));
    // Saving ends the sync round that may be bringing the key, so it must not have begun.
    assert_eq!(close(false), (false, vec![question.into()]));
    // Cancelled while the key is on its way: it still comes, and the new folder is in use.
    let folder = tempfile::tempdir().unwrap();
    let to = json!({ "folder": folder.path(), "passphrase": "correct horse" });
    assert!(invoke(&w, "sync_setup", to).as_str().unwrap().len() > 20);
    invoke(&w, "sync_now", json!({}));
    assert_eq!(
        invoke(&w, "sync_status", json!({}))["folder"],
        json!(folder.path())
    );
    assert_eq!(close(true), (true, vec![question.into(), "saving".into()]));
    invoke(&w, "recovery_key_shown", json!({ "on": false }));
    assert_eq!(close(false), (true, vec!["saving".into()]));

    // A set-up on a server whose answer never came, with nothing on the screen: this app has no
    // keychain (a data dir), so the key that may still come is only in this run.
    invoke(&w, "sync_disconnect", json!({}));
    let lost = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", lost.local_addr().unwrap());
    // Answers the question before a set-up, and hangs up on the rest.
    std::thread::spawn(move || {
        for c in lost.incoming() {
            let (mut c, mut request) = (c.unwrap(), [0; 4096]);
            let n = c.read(&mut request).unwrap_or(0);
            if request[..n].starts_with(b"GET") {
                let body = r#"{"salt":"00","kdf":{"m_kib":65536,"t":3,"p":1}}"#;
                let len = body.len();
                let _ = write!(
                    c,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n{body}"
                );
            }
        }
    });
    let args = json!({ "url": url, "user": "alice", "password": "correct horse battery",
        "setupCode": "ABCD-EFGH" });
    let e = try_invoke(&w, "server_sign_in", args).unwrap_err();
    assert!(e.contains("its recovery key comes with"), "{e}");
    assert_eq!(invoke(&w, "unsaved_recovery_key", json!({})), json!(null));
    assert_eq!(close(false), (false, vec![question.into()]));
    assert_eq!(close(true), (true, vec![question.into(), "saving".into()]));
    // Not the key that waits: nothing changes.
    invoke(&w, "recovery_key_saved", json!({ "key": "WXYZ" }));
    assert_eq!(close(false), (false, vec![question.into()]));
}

#[test]
fn import_commands_take_camel_case_args() {
    let (dir, notes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (_app, w) = app(dir.path());
    let png = |n: u8| [b"\x89PNG\r\n\x1a\n".as_slice(), &[n; 32]].concat();
    let work = notes.path().join("Work");
    std::fs::create_dir(&work).unwrap();
    std::fs::write(work.join("a.png"), png(1)).unwrap();
    std::fs::write(work.join("b.svg"), "<svg/>").unwrap();
    let plan = work.join("Plan.md");
    std::fs::write(&plan, "---\ntags: [idea]\n---\n![](a.png) ![](b.svg)").unwrap();

    let scan = invoke(&w, "import_folder", json!({ "path": notes.path() }));
    let id = &scan["scanId"];
    let root = &scan["rootName"];
    assert_eq!((&scan["count"], &scan["trashed"]), (&json!(1), &json!(0)));
    assert!(root.as_str().unwrap().starts_with("From "), "{scan}");
    assert_eq!(
        (&scan["version"], &scan["issues"]),
        (&json!(null), &json!([]))
    );
    let found = invoke(&w, "import_preview", json!({ "scanId": id }));
    let counts = ["notes", "notebooks", "tags", "images", "alreadyImported"].map(|k| &found[k]);
    assert_eq!(
        counts,
        [&json!(1), &json!(1), &json!(1), &json!(2), &json!(0)]
    );
    let one = json!({ "scanId": id, "index": 0 });
    assert_eq!(invoke(&w, "import_attachments", one), 2);
    // Only an image of Inkdrop's comes back, as raw bytes.
    let first = json!({ "scanId": id, "index": 0, "attachment": 0 });
    assert_eq!(invoke(&w, "import_image", first), json!([]));

    // The web view drew the SVG.
    let options = json!({ "rootName": root, "keepDates": true, "includeTrashed": false });
    let write =
        json!({ "scanId": id, "index": 0, "options": options.clone(), "images": [null, png(2)] });
    let made = invoke(&w, "import_one", write.clone());
    assert_eq!(
        (&made["kind"], &made["issues"]),
        (&json!("created"), &json!([]))
    );
    let listed = invoke(&w, "list_notes", json!({ "filter": { "trashed": false } }));
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["meta"]["id"], made["noteId"]);
    assert_eq!(listed[0]["meta"]["title"], "Plan");
    assert_eq!(listed[0]["meta"]["tags"], json!(["idea"]));
    let note = invoke(&w, "note", json!({ "id": made["noteId"] }));
    let body = note["body"].as_str().unwrap();
    assert_eq!(body.matches("wm-img://").count(), 2, "{body}");
    assert_eq!(invoke(&w, "import_one", write)["kind"], "alreadyImported");

    let issue = json!({ "noteTitle": "Plan", "message": "Look at it", "noteId": made["noteId"] });
    let log = invoke(&w, "import_log", json!({ "created": 1, "issues": [issue] }));
    let log = invoke(&w, "note", json!({ "id": log["id"] }));
    assert!(log["body"].as_str().unwrap().contains("- Plan: Look at it"));

    // Shown to the person as it is.
    std::fs::write(work.join("Next.md"), "![](a.png)").unwrap();
    let again = invoke(&w, "import_folder", json!({ "path": notes.path() }));
    let next = json!({ "scanId": again["scanId"], "index": 0, "options": options, "images": [] });
    let moved = dir.path().join("moved");
    std::fs::rename(notes.path(), &moved).unwrap();
    let stopped = try_invoke(&w, "import_one", next).unwrap_err();
    std::fs::rename(&moved, notes.path()).unwrap();
    let name = notes.path().file_name().unwrap().to_str().unwrap();
    let why = format!("the folder {name} is no longer there");
    assert_eq!(stopped, format!("String({why:?})"));

    invoke(&w, "import_drop", json!({ "scanId": id }));
    let gone = try_invoke(&w, "import_preview", json!({ "scanId": id })).unwrap_err();
    assert!(gone.contains("no longer open"), "{gone}");
    let files = invoke(&w, "import_files", json!({ "paths": [plan] }));
    assert_eq!(files["count"], 1);

    // No other command reads a file by its path: it takes what the dialog offers, and no more.
    for name in ["B.MD", "c.Markdown", "d.txt"] {
        std::fs::write(work.join(name), "text").unwrap();
        let scan = invoke(&w, "import_files", json!({ "paths": [work.join(name)] }));
        assert_eq!(scan["count"], 1, "{name}");
    }
    for name in ["id_rsa", "notes.pdf", ".md", "x.md.bak"] {
        std::fs::write(work.join(name), "secret").unwrap();
        let paths = json!({ "paths": [plan, work.join(name)] });
        let refused = try_invoke(&w, "import_files", paths).unwrap_err();
        let why = "Only .md, .markdown and .txt files can be imported";
        assert_eq!(refused, format!("String({why:?})"), "{name}");
    }

    // Not sent anywhere: the address isn't on this computer.
    let (user, password) = ("me-7f3a", "hunter2-9c1d");
    let account =
        json!({ "address": "http://example.com:19840", "user": user, "password": password });
    let refused = try_invoke(&w, "import_inkdrop", account).unwrap_err();
    let why = "The address must be on this computer, like http://localhost:19840";
    assert_eq!(refused, format!("String({why:?})"));
}
