//! Calls commands the way the webview does: JSON args with camelCase keys.
use serde_json::{Value, json};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;

fn invoke(w: &tauri::WebviewWindow<tauri::test::MockRuntime>, cmd: &str, args: Value) -> Value {
    let req = InvokeRequest {
        cmd: cmd.into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: tauri::ipc::InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(w, req).map(|b| b.deserialize::<Value>().unwrap()).unwrap_or_else(|e| panic!("{cmd}: {e:?}"))
}

type App = (tauri::App<tauri::test::MockRuntime>, tauri::WebviewWindow<tauri::test::MockRuntime>);

fn app(dir: &std::path::Path) -> App {
    let app = waymark_app_lib::builder(mock_builder(), Some(dir.to_path_buf()))
        .build(tauri::generate_context!())
        .unwrap();
    let w = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    (app, w)
}

#[test]
fn commands_accept_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = app(dir.path());

    let nb = invoke(&w, "create_notebook", json!({ "name": "Work", "parent": null }));
    let m = invoke(&w, "create_note", json!({ "notebookId": nb }));
    let id = m["id"].as_str().unwrap().to_string();
    invoke(&w, "apply_edit", json!({ "id": id, "changes": [{ "from": 0, "to": 0, "insert": "hello 😀" }] }));
    invoke(&w, "update_meta", json!({ "id": id, "patch": { "tags": ["rust"], "status": "active", "notebookId": nb } }));
    let n = invoke(&w, "note", json!({ "id": id }));
    assert_eq!(n["body"], "hello 😀");
    assert_eq!(n["meta"]["status"], "active");
    let found = invoke(&w, "search", json!({ "query": "hel tag:rust" }));
    assert_eq!(found.as_array().unwrap().len(), 1);
    let listed = invoke(&w, "list_notes", json!({ "filter": { "notebookId": nb, "trashed": false } }));
    assert_eq!(listed.as_array().unwrap().len(), 1);
}

#[test]
fn exit_writes_edits_still_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let (app, w) = app(dir.path());
    let id = invoke(&w, "create_note", json!({ "notebookId": null }))["id"].as_str().unwrap().to_string();
    invoke(&w, "apply_edit", json!({ "id": id, "changes": [{ "from": 0, "to": 0, "insert": "typed then ⌘Q" }] }));
    waymark_app_lib::on_exit(app.handle());
    std::mem::forget(app); // a quit does not run destructors
    let mut v = waymark_core::Vault::open(dir.path()).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "typed then ⌘Q");
}
