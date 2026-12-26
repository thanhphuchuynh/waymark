//! Markdown files as `ImportItem`s: a folder (Notes' own "Export as Markdown", an Obsidian vault)
//! or loose ones.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::text::{Becomes, Reference, code_at, code_ranges, rewrite};
use super::{AttachmentKind, Found, ImportAttachment, ImportIssue, ImportItem, issue};
use crate::links::{self, key};
use crate::workspace::nfc;
use crate::{Error, Result};

const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_LEVELS: usize = 64;

/// More than this isn't imported at all: the text of every note is in memory until the end.
struct Limits {
    files: usize,
    text: u64,
}

const LIMITS: Limits = Limits {
    files: 200_000,
    text: 1 << 30,
};

fn too_large(what: &str) -> Error {
    Error::Invalid(format!(
        "This folder is too large to import: more than {what}"
    ))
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

/// Without its extension.
fn stem(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

/// The folder of a path, and its name there.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Lists the plain files under `dir`, as `/`-separated relative paths. Dot names are skipped, and
/// so are symlinks, which could loop or lead outside the folder.
struct Walk<'a> {
    dir: &'a Path,
    /// How many more there may be.
    left: usize,
    files: Vec<String>,
    issues: Vec<ImportIssue>,
}

impl Walk<'_> {
    /// The folder at `rel`, which is `level` folders deep.
    fn folder(&mut self, rel: &str, level: usize) -> Result<()> {
        for e in fs::read_dir(self.dir.join(rel))? {
            let e = e?;
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let path = match rel {
                "" => name.to_string(),
                _ => format!("{rel}/{name}"),
            };
            let kind = e.file_type()?;
            if kind.is_dir() && e.file_name().to_str().is_some() {
                let read = match level {
                    MAX_LEVELS => Err(io::Error::other("it is more than 64 folders deep").into()),
                    _ => self.folder(&path, level + 1),
                };
                match read {
                    Err(Error::Io(e)) => {
                        let message = format!("Folder not read: {e}");
                        self.issues.push(issue(&path, message));
                    }
                    read => read?,
                }
                continue;
            }
            let left = self.left.checked_sub(1);
            self.left = left.ok_or_else(|| too_large("200,000 files"))?;
            if e.file_name().to_str().is_none() {
                self.issues
                    .push(issue(&path, "Skipped: the file name isn't readable"));
            } else if kind.is_symlink() {
                self.issues
                    .push(issue(&path, "Skipped: it is a symbolic link"));
            } else if kind.is_file() {
                self.files.push(path);
            } else {
                self.issues.push(issue(&path, "Skipped: it isn't a file"));
            }
        }
        Ok(())
    }
}

/// Files by path and by name, for resolving links; notes also without their extension. Only
/// these can ever be attached.
struct Files {
    /// The folder's own name.
    top: String,
    /// Obsidian's, with its rules for a name that several files have.
    vault: bool,
    paths: Vec<String>,
    keys: Vec<String>,
    by_path: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
}

impl Files {
    fn new(top: &str, paths: Vec<String>) -> Files {
        let (mut by_path, mut by_name) = (HashMap::new(), HashMap::new());
        let keys: Vec<String> = paths.iter().map(|p| key(p)).collect();
        for (i, path) in keys.iter().enumerate() {
            let short = is_note(path).then(|| stem(path));
            for path in short.into_iter().chain([path.as_str()]) {
                let name = split(path).1.to_string();
                by_name.entry(name).or_insert_with(Vec::new).push(i);
                by_path.entry(path.into()).or_insert_with(Vec::new).push(i);
            }
        }
        Files {
            top: top.into(),
            vault: false,
            paths,
            keys,
            by_path,
            by_name,
        }
    }

    /// What is at `target` as seen from `base`: with exactly this name first, then in any case.
    fn at(&self, base: &str, target: &str) -> Vec<usize> {
        let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
        for p in target.split('/') {
            match p {
                "" | "." => {}
                ".." if parts.pop().is_none() => return vec![],
                ".." => {}
                p => parts.push(p),
            }
        }
        let path = parts.join("/");
        let mut all = self.by_path.get(&key(&path)).cloned().unwrap_or_default();
        all.sort_by_key(|&i| self.paths[i] != path);
        all
    }

