use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
#[cfg(unix)]
use std::{sync::mpsc, thread, time::Duration};

use waymark_core::import::{Found, ImportIssue, ImportItem};
use waymark_core::{NoteFilter, Vault};
use waymark_runtime::import::*;
use waymark_runtime::*;

struct Quiet;
impl Listener for Quiet {
    fn note_changed(&self, _: &str, _: Source) {}
    fn notes_changed(&self) {}
    fn sync_status_changed(&self, _: &SyncStatus) {}
}

fn open(dir: &Path) -> Arc<Runtime> {
    let opts = Options {
        agent_endpoint: false,
        ..Options::default()
    };
    Arc::new(Runtime::open(dir, opts, Arc::new(Quiet)).unwrap())
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// A PNG as far as the vault looks: `name` makes it one of its own.
fn png(name: &str) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n", name.as_bytes()].concat()
}

/// `<name>.md` with one image of its own, `<name>.png`.
fn note(folder: &Path, name: &str) {
    fs::write(
        folder.join(format!("{name}.md")),
        format!("see ![]({name}.png)"),
    )
    .unwrap();
    fs::write(folder.join(format!("{name}.png")), png(name)).unwrap();
}

fn options() -> WriteOptions {
    WriteOptions {
        root_name: Some("From Notes".into()),
        keep_dates: true,
        include_trashed: false,
        notebook_id: None,
    }
}

fn write(rt: &Runtime, id: u64, index: u32) -> waymark_core::Result<Written> {
    rt.imports().write_one(id, index, &options(), vec![])
}

/// Every note of the scan: how many were made.
fn write_all(rt: &Runtime, scan: &ScanInfo) -> usize {
    let made = |i| matches!(write(rt, scan.scan_id, i).unwrap(), Written::Created { .. });
    (0..scan.count).filter(|&i| made(i)).count()
}

fn count(rt: &Runtime) -> usize {
    let vault = rt.vault();
    let v = vault.lock().unwrap();
    v.list_notes(&NoteFilter::default()).unwrap().len()
}

fn body(rt: &Runtime, id: &str) -> String {
    rt.vault().lock().unwrap().note(id).unwrap().1
}

fn images(vault: &Path) -> usize {
    fs::read_dir(vault.join("images")).map_or(0, |d| d.count())
}

#[test]
fn a_second_run_adds_only_what_is_new() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    for n in ["a", "b", "c"] {
        note(f.path(), n);
        fs::write(f.path().join(format!("{n}.png")), png("the same")).unwrap();
    }
    let first = rt.imports().scan_folder(f.path()).unwrap();
    assert_eq!((first.count, first.trashed), (3, 0));
    let name = f.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(first.root_name, format!("From {name}"));
    assert_eq!(write_all(&rt, &first), 3);
    rt.imports().drop_scan(first.scan_id);
    note(f.path(), "d");
    fs::write(f.path().join("d.png"), png("the same")).unwrap();
    let second = rt.imports().scan_folder(f.path()).unwrap();
    assert_eq!(write_all(&rt, &second), 1);
    assert_eq!((count(&rt), images(d.path())), (4, 1));
}

/// The apps save before they quit or go to the background. The timer may wait, this may not.
#[test]
fn saving_leaves_nothing_of_an_import_behind() {
    let (d, f) = (dir(), dir());
    note(f.path(), "a");
    let rt = open(d.path());
    let scan = rt.imports().scan_folder(f.path()).unwrap();
    assert_eq!(write_all(&rt, &scan), 1); // its notebook was written with the workspace just now
    assert!(rt.vault().lock().unwrap().has_unsaved());
    rt.autosave();
    assert!(!rt.vault().lock().unwrap().has_unsaved());
}

#[test]
fn cancel_keeps_what_was_written() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    for n in ["a", "b", "c", "d", "e"] {
        note(f.path(), n);
    }
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    write(&rt, id, 0).unwrap();
    write(&rt, id, 1).unwrap();
    rt.imports().drop_scan(id);
    let again = rt.imports().scan_folder(f.path()).unwrap();
    let p = rt.imports().preview(again.scan_id).unwrap();
    assert_eq!((p.notes, p.already_imported, p.images), (5, 2, 5));
    assert_eq!(write_all(&rt, &again), 3);
    assert_eq!((count(&rt), images(d.path())), (5, 5));
}

