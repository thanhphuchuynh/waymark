use waymark_core::*;

fn ins(s: &str) -> Vec<TextChange> {
    vec![TextChange { from: 0, to: 0, insert: s.into() }]
}

#[test]
fn note_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut v = Vault::open(dir.path()).unwrap();
        let m = v.create_note(None).unwrap();
        v.apply_edit(&m.id, &ins("# Hi 😀")).unwrap();
        m.id
    };
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "# Hi 😀");
}

#[test]
fn deleting_index_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut v = Vault::open(dir.path()).unwrap();
        let m = v.create_note(None).unwrap();
        v.apply_edit(&m.id, &ins("findme")).unwrap();
    }
    std::fs::remove_file(dir.path().join("index.sqlite")).unwrap();
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.search("findme").unwrap().len(), 1);
}

#[test]
fn corrupt_index_is_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut v = Vault::open(dir.path()).unwrap();
        let m = v.create_note(None).unwrap();
        v.apply_edit(&m.id, &ins("findme")).unwrap();
    }
    std::fs::write(dir.path().join("index.sqlite"), b"not a database").unwrap();
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.search("findme").unwrap().len(), 1);
}

#[test]
fn deleting_notebook_trashes_notes_in_subtree() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let sub = v.create_notebook("waymark", Some(&work)).unwrap();
    let n = v.create_note(Some(&sub)).unwrap();
    v.delete_notebook(&work).unwrap();
    let trash = v.list_notes(&NoteFilter { trashed: true, ..Default::default() }).unwrap();
    assert_eq!(trash[0].meta.id, n.id);
    v.restore_note(&n.id).unwrap();
    assert_eq!(v.note(&n.id).unwrap().0.notebook_id, None);
}

#[test]
fn book_qualifier_includes_sub_notebooks() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let sub = v.create_notebook("waymark", Some(&work)).unwrap();
    let n = v.create_note(Some(&sub)).unwrap();
    v.apply_edit(&n.id, &ins("loro")).unwrap();
    assert_eq!(v.search("loro book:work").unwrap().len(), 1);
    assert_eq!(v.search("loro book:personal").unwrap().len(), 0);
    assert_eq!(v.list_notes(&NoteFilter { notebook_id: Some(work), ..Default::default() }).unwrap().len(), 1);
}

#[test]
fn tags_are_normalized() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    let m = v.update_meta(&n.id, &MetaPatch { tags: Some(vec![" Rust".into(), "rust".into()]), ..Default::default() }).unwrap();
    assert_eq!(m.tags, vec!["rust"]);
    assert!(v.tags().iter().any(|t| t.name == "rust"));
}

#[test]
fn unknown_notebook_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    let r = v.update_meta(&n.id, &MetaPatch { notebook_id: Some(Some("0@1".into())), ..Default::default() });
    assert!(matches!(r, Err(Error::Invalid(_))));
}

#[test]
fn empty_trash_deletes_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    v.trash_note(&n.id).unwrap();
    assert_eq!(v.empty_trash().unwrap(), 1);
    assert!(v.note(&n.id).is_err());
    assert!(v.list_notes(&NoteFilter { trashed: true, ..Default::default() }).unwrap().is_empty());
}

#[test]
fn title_is_searchable() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    v.set_title(&n.id, "Sync protocol").unwrap();
    assert_eq!(v.search("title:sync").unwrap()[0].meta.title, "Sync protocol");
}
