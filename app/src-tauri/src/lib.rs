mod commands;
pub mod export;
mod reminders;
mod settings;
mod sync;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use tauri::{AppHandle, Builder, Emitter, Manager, RunEvent, Runtime, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// The shared runtime: vault lock, agent endpoint, autosave, sync and export scheduling.
pub type Rt = Arc<waymark_runtime::Runtime>;

/// Brings the window to the front, from wherever it was.
fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Writes edits still held in memory. Runs at exit: macOS Quit skips every earlier hook.
pub fn on_exit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(rt) = app.try_state::<Rt>() {
        rt.shutdown();
    }
}

/// Writes in-memory edits to disk; a failure is kept for the UI instead of being dropped.
pub fn autosave<R: Runtime>(app: &AppHandle<R>) {
    if let Some(rt) = app.try_state::<Rt>() {
        rt.autosave();
    }
}

/// Saves what is still in memory; the error to ask about if that failed. A sync round in
/// flight is ended first, as it holds the vault lock while it talks to the server.
fn unsaved_before_quit(rt: &waymark_runtime::Runtime) -> Option<String> {
    rt.cancel_sync_round();
    rt.autosave();
    rt.save_error()
}

/// Where the webview answers `waymark://quit`, with why some typing couldn't be saved.
#[derive(Default)]
struct Flushed(Mutex<Option<mpsc::Sender<Option<String>>>>);

#[tauri::command]
fn quit_ready(flushed: tauri::State<Flushed>, lost: Option<String>) {
    if let Some(tx) = flushed.0.lock().ok().and_then(|mut t| t.take()) {
        let _ = tx.send(lost);
    }
}

/// Has the webview send the typing only it holds, then saves; what to ask about, if anything.
/// Blocks, so never on the main thread.
fn flush_before_quit<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let rt = app.state::<Rt>().inner().clone();
    rt.cancel_sync_round(); // it holds the vault lock the webview's saves need
    let (tx, rx) = mpsc::channel();
    if let Ok(mut t) = app.state::<Flushed>().0.lock() {
        *t = Some(tx);
    }
    let _ = app.emit("waymark://quit", ());
    let held = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(lost) => lost.map(|e| format!("Couldn't save your last typing: {e}")),
        Err(_) => Some("Waymark couldn't check that your last typing was saved.".into()),
    };
    unsaved_before_quit(&rt).or(held)
}

/// Whether a new recovery key is on the screen or on its way. It is shown only once.
#[derive(Default)]
struct KeyShown(AtomicBool);

#[tauri::command]
fn recovery_key_shown(shown: tauri::State<KeyShown>, on: bool) {
    shown.0.store(on, Ordering::SeqCst);
}

/// Whether the window may close. `ask` gets a title, what would be lost and the button that
/// closes all the same. Blocks, so never on the main thread.
pub fn may_close<R: Runtime>(app: &AppHandle<R>, ask: impl Fn(&str, &str, &str) -> bool) -> bool {
    // First: saving ends the sync round that may be bringing the key, also for who then stays.
    // One that may still come, of a set-up that broke off, counts if only this run has it.
    if (app.state::<KeyShown>().0.load(Ordering::SeqCst)
        || app.state::<Rt>().recovery_key_at_risk())
        && !ask(
            "Save your recovery key",
            "Your recovery key is still on the screen. Close Waymark without saving it?",
            "Close",
        )
    {
        return false;
    }
    flush_before_quit(app)
        .is_none_or(|unsaved| ask("Quit without saving everything?", &unsaved, "Quit Anyway"))
}

/// Closing the window quits, so it first asks when something would be lost.
fn close_when_saved<R: Runtime>(window: tauri::Window<R>) {
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    // Off the main thread: saving waits for the vault lock, and a question for its answer.
    std::thread::spawn(move || {
        let ask = |title: &str, text: &str, close: &str| {
            let buttons = MessageDialogButtons::OkCancelCustom(close.into(), "Cancel".into());
            window
                .dialog()
                .message(text)
                .title(title)
                .kind(MessageDialogKind::Warning)
                .buttons(buttons)
                .parent(&window)
                .blocking_show()
        };
        if may_close(window.app_handle(), ask) {
            match window.destroy() {
                Ok(()) => return,
                Err(e) => eprintln!("waymark: could not close the window: {e}"),
            }
        }
        ASKING.store(false, Ordering::SeqCst);
    });
}

/// Changes the UI didn't make (agents, other devices) tell the window to refresh.
struct Refresh<R: Runtime>(AppHandle<R>);

impl<R: Runtime> waymark_runtime::Listener for Refresh<R> {
    fn note_changed(&self, _: &str, _: waymark_runtime::Source) {
        let _ = self.0.emit("waymark://synced", ());
    }
    fn notes_changed(&self) {
        let _ = self.0.emit("waymark://synced", ());
    }
    fn sync_status_changed(&self, _: &waymark_runtime::SyncStatus) {} // the UI polls sync_status
}

/// Note files that couldn't be read when the app opened the vault.
/// Async: a sync round holds the vault lock while it talks to the server.
#[tauri::command(async)]
fn vault_problems(v: tauri::State<commands::VaultState>) -> Vec<String> {
    v.lock()
        .map(|v| v.unreadable().to_vec())
        .unwrap_or_default()
}

#[tauri::command]
fn save_status(rt: tauri::State<Rt>) -> Option<String> {
    rt.save_error()
}

#[derive(serde::Serialize)]
struct AgentStatus {
    running: bool,
}

