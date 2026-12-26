use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use waymark_core::crypto::{KdfParams, VaultFile};
use waymark_core::*;

const PW: &str = "open sesame";
const T0: i64 = 1_000_000;

fn vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    (dir, v)
}

/// Sets up locking with `PW`, reopens the vault, and returns it locked with the recovery key.
fn set_up_and_reopen() -> (tempfile::TempDir, Vault, String) {
    let (dir, mut v) = vault();
    let recovery = v.set_up_lock(PW, None, None).unwrap().unwrap();
    drop(v);
    let v = Vault::open(dir.path()).unwrap();
    assert!(!v.is_unlocked());
    (dir, v, recovery)
}

fn key_id(v: &Vault) -> String {
    v.lock_status().keys[0].key_id.clone()
}

#[test]
fn set_up_returns_recovery_and_unlocks() {
    let (_d, mut v) = vault();
    let s = v.lock_status();
    assert!(!s.set_up && !s.unlocked && s.keys.is_empty());
    let recovery = v.set_up_lock(PW, Some("  the cave  "), None).unwrap();
    assert!(recovery.is_some());
    let s = v.lock_status();
    assert!(s.set_up && s.unlocked && v.is_unlocked());
    assert_eq!(s.keys.len(), 1);
    assert_eq!(s.keys[0].key_id.len(), 16);
    assert_eq!(s.keys[0].hint.as_deref(), Some("the cave"));
    assert!(s.keys[0].unlocked);
    assert_eq!(s.keys[0].notes, 0);
}

#[test]
fn set_up_with_an_existing_recovery_key() {
    let (_d, mut v) = vault();
    assert!(matches!(
        v.set_up_lock(PW, None, Some("nope")),
        Err(Error::Invalid(_))
    ));
    assert!(!v.lock_status().set_up);
    let recovery = waymark_core::crypto::new_recovery_key();
    assert_eq!(v.set_up_lock(PW, None, Some(&recovery)).unwrap(), None);
    v.lock_now().unwrap();
    v.unlock_recovery(&recovery).unwrap();
    assert!(v.is_unlocked());
}

