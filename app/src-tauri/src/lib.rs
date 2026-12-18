mod commands;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Builder, Emitter, Manager, RunEvent, Runtime, WindowEvent};

/// Set once the window has sent its unsaved edits (or the wait timed out): exiting is then allowed.
static FLUSHED: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicBool = AtomicBool::new(false);

#[tauri::command]
fn exit_app<R: Runtime>(app: AppHandle<R>) {
    FLUSHED.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// Holds close/quit until the editor has flushed its 300 ms edit batch, at most 2 s.
fn request_flush<R: Runtime>(app: &AppHandle<R>) {
    if ASKED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = app.emit("waymark://flush", ());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        FLUSHED.store(true, Ordering::SeqCst);
        app.exit(0);
    });
}

/// Registers every command. The vault is opened at `data_dir`, or in the app data folder.
pub fn builder<R: Runtime>(b: Builder<R>, data_dir: Option<PathBuf>) -> Builder<R> {
    let b = match data_dir {
        // Known folder (tests): manage now, so it exists before any window can invoke.
        Some(d) => b.manage(Mutex::new(waymark_core::Vault::open(&d).expect("open vault"))),
        None => b.setup(|app| {
            let dir = app.path().app_data_dir()?.join("vault");
            app.manage(Mutex::new(waymark_core::Vault::open(&dir)?));
            Ok(())
        }),
    };
    b.invoke_handler(tauri::generate_handler![
        exit_app,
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
    ])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    builder(tauri::Builder::default(), None)
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e
                && !FLUSHED.load(Ordering::SeqCst)
            {
                api.prevent_close();
                request_flush(w.app_handle());
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Waymark")
        .run(|app, e| {
            if let RunEvent::ExitRequested { api, .. } = e
                && !FLUSHED.load(Ordering::SeqCst)
            {
                api.prevent_exit();
                request_flush(app);
            }
        });
}
