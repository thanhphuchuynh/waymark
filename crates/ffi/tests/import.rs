#[path = "../../core/tests/support/notestore.rs"]
#[allow(dead_code)]
mod notestore;

use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use notestore::{Builder, Note, rich};
use waymark_core::import::apple_notes::proto::{AttachmentInfo, AttributeRun};
use waymark_ffi::*;

/// Held while scanning, so one test doesn't see another's temp copy of the store.
static SCANNING: Mutex<()> = Mutex::new(());

struct Quiet;
impl SessionListener for Quiet {
    fn note_changed(&self, _: String, _: ChangeSource) {}
    fn notes_changed(&self) {}
    fn sync_status_changed(&self, _: SyncState) {}
}

/// One iCloud account: a note with a photo (no file), two plain ones, a locked one, one in
/// Recently Deleted and one marked deleted (the Swift test brings it back).
fn fill(b: &Builder) {
    let icloud = b.account("iCloud", 1);
    let work = b.folder(icloud, None, "Work", 0);
    let trash = b.folder(icloud, None, "Recently Deleted", 1);
    let photo = b.attachment("A-PHOTO", "public.heic");
    b.media(photo, "photo.heic", None);
    let mut n = Note::new("N-PHOTO", "Photo", "");
    let run = AttributeRun {
        attachment_info: Some(AttachmentInfo {
            attachment_identifier: Some("A-PHOTO".into()),
            type_uti: Some("public.heic".into()),
        }),
        ..Default::default()
    };
    n.data = rich(&[("Photo\n", AttributeRun::default()), ("\u{FFFC}", run)]);
    b.note(work, n);
    b.note(work, Note::new("N-TWO", "Two", "second"));
    b.note(work, Note::new("N-THREE", "Three", "third"));
    let mut locked = Note::new("N-LOCKED", "Secret", "");
    locked.locked = true;
    b.note(work, locked);
    b.note(trash, Note::new("N-GONE", "Gone", "deleted"));
    let later = b.note(work, Note::new("N-LATER", "Later", "new one"));
    b.set(later, "ZMARKEDFORDELETION", 1);
}

fn session(vault: &Path) -> Arc<Session> {
    let options = SessionOptions {
        agent_endpoint: false,
        auto_sync: false,
        device_name: None,
    };
    let dir = vault.to_string_lossy().into_owned();
    Session::open_with(dir, false, options, Arc::new(Quiet)).unwrap()
}

fn options() -> ImportOptionsRecord {
    ImportOptionsRecord {
        root_name: Some("From Apple Notes".into()),
        keep_dates: true,
        include_trashed: false,
        notebook_id: None,
    }
}