#[test]
fn second_set_up_is_refused() {
    let (_d, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    assert!(matches!(
        v.set_up_lock(PW, None, None),
        Err(Error::Invalid(_))
    ));
    assert_eq!(v.lock_status().keys.len(), 1);
}

#[test]
fn short_password_refused() {
    let (_d, mut v) = vault();
    let short = |r: Result<()>| match r {
        Err(Error::Invalid(m)) => assert_eq!(m, "Use a lock password of at least 8 characters"),
        other => panic!("{other:?}"),
    };
    // 7 characters, though more than 8 bytes.
    short(v.set_up_lock("ééééééé", None, None).map(drop));
    assert!(!v.lock_status().set_up);
    v.set_up_lock("12345678", None, None).unwrap();
    short(v.change_lock_password("12345678", "1234567"));
}

#[test]
fn unlock_after_reopen_with_password() {
    let (_d, mut v, _) = set_up_and_reopen();
    let s = v.lock_status();
    assert!(s.set_up && !s.unlocked && !s.keys[0].unlocked);
    v.unlock(PW).unwrap();
    assert!(v.lock_status().keys[0].unlocked);
}

#[test]
fn unlock_with_recovery_after_reopen() {
    let (_d, mut v, recovery) = set_up_and_reopen();
    assert!(matches!(
        v.unlock_recovery(&waymark_core::crypto::new_recovery_key()),
        Err(Error::Invalid(_))
    ));
    assert!(!v.is_unlocked());
    v.unlock_recovery(&recovery).unwrap();
    assert!(v.is_unlocked());
}

#[test]
fn wrong_password_keeps_locked() {
    let (_d, mut v, _) = set_up_and_reopen();
    assert!(matches!(
        v.unlock("not the password"),
        Err(Error::Invalid(m)) if m == "Wrong lock password"
    ));
    assert!(!v.is_unlocked());
    assert!(v.lock_key_bytes(&key_id(&v)).is_none());
}

#[test]
fn unlock_with_key_round_trips_and_rejects_wrong_bytes() {
    let (_d, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = key_id(&v);
    let bytes = v.lock_key_bytes(&id).unwrap();
    v.lock_now().unwrap();
    assert!(!v.is_unlocked() && v.lock_key_bytes(&id).is_none());
    assert!(matches!(
        v.unlock_with_key(&id, [7; 32]),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        v.unlock_with_key("0000000000000000", bytes),
        Err(Error::Invalid(_))
    ));
    assert!(!v.is_unlocked());
    v.unlock_with_key(&id, bytes).unwrap();
    assert_eq!(v.lock_key_bytes(&id), Some(bytes));
}

#[test]
fn change_password_keeps_key_bytes() {
    let (_d, mut v) = vault();
    let recovery = v.set_up_lock(PW, None, None).unwrap().unwrap();
    let id = key_id(&v);
    let bytes = v.lock_key_bytes(&id).unwrap();
    assert!(matches!(
        v.change_lock_password("not the password", "new password"),
        Err(Error::Invalid(m)) if m == "Wrong lock password"
    ));
    v.change_lock_password(PW, "new password").unwrap();
    assert_eq!(v.lock_key_bytes(&id), Some(bytes));
    v.lock_now().unwrap();
    assert!(v.unlock(PW).is_err());
    v.unlock("new password").unwrap();
    assert_eq!(v.lock_key_bytes(&id), Some(bytes));
    v.lock_now().unwrap();
    v.unlock_recovery(&recovery).unwrap();
    assert_eq!(v.lock_key_bytes(&id), Some(bytes));
}

#[test]
fn idle_locks_after_five_minutes() {
    let (_d, mut v) = vault();
    v.set_now_for_tests(Some(T0));
    assert!(!v.lock_if_idle(T0 + LOCK_IDLE_MS).unwrap());
    v.set_up_lock(PW, None, None).unwrap();
    assert!(!v.lock_if_idle(T0 + 299_999).unwrap());
    assert!(v.is_unlocked());
    // Using a locked note starts the five minutes again.
    v.set_now_for_tests(Some(T0 + 200_000));
    v.touch_unlocked();
    assert!(!v.lock_if_idle(T0 + 300_001).unwrap());
    assert!(v.lock_if_idle(T0 + 500_001).unwrap());
    assert!(!v.is_unlocked());
    // So does each unlock.
    v.set_now_for_tests(Some(T0 + 900_000));
    v.unlock(PW).unwrap();
    assert!(!v.lock_if_idle(T0 + 1_199_999).unwrap());
    assert!(v.lock_if_idle(T0 + 1_200_001).unwrap());
}

#[test]
fn lock_now_saves_unsaved_typing() {
    let (dir, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    let typing = TextChange {
        from: 0,
        to: 0,
        insert: "typed".into(),
    };
    v.apply_edit(&id, &[typing]).unwrap();
    assert!(v.has_unsaved());
    v.lock_now().unwrap();
    assert!(!v.has_unsaved());
    assert_eq!(
        Vault::open(dir.path()).unwrap().note(&id).unwrap().1,
        "typed"
    );
}

#[test]
fn two_keys_unlock_by_their_own_password() {
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let mut a = Vault::open(dirs[0].path()).unwrap();
    let mut b = Vault::open(dirs[1].path()).unwrap();
    a.set_now_for_tests(Some(1_000));
    a.set_up_lock("first password", None, None).unwrap();
    b.set_now_for_tests(Some(2_000));
    b.set_up_lock("second password", None, None).unwrap();
    a.lock_now().unwrap();
    let folder = FolderStore::new(dirs[2].path());
    let kdf = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };
    let key = VaultFile::create("pw", kdf).1;
    b.sync(&folder, &key, "B").unwrap();
    a.sync(&folder, &key, "A").unwrap();

    let keys = a.lock_status().keys;
    assert_eq!(keys.len(), 2, "oldest first");
    a.unlock("second password").unwrap();
    let unlocked: Vec<bool> = a.lock_status().keys.iter().map(|k| k.unlocked).collect();
    assert_eq!(unlocked, [false, true]);
    a.unlock("first password").unwrap();
    assert!(a.lock_status().keys.iter().all(|k| k.unlocked));
}

/// Makes writing into `dir` fail while `f` runs.
fn read_only<T>(dir: &Path, f: impl FnOnce() -> T) -> T {
    let mode = |m| std::fs::set_permissions(dir, Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let out = f();
    mode(0o755);
    out
}

#[test]
fn lock_now_locks_even_when_saving_fails() {
    let (dir, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    v.set_up_lock(PW, None, None).unwrap();
    let typing = TextChange {
        from: 0,
        to: 0,
        insert: "typed".into(),
    };
    v.apply_edit(&id, &[typing]).unwrap();
    assert!(read_only(&dir.path().join("notes"), || v.lock_now()).is_err());
    assert!(!v.is_unlocked());
    assert!(v.has_unsaved(), "kept for the next flush");
    v.flush().unwrap();
}

#[test]
fn failed_set_up_leaves_no_record() {
    let (dir, mut v) = vault();
    assert!(read_only(dir.path(), || v.set_up_lock(PW, None, None)).is_err());
    assert!(!v.lock_status().set_up && !v.is_unlocked());
    v.set_up_lock(PW, None, None).unwrap();
    assert_eq!(v.lock_status().keys.len(), 1);
}

#[test]
fn failed_password_change_keeps_the_old_one() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, Some("the cave"), None).unwrap();
    v.lock_now().unwrap();
    let change = read_only(dir.path(), || v.change_lock_password(PW, "new password"));
    assert!(change.is_err());
    assert_eq!(v.lock_status().keys[0].hint.as_deref(), Some("the cave"));
    assert!(v.unlock("new password").is_err());
    v.unlock(PW).unwrap();
}

#[test]
fn password_change_clears_the_hint() {
    let (_d, mut v) = vault();
    v.set_up_lock(PW, Some("the cave"), None).unwrap();
    v.change_lock_password(PW, "new password").unwrap();
    assert_eq!(v.lock_status().keys[0].hint, None);
}

#[test]
fn a_record_this_version_cannot_read_blocks_set_up() {
    let (dir, v) = vault();
    drop(v);
    let path = dir.path().join("workspace.loro");
    let doc = loro::LoroDoc::new();
    doc.get_map("lock_keys")
        .insert("0123456789abcdef", r#"{"format":2}"#)
        .unwrap();
    doc.commit();
    std::fs::write(&path, doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert!(v.lock_status().set_up, "so the apps don't offer Set Up");
    assert!(matches!(
        v.set_up_lock(PW, None, None),
        Err(Error::Invalid(m)) if m == "a lock password is already set"
    ));
}

fn ins(s: &str) -> Vec<TextChange> {
    vec![TextChange {
        from: 0,
        to: 0,
        insert: s.into(),
    }]
}

fn has(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Unlocked, with one locked note "Plans" in notebook "Work" whose body is "the zanzibar body".
fn locked_note() -> (tempfile::TempDir, Vault, String) {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let nb = v.create_notebook("Work", None).unwrap();
    let id = v.create_note(Some(&nb)).unwrap().id;
    v.set_title(&id, "Plans").unwrap();
    v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
    assert!(v.lock_note(&id).unwrap().locked);
    (dir, v, id)
}

fn reopen(dir: &Path, v: Vault) -> Vault {
    drop(v);
    Vault::open(dir).unwrap()
}

#[test]
fn locking_removes_a_notes_links() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let target = v.create_note(None).unwrap().id;
    v.set_title(&target, "Plans").unwrap();
    let id = v.create_note(None).unwrap().id;
    // Enough links to spread over several pages of the table and its indexes, among another
    // note's links that stay.
    let many = |word: &str| -> String {
        (0..600)
            .map(|i| format!("[[{word} ledger {i}]] "))
            .collect()
    };
    let other = v.create_note(None).unwrap().id;
    v.apply_edit(&other, &ins(&many("zebu"))).unwrap();
    v.apply_edit(
        &id,
        &ins(&format!("[[Plans]] [[quokka ledger]] {}", many("quokka"))),
    )
    .unwrap();
    v.flush().unwrap();
    let linked = |v: &mut Vault| !v.backlinks(&target).unwrap().is_empty();
    assert!(linked(&mut v));

    v.lock_note(&id).unwrap();
    assert!(!linked(&mut v), "even while unlocked");
    let index = Store::open(dir.path()).unwrap().index_path();
    let gone = || {
        for ext in ["", "-wal"] {
            if let Ok(bytes) = std::fs::read(format!("{}{ext}", index.display())) {
                assert!(!has(&bytes, b"quokka"), "index{ext}");
            }
        }
    };
    gone();
    v.lock_now().unwrap();
    assert!(!linked(&mut v));
    v.unlock(PW).unwrap();
    v.apply_edit(&id, &ins("more ")).unwrap();
    v.flush().unwrap();
    assert!(!linked(&mut v));
    gone();
    drop(v);
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", index.display()));
    }
    let mut v = Vault::open(dir.path()).unwrap();
    assert!(!linked(&mut v));
    gone();
    v.unlock(PW).unwrap();
    v.remove_lock(&id).unwrap();
    assert!(linked(&mut v));
}

#[test]
fn locking_scrubs_a_search_row_with_or_without_its_number() {
    for older in [false, true] {
        let (dir, mut v) = vault();
        v.set_up_lock(PW, None, None).unwrap();
        let id = v.create_note(None).unwrap().id;
        v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
        v.flush().unwrap();
        let path = Store::open(dir.path()).unwrap().index_path();
        let db = rusqlite::Connection::open(&path).unwrap();
        if older {
            // As an older build leaves the row.
            db.execute("UPDATE notes SET fts = NULL", []).unwrap();
        }
        drop(db);
        v.lock_note(&id).unwrap();
        for ext in ["", "-wal"] {
            if let Ok(bytes) = std::fs::read(format!("{}{ext}", path.display())) {
                assert!(!has(&bytes, b"zanzibar"), "older {older}: index{ext}");
            }
        }
    }
}

/// A crash in the middle of a write leaves its temporary file, with the note's text.
#[test]
fn a_locked_note_leaves_no_unfinished_plain_write() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
    v.flush().unwrap();
    let tmp = dir.path().join(format!("notes/{id}.loro.tmp"));
    std::fs::write(&tmp, "the zanzibar body").unwrap();
    v.lock_note(&id).unwrap();
    assert!(!tmp.exists(), "a lock");
    // Remove Lock cut short while it wrote the plain note, which is still locked then.
    drop(v);
    std::fs::write(&tmp, "the zanzibar body").unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert!(!tmp.exists(), "the next open");
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
}

#[test]
fn a_new_index_version_scrubs_what_the_old_one_held() {
    let (dir, v, id) = locked_note();
    drop(v);
    let path = Store::open(dir.path()).unwrap().index_path();
    // A version 3 index where a lock cut short left the note's text.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO notes_fts(id, title, body, image_text, transcript)
             VALUES ('{id}', '', 'the zanzibar body', '', '');
             PRAGMA user_version = 3;"
        ))
        .unwrap();
    assert!(has(&std::fs::read(&path).unwrap(), b"zanzibar"));
    let _v = Vault::open(dir.path()).unwrap();
    for ext in ["", "-wal"] {
        if let Ok(bytes) = std::fs::read(format!("{}{ext}", path.display())) {
            assert!(!has(&bytes, b"zanzibar"), "index{ext}");
        }
    }
}

fn assert_gone(index: &Path, word: &str) {
    for ext in ["", "-wal", "-shm"] {
        if let Ok(bytes) = std::fs::read(format!("{}{ext}", index.display())) {
            assert!(!has(&bytes, word.as_bytes()), "index{ext}");
        }
    }
}