    /// From the note's folder, then from the top, else from above it: such a path has the name
    /// of this folder in it. With a `/` in front only from the top. Obsidian writes a path from
    /// the top where the name isn't enough, so in a vault the top comes first.
    fn by_path(&self, note_dir: &str, target: &str) -> Vec<usize> {
        let (near, from_top) = (self.at(note_dir, target), self.at("", target));
        let whole_path = self.vault && target.contains('/') && !target.starts_with('.');
        let mut all = match (target.starts_with('/'), whole_path) {
            (true, _) => from_top,
            (_, true) => [from_top, near].concat(),
            _ => [near, from_top].concat(),
        };
        let whole = format!("/{target}");
        if all.is_empty()
            && let Some((_, below)) = whole.rsplit_once(&format!("/{}/", self.top))
        {
            all = self.at("", below);
        }
        all
    }

    /// Wherever it is, by the name alone or with the end of its path.
    // ponytail: goes through every file of that name. 100,000 of one name, each linked to from
    // another folder, would take minutes.
    fn by_name(&self, target: &str) -> impl Iterator<Item = usize> {
        let target = key(target);
        let all = self.by_name.get(split(&target).1);
        let end = format!("/{target}");
        all.into_iter().flatten().copied().filter(move |&i| {
            let path = &self.keys[i];
            !target.contains('/') || path.ends_with(&end) || stem(path).ends_with(&end)
        })
    }

    /// The file an embed or a plain link goes to. Of several with its name the nearest: under the
    /// note's folder, then in a vault the shortest path. All of them, if several are as near.
    fn find(&self, note_dir: &str, target: &str) -> Vec<usize> {
        if let Some(&near) = self.by_path(note_dir, target).first() {
            return vec![near];
        }
        let (name, under) = (split(target).1, format!("{note_dir}/"));
        let rank = |i: usize| {
            let path = &self.paths[i];
            let length = if self.vault { path.chars().count() } else { 0 };
            (!path.ends_with(name), !path.starts_with(&under), length)
        };
        let Some(best) = self.by_name(target).map(rank).min() else {
            return vec![];
        };
        self.by_name(target).filter(|&i| rank(i) == best).collect()
    }

    /// The note a link names, if it is only one: another could be the wrong one.
    fn note(&self, note_dir: &str, target: &str) -> Option<usize> {
        let near = self.by_path(note_dir, target);
        let any = near.is_empty().then(|| self.by_name(target));
        let mut all = near.into_iter().chain(any.into_iter().flatten());
        let first = all.next()?;
        (is_note(&self.paths[first]) && all.all(|i| i == first)).then_some(first)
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
fn kind_of(target: &str, found: Option<&Path>) -> Option<AttachmentKind> {
    let path = found.map_or(target.into(), Path::to_string_lossy);
    Some(match extension(&path).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "tif" | "tiff" | "bmp" | "svg" => {
            AttachmentKind::Image
        }
        "m4a" | "mp3" | "wav" | "aac" => AttachmentKind::Audio,
        "pdf" | "mp4" | "mov" | "zip" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" => {
            AttachmentKind::Unsupported(extension(&path).to_uppercase())
        }
        _ if found.is_some() && !is_note(&path) => AttachmentKind::Unsupported("File".into()),
        _ => return None,
    })
}

/// An image's alt text, without the size Obsidian writes there: `A map|300`, `[[a.png|300x200]]`.
fn alt<'a>(r: &Reference<'a>) -> &'a str {
    let size = |s: &str| s.split('x').all(|n| n.parse::<u32>().is_ok());
    match r.label.rsplit_once('|') {
        Some((words, last)) if size(last) => words.trim_end_matches('\\'), // `\|` in a table
        None if r.original.starts_with("![[") && size(r.label) => "",
        _ => r.label,
    }
}