/// A disk that is unplugged: its folder is gone, or an empty one is left where it was.
#[test]
fn a_folder_that_goes_away_stops_the_import() {
    for leaves_a_folder in [false, true] {
        let (d, top) = (dir(), dir());
        let rt = open(d.path());
        let (folder, away) = (top.path().join("Notes"), top.path().join("away"));
        fs::create_dir(&folder).unwrap();
        note(&folder, "a");
        let id = rt.imports().scan_folder(&folder).unwrap().scan_id;
        fs::rename(&folder, &away).unwrap();
        if leaves_a_folder {
            fs::create_dir(&folder).unwrap();
        }
        let stopped = write(&rt, id, 0).unwrap_err().to_string();
        assert!(
            stopped.ends_with("the folder Notes is no longer there"),
            "{stopped}"
        );
        assert_eq!(count(&rt), 0);
        assert_eq!(rt.vault().lock().unwrap().notebooks(), []);

        if leaves_a_folder {
            fs::remove_dir(&folder).unwrap();
        }
        fs::rename(&away, &folder).unwrap();
        let again = rt.imports().scan_folder(&folder).unwrap();
        assert_eq!(write_all(&rt, &again), 1);
        assert_eq!((count(&rt), images(d.path())), (1, 1));
        // Nothing is read for a note that is here already.
        fs::rename(&folder, &away).unwrap();
        let seen = write(&rt, again.scan_id, 0).unwrap();
        assert!(matches!(seen, Written::AlreadyImported), "{seen:?}");
    }
}

/// Moved to another disk, with a link left where it was. Its files are outside the folder now.
#[cfg(unix)]
#[test]
fn a_folder_that_became_a_link_stops_the_import() {
    let (d, top) = (dir(), dir());
    let rt = open(d.path());
    let (folder, away) = (top.path().join("Notes"), top.path().join("away"));
    fs::create_dir(&folder).unwrap();
    note(&folder, "a");
    note(&folder, "b");
    let id = rt.imports().scan_folder(&folder).unwrap().scan_id;
    created(write(&rt, id, 0).unwrap());
    fs::rename(&folder, &away).unwrap();
    std::os::unix::fs::symlink(&away, &folder).unwrap();
    let stopped = write(&rt, id, 1).unwrap_err().to_string();
    assert!(
        stopped.ends_with("the folder Notes is no longer there"),
        "{stopped}"
    );
    assert_eq!((count(&rt), images(d.path())), (1, 1));

    let again = rt.imports().scan_folder(&folder).unwrap();
    assert_eq!(write_all(&rt, &again), 1);
    assert_eq!((count(&rt), images(d.path())), (2, 2));
}

fn created(w: Written) -> (String, Vec<String>) {
    let Written::Created { note_id, issues } = w else {
        panic!("not created: {w:?}")
    };
    (note_id, issues.into_iter().map(|i| i.message).collect())
}

#[test]
fn a_file_deleted_since_the_preview_is_listed() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    note(f.path(), "a");
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    rt.imports().preview(id).unwrap();
    fs::remove_file(f.path().join("a.png")).unwrap();
    let (note, issues) = created(write(&rt, id, 0).unwrap());
    assert_eq!(issues, ["Image not found: a.png"]);
    assert_eq!(body(&rt, &note), "see ![](a.png)");
}

#[test]
fn a_refused_file_is_listed_and_keeps_its_link() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    fs::write(f.path().join("a.md"), "![](bad.png) ![](big.wav)").unwrap();
    fs::write(f.path().join("bad.png"), "no picture").unwrap();
    let big = fs::File::create(f.path().join("big.wav")).unwrap();
    big.set_len(waymark_core::MAX_AUDIO_BYTES as u64 + 1)
        .unwrap();
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    let (note, issues) = created(write(&rt, id, 0).unwrap());
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert!(
        issues[0].starts_with("Image not imported: bad.png (invalid: only PNG"),
        "{issues:?}"
    );
    assert_eq!(issues[1], "Recording not imported: big.wav (over 200 MB)");
    assert_eq!(body(&rt, &note), "![](bad.png) ![](big.wav)");
}