/// The search index once had several pages and has about one now: merging its segments then
/// kept the words of deleted rows.
#[test]
fn locking_in_a_small_vault_leaves_no_words_in_the_index() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let write = |v: &mut Vault, body: &str| {
        let id = v.create_note(None).unwrap().id;
        v.apply_edit(&id, &ins(body)).unwrap();
        v.flush().unwrap();
        id
    };
    for i in 0..3 {
        write(&mut v, &format!("groceries{i} milk eggs"));
    }
    let long: Vec<String> = (0..3)
        .map(|n| {
            let words: Vec<_> = (0..1200).map(|i| format!("long{n}word{i}")).collect();
            write(&mut v, &words.join(" "))
        })
        .collect();
    for id in &long {
        v.lock_note(id).unwrap();
    }
    let secrets = [
        "hunter2password",
        "resignation",
        "zanzibar",
        "quokka",
        "xylophone",
        "umbrella",
    ];
    for secret in secrets {
        let id = write(&mut v, &format!("my {secret} stays here"));
        v.lock_note(&id).unwrap();
    }
    drop(v);
    let index = Store::open(dir.path()).unwrap().index_path();
    for word in secrets.into_iter().chain(["long0word", "long2word"]) {
        assert_gone(&index, word);
    }
    // What isn't locked is still found.
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.search("groceries1").unwrap().len(), 1);
}

#[test]
fn locking_every_note_leaves_no_words_in_the_index() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    // Different first letters: the index stores a word without what it shares with the last.
    let word = |i: u8| format!("{}secret{i}", char::from(b'a' + i));
    let ids: Vec<String> = (0..25)
        .map(|i| {
            let id = v.create_note(None).unwrap().id;
            let filler: Vec<_> = (0..200).map(|n| format!("{}{n}", word(i))).collect();
            v.apply_edit(&id, &ins(&filler.join(" "))).unwrap();
            v.flush().unwrap();
            id
        })
        .collect();
    for id in &ids {
        v.lock_note(id).unwrap();
    }
    drop(v);
    let index = Store::open(dir.path()).unwrap().index_path();
    for i in 0..25 {
        assert_gone(&index, &word(i));
    }
}

#[test]
fn locking_after_an_update_from_v0_1_0_leaves_no_text() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
    v.flush().unwrap();
    drop(v);
    let path = Store::open(dir.path()).unwrap().index_path();
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
    }
    // The index as v0.1.0 left it: no secure delete, and a note's earlier text in free pages.
    let long = "zanzibar ".repeat(5_000);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "PRAGMA journal_mode=WAL; PRAGMA secure_delete=OFF;
             CREATE TABLE notes(
               id TEXT PRIMARY KEY, meta_json TEXT NOT NULL, notebook_id TEXT, status TEXT,
               pinned INTEGER NOT NULL, trashed INTEGER NOT NULL, updated_at INTEGER NOT NULL,
               snippet TEXT NOT NULL);
             CREATE TABLE note_tags(id TEXT NOT NULL, tag TEXT NOT NULL);
             CREATE INDEX note_tags_id ON note_tags(id);
             CREATE TABLE dirty(id TEXT PRIMARY KEY);
             CREATE TABLE unsent(id TEXT PRIMARY KEY);
             CREATE VIRTUAL TABLE notes_fts USING fts5(id UNINDEXED, title, body, image_text,
               transcript, tokenize = 'unicode61 remove_diacritics 2');
             INSERT INTO notes_fts(id, body) VALUES ('{id}', '{long}');
             DELETE FROM notes_fts;
             INSERT INTO unsent(id) VALUES ('kept');
             PRAGMA user_version = 2;"
        ))
        .unwrap();
    assert!(has(&std::fs::read(&path).unwrap(), b"zanzibar"));
    let mut v = Vault::open(dir.path()).unwrap();
    v.unlock(PW).unwrap();
    v.lock_note(&id).unwrap();
    assert_gone(&path, "zanzibar");
    let kept: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT id FROM unsent WHERE id = 'kept'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, "kept");
}

/// v0.1.0's `waymark-mcp` can edit while the app is closed, and doesn't zero what it deletes.
#[test]
fn text_an_older_build_removed_leaves_the_index_at_the_next_open() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("a plain body")).unwrap();
    v.flush().unwrap();
    let path = Store::open(dir.path()).unwrap().index_path();
    // Goes up whenever the whole file is written anew.
    let rewrites = || -> i64 {
        rusqlite::Connection::open(&path)
            .unwrap()
            .query_row("PRAGMA schema_version", [], |r| r.get(0))
            .unwrap()
    };
    let before = rewrites();
    let v = reopen(dir.path(), v);
    assert_eq!(rewrites(), before, "the usual open doesn't pay for it");
    drop(v);
    // It wrote a word into the note and took it out again.
    let long = "zanzibar ".repeat(5_000);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "PRAGMA secure_delete=OFF;
             UPDATE notes SET fts = NULL, template = NULL;
             DELETE FROM notes_fts;
             INSERT INTO notes_fts(id, body) VALUES ('{id}', '{long}');
             DELETE FROM notes_fts;
             INSERT INTO notes_fts(id, body) VALUES ('{id}', 'a plain body');"
        ))
        .unwrap();
    assert!(has(&std::fs::read(&path).unwrap(), b"zanzibar"));
    let mut v = Vault::open(dir.path()).unwrap();
    assert_gone(&path, "zanzibar");
    let after = rewrites();
    v.unlock(PW).unwrap();
    v.lock_note(&id).unwrap();
    assert_gone(&path, "zanzibar");
    let _v = reopen(dir.path(), v);
    assert_eq!(rewrites(), after, "once is enough");
}

#[test]
fn locking_drops_a_stray_search_row() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
    v.flush().unwrap();
    let path = Store::open(dir.path()).unwrap().index_path();
    // As an older build's `remove`, cut short, leaves it: a search row and no note row.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute("DELETE FROM notes WHERE id = ?", [&id])
        .unwrap();
    v.lock_note(&id).unwrap();
    assert!(v.search("zanzibar").unwrap().is_empty());
    assert_gone(&path, "zanzibar");
}

#[test]
fn a_locked_note_shows_its_backlinks_without_the_key() {
    let (dir, mut v, id) = locked_note();
    let src = v.create_note(None).unwrap().id;
    v.apply_edit(&src, &ins("see [[plans]]")).unwrap();
    v.flush().unwrap();
    let mut v = reopen(dir.path(), v);
    assert!(!v.is_unlocked());
    let found = v.backlinks(&id).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, src);
}

#[test]
fn lock_seals_and_deletes_plain() {
    let (dir, mut v, id) = locked_note();
    let notes = dir.path().join("notes");
    assert!(!notes.join(format!("{id}.loro")).exists());
    let sealed = std::fs::read(notes.join(format!("{id}.locked"))).unwrap();
    assert!(!has(&sealed, b"zanzibar"));
    let (meta, body) = v.note(&id).unwrap();
    assert!(meta.locked);
    assert_eq!(
        (meta.title.as_str(), body.as_str()),
        ("Plans", "the zanzibar body")
    );
    assert_eq!(v.lock_status().keys[0].notes, 1);
    v.lock_now().unwrap();
    assert!(matches!(v.note(&id), Err(Error::NoteLocked(_))));
    // Already locked: nothing to do, no key needed.
    assert!(v.lock_note(&id).unwrap().locked);
    let mut v = reopen(dir.path(), v);
    assert!(matches!(v.note(&id), Err(Error::NoteLocked(_))));
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
}

#[test]
fn history_of_a_locked_note_needs_the_key() {
    let (dir, mut v, id) = locked_note();
    v.set_now_for_tests(Some(now_ms() + 600_000));
    v.apply_edit(&id, &ins("new ")).unwrap();
    let old = v.history(&id, None).unwrap()[1].version.clone();
    v.lock_now().unwrap();
    for e in [
        v.history(&id, None).unwrap_err(),
        v.version_text(&id, &old).unwrap_err(),
        v.version_changes(&id, &old).unwrap_err(),
        v.restore_version(&id, &old).unwrap_err(),
    ] {
        assert!(matches!(e, Error::NoteLocked(_)), "{e}");
    }
    v.unlock(PW).unwrap();
    assert_eq!(v.history(&id, None).unwrap().len(), 2);
    assert_eq!(v.version_text(&id, &old).unwrap(), "the zanzibar body");
    assert_eq!(v.version_changes(&id, &old).unwrap().len(), 2);
    let restored = now_ms() + 1_200_000;
    v.set_now_for_tests(Some(restored));
    let meta = v.restore_version(&id, &old).unwrap();
    assert!(meta.locked);
    assert_eq!(meta.updated_at, restored);
    v.flush().unwrap();
    let notes = dir.path().join("notes");
    let files: Vec<_> = (std::fs::read_dir(&notes).unwrap())
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(files, [format!("{id}.locked")]);
    let mut v = reopen(dir.path(), v);
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
    assert_eq!(v.history(&id, None).unwrap().len(), 3);
}