/// What a link, embed or picture becomes. `find` gives the file a target names, or all that it
/// may be, `note` the path and the title of the note it names.
fn resolve<'a>(
    r: &Reference,
    find: &mut dyn FnMut(&str) -> Vec<PathBuf>,
    note: &dyn Fn(&str) -> Option<(&'a str, &'a str)>,
    issues: &mut Vec<String>,
) -> Becomes {
    let wiki = r.original.starts_with("![[");
    let target = match wiki {
        true => Some(r.target.to_string()),
        false => local(r.target).filter(|t| !t.starts_with('#')),
    };
    let Some(mut target) = target else {
        return Becomes::Unchanged;
    };
    // Words of its own would be lost: `[see this](plan.md)` stays.
    if !r.embed
        && r.title.is_empty()
        && links::holds(r.label)
        && let Some((path, title)) = note(&target)
        && [title, split(path).1, stem(split(path).1)]
            .map(key)
            .contains(&key(r.label))
    {
        return Becomes::Text(format!("[[{title}]]"));
    }
    let mut found = find(&target);
    if found.is_empty()
        && let Some((path, _)) = target.split_once('#')
    {
        found = find(path);
        if !found.is_empty() || kind_of(&target, None).is_none() {
            target.truncate(path.len());
        }
    }
    if !r.embed && found.is_empty() {
        return Becomes::Unchanged;
    }
    let name = split(&target).1.to_string();
    match kind_of(&target, found.first().map(PathBuf::as_path)) {
        Some(_) if found.len() > 1 => {
            issues.push(several(&name));
            Becomes::Unchanged
        }
        Some(kind) => Becomes::Attachment(ImportAttachment {
            kind,
            name,
            path: found.pop(),
            bytes: None,
            original: r.original.to_string(),
            alt: match r.embed {
                true => alt(r).to_string(),
                false => String::new(), // its words are in the text
            },
            remote: None,
        }),
        // `![[#Heading]]` is in the note itself.
        None if found.is_empty() && !target.is_empty() => {
            issues.push(format!("Not found: {name}"));
            Becomes::Unchanged
        }
        // An embedded note becomes a link to it.
        None if wiki => Becomes::Text(r.original[1..].to_string()),
        None => Becomes::Unchanged,
    }
}

fn several(name: &str) -> String {
    format!("Several files are called {name}")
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

/// A value without its quotes, or without the comment behind it.
fn plain(s: &str) -> String {
    let s = s.trim();
    let text = unquote(s);
    if text != s {
        return text;
    }
    // A `#` inside the quotes starts none.
    let quote = s.chars().next().filter(|c| "\"'".contains(*c));
    let end = quote.and_then(|q| s[1..].find(q)).map_or(0, |n| n + 2);
    unquote(s[end..].find(" #").map_or(s, |n| &s[..end + n]))
}

/// The lines between a leading `---` and its closing line, and the text after. None unless they
/// are keys with their values: a note may just start with a horizontal rule.
fn front_matter(text: &str) -> Option<(Vec<&str>, &str)> {
    let (first, mut rest) = text.split_once('\n')?;
    if first.trim_end() != "---" {
        return None;
    }
    let (mut lines, mut keys, mut blank) = (vec![], false, true);
    loop {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        if matches!(line.trim_end(), "---" | "...") {
            return (keys || blank).then_some((lines, after));
        }
        if rest.is_empty() {
            return None;
        }
        if !line.trim().is_empty() {
            blank = false;
            match line.starts_with([' ', '\t', '-', ']', '}']) {
                true if !keys => return None, // goes on from no key
                false if line.starts_with('#') => {}
                false if !line.contains(':') => return None,
                _ => keys = true,
            }
        }
        lines.push(line);
        rest = after;
    }
}

/// The tags behind `tags:` and in the lines that go on from it. None: it isn't a list of tags.
fn read_tags(value: &str, more: &[&str]) -> Option<Vec<String>> {
    let value = value.trim();
    let more = more.iter().map(|l| l.trim()).filter(|l| !l.is_empty());
    let whole;
    let goes_on = more.clone().next().is_some();
    let tags: Vec<&str> = if value.is_empty() || value.starts_with('#') && goes_on {
        more.map(|l| l.strip_prefix('-')).collect::<Option<_>>()?
    } else if let Some(list) = value.strip_prefix('[') {
        whole = more.fold(list.to_string(), |all, l| all + " " + l);
        let (list, after) = whole.rsplit_once(']')?;
        if !after.is_empty() && !after.starts_with(" #") {
            return None;
        }
        list.split(',').collect()
    } else if goes_on || value.starts_with(['{', '|', '>']) {
        return None;
    } else {
        // `"a, b"` is one text; `"a", "b"` isn't.
        let inside = |q| value.strip_prefix(q)?.strip_suffix(q);
        let quoted = ['"', '\''].map(|q| inside(q).is_some_and(|v| !v.contains(q)));
        whole = match quoted {
            [false, false] => value.into(),
            _ => unquote(value),
        };
        match whole.contains(',') {
            true => whole.split(',').collect(),
            false if matches!(value, "null" | "~") => vec![],
            false => whole.split_whitespace().collect(),
        }
    };
    let tag = |t: &str| plain(t).trim_start_matches('#').trim().to_string();
    Some(
        tags.into_iter()
            .map(tag)
            .filter(|t| !t.is_empty())
            .collect(),
    )
}

/// Title, tags and the other lines of a front matter block.
fn read_front_matter<'a>(lines: &[&'a str]) -> (String, Vec<String>, Vec<&'a str>) {
    let (mut title, mut tags, mut other) = (String::new(), vec![], vec![]);
    let goes_on = |l: &str| l.trim().is_empty() || l.starts_with([' ', '\t', '-', ']', '}']);
    for entry in lines.chunk_by(|_, next| goes_on(next)) {
        let (name, value) = entry[0].split_once(':').unwrap_or((entry[0], ""));
        let more = &entry[1..];
        if matches!(name.trim_end().to_lowercase().as_str(), "tag" | "tags")
            && let Some(found) = read_tags(value, more)
        {
            tags.extend(found);
        } else if name.trim_end() == "title"
            && title.is_empty() // a second one stays
            && more.iter().all(|l| l.trim().is_empty())
            // A block (`|`, `>`) stays with the other lines.
            && !value.trim().starts_with(['|', '>'])
        {
            title = match value.trim() {
                "null" | "~" => String::new(),
                value => plain(value).trim().into(),
            };
        } else {
            other.extend(entry);
        }
    }
    (title, tags, other)
}

