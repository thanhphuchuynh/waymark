//! Imports for both apps: what was read from a source stays here, by id, while it is previewed
//! and its notes are written one by one.
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use waymark_core::import::{
    self, AttachmentKind, Found, ImportAttachment, ImportIssue, ImportItem, ImportOptions,
    ImportPreview, ImportSession, WriteOutcome,
};
use waymark_core::{Error, MAX_AUDIO_BYTES, NoteMeta, Result, Vault};

/// An open import.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanInfo {
    pub scan_id: u64,
    /// `write_one` takes the indexes `0..count`.
    pub count: u32,
    /// Notes in the source's trash. Their indexes follow, for when they are asked for.
    pub trashed: u32,
    /// The notebook offered for everything.
    pub root_name: String,
    /// Of the program that was asked, if one was.
    pub version: Option<String>,
    pub issues: Vec<ImportIssue>,
}

/// The same for every note of an import: the first `write_one` settles them.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteOptions {
    /// The notebook everything goes into; None = top level.
    pub root_name: Option<String>,
    pub keep_dates: bool,
    pub include_trashed: bool,
    /// Where the top level is; None = the vault's.
    pub notebook_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Written {
    Created {
        note_id: String,
        issues: Vec<ImportIssue>,
    },
    AlreadyImported,
    Failed {
        issue: ImportIssue,
    },
}

struct Scan {
    /// What is in the source's trash comes last, from `count` on.
    items: Vec<ImportItem>,
    count: usize,
    trashed_left_out: usize,
    locked: usize,
    commit_message: &'static str,
    tag_colors: HashMap<String, String>,
    /// The only place files are read from, without symbolic links. None: wherever the items say.
    folder: Option<PathBuf>,
    /// Made by the first `write_one`: it remembers the notebooks it created.
    session: Option<ImportSession>,
}

/// The open imports. Locks are taken in this order: the list, only to look an import up; that
/// import; the vault, never while a file is read.
pub struct Imports {
    vault: Arc<Mutex<Vault>>,
    scans: Mutex<HashMap<u64, Arc<Mutex<Scan>>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn closed() -> Error {
    Error::NotFound("that import is no longer open".into())
}

impl Imports {
    pub(crate) fn new(vault: Arc<Mutex<Vault>>) -> Self {
        Imports {
            vault,
            scans: Default::default(),
        }
    }

    fn scan(&self, id: u64) -> Result<Arc<Mutex<Scan>>> {
        lock(&self.scans).get(&id).cloned().ok_or_else(closed)
    }

    /// `trashed_left_out`: notes in the source's trash that `found` doesn't hold (Apple Notes
    /// reads again for them).
    pub fn keep(&self, found: Found, locked: u32, trashed_left_out: u32) -> ScanInfo {
        self.keep_from(found, locked, trashed_left_out, None)
    }

    fn keep_from(
        &self,
        mut found: Found,
        locked: u32,
        trashed_left_out: u32,
        folder: Option<PathBuf>,
    ) -> ScanInfo {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let scan_id = NEXT.fetch_add(1, Ordering::Relaxed);
        found.items.sort_by_key(|i| i.trashed); // Apple Notes mixes them
        let count = found.items.partition_point(|i| !i.trashed);
        let info = ScanInfo {
            scan_id,
            count: count as u32,
            trashed: (found.items.len() - count) as u32,
            root_name: found.root_name,
            version: None,
            issues: found.issues,
        };
        let scan = Scan {
            items: found.items,
            count,
            trashed_left_out: trashed_left_out as usize,
            locked: locked as usize,
            commit_message: found.commit_message,
            tag_colors: found.tag_colors,
            folder,
            session: None,
        };
        lock(&self.scans).insert(scan_id, Arc::new(Mutex::new(scan)));
        info
    }

    pub fn scan_folder(&self, dir: &Path) -> Result<ScanInfo> {
        let folder = dir.canonicalize()?;
        let found = import::read_markdown_folder(dir)?;
        Ok(self.keep_from(found, 0, 0, Some(folder)))
    }

    /// Counts what isn't in the source's trash.
    pub fn preview(&self, id: u64) -> Result<ImportPreview> {
        let scan = self.scan(id)?;
        let scan = lock(&scan);
        let (items, trash) = scan.items.split_at(scan.count);
        let mut p = import::preview(&mut lock(&self.vault), items, scan.locked)?;
        p.trashed_available = trash.len() + scan.trashed_left_out;
        Ok(p)
    }

    /// For each attachment its file, and whether it is an image: the Mac converts some itself.
    /// No path: there is no file, it may not be read, or its bytes are here already.
    pub fn attachments(&self, id: u64, index: u32) -> Result<Vec<(Option<PathBuf>, bool)>> {
        let scan = self.scan(id)?;
        let scan = lock(&scan);
        let item = scan.items.get(index as usize).ok_or_else(closed)?;
        let path = |a: &ImportAttachment| {
            let path = a.path.as_ref().filter(|_| a.bytes.is_none())?;
            match &scan.folder {
                Some(folder) => inside(folder, path).ok(),
                None => Some(path.clone()),
            }
        };
        let image = |a: &ImportAttachment| a.kind == AttachmentKind::Image;
        Ok((item.attachments.iter())
            .map(|a| (path(a), image(a)))
            .collect())
    }

