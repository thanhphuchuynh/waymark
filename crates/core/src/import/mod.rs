//! Imports: a source is read into `ImportItem`s, and each is written as one complete note.
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::now_ms;
use crate::reminder::date_in;
use crate::workspace::nfc;
use crate::{
    Error, MAX_AUDIO_BYTES, MediaKind, NewNote, NoteFilter, NoteMeta, Notebook, Result, Status,
    Vault, links,
};

pub mod apple_notes;
mod folder;
pub mod inkdrop;
mod text;
pub use folder::*;

/// A note to import. `body` holds `\u{FFFC}<n>\u{FFFC}` where `attachments[n]` goes.
#[derive(Clone, Debug, Default)]
pub struct ImportItem {
    /// Where it came from, e.g. `folder:Notes/a.md`. Empty: a loose file, which may come again.
    pub source: String,
    pub title: String,
    pub body: String,
    pub folder_path: Vec<String>,
    pub tags: Vec<String>,
    pub status: Option<Status>,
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
    /// The text it came from: goes back in when the file can't. Empty: nothing does.
    pub original: String,
    pub alt: String,
    /// An id to fetch the bytes by, where there is no path.
    pub remote: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    Audio,
    Link(String),
    /// Already in the media store, by its hash.
    Stored(MediaKind, String),
    /// What it is, e.g. "PDF".
    Unsupported(String),
}

/// What reading a source gives.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// What is in the source's trash comes last.
    pub items: Vec<ImportItem>,
    /// How many of them.
    pub trashed: usize,
    pub issues: Vec<ImportIssue>,
    /// The notebook offered for everything: "From Inkdrop", "From <folder>".
    pub root_name: String,
    pub commit_message: &'static str,
    pub tag_colors: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssue {
    pub note_title: String,
    pub message: String,
    pub note_id: Option<String>,
}

/// About a file or a note that has no id here yet.
fn issue(title: &str, message: impl Into<String>) -> ImportIssue {
    ImportIssue {
        note_title: title.into(),
        message: message.into(),
        note_id: None,
    }
}

#[derive(Clone, Debug, Default)]
pub struct ImportOptions {
    /// The notebook everything goes into; None = top level.
    pub root_name: Option<String>,
    /// Where the top level is; None = the vault's.
    pub notebook_id: Option<String>,
    /// Colours for the tags Waymark doesn't have yet.
    pub tag_colors: HashMap<String, String>,
    pub keep_dates: bool,
    pub include_trashed: bool,
    pub commit_message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub notes: usize,
    pub notebooks: usize,
    pub images: usize,
    pub recordings: usize,
    pub tags: usize,
    pub already_imported: usize,
    pub skipped_locked: usize,
    pub trashed_available: usize,
    /// Same title and created date as an existing note.
    pub possible_duplicates: usize,
}

#[derive(Debug)]
pub enum WriteOutcome {
    Created(NoteMeta),
    AlreadyImported,
    Failed(ImportIssue),
}

/// Counts for the Preview step. Trashed items count only in `trashed_available`.
pub fn preview(
    vault: &mut Vault,
    items: &[ImportItem],
    skipped_locked: usize,
) -> Result<ImportPreview> {
    const DAY_MS: i64 = 24 * 3600 * 1000;
    let day = |ms: i64| ms.div_euclid(DAY_MS);
    vault.heal_imported_sources()?;
    let existing: BTreeSet<(String, i64)> = vault
        .list_notes(&NoteFilter::default())?
        .into_iter()
        .map(|s| (links::key(&s.meta.title), day(s.meta.created_at)))
        .collect();
    let mut p = ImportPreview {
        skipped_locked,
        ..Default::default()
    };
    let (mut books, mut tags) = (BTreeSet::new(), BTreeSet::new());
    // One that is in several notes is stored once.
    let mut files: HashSet<&OsStr> = HashSet::new();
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
            let path = a.path.as_deref().map(Path::as_os_str);
            let id = path.or(a.remote.as_deref().map(OsStr::new));
            if a.bytes.is_none() && !id.is_some_and(|id| files.insert(id)) {
                continue;
            }
            match a.kind {
                AttachmentKind::Image => p.images += 1,
                AttachmentKind::Audio => p.recordings += 1,
                _ => {}
            }
        }
        if !seen
            && i.created_at
                .is_some_and(|c| existing.contains(&(links::key(&i.title), day(c))))
        {
            p.possible_duplicates += 1;
        }
    }
    p.notebooks = books.len();
    p.tags = tags.len();
    Ok(p)
}

