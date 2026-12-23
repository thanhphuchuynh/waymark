//! Pasted images: stored by content hash in `<data>/images`, referenced as `wm-img://<hash>`.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::{Error, Result, Vault};

pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const GRACE_MS: i64 = 30 * 24 * 3600 * 1000;
const KINDS: [(&str, &str); 4] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
];

/// File type from magic bytes. SVG is deliberately absent: it can carry script.
fn sniff(b: &[u8]) -> Option<usize> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(0)
    } else if b.starts_with(b"\xff\xd8\xff") {
        Some(1)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some(2)
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(3)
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

/// Image hashes referenced from a Markdown body.
pub(crate) fn references(body: &str) -> impl Iterator<Item = &str> {
    body.match_indices("wm-img://")
        .filter_map(move |(i, m)| body.get(i + m.len()..i + m.len() + 64))
        .filter(|h| is_hash(h))
}

/// Stores an image in `dir` (the vault's `images/`). Returns its hash.
pub(crate) fn store_image(dir: &Path, bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(Error::Invalid("images can be at most 20 MB".into()));
    }
    let kind = sniff(bytes)
        .ok_or_else(|| Error::Invalid("only PNG, JPEG, GIF and WebP images can be added".into()))?;
    let hash = sha256_hex(&[bytes]);
    let path = dir.join(format!("{hash}.{}", KINDS[kind].0));
    if !path.exists() {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".{hash}.tmp"));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)?;
    }
    Ok(hash)
}

pub(crate) fn read_image(dir: &Path, hash: &str) -> Result<(Vec<u8>, &'static str)> {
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

impl Vault {
    pub(crate) fn images_dir(&self) -> PathBuf {
        self.store.root().join("images")
    }

    /// Stores an image (PNG, JPEG, GIF, WebP up to 20 MB). Returns its hash; the same bytes give the same hash.
    pub fn add_image(&mut self, bytes: &[u8]) -> Result<String> {
        store_image(&self.images_dir(), bytes)
    }

    pub fn image(&self, hash: &str) -> Result<(Vec<u8>, &'static str)> {
        read_image(&self.images_dir(), hash)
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

    /// Deletes images no note (trashed ones included) has referenced for 30 days.
    pub fn collect_images(&mut self, now_ms: i64) -> Result<Vec<String>> {
        let used: std::collections::HashSet<String> = self
            .index
            .bodies()?
            .iter()
            .flat_map(|b| references(b).map(String::from).collect::<Vec<_>>())
            .collect();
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
                let seen = e
                    .metadata()?
                    .modified()?
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or(Duration::ZERO)
                    .as_millis() as i64;
                if used.contains(hash) {
                    // The file's mtime records "last seen in use", so the grace period starts when it stops being used.
                    if now_ms - seen > 24 * 3600 * 1000 {
                        let t = UNIX_EPOCH + Duration::from_millis(now_ms.max(0) as u64);
                        let _ = fs::File::options()
                            .write(true)
                            .open(e.path())
                            .and_then(|f| f.set_modified(t));
                    }
                } else if is_hash(hash) && now_ms - seen > GRACE_MS {
                    fs::remove_file(e.path())?;
                    gone.push(hash.to_string());
                }
            }
        }
        Ok(gone)
    }
}
