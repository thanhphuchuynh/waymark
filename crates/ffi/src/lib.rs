//! The Swift-facing surface: UniFFI objects and records over `waymark-core` and
//! `waymark-runtime`. Conversion and locking only; the rules live in those crates.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use waymark_core::{MetaPatch, Status, TextChange, Vault};
use waymark_runtime::{OpenError, Options, Runtime, Source};

uniffi::setup_scaffolding!("waymark_core_ffi");

/// Keychain service for the Mac app's sync key (the Tauri app keeps its own).
const KEYCHAIN_SERVICE: &str = "app.waymark.mac";

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum WaymarkError {
    #[error("Waymark is open in another app")]
    VaultInUse,
    #[error("not found: {message}")]
    NotFound { message: String },
    #[error("{message}")]
    Invalid { message: String },
    #[error("{message}")]
    Sync { message: String },
    #[error("{message}")]
    Io { message: String },
}

impl From<waymark_core::Error> for WaymarkError {
    fn from(e: waymark_core::Error) -> Self {
        use waymark_core::Error as E;
        match e {
            E::NotFound(m) => WaymarkError::NotFound { message: m },
            E::Invalid(m) => WaymarkError::Invalid { message: m },
            E::Locked(_) => WaymarkError::VaultInUse,
            other => WaymarkError::Io {
                message: other.to_string(),
            },
        }
    }
}

fn sync_err(message: String) -> WaymarkError {
    WaymarkError::Sync { message }
}

