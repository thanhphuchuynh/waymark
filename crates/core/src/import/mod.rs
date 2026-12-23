//! Imports: a source is read into `ImportItem`s, and each is written as one complete note.
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;

use crate::{MAX_AUDIO_BYTES, MediaKind, NewNote, NoteFilter, NoteMeta, Notebook, Result, Vault};

pub mod apple_notes;
mod folder;
pub use folder::read_markdown_folder;

/// A note to import. `body` holds `\u{FFFC}<n>\u{FFFC}` where `attachments[n]` goes.
#[derive(Clone, Debug, Default)]
pub struct ImportItem {
    pub source: String,
    pub title: String,
    pub body: String,
    pub folder_path: Vec<String>,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub trashed: bool,
    pub created_at: Option<i64>,
    pub updated_at: Option<i64>,
    pub attachments: Vec<ImportAttachment>,
    /// Problems the scan found in this note, reported only if it gets created.
    pub issues: Vec<String>,
}

/// `bytes` wins over `path`; neither means the file wasn't found.
#[derive(Clone, Debug)]
pub struct ImportAttachment {
    pub kind: AttachmentKind,
    pub name: String,
    pub path: Option<PathBuf>,
    pub bytes: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    Audio,
    Link(String),
    /// What it is, e.g. "PDF".
    Unsupported(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportIssue {
    pub note_title: String,
    pub message: String,
    pub note_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ImportOptions {
    /// The notebook everything goes into; None = top level.
    pub root_name: Option<String>,
    pub keep_dates: bool,
    pub include_trashed: bool,
    pub commit_message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportPreview {
    pub notes: usize,
    pub notebooks: usize,
    pub images: usize,
    pub recordings: usize,
    pub tags: usize,
    pub already_imported: usize,
    pub skipped_locked: usize,
    pub trashed_available: usize,
    /// Folder imports: same title and created date as an existing note.
    pub possible_duplicates: usize,
}

#[derive(Debug)]
pub enum WriteOutcome {
    Created(NoteMeta),
    AlreadyImported,
    Failed(ImportIssue),
}

/// Counts for the Preview step. Trashed items count only in `trashed_available`.
pub fn preview(vault: &Vault, items: &[ImportItem], skipped_locked: usize) -> ImportPreview {
    const DAY_MS: i64 = 24 * 3600 * 1000;
    let day = |ms: i64| ms.div_euclid(DAY_MS);
    // A failed index read only loses the duplicate warning.
    let existing: BTreeSet<(String, i64)> = vault
        .list_notes(&NoteFilter::default())
        .unwrap_or_default()
        .into_iter()
        .map(|s| (s.meta.title, day(s.meta.created_at)))
        .collect();
    let mut p = ImportPreview {
        skipped_locked,
        ..Default::default()
    };
    let (mut books, mut tags) = (BTreeSet::new(), BTreeSet::new());
    for i in items {
        let seen = vault.was_imported(&i.source);
        p.already_imported += usize::from(seen);
        if i.trashed {
            p.trashed_available += 1;
            continue;
        }
        p.notes += 1;
        books.extend((1..=i.folder_path.len()).map(|n| &i.folder_path[..n]));
        tags.extend(i.tags.iter().map(|t| t.trim().to_lowercase()));
        for a in &i.attachments {
            match a.kind {
                AttachmentKind::Image => p.images += 1,
                AttachmentKind::Audio => p.recordings += 1,
                _ => {}
            }
        }
        if !seen
            && i.source.starts_with("folder:")
            && i.created_at
                .is_some_and(|c| existing.contains(&(i.title.clone(), day(c))))
        {
            p.possible_duplicates += 1;
        }
    }
    p.notebooks = books.len();
    p.tags = tags.len();
    p
}

fn find<'a>(books: &'a [Notebook], id: &str) -> Option<&'a Notebook> {
    books.iter().find_map(|b| {
        if b.id == id {
            Some(b)
        } else {
            find(&b.children, id)
        }
    })
}

pub struct ImportSession {
    opts: ImportOptions,
    /// Notebook path (root included) → id.
    books: HashMap<Vec<String>, String>,
    /// Problems on notes that were created.
    pub issues: Vec<ImportIssue>,
}

impl ImportSession {
    /// Notebooks are created (or reused by name) when the first note needs them.
    pub fn new(_vault: &mut Vault, opts: ImportOptions) -> Result<Self> {
        Ok(ImportSession {
            opts,
            books: HashMap::new(),
            issues: vec![],
        })
    }

    fn notebook(&mut self, vault: &mut Vault, folders: &[String]) -> Result<Option<String>> {
        let path: Vec<String> = self.opts.root_name.iter().chain(folders).cloned().collect();
        let mut parent: Option<String> = None;
        for n in 1..=path.len() {
            let id = match self.books.get(&path[..n]) {
                Some(id) => id.clone(),
                None => {
                    let name = &path[n - 1];
                    let tree = vault.notebooks();
                    let siblings = match &parent {
                        Some(p) => find(&tree, p).map_or(&[][..], |b| &b.children),
                        None => &tree,
                    };
                    let id = match siblings.iter().find(|b| &b.name == name) {
                        Some(b) => b.id.clone(),
                        None => vault.create_notebook(name, parent.as_deref())?,
                    };
                    self.books.insert(path[..n].to_vec(), id.clone());
                    id
                }
            };
            parent = Some(id);
        }
        Ok(parent)
    }

    pub fn write(&mut self, vault: &mut Vault, item: ImportItem) -> Result<WriteOutcome> {
        if vault.was_imported(&item.source) {
            return Ok(WriteOutcome::AlreadyImported);
        }
        let failed = |message: String| {
            Ok(WriteOutcome::Failed(ImportIssue {
                note_title: item.title.clone(),
                message,
                note_id: None,
            }))
        };
        if item.trashed && !self.opts.include_trashed {
            return failed("Not imported: it is in Recently Deleted".into());
        }
        let mut body = item.body.clone();
        let mut problems = item.issues.clone();
        for (n, a) in item.attachments.iter().enumerate() {
            let text = markdown(vault, a).unwrap_or_else(|problem| {
                problems.push(problem);
                String::new()
            });
            body = body.replace(&format!("\u{FFFC}{n}\u{FFFC}"), &text);
        }
        // Trashed notes get no notebook: their folder is the source's trash.
        let notebook_id = if item.trashed {
            None
        } else {
            self.notebook(vault, &item.folder_path)?
        };
        let keep = self.opts.keep_dates;
        let new = NewNote {
            title: item.title.clone(),
            body,
            notebook_id,
            tags: item.tags.clone(),
            status: None,
            pinned: item.pinned,
            trashed: item.trashed,
            created_at: item.created_at.filter(|_| keep),
            updated_at: item.updated_at.filter(|_| keep),
            source: Some(item.source.clone()),
            commit_message: Some(self.opts.commit_message.clone()),
        };
        // Not retried: the note may exist even when this fails, and a retry would duplicate it.
        match vault.create_complete_note(&new) {
            Ok(meta) => {
                self.issues
                    .extend(problems.into_iter().map(|message| ImportIssue {
                        note_title: item.title.clone(),
                        message,
                        note_id: Some(meta.id.clone()),
                    }));
                Ok(WriteOutcome::Created(meta))
            }
            Err(e) => failed(e.to_string()),
        }
    }
}

/// What replaces the attachment's placeholder, or why it can't be imported.
fn markdown(vault: &mut Vault, a: &ImportAttachment) -> std::result::Result<String, String> {
    let name = a.name.replace(['[', ']', '\n'], "");
    let what = match &a.kind {
        AttachmentKind::Image => "Image",
        AttachmentKind::Audio => "Recording",
        AttachmentKind::Link(url) => {
            let text = if name.is_empty() { url } else { &name };
            return Ok(if url.contains([' ', '(', ')']) {
                format!("[{text}](<{url}>)")
            } else {
                format!("[{text}]({url})")
            });
        }
        AttachmentKind::Unsupported(what) => {
            return Err(format!("{what} not imported: {}", a.name));
        }
    };
    let refused = |e: &dyn std::fmt::Display| format!("{what} not imported: {} ({e})", a.name);
    let read;
    let bytes = match (&a.bytes, &a.path) {
        (Some(b), _) => b,
        (None, Some(path)) => {
            let missing = |_| format!("{what} not found: {}", a.name);
            // Checked before reading: don't load a huge file only to refuse it.
            if fs::metadata(path).map_err(missing)?.len() > MAX_AUDIO_BYTES as u64 {
                return Err(refused(&"over 200 MB"));
            }
            read = fs::read(path).map_err(missing)?;
            &read
        }
        (None, None) => return Err(format!("{what} not found: {}", a.name)),
    };
    let (hash, kind) = vault.add_media(bytes).map_err(|e| refused(&e))?;
    Ok(match kind {
        MediaKind::Image => format!("![](wm-img://{hash})"),
        MediaKind::Audio => format!("![{name}](wm-audio://{hash})"),
    })
}
