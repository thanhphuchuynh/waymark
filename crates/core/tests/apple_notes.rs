mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use support::notestore::{Builder, Note};
use waymark_core::Error;
use waymark_core::import::apple_notes::*;

fn scan_of(container: &Path, include_trashed: bool) -> AppleNotesScan {
    let tmp = tempfile::tempdir().unwrap();
    let copy = copy_store(container, tmp.path()).unwrap();
    scan(copy.as_path(), container, &ScanOptions { include_trashed }).unwrap()
}

#[test]
fn scan_reads_accounts_folders_notes() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let icloud = b.account("iCloud", 1);
    let mac = b.account("On My Mac", 3);
    let work = b.folder(icloud, None, "Work", 0);
    let q3 = b.folder(icloud, Some(work), "Q3", 0);
    let smart = b.folder(icloud, None, "Smart", 3);
    let trash = b.folder(icloud, None, "Recently Deleted", 1);
    let local = b.folder(mac, None, "Notes", 0);
    let mut plan = Note::new("N-PLAN", "Plan", "ship it");
    plan.pinned = true;
    plan.modified = 60.0;
    b.note(q3, plan);
    b.note(local, Note::new("N-LOCAL", "Local", "here"));
    b.note(smart, Note::new("N-SMART", "Odd", "smart folder note"));
    b.note(trash, Note::new("N-GONE", "Gone", "deleted"));
    let mut secret = Note::new("N-SECRET", "Secret", "");
    secret.locked = true;
    secret.data = b"encrypted".to_vec();
    b.note(work, secret);

    let s = scan_of(dir.path(), false);
    assert_eq!(
        s.accounts
            .iter()
            .map(|a| (a.name.as_str(), a.note_count))
            .collect::<Vec<_>>(),
        [("iCloud", 2), ("On My Mac", 1)]
    );
    assert_eq!(s.locked, ["Secret"]);
    assert_eq!(s.trashed, 1);
    assert!(s.issues.is_empty() && !s.unsupported_version);
    let got: Vec<_> = s
        .items
        .iter()
        .map(|i| {
            (
                i.source.as_str(),
                i.title.as_str(),
                i.body.as_str(),
                i.folder_path.join(" › "),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "applenotes:N-PLAN",
                "Plan",
                "ship it",
                "iCloud › Work › Q3".to_string()
            ),
            (
                "applenotes:N-LOCAL",
                "Local",
                "here",
                "On My Mac › Notes".to_string()
            ),
            (
                "applenotes:N-SMART",
                "Odd",
                "smart folder note",
                "iCloud".to_string()
            ),
        ]
    );
    let plan = &s.items[0];
    assert!(plan.pinned && !plan.trashed);
    assert_eq!(plan.created_at, Some(978_307_200_000));
    assert_eq!(plan.updated_at, Some(978_307_260_000));
    assert!(!s.items[1].pinned);

    let s = scan_of(dir.path(), true);
    let gone = s.items.iter().find(|i| i.title == "Gone").unwrap();
    assert!(gone.trashed);
    assert_eq!(gone.folder_path, ["iCloud"]);
    assert_eq!(s.trashed, 1);
    assert_eq!(s.accounts[0].note_count, 2);
}

#[test]
fn one_account_has_no_account_folder() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    b.note(notes, Note::new("N-1", "One", ""));
    assert_eq!(scan_of(dir.path(), false).items[0].folder_path, ["Notes"]);
}

fn snapshot(dir: &Path) -> Vec<(Vec<u8>, std::time::SystemTime)> {
    ["", "-wal", "-shm"]
        .iter()
        .map(|s| {
            let p = dir.join(format!("NoteStore.sqlite{s}"));
            (
                fs::read(&p).unwrap(),
                fs::metadata(&p).unwrap().modified().unwrap(),
            )
        })
        .collect()
}

#[test]
fn copy_reads_uncheckpointed_wal_and_leaves_original_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    b.note(notes, Note::new("N-OLD", "Old", ""));
    b.checkpoint();
    b.note(notes, Note::new("N-NEW", "Only in WAL", ""));
    let before = snapshot(dir.path());
    assert!(before[1].0.len() > 32, "the WAL holds the new note");

    let titles: Vec<_> = scan_of(dir.path(), false)
        .items
        .into_iter()
        .map(|i| i.title)
        .collect();
    assert_eq!(titles, ["Old", "Only in WAL"]);
    assert!(snapshot(dir.path()) == before, "original files changed");

    // Notes has quit: the WAL is left on disk with no one holding it.
    drop(b);
    let titles: Vec<_> = scan_of(dir.path(), false)
        .items
        .into_iter()
        .map(|i| i.title)
        .collect();
    assert_eq!(titles, ["Old", "Only in WAL"]);

    // Checkpointed and closed cleanly: no `-wal`/`-shm` to copy.
    let b = Builder::new(&dir.path().join("closed"));
    b.account("iCloud", 1);
    b.checkpoint();
    drop(b);
    for s in ["-wal", "-shm"] {
        fs::remove_file(dir.path().join(format!("closed/NoteStore.sqlite{s}"))).unwrap();
    }
    assert_eq!(scan_of(&dir.path().join("closed"), false).accounts.len(), 1);
}

#[test]
fn missing_container_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let err = copy_store(&dir.path().join("group.com.apple.notes"), tmp.path()).unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");
}

#[test]
fn unreadable_container_is_permission_denied() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    b.account("iCloud", 1);
    drop(b);
    let tmp = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o000)).unwrap();
    let err = copy_store(dir.path(), tmp.path()).unwrap_err();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(&err, Error::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied),
        "{err:?}"
    );
}

#[test]
fn undecodable_bodies_mark_unsupported_version() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    b.note(notes, Note::new("N-OK", "Fine", ""));
    for (i, garbage) in [b"not gzip".to_vec(), vec![0x1f, 0x8b, 0, 1], Vec::new()]
        .into_iter()
        .enumerate()
    {
        let mut n = Note::new(&format!("N-BAD{i}"), &format!("Bad {i}"), "");
        n.data = garbage;
        b.note(notes, n);
    }
    let s = scan_of(dir.path(), false);
    assert!(s.unsupported_version);
    assert_eq!(s.items.len(), 1);
    assert_eq!(
        s.issues
            .iter()
            .map(|i| i.note_title.as_str())
            .collect::<Vec<_>>(),
        ["Bad 0", "Bad 1", "Bad 2"]
    );

    // One bad note in four is an issue, not an unsupported version.
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    for i in 0..3 {
        b.note(notes, Note::new(&format!("N-{i}"), "Fine", ""));
    }
    let mut n = Note::new("N-BAD", "Bad", "");
    n.data = b"junk".to_vec();
    b.note(notes, n);
    let s = scan_of(dir.path(), false);
    assert!(!s.unsupported_version);
    assert_eq!(s.issues.len(), 1);
}
