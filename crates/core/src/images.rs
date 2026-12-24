//! The media store: images and recordings, stored by content hash in `<data>/images`,
//! referenced as `wm-img://<hash>` and `wm-audio://<hash>`.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::{Error, Result, Vault};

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

/// Stores an image or recording in `dir` (the vault's `images/`). Returns its hash and kind.
pub(crate) fn store_media(dir: &Path, bytes: &[u8]) -> Result<(String, MediaKind)> {
    let i = sniff(bytes).ok_or_else(|| {
        Error::Invalid(
            "only PNG, JPEG, GIF and WebP images and M4A, MP3 and WAV audio can be added".into(),
        )
    })?;
    let kind = kind_of(i);
    check_size(kind, bytes.len())?;
    let hash = sha256_hex(&[bytes]);
    let path = dir.join(format!("{hash}.{}", KINDS[i].0));
    if !path.exists() {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".{hash}.tmp"));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)?;
    }
    Ok((hash, kind))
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

impl Vault {
    pub(crate) fn images_dir(&self) -> PathBuf {
        self.store.root().join("images")
    }

    /// Stores an image (PNG, JPEG, GIF, WebP up to 20 MB). Returns its hash; the same bytes give the same hash.
    pub fn add_image(&mut self, bytes: &[u8]) -> Result<String> {
        check_size(MediaKind::Image, bytes.len())?;
        if sniff(bytes).map(kind_of) != Some(MediaKind::Image) {
            return Err(Error::Invalid(IMAGES_ONLY.into()));
        }
        Ok(self.add_media(bytes)?.0)
    }

    /// Stores an image or a recording (M4A, MP3, WAV up to 200 MB).
    pub fn add_media(&mut self, bytes: &[u8]) -> Result<(String, MediaKind)> {
        store_media(&self.images_dir(), bytes)
    }

    pub fn image(&self, hash: &str) -> Result<(Vec<u8>, &'static str)> {
        self.media(hash)
    }

    /// Bytes and mime type of a stored image or recording.
    pub fn media(&self, hash: &str) -> Result<(Vec<u8>, &'static str)> {
        read_media(&self.images_dir(), hash)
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
