//! The media store: images and recordings, stored by content hash in `<data>/images`,
//! referenced as `wm-img://<hash>` and `wm-audio://<hash>`. A locked note's files are sealed
//! with its lock key into `<data>/media/<blob_id>.locked`.
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::crypto::{Key, keyed_hash, open, seal};
use crate::store::{write_atomic, write_through};
use crate::{Error, NoteDoc, Result, Vault};

pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_AUDIO_BYTES: usize = 200 * 1024 * 1024;
const GRACE_MS: i64 = 30 * 24 * 3600 * 1000;
/// (extension, mime); the images come first.
const KINDS: [(&str, &str); 7] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("m4a", "audio/mp4"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
];
const IMAGES_ONLY: &str = "only PNG, JPEG, GIF and WebP images can be added";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Audio,
}

fn kind_of(i: usize) -> MediaKind {
    if KINDS[i].1.starts_with("image/") {
        MediaKind::Image
    } else {
        MediaKind::Audio
    }
}

/// File extension for a mime type from `media`.
pub(crate) fn extension(mime: &str) -> &'static str {
    KINDS.iter().find(|k| k.1 == mime).map_or("bin", |k| k.0)
}

pub(crate) fn check_size(kind: MediaKind, len: usize) -> Result<()> {
    let (max, msg) = match kind {
        MediaKind::Image => (MAX_IMAGE_BYTES, "images can be at most 20 MB"),
        MediaKind::Audio => (MAX_AUDIO_BYTES, "recordings can be at most 200 MB"),
    };
    if len > max {
        return Err(Error::Invalid(msg.into()));
    }
    Ok(())
}

/// File type from magic bytes. SVG is deliberately absent: it can carry script.
fn sniff(b: &[u8]) -> Option<usize> {
    let riff = |form: &[u8]| b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == form;
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(0)
    } else if b.starts_with(b"\xff\xd8\xff") {
        Some(1)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some(2)
    } else if riff(b"WEBP") {
        Some(3)
    } else if b.len() >= 12
        && &b[4..8] == b"ftyp"
        && matches!(&b[8..12], b"M4A " | b"mp42" | b"isom" | b"M4B ")
    {
        Some(4)
    } else if b.starts_with(b"ID3") || matches!(b, [0xff, x, ..] if x & 0xe0 == 0xe0) {
        Some(5)
    } else if riff(b"WAVE") {
        Some(6)
    } else {
        None
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    hex(&h.finalize())
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// Media hashes referenced from a Markdown body.
pub(crate) fn references(body: &str) -> impl Iterator<Item = &str> {
    typed_references(body).map(|(_, h)| h)
}

/// Like `references`, with the kind each reference's scheme says it is.
pub(crate) fn typed_references(body: &str) -> impl Iterator<Item = (MediaKind, &str)> {
    [
        (MediaKind::Image, "wm-img://"),
        (MediaKind::Audio, "wm-audio://"),
    ]
    .into_iter()
    .flat_map(move |(kind, scheme)| {
        body.match_indices(scheme)
            .filter_map(move |(i, m)| body.get(i + m.len()..i + m.len() + 64))
            .map(move |h| (kind, h))
    })
    .filter(|(_, h)| is_hash(h))
}

/// The `KINDS` index of bytes that may be stored: a known type within its size limit.
fn check_media(bytes: &[u8]) -> Result<usize> {
    let i = sniff(bytes).ok_or_else(|| {
        Error::Invalid(
            "only PNG, JPEG, GIF and WebP images and M4A, MP3 and WAV audio can be added".into(),
        )
    })?;
    check_size(kind_of(i), bytes.len())?;
    Ok(i)
}

/// Stores an image or recording in `dir` (the vault's `images/`). Returns its hash and kind.
pub(crate) fn store_media(dir: &Path, bytes: &[u8]) -> Result<(String, MediaKind)> {
    let i = check_media(bytes)?;
    let hash = sha256_hex(&[bytes]);
    let path = dir.join(format!("{hash}.{}", KINDS[i].0));
    if path.exists() {
        // Unused for 30 days, it could go before the note that shows it again is saved.
        let file = fs::File::options().write(true).open(&path);
        let _ = file.and_then(|f| f.set_modified(SystemTime::now()));
    } else {
        fs::create_dir_all(dir)?;
        // On disk for good before any note shows it: a file cut short would keep its name, and
        // is never written again. A leftover's name starts with a dot: `image_hashes` skips it.
        write_through(&dir.join(format!(".{hash}.tmp")), &path, bytes)?;
    }
    Ok((hash, kind_of(i)))
}

/// Removes what `store_media` left in `dir` when a crash cut it off: a plain file, which locking
/// its note wouldn't seal. Not a young one, that another process may be writing.
pub(crate) fn sweep_unfinished(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let hash = (name.to_str())
            .and_then(|n| n.strip_prefix('.')?.strip_suffix(".tmp"))
            .filter(|h| is_hash(h));
        let age = || e.metadata().ok()?.modified().ok()?.elapsed().ok();
        if hash.is_some() && age().is_some_and(|a| a > Duration::from_secs(3600)) {
            let _ = fs::remove_file(e.path());
        }
    }
}

