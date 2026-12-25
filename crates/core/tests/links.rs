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
