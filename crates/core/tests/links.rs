use std::time::{Duration, Instant};

use waymark_core::crypto::{KdfParams, VaultFile};
use waymark_core::*;

fn vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    (dir, v)
}

fn ins(s: &str) -> Vec<TextChange> {
    vec![TextChange {
        from: 0,
        to: 0,
        insert: s.into(),
    }]
}

fn note(v: &mut Vault, title: &str, body: &str) -> String {
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, title).unwrap();
    v.apply_edit(&id, &ins(body)).unwrap();
    v.flush().unwrap();
    id
}

fn sources(v: &mut Vault, id: &str) -> Vec<String> {
    v.backlinks(id).unwrap().into_iter().map(|b| b.id).collect()
}

#[test]
fn backlinks_list_the_notes_that_link_here() {
    let (_d, mut v) = vault();
    let nb = v.create_notebook("Work", None).unwrap();
    v.set_now_for_tests(Some(1_000));
    let target = note(&mut v, "Encryption design", "about [[Encryption design]]");
    let old = note(
        &mut v,
        "Old",
        "[[Encryption design]] and [[Encryption design]]",
    );
    v.set_now_for_tests(Some(2_000));
    let new = v.create_note(Some(&nb)).unwrap().id;
    v.set_title(&new, "New").unwrap();
    v.apply_edit(
        &new,
        &ins("# Keys\nKey handling is in [[Encryption design]].\nmore"),
    )
    .unwrap();
    note(&mut v, "Other", "[[Something else]]");

    let links = v.backlinks(&target).unwrap();
    assert_eq!(
        links.iter().map(|b| b.id.clone()).collect::<Vec<_>>(),
        [new.clone(), old]
    );
    assert_eq!(
        links[0],
        Backlink {
            id: new.clone(),
            title: "New".into(),
            notebook_id: Some(nb),
            updated_at: v.note(&new).unwrap().0.updated_at,
            before: "Key handling is in ".into(),
            hit: "Encryption design".into(),
            after: ".".into(),
        }
    );
}

#[test]
fn a_link_matches_the_title_ignoring_case_and_spaces() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "  Encryption Design ", "");
    let src = note(&mut v, "a", "[[ encryption design]]");
    assert_eq!(sources(&mut v, &target), [src]);
    assert_eq!(v.backlinks(&target).unwrap()[0].hit, " encryption design");
}

#[test]
fn a_title_in_either_unicode_form_matches_a_link_in_the_other() {
    let nfc = "Thi\u{1EBF}t k\u{1EBF}";
    let nfd = "Thie\u{302}\u{301}t ke\u{302}\u{301}";
    for (title, link) in [(nfd, nfc), (nfc, nfd)] {
        let (_d, mut v) = vault();
        let target = note(&mut v, title, "");
        let src = note(&mut v, "a", &format!("xem [[{link}]]"));
        assert_eq!(sources(&mut v, &target), [src]);
        assert_eq!(v.backlinks(&target).unwrap()[0].hit, link);
    }
}

#[test]
fn an_empty_title_has_no_backlinks() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "", "");
    note(&mut v, "a", "[[ ]] and [[]]");
    assert!(sources(&mut v, &target).is_empty());
}

#[test]
fn two_notes_with_one_title_both_show_the_link() {
    let (_d, mut v) = vault();
    let one = note(&mut v, "Plan", "");
    let two = note(&mut v, "plan", "");
    let src = note(&mut v, "a", "[[Plan]]");
    assert_eq!(sources(&mut v, &one), std::slice::from_ref(&src));
    assert_eq!(sources(&mut v, &two), [src]);
}

#[test]
fn trashed_notes_are_neither_sources_nor_targets() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Plan", "");
    let src = note(&mut v, "a", "[[Plan]]");
    v.trash_note(&src).unwrap();
    assert!(sources(&mut v, &target).is_empty());
    v.restore_note(&src).unwrap();
    assert_eq!(sources(&mut v, &target), std::slice::from_ref(&src));
    v.trash_note(&target).unwrap();
    assert!(sources(&mut v, &target).is_empty());
    v.restore_note(&target).unwrap();
    assert_eq!(sources(&mut v, &target), [src]);
}

