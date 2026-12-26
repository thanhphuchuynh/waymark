use serde::{Deserialize, Serialize};

use crate::{DueBucket, MediaKind, Reminder, ReminderView};

pub type NoteId = String;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    OnHold,
    Completed,
    Dropped,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::OnHold => "on_hold",
            Status::Completed => "completed",
            Status::Dropped => "dropped",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        match s {
            "active" => Some(Status::Active),
            "on_hold" | "onhold" => Some(Status::OnHold),
            "completed" => Some(Status::Completed),
            "dropped" => Some(Status::Dropped),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteMeta {
    pub id: NoteId,
    pub title: String,
    pub notebook_id: Option<String>,
    pub tags: Vec<String>,
    pub status: Option<Status>,
    pub pinned: bool,
    pub trashed: bool,
    pub created_at: i64,
    pub updated_at: i64,
    /// Has an agent edit the user hasn't reviewed (Keep / Undo agent edit) yet.
    #[serde(default)]
    pub agent: bool,
    /// Where an imported note came from, e.g. `applenotes:<uuid>`.
    #[serde(default)]
    pub source: Option<String>,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub reminder: Option<Reminder>,
    /// Was Personal when it went to the Trash: stays private there, and returns to Personal
    /// if its notebook is gone by the time it is restored.
    #[serde(default)]
    pub personal_trash: bool,
    /// Locked: the body is sealed with a lock key, and this metadata lives in the workspace.
    #[serde(default)]
    pub locked: bool,
    /// New notes can be made from it. A template shows no `due` or `reminder`: the stored
    /// ones wait until it stops being one. Never set on a locked note.
    #[serde(default)]
    pub template: bool,
}

/// Machine-made text for an image or recording, stored in the note under the file's hash.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MediaText {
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// When a word is spoken; `from`/`to` are UTF-16 offsets into the transcript's `text`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub start_ms: u32,
    pub end_ms: u32,
    pub from: u32,
    pub to: u32,
}

/// An image or recording referenced by a note that has no `MediaText` yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingMedia {
    pub note_id: NoteId,
    pub hash: String,
    pub kind: MediaKind,
}

/// A whole note to be created in one save (imports).
#[derive(Clone, Debug, Default)]
pub struct NewNote {
    pub title: String,
    pub body: String,
    pub notebook_id: Option<String>,
    pub tags: Vec<String>,
    pub status: Option<Status>,
    pub pinned: bool,
    pub trashed: bool,
    /// None = now.
    pub created_at: Option<i64>,
    /// None = `created_at`.
    pub updated_at: Option<i64>,
    pub source: Option<String>,
    pub commit_message: Option<String>,
}

/// A note that links to, or mentions, another one: the line, cut around `hit`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Backlink {
    pub id: String,
    pub title: String,
    pub notebook_id: Option<String>,
    pub updated_at: i64,
    pub before: String,
    /// The link's text, without its brackets.
    pub hit: String,
    pub after: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteSummary {
    pub meta: NoteMeta,
    pub snippet: String,
    /// Set when a search matched no title or body text, only text made from an image or recording.
    pub found_in: Option<FoundIn>,
    /// What the reminder is doing now; `None` when there is none or it is finished.
    pub reminder: Option<ReminderView>,
    pub due_bucket: Option<DueBucket>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FoundIn {
    Image,
    Recording,
}

/// UTF-16 code-unit offsets into the body as it was BEFORE this batch.
/// A batch is sorted by `from`, non-overlapping.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextChange {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MetaPatch {
    pub notebook_id: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    pub status: Option<Option<Status>>,
    pub pinned: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notebook {
    pub id: String,
    pub name: String,
    pub children: Vec<Notebook>,
    /// In the Personal space: set on this notebook or inherited from one above it.
    #[serde(default)]
    pub personal: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TagDef {
    pub name: String,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct NoteFilter {
    /// Includes descendant notebooks.
    pub notebook_id: Option<String>,
    pub tag: Option<String>,
    pub status: Option<Status>,
    /// false = live notes, true = Trash.
    #[serde(default)]
    pub trashed: bool,
}

pub fn new_id() -> NoteId {
    uuid::Uuid::now_v7().to_string()
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// One change an agent made to a note. Versions are `NoteDoc::version` strings; `before` is
/// empty when the agent created the note.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentEdit {
    pub agent: String,
    pub at: i64,
    pub before: String,
    pub after: String,
}

/// Agent edit records kept per note.
pub const AGENT_EDITS_KEPT: usize = 20;
