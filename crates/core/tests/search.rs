use waymark_core::*;

fn meta(id: &str, title: &str) -> NoteMeta {
    NoteMeta {
        id: id.into(),
        title: title.into(),
        notebook_id: None,
        tags: vec![],
        status: None,
        pinned: false,
        trashed: false,
        created_at: 1,
        updated_at: 1,
        agent: false,
        source: None,
        due: None,
        reminder: None,
        personal_trash: false,
        locked: false,
        template: false,
    }
}

#[test]
fn parses_qualifiers() {
    let q = parse_query(
        r#"sync book:"api design" tag:rust -draft status:on_hold "change files" title:proto"#,
    );
    assert_eq!(q.terms, vec!["sync"]);
    assert_eq!(q.book.as_deref(), Some("api design"));
    assert_eq!(q.tags, vec!["rust"]);
    assert_eq!(q.excluded, vec!["draft"]);
    assert_eq!(q.status, Some(Status::OnHold));
    assert_eq!(q.phrases, vec!["change files"]);
    assert_eq!(q.title_terms, vec!["proto"]);
}

#[test]
fn parses_due_and_remind() {
    let q = parse_query("due:week remind:overdue x");
    assert_eq!(q.due, Some(DueFilter::Week));
    assert_eq!(q.remind, Some(RemindFilter::Overdue));
    assert_eq!(q.terms, vec!["x"]);
    let q = parse_query("Due:None remind:soon x");
    assert_eq!((q.due, q.remind), (Some(DueFilter::None), None));
    assert_eq!(q.terms, vec!["x"]);
}

#[test]
fn unclosed_quote_runs_to_end() {
    assert_eq!(parse_query(r#"a "b c"#).phrases, vec!["b c"]);
}

#[test]
fn hostile_queries_never_error() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(&dir.path().join("i.sqlite")).unwrap();
    ix.upsert(&meta("a", "x"), "some body", "", "", None, None)
        .unwrap();
    for s in [
        r#""unclosed"#,
        "*",
        "-",
        "book:",
        "NEAR",
        "AND OR NOT",
        "a\"b",
        "tag:",
        "((",
        "^",
        "title:",
        "-\"\"",
    ] {
        assert!(
            ix.search(&parse_query(s), None, 0, "UTC").is_ok(),
            "query {s:?} errored"
        );
    }
}

#[test]
fn finds_by_body_tag_and_excludes() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(&dir.path().join("i.sqlite")).unwrap();
    let mut a = meta("a", "Sync protocol");
    a.tags = vec!["rust".into()];
    let b = meta("b", "Draft sync idea");
    ix.upsert(&a, "Each device appends change files", "", "", None, None)
        .unwrap();
    ix.upsert(&b, "change files maybe draft", "", "", None, None)
        .unwrap();
    let ids = |q: &str| {
        ix.search(&parse_query(q), None, 0, "UTC")
            .unwrap()
            .into_iter()
            .map(|s| s.meta.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("\"change files\" tag:rust"), vec!["a"]);
    assert_eq!(ids("change -draft"), vec!["a"]);
    assert_eq!(ids("title:protocol"), vec!["a"]);
}

#[test]
fn list_orders_pinned_first_and_hides_trash() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(&dir.path().join("i.sqlite")).unwrap();
    let mut old_pinned = meta("p", "p");
    old_pinned.pinned = true;
    let mut newer = meta("n", "n");
    newer.updated_at = 5;
    let mut gone = meta("t", "t");
    gone.trashed = true;
    for m in [&old_pinned, &newer, &gone] {
        ix.upsert(m, "x", "", "", None, None).unwrap();
    }
    let live: Vec<_> = ix
        .list(&NoteFilter::default(), None, 0, "UTC")
        .unwrap()
        .into_iter()
        .map(|s| s.meta.id)
        .collect();
    assert_eq!(live, vec!["p", "n"]);
    let trash = ix
        .list(
            &NoteFilter {
                trashed: true,
                ..Default::default()
            },
            None,
            0,
            "UTC",
        )
        .unwrap();
    assert_eq!(trash.len(), 1);
}

fn image_text(line: &str) -> MediaText {
    MediaText::Image {
        lines: vec![TextLine {
            text: line.into(),
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 0.1,
        }],
    }
}

/// A vault with one note whose body references an image and a recording that have text.
fn media_vault(dir: &std::path::Path) -> (Vault, String) {
    let mut v = Vault::open(dir).unwrap();
    let (img, audio) = ("a".repeat(64), "b".repeat(64));
    let id = v
        .create_complete_note(&NewNote {
            title: "Lecture".into(),
            body: format!("intro\n![board](wm-img://{img})\n![talk](wm-audio://{audio})"),
            ..Default::default()
        })
        .unwrap()
        .id;
    v.set_media_text(&id, &img, &image_text("quarterly roadmap"))
        .unwrap();
    v.set_media_text(
        &id,
        &audio,
        &MediaText::Transcript {
            language: "en-US".into(),
            text: "please mind the gap".into(),
            words: vec![],
        },
    )
    .unwrap();
    (v, id)
}