type Res<T> = Result<T, WaymarkError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ChangeSource {
    Local,
    Sync,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum NoteStatus {
    Active,
    OnHold,
    Completed,
    Dropped,
}

impl From<Status> for NoteStatus {
    fn from(s: Status) -> Self {
        match s {
            Status::Active => NoteStatus::Active,
            Status::OnHold => NoteStatus::OnHold,
            Status::Completed => NoteStatus::Completed,
            Status::Dropped => NoteStatus::Dropped,
        }
    }
}

impl From<NoteStatus> for Status {
    fn from(s: NoteStatus) -> Self {
        match s {
            NoteStatus::Active => Status::Active,
            NoteStatus::OnHold => Status::OnHold,
            NoteStatus::Completed => Status::Completed,
            NoteStatus::Dropped => Status::Dropped,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DiffKind {
    Same,
    Removed,
    Added,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UndoCheck {
    Ready,
    UserEditedSince,
    NothingToUndo,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct NoteMeta {
    pub id: String,
    pub title: String,
    pub notebook_id: Option<String>,
    pub tags: Vec<String>,
    pub status: Option<NoteStatus>,
    pub pinned: bool,
    pub trashed: bool,
    pub created_at: i64,
    pub updated_at: i64,
    /// Has an agent edit the user hasn't reviewed (Keep / Undo agent edit) yet.
    pub agent: bool,
    /// Where an imported note came from, e.g. `applenotes:<uuid>`.
    #[uniffi(default = None)]
    pub source: Option<String>,
}

impl From<waymark_core::NoteMeta> for NoteMeta {
    fn from(m: waymark_core::NoteMeta) -> Self {
        NoteMeta {
            id: m.id,
            title: m.title,
            notebook_id: m.notebook_id,
            tags: m.tags,
            status: m.status.map(Into::into),
            pinned: m.pinned,
            trashed: m.trashed,
            created_at: m.created_at,
            updated_at: m.updated_at,
            agent: m.agent,
            source: m.source,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct NoteSummary {
    pub meta: NoteMeta,
    pub snippet: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct NoteWithVersion {
    pub meta: NoteMeta,
    pub body: String,
    /// Pass back as `base_version` with edits made against this text.
    pub version: String,
}

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct NoteFilter {
    pub notebook_id: Option<String>,
    pub tag: Option<String>,
    pub status: Option<NoteStatus>,
    pub trashed: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Notebook {
    pub id: String,
    pub name: String,
    pub children: Vec<Notebook>,
}

impl From<waymark_core::Notebook> for Notebook {
    fn from(b: waymark_core::Notebook) -> Self {
        Notebook {
            id: b.id,
            name: b.name,
            children: b.children.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TagDef {
    pub name: String,
    pub color: String,
}

/// UTF-16 code-unit offsets into the body as it was before this batch (NSString ranges).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TextEdit {
    pub from: u32,
    pub to: u32,
    pub insert: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct AgentEdit {
    pub agent: String,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ImageData {
    pub bytes: Vec<u8>,
    pub mime: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MediaKind {
    Image,
    Audio,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MediaRef {
    pub hash: String,
    pub kind: MediaKind,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SyncState {
    pub folder: Option<String>,
    /// Server target: its address and the account's username.
    pub server: Option<String>,
    pub user: Option<String>,
    /// A target is set up but its key isn't in the Keychain: ask for the passphrase (folder)
    /// or sign in again (server).
    pub locked: bool,
    pub last_sync: Option<i64>,
    pub error: Option<String>,
}

impl From<waymark_runtime::SyncStatus> for SyncState {
    fn from(s: waymark_runtime::SyncStatus) -> Self {
        SyncState {
            folder: s.folder,
            server: s.server,
            user: s.user,
            locked: s.locked,
            last_sync: s.last_sync,
            error: s.error,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SyncReport {
    pub sent: u32,
    pub received: u32,
    pub skipped: u32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub last_seen: i64,
    pub this_device: bool,
}

impl From<waymark_core::DeviceInfo> for DeviceInfo {
    fn from(d: waymark_core::DeviceInfo) -> Self {
        DeviceInfo {
            id: d.id,
            name: d.name,
            last_seen: d.last_seen,
            this_device: d.this_device,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ExportReport {
    pub written: u32,
    pub removed: u32,
}

/// Told about changes the UI didn't make. Called on a background thread.
#[uniffi::export(with_foreign)]
pub trait SessionListener: Send + Sync {
    fn note_changed(&self, id: String, source: ChangeSource);
    fn notes_changed(&self);
    fn sync_status_changed(&self, status: SyncState);
}

struct Relay(Arc<dyn SessionListener>);

impl waymark_runtime::Listener for Relay {
    fn note_changed(&self, id: &str, source: Source) {
        let s = match source {
            Source::Local => ChangeSource::Local,
            Source::Sync => ChangeSource::Sync,
            Source::Agent => ChangeSource::Agent,
        };
        self.0.note_changed(id.into(), s);
    }
    fn notes_changed(&self) {
        self.0.notes_changed();
    }
    fn sync_status_changed(&self, status: &waymark_runtime::SyncStatus) {
        self.0.sync_status_changed(status.clone().into());
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SessionOptions {
    /// Serve `waymark-mcp` while open (desktop only).
    pub agent_endpoint: bool,
    /// Sync in the background; `false` when the app calls `sync_tick` itself.
    pub auto_sync: bool,
    /// Name in the devices list; `None` uses the hostname.
    pub device_name: Option<String>,
}

#[derive(uniffi::Object)]
pub struct Session {
    rt: Arc<Runtime>,
    vault: Arc<Mutex<Vault>>,
}

impl Session {
    fn v(&self) -> MutexGuard<'_, Vault> {
        self.vault.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn meta(&self, id: &str, patch: MetaPatch) -> Res<NoteMeta> {
        Ok(self.v().update_meta(id, &patch)?.into())
    }
}

#[uniffi::export]
impl Session {
    /// Opens the vault at `data_dir` (waiting up to 5 s for another writer), starts the agent
    /// endpoint and the background autosave/sync/export loop. `keychain` false never touches it.
    #[uniffi::constructor]
    pub fn open(
        data_dir: String,
        keychain: bool,
        listener: Arc<dyn SessionListener>,
    ) -> Res<Arc<Session>> {
        let mac = SessionOptions {
            agent_endpoint: true,
            auto_sync: true,
            device_name: None,
        };
        Session::open_with(data_dir, keychain, mac, listener)
    }

    /// `open` with the choices another platform makes differently.
    #[uniffi::constructor]
    pub fn open_with(
        data_dir: String,
        keychain: bool,
        options: SessionOptions,
        listener: Arc<dyn SessionListener>,
    ) -> Res<Arc<Session>> {
        let opts = Options {
            keychain_service: keychain.then(|| KEYCHAIN_SERVICE.to_string()),
            lock_wait: Duration::from_secs(5),
            agent_endpoint: options.agent_endpoint,
            auto_sync: options.auto_sync,
            device_name: options.device_name,
        };
        let rt = Arc::new(
            Runtime::open(Path::new(&data_dir), opts, Arc::new(Relay(listener))).map_err(|e| {
                match e {
                    OpenError::VaultInUse => WaymarkError::VaultInUse,
                    OpenError::Other(m) => WaymarkError::Io { message: m },
                }
            })?,
        );
        rt.start();
        Ok(Arc::new(Session {
            vault: rt.vault(),
            rt,
        }))
    }

    // Notes
    pub fn list_notes(&self, filter: NoteFilter) -> Res<Vec<NoteSummary>> {
        let f = waymark_core::NoteFilter {
            notebook_id: filter.notebook_id,
            tag: filter.tag,
            status: filter.status.map(Into::into),
            trashed: filter.trashed,
        };
        Ok(self
            .v()
            .list_notes(&f)?
            .into_iter()
            .map(|s| NoteSummary {
                meta: s.meta.into(),
                snippet: s.snippet,
            })
            .collect())
    }

    pub fn search(&self, query: String) -> Res<Vec<NoteSummary>> {
        Ok(self
            .v()
            .search(&query)?
            .into_iter()
            .map(|s| NoteSummary {
                meta: s.meta.into(),
                snippet: s.snippet,
            })
            .collect())
    }

    pub fn create_note(&self, notebook_id: Option<String>) -> Res<NoteMeta> {
        Ok(self.v().create_note(notebook_id.as_deref())?.into())
    }

    pub fn note(&self, id: String) -> Res<NoteWithVersion> {
        let mut v = self.v();
        let (meta, _) = v.note(&id)?;
        let (body, version) = v.note_with_version(&id)?;
        Ok(NoteWithVersion {
            meta: meta.into(),
            body,
            version,
        })
    }

    /// Applies edits made against the text at `base_version` (None = current); returns the
    /// version matching the editor's text afterwards.
    pub fn apply_edit(
        &self,
        id: String,
        edits: Vec<TextEdit>,
        base_version: Option<String>,
    ) -> Res<String> {
        let changes: Vec<TextChange> = edits
            .into_iter()
            .map(|e| TextChange {
                from: e.from as usize,
                to: e.to as usize,
                insert: e.insert,
            })
            .collect();
        Ok(self
            .v()
            .apply_edit_at(&id, &changes, base_version.as_deref())?
            .1)
    }

    pub fn set_title(&self, id: String, title: String) -> Res<NoteMeta> {
        Ok(self.v().set_title(&id, &title)?.into())
    }

    pub fn set_notebook(&self, id: String, notebook_id: Option<String>) -> Res<NoteMeta> {
        self.meta(
            &id,
            MetaPatch {
                notebook_id: Some(notebook_id),
                ..Default::default()
            },
        )
    }

    pub fn set_tags(&self, id: String, tags: Vec<String>) -> Res<NoteMeta> {
        self.meta(
            &id,
            MetaPatch {
                tags: Some(tags),
                ..Default::default()
            },
        )
    }

    pub fn set_status(&self, id: String, status: Option<NoteStatus>) -> Res<NoteMeta> {
        self.meta(
            &id,
            MetaPatch {
                status: Some(status.map(Into::into)),
                ..Default::default()
            },
        )
    }

    pub fn set_pinned(&self, id: String, pinned: bool) -> Res<NoteMeta> {
        self.meta(
            &id,
            MetaPatch {
                pinned: Some(pinned),
                ..Default::default()
            },
        )
    }

    pub fn trash_note(&self, id: String) -> Res<NoteMeta> {
        Ok(self.v().trash_note(&id)?.into())
    }

    pub fn restore_note(&self, id: String) -> Res<NoteMeta> {
        Ok(self.v().restore_note(&id)?.into())
    }

    pub fn empty_trash(&self) -> Res<u32> {
        Ok(self.v().empty_trash()? as u32)
    }

    // Notebooks and tags
    pub fn notebooks(&self) -> Vec<Notebook> {
        self.v().notebooks().into_iter().map(Into::into).collect()
    }

    pub fn create_notebook(&self, name: String, parent: Option<String>) -> Res<String> {
        Ok(self.v().create_notebook(&name, parent.as_deref())?)
    }

    pub fn rename_notebook(&self, id: String, name: String) -> Res<()> {
        Ok(self.v().rename_notebook(&id, &name)?)
    }

    pub fn move_notebook(&self, id: String, new_parent: Option<String>) -> Res<()> {
        Ok(self.v().move_notebook(&id, new_parent.as_deref())?)
    }

    /// Its notes go to Trash.
    pub fn delete_notebook(&self, id: String) -> Res<()> {
        Ok(self.v().delete_notebook(&id)?)
    }

    pub fn tags(&self) -> Vec<TagDef> {
        self.v()
            .tags()
            .into_iter()
            .map(|t| TagDef {
                name: t.name,
                color: t.color,
            })
            .collect()
    }

    // Images
    pub fn add_image(&self, bytes: Vec<u8>) -> Res<String> {
        Ok(self.v().add_image(&bytes)?)
    }

    pub fn image(&self, hash: String) -> Res<ImageData> {
        self.media(hash)
    }

    /// An image or a recording (M4A, MP3, WAV).
    pub fn add_media(&self, bytes: Vec<u8>) -> Res<MediaRef> {
        let (hash, kind) = self.v().add_media(&bytes)?;
        let kind = match kind {
            waymark_core::MediaKind::Image => MediaKind::Image,
            waymark_core::MediaKind::Audio => MediaKind::Audio,
        };
        Ok(MediaRef { hash, kind })
    }

    pub fn media(&self, hash: String) -> Res<ImageData> {
        let (bytes, mime) = self.v().media(&hash)?;
        Ok(ImageData {
            bytes,
            mime: mime.into(),
        })
    }

    // Agent review
    pub fn agent_edits(&self, id: String) -> Res<Vec<AgentEdit>> {
        Ok(self
            .v()
            .agent_edits(&id)?
            .into_iter()
            .map(|e| AgentEdit {
                agent: e.agent,
                at: e.at,
            })
            .collect())
    }

    pub fn agent_changes(&self, id: String) -> Res<Vec<DiffLine>> {
        use waymark_core::DiffKind as K;
        Ok(self
            .v()
            .agent_changes(&id)?
            .into_iter()
            .map(|l| DiffLine {
                kind: match l.kind {
                    K::Same => DiffKind::Same,
                    K::Removed => DiffKind::Removed,
                    K::Added => DiffKind::Added,
                },
                text: l.text,
            })
            .collect())
    }

    /// Current-text line indices an unreviewed agent edit wrote (for tinting).
    pub fn agent_lines(&self, id: String) -> Res<Vec<u32>> {
        Ok(self.v().agent_lines(&id)?)
    }

    pub fn can_undo_agent_edit(&self, id: String) -> Res<UndoCheck> {
        use waymark_core::UndoCheck as U;
        Ok(match self.v().can_undo_agent_edit(&id)? {
            U::Ready => UndoCheck::Ready,
            U::UserEditedSince => UndoCheck::UserEditedSince,
            U::NothingToUndo => UndoCheck::NothingToUndo,
        })
    }

    pub fn undo_agent_edit(&self, id: String) -> Res<NoteMeta> {
        Ok(self.v().undo_agent_edit(&id)?.into())
    }

    pub fn keep_agent_edits(&self, id: String) -> Res<NoteMeta> {
        Ok(self.v().keep_agent_edits(&id)?.into())
    }

    // Health
    /// Note files that couldn't be read when the vault was opened.
    pub fn unreadable(&self) -> Vec<String> {
        self.v().unreadable().to_vec()
    }

    pub fn save_error(&self) -> Option<String> {
        self.rt.save_error()
    }

    /// Saves edits still in memory now; returns the error if that failed.
    pub fn save_now(&self) -> Option<String> {
        self.rt.autosave();
        self.rt.save_error()
    }

    /// Runs a sync round if one is due (for `auto_sync` off).
    pub fn sync_tick(&self) {
        self.rt.sync_tick();
    }

    /// Ends a sync round in flight, so `save_now` doesn't wait behind its network calls.
    pub fn cancel_sync_round(&self) {
        self.rt.cancel_sync_round();
    }

    /// Closes the server events connection in the background, reopens it in the foreground.
    pub fn set_foreground(&self, on: bool) {
        self.rt.set_events(on);
    }

    /// Saves edits still in memory and refreshes the export mirror. Call on quit.
    pub fn shutdown(&self) {
        self.rt.shutdown();
    }

    // Sync
    pub fn sync_status(&self) -> SyncState {
        self.rt.sync_status().into()
    }

    pub fn sync_inspect(&self, folder: String) -> bool {
        self.rt.sync_inspect(&folder)
    }

    /// Returns the recovery key, to show once.
    pub fn sync_setup(&self, folder: String, passphrase: String) -> Res<String> {
        self.rt.sync_setup(&folder, &passphrase).map_err(sync_err)
    }

    pub fn sync_unlock(&self, folder: String, secret: String) -> Res<()> {
        self.rt.sync_unlock(&folder, &secret).map_err(sync_err)
    }

    pub fn sync_now(&self) -> Res<SyncReport> {
        let r = self.rt.sync_now().map_err(sync_err)?;
        Ok(SyncReport {
            sent: r.sent as u32,
            received: r.received as u32,
            skipped: r.skipped as u32,
        })
    }

    pub fn sync_disconnect(&self) -> Res<()> {
        self.rt.sync_disconnect().map_err(sync_err)
    }

    pub fn change_passphrase(&self, old: String, new: String) -> Res<()> {
        self.rt.change_passphrase(&old, &new).map_err(sync_err)
    }

    pub fn sync_devices(&self) -> Res<Vec<DeviceInfo>> {
        Ok(self
            .rt
            .sync_devices()
            .map_err(sync_err)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn sync_forget_device(&self, id: String) -> Res<()> {
        self.rt.sync_forget_device(&id).map_err(sync_err)
    }

    // Waymark server. These talk to the network and derive keys: seconds, never on the main thread.

    /// Returns a new recovery key, to show once, when this sign-in made a new vault.
    pub fn server_sign_in(
        &self,
        url: String,
        user: String,
        password: String,
        setup_code: Option<String>,
    ) -> Res<Option<String>> {
        self.rt
            .server_sign_in(&url, &user, &password, setup_code.as_deref())
            .map_err(sync_err)
    }

    pub fn server_devices(&self) -> Res<Vec<DeviceInfo>> {
        Ok(self
            .rt
            .server_devices()
            .map_err(sync_err)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn server_revoke_device(&self, id: String) -> Res<()> {
        self.rt.server_revoke_device(&id).map_err(sync_err)
    }

    pub fn server_change_password(
        &self,
        old: String,
        new: String,
        sign_out_others: bool,
    ) -> Res<()> {
        self.rt
            .server_change_password(&old, &new, sign_out_others)
            .map_err(sync_err)
    }

    pub fn server_reset_password(
        &self,
        url: String,
        user: String,
        recovery_key: String,
        new: String,
        code: Option<String>,
    ) -> Res<()> {
        self.rt
            .server_reset_password(&url, &user, &recovery_key, &new, code.as_deref())
            .map_err(sync_err)
    }

    // Export
    pub fn export_markdown(&self, folder: String, mirror: bool) -> Res<ExportReport> {
        let r = self
            .rt
            .export_markdown(Path::new(&folder), mirror)
            .map_err(|m| WaymarkError::Io { message: m })?;
        Ok(ExportReport {
            written: r.written as u32,
            removed: r.removed as u32,
        })
    }

    pub fn export_status(&self) -> Option<String> {
        self.rt
            .export_status()
            .map(|p: PathBuf| p.to_string_lossy().into_owned())
    }

    pub fn export_stop_mirror(&self) -> Res<()> {
        self.rt
            .export_stop_mirror()
            .map_err(|m| WaymarkError::Io { message: m })
    }
}

/// The vault folder both apps use by default.
#[uniffi::export]
pub fn default_data_dir() -> String {
    waymark_core::agent::default_data_dir()
        .to_string_lossy()
        .into_owned()
}
