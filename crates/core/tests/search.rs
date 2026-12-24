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
fn unclosed_quote_runs_to_end() {
    assert_eq!(parse_query(r#"a "b c"#).phrases, vec!["b c"]);
}

#[test]
fn hostile_queries_never_error() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(&dir.path().join("i.sqlite")).unwrap();
    ix.upsert(&meta("a", "x"), "some body", "", "").unwrap();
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
            ix.search(&parse_query(s), None).is_ok(),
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
    ix.upsert(&a, "Each device appends change files", "", "")
        .unwrap();
    ix.upsert(&b, "change files maybe draft", "", "").unwrap();
    let ids = |q: &str| {
        ix.search(&parse_query(q), None)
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
        ix.upsert(m, "x", "", "").unwrap();
    }
    let live: Vec<_> = ix
        .list(&NoteFilter::default(), None)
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
        ix.upsert(&m, body, image, transcript).unwrap();
    }
    let hits = ix.search(&parse_query("needle"), None).unwrap();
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