#[test]
fn meta_edits_while_locked_need_no_key() {
    let (dir, mut v, id) = locked_note();
    v.lock_now().unwrap();
    let home = v.create_notebook("Home", None).unwrap();
    v.set_title(&id, "Renamed").unwrap();
    let patch = MetaPatch {
        pinned: Some(true),
        notebook_id: Some(Some(home.clone())),
        ..Default::default()
    };
    v.update_meta(&id, &patch).unwrap();
    v.set_due(&id, Some("2027-01-05"), None).unwrap();
    v.trash_note(&id).unwrap();
    let mut v = reopen(dir.path(), v);
    let listed = v
        .list_notes(&NoteFilter {
            trashed: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(listed[0].meta.title, "Renamed");
    v.unlock(PW).unwrap();
    let (m, body) = v.note(&id).unwrap();
    assert_eq!(body, "the zanzibar body");
    assert_eq!(m.title, "Renamed");
    assert!(m.pinned && m.trashed && m.locked);
    assert_eq!(m.notebook_id, Some(home));
    assert_eq!(m.due.as_deref(), Some("2027-01-05"));
}

#[test]
fn lock_now_saves_unsaved_typing_in_a_locked_note() {
    let (dir, mut v, id) = locked_note();
    v.apply_edit(&id, &ins("new ")).unwrap();
    assert!(v.has_unsaved());
    v.lock_now().unwrap();
    let mut v = reopen(dir.path(), v);
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "new the zanzibar body");
}

#[test]
fn locked_typing_survives_a_failed_save_at_lock_now() {
    let (dir, mut v, id) = locked_note();
    v.apply_edit(&id, &ins("kept ")).unwrap();
    // The sealed file can't be written: the typing goes to `pending/`, still sealed.
    assert!(read_only(&dir.path().join("notes"), || v.lock_now()).is_err());
    assert!(!v.is_unlocked());
    let pending = dir.path().join("pending").join(&id);
    for f in std::fs::read_dir(&pending).unwrap() {
        assert!(!has(&std::fs::read(f.unwrap().path()).unwrap(), b"kept"));
    }
    let mut v = reopen(dir.path(), v);
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "kept the zanzibar body");
}

#[test]
fn locked_typing_is_held_sealed_when_nothing_can_be_written() {
    let (dir, mut v, id) = locked_note();
    v.apply_edit(&id, &ins("kept ")).unwrap();
    let notes = dir.path().join("notes");
    let locked = read_only(dir.path(), || read_only(&notes, || v.lock_now()));
    assert!(locked.is_err());
    assert!(!v.is_unlocked() && v.has_unsaved());
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "kept the zanzibar body");
    v.lock_now().unwrap();
    assert!(!v.has_unsaved());
    let mut v = reopen(dir.path(), v);
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "kept the zanzibar body");
}

#[test]
fn remove_lock_restores_plain_with_record_fields() {
    let (dir, mut v, id) = locked_note();
    v.lock_now().unwrap();
    v.set_title(&id, "Renamed").unwrap();
    let pin = MetaPatch {
        pinned: Some(true),
        tags: Some(vec!["hush".into()]),
        ..Default::default()
    };
    v.update_meta(&id, &pin).unwrap();
    assert!(matches!(v.remove_lock(&id), Err(Error::NoteLocked(_))));
    v.unlock(PW).unwrap();
    let m = v.remove_lock(&id).unwrap();
    assert!(!m.locked && m.pinned);
    assert_eq!(
        (m.title.as_str(), m.tags.as_slice()),
        ("Renamed", ["hush".to_string()].as_slice())
    );
    let notes = dir.path().join("notes");
    assert!(notes.join(format!("{id}.loro")).exists());
    assert!(!notes.join(format!("{id}.locked")).exists());
    assert_eq!(v.lock_status().keys[0].notes, 0);
    let mut v = reopen(dir.path(), v);
    let (m, body) = v.note(&id).unwrap();
    assert_eq!(
        (m.title.as_str(), body.as_str()),
        ("Renamed", "the zanzibar body")
    );
    assert!(m.pinned && !m.locked);
    assert_eq!(v.search("zanzibar").unwrap().len(), 1);
}

#[test]
fn rebuild_index_from_records() {
    let (dir, v, id) = locked_note();
    let nb = v.notebooks()[0].id.clone();
    drop(v);
    let index = Store::open(dir.path()).unwrap().index_path();
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", index.display()));
    }
    let v = Vault::open(dir.path()).unwrap();
    assert!(!v.is_unlocked());
    let listed = v
        .list_notes(&NoteFilter {
            notebook_id: Some(nb),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].meta.id, id);
    assert_eq!(listed[0].meta.title, "Plans");
    assert!(listed[0].meta.locked);
    assert_eq!(listed[0].snippet, "Locked");
}

#[test]
fn purge_removes_record_and_files() {
    let (dir, mut v, id) = locked_note();
    v.lock_now().unwrap();
    Store::open(dir.path())
        .unwrap()
        .add_pending(&id, PendingKind::Sealed, b"sealed bytes")
        .unwrap();
    v.trash_note(&id).unwrap();
    assert_eq!(v.empty_trash().unwrap(), 1);
    assert!(
        !dir.path()
            .join("notes")
            .join(format!("{id}.locked"))
            .exists()
    );
    assert!(!dir.path().join("pending").join(&id).exists());
    assert_eq!(v.lock_status().keys[0].notes, 0);
    let trash = NoteFilter {
        trashed: true,
        ..Default::default()
    };
    assert!(v.list_notes(&trash).unwrap().is_empty());
    let v = reopen(dir.path(), v);
    assert!(v.list_notes(&trash).unwrap().is_empty());
}

/// Without its record, what is still in memory of a locked note would be saved plain.
#[test]
fn an_empty_trash_that_cannot_be_saved_leaves_a_locked_note_locked() {
    let (dir, mut v, id) = locked_note();
    v.apply_edit(&id, &ins("more ")).unwrap(); // not saved yet
    v.trash_note(&id).unwrap();
    let tmp = dir.path().join("workspace.loro.tmp");
    std::fs::create_dir(&tmp).unwrap();
    assert!(v.empty_trash().is_err());
    std::fs::remove_dir(&tmp).unwrap();
    v.flush().unwrap();
    assert!(!dir.path().join(format!("notes/{id}.loro")).exists());
    let (meta, body) = v.note(&id).unwrap();
    assert!(meta.locked && meta.trashed);
    assert_eq!(body, "more the zanzibar body");
    assert_eq!(v.empty_trash().unwrap(), 1);
}

#[test]
fn lock_without_unlocked_key_refused() {
    let (dir, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    let refused = |r: Result<NoteMeta>| match r {
        Err(Error::NoteLocked(m)) => assert_eq!(m, "Unlock locked notes first"),
        other => panic!("{other:?}"),
    };
    refused(v.lock_note(&id));
    v.set_up_lock(PW, None, None).unwrap();
    v.lock_now().unwrap();
    refused(v.lock_note(&id));
    assert!(dir.path().join("notes").join(format!("{id}.loro")).exists());
    assert!(!v.note(&id).unwrap().0.locked);
}

#[test]
fn a_locked_note_without_its_sealed_file_opens_from_the_plain_one() {
    // As sync leaves it on a device with the key: the record came, the sealed file didn't.
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
    v.flush().unwrap();
    let notes = dir.path().join("notes");
    let plain = std::fs::read(notes.join(format!("{id}.loro"))).unwrap();
    v.lock_note(&id).unwrap();
    drop(v);
    std::fs::remove_file(notes.join(format!("{id}.locked"))).unwrap();
    std::fs::write(notes.join(format!("{id}.loro")), plain).unwrap();

    let mut v = Vault::open(dir.path()).unwrap();
    assert!(
        notes.join(format!("{id}.loro")).exists(),
        "the only full copy stays"
    );
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
    v.apply_edit(&id, &ins("more ")).unwrap();
    v.flush().unwrap();
    assert!(
        !notes.join(format!("{id}.loro")).exists(),
        "sealed now, the plain copy goes"
    );
    let mut v = reopen(dir.path(), v);
    v.unlock(PW).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "more the zanzibar body");
}

