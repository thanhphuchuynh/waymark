use waymark_core::*;

fn ins(s: &str) -> Vec<TextChange> {
    vec![TextChange {
        from: 0,
        to: 0,
        insert: s.into(),
    }]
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
    let trash = v
        .list_notes(&NoteFilter {
            trashed: true,
            ..Default::default()
        })
        .unwrap();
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
    assert_eq!(
        v.list_notes(&NoteFilter {
            notebook_id: Some(work),
            ..Default::default()
        })
        .unwrap()
        .len(),
        1
    );
}

#[test]
fn tags_are_normalized() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    let m = v
        .update_meta(
            &n.id,
            &MetaPatch {
                tags: Some(vec![" Rust".into(), "rust".into()]),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(m.tags, vec!["rust"]);
    assert!(v.tags().iter().any(|t| t.name == "rust"));
}

#[test]
fn unknown_notebook_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    let r = v.update_meta(
        &n.id,
        &MetaPatch {
            notebook_id: Some(Some("0@1".into())),
            ..Default::default()
        },
    );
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
    assert!(
        v.list_notes(&NoteFilter {
            trashed: true,
            ..Default::default()
        })
        .unwrap()
        .is_empty()
    );
}

#[test]
fn title_is_searchable() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    v.set_title(&n.id, "Sync protocol").unwrap();
    assert_eq!(
        v.search("title:sync").unwrap()[0].meta.title,
        "Sync protocol"
    );
}

fn live(v: &Vault) -> Vec<String> {
    v.list_notes(&NoteFilter::default())
        .unwrap()
        .into_iter()
        .map(|s| s.meta.id)
        .collect()
}

#[test]
fn note_on_disk_but_missing_from_index_reappears() {
    // Crash after the snapshot was written but before the index row: the note must not vanish.
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = {
        let mut v = Vault::open(dir.path()).unwrap();
        (
            v.create_note(None).unwrap().id,
            v.create_note(None).unwrap().id,
        )
    };
    Index::open(&dir.path().join("index.sqlite"))
        .unwrap()
        .remove(&b)
        .unwrap();
    let v = Vault::open(dir.path()).unwrap();
    let mut ids = live(&v);
    ids.sort();
    assert_eq!(ids, vec![a, b]);
}

#[test]
fn index_row_without_a_file_is_dropped() {
    // Crash during Empty Trash after the file was deleted: no ghost row that errors when opened.
    let dir = tempfile::tempdir().unwrap();
    let id = Vault::open(dir.path())
        .unwrap()
        .create_note(None)
        .unwrap()
        .id;
    std::fs::remove_file(dir.path().join("notes").join(format!("{id}.loro"))).unwrap();
    assert!(live(&Vault::open(dir.path()).unwrap()).is_empty());
}

#[test]
fn edit_written_but_not_indexed_is_reindexed() {
    // Crash between snapshot write and index update leaves the note marked dirty with a stale row.
    let dir = tempfile::tempdir().unwrap();
    let meta = {
        let mut v = Vault::open(dir.path()).unwrap();
        let m = v.create_note(None).unwrap();
        v.set_title(&m.id, "fresh title").unwrap()
    };
    let ix = Index::open(&dir.path().join("index.sqlite")).unwrap();
    ix.upsert(
        &NoteMeta {
            title: "stale".into(),
            ..meta.clone()
        },
        "",
        "",
        "",
    )
    .unwrap();
    ix.mark_dirty(&meta.id).unwrap();
    drop(ix);
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.search("fresh").unwrap().len(), 1);
    assert!(v.search("stale").unwrap().is_empty());
}

#[test]
fn edits_reach_disk_on_flush_even_without_drop() {
    // At app exit the vault is flushed explicitly; destructors may never run.
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("typed just before quit")).unwrap();
    v.set_title(&id, "Last").unwrap();
    v.flush().unwrap();
    std::mem::forget(v);
    let mut v = Vault::open(dir.path()).unwrap();
    let (meta, body) = v.note(&id).unwrap();
    assert_eq!(
        (meta.title.as_str(), body.as_str()),
        ("Last", "typed just before quit")
    );
}

#[test]
fn lists_and_search_see_edits_not_yet_flushed() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, "Renamed").unwrap();
    v.apply_edit(&id, &ins("zebra")).unwrap();
    assert_eq!(v.search("zebra").unwrap().len(), 1);
    assert_eq!(
        v.list_notes(&NoteFilter::default()).unwrap()[0].meta.title,
        "Renamed"
    );
}