#[test]
fn finds_text_in_image() {
    let dir = tempfile::tempdir().unwrap();
    let (v, id) = media_vault(dir.path());
    let hits = v.search("roadm").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].meta.id, id);
    assert_eq!(hits[0].found_in, Some(FoundIn::Image));
    assert_eq!(hits[0].snippet, "quarterly roadmap");
}

#[test]
fn finds_words_in_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let (v, _) = media_vault(dir.path());
    let hits = v.search(r#""mind the gap""#).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].found_in, Some(FoundIn::Recording));
    assert_eq!(hits[0].snippet, "please mind the gap");
}

#[test]
fn body_hit_has_no_found_in() {
    let dir = tempfile::tempdir().unwrap();
    let (v, _) = media_vault(dir.path());
    for q in ["intro", "lecture", "intro roadmap", "title:lec gap"] {
        let hits = v.search(q).unwrap();
        assert_eq!(hits.len(), 1, "{q}");
        assert_eq!(hits[0].found_in, None, "{q}");
        assert!(hits[0].snippet.starts_with("intro"), "{q}");
    }
}

#[test]
fn removed_reference_stops_matching() {
    let dir = tempfile::tempdir().unwrap();
    let (mut v, id) = media_vault(dir.path());
    let body = v.note(&id).unwrap().1;
    let all = |insert: &str, len: usize| {
        [TextChange {
            from: 0,
            to: len,
            insert: insert.into(),
        }]
    };
    v.apply_edit(&id, &all("intro", body.len())).unwrap();
    assert!(v.search("roadmap").unwrap().is_empty());
    assert!(v.search("gap").unwrap().is_empty());
    v.apply_edit(&id, &all(&body, 5)).unwrap();
    assert_eq!(v.search("roadmap").unwrap().len(), 1);
    assert_eq!(v.search("gap").unwrap().len(), 1);
}

#[test]
fn old_index_is_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    let (v, id) = media_vault(dir.path());
    drop(v);
    let path = Store::open(dir.path()).unwrap().index_path();
    std::fs::remove_file(&path).unwrap();
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(
        "CREATE TABLE notes(id TEXT PRIMARY KEY, meta_json TEXT NOT NULL, notebook_id TEXT, status TEXT,
           pinned INTEGER NOT NULL, trashed INTEGER NOT NULL, updated_at INTEGER NOT NULL, snippet TEXT NOT NULL);
         CREATE TABLE unsent(id TEXT PRIMARY KEY);
         CREATE VIRTUAL TABLE notes_fts USING fts5(id UNINDEXED, title, body);
         PRAGMA user_version = 1;",
    )
    .unwrap();
    old.execute(
        "INSERT INTO notes VALUES (?, '{}', NULL, NULL, 0, 0, 1, '')",
        [&id],
    )
    .unwrap();
    old.execute("INSERT INTO unsent VALUES (?)", [&id]).unwrap();
    drop(old);

    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.search("roadmap").unwrap().len(), 1);
    drop(v);
    // What still has to be synced survives the rebuild.
    let ix = Index::open(&path).unwrap();
    assert_eq!(ix.changed_since(i64::MAX).unwrap(), vec![id]);
}

#[test]
fn found_in_is_set_per_hit_when_many_notes_match() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(&dir.path().join("i.sqlite")).unwrap();
    // More matches than the 200 returned, a third of each sort.
    for i in 0..300 {
        let (body, image, transcript) = match i % 3 {
            0 => ("needle", "needle in image", ""),
            1 => ("", "needle in image", "needle said"),
            _ => ("", "", "needle said"),
        };
        let mut m = meta(&format!("n{i}"), "x");
        m.updated_at = i;
        ix.upsert(&m, body, image, transcript, None, None).unwrap();
    }
    let hits = ix.search(&parse_query("needle"), None, 0, "UTC").unwrap();
    assert_eq!(hits.len(), 200);
    for h in hits {
        let (found_in, snippet) = match h.meta.updated_at % 3 {
            0 => (None, "needle"),
            1 => (Some(FoundIn::Image), "needle in image"),
            _ => (Some(FoundIn::Recording), "needle said"),
        };
        assert_eq!((h.found_in, h.snippet.as_str()), (found_in, snippet));
    }
}

/// Wednesday 2027-05-12, 12:00 in Berlin.
const NOW: &str = "2027-05-12T12:00";