#[test]
fn undo_of_an_agent_due_date_on_a_locked_note_changes_the_record() {
    let (_d, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, "Plans").unwrap();
    let args = serde_json::json!({ "id": id, "date": "2027-01-05" });
    tools::call(&mut v, "set_due", &args).unwrap();
    v.lock_note(&id).unwrap();
    assert_eq!(v.note(&id).unwrap().0.due.as_deref(), Some("2027-01-05"));
    v.undo_agent_edit(&id).unwrap();
    assert_eq!(v.note(&id).unwrap().0.due, None);
    let listed = v.list_notes(&NoteFilter::default()).unwrap();
    assert_eq!(listed[0].meta.due, None);
}

#[test]
fn a_remove_lock_cut_short_keeps_the_sealed_files_pending() {
    let (dir, mut v, id) = locked_note();
    let notes = dir.path().join("notes");
    let sealed = std::fs::read(notes.join(format!("{id}.locked"))).unwrap();
    v.remove_lock(&id).unwrap();
    drop(v);
    // As a crash between saving the workspace and deleting the sealed files leaves it.
    std::fs::write(notes.join(format!("{id}.locked")), &sealed).unwrap();
    Store::open(dir.path())
        .unwrap()
        .add_pending(&id, PendingKind::Sealed, b"sealed bytes")
        .unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert!(!notes.join(format!("{id}.locked")).exists());
    // Never dropped unmerged: the sealed file waits, still sealed, with the other entry.
    let kept = Store::open(dir.path()).unwrap().pending(&id).unwrap();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|(kind, _, _)| *kind == PendingKind::Sealed));
    assert!(kept.iter().any(|(_, _, b)| *b == sealed));
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
}

/// One that is marked "Locked" in the Finder, say, or held by another program.
#[test]
fn a_file_that_cannot_go_after_a_lock_change_stops_no_start() {
    for ext in ["loro", "locked"] {
        let (dir, mut v, id) = locked_note();
        let other = v.create_note(None).unwrap().id;
        let notes = dir.path().join("notes");
        let left = notes.join(format!("{id}.{ext}"));
        let sealed = std::fs::read(notes.join(format!("{id}.locked"))).unwrap();
        v.remove_lock(&id).unwrap();
        let plain = std::fs::read(notes.join(format!("{id}.loro"))).unwrap();
        let bytes = match ext {
            "loro" => {
                v.lock_note(&id).unwrap();
                plain
            }
            _ => sealed,
        };
        drop(v);
        std::fs::write(&left, &bytes).unwrap();
        for _ in 0..2 {
            let v = read_only(&notes, || Vault::open(dir.path()));
            let mut v = v.unwrap_or_else(|e| panic!("{ext}: {e}"));
            assert_eq!(v.list_notes(&NoteFilter::default()).unwrap().len(), 2);
            v.note(&other).unwrap();
            assert!(left.exists());
        }
        let mut v = Vault::open(dir.path()).unwrap();
        assert!(!left.exists(), "{ext}: the next start tries again");
        v.unlock(PW).unwrap();
        assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
    }
}

/// Its file couldn't be removed.
#[test]
fn a_note_deleted_for_good_is_not_locked() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.trash_note(&id).unwrap();
    assert!(read_only(&dir.path().join("notes"), || v.empty_trash()).is_err());
    match v.lock_note(&id) {
        Err(Error::Invalid(m)) => assert_eq!(m, "This note was deleted for good on all devices"),
        other => panic!("{other:?}"),
    }
    drop(v);
    Vault::open(dir.path()).unwrap();
    assert!(
        std::fs::read_dir(dir.path().join("notes"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn a_remove_lock_cut_short_is_still_sent_and_listed_as_plain() {
    let (dir, mut v, id) = locked_note();
    let index = Store::open(dir.path()).unwrap().index_path();
    rusqlite::Connection::open(&index)
        .unwrap()
        .execute_batch("DELETE FROM unsent;")
        .unwrap();
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
    // It stops at the sealed file, right after the record went, as a crash there would.
    let sealed = dir.path().join(format!("notes/{id}.locked"));
    std::fs::remove_file(&sealed).unwrap();
    std::fs::create_dir(&sealed).unwrap();
    assert!(v.remove_lock(&id).is_err());
    let unsent = Index::open(&index).unwrap().changed_since(i64::MAX);
    assert_eq!(unsent.unwrap(), std::slice::from_ref(&id));
    std::fs::remove_dir(&sealed).unwrap();
    let mut v = reopen(dir.path(), v);
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
    assert_eq!(v.search("zanzibar").unwrap().len(), 1);
}

#[test]
fn a_scrub_that_cannot_finish_is_done_at_the_next_open() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
    v.flush().unwrap();
    let path = Store::open(dir.path()).unwrap().index_path();
    // A reader on an old snapshot keeps the write-ahead log from being emptied.
    let reader = rusqlite::Connection::open(&path).unwrap();
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM notes;")
        .unwrap();
    assert!(
        v.lock_note(&id).unwrap().locked,
        "locked even though the scrub failed"
    );
    drop(reader);
    drop(v);
    let due: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT count(*) FROM scrub_due", [], |r| r.get(0))
        .unwrap();
    assert_eq!(due, 1, "the mark survives");
    let v = Vault::open(dir.path()).unwrap();
    drop(v);
    for ext in ["", "-wal"] {
        if let Ok(bytes) = std::fs::read(format!("{}{ext}", path.display())) {
            assert!(!has(&bytes, b"zanzibar"), "index{ext}");
        }
    }
    let due: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT count(*) FROM scrub_due", [], |r| r.get(0))
        .unwrap();
    assert_eq!(due, 0);
}

fn png(seed: u8) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend([seed; 64]);
    b
}

fn link(hash: &str) -> String {
    format!("![](wm-img://{hash})")
}

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir).map_or(vec![], |rd| rd.map(|e| e.unwrap().path()).collect())
}

fn plain(dir: &Path, hash: &str) -> std::path::PathBuf {
    dir.join(format!("images/{hash}.png"))
}

/// Unlocked, with a note that references one image, not yet locked.
fn note_with_image() -> (tempfile::TempDir, Vault, String, String) {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    let hash = v.add_image(&png(1)).unwrap();
    v.apply_edit(&id, &ins(&link(&hash))).unwrap();
    (dir, v, id, hash)
}

#[test]
fn locking_seals_images_and_drops_plain() {
    let (dir, mut v, id, hash) = note_with_image();
    v.lock_note(&id).unwrap();
    assert!(!plain(dir.path(), &hash).exists());
    let sealed = files(&dir.path().join("media"));
    assert_eq!(sealed.len(), 1);
    assert!(sealed[0].to_str().unwrap().ends_with(".locked"));
    assert!(!sealed[0].to_str().unwrap().contains(&hash));
    assert!(!has(&std::fs::read(&sealed[0]).unwrap(), &png(1)[8..]));
}

#[test]
fn shared_image_keeps_plain_copy() {
    let (dir, mut v, id, hash) = note_with_image();
    let other = v.create_note(None).unwrap().id;
    v.apply_edit(&other, &ins(&link(&hash))).unwrap();
    v.lock_note(&id).unwrap();
    assert!(plain(dir.path(), &hash).exists());
    assert_eq!(files(&dir.path().join("media")).len(), 1);
}

#[test]
fn add_media_for_locked_note_writes_no_plain_file() {
    let (dir, mut v, id) = locked_note();
    let (hash, kind) = v.add_media_for(&id, &png(2)).unwrap();
    assert_eq!(kind, MediaKind::Image);
    assert!(files(&dir.path().join("images")).is_empty());
    assert_eq!(files(&dir.path().join("media")).len(), 1);
    v.apply_edit(&id, &ins(&link(&hash))).unwrap();
    v.flush().unwrap();
    assert_eq!(v.media(&hash).unwrap(), (png(2), "image/png"));
    assert!(v.add_media_for(&id, b"<svg/>").is_err());
    let open = v.create_note(None).unwrap().id;
    let hash = v.add_media_for(&open, &png(3)).unwrap().0;
    assert!(plain(dir.path(), &hash).exists());
    v.lock_now().unwrap();
    assert!(matches!(
        v.add_media_for(&id, &png(4)),
        Err(Error::NoteLocked(_))
    ));
}

