use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};

use crate::{Error, Result};

/// What a pending entry is sealed with: the note's lock key, or the vault key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingKind {
    Sealed,
    Plain,
}

/// Snapshot files on disk. Every write is temp file + fsync + rename, so a crash
/// leaves either the old snapshot or the new one, never a truncated file.
pub struct Store {
    root: PathBuf,
    /// When this process last wrote the workspace (ms), so the export mirror notices a lock or
    /// a Personal notebook, which change no note's `updated_at`.
    workspace_written: AtomicI64,
}

fn check_id(id: &str) -> Result<()> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(Error::Invalid(format!("bad note id {id:?}")));
    }
    Ok(())
}

/// The lock generation a pending entry's name notes, if any.
pub(crate) fn pending_gen(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    stem.split_once('.').map(|(_, g)| g.to_string())
}

/// Writes `<path>.tmp`, syncs it and renames it over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    write_through(Path::new(&tmp), path, bytes)
}

/// `write_atomic` with a temp file of the caller's choice, in the same folder.
pub(crate) fn write_through(tmp: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    let write = || {
        let mut f = fs::File::create(tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(tmp, path)
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(tmp);
        return Err(e.into());
    }
    // Make the rename itself durable: without this a power cut can bring back the old file.
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

impl Store {
    pub fn open(root: &Path) -> Result<Store> {
        fs::create_dir_all(root.join("notes"))?;
        Ok(Store {
            root: root.to_path_buf(),
            workspace_written: AtomicI64::new(0),
        })
    }

    fn note_path(&self, id: &str) -> PathBuf {
        self.root.join("notes").join(format!("{id}.loro"))
    }

    pub fn write_note(&self, id: &str, snapshot: &[u8]) -> Result<()> {
        check_id(id)?;
        write_atomic(&self.note_path(id), snapshot)
    }

    pub fn read_note(&self, id: &str) -> Result<Vec<u8>> {
        check_id(id)?;
        match fs::read(self.note_path(id)) {
            Ok(b) => Ok(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(Error::NotFound(format!("note {id}")))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// The note's plain file, and what a write of it that a crash cut short left behind.
    fn plain_paths(&self, id: &str) -> [PathBuf; 2] {
        let path = self.note_path(id);
        let tmp = path.with_extension("loro.tmp");
        [path, tmp]
    }

    pub fn delete_note(&self, id: &str) -> Result<()> {
        check_id(id)?;
        let gone = self
            .plain_paths(id)
            .map(|path| match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            });
        gone.into_iter().collect() // each had its try
    }

    /// Whether `delete_note` has something to delete.
    pub(crate) fn has_plain(&self, id: &str) -> bool {
        check_id(id).is_ok() && self.plain_paths(id).iter().any(|p| p.exists())
    }

    fn locked_path(&self, id: &str) -> PathBuf {
        self.root.join("notes").join(format!("{id}.locked"))
    }

    /// A locked note's sealed snapshot, `notes/<id>.locked`.
    pub fn write_locked(&self, id: &str, sealed: &[u8]) -> Result<()> {
        check_id(id)?;
        write_atomic(&self.locked_path(id), sealed)
    }

    pub fn read_locked(&self, id: &str) -> Result<Option<Vec<u8>>> {
        check_id(id)?;
        match fs::read(self.locked_path(id)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_locked(&self, id: &str) -> Result<()> {
        check_id(id)?;
        match fs::remove_file(self.locked_path(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// The note's damaged files, kept beside its own as `<id>.<ext>.damaged`, `….damaged-2` and
    /// so on: a name nothing else reads.
    pub(crate) fn damaged_files(&self, id: &str, ext: &str) -> Vec<PathBuf> {
        (1..)
            .map(|n| self.damaged_path(id, ext, n))
            .take_while(|p| p.exists())
            .collect()
    }

    fn damaged_path(&self, id: &str, ext: &str, n: usize) -> PathBuf {
        let nr = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        (self.root.join("notes")).join(format!("{id}.{ext}.damaged{nr}"))
    }

    /// Keeps `bytes`, once.
    pub(crate) fn keep_damaged(&self, id: &str, ext: &str, bytes: &[u8]) -> Result<()> {
        check_id(id)?;
        let kept = self.damaged_files(id, ext);
        if kept.iter().any(|p| fs::read(p).is_ok_and(|b| b == bytes)) {
            return Ok(());
        }
        write_atomic(&self.damaged_path(id, ext, kept.len() + 1), bytes)
    }

    pub(crate) fn delete_damaged(&self, id: &str) -> Result<()> {
        check_id(id)?;
        for ext in ["loro", "locked"] {
            // The last first: cut short, the numbers have no gap.
            for path in self.damaged_files(id, ext).iter().rev() {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    fn pending_dir(&self, id: &str) -> PathBuf {
        self.root.join("pending").join(id)
    }

    /// Changes to a note waiting to be merged, for its lock key or for a change that isn't here
    /// yet: `pending/<id>/<new id>.sealed|.plain`.
    /// The same bytes twice (an entry read again from a snapshot) are kept once.
    pub fn add_pending(&self, id: &str, kind: PendingKind, bytes: &[u8]) -> Result<()> {
        self.add_pending_gen(id, kind, bytes, None)
    }

    /// `add_pending`, noting the generation of the lock it was sealed under (in the name:
    /// `<new id>.<gen>.sealed`), so it can go into the plain note once that lock is removed.
    pub(crate) fn add_pending_gen(
        &self,
        id: &str,
        kind: PendingKind,
        bytes: &[u8],
        lock_gen: Option<&str>,
    ) -> Result<()> {
        if self.pending(id)?.iter().any(|(_, _, b)| b == bytes) {
            return Ok(());
        }
        let dir = self.pending_dir(id);
        fs::create_dir_all(&dir)?;
        let ext = match kind {
            PendingKind::Sealed => "sealed",
            PendingKind::Plain => "plain",
        };
        let tag = match lock_gen.filter(|g| check_id(g).is_ok()) {
            Some(g) => format!(".{g}"),
            None => String::new(), // unknown, or not a safe file name
        };
        write_atomic(&dir.join(format!("{}{tag}.{ext}", crate::new_id())), bytes)
    }

    /// Oldest first.
    pub fn pending(&self, id: &str) -> Result<Vec<(PendingKind, PathBuf, Vec<u8>)>> {
        let mut out = vec![];
        for (kind, path) in self.pending_files(id)? {
            let bytes = fs::read(&path)?;
            out.push((kind, path, bytes));
        }
        Ok(out)
    }

    /// `pending` without reading the files.
    pub(crate) fn pending_files(&self, id: &str) -> Result<Vec<(PendingKind, PathBuf)>> {
        check_id(id)?;
        let entries = match fs::read_dir(self.pending_dir(id)) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut paths = vec![];
        for entry in entries {
            let path = entry?.path();
            let kind = match path.extension().and_then(|e| e.to_str()) {
                Some("sealed") => PendingKind::Sealed,
                Some("plain") => PendingKind::Plain,
                _ => continue, // a `.tmp` left by a crash
            };
            paths.push((kind, path));
        }
        paths.sort_by(|a, b| a.1.cmp(&b.1));
        Ok(paths)
    }

    /// Ids with pending entries.
    pub(crate) fn pending_ids(&self) -> Result<Vec<String>> {
        let entries = match fs::read_dir(self.root.join("pending")) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut ids = vec![];
        for entry in entries {
            if let Some(id) = entry?
                .file_name()
                .to_str()
                .filter(|id| check_id(id).is_ok())
            {
                ids.push(id.to_string());
            }
        }
        Ok(ids)
    }

    /// Removes the note's pending entries for which `merged(kind, bytes)` holds (their content
    /// is in the note now); the rest stay.
    pub(crate) fn remove_pending_where(
        &self,
        id: &str,
        merged: impl Fn(PendingKind, &[u8]) -> bool,
    ) -> Result<()> {
        for (kind, path, bytes) in self.pending(id)? {
            if merged(kind, &bytes) {
                fs::remove_file(path)?;
            }
        }
        // Empty now: gone, so the note has no files left here.
        let _ = fs::remove_dir(self.pending_dir(id));
        Ok(())
    }

    pub fn remove_pending(&self, id: &str) -> Result<()> {
        check_id(id)?;
        match fs::remove_dir_all(self.pending_dir(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Whether any file of the note is here: plain, sealed, pending or a damaged one kept.
    pub(crate) fn has_note_files(&self, id: &str) -> bool {
        let kept = |ext| self.damaged_path(id, ext, 1).exists();
        check_id(id).is_ok()
            && (self.has_note(id)
                || self.pending_dir(id).exists()
                || kept("loro")
                || kept("locked"))
    }

    /// Whether the note itself is here, plain or sealed.
    pub(crate) fn has_note(&self, id: &str) -> bool {
        self.note_path(id).exists() || self.locked_path(id).exists()
    }

    pub fn note_ids(&self) -> Result<Vec<String>> {
        self.note_files(".loro")
    }

    /// Ids with a sealed file (`write_locked`).
    pub(crate) fn sealed_ids(&self) -> Result<Vec<String>> {
        self.note_files(".locked")
    }

    fn note_files(&self, ext: &str) -> Result<Vec<String>> {
        let mut ids = vec![];
        for entry in fs::read_dir(self.root.join("notes"))? {
            let name = entry?.file_name();
            // Not a sync tool's second copy (`<id> 2.loro`): no note has such an id.
            if let Some(id) = (name.to_str())
                .and_then(|n| n.strip_suffix(ext))
                .filter(|id| check_id(id).is_ok())
            {
                ids.push(id.to_string());
            }
        }
        ids.sort();
        Ok(ids)
    }

    pub fn write_workspace(&self, snapshot: &[u8]) -> Result<()> {
        write_atomic(&self.root.join("workspace.loro"), snapshot)?;
        self.workspace_written
            .store(crate::now_ms(), Ordering::Relaxed);
        Ok(())
    }

    pub(crate) fn workspace_written(&self) -> i64 {
        self.workspace_written.load(Ordering::Relaxed)
    }

    pub fn read_workspace(&self) -> Result<Option<Vec<u8>>> {
        match fs::read(self.root.join("workspace.loro")) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Workspace changes from other devices that build on one not here yet (`workspace.pending`);
    /// `None` once there are none.
    pub(crate) fn write_workspace_waiting(&self, updates: Option<&[u8]>) -> Result<()> {
        let path = self.root.join("workspace.pending");
        match updates {
            Some(u) => write_atomic(&path, u),
            None => match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            },
        }
    }

    pub(crate) fn read_workspace_waiting(&self) -> Result<Option<Vec<u8>>> {
        match fs::read(self.root.join("workspace.pending")) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn read_sync_state(&self) -> Result<Option<crate::SyncState>> {
        match fs::read(self.root.join("sync.json")) {
            Ok(b) => Ok(Some(
                serde_json::from_slice(&b)
                    .map_err(|e| Error::Invalid(format!("sync.json: {e}")))?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn write_sync_state(&self, s: &crate::SyncState) -> Result<()> {
        write_atomic(
            &self.root.join("sync.json"),
            &serde_json::to_vec(s).expect("json"),
        )
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn index_path(&self) -> PathBuf {
        self.root.join("index.sqlite")
    }
}