fn clock_vault(dir: &std::path::Path) -> Vault {
    let mut v = Vault::open(dir).unwrap();
    v.set_time_zone("Europe/Berlin").unwrap();
    let now = NOW
        .parse::<jiff::civil::DateTime>()
        .unwrap()
        .in_tz("Europe/Berlin")
        .unwrap();
    v.set_now_for_tests(Some(now.timestamp().as_millisecond()));
    v
}

fn titled(v: &mut Vault, title: &str) -> String {
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, title).unwrap();
    id
}

fn reminded(v: &mut Vault, title: &str, at: &str) -> String {
    let id = titled(v, title);
    v.set_reminder(&id, at, "Europe/Berlin", Repeat::None, None)
        .unwrap();
    id
}

fn titles(v: &Vault, q: &str) -> Vec<String> {
    let mut t: Vec<String> = v
        .search(q)
        .unwrap()
        .into_iter()
        .map(|s| s.meta.title)
        .collect();
    t.sort();
    t
}

#[test]
fn list_carries_reminder_view_and_due_bucket() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = clock_vault(dir.path());
    let id = reminded(&mut v, "call", "2027-05-11T09:00");
    v.set_due(&id, Some("2027-05-14"), None).unwrap();
    let s = v.list_notes(&NoteFilter::default()).unwrap().remove(0);
    let view = s.reminder.unwrap();
    assert_eq!(view.bucket, ReminderBucket::Overdue);
    assert_eq!(
        view.due_key.unwrap().split_once('/').unwrap().1,
        "2027-05-11T09:00"
    );
    assert_eq!(s.due_bucket, Some(DueBucket::Week));
    assert_eq!(
        v.search("call").unwrap()[0].due_bucket,
        Some(DueBucket::Week)
    );

    // Trash keeps the due date but never the reminder.
    v.trash_note(&id).unwrap();
    let trash = NoteFilter {
        trashed: true,
        ..Default::default()
    };
    assert_eq!(v.list_notes(&trash).unwrap()[0].reminder, None);
}

#[test]
fn remind_qualifiers() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = clock_vault(dir.path());
    reminded(&mut v, "late", "2027-05-11T09:00");
    reminded(&mut v, "morning", "2027-05-12T09:00");
    reminded(&mut v, "tonight", "2027-05-12T18:00");
    reminded(&mut v, "later", "2027-05-20T09:00");
    let done = reminded(&mut v, "finished", "2027-05-12T08:00");
    let key = v.list_notes(&NoteFilter::default()).unwrap();
    let key = key.iter().find(|s| s.meta.id == done).unwrap();
    let key = key.reminder.clone().unwrap().due_key.unwrap();
    v.mark_reminder_done(&done, &key).unwrap();
    titled(&mut v, "plain");

    assert_eq!(titles(&v, "remind:overdue"), ["late", "morning"]);
    assert_eq!(titles(&v, "remind:today"), ["morning", "tonight"]);
    assert_eq!(titles(&v, "remind:upcoming"), ["later"]);
    assert_eq!(
        titles(&v, "remind:any"),
        ["late", "later", "morning", "tonight"]
    );
}

#[test]
fn due_qualifiers() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = clock_vault(dir.path());
    for (title, due) in [
        ("past", "2027-05-11"),
        ("now", "2027-05-12"),
        ("soon", "2027-05-13"),
        ("sixth", "2027-05-18"),
        ("seventh", "2027-05-19"),
    ] {
        let id = titled(&mut v, title);
        v.set_due(&id, Some(due), None).unwrap();
    }
    titled(&mut v, "free");

    assert_eq!(titles(&v, "due:overdue"), ["past"]);
    assert_eq!(titles(&v, "due:today"), ["now"]);
    assert_eq!(titles(&v, "due:week"), ["sixth", "soon"]);
    assert_eq!(
        titles(&v, "due:any"),
        ["now", "past", "seventh", "sixth", "soon"]
    );
    assert_eq!(titles(&v, "due:none"), ["free"]);
}

#[test]
fn qualifier_with_words() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = clock_vault(dir.path());
    reminded(&mut v, "plan trip", "2027-05-20T09:00");
    reminded(&mut v, "dentist", "2027-05-20T09:00");
    titled(&mut v, "plan garden");
    assert_eq!(titles(&v, "remind:any plan"), ["plan trip"]);
    assert!(titles(&v, "remind:overdue plan").is_empty());
}