/// The first `# heading` outside code.
fn heading(text: &str) -> Option<&str> {
    let code = code_ranges(text);
    let mut next = 0;
    text.split_inclusive('\n').find_map(|line| {
        let at = next;
        next += line.len();
        let words = line.strip_prefix("# ")?.trim();
        (!words.is_empty() && code_at(&code, at).is_none()).then_some(words)
    })
}

fn ms(t: std::io::Result<SystemTime>) -> Option<i64> {
    t.ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

/// The text of a file, or why not.
fn read_text(path: &Path, info: &fs::Metadata) -> std::result::Result<String, String> {
    if !info.is_file() {
        return Err("Skipped: it isn't a file".into());
    }
    let mut bytes = vec![];
    // One byte more, to tell.
    let read = fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("File not read: {e}"))?;
    if read as u64 > MAX_FILE_BYTES {
        return Err("Skipped: the file is over 10 MB".into());
    }
    String::from_utf8(bytes).map_err(|_| "Skipped: the file isn't UTF-8 text".into())
}

/// A note that was read, its links still as they are in the file.
struct Note {
    /// Its number in `Files`.
    file: usize,
    /// The front matter Waymark has no field for, as a block of code.
    yaml: String,
    item: ImportItem,
}

/// Reads the notes among `files`, each at its `path`. `folder`: the only place to read from,
/// without symbolic links. None: files somebody picked one by one.
fn read_notes(
    files: &Files,
    path: impl Fn(usize) -> PathBuf,
    folder: Option<&Path>,
    limits: &Limits,
    issues: &mut Vec<ImportIssue>,
) -> Result<Vec<Note>> {
    let mut notes = vec![];
    let mut left = limits.text;
    for (file, rel) in files.paths.iter().enumerate() {
        if folder.is_some() && !is_note(rel) {
            continue;
        }
        let (path, name) = (path(file), split(rel).1);
        // A file of the folder, or a folder in it, may have become a link since it was listed.
        let info = match folder {
            None => fs::metadata(&path),
            Some(folder) => path
                .canonicalize()
                .and_then(|real| match real.starts_with(folder) {
                    true => fs::symlink_metadata(&path),
                    false => Err(io::Error::other("it is outside the folder")),
                }),
        };
        let read = info.map_err(|e| format!("File not read: {e}"));
        let (text, info) = match read.and_then(|info| Ok((read_text(&path, &info)?, info))) {
            Ok(read) => read,
            Err(message) => {
                issues.push(issue(name, message));
                continue;
            }
        };
        let all = left.checked_sub(text.len() as u64);
        left = all.ok_or_else(|| too_large("1 GB of text"))?;
        // U+FFFC is what marks attachments from here on.
        let text = text
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\u{FFFC}', "");
        let (mut title, mut tags, mut yaml, mut body) = (String::new(), vec![], vec![], &text[..]);
        if let Some((lines, after)) = front_matter(&text) {
            (title, tags, yaml) = read_front_matter(&lines);
            body = after.trim_start_matches('\n');
        }
        if title.is_empty() {
            let heading = heading(body).filter(|_| folder.is_none());
            title = heading.unwrap_or(stem(name)).into();
        }
        let mut yaml = yaml.join("\n");
        if !yaml.trim().is_empty() {
            let ticks = yaml.split(|c| c != '`').map(str::len).max();
            let fence = "`".repeat(3.max(ticks.unwrap_or(0) + 1));
            yaml = format!("{fence}yaml\n{yaml}\n{fence}\n\n");
        }
        let updated_at = ms(info.modified());
        notes.push(Note {
            file,
            yaml,
            item: ImportItem {
                title,
                body: body.into(),
                tags,
                // The older one: a copied file is made later than it was last edited.
                created_at: ms(info.created()).into_iter().chain(updated_at).min(),
                updated_at,
                ..Default::default()
            },
        });
    }
    Ok(notes)
}

