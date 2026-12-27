//! One Tauri command per `Vault` method. Errors cross to JS as strings.
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::State;
use waymark_core::import::{ImportIssue, ImportPreview};
use waymark_core::{
    Backlink, DiffLine, Error, LinkEdit, LockStatus, MetaPatch, NoteFilter, NoteMeta, NoteSummary,
    NoteVersion, Notebook, OnRename, OpenedNote, Renamed, Repeat, TagDef, TextChange, Vault,
};
use waymark_runtime::import::{ScanInfo, WriteOptions, Written};

use crate::Rt;

pub type VaultState = std::sync::Arc<Mutex<Vault>>;
type Res<T> = Result<T, String>;

fn with<T>(v: &State<VaultState>, f: impl FnOnce(&mut Vault) -> waymark_core::Result<T>) -> Res<T> {
    let mut vault = v.lock().map_err(|_| "vault lock poisoned".to_string())?;
    f(&mut vault).map_err(plain)
}

/// What the UI shows: a rule the user ran into, without the error's kind in front.
fn plain(e: Error) -> String {
    match e {
        Error::Invalid(m) | Error::NoteLocked(m) => m,
        e => e.to_string(),
    }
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
    /// The note was locked meanwhile: the edit is kept, and joins it at the next unlock.
    held: bool,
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
        let held = meta.locked && v.locked_away().contains(&id);
        if held || !meta.agent {
            return Ok(Edited {
                meta,
                version,
                held,
            });
        }
        let current = version == v.note_with_version(&id)?.1;
        let meta = v.keep_agent_edits(&id)?;
        if current {
            version = v.note_with_version(&id)?.1; // the mark is meta, not text: the editor's text is still current
        }
        Ok(Edited {
            meta,
            version,
            held,
        })
    })
}

/// Stores a pasted or dropped image, sent as the raw request body with the note it goes into
/// in the `note-id` header. Returns its hash.
#[tauri::command(async)]
pub fn add_image(v: State<VaultState>, request: tauri::ipc::Request<'_>) -> Res<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("send the image as raw bytes".into());
    };
    // Required: without the note, a locked note's image would be written plain.
    let id = request
        .headers()
        .get("note-id")
        .and_then(|h| h.to_str().ok());
    let id = id.ok_or("name the note the image goes into")?;
    with(&v, |v| v.add_image_for(id, bytes))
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
pub fn backlinks(v: State<VaultState>, id: String) -> Res<Vec<Backlink>> {
    with(&v, |v| v.backlinks(&id))
}

#[tauri::command(async)]
pub fn unlinked_mentions(v: State<VaultState>, id: String) -> Res<Vec<Backlink>> {
    with(&v, |v| v.unlinked_mentions(&id))
}

#[tauri::command(async)]
pub fn link_mention(v: State<VaultState>, src: String, target: String) -> Res<bool> {
    with(&v, |v| {
        let linked = v.link_mention(&src, &target)?;
        if linked {
            let meta = v.note(&src)?.0;
            accept(v, &src, meta)?;
        }
        Ok(linked)
    })
}

/// `before` is the oldest version already shown.
#[tauri::command(async)]
pub fn history(v: State<VaultState>, id: String, before: Option<String>) -> Res<Vec<NoteVersion>> {
    with(&v, |v| v.history(&id, before.as_deref()))
}

#[tauri::command(async)]
pub fn version_text(v: State<VaultState>, id: String, version: String) -> Res<String> {
    with(&v, |v| v.version_text(&id, &version))
}

#[tauri::command(async)]
pub fn version_changes(v: State<VaultState>, id: String, version: String) -> Res<Vec<DiffLine>> {
    with(&v, |v| v.version_changes(&id, &version))
}

#[tauri::command(async)]
pub fn restore_version(v: State<VaultState>, id: String, version: String) -> Res<NoteMeta> {
    with(&v, |v| {
        v.restore_version(&id, &version)
            .and_then(|m| accept(v, &id, m))
    })
}

