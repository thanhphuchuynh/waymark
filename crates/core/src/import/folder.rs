//! A folder of Markdown files (Notes' own "Export as Markdown", an Obsidian vault) as `ImportItem`s.
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use unicode_normalization::UnicodeNormalization;

use super::text::{Becomes, Reference, rewrite};
use super::{AttachmentKind, Found, ImportAttachment, ImportIssue, ImportItem};
use crate::Result;

const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

fn issue(title: &str, message: impl Into<String>) -> ImportIssue {
    ImportIssue {
        note_title: title.into(),
        message: message.into(),
        note_id: None,
    }
}

/// Lowercased extension of a file name or path.
fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn is_note(name: &str) -> bool {
    matches!(extension(name).as_str(), "md" | "markdown" | "txt")
}

/// Names compare like the Mac's file system does: any case, any Unicode form.
fn key(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase()
}

/// Every plain file under `dir` as a `/`-separated relative path. Dot names are skipped, and so
/// are symlinks, which could loop or lead outside the folder.
fn walk(dir: &Path, rel: &str, out: &mut Vec<String>, issues: &mut Vec<ImportIssue>) -> Result<()> {
    for e in fs::read_dir(dir.join(rel))? {
        let e = e?;
        let Ok(name) = e.file_name().into_string() else {
            issues.push(issue(
                &e.file_name().to_string_lossy(),
                "Skipped: the file name isn't readable",
            ));
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let kind = e.file_type()?;
        if kind.is_symlink() {
            issues.push(issue(&path, "Skipped: it is a symbolic link"));
        } else if kind.is_dir() {
            if let Err(e) = walk(dir, &path, out, issues) {
                issues.push(issue(&path, format!("Folder not read: {e}")));
            }
        } else if kind.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// The folder's files, for resolving links. Only these can ever be attached.
struct Files {
    by_path: HashMap<String, String>,
    by_name: HashMap<String, String>,
}

impl Files {
    fn new(paths: &[String]) -> Files {
        let mut f = Files {
            by_path: HashMap::new(),
            by_name: HashMap::new(),
        };
        for p in paths {
            f.by_path.insert(key(p), p.clone());
            let name = p.rsplit('/').next().unwrap_or(p);
            f.by_name.entry(key(name)).or_insert_with(|| p.clone());
        }
        f
    }

    /// Next to the note (or relative to it), then from the top, then anywhere by name.
    fn resolve(&self, note_dir: &str, target: &str) -> Option<&String> {
        let join = |base: &str| {
            let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
            for p in target.split('/') {
                match p {
                    "" | "." => {}
                    ".." => {
                        parts.pop()?;
                    }
                    p => parts.push(p),
                }
            }
            self.by_path.get(&key(&parts.join("/")))
        };
        join(note_dir).or_else(|| join("")).or_else(|| {
            self.by_name
                .get(&key(target.rsplit('/').next().unwrap_or(target)))
        })
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// A link target that names a file here: not empty and not a URL with a scheme.
fn local(dest: &str) -> Option<String> {
    let scheme = dest.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1
            && s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    (!dest.is_empty() && !scheme).then(|| percent_decode(dest))
}

/// What a link to `target` attaches. None: a note, or nothing we know of.
fn kind_of(target: &str, found: Option<&String>) -> Option<AttachmentKind> {
    let ext = extension(found.map_or(target, String::as_str));
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "tif" | "tiff" | "bmp" | "svg" => {
            AttachmentKind::Image
        }
        "m4a" | "mp3" | "wav" | "aac" => AttachmentKind::Audio,
        "pdf" | "mp4" | "mov" | "zip" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => {
            AttachmentKind::Unsupported(ext.to_uppercase())
        }
        _ if found.is_some_and(|p| !is_note(p)) => AttachmentKind::Unsupported("File".into()),
        _ => return None,
    })
}

/// An image's alt text, without the size Obsidian writes there: `A map|300`, `[[a.png|300x200]]`.
fn alt<'a>(r: &Reference<'a>) -> &'a str {
    let size = |s: &str| s.split('x').all(|n| n.parse::<u32>().is_ok());
    match r.label.rsplit_once('|') {
        Some((words, last)) if size(last) => words,
        None if r.original.starts_with("![[") && size(r.label) => "",
        _ => r.label,
    }
}

/// What a link, embed or picture in a note in `note_dir` becomes.
fn resolve(r: &Reference, dir: &Path, note_dir: &str, files: &Files) -> Becomes {
    let wiki = r.original.starts_with("![[");
    let target = match wiki {
        true => Some(r.target.to_string()),
        false => local(r.target),
    };
    let Some(mut target) = target else {
        return Becomes::Unchanged;
    };
    let mut found = files.resolve(note_dir, &target);
    if !r.embed && found.is_none() {
        target.truncate(target.find('#').unwrap_or(target.len()));
        found = files.resolve(note_dir, &target);
        if found.is_none() {
            return Becomes::Unchanged;
        }
    }
    match kind_of(&target, found) {
        Some(kind) => Becomes::Attachment(ImportAttachment {
            kind,
            name: target.rsplit('/').next().unwrap_or(&target).to_string(),
            path: found.map(|p| dir.join(p)),
            bytes: None,
            original: r.original.to_string(),
            alt: match r.embed {
                true => alt(r).to_string(),
                false => String::new(), // its words are in the text
            },
            remote: None,
        }),
        // An embedded note becomes a link to it.
        None if wiki && found.is_none() => Becomes::Text(r.original[1..].to_string()),
        None => Becomes::Unchanged,
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        return serde_json::from_str(s).unwrap_or_else(|_| s[1..s.len() - 1].to_string());
    }
    match s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None => s.to_string(),
    }
}

