//! Imports for both apps: what was read from a source stays here, by id, while it is previewed
//! and its notes are written one by one.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use waymark_core::import::{
    self, AttachmentKind, Found, ImportAttachment, ImportIssue, ImportItem, ImportOptions,
    ImportPreview, ImportSession, WriteOutcome,
};
use waymark_core::{Error, MAX_AUDIO_BYTES, MediaKind, NoteMeta, Result, Vault};

use crate::inkdrop::{CANT_READ, FileError, Inkdrop};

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

/// So many files that Inkdrop can't give, one after another, are no accident: the notes would
/// all come without their images, for good.
const TOO_MANY_LOST: usize = 10;

/// Where Inkdrop hangs, ten files take minutes.
const NO_IMAGE_FOR: Duration = Duration::from_secs(60);

/// What became of a file of Inkdrop's.
enum Fetched {
    Stored(MediaKind, String),
    /// Listed with every note that shows it. No `why`: Inkdrop doesn't have it. `convertible`:
    /// the app may still make an image of it that the core can keep.
    Lost {
        name: String,
        why: Option<String>,
        convertible: bool,
    },
}

/// Where an import from Inkdrop gets its images.
struct Remote {
    inkdrop: Inkdrop,
    /// What became of each file, by id: one that came isn't fetched again for the next note.
    files: HashMap<String, Fetched>,
    /// The last ones asked for, as far as Inkdrop couldn't give them.
    lost_in_a_row: Vec<String>,
    /// The last one that came. If it does so again, Inkdrop gives images.
    came: Option<String>,
}

impl Remote {
    fn lose(&mut self, id: &str, name: Option<String>, why: Option<&str>) {
        let lost = Fetched::Lost {
            name: name.unwrap_or_else(|| id.into()),
            why: why.map(String::from),
            convertible: false,
        };
        self.files.insert(id.into(), lost);
        self.lost_in_a_row.push(id.into());
    }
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
    inkdrop: Option<Remote>,
    /// Made by the first `write_one`: it remembers the notebooks it created.
    session: Option<ImportSession>,
}

