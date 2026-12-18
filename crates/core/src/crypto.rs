//! Master key, its two wrappings in `vault.json`, and file sealing (XChaCha20-Poly1305).
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

pub struct Key(pub [u8; 32]);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        KdfParams {
            m_kib: 65536,
            t: 3,
            p: 1,
        }
    }
}

/// `vault.json` in the sync folder: the master key wrapped by the passphrase and by the recovery key.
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
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const WRAP_AAD: &[u8] = b"waymark master key";

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS random source");
    b
}

fn derive(pass: &str, salt: &[u8], k: KdfParams) -> Key {
    let params = Params::new(k.m_kib, k.t, k.p, Some(32)).expect("valid argon2 params");
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pass.as_bytes(), salt, &mut out)
        .expect("argon2");
    Key(out)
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
            },
            master,
            recovery_encode(&rk),
        )
    }

    fn unwrap_with(&self, k: &Key, wrapped: &[u8]) -> Result<Key> {
        let m = open(k, WRAP_AAD, wrapped)
            .map_err(|_| Error::Locked("wrong passphrase or recovery key".into()))?;
        Ok(Key(m
            .try_into()
            .map_err(|_| Error::Locked("bad master key".into()))?))
    }

    pub fn unlock(&self, pass: &str) -> Result<Key> {
        // vault.json sits in a shared folder: never let its settings panic or exhaust memory.
        let k = self.kdf;
        let sane = (1..=10).contains(&k.t)
            && (1..=8).contains(&k.p)
            && (8 * k.p..=1 << 20).contains(&k.m_kib)
            && self.salt.len() >= 16;
        if !sane {
            return Err(Error::Locked(
                "vault.json has invalid key settings (damaged or tampered)".into(),
            ));
        }
        self.unwrap_with(&derive(pass, &self.salt, self.kdf), &self.by_passphrase)
    }

    pub fn unlock_recovery(&self, rk: &str) -> Result<Key> {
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