/// The lines between a leading `---` and its closing line, and the text after. None unless it
/// looks like `key: value` pairs: a note may just start with a horizontal rule.
fn front_matter(text: &str) -> Option<(Vec<&str>, &str)> {
    let mut rest = text.strip_prefix("---\n")?;
    let mut lines = vec![];
    loop {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        if matches!(line.trim_end(), "---" | "...") {
            return Some((lines, after));
        }
        let top = !line.is_empty() && !line.starts_with([' ', '\t', '#', '-', ']', '}']);
        if rest.is_empty() || (top && !line.contains(':')) {
            return None;
        }
        lines.push(line);
        rest = after;
    }
}

/// Title, tags and the other lines of a front matter block.
fn read_front_matter<'a>(lines: &[&'a str]) -> (Option<String>, Vec<String>, Vec<&'a str>) {
    let (mut title, mut tags, mut other) = (None, vec![], vec![]);
    let mut in_tags = false;
    for &line in lines {
        let nested = line.starts_with([' ', '\t', '-']);
        if in_tags && nested {
            if let Some(t) = line.trim().strip_prefix('-') {
                tags.push(unquote(t));
            }
            continue;
        }
        in_tags = false;
        match line.split_once(':') {
            Some(("tags", v)) if !nested => {
                in_tags = true;
                let v = v.trim();
                let v = v
                    .strip_prefix('[')
                    .and_then(|v| v.strip_suffix(']'))
                    .unwrap_or(v);
                tags.extend(v.split(',').map(unquote));
            }
            // A block scalar (`|`, `>`) stays with the other lines.
            Some(("title", v)) if !nested && !v.trim().starts_with(['|', '>']) => {
                title = Some(unquote(v)).filter(|t| !t.is_empty());
            }
            _ => other.push(line),
        }
    }
    for t in &mut tags {
        *t = t.trim_start_matches('#').trim().to_string();
    }
    tags.retain(|t| !t.is_empty());
    (title, tags, other)
}

fn ms(t: std::io::Result<SystemTime>) -> Option<i64> {
    t.ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

/// Reads every note under `dir`; what can't be read is returned as issues.
/// The source ids are `folder:<folder name>/<relative path>`.
pub fn read_markdown_folder(dir: &Path) -> Result<Found> {
    let folder_name = dir.file_name().unwrap_or_default().to_string_lossy();
    let (mut paths, mut issues, mut items) = (vec![], vec![], vec![]);
    walk(dir, "", &mut paths, &mut issues)?;
    paths.sort();
    let files = Files::new(&paths);
    for rel in paths.iter().filter(|p| is_note(p)) {
        let path = dir.join(rel);
        let (note_dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let read = || -> std::result::Result<(String, fs::Metadata), String> {
            let failed = |e: std::io::Error| format!("File not read: {e}");
            let info = fs::metadata(&path).map_err(failed)?;
            if info.len() > MAX_FILE_BYTES {
                return Err("Skipped: the file is over 10 MB".into());
            }
            let text = String::from_utf8(fs::read(&path).map_err(failed)?)
                .map_err(|_| "Skipped: the file isn't UTF-8 text")?;
            Ok((text, info))
        };
        let (text, info) = match read() {
            Ok(r) => r,
            Err(message) => {
                issues.push(issue(name, message));
                continue;
            }
        };
        // U+FFFC is what marks attachments from here on.
        let text = text
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\u{FFFC}', "");
        let (mut title, mut tags, mut yaml, mut rest) = (None, vec![], vec![], text.as_str());
        if let Some((lines, after)) = front_matter(&text) {
            (title, tags, yaml) = read_front_matter(&lines);
            rest = after.trim_start_matches('\n');
        }
        let (mut body, attachments) = rewrite(rest, Some(&mut tags), &mut |r| {
            resolve(&r, dir, note_dir, &files)
        });
        let yaml = yaml.join("\n");
        if !yaml.trim().is_empty() {
            let mut fence = "```".to_string();
            while yaml.contains(&fence) {
                fence.push('`');
            }
            body = format!("{fence}yaml\n{yaml}\n{fence}\n\n{body}");
        }
        let updated_at = ms(info.modified());
        items.push(ImportItem {
            source: format!("folder:{folder_name}/{rel}"),
            title: title
                .unwrap_or_else(|| name.rsplit_once('.').map_or(name, |(stem, _)| stem).into()),
            body,
            folder_path: note_dir
                .split('/')
                .filter(|p| !p.is_empty())
                .map(String::from)
                .collect(),
            tags,
            created_at: ms(info.created()).or(updated_at),
            updated_at,
            attachments,
            ..Default::default()
        });
    }
    Ok(Found {
        items,
        issues,
        root_name: format!("From {folder_name}"),
        commit_message: "import:folder",
        ..Default::default()
    })
}
