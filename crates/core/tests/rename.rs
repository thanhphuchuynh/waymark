use std::time::{Duration, Instant};

use waymark_core::*;

const T: i64 = 1_700_000_000_000;

fn vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    (dir, v)
}

fn note(v: &mut Vault, title: &str, body: &str) -> String {
    let new = NewNote {
        title: title.into(),
        body: body.into(),
        ..Default::default()
    };
    v.create_complete_note(&new).unwrap().id
}

fn body(v: &mut Vault, id: &str) -> String {
    v.note(id).unwrap().1
}

/// Replaces the first `old` in the note's text, as typing does.
fn replace(v: &mut Vault, id: &str, old: &str, new: &str) {
    let text = body(v, id);
    let start = text.find(old).unwrap();
    let from = text[..start].encode_utf16().count();
    let change = TextChange {
        from,
        to: from + old.encode_utf16().count(),
        insert: new.into(),
    };
    v.apply_edit(id, &[change]).unwrap();
}

/// Renames the note and changes the links to it.
fn rename(v: &mut Vault, id: &str, new: &str) -> Vec<LinkEdit> {
    let old = v.note(id).unwrap().0.title;
    v.set_title(id, new).unwrap();
    v.rename_links(id, &old).unwrap()
}

/// `n` notes put straight into a closed vault's folder: each save would wait for the disk.
fn written(dir: &tempfile::TempDir, n: usize, body: &str) {
    for i in 0..n {
        let mut doc = NoteDoc::new(&format!("note{i}"), None, T);
        doc.set_body(body, T);
        let file = dir.path().join(format!("notes/note{i}.loro"));
        std::fs::write(file, doc.snapshot()).unwrap();
    }
}

fn ids(edits: &[LinkEdit]) -> Vec<&str> {
    let mut ids: Vec<&str> = edits.iter().map(|e| e.id.as_str()).collect();
    ids.sort();
    ids
}

#[test]
fn only_whole_links_outside_code_change() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let rest = "`[[Old]]`, [[Old|alias]], [[Old#Part]], [[Older]]\n```\n[[Old]]\n```\nOld";
    let src = note(&mut v, "a", &format!("👋 [[Old]] and [[ OLD ]], {rest}"));
    let edits = rename(&mut v, &target, " New ");
    assert_eq!(
        body(&mut v, &src),
        format!("👋 [[New]] and [[New]], {rest}")
    );
    assert_eq!(edits.len(), 1);
    assert_eq!(
        (edits[0].id.as_str(), edits[0].title.as_str()),
        (&*src, "New")
    );
    let undo = |from, insert: &str| TextChange {
        from,
        to: from + 3,
        insert: insert.into(),
    };
    assert_eq!(edits[0].undo, [undo(5, "Old"), undo(17, " OLD ")]);
    assert_eq!(edits[0].version, v.note_with_version(&src).unwrap().1);
    // Their links are found again under the new title.
    assert_eq!(v.backlinks(&target).unwrap()[0].id, src);
}

#[test]
fn either_unicode_form_matches() {
    let nfc = "Thi\u{1EBF}t k\u{1EBF}";
    let nfd = "Thie\u{302}\u{301}t ke\u{302}\u{301}";
    for (title, link) in [(nfc, nfd), (nfd, nfc)] {
        let (_d, mut v) = vault();
        let target = note(&mut v, title, "");
        let src = note(&mut v, "a", &format!("xem [[{link}]] và [[{title}]]."));
        let edits = rename(&mut v, &target, "Bản vẽ");
        assert_eq!(body(&mut v, &src), "xem [[Bản vẽ]] và [[Bản vẽ]].");
        assert_eq!(
            v.undo_rename_links(&edits).unwrap(),
            std::slice::from_ref(&src)
        );
        assert_eq!(
            body(&mut v, &src),
            format!("xem [[{link}]] và [[{title}]].")
        );
    }
}

