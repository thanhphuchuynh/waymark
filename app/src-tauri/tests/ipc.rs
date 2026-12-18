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

#[test]
fn commands_accept_camel_case_args() {
    let dir = tempfile::tempdir().unwrap();
    let app = waymark_app_lib::builder(mock_builder(), Some(dir.path().to_path_buf()))
        .build(tauri::generate_context!())
        .unwrap();
    let w = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();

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