#[test]
fn media_readable_only_while_unlocked() {
    let (dir, mut v, id, hash) = note_with_image();
    v.lock_note(&id).unwrap();
    assert_eq!(v.media(&hash).unwrap().0, png(1));
    v.lock_now().unwrap();
    assert!(matches!(v.media(&hash), Err(Error::NotFound(_))));
    let mut v = reopen(dir.path(), v);
    assert!(v.media(&hash).is_err());
    v.unlock(PW).unwrap();
    assert_eq!(v.media(&hash).unwrap().0, png(1));
}

#[test]
fn remove_lock_restores_plain_media() {
    let (dir, mut v, id, hash) = note_with_image();
    let twin = v.create_note(None).unwrap().id;
    v.apply_edit(&twin, &ins(&link(&hash))).unwrap();
    v.lock_note(&id).unwrap();
    v.lock_note(&twin).unwrap();
    assert!(!plain(dir.path(), &hash).exists());
    v.remove_lock(&id).unwrap();
    assert!(plain(dir.path(), &hash).exists());
    // The other locked note still needs the sealed copy.
    assert_eq!(files(&dir.path().join("media")).len(), 1);
    v.remove_lock(&twin).unwrap();
    assert!(files(&dir.path().join("media")).is_empty());
    v.lock_now().unwrap();
    assert_eq!(v.media(&hash).unwrap().0, png(1));
}

#[test]
fn a_new_lock_does_not_bring_back_old_media_or_done_keys() {
    let (dir, mut v, id, hash) = note_with_image();
    v.set_due(&id, Some("2027-01-05"), None).unwrap();
    v.lock_note(&id).unwrap();
    v.mark_reminder_done(&id, "1:old").unwrap();
    v.remove_lock(&id).unwrap();
    // Forget the Done key and the image while plain.
    let body = v.note(&id).unwrap().1;
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: body.encode_utf16().count(),
            insert: String::new(),
        }],
    )
    .unwrap();
    v.lock_note(&id).unwrap();
    let w = WorkspaceDoc::from_snapshot(&std::fs::read(dir.path().join("workspace.loro")).unwrap())
        .unwrap();
    assert!(w.locked_media(&id).is_empty(), "{hash}");
}

#[test]
fn a_link_moved_out_of_a_locked_note_gets_a_plain_copy() {
    let (dir, mut v, id, hash) = note_with_image();
    v.lock_note(&id).unwrap();
    let other = v.create_note(None).unwrap().id;
    v.apply_edit(&other, &ins(&link(&hash))).unwrap();
    v.flush().unwrap();
    assert!(plain(dir.path(), &hash).exists());
    let len = link(&hash).len();
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: len,
            insert: String::new(),
        }],
    )
    .unwrap();
    v.flush().unwrap();
    v.collect_locked_media(now_ms() + 31 * 24 * 3600 * 1000)
        .unwrap();
    v.lock_now().unwrap();
    assert_eq!(v.media(&hash).unwrap().0, png(1));
}

#[test]
fn a_link_in_a_plain_note_without_the_key_is_missing() {
    let (dir, mut v, id, hash) = note_with_image();
    v.lock_note(&id).unwrap();
    v.lock_now().unwrap();
    let other = v.create_note(None).unwrap().id;
    v.apply_edit(&other, &ins(&link(&hash))).unwrap();
    v.flush().unwrap();
    assert!(matches!(v.media(&hash), Err(Error::NotFound(_))));
    assert!(v.missing_media_text().unwrap().is_empty());
    assert_eq!(v.media_text(&other, &hash).unwrap(), None);
    assert!(!plain(dir.path(), &hash).exists());
    // With the key, the plain note gets its copy, and only then is it read for text.
    v.unlock(PW).unwrap();
    assert!(plain(dir.path(), &hash).exists());
    let missing = v.missing_media_text().unwrap();
    assert!(missing.iter().any(|m| m.note_id == other));
}

#[test]
fn an_interrupted_lock_drops_the_plain_media_at_the_next_open() {
    let (dir, mut v, id, hash) = note_with_image();
    let images = dir.path().join("images");
    // Sealed and recorded, but the plain file can't be removed: as if cut off there.
    read_only(&images, || v.lock_note(&id)).unwrap();
    assert!(plain(dir.path(), &hash).exists());
    reopen(dir.path(), v);
    assert!(!plain(dir.path(), &hash).exists());
}

#[test]
fn saving_a_locked_note_drops_a_plain_copy_that_turned_up() {
    let (dir, mut v, id, hash) = note_with_image();
    v.lock_note(&id).unwrap();
    v.add_image(&png(1)).unwrap();
    v.apply_edit(&id, &ins("more ")).unwrap();
    v.flush().unwrap();
    assert!(!plain(dir.path(), &hash).exists());
}

#[test]
fn a_failed_remove_lock_leaves_no_decrypted_media() {
    let (dir, mut v, id, hash) = note_with_image();
    v.lock_note(&id).unwrap();
    // The workspace (in the root) can't be saved; `images/` and `notes/` can be written.
    assert!(read_only(dir.path(), || v.remove_lock(&id)).is_err());
    assert!(!plain(dir.path(), &hash).exists());
    assert!(!dir.path().join("notes").join(format!("{id}.loro")).exists());
    assert_eq!(v.media(&hash).unwrap().0, png(1));
    v.remove_lock(&id).unwrap();
    drop(reopen(dir.path(), v));
    assert!(plain(dir.path(), &hash).exists());
}

/// Two devices that each set up a lock password before syncing, and each locked one note with
/// an image. A's key is the older one.
struct Pair {
    _d: Vec<tempfile::TempDir>,
    folder: FolderStore,
    key: waymark_core::crypto::Key,
    a: Vault,
    b: Vault,
    keep: String,
    gone: String,
    na: String,
    nb: String,
    hash_b: String,
    /// The kept key's recovery key.
    recovery: String,
}

const PW_B: &str = "second password";

impl Pair {
    fn sync_a(&mut self) {
        self.a.sync(&self.folder, &self.key, "A").unwrap();
    }
    fn sync_b(&mut self) {
        self.b.sync(&self.folder, &self.key, "B").unwrap();
    }
    fn merge(&mut self) -> u32 {
        self.a.unlock(PW).unwrap();
        self.a.unlock(PW_B).unwrap();
        self.a.merge_lock_keys(&self.keep, &self.gone).unwrap()
    }
}

fn pair() -> Pair {
    let d: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let mut a = Vault::open(d[0].path()).unwrap();
    let mut b = Vault::open(d[1].path()).unwrap();
    a.set_now_for_tests(Some(1_000));
    let recovery = a.set_up_lock(PW, None, None).unwrap().unwrap();
    b.set_now_for_tests(Some(2_000));
    b.set_up_lock(PW_B, None, None).unwrap();
    let (keep, gone) = (key_id(&a), key_id(&b));
    // Real time again: sync sends what changed since the last round.
    a.set_now_for_tests(None);
    b.set_now_for_tests(None);
    let na = a.create_note(None).unwrap().id;
    a.apply_edit(&na, &ins("from a")).unwrap();
    a.lock_note(&na).unwrap();
    let nb = b.create_note(None).unwrap().id;
    let hash_b = b.add_image(&png(2)).unwrap();
    b.apply_edit(&nb, &ins(&link(&hash_b))).unwrap();
    b.lock_note(&nb).unwrap();
    let kdf = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };
    let mut p = Pair {
        folder: FolderStore::new(d[2].path()),
        key: VaultFile::create("pw", kdf).1,
        a,
        b,
        keep,
        gone,
        na,
        nb,
        hash_b,
        recovery,
        _d: d,
    };
    p.sync_b();
    p.sync_a();
    p.sync_b();
    p.a.lock_now().unwrap();
    p
}

fn prepend(v: &mut Vault, id: &str, text: &str) {
    v.apply_edit(id, &ins(text)).unwrap();
    v.flush().unwrap();
}