#[test]
fn a_rename_that_breaks_no_link_changes_nothing() {
    let text = "[[Plan]] [[Thi\u{1EBF}t]] [[]] [[ ]]";
    let (_d, mut v) = vault();
    let src = note(&mut v, "a", text);
    let version = v.note_with_version(&src).unwrap().1;

    // The same title to a link.
    let plan = note(&mut v, "Plan", "");
    assert!(rename(&mut v, &plan, " PLAN ").is_empty());
    let design = note(&mut v, "Thi\u{1EBF}t", "");
    assert!(rename(&mut v, &design, "Thie\u{302}\u{301}t").is_empty());
    // It had no title before.
    let blank = note(&mut v, " ", "");
    assert!(rename(&mut v, &blank, "B").is_empty());
    // The links lead to another note with the old title.
    let other = note(&mut v, "plan", "");
    assert!(rename(&mut v, &plan, "Roadmap").is_empty());
    // A note in the Trash, or a template.
    v.trash_note(&other).unwrap();
    assert!(rename(&mut v, &other, "Gone").is_empty());
    let template = note(&mut v, "Plan", "");
    v.set_template(&template, true).unwrap();
    assert!(rename(&mut v, &template, "Form").is_empty());
    assert_eq!(v.note_with_version(&src).unwrap(), (text.into(), version));

    // No link leads to a note in the Trash or to a template.
    let ways: [fn(&mut Vault, &str) -> Result<NoteMeta>; 2] =
        [Vault::trash_note, |v, id| v.set_template(id, true)];
    for away in ways {
        let one = note(&mut v, "Same", "");
        let two = note(&mut v, "same", "");
        let src = note(&mut v, "b", "[[Same]]");
        assert!(rename(&mut v, &one, "New").is_empty());
        away(&mut v, &two).unwrap();
        assert_eq!(ids(&v.rename_links(&one, "Same").unwrap()), [&src]);
        assert_eq!(body(&mut v, &src), "[[New]]");
    }
}

#[test]
fn a_title_a_link_cannot_hold_changes_nothing() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let src = note(&mut v, "a", "[[Old]]");
    for title in ["", "  ", "a [b]", "a]", "a|b", "a`b", "a\nb"] {
        v.set_title(&target, title).unwrap();
        assert!(v.rename_links(&target, "Old").unwrap().is_empty());
        assert_eq!(body(&mut v, &src), "[[Old]]", "{title:?}");
    }
    v.set_title(&target, "New").unwrap();
    assert_eq!(ids(&v.rename_links(&target, "Old").unwrap()), [&src]);
}

#[test]
fn templates_and_the_note_itself_are_changed() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Old", "me: [[Old]]");
    let template = note(&mut v, "Weekly", "{{date}} [[Old]]");
    v.set_template(&template, true).unwrap();
    let other = note(&mut v, "Daily", "{{date}}");
    v.set_template(&other, true).unwrap();
    let gone = note(&mut v, "a", "[[Old]]");
    v.trash_note(&gone).unwrap();
    let edits = rename(&mut v, &target, "New");
    let mut want = [target.as_str(), template.as_str()];
    want.sort();
    assert_eq!(ids(&edits), want);
    assert_eq!(body(&mut v, &target), "me: [[New]]");
    assert_eq!(body(&mut v, &template), "{{date}} [[New]]");
    assert_eq!(body(&mut v, &gone), "[[Old]]");
}

#[test]
fn each_note_gets_one_version_of_its_own() {
    let (_d, mut v) = vault();
    v.set_device_name("Mac A");
    v.set_time_zone("UTC").unwrap();
    v.set_now_for_tests(Some(T));
    let target = note(&mut v, "Old", "");
    let src = v.create_note(None).unwrap().id;
    let typed = TextChange {
        from: 0,
        to: 0,
        insert: "see [[Old]] and [[old]]".into(),
    };
    v.apply_edit(&src, &[typed]).unwrap();
    v.set_now_for_tests(Some(T + 10_000));
    rename(&mut v, &target, "New");
    let all = v.history(&src, None).unwrap();
    assert_eq!(all.len(), 2);
    let newest = &all[0];
    assert_eq!(newest.at, Some(T + 10_000));
    assert_eq!(newest.device.as_deref(), Some("Mac A"));
    assert_eq!(newest.agent, None);
    assert_eq!((newest.added, newest.removed), (1, 1));
    assert_eq!(
        v.version_text(&src, &all[1].version).unwrap(),
        "see [[Old]] and [[old]]"
    );
    assert_eq!(v.note(&src).unwrap().0.updated_at, T + 10_000);

    v.set_now_for_tests(Some(T + 60_000));
    replace(&mut v, &src, "see", "read");
    let all = v.history(&src, None).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(
        v.version_text(&src, &all[1].version).unwrap(),
        "see [[Old]] and [[old]]"
    );
}

