//! One-way Markdown export: every live note outside Personal as `<notebook path>/<title>.md` with YAML frontmatter.
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::{NoteFilter, Notebook, Repeat, Result, Vault};

const MANIFEST: &str = ".waymark-export.json";

#[derive(Debug, Default, Serialize)]
pub struct ExportReport {
    pub written: usize,
    /// Files from an earlier export whose note is gone or renamed.
    pub removed: usize,
}

/// A safe single path component: no separators, no `..`, no Windows-reserved names.
fn safe_name(s: &str) -> String {
    let mut n: String = s
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    while n.contains("..") {
        n = n.replace("..", ".");
    }
    let n0 = n.trim_matches(|c: char| c == '.' || c.is_whitespace());
    // File names are limited in bytes (255 on most systems), not characters.
    let mut n = String::new();
    for c in n0.chars() {
        if n.len() + c.len_utf8() > 200 {
            break;
        }
        n.push(c);
    }
    let mut n = n.trim_end().to_string();
    if n.is_empty() {
        n = "Untitled".into();
    }
    let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        n.push('_');
    }
    n
}

/// `2026-12-18T09:30:00Z` from Unix ms (proleptic Gregorian, UTC).
fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, sod) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        sod / 3600,
        sod % 3600 / 60,
        sod % 60
    )
}

fn folders(books: &[Notebook], prefix: &str, out: &mut Vec<(String, String, String)>) {
    for b in books {
        let dir = if prefix.is_empty() {
            // `_images` at the top holds exported images: a notebook may not take that name.
            match safe_name(&b.name) {
                n if n.eq_ignore_ascii_case("_images") => format!("{n}_"),
                n => n,
            }
        } else {
            format!("{prefix}/{}", safe_name(&b.name))
        };
        let label = out
            .iter()
            .find(|(_, d, _)| *d == prefix)
            .map(|(_, _, l)| format!("{l}/{}", b.name))
            .unwrap_or_else(|| b.name.clone());
        out.push((b.id.clone(), dir.clone(), label));
        folders(&b.children, &dir, out);
    }
}

/// A manifest entry Waymark could have written: a relative `.md`, `_images/` or `_audio/` path made only of
/// plain components, not passing through a symlink.
fn ours(dest: &Path, rel: &str) -> bool {
    use std::path::Component;
    let p = Path::new(rel);
    if !p.components().all(|c| matches!(c, Component::Normal(_)))
        || !(rel.ends_with(".md") || rel.starts_with("_images/") || rel.starts_with("_audio/"))
    {
        return false;
    }
    let mut at = dest.to_path_buf();
    for c in p.components() {
        at.push(c);
        if at
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return false;
        }
    }
    true
}

