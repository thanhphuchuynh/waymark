mod commands;
pub mod export;
mod sync;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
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
    // One writer per vault: a second Waymark (or waymark-mcp mid-call) holding it is waited for briefly.
    let lock = waymark_core::agent::lock_vault_waiting(&dir, Duration::from_secs(5))
        .expect("another Waymark window is already using this vault");
    let vault: commands::VaultState = Arc::new(Mutex::new(
        waymark_core::Vault::open(&dir).expect("open vault"),
    ));
    let notify: Arc<OnceLock<AppHandle<R>>> = Arc::default();
    let (v, n) = (vault.clone(), notify.clone());
    // Agents (waymark-mcp) send tool calls here while the app runs; the UI is told to refresh.
    if let Err(e) = waymark_core::agent::serve(&dir, move |tool, args| {
        let out =
            waymark_core::tools::call(&mut v.lock().unwrap_or_else(|p| p.into_inner()), tool, args);
        let reads = ["search_notes", "read_note", "list_notebooks", "list_tags"];
        if let (Some(app), false) = (n.get(), reads.contains(&tool)) {
            let _ = app.emit("waymark://synced", ());
        }
        out
    }) {
        eprintln!("waymark: agent endpoint unavailable: {e}");
    }
    // Plugin setup runs during build (before the event loop), so agent calls can notify the UI right away.
    let b = b.plugin(
        tauri::plugin::Builder::<R>::new("waymark-agent")
            .setup(move |app, _| {
                let _ = notify.set(app.clone());
                Ok(())
            })
            .build(),
    );
    let b = b
        .manage(vault)
        .manage(VaultLock(lock))
        .manage(sync::SyncCtl::load(&dir, keychain))
        .manage(export::ExportCtl::load(&dir))
        .manage(SaveError::default())
        .setup(move |app| {
            background(app.handle().clone());
            Ok(())
        });
    let b = b.register_uri_scheme_protocol("wm-img", |ctx, req| {
        serve_image(ctx.app_handle(), req.uri().path())
    });
    b.invoke_handler(tauri::generate_handler![
        commands::add_image,
        save_status,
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
        sync::sync_disconnect,
        sync::change_passphrase,
    ])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // WAYMARK_DATA_DIR points the app at another vault folder (testing, or a second library).
    builder(
        tauri::Builder::default().plugin(tauri_plugin_dialog::init()),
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