#[tauri::command]
fn agent_status(rt: tauri::State<Rt>) -> AgentStatus {
    AgentStatus {
        running: rt.agent_running(),
    }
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
            // The webview mustn't keep a copy: what opened from a sealed file stays in memory.
            .header("cache-control", "no-store")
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
                let rt = Arc::new(waymark_runtime::Runtime::open(
                    &dir,
                    waymark_runtime::Options {
                        keychain_service: keychain.then(|| "app.waymark.desktop".to_string()),
                        // One writer per vault: waymark-mcp holding it mid-call is waited for briefly.
                        lock_wait: Duration::from_secs(5),
                        ..Default::default()
                    },
                    Arc::new(Refresh(app.clone())),
                )?);
                let vault: commands::VaultState = rt.vault();
                app.manage(vault);
                // After the runtime, which holds the vault lock: one process writes the file.
                app.manage(settings::SettingsCtl::load(&dir));
                app.manage(rt);
                Ok(())
            })
            .build(),
    );
    let b = b.manage(Flushed::default()).manage(KeyShown::default());
    let b = b.setup(move |app| {
        app.state::<Rt>().start();
        Ok(())
    });
    // Off the main thread: reading an image waits for the vault lock, held during sync rounds.
    let b = b.register_asynchronous_uri_scheme_protocol("wm-img", |ctx, req, responder| {
        let app = ctx.app_handle().clone();
        tauri::async_runtime::spawn_blocking(move || {
            responder.respond(serve_image(&app, req.uri().path()));
        });
    });
    b.invoke_handler(tauri::generate_handler![
        commands::add_image,
        save_status,
        quit_ready,
        recovery_key_shown,
        vault_problems,
        agent_status,
        settings::settings_get,
        settings::settings_set,
        export::export_markdown,
        export::export_status,
        export::export_stop_mirror,
        commands::create_note,
        commands::note,
        commands::apply_edit,
        commands::set_title,
        commands::update_meta,
        commands::set_reminder,
        commands::clear_reminder,
        commands::mark_reminder_done,
        commands::snooze_reminder,
        commands::set_due,
        commands::trash_note,
        commands::restore_note,
        commands::empty_trash,
        commands::list_notes,
        commands::search,
        commands::backlinks,
        commands::unlinked_mentions,
        commands::link_mention,
        commands::history,
        commands::version_text,
        commands::version_changes,
        commands::restore_version,
        commands::renamed,
        commands::rename_links,
        commands::undo_rename_links,
        commands::on_rename,
        commands::set_on_rename,
        commands::set_template,
        commands::new_from_template,
        commands::daily_note,
        commands::daily_template,
        commands::set_daily_template,
        commands::notebooks,
        commands::create_notebook,
        commands::rename_notebook,
        commands::move_notebook,
        commands::delete_notebook,
        commands::tags,
        commands::set_tag_color,
        commands::set_notebook_personal,
        commands::agents_see_personal,
        commands::set_agents_see_personal,
        commands::lock_status,
        commands::set_up_lock,
        commands::unlock,
        commands::unlock_recovery,
        commands::change_lock_password,
        commands::lock_now,
        commands::touch_unlocked,
        commands::locked_away,
        commands::lock_note,
        commands::remove_lock,
        commands::lock_blockers,
        commands::merge_lock_keys,
        commands::import_folder,
        commands::import_files,
        commands::import_inkdrop,
        commands::import_preview,
        commands::import_attachments,
        commands::import_image,
        commands::import_one,
        commands::import_log,
        commands::import_drop,
        sync::sync_status,
        sync::sync_inspect,
        sync::sync_setup,
        sync::sync_unlock,
        sync::sync_now,
        sync::sync_devices,
        sync::sync_forget_device,
        sync::sync_disconnect,
        sync::change_passphrase,
        sync::server_sign_in,
        sync::unsaved_recovery_key,
        sync::recovery_key_saved,
        sync::server_devices,
        sync::server_revoke_device,
        sync::server_change_password,
        sync::server_reset_password,
    ])
}

/// The default menu, with a Quit item of our own.
#[cfg(target_os = "macos")]
fn quit_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind};
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(first)) = menu.items()?.first() {
        first.remove_at(first.items()?.len() - 1)?; // Quit is last
        let quit = MenuItem::with_id(app, "quit", "Quit Waymark", true, Some("Cmd+Q"))?;
        first.append(&quit)?;
    }
    Ok(menu)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let b = tauri::Builder::default();
    // The default Quit item ends the process without asking any window, so Cmd+Q closes it.
    #[cfg(target_os = "macos")]
    let b = b.menu(quit_menu).on_menu_event(|app, e| {
        if e.id() == "quit" {
            match app.get_webview_window("main") {
                Some(w) => drop(w.close()),
                None => app.exit(0),
            }
        }
    });
    // WAYMARK_DATA_DIR points the app at another vault folder (testing, or a second library).
    let app = builder(
        b
            // A second launch focuses the open window instead of fighting over the vault.
            .plugin(tauri_plugin_single_instance::init(|app, _, _| {
                show_main(app)
            }))
            .plugin(tauri_plugin_dialog::init())
            .plugin(tauri_plugin_notification::init())
            // Here, beside the dialog plugin it asks with. macOS Quit skips this (see on_exit).
            .on_window_event(|window, event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    close_when_saved(window.clone());
                }
            }),
        std::env::var_os("WAYMARK_DATA_DIR").map(PathBuf::from),
    )
    .build(tauri::generate_context!())
    .expect("error while building Waymark");
    // Here rather than in `builder`, so that tests never post real notifications.
    reminders::start(app.handle().clone());
    app.run(|app, e| {
        if let RunEvent::Exit = e {
            on_exit(app);
        }
    });
}