/// The open imports. Locks are taken in this order: the list, only to look an import up; that
/// import; the vault, never while a file is read.
pub struct Imports {
    vault: Arc<Mutex<Vault>>,
    scans: Mutex<HashMap<u64, Arc<Mutex<Scan>>>>,
    /// The files Inkdrop didn't give when an import stopped for that: the next goes on without.
    passed: Mutex<HashSet<String>>,
    /// How often an import stopped at a note, by its source, or for a file, by its id.
    stops: Mutex<HashMap<String, u32>>,
    /// `NO_IMAGE_FOR`, but in a test.
    no_image_for: Duration,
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
            passed: Default::default(),
            stops: Default::default(),
            no_image_for: NO_IMAGE_FOR,
        }
    }

    fn scan(&self, id: u64) -> Result<Arc<Mutex<Scan>>> {
        lock(&self.scans).get(&id).cloned().ok_or_else(closed)
    }

    /// `trashed_left_out`: notes in the source's trash that `found` doesn't hold (Apple Notes
    /// reads again for them).
    pub fn keep(&self, found: Found, locked: u32, trashed_left_out: u32) -> ScanInfo {
        self.keep_from(found, locked, trashed_left_out, None, None)
    }

    fn keep_from(
        &self,
        mut found: Found,
        locked: u32,
        trashed_left_out: u32,
        folder: Option<PathBuf>,
        inkdrop: Option<Remote>,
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
            inkdrop,
            session: None,
        };
        lock(&self.scans).insert(scan_id, Arc::new(Mutex::new(scan)));
        info
    }

    pub fn scan_folder(&self, dir: &Path) -> Result<ScanInfo> {
        let folder = dir.canonicalize()?;
        let mut found = import::read_markdown_folder(dir)?;
        let others = import::look_alikes(&mut lock(&self.vault), &found.items)?;
        found.issues.splice(0..0, others); // first: a long list hides its end
        Ok(self.keep_from(found, 0, 0, Some(folder), None))
    }

    /// Files somebody picked, from any folders. They have no source id, so they can come again.
    pub fn scan_files(&self, paths: &[PathBuf]) -> Result<ScanInfo> {
        let found = import::read_markdown_files(paths)?;
        // Files of one folder, as they nearly always are, are held to it like a folder's.
        let first = paths.first().and_then(|p| p.parent());
        let one = first.filter(|f| paths.iter().all(|p| p.parent() == Some(f)));
        let folder = one.and_then(|f| f.canonicalize().ok());
        Ok(self.keep_from(found, 0, 0, folder, None))
    }

    /// Reads all but the images from Inkdrop on this computer. The password stays in this
    /// import, in memory only, and goes with it.
    pub fn scan_inkdrop(&self, address: &str, user: &str, password: &str) -> Result<ScanInfo> {
        let connected = Inkdrop::connect(address, user, password);
        let (inkdrop, version) = connected.map_err(Error::Invalid)?;
        let found = inkdrop.read().map_err(Error::Invalid)?;
        let mut remote = Remote {
            inkdrop,
            files: HashMap::new(),
            lost_in_a_row: vec![],
            came: None,
        };
        // What was there at three stops isn't asked for, only listed: see `fetch`.
        for (id, _) in lock(&self.stops).iter().filter(|(_, stops)| **stops > 2) {
            remote.lose(id, None, Some(CANT_READ));
        }
        remote.lost_in_a_row.clear(); // Inkdrop wasn't asked
        Ok(ScanInfo {
            version: Some(version),
            ..self.keep_from(found, 0, 0, None, Some(remote))
        })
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
    /// No path: there is no file, it may not be read, or its bytes or the note are here already.
    pub fn attachments(&self, id: u64, index: u32) -> Result<Vec<(Option<PathBuf>, bool)>> {
        let scan = self.scan(id)?;
        let scan = lock(&scan);
        let item = scan.items.get(index as usize).ok_or_else(closed)?;
        let seen = lock(&self.vault).was_imported(&item.source);
        let path = |a: &ImportAttachment| {
            let path = a.path.as_ref().filter(|_| a.bytes.is_none() && !seen)?;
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

    /// Gets one image of a note from Inkdrop, before `write_one`, so that the app can stop
    /// between two. Gives bytes only if the app has to convert them (HEIC, HEIF, SVG) and pass
    /// them to `give_image`; else the image is in the vault, or the note's issues will name it.
    /// Nothing happens for an image that isn't Inkdrop's. `Err` stops the import, as there.
    pub fn fetch_image(&self, id: u64, index: u32, attachment: u32) -> Result<Option<Vec<u8>>> {
        let scan = self.scan(id)?;
        let scan = &mut *lock(&scan);
        let item = scan.items.get(index as usize).ok_or_else(closed)?;
        let a = item.attachments.get(attachment as usize);
        let (Some(remote), Some(file)) = (&mut scan.inkdrop, a.and_then(in_inkdrop)) else {
            return Ok(None);
        };
        self.forget_taken(remote, file);
        // One to convert is asked for again: the import may have stopped before the app handed
        // the picture over.
        let done = remote.files.get(file).is_some_and(|f| match f {
            Fetched::Stored(..) => true,
            Fetched::Lost { convertible, .. } => !convertible,
        });
        if done || lock(&self.vault).was_imported(&item.source) {
            return Ok(None);
        }
        self.fetch(remote, &scan.items[index as usize..], file)
    }

    /// A note that shows the image may have been locked since it was stored, and its open copy
    /// went with that: the next note needs one of its own.
    fn forget_taken(&self, remote: &mut Remote, id: &str) {
        if let Some(Fetched::Stored(_, hash)) = remote.files.get(id)
            && !lock(&self.vault).has_plain_media(hash)
        {
            remote.files.remove(id);
        }
    }

    /// Gets a file for the first of `items`. An imported note never gets its images later, so a
    /// lost file is only given up when Inkdrop gives another one after it: the last one that came,
    /// or one of the notes that follow. If none comes, or Inkdrop is gone, the import stops before
    /// the note is made. Whoever imports again goes on without the files that didn't come, while
    /// none does, and without all that Inkdrop says it doesn't have.
    ///
    /// One file may be what takes Inkdrop down each time. So a note stops two imports at most: then
    /// it is made without what doesn't come. And many notes may show that file, so each stop also
    /// counts for the last file that came and the first that didn't: after three, the next import
    /// doesn't ask for that file at all. All that is given up is listed.
    fn fetch(
        &self,
        remote: &mut Remote,
        items: &[ImportItem],
        id: &str,
    ) -> Result<Option<Vec<u8>>> {
        let note = &items[0];
        let twice = lock(&self.stops).get(&note.source) >= Some(&2);
        let got = match self.ask(remote, id) {
            Ok(None) if !twice && !remote.lost_in_a_row.is_empty() => {
                self.ask_others(remote, items, id)
            }
            got => got,
        };
        let why = match got {
            Err(Error::Invalid(why)) => why,
            got => return got,
        };
        if twice {
            remote.lose(id, None, Some(CANT_READ));
            return Ok(None);
        }
        let row = std::mem::take(&mut remote.lost_in_a_row);
        let first = row.first().map_or(id, |f| f);
        let came = remote.came.as_deref().unwrap_or(first);
        for of in HashSet::from([&*note.source, first, came]) {
            *lock(&self.stops).entry(of.into()).or_default() += 1;
        }
        // On one line, and short: the reason comes after it.
        let title = note.title.replace(char::is_control, " ");
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let at = match &*title {
            "" => "a note without a title".into(),
            title => format!("“{title:.100}”"), // characters
        };
        Err(Error::Invalid(format!("At {at}: {why}")))
    }

    /// Whether Inkdrop still gives files, after `id` was lost. `Err`: why the import stops.
    fn ask_others(
        &self,
        remote: &mut Remote,
        items: &[ImportItem],
        id: &str,
    ) -> Result<Option<Vec<u8>>> {
        let first_lost = Instant::now();
        let came = remote.came.as_deref();
        let comes = came.map(|id| remote.inkdrop.file(id).is_ok());
        if comes == Some(true) {
            remote.lost_in_a_row.clear();
        }
        let stopped = comes == Some(false);
        let failed = |f: Option<&Fetched>| match f {
            Some(Fetched::Lost { why, .. }) => why.as_deref() == Some(CANT_READ),
            _ => false,
        };
        let mut asked = vec![id];
        // The trash comes last, and may not be wanted.
        let mut ahead = (items.iter())
            .take_while(|i| i.trashed == items[0].trashed)
            .flat_map(|i| {
                i.attachments
                    .iter()
                    .filter_map(move |a| Some((i, in_inkdrop(a)?)))
            });
        while !remote.lost_in_a_row.is_empty() {
            let mut row = remote.lost_in_a_row.iter();
            let count = {
                let passed = lock(&self.passed);
                let new = |id: &&String| {
                    !passed.contains(*id) && (passed.is_empty() || failed(remote.files.get(*id)))
                };
                row.clone().filter(|id| stopped || new(id)).count()
            };
            let why = if count == 0 {
                return Ok(None);
            } else if count >= TOO_MANY_LOST {
                format!("couldn't give {TOO_MANY_LOST} images in a row")
            } else if first_lost.elapsed() >= self.no_image_for {
                "gave no images for a minute".into()
            } else if let Some((_, next)) = ahead.find(|(i, id)| {
                !remote.files.contains_key(*id) && !lock(&self.vault).was_imported(&i.source)
            }) {
                self.ask(remote, next)?;
                asked.push(next);
                continue;
            } else if stopped || row.any(|id| failed(remote.files.get(id))) {
                "gives no images".into()
            } else {
                return Ok(None); // it doesn't have these, and says so
            };
            lock(&self.passed).extend(remote.lost_in_a_row.iter().cloned());
            return Err(Error::Invalid(format!(
                "Inkdrop {why}. Check Inkdrop, or import again to go on without them"
            )));
        }
        // One came. If that was only a bad moment, the files lost in it can come too: this one
        // now, the others at their own notes.
        asked.retain(|id| failed(remote.files.get(*id)));
        asked.iter().for_each(|id| drop(remote.files.remove(*id)));
        match asked.first() == Some(&id) {
            true => self.ask(remote, id),
            false => Ok(None),
        }
    }

    /// Asks Inkdrop for a file, without the vault, and remembers what became of it. Gives the
    /// bytes of one the app may convert.
    fn ask(&self, remote: &mut Remote, id: &str) -> Result<Option<Vec<u8>>> {
        let file = match remote.inkdrop.file(id) {
            Ok(file) => file,
            Err(FileError::Gone(why)) => {
                return Err(Error::Invalid(format!(
                    "{why}. Check Inkdrop, then import again to go on"
                )));
            }
            Err(FileError::Bad { name, why }) => {
                remote.lose(id, name, why);
                return Ok(None);
            }
        };
        remote.lost_in_a_row.clear();
        remote.came = Some(id.into());
        let stored = lock(&self.vault).add_media(&file.bytes);
        let (fetched, bytes) = match stored {
            Ok((hash, kind)) => (Fetched::Stored(kind, hash), None),
            Err(e @ Error::Io(_)) => return Err(e),
            Err(e) => {
                let convertible = convertible(&file.bytes);
                let lost = Fetched::Lost {
                    name: file.name.unwrap_or_else(|| id.into()),
                    why: Some(e.to_string()),
                    convertible,
                };
                (lost, convertible.then_some(file.bytes))
            }
        };
        remote.files.insert(id.into(), fetched);
        Ok(bytes)
    }

    /// The app's version of an image that the core can't keep: a converted photo or drawing. It is
    /// stored here, so that a note's images are never in memory together.
    pub fn give_image(&self, id: u64, index: u32, attachment: u32, bytes: Vec<u8>) -> Result<()> {
        let scan = self.scan(id)?;
        let scan = &mut *lock(&scan);
        let item = scan.items.get_mut(index as usize).ok_or_else(closed)?;
        let Some(a) = item.attachments.get_mut(attachment as usize) else {
            return Ok(());
        };
        match &mut scan.inkdrop {
            Some(r) => self.store_fetched(r, &[], a, Some(bytes)),
            None => self.store(a, Some(bytes), None),
        }
    }

    /// Writes one note. `bytes[n]` replaces attachment `n`'s file (converted images); where None
    /// or missing, the file is read here, or fetched if `fetch_image` wasn't asked for it. `Err`
    /// stops the import: this note wasn't made, and the next run starts with it.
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
                // Given, but a note that shows it too was locked since, and took the open copy away.
                if let AttachmentKind::Stored(_, hash) = &a.kind
                    && !lock(&self.vault).has_plain_media(hash)
                {
                    a.kind = AttachmentKind::Image;
                }
                match &mut scan.inkdrop {
                    Some(r) => self.store_fetched(r, &scan.items[index as usize..], a, given)?,
                    None => self.store(a, given, scan.folder.as_deref())?,
                }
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
                // The others are our own words.
                match e.raw_os_error() {
                    Some(_) => "it can't be read".into(),
                    None => e.to_string(),
                }
            }
        };
        a.kind = AttachmentKind::Unsupported(what.into());
        a.name = format!("{} ({why})", a.name);
        Ok(())
    }

    /// `store` for an image of Inkdrop's: what became of it, or of the app's version of it.
    /// `items`: the note at hand and those after it.
    fn store_fetched(
        &self,
        remote: &mut Remote,
        items: &[ImportItem],
        a: &mut ImportAttachment,
        converted: Option<Vec<u8>>,
    ) -> Result<()> {
        let Some(id) = in_inkdrop(a).map(String::from) else {
            return Ok(());
        };
        self.forget_taken(remote, &id);
        if converted.is_none() && !remote.files.contains_key(&id) {
            self.fetch(remote, items, &id)?;
        }
        let why = match remote.files.get(&id) {
            Some(Fetched::Stored(kind, hash)) => {
                a.kind = AttachmentKind::Stored(*kind, hash.clone());
                return Ok(());
            }
            Some(Fetched::Lost { name, why, .. }) => {
                a.name = name.clone();
                why.clone()
            }
            None => None,
        };
        if converted.is_some() {
            self.store(a, converted, None)?;
            if let AttachmentKind::Stored(kind, hash) = &a.kind {
                let stored = Fetched::Stored(*kind, hash.clone());
                remote.files.insert(id, stored);
            }
        } else if let Some(why) = why {
            a.kind = AttachmentKind::Unsupported("Image".into());
            a.name = format!("{} ({why})", a.name);
        }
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

/// The id of an image that Inkdrop has. Not of one only a link around a picture goes to: that
/// one is listed.
fn in_inkdrop(a: &ImportAttachment) -> Option<&str> {
    a.remote
        .as_deref()
        .filter(|_| a.kind == AttachmentKind::Image)
}

/// HEIC, HEIF or SVG by its content, whatever it is called.
fn convertible(bytes: &[u8]) -> bool {
    const BRANDS: [&[u8]; 10] = [
        b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"hevm", b"hevs", b"mif1", b"msf1",
    ];
    let heif = bytes.get(4..8) == Some(b"ftyp")
        && (bytes.get(8..12)).is_some_and(|brand| BRANDS.contains(&brand));
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let text = start.trim_start_matches('\u{feff}').trim_start();
    heif || (text.starts_with('<') && text.contains("<svg"))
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

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use serde_json::json;

    use super::*;
    use crate::inkdrop::tests::{Fake, inkdrop, note};

    #[test]
    fn a_minute_without_an_image_stops_the_import() {
        let d = tempfile::tempdir().unwrap();
        let vault = Arc::new(Mutex::new(Vault::open(d.path()).unwrap()));
        let imports = Imports {
            no_image_for: Duration::ZERO, // over with the first lost file
            ..Imports::new(vault.clone())
        };
        let notes = (0..3).map(|n| {
            let mut note = note(n);
            note["body"] = json!(format!("![](inkdrop://file:{n})"));
            note
        });
        let rest = inkdrop(notes.collect());
        let fake = Fake::new(move |uri, right| match uri.contains("file:") {
            true => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            false => rest(uri, right),
        });
        let o = WriteOptions {
            root_name: None,
            keep_dates: true,
            include_trashed: false,
            notebook_id: None,
        };
        let made = || lock(&vault).list_notes(&Default::default()).unwrap().len();
        // Each import gets past the files that stopped the one before.
        for past in 0..3 {
            let id = (imports.scan_inkdrop(&fake.url, "mia", "hunter2-Zürich:x"))
                .unwrap()
                .scan_id;
            for i in 0..past {
                imports.write_one(id, i, &o, vec![]).unwrap();
            }
            let stopped = imports.write_one(id, past, &o, vec![]).unwrap_err();
            let why = format!(
                "invalid: At “Note {past}”: Inkdrop gave no images for a minute. \
                 Check Inkdrop, or import again to go on without them"
            );
            assert_eq!(stopped.to_string(), why);
            assert_eq!(made(), past as usize);
            imports.drop_scan(id);
        }
    }

    /// Every answer takes longer than the limit. While one still comes, that is only slow.
    #[test]
    fn a_slow_inkdrop_stops_nothing() {
        let run = |lost: &'static [&'static str]| {
            let d = tempfile::tempdir().unwrap();
            let vault = Arc::new(Mutex::new(Vault::open(d.path()).unwrap()));
            let imports = Imports {
                no_image_for: Duration::from_millis(40),
                ..Imports::new(vault.clone())
            };
            let notes = (0..4).map(|n| {
                let mut note = note(n);
                note["body"] = json!(format!("![](inkdrop://file:{n})"));
                note
            });
            let rest = inkdrop(notes.collect());
            let fake = Fake::new(move |uri, right| {
                let Some((_, file)) = uri.split_once("file:") else {
                    return rest(uri, right);
                };
                std::thread::sleep(Duration::from_millis(60));
                match lost.contains(&file.split('?').next().unwrap()) {
                    true => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                    false => {
                        axum::Json(json!({"_attachments": {"index": {"data": "iVBORw0KGgo="}}}))
                            .into_response()
                    }
                }
            });
            let scan = imports.scan_inkdrop(&fake.url, "mia", "hunter2-Zürich:x");
            let id = scan.unwrap().scan_id;
            let o = WriteOptions {
                root_name: None,
                keep_dates: true,
                include_trashed: false,
                notebook_id: None,
            };
            (0..4).find_map(|i| Some((i, imports.write_one(id, i, &o, vec![]).err()?.to_string())))
        };
        assert_eq!(run(&[]), None);
        assert_eq!(run(&["0"]), None, "the first");
        assert_eq!(run(&["2"]), None);
        assert_eq!(run(&["3"]), None, "the last");
        // And this one gives no more.
        let (at, why) = run(&["0", "1", "2", "3"]).unwrap();
        assert!(at == 0 && why.contains("no images for a minute"), "{why}");
    }
}