/// Resolves the links of the notes, now that every title is known. `find` gives the file that a
/// target in a note names, or all that it may be. Also returns the files that are linked to.
fn follow_links(
    notes: Vec<Note>,
    files: &Files,
    find: &mut dyn FnMut(usize, &str) -> Vec<PathBuf>,
    issues: &mut Vec<ImportIssue>,
) -> (Vec<ImportItem>, HashSet<PathBuf>) {
    let titles: HashMap<usize, String> = (notes.iter())
        .map(|n| (n.file, n.item.title.trim().to_string()))
        .collect();
    let mut called: HashMap<String, usize> = HashMap::new();
    for title in titles.values() {
        *called.entry(key(title)).or_default() += 1;
    }
    // Titles that several notes have, and files that are linked to by `[[name]]`, with their note.
    let (mut shared, mut named) = (BTreeMap::new(), BTreeMap::new());
    let (mut items, mut linked, mut tied) = (vec![], HashSet::new(), HashSet::new());
    for Note {
        file,
        yaml,
        mut item,
    } in notes
    {
        let note_dir = split(&files.paths[file]).0;
        let mut find = |target: &str| {
            let found = find(file, target);
            if found.len() > 1 {
                tied.extend(found.iter().cloned());
            }
            found
        };
        let note = |target: &str| {
            let n = files.note(note_dir, target)?;
            let title = titles.get(&n)?.as_str();
            links::holds(title).then_some((files.paths[n].as_str(), title))
        };
        let (body, attachments) = rewrite(&item.body, Some(&mut item.tags), &mut |r| {
            resolve(&r, &mut find, &note, &mut item.issues)
        });
        linked.extend(attachments.iter().filter_map(|a| a.path.clone()));
        item.attachments = attachments;
        item.body = yaml;
        let code = code_ranges(&body);
        let mut at = 0;
        for link in links::wiki_links(&body) {
            // The editors don't see every block of code as one. An embed was asked about already.
            let before = &body[..link.start];
            let embed = before.ends_with('!') && !before.ends_with("\\!");
            if embed || code_at(&code, link.start).is_some() {
                continue;
            }
            let target = &body[link.start + 2..link.end - 2];
            let mut name = target.trim();
            if let Some((_, title)) = note(name) {
                if key(title) != key(name) {
                    item.body += &body[at..link.start];
                    item.body += &format!("[[{title}]]");
                    at = link.end;
                    name = title;
                }
            } else {
                let path = target.split(['|', '#']).next().unwrap_or(target);
                let path = path.trim_end_matches('\\');
                let mut found = match extension(path).is_empty() {
                    true => vec![],
                    false => find(path),
                };
                if let Some(kind) = found.first().and_then(|f| kind_of(path, Some(f))) {
                    let name = split(path).1;
                    if found.len() > 1 {
                        item.issues.push(several(name));
                    } else if let Some(found) = found.pop() {
                        let message = format!("{} not imported: {name}", what(&kind));
                        named.entry((items.len(), found)).or_insert(message);
                    }
                }
            }
            let key = key(name);
            if called.get(&key).is_some_and(|&n| n > 1) {
                shared.entry(key).or_insert_with(|| name.to_string());
            }
        }
        item.body += &body[at..];
        items.push(item);
    }
    for (key, title) in shared {
        let n = called[&key];
        let message = format!("{n} notes are called “{title}”: links to it open one of them");
        issues.push(issue(&title, message));
    }
    linked.extend(tied);
    // Such a link stays as it is, so its file comes only with another link to it.
    named.retain(|(_, path), _| !linked.contains(path));
    for ((item, path), message) in named {
        items[item].issues.push(message);
        linked.insert(path);
    }
    (items, linked)
}

