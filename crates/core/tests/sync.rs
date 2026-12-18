use std::path::Path;
use waymark_core::crypto::{KdfParams, Key, VaultFile};
use waymark_core::*;

fn key() -> Key {
    VaultFile::create("pw", KdfParams { m_kib: 64, t: 1, p: 1 }).1
}
fn ins(at: usize, s: &str) -> Vec<TextChange> {
    vec![TextChange { from: at, to: at, insert: s.into() }]
}
fn titles(v: &Vault) -> Vec<String> {
    let mut t: Vec<String> = v.list_notes(&NoteFilter::default()).unwrap().into_iter().map(|s| s.meta.title).collect();
    t.sort();
    t
}
fn files(dir: &Path) -> usize {
    walk(dir).len()
}
fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(walk(&p)) } else if p.extension().is_some_and(|x| x == "bin") { out.push(p) }
    }
    out
}

struct Two { _d: Vec<tempfile::TempDir>, folder: Folder, key: Key, a: Vault, b: Vault }
fn two() -> Two {
    let d: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let (a, b) = (Vault::open(d[0].path()).unwrap(), Vault::open(d[1].path()).unwrap());
    Two { folder: Folder::new(d[2].path()), key: key(), a, b, _d: d }
}

#[test]
fn notes_notebooks_and_tags_reach_the_other_device() {
    let mut t = two();
    let nb = t.a.create_notebook("Work", None).unwrap();
    let id = t.a.create_note(Some(&nb)).unwrap().id;
    t.a.set_title(&id, "Plan").unwrap();
    t.a.apply_edit(&id, &ins(0, "hello 😀")).unwrap();
    t.a.update_meta(&id, &MetaPatch { tags: Some(vec!["rust".into()]), ..Default::default() }).unwrap();
    let sent = t.a.sync(&t.folder, &t.key, "A").unwrap();
    assert_eq!(sent.sent, 1, "one change file per round");
    let got = t.b.sync(&t.folder, &t.key, "B").unwrap();
    assert!(got.received >= 1);
    assert_eq!(t.b.note(&id).unwrap().1, "hello 😀");
    assert_eq!(t.b.notebooks()[0].name, "Work");
    assert_eq!(t.b.tags()[0].name, "rust");
    assert_eq!(t.b.search("hello tag:rust book:work").unwrap().len(), 1);
}

#[test]
fn concurrent_edits_to_one_note_merge() {
    let mut t = two();
    let id = t.a.create_note(None).unwrap().id;
    t.a.apply_edit(&id, &ins(0, "middle")).unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    t.b.sync(&t.folder, &t.key, "B").unwrap();
    t.a.apply_edit(&id, &ins(0, "start ")).unwrap(); // both edit before either syncs again
    t.b.apply_edit(&id, &ins(6, " end")).unwrap();
    for _ in 0..2 {
        t.a.sync(&t.folder, &t.key, "A").unwrap();
        t.b.sync(&t.folder, &t.key, "B").unwrap();
    }
    assert_eq!(t.a.note(&id).unwrap().1, "start middle end");
    assert_eq!(t.b.note(&id).unwrap().1, "start middle end");
}

#[test]
fn purged_note_is_not_resurrected() {
    let mut t = two();
    let id = t.a.create_note(None).unwrap().id;
    t.a.set_title(&id, "doomed").unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    t.b.sync(&t.folder, &t.key, "B").unwrap();
    t.b.set_title(&id, "doomed but edited").unwrap(); // B keeps editing an old copy
    t.a.trash_note(&id).unwrap();
    t.a.empty_trash().unwrap();
    for _ in 0..2 {
        t.a.sync(&t.folder, &t.key, "A").unwrap();
        t.b.sync(&t.folder, &t.key, "B").unwrap();
    }
    assert!(titles(&t.a).is_empty(), "A: {:?}", titles(&t.a));
    assert!(titles(&t.b).is_empty(), "B: {:?}", titles(&t.b));
}

#[test]
fn tampered_change_file_is_skipped_not_fatal() {
    let mut t = two();
    let id = t.a.create_note(None).unwrap().id;
    t.a.set_title(&id, "x").unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    let f = walk(t.folder.root())[0].clone();
    let good = std::fs::read(&f).unwrap();
    let mut bad = good.clone();
    *bad.last_mut().unwrap() ^= 1;
    std::fs::write(&f, &bad).unwrap();
    let r = t.b.sync(&t.folder, &t.key, "B").unwrap();
    assert_eq!((r.received, r.skipped), (0, 1));
    assert!(titles(&t.b).is_empty());
    std::fs::write(&f, &good).unwrap(); // e.g. the cloud client finished uploading
    t.b.sync(&t.folder, &t.key, "B").unwrap();
    assert_eq!(titles(&t.b), vec!["x"]);
}

#[test]
fn wrong_key_imports_nothing() {
    let mut t = two();
    let id = t.a.create_note(None).unwrap().id;
    t.a.set_title(&id, "secret").unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    let r = t.b.sync(&t.folder, &key(), "B").unwrap();
    assert_eq!(r.received, 0);
    assert!(titles(&t.b).is_empty());
}

#[test]
fn nothing_changed_writes_no_file() {
    let mut t = two();
    t.a.create_note(None).unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    let n = files(t.folder.root());
    assert_eq!(t.a.sync(&t.folder, &t.key, "A").unwrap().sent, 0);
    assert_eq!(files(t.folder.root()), n);
    t.b.sync(&t.folder, &t.key, "B").unwrap();
    t.b.sync(&t.folder, &t.key, "B").unwrap();
    assert_eq!(t.a.sync(&t.folder, &t.key, "A").unwrap().sent, 0, "received ops are not re-sent");
    assert_eq!(t.b.sync(&t.folder, &t.key, "B").unwrap().sent, 0);
}

#[test]
fn folder_holds_no_plaintext() {
    let mut t = two();
    let id = t.a.create_note(None).unwrap().id;
    t.a.set_title(&id, "PlainTitleMarker").unwrap();
    t.a.apply_edit(&id, &ins(0, "PlainBodyMarker")).unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    for f in walk(t.folder.root()) {
        let b = std::fs::read(&f).unwrap();
        assert!(!b.windows(11).any(|w| w == b"PlainTitleM" || w == b"PlainBodyMa"), "{f:?}");
    }
}
