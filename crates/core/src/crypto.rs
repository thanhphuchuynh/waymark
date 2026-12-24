//! Master key, its two wrappings in `vault.json`, lock keys for locked notes, and file sealing
//! (XChaCha20-Poly1305).
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{Error, Result};

/// Zeroed when dropped.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct Key(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        KDF_FLOOR
    }
}

/// Minimum params for account keys: a server must not be able to make `auth_key` cheap to guess.
pub const KDF_FLOOR: KdfParams = KdfParams {
    m_kib: 65536,
    t: 3,
    p: 1,
};

impl KdfParams {
    pub fn meets_floor(&self) -> bool {
        self.m_kib >= KDF_FLOOR.m_kib && self.t >= KDF_FLOOR.t && self.p >= KDF_FLOOR.p
    }
}

/// Settings read from `vault.json` or a server: never let them panic or exhaust memory.
fn sane(k: KdfParams, salt: &[u8]) -> Result<()> {
    let ok = (1..=10).contains(&k.t)
        && (1..=8).contains(&k.p)
        && (8 * k.p..=1 << 20).contains(&k.m_kib)
        && salt.len() >= 16;
    if ok {
        Ok(())
    } else {
        Err(Error::Locked(
            "vault.json has invalid key settings (damaged or tampered)".into(),
        ))
    }
}

/// The two halves of an account password: `auth_key` goes to the server, `wrap_key` never leaves the device.
pub struct AccountKeys {
    pub auth_key: [u8; 32],
    pub wrap_key: Key,
}

impl AccountKeys {
    /// NFC(password) → Argon2id (64 bytes) → HKDF-SHA256 split. Refuses params below `KDF_FLOOR`.
    pub fn derive(password: &str, salt: &[u8], kdf: KdfParams) -> Result<AccountKeys> {
        if !kdf.meets_floor() {
            return Err(Error::Locked(
                "these key settings are weaker than Waymark allows (server or vault.json)".into(),
            ));
        }
        sane(kdf, salt)?;
        let password: String = password.nfc().collect();
        let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(64)).expect("valid argon2 params");
        let mut ikm = [0u8; 64];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.as_bytes(), salt, &mut ikm)
            .expect("argon2");
        let hk = Hkdf::<Sha256>::new(None, &ikm);
        let (mut auth_key, mut wrap_key) = ([0u8; 32], [0u8; 32]);
        hk.expand(b"waymark auth v2", &mut auth_key)
            .expect("32 bytes");
        hk.expand(b"waymark wrap v2", &mut wrap_key)
            .expect("32 bytes");
        Ok(AccountKeys {
            auth_key,
            wrap_key: Key(wrap_key),
        })
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// `vault.json`: the master key wrapped by the passphrase (version 1, folder sync) or the account
/// password's `wrap_key` (version 2, server sync), and by the recovery key.
#[derive(Clone, Serialize, Deserialize)]
pub struct VaultFile {
    pub version: u32,
    pub kdf: KdfParams,
    #[serde(with = "hex")]
    pub salt: Vec<u8>,
    #[serde(with = "hex")]
    pub by_passphrase: Vec<u8>,
    #[serde(with = "hex")]
    pub by_recovery: Vec<u8>,
    /// Version 2: HMAC(master, "waymark verifier"), proof of the master key for password reset.
    #[serde(with = "hex", default, skip_serializing_if = "Vec::is_empty")]
    pub verifier: Vec<u8>,
    /// Version 2: bumped on every password change; clients refuse an older one (rollback).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub generation: u64,
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const WRAP_AAD: &[u8] = b"waymark master key";
pub(crate) const LOCK_AAD: &[u8] = b"waymark lock key";
const LOCK_CHECK: &[u8] = b"waymark lock check";

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS random source");
    b
}