fn what(kind: &AttachmentKind) -> &str {
    match kind {
        AttachmentKind::Image => "Image",
        AttachmentKind::Audio => "Recording",
        AttachmentKind::Unsupported(what) => what,
        _ => "File",
    }
}

/// Reads every note under `dir`; what can't be read is returned as issues. The source ids are
/// `folder:<folder name>/<relative path>`, or `obsidian:…` for an Obsidian vault.
pub fn read_markdown_folder(dir: &Path) -> Result<Found> {
    read_folder(dir, &LIMITS)
}

fn read_folder(dir: &Path, limits: &Limits) -> Result<Found> {
    let folder_name = dir.file_name().unwrap_or_default().to_string_lossy();
    let (kind, commit_message) = match dir.join(".obsidian").is_dir() {
        true => ("obsidian", "import:obsidian"),
        false => ("folder", "import:folder"),
    };
    let mut walk = Walk {
        dir,
        left: limits.files,
        files: vec![],
        issues: vec![],
    };
    walk.folder("", 0)?;
    let (mut paths, mut issues) = (walk.files, walk.issues);
    paths.sort();
    issues.sort_by(|a, b| a.note_title.cmp(&b.note_title));
    let files = Files {
        vault: kind == "obsidian",
        ..Files::new(&folder_name, paths)
    };
    let path = |file: usize| dir.join(&files.paths[file]);
    let folder = dir.canonicalize()?;
    let mut notes = read_notes(&files, path, Some(&folder), limits, &mut issues)?;
    let mut ids = HashSet::new();
    for n in &mut notes {
        let rel = &files.paths[n.file];
        n.item.source = source_id(&mut ids, format!("{kind}:{folder_name}/{rel}"));
        let folders = split(rel).0.split('/').filter(|p| !p.is_empty());
        n.item.folder_path = folders.map(String::from).collect();
    }
    let mut find = |note: usize, target: &str| {
        let note_dir = split(&files.paths[note]).0;
        let found = files.find(note_dir, target);
        found.into_iter().map(path).collect()
    };
    let (items, linked) = follow_links(notes, &files, &mut find, &mut issues);
    let shown = match &*folder_name {
        "" => "Markdown files", // `/`, `C:\`
        name => name,
    };
    let unlinked = (files.paths.iter())
        .filter(|p| !is_note(p) && !linked.contains(&dir.join(p)))
        .count();
    if unlinked > 0 {
        let s = if unlinked == 1 { "" } else { "s" };
        let message = format!("Not imported: {unlinked} file{s} that no note links to");
        issues.push(issue(shown, message));
    }
    Ok(Found {
        items,
        issues,
        root_name: format!("From {shown}"),
        commit_message,
        ..Default::default()
    })
}

/// `id`, but for the second of two files whose names differ in nothing but their Unicode form, as
/// Linux and Windows allow: those are two notes, while one name in both forms is one source.
fn source_id(ids: &mut HashSet<String>, mut id: String) -> String {
    while !ids.insert(nfc(&id)) {
        id.push(' ');
    }
    id
}

/// Reads files somebody picked, whatever their extension. They have no source id, so they can
/// come again. Their pictures are looked for in the folder each file is in, and only there.
pub fn read_markdown_files(paths: &[PathBuf]) -> Result<Found> {
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into();
    let files = Files::new("", paths.iter().map(name).collect());
    let mut issues = vec![];
    let path = |file: usize| paths[file].clone();
    let notes = read_notes(&files, path, None, &LIMITS, &mut issues)?;
    // Listed at the first link that may need it: the system may ask the person about a folder.
    let mut beside: HashMap<&Path, Files> = HashMap::new();
    let mut find = |note: usize, target: &str| {
        let Some(dir) = paths[note].parent() else {
            return vec![];
        };
        let files = beside.entry(dir).or_insert_with(|| plain_files(dir));
        let found = files.find("", target);
        found.iter().map(|&i| dir.join(&files.paths[i])).collect()
    };
    let (items, _) = follow_links(notes, &files, &mut find, &mut issues);
    Ok(Found {
        items,
        issues,
        root_name: "From Markdown files".into(),
        commit_message: "import:folder",
        ..Default::default()
    })
}