/// Neither by the core nor by the app, which reads the photos it converts itself.
#[cfg(unix)]
#[test]
fn a_file_swapped_for_a_link_isnt_read() {
    use std::os::unix::fs::symlink;
    let (d, top) = (dir(), dir());
    let rt = open(d.path());
    let (folder, outside) = (top.path().join("Notes"), top.path().join("outside"));
    fs::create_dir_all(folder.join("pics")).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("b.png"), png("private")).unwrap();
    fs::write(folder.join("n.md"), "![](a.png) ![](pics/b.png)").unwrap();
    fs::write(folder.join("a.png"), png("a")).unwrap();
    fs::write(folder.join("pics/b.png"), png("b")).unwrap();
    let id = rt.imports().scan_folder(&folder).unwrap().scan_id;
    let paths = |rt: &Runtime| {
        let all = rt.imports().attachments(id, 0).unwrap();
        assert!(all.iter().all(|(_, is_image)| *is_image));
        all.iter().filter(|(path, _)| path.is_some()).count()
    };
    assert_eq!(paths(&rt), 2);

    fs::remove_file(folder.join("a.png")).unwrap();
    symlink(outside.join("b.png"), folder.join("a.png")).unwrap();
    fs::remove_dir_all(folder.join("pics")).unwrap();
    symlink(&outside, folder.join("pics")).unwrap();
    assert_eq!(paths(&rt), 0);
    let (note, issues) = created(write(&rt, id, 0).unwrap());
    assert_eq!(
        issues,
        [
            "Image not imported: a.png (it is a symbolic link)",
            "Image not imported: b.png (it is outside the folder)"
        ]
    );
    assert_eq!(body(&rt, &note), "![](a.png) ![](pics/b.png)");
    assert_eq!(images(d.path()), 0);
}

/// A FIFO in place of `path` stands in for a slow file: its reader waits until the test writes.
#[cfg(unix)]
fn make_slow(path: &Path) {
    fs::remove_file(path).unwrap();
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
}

/// Whether `f` ends within 5 seconds.
#[cfg(unix)]
fn answers(f: impl FnOnce() + Send + 'static) -> bool {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        f();
        let _ = tx.send(());
    });
    rx.recv_timeout(Duration::from_secs(5)).is_ok()
}

#[cfg(unix)]
#[test]
fn two_imports_dont_wait_for_each_other() {
    use std::io::Write;
    let (d, slow, other) = (dir(), dir(), dir());
    let rt = open(d.path());
    note(slow.path(), "a");
    note(other.path(), "b");
    let slow_id = rt.imports().scan_folder(slow.path()).unwrap().scan_id;
    let other_id = rt.imports().scan_folder(other.path()).unwrap().scan_id;
    make_slow(&slow.path().join("a.png"));
    let importer = {
        let rt = rt.clone();
        thread::spawn(move || write(&rt, slow_id, 0).unwrap())
    };
    // Returns once the import has the file open for reading.
    let pipe = fs::File::options()
        .write(true)
        .open(slow.path().join("a.png"));
    let r = rt.clone();
    let previewed = answers(move || assert_eq!(r.imports().preview(other_id).unwrap().notes, 1));
    let r = rt.clone();
    let vault = answers(move || drop(r.vault().lock().unwrap().notebooks()));
    // The person closes the window: that doesn't wait either.
    let r = rt.clone();
    let dropped = answers(move || r.imports().drop_scan(slow_id));
    pipe.unwrap().write_all(&png("a")).unwrap();
    let (note, issues) = created(importer.join().unwrap());
    assert_eq!((previewed, vault, dropped), (true, true, true));
    assert!(issues.is_empty(), "{issues:?}");
    assert!(body(&rt, &note).contains("wm-img://"));
}

#[cfg(unix)]
#[test]
fn images_are_let_go_one_by_one() {
    use std::io::Write;
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    fs::write(f.path().join("n.md"), "![](1.png) ![](2.png) ![](3.png)").unwrap();
    for n in ["1", "2", "3"] {
        fs::write(f.path().join(format!("{n}.png")), png(n)).unwrap();
    }
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    make_slow(&f.path().join("3.png"));
    let importer = {
        let rt = rt.clone();
        thread::spawn(move || write(&rt, id, 0).unwrap())
    };
    let pipe = fs::File::options().write(true).open(f.path().join("3.png"));
    let stored = images(d.path());
    pipe.unwrap().write_all(&png("3")).unwrap();
    let (note, issues) = created(importer.join().unwrap());
    assert_eq!(stored, 2);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(body(&rt, &note).matches("wm-img://").count(), 3);
}

#[test]
fn a_dropped_import_says_so() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    note(f.path(), "a");
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    rt.imports().drop_scan(id);
    let says = [
        rt.imports().preview(id).unwrap_err(),
        rt.imports().attachments(id, 0).unwrap_err(),
        write(&rt, id, 0).unwrap_err(),
    ];
    for e in says {
        let e = e.to_string();
        assert!(e.ends_with("that import is no longer open"), "{e}");
    }
    assert_eq!(count(&rt), 0);
}