pub(crate) fn media_aad(blob_id: &str) -> Vec<u8> {
    format!("waymark locked media {blob_id}").into_bytes()
}

/// Records in the file's mtime that it was seen in use at `now_ms`, or removes it once it has
/// not been for the grace period. True if removed.
fn sweep(e: &fs::DirEntry, used: bool, now_ms: i64) -> Result<bool> {
    let seen = e
        .metadata()?
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as i64;
    if used {
        if now_ms - seen > 24 * 3600 * 1000 {
            let t = UNIX_EPOCH + Duration::from_millis(now_ms.max(0) as u64);
            let _ = fs::File::options()
                .write(true)
                .open(e.path())
                .and_then(|f| f.set_modified(t));
        }
    } else if now_ms - seen > GRACE_MS {
        fs::remove_file(e.path())?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn read_media(dir: &Path, hash: &str) -> Result<(Vec<u8>, &'static str)> {
    if !is_hash(hash) {
        return Err(Error::Invalid("bad image id".into()));
    }
    for (ext, mime) in KINDS {
        if let Ok(b) = fs::read(dir.join(format!("{hash}.{ext}"))) {
            return Ok((b, mime));
        }
    }
    Err(Error::NotFound(format!("image {hash}")))
}

fn check_image(bytes: &[u8]) -> Result<()> {
    check_size(MediaKind::Image, bytes.len())?;
    if sniff(bytes).map(kind_of) != Some(MediaKind::Image) {
        return Err(Error::Invalid(IMAGES_ONLY.into()));
    }
    Ok(())
}

impl Vault {
    pub(crate) fn images_dir(&self) -> PathBuf {
        self.store.root().join("images")
    }

    /// Stores an image (PNG, JPEG, GIF, WebP up to 20 MB). Returns its hash; the same bytes give the same hash.
    pub fn add_image(&mut self, bytes: &[u8]) -> Result<String> {
        check_image(bytes)?;
        Ok(self.add_media(bytes)?.0)
    }

    /// `add_image` into a note: a locked note's image is only ever written sealed.
    pub fn add_image_for(&mut self, note_id: &str, bytes: &[u8]) -> Result<String> {
        check_image(bytes)?;
        Ok(self.add_media_for(note_id, bytes)?.0)
    }

    /// Stores an image or a recording (M4A, MP3, WAV up to 200 MB).
    pub fn add_media(&mut self, bytes: &[u8]) -> Result<(String, MediaKind)> {
        store_media(&self.images_dir(), bytes)
    }

    pub fn image(&self, hash: &str) -> Result<(Vec<u8>, &'static str)> {
        self.media(hash)
    }

    /// Bytes and mime type of a stored image or recording. A sealed one is opened while its
    /// key is held: only in memory, unless a plain note references it too (its link was moved
    /// out of a locked note), which gets it a plain copy. Never write what this returns for a
    /// locked note to disk.
    pub fn media(&self, hash: &str) -> Result<(Vec<u8>, &'static str)> {
        let missing = match read_media(&self.images_dir(), hash) {
            Err(e @ Error::NotFound(_)) => e,
            found => return found,
        };
        let Some((bytes, mime)) = self.open_sealed(hash)? else {
            return Err(missing);
        };
        // Only plain notes' rows have text.
        if self
            .index
            .bodies()?
            .iter()
            .any(|b| references(b).any(|h| h == hash))
        {
            store_media(&self.images_dir(), &bytes)?;
        }
        Ok((bytes, mime))
    }

    fn open_sealed(&self, hash: &str) -> Result<Option<(Vec<u8>, &'static str)>> {
        for key in self.unlocked.values() {
            let id = keyed_hash(key, hash.as_bytes());
            let Ok(sealed) = fs::read(self.locked_media_path(&id)) else {
                continue;
            };
            let bytes = open(key, &media_aad(&id), &sealed)?;
            let i = check_media(&bytes)?;
            return Ok(Some((bytes, KINDS[i].1)));
        }
        Ok(None)
    }

    /// Whether an open copy is on this device: locking the note that shows it takes it away.
    pub fn has_plain_media(&self, hash: &str) -> bool {
        let dir = self.images_dir();
        KINDS
            .iter()
            .any(|(ext, _)| dir.join(format!("{hash}.{ext}")).exists())
    }

    /// Writes the plain copy of a file a plain note references that is only here sealed.
    /// Nothing happens without its key.
    pub(crate) fn unseal_for_plain(&self, hash: &str) -> Result<()> {
        if !self.has_plain_media(hash)
            && let Some((bytes, _)) = self.open_sealed(hash)?
        {
            store_media(&self.images_dir(), &bytes)?;
        }
        Ok(())
    }

    /// `add_media` for the note it goes into: a locked note's file is only ever written sealed.
    pub fn add_media_for(&mut self, note_id: &str, bytes: &[u8]) -> Result<(String, MediaKind)> {
        if !self.workspace.is_locked(note_id) {
            return self.add_media(bytes);
        }
        let key = self.locked_key(note_id)?;
        let kind = kind_of(check_media(bytes)?);
        let hash = sha256_hex(&[bytes]);
        let id = keyed_hash(key, hash.as_bytes());
        self.seal_media(key, &id, bytes)?;
        let mut ids = self.workspace.locked_media(note_id);
        ids.push(id);
        self.workspace.set_locked_media(note_id, &ids);
        self.save_workspace()?;
        self.touch_unlocked();
        Ok((hash, kind))
    }

    pub(crate) fn locked_media_path(&self, blob_id: &str) -> PathBuf {
        let media = self.store.root().join("media");
        media.join(format!("{blob_id}.locked"))
    }

    fn seal_media(&self, key: &Key, blob_id: &str, bytes: &[u8]) -> Result<()> {
        fs::create_dir_all(self.store.root().join("media"))?;
        write_atomic(
            &self.locked_media_path(blob_id),
            &seal(key, &media_aad(blob_id), bytes),
        )
    }

    /// Seals with `key` each file `body` references that is here and not sealed with it yet.
    /// Returns the blob ids of all it references, for the note's record.
    pub(crate) fn seal_referenced(&self, key: &Key, body: &str) -> Result<Vec<String>> {
        let hashes: BTreeSet<&str> = references(body).collect();
        let mut ids = vec![];
        for hash in hashes {
            let id = keyed_hash(key, hash.as_bytes());
            if !self.locked_media_path(&id).exists()
                && let Ok((bytes, _)) = self.media(hash)
            {
                self.seal_media(key, &id, &bytes)?;
            }
            ids.push(id);
        }
        Ok(ids)
    }

    fn due_path(&self) -> PathBuf {
        self.store.root().join("media").join("plain_due.json")
    }

    fn due_media(&self) -> BTreeSet<(String, String, String)> {
        fs::read(self.due_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Notes down, on disk, which plain files must go if `note_id` is (or stays) locked: the
    /// ones `body` references that are sealed with `key`. `drop_marked_media` acts on it, at
    /// once or at the next open: without the key, a plain file can't be matched to its sealed one.
    pub(crate) fn mark_plain_media(&self, note_id: &str, key: &Key, body: &str) -> Result<()> {
        let mut due = self.due_media();
        for hash in references(body) {
            let blob = keyed_hash(key, hash.as_bytes());
            if self.locked_media_path(&blob).exists() {
                due.insert((note_id.into(), hash.into(), blob));
            }
        }
        if due.is_empty() {
            return Ok(());
        }
        let json = serde_json::to_vec(&due).expect("json");
        write_atomic(&self.due_path(), &json)
    }

    /// Deletes each marked plain file whose note is locked, that is sealed here and that no
    /// plain note's row names.
    pub(crate) fn drop_marked_media(&self) -> Result<()> {
        let due = self.due_media();
        if due.is_empty() {
            return Ok(());
        }
        let bodies = self.index.bodies()?;
        let used: HashSet<&str> = bodies.iter().flat_map(|b| references(b)).collect();
        for (note_id, hash, blob) in &due {
            if !self.workspace.is_locked(note_id)
                || used.contains(hash.as_str())
                || !is_hash(hash)
                || !self.locked_media_path(blob).exists()
            {
                continue;
            }
            for (ext, _) in KINDS {
                match fs::remove_file(self.images_dir().join(format!("{hash}.{ext}"))) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
        }
        fs::remove_file(self.due_path())?;
        Ok(())
    }

    /// Blob ids of the sealed files on this device.
    pub(crate) fn locked_media_ids(&self) -> Vec<String> {
        let Ok(rd) = fs::read_dir(self.store.root().join("media")) else {
            return vec![];
        };
        rd.flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                name.strip_suffix(".locked").map(String::from)
            })
            .filter(|id| is_hash(id))
            .collect()
    }

    /// Blob ids listed in any locked note's record.
    pub(crate) fn listed_media(&self) -> HashSet<String> {
        self.workspace
            .locked_ids()
            .iter()
            .flat_map(|id| self.workspace.locked_media(id))
            .collect()
    }

    /// Deletes sealed files no locked note has listed for 30 days. Returns their blob ids.
    pub fn collect_locked_media(&mut self, now_ms: i64) -> Result<Vec<String>> {
        let listed = self.listed_media();
        let Ok(rd) = fs::read_dir(self.store.root().join("media")) else {
            return Ok(vec![]);
        };
        let mut gone = vec![];
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".locked").filter(|id| is_hash(id)) else {
                continue;
            };
            if sweep(&e, listed.contains(id), now_ms)? {
                gone.push(id.to_string());
            }
        }
        Ok(gone)
    }

    /// Hashes of all images stored on this device.
    pub(crate) fn image_hashes(&self) -> Vec<String> {
        let Ok(rd) = fs::read_dir(self.store.root().join("images")) else {
            return vec![];
        };
        rd.flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_str()
                    .and_then(|n| n.split('.').next())
                    .map(String::from)
            })
            .filter(|h| is_hash(h))
            .collect()
    }

    /// Deletes images no note (trashed and locked ones included) has referenced for 30 days.
    pub fn collect_images(&mut self, now_ms: i64) -> Result<Vec<String>> {
        let mut bodies = self.index.bodies()?;
        // A locked note's row has no text. One locked elsewhere and not sealed here yet still
        // has its plain file.
        for id in self.workspace.locked_ids() {
            if let Ok(doc) = self
                .store
                .read_note(&id)
                .and_then(|b| NoteDoc::from_snapshot(&b))
            {
                bodies.push(doc.body());
            }
        }
        let used: HashSet<&str> = bodies.iter().flat_map(|b| references(b)).collect();
        // A listed file whose sealed copy isn't here may be any of the plain ones, and telling
        // which takes the key: none goes until it has arrived.
        // ponytail: a reference to a file that exists nowhere keeps this on; match by key if
        // unused images pile up.
        let here: HashSet<String> = self.locked_media_ids().into_iter().collect();
        // Nor can anyone tell what a damaged note uses.
        let keep_all = !self.listed_media().is_subset(&here) || !self.unreadable.is_empty();
        let mut gone = vec![];
        for (ext, _) in KINDS {
            let Ok(rd) = fs::read_dir(self.store.root().join("images")) else {
                break;
            };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(hash) = name.strip_suffix(&format!(".{ext}")) else {
                    continue;
                };
                let in_use = used.contains(hash);
                if is_hash(hash) && (in_use || !keep_all) && sweep(&e, in_use, now_ms)? {
                    gone.push(hash.to_string());
                }
            }
        }
        Ok(gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Checked by length: no need to allocate 200 MB.
    #[test]
    fn audio_over_200_mb_is_refused() {
        assert!(check_size(MediaKind::Audio, MAX_AUDIO_BYTES).is_ok());
        assert!(check_size(MediaKind::Audio, MAX_AUDIO_BYTES + 1).is_err());
        assert!(check_size(MediaKind::Image, MAX_IMAGE_BYTES + 1).is_err());
    }
}
