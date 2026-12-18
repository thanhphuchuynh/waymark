//! Markdown export: one-off, or a folder kept mirrored a few seconds after edits stop.
use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};
use waymark_core::{ExportReport, now_ms};

use crate::commands::VaultState;

/// Re-export this long after the last edit.
const SETTLE_MS: i64 = 10_000;

pub struct ExportCtl {
    file: PathBuf,
    mirror: Mutex<Option<PathBuf>>,
    exported_at: Mutex<i64>,
}

impl ExportCtl {
    pub fn load(dir: &std::path::Path) -> Self {
        let file = dir.join("export.json");
        let mirror = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        ExportCtl {
            file,
            mirror: Mutex::new(mirror),
            exported_at: Mutex::new(now_ms()),
        }
    }
}

#[derive(Serialize)]
pub struct ExportStatus {
    mirror: Option<PathBuf>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command(async)]
pub fn export_markdown(
    vault: State<VaultState>,
    ctl: State<ExportCtl>,
    folder: PathBuf,
    mirror: bool,
) -> Result<ExportReport, String> {
    let r = vault
        .lock()
        .map_err(err)?
        .export_markdown(&folder)
        .map_err(err)?;
    *ctl.exported_at.lock().map_err(err)? = now_ms();
    let m = mirror.then_some(folder);
    std::fs::write(&ctl.file, serde_json::to_vec(&m).map_err(err)?).map_err(err)?;
    *ctl.mirror.lock().map_err(err)? = m;
    Ok(r)
}

#[tauri::command]
pub fn export_status(ctl: State<ExportCtl>) -> ExportStatus {
    ExportStatus {
        mirror: ctl.mirror.lock().ok().and_then(|m| m.clone()),
    }
}

#[tauri::command]
pub fn export_stop_mirror(ctl: State<ExportCtl>) -> Result<(), String> {
    std::fs::write(&ctl.file, b"null").map_err(err)?;
    *ctl.mirror.lock().map_err(err)? = None;
    Ok(())
}

/// Called by the background loop: re-export when edits happened and have settled.
pub fn tick<R: Runtime>(app: &AppHandle<R>) {
    run(app, false)
}

/// Re-export now, unconditionally (quit, tests).
pub fn tick_now<R: Runtime>(app: &AppHandle<R>) {
    run(app, true)
}

fn run<R: Runtime>(app: &AppHandle<R>, now: bool) {
    let (Some(ctl), Some(vault)) = (app.try_state::<ExportCtl>(), app.try_state::<VaultState>())
    else {
        return;
    };
    let Some(folder) = ctl.mirror.lock().ok().and_then(|m| m.clone()) else {
        return;
    };
    let mut v = vault.lock().unwrap_or_else(|p| p.into_inner());
    let edited = v.last_update().unwrap_or(0);
    let mut at = ctl.exported_at.lock().unwrap_or_else(|p| p.into_inner());
    // ponytail: change detection by newest note timestamp; a notebook rename alone waits for the next note edit (or quit).
    if !now && (edited <= *at || now_ms() - edited < SETTLE_MS) {
        return;
    }
    match v.export_markdown(&folder) {
        Ok(_) => *at = now_ms(),
        Err(e) => eprintln!("waymark: mirror export to {} failed: {e}", folder.display()),
    }
}
