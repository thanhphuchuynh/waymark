use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
#[cfg(unix)]
use std::{sync::mpsc, thread};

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

/// The second folder's note stays out, so the preview and the end say so, before all else.
#[test]
fn a_second_folder_of_one_name_is_listed_by_its_scan() {
    let (d, mine, laptop) = (dir(), dir(), dir());
    let rt = open(d.path());
    let old = |days: u64| SystemTime::now() - Duration::from_secs(days * 24 * 3600);
    let folder = |top: &Path, text: &str, days| {
        let folder = top.join("Notes");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("Todo.md"), text).unwrap();
        let file = fs::File::options().write(true).open(folder.join("Todo.md"));
        file.unwrap().set_modified(old(days)).unwrap();
        folder
    };
    let mine = folder(mine.path(), "shopping", 1);
    let laptop = folder(laptop.path(), "eight years of ideas", 9);
    fs::write(laptop.join("Other.md"), "new").unwrap();
    fs::write(laptop.join("a.pdf"), "%PDF").unwrap();
    let scan = rt.imports().scan_folder(&mine).unwrap();
    assert_eq!((write_all(&rt, &scan), scan.issues.len()), (1, 0));
    let scan = rt.imports().scan_folder(&laptop).unwrap();
    let titles: Vec<_> = scan.issues.iter().map(|i| i.note_title.as_str()).collect();
    assert_eq!(titles, ["Todo", "Notes"], "{:?}", scan.issues);
    assert_eq!(write_all(&rt, &scan), 1);
    // The folder's own again: nothing to say.
    assert_eq!(rt.imports().scan_folder(&mine).unwrap().issues, []);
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

/// The app converts a photo and hands it over: neither of them keeps it until the note is made.
#[test]
fn a_given_image_is_stored_before_its_note() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    fs::write(f.path().join("a.md"), "![](a.heic) ![](b.heic)").unwrap();
    for photo in ["a.heic", "b.heic"] {
        fs::write(f.path().join(photo), "a photo").unwrap();
    }
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    let give = |n, bytes| rt.imports().give_image(id, 0, n, bytes).unwrap();
    give(0, png("a"));
    assert_eq!((count(&rt), images(d.path())), (0, 1));
    give(1, b"no picture".to_vec());
    give(9, png("no such attachment"));
    let (note, issues) = created(write(&rt, id, 0).unwrap());
    let refused = "Image not imported: b.heic (invalid: only PNG";
    assert!(
        issues.len() == 1 && issues[0].starts_with(refused),
        "{issues:?}"
    );
    let text = body(&rt, &note);
    assert!(
        text.starts_with("![](wm-img://") && text.ends_with(" ![](b.heic)"),
        "{text}"
    );
    assert_eq!(images(d.path()), 1);
}

/// Locking a note takes the open copy of its images away, also of one given for the next note.
#[test]
fn a_given_image_a_lock_took_away_is_listed() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    for n in ["a", "b"] {
        fs::write(f.path().join(format!("{n}.md")), "![](p.heic)").unwrap();
    }
    fs::write(f.path().join("p.heic"), "a photo").unwrap();
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    let give = |i| rt.imports().give_image(id, i, 0, png("p")).unwrap();
    give(0);
    let (a, issues) = created(write(&rt, id, 0).unwrap());
    assert!(issues.is_empty(), "{issues:?}");
    give(1);
    let vault = rt.vault();
    let set_up = |v: &mut Vault| v.set_up_lock("correct horse", None, None).map(drop);
    set_up(&mut vault.lock().unwrap()).unwrap();
    vault.lock().unwrap().lock_note(&a).unwrap();
    assert_eq!(images(d.path()), 0);
    let (b, issues) = created(write(&rt, id, 1).unwrap());
    assert_eq!(issues, ["Image not found: p.heic"]);
    assert_eq!(body(&rt, &b), "![](p.heic)");
}

/// The system's own words mean nothing to a person.
#[cfg(unix)]
#[test]
fn an_image_that_may_not_be_read_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    note(f.path(), "a");
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    fs::set_permissions(f.path().join("a.png"), fs::Permissions::from_mode(0o000)).unwrap();
    let (_, issues) = created(write(&rt, id, 0).unwrap());
    assert_eq!(issues, ["Image not imported: a.png (it can't be read)"]);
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

/// They have no source id: dropped again, they come again.
#[test]
fn loose_files_go_to_the_notebook_given() {
    let (d, f, other) = (dir(), dir(), dir());
    let rt = open(d.path());
    let work = (rt.vault().lock().unwrap().create_notebook("Work", None)).unwrap();
    note(f.path(), "a");
    fs::write(other.path().join("plan.txt"), "# The plan\n![](a.png)").unwrap();
    let paths = [f.path().join("a.md"), other.path().join("plan.txt")];
    let o = WriteOptions {
        root_name: None,
        notebook_id: Some(work.clone()),
        ..options()
    };
    for times in 1..=2 {
        let scan = rt.imports().scan_files(&paths).unwrap();
        assert_eq!((scan.count, scan.trashed), (2, 0));
        let image = f.path().join("a.png");
        let first = rt.imports().attachments(scan.scan_id, 0).unwrap();
        assert_eq!(first, [(Some(image), true)], "the app may convert it");
        let made = [0, 1].map(|i| {
            let w = rt.imports().write_one(scan.scan_id, i, &o, vec![]).unwrap();
            created(w)
        });
        assert!(made[0].1.is_empty(), "{made:?}");
        assert!(body(&rt, &made[0].0).starts_with("see ![](wm-img://"));
        // Pictures come only from beside the file.
        assert_eq!(made[1].1, ["Image not found: a.png"]);
        assert_eq!(body(&rt, &made[1].0), "# The plan\n![](a.png)");
        let vault = rt.vault();
        let v = vault.lock().unwrap();
        let there = NoteFilter {
            notebook_id: Some(work.clone()),
            ..Default::default()
        };
        let all = v.list_notes(&there).unwrap();
        let called = |t: &str| all.iter().filter(|s| s.meta.title == t).count();
        assert_eq!((called("a"), called("The plan")), (times, times));
        assert!(all.iter().all(|s| s.meta.source.is_none()));
        assert_eq!(v.notebooks().len(), 1, "no notebook of its own");
    }
}

/// As a folder's: a disk can go between the reading and the writing, or a file become a link.
#[cfg(unix)]
#[test]
fn loose_files_are_held_to_their_folder() {
    let (d, top) = (dir(), dir());
    let rt = open(d.path());
    let (disk, away) = (top.path().join("Disk"), top.path().join("away"));
    fs::create_dir(&disk).unwrap();
    note(&disk, "a");
    note(&disk, "b");
    let paths = ["a.md", "b.md"].map(|f| disk.join(f));
    let id = rt.imports().scan_files(&paths).unwrap().scan_id;
    fs::rename(&disk, &away).unwrap();
    let stopped = write(&rt, id, 0).unwrap_err().to_string();
    assert!(
        stopped.ends_with("the folder Disk is no longer there"),
        "{stopped}"
    );
    assert_eq!(count(&rt), 0);

    fs::rename(&away, &disk).unwrap();
    fs::write(top.path().join("private.png"), png("private")).unwrap();
    fs::remove_file(disk.join("a.png")).unwrap();
    std::os::unix::fs::symlink(top.path().join("private.png"), disk.join("a.png")).unwrap();
    let (_, issues) = created(write(&rt, id, 0).unwrap());
    assert_eq!(
        issues,
        ["Image not imported: a.png (it is a symbolic link)"]
    );
    assert!(created(write(&rt, id, 1).unwrap()).1.is_empty());
    assert_eq!(images(d.path()), 1);
}