/// The files right in `dir`; none if it can't be read.
fn plain_files(dir: &Path) -> Files {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<String> = all
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .take(LIMITS.files)
        .collect();
    names.sort();
    Files::new("", names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_differ_in_form_only_are_two_notes() {
        let ids = || {
            let mut seen = HashSet::new();
            ["e\u{301}.md", "e.md", "é.md"].map(|id| source_id(&mut seen, id.into()))
        };
        let marked = ids().map(|id| nfc(&id));
        assert_eq!(HashSet::from(marked.clone()).len(), 3, "{marked:?}");
        assert_eq!(marked[0], "é.md");
        assert_eq!(ids().map(|id| nfc(&id)), marked, "another run");
    }

    fn files(paths: &[&str]) -> Files {
        Files::new("Notes", paths.iter().map(|p| p.to_string()).collect())
    }

    /// Not on a real disk: the Mac's can't hold both.
    #[test]
    fn names_that_differ_only_in_case() {
        let f = files(&["Plan.png", "plan.png", "x/Map.png", "y/map.png"]);
        let find = |target: &str| -> Vec<&str> {
            (f.find("", target).into_iter())
                .map(|i| f.paths[i].as_str())
                .collect()
        };
        assert_eq!(find("Plan.png"), ["Plan.png"]);
        assert_eq!(find("plan.png"), ["plan.png"]);
        assert_eq!(find("PLAN.PNG"), ["Plan.png"]);
        assert_eq!(find("map.png"), ["y/map.png"]);
        assert_eq!(find("MAP.PNG"), ["x/Map.png", "y/map.png"]);
        // However many there are, the one in the note's folder.
        let many: Vec<_> = (0..3000).map(|n| format!("{n}/img/a.png")).collect();
        let f = files(&many.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(f.find("2999", "a.png"), [2999]);
        // A note is the one that is meant only if there is no other.
        let f = files(&["Plan.md", "plan.md", "x/E\u{301}te\u{301}.md"]);
        assert_eq!(f.note("", "plan"), None);
        assert_eq!(f.note("", "\u{e9}t\u{e9}"), Some(2));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_for_a_link_isnt_read() {
        let top = tempfile::tempdir().unwrap();
        let (dir, out) = (top.path().join("Notes"), top.path().join("out"));
        for (at, text) in [(&dir, "mine"), (&out, "private")] {
            fs::create_dir(at).unwrap();
            fs::write(at.join("a.md"), text).unwrap();
        }
        // Since the files were listed.
        std::os::unix::fs::symlink(&out, dir.join("sub")).unwrap();
        let f = files(&["a.md", "sub/a.md"]);
        let folder = dir.canonicalize().unwrap();
        let path = |file: usize| dir.join(&f.paths[file]);
        let mut issues = vec![];
        let notes = read_notes(&f, path, Some(&folder), &LIMITS, &mut issues).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].item.body, "mine");
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].message, "File not read: it is outside the folder");
    }

    #[test]
    fn limits_stop_the_read() {
        let d = tempfile::tempdir().unwrap();
        let limits = Limits {
            files: 3,
            text: 100,
        };
        let read = || match read_folder(d.path(), &limits) {
            Ok(found) => Ok(found.items.len()),
            Err(Error::Invalid(message)) => Err(message),
            Err(e) => panic!("{e}"),
        };
        fs::create_dir(d.path().join("sub")).unwrap();
        fs::write(d.path().join("a.md"), "a".repeat(60)).unwrap();
        fs::write(d.path().join("sub/b.md"), "b".repeat(40)).unwrap();
        fs::write(d.path().join("sub/c.pdf"), "c".repeat(1000)).unwrap();
        assert_eq!(read(), Ok(2));
        fs::write(d.path().join("sub/d.pdf"), "").unwrap();
        let more = |what| {
            Err(format!(
                "This folder is too large to import: more than {what}"
            ))
        };
        assert_eq!(read(), more("200,000 files"));
        fs::remove_file(d.path().join("sub/d.pdf")).unwrap();
        fs::write(d.path().join("a.md"), "a".repeat(61)).unwrap();
        assert_eq!(read(), more("1 GB of text"));
    }
}