#[test]
fn merge_reseals_and_removes_second_key() {
    let mut p = pair();
    // A waiting sealed edit under the old key is there at the merge.
    prepend(&mut p.b, &p.nb, "late ");
    p.sync_b();
    p.sync_a();
    assert_eq!(p.merge(), 1);
    assert_eq!(p.a.lock_status().keys.len(), 1);
    assert_eq!(p.a.lock_status().keys[0].notes, 2);
    let dir = p._d[0].path().to_path_buf();
    let mut a = reopen(&dir, p.a);
    a.unlock(PW).unwrap();
    assert_eq!(a.lock_status().keys.len(), 1);
    assert_eq!(a.note(&p.na).unwrap().1, "from a");
    assert!(a.note(&p.nb).unwrap().1.starts_with("late "));
    assert!(matches!(a.unlock(PW_B), Err(Error::Invalid(_))));
}

#[test]
fn merge_needs_both_unlocked() {
    let mut p = pair();
    let locked = |r: Result<u32>| assert!(matches!(r, Err(Error::NoteLocked(_))), "{r:?}");
    locked(p.a.merge_lock_keys(&p.keep, &p.gone));
    p.a.unlock(PW).unwrap();
    locked(p.a.merge_lock_keys(&p.keep, &p.gone));
    p.a.lock_now().unwrap();
    p.a.unlock(PW_B).unwrap();
    locked(p.a.merge_lock_keys(&p.keep, &p.gone));
    assert_eq!(p.a.lock_status().keys.len(), 2);
}

/// Two devices merging in opposite directions would leave no key at all: only the older one
/// can be kept.
#[test]
fn merge_keeps_only_the_older_key() {
    let mut p = pair();
    p.a.unlock(PW).unwrap();
    p.a.unlock(PW_B).unwrap();
    for (keep, gone) in [(&p.gone, &p.keep), (&p.keep, &p.keep)] {
        assert!(matches!(
            p.a.merge_lock_keys(keep, gone),
            Err(Error::Invalid(_))
        ));
    }
    assert_eq!(p.a.lock_status().keys.len(), 2);
}

#[test]
fn merged_media_readable_under_kept_key() {
    let mut p = pair();
    let media = p._d[0].path().join("media");
    let old = |dir: &Path| {
        let w = std::fs::read(dir.join("workspace.loro")).unwrap();
        WorkspaceDoc::from_snapshot(&w).unwrap()
    };
    let before = old(p._d[0].path()).locked_media(&p.nb);
    p.merge();
    let after = old(p._d[0].path()).locked_media(&p.nb);
    assert_ne!(before, after);
    // The old copy is not what answers.
    for id in before {
        std::fs::remove_file(media.join(format!("{id}.locked"))).unwrap();
    }
    p.a.lock_now().unwrap();
    p.a.unlock(PW).unwrap();
    assert_eq!(p.a.media(&p.hash_b).unwrap().0, png(2));
    assert!(!plain(p._d[0].path(), &p.hash_b).exists());
}

/// B hasn't seen the merge and keeps sealing with the old key.
#[test]
fn an_old_key_edit_arriving_after_the_merge_is_merged() {
    for unlocked_on_arrival in [true, false] {
        let mut p = pair();
        p.merge();
        prepend(&mut p.b, &p.nb, "late ");
        if !unlocked_on_arrival {
            p.a.lock_now().unwrap();
        }
        p.sync_b();
        p.sync_a();
        p.a.lock_now().unwrap();
        p.a.unlock(PW).unwrap();
        assert!(p.a.note(&p.nb).unwrap().1.starts_with("late "));
    }
}

/// The lock keeps its generation through the merge, so Remove Lock still releases edits sealed
/// with the old key into the plain note.
#[test]
fn an_old_key_edit_goes_plain_after_remove_lock_of_a_merged_note() {
    let mut p = pair();
    p.merge();
    prepend(&mut p.b, &p.nb, "late ");
    p.a.remove_lock(&p.nb).unwrap();
    p.sync_b();
    p.sync_a();
    assert!(p.a.note(&p.nb).unwrap().1.starts_with("late "));
}

/// B, still holding its own sealed files, receives the merge: the kept password opens them,
/// also while B is already unlocked.
#[test]
fn a_device_receiving_the_merge_opens_its_old_files_with_the_kept_password() {
    for unlocked in [true, false] {
        let mut p = pair();
        p.merge();
        p.sync_a();
        p.b.lock_now().unwrap();
        if unlocked {
            p.b.unlock(PW).unwrap();
        }
        p.sync_b();
        if !unlocked {
            p.b.unlock(PW).unwrap();
        }
        assert_eq!(p.b.lock_status().keys.len(), 1);
        assert_eq!(p.b.note(&p.na).unwrap().1, "from a");
        assert_eq!(p.b.note(&p.nb).unwrap().1, link(&p.hash_b));
        assert_eq!(p.b.media(&p.hash_b).unwrap().0, png(2));
        prepend(&mut p.b, &p.nb, "after ");
        p.sync_b();
        p.sync_a();
        assert!(p.a.note(&p.nb).unwrap().1.starts_with("after "));
    }
}

#[test]
fn a_merge_that_cannot_reseal_keeps_both_keys() {
    let mut p = pair();
    let notes = p._d[0].path().join("notes");
    p.a.unlock(PW).unwrap();
    p.a.unlock(PW_B).unwrap();
    let r = read_only(&notes, || p.a.merge_lock_keys(&p.keep, &p.gone));
    assert!(r.is_err());
    assert_eq!(p.a.lock_status().keys.len(), 2);
    assert_eq!(p.a.merge_lock_keys(&p.keep, &p.gone).unwrap(), 1);
    p.a.lock_now().unwrap();
    p.a.unlock(PW).unwrap();
    assert_eq!(p.a.note(&p.nb).unwrap().1, link(&p.hash_b));
}

/// Nothing of the locked note is here but its record: what came of it still waits.
#[test]
fn a_merge_says_that_a_locked_note_has_not_arrived() {
    let mut p = pair();
    p.a.unlock(PW).unwrap();
    p.a.unlock(PW_B).unwrap();
    p.a = reopen(p._d[0].path(), p.a);
    std::fs::remove_file(p._d[0].path().join(format!("notes/{}.locked", p.nb))).unwrap();
    p.a.unlock(PW).unwrap();
    p.a.unlock(PW_B).unwrap();
    let error = p.a.merge_lock_keys(&p.keep, &p.gone).unwrap_err();
    let text = "a locked note hasn't fully arrived yet";
    assert!(matches!(&error, Error::Invalid(m) if m == text), "{error}");
}

fn record_key(dir: &Path, id: &str) -> String {
    let w = std::fs::read(dir.join("workspace.loro")).unwrap();
    let w = WorkspaceDoc::from_snapshot(&w).unwrap();
    w.locked_key_id(id).unwrap()
}

fn new_locked(v: &mut Vault, text: &str) -> String {
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins(text)).unwrap();
    v.lock_note(&id).unwrap();
    id
}

/// B, offline during the merge and holding only the merged-away key, locks a note with it.
#[test]
fn a_note_locked_with_the_old_key_elsewhere_is_moved_to_the_kept_one() {
    for unlocked_on_arrival in [true, false] {
        let mut p = pair();
        p.merge();
        let late = new_locked(&mut p.b, "offline");
        if !unlocked_on_arrival {
            p.a.lock_now().unwrap();
        }
        p.sync_b();
        p.sync_a();
        let dir = p._d[0].path().to_path_buf();
        if !unlocked_on_arrival {
            let keys = p.a.lock_status().keys;
            assert_eq!(keys.len(), 2, "shown until moved");
            assert_eq!((&keys[1].key_id, keys[1].notes), (&p.gone, 1));
            p.a.unlock(PW).unwrap();
        }
        assert_eq!(record_key(&dir, &late), p.keep);
        let keys = p.a.lock_status().keys;
        assert_eq!((keys.len(), keys[0].notes), (1, 3));
        p.a.lock_now().unwrap();
        p.a.unlock(PW).unwrap();
        assert_eq!(p.a.note(&late).unwrap().1, "offline");
        p.a.lock_now().unwrap();
        p.a.unlock_recovery(&p.recovery).unwrap();
        assert_eq!(p.a.note(&late).unwrap().1, "offline");
    }
}

