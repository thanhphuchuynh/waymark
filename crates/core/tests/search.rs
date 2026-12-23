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
    ix.upsert(&meta("a", "x"), "some body").unwrap();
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
    ix.upsert(&a, "Each device appends change files").unwrap();
    ix.upsert(&b, "change files maybe draft").unwrap();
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
        ix.upsert(m, "x").unwrap();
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