/// Two folders of one name have the same source ids. This lists the files that stay out although the
/// note with their id has another created date and another text: most likely it is from the other
/// folder. Nothing is said of a note that is deleted or locked, or that has the import's own date.
pub fn look_alikes(vault: &mut Vault, items: &[ImportItem]) -> Result<Vec<ImportIssue>> {
    const ONE_BY_ONE: usize = 10;
    // A folder and a vault of one name are the same: see `Vault::was_imported`.
    let path = |source: &str| match source.split_once(':') {
        Some(("folder" | "obsidian", path)) => Some(nfc(path)),
        _ => None,
    };
    let mut here: HashMap<String, Vec<NoteMeta>> = HashMap::new();
    for s in vault.list_notes(&NoteFilter::default())? {
        if let Some(path) = s.meta.source.as_deref().and_then(path) {
            here.entry(path).or_default().push(s.meta);
        }
    }
    let mut out = vec![];
    'items: for i in items {
        let Some(path) = path(&i.source) else {
            continue;
        };
        // More than one if two computers imported it before they synced.
        let Some(notes) = here.get(&path) else {
            continue;
        };
        for note in notes {
            if !is_another(vault, note, i)? {
                continue 'items;
            }
        }
        out.push(ImportIssue {
            note_title: i.title.clone(),
            message: format!(
                "Not imported: a note from “{path}” is already here, with another date and text. \
                 If you changed the file since, that is all: a note already here isn't updated. \
                 If this is another folder of the same name, rename it and import it again."
            ),
            note_id: Some(notes[0].id.clone()),
        });
    }
    if out.len() > ONE_BY_ONE {
        let folder = items.iter().find_map(|i| path(&i.source));
        let folder = folder.as_deref().and_then(|p| p.split('/').next());
        let message = format!(
            "Not imported: {} files. Notes from files of the same names are already here, with \
             other dates and texts. If you changed the files since, that is all: notes already \
             here aren't updated. If this is another folder of the same name, rename it and \
             import it again.",
            out.len()
        );
        out = vec![issue(folder.unwrap_or_default(), message)];
    }
    Ok(out)
}

/// Whether `note`, imported under the id of `item`, was another file: both its date and its text
/// differ. `false` where that can't be told.
fn is_another(vault: &mut Vault, note: &NoteMeta, item: &ImportItem) -> Result<bool> {
    // Some disks keep even seconds only.
    let near = |a: i64, b: i64| a.abs_diff(b) <= 2_000;
    // An id holds the time it was made at. Without "Keep dates" that is the note's date too.
    let made = uuid::Uuid::parse_str(&note.id).ok();
    let made = made.and_then(|id| id.get_timestamp()).map(|t| t.to_unix());
    let dated = made.is_some_and(|(s, _)| !near(s as i64 * 1000, note.created_at));
    let same_date = item.created_at.is_none_or(|c| near(c, note.created_at));
    if note.locked || !dated || same_date {
        return Ok(false);
    }
    // As `ImportSession::write` makes the text, but without storing a picture.
    let mut links = vec![];
    for a in &item.attachments {
        let kept = matches!(a.kind, AttachmentKind::Image | AttachmentKind::Audio)
            && (a.path.is_some() || a.bytes.is_some());
        links.push(match kept {
            true => Some("\0".into()),
            false => markdown(vault, a)?.ok(),
        });
    }
    let text = fill(&item.body, &item.attachments, &links);
    let here = vault.index.note(&note.id)?;
    Ok(here.is_some_and(|(_, body)| without_media(&body) != without_media(&text)))
}

/// `body` with a `\0` for each picture and recording.
fn without_media(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((before, after)) = rest.split_once("](wm-") {
        let Some((_, after)) = after.split_once(')') else {
            break;
        };
        out += before.rfind("![").map_or(before, |at| &before[..at]);
        out.push('\0');
        rest = after;
    }
    out + rest
}