// The links to a renamed note. None of these accepts an agent's edits in the notes it changes:
// the user didn't look at them.

/// `None`: no link can hold the new title.
#[tauri::command(async)]
pub fn renamed(v: State<VaultState>, id: String, old_title: String) -> Res<Option<Renamed>> {
    with(&v, |v| v.renamed(&id, &old_title))
}

#[tauri::command(async)]
pub fn rename_links(v: State<VaultState>, id: String, old_title: String) -> Res<Vec<LinkEdit>> {
    with(&v, |v| v.rename_links(&id, &old_title))
}

/// The ids of the notes it changed.
#[tauri::command(async)]
pub fn undo_rename_links(v: State<VaultState>, edits: Vec<LinkEdit>) -> Res<Vec<String>> {
    with(&v, |v| v.undo_rename_links(&edits))
}

#[tauri::command(async)]
pub fn on_rename(v: State<VaultState>) -> Res<OnRename> {
    with(&v, |v| Ok(v.on_rename()))
}

#[tauri::command(async)]
pub fn set_on_rename(v: State<VaultState>, on: OnRename) -> Res<()> {
    with(&v, |v| v.set_on_rename(on))
}

// Templates and the daily note. `date` is `YYYY-MM-DD` and `time` `HH:MM`, both local.

#[tauri::command(async)]
pub fn set_template(v: State<VaultState>, id: String, on: bool) -> Res<NoteMeta> {
    with(&v, |v| {
        v.set_template(&id, on).and_then(|m| accept(v, &id, m))
    })
}

/// With no `title`, the template's own.
#[tauri::command(async)]
pub fn new_from_template(
    v: State<VaultState>,
    template_id: String,
    title: Option<String>,
    notebook_id: Option<String>,
    date: String,
    time: String,
) -> Res<OpenedNote> {
    with(&v, |v| {
        v.new_from_template(
            &template_id,
            title.as_deref(),
            notebook_id.as_deref(),
            &date,
            &time,
        )
    })
}

/// The note titled `date`, made from the daily template if there is none yet.
#[tauri::command(async)]
pub fn daily_note(
    v: State<VaultState>,
    date: String,
    time: String,
    notebook_id: Option<String>,
) -> Res<OpenedNote> {
    with(&v, |v| v.daily_note(&date, &time, notebook_id.as_deref()))
}

/// As chosen, also when that note can't be used any more.
#[tauri::command(async)]
pub fn daily_template(v: State<VaultState>) -> Res<Option<String>> {
    with(&v, |v| Ok(v.daily_template()))
}