/// Reading from Inkdrop, played by a server on this computer.
mod inkdrop {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    use axum::http::{StatusCode, header};
    use axum::response::{IntoResponse, Response};
    use base64::prelude::{BASE64_STANDARD, Engine as _};
    use serde_json::{Value, json};
    use waymark_core::Status;

    use super::*;

    struct Inkdrop {
        url: String,
        /// The files asked for, in order.
        files: Arc<Mutex<Vec<String>>>,
        /// It answers nothing any more, from a file answered with 503 on.
        quit: Arc<AtomicBool>,
        /// Dropping it closes the server.
        _rt: tokio::runtime::Runtime,
    }

    impl Inkdrop {
        /// `file` answers for `file:<name>`.
        fn new(
            notes: Vec<Value>,
            file: impl Fn(&str) -> Response + Clone + Send + Sync + 'static,
        ) -> Self {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let bind = tokio::net::TcpListener::bind("127.0.0.1:0");
            let listener = rt.block_on(bind).unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let files: Arc<Mutex<Vec<String>>> = Arc::default();
            let log = files.clone();
            let quit: Arc<AtomicBool> = Arc::default();
            let has_quit = quit.clone();
            let password = format!("Basic {}", BASE64_STANDARD.encode("mia:secret"));
            let app = axum::Router::new().fallback(move |req: axum::extract::Request| {
                let sent = req.headers().get(header::AUTHORIZATION);
                let right = sent.is_some_and(|v| v.as_bytes() == password.as_bytes());
                let uri = req.uri().to_string();
                let path = uri.split('?').next().unwrap();
                let first = |all: Value| match uri.contains("&skip=0") {
                    true => axum::Json(all).into_response(),
                    false => axum::Json(json!([])).into_response(),
                };
                let answer = match path {
                    _ if has_quit.load(Ordering::SeqCst) => {
                        StatusCode::SERVICE_UNAVAILABLE.into_response()
                    }
                    _ if !right => StatusCode::UNAUTHORIZED.into_response(),
                    "/" => axum::Json(json!({"version": "5.11.0", "ok": true})).into_response(),
                    "/books" => first(json!([
                        {"_id": "book:work", "name": "Work"},
                        {"_id": "book:plans", "name": "Plans", "parentBookId": "book:work"},
                    ])),
                    "/tags" => {
                        first(json!([{"_id": "tag:idea", "name": "Idea", "color": "violet"}]))
                    }
                    "/notes" => first(json!(notes)),
                    _ => {
                        let id = path.strip_prefix("/file:").unwrap();
                        log.lock().unwrap().push(id.into());
                        let answer = file(id);
                        let quits = answer.status() == StatusCode::SERVICE_UNAVAILABLE;
                        has_quit.store(quits, Ordering::SeqCst);
                        answer
                    }
                };
                async { answer }
            });
            rt.spawn(async { axum::serve(listener, app).await.unwrap() });
            Inkdrop {
                url,
                files,
                quit,
                _rt: rt,
            }
        }

