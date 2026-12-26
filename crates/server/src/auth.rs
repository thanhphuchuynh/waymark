//! Prelogin, first-device setup, login, login limits and the bearer-token extractor.
//!
//! Failures are rows in `failures` keyed `pair:<name>:<ip>`, `ip:<ip>` and
//! `user:<name>`: 5 per user+IP, then a wait of 1 minute doubling to 1 hour;
//! 20 per IP an hour; 50 per user a day (`reset-login` clears it). A request
//! that is refused for the limits is not checked and not counted.

use std::io::Write;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;

use axum::Json;
use axum::extract::{ConnectInfo, FromRequestParts, Path as UrlPath, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::AppState;
use crate::blobs::locked;
use crate::db::{forget_device, random, valid_name};

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kdf {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

/// The client's defaults and the least the server accepts (`KDF_FLOOR` in core).
pub const KDF_FLOOR: Kdf = Kdf {
    m_kib: 65536,
    t: 3,
    p: 1,
};

impl Kdf {
    /// At least the floor, and no more than clients will run (core's `sane`).
    fn acceptable(&self) -> bool {
        (KDF_FLOOR.t..=10).contains(&self.t)
            && (KDF_FLOOR.p..=8).contains(&self.p)
            && (KDF_FLOOR.m_kib..=1 << 20).contains(&self.m_kib)
    }
}

pub struct ApiError(pub(crate) StatusCode, pub(crate) Value);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut res = (self.0, Json(&self.1)).into_response();
        if let Some(s) = self.1["retry_after_s"].as_i64() {
            res.headers_mut().insert(header::RETRY_AFTER, s.into());
        }
        res
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        eprintln!("database: {e}");
        server_error()
    }
}

impl From<crate::db::Error> for ApiError {
    fn from(e: crate::db::Error) -> Self {
        eprintln!("{e}");
        server_error()
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        eprintln!("files: {e}");
        server_error()
    }
}

fn server_error() -> ApiError {
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({"error": "server error"}),
    )
}

fn bad(msg: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, json!({"error": msg}))
}

/// The one answer for unknown users, wrong passwords and bad setup codes.
fn wrong() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        json!({"error": "wrong username or password"}),
    )
}

pub(crate) fn not_signed_in() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, json!({"error": "not signed in"}))
}

/// `/password/reset` with a wrong reset proof or for an unknown user.
fn wrong_reset_proof() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        json!({"error": "wrong username or recovery key"}),
    )
}

/// `/password/reset` with neither a token of that user nor a valid admin code.
fn no_reset_proof() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        json!({"error": "sign in on one of your devices or use a reset code from the admin"}),
    )
}

/// SQLite and fsync off the async workers.
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|_| Err(server_error()))
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    parts
        .iter()
        .fold(Sha256::new(), |h, p| h.chain_update(p))
        .finalize()
        .into()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && std::hint::black_box(a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y))) == 0
}

fn hex_bytes(
    s: &str,
    what: &str,
    lens: std::ops::RangeInclusive<usize>,
) -> Result<Vec<u8>, ApiError> {
    hex::decode(s)
        .ok()
        .filter(|b| lens.contains(&b.len()))
        .ok_or_else(|| bad(&format!("{what}: wrong format")))
}

/// The client's address: the socket peer, or the last `X-Forwarded-For` hop
/// when the peer is `WAYMARK_TRUSTED_PROXY` (earlier hops are the client's to forge).
pub struct ClientIp(pub IpAddr);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let ConnectInfo(peer) = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .ok_or_else(server_error)?;
        let peer = peer.ip().to_canonical();
        if state.cfg.trusted_proxy.map(|p| p.to_canonical()) != Some(peer) {
            return Ok(ClientIp(peer));
        }
        let forwarded = parts
            .headers
            .get_all("x-forwarded-for")
            .iter()
            .next_back()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse::<IpAddr>().ok());
        Ok(ClientIp(forwarded.map_or(peer, |ip| ip.to_canonical())))
    }
}

fn bearer(headers: &HeaderMap) -> Option<Vec<u8>> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|t| hex::decode(t.trim()).ok())
        .filter(|t| t.len() == 32)
}