    /// Writes one note. `bytes[n]` replaces attachment `n`'s file (converted images); where None
    /// or missing, the file is read here. `Err` stops the import: this note wasn't made, and the
    /// next run starts with it.
    pub fn write_one(
        &self,
        id: u64,
        index: u32,
        o: &WriteOptions,
        bytes: Vec<Option<Vec<u8>>>,
    ) -> Result<Written> {
        let scan = self.scan(id)?;
        let scan = &mut *lock(&scan);
        let item = scan.items.get(index as usize);
        let mut item = item.cloned().ok_or_else(closed)?;
        let (session, seen) = {
            let mut v = lock(&self.vault);
            let session = match &mut scan.session {
                Some(s) => s,
                none => none.insert(ImportSession::new(
                    &mut v,
                    ImportOptions {
                        root_name: o.root_name.clone(),
                        notebook_id: o.notebook_id.clone(),
                        tag_colors: scan.tag_colors.clone(),
                        keep_dates: o.keep_dates,
                        include_trashed: o.include_trashed,
                        commit_message: scan.commit_message.into(),
                    },
                )?),
            };
            (session, v.was_imported(&item.source))
        };
        // Nothing is read for a note that won't be made.
        if !seen && (o.include_trashed || !item.trashed) {
            let mut bytes = bytes.into_iter();
            for a in &mut item.attachments {
                let given = bytes.next().flatten().or(a.bytes.take());
                self.store(a, given, scan.folder.as_deref())?;
            }
        }
        Ok(match session.write(&mut lock(&self.vault), item)? {
            WriteOutcome::Created(meta) => Written::Created {
                note_id: meta.id,
                issues: std::mem::take(&mut session.issues),
            },
            WriteOutcome::AlreadyImported => Written::AlreadyImported,
            WriteOutcome::Failed(issue) => Written::Failed { issue },
        })
    }

    /// Puts an image or recording in the vault before its note, so that a note's files are never
    /// in memory together. One that can't go there is left for the session to list: without a
    /// path it wasn't found, as `Unsupported` it was refused.
    fn store(
        &self,
        a: &mut ImportAttachment,
        given: Option<Vec<u8>>,
        folder: Option<&Path>,
    ) -> Result<()> {
        let what = match a.kind {
            AttachmentKind::Image => "Image",
            AttachmentKind::Audio => "Recording",
            _ => return Ok(()),
        };
        let bytes = match (given, a.path.take()) {
            (Some(bytes), _) => Ok(bytes),
            (None, Some(path)) => read(&path, folder),
            (None, None) => return Ok(()),
        };
        let why = match bytes {
            Ok(bytes) => match lock(&self.vault).add_media(&bytes) {
                Ok((hash, kind)) => {
                    a.kind = AttachmentKind::Stored(kind, hash);
                    return Ok(());
                }
                Err(e @ Error::Io(_)) => return Err(e),
                Err(e) => e.to_string(),
            },
            Err(e) => {
                if let Some(folder) = folder.filter(|f| !is_there(f)) {
                    let name = folder.file_name().unwrap_or_default().to_string_lossy();
                    let gone = format!("the folder {name} is no longer there");
                    return Err(Error::NotFound(gone));
                }
                if e.kind() == io::ErrorKind::NotFound {
                    return Ok(());
                }
                e.to_string()
            }
        };
        a.kind = AttachmentKind::Unsupported(what.into());
        a.name = format!("{} ({why})", a.name);
        Ok(())
    }

    /// The result of an import as a note.
    pub fn write_log(&self, created: u32, issues: &[ImportIssue]) -> Result<NoteMeta> {
        import::write_log(&mut lock(&self.vault), created as usize, issues)
    }

    /// Lets go of an import. A note being written is finished.
    pub fn drop_scan(&self, id: u64) {
        lock(&self.scans).remove(&id);
    }
}

/// Where `path` really is, if that is in `folder`: it may have changed since the folder was read.
fn inside(folder: &Path, path: &Path) -> io::Result<PathBuf> {
    if fs::symlink_metadata(path)?.is_symlink() {
        return Err(io::Error::other("it is a symbolic link"));
    }
    let real = path.canonicalize()?;
    if !real.starts_with(folder) {
        return Err(io::Error::other("it is outside the folder"));
    }
    Ok(real)
}

fn read(path: &Path, folder: Option<&Path>) -> io::Result<Vec<u8>> {
    const MAX: u64 = MAX_AUDIO_BYTES as u64;
    let too_large = || io::Error::other("over 200 MB");
    let file = match folder {
        Some(folder) => fs::File::open(inside(folder, path)?)?,
        None => fs::File::open(path)?,
    };
    if file.metadata()?.len() > MAX {
        return Err(too_large());
    }
    let mut bytes = vec![];
    file.take(MAX + 1).read_to_end(&mut bytes)?; // it may grow meanwhile
    if bytes.len() as u64 > MAX {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Not if it is empty: some systems leave the folder a disk was in. This one had notes. Nor if a
/// link stands in its place: what that leads to is outside the folder.
fn is_there(folder: &Path) -> bool {
    folder.canonicalize().is_ok_and(|now| now == folder)
        && fs::read_dir(folder).is_ok_and(|mut d| d.next().is_some_and(|e| e.is_ok()))
}