#[test]
fn old_index_is_rebuilt_with_reminders() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = clock_vault(dir.path());
    let id = reminded(&mut v, "call", "2027-05-20T09:00");
    drop(v);
    let path = Store::open(dir.path()).unwrap().index_path();
    std::fs::remove_file(&path).unwrap();
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(
        "CREATE TABLE notes(id TEXT PRIMARY KEY, meta_json TEXT NOT NULL, notebook_id TEXT, status TEXT,
           pinned INTEGER NOT NULL, trashed INTEGER NOT NULL, updated_at INTEGER NOT NULL, snippet TEXT NOT NULL);
         CREATE VIRTUAL TABLE notes_fts USING fts5(id UNINDEXED, title, body, image_text, transcript);
         PRAGMA user_version = 2;",
    )
    .unwrap();
    old.execute(
        "INSERT INTO notes VALUES (?, '{}', NULL, NULL, 0, 0, 1, '')",
        [&id],
    )
    .unwrap();
    drop(old);

    let v = clock_vault(dir.path());
    assert_eq!(titles(&v, "remind:any"), ["call"]);
}

/// A vault with a lock key and one locked note "Quarterly plans" whose body says "zanzibar".
fn locked_vault(dir: &std::path::Path) -> Vault {
    let mut v = Vault::open(dir).unwrap();
    v.set_up_lock("open sesame", None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, "Quarterly plans").unwrap();
    let typed = TextChange {
        from: 0,
        to: 0,
        insert: "zanzibar".into(),
    };
    v.apply_edit(&id, &[typed]).unwrap();
    v.lock_note(&id).unwrap();
    v
}

#[test]
fn locked_body_never_matches() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = locked_vault(dir.path());
    for _ in 0..2 {
        assert!(v.search("zanzibar").unwrap().is_empty());
        let hits = v.search("quarterly").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "Locked");
        assert!(hits[0].meta.locked);
        v.lock_now().unwrap();
    }
}

#[test]
fn fts_has_no_locked_text() {
    let dir = tempfile::tempdir().unwrap();
    let v = locked_vault(dir.path());
    let path = Store::open(dir.path()).unwrap().index_path();
    let db = rusqlite::Connection::open(&path).unwrap();
    let mut st = db
        .prepare("SELECT body || snippet FROM notes_fts, notes USING (id)")
        .unwrap();
    let rows: Vec<String> = st
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    assert_eq!(rows, ["Locked"]);
    drop(st);
    drop(db);
    drop(v);
    // Not in the file either, not even in freed pages.
    for ext in ["", "-wal"] {
        if let Ok(bytes) = std::fs::read(format!("{}{ext}", path.display())) {
            assert!(!bytes.windows(8).any(|w| w == b"zanzibar"), "index{ext}");
        }
    }
}

/// The titles `q` finds, sorted.
fn found(v: &Vault, q: &str) -> Vec<String> {
    let mut titles: Vec<String> = v
        .search(q)
        .unwrap()
        .into_iter()
        .map(|s| s.meta.title)
        .collect();
    titles.sort();
    titles
}

fn deploy_note(v: &mut Vault, title: &str) -> String {
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, title).unwrap();
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: 0,
            insert: "deploy".into(),
        }],
    )
    .unwrap();
    v.flush().unwrap();
    id
}

#[test]
fn templates_are_found_only_when_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    deploy_note(&mut v, "note");
    let template = deploy_note(&mut v, "template");
    let tagged = deploy_note(&mut v, "tagged");
    let gone = deploy_note(&mut v, "gone");
    for id in [&template, &tagged, &gone] {
        v.set_template(id, true).unwrap();
    }
    v.update_meta(
        &tagged,
        &MetaPatch {
            tags: Some(vec!["bug".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    v.trash_note(&gone).unwrap();
    assert_eq!(found(&v, "deploy"), ["note"]);
    assert_eq!(found(&v, "template:yes deploy"), ["tagged", "template"]);
    assert_eq!(found(&v, "template:yes"), ["tagged", "template"]);
    assert_eq!(found(&v, "template:yes tag:bug"), ["tagged"]);
    assert_eq!(v.list_notes(&NoteFilter::default()).unwrap().len(), 3);
}

#[test]
fn an_older_builds_row_for_a_template_is_put_right_at_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = deploy_note(&mut v, "template");
    v.set_template(&id, true).unwrap();
    drop(v);
    let index = Store::open(dir.path()).unwrap().index_path();
    rusqlite::Connection::open(&index)
        .unwrap()
        .execute_batch(
            "UPDATE notes SET template = NULL, meta_json = json_remove(meta_json, '$.template');",
        )
        .unwrap();
    let v = Vault::open(dir.path()).unwrap();
    assert!(
        v.list_notes(&NoteFilter::default()).unwrap()[0]
            .meta
            .template
    );
    assert!(found(&v, "deploy").is_empty());
}

#[test]
fn an_index_from_before_templates_is_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = deploy_note(&mut v, "template");
    v.set_template(&id, true).unwrap();
    drop(v);
    let index = Store::open(dir.path()).unwrap().index_path();
    rusqlite::Connection::open(&index)
        .unwrap()
        .execute_batch("ALTER TABLE notes DROP COLUMN template; PRAGMA user_version = 4;")
        .unwrap();
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(found(&v, "template:yes"), ["template"]);
}