/// A signed-in device, from `Authorization: Bearer <token>`.
#[derive(Clone)]
pub struct Authed {
    pub user_id: i64,
    pub device_id: String,
    /// SHA-256 of the token that signed in.
    pub(crate) token_hash: [u8; 32],
}

impl FromRequestParts<AppState> for Authed {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = bearer(&parts.headers).ok_or_else(not_signed_in)?;
        let state = state.clone();
        blocking(move || {
            let now = state.now();
            let conn = state.db.conn();
            let hash = sha256(&[&token]);
            let (user_id, device_id) = conn
                .query_row(
                    "SELECT user_id, id FROM devices WHERE token_hash = ?1",
                    [&hash],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or_else(not_signed_in)?;
            conn.execute(
                "UPDATE devices SET last_seen = ?1 WHERE token_hash = ?2 AND last_seen <= ?1 - 60",
                params![now, hash],
            )?;
            Ok(Authed {
                user_id,
                device_id,
                token_hash: hash,
            })
        })
        .await
    }
}

/// Seconds until `user` may try again from `ip`, if it must wait. `user_window: false` for
/// admin-code resets: the code is the way out of a per-user lockout, so others flooding
/// failures for that name must not block it (the user+IP and IP limits still apply).
fn wait_for(
    conn: &Connection,
    user: &str,
    ip: &str,
    now: i64,
    user_window: bool,
) -> rusqlite::Result<Option<i64>> {
    let (n, last): (i64, Option<i64>) = conn.query_row(
        "SELECT count(*), max(at) FROM failures WHERE key = ?1 AND at > ?2",
        params![format!("pair:{user}:{ip}"), now - DAY],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut wait = match last {
        Some(last) if n >= 5 => last + (60 << (n - 5).min(6)).min(HOUR) - now,
        _ => 0,
    };
    // Until the `max`-th most recent failure leaves the window.
    let mut window = |key: String, max: i64, secs: i64| -> rusqlite::Result<()> {
        let at: Option<i64> = conn
            .query_row(
                "SELECT at FROM failures WHERE key = ?1 AND at > ?2
                 ORDER BY at DESC LIMIT 1 OFFSET ?3",
                params![key, now - secs, max - 1],
                |r| r.get(0),
            )
            .optional()?;
        wait = wait.max(at.map_or(0, |at| at + secs - now));
        Ok(())
    };
    window(format!("ip:{ip}"), 20, HOUR)?;
    if user_window {
        window(format!("user:{user}"), 50, DAY)?;
    }
    Ok((wait > 0).then_some(wait))
}

fn limited(wait: i64) -> ApiError {
    ApiError(
        StatusCode::TOO_MANY_REQUESTS,
        json!({"error": "too many failed sign-ins, try again later", "retry_after_s": wait}),
    )
}

/// Names that can't exist count against the IP only, so junk can't pile up keys.
fn record_failure(conn: &Connection, user: &str, ip: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM failures WHERE at <= ?1", [now - DAY])?;
    let mut keys = vec![format!("ip:{ip}")];
    if valid_name(user) {
        keys.push(format!("pair:{user}:{ip}"));
        keys.push(format!("user:{user}"));
    }
    for key in keys {
        conn.execute(
            "INSERT INTO failures (key, at) VALUES (?1, ?2)",
            params![key, now],
        )?;
    }
    Ok(())
}

fn clear_pair(conn: &Connection, user: &str, ip: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM failures WHERE key = ?1",
        [format!("pair:{user}:{ip}")],
    )
}

/// The id becomes a folder name (`devices/<id>/`) and a path segment.
pub(crate) fn valid_device_id(id: &str) -> bool {
    let ok = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
    (1..=64).contains(&id.len()) && id.bytes().all(ok)
}

struct Device<'a> {
    id: &'a str,
    name: &'a str,
}

