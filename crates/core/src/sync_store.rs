//! Where sync files live: a replicated folder here, a server in a later implementation.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::{Error, new_id};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// No such file. The only error a sync round may read as "nothing there".
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    Other(String),
}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> StoreError {
        match e.kind() {
            io::ErrorKind::NotFound => StoreError::NotFound,
            _ => StoreError::Other(e.to_string()),
        }
    }
}

impl From<StoreError> for Error {
    fn from(e: StoreError) -> Error {
        match e {
            StoreError::NotFound => Error::NotFound("file in the sync store".into()),
            StoreError::Other(m) => Error::Invalid(m),
        }
    }
}

/// Sync storage. Paths are relative and `/`-separated (`devices/<id>/<seq>.bin`).
pub trait SyncStore: Send + Sync {
    /// Creates or replaces a file; readers never see it half written.
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), StoreError>;
    fn read(&self, rel: &str) -> Result<Vec<u8>, StoreError>;
    /// A missing file is `Ok`.
    fn remove(&self, rel: &str) -> Result<(), StoreError>;
    /// Names ending `.bin` in `dir`; a missing directory is empty.
    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError>;
    /// Device ids (directory names under `devices/`).
    fn devices(&self) -> Result<Vec<String>, StoreError>;
    /// Deletes `devices/<id>/`; a missing one is `Ok`.
    fn remove_device(&self, id: &str) -> Result<(), StoreError>;
}

/// A folder that some other tool (iCloud Drive, Dropbox, Syncthing…) replicates.
pub struct FolderStore(PathBuf);

impl FolderStore {
    pub fn new(root: &Path) -> FolderStore {
        FolderStore(root.to_path_buf())
    }
    pub fn root(&self) -> &Path {
        &self.0
    }
    fn entries(&self, dir: &str) -> Result<Vec<fs::DirEntry>, StoreError> {
        match fs::read_dir(self.0.join(dir)) {
            Ok(rd) => Ok(rd.collect::<io::Result<_>>()?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.into()),
        }
    }
}

fn missing_is_ok(r: io::Result<()>) -> Result<(), StoreError> {
    match r {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

impl SyncStore for FolderStore {
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().expect("has parent"))?;
        let tmp = path.with_file_name(format!(".{}.tmp", new_id()));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
    fn read(&self, rel: &str) -> Result<Vec<u8>, StoreError> {
        Ok(fs::read(self.0.join(rel))?)
    }
    fn remove(&self, rel: &str) -> Result<(), StoreError> {
        missing_is_ok(fs::remove_file(self.0.join(rel)))
    }
    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError> {
        Ok(self
            .entries(dir)?
            .into_iter()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".bin"))
            .collect())
    }
    fn devices(&self) -> Result<Vec<String>, StoreError> {
        Ok(self
            .entries("devices")?
            .into_iter()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect())
    }
    fn remove_device(&self, id: &str) -> Result<(), StoreError> {
        missing_is_ok(fs::remove_dir_all(self.0.join("devices").join(id)))
    }
}
