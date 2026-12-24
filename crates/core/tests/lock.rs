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
    assert!(matches!(
        v.set_up_lock(PW, None, None),
        Err(Error::Invalid(m)) if m == "a lock password is already set"
    ));
}