/// The result of an import as a note in Inbox, or in Personal unless all it names is known to be
/// open: agents read what is in Inbox.
pub fn write_log(vault: &mut Vault, created: usize, issues: &[ImportIssue]) -> Result<NoteMeta> {
    const MAX_LINES: usize = 2000;
    let (now, zone) = vault.clock();
    let today = date_in(now, &zone).map(|d| d.to_string());
    let mut body = format!(
        "Imported {created} note{}\n",
        if created == 1 { "" } else { "s" }
    );
    if !issues.is_empty() {
        body += "\n## Things to check\n\n";
    }
    for i in issues.iter().take(MAX_LINES) {
        let line = format!("{}: {}", i.note_title, i.message);
        body += &format!("- {}\n", line.replace('\n', " "));
    }
    if issues.len() > MAX_LINES {
        body += &format!("\nand {} more\n", issues.len() - MAX_LINES);
    }
    let mut open = HashSet::new();
    let mut any_private = !vault.personal_books().is_empty();
    for trashed in [false, true] {
        let all = NoteFilter {
            trashed,
            ..Default::default()
        };
        for s in vault.list_notes(&all)? {
            if vault.is_private(&s.meta) {
                any_private = true;
            } else if !s.meta.locked {
                open.insert(s.meta.id);
            }
        }
    }
    // Without an id it is a file that was skipped, or a note that wasn't made: it may have been
    // meant for Personal, if there is one.
    let private = (issues.iter().map(|i| i.note_id.as_ref()))
        .any(|id| id.map_or(any_private, |id| !open.contains(id)));
    let notebook_id = match private {
        true => Some(vault.personal_home()?),
        false => None,
    };
    vault.create_complete_note(&NewNote {
        title: format!("Import log {}", today.unwrap_or_default()),
        body,
        notebook_id,
        ..Default::default()
    })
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
    pub fn new(vault: &mut Vault, opts: ImportOptions) -> Result<Self> {
        vault.heal_imported_sources()?;
        Ok(ImportSession {
            opts,
            books: HashMap::new(),
            issues: vec![],
        })
    }

    fn notebook(&mut self, vault: &mut Vault, folders: &[String]) -> Result<Option<String>> {
        let path: Vec<String> = self.opts.root_name.iter().chain(folders).cloned().collect();
        // Deleted meanwhile: the notes that follow were going there too.
        let gone = || Error::NotFound("the notebook for these notes is no longer there".into());
        let mut parent = self.opts.notebook_id.clone();
        for n in 1..=path.len() {
            if parent.as_ref().is_some_and(|p| !vault.workspace.exists(p)) {
                return Err(gone());
            }
            let id = match self.books.get(&path[..n]) {
                Some(id) => id.clone(),
                None => {
                    let name = &path[n - 1];
                    let tree = vault.notebooks();
                    let siblings = match &parent {
                        Some(p) => find(&tree, p).map_or(&[][..], |b| &b.children),
                        None => &tree,
                    };
                    let same = |b: &&Notebook| links::key(&b.name) == links::key(name);
                    // The exact name first, then the Personal one: agents may read the other.
                    let rank = |b: &&Notebook| (b.name != *name, !b.personal);
                    let id = match siblings.iter().filter(same).min_by_key(rank) {
                        Some(b) => b.id.clone(),
                        None => vault.create_notebook(name, parent.as_deref())?,
                    };
                    self.books.insert(path[..n].to_vec(), id.clone());
                    id
                }
            };
            parent = Some(id);
        }
        match parent {
            Some(id) if !vault.workspace.exists(&id) => Err(gone()),
            parent => Ok(parent),
        }
    }

    /// `Err` stops the import: the disk is full, say. This note wasn't made, and the next run
    /// starts with it. `Failed` is about this note only.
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
        let mut problems = item.issues.clone();
        let mut links = vec![];
        for a in &item.attachments {
            links.push(match markdown(vault, a)? {
                Ok(link) => Some(link),
                Err(problem) => {
                    problems.push(problem);
                    None
                }
            });
        }
        let body = fill(&item.body, &item.attachments, &links);
        // Trashed notes get no notebook: their folder is the source's trash.
        let notebook_id = if item.trashed {
            None
        } else {
            self.notebook(vault, &item.folder_path)?
        };
        let tags: HashSet<String> = item.tags.iter().map(|t| tag_name(t)).collect();
        let colors: Vec<(String, String)> = (self.opts.tag_colors.iter())
            .map(|(tag, color)| (tag_name(tag), color.clone()))
            .filter(|(tag, _)| tags.contains(tag) && !vault.workspace.has_tag(tag))
            .collect();
        // One in the future would keep the note at the top of the list until then.
        let now = now_ms();
        let date = |of: Option<i64>| of.filter(|_| self.opts.keep_dates).map(|d| d.min(now));
        let new = NewNote {
            title: item.title.clone(),
            body,
            notebook_id,
            tags: item.tags.clone(),
            status: item.status,
            pinned: item.pinned,
            trashed: item.trashed,
            created_at: date(item.created_at),
            updated_at: date(item.updated_at),
            source: Some(item.source.clone()).filter(|s| !s.is_empty()),
            commit_message: Some(self.opts.commit_message.clone()),
        };
        let meta = match vault.create_complete_note(&new) {
            Ok(meta) => meta,
            Err(e @ (Error::Io(_) | Error::Sqlite(_))) => return Err(e),
            Err(e) => return failed(e.to_string()),
        };
        for (tag, color) in colors {
            // The note is there. A colour that can't be saved now goes with the next save.
            let _ = vault.set_tag_color(&tag, &color);
        }
        self.issues
            .extend(problems.into_iter().map(|message| ImportIssue {
                note_title: item.title.clone(),
                message,
                note_id: Some(meta.id.clone()),
            }));
        Ok(WriteOutcome::Created(meta))
    }
}

