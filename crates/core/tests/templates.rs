use waymark_core::crypto::{KdfParams, VaultFile};
use waymark_core::*;

const T: i64 = 1_700_000_000_000;
const DATE: &str = "2026-12-26";
const TIME: &str = "09:05";

fn vault() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    v.set_time_zone("UTC").unwrap();
    v.set_now_for_tests(Some(T));
    (d, v)
}

fn template(v: &mut Vault, notebook: Option<&str>, title: &str, body: &str) -> String {
    let id = v
        .create_complete_note(&NewNote {
            title: title.into(),
            body: body.into(),
            notebook_id: notebook.map(String::from),
            ..Default::default()
        })
        .unwrap()
        .id;
    v.set_template(&id, true).unwrap();
    id
}

fn make(v: &mut Vault, id: &str, title: Option<&str>, notebook: Option<&str>) -> OpenedNote {
    v.new_from_template(id, title, notebook, DATE, TIME)
        .unwrap()
}

fn count(v: &Vault) -> usize {
    [false, true]
        .map(|trashed| NoteFilter {
            trashed,
            ..Default::default()
        })
        .iter()
        .map(|f| v.list_notes(f).unwrap().len())
        .sum()
}

#[test]
fn a_new_note_copies_text_tags_and_status_only() {
    let (_d, mut v) = vault();
    let id = template(&mut v, None, "Weekly", "# {{title}}\n{{cursor}}");
    v.set_template(&id, false).unwrap();
    let patch = MetaPatch {
        tags: Some(vec!["work".into()]),
        status: Some(Some(Status::Active)),
        pinned: Some(true),
        ..Default::default()
    };
    v.update_meta(&id, &patch).unwrap();
    v.set_reminder(&id, "2099-01-04T18:00", "UTC", Repeat::Daily, None)
        .unwrap();
    v.set_due(&id, Some("2099-01-05"), None).unwrap();
    v.set_template(&id, true).unwrap();

    v.set_now_for_tests(Some(T + 60_000));
    let new = make(&mut v, &id, Some("Week 1"), None);
    assert!(new.created);
    assert_eq!(new.cursor, Some(9));
    let (meta, body) = v.note(&new.id).unwrap();
    assert_eq!(body, "# Week 1\n");
    assert_eq!(meta.title, "Week 1");
    assert_eq!(meta.tags, ["work"]);
    assert_eq!(meta.status, Some(Status::Active));
    assert!(!meta.pinned && !meta.template && !meta.agent);
    assert_eq!((meta.due, meta.reminder, meta.source), (None, None, None));
    assert_eq!((meta.created_at, meta.updated_at), (T + 60_000, T + 60_000));
}

#[test]
fn without_a_title_the_templates_is_filled_in() {
    let (_d, mut v) = vault();
    let id = template(
        &mut v,
        None,
        "{{date}} standup {{title}}{{cursor}}",
        "{{title}}",
    );
    for title in [None, Some("")] {
        let new = make(&mut v, &id, title, None);
        let (meta, body) = v.note(&new.id).unwrap();
        assert_eq!(meta.title, "2026-12-26 standup");
        assert_eq!(body, "2026-12-26 standup");
        assert_eq!(new.cursor, None);
    }
}

#[test]
fn a_new_note_has_one_version_of_its_own() {
    let (_d, mut v) = vault();
    v.set_device_name("Test Mac");
    let id = template(&mut v, None, "Form", "one\ntwo\n");
    let before = v.history(&id, None).unwrap().len();
    let new = make(&mut v, &id, None, None);
    let all = v.history(&new.id, None).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].device.as_deref(), Some("Test Mac"));
    assert_eq!((&all[0].agent, &all[0].import), (&None, &None));
    assert_eq!(all[0].removed, 0);
    assert_eq!(v.history(&id, None).unwrap().len(), before);
}

#[test]
fn a_personal_templates_note_stays_personal() {
    let (_d, mut v) = vault();
    let diary = v.create_notebook("Diary", None).unwrap();
    v.set_notebook_personal(&diary, true).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let id = template(&mut v, Some(&diary), "Day", "text");

    let chosen = make(&mut v, &id, None, Some(&work));
    assert_eq!(v.note(&chosen.id).unwrap().0.notebook_id, Some(work));
    let own = make(&mut v, &id, None, None);
    let meta = v.note(&own.id).unwrap().0;
    assert_eq!(meta.notebook_id, Some(diary));
    // Only the note filed under Work leaves the vault.
    let out = tempfile::tempdir().unwrap();
    assert_eq!(v.export_markdown(out.path()).unwrap().written, 1);
}