#[test]
fn editing_a_link_away_removes_the_backlink() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Plan", "");
    let src = note(&mut v, "a", "[[Plan]]");
    let cut = TextChange {
        from: 0,
        to: 2,
        insert: String::new(),
    };
    v.apply_edit(&src, &[cut]).unwrap();
    assert!(sources(&mut v, &target).is_empty());
}

#[test]
fn renaming_the_target_loses_the_backlink() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Plan", "");
    note(&mut v, "a", "[[Plan]]");
    v.set_title(&target, "Plans").unwrap();
    assert!(sources(&mut v, &target).is_empty());
}

#[test]
fn purging_the_source_removes_the_backlink() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Plan", "");
    let src = note(&mut v, "a", "[[Plan]]");
    v.trash_note(&src).unwrap();
    v.empty_trash().unwrap();
    assert!(sources(&mut v, &target).is_empty());
}

#[test]
fn an_index_from_before_links_is_rebuilt() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Plan", "");
    let src = note(&mut v, "a", "[[Plan]]");
    drop(v);
    let index = Store::open(dir.path()).unwrap().index_path();
    rusqlite::Connection::open(&index)
        .unwrap()
        .execute_batch("DROP TABLE links; PRAGMA user_version = 3;")
        .unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(sources(&mut v, &target), [src]);
}

#[test]
fn a_note_an_older_build_wrote_gets_its_backlinks_at_the_next_open() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Plans", "");
    let id = note(&mut v, "Diary", "see [[Plans]]");
    drop(v);
    // As an older build saves the note: a new row without its number, and no links.
    let index = Store::open(dir.path()).unwrap().index_path();
    rusqlite::Connection::open(index)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TEMP TABLE t AS SELECT * FROM notes WHERE id = '{id}';
             DELETE FROM notes WHERE id = '{id}';
             UPDATE t SET fts = NULL;
             INSERT INTO notes SELECT * FROM t;"
        ))
        .unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(sources(&mut v, &target), [id]);
    assert_eq!(v.search("see").unwrap().len(), 1);
}

#[test]
fn a_synced_note_shows_as_a_backlink() {
    let (_a, mut a) = vault();
    let (_b, mut b) = vault();
    let folder_dir = tempfile::tempdir().unwrap();
    let folder = FolderStore::new(folder_dir.path());
    let params = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };
    let key = VaultFile::create("pw", params).1;
    let target = note(&mut a, "Plan", "");
    let src = note(&mut a, "a", "[[Plan]]");
    a.sync(&folder, &key, "A").unwrap();
    b.sync(&folder, &key, "B").unwrap();
    assert_eq!(sources(&mut b, &target), [src]);
}

