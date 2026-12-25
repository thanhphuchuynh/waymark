use waymark_core::crypto::{KdfParams, VaultFile};
use waymark_core::*;

const T: i64 = 1_700_000_000_000;
const MIN: i64 = 60_000;

fn vault() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    v.set_time_zone("UTC").unwrap();
    v.set_device_name("Mac A");
    (d, v)
}

/// Replaces the note's text at `at`.
fn write(v: &mut Vault, id: &str, at: i64, text: &str) {
    v.set_now_for_tests(Some(at));
    let to = v.note(id).unwrap().1.encode_utf16().count();
    let insert = text.into();
    (v.apply_edit(
        id,
        &[TextChange {
            from: 0,
            to,
            insert,
        }],
    ))
    .unwrap();
}

fn append(v: &mut Vault, id: &str, at: i64, text: &str) {
    v.set_now_for_tests(Some(at));
    let end = v.note(id).unwrap().1.encode_utf16().count();
    let insert = text.into();
    (v.apply_edit(
        id,
        &[TextChange {
            from: end,
            to: end,
            insert,
        }],
    ))
    .unwrap();
}

fn texts(v: &mut Vault, id: &str) -> Vec<String> {
    let all = v.history(id, None).unwrap();
    (all.iter())
        .map(|x| v.version_text(id, &x.version).unwrap())
        .collect()
}

#[test]
fn restoring_keeps_the_text_typed_seconds_ago() {
    let (_d, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, "Plan").unwrap();
    let tags = MetaPatch {
        tags: Some(vec!["work".into()]),
        ..Default::default()
    };
    v.update_meta(&id, &tags).unwrap();
    write(&mut v, &id, T, "one");
    write(&mut v, &id, T + 10 * MIN, "two");
    let one = v.history(&id, None).unwrap()[1].version.clone();
    let line = |kind, text: &str| DiffLine {
        kind,
        text: text.into(),
    };
    assert_eq!(
        v.version_changes(&id, &one).unwrap(),
        [line(DiffKind::Removed, "one"), line(DiffKind::Added, "two")]
    );
    let restored = T + 10 * MIN + 5000;
    v.set_now_for_tests(Some(restored));
    let meta = v.restore_version(&id, &one).unwrap();
    assert_eq!(meta.updated_at, restored);
    assert_eq!(
        (meta.title.as_str(), &meta.tags[..]),
        ("Plan", &["work".to_string()][..])
    );
    assert_eq!(v.note(&id).unwrap().1, "one");
    assert_eq!(texts(&mut v, &id), ["one", "two", "one"]);
}