#[tauri::command(async)]
pub fn set_daily_template(v: State<VaultState>, id: Option<String>) -> Res<()> {
    with(&v, |v| v.set_daily_template(id.as_deref()))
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

#[tauri::command(async)]
pub fn set_notebook_personal(v: State<VaultState>, id: String, personal: bool) -> Res<()> {
    with(&v, |v| v.set_notebook_personal(&id, personal))
}

#[tauri::command(async)]
pub fn agents_see_personal(v: State<VaultState>) -> Res<bool> {
    with(&v, |v| Ok(v.agents_see_personal()))
}

#[tauri::command(async)]
pub fn set_agents_see_personal(v: State<VaultState>, on: bool) -> Res<()> {
    with(&v, |v| v.set_agents_see_personal(on))
}

// Locked notes. Passwords and keys pass straight through: no copy is kept, none is logged.
// All async: key derivation is slow, and the blocker check may use the network.

#[tauri::command(async)]
pub fn lock_status(v: State<VaultState>) -> Res<LockStatus> {
    with(&v, |v| Ok(v.lock_status()))
}

/// `vault_recovery_key` is the sync vault's, so that it opens locked notes too. Without it,
/// returns a new recovery key to show once.
#[tauri::command(async)]
pub fn set_up_lock(
    rt: State<Rt>,
    password: String,
    hint: Option<String>,
    vault_recovery_key: Option<String>,
) -> Res<Option<String>> {
    rt.set_up_lock(&password, hint.as_deref(), vault_recovery_key.as_deref())
        .map_err(plain)
}

#[tauri::command(async)]
pub fn unlock(v: State<VaultState>, password: String) -> Res<()> {
    with(&v, |v| v.unlock(&password))
}

#[tauri::command(async)]
pub fn unlock_recovery(v: State<VaultState>, key: String) -> Res<()> {
    with(&v, |v| v.unlock_recovery(&key))
}

#[tauri::command(async)]
pub fn change_lock_password(v: State<VaultState>, old: String, new: String) -> Res<()> {
    with(&v, |v| v.change_lock_password(&old, &new))
}

/// Locked notes lock even when this returns a failure to save.
#[tauri::command(async)]
pub fn lock_now(rt: State<Rt>) -> Res<()> {
    rt.lock_now().map_err(plain)
}

/// A locked note was used (playback, reading): the idle time starts again.
#[tauri::command(async)]
pub fn touch_unlocked(v: State<VaultState>) -> Res<()> {
    with(&v, |v| {
        v.touch_unlocked();
        Ok(())
    })
}

/// Locked notes no held key opens: shown as locked, their content dropped.
#[tauri::command(async)]
pub fn locked_away(v: State<VaultState>) -> Res<Vec<String>> {
    with(&v, |v| Ok(v.locked_away()))
}

/// Through the runtime: refused while a syncing device is too old, or can't be checked.
#[tauri::command(async)]
pub fn lock_note(rt: State<Rt>, id: String) -> Res<NoteMeta> {
    rt.lock_note(&id).map_err(plain)
}

#[tauri::command(async)]
pub fn remove_lock(v: State<VaultState>, id: String) -> Res<NoteMeta> {
    with(&v, |v| v.remove_lock(&id))
}

/// Names of other syncing devices too old for locked notes.
#[tauri::command(async)]
pub fn lock_blockers(rt: State<Rt>) -> Res<Vec<String>> {
    rt.lock_blockers()
}

/// `keep` must be the older key (`lock_status().keys[0]`). Returns how many notes moved.
#[tauri::command(async)]
pub fn merge_lock_keys(v: State<VaultState>, keep: String, gone: String) -> Res<u32> {
    with(&v, |v| v.merge_lock_keys(&keep, &gone))
}

/// `plain`, also about what an import misses: its folder, say. "not found:" stays before a note,
/// which the UI asks for.
fn import_error(e: Error) -> String {
    match e {
        Error::NotFound(m) => m,
        e => plain(e),
    }
}

#[tauri::command(async)]
pub fn import_folder(rt: State<Rt>, path: PathBuf) -> Res<ScanInfo> {
    rt.imports().scan_folder(&path).map_err(import_error)
}

#[tauri::command(async)]
pub fn import_files(rt: State<Rt>, paths: Vec<PathBuf>) -> Res<ScanInfo> {
    // What the dialog offers: the page can't have any other file read.
    let is_text = |p: &PathBuf| {
        let ext = p.extension().unwrap_or_default();
        ["md", "markdown", "txt"]
            .iter()
            .any(|t| ext.eq_ignore_ascii_case(t))
    };
    if !paths.iter().all(is_text) {
        return Err("Only .md, .markdown and .txt files can be imported".into());
    }
    rt.imports().scan_files(&paths).map_err(import_error)
}

/// The password stays in the open import, in memory, until `import_drop`. No error holds it.
#[tauri::command(async)]
pub fn import_inkdrop(
    rt: State<Rt>,
    address: String,
    user: String,
    password: String,
) -> Res<ScanInfo> {
    let scan = rt.imports().scan_inkdrop(&address, &user, &password);
    scan.map_err(import_error)
}

#[tauri::command(async)]
pub fn import_preview(rt: State<Rt>, scan_id: u64) -> Res<ImportPreview> {
    rt.imports().preview(scan_id).map_err(import_error)
}

/// How many attachments a note has, for `import_image`.
#[tauri::command(async)]
pub fn import_attachments(rt: State<Rt>, scan_id: u64, index: u32) -> Res<usize> {
    let all = rt.imports().attachments(scan_id, index);
    all.map(|a| a.len()).map_err(import_error)
}

/// Gets an image from Inkdrop, one at a time so that the UI can stop in between. Raw bytes, for
/// the web view to convert; none if there is nothing to convert.
#[tauri::command(async)]
pub fn import_image(
    rt: State<Rt>,
    scan_id: u64,
    index: u32,
    attachment: u32,
) -> Res<tauri::ipc::Response> {
    let bytes = rt.imports().fetch_image(scan_id, index, attachment);
    let bytes = bytes.map_err(import_error)?.unwrap_or_default();
    Ok(tauri::ipc::Response::new(bytes))
}

/// `images[n]` replaces attachment `n`. An error stops the import: the note wasn't made.
#[tauri::command(async)]
pub fn import_one(
    rt: State<Rt>,
    scan_id: u64,
    index: u32,
    options: WriteOptions,
    images: Vec<Option<Vec<u8>>>,
) -> Res<Written> {
    let written = rt.imports().write_one(scan_id, index, &options, images);
    written.map_err(import_error)
}

#[tauri::command(async)]
pub fn import_log(rt: State<Rt>, created: u32, issues: Vec<ImportIssue>) -> Res<NoteMeta> {
    rt.imports()
        .write_log(created, &issues)
        .map_err(import_error)
}

#[tauri::command(async)]
pub fn import_drop(rt: State<Rt>, scan_id: u64) {
    rt.imports().drop_scan(scan_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::Manager;

    #[test]
    fn lock_commands_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        // With a data dir the builder keeps the OS keychain off.
        let app = crate::builder(tauri::test::mock_builder(), Some(dir.path().into()))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let v = || app.state::<VaultState>();
        let rt = || app.state::<Rt>();

        let nb = create_notebook(v(), "Diary".into(), None).unwrap();
        set_notebook_personal(v(), nb.clone(), true).unwrap();
        assert!(notebooks(v()).unwrap()[0].personal);
        assert!(!agents_see_personal(v()).unwrap());
        set_agents_see_personal(v(), true).unwrap();
        assert!(agents_see_personal(v()).unwrap());

        let id = create_note(v(), Some(nb)).unwrap().id;
        assert!(!lock_status(v()).unwrap().set_up);
        let short = set_up_lock(rt(), "short".into(), None, None);
        assert_eq!(
            short.unwrap_err(),
            "Use a lock password of at least 8 characters"
        );
        let recovery = set_up_lock(rt(), "password1".into(), Some("pet".into()), None)
            .unwrap()
            .expect("a new recovery key");
        assert!(lock_blockers(rt()).unwrap().is_empty());
        assert!(lock_note(rt(), id.clone()).unwrap().locked);
        assert!(locked_away(v()).unwrap().is_empty());
        touch_unlocked(v()).unwrap();

        lock_now(rt()).unwrap();
        assert_eq!(locked_away(v()).unwrap(), std::slice::from_ref(&id));
        assert!(note(v(), id.clone()).is_err());
        let wrong = unlock(v(), "password2".into());
        assert_eq!(wrong.unwrap_err(), "Wrong lock password");
        unlock(v(), "password1".into()).unwrap();
        change_lock_password(v(), "password1".into(), "password3".into()).unwrap();
        lock_now(rt()).unwrap();
        unlock_recovery(v(), recovery).unwrap();
        lock_now(rt()).unwrap();
        unlock(v(), "password3".into()).unwrap();

        let key = lock_status(v()).unwrap().keys[0].key_id.clone();
        assert!(merge_lock_keys(v(), key.clone(), key).is_err());
        assert!(!remove_lock(v(), id.clone()).unwrap().locked);
        lock_now(rt()).unwrap();
        assert!(note(v(), id).is_ok());
    }

    #[test]
    fn history_and_link_commands_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let app = crate::builder(tauri::test::mock_builder(), Some(dir.path().into()))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let v = || app.state::<VaultState>();
        let rt = || app.state::<Rt>();
        let at = |ms| v().lock().unwrap().set_now_for_tests(Some(ms));
        let write = |id: &str, from, to, text: &str| {
            let change = TextChange {
                from,
                to,
                insert: text.into(),
            };
            apply_edit(app.state(), id.into(), vec![change], None).unwrap();
        };

        at(1_700_000_000_000);
        let id = create_note(v(), None).unwrap().id;
        set_title(v(), id.clone(), "Target".into()).unwrap();
        write(&id, 0, 0, "one");
        at(1_700_000_600_000); // past the 5 minutes that make one version
        write(&id, 0, 3, "two");

        let all = history(v(), id.clone(), None).unwrap();
        assert_eq!(all.len(), 2);
        let oldest = all[1].version.clone();
        assert!(
            history(v(), id.clone(), Some(oldest.clone()))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            version_text(v(), id.clone(), oldest.clone()).unwrap(),
            "one"
        );
        assert_eq!(
            version_changes(v(), id.clone(), oldest.clone())
                .unwrap()
                .len(),
            2
        );
        restore_version(v(), id.clone(), oldest).unwrap();
        assert_eq!(note(v(), id.clone()).unwrap().body, "one");

        let src = create_note(v(), None).unwrap().id;
        write(&src, 0, 0, "see Target");
        assert_eq!(unlinked_mentions(v(), id.clone()).unwrap()[0].id, src);
        assert!(link_mention(v(), src.clone(), id.clone()).unwrap());
        assert!(!link_mention(v(), src.clone(), id.clone()).unwrap());
        assert_eq!(backlinks(v(), id.clone()).unwrap()[0].id, src);
        assert!(unlinked_mentions(v(), id.clone()).unwrap().is_empty());

        set_up_lock(rt(), "password1".into(), None, None).unwrap();
        lock_note(rt(), id.clone()).unwrap();
        lock_now(rt()).unwrap();
        let locked = history(v(), id, None);
        assert_eq!(locked.unwrap_err(), "the note is locked");
    }

    #[test]
    fn quitting_waits_for_the_webview_to_send_what_it_holds() {
        use tauri::Listener;
        let dir = tempfile::tempdir().unwrap();
        let app = crate::builder(tauri::test::mock_builder(), Some(dir.path().into()))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let answer = |lost: Option<&'static str>| {
            let handle = app.handle().clone();
            app.once("waymark://quit", move |_| {
                crate::quit_ready(handle.state(), lost.map(String::from))
            });
            crate::flush_before_quit(app.handle())
        };
        assert_eq!(answer(None), None);
        assert_eq!(
            answer(Some("locked")).unwrap(),
            "Couldn't save your last typing: locked"
        );
    }

    #[cfg(unix)]
    #[test]
    fn quitting_reports_what_could_not_be_saved() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let app = crate::builder(tauri::test::mock_builder(), Some(dir.path().into()))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let rt = app.state::<Rt>();
        let id = create_note(app.state(), None).unwrap().id;
        assert_eq!(crate::unsaved_before_quit(&rt), None);
        let notes = dir.path().join("notes");
        let mode = |m| std::fs::set_permissions(&notes, std::fs::Permissions::from_mode(m));
        mode(0o500).unwrap();
        let change = TextChange {
            from: 0,
            to: 0,
            insert: "typed".into(),
        };
        apply_edit(app.state(), id, vec![change], None).unwrap();
        let unsaved = crate::unsaved_before_quit(&rt);
        mode(0o700).unwrap();
        assert!(unsaved.unwrap().starts_with("Couldn't save your notes"));
    }
}