        fn scan(&self, rt: &Runtime) -> ScanInfo {
            (rt.imports().scan_inkdrop(&self.url, "mia", "secret")).unwrap()
        }

        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut self.files.lock().unwrap())
        }
    }

    fn note(id: &str, body: &str) -> Value {
        json!({
            "_id": format!("note:{id}"), "title": id, "body": body, "bookId": "book:work",
            "status": "none", "tags": [], "pinned": false,
            "createdAt": 1_546_300_800_000_i64, "updatedAt": 1_546_387_200_000_i64, // 2019
        })
    }

    fn with(mut note: Value, fields: Value) -> Value {
        let more = fields.as_object().unwrap().clone();
        note.as_object_mut().unwrap().extend(more);
        note
    }

    /// Inkdrop's answer for a file it has.
    fn attached(name: &str, bytes: &[u8]) -> Response {
        let data = BASE64_STANDARD.encode(bytes);
        let index = json!({"content_type": "image/png", "data": data});
        axum::Json(json!({"name": name, "_attachments": {"index": index}})).into_response()
    }

    /// Every file is an image of its own.
    fn any_png(id: &str) -> Response {
        attached(&format!("{id}.png"), &png(id))
    }

    fn missing(_: &str) -> Response {
        StatusCode::NOT_FOUND.into_response()
    }

    fn heic() -> Vec<u8> {
        b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec()
    }

    fn names(books: &[waymark_core::Notebook]) -> Vec<String> {
        let under = |b: &waymark_core::Notebook| {
            let below = names(&b.children).into_iter();
            [b.name.clone()]
                .into_iter()
                .chain(below.map(|n| format!("{}/{n}", b.name)))
                .collect::<Vec<_>>()
        };
        books.iter().flat_map(under).collect()
    }

    /// The bodies of all notes, by title.
    fn bodies(rt: &Runtime) -> Vec<(String, String)> {
        let vault = rt.vault();
        let mut v = vault.lock().unwrap();
        let all = v.list_notes(&NoteFilter::default()).unwrap();
        let mut all: Vec<_> = (all.into_iter())
            .map(|s| (s.meta.title, v.note(&s.meta.id).unwrap().1))
            .collect();
        all.sort();
        all
    }

    #[test]
    fn from_connect_to_the_notes() {
        let d = dir();
        let rt = open(d.path());
        let full = json!({
            "bookId": "book:plans", "status": "onHold", "tags": ["tag:idea"], "pinned": true,
        });
        let server = Inkdrop::new(
            vec![
                with(note("gone", "old"), json!({"bookId": "trash"})),
                with(
                    note("a", "![Map](inkdrop://file:map) [x](inkdrop://note/b)"),
                    full,
                ),
                note("b", "<img src=\"inkdrop://file:map\">"),
                note("c", "plain"),
            ],
            any_png,
        );
        let scan = server.scan(&rt);
        assert_eq!((scan.count, scan.trashed), (3, 1));
        assert_eq!(scan.version.as_deref(), Some("5.11.0"));
        assert_eq!(scan.root_name, "From Inkdrop");
        assert!(scan.issues.is_empty());
        let p = rt.imports().preview(scan.scan_id).unwrap();
        assert_eq!((p.notes, p.trashed_available, p.images), (3, 1, 1));
        assert_eq!((p.notebooks, p.tags), (2, 1));
        assert!(server.asked().is_empty(), "the preview opens no image");

        let o = WriteOptions {
            root_name: Some(scan.root_name.clone()),
            include_trashed: true,
            ..options()
        };
        let made: Vec<_> = (0..4)
            .map(|i| rt.imports().write_one(scan.scan_id, i, &o, vec![]).unwrap())
            .map(created)
            .collect();
        assert!(made.iter().all(|(_, issues)| issues.is_empty()), "{made:?}");
        assert_eq!(server.asked(), ["map"], "once, for two notes");
        let vault = rt.vault();
        let mut v = vault.lock().unwrap();
        let (a, body) = v.note(&made[0].0).unwrap();
        let link = body.strip_suffix(" [[b]]").unwrap();
        assert!(link.starts_with("![Map](wm-img://"), "{body}");
        assert_eq!(v.note(&made[1].0).unwrap().1, link.replace("Map", ""));
        assert_eq!((a.status, a.pinned), (Some(Status::OnHold), true));
        assert_eq!(a.tags, ["idea"]);
        assert_eq!(a.created_at, 1_546_300_800_000);
        assert_eq!(a.updated_at, 1_546_387_200_000);
        assert_eq!(a.source.as_deref(), Some("inkdrop:note:a"));
        let tags = v.tags();
        let color = tags
            .iter()
            .find(|t| t.name == "idea")
            .unwrap()
            .color
            .clone();
        assert_eq!(color, "#B79CF2");
        assert!(v.note(&made[3].0).unwrap().0.trashed);
        assert_eq!(
            names(&v.notebooks()),
            [
                "From Inkdrop",
                "From Inkdrop/Work",
                "From Inkdrop/Work/Plans"
            ]
        );
    }

    #[test]
    fn it_quits_in_the_middle() {
        let d = dir();
        let rt = open(d.path());
        let notes = || {
            let image = |id: &str| note(id, &format!("![](inkdrop://file:{id})"));
            vec![image("a"), image("b"), image("c")]
        };
        let server = Inkdrop::new(notes(), any_png);
        let id = server.scan(&rt).scan_id;
        created(write(&rt, id, 0).unwrap());
        drop(server);
        for _ in 0..2 {
            let stopped = write(&rt, id, 1).unwrap_err().to_string();
            let why = "invalid: At “b”: Inkdrop stopped answering. \
                       Check Inkdrop, then import again to go on";
            assert_eq!(stopped, why);
            assert_eq!((count(&rt), images(d.path())), (1, 1));
        }
        rt.imports().drop_scan(id);
        let server = Inkdrop::new(notes(), any_png);
        assert_eq!(write_all(&rt, &server.scan(&rt)), 2);
        assert_eq!((count(&rt), images(d.path())), (3, 3));
        assert_eq!(
            server.asked(),
            ["b", "c"],
            "nothing for the note that is here"
        );
    }

    #[test]
    fn a_note_that_is_here_asks_for_no_image() {
        let d = dir();
        let rt = open(d.path());
        let notes = vec![note("a", "![](inkdrop://file:a)"), note("b", "")];
        let server = Inkdrop::new(notes, any_png);
        assert_eq!(write_all(&rt, &server.scan(&rt)), 2);
        assert_eq!(server.asked(), ["a"]);
        let again = server.scan(&rt).scan_id;
        assert!(rt.imports().fetch_image(again, 0, 0).unwrap().is_none());
        for i in 0..2 {
            let seen = write(&rt, again, i).unwrap();
            assert!(matches!(seen, Written::AlreadyImported), "{seen:?}");
        }
        assert!(server.asked().is_empty());
    }

    /// An issue names a file as Inkdrop does, where it does; the note keeps the link.
    #[test]
    fn an_image_it_cant_give_is_listed() {
        let d = dir();
        let rt = open(d.path());
        let links = ["gone", "empty", "damaged", "text", "gone"];
        let links = links.map(|f| format!("![](inkdrop://file:{f})")).join(" ");
        let file = |id: &str| match id {
            "empty" => axum::Json(json!({"name": "empty.png"})).into_response(),
            "damaged" => {
                let index = json!({"index": {"data": "*"}});
                axum::Json(json!({"name": "cat.png", "_attachments": index})).into_response()
            }
            "text" => attached("notes.txt", b"words"),
            _ => missing(id),
        };
        let server = Inkdrop::new(vec![note("a", &links)], file);
        let (made, issues) = created(write(&rt, server.scan(&rt).scan_id, 0).unwrap());
        assert_eq!(
            issues[..3],
            [
                "Image not found: file:gone",
                "Image not found: empty.png",
                "Image not imported: cat.png (Inkdrop's copy is damaged)",
            ]
        );
        let refused = "Image not imported: notes.txt (invalid: only PNG";
        assert!(issues[3].starts_with(refused), "{issues:?}");
        assert_eq!(issues[4..], ["Image not found: file:gone"]);
        assert_eq!(body(&rt, &made), links);
        assert_eq!(server.asked(), ["gone", "empty", "damaged", "text"]);
    }

    /// Only a link around a picture goes there: a picture can't take its place.
    #[test]
    fn a_file_behind_a_picture_isnt_fetched() {
        let d = dir();
        let rt = open(d.path());
        let link = "[![a](inkdrop://file:a)](inkdrop://file:b)";
        let server = Inkdrop::new(vec![note("n", link)], any_png);
        let id = server.scan(&rt).scan_id;
        let all = rt.imports().attachments(id, 0).unwrap().len() as u32;
        for n in 0..all {
            assert_eq!(rt.imports().fetch_image(id, 0, n).unwrap(), None);
        }
        let (made, issues) = created(write(&rt, id, 0).unwrap());
        assert_eq!(issues, ["Image not imported: file:b"]);
        let text = body(&rt, &made);
        assert!(text.starts_with("[![a](wm-img://"), "{text}");
        assert!(text.ends_with(")](inkdrop://file:b)"), "{text}");
        assert_eq!(server.asked(), ["a"]);
    }

    /// The app asks for each image before the note, and converts what the core can't keep.
    #[test]
    fn images_are_fetched_one_by_one() {
        let d = dir();
        let rt = open(d.path());
        let files = ["a", "photo", "drawing", "gone"];
        let links = files.map(|f| format!("![](inkdrop://file:{f})")).join(" ");
        const SVG: &str = "<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<svg></svg>";
        let file = |id: &str| match id {
            "photo" => attached("IMG_1.HEIC", &heic()),
            "drawing" => attached("d.svg", SVG.as_bytes()),
            "gone" => missing(id),
            _ => any_png(id),
        };
        let server = Inkdrop::new(
            vec![
                note("n", &links),
                note("m", "![Again](inkdrop://file:photo)"),
            ],
            file,
        );
        let id = server.scan(&rt).scan_id;
        let fetch = |n| rt.imports().fetch_image(id, 0, n).unwrap();
        let all = rt.imports().attachments(id, 0).unwrap();
        assert!(all.iter().all(|a| *a == (None, true)), "{all:?}");
        assert_eq!(fetch(0), None);
        assert_eq!(
            (count(&rt), images(d.path())),
            (0, 1),
            "stored before the note"
        );
        assert_eq!(fetch(1), Some(heic()));
        // The app may ask again: the import stopped before it handed the picture over.
        assert_eq!(fetch(1), Some(heic()));
        assert_eq!(fetch(2), Some(SVG.into()));
        assert_eq!(fetch(3), None);
        assert_eq!(fetch(3), None);
        assert_eq!(fetch(9), None, "no such attachment");
        // The last one again, to see that Inkdrop still gives any.
        let asked = ["a", "photo", "photo", "drawing", "gone", "drawing"];
        assert_eq!(server.asked(), asked);

        // The photo was converted, the drawing couldn't be.
        let bytes = vec![None, Some(png("converted")), None, None];
        let w = rt.imports().write_one(id, 0, &options(), bytes).unwrap();
        let (made, issues) = created(w);
        assert_eq!(issues.len(), 2, "{issues:?}");
        let refused = "Image not imported: d.svg (invalid: only PNG";
        assert!(issues[0].starts_with(refused), "{issues:?}");
        assert_eq!(issues[1], "Image not found: file:gone");
        let text = body(&rt, &made);
        assert_eq!(text.matches("![](wm-img://").count(), 2, "{text}");
        assert!(text.ends_with(" ![](inkdrop://file:drawing) ![](inkdrop://file:gone)"));

        // The next note that shows the photo gets the converted one.
        assert_eq!(rt.imports().fetch_image(id, 1, 0).unwrap(), None);
        let (made, issues) = created(write(&rt, id, 1).unwrap());
        assert!(issues.is_empty(), "{issues:?}");
        assert!(body(&rt, &made).starts_with("![Again](wm-img://"));
        assert!(server.asked().is_empty());
        assert_eq!(images(d.path()), 2);
    }

    /// One that was converted for a note is there for the next one too.
    #[test]
    fn a_given_image_is_for_every_note_that_shows_it() {
        let d = dir();
        let rt = open(d.path());
        let link = "![](inkdrop://file:photo)";
        let server = Inkdrop::new(vec![note("a", link), note("b", link)], |_| {
            attached("IMG_1.HEIC", &heic())
        });
        let id = server.scan(&rt).scan_id;
        assert_eq!(rt.imports().fetch_image(id, 0, 0).unwrap(), Some(heic()));
        rt.imports().give_image(id, 0, 0, png("photo")).unwrap();
        assert_eq!((count(&rt), images(d.path())), (0, 1));
        assert_eq!(rt.imports().fetch_image(id, 1, 0).unwrap(), None);
        for i in 0..2 {
            let (made, issues) = created(write(&rt, id, i).unwrap());
            assert!(issues.is_empty(), "{issues:?}");
            assert!(body(&rt, &made).starts_with("![](wm-img://"));
        }
        assert_eq!(server.asked(), ["photo"]);
    }

    /// Windows and Linux: nobody converts, so the photo is listed and the note keeps its link.
    #[test]
    fn a_photo_nobody_converts_is_listed() {
        let d = dir();
        let rt = open(d.path());
        let link = "![](inkdrop://file:photo)";
        let server = Inkdrop::new(vec![note("a", link), note("b", link)], |_| {
            attached("IMG_1.HEIC", &heic())
        });
        let id = server.scan(&rt).scan_id;
        for i in 0..2 {
            let (made, issues) = created(write(&rt, id, i).unwrap());
            assert_eq!(issues.len(), 1);
            let refused = "Image not imported: IMG_1.HEIC (invalid: only PNG";
            assert!(issues[0].starts_with(refused), "{issues:?}");
            assert_eq!(body(&rt, &made), link);
        }
        assert_eq!(server.asked(), ["photo"]);
    }

    /// Locking a note takes the open copy of its images away, and the next note needs one.
    #[test]
    fn an_image_a_lock_took_away_is_fetched_again() {
        let d = dir();
        let rt = open(d.path());
        let link = "![](inkdrop://file:a)";
        let notes = ["a", "b", "c"].map(|id| note(id, link));
        let server = Inkdrop::new(notes.into(), any_png);
        let id = server.scan(&rt).scan_id;
        let vault = rt.vault();
        let lock = |note: &str| {
            vault.lock().unwrap().lock_note(note).unwrap();
            assert_eq!(images(d.path()), 0);
        };
        let set_up = |v: &mut Vault| v.set_up_lock("correct horse", None, None).map(drop);
        set_up(&mut vault.lock().unwrap()).unwrap();
        let (a, _) = created(write(&rt, id, 0).unwrap());
        lock(&a);
        let (b, issues) = created(write(&rt, id, 1).unwrap());
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(
            images(d.path()),
            1,
            "the second note shows an image that isn't here"
        );
        lock(&b);
        // And where the app asks for the images first.
        assert_eq!(rt.imports().fetch_image(id, 2, 0).unwrap(), None);
        assert_eq!(images(d.path()), 1);
        created(write(&rt, id, 2).unwrap());
        assert_eq!(server.asked(), ["a", "a", "a"]);
    }

    /// Why an import stops at this note.
    fn ten(title: &str) -> String {
        format!(
            "invalid: At “{title}”: Inkdrop couldn't give 10 images in a row. \
             Check Inkdrop, or import again to go on without them"
        )
    }

    /// `n` notes with an image each, `0` to `n - 1`.
    fn one_each(n: usize) -> Vec<Value> {
        let image = |n| note(&format!("{n:02}"), &format!("![](inkdrop://file:{n})"));
        (0..n).map(image).collect()
    }

    fn files(n: std::ops::Range<usize>) -> Vec<String> {
        n.map(|n| n.to_string()).collect()
    }

    #[test]
    fn ten_files_in_a_row_that_dont_come_stop_the_import() {
        let d = dir();
        let rt = open(d.path());
        let server = Inkdrop::new(one_each(25), |_: &str| fails());
        let id = server.scan(&rt).scan_id;
        assert_eq!(write(&rt, id, 0).unwrap_err().to_string(), ten("00"));
        assert_eq!(count(&rt), 0, "a note was made without its image");
        let asked = || {
            let mut asked = server.asked();
            asked.dedup(); // each one twice
            asked
        };
        assert_eq!(asked(), files(0..10));
        // Going on lists these files without asking for them, and counts from the start.
        for i in 0..10 {
            let (_, issues) = created(write(&rt, id, i).unwrap());
            let lost = format!("Image not imported: file:{i} (Inkdrop can't read it)");
            assert_eq!(issues, [lost]);
        }
        assert_eq!(write(&rt, id, 10).unwrap_err().to_string(), ten("10"));
        assert_eq!(asked(), files(10..20));
        assert_eq!(count(&rt), 10);
    }

    /// Whoever has heard that Inkdrop gives none and imports again needn't hear it every ten
    /// notes, where Inkdrop says itself that it doesn't have them.
    #[test]
    fn images_inkdrop_doesnt_have_stop_one_import() {
        let d = dir();
        let rt = open(d.path());
        let server = Inkdrop::new(one_each(45), missing);
        let at = AtomicUsize::new(0);
        assert_eq!(run(&rt, &server, &at), Some(ten("00")));
        assert_eq!((count(&rt), server.asked()), (0, files(0..10)));
        assert_eq!(run(&rt, &server, &at), None);
        assert_eq!((count(&rt), server.asked()), (45, files(0..45)));
    }

    /// A note that is given up doesn't give up those after it: Inkdrop may give theirs next time.
    #[test]
    fn a_note_that_is_given_up_costs_the_others_nothing() {
        let d = dir();
        let rt = open(d.path());
        // Quits twice at the first note, then answers but gives nothing, then is well again.
        let turn = Arc::new(AtomicUsize::new(0));
        let now = turn.clone();
        let mut notes = one_each(5);
        notes[0] = note("00", "![](inkdrop://file:0) ![](inkdrop://file:x)");
        let server = Inkdrop::new(notes, move |id: &str| match now.load(Ordering::SeqCst) {
            0 | 1 => StatusCode::SERVICE_UNAVAILABLE.into_response(),
            2 if id == "x" => StatusCode::SERVICE_UNAVAILABLE.into_response(),
            2 => fails(),
            _ => any_png(id),
        });
        for n in 0..2 {
            turn.store(n, Ordering::SeqCst);
            server.quit.store(false, Ordering::SeqCst);
            assert!(run(&rt, &server, &AtomicUsize::new(0)).is_some());
            assert_eq!(count(&rt), 0);
        }
        turn.store(2, Ordering::SeqCst);
        server.quit.store(false, Ordering::SeqCst);
        let id = server.scan(&rt).scan_id;
        let (_, issues) = created(write(&rt, id, 0).unwrap());
        let lost = |f| format!("Image not imported: file:{f} (Inkdrop can't read it)");
        assert_eq!(issues, ["0", "x"].map(lost));
        server.quit.store(false, Ordering::SeqCst);
        let stopped = write(&rt, id, 1).unwrap_err().to_string();
        assert!(stopped.starts_with("invalid: At “01”: Inkdrop gives no images."));
        turn.store(3, Ordering::SeqCst);
        assert_eq!(run(&rt, &server, &AtomicUsize::new(0)), None);
        assert_eq!((count(&rt), without(&rt)), (5, vec!["00".to_string()]));
    }

    /// There has to be something to look for in Inkdrop.
    #[test]
    fn a_stop_names_the_note() {
        let long = "é".repeat(10_000);
        for (title, name) in [
            ("Kyoto", "“Kyoto”"),
            (" ", "a note without a title"),
            (" Kyoto\r\n\u{2028}and\t \u{7}Nara", "“Kyoto and Nara”"),
            (&long, &format!("“{}”", &long[..200])), // 100 characters
        ] {
            let d = dir();
            let rt = open(d.path());
            let link = "![](inkdrop://file:a)";
            let notes = vec![
                note("a", ""),
                with(note("b", link), json!({"title": title})),
            ];
            let server = Inkdrop::new(notes, |_: &str| fails());
            let why = format!(
                "invalid: At {name}: Inkdrop gives no images. \
                 Check Inkdrop, or import again to go on without them"
            );
            assert_eq!(run(&rt, &server, &AtomicUsize::new(0)), Some(why));
        }
    }

    /// Inkdrop is started again before each import, and one picture of note 03 takes it down each
    /// time. That note comes without what doesn't come after two stops, and the others follow.
    #[test]
    fn a_file_that_takes_inkdrop_down_stops_only_two_imports() {
        let down = || StatusCode::SERVICE_UNAVAILABLE.into_response();
        // The last one: what is lost with the stop counts as passed, also in the notes after it.
        type Case = (fn() -> Response, usize, usize, &'static [&'static str]);
        let cases: [Case; 3] = [
            (down, 1, 4, &["03"]),
            (down, 2, 4, &["03"]),
            (fails, 6, 3, &["03", "04", "05", "06", "07"]),
        ];
        for (after, pictures, imports, lost) in cases {
            let d = dir();
            let rt = open(d.path());
            let mut notes = one_each(12);
            let more = (1..pictures).map(|n| format!(" ![](inkdrop://file:more{n})"));
            let links: String = ["![](inkdrop://file:bad)".to_string()]
                .into_iter()
                .chain(more)
                .collect();
            notes[3] = note("03", &links);
            let is_down = Arc::new(AtomicBool::new(false));
            let broken = is_down.clone();
            let server = Inkdrop::new(notes, move |id: &str| {
                match broken.fetch_or(id == "bad", Ordering::SeqCst) || id == "bad" {
                    true => after(),
                    false => any_png(id),
                }
            });
            let took = (1..50).find(|_| {
                server.quit.store(false, Ordering::SeqCst);
                is_down.store(false, Ordering::SeqCst);
                run(&rt, &server, &AtomicUsize::new(0)).is_none()
            });
            let name = format!("{pictures} pictures, {:?}", after().status());
            assert_eq!((took, count(&rt)), (Some(imports), 12), "{name}");
            assert_eq!(without(&rt), lost, "{name}");
        }
    }

    /// Imports until all notes are there. Inkdrop is started again before each; from the first
    /// file in `bad` on, which gets the answer `itself`, it gives `after` for all.
    fn imports_with(
        rt: &Runtime,
        notes: Vec<Value>,
        bad: &'static [&'static str],
        itself: fn(&str) -> Response,
        after: fn(&str) -> Response,
    ) -> Option<usize> {
        let is_down = Arc::new(AtomicBool::new(false));
        let down = is_down.clone();
        let server = Inkdrop::new(notes, move |id: &str| {
            match (down.load(Ordering::SeqCst), bad.contains(&id)) {
                (true, _) => after(id),
                (false, true) => {
                    down.store(true, Ordering::SeqCst);
                    itself(id)
                }
                (false, false) => any_png(id),
            }
        });
        (1..100).find(|_| {
            server.quit.store(false, Ordering::SeqCst);
            is_down.store(false, Ordering::SeqCst);
            run(rt, &server, &AtomicUsize::new(0)).is_none()
        })
    }

    fn quits(_: &str) -> Response {
        StatusCode::SERVICE_UNAVAILABLE.into_response()
    }

    /// `n` notes that show these files and then one of their own, or first their own.
    fn sharing(n: usize, shared: &[&str], own_first: bool) -> Vec<Value> {
        let link = |id: &str| format!("![](inkdrop://file:{id})");
        let shared: String = shared.iter().map(|id| link(id)).collect();
        let body = |own: String| match own_first {
            true => own + &shared,
            false => shared.clone() + &own,
        };
        (0..n)
            .map(|n| note(&format!("{n:02}"), &body(link(&n.to_string()))))
            .collect()
    }

    /// A logo that takes Inkdrop down is in every note. It stops three imports, not two for each
    /// note. The others lost are those of notes that were given up, and of a stop.
    #[test]
    fn a_file_many_notes_show_stops_only_three_imports() {
        type Answer = fn(&str) -> Response;
        let error: Answer = |_| fails();
        // The last one: imports and other pictures lost, with the logo first and with it last.
        type Case = (&'static str, Answer, Answer, [(usize, usize); 2]);
        let cases: [Case; 5] = [
            ("comes, then it quits", any_png, quits, [(4, 1), (4, 0)]),
            ("makes it quit", quits, quits, [(4, 1), (4, 0)]),
            ("comes, then 500", any_png, error, [(4, 1), (4, 0)]),
            ("500 from it on", error, error, [(4, 19), (4, 0)]),
            ("only 500 itself", error, any_png, [(1, 0), (1, 0)]),
        ];
        let mut wrong = vec![];
        for (name, itself, after, wants) in cases {
            for (own_first, want) in [false, true].into_iter().zip(wants) {
                let d = dir();
                let rt = open(d.path());
                let notes = sharing(40, &["logo"], own_first);
                let took = imports_with(&rt, notes, &["logo"], itself, after);
                let all: String = bodies(&rt).into_iter().map(|(_, body)| body).collect();
                let lost = |of: &str| all.matches(&format!("inkdrop://file:{of}")).count();
                let got = (took.unwrap_or(0), lost("") - lost("logo"));
                if (got, count(&rt)) != (want, 40) {
                    wrong.push(format!("{name}, own first: {own_first}: {got:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The first one that is given up isn't taken for the reason of the stops after it.
    #[test]
    fn two_files_many_notes_show_stop_three_imports_each() {
        let d = dir();
        let rt = open(d.path());
        let bad = &["logo", "banner"];
        let took = imports_with(&rt, sharing(40, bad, false), bad, quits, quits);
        assert_eq!((took, count(&rt)), (Some(7), 40));
    }

    #[test]
    fn a_file_that_was_there_at_three_stops_is_only_listed() {
        let d = dir();
        let rt = open(d.path());
        let server = Inkdrop::new(sharing(5, &["logo"], true), |id: &str| match id {
            "logo" => quits(id),
            _ => any_png(id),
        });
        for made in [0, 0, 1] {
            assert!(run(&rt, &server, &AtomicUsize::new(0)).is_some());
            assert_eq!(count(&rt), made);
            server.quit.store(false, Ordering::SeqCst);
        }
        server.asked();
        let id = server.scan(&rt).scan_id;
        for i in 1..5 {
            let (_, issues) = created(write(&rt, id, i).unwrap());
            let logo = "Image not imported: file:logo (Inkdrop can't read it)";
            assert_eq!(issues, [logo]);
        }
        assert_eq!(server.asked(), files(1..5));
    }

    /// An imported note never gets its images later, so none may be made while all of them fail.
    #[test]
    fn after_a_repair_every_note_has_its_image() {
        let d = dir();
        let rt = open(d.path());
        let broken = Arc::new(AtomicBool::new(true));
        let is_broken = broken.clone();
        let server = Inkdrop::new(one_each(30), move |id: &str| {
            match is_broken.load(Ordering::SeqCst) {
                true => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                false => any_png(id),
            }
        });
        let id = server.scan(&rt).scan_id;
        let stopped = rt.imports().fetch_image(id, 0, 0).unwrap_err();
        assert_eq!(stopped.to_string(), ten("00"));
        assert_eq!(count(&rt), 0);
        rt.imports().drop_scan(id);
        broken.store(false, Ordering::SeqCst);
        assert_eq!(write_all(&rt, &server.scan(&rt)), 30);
        let without = bodies(&rt)
            .into_iter()
            .filter(|(_, b)| !b.contains("wm-img://"));
        assert_eq!(without.count(), 0);
        assert_eq!(images(d.path()), 30);
    }

    /// After a lost file the next ones show whether Inkdrop gives any, or one that came before.
    /// Only those the import needs are asked for.
    #[test]
    fn a_lost_file_asks_ahead_until_one_comes() {
        let d = dir();
        let rt = open(d.path());
        let image = |id: &str| note(id, &format!("![](inkdrop://file:{id})"));
        let here = Inkdrop::new(vec![image("here")], any_png);
        assert_eq!(write_all(&rt, &here.scan(&rt)), 1);
        let trashed = with(image("trashed"), json!({"bookId": "trash"}));
        let notes = ["lost", "here", "lost2", "good", "later", "lost3"].map(image);
        let notes = [vec![trashed], notes.into()].concat();
        let server = Inkdrop::new(notes, |id: &str| match id {
            "good" | "later" => any_png(id),
            _ => missing(id),
        });
        let id = server.scan(&rt).scan_id;
        let o = WriteOptions {
            include_trashed: true,
            ..options()
        };
        let write = |i| rt.imports().write_one(id, i, &o, vec![]).unwrap();
        assert_eq!(created(write(0)).1, ["Image not found: file:lost"]);
        assert_eq!(server.asked(), ["lost", "lost2", "good"]);
        assert!(matches!(write(1), Written::AlreadyImported));
        assert_eq!(created(write(2)).1, ["Image not found: file:lost2"]);
        assert!(created(write(3)).1.is_empty());
        assert!(server.asked().is_empty(), "known from the first note");
        assert!(created(write(4)).1.is_empty());
        // Nothing comes after the last one but the trash, and not everybody imports that.
        assert_eq!(created(write(5)).1, ["Image not found: file:lost3"]);
        assert_eq!(server.asked(), ["later", "lost3", "later"]);
        assert_eq!(created(write(6)).1, ["Image not found: file:trashed"]);
        assert_eq!(server.asked(), ["trashed", "later"]);
    }

    /// Inkdrop fails for a moment: only the files asked for in it are lost, unless they get
    /// another turn once one comes.
    #[test]
    fn a_short_failure_costs_no_image() {
        let d = dir();
        let rt = open(d.path());
        let failures = Arc::new(AtomicUsize::new(8)); // two for each file
        let server = Inkdrop::new(one_each(12), move |id: &str| {
            let fails = |n: usize| n.checked_sub(1);
            match failures.fetch_update(Ordering::SeqCst, Ordering::SeqCst, fails) {
                Ok(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                Err(_) => any_png(id),
            }
        });
        let id = server.scan(&rt).scan_id;
        // The first one through `fetch_image`, as the apps do it.
        assert!(rt.imports().fetch_image(id, 0, 0).unwrap().is_none());
        for i in 0..12 {
            let (_, issues) = created(write(&rt, id, i).unwrap());
            assert!(issues.is_empty(), "{i}: {issues:?}");
        }
        assert_eq!(images(d.path()), 12);
    }

    /// One file that never comes is still listed, and doesn't cost the others theirs.
    #[test]
    fn a_broken_file_is_asked_for_again_once_and_listed() {
        let d = dir();
        let rt = open(d.path());
        let server = Inkdrop::new(one_each(3), |id: &str| match id {
            "0" => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            _ => any_png(id),
        });
        let id = server.scan(&rt).scan_id;
        let issues = [0, 1, 2].map(|i| created(write(&rt, id, i).unwrap()).1);
        let lost = "Image not imported: file:0 (Inkdrop can't read it)";
        assert_eq!(issues, [vec![lost.to_string()], vec![], vec![]]);
        assert_eq!(server.asked(), ["0", "0", "1", "0", "0", "2"]);
    }

    /// What Inkdrop does with a file: `(note at hand, requests before this one, file)`.
    type Gives = fn(usize, usize, &str) -> Response;

    fn fails() -> Response {
        StatusCode::INTERNAL_SERVER_ERROR.into_response()
    }

    /// An import as the apps do it: every image first, HEIC made a PNG, then the note. Gives why
    /// it stopped, if it did.
    fn run(rt: &Runtime, server: &Inkdrop, at: &AtomicUsize) -> Option<String> {
        let scan = server.scan(rt);
        let one = |i: u32| {
            at.store(i as usize, Ordering::SeqCst);
            let all = rt.imports().attachments(scan.scan_id, i)?.len() as u32;
            let get = |n| rt.imports().fetch_image(scan.scan_id, i, n);
            let photo = |bytes: Option<Vec<u8>>| bytes.map(|_| png("converted"));
            let files = (0..all).map(|n| Ok(photo(get(n)?)));
            let files = files.collect::<waymark_core::Result<Vec<_>>>()?;
            rt.imports().write_one(scan.scan_id, i, &options(), files)
        };
        let stopped = (0..scan.count).find_map(|i| one(i).err());
        rt.imports().drop_scan(scan.scan_id);
        stopped.map(|e| e.to_string())
    }

    /// The notes that show a picture Inkdrop has and they haven't.
    fn without(rt: &Runtime) -> Vec<String> {
        (bodies(rt).into_iter())
            .filter(|(_, body)| body.contains("inkdrop://"))
            .map(|(title, _)| title)
            .collect()
    }

    /// An imported note never gets its images later. So no note is made without its picture
    /// because Inkdrop stopped giving any, and one that is only broken itself stops nothing.
    #[test]
    fn inkdrop_that_stopped_and_a_file_that_is_broken() {
        let logo = |n: usize| {
            let mut all = one_each(n);
            for note in &mut all {
                let body = note["body"].as_str().unwrap();
                note["body"] = json!(format!("![](inkdrop://file:logo) {body}"));
            }
            all
        };
        let links: String = (0..16)
            .map(|n| format!("![](inkdrop://file:{n})"))
            .collect();
        let one = vec![note("00", &links)];
        const NONE: &[&str] = &[];
        // Name, notes, what Inkdrop does; the notes made when it stops, and those without a
        // picture then.
        type Case = (
            &'static str,
            Vec<Value>,
            Gives,
            Option<usize>,
            &'static [&'static str],
        );
        let stopped: Gives = |at, _, id| if at < 5 { any_png(id) } else { fails() };
        let late: Gives = |at, _, id| if at < 18 { any_png(id) } else { fails() };
        let far: Gives = |_, _, id| match id {
            "0" | "9" | "19" => fails(),
            _ => any_png(id),
        };
        let nine: Gives = |_, _, id| match id.parse() {
            Ok(0..=8 | 10) => fails(),
            _ => any_png(id),
        };
        let cases: [Case; 20] = [
            (
                "never gives any",
                one_each(20),
                |_, _, _| fails(),
                Some(0),
                NONE,
            ),
            (
                "never gives any of a few",
                one_each(3),
                |_, _, _| fails(),
                Some(0),
                NONE,
            ),
            (
                "has none of a few",
                one_each(3),
                |_, _, id| missing(id),
                None,
                &["00", "01", "02"],
            ),
            ("stops", one_each(20), stopped, Some(5), NONE),
            ("stops, a logo", logo(20), stopped, Some(5), NONE),
            ("stops near the end", one_each(20), late, Some(18), NONE),
            ("stops near the end, a logo", logo(20), late, Some(18), NONE),
            (
                "loses all, a logo",
                logo(20),
                |at, _, id| if at < 5 { any_png(id) } else { missing(id) },
                Some(5),
                NONE,
            ),
            (
                "loses all near the end",
                one_each(20),
                |at, _, id| if at < 18 { any_png(id) } else { missing(id) },
                Some(18),
                NONE,
            ),
            (
                "stops within a note",
                one,
                |_, before, id| if before < 1 { any_png(id) } else { fails() },
                Some(0),
                NONE,
            ),
            (
                "a broken one here and there",
                one_each(20),
                far,
                None,
                &["00", "09", "19"],
            ),
            ("the same, a logo", logo(20), far, None, &["00", "09", "19"]),
            (
                "one it doesn't have here and there",
                one_each(20),
                |_, _, id| {
                    if matches!(id, "0" | "9" | "19") {
                        missing(id)
                    } else {
                        any_png(id)
                    }
                },
                None,
                &["00", "09", "19"],
            ),
            (
                "nine broken, a good one, a broken one",
                one_each(11),
                nine,
                None,
                &["00", "01", "02", "03", "04", "05", "06", "07", "08", "10"],
            ),
            (
                "the same, a logo",
                logo(11),
                nine,
                None,
                &["00", "01", "02", "03", "04", "05", "06", "07", "08", "10"],
            ),
            (
                "a photo, then a broken one",
                one_each(2),
                |_, _, id| {
                    if id == "0" {
                        attached("p.heic", &heic())
                    } else {
                        fails()
                    }
                },
                None,
                &["01"],
            ),
            (
                "photos, then stops",
                one_each(20),
                |at, _, _| {
                    if at < 5 {
                        attached("p.heic", &heic())
                    } else {
                        fails()
                    }
                },
                Some(5),
                NONE,
            ),
            (
                "a broken one, then a photo",
                one_each(2),
                |_, _, id| {
                    if id == "1" {
                        attached("p.heic", &heic())
                    } else {
                        fails()
                    }
                },
                None,
                &["00"],
            ),
            (
                "fails for a moment",
                one_each(20),
                |_, before, id| {
                    if (5..13).contains(&before) {
                        fails()
                    } else {
                        any_png(id)
                    }
                },
                None,
                NONE,
            ),
            (
                "fails for a moment at the last note",
                logo(6),
                |_, before, id| {
                    if (6..8).contains(&before) {
                        fails()
                    } else {
                        any_png(id)
                    }
                },
                None,
                NONE,
            ),
        ];
        let mut wrong = vec![];
        for (name, notes, gives, stops_at, lost) in cases {
            let d = dir();
            let rt = open(d.path());
            let all = notes.len();
            let (at, before) = (Arc::new(AtomicUsize::new(0)), AtomicUsize::new(0));
            let (now, before) = (at.clone(), Arc::new(before));
            let server = Inkdrop::new(notes, move |id: &str| {
                let before = before.fetch_add(1, Ordering::SeqCst);
                gives(now.load(Ordering::SeqCst), before, id)
            });
            let why = run(&rt, &server, &at);
            let got = (why.is_some(), count(&rt), without(&rt));
            let lost: Vec<_> = lost.iter().map(|n| n.to_string()).collect();
            if got != (stops_at.is_some(), stops_at.unwrap_or(all), lost) {
                wrong.push(format!("{name}: {why:?}, {} notes, {:?}", got.1, got.2));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Every stop gets the import further, sooner or later, and a repair between two of them
    /// gives every note its picture.
    #[test]
    fn importing_again_goes_on() {
        let with_logo = |n: usize| {
            let link = |n| format!("![](inkdrop://file:logo) ![](inkdrop://file:{n})");
            (0..n)
                .map(|n| note(&format!("{n:02}"), &link(n)))
                .collect::<Vec<_>>()
        };
        // Where each import breaks; the last one doesn't. The files of the first stop don't count
        // in the second, but Inkdrop stopped again.
        for breaks in [
            vec![5, 99],
            vec![0, 5, 99],
            vec![0, 5, 7, 99],
            vec![5, 18, 99],
        ] {
            let d = dir();
            let rt = open(d.path());
            let (at, broken) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            let (now, from) = (at.clone(), broken.clone());
            let server = Inkdrop::new(with_logo(20), move |id: &str| {
                match now.load(Ordering::SeqCst) < from.load(Ordering::SeqCst) {
                    true => any_png(id),
                    false => fails(),
                }
            });
            for &n in &breaks {
                broken.store(n, Ordering::SeqCst);
                assert_eq!(run(&rt, &server, &at).is_some(), n < 20, "{breaks:?} {n}");
                assert_eq!(
                    (count(&rt), without(&rt)),
                    (n.min(20), vec![]),
                    "{breaks:?}"
                );
            }
        }
        // It never gets better: the first image comes, and with the next one Inkdrop fails until
        // it is started again.
        let d = dir();
        let rt = open(d.path());
        let ok = Arc::new(AtomicBool::new(true));
        let is_ok = ok.clone();
        let server = Inkdrop::new(with_logo(12), move |id: &str| match id {
            "logo" if is_ok.load(Ordering::SeqCst) => any_png(id),
            _ => {
                is_ok.store(false, Ordering::SeqCst);
                fails()
            }
        });
        let runs = (1..100).find(|_| {
            ok.store(true, Ordering::SeqCst);
            run(&rt, &server, &AtomicUsize::new(0)).is_none()
        });
        assert!(
            runs.is_some_and(|n| n < 30),
            "{runs:?}, {} notes",
            count(&rt)
        );
        assert_eq!(count(&rt), 12);
    }

    /// Nine that are lost, one that came, one more that is lost: not ten in a row, also when the
    /// one between them is known from a note before.
    #[test]
    fn one_that_came_is_between_those_in_a_row() {
        // The second is only for the app to convert, but Inkdrop did give it.
        for good in [super::png("9"), heic()] {
            let d = dir();
            let rt = open(d.path());
            let server = Inkdrop::new(one_each(11), move |id: &str| match id {
                "9" => attached("9", &good),
                _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            });
            let id = server.scan(&rt).scan_id;
            for i in 0..11 {
                created(write(&rt, id, i).unwrap());
            }
            assert_eq!(count(&rt), 11);
        }
    }

    #[test]
    fn an_image_that_comes_starts_the_count_anew() {
        let d = dir();
        let rt = open(d.path());
        let links = |n: std::ops::Range<usize>| -> String {
            n.map(|n| format!("![](inkdrop://file:{n})")).collect()
        };
        let server = Inkdrop::new(vec![note("a", &links(0..19))], |id: &str| match id {
            "9" => any_png(id),
            _ => missing(id),
        });
        let (_, issues) = created(write(&rt, server.scan(&rt).scan_id, 0).unwrap());
        assert_eq!(issues.len(), 18);
    }

    /// The app starts from the top after a stop. A note with ten lost images of its own must
    /// not stop every import there.
    #[test]
    fn a_new_import_gets_past_the_ten() {
        let d = dir();
        let rt = open(d.path());
        let links: String = (0..25)
            .map(|n| format!("![](inkdrop://file:{n})"))
            .collect();
        let notes = || vec![note("a", &links)];
        let server = Inkdrop::new(notes(), |_: &str| fails());
        for _ in 0..2 {
            let id = server.scan(&rt).scan_id;
            assert_eq!(write(&rt, id, 0).unwrap_err().to_string(), ten("a"));
            rt.imports().drop_scan(id);
        }
        assert_eq!(count(&rt), 0);
        // Asked for again each time: Inkdrop may have found them meanwhile.
        assert_eq!(server.asked().len(), 2 * (10 + 20));
        let better = Inkdrop::new(notes(), |id: &str| match id {
            "0" => any_png(id),
            _ => missing(id),
        });
        let (made, issues) = created(write(&rt, better.scan(&rt).scan_id, 0).unwrap());
        assert_eq!(issues.len(), 24);
        assert!(body(&rt, &made).starts_with("![](wm-img://"));
    }

    #[test]
    fn the_vault_is_free_while_an_image_is_fetched() {
        const SOON: Duration = Duration::from_secs(5);
        let d = dir();
        let rt = open(d.path());
        let ((tell, asked), (go_on, wait)) = (mpsc::channel(), mpsc::channel::<()>());
        let wait = Arc::new(Mutex::new(wait));
        let server = Inkdrop::new(vec![note("a", "![](inkdrop://file:a)")], move |id: &str| {
            tell.send(()).unwrap();
            let _ = wait.lock().unwrap().recv();
            any_png(id)
        });
        let id = server.scan(&rt).scan_id;
        let r = rt.clone();
        let fetch = std::thread::spawn(move || r.imports().fetch_image(id, 0, 0).unwrap());
        let asked = asked.recv_timeout(SOON);
        let (vault, (tell, free)) = (rt.vault(), mpsc::channel());
        std::thread::spawn(move || tell.send(vault.lock().unwrap().notebooks().len()));
        let free = free.recv_timeout(SOON);
        let _ = go_on.send(());
        assert_eq!(fetch.join().unwrap(), None);
        assert!(asked.is_ok(), "the image was never asked for");
        assert!(free.is_ok(), "the vault waited for the image");
    }

    /// What is refused leaves nothing open, and says so in words meant for a person.
    #[test]
    fn a_refused_connection_says_why() {
        let d = dir();
        let rt = open(d.path());
        let server = Inkdrop::new(vec![], missing);
        let says = |address: &str, password: &str| {
            let r = rt.imports().scan_inkdrop(address, "mia", password);
            r.unwrap_err().to_string()
        };
        assert_eq!(
            says("http://example.com", "secret"),
            "invalid: The address must be on this computer, like http://localhost:19840"
        );
        let wrong = "invalid: Username or password is wrong";
        assert_eq!(says(&server.url, "Secret"), wrong);
    }

    #[test]
    fn an_import_syncs_once() {
        let (a, b, shared) = (dir(), dir(), dir());
        let folder = shared.path().to_str().unwrap();
        let (ra, rb) = (open(a.path()), open(b.path()));
        let on_hold = json!({"status": "onHold", "bookId": "book:plans"});
        let server = Inkdrop::new(
            vec![
                with(note("a", "![](inkdrop://file:a)"), on_hold),
                note("b", "two"),
            ],
            any_png,
        );
        assert_eq!(write_all(&ra, &server.scan(&ra)), 2);
        ra.sync_setup(folder, "correct horse").unwrap();
        ra.sync_now().unwrap();
        rb.sync_unlock(folder, "correct horse").unwrap();
        rb.sync_now().unwrap();
        assert_eq!(bodies(&rb), bodies(&ra));
        assert!(bodies(&rb)[0].1.starts_with("![](wm-img://"));
        assert_eq!(images(b.path()), 1);
        {
            let vault = rb.vault();
            let v = vault.lock().unwrap();
            let all = v.list_notes(&NoteFilter::default()).unwrap();
            let note = &all.iter().find(|s| s.meta.title == "a").unwrap().meta;
            assert_eq!(note.source.as_deref(), Some("inkdrop:note:a"));
            assert_eq!(note.status, Some(Status::OnHold));
            assert_eq!(note.created_at, 1_546_300_800_000);
            assert_eq!(note.updated_at, 1_546_387_200_000);
            assert_eq!(
                names(&v.notebooks()),
                ["From Notes", "From Notes/Work", "From Notes/Work/Plans"]
            );
        }
        server.asked();
        let there = server.scan(&rb);
        let p = rb.imports().preview(there.scan_id).unwrap();
        assert_eq!((p.notes, p.already_imported), (2, 2));
        assert_eq!(write_all(&rb, &there), 0);
        assert!(server.asked().is_empty());
        assert_eq!(count(&rb), 2);
    }
}

/// A picture of a note that is here would be converted for nothing.
#[test]
fn a_note_that_is_here_names_no_file() {
    let (d, f) = (dir(), dir());
    let rt = open(d.path());
    note(f.path(), "a");
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    created(write(&rt, id, 0).unwrap());
    rt.imports().drop_scan(id);
    fs::write(f.path().join("b.md"), "the same ![](a.png)").unwrap();
    let id = rt.imports().scan_folder(f.path()).unwrap().scan_id;
    let all = [0, 1].map(|i| rt.imports().attachments(id, i).unwrap());
    let png = f.path().canonicalize().unwrap().join("a.png");
    assert_eq!(all, [[(None, true)], [(Some(png), true)]]);
}