/// An image added with the merged-away key after the merge.
#[test]
fn a_late_image_under_the_old_key_reaches_the_kept_key_device() {
    let mut p = pair();
    p.merge();
    let (hash, _) = p.b.add_media_for(&p.nb, &png(3)).unwrap();
    prepend(&mut p.b, &p.nb, &link(&hash));
    p.sync_b();
    p.sync_a(); // the text and the image
    p.a.set_now_for_tests(Some(T0));
    p.a.touch_unlocked();
    p.a.set_now_for_tests(Some(T0 + LOCK_IDLE_MS));
    p.sync_a(); // moved to the kept key, which is not use: the idle lock still comes
    assert!(p.a.lock_if_idle(T0 + LOCK_IDLE_MS).unwrap());
    p.a.set_now_for_tests(None);
    p.a.unlock(PW).unwrap();
    let dir = p._d[0].path().to_path_buf();
    assert_eq!(p.a.media(&hash).unwrap().0, png(3));
    p.a.lock_now().unwrap();
    p.a.unlock_recovery(&p.recovery).unwrap();
    assert_eq!(p.a.media(&hash).unwrap().0, png(3));
    // Only the kept key's copies are listed.
    let listed = WorkspaceDoc::from_snapshot(&std::fs::read(dir.join("workspace.loro")).unwrap())
        .unwrap()
        .locked_media(&p.nb);
    let key = waymark_core::crypto::Key(p.a.lock_key_bytes(&p.keep).unwrap());
    let mut kept: Vec<String> = [&p.hash_b, &hash]
        .iter()
        .map(|h| waymark_core::crypto::keyed_hash(&key, h.as_bytes()))
        .collect();
    let mut listed = listed;
    kept.sort();
    listed.sort();
    assert_eq!(listed, kept);
    assert!(!plain(&dir, &hash).exists());
}

#[test]
fn recovery_of_the_kept_key_opens_everything_after_the_merge() {
    let mut p = pair();
    p.merge();
    p.a.lock_now().unwrap();
    prepend(&mut p.b, &p.nb, "late ");
    p.sync_b();
    p.sync_a();
    p.a.unlock_recovery(&p.recovery).unwrap();
    assert_eq!(p.a.note(&p.na).unwrap().1, "from a");
    assert!(p.a.note(&p.nb).unwrap().1.starts_with("late "));
    assert_eq!(p.a.media(&p.hash_b).unwrap().0, png(2));
}

/// A waiting entry sealed with the old key is sealed again with the kept one.
#[test]
fn waiting_entries_under_the_old_key_are_sealed_again() {
    use waymark_core::crypto::{Key, open, seal};
    let mut p = pair();
    let old = Key(p.b.lock_key_bytes(&p.gone).unwrap());
    p.merge();
    let dir = p._d[0].path().to_path_buf();
    let id = p.a.create_note(None).unwrap().id;
    let aad = format!("waymark locked note {id}");
    let entry = seal(&old, aad.as_bytes(), b"waiting");
    let store = Store::open(&dir).unwrap();
    store.add_pending(&id, PendingKind::Sealed, &entry).unwrap();
    p.a.lock_now().unwrap();
    p.a.unlock(PW).unwrap();
    let pending = store.pending(&id).unwrap();
    assert_eq!(pending.len(), 1);
    let kept = Key(p.a.lock_key_bytes(&p.keep).unwrap());
    assert_eq!(
        open(&kept, aad.as_bytes(), &pending[0].2).unwrap(),
        b"waiting"
    );
}

/// Every note's row with its search text; `fts` numbers are not part of what a rebuild keeps.
fn index_rows(path: &Path) -> Vec<(String, String, String, String)> {
    let db = rusqlite::Connection::open(path).unwrap();
    let mut st = db
        .prepare(
            "SELECT n.id, n.meta_json, n.snippet, f.body FROM notes n
             JOIN notes_fts f ON f.rowid = n.fts AND f.id = n.id ORDER BY n.id",
        )
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap()
}

#[test]
fn a_lock_cut_short_in_the_index_leaves_no_row_naming_a_gone_search_row() {
    let (dir, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins("the zanzibar body")).unwrap();
    v.flush().unwrap();
    let path = Store::open(dir.path()).unwrap().index_path();
    // As the app killed before the locked row is written.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER killed BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT, 'killed'); END;",
        )
        .unwrap();
    v.lock_note(&id).unwrap();
    let gone: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM notes n WHERE n.id IS NOT
             (SELECT id FROM notes_fts WHERE rowid = n.fts)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(gone, 0);
}

#[test]
fn a_rebuild_gives_the_same_rows() {
    let (dir, mut v, _) = locked_note();
    for body in ["one", "two [[Plans]]"] {
        let id = v.create_note(None).unwrap().id;
        v.apply_edit(&id, &ins(body)).unwrap();
    }
    v.flush().unwrap();
    let path = Store::open(dir.path()).unwrap().index_path();
    let before = index_rows(&path);
    assert_eq!(before.len(), 3);
    drop(v);
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
    }
    let _v = Vault::open(dir.path()).unwrap();
    assert_eq!(index_rows(&path), before);
}

#[test]
fn a_locked_note_is_never_a_mention_or_edited_by_link() {
    let (_d, mut v, id) = locked_note();
    let target = v.create_note(None).unwrap().id;
    v.set_title(&target, "zanzibar").unwrap();
    assert!(v.is_unlocked());
    assert!(v.unlinked_mentions(&target).unwrap().is_empty());
    assert!(!v.link_mention(&id, &target).unwrap());
    assert_eq!(v.note(&id).unwrap().1, "the zanzibar body");
}

#[test]
fn links_in_a_locked_note_stay() {
    let (_d, mut v) = vault();
    v.set_up_lock(PW, None, None).unwrap();
    let [target, locked, later, plain] = [
        ("Old", ""),
        ("a", "[[Old]]"),
        ("b", "[[Old]]"),
        ("c", "[[Old]]"),
    ]
    .map(|(title, body)| {
        let id = v.create_note(None).unwrap().id;
        v.set_title(&id, title).unwrap();
        v.apply_edit(&id, &ins(body)).unwrap();
        id
    });
    v.lock_note(&locked).unwrap();
    assert!(v.is_unlocked());
    let was = v.note_with_version(&locked).unwrap();
    v.set_title(&target, "New").unwrap();
    let edits = v.rename_links(&target, "Old").unwrap();
    let mut changed: Vec<&str> = edits.iter().map(|e| e.id.as_str()).collect();
    changed.sort();
    let mut want = [later.as_str(), plain.as_str()];
    want.sort();
    assert_eq!(changed, want);
    assert_eq!(v.note_with_version(&locked).unwrap(), was);

    v.lock_note(&later).unwrap();
    let was = v.note_with_version(&later).unwrap();
    assert_eq!(
        v.undo_rename_links(&edits).unwrap(),
        std::slice::from_ref(&plain)
    );
    assert_eq!(v.note_with_version(&later).unwrap(), was);
    assert_eq!(v.note(&plain).unwrap().1, "[[Old]]");

    // The renamed note is locked itself: its title isn't sealed.
    v.set_title(&target, "Old").unwrap();
    v.lock_note(&target).unwrap();
    v.lock_now().unwrap();
    v.set_title(&target, "Newer").unwrap();
    let edits = v.rename_links(&target, "Old").unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!(v.note(&plain).unwrap().1, "[[Newer]]");
    // And a locked note's title counts as any: the links lead to it.
    let other = v.create_note(None).unwrap().id;
    v.set_title(&other, "newer").unwrap();
    v.set_title(&other, "Newest").unwrap();
    assert!(v.rename_links(&other, "newer").unwrap().is_empty());
}

#[test]
fn a_template_is_never_locked() {
    let (_d, mut v, locked) = locked_note();
    let id = v.create_note(None).unwrap().id;
    v.set_template(&id, true).unwrap();
    let before = |v: &mut Vault| {
        [&id, &locked].map(|i| (v.note(i).unwrap(), v.note_with_version(i).unwrap()))
    };
    let was = before(&mut v);
    assert!(matches!(
        v.lock_note(&id),
        Err(Error::Invalid(m)) if m == "Stop using this note as a template before locking it"
    ));
    assert!(matches!(
        v.set_template(&locked, true),
        Err(Error::Invalid(m)) if m == "A locked note can't be a template"
    ));
    assert_eq!(before(&mut v), was);
}