#[test]
fn scan_and_import_one_through_ffi() {
    let (container, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let b = Builder::new(container.path());
    fill(&b);
    let s = session(vault.path());

    let scanning = SCANNING.lock().unwrap_or_else(|p| p.into_inner());
    let found = s
        .scan_apple_notes(container.path().to_string_lossy().into_owned(), false)
        .unwrap();
    let id = found.scan.scan_id;
    assert_eq!((found.scan.count, found.accounts[0].note_count), (3, 3));
    assert_eq!(found.scan.trashed, 0, "left out, as asked");
    assert_eq!(found.scan.root_name, "From Apple Notes");
    let ours = format!("waymark-notes-{}-", std::process::id());
    let left = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten();
    let left = left.filter(|e| e.file_name().to_string_lossy().starts_with(&ours));
    assert_eq!(left.count(), 0, "the copy of the store was left behind");
    drop(scanning);
    assert_eq!(found.locked, ["Secret"]);
    assert!(!found.unsupported_version);
    let p = s.import_preview(id).unwrap();
    // The photo's file isn't in this container.
    assert_eq!(
        (p.notes, p.images, p.skipped_locked, p.trashed_available),
        (3, 0, 1, 1)
    );

    let attachments = s.scan_attachments(id, 0).unwrap();
    assert!(attachments[0].is_image);
    let path = attachments[0].path.clone();
    assert!(path.is_none_or(|p| !Path::new(&p).exists()));
    let opts = options();
    let png = b"\x89PNG\r\n\x1a\n rest".to_vec();
    let WriteOutcomeRecord::Created { note_id, issues } =
        s.import_one(id, 0, opts.clone(), vec![Some(png)]).unwrap()
    else {
        panic!("not created")
    };
    assert!(issues.is_empty(), "{issues:?}");
    let note = s.note(note_id).unwrap();
    assert!(note.body.contains("wm-img://"), "{}", note.body);
    assert_eq!(note.meta.source.as_deref(), Some("applenotes:N-PHOTO"));
    assert_eq!(
        s.import_one(id, 0, opts.clone(), vec![]).unwrap(),
        WriteOutcomeRecord::AlreadyImported
    );

    s.drop_scan(id);
    assert!(matches!(
        s.import_one(id, 1, opts, vec![]),
        Err(WaymarkError::NotFound { .. })
    ));
    s.shutdown();
}

#[test]
fn recently_deleted_is_walked_after_the_rest() {
    let (container, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fill(&Builder::new(container.path()));
    let s = session(vault.path());
    let scanning = SCANNING.lock().unwrap_or_else(|p| p.into_inner());
    let found = s.scan_apple_notes(container.path().to_string_lossy().into_owned(), true);
    let scan = found.unwrap().scan;
    drop(scanning);
    assert_eq!((scan.count, scan.trashed), (3, 1));
    let p = s.import_preview(scan.scan_id).unwrap();
    assert_eq!((p.notes, p.trashed_available), (3, 1));
    let opts = ImportOptionsRecord {
        include_trashed: true,
        ..options()
    };
    let made = s.import_one(scan.scan_id, 3, opts, vec![]).unwrap();
    let WriteOutcomeRecord::Created { note_id, .. } = made else {
        panic!("not created: {made:?}")
    };
    let note = s.note(note_id).unwrap().meta;
    assert!(note.trashed && note.title == "Gone", "{note:?}");
    s.shutdown();
}

#[test]
fn a_folder_goes_into_a_notebook_and_leaves_a_log() {
    let (folder, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(folder.path().join("Plan.md"), "![](gone.png)").unwrap();
    let s = session(vault.path());
    let work = s.create_notebook("Work".into(), None).unwrap();
    let found = s.scan_markdown_folder(folder.path().to_string_lossy().into_owned());
    let opts = ImportOptionsRecord {
        root_name: None,
        notebook_id: Some(work.clone()),
        ..options()
    };
    let made = s.import_one(found.unwrap().scan_id, 0, opts, vec![]);
    let made = made.unwrap();
    let WriteOutcomeRecord::Created { note_id, issues } = made else {
        panic!("not created: {made:?}")
    };
    assert_eq!(s.note(note_id).unwrap().meta.notebook_id, Some(work));
    let log = s.save_import_log(1, issues).unwrap();
    let log = s.note(log).unwrap();
    assert!(log.meta.title.starts_with("Import log "));
    assert!(log.body.contains("- Plan: Image not found: gone.png"));
    s.shutdown();
}

/// The app stops there: every other note would fail the same way. The next run makes this one.
#[test]
fn a_note_that_cant_be_saved_stops_the_import() {
    let (folder, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(folder.path().join("Plan.md"), "![](p.png)").unwrap();
    std::fs::write(folder.path().join("p.png"), b"\x89PNG\r\n\x1a\n rest").unwrap();
    // A file where the media folder goes: nothing can be stored.
    let media = vault.path().join("images");
    std::fs::write(&media, "").unwrap();
    let s = session(vault.path());
    let found = s.scan_markdown_folder(folder.path().to_string_lossy().into_owned());
    let id = found.unwrap().scan_id;
    let stopped = s.import_one(id, 0, options(), vec![]);
    assert!(
        matches!(stopped, Err(WaymarkError::Io { .. })),
        "{stopped:?}"
    );
    std::fs::remove_file(&media).unwrap();
    let made = s.import_one(id, 0, options(), vec![]).unwrap();
    assert!(
        matches!(made, WriteOutcomeRecord::Created { .. }),
        "{made:?}"
    );
    s.shutdown();
}

/// A FIFO stands in for a slow, large attachment: the import sits in its read until the test
/// writes, and the vault must answer meanwhile.
#[test]
fn attachment_files_are_read_without_the_vault_lock() {
    let (container, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let b = Builder::new(container.path());
    fill(&b);
    let photo = b.file("Media/MEDIA-4/1_0/photo.heic", Some(b"x"));
    let s = session(vault.path());
    let scanning = SCANNING.lock().unwrap_or_else(|p| p.into_inner());
    let id = s
        .scan_apple_notes(container.path().to_string_lossy().into_owned(), false)
        .unwrap()
        .scan
        .scan_id;
    drop(scanning);
    let found = s.scan_attachments(id, 0).unwrap()[0].path.clone();
    assert_eq!(found.as_deref(), photo.to_str());
    std::fs::remove_file(&photo).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&photo)
            .status()
            .unwrap()
            .success()
    );

    let importer = {
        let s = s.clone();
        thread::spawn(move || s.import_one(id, 0, options(), vec![None]).unwrap())
    };
    // Returns once the importer has the file open for reading.
    let mut pipe = std::fs::OpenOptions::new()
        .write(true)
        .open(&photo)
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let other = s.clone();
    thread::spawn(move || tx.send(other.notebooks()));
    let answered = rx.recv_timeout(Duration::from_secs(5));
    pipe.write_all(b"\x89PNG\r\n\x1a\n rest").unwrap();
    drop(pipe);
    let outcome = importer.join().unwrap();
    assert!(answered.is_ok(), "the vault was locked during the read");
    let WriteOutcomeRecord::Created { note_id, issues } = outcome else {
        panic!("not created")
    };
    assert!(issues.is_empty(), "{issues:?}");
    assert!(s.note(note_id).unwrap().body.contains("wm-img://"));
    s.shutdown();
}

#[test]
fn loose_files_through_ffi() {
    let (folder, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let s = session(vault.path());
    let file = folder.path().join("a.md");
    std::fs::write(&file, "---\ntitle: Plan\ntags: [idea]\n---\nText").unwrap();
    let gone = folder.path().join("gone.md");
    let paths = [file, gone].map(|p| p.to_string_lossy().into_owned());
    let found = s.scan_markdown_files(paths.into()).unwrap();
    assert_eq!((found.count, found.issues.len()), (1, 1));
    assert_eq!(found.issues[0].note_title, "gone.md");
    let work = s.create_notebook("Work".into(), None).unwrap();
    let opts = ImportOptionsRecord {
        root_name: None,
        notebook_id: Some(work.clone()),
        ..options()
    };
    let made = s.import_one(found.scan_id, 0, opts, vec![]).unwrap();
    let WriteOutcomeRecord::Created { note_id, .. } = made else {
        panic!("not created")
    };
    let note = s.note(note_id).unwrap();
    assert_eq!((&*note.meta.title, &*note.body), ("Plan", "Text"));
    assert_eq!(note.meta.tags, ["idea"]);
    assert_eq!(note.meta.notebook_id, Some(work));
    s.shutdown();
}

/// The rest is tested in `waymark-runtime`, with a server that plays Inkdrop.
#[test]
fn inkdrop_through_ffi() {
    let (folder, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let s = session(vault.path());
    let refused = |address: &str| {
        let r = s.scan_inkdrop(address.into(), "mia".into(), "secret".into());
        r.unwrap_err().to_string()
    };
    assert_eq!(
        refused("http://example.com"),
        "The address must be on this computer, like http://localhost:19840"
    );
    assert_eq!(
        refused("https://localhost:19840/"),
        "Leave out the s in https://, like http://localhost:19840"
    );
    // The app may ask for any image: only Inkdrop's are fetched.
    std::fs::write(folder.path().join("Plan.md"), "![](p.png)").unwrap();
    let found = s.scan_markdown_folder(folder.path().to_string_lossy().into_owned());
    let id = found.unwrap().scan_id;
    assert_eq!(s.fetch_image(id, 0, 0).unwrap(), None);
    s.drop_scan(id);
    assert!(matches!(
        s.fetch_image(id, 0, 0),
        Err(WaymarkError::NotFound { .. })
    ));
    s.shutdown();
}

/// Regenerates the store `ImportModelTests` uses:
/// `cargo test -p waymark-ffi --test import -- --ignored`.
#[test]
#[ignore = "writes the committed Swift fixture"]
fn write_swift_fixture() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apple/WaymarkKit/Tests/WaymarkKitTests/Fixtures");
    let tmp = tempfile::tempdir().unwrap();
    let b = Builder::new(tmp.path());
    fill(&b);
    b.checkpoint();
    std::fs::create_dir_all(&out).unwrap();
    std::fs::copy(
        tmp.path().join("NoteStore.sqlite"),
        out.join("NoteStore.sqlite"),
    )
    .unwrap();
}