/// The trash is walked after the rest, and only when asked for.
#[test]
fn the_trash_comes_after_the_count() {
    let d = dir();
    let rt = open(d.path());
    let item = |source: &str, trashed| ImportItem {
        source: source.into(),
        title: source.into(),
        trashed,
        ..Default::default()
    };
    let scan = || {
        let found = Found {
            items: vec![item("gone", true), item("a", false), item("b", false)],
            trashed: 1,
            root_name: "From Notes".into(),
            commit_message: "import:folder",
            ..Default::default()
        };
        rt.imports().keep(found, 4, 2)
    };
    let s = scan();
    assert_eq!((s.count, s.trashed), (2, 1));
    let with_trash = WriteOptions {
        include_trashed: true,
        ..options()
    };
    for i in 0..3 {
        let w = rt.imports().write_one(s.scan_id, i, &with_trash, vec![]);
        created(w.unwrap());
    }
    assert_eq!(count(&rt), 2);
    let p = rt.imports().preview(scan().scan_id).unwrap();
    assert_eq!((p.notes, p.already_imported), (2, 2), "without the trash");
    assert_eq!((p.trashed_available, p.skipped_locked), (3, 4));
}

/// The Windows and Linux app gets these as JSON.
#[test]
fn what_crosses_to_the_web_app_is_camel_case() {
    let issue = ImportIssue {
        note_title: "A".into(),
        message: "m".into(),
        note_id: None,
    };
    let info = ScanInfo {
        scan_id: 7,
        count: 1,
        trashed: 0,
        root_name: "From X".into(),
        version: None,
        issues: vec![],
    };
    assert_eq!(
        serde_json::to_string(&info).unwrap(),
        r#"{"scanId":7,"count":1,"trashed":0,"rootName":"From X","version":null,"issues":[]}"#
    );
    let made = Written::Created {
        note_id: "n".into(),
        issues: vec![],
    };
    assert_eq!(
        serde_json::to_string(&made).unwrap(),
        r#"{"kind":"created","noteId":"n","issues":[]}"#
    );
    assert_eq!(
        serde_json::to_string(&Written::AlreadyImported).unwrap(),
        r#"{"kind":"alreadyImported"}"#
    );
    assert_eq!(
        serde_json::to_string(&Written::Failed { issue }).unwrap(),
        r#"{"kind":"failed","issue":{"noteTitle":"A","message":"m","noteId":null}}"#
    );
    let o: WriteOptions = serde_json::from_str(
        r#"{"rootName":"R","keepDates":true,"includeTrashed":false,"notebookId":null}"#,
    )
    .unwrap();
    assert_eq!((o.root_name.as_deref(), o.keep_dates), (Some("R"), true));
}

#[test]
fn the_log_is_a_note() {
    let d = dir();
    let rt = open(d.path());
    let issue = ImportIssue {
        note_title: "A".into(),
        message: "Image not found: a.png".into(),
        note_id: None,
    };
    let log = rt.imports().write_log(2, &[issue]).unwrap();
    assert!(log.title.starts_with("Import log "));
    assert!(body(&rt, &log.id).contains("- A: Image not found: a.png"));
}

/// By hand: `cargo test --release -p waymark-runtime --test import -- --ignored --nocapture`.
#[test]
#[ignore = "slow: prints how long 10,000 notes take"]
fn ten_thousand_notes() {
    let (d, f) = (dir(), dir());
    for i in 0..10_000 {
        let text = format!("# Note {i}\n\nSome words about {i}. #tag{}\n", i % 50);
        let folder = f.path().join(format!("{}", i % 100));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("n{i}.md")), text).unwrap();
    }
    let rt = open(d.path());
    rt.start();
    let t = Instant::now();
    let scan = rt.imports().scan_folder(f.path()).unwrap();
    println!("scan {:?}", t.elapsed());
    let t = Instant::now();
    assert_eq!(rt.imports().preview(scan.scan_id).unwrap().notes, 10_000);
    println!("preview {:?}", t.elapsed());
    let t = Instant::now();
    assert_eq!(write_all(&rt, &scan), 10_000);
    println!("import {:?}", t.elapsed());
    rt.shutdown();
    drop(rt);
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(v.imported_sources().len(), 10_000);
}
