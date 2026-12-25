//! `settings.json`: what this computer remembers. It may be edited by hand, so every write
//! reads it again, keeps what it doesn't know and replaces a value that isn't allowed with
//! the default.
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use serde_json::{Value, json};
use tauri::State;

const BROKEN: &str = "Waymark couldn't read settings.json, so it uses the default settings. Your file is kept as settings.json.broken.";

pub struct SettingsCtl {
    file: PathBuf,
    /// What was last read or written: the base when the file is gone or broken.
    last: Mutex<Value>,
    /// Told once, to whichever call asks next.
    notice: Mutex<Option<String>>,
}

#[derive(Serialize)]
pub struct Answer {
    settings: Value,
    notice: Option<String>,
}

fn defaults() -> Value {
    json!({
        "editor": { "fontSize": 13, "lineWidth": "wide", "tabSize": 2, "useSpaces": true,
                    "lineNumbers": false, "spellCheck": false, "vim": false },
        "appearance": { "accent": "amber" },
        "layout": { "sidebarWidth": 260, "infoWidth": 232, "split": 0.5,
                    "sidebarHidden": false, "infoHidden": false },
    })
}

fn allowed(key: &str, v: &Value) -> bool {
    let within = |lo: f64, hi: f64| v.as_f64().is_some_and(|n| (lo..=hi).contains(&n));
    match key {
        "fontSize" => v.as_u64().is_some_and(|n| (11..=20).contains(&n)),
        "lineWidth" => matches!(v.as_str(), Some("narrow" | "wide" | "full")),
        "tabSize" => matches!(v.as_u64(), Some(2 | 4)),
        "accent" => matches!(v.as_str(), Some("amber" | "teal" | "blue" | "coral")),
        "sidebarWidth" => within(180.0, 480.0),
        "infoWidth" => within(180.0, 400.0),
        "split" => v.as_f64().is_some_and(|n| n > 0.0 && n < 1.0),
        _ => v.is_boolean(),
    }
}

/// Every known value that is missing or not allowed becomes its default; the rest stays.
fn clean(v: &Value) -> Value {
    let mut out = v.as_object().cloned().unwrap_or_default();
    out.insert("version".into(), json!(1));
    for (name, section) in defaults().as_object().into_iter().flatten() {
        let mut have = out
            .get(name)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (key, default) in section.as_object().into_iter().flatten() {
            if !have.get(key).is_some_and(|v| allowed(key, v)) {
                have.insert(key.clone(), default.clone());
            }
        }
        out.insert(name.clone(), Value::Object(have));
    }
    Value::Object(out)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl SettingsCtl {
    pub fn load(dir: &Path) -> Self {
        let ctl = SettingsCtl {
            file: dir.join("settings.json"),
            last: Mutex::default(),
            notice: Mutex::default(),
        };
        let found = ctl.read().unwrap_or_else(|e| {
            *lock(&ctl.notice) = Some(format!(
                "Waymark couldn't read settings.json, so it uses the default settings: {e}."
            ));
            None
        });
        *lock(&ctl.last) = clean(&found.unwrap_or_default());
        ctl
    }

    /// The file's object: `None` when there is no file, or a broken one, which is set aside.
    fn read(&self) -> Result<Option<Value>, String> {
        let bytes = match fs::read(&self.file) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        // Notepad starts its files with a byte-order mark.
        let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        if let Ok(v @ Value::Object(_)) = serde_json::from_slice(text) {
            return Ok(Some(v));
        }
        let broken = self.file.with_extension("json.broken");
        // A link is copied, not moved, so that the next write still goes through it.
        if self.file.is_symlink() {
            fs::copy(&self.file, broken).map(drop)
        } else {
            fs::rename(&self.file, broken)
        }
        .map_err(|e| e.to_string())?;
        *lock(&self.notice) = Some(BROKEN.into());
        Ok(None)
    }

    fn set(&self, patch: &Value) -> Result<(), String> {
        let mut last = lock(&self.last);
        let mut next = clean(self.read()?.as_ref().unwrap_or(&last));
        for name in defaults().as_object().into_iter().flat_map(|d| d.keys()) {
            let (Some(section), Some(changes)) =
                (next[name].as_object_mut(), patch[name].as_object())
            else {
                continue;
            };
            section.extend(changes.clone());
        }
        let next = clean(&next);
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        // A link (into someone's dotfiles) stays one.
        let target = fs::canonicalize(&self.file).unwrap_or_else(|_| self.file.clone());
        // A rename needs only the folder: without this Linux would replace a read-only file.
        if fs::metadata(&target).is_ok_and(|m| m.permissions().readonly()) {
            return Err("settings.json is read-only".into());
        }
        waymark_core::write_atomic(&target, &bytes).map_err(|e| e.to_string())?;
        *last = next;
        Ok(())
    }
}

// Not async, so that they run in the order they were sent: of two quick changes the later wins.
#[tauri::command]
pub fn settings_get(s: State<SettingsCtl>) -> Answer {
    Answer {
        settings: lock(&s.last).clone(),
        notice: lock(&s.notice).take(),
    }
}

/// The notice, when a broken file was set aside first.
#[tauri::command]
pub fn settings_set(s: State<SettingsCtl>, patch: Value) -> Result<Option<String>, String> {
    s.set(&patch)?;
    Ok(lock(&s.notice).take())
}
