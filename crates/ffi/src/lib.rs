//! The Swift-facing surface: UniFFI objects and records over `waymark-core` and
//! `waymark-runtime`. Conversion and locking only; the rules live in those crates.
use std::collections::HashMap;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use waymark_core::import::{self, apple_notes};
use waymark_core::{MetaPatch, Status, TextChange, Vault};
use waymark_runtime::{OpenError, Options, Runtime, Source};
use zeroize::Zeroizing;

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
    /// macOS (or file permissions) refused a read: Full Disk Access is needed.
    #[error("{message}")]
    PermissionDenied { message: String },
    /// A locked note, or a lock action, while its lock key isn't held.
    #[error("{message}")]
    NoteLocked { message: String },
}

impl From<waymark_core::Error> for WaymarkError {
    fn from(e: waymark_core::Error) -> Self {
        use waymark_core::Error as E;
        match e {
            E::NotFound(m) => WaymarkError::NotFound { message: m },
            E::Invalid(m) => WaymarkError::Invalid { message: m },
            E::Locked(_) => WaymarkError::VaultInUse,
            E::NoteLocked(m) => WaymarkError::NoteLocked { message: m },
            E::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                WaymarkError::PermissionDenied {
                    message: e.to_string(),
                }
            }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Repeat {
    None,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    Yearly,
}

impl From<waymark_core::Repeat> for Repeat {
    fn from(v: waymark_core::Repeat) -> Self {
        use waymark_core::Repeat as C;
        match v {
            C::None => Repeat::None,
            C::Daily => Repeat::Daily,
            C::Weekdays => Repeat::Weekdays,
            C::Weekly => Repeat::Weekly,
            C::Monthly => Repeat::Monthly,
            C::Yearly => Repeat::Yearly,
        }
    }
}

impl From<Repeat> for waymark_core::Repeat {
    fn from(v: Repeat) -> Self {
        use waymark_core::Repeat as C;
        match v {
            Repeat::None => C::None,
            Repeat::Daily => C::Daily,
            Repeat::Weekdays => C::Weekdays,
            Repeat::Weekly => C::Weekly,
            Repeat::Monthly => C::Monthly,
            Repeat::Yearly => C::Yearly,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Reminder {
    /// Changes on every edit; the first part of an occurrence key.
    pub r#gen: String,
    /// The first occurrence, `YYYY-MM-DDTHH:MM` in `zone`.
    pub at: String,
    pub zone: String,
    pub repeat: Repeat,
    pub message: Option<String>,
    /// Made from the due date, and follows it.
    pub from_due: bool,
}

impl From<waymark_core::Reminder> for Reminder {
    fn from(r: waymark_core::Reminder) -> Self {
        Reminder {
            r#gen: r.r#gen,
            at: r.at,
            zone: r.zone,
            repeat: r.repeat.into(),
            message: r.message,
            from_due: r.from_due,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ReminderBucket {
    Overdue,
    Today,
    Upcoming,
}

impl From<waymark_core::ReminderBucket> for ReminderBucket {
    fn from(v: waymark_core::ReminderBucket) -> Self {
        use waymark_core::ReminderBucket as C;
        match v {
            C::Overdue => ReminderBucket::Overdue,
            C::Today => ReminderBucket::Today,
            C::Upcoming => ReminderBucket::Upcoming,
        }
    }
}

/// What a reminder is doing now. Times are ms since the Unix epoch; keys are for Done.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReminderView {
    pub due_at: Option<i64>,
    pub due_key: Option<String>,
    pub next_at: Option<i64>,
    pub next_key: Option<String>,
    /// Older occurrences that passed without a Done, besides the due one.
    pub missed: u32,
    pub bucket: ReminderBucket,
}

impl From<waymark_core::ReminderView> for ReminderView {
    fn from(v: waymark_core::ReminderView) -> Self {
        ReminderView {
            due_at: v.due_at,
            due_key: v.due_key,
            next_at: v.next_at,
            next_key: v.next_key,
            missed: v.missed,
            bucket: v.bucket.into(),
        }
    }
}

/// One occurrence to hand to the system's notification center.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UpcomingReminder {
    pub note_id: String,
    pub at_ms: i64,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DueBucket {
    Overdue,
    Today,
    Week,
    Later,
}

impl From<waymark_core::DueBucket> for DueBucket {
    fn from(v: waymark_core::DueBucket) -> Self {
        use waymark_core::DueBucket as C;
        match v {
            C::Overdue => DueBucket::Overdue,
            C::Today => DueBucket::Today,
            C::Week => DueBucket::Week,
            C::Later => DueBucket::Later,
        }
    }
}

/// An unreviewed agent change to a note's due date or reminder.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AgentMetaChange {
    ReminderSet(Reminder),
    ReminderRemoved,
    DueSet(String),
    DueRemoved,
}

impl From<waymark_core::AgentMetaChange> for AgentMetaChange {
    fn from(c: waymark_core::AgentMetaChange) -> Self {
        use waymark_core::AgentMetaChange as C;
        match c {
            C::ReminderSet(r) => AgentMetaChange::ReminderSet(r.into()),
            C::ReminderRemoved => AgentMetaChange::ReminderRemoved,
            C::DueSet(d) => AgentMetaChange::DueSet(d),
            C::DueRemoved => AgentMetaChange::DueRemoved,
        }
    }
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
    /// `YYYY-MM-DD`.
    #[uniffi(default = None)]
    pub due: Option<String>,
    #[uniffi(default = None)]
    pub reminder: Option<Reminder>,
    /// The body is sealed with a lock key: readable only while unlocked.
    #[uniffi(default = false)]
    pub locked: bool,
    /// New notes can be made from it. It shows no `due` or `reminder`.
    #[uniffi(default = false)]
    pub template: bool,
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
            due: m.due,
            reminder: m.reminder.map(Into::into),
            locked: m.locked,
            template: m.template,
        }
    }
}

/// A note to open in the editor.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OpenedNote {
    pub id: String,
    /// UTF-16, in the new text.
    pub cursor: Option<u32>,
    /// false: it was there already.
    pub created: bool,
}

impl From<waymark_core::OpenedNote> for OpenedNote {
    fn from(o: waymark_core::OpenedNote) -> Self {
        OpenedNote {
            id: o.id,
            cursor: o.cursor,
            created: o.created,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct NoteSummary {
    pub meta: NoteMeta,
    pub snippet: String,
    /// Set when a search matched only text made from an image or recording.
    #[uniffi(default = None)]
    pub found_in: Option<FoundIn>,
    /// `None` when the note has no reminder or it is finished.
    #[uniffi(default = None)]
    pub reminder: Option<ReminderView>,
    #[uniffi(default = None)]
    pub due_bucket: Option<DueBucket>,
}

impl From<waymark_core::NoteSummary> for NoteSummary {
    fn from(s: waymark_core::NoteSummary) -> Self {
        NoteSummary {
            meta: s.meta.into(),
            snippet: s.snippet,
            found_in: s.found_in.map(|f| match f {
                waymark_core::FoundIn::Image => FoundIn::Image,
                waymark_core::FoundIn::Recording => FoundIn::Recording,
            }),
            reminder: s.reminder.map(Into::into),
            due_bucket: s.due_bucket.map(Into::into),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FoundIn {
    Image,
    Recording,
}

/// Machine-made text for an image or recording.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum MediaTextRecord {
    Image {
        lines: Vec<TextLine>,
    },
    Transcript {
        language: String,
        text: String,
        words: Vec<Word>,
    },
}

/// A recognised line and its box, normalised to 0–1 with a top-left origin.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TextLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// When a word is spoken; `from`/`to` are UTF-16 offsets into the transcript's `text`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Word {
    pub start_ms: u32,
    pub end_ms: u32,
    pub from: u32,
    pub to: u32,
}

impl From<waymark_core::MediaText> for MediaTextRecord {
    fn from(t: waymark_core::MediaText) -> Self {
        use waymark_core::MediaText as T;
        match t {
            T::Image { lines } => MediaTextRecord::Image {
                lines: lines
                    .into_iter()
                    .map(|l| TextLine {
                        text: l.text,
                        x: l.x,
                        y: l.y,
                        w: l.w,
                        h: l.h,
                    })
                    .collect(),
            },
            T::Transcript {
                language,
                text,
                words,
            } => MediaTextRecord::Transcript {
                language,
                text,
                words: words
                    .into_iter()
                    .map(|w| Word {
                        start_ms: w.start_ms,
                        end_ms: w.end_ms,
                        from: w.from,
                        to: w.to,
                    })
                    .collect(),
            },
        }
    }
}

impl From<MediaTextRecord> for waymark_core::MediaText {
    fn from(t: MediaTextRecord) -> Self {
        use waymark_core::MediaText as T;
        match t {
            MediaTextRecord::Image { lines } => T::Image {
                lines: lines
                    .into_iter()
                    .map(|l| waymark_core::TextLine {
                        text: l.text,
                        x: l.x,
                        y: l.y,
                        w: l.w,
                        h: l.h,
                    })
                    .collect(),
            },
            MediaTextRecord::Transcript {
                language,
                text,
                words,
            } => T::Transcript {
                language,
                text,
                words: words
                    .into_iter()
                    .map(|w| waymark_core::Word {
                        start_ms: w.start_ms,
                        end_ms: w.end_ms,
                        from: w.from,
                        to: w.to,
                    })
                    .collect(),
            },
        }
    }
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
    /// In the Personal space: set on this notebook or inherited from one above it.
    #[uniffi(default = false)]
    pub personal: bool,
}

impl From<waymark_core::Notebook> for Notebook {
    fn from(b: waymark_core::Notebook) -> Self {
        Notebook {
            id: b.id,
            name: b.name,
            children: b.children.into_iter().map(Into::into).collect(),
            personal: b.personal,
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

impl From<TextEdit> for TextChange {
    fn from(e: TextEdit) -> Self {
        TextChange {
            from: e.from as usize,
            to: e.to as usize,
            insert: e.insert,
        }
    }
}

impl From<TextChange> for TextEdit {
    fn from(c: TextChange) -> Self {
        TextEdit {
            from: c.from as u32,
            to: c.to as u32,
            insert: c.insert,
        }
    }
}

/// What to do about the links to a note the user renamed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum OnRename {
    Ask,
    Always,
    Never,
}

impl From<waymark_core::OnRename> for OnRename {
    fn from(on: waymark_core::OnRename) -> Self {
        use waymark_core::OnRename as C;
        match on {
            C::Ask => OnRename::Ask,
            C::Always => OnRename::Always,
            C::Never => OnRename::Never,
        }
    }
}

impl From<OnRename> for waymark_core::OnRename {
    fn from(on: OnRename) -> Self {
        use waymark_core::OnRename as C;
        match on {
            OnRename::Ask => C::Ask,
            OnRename::Always => C::Always,
            OnRename::Never => C::Never,
        }
    }
}

/// What a rename changed in one note, for `undo_rename_links`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LinkEdit {
    pub id: String,
    /// What its links say now.
    pub title: String,
    /// The note right after the change.
    pub version: String,
    /// One per changed link, against the text at `version`.
    pub undo: Vec<TextEdit>,
}

impl From<waymark_core::LinkEdit> for LinkEdit {
    fn from(e: waymark_core::LinkEdit) -> Self {
        LinkEdit {
            id: e.id,
            title: e.title,
            version: e.version,
            undo: e.undo.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<LinkEdit> for waymark_core::LinkEdit {
    fn from(e: LinkEdit) -> Self {
        waymark_core::LinkEdit {
            id: e.id,
            title: e.title,
            version: e.version,
            undo: e.undo.into_iter().map(Into::into).collect(),
        }
    }
}

/// What to show once a rename is finished; nothing when both are empty.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Renamed {
    /// How many notes link to the old title: ask the user.
    pub ask: u32,
    /// Changed already, by "Always update".
    pub edits: Vec<LinkEdit>,
}

impl From<waymark_core::Renamed> for Renamed {
    fn from(r: waymark_core::Renamed) -> Self {
        Renamed {
            ask: r.ask,
            edits: r.edits.into_iter().map(Into::into).collect(),
        }
    }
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

impl From<waymark_core::DiffLine> for DiffLine {
    fn from(l: waymark_core::DiffLine) -> Self {
        use waymark_core::DiffKind as K;
        DiffLine {
            kind: match l.kind {
                K::Same => DiffKind::Same,
                K::Removed => DiffKind::Removed,
                K::Added => DiffKind::Added,
            },
            text: l.text,
        }
    }
}

/// A note that links to, or mentions, another one: the line, cut around `hit`. These are
/// pieces of text, not offsets, so there is no range to convert.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Backlink {
    pub id: String,
    pub title: String,
    pub notebook_id: Option<String>,
    pub updated_at: i64,
    pub before: String,
    /// The link's or mention's text, without brackets.
    pub hit: String,
    pub after: String,
}

impl From<waymark_core::Backlink> for Backlink {
    fn from(b: waymark_core::Backlink) -> Self {
        Backlink {
            id: b.id,
            title: b.title,
            notebook_id: b.notebook_id,
            updated_at: b.updated_at,
            before: b.before,
            hit: b.hit,
            after: b.after,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct NoteVersion {
    /// For `version_text`, `version_changes`, `restore_version` and `history`'s `before`.
    pub version: String,
    /// When its last edit was made (ms), as recorded: it can be missing, in the future or
    /// outside the calendar.
    pub at: Option<i64>,
    /// The computer it was made on, if that is known.
    pub device: Option<String>,
    /// The agent that made it.
    pub agent: Option<String>,
    /// Where it was imported from ("applenotes", "folder").
    pub import: Option<String>,
    /// Lines against the next older version.
    pub added: u32,
    pub removed: u32,
}

impl From<waymark_core::NoteVersion> for NoteVersion {
    fn from(v: waymark_core::NoteVersion) -> Self {
        NoteVersion {
            version: v.version,
            at: v.at,
            device: v.device,
            agent: v.agent,
            import: v.import,
            added: v.added,
            removed: v.removed,
        }
    }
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

impl From<waymark_core::MediaKind> for MediaKind {
    fn from(k: waymark_core::MediaKind) -> Self {
        match k {
            waymark_core::MediaKind::Image => MediaKind::Image,
            waymark_core::MediaKind::Audio => MediaKind::Audio,
        }
    }
}

/// An image or recording referenced by a note that has no text yet.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MissingMedia {
    pub note_id: String,
    pub hash: String,
    pub kind: MediaKind,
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

/// A recovery key to show, and the account it opens.
#[derive(uniffi::Record)]
pub struct UnsavedKey {
    pub key: String,
    pub server: String,
    pub user: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub last_seen: i64,
    pub this_device: bool,
    /// The app version of its last round; `None` for one too old to say (or unreadable).
    #[uniffi(default = None)]
    pub version: Option<String>,
}

impl From<waymark_core::DeviceInfo> for DeviceInfo {
    fn from(d: waymark_core::DeviceInfo) -> Self {
        DeviceInfo {
            id: d.id,
            name: d.name,
            last_seen: d.last_seen,
            this_device: d.this_device,
            version: d.version,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LockStatus {
    pub set_up: bool,
    pub unlocked: bool,
    /// Oldest first; a merged-away key still in use comes last.
    pub keys: Vec<LockKeyInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LockKeyInfo {
    pub key_id: String,
    pub hint: Option<String>,
    pub unlocked: bool,
    /// Notes locked with this key.
    pub notes: u32,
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
    /// Scanned imports by id. Locked before the vault, never after it.
    scans: Mutex<HashMap<u64, Scan>>,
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
            scans: Default::default(),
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
            .map(Into::into)
            .collect())
    }

    pub fn search(&self, query: String) -> Res<Vec<NoteSummary>> {
        Ok(self
            .v()
            .search(&query)?
            .into_iter()
            .map(Into::into)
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
        let changes: Vec<TextChange> = edits.into_iter().map(Into::into).collect();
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

    // Reminders and due dates
    /// The device's zone, which decides "today": call on open and whenever it changes.
    pub fn set_time_zone(&self, zone: String) -> Res<()> {
        Ok(self.v().set_time_zone(&zone)?)
    }

    /// `at` is `YYYY-MM-DDTHH:MM` in `zone`. Replaces the note's reminder.
    pub fn set_reminder(
        &self,
        id: String,
        at: String,
        zone: String,
        repeat: Repeat,
        message: Option<String>,
    ) -> Res<NoteMeta> {
        Ok(self
            .v()
            .set_reminder(&id, &at, &zone, repeat.into(), message.as_deref())?
            .into())
    }

    pub fn clear_reminder(&self, id: String) -> Res<NoteMeta> {
        Ok(self.v().clear_reminder(&id)?.into())
    }

    pub fn mark_reminder_done(&self, id: String, key: String) -> Res<NoteMeta> {
        Ok(self.v().mark_reminder_done(&id, &key)?.into())
    }

    pub fn snooze_reminder(&self, id: String, until_ms: i64) -> Res<NoteMeta> {
        Ok(self.v().snooze_reminder(&id, until_ms)?.into())
    }

    /// The next occurrences of live notes' reminders, soonest first: at most `per_note`
    /// for each note and `limit` in all.
    pub fn upcoming_reminders(&self, limit: u32, per_note: u32) -> Res<Vec<UpcomingReminder>> {
        Ok(self
            .v()
            .upcoming_reminders(limit as usize, per_note as usize)?
            .into_iter()
            .map(|(note_id, at_ms, key)| UpcomingReminder {
                note_id,
                at_ms,
                key,
            })
            .collect())
    }

    /// `remind`: true reminds at 09:00 that day, false drops that reminder, `None` moves it along.
    pub fn set_due(&self, id: String, due: Option<String>, remind: Option<bool>) -> Res<NoteMeta> {
        Ok(self.v().set_due(&id, due.as_deref(), remind)?.into())
    }

    // Personal notebooks
    pub fn set_notebook_personal(&self, id: String, personal: bool) -> Res<()> {
        Ok(self.v().set_notebook_personal(&id, personal)?)
    }

    pub fn agents_see_personal(&self) -> bool {
        self.v().agents_see_personal()
    }

    pub fn set_agents_see_personal(&self, on: bool) -> Res<()> {
        Ok(self.v().set_agents_see_personal(on)?)
    }

    // Templates and the daily note. `date` is `YYYY-MM-DD` and `time` `HH:MM`, both local.
    pub fn set_template(&self, id: String, on: bool) -> Res<NoteMeta> {
        Ok(self.v().set_template(&id, on)?.into())
    }

    /// With no `title`, the template's own.
    pub fn new_from_template(
        &self,
        template_id: String,
        title: Option<String>,
        notebook_id: Option<String>,
        date: String,
        time: String,
    ) -> Res<OpenedNote> {
        Ok(self
            .v()
            .new_from_template(
                &template_id,
                title.as_deref(),
                notebook_id.as_deref(),
                &date,
                &time,
            )?
            .into())
    }

    /// The note titled `date`, made from the daily template if there is none yet.
    pub fn daily_note(
        &self,
        date: String,
        time: String,
        notebook_id: Option<String>,
    ) -> Res<OpenedNote> {
        Ok(self
            .v()
            .daily_note(&date, &time, notebook_id.as_deref())?
            .into())
    }

    /// As chosen, also when that note can't be used any more.
    pub fn daily_template(&self) -> Option<String> {
        self.v().daily_template()
    }

    pub fn set_daily_template(&self, id: Option<String>) -> Res<()> {
        Ok(self.v().set_daily_template(id.as_deref())?)
    }

    // Locked notes. Passwords and keys pass straight through: no copy is kept, none is logged.
    /// Locked notes no held key opens (shown as locked; their content is dropped).
    pub fn locked_away(&self) -> Vec<String> {
        self.v().locked_away()
    }

    pub fn lock_status(&self) -> LockStatus {
        let s = self.v().lock_status();
        LockStatus {
            set_up: s.set_up,
            unlocked: s.unlocked,
            keys: s
                .keys
                .into_iter()
                .map(|k| LockKeyInfo {
                    key_id: k.key_id,
                    hint: k.hint,
                    unlocked: k.unlocked,
                    notes: k.notes,
                })
                .collect(),
        }
    }

    /// `vault_recovery_key` is the sync vault's, so that it opens locked notes too. Without it,
    /// returns a new recovery key to show once. May use the network: not on the main thread.
    pub fn set_up_lock(
        &self,
        password: String,
        hint: Option<String>,
        vault_recovery_key: Option<String>,
    ) -> Res<Option<String>> {
        Ok(self
            .rt
            .set_up_lock(&password, hint.as_deref(), vault_recovery_key.as_deref())?)
    }

    pub fn unlock(&self, password: String) -> Res<()> {
        Ok(self.v().unlock(&password)?)
    }

    pub fn unlock_recovery(&self, key: String) -> Res<()> {
        Ok(self.v().unlock_recovery(&key)?)
    }

    /// Unlocks one key from its 32 bytes (the Touch ID / Face ID copy).
    pub fn unlock_with_key(&self, key_id: String, key: Vec<u8>) -> Res<()> {
        let key = Zeroizing::new(key);
        let key = key
            .as_slice()
            .try_into()
            .map_err(|_| WaymarkError::Invalid {
                message: "that is not this lock's key".into(),
            })?;
        Ok(self.v().unlock_with_key(&key_id, key)?)
    }

    /// An unlocked key's bytes, for the Touch ID / Face ID copy.
    pub fn lock_key_bytes(&self, key_id: String) -> Option<Vec<u8>> {
        self.v().lock_key_bytes(&key_id).map(Vec::from)
    }

    pub fn change_lock_password(&self, old: String, new: String) -> Res<()> {
        Ok(self.v().change_lock_password(&old, &new)?)
    }

    /// Locks locked notes now. They lock even when this throws a failure to save.
    pub fn lock_now(&self) -> Res<()> {
        Ok(self.rt.lock_now()?)
    }

    /// A locked note was used (playback, reading): the idle time starts again.
    pub fn touch_unlocked(&self) {
        self.v().touch_unlocked();
    }

    /// Refused while a syncing device is too old, or can't be checked. May use the network:
    /// not on the main thread.
    pub fn lock_note(&self, id: String) -> Res<NoteMeta> {
        Ok(self.rt.lock_note(&id)?.into())
    }

    pub fn remove_lock(&self, id: String) -> Res<NoteMeta> {
        Ok(self.v().remove_lock(&id)?.into())
    }

    /// Names of other syncing devices too old for locked notes; throws the reason if they
    /// can't be checked. May use the network: not on the main thread.
    pub fn lock_blockers(&self) -> Res<Vec<String>> {
        self.rt.lock_blockers().map_err(sync_err)
    }

    /// `keep` must be the older key (`lock_status().keys[0]`). Returns how many notes moved.
    pub fn merge_lock_keys(&self, keep: String, gone: String) -> Res<u32> {
        Ok(self.v().merge_lock_keys(&keep, &gone)?)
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
        Ok(MediaRef {
            hash,
            kind: kind.into(),
        })
    }

    /// `add_media` into a note: use this whenever the note is known, since a locked note's
    /// file may only be written sealed.
    pub fn add_media_for(&self, note_id: String, bytes: Vec<u8>) -> Res<MediaRef> {
        let (hash, kind) = self.v().add_media_for(&note_id, &bytes)?;
        Ok(MediaRef {
            hash,
            kind: kind.into(),
        })
    }

    /// Never write what this returns for a locked note to disk.
    pub fn media(&self, hash: String) -> Res<ImageData> {
        let (bytes, mime) = self.v().media(&hash)?;
        Ok(ImageData {
            bytes,
            mime: mime.into(),
        })
    }

    // Recognised text and transcripts
    pub fn media_text(&self, note_id: String, hash: String) -> Res<Option<MediaTextRecord>> {
        Ok(self.v().media_text(&note_id, &hash)?.map(Into::into))
    }

    pub fn set_media_text(&self, note_id: String, hash: String, text: MediaTextRecord) -> Res<()> {
        Ok(self.v().set_media_text(&note_id, &hash, &text.into())?)
    }

    /// Images and recordings in notes outside Trash that have no text yet.
    pub fn missing_media_text(&self) -> Res<Vec<MissingMedia>> {
        Ok(self
            .v()
            .missing_media_text()?
            .into_iter()
            .map(|m| MissingMedia {
                note_id: m.note_id,
                hash: m.hash,
                kind: m.kind.into(),
            })
            .collect())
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
        Ok(self
            .v()
            .agent_changes(&id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// The notes that link to this one, newest first.
    pub fn backlinks(&self, id: String) -> Res<Vec<Backlink>> {
        Ok(self
            .v()
            .backlinks(&id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// The notes that say this one's title without linking to it, newest first.
    pub fn unlinked_mentions(&self, id: String) -> Res<Vec<Backlink>> {
        Ok(self
            .v()
            .unlinked_mentions(&id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Makes `src`'s first mention of `target` a link; `false` when there is none to make.
    pub fn link_mention(&self, src: String, target: String) -> Res<bool> {
        Ok(self.v().link_mention(&src, &target)?)
    }

    /// The user finished renaming `id` from `old_title`. `None`: a link can't hold the new
    /// title, so keep `old_title` for the next change.
    pub fn renamed(&self, id: String, old_title: String) -> Res<Option<Renamed>> {
        Ok(self.v().renamed(&id, &old_title)?.map(Into::into))
    }

    /// Makes the notes that link to `old_title` link to the title `id` has now. Empty when none
    /// was changed: the links still work, a link can't hold the new title, or no note that has
    /// them can be read. `renamed` tells which; on its `None` keep `old_title`.
    pub fn rename_links(&self, id: String, old_title: String) -> Res<Vec<LinkEdit>> {
        Ok(self
            .v()
            .rename_links(&id, &old_title)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Puts the links back and keeps what was typed since; the ids of the notes it changed.
    pub fn undo_rename_links(&self, edits: Vec<LinkEdit>) -> Res<Vec<String>> {
        let edits: Vec<_> = edits.into_iter().map(Into::into).collect();
        Ok(self.v().undo_rename_links(&edits)?)
    }

    pub fn on_rename(&self) -> OnRename {
        self.v().on_rename().into()
    }

    pub fn set_on_rename(&self, on: OnRename) -> Res<()> {
        Ok(self.v().set_on_rename(on.into())?)
    }

    /// The note's versions, newest first, a page at a time; `before` is the oldest version
    /// already shown.
    pub fn history(&self, id: String, before: Option<String>) -> Res<Vec<NoteVersion>> {
        Ok(self
            .v()
            .history(&id, before.as_deref())?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn version_text(&self, id: String, version: String) -> Res<String> {
        Ok(self.v().version_text(&id, &version)?)
    }

    /// What changed in the note's text from `version` to now.
    pub fn version_changes(&self, id: String, version: String) -> Res<Vec<DiffLine>> {
        Ok(self
            .v()
            .version_changes(&id, &version)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Writes the text at `version` back as a new edit.
    pub fn restore_version(&self, id: String, version: String) -> Res<NoteMeta> {
        Ok(self.v().restore_version(&id, &version)?.into())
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

    pub fn agent_meta_changes(&self, id: String) -> Res<Vec<AgentMetaChange>> {
        Ok(self
            .v()
            .agent_meta_changes(&id)?
            .into_iter()
            .map(Into::into)
            .collect())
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

    /// Returns the recovery key of an account made here until `recovery_key_saved`: show it.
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

    /// The recovery key of an account made here that nobody said they saved. Ask at launch.
    pub fn unsaved_recovery_key(&self) -> Option<UnsavedKey> {
        let k = self.rt.unsaved_recovery_key()?;
        Some(UnsavedKey {
            key: k.key,
            server: k.server,
            user: k.user,
        })
    }

    /// The person saved this recovery key: nothing of it stays here.
    pub fn recovery_key_saved(&self, key: String) {
        self.rt.recovery_key_saved(&key);
    }

    /// Whether quitting would lose a recovery key that the Keychain didn't take.
    pub fn recovery_key_at_risk(&self) -> bool {
        self.rt.recovery_key_at_risk()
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

// Imports. A scan stays here (by id) so note bodies don't cross to Swift and back.

struct Scan {
    items: Vec<import::ImportItem>,
    locked: u32,
    trashed: u32,
    commit_message: &'static str,
    /// Made by the first `import_one`: it remembers the notebooks it created.
    session: Option<import::ImportSession>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ImportIssue {
    pub note_title: String,
    pub message: String,
    pub note_id: Option<String>,
}

impl From<import::ImportIssue> for ImportIssue {
    fn from(i: import::ImportIssue) -> Self {
        ImportIssue {
            note_title: i.note_title,
            message: i.message,
            note_id: i.note_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ImportPreview {
    pub notes: u32,
    pub notebooks: u32,
    pub images: u32,
    pub recordings: u32,
    pub tags: u32,
    pub already_imported: u32,
    pub skipped_locked: u32,
    pub trashed_available: u32,
    pub possible_duplicates: u32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AccountRecord {
    pub id: String,
    pub name: String,
    pub note_count: u32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ScanRecord {
    pub scan_id: u64,
    /// How many notes `import_one` takes (indexes `0..count`).
    pub count: u32,
    pub issues: Vec<ImportIssue>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AppleNotesScanRecord {
    pub scan: ScanRecord,
    pub accounts: Vec<AccountRecord>,
    /// Titles of password-protected notes, which are skipped.
    pub locked: Vec<String>,
    pub unsupported_version: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ImportOptionsRecord {
    #[uniffi(default = Some("From Apple Notes"))]
    pub root_name: Option<String>,
    #[uniffi(default = true)]
    pub keep_dates: bool,
    #[uniffi(default = false)]
    pub include_trashed: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ImportAttachmentRecord {
    /// None when the file wasn't found, or the core already holds its bytes.
    pub path: Option<String>,
    pub is_image: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum WriteOutcomeRecord {
    Created {
        note_id: String,
        issues: Vec<ImportIssue>,
    },
    AlreadyImported,
    Failed {
        issue: ImportIssue,
    },
}

/// A new owner-only temp folder, removed on drop: the copy of Apple Notes' store goes here.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<Self> {
        // The clock only ticks in microseconds here: two scans at once need the count.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = format!("waymark-notes-{}-{nanos}-{n}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // Not recursive: fails if something is already there.
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(TempDir(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Session {
    fn scans(&self) -> MutexGuard<'_, HashMap<u64, Scan>> {
        self.scans.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn keep(&self, scan: Scan, issues: Vec<import::ImportIssue>) -> ScanRecord {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let scan_id = NEXT.fetch_add(1, Ordering::Relaxed);
        let count = scan.items.len() as u32;
        self.scans().insert(scan_id, scan);
        ScanRecord {
            scan_id,
            count,
            issues: issues.into_iter().map(Into::into).collect(),
        }
    }
}

fn no_scan() -> WaymarkError {
    WaymarkError::NotFound {
        message: "that import is no longer open".into(),
    }
}

#[uniffi::export]
impl Session {
    /// Reads a copy of the Notes store in `container`; the copy is deleted before returning.
    pub fn scan_apple_notes(
        &self,
        container: String,
        include_trashed: bool,
    ) -> Res<AppleNotesScanRecord> {
        let container = Path::new(&container);
        let tmp = TempDir::new().map_err(waymark_core::Error::from)?;
        let copy = apple_notes::copy_store(container, &tmp.0)?;
        let opts = apple_notes::ScanOptions { include_trashed };
        let found = apple_notes::scan(&copy, container, &opts)?;
        let scan = Scan {
            items: found.items,
            locked: found.locked.len() as u32,
            trashed: found.trashed as u32,
            commit_message: "import:applenotes",
            session: None,
        };
        Ok(AppleNotesScanRecord {
            scan: self.keep(scan, found.issues),
            accounts: found
                .accounts
                .into_iter()
                .map(|a| AccountRecord {
                    id: a.id,
                    name: a.name,
                    note_count: a.note_count as u32,
                })
                .collect(),
            locked: found.locked,
            unsupported_version: found.unsupported_version,
        })
    }

    pub fn scan_markdown_folder(&self, path: String) -> Res<ScanRecord> {
        let dir = Path::new(&path);
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned());
        let (items, issues) = import::read_markdown_folder(dir, &name.unwrap_or_default())?;
        let scan = Scan {
            items,
            locked: 0,
            trashed: 0,
            commit_message: "import:folder",
            session: None,
        };
        Ok(self.keep(scan, issues))
    }

    pub fn import_preview(&self, scan_id: u64) -> Res<ImportPreview> {
        let scans = self.scans();
        let scan = scans.get(&scan_id).ok_or_else(no_scan)?;
        let p = import::preview(&self.v(), &scan.items, scan.locked as usize);
        Ok(ImportPreview {
            notes: p.notes as u32,
            notebooks: p.notebooks as u32,
            images: p.images as u32,
            recordings: p.recordings as u32,
            tags: p.tags as u32,
            already_imported: p.already_imported as u32,
            skipped_locked: p.skipped_locked as u32,
            // The scan's count: trashed notes are only in `items` when asked for.
            trashed_available: scan.trashed,
            possible_duplicates: p.possible_duplicates as u32,
        })
    }

    pub fn scan_attachments(&self, scan_id: u64, index: u32) -> Res<Vec<ImportAttachmentRecord>> {
        let scans = self.scans();
        let item = scans
            .get(&scan_id)
            .and_then(|s| s.items.get(index as usize))
            .ok_or_else(no_scan)?;
        Ok(item
            .attachments
            .iter()
            .map(|a| ImportAttachmentRecord {
                path: (a.path.as_ref())
                    .filter(|_| a.bytes.is_none())
                    .map(|p| p.to_string_lossy().into_owned()),
                is_image: a.kind == import::AttachmentKind::Image,
            })
            .collect())
    }

    /// Writes one note. `attachment_bytes[n]` replaces attachment `n`'s file (converted
    /// images); where None or missing, the core reads the file itself.
    pub fn import_one(
        &self,
        scan_id: u64,
        index: u32,
        opts: ImportOptionsRecord,
        attachment_bytes: Vec<Option<Vec<u8>>>,
    ) -> Res<WriteOutcomeRecord> {
        let mut scans = self.scans();
        let scan = scans.get_mut(&scan_id).ok_or_else(no_scan)?;
        let mut item = scan
            .items
            .get(index as usize)
            .cloned()
            .ok_or_else(no_scan)?;
        for (a, bytes) in item.attachments.iter_mut().zip(attachment_bytes) {
            a.bytes = bytes.or(a.bytes.take());
        }
        // Files are read before the vault is locked: saves, sync and agents mustn't wait on a
        // large attachment. One that's too big or unreadable keeps its path for the core to report.
        if !self.v().was_imported(&item.source) {
            for a in &mut item.attachments {
                use import::AttachmentKind::{Audio, Image};
                if a.bytes.is_none()
                    && matches!(a.kind, Image | Audio)
                    && let Some(path) = &a.path
                    && std::fs::metadata(path)
                        .is_ok_and(|m| m.len() <= waymark_core::MAX_AUDIO_BYTES as u64)
                {
                    a.bytes = std::fs::read(path).ok();
                }
            }
        }
        let title = item.title.clone();
        let mut v = self.v();
        let session = match &mut scan.session {
            Some(s) => s,
            none => none.insert(import::ImportSession::new(
                &mut v,
                import::ImportOptions {
                    root_name: opts.root_name,
                    keep_dates: opts.keep_dates,
                    include_trashed: opts.include_trashed,
                    commit_message: scan.commit_message.into(),
                },
            )?),
        };
        Ok(match session.write(&mut v, item) {
            Ok(import::WriteOutcome::Created(meta)) => WriteOutcomeRecord::Created {
                note_id: meta.id,
                issues: session.issues.drain(..).map(Into::into).collect(),
            },
            Ok(import::WriteOutcome::AlreadyImported) => WriteOutcomeRecord::AlreadyImported,
            Ok(import::WriteOutcome::Failed(i)) => WriteOutcomeRecord::Failed { issue: i.into() },
            // The title is only known here, so report it with the note instead of throwing.
            Err(e) => WriteOutcomeRecord::Failed {
                issue: ImportIssue {
                    note_title: title,
                    message: e.to_string(),
                    note_id: None,
                },
            },
        })
    }

    pub fn drop_scan(&self, scan_id: u64) {
        self.scans().remove(&scan_id);
    }
}

/// The vault folder both apps use by default.
#[uniffi::export]
pub fn default_data_dir() -> String {
    waymark_core::agent::default_data_dir()
        .to_string_lossy()
        .into_owned()
}