fn derive(pass: &str, salt: &[u8], k: KdfParams) -> Key {
    let params = Params::new(k.m_kib, k.t, k.p, Some(32)).expect("valid argon2 params");
    let mut out = Key([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pass.as_bytes(), salt, &mut out.0)
        .expect("argon2");
    out
}

/// 160-bit recovery key as Crockford base32 in groups of 4 (e.g. `7K2M-…`).
fn recovery_encode(bytes: &[u8; 20]) -> String {
    let mut bits = 0u32;
    let mut n = 0;
    let mut chars = vec![];
    for &b in bytes {
        bits = (bits << 8) | b as u32;
        n += 8;
        while n >= 5 {
            n -= 5;
            chars.push(CROCKFORD[((bits >> n) & 31) as usize] as char);
        }
    }
    chars
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

fn recovery_decode(s: &str) -> Option<[u8; 20]> {
    let mut out = vec![];
    let (mut bits, mut n) = (0u32, 0);
    for c in s.chars().filter(|c| c.is_ascii_alphanumeric()) {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let v = CROCKFORD.iter().position(|&x| x as char == c)? as u32;
        bits = (bits << 5) | v;
        n += 5;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out.try_into().ok()
}

fn recovery_key(bytes: &[u8; 20]) -> Key {
    // The recovery key has 160 bits of entropy: a fast hash suffices, no password stretching.
    derive(
        &recovery_encode(bytes),
        b"waymark-recovery",
        KdfParams {
            m_kib: 64,
            t: 1,
            p: 1,
        },
    )
}

impl VaultFile {
    /// New vault: returns the file, the master key and the recovery key to show the user once.
    pub fn create(pass: &str, kdf: KdfParams) -> (VaultFile, Key, String) {
        let master = Key(random());
        let rk = random::<20>();
        let salt = random::<16>().to_vec();
        let by_passphrase = seal(&derive(pass, &salt, kdf), WRAP_AAD, &master.0);
        let by_recovery = seal(&recovery_key(&rk), WRAP_AAD, &master.0);
        (
            VaultFile {
                version: 1,
                kdf,
                salt,
                by_passphrase,
                by_recovery,
                verifier: vec![],
                generation: 0,
            },
            master,
            recovery_encode(&rk),
        )
    }

    /// New server account: v2 file, master key, recovery key to show once, and `auth_key`.
    pub fn create_account(password: &str) -> (VaultFile, Key, String, [u8; 32]) {
        let master = Key(random());
        let rk = random::<20>();
        // Only `by_recovery` of this stub is used: `to_account` writes everything else.
        let stub = VaultFile {
            version: 1,
            kdf: KDF_FLOOR,
            salt: vec![],
            by_passphrase: vec![],
            by_recovery: seal(&recovery_key(&rk), WRAP_AAD, &master.0),
            verifier: vec![],
            generation: 0,
        };
        let (vf, auth) = stub.to_account(&master, password);
        (vf, master, recovery_encode(&rk), auth)
    }

    /// Moving to the server: same master key and recovery wrap, new salt and account password.
    pub fn to_account(&self, master: &Key, password: &str) -> (VaultFile, [u8; 32]) {
        let salt = random::<16>().to_vec();
        let keys = AccountKeys::derive(password, &salt, KDF_FLOOR).expect("floor params are valid");
        let vf = VaultFile {
            version: 2,
            kdf: KDF_FLOOR,
            by_passphrase: seal(&keys.wrap_key, WRAP_AAD, &master.0),
            salt,
            by_recovery: self.by_recovery.clone(),
            verifier: VaultFile::verifier_for(master),
            generation: 1,
        };
        (vf, keys.auth_key)
    }

    fn check_version(&self) -> Result<()> {
        if self.version == 1 || self.version == 2 {
            Ok(())
        } else {
            Err(Error::Locked("update Waymark to open this vault".into()))
        }
    }

    /// Version 2 only: `wrap_key` comes from `AccountKeys::derive` with this file's salt and params.
    pub fn unlock_account(&self, wrap_key: &Key) -> Result<Key> {
        self.check_version()?;
        if self.version != 2 {
            return Err(Error::Invalid(
                "this vault uses a passphrase, not an account password".into(),
            ));
        }
        if !self.kdf.meets_floor() {
            return Err(Error::Locked(
                "vault.json has key settings weaker than Waymark allows".into(),
            ));
        }
        self.unwrap_with(wrap_key, &self.by_passphrase)
    }

    /// Change the account password: new salt, generation + 1. Returns the new `auth_key`.
    pub fn rewrap_account(&mut self, master: &Key, new_password: &str) -> [u8; 32] {
        self.salt = random::<16>().to_vec();
        if !self.kdf.meets_floor() || sane(self.kdf, &self.salt).is_err() {
            self.kdf = KDF_FLOOR;
        }
        let keys = AccountKeys::derive(new_password, &self.salt, self.kdf).expect("checked params");
        self.by_passphrase = seal(&keys.wrap_key, WRAP_AAD, &master.0);
        self.generation += 1;
        keys.auth_key
    }

    pub fn verifier_for(master: &Key) -> Vec<u8> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&master.0).expect("any key length");
        mac.update(b"waymark verifier");
        mac.finalize().into_bytes().to_vec()
    }

    /// Proof of the master key for `/v1/password/reset`. Never stored in
    /// `vault.json` (unlike `verifier`, which any device token can read); the
    /// server keeps only its SHA-256 from setup.
    pub fn reset_proof_for(master: &Key) -> [u8; 32] {
        let mut mac = Hmac::<Sha256>::new_from_slice(&master.0).expect("any key length");
        mac.update(b"waymark reset v2");
        mac.finalize().into_bytes().into()
    }

    /// Rollback guard: `seen_generation` is the highest this device has seen.
    pub fn check_newer_than(&self, seen_generation: u64) -> Result<()> {
        if self.generation < seen_generation {
            return Err(Error::Locked(
                "vault.json is older than one this device has seen".into(),
            ));
        }
        Ok(())
    }

    fn unwrap_with(&self, k: &Key, wrapped: &[u8]) -> Result<Key> {
        let m = Zeroizing::new(
            open(k, WRAP_AAD, wrapped)
                .map_err(|_| Error::Locked("wrong passphrase or recovery key".into()))?,
        );
        Ok(Key(m
            .as_slice()
            .try_into()
            .map_err(|_| Error::Locked("bad master key".into()))?))
    }

    pub fn unlock(&self, pass: &str) -> Result<Key> {
        self.check_version()?;
        if self.version == 2 {
            return Err(Error::Invalid(
                "this vault uses an account password: sign in to the server".into(),
            ));
        }
        // vault.json sits in a shared folder: never let its settings panic or exhaust memory.
        sane(self.kdf, &self.salt)?;
        self.unwrap_with(&derive(pass, &self.salt, self.kdf), &self.by_passphrase)
    }

    pub fn unlock_recovery(&self, rk: &str) -> Result<Key> {
        self.check_version()?;
        let bytes = recovery_decode(rk)
            .ok_or_else(|| Error::Locked("that is not a recovery key".into()))?;
        self.unwrap_with(&recovery_key(&bytes), &self.by_recovery)
    }

    /// New passphrase: re-wrap the same master key, nothing is re-encrypted.
    pub fn rewrap(&mut self, master: &Key, new_pass: &str) {
        self.salt = random::<16>().to_vec();
        self.by_passphrase = seal(&derive(new_pass, &self.salt, self.kdf), WRAP_AAD, &master.0);
    }
}

pub fn new_key() -> Key {
    Key(random())
}

/// A fresh recovery key, in the format the user is shown.
pub fn new_recovery_key() -> String {
    recovery_encode(&random())
}

fn hmac(key: &Key, data: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(&key.0).expect("any key length");
    mac.update(data);
    mac
}

/// HMAC-SHA256 as 64 lowercase hex characters.
pub fn keyed_hash(key: &Key, data: &[u8]) -> String {
    let tag = hmac(key, data).finalize().into_bytes();
    tag.iter().map(|x| format!("{x:02x}")).collect()
}

/// A lock key wrapped by the lock password and by the recovery key.
#[derive(Clone, Serialize, Deserialize)]
pub struct LockWrap {
    pub kdf: KdfParams,
    #[serde(with = "hex")]
    pub salt: Vec<u8>,
    #[serde(with = "hex")]
    pub by_password: Vec<u8>,
    #[serde(with = "hex")]
    pub by_recovery: Vec<u8>,
    /// HMAC(lock, "waymark lock check"): tells whether a key is this wrap's key.
    #[serde(with = "hex")]
    pub check: Vec<u8>,
}

impl LockWrap {
    pub fn new(lock: &Key, password: &str, recovery: &str) -> Result<LockWrap> {
        let bytes = recovery_decode(recovery)
            .ok_or_else(|| Error::Invalid("that is not a recovery key".into()))?;
        let mut wrap = LockWrap {
            kdf: KdfParams::default(),
            salt: vec![],
            by_password: vec![],
            by_recovery: seal(&recovery_key(&bytes), LOCK_AAD, &lock.0),
            check: hmac(lock, LOCK_CHECK).finalize().into_bytes().to_vec(),
        };
        wrap.rewrap_password(lock, password)?;
        Ok(wrap)
    }

    /// Refuses a key other than this wrap's own (e.g. a side swapped in from another wrap).
    fn unwrap_with(&self, k: &Key, wrapped: &[u8]) -> Option<Key> {
        let plain = Zeroizing::new(open(k, LOCK_AAD, wrapped).ok()?);
        let lock = Key(plain.as_slice().try_into().ok()?);
        self.opens_with(&lock).then_some(lock)
    }

    pub fn open_password(&self, password: &str) -> Result<Key> {
        // The wrap arrives through sync: never let its settings panic or exhaust memory.
        sane(self.kdf, &self.salt)
            .ok()
            .and_then(|()| {
                let password = Zeroizing::new(password.nfc().collect::<String>());
                self.unwrap_with(&derive(&password, &self.salt, self.kdf), &self.by_password)
            })
            .ok_or_else(|| Error::Invalid("Wrong lock password".into()))
    }

    pub fn open_recovery(&self, recovery: &str) -> Result<Key> {
        recovery_decode(recovery)
            .and_then(|bytes| self.unwrap_with(&recovery_key(&bytes), &self.by_recovery))
            .ok_or_else(|| Error::Invalid("Wrong recovery key".into()))
    }

    pub fn opens_with(&self, lock: &Key) -> bool {
        hmac(lock, LOCK_CHECK).verify_slice(&self.check).is_ok()
    }

    /// New lock password: new salt, same lock key. Refuses a `lock` that isn't this wrap's key.
    pub fn rewrap_password(&mut self, lock: &Key, new_password: &str) -> Result<()> {
        if !self.opens_with(lock) {
            return Err(Error::Invalid("that is not this lock's key".into()));
        }
        let password = Zeroizing::new(new_password.nfc().collect::<String>());
        self.kdf = KdfParams::default();
        self.salt = random::<16>().to_vec();
        let wrap_key = derive(&password, &self.salt, self.kdf);
        self.by_password = seal(&wrap_key, LOCK_AAD, &lock.0);
        Ok(())
    }
}

/// `nonce (24 B) || ciphertext`. `aad` binds the file to its path, so files can't be swapped.
pub fn seal(key: &Key, aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let nonce: [u8; 24] = random();
    let cipher = XChaCha20Poly1305::new(&key.0.into());
    let ct = cipher
        .encrypt(&XNonce::from(nonce), Payload { msg: plain, aad })
        .expect("encrypt");
    [nonce.as_slice(), &ct].concat()
}

pub fn open(key: &Key, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < 24 + 16 {
        return Err(Error::Locked("file too short".into()));
    }
    let (nonce, ct) = sealed.split_at(24);
    let nonce: [u8; 24] = nonce.try_into().expect("24 bytes");
    XChaCha20Poly1305::new(&key.0.into())
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
        .map_err(|_| Error::Locked("file failed its integrity check".into()))
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&b.iter().map(|x| format!("{x:02x}")).collect::<String>())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        (0..s.len())
            .step_by(2)
            .map(|i| {
                s.get(i..i + 2)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                    .ok_or_else(|| D::Error::custom("bad hex"))
            })
            .collect()
    }
}
