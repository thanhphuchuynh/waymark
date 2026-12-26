//! An attachment's row and files (read in place) → what goes in the note.
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};

use super::{db, table};
use crate::import::{AttachmentKind, ImportAttachment};

/// UTIs of attachments that are text in the line: hashtags, mentions, note links.
pub const INLINE: &str = "com.apple.notes.inlinetextattachment.";
pub const HASHTAG: &str = "com.apple.notes.inlinetextattachment.hashtag";
const IMAGES: [&str; 10] = [
    "public.jpeg",
    "public.png",
    "public.heic",
    "public.heif",
    "public.tiff",
    "com.compuserve.gif",
    "org.webmproject.webp",
    "public.webp",
    "com.microsoft.bmp",
    "public.image",
];
const AUDIO: [&str; 6] = [
    "com.apple.m4a-audio",
    "public.mpeg-4-audio",
    "public.mp3",
    "com.microsoft.waveform-audio",
    "public.aac-audio",
    "com.apple.coreaudio-format",
];

pub enum Resolved {
    /// One placeholder each.
    Files(Vec<ImportAttachment>),
    /// Plain text in the line.
    Text(String),
    /// Markdown on its own lines (a table), with what it found on the way.
    Block {
        md: String,
        issues: Vec<String>,
        tags: Vec<String>,
    },
}

#[derive(Default)]
struct Row {
    pk: i64,
    title: Option<String>,
    url: Option<String>,
    alt: Option<String>,
    mergeable: Option<Vec<u8>>,
    media_id: Option<String>,
    file: Option<String>,
}

fn row(conn: &Connection, id: &str) -> crate::Result<Option<Row>> {
    let cols = db::columns(conn)?;
    let col = |names: &[&str]| db::col(&cols, "o", names);
    let sql = format!(
        "SELECT o.Z_PK, {}, {}, {}, {}, m.ZIDENTIFIER, {}
         FROM ZICCLOUDSYNCINGOBJECT o LEFT JOIN ZICCLOUDSYNCINGOBJECT m ON m.Z_PK = {}
         WHERE o.ZIDENTIFIER = ?1 ORDER BY o.Z_PK LIMIT 1",
        col(&["ZTITLE"]),
        col(&["ZURLSTRING"]),
        col(&["ZALTTEXT"]),
        col(&["ZMERGEABLEDATA1", "ZMERGEABLEDATA"]),
        db::col(&cols, "m", &["ZFILENAME"]),
        col(&["ZMEDIA"]),
    );
    Ok(conn
        .query_row(&sql, [id], |r| {
            Ok(Row {
                pk: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                alt: r.get(3)?,
                mergeable: r.get(4)?,
                media_id: r.get(5)?,
                file: r.get(6)?,
            })
        })
        .optional()?)
}

/// Identifiers of a scan's pages, in page order.
fn children(conn: &Connection, pk: i64) -> crate::Result<Vec<String>> {
    let cols = db::columns(conn)?;
    // ponytail: Z_PK order; the gallery's mergeable data holds the true order if pages get reordered.
    let sql = format!(
        "SELECT o.ZIDENTIFIER FROM ZICCLOUDSYNCINGOBJECT o WHERE {} = ?1 ORDER BY o.Z_PK",
        db::col(&cols, "o", &["ZPARENTATTACHMENT"])
    );
    Ok(conn
        .prepare(&sql)?
        .query_map([pk], |r| r.get::<_, Option<String>>(0))?
        .filter_map(|r| r.transpose())
        .collect::<rusqlite::Result<_>>()?)
}

