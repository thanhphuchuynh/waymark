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
fn empty_trash_goes_on_after_a_note_that_cannot_be_removed() {
    let trash = NoteFilter {
        trashed: true,
        ..Default::default()
    };
    for stuck in 0..3 {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        let ids = [(); 3].map(|_| v.create_note(None).unwrap().id);
        for id in &ids {
            v.trash_note(id).unwrap();
        }
        let file = |id: &str| dir.path().join(format!("notes/{id}.loro"));
        // A folder in its place can't be deleted as a file.
        std::fs::remove_file(file(&ids[stuck])).unwrap();
        std::fs::create_dir(file(&ids[stuck])).unwrap();
        match v.empty_trash() {
            Err(Error::Invalid(m)) => assert!(m.starts_with("“Untitled” was deleted"), "{m}"),
            other => panic!("{other:?}"),
        }
        let left = v.list_notes(&trash).unwrap();
        assert_eq!(left.len(), 1, "note {stuck} can't be removed");
        assert_eq!(left[0].meta.id, ids[stuck]);
        assert_eq!(ids.iter().filter(|id| file(id).exists()).count(), 1);
        std::fs::remove_dir(file(&ids[stuck])).unwrap();
        assert_eq!(v.empty_trash().unwrap(), 1);
        assert!(v.list_notes(&trash).unwrap().is_empty());
    }
}

/// Its file couldn't be removed. Restored, it would be deleted at a later sync, with all that was
/// written in it since.
#[test]
fn a_note_deleted_for_good_is_not_restored() {
    let trash = NoteFilter {
        trashed: true,
        ..Default::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.trash_note(&id).unwrap();
    v.flush().unwrap();
    let file = dir.path().join(format!("notes/{id}.loro"));
    let bytes = std::fs::read(&file).unwrap();
    // A folder in its place can't be deleted as a file; then the file is back.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(v.empty_trash().is_err());
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, bytes).unwrap();
    match v.restore_note(&id) {
        Err(Error::Invalid(m)) => assert_eq!(m, "This note was deleted for good on all devices"),
        other => panic!("{other:?}"),
    }
    let left = v.list_notes(&trash).unwrap();
    assert_eq!(left.len(), 1, "it stays in Trash");
    assert!(v.note(&id).unwrap().0.trashed);
    assert_eq!(v.empty_trash().unwrap(), 1);
    assert!(!file.exists());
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
        None,
        None,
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

/// Moving a note, or another change that saves it at once, takes the typing along. If that save
/// fails, the typing still isn't on disk, and `flush` must not say that it is.
#[test]
fn typing_survives_a_save_that_failed() {
    for case in ["move", "trash", "lock"] {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_up_lock("open sesame", None, None).unwrap();
        let work = v.create_notebook("Work", None).unwrap();
        let id = v.create_note(None).unwrap().id;
        v.apply_edit(&id, &ins("typed")).unwrap();
        let blocker = dir.path().join(format!("notes/{id}.loro.tmp"));
        std::fs::create_dir(&blocker).unwrap(); // no save of this note gets through
        let to = MetaPatch {
            notebook_id: Some(Some(work.clone())),
            ..Default::default()
        };
        let failed = match case {
            "move" => v.update_meta(&id, &to).is_err(),
            "trash" => v.trash_note(&id).is_err(),
            _ => v.lock_note(&id).is_err(),
        };
        assert!(failed, "{case}");
        for _ in 0..2 {
            assert!(v.has_unsaved(), "{case}");
            assert!(v.flush().is_err(), "{case}: nothing is saved yet");
        }
        std::fs::remove_dir(&blocker).unwrap();
        v.flush().unwrap();
        std::mem::forget(v); // no save on drop
        let mut v = Vault::open(dir.path()).unwrap();
        let (m, body) = v.note(&id).unwrap();
        assert_eq!(body, "typed", "{case}");
        assert_eq!(m.notebook_id == Some(work), case == "move", "{case}");
        assert_eq!((m.trashed, m.locked), (case == "trash", false), "{case}");
    }
}

/// Nothing is left of a new note that couldn't be saved: it would turn up later, empty.
#[cfg(unix)]
#[test]
fn a_new_note_that_cannot_be_saved_is_not_there() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let mode = |m| {
        let may = std::fs::Permissions::from_mode(m);
        std::fs::set_permissions(dir.path().join("notes"), may).unwrap();
    };
    mode(0o555);
    let made = v.create_note(None);
    mode(0o755);
    assert!(made.is_err() && !v.has_unsaved());
    v.flush().unwrap();
    assert!(live(&v).is_empty());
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
            due: None,
            reminder: None,
            personal_trash: false,
            locked: false,
            template: false,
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

const BERLIN: &str = "Europe/Berlin";

fn vault() -> (tempfile::TempDir, Vault, String) {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    v.set_time_zone(BERLIN).unwrap();
    v.set_now_for_tests(Some(1_000));
    let id = v.create_note(None).unwrap().id;
    (dir, v, id)
}

fn remind(v: &mut Vault, id: &str, at: &str) -> Reminder {
    v.set_reminder(id, at, BERLIN, Repeat::Daily, None)
        .unwrap()
        .reminder
        .unwrap()
}

fn state(dir: &tempfile::TempDir, id: &str) -> Option<ReminderState> {
    let bytes = Store::open(dir.path()).unwrap().read_note(id).unwrap();
    NoteDoc::from_snapshot(&bytes).unwrap().reminder_state()
}

#[test]
fn due_and_reminder_round_trip() {
    let (dir, mut v, id) = vault();
    v.set_due(&id, Some("2027-01-05"), None).unwrap();
    let m = v
        .set_reminder(
            &id,
            "2027-01-04T18:00",
            BERLIN,
            Repeat::Weekly,
            Some("  call  "),
        )
        .unwrap();
    let r = m.reminder.clone().unwrap();
    assert_eq!(
        (r.at.as_str(), r.zone.as_str(), r.repeat, r.from_due),
        ("2027-01-04T18:00", BERLIN, Repeat::Weekly, false)
    );
    assert_eq!(r.message.as_deref(), Some("call"));
    assert_eq!(m.due.as_deref(), Some("2027-01-05"));
    drop(v);
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.note(&id).unwrap().0, m);
    assert_eq!(v.list_notes(&NoteFilter::default()).unwrap()[0].meta, m);
    let m = v.clear_reminder(&id).unwrap();
    assert_eq!(m.reminder, None);
}