#[test]
fn backlinks_answer_fast_in_a_big_vault() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Hub", "");
    // Rows only, put in beside the open vault: the 300 that link through `upsert`, the other
    // 9,700 straight into the tables (each `upsert` reads the whole search table to replace).
    let path = Store::open(dir.path()).unwrap().index_path();
    let index = Index::open(&path).unwrap();
    let filler = "lorem ipsum dolor sit amet ".repeat(150);
    let mut meta = v.note(&target).unwrap().0;
    for i in 0..300 {
        meta.id = format!("hub{i}");
        let body = format!("{filler}\n[[Hub]]");
        index.upsert(&meta, &body, "", "", None, None).unwrap();
    }
    let mut db = rusqlite::Connection::open(&path).unwrap();
    let tx = db.transaction().unwrap();
    let body = format!("{filler}\n[[Elsewhere]]");
    for i in 0..9_700 {
        meta.id = format!("row{i}");
        let json = serde_json::to_string(&meta).unwrap();
        tx.execute(
            "INSERT INTO notes(id, meta_json, pinned, trashed, updated_at, snippet)
             VALUES (?, ?, 0, 0, 0, '')",
            [&meta.id, &json],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO notes_fts(id, title, body, image_text, transcript)
             VALUES (?, '', ?, '', '')",
            [&meta.id, &body],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO links(src, target) VALUES (?, 'elsewhere')",
            [&meta.id],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    let start = Instant::now();
    let found = v.backlinks(&target).unwrap();
    // The aim is well under a second; a busy Mac gets room. The query plan has its own test.
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(found.len(), 300);
}

fn mentions(v: &mut Vault, id: &str) -> Vec<String> {
    let found = v.unlinked_mentions(id).unwrap();
    found.into_iter().map(|b| b.id).collect()
}

#[test]
fn mentions_leave_out_linked_notes_and_the_note_itself() {
    let (_d, mut v) = vault();
    v.set_now_for_tests(Some(1_000));
    let target = note(&mut v, "Encryption design", "the encryption design");
    let old = note(&mut v, "Old", "our encryption design, again");
    note(&mut v, "Linked", "encryption design [[Encryption design]]");
    let gone = note(&mut v, "Gone", "encryption design");
    v.trash_note(&gone).unwrap();
    v.set_now_for_tests(Some(2_000));
    let new = note(&mut v, "New", "# Keys\nSee Encryption Design today.");
    let found = v.unlinked_mentions(&target).unwrap();
    assert_eq!(
        found.iter().map(|b| b.id.clone()).collect::<Vec<_>>(),
        [new, old]
    );
    assert_eq!(
        (
            found[0].before.as_str(),
            found[0].hit.as_str(),
            found[0].after.as_str()
        ),
        ("See ", "Encryption Design", " today.")
    );
    v.trash_note(&target).unwrap();
    assert!(mentions(&mut v, &target).is_empty());
}

#[test]
fn a_mention_must_match_letters_not_just_words() {
    let (_d, mut v) = vault();
    let cafe = note(&mut v, "Café", "");
    let design = note(&mut v, "Encryption design", "");
    note(&mut v, "a", "Cafe and encryption\ndesign");
    assert!(mentions(&mut v, &cafe).is_empty());
    assert!(mentions(&mut v, &design).is_empty());
}

#[test]
fn a_mention_in_either_unicode_form_is_found_and_linked() {
    let nfc = "Thi\u{1EBF}t k\u{1EBF}";
    let nfd = "Thie\u{302}\u{301}t ke\u{302}\u{301}";
    // Korean: the search doesn't compose it, so it is asked for both forms.
    let hangul = "\u{D55C}\u{AE00}\u{B178}\u{D2B8}";
    let jamo = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}\u{1102}\u{1169}\u{1110}\u{1173}";
    for (title, text) in [(nfd, nfc), (nfc, nfd), (hangul, jamo), (jamo, hangul)] {
        let (_d, mut v) = vault();
        let target = note(&mut v, title, "");
        let src = note(&mut v, "a", &format!("👋 {text} mới"));
        assert_eq!(v.unlinked_mentions(&target).unwrap()[0].hit, text);
        assert!(v.link_mention(&src, &target).unwrap());
        assert_eq!(v.note(&src).unwrap().1, format!("👋 [[{text}]] mới"));
        assert_eq!(sources(&mut v, &target), [src]);
    }
}

#[test]
fn titles_with_search_syntax_are_safe() {
    let (_d, mut v) = vault();
    for title in [
        "say \"hi\" now",
        "a* OR b",
        "title:x",
        "NEAR(a b)",
        "C++",
        "???",
        "🚀🚀🚀",
        "a [b] c",
    ] {
        let target = note(&mut v, title, "");
        let src = note(&mut v, "src", &format!("x {title} y"));
        let found = mentions(&mut v, &target);
        let linked = v.link_mention(&src, &target).unwrap();
        match title {
            // No words for the search to find.
            "???" | "🚀🚀🚀" => {}
            "a [b] c" => assert!(found.is_empty() && !linked),
            _ => assert!(found == [src] && linked, "{title}"),
        }
    }
}

#[test]
fn short_titles_have_no_mentions() {
    let (_d, mut v) = vault();
    let go = note(&mut v, " Go ", "");
    let ete = note(&mut v, "e\u{301}te\u{301}", "");
    let src = note(&mut v, "a", "Go in été");
    assert!(mentions(&mut v, &go).is_empty());
    assert!(!v.link_mention(&src, &go).unwrap());
    assert_eq!(mentions(&mut v, &ete), [src]);
}