/// What attachment `id` (of type `uti`) becomes. Files are looked up under
/// `<container>/Accounts/<account>/`; one that isn't found has no `path`, which the writer
/// reports.
pub fn resolve(conn: &Connection, container: &Path, id: &str, uti: &str) -> Resolved {
    // A missing row (or a store we can't query) leaves the files unfound, which is reported.
    let r = row(conn, id).ok().flatten().unwrap_or_default();
    if uti.starts_with(INLINE) {
        return Resolved::Text(r.alt.unwrap_or_default());
    }
    let named = r
        .file
        .clone()
        .or(r.title.clone())
        .unwrap_or_else(|| id.into());
    let file = |kind, name, path| ImportAttachment {
        kind,
        name,
        path,
        bytes: None,
        // It is no link in the text there.
        original: String::new(),
        alt: String::new(),
        remote: None,
    };
    let one = match uti {
        "com.apple.notes.table" => {
            // Cells resolve their own attachments.
            let mut cell = |id: &str, uti: &str| resolve(conn, container, id, uti);
            return table::to_gfm(r.mergeable.as_deref().unwrap_or_default(), &mut cell);
        }
        "com.apple.notes.gallery" | "com.apple.paper.doc.scan" => {
            let pages = children(conn, r.pk).unwrap_or_default();
            if pages.is_empty() {
                file(AttachmentKind::Image, named, page(container, id, &r))
            } else {
                return Resolved::Files(
                    pages
                        .iter()
                        .map(|p| {
                            let pr = row(conn, p).ok().flatten().unwrap_or_default();
                            let name = pr.file.clone().unwrap_or_else(|| p.clone());
                            file(AttachmentKind::Image, name, page(container, p, &pr))
                        })
                        .collect(),
                );
            }
        }
        "public.url" => match r.url {
            Some(url) => file(AttachmentKind::Link(url), r.title.unwrap_or_default(), None),
            None => file(AttachmentKind::Unsupported("Link".into()), named, None),
        },
        "com.apple.drawing" | "com.apple.drawing.2" | "com.apple.paper" => {
            file(AttachmentKind::Image, named, fallback(container, id))
        }
        u if AUDIO.contains(&u) => {
            let path = media(container, &r);
            let name = r.title.unwrap_or_else(|| "Recording".into());
            file(AttachmentKind::Audio, name, path)
        }
        u if IMAGES.contains(&u) => {
            let path = media(container, &r);
            file(AttachmentKind::Image, named, path)
        }
        "com.adobe.pdf" => file(AttachmentKind::Unsupported("PDF".into()), named, None),
        _ => file(AttachmentKind::Unsupported("File".into()), named, None),
    };
    Resolved::Files(vec![one])
}

/// A scan page: the cropped image (its fallback image), else the original.
fn page(container: &Path, id: &str, r: &Row) -> Option<PathBuf> {
    fallback(container, id).or_else(|| media(container, r))
}

/// `Media/<media id>/…/<file name>`.
fn media(container: &Path, r: &Row) -> Option<PathBuf> {
    find(
        container,
        &format!("Media/{}", safe(r.media_id.as_deref()?)?),
        r.file.as_deref(),
    )
}

/// `FallbackImages/<id>.png|.jpg|.jpeg`, or the file in `FallbackImages/<id>/<generation>/`.
fn fallback(container: &Path, id: &str) -> Option<PathBuf> {
    let id = safe(id)?;
    ["png", "jpg", "jpeg"]
        .iter()
        .map(|ext| format!("{id}.{ext}"))
        .chain([id.to_string()])
        .find_map(|p| find(container, &format!("FallbackImages/{p}"), None))
}

/// An identifier that stays one path component.
fn safe(id: &str) -> Option<&str> {
    (!id.is_empty() && !id.contains(['/', '\\']) && !id.starts_with('.')).then_some(id)
}

/// The first file (named `name`, else any) at or under `Accounts/<any>/<rel>`, in name order.
fn find(container: &Path, rel: &str, name: Option<&str>) -> Option<PathBuf> {
    sorted(&container.join("Accounts"))
        .into_iter()
        .find_map(|account| walk(&account.join(rel), name, 3))
}

fn walk(path: &Path, name: Option<&str>, depth: u8) -> Option<PathBuf> {
    let meta = fs::metadata(path).ok()?;
    if meta.is_file() {
        let matches = name.is_none_or(|n| path.file_name().is_some_and(|f| f == n));
        return matches.then(|| path.to_path_buf());
    }
    if depth == 0 || !meta.is_dir() {
        return None;
    }
    sorted(path)
        .into_iter()
        .find_map(|p| walk(&p, name, depth - 1))
}

/// A folder's entries without dotfiles, sorted.
fn sorted(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}