#[test]
fn a_template_whose_notebook_is_gone_makes_personal_notes() {
    let dirs = [(); 3].map(|_| tempfile::tempdir().unwrap());
    let mut a = Vault::open(dirs[0].path()).unwrap();
    let mut b = Vault::open(dirs[1].path()).unwrap();
    let folder = FolderStore::new(dirs[2].path());
    let params = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };
    let key = VaultFile::create("pw", params).1;
    let diary = a.create_notebook("Diary", None).unwrap();
    a.set_notebook_personal(&diary, true).unwrap();
    a.sync(&folder, &key, "A").unwrap();
    b.sync(&folder, &key, "B").unwrap();
    // B deletes the notebook before the template in it arrives.
    let id = template(&mut a, Some(&diary), "Day", "text");
    b.delete_notebook(&diary).unwrap();
    b.sync(&folder, &key, "B").unwrap();
    a.sync(&folder, &key, "A").unwrap();
    assert!(a.notebooks().is_empty());

    let new = make(&mut a, &id, None, None);
    let home = a.notebooks().remove(0);
    assert_eq!((home.name.as_str(), home.personal), ("Personal", true));
    assert_eq!(a.note(&new.id).unwrap().0.notebook_id, Some(home.id));
    let out = tempfile::tempdir().unwrap();
    assert_eq!(a.export_markdown(out.path()).unwrap().written, 0);
}

#[test]
fn only_a_live_template_can_be_used() {
    let (_d, mut v) = vault();
    v.set_up_lock("open sesame", None, None).unwrap();
    let plain = v.create_note(None).unwrap().id;
    let trashed = template(&mut v, None, "Old", "text");
    v.trash_note(&trashed).unwrap();
    let locked = v.create_note(None).unwrap().id;
    v.lock_note(&locked).unwrap();
    v.lock_now().unwrap();
    let before = count(&v);
    for id in [plain.as_str(), &trashed, &locked, &new_id()] {
        let err = v.new_from_template(id, None, None, DATE, TIME).unwrap_err();
        assert!(matches!(err, Error::Invalid(m) if m == "That note isn't a template"));
    }
    assert_eq!(count(&v), before);
}

#[test]
fn recognised_text_comes_along() {
    let (_d, mut v) = vault();
    let (used, gone) = ("a".repeat(64), "b".repeat(64));
    let id = template(&mut v, None, "Form", &format!("![x](wm-img://{used})"));
    for (hash, text) in [(&used, "quarterly roadmap"), (&gone, "left behind")] {
        let line = TextLine {
            text: text.into(),
            x: 0.,
            y: 0.,
            w: 1.,
            h: 1.,
        };
        v.set_media_text(&id, hash, &MediaText::Image { lines: vec![line] })
            .unwrap();
    }
    let new = make(&mut v, &id, Some("Filled"), None);
    let found: Vec<_> = v.search("roadmap").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].meta.id, new.id);
    assert_eq!(v.media_text(&new.id, &gone).unwrap(), None);
    assert!(v.missing_media_text().unwrap().is_empty());
}

#[test]
fn a_failed_creation_leaves_no_note() {
    // The new note's index row, then what follows it: its recognised text.
    for table in ["notes", "unsent"] {
        let (d, mut v) = vault();
        let hash = "a".repeat(64);
        let id = template(&mut v, None, "Form", &format!("![x](wm-img://{hash})"));
        v.set_media_text(&id, &hash, &MediaText::Image { lines: vec![] })
            .unwrap();
        let files = || std::fs::read_dir(d.path().join("notes")).unwrap().count();
        let before = (count(&v), files());
        rusqlite::Connection::open(d.path().join("index.sqlite"))
            .unwrap()
            .execute_batch(&format!(
                "CREATE TRIGGER fail BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT, 'no'); END;"
            ))
            .unwrap();
        assert!(v.new_from_template(&id, None, None, DATE, TIME).is_err());
        assert_eq!((count(&v), files()), before, "{table}");
    }
}