#[test]
fn linking_wraps_the_mention_and_keeps_its_spelling() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Encryption design", "Encryption design");
    let src = note(&mut v, "a", "👋 See ENCRYPTION design.");
    assert!(!v.link_mention(&target, &target).unwrap());
    assert_eq!(mentions(&mut v, &target), std::slice::from_ref(&src));
    assert!(v.link_mention(&src, &target).unwrap());
    assert_eq!(v.note(&src).unwrap().1, "👋 See [[ENCRYPTION design]].");
    assert!(mentions(&mut v, &target).is_empty());
    assert_eq!(sources(&mut v, &target), std::slice::from_ref(&src));
    assert!(!v.link_mention(&src, &target).unwrap());

    let trashed = note(&mut v, "b", "encryption design");
    v.trash_note(&trashed).unwrap();
    assert!(!v.link_mention(&trashed, &target).unwrap());
    assert_eq!(v.note(&trashed).unwrap().1, "encryption design");
}

#[test]
fn linking_is_one_version_and_merges_with_typing() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Plan", "");
    v.set_now_for_tests(Some(1_000));
    let src = note(&mut v, "a", "the plan is");
    let (_, base) = v.note_with_version(&src).unwrap();
    let versions = v.history(&src, None).unwrap().len();
    // Later than a version's gap, so the link is a version of its own.
    v.set_now_for_tests(Some(1_000_000));
    assert!(v.link_mention(&src, &target).unwrap());
    assert_eq!(v.history(&src, None).unwrap().len(), versions + 1);
    let typed = TextChange {
        from: 11,
        to: 11,
        insert: " good".into(),
    };
    v.apply_edit_at(&src, &[typed], Some(&base)).unwrap();
    assert_eq!(v.note(&src).unwrap().1, "the [[plan]] is good");
}

#[test]
fn a_common_word_gives_at_most_two_hundred_mentions() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "meeting", "");
    let path = Store::open(dir.path()).unwrap().index_path();
    let index = Index::open(&path).unwrap();
    let mut meta = v.note(&target).unwrap().0;
    for i in 0..10_000 {
        meta.id = format!("row{i:05}");
        index.upsert(&meta, "meeting", "", "", None, None).unwrap();
    }
    let start = Instant::now();
    let found = v.unlinked_mentions(&target).unwrap();
    // The aim is well under a second; a busy Mac gets room.
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(found.len(), MENTIONS_MAX);
    assert_eq!(found[0].id, "row09999");
}

#[test]
fn a_nul_in_a_title_or_a_search_is_no_error() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Plan\0 B", "");
    note(&mut v, "a", "Plan B");
    assert!(mentions(&mut v, &target).is_empty());
    v.search("Plan\0 B").unwrap();
    v.search("\"Plan\0 B\"").unwrap();
}

#[test]
fn a_template_is_neither_source_nor_target() {
    let (_d, mut v) = vault();
    let beta = note(&mut v, "Beta", "");
    let template = note(&mut v, "Alpha", "[[Beta]] and Alpha");
    let other = note(&mut v, "Gamma", "[[Alpha]]");
    let namer = note(&mut v, "Delta", "Alpha");
    let src = note(&mut v, "Epsilon", "Beta");
    let plain = note(&mut v, "and Alpha", "");
    v.set_template(&template, true).unwrap();

    assert!(sources(&mut v, &beta).is_empty());
    assert_eq!(mentions(&mut v, &beta), std::slice::from_ref(&src));
    assert!(sources(&mut v, &template).is_empty());
    assert!(mentions(&mut v, &template).is_empty());
    assert!(!v.link_mention(&namer, &template).unwrap());
    assert!(mentions(&mut v, &plain).is_empty());
    assert!(!v.link_mention(&template, &plain).unwrap());
    assert_eq!(v.note(&template).unwrap().1, "[[Beta]] and Alpha");

    v.set_template(&template, false).unwrap();
    assert_eq!(sources(&mut v, &beta), std::slice::from_ref(&template));
    assert_eq!(sources(&mut v, &template), std::slice::from_ref(&other));
    assert_eq!(mentions(&mut v, &template), std::slice::from_ref(&namer));
    assert_eq!(mentions(&mut v, &plain), std::slice::from_ref(&template));
    assert!(v.link_mention(&template, &plain).unwrap());
}