impl Device<'_> {
    fn check(id: &str, name: &str) -> Result<(), ApiError> {
        if !valid_device_id(id) {
            return Err(bad("sync_device_id: wrong format"));
        }
        if !(1..=200).contains(&name.len()) {
            return Err(bad("device_name: 1 to 200 bytes"));
        }
        Ok(())
    }

    /// One token per device id: signing in again replaces it.
    fn sign_in(&self, conn: &Connection, user_id: i64, now: i64) -> rusqlite::Result<String> {
        let token = random::<32>();
        conn.execute(
            "INSERT INTO devices (id, user_id, name, token_hash, created_at, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT (user_id, id) DO UPDATE
             SET name = excluded.name, token_hash = excluded.token_hash, last_seen = excluded.last_seen",
            params![self.id, user_id, self.name, sha256(&[&token]), now],
        )?;
        Ok(hex::encode(token))
    }
}

#[derive(Deserialize)]
pub struct PreloginQuery {
    user: String,
}

pub async fn prelogin(
    State(state): State<AppState>,
    Query(q): Query<PreloginQuery>,
) -> Result<Json<Value>, ApiError> {
    blocking(move || {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&state.db.server_secret()).expect("any key length");
        mac.update(q.user.as_bytes());
        let fake = mac.finalize().into_bytes();
        let row: Option<(Vec<u8>, String)> = state
            .db
            .conn()
            .query_row(
                "SELECT salt, kdf_json FROM users WHERE name = ?1 AND auth_hash IS NOT NULL",
                [&q.user],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (salt, kdf) = match row {
            Some((salt, kdf)) => (
                salt,
                serde_json::from_str(&kdf).map_err(|_| server_error())?,
            ),
            None => (fake[..16].to_vec(), KDF_FLOOR),
        };
        // `set_up` is always true: anything else would tell names apart.
        Ok(Json(
            json!({"salt": hex::encode(salt), "kdf": kdf, "set_up": true}),
        ))
    })
    .await
}

#[derive(Deserialize)]
pub struct SetupRequest {
    user: String,
    code: String,
    salt: String,
    kdf: Kdf,
    auth_key: String,
    verifier: String,
    /// HMAC(master key, "waymark reset v2"); only its hash is kept. Missing is
    /// a 400 from the format check, not axum's 422.
    #[serde(default)]
    reset_proof: String,
    vault_json: String,
    device_name: String,
    sync_device_id: String,
}

/// The parts of `vault.json` (version 2) the server keeps a copy of.
#[derive(Deserialize)]
struct VaultV2 {
    version: u32,
    kdf: Kdf,
    salt: String,
    by_recovery: String,
    verifier: String,
    #[serde(default)]
    generation: u64,
}