impl Vault {
    /// Writes every live note outside Personal under `dest`, but no templates. Edits made to the files are not read back (one-way).
    pub fn export_markdown(&mut self, dest: &Path) -> Result<ExportReport> {
        let mut dirs = vec![];
        folders(&self.notebooks(), "", &mut dirs);
        // What an earlier export wrote: only these may be replaced or removed. Anything else in
        // the folder is the user's. Entries that could point outside `dest` are ignored.
        let before: BTreeSet<String> = fs::read(dest.join(MANIFEST))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|p| ours(dest, p))
            .collect();
        let mut used: HashSet<String> = HashSet::new();
        let mut written: BTreeSet<String> = BTreeSet::new();
        let mut notes = self.list_notes(&NoteFilter::default())?;
        // Oldest first, so of two same-titled notes the older keeps the plain name on every run.
        notes.sort_by(|a, b| (a.meta.created_at, &a.meta.id).cmp(&(b.meta.created_at, &b.meta.id)));
        let res: Result<()> = (|| {
            // A damaged note keeps the file an earlier export wrote of it, and so the name.
            for s in notes.iter().filter(|s| !s.meta.locked) {
                self.unread(&s.meta.id);
            }
            for id in &self.unreadable {
                let meta = self.index.note(id)?.map(|(meta, _)| meta);
                if meta.is_some_and(|m| m.locked || m.trashed || m.template || self.is_private(&m))
                {
                    continue;
                }
                let start = format!("---\nid: {id}\n");
                let found = before.iter().filter(|p| p.ends_with(".md")).find_map(|p| {
                    let text = fs::read_to_string(dest.join(p)).ok()?;
                    text.starts_with(&start).then_some((p, text))
                });
                if let Some((rel, text)) = found {
                    used.insert(rel.to_lowercase());
                    let media = |p: &&String| !p.ends_with(".md") && text.contains(p.as_str());
                    written.extend(before.iter().filter(media).chain([rel]).cloned());
                }
            }
            notes.retain(|s| !self.unreadable.contains(&s.meta.id));
            for s in notes {
                if s.meta.locked || s.meta.template {
                    continue;
                }
                let (meta, body) = self.note(&s.meta.id)?;
                // Personal never leaves the app, whatever the agents setting says.
                if self.is_private(&meta) {
                    continue;
                }
                let (dir, label) = dirs
                    .iter()
                    .find(|(id, _, _)| Some(id) == meta.notebook_id.as_ref())
                    .map(|(_, d, l)| (d.clone(), Some(l.clone())))
                    .unwrap_or_default();
                let base = safe_name(&meta.title);
                let mut rel = String::new();
                for n in 1.. {
                    let name = if n == 1 {
                        format!("{base}.md")
                    } else {
                        format!("{base} ({n}).md")
                    };
                    rel = if dir.is_empty() {
                        name
                    } else {
                        format!("{dir}/{name}")
                    };
                    let users_file =
                        !before.contains(&rel) && dest.join(&rel).symlink_metadata().is_ok();
                    if !users_file && used.insert(rel.to_lowercase()) {
                        break;
                    }
                }
                // Images and recordings: copy next to the export and point the link at the copy.
                let up = "../".repeat(rel.matches('/').count());
                let mut text = body.clone();
                for hash in crate::images::references(&body)
                    .map(String::from)
                    .collect::<BTreeSet<_>>()
                {
                    if let Ok((bytes, mime)) = self.media(&hash) {
                        let (dir, scheme) = if mime.starts_with("audio/") {
                            ("_audio", "wm-audio")
                        } else {
                            ("_images", "wm-img")
                        };
                        let file = format!("{dir}/{hash}.{}", crate::images::extension(mime));
                        fs::create_dir_all(dest.join(dir))?;
                        if !dest.join(&file).exists() {
                            fs::write(dest.join(&file), bytes)?; // content-addressed: an existing copy is identical
                        }
                        written.insert(file.clone());
                        text = text.replace(&format!("{scheme}://{hash}"), &format!("{up}{file}"));
                    }
                }
                let q = |s: &str| serde_json::to_string(s).expect("json");
                let mut fm = format!("---\nid: {}\ntitle: {}\n", meta.id, q(&meta.title));
                if let Some(l) = label {
                    fm += &format!("notebook: {}\n", q(&l));
                }
                fm += &format!(
                    "tags: [{}]\n",
                    meta.tags
                        .iter()
                        .map(|t| q(t))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                if let Some(st) = meta.status {
                    fm += &format!("status: {}\n", st.as_str());
                }
                if let Some(due) = &meta.due {
                    fm += &format!("due: {due}\n");
                }
                if let Some(r) = &meta.reminder {
                    fm += &format!("remind: {} {}\n", r.at, r.zone);
                    if r.repeat != Repeat::None {
                        fm += &format!("repeat: {}\n", r.repeat.as_str());
                    }
                }
                fm += &format!(
                    "pinned: {}\ncreated: {}\nupdated: {}\n---\n\n",
                    meta.pinned,
                    iso(meta.created_at),
                    iso(meta.updated_at)
                );
                let nl = if text.is_empty() || text.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                let path = dest.join(&rel);
                fs::create_dir_all(path.parent().expect("inside dest"))?;
                let content = format!("{fm}{text}{nl}");
                if fs::read(&path).ok().as_deref() != Some(content.as_bytes()) {
                    fs::write(&path, content)?;
                }
                written.insert(rel);
            }
            Ok(())
        })();
        if let Err(e) = res {
            // Keep track of every file written so far (and earlier), so a later run can still clean up.
            let all: BTreeSet<&String> = written.iter().chain(before.iter()).collect();
            let _ = fs::write(
                dest.join(MANIFEST),
                serde_json::to_vec_pretty(&all).expect("json"),
            );
            return Err(e);
        }
        // Remove what an earlier export wrote and this one didn't; never touch other files.
        let mut removed = 0;
        for old in before.iter().filter(|p| !written.contains(*p)) {
            if fs::remove_file(dest.join(old)).is_ok() {
                removed += 1;
            }
        }
        fs::write(
            dest.join(MANIFEST),
            serde_json::to_vec_pretty(&written).expect("json"),
        )?;
        let md = written.iter().filter(|p| p.ends_with(".md")).count();
        Ok(ExportReport {
            written: md,
            removed,
        })
    }
}
