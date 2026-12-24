//! One Tauri command per `Vault` method. Errors cross to JS as strings.
use std::sync::Mutex;

use tauri::State;
use waymark_core::{
    MetaPatch, NoteFilter, NoteMeta, NoteSummary, Notebook, Repeat, TagDef, TextChange, Vault,
};

pub type VaultState = std::sync::Arc<Mutex<Vault>>;
type Res<T> = Result<T, String>;

fn with<T>(v: &State<VaultState>, f: impl FnOnce(&mut Vault) -> waymark_core::Result<T>) -> Res<T> {
    let mut vault = v.lock().map_err(|_| "vault lock poisoned".to_string())?;
    f(&mut vault).map_err(|e| e.to_string())
}

/// This app has no Keep / Undo review yet: the user's own change to a note accepts the
/// agent's (the Mac app reviews them instead; see waymark_core::Vault::keep_agent_edits).
fn accept(v: &mut Vault, id: &str, meta: NoteMeta) -> waymark_core::Result<NoteMeta> {
    if meta.agent {
        v.keep_agent_edits(id)
    } else {
        Ok(meta)
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteWithBody {
    meta: NoteMeta,
    body: String,
    version: String,
}

#[derive(serde::Serialize)]
pub struct Edited {
    meta: NoteMeta,
    version: String,
}

#[tauri::command(async)]
pub fn create_note(v: State<VaultState>, notebook_id: Option<String>) -> Res<NoteMeta> {
    with(&v, |v| v.create_note(notebook_id.as_deref()))
}

#[tauri::command(async)]
pub fn note(v: State<VaultState>, id: String) -> Res<NoteWithBody> {
    with(&v, |v| {
        let (meta, _) = v.note(&id)?;
        let (body, version) = v.note_with_version(&id)?;
        Ok(NoteWithBody {
            meta,
            body,
            version,
        })
    })
}

#[tauri::command(async)]
pub fn apply_edit(
    v: State<VaultState>,
    id: String,
    changes: Vec<TextChange>,
    base: Option<String>,
) -> Res<Edited> {
    with(&v, |v| {
        let (meta, mut version) = v.apply_edit_at(&id, &changes, base.as_deref())?;
        if !meta.agent {
            return Ok(Edited { meta, version });
        }
        let current = version == v.note_with_version(&id)?.1;
        let meta = v.keep_agent_edits(&id)?;
        if current {
            version = v.note_with_version(&id)?.1; // the mark is meta, not text: the editor's text is still current
        }
        Ok(Edited { meta, version })
    })
}

/// Stores a pasted or dropped image, sent as the raw request body. Returns its hash.
#[tauri::command(async)]
pub fn add_image(v: State<VaultState>, request: tauri::ipc::Request<'_>) -> Res<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("send the image as raw bytes".into());
    };
    with(&v, |v| v.add_image(bytes))
}

#[tauri::command(async)]
pub fn set_title(v: State<VaultState>, id: String, title: String) -> Res<NoteMeta> {
    with(&v, |v| {
        v.set_title(&id, &title).and_then(|m| accept(v, &id, m))
    })
}

#[tauri::command(async)]
pub fn update_meta(v: State<VaultState>, id: String, patch: MetaPatch) -> Res<NoteMeta> {
    with(&v, |v| {
        v.update_meta(&id, &patch).and_then(|m| accept(v, &id, m))
    })
}

#[tauri::command(async)]
pub fn set_reminder(
    v: State<VaultState>,
    id: String,
    at: String,
    zone: String,
    repeat: Repeat,
    message: Option<String>,
) -> Res<NoteMeta> {
    with(&v, |v| {
        v.set_reminder(&id, &at, &zone, repeat, message.as_deref())
            .and_then(|m| accept(v, &id, m))
    })
}

#[tauri::command(async)]
pub fn clear_reminder(v: State<VaultState>, id: String) -> Res<NoteMeta> {
    with(&v, |v| {
        v.clear_reminder(&id).and_then(|m| accept(v, &id, m))
    })
}

#[tauri::command(async)]
pub fn mark_reminder_done(v: State<VaultState>, id: String, key: String) -> Res<NoteMeta> {
    with(&v, |v| {
        v.mark_reminder_done(&id, &key)
            .and_then(|m| accept(v, &id, m))
    })
}

#[tauri::command(async)]
pub fn snooze_reminder(v: State<VaultState>, id: String, until: i64) -> Res<NoteMeta> {
    with(&v, |v| {
        v.snooze_reminder(&id, until)
            .and_then(|m| accept(v, &id, m))
    })
}

#[tauri::command(async)]
pub fn set_due(
    v: State<VaultState>,
    id: String,
    due: Option<String>,
    remind: Option<bool>,
) -> Res<NoteMeta> {
    with(&v, |v| {
        v.set_due(&id, due.as_deref(), remind)
            .and_then(|m| accept(v, &id, m))
    })
}

#[tauri::command(async)]
pub fn trash_note(v: State<VaultState>, id: String) -> Res<NoteMeta> {
    with(&v, |v| v.trash_note(&id))
}

#[tauri::command(async)]
pub fn restore_note(v: State<VaultState>, id: String) -> Res<NoteMeta> {
    with(&v, |v| v.restore_note(&id))
}

#[tauri::command(async)]
pub fn empty_trash(v: State<VaultState>) -> Res<usize> {
    with(&v, |v| v.empty_trash())
}

#[tauri::command(async)]
pub fn list_notes(v: State<VaultState>, filter: NoteFilter) -> Res<Vec<NoteSummary>> {
    with(&v, |v| v.list_notes(&filter))
}

#[tauri::command(async)]
pub fn search(v: State<VaultState>, query: String) -> Res<Vec<NoteSummary>> {
    with(&v, |v| v.search(&query))
}

#[tauri::command(async)]
pub fn notebooks(v: State<VaultState>) -> Res<Vec<Notebook>> {
    with(&v, |v| Ok(v.notebooks()))
}

#[tauri::command(async)]
pub fn create_notebook(v: State<VaultState>, name: String, parent: Option<String>) -> Res<String> {
    with(&v, |v| v.create_notebook(&name, parent.as_deref()))
}

#[tauri::command(async)]
pub fn rename_notebook(v: State<VaultState>, id: String, name: String) -> Res<()> {
    with(&v, |v| v.rename_notebook(&id, &name))
}

#[tauri::command(async)]
pub fn move_notebook(v: State<VaultState>, id: String, parent: Option<String>) -> Res<()> {
    with(&v, |v| v.move_notebook(&id, parent.as_deref()))
}

#[tauri::command(async)]
pub fn delete_notebook(v: State<VaultState>, id: String) -> Res<()> {
    with(&v, |v| v.delete_notebook(&id))
}

#[tauri::command(async)]
pub fn tags(v: State<VaultState>) -> Res<Vec<TagDef>> {
    with(&v, |v| Ok(v.tags()))
}

#[tauri::command(async)]
pub fn set_tag_color(v: State<VaultState>, name: String, color: String) -> Res<()> {
    with(&v, |v| v.set_tag_color(&name, &color))
}