#[test]
fn undo_puts_back_the_spelling_and_keeps_typing() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let src = note(&mut v, "a", "[[New]] [[ OLD ]]");
    let edits = rename(&mut v, &target, "New");
    assert_eq!(body(&mut v, &src), "[[New]] [[New]]");
    let end = "[[New]] [[New]]".len();
    let typed = |from, insert: &str| TextChange {
        from,
        to: from,
        insert: insert.into(),
    };
    v.apply_edit(&src, &[typed(0, "typed "), typed(end, " end")])
        .unwrap();
    assert_eq!(
        v.undo_rename_links(&edits).unwrap(),
        std::slice::from_ref(&src)
    );
    let want = "typed [[New]] [[ OLD ]] end";
    assert_eq!(body(&mut v, &src), want);
    assert_eq!(v.note(&target).unwrap().0.title, "New");
    // Once is enough.
    assert!(v.undo_rename_links(&edits).unwrap().is_empty());
    v.flush().unwrap();
    drop(v);
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(body(&mut v, &src), want);
}

#[test]
fn undo_leaves_a_note_whose_link_is_gone() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let cut = note(&mut v, "a", "one [[Old]] two [[Old]] three");
    // As many links as before, but the changed one isn't where it was.
    let moved = note(&mut v, "b", "[[Old]] first\nsecond\n");
    let kept = note(&mut v, "c", "[[Old]]");
    let edits = rename(&mut v, &target, "New");
    assert_eq!(edits.len(), 3);
    replace(&mut v, &cut, "[[New]]", "");
    replace(&mut v, &moved, "[[New]] first\n", "");
    replace(&mut v, &moved, "second\n", "second\n[[New]] first\n");
    let before = [&cut, &moved].map(|id| v.note_with_version(id).unwrap());
    assert_eq!(
        v.undo_rename_links(&edits).unwrap(),
        std::slice::from_ref(&kept)
    );
    assert_eq!(
        [&cut, &moved].map(|id| v.note_with_version(id).unwrap()),
        before
    );
    assert_eq!(body(&mut v, &kept), "[[Old]]");
}

/// Which of two texts typed at one place comes first is chance: every note either goes back
/// right or stays as it is.
#[test]
fn undo_breaks_no_link_typed_in_front_of_a_changed_title() {
    // With the second, one link more leads to Old and one fewer to New also when it goes wrong.
    for typed in ["Other]] and [[", "]] and [["] {
        let (dir, mut v) = vault();
        let target = note(&mut v, "Old", "");
        drop(v);
        written(&dir, 60, "see [[Old]] now");
        let mut v = Vault::open(dir.path()).unwrap();
        let edits = rename(&mut v, &target, "New");
        assert_eq!(edits.len(), 60);
        for e in &edits {
            let change = TextChange {
                from: 6,
                to: 6,
                insert: typed.into(),
            };
            v.apply_edit(&e.id, &[change]).unwrap();
        }
        let undone = v.undo_rename_links(&edits).unwrap();
        assert!(!undone.is_empty());
        for e in &edits {
            let title = ["New", "Old"][undone.contains(&e.id) as usize];
            let want = format!("see [[{typed}{title}]] now");
            assert_eq!(body(&mut v, &e.id), want);
        }
    }
}

#[test]
fn an_update_and_its_undo_are_two_versions() {
    let (_d, mut v) = vault();
    v.set_device_name("Mac A");
    v.set_now_for_tests(Some(T));
    let target = note(&mut v, "Old", "");
    let src = note(&mut v, "a", "[[Old]]");
    v.set_now_for_tests(Some(T + 10_000));
    let edits = rename(&mut v, &target, "New");
    v.set_now_for_tests(Some(T + 15_000));
    v.undo_rename_links(&edits).unwrap();
    let all = v.history(&src, None).unwrap();
    let seen: Vec<_> = (all.iter())
        .map(|x| (x.at.unwrap() - T, x.device.as_deref(), x.added, x.removed))
        .collect();
    let mac = Some("Mac A");
    assert_eq!(
        seen,
        [(15_000, mac, 1, 1), (10_000, mac, 1, 1), (0, mac, 1, 0)]
    );
    let new = v.version_text(&src, &all[1].version).unwrap();
    assert_eq!(new, "[[New]]");
}

#[test]
fn undo_skips_notes_trashed_or_deleted_since() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let [trashed, deleted, kept] = ["a", "b", "c"].map(|t| note(&mut v, t, "[[Old]]"));
    let edits = rename(&mut v, &target, "New");
    assert_eq!(edits.len(), 3);
    v.trash_note(&deleted).unwrap();
    v.empty_trash().unwrap();
    v.trash_note(&trashed).unwrap();
    assert_eq!(
        v.undo_rename_links(&edits).unwrap(),
        std::slice::from_ref(&kept)
    );
    assert_eq!(body(&mut v, &trashed), "[[New]]");
    assert_eq!(body(&mut v, &kept), "[[Old]]");
    assert!(v.note(&deleted).is_err());
}