pub async fn setup(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<SetupRequest>,
) -> Result<Json<Value>, ApiError> {
    let auth_key = hex_bytes(&req.auth_key, "auth_key", 32..=32)?;
    let salt = hex_bytes(&req.salt, "salt", 16..=64)?;
    let verifier = hex_bytes(&req.verifier, "verifier", 32..=32)?;
    let reset_proof = hex_bytes(&req.reset_proof, "reset_proof", 32..=32)?;
    Device::check(&req.sync_device_id, &req.device_name)?;
    let ip = ip.to_string();
    blocking(move || {
        let now = state.now();
        let mut conn = state.db.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(wait) = wait_for(&tx, &req.user, &ip, now, true)? {
            return Err(limited(wait));
        }
        // Only for users who never set a password; a reset-login code is for /password/reset.
        let row: Option<(i64, Option<Vec<u8>>, Option<i64>)> = tx
            .query_row(
                "SELECT id, setup_code_hash, setup_code_expires FROM users
                 WHERE name = ?1 AND auth_hash IS NULL",
                [&req.user],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let typed = state.db.setup_code_hash(&req.code);
        let (id, stored, expires) = row.unwrap_or((0, None, None));
        let matches = ct_eq(&typed, stored.as_deref().unwrap_or(&[0; 32]));
        if !(matches && stored.is_some() && expires.is_some_and(|e| now < e)) {
            record_failure(&tx, &req.user, &ip, now)?;
            tx.commit()?;
            return Err(wrong());
        }

        if !req.kdf.acceptable() {
            return Err(bad(
                "key settings are below the minimum (64 MiB, t=3) or too large",
            ));
        }
        let vault: VaultV2 = serde_json::from_str(&req.vault_json)
            .map_err(|_| bad("vault_json: not a vault file"))?;
        let by_recovery = hex_bytes(&vault.by_recovery, "vault_json by_recovery", 1..=1024)?;
        if vault.version != 2
            || vault.kdf != req.kdf
            || hex::decode(&vault.salt).ok() != Some(salt.clone())
            || hex::decode(&vault.verifier).ok() != Some(verifier.clone())
        {
            return Err(bad(
                "vault_json: must be version 2 with the same salt, kdf and verifier",
            ));
        }

        write_atomic(
            &state.db.user_dir(id),
            "vault.json",
            req.vault_json.as_bytes(),
        )?;
        let auth_salt = random::<16>();
        tx.execute(
            "UPDATE users SET salt = ?1, kdf_json = ?2, auth_salt = ?3, auth_hash = ?4,
                 verifier = ?5, recovery_wrap = ?6, reset_hash = ?7,
                 setup_code_hash = NULL, setup_code_expires = NULL
             WHERE id = ?8",
            params![
                salt,
                serde_json::to_string(&req.kdf).expect("plain struct"),
                auth_salt,
                sha256(&[&auth_salt, &auth_key]),
                verifier,
                hex::encode(by_recovery),
                sha256(&[&reset_proof]),
                id
            ],
        )?;
        let device = Device {
            id: &req.sync_device_id,
            name: &req.device_name,
        };
        let token = device.sign_in(&tx, id, now)?;
        clear_pair(&tx, &req.user, &ip)?;
        tx.commit()?;
        Ok(Json(json!({"token": token})))
    })
    .await
}

#[derive(Deserialize)]
pub struct LoginRequest {
    user: String,
    auth_key: String,
    device_name: String,
    sync_device_id: String,
}

pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<LoginRequest>,
) -> Result<Json<Value>, ApiError> {
    let auth_key = hex_bytes(&req.auth_key, "auth_key", 32..=32)?;
    Device::check(&req.sync_device_id, &req.device_name)?;
    let ip = ip.to_string();
    blocking(move || {
        let now = state.now();
        let mut conn = state.db.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(wait) = wait_for(&tx, &req.user, &ip, now, true)? {
            return Err(limited(wait));
        }
        let row: Option<(i64, Vec<u8>, Vec<u8>)> = tx
            .query_row(
                "SELECT id, auth_salt, auth_hash FROM users WHERE name = ?1 AND auth_hash IS NOT NULL",
                [&req.user],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        // Unknown users get the same hash and compare, so timing doesn't tell.
        let (id, auth_salt, auth_hash) = row.unwrap_or((0, vec![0; 16], vec![0; 32]));
        let matches = ct_eq(&sha256(&[&auth_salt, &auth_key]), &auth_hash);
        if !(matches && id != 0) {
            record_failure(&tx, &req.user, &ip, now)?;
            tx.commit()?;
            return Err(wrong());
        }
        let device = Device { id: &req.sync_device_id, name: &req.device_name };
        let token = device.sign_in(&tx, id, now)?;
        clear_pair(&tx, &req.user, &ip)?;
        tx.commit()?;
        state.events.disconnect(id, device.id);
        Ok(Json(json!({"token": token})))
    })
    .await
}

/// `GET /v1/devices`: this user's signed-in devices.
pub async fn devices(State(state): State<AppState>, who: Authed) -> Result<Json<Value>, ApiError> {
    blocking(move || {
        let conn = state.db.conn();
        let mut q = conn.prepare(
            "SELECT id, name, created_at, last_seen FROM devices WHERE user_id = ?1
             ORDER BY created_at, id",
        )?;
        let rows = q
            .query_map([who.user_id], |r| {
                let id: String = r.get(0)?;
                Ok(json!({
                    "this_device": id == who.device_id,
                    "id": id,
                    "name": r.get::<_, String>(1)?,
                    "created_at": r.get::<_, i64>(2)?,
                    "last_seen": r.get::<_, i64>(3)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Json(Value::Array(rows)))
    })
    .await
}

/// `DELETE /v1/devices/<id>`: signs another device out and deletes its files.
pub async fn revoke_device(
    State(state): State<AppState>,
    who: Authed,
    UrlPath(id): UrlPath<String>,
) -> Result<StatusCode, ApiError> {
    if !valid_device_id(&id) {
        return Err(bad("not a device id"));
    }
    if id == who.device_id {
        return Err(bad("that is this device: sign out with DELETE /v1/session"));
    }
    let (state2, who2, id2) = (state.clone(), who.clone(), id.clone());
    let counter = blocking(move || {
        locked(&state2, &who2, |tx| {
            let dir = state2.db.user_dir(who2.user_id);
            Ok(forget_device(tx, &dir, who2.user_id, &id2)?)
        })
    })
    .await?
    .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, json!({"error": "no such device"})))?;
    state.events.disconnect(who.user_id, &id);
    let path = format!("devices/{id}");
    state
        .events
        .notify(who.user_id, &who.device_id, &path, counter);
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /v1/devices/<id>/session`: signs another device out; its files stay. For one that may
/// be stolen while its last changes aren't safe elsewhere yet.
pub async fn sign_out_device(
    State(state): State<AppState>,
    who: Authed,
    UrlPath(id): UrlPath<String>,
) -> Result<StatusCode, ApiError> {
    if !valid_device_id(&id) {
        return Err(bad("not a device id"));
    }
    if id == who.device_id {
        return Err(bad("that is this device: sign out with DELETE /v1/session"));
    }
    end_session(state, who.user_id, id).await
}

/// `DELETE /v1/session`: signs this device out; its files stay.
pub async fn sign_out(State(state): State<AppState>, who: Authed) -> Result<StatusCode, ApiError> {
    end_session(state, who.user_id, who.device_id).await
}

async fn end_session(state: AppState, user: i64, device: String) -> Result<StatusCode, ApiError> {
    blocking(move || {
        state.db.conn().execute(
            "DELETE FROM devices WHERE user_id = ?1 AND id = ?2",
            params![user, device],
        )?;
        state.events.disconnect(user, &device);
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

/// A new password's parts, checked for format only.
struct NewPassword {
    auth_key: Vec<u8>,
    salt: Vec<u8>,
    kdf: Kdf,
    vault_json: String,
}

impl NewPassword {
    fn parse(auth_key: &str, salt: &str, kdf: Kdf, vault_json: String) -> Result<Self, ApiError> {
        Ok(NewPassword {
            auth_key: hex_bytes(auth_key, "new_auth_key", 32..=32)?,
            salt: hex_bytes(salt, "new_salt", 16..=64)?,
            kdf,
            vault_json,
        })
    }

    /// Checks the new `vault.json` against the stored one, then swaps it and the
    /// users row under `tx` and commits; returns the change counter. The file is
    /// renamed in before the commit and put back if the commit fails.
    // ponytail: a crash between the rename and the commit leaves the new file with
    // the old row (the old password signs in but can't unwrap); the recovery key
    // and /password/reset get out of it. Stage + reconcile at startup if that matters.
    fn swap(self, state: &AppState, tx: Transaction, user_id: i64) -> Result<i64, ApiError> {
        if !self.kdf.acceptable() {
            return Err(bad(
                "key settings are below the minimum (64 MiB, t=3) or too large",
            ));
        }
        let (verifier, recovery_wrap): (Vec<u8>, String) = tx.query_row(
            "SELECT verifier, recovery_wrap FROM users WHERE id = ?1",
            [user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let recovery_wrap = hex::decode(recovery_wrap).map_err(|_| server_error())?;
        let dir = state.db.user_dir(user_id);
        let old = std::fs::read(dir.join("vault.json"))?;
        let stored: VaultV2 = serde_json::from_slice(&old).map_err(|_| server_error())?;
        let vault: VaultV2 = serde_json::from_str(&self.vault_json)
            .map_err(|_| bad("vault_json: not a vault file"))?;
        // Compared as bytes, so hex case doesn't matter.
        let same = |hex: &str, bytes: &[u8]| hex::decode(hex).ok().as_deref() == Some(bytes);
        if vault.version != 2 || vault.kdf != self.kdf || !same(&vault.salt, &self.salt) {
            return Err(bad(
                "vault_json: must be version 2 with the new salt and kdf",
            ));
        }
        if stored.generation.checked_add(1) != Some(vault.generation) {
            return Err(bad(
                "vault_json: generation must be one more than the server's; fetch vault.json again",
            ));
        }
        if !same(&vault.by_recovery, &recovery_wrap) || !same(&vault.verifier, &verifier) {
            return Err(bad(
                "vault_json: the recovery key wrap and verifier must stay the same",
            ));
        }
        let auth_salt = random::<16>();
        let counter = tx.query_row(
            "UPDATE users SET salt = ?1, kdf_json = ?2, auth_salt = ?3, auth_hash = ?4,
                 setup_code_hash = NULL, setup_code_expires = NULL, counter = counter + 1
             WHERE id = ?5 RETURNING counter",
            params![
                self.salt,
                serde_json::to_string(&self.kdf).expect("plain struct"),
                auth_salt,
                sha256(&[&auth_salt, &self.auth_key]),
                user_id
            ],
            |r| r.get(0),
        )?;
        write_atomic(&dir, "vault.json", self.vault_json.as_bytes())?;
        if let Err(e) = tx.commit() {
            write_atomic(&dir, "vault.json", &old)?;
            return Err(e.into());
        }
        Ok(counter)
    }
}

#[derive(Deserialize)]
pub struct PasswordRequest {
    old_auth_key: String,
    new_auth_key: String,
    new_salt: String,
    new_kdf: Kdf,
    vault_json: String,
    #[serde(default)]
    sign_out_others: bool,
}

/// `POST /v1/password`: needs the old `auth_key`, not just the token.
pub async fn change_password(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    who: Authed,
    Json(req): Json<PasswordRequest>,
) -> Result<Json<Value>, ApiError> {
    let old_key = hex_bytes(&req.old_auth_key, "old_auth_key", 32..=32)?;
    let new = NewPassword::parse(
        &req.new_auth_key,
        &req.new_salt,
        req.new_kdf,
        req.vault_json,
    )?;
    let ip = ip.to_string();
    let (state2, who2) = (state.clone(), who.clone());
    let (counter, signed_out) = blocking(move || {
        let now = state2.now();
        let mut conn = state2.db.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (name, auth_salt, auth_hash): (String, Vec<u8>, Vec<u8>) = tx
            .query_row(
                "SELECT users.name, auth_salt, auth_hash FROM devices
                 JOIN users ON users.id = devices.user_id
                 WHERE devices.user_id = ?1 AND devices.id = ?2 AND auth_hash IS NOT NULL",
                params![who2.user_id, who2.device_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(not_signed_in)?;
        if let Some(wait) = wait_for(&tx, &name, &ip, now, true)? {
            return Err(limited(wait));
        }
        if !ct_eq(&sha256(&[&auth_salt, &old_key]), &auth_hash) {
            record_failure(&tx, &name, &ip, now)?;
            tx.commit()?;
            return Err(wrong());
        }
        clear_pair(&tx, &name, &ip)?;
        let mut signed_out: Vec<String> = vec![];
        if req.sign_out_others {
            signed_out = tx
                .prepare("DELETE FROM devices WHERE user_id = ?1 AND id != ?2 RETURNING id")?
                .query_map(params![who2.user_id, who2.device_id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok((new.swap(&state2, tx, who2.user_id)?, signed_out))
    })
    .await?;
    for device in &signed_out {
        state.events.disconnect(who.user_id, device);
    }
    state
        .events
        .notify(who.user_id, &who.device_id, "vault.json", counter);
    Ok(Json(json!({})))
}

/// id, reset proof hash, admin code hash and expiry.
type ResetRow = (i64, Vec<u8>, Option<Vec<u8>>, Option<i64>);

#[derive(Deserialize)]
pub struct ResetRequest {
    user: String,
    reset_proof: String,
    #[serde(default)]
    code: Option<String>,
    new_auth_key: String,
    new_salt: String,
    new_kdf: Kdf,
    vault_json: String,
}

/// `POST /v1/password/reset`: the reset proof (of the master key; not in
/// `vault.json`, so a token can't read it) plus either
/// a token of that user or an unexpired admin `reset-login` code, used up here.
pub async fn reset_password(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(req): Json<ResetRequest>,
) -> Result<Json<Value>, ApiError> {
    let proof = sha256(&[&hex_bytes(&req.reset_proof, "reset_proof", 32..=32)?]);
    let new = NewPassword::parse(
        &req.new_auth_key,
        &req.new_salt,
        req.new_kdf,
        req.vault_json,
    )?;
    let token_hash = bearer(&headers).map(|t| sha256(&[&t]));
    let ip = ip.to_string();
    let state2 = state.clone();
    let (user_id, counter) = blocking(move || {
        let now = state2.now();
        let mut conn = state2.db.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(wait) = wait_for(&tx, &req.user, &ip, now, req.code.is_none())? {
            return Err(limited(wait));
        }
        let row: Option<ResetRow> = tx
            .query_row(
                "SELECT id, reset_hash, setup_code_hash, setup_code_expires FROM users
                 WHERE name = ?1 AND auth_hash IS NOT NULL AND reset_hash IS NOT NULL",
                [&req.user],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        // Unknown users get the same compare, so timing doesn't tell.
        let (id, stored, code_hash, expires) = row.unwrap_or((0, vec![0; 32], None, None));
        if !(ct_eq(&proof, &stored) && id != 0) {
            record_failure(&tx, &req.user, &ip, now)?;
            tx.commit()?;
            return Err(wrong_reset_proof());
        }
        let by_token = match token_hash {
            Some(h) => tx
                .query_row(
                    "SELECT 1 FROM devices WHERE token_hash = ?1 AND user_id = ?2",
                    params![h, id],
                    |_| Ok(()),
                )
                .optional()?
                .is_some(),
            None => false,
        };
        let by_code = req.code.as_deref().is_some_and(|c| {
            let typed = state2.db.setup_code_hash(c);
            ct_eq(&typed, code_hash.as_deref().unwrap_or(&[0; 32]))
                && code_hash.is_some()
                && expires.is_some_and(|e| now < e)
        });
        if !(by_token || by_code) {
            record_failure(&tx, &req.user, &ip, now)?;
            tx.commit()?;
            return Err(no_reset_proof());
        }
        clear_pair(&tx, &req.user, &ip)?;
        // `swap` clears the code, so it works once.
        Ok((id, new.swap(&state2, tx, id)?))
    })
    .await?;
    state.events.notify(user_id, "", "vault.json", counter);
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
pub struct ResetVaultRequest {
    user: String,
    code: String,
}

/// `POST /v1/password/reset/vault`: the user's `vault.json` for a forgot-password reset on
/// a device with no token, given an unexpired admin `reset-login` code (not used up here).
pub async fn reset_vault(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Json(req): Json<ResetVaultRequest>,
) -> Result<Json<Value>, ApiError> {
    let ip = ip.to_string();
    blocking(move || {
        let now = state.now();
        let mut conn = state.db.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(wait) = wait_for(&tx, &req.user, &ip, now, false)? {
            return Err(limited(wait));
        }
        let row: Option<(i64, Option<Vec<u8>>, Option<i64>)> = tx
            .query_row(
                "SELECT id, setup_code_hash, setup_code_expires FROM users
                 WHERE name = ?1 AND auth_hash IS NOT NULL",
                [&req.user],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        // Unknown users get the same compare, so timing doesn't tell.
        let (id, stored, expires) = row.unwrap_or((0, None, None));
        let typed = state.db.setup_code_hash(&req.code);
        let ok = ct_eq(&typed, stored.as_deref().unwrap_or(&[0; 32]))
            && stored.is_some()
            && expires.is_some_and(|e| now < e)
            && id != 0;
        if !ok {
            record_failure(&tx, &req.user, &ip, now)?;
            tx.commit()?;
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                json!({"error": "wrong username or reset code"}),
            ));
        }
        let vault = std::fs::read_to_string(state.db.user_dir(id).join("vault.json"))
            .map_err(|_| server_error())?;
        Ok(Json(json!({"vault_json": vault})))
    })
    .await
}

/// Temp file, fsync, rename, fsync the folder.
pub(crate) fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{name}.tmp"));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::rename(&tmp, dir.join(name))?;
    std::fs::File::open(dir)?.sync_all()
}