/// As the vault stores it.
fn tag_name(tag: &str) -> String {
    tag.trim().to_lowercase()
}

/// `body` with each marker replaced: by its attachment's link, else by the text that came from.
/// In one pass: what goes in is never read as a marker.
fn fill(body: &str, attachments: &[ImportAttachment], links: &[Option<String>]) -> String {
    const MARK: char = '\u{FFFC}';
    let mut out = String::new();
    let mut rest = body;
    while let Some((before, after)) = rest.split_once(MARK) {
        out += before;
        let marker = after.split_once(MARK).and_then(|(n, after)| {
            let n: usize = n.parse().ok()?;
            Some((&attachments.get(n)?.original, links.get(n)?, after))
        });
        let Some((original, link, after)) = marker else {
            out.push(MARK);
            rest = after;
            continue;
        };
        match link {
            Some(link) => out += link,
            None => {
                // `text::rewrite` put a plain link's words in front of its marker.
                let words = text::label(original).filter(|l| !l.is_empty());
                if let Some(words) = words.map(|l| format!("{l} "))
                    && out.ends_with(&words)
                {
                    out.truncate(out.len() - words.len());
                }
                out += original;
            }
        }
        rest = after;
    }
    out + rest
}

/// What replaces the attachment's marker, or why it can't be imported. `Err`: the disk failed.
fn markdown(
    vault: &mut Vault,
    a: &ImportAttachment,
) -> Result<std::result::Result<String, String>> {
    // What would end the link's words early, a last backslash included.
    let words = |s: &str| {
        let s = s.replace(['[', ']', '\n'], "");
        s.trim_end_matches('\\').to_string()
    };
    let media = |kind: MediaKind, hash: &str| match kind {
        MediaKind::Image => format!("![{}](wm-img://{hash})", words(&a.alt)),
        MediaKind::Audio => {
            let shown = if a.alt.is_empty() { &a.name } else { &a.alt };
            format!("![{}](wm-audio://{hash})", words(shown))
        }
    };
    let what = match &a.kind {
        AttachmentKind::Image => "Image",
        AttachmentKind::Audio => "Recording",
        AttachmentKind::Stored(kind, hash) => return Ok(Ok(media(*kind, hash))),
        AttachmentKind::Link(url) => {
            let name = words(&a.name);
            let text = if name.is_empty() { url } else { &name };
            return Ok(Ok(if url.contains([' ', '(', ')']) {
                format!("[{text}](<{url}>)")
            } else {
                format!("[{text}]({url})")
            }));
        }
        AttachmentKind::Unsupported(what) => {
            return Ok(Err(format!("{what} not imported: {}", a.name)));
        }
    };
    let refused = |e: &dyn std::fmt::Display| format!("{what} not imported: {} ({e})", a.name);
    let missing = || format!("{what} not found: {}", a.name);
    let read;
    let bytes = match (&a.bytes, &a.path) {
        (Some(b), _) => b,
        (None, Some(path)) => {
            // Checked before reading: don't load a huge file only to refuse it.
            match fs::metadata(path) {
                Ok(m) if m.len() > MAX_AUDIO_BYTES as u64 => {
                    return Ok(Err(refused(&"over 200 MB")));
                }
                Ok(_) => {}
                Err(_) => return Ok(Err(missing())),
            }
            let Ok(bytes) = fs::read(path) else {
                return Ok(Err(missing()));
            };
            read = bytes;
            &read
        }
        (None, None) => return Ok(Err(missing())),
    };
    match vault.add_media(bytes) {
        Ok((hash, kind)) => Ok(Ok(media(kind, &hash))),
        Err(e @ Error::Io(_)) => Err(e),
        Err(e) => Ok(Err(refused(&e))),
    }
}