#[test]
fn a_note_that_cannot_be_read_is_skipped() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let [lost, kept] = ["a", "b"].map(|t| note(&mut v, t, "[[Old]]"));
    drop(v);
    let mut v = Vault::open(dir.path()).unwrap();
    std::fs::remove_file(dir.path().join(format!("notes/{lost}.loro"))).unwrap();
    let edits = rename(&mut v, &target, "New");
    assert_eq!(ids(&edits), [&kept]);
    assert_eq!(body(&mut v, &kept), "[[New]]");
}

/// The text is changed and will be saved: Undo and the open windows need to know.
#[test]
fn a_change_the_index_missed_is_still_told() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let src = note(&mut v, "a", "[[Old]]");
    v.set_title(&target, "New").unwrap();
    let path = Store::open(dir.path()).unwrap().index_path();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT, 'full'); END;",
    )
    .unwrap();
    let edits = v.rename_links(&target, "Old").unwrap();
    assert_eq!(body(&mut v, &src), "[[New]]");
    assert_eq!(ids(&edits), [&src]);
    assert_eq!(
        v.undo_rename_links(&edits).unwrap(),
        std::slice::from_ref(&src)
    );
    assert_eq!(body(&mut v, &src), "[[Old]]");
}

#[test]
fn the_setting_decides() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Old", "");
    let one = note(&mut v, "a", "[[Old]]");
    let two = note(&mut v, "b", "[[Old]] and [[old]]");
    v.set_title(&target, "New").unwrap();
    assert_eq!(v.on_rename(), OnRename::Ask);
    let ask = Renamed {
        ask: 2,
        edits: vec![],
    };
    assert_eq!(v.renamed(&target, "Old").unwrap(), Some(ask));

    v.set_on_rename(OnRename::Never).unwrap();
    assert_eq!(v.renamed(&target, "Old").unwrap(), Some(Renamed::default()));
    assert_eq!(body(&mut v, &one), "[[Old]]");
    assert_eq!(body(&mut v, &two), "[[Old]] and [[old]]");

    v.set_on_rename(OnRename::Always).unwrap();
    drop(v);
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.on_rename(), OnRename::Always);
    let done = v.renamed(&target, "Old").unwrap().unwrap();
    assert_eq!((done.ask, done.edits.len()), (0, 2));
    assert_eq!(body(&mut v, &one), "[[New]]");
    assert_eq!(body(&mut v, &two), "[[New]] and [[New]]");
    assert_eq!(v.undo_rename_links(&done.edits).unwrap().len(), 2);

    v.set_on_rename(OnRename::Ask).unwrap();
    assert_eq!(v.on_rename(), OnRename::Ask);
}

#[test]
fn nothing_to_ask_is_not_the_same_as_wait() {
    let (_d, mut v) = vault();
    let target = note(&mut v, "A", "");
    v.set_title(&target, "B").unwrap();
    assert_eq!(v.renamed(&target, "A").unwrap(), Some(Renamed::default()));

    let src = note(&mut v, "b", "[[A]]");
    for on in [OnRename::Always, OnRename::Never, OnRename::Ask] {
        v.set_on_rename(on).unwrap();
        for half in ["", "a [b]"] {
            v.set_title(&target, half).unwrap();
            assert_eq!(v.renamed(&target, "A").unwrap(), None, "{on:?} {half:?}");
        }
    }
    assert_eq!(body(&mut v, &src), "[[A]]");
    v.set_title(&target, "C").unwrap();
    assert_eq!(v.renamed(&target, "A").unwrap().unwrap().ask, 1);
    // Back to the first title: nothing is broken any more.
    v.set_title(&target, "a").unwrap();
    assert_eq!(v.renamed(&target, "A").unwrap(), Some(Renamed::default()));
}

#[test]
fn many_links_change_quickly() {
    let (dir, mut v) = vault();
    let target = note(&mut v, "Old", "");
    drop(v);
    written(&dir, 300, "see [[Old]]");
    let mut v = Vault::open(dir.path()).unwrap();
    let start = Instant::now();
    let edits = rename(&mut v, &target, "New");
    let took = start.elapsed();
    assert_eq!(edits.len(), 300);
    assert_eq!(body(&mut v, "note299"), "see [[New]]");
    assert!(took < Duration::from_secs(10), "{took:?}");
}
