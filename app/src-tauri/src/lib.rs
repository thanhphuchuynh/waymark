mod commands;

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{Builder, Manager, Runtime};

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
        .run(tauri::generate_context!())
        .expect("error while running Waymark");
}
