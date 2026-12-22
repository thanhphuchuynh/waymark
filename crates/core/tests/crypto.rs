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