#[test]
fn restoring_the_current_text_adds_nothing() {
    let (_d, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    write(&mut v, &id, T, "one");
    write(&mut v, &id, T + 10 * MIN, "two");
    write(&mut v, &id, T + 20 * MIN, "one");
    let before = (
        v.history(&id, None).unwrap(),
        v.note_with_version(&id).unwrap(),
    );
    let updated = v.note(&id).unwrap().0.updated_at;
    v.set_now_for_tests(Some(T + 30 * MIN));
    // The newest version, and an older one with the same text.
    for i in [0, 2] {
        let meta = v.restore_version(&id, &before.0[i].version).unwrap();
        assert_eq!(meta.updated_at, updated);
    }
    let after = (
        v.history(&id, None).unwrap(),
        v.note_with_version(&id).unwrap(),
    );
    assert_eq!(after, before);
}

#[test]
fn restoring_a_note_in_the_trash_leaves_it_there() {
    let (_d, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    write(&mut v, &id, T, "one");
    write(&mut v, &id, T + 10 * MIN, "two");
    v.trash_note(&id).unwrap();
    let one = v.history(&id, None).unwrap()[1].version.clone();
    assert!(v.restore_version(&id, &one).unwrap().trashed);
    assert_eq!(v.note(&id).unwrap().1, "one");
}

#[test]
fn history_pages_by_two_hundred() {
    let (_d, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    for i in 0..450 {
        append(&mut v, &id, T + i * 6 * MIN, &format!("line {i}\n"));
    }
    let mut all: Vec<NoteVersion> = vec![];
    for expected in [200, 200, 50, 0] {
        let before = all.last().map(|x| x.version.clone());
        let page = v.history(&id, before.as_deref()).unwrap();
        assert_eq!(page.len(), expected);
        all.extend(page);
    }
    for (i, x) in all.iter().rev().enumerate() {
        assert_eq!(x.at, Some(T + i as i64 * 6 * MIN));
        assert_eq!((x.added, x.removed), (1, 0), "version {i}");
        assert_eq!(x.device.as_deref(), Some("Mac A"));
    }
    let oldest = v.version_text(&id, &all[449].version).unwrap();
    assert_eq!(oldest, "line 0\n");
}

#[test]
fn a_bad_version_is_an_error_not_a_panic() {
    let (_d, mut v) = vault();
    let (id, other) = (
        v.create_note(None).unwrap().id,
        v.create_note(None).unwrap().id,
    );
    write(&mut v, &id, T, "mine");
    write(&mut v, &other, T, "secret");
    let foreign = v.history(&other, None).unwrap()[0].version.clone();
    for bad in ["", "zz", foreign.as_str()] {
        for e in [
            v.history(&id, Some(bad)).unwrap_err(),
            v.version_text(&id, bad).unwrap_err(),
            v.version_changes(&id, bad).unwrap_err(),
            v.restore_version(&id, bad).unwrap_err(),
        ] {
            assert!(
                matches!(&e, Error::Invalid(m) if m == "That version isn't in this note's history"),
                "{bad:?}: {e}"
            );
        }
    }
    assert_eq!(v.note(&id).unwrap().1, "mine");
    assert_eq!(v.history(&id, None).unwrap().len(), 1);
}

#[test]
fn both_devices_show_the_same_history() {
    let ((_a, mut a), (_b, mut b)) = (vault(), vault());
    b.set_device_name("Mac B");
    let dir = tempfile::tempdir().unwrap();
    let folder = FolderStore::new(dir.path());
    let params = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };
    let key = VaultFile::create("pw", params).1;
    // Sync sends what was edited since its last round, by the real clock: noon tomorrow.
    const DAY: i64 = 24 * 60 * MIN;
    let start = (now_ms() / DAY + 1) * DAY + DAY / 2;
    let id = a.create_note(None).unwrap().id;
    write(&mut a, &id, start, "one\n");
    a.sync(&folder, &key, "Mac A").unwrap();
    b.sync(&folder, &key, "Mac B").unwrap();
    for i in 1..5 {
        let at = start + i * 2 * MIN;
        append(&mut b, &id, at, &format!("b{i}\n"));
        b.sync(&folder, &key, "Mac B").unwrap();
        a.sync(&folder, &key, "Mac A").unwrap();
        append(&mut a, &id, at + 20_000, &format!("a{i}\n"));
        append(&mut a, &id, at + 40_000, &format!("a{i} more\n"));
        a.sync(&folder, &key, "Mac A").unwrap();
        b.sync(&folder, &key, "Mac B").unwrap();
    }
    let list = |v: &mut Vault| -> Vec<_> {
        (v.history(&id, None).unwrap().into_iter())
            .map(|x| (x.at, x.device, x.added, x.removed))
            .collect()
    };
    let ours = list(&mut a);
    assert_eq!(ours.len(), 9);
    assert_eq!(ours, list(&mut b));
    assert_eq!(texts(&mut a, &id), texts(&mut b, &id));
}

#[test]
fn history_survives_reopening_the_vault() {
    let (d, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    write(&mut v, &id, T, "one");
    write(&mut v, &id, T + 10 * MIN, "two");
    let one = v.history(&id, None).unwrap()[1].version.clone();
    v.restore_version(&id, &one).unwrap();
    let before = v.history(&id, None).unwrap();
    assert_eq!(before.len(), 3);
    drop(v);
    let mut v = Vault::open(d.path()).unwrap();
    v.set_time_zone("UTC").unwrap();
    assert_eq!(v.history(&id, None).unwrap(), before);
    assert_eq!(texts(&mut v, &id), ["one", "two", "one"]);
}
