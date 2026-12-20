//! Markdown export commands: one-off, or a folder kept mirrored (scheduling lives in `waymark_runtime`).
use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};
use waymark_core::ExportReport;

use crate::Rt;

#[derive(Serialize)]
pub struct ExportStatus {
    mirror: Option<PathBuf>,
}

#[tauri::command(async)]
pub fn export_markdown(
    rt: State<Rt>,
    folder: PathBuf,
    mirror: bool,
) -> Result<ExportReport, String> {
    rt.export_markdown(&folder, mirror)
}

#[tauri::command]
pub fn export_status(rt: State<Rt>) -> ExportStatus {
    ExportStatus {
        mirror: rt.export_status(),
    }
}

#[tauri::command]
pub fn export_stop_mirror(rt: State<Rt>) -> Result<(), String> {
    rt.export_stop_mirror()
}

/// Re-export now, unconditionally (quit, tests).
pub fn tick_now<R: Runtime>(app: &AppHandle<R>) {
    if let Some(rt) = app.try_state::<Rt>() {
        rt.export_tick(true);
    }
}
