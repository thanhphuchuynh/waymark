//! Apple Notes on this Mac: a copy of `NoteStore.sqlite` read as `ImportItem`s.
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use super::{ImportIssue, ImportItem};
use crate::{Error, Result};

mod attachments;
mod body;
mod db;
pub mod proto;
mod table;

use attachments::Resolved;

const STORE: &str = "NoteStore.sqlite";
/// 2001-01-01 (Core Data's epoch) in Unix seconds.
const CORE_DATA_EPOCH: f64 = 978_307_200.0;
const FOLDER_TRASH: i64 = 1;
const FOLDER_SMART: i64 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
    /// Notes that will be imported from it (Recently Deleted and locked ones not counted).
    pub note_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct AppleNotesScan {
    pub accounts: Vec<Account>,
    pub items: Vec<ImportItem>,
    /// Titles of password-protected notes, which are skipped.
    pub locked: Vec<String>,
    /// Notes in Recently Deleted; in `items` (as `trashed`) only with `include_trashed`.
    pub trashed: usize,
    pub issues: Vec<ImportIssue>,
    pub unsupported_version: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ScanOptions {
    pub include_trashed: bool,
}

/// Copies the store (and its `-wal`/`-shm` when there) into `tmp`; returns the copy's path.
/// Apple Notes' files are only read.
pub fn copy_store(container: &Path, tmp: &Path) -> Result<PathBuf> {
    copy_with(container, tmp, &mut || {})
}

const FILES: [&str; 3] = ["", "-wal", "-shm"];

/// Size and modified time of each file; None when it can't be read.
fn stamp(container: &Path) -> Vec<Option<(u64, SystemTime)>> {
    FILES
        .iter()
        .map(|s| {
            let m = fs::metadata(container.join(format!("{STORE}{s}"))).ok()?;
            Some((m.len(), m.modified().ok()?))
        })
        .collect()
}

/// Notes may checkpoint while we copy; a main file and WAL from different moments would
/// silently lose recent edits, so the copy is redone until nothing changed during it.
fn copy_with(container: &Path, tmp: &Path, between: &mut dyn FnMut()) -> Result<PathBuf> {
    for attempt in 0..5 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(100));
        }
        let before = stamp(container);
        copy_once(container, tmp, between)?;
        if stamp(container) == before {
            return Ok(tmp.join(STORE));
        }
    }
    Err(Error::Invalid(
        "Apple Notes kept changing while reading; try again".into(),
    ))
}

fn copy_once(container: &Path, tmp: &Path, between: &mut dyn FnMut()) -> Result<()> {
    for suffix in FILES {
        let name = format!("{STORE}{suffix}");
        match fs::copy(container.join(&name), tmp.join(&name)) {
            Ok(_) => {}
            // An earlier attempt's copy must not pair with this main file.
            Err(e) if e.kind() == ErrorKind::NotFound && !suffix.is_empty() => {
                let _ = fs::remove_file(tmp.join(&name));
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Err(Error::NotFound(container.join(&name).display().to_string()));
            }
            Err(e) => return Err(e.into()),
        }
        between();
    }
    Ok(())
}

fn to_ms(core_data_secs: f64) -> i64 {
    ((core_data_secs + CORE_DATA_EPOCH) * 1000.0).round() as i64
}

/// The body's first line, else `ZTITLE1`, else "Untitled".
fn title_or(first_line: String, note: &db::NoteRow) -> String {
    if !first_line.is_empty() {
        return first_line;
    }
    note.title.clone().unwrap_or_else(|| "Untitled".into())
}

