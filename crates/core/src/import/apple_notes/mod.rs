//! Apple Notes on this Mac: a copy of `NoteStore.sqlite` read as `ImportItem`s.
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::{ImportIssue, ImportItem};
use crate::{Error, Result};

mod body;
mod db;
pub mod proto;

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
    for suffix in ["", "-wal", "-shm"] {
        let name = format!("{STORE}{suffix}");
        match fs::copy(container.join(&name), tmp.join(&name)) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound && !suffix.is_empty() => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Err(Error::NotFound(container.join(&name).display().to_string()));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(tmp.join(STORE))
}

fn to_ms(core_data_secs: f64) -> i64 {
    ((core_data_secs + CORE_DATA_EPOCH) * 1000.0).round() as i64
}

/// Reads the copy made by `copy_store`. `container` is where attachment files live.
pub fn scan(db_copy: &Path, _container: &Path, opts: &ScanOptions) -> Result<AppleNotesScan> {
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
    let titles: HashMap<String, String> = store
        .notes
        .iter()
        .filter_map(|n| Some((n.identifier.clone(), n.title.clone()?)))
        .collect();
    let (mut attempted, mut failed) = (0usize, 0usize);

    for note in store.notes.iter().filter(|n| !n.deleted) {
        let folder = note.folder.and_then(|f| store.folders.get(&f));
        let trashed = folder.is_some_and(|f| f.kind == FOLDER_TRASH);
        let fallback_title = note.title.clone().unwrap_or_else(|| "Untitled".into());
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
        let decoded = note
            .data
            .as_deref()
            .ok_or_else(|| Error::Invalid("no body".into()))
            .and_then(|gz| body::to_markdown(gz, &titles));
        let Ok((title, body, tags, attachments)) = decoded else {
            failed += 1;
            scan.issues.push(ImportIssue {
                note_title: fallback_title,
                message: "This note couldn't be read".into(),
                note_id: None,
            });
            continue;
        };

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
            title: if title.is_empty() {
                fallback_title
            } else {
                title
            },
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