#[test]
fn crash_before_flush_leaves_index_matching_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("never written")).unwrap();
    std::mem::forget(v); // crash: no flush, no destructor
    let v = Vault::open(dir.path()).unwrap();
    assert!(v.search("written").unwrap().is_empty());
    assert_eq!(live(&v), vec![id]);
}

#[test]
fn edit_typed_against_an_older_version_lands_where_it_was_typed() {
    // The editor showed "hello"; meanwhile sync merged "X" at the start. The editor's next
    // keystrokes use offsets into "hello" and must not be shifted onto the wrong characters.
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    let (_, base) = v.apply_edit_at(&id, &ins("hello"), None).unwrap();
    v.apply_edit(&id, &ins("X")).unwrap(); // stands in for a change imported by sync
    let at = |i: usize, s: &str| {
        vec![TextChange {
            from: i,
            to: i,
            insert: s.into(),
        }]
    };
    let (_, v1) = v.apply_edit_at(&id, &at(5, " world"), Some(&base)).unwrap();
    let (_, _) = v.apply_edit_at(&id, &at(11, "!"), Some(&v1)).unwrap(); // editor text: "hello world"
    assert_eq!(v.note(&id).unwrap().1, "Xhello world!");
    let (body, version) = v.note_with_version(&id).unwrap();
    assert_eq!(body, "Xhello world!");
    v.apply_edit_at(&id, &at(13, "?"), Some(&version)).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "Xhello world!?");
}

#[test]
fn notes_that_cannot_be_read_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut v = Vault::open(dir.path()).unwrap();
        v.create_note(None).unwrap().id
    };
    std::fs::write(dir.path().join("notes/0198-broken.loro"), b"garbage").unwrap();
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.unreadable(), &["0198-broken".to_string()]);
    let _ = id;
}

#[test]
fn same_name_notebooks_merge_keeping_the_older() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let old = v.create_notebook("Work", None).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let new = v.create_notebook("work", None).unwrap();
    let home = v.create_notebook("Home", None).unwrap();
    let nested = v.create_notebook("Work", Some(&home)).unwrap(); // other level: kept
    let sub = v.create_notebook("Sub", Some(&new)).unwrap();
    let a = v.create_note(Some(&old)).unwrap().id;
    let b = v.create_note(Some(&new)).unwrap().id;
    let t = v.create_note(Some(&new)).unwrap().id;
    v.trash_note(&t).unwrap();

    assert_eq!(v.merge_same_name_notebooks().unwrap(), 1);
    let books = v.notebooks();
    let mut names: Vec<&str> = books.iter().map(|b| b.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Home", "Work"]);
    let work = books
        .iter()
        .find(|b| b.id == old)
        .expect("the older one stays");
    assert_eq!(work.children[0].id, sub, "sub-notebooks move along");
    let home_book = books.iter().find(|b| b.id == home).unwrap();
    assert_eq!(home_book.children[0].id, nested);
    for id in [&a, &b, &t] {
        assert_eq!(
            v.note(id).unwrap().0.notebook_id.as_deref(),
            Some(old.as_str())
        );
    }
    assert_eq!(v.merge_same_name_notebooks().unwrap(), 0);
}

fn imported(source: &str) -> NewNote {
    NewNote {
        source: Some(source.into()),
        ..Default::default()
    }
}

#[test]
fn complete_note_is_one_save_with_given_fields() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut v = Vault::open(dir.path()).unwrap();
        v.create_complete_note(&NewNote {
            title: "Groceries".into(),
            body: "- [ ] milk".into(),
            tags: vec!["Home".into(), "home".into()],
            status: Some(Status::Active),
            pinned: true,
            created_at: Some(1_600_000_000_000),
            updated_at: Some(1_600_000_500_000),
            commit_message: Some("import:applenotes".into()),
            ..imported("applenotes:A1")
        })
        .unwrap()
        .id
    };
    let mut v = Vault::open(dir.path()).unwrap();
    let (m, body) = v.note(&id).unwrap();
    assert_eq!(body, "- [ ] milk");
    assert_eq!(
        m,
        NoteMeta {
            id: id.clone(),
            title: "Groceries".into(),
            notebook_id: None,
            tags: vec!["home".into()],
            status: Some(Status::Active),
            pinned: true,
            trashed: false,
            created_at: 1_600_000_000_000,
            updated_at: 1_600_000_500_000,
            agent: false,
            source: Some("applenotes:A1".into()),
        }
    );
    assert_eq!(v.list_notes(&NoteFilter::default()).unwrap()[0].meta, m);
    assert_eq!(v.tags()[0].name, "home");

    let bytes = Store::open(dir.path()).unwrap().read_note(&id).unwrap();
    let doc = loro::LoroDoc::from_snapshot(&bytes).unwrap();
    assert_eq!(doc.len_changes(), 1);
    let head = doc.oplog_frontiers().iter().next().unwrap();
    assert_eq!(doc.get_change(head).unwrap().message(), "import:applenotes");
}

