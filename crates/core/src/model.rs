use serde::{Deserialize, Serialize};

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
    /// Last changed by an agent through MCP (amber dot in the app); cleared by the user's next edit.
    #[serde(default)]
    pub agent: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteSummary {
    pub meta: NoteMeta,
    pub snippet: String,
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

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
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