/// Reads the copy made by `copy_store`. `container` is where attachment files live.
pub fn scan(db_copy: &Path, container: &Path, opts: &ScanOptions) -> Result<AppleNotesScan> {
    let conn = db::open(db_copy)?;
    let Some(store) = db::read(&conn)? else {
        return Ok(AppleNotesScan {
            unsupported_version: true,
            ..Default::default()
        });
    };
    let mut scan = AppleNotesScan {
        accounts: store
            .accounts
            .iter()
            .map(|a| Account {
                id: a.id.clone(),
                name: a.name.clone(),
                note_count: 0,
            })
            .collect(),
        ..Default::default()
    };
    let account_of: HashMap<i64, usize> = store
        .accounts
        .iter()
        .enumerate()
        .map(|(i, a)| (a.pk, i))
        .collect();
    let multi_account = store.accounts.len() > 1;
    let in_trash = |n: &db::NoteRow| {
        n.folder
            .and_then(|f| store.folders.get(&f))
            .is_some_and(|f| f.kind == FOLDER_TRASH)
    };
    // Titles of the notes that will be imported, for note links.
    let titles: HashMap<String, String> = store
        .notes
        .iter()
        .filter(|n| !n.deleted && !n.locked && (opts.include_trashed || !in_trash(n)))
        .filter_map(|n| {
            let mut inline = |id: &str, uti: &str| attachments::resolve(&conn, container, id, uti);
            let first = body::title(n.data.as_deref()?, &mut inline).ok()?;
            Some((n.identifier.clone(), title_or(first, n)))
        })
        .collect();
    let (mut attempted, mut failed) = (0usize, 0usize);

    for note in store.notes.iter().filter(|n| !n.deleted) {
        let folder = note.folder.and_then(|f| store.folders.get(&f));
        let trashed = in_trash(note);
        let fallback_title = title_or(String::new(), note);
        if trashed {
            scan.trashed += 1;
            if !opts.include_trashed {
                continue;
            }
        }
        if note.locked {
            scan.locked.push(fallback_title);
            continue;
        }
        attempted += 1;
        let mut problems = Vec::new();
        let mut resolve = |id: &str, uti: &str| {
            let r = attachments::resolve(&conn, container, id, uti);
            if let Resolved::Block { issues, .. } = &r {
                problems.extend(issues.iter().cloned());
            }
            r
        };
        let decoded = note
            .data
            .as_deref()
            .ok_or_else(|| Error::Invalid("no body".into()))
            .and_then(|gz| body::to_markdown(gz, &titles, &mut resolve));
        let Ok((title, body, tags, attachments)) = decoded else {
            failed += 1;
            scan.issues.push(ImportIssue {
                note_title: fallback_title,
                message: "This note couldn't be read".into(),
                note_id: None,
            });
            continue;
        };

        let title = title_or(title, note);
        scan.issues
            .extend(problems.into_iter().map(|message| ImportIssue {
                note_title: title.clone(),
                message,
                note_id: None,
            }));
        let account = folder
            .and_then(|f| f.owner)
            .and_then(|o| account_of.get(&o).copied());
        let mut folder_path = Vec::new();
        if !trashed {
            // Walk up to the top folder; the bound stops a cycle.
            let mut at = folder;
            for _ in 0..=store.folders.len() {
                let Some(f) = at else { break };
                if f.kind != FOLDER_SMART {
                    folder_path.push(f.title.clone());
                }
                at = f.parent.and_then(|p| store.folders.get(&p));
            }
            folder_path.reverse();
            if let Some(i) = account {
                scan.accounts[i].note_count += 1;
            }
        }
        if let Some(i) = account.filter(|_| multi_account) {
            folder_path.insert(0, scan.accounts[i].name.clone());
        }
        scan.items.push(ImportItem {
            source: format!("applenotes:{}", note.identifier),
            title,
            body,
            folder_path,
            tags,
            pinned: note.pinned,
            trashed,
            created_at: note.created.map(to_ms),
            updated_at: note.modified.map(to_ms),
            attachments,
        });
    }
    scan.unsupported_version = failed * 2 > attempted;
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(STORE), b"main").unwrap();
        fs::write(dir.path().join(format!("{STORE}-wal")), b"wal").unwrap();
        dir
    }

    #[test]
    fn copy_retries_when_the_store_changes_midway() {
        let (src, tmp) = (container(), tempfile::tempdir().unwrap());
        let wal = src.path().join(format!("{STORE}-wal"));
        let mut calls = 0;
        // Notes checkpoints after the main file was copied, once.
        copy_with(src.path(), tmp.path(), &mut || {
            calls += 1;
            if calls == 1 {
                fs::write(src.path().join(STORE), b"main, checkpointed").unwrap();
                fs::remove_file(&wal).unwrap();
            }
        })
        .unwrap();
        assert_eq!(
            fs::read(tmp.path().join(STORE)).unwrap(),
            b"main, checkpointed"
        );
        assert!(
            !tmp.path().join(format!("{STORE}-wal")).exists(),
            "stale WAL left in the copy"
        );
    }

    #[test]
    fn copy_gives_up_when_the_store_keeps_changing() {
        let (src, tmp) = (container(), tempfile::tempdir().unwrap());
        let mut n = 0u32;
        let err = copy_with(src.path(), tmp.path(), &mut || {
            n += 1;
            fs::write(src.path().join(STORE), n.to_string().repeat(n as usize)).unwrap();
        })
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "invalid: Apple Notes kept changing while reading; try again"
        );
    }
}
