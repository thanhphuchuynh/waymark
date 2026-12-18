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
