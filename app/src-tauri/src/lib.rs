mod commands;
mod sync;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Builder, Manager, RunEvent, Runtime};

/// Writes edits still held in memory. Runs at exit: macOS Quit skips every earlier hook.
pub fn on_exit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(v) = app.try_state::<Mutex<waymark_core::Vault>>()
        && let Err(e) = v.lock().unwrap_or_else(|p| p.into_inner()).flush()
    {
        eprintln!("waymark: could not save on exit: {e}");
    }
}

/// Saves in-memory edits about twice a second (a crash loses at most that much typing),
/// and runs sync when it is due.
fn background<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if let Some(v) = app.try_state::<Mutex<waymark_core::Vault>>() {
                let mut v = v.lock().unwrap_or_else(|p| p.into_inner());
                if v.has_unsaved() {
                    let _ = v.flush();
                }
            }
            sync::tick(&app);
        }
    });
}

/// Answers `wm-img://localhost/<hash>`: images stored in the vault, nothing else.
pub fn serve_image<R: Runtime>(app: &AppHandle<R>, path: &str) -> tauri::http::Response<Vec<u8>> {
    let hash = path.trim_start_matches('/');
    let found = app.try_state::<Mutex<waymark_core::Vault>>().and_then(|v| v.lock().ok()?.image(hash).ok());
    let b = tauri::http::Response::builder();
    match found {
        Some((bytes, mime)) => b.status(200).header("content-type", mime).header("cache-control", "max-age=31536000, immutable").body(bytes),
        None => b.status(404).body(vec![]),
    }
    .expect("response")
}

/// Registers every command. The vault is opened at `data_dir`, or in the app data folder.
pub fn builder<R: Runtime>(b: Builder<R>, data_dir: Option<PathBuf>) -> Builder<R> {
    // Known folder (tests, WAYMARK_DATA_DIR): manage now, so it exists before any window can invoke.
    let known = data_dir.is_some();
    let b = match data_dir {
        Some(d) => b
            .manage(Mutex::new(waymark_core::Vault::open(&d).expect("open vault")))
            .manage(sync::SyncCtl::load(&d, false)),
        None => b,
    };
    let b = b.setup(move |app| {
        if !known {
            let dir = app.path().app_data_dir()?.join("vault");
            app.manage(Mutex::new(waymark_core::Vault::open(&dir)?));
            app.manage(sync::SyncCtl::load(&dir, true));
        }
        background(app.handle().clone());
        Ok(())
    });
    let b = b.register_uri_scheme_protocol("wm-img", |ctx, req| serve_image(ctx.app_handle(), req.uri().path()));
    b.invoke_handler(tauri::generate_handler![
        commands::add_image,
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
