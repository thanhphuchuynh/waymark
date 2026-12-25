use waymark_core::crypto::{KdfParams, VaultFile, open, seal};

// Cheap KDF params so tests run fast; real vaults use KdfParams::default().
const FAST: KdfParams = KdfParams {
    m_kib: 64,
    t: 1,
    p: 1,
};

#[test]
fn wrong_passphrase_fails() {
    let (vf, _, _) = VaultFile::create("correct horse", FAST);
    assert!(vf.unlock("wrong").is_err());
    assert!(vf.unlock("correct horse").is_ok());
}

#[test]
fn recovery_key_unlocks_same_master() {
    let (vf, master, rk) = VaultFile::create("pw", FAST);
    let typed = rk.to_lowercase().replace('-', " - ");
    assert_eq!(vf.unlock_recovery(&typed).unwrap().0, master.0);
    assert!(vf.unlock_recovery("AAAA-BBBB").is_err());
}

#[test]
fn rewrap_keeps_master() {
    let (mut vf, master, rk) = VaultFile::create("old", FAST);
    vf.rewrap(&master, "new");
    assert!(vf.unlock("old").is_err());
    assert_eq!(vf.unlock("new").unwrap().0, master.0);
    assert_eq!(vf.unlock_recovery(&rk).unwrap().0, master.0);
}

#[test]
fn vault_file_survives_json_roundtrip() {
    let (vf, master, _) = VaultFile::create("pw", FAST);
    let back: VaultFile = serde_json::from_str(&serde_json::to_string(&vf).unwrap()).unwrap();
    assert_eq!(back.unlock("pw").unwrap().0, master.0);
}

#[test]
fn tampered_or_swapped_file_rejected() {
    let (_, key, _) = VaultFile::create("pw", FAST);
    let sealed = seal(&key, b"devices/a/000000000001.bin", b"secret note");
    assert_eq!(
        open(&key, b"devices/a/000000000001.bin", &sealed).unwrap(),
        b"secret note"
    );
    assert!(
        open(&key, b"devices/a/000000000002.bin", &sealed).is_err(),
        "moved file must not open"
    );
    let mut bad = sealed.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert!(open(&key, b"devices/a/000000000001.bin", &bad).is_err());
    assert!(
        open(&key, b"x", &sealed[..10]).is_err(),
        "truncated file must not panic"
    );
    assert!(!sealed.windows(6).any(|w| w == b"secret"));
}