#[test]
fn setting_reminder_moves_updated_at() {
    let (_dir, mut v, id) = vault();
    v.set_now_for_tests(Some(2_000));
    let m = v
        .set_reminder(&id, "2027-01-04T18:00", BERLIN, Repeat::None, Some("   "))
        .unwrap();
    assert_eq!(m.updated_at, 2_000);
    assert_eq!(m.reminder.unwrap().message, None);
    v.set_now_for_tests(Some(3_000));
    assert_eq!(v.clear_reminder(&id).unwrap().updated_at, 3_000);
    v.set_now_for_tests(Some(4_000));
    let m = v.set_due(&id, Some("2027-01-05"), None).unwrap();
    assert_eq!(m.updated_at, 4_000);
    v.set_now_for_tests(Some(5_000));
    assert_eq!(v.set_due(&id, None, None).unwrap().updated_at, 5_000);
}

#[test]
fn done_and_snooze_keep_updated_at() {
    let (dir, mut v, id) = vault();
    let r = remind(&mut v, &id, "2027-01-04T18:00");
    v.set_now_for_tests(Some(2_000));
    let other = v.create_note(None).unwrap().id;
    v.set_now_for_tests(Some(3_000));
    let key = occurrence_key(&r.r#gen, "2027-01-04T18:00");
    assert_eq!(v.mark_reminder_done(&id, &key).unwrap().updated_at, 1_000);
    assert_eq!(v.snooze_reminder(&id, 9_000).unwrap().updated_at, 1_000);
    let order: Vec<_> = v
        .list_notes(&NoteFilter::default())
        .unwrap()
        .into_iter()
        .map(|s| s.meta.id)
        .collect();
    assert_eq!(order, [other, id.clone()]);
    let s = state(&dir, &id).unwrap();
    assert_eq!(s.done, [key]);
    assert_eq!(
        s.snooze,
        Some(Snooze {
            key: occurrence_key(&r.r#gen, "2027-01-05T18:00"),
            r#gen: r.r#gen,
            until: 9_000
        })
    );
}

#[test]
fn editing_makes_new_gen() {
    let (dir, mut v, id) = vault();
    let first = remind(&mut v, &id, "2027-01-04T18:00");
    v.mark_reminder_done(&id, &occurrence_key(&first.r#gen, "2027-01-04T18:00"))
        .unwrap();
    v.snooze_reminder(&id, 9_000).unwrap();
    let second = remind(&mut v, &id, "2027-01-04T18:00");
    assert_ne!(first.r#gen, second.r#gen);
    let s = state(&dir, &id).unwrap();
    assert!(s.done.is_empty());
    assert_eq!(s.snooze, None);
}

#[test]
fn done_for_old_gen_is_ignored() {
    let (dir, mut v, id) = vault();
    let old = remind(&mut v, &id, "2027-01-04T18:00");
    remind(&mut v, &id, "2027-01-04T19:00");
    let bytes = || Store::open(dir.path()).unwrap().read_note(&id).unwrap();
    let before = bytes();
    v.mark_reminder_done(&id, &occurrence_key(&old.r#gen, "2027-01-04T18:00"))
        .unwrap();
    v.mark_reminder_done(&id, "nonsense").unwrap();
    assert_eq!(bytes(), before);
}

#[test]
fn message_over_200_is_refused() {
    let (_dir, mut v, id) = vault();
    let mut set = |n: usize| {
        v.set_reminder(
            &id,
            "2027-01-04T18:00",
            BERLIN,
            Repeat::None,
            Some(&"é".repeat(n)),
        )
    };
    assert!(set(200).is_ok());
    assert!(matches!(set(201), Err(Error::Invalid(_))));
}

#[test]
fn bad_zone_is_refused() {
    let (_dir, mut v, id) = vault();
    for (at, zone) in [("2027-01-04T18:00", "Mars/Olympus"), ("soon", BERLIN)] {
        let r = v.set_reminder(&id, at, zone, Repeat::None, None);
        assert!(matches!(r, Err(Error::Invalid(_))), "{at} {zone}");
    }
    assert!(matches!(
        v.set_time_zone("Mars/Olympus"),
        Err(Error::Invalid(_))
    ));
    for due in ["soon", "2027-02-30", "2027-01-04T18:00"] {
        let r = v.set_due(&id, Some(due), None);
        assert!(matches!(r, Err(Error::Invalid(_))), "{due}");
    }
    assert_eq!(v.note(&id).unwrap().0.reminder, None);
}

#[test]
fn due_with_remind_sets_0900_reminder() {
    let (_dir, mut v, id) = vault();
    remind(&mut v, &id, "2027-01-04T18:00");
    let m = v.set_due(&id, Some("2027-01-05"), Some(true)).unwrap();
    let r = m.reminder.unwrap();
    assert_eq!(
        (r.at.as_str(), r.zone.as_str(), r.repeat, r.from_due),
        ("2027-01-05T09:00", BERLIN, Repeat::None, true)
    );
    let m = v.set_due(&id, Some("2027-01-05"), Some(false)).unwrap();
    assert_eq!(m.reminder, None);
    let hand = remind(&mut v, &id, "2027-01-04T18:00");
    let m = v.set_due(&id, Some("2027-01-05"), Some(false)).unwrap();
    assert_eq!(m.reminder, Some(hand));
}

#[test]
fn changing_due_moves_only_due_made_reminder() {
    let (_dir, mut v, made) = vault();
    let old = v
        .set_due(&made, Some("2027-01-05"), Some(true))
        .unwrap()
        .reminder
        .unwrap();
    let same = v.set_due(&made, Some("2027-01-05"), None).unwrap();
    assert_eq!(same.reminder.as_ref(), Some(&old), "same day keeps the gen");
    let r = v
        .set_due(&made, Some("2027-01-08"), None)
        .unwrap()
        .reminder
        .unwrap();
    assert_eq!((r.at.as_str(), r.from_due), ("2027-01-08T09:00", true));
    assert_ne!(r.r#gen, old.r#gen);

    let hand = v.create_note(None).unwrap().id;
    let r = remind(&mut v, &hand, "2027-01-04T18:00");
    v.set_due(&hand, Some("2027-01-05"), None).unwrap();
    let m = v.set_due(&hand, Some("2027-01-08"), None).unwrap();
    assert_eq!(m.reminder, Some(r));
}

#[test]
fn clearing_due_removes_due_made_reminder() {
    let (_dir, mut v, id) = vault();
    v.set_due(&id, Some("2027-01-05"), Some(true)).unwrap();
    let m = v.set_due(&id, None, None).unwrap();
    assert_eq!((m.due, m.reminder), (None, None));
    let r = remind(&mut v, &id, "2027-01-04T18:00");
    v.set_due(&id, Some("2027-01-05"), None).unwrap();
    let m = v.set_due(&id, None, None).unwrap();
    assert_eq!((m.due, m.reminder), (None, Some(r)));
}

#[test]
fn trash_removes_reminder_and_restore_does_not_bring_it_back() {
    let (dir, mut v, id) = vault();
    v.set_due(&id, Some("2027-01-05"), None).unwrap();
    remind(&mut v, &id, "2027-01-04T18:00");
    v.snooze_reminder(&id, 9_000).unwrap();
    assert_eq!(v.trash_note(&id).unwrap().reminder, None);
    let m = v.restore_note(&id).unwrap();
    assert_eq!(m.reminder, None);
    assert_eq!(m.due.as_deref(), Some("2027-01-05"));
    assert_eq!(state(&dir, &id), None);
    let bytes = Store::open(dir.path()).unwrap().read_note(&id).unwrap();
    let doc = loro::LoroDoc::from_snapshot(&bytes).unwrap();
    let meta = serde_json::to_value(doc.get_map("meta").get_deep_value()).unwrap();
    assert_eq!(meta["reminder_snooze"], serde_json::Value::Null);
}

#[test]
fn setting_a_reminder_on_a_trashed_note_fails() {
    let (dir, mut v, id) = vault();
    v.trash_note(&id).unwrap();
    let bytes = || Store::open(dir.path()).unwrap().read_note(&id).unwrap();
    let before = bytes();
    let r = v.set_reminder(&id, "2027-01-04T18:00", BERLIN, Repeat::None, None);
    assert!(matches!(r, Err(Error::Invalid(_))));
    for remind in [Some(true), None] {
        let r = v.set_due(&id, Some("2027-01-05"), remind);
        assert!(matches!(r, Err(Error::Invalid(_))), "{remind:?}");
    }
    assert_eq!(bytes(), before);
}

/// The view of the one note at `now`, with a reminder first set for 2027-01-04T18:00 UTC.
fn view_at(v: &mut Vault, now: i64) -> Option<ReminderView> {
    v.set_now_for_tests(Some(now));
    v.list_notes(&NoteFilter::default()).unwrap()[0]
        .reminder
        .clone()
}

/// A vault at noon on 2027-01-04 (UTC) with a reminder at 18:00 that hasn't fired.
fn upcoming(repeat: Repeat) -> (tempfile::TempDir, Vault, String, String, i64) {
    let (dir, mut v, id) = vault();
    v.set_time_zone("UTC").unwrap();
    let r = v
        .set_reminder(&id, "2027-01-04T18:00", "UTC", repeat, None)
        .unwrap()
        .reminder
        .unwrap();
    let noon = "2027-01-04T12:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond();
    v.set_now_for_tests(Some(noon));
    (dir, v, id, r.r#gen, noon)
}

const HOUR: i64 = 3_600_000;

#[test]
fn snooze_upcoming_moves_next_later() {
    let (_dir, mut v, id, r#gen, noon) = upcoming(Repeat::None);
    let key = occurrence_key(&r#gen, "2027-01-04T18:00");
    let until = noon + 8 * HOUR; // 20:00
    v.snooze_reminder(&id, until).unwrap();

    // Before and after the time it was first set for.
    for now in [noon, noon + 7 * HOUR] {
        let view = view_at(&mut v, now).unwrap();
        assert_eq!((view.next_at, view.due_at), (Some(until), None));
        assert_eq!(view.next_key.as_ref(), Some(&key));
    }

    let view = view_at(&mut v, until + HOUR).unwrap();
    assert_eq!(view.due_key.as_ref(), Some(&key));
    assert_eq!((view.next_at, view.missed), (None, 0));
    v.mark_reminder_done(&id, &key).unwrap();
    assert_eq!(view_at(&mut v, until + HOUR), None);
}

#[test]
fn snooze_upcoming_moves_next_earlier() {
    let (_dir, mut v, id, r#gen, noon) = upcoming(Repeat::None);
    let key = occurrence_key(&r#gen, "2027-01-04T18:00");
    let until = noon + HOUR; // 13:00
    v.snooze_reminder(&id, until).unwrap();

    let view = view_at(&mut v, noon).unwrap();
    assert_eq!((view.next_at, view.due_at), (Some(until), None));
    assert_eq!(view.next_key.as_ref(), Some(&key));

    // Due from 13:00, before and after the time it was first set for.
    for now in [until + HOUR, noon + 7 * HOUR] {
        let view = view_at(&mut v, now).unwrap();
        assert_eq!(view.due_at, Some(until));
        assert_eq!(view.due_key.as_ref(), Some(&key));
        assert_eq!((view.next_at, view.missed), (None, 0));
    }
    // Snoozing it again once due works as before.
    let again = noon + 9 * HOUR;
    v.snooze_reminder(&id, again).unwrap();
    assert_eq!(
        view_at(&mut v, noon + 8 * HOUR).unwrap().next_at,
        Some(again)
    );
    v.mark_reminder_done(&id, &key).unwrap();
    assert_eq!(view_at(&mut v, noon + 8 * HOUR), None);
}

#[test]
fn snoozed_upcoming_done_then_repeat_continues() {
    let tomorrow = |noon| noon + 30 * HOUR; // 2027-01-05T18:00
    for offset in [1, 8] {
        let (_dir, mut v, id, r#gen, noon) = upcoming(Repeat::Daily);
        let key = occurrence_key(&r#gen, "2027-01-04T18:00");
        let until = noon + offset * HOUR;
        v.snooze_reminder(&id, until).unwrap();
        assert_eq!(view_at(&mut v, noon).unwrap().next_at, Some(until));
        v.mark_reminder_done(&id, &key).unwrap();
        for now in [noon, until, noon + 9 * HOUR] {
            let view = view_at(&mut v, now).unwrap();
            assert_eq!(view.due_at, None, "snoozed by {offset} h");
            assert_eq!(view.next_at, Some(tomorrow(noon)));
        }
    }
}

fn ms_utc(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

#[test]
fn editing_a_repeating_reminder_starts_clean() {
    let (_dir, mut v, id) = vault();
    v.set_time_zone("UTC").unwrap();
    // Fri 2027-01-29 noon; the reminder started three Fridays ago.
    let now = ms_utc("2027-01-29T12:00:00Z");
    v.set_now_for_tests(Some(now));
    v.set_reminder(&id, "2027-01-08T09:00", "UTC", Repeat::Weekly, Some("old"))
        .unwrap();
    v.set_reminder(&id, "2027-01-08T09:00", "UTC", Repeat::Weekly, Some("new"))
        .unwrap();
    let view = view_at(&mut v, now).unwrap();
    assert_eq!((view.due_key, view.missed), (None, 0));
    assert_eq!(view.next_at, Some(ms_utc("2027-02-05T09:00:00Z")));
    // A one-off set in the past is still overdue.
    v.set_reminder(&id, "2027-01-08T09:00", "UTC", Repeat::None, None)
        .unwrap();
    assert!(view_at(&mut v, now).unwrap().due_key.is_some());
}

#[test]
fn zone_is_stored_by_its_canonical_name() {
    let (_dir, mut v, id) = vault();
    let m = v
        .set_reminder(&id, "2027-01-04T18:00", "europe/berlin", Repeat::None, None)
        .unwrap();
    assert_eq!(m.reminder.unwrap().zone, BERLIN);
    assert_eq!(
        parse_agent_time("2027-01-04T18:00 europe/berlin", "UTC").unwrap(),
        ("2027-01-04T18:00".to_string(), BERLIN.to_string())
    );
    assert_eq!(
        parse_agent_time("2027-01-04T18:00+01:00", "europe/berlin")
            .unwrap()
            .1,
        BERLIN
    );
}

#[test]
fn upcoming_reminders_soonest_first_with_caps() {
    let (_dir, mut v, daily) = vault();
    v.set_time_zone("UTC").unwrap();
    v.set_now_for_tests(Some(ms_utc("2027-01-04T12:00:00Z")));
    v.set_reminder(&daily, "2027-01-04T18:00", "UTC", Repeat::Daily, None)
        .unwrap();
    let once = v.create_note(None).unwrap().id;
    v.set_reminder(&once, "2027-01-05T08:00", "UTC", Repeat::None, None)
        .unwrap();
    let trashed = v.create_note(None).unwrap().id;
    v.set_reminder(&trashed, "2027-01-04T13:00", "UTC", Repeat::None, None)
        .unwrap();
    v.trash_note(&trashed).unwrap();

    let all = v.upcoming_reminders(60, 3).unwrap();
    let got: Vec<_> = all.iter().map(|u| (u.0.as_str(), u.1)).collect();
    assert_eq!(
        got,
        [
            (daily.as_str(), ms_utc("2027-01-04T18:00:00Z")),
            (once.as_str(), ms_utc("2027-01-05T08:00:00Z")),
            (daily.as_str(), ms_utc("2027-01-05T18:00:00Z")),
            (daily.as_str(), ms_utc("2027-01-06T18:00:00Z")),
        ]
    );
    assert!(all[0].2.ends_with("/2027-01-04T18:00"));
    assert_eq!(v.upcoming_reminders(2, 8).unwrap().len(), 2);

    // Done of the first drops only that one.
    v.mark_reminder_done(&daily, &all[0].2).unwrap();
    let keys: Vec<_> = v
        .upcoming_reminders(60, 3)
        .unwrap()
        .into_iter()
        .filter(|u| u.0 == daily)
        .map(|u| u.2)
        .collect();
    assert_eq!(keys, [all[2].2.clone(), all[3].2.clone(), keys[2].clone()]);
    assert!(keys[2].ends_with("/2027-01-07T18:00"));
}

fn book<'a>(books: &'a [Notebook], id: &str) -> Option<&'a Notebook> {
    books
        .iter()
        .find_map(|b| (b.id == id).then_some(b).or_else(|| book(&b.children, id)))
}

fn personal(v: &Vault, id: &str) -> bool {
    book(&v.notebooks(), id).expect("notebook").personal
}

#[test]
fn personal_flag_is_inherited() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let home = v.create_notebook("Home", None).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    v.set_notebook_personal(&home, true).unwrap();
    let kid = v.create_notebook("Kid", Some(&home)).unwrap();
    assert!(personal(&v, &home));
    assert!(personal(&v, &kid));
    assert!(!personal(&v, &work));
    v.set_notebook_personal(&home, false).unwrap();
    assert!(!personal(&v, &home));
    assert!(!personal(&v, &kid));
}

#[test]
fn set_personal_moves_to_top_level() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let diary = v.create_notebook("Diary", Some(&work)).unwrap();
    v.set_notebook_personal(&diary, true).unwrap();
    assert!(v.notebooks().iter().any(|b| b.id == diary && b.personal));
    assert!(book(&v.notebooks(), &work).unwrap().children.is_empty());
    // already top-level: setting again is fine
    v.set_notebook_personal(&diary, true).unwrap();
    assert!(personal(&v, &diary));
}

#[test]
fn moving_under_work_parent_clears_flag() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let diary = v.create_notebook("Diary", None).unwrap();
    v.set_notebook_personal(&diary, true).unwrap();
    v.move_notebook(&diary, Some(&work)).unwrap();
    assert!(!personal(&v, &diary));
    v.move_notebook(&diary, None).unwrap();
    assert!(!personal(&v, &diary), "the old flag does not come back");
}

#[test]
fn same_name_merge_keeps_sections_apart() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let work = v.create_notebook("Home", None).unwrap();
    let mine = v.create_notebook("home", None).unwrap();
    v.set_notebook_personal(&mine, true).unwrap();
    assert_eq!(v.merge_same_name_notebooks().unwrap(), 0);
    assert!(!personal(&v, &work));
    assert!(personal(&v, &mine));
    // two Personal ones still merge, even with a work one sorted between them
    let again = v.create_notebook("Home", None).unwrap();
    v.set_notebook_personal(&again, true).unwrap();
    assert_eq!(v.merge_same_name_notebooks().unwrap(), 1);
    assert_eq!(v.notebooks().len(), 2);
}

#[test]
fn agents_setting_defaults_off_and_round_trips() {
    let d = tempfile::tempdir().unwrap();
    {
        let mut v = Vault::open(d.path()).unwrap();
        assert!(!v.agents_see_personal());
        v.set_agents_see_personal(true).unwrap();
    }
    let mut v = Vault::open(d.path()).unwrap();
    assert!(v.agents_see_personal());
    v.set_agents_see_personal(false).unwrap();
    assert!(!v.agents_see_personal());
}

#[test]
fn moving_to_top_level_keeps_personal() {
    let d = tempfile::tempdir().unwrap();
    let mut w = WorkspaceDoc::new();
    let home = w.create_notebook("Home", None).unwrap();
    w.set_personal(&home, true).unwrap();
    let kid = w.create_notebook("Kid", Some(&home)).unwrap();
    w.move_notebook(&kid, None).unwrap();
    assert!(w.is_personal(&kid));
    let mut v = Vault::open(d.path()).unwrap();
    let home = v.create_notebook("Home", None).unwrap();
    v.set_notebook_personal(&home, true).unwrap();
    let kid = v.create_notebook("Kid", Some(&home)).unwrap();
    v.move_notebook(&kid, None).unwrap();
    assert!(personal(&v, &kid));
}

fn assert_cant_have(r: Result<NoteMeta>) {
    let m = "A template can't have a reminder or a due date";
    assert!(matches!(r, Err(Error::Invalid(e)) if e == m));
}

#[test]
fn the_template_flag_survives_a_reopen_and_keeps_updated_at() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    v.set_now_for_tests(Some(1_000));
    let id = v.create_note(None).unwrap().id;
    v.set_now_for_tests(None);
    let meta = v.set_template(&id, true).unwrap();
    assert!(meta.template);
    assert_eq!(meta.updated_at, 1_000);
    let version = v.note_with_version(&id).unwrap().1;
    assert_eq!(v.set_template(&id, true).unwrap(), meta);
    assert_eq!(v.note_with_version(&id).unwrap().1, version);
    drop(v);
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.list_notes(&NoteFilter::default()).unwrap()[0].meta, meta);
}

#[test]
fn a_template_shows_no_reminder_or_due_date() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_reminder(&id, "2099-01-04T18:00", "UTC", Repeat::Daily, None)
        .unwrap();
    v.set_due(&id, Some("2099-01-05"), None).unwrap();

    v.set_template(&id, true).unwrap();
    let s = v.list_notes(&NoteFilter::default()).unwrap().remove(0);
    assert_eq!((s.meta.due, s.meta.reminder), (None, None));
    assert_eq!((s.reminder, s.due_bucket), (None, None));
    assert!(v.upcoming_reminders(60, 8).unwrap().is_empty());
    assert_cant_have(v.set_reminder(&id, "2099-02-01T09:00", "UTC", Repeat::None, None));
    assert_cant_have(v.set_due(&id, Some("2099-02-01"), None));
    assert_cant_have(v.set_due(&id, None, None));
    assert_cant_have(v.clear_reminder(&id));

    let meta = v.set_template(&id, false).unwrap();
    assert_eq!(meta.due.as_deref(), Some("2099-01-05"));
    assert_eq!(meta.reminder.unwrap().at, "2099-01-04T18:00");
    assert!(!v.upcoming_reminders(60, 8).unwrap().is_empty());
}

#[test]
fn a_trashed_template_comes_back_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_template(&id, true).unwrap();
    assert!(v.trash_note(&id).unwrap().template);
    for on in [true, false] {
        assert!(matches!(v.set_template(&id, on), Err(Error::Invalid(_))));
    }
    assert!(v.restore_note(&id).unwrap().template);
}

#[test]
fn deleting_a_notebook_trashes_its_templates() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let nb = v.create_notebook("Work", None).unwrap();
    let id = v.create_note(Some(&nb)).unwrap().id;
    v.set_template(&id, true).unwrap();
    v.delete_notebook(&nb).unwrap();
    let (meta, _) = v.note(&id).unwrap();
    assert!(meta.trashed && meta.template);
}
