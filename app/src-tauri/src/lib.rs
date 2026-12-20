mod commands;
pub mod export;
mod sync;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Builder, Emitter, Manager, RunEvent, Runtime};

/// Held for the app's lifetime: `waymark-mcp` opens the vault itself only when this is free.
struct VaultLock(#[allow(dead_code)] std::fs::File);

/// Writes edits still held in memory. Runs at exit: macOS Quit skips every earlier hook.
pub fn on_exit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(v) = app.try_state::<commands::VaultState>()
        && let Err(e) = v.lock().unwrap_or_else(|p| p.into_inner()).flush()
    {
        eprintln!("waymark: could not save on exit: {e}");
    }
    export::tick_now(app);
}

/// Saves in-memory edits about twice a second (a crash loses at most that much typing),
/// and runs sync when it is due.
fn background<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(500));
            autosave(&app);
            sync::tick(&app);
            export::tick(&app);
        }
    });
}

/// Last autosave error, shown in the status bar until a save succeeds.
#[derive(Default)]
pub struct SaveError(Mutex<Option<String>>);

/// Writes in-memory edits to disk; a failure is kept for the UI instead of being dropped.
pub fn autosave<R: Runtime>(app: &AppHandle<R>) {
    let (Some(v), Some(e)) = (
        app.try_state::<commands::VaultState>(),
        app.try_state::<SaveError>(),
    ) else {
        return;
    };
    let mut v = v.lock().unwrap_or_else(|p| p.into_inner());
    if v.has_unsaved() {
        *e.0.lock().unwrap_or_else(|p| p.into_inner()) = v
            .flush()
            .err()
            .map(|e| format!("Couldn't save your notes: {e}"));
    }
}

/// Note files that couldn't be read when the app opened the vault.
#[tauri::command]
fn vault_problems(v: tauri::State<commands::VaultState>) -> Vec<String> {
    v.lock()
        .map(|v| v.unreadable().to_vec())
        .unwrap_or_default()
}

#[tauri::command]
fn save_status(e: tauri::State<SaveError>) -> Option<String> {
    e.0.lock().ok().and_then(|g| g.clone())
}

/// Answers `wm-img://localhost/<hash>`: images stored in the vault, nothing else.
pub fn serve_image<R: Runtime>(app: &AppHandle<R>, path: &str) -> tauri::http::Response<Vec<u8>> {
    let hash = path.trim_start_matches('/');
    let found = app
        .try_state::<commands::VaultState>()
        .and_then(|v| v.lock().ok()?.image(hash).ok());
    let b = tauri::http::Response::builder();
    match found {
        Some((bytes, mime)) => b
            .status(200)
            .header("content-type", mime)
            .header("cache-control", "max-age=31536000, immutable")
            .body(bytes),
        None => b.status(404).body(vec![]),
    }
    .expect("response")
}

/// Registers every command. The vault is opened at `data_dir`, or in the app data folder.
pub fn builder<R: Runtime>(b: Builder<R>, data_dir: Option<PathBuf>) -> Builder<R> {
    let keychain = data_dir.is_none();
    let dir = data_dir.unwrap_or_else(waymark_core::agent::default_data_dir);
    // Opening the vault happens in plugin setup, during build: after the single-instance plugin
    // (registered first in `run`) has handed a second launch over to the running window.
    let b = b.plugin(
        tauri::plugin::Builder::<R>::new("waymark-vault")
            .setup(move |app, _| {
                // One writer per vault: waymark-mcp holding it mid-call is waited for briefly.
                let lock = waymark_core::agent::lock_vault_waiting(&dir, Duration::from_secs(5))?;
                let vault: commands::VaultState =
                    Arc::new(Mutex::new(waymark_core::Vault::open(&dir)?));
                let (v, handle) = (vault.clone(), app.clone());
                // Agents (waymark-mcp) send tool calls here while the app runs; writes refresh the UI.
                if let Err(e) = waymark_core::agent::serve(&dir, move |agent, tool, args| {
                    let out = waymark_core::tools::call_as(
                        &mut v.lock().unwrap_or_else(|p| p.into_inner()),
                        agent,
                        tool,
                        args,
                    );
                    if !["search_notes", "read_note", "list_notebooks", "list_tags"].contains(&tool)
                    {
                        let _ = handle.emit("waymark://synced", ());
                    }
                    out
                }) {
                    eprintln!("waymark: agent endpoint unavailable: {e}");
                }
                app.manage(vault);
                app.manage(VaultLock(lock));
                app.manage(sync::SyncCtl::load(&dir, keychain));
                app.manage(export::ExportCtl::load(&dir));
                app.manage(SaveError::default());
                Ok(())
            })
            .build(),
    );
    let b = b.setup(move |app| {
        background(app.handle().clone());
        Ok(())
    });
    let b = b.register_uri_scheme_protocol("wm-img", |ctx, req| {
        serve_image(ctx.app_handle(), req.uri().path())
    });
    b.invoke_handler(tauri::generate_handler![
        commands::add_image,
        save_status,
        vault_problems,
        export::export_markdown,
        export::export_status,
        export::export_stop_mirror,
        commands::create_note,
        commands::note,
        commands::apply_edit,
        commands::set_title,
        commands::update_meta,
        commands::trash_note,
        commands::restore_note,
        commands::empty_trash,
        commands::list_notes,
        commands::search,
        commands::notebooks,
        commands::create_notebook,
        commands::rename_notebook,
        commands::move_notebook,
        commands::delete_notebook,
        commands::tags,
        commands::set_tag_color,
        sync::sync_status,
        sync::sync_inspect,
        sync::sync_setup,
        sync::sync_unlock,
        sync::sync_now,
        sync::sync_devices,
        sync::sync_forget_device,
        sync::sync_disconnect,
        sync::change_passphrase,
    ])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // WAYMARK_DATA_DIR points the app at another vault folder (testing, or a second library).
    builder(
        tauri::Builder::default()
            // A second launch focuses the open window instead of fighting over the vault.
            .plugin(tauri_plugin_single_instance::init(|app, _, _| {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }))
            .plugin(tauri_plugin_dialog::init()),
        std::env::var_os("WAYMARK_DATA_DIR").map(PathBuf::from),
    )
    .build(tauri::generate_context!())
    .expect("error while building Waymark")
    .run(|app, e| {
        if let RunEvent::Exit = e {
            on_exit(app);
        }
    });
}