#[test]
fn imported_source_survives_empty_trash() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let m = v
        .create_complete_note(&NewNote {
            trashed: true,
            ..imported("applenotes:A1")
        })
        .unwrap();
    assert!(m.trashed);
    assert_eq!(v.empty_trash().unwrap(), 1);
    drop(v);
    let v = Vault::open(dir.path()).unwrap();
    assert!(v.was_imported("applenotes:A1"));
    assert!(!v.was_imported("applenotes:B2"));
    assert_eq!(
        v.imported_sources().into_iter().collect::<Vec<_>>(),
        ["applenotes:A1"]
    );
}

#[test]
fn unknown_notebook_is_refused_for_a_complete_note() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let r = v.create_complete_note(&NewNote {
        notebook_id: Some("nope".into()),
        tags: vec!["home".into()],
        ..imported("applenotes:A1")
    });
    assert!(matches!(r, Err(Error::Invalid(_))));
    assert!(
        Store::open(dir.path())
            .unwrap()
            .note_ids()
            .unwrap()
            .is_empty()
    );
    assert!(!v.was_imported("applenotes:A1"));
    assert!(v.tags().is_empty());
}

fn image_text(s: &str) -> MediaText {
    MediaText::Image {
        lines: vec![TextLine {
            text: s.into(),
            x: 0.1,
            y: 0.2,
            w: 0.3,
            h: 0.05,
        }],
    }
}

#[test]
fn media_text_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let hash = "a".repeat(64);
    let spoken = MediaText::Transcript {
        language: "en-US".into(),
        text: "😀 hi".into(),
        words: vec![Word {
            start_ms: 0,
            end_ms: 400,
            from: 3,
            to: 5,
        }],
    };
    let id = {
        let mut v = Vault::open(dir.path()).unwrap();
        let id = v.create_note(None).unwrap().id;
        assert_eq!(v.media_text(&id, &hash).unwrap(), None);
        v.set_media_text(&id, &hash, &spoken).unwrap();
        id
    };
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.media_text(&id, &hash).unwrap(), Some(spoken));
}

#[test]
fn media_text_keeps_updated_at() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let old = v.create_note(None).unwrap().id;
    std::thread::sleep(std::time::Duration::from_millis(5));
    v.create_note(None).unwrap();
    let before = v.list_notes(&NoteFilter::default()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    v.set_media_text(&old, &"a".repeat(64), &image_text("x"))
        .unwrap();
    let after = v.list_notes(&NoteFilter::default()).unwrap();
    let key = |l: &[NoteSummary]| {
        l.iter()
            .map(|s| (s.meta.id.clone(), s.meta.updated_at, s.meta.agent))
            .collect::<Vec<_>>()
    };
    assert_eq!(key(&before), key(&after));
}

#[test]
fn same_value_is_not_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    let hash = "a".repeat(64);
    v.set_media_text(&id, &hash, &image_text("x")).unwrap();
    let version = v.note_with_version(&id).unwrap().1;
    v.set_media_text(&id, &hash, &image_text("x")).unwrap();
    assert_eq!(v.note_with_version(&id).unwrap().1, version);
}

#[test]
fn media_missing_lists_unrecognised_references() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    let (img, audio, done) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    let body = format!(
        "![x](wm-img://{img})\n![r](wm-audio://{audio})\n![y](wm-img://{done})\n![x](wm-img://{img})"
    );
    v.apply_edit(&id, &ins(&body)).unwrap();
    v.set_media_text(&id, &done, &image_text("x")).unwrap();
    let trashed = v.create_note(None).unwrap().id;
    v.apply_edit(&trashed, &ins(&format!("![x](wm-img://{img})")))
        .unwrap();
    v.trash_note(&trashed).unwrap();
    let missing = |hash, kind| MissingMedia {
        note_id: id.clone(),
        hash,
        kind,
    };
    let mut got = v.missing_media_text().unwrap();
    got.sort_by(|a, b| a.hash.cmp(&b.hash));
    assert_eq!(
        got,
        [
            missing(img, MediaKind::Image),
            missing(audio, MediaKind::Audio)
        ]
    );
}