#[test]
fn recovery_key_is_human_typable() {
    let (_, _, rk) = VaultFile::create("pw", FAST);
    let groups: Vec<&str> = rk.split('-').collect();
    assert!(groups.iter().all(|g| g.len() == 4), "{rk}");
    assert!(
        rk.chars()
            .all(|c| c == '-' || "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(c)),
        "{rk}"
    );
}

#[test]
fn tampered_kdf_settings_are_an_error_not_a_crash() {
    for (m, t, p, salt) in [
        (64, 1, 0, 16),
        (1, 1, 1, 16),
        (64, 1, 1, 3),
        (u32::MAX, 1, 1, 16),
        (64, 1_000_000, 1, 16),
    ] {
        let (mut vf, _, _) = VaultFile::create("pw", FAST);
        vf.kdf = KdfParams { m_kib: m, t, p };
        vf.salt.truncate(salt);
        assert!(vf.unlock("pw").is_err(), "m={m} t={t} p={p} salt={salt}");
    }
}

// ---- vault.json version 2: one-password account keys (real KDF_FLOOR params) ----
use waymark_core::Error;
use waymark_core::crypto::{AccountKeys, KDF_FLOOR};

const SALT: &[u8] = b"0123456789abcdef";

#[test]
fn account_keys_split_into_different_halves() {
    let k = AccountKeys::derive("correct horse battery", SALT, KDF_FLOOR).unwrap();
    assert_ne!(k.auth_key, k.wrap_key.0);
}

#[test]
fn password_unicode_forms_derive_the_same_keys() {
    let nfc = "M\u{1EAD}t kh\u{1EA9}u d\u{E0}i 12";
    let nfd = "Ma\u{323}\u{302}t kha\u{302}\u{309}u da\u{300}i 12";
    assert_ne!(nfc, nfd);
    let a = AccountKeys::derive(nfc, SALT, KDF_FLOOR).unwrap();
    let b = AccountKeys::derive(nfd, SALT, KDF_FLOOR).unwrap();
    assert_eq!(a.auth_key, b.auth_key);
    assert_eq!(a.wrap_key.0, b.wrap_key.0);
}

#[test]
fn params_below_the_floor_are_refused() {
    for kdf in [
        KdfParams {
            m_kib: 65535,
            ..KDF_FLOOR
        },
        KdfParams { t: 2, ..KDF_FLOOR },
        FAST,
    ] {
        assert!(!kdf.meets_floor());
        match AccountKeys::derive("pw", SALT, kdf) {
            Err(Error::Locked(m)) => assert!(m.contains("key settings"), "{m}"),
            _ => panic!("below-floor params accepted: {kdf:?}"),
        }
    }
    assert!(KDF_FLOOR.meets_floor());
    assert!(AccountKeys::derive("pw", SALT, KDF_FLOOR).is_ok());
    // Above the sanity bounds is refused too (a server must not exhaust memory).
    assert!(
        AccountKeys::derive(
            "pw",
            SALT,
            KdfParams {
                m_kib: u32::MAX,
                ..KDF_FLOOR
            }
        )
        .is_err()
    );
    assert!(AccountKeys::derive("pw", b"short", KDF_FLOOR).is_err());
}

#[test]
fn create_account_unlocks_with_wrap_key() {
    let (vf, master, rk, auth) = VaultFile::create_account("a long password");
    assert_eq!((vf.version, vf.generation), (2, 1));
    assert_eq!(vf.salt.len(), 16);
    assert!(vf.kdf.meets_floor());
    let k = AccountKeys::derive("a long password", &vf.salt, vf.kdf).unwrap();
    assert_eq!(k.auth_key, auth);
    assert_eq!(vf.unlock_account(&k.wrap_key).unwrap().0, master.0);
    assert_eq!(vf.unlock_recovery(&rk).unwrap().0, master.0);
    assert_eq!(vf.verifier, VaultFile::verifier_for(&master));
    let wrong = AccountKeys::derive("another password", &vf.salt, vf.kdf).unwrap();
    assert!(vf.unlock_account(&wrong.wrap_key).is_err());
    // JSON roundtrip keeps the new fields.
    let back: VaultFile = serde_json::from_str(&serde_json::to_string(&vf).unwrap()).unwrap();
    assert_eq!((back.generation, &back.verifier), (1, &vf.verifier));
    assert_eq!(back.unlock_account(&k.wrap_key).unwrap().0, master.0);
}

#[test]
fn to_account_keeps_master_and_recovery() {
    let (v1, master, rk) = VaultFile::create("folder pass", FAST);
    let (v2, auth) = v1.to_account(&master, "server password");
    assert_eq!((v2.version, v2.generation), (2, 1));
    assert_eq!(v2.by_recovery, v1.by_recovery);
    assert_ne!(v2.salt, v1.salt);
    assert!(v2.kdf.meets_floor());
    let k = AccountKeys::derive("server password", &v2.salt, v2.kdf).unwrap();
    assert_eq!(k.auth_key, auth);
    assert_eq!(v2.unlock_account(&k.wrap_key).unwrap().0, master.0);
    assert_eq!(v2.unlock_recovery(&rk).unwrap().0, master.0);
    assert_eq!(v2.verifier, VaultFile::verifier_for(&master));
    // The old passphrase path refuses a v2 file; the account path refuses a v1 file.
    assert!(v2.unlock("folder pass").is_err());
    assert!(matches!(
        v1.unlock_account(&k.wrap_key),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn rewrap_account_bumps_generation_and_changes_auth() {
    let (mut vf, master, rk, old_auth) = VaultFile::create_account("first password");
    let old_salt = vf.salt.clone();
    let new_auth = vf.rewrap_account(&master, "second password");
    assert_eq!(vf.generation, 2);
    assert_ne!(old_auth, new_auth);
    assert_ne!(vf.salt, old_salt);
    let k = AccountKeys::derive("second password", &vf.salt, vf.kdf).unwrap();
    assert_eq!(k.auth_key, new_auth);
    assert_eq!(vf.unlock_account(&k.wrap_key).unwrap().0, master.0);
    assert_eq!(vf.unlock_recovery(&rk).unwrap().0, master.0);
    let old = AccountKeys::derive("first password", &vf.salt, vf.kdf).unwrap();
    assert!(vf.unlock_account(&old.wrap_key).is_err());
}

#[test]
fn an_older_vault_json_is_refused() {
    let (mut vf, _, _) = VaultFile::create("pw", FAST);
    vf.generation = 2;
    match vf.check_newer_than(3) {
        Err(Error::Locked(m)) => assert!(m.contains("older"), "{m}"),
        _ => panic!("rollback accepted"),
    }
    vf.generation = 3;
    assert!(vf.check_newer_than(3).is_ok());
    assert!(vf.check_newer_than(2).is_ok());
}

#[test]
fn unknown_version_asks_to_update() {
    let (mut vf, _, rk) = VaultFile::create("pw", FAST);
    vf.version = 3;
    let k = AccountKeys::derive("pw", SALT, KDF_FLOOR).unwrap();
    for r in [
        vf.unlock("pw"),
        vf.unlock_account(&k.wrap_key),
        vf.unlock_recovery(&rk),
    ] {
        match r {
            Err(Error::Locked(m)) => assert!(m.contains("update Waymark"), "{m}"),
            _ => panic!("version 3 accepted"),
        }
    }
}

#[test]
fn v1_json_without_new_fields_still_parses_and_stays_v1() {
    let (vf, master, _) = VaultFile::create("pw", FAST);
    let json = serde_json::to_string(&vf).unwrap();
    assert!(
        !json.contains("verifier") && !json.contains("generation"),
        "{json}"
    );
    let back: VaultFile = serde_json::from_str(&json).unwrap();
    assert_eq!((back.version, back.generation), (1, 0));
    assert_eq!(back.unlock("pw").unwrap().0, master.0);
}

#[test]
fn reset_proof_is_not_the_verifier_and_is_deterministic() {
    let master = waymark_core::crypto::Key([7; 32]);
    let proof = VaultFile::reset_proof_for(&master);
    assert_eq!(proof, VaultFile::reset_proof_for(&master));
    assert_ne!(proof.to_vec(), VaultFile::verifier_for(&master));
    assert_ne!(
        proof,
        VaultFile::reset_proof_for(&waymark_core::crypto::Key([8; 32]))
    );
}

// ---- lock keys for locked notes ----
use waymark_core::crypto::{LockWrap, keyed_hash, new_key, new_recovery_key};

#[test]
fn lock_wrap_opens_with_password_and_recovery() {
    let (lock, rk) = (new_key(), new_recovery_key());
    let w = LockWrap::new(&lock, "lock password", &rk).unwrap();
    assert_eq!(w.open_password("lock password").unwrap().0, lock.0);
    let typed = rk.to_lowercase().replace('-', " ");
    assert_eq!(w.open_recovery(&typed).unwrap().0, lock.0);
    let back: LockWrap = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
    assert_eq!(back.open_password("lock password").unwrap().0, lock.0);
}

#[test]
fn wrong_lock_password_is_invalid() {
    let w = LockWrap::new(&new_key(), "lock password", &new_recovery_key()).unwrap();
    match w.open_password("lock passwore") {
        Err(Error::Invalid(m)) => assert_eq!(m, "Wrong lock password"),
        _ => panic!("wrong password accepted"),
    }
    assert!(matches!(
        w.open_recovery(&new_recovery_key()),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(w.open_recovery("nope"), Err(Error::Invalid(_))));
}

#[test]
fn nfc_password_variants_match() {
    let lock = new_key();
    let w = LockWrap::new(&lock, "caf\u{e9} password", &new_recovery_key()).unwrap();
    assert_eq!(w.open_password("cafe\u{301} password").unwrap().0, lock.0);
}

#[test]
fn rewrap_keeps_key_and_recovery() {
    let (lock, rk) = (new_key(), new_recovery_key());
    let mut w = LockWrap::new(&lock, "old password", &rk).unwrap();
    let salt = w.salt.clone();
    w.rewrap_password(&lock, "new password").unwrap();
    assert_ne!(w.salt, salt);
    assert!(w.open_password("old password").is_err());
    assert_eq!(w.open_password("new password").unwrap().0, lock.0);
    assert_eq!(w.open_recovery(&rk).unwrap().0, lock.0);
}

#[test]
fn opens_with_checks_key() {
    let lock = new_key();
    let w = LockWrap::new(&lock, "lock password", &new_recovery_key()).unwrap();
    assert!(w.opens_with(&lock));
    assert!(!w.opens_with(&new_key()));
}

#[test]
fn bad_recovery_key_refused_at_wrap() {
    assert!(matches!(
        LockWrap::new(&new_key(), "lock password", "AAAA-BBBB"),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn tampered_kdf_refused() {
    let mut w = LockWrap::new(&new_key(), "lock password", &new_recovery_key()).unwrap();
    w.kdf.m_kib = u32::MAX;
    assert!(w.open_password("lock password").is_err());
}

#[test]
fn keyed_hash_differs_by_key() {
    let (a, b) = (new_key(), new_key());
    let h = keyed_hash(&a, b"data");
    assert_eq!(h.len(), 64);
    assert!(
        h.chars()
            .all(|c: char| c.is_ascii_digit() || ('a'..='f').contains(&c))
    );
    assert_eq!(h, keyed_hash(&a, b"data"));
    assert_ne!(h, keyed_hash(&b, b"data"));
    // RFC 4231 test case 2 (HMAC zero-pads the key, so padding "Jefe" to 32 bytes is the same).
    let mut jefe = [0u8; 32];
    jefe[..4].copy_from_slice(b"Jefe");
    assert_eq!(
        keyed_hash(
            &waymark_core::crypto::Key(jefe),
            b"what do ya want for nothing?"
        ),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

#[test]
fn rewrap_with_wrong_lock_key_is_refused() {
    let (lock, rk) = (new_key(), new_recovery_key());
    let mut w = LockWrap::new(&lock, "old password", &rk).unwrap();
    assert!(matches!(
        w.rewrap_password(&new_key(), "new password"),
        Err(Error::Invalid(_))
    ));
    // Nothing changed.
    assert_eq!(w.open_password("old password").unwrap().0, lock.0);
}

#[test]
fn swapped_by_password_is_refused() {
    let rk = new_recovery_key();
    let mut a = LockWrap::new(&new_key(), "lock password", &rk).unwrap();
    let b = LockWrap::new(&new_key(), "lock password", &rk).unwrap();
    // The salt travels with the wrap, so the password still decrypts it, to the other key.
    a.salt = b.salt.clone();
    a.by_password = b.by_password.clone();
    match a.open_password("lock password") {
        Err(Error::Invalid(m)) => assert_eq!(m, "Wrong lock password"),
        _ => panic!("another lock's key accepted"),
    }
    a.by_recovery = b.by_recovery;
    match a.open_recovery(&rk) {
        Err(Error::Invalid(m)) => assert_eq!(m, "Wrong recovery key"),
        _ => panic!("another lock's key accepted"),
    }
}

#[test]
fn flipped_wrap_bytes_are_refused() {
    let rk = new_recovery_key();
    let mut w = LockWrap::new(&new_key(), "lock password", &rk).unwrap();
    *w.by_password.last_mut().unwrap() ^= 1;
    *w.by_recovery.last_mut().unwrap() ^= 1;
    assert!(w.open_password("lock password").is_err());
    assert!(w.open_recovery(&rk).is_err());
}
