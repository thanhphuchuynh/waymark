//! Markdown export: one-off, or a folder kept mirrored a few seconds after edits stop.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use waymark_core::{ExportReport, Vault, now_ms};

/// Re-export this long after the last edit.
const SETTLE_MS: i64 = 10_000;

pub(crate) struct ExportCtl {
    file: PathBuf,
    mirror: Mutex<Option<PathBuf>>,
    exported_at: Mutex<i64>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl ExportCtl {
    pub fn load(dir: &Path) -> Self {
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

    pub fn export(
        &self,
        v: &mut Vault,
        folder: &Path,
        mirror: bool,
    ) -> Result<ExportReport, String> {
        let r = v.export_markdown(folder).map_err(err)?;
        *self.exported_at.lock().map_err(err)? = now_ms();
        let m = mirror.then(|| folder.to_path_buf());
        std::fs::write(&self.file, serde_json::to_vec(&m).map_err(err)?).map_err(err)?;
        *self.mirror.lock().map_err(err)? = m;
        Ok(r)
    }

    pub fn mirror(&self) -> Option<PathBuf> {
        self.mirror.lock().ok().and_then(|m| m.clone())
    }

    pub fn stop(&self) -> Result<(), String> {
        std::fs::write(&self.file, b"null").map_err(err)?;
        *self.mirror.lock().map_err(err)? = None;
        Ok(())
    }

    /// Re-export the mirror when edits happened and have settled, or unconditionally (`now`).
    pub fn tick(&self, v: &mut Vault, now: bool) {
        let Some(folder) = self.mirror() else { return };
        // ponytail: change detection by newest note timestamp or workspace save (a lock,
        // Personal, notebooks), so a just-locked note's plain copy goes once things settle.
        let changed = v.last_update().unwrap_or(0).max(v.workspace_saved());
        let mut at = self.exported_at.lock().unwrap_or_else(|p| p.into_inner());
        if !now && (changed <= *at || now_ms() - changed < SETTLE_MS) {
            return;
        }
        match v.export_markdown(&folder) {
            Ok(_) => *at = now_ms(),
            Err(e) => eprintln!("waymark: mirror export to {} failed: {e}", folder.display()),
        }
    }
}
