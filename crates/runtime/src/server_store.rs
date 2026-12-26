//! Sync storage on a `waymark-server` over HTTPS, and the account calls (sign-in, password).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::Agent;
use ureq::http::{Method, Request, Uri};
use waymark_core::crypto::KdfParams;
use waymark_core::{StoreError, SyncStore};

/// The server's default `WAYMARK_MAX_FILE_MB` (512 MiB).
pub const DEFAULT_MAX_UPLOAD: u64 = 512 << 20;
const JSON_TIMEOUT: Duration = Duration::from_secs(120);
/// Longest a read or write may make no progress before the connection is given up on.
pub const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Waits before the 2nd and 3rd attempt.
const BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(4)];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// `max(120 s, 1 s per MB)`.
fn blob_timeout(bytes: u64) -> Duration {
    JSON_TIMEOUT.max(Duration::from_secs(bytes / 1_000_000))
}

/// Only `https://`, or plain `http://` to this machine (tests, a local proxy).
pub(crate) fn check_url(url: &str) -> Result<(), String> {
    let uri = url.parse::<Uri>().ok();
    match uri.as_ref().map(|u| (u.scheme_str(), u.host())) {
        Some((Some("https"), Some(_))) => Ok(()),
        Some((Some("http"), Some("127.0.0.1" | "localhost"))) => Ok(()),
        _ => Err("the server address must start with https://".into()),
    }
}

enum Fail {
    /// No answer: connection refused or broken, timeout.
    Transport(String),
    Status(u16, String),
}

impl Fail {
    fn message(self) -> String {
        match self {
            Fail::Transport(m) => format!("can't reach the server: {m}"),
            Fail::Status(401, m) if m == "not signed in" => "signed out of the server".into(),
            Fail::Status(507, _) => "the server is out of space".into(),
            Fail::Status(_, m) => m,
        }
    }
}

impl From<Fail> for StoreError {
    fn from(f: Fail) -> StoreError {
        match f {
            Fail::Status(404, _) => StoreError::NotFound,
            Fail::Status(401, _) => StoreError::Other("signed out of the server".into()),
            f => StoreError::Other(f.message()),
        }
    }
}

fn transient(e: &ureq::Error) -> bool {
    use ureq::Error::*;
    matches!(
        e,
        Io(_) | Timeout(_) | HostNotFound | Protocol(_) | ConnectionFailed
    )
}

fn fail(e: ureq::Error) -> Fail {
    if transient(&e) {
        Fail::Transport(e.to_string())
    } else {
        Fail::Status(0, e.to_string())
    }
}

/// Shared by every client of one app: `cancel` stops new attempts and retries (the app is
/// quitting); `abort` also gives up on requests in flight, until it is cleared; `stall` is the longest a connection may make no progress.
#[derive(Clone)]
pub struct Net {
    pub cancel: Arc<AtomicBool>,
    pub abort: Arc<AtomicBool>,
    pub stall: Duration,
    /// Requests `abort` gave up on that may still be writing (they end at their timeout).
    pub abandoned: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Net {
    /// Waits until every abandoned request is over, so a late upload can't land on top of a
    /// newer one; gives up at once while `abort` is set (the next request then fails).
    pub fn settle(&self) {
        loop {
            let mut left = self.abandoned.lock().unwrap();
            left.retain(|t| !t.is_finished());
            if left.is_empty() || self.abort.load(Ordering::SeqCst) {
                return;
            }
            drop(left);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Default for Net {
    fn default() -> Net {
        Net {
            cancel: Arc::default(),
            abort: Arc::default(),
            stall: STALL_TIMEOUT,
            abandoned: Arc::default(),
        }
    }
}

/// Proxies from the environment (`HTTPS_PROXY`…) only for https: plain http is
/// allowed to this machine only, and a proxy would carry it (token, keys) off it.
pub(crate) fn agent_config(
    base_url: &str,
    stall: Duration,
) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let mut b = Agent::config_builder()
        .http_status_as_error(false)
        // A redirect could take the token somewhere else, or to plain http.
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(10)))
        // A blackholed connection fails at `stall`; the size-scaled global is the outer bound.
        .timeout_per_read(Some(stall))
        .timeout_per_write(Some(stall))
        .timeout_global(Some(JSON_TIMEOUT));
    if !base_url.starts_with("https://") {
        b = b.proxy(None);
    }
    b
}

/// Account calls that need no token.
pub struct ServerClient {
    base: String,
    agent: Agent,
    /// Largest reply body read.
    max_body: u64,
    cancel: Arc<AtomicBool>,
    abort: Arc<AtomicBool>,
    abandoned: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

pub struct SetupRequest {
    pub user: String,
    /// The admin's one-time setup code.
    pub code: String,
    pub salt: Vec<u8>,
    pub kdf: KdfParams,
    pub auth_key: [u8; 32],
    pub verifier: Vec<u8>,
    pub reset_proof: [u8; 32],
    pub vault_json: String,
    pub device_name: String,
    pub sync_device_id: String,
}

/// Why a /setup failed.
#[derive(Debug)]
pub struct SetupError {
    pub message: String,
    /// The account may be there all the same: no answer came, or one that need not be the
    /// server's own (a proxy's 502).
    pub unsure: bool,
}

/// Something on this side: before anything was sent, or once the server had said yes.
impl From<String> for SetupError {
    fn from(message: String) -> SetupError {
        SetupError {
            message,
            unsure: false,
        }
    }
}

/// A new password's parts, for `change_password` and `reset_password`.
pub struct NewPassword {
    pub auth_key: [u8; 32],
    pub salt: Vec<u8>,
    pub kdf: KdfParams,
    /// The rewrapped `vault.json`, generation one more than the server's.
    pub vault_json: String,
}

impl NewPassword {
    fn fields(&self) -> Value {
        json!({
            "new_auth_key": hex(&self.auth_key),
            "new_salt": hex(&self.salt),
            "new_kdf": self.kdf,
            "vault_json": self.vault_json,
        })
    }
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

impl ServerClient {
    pub fn new(base_url: &str) -> ServerClient {
        ServerClient::with_net(base_url, &Net::default())
    }

    pub fn with_net(base_url: &str, net: &Net) -> ServerClient {
        let agent = agent_config(base_url, net.stall).build().into();
        ServerClient {
            base: base_url.trim_end_matches('/').to_string(),
            agent,
            max_body: DEFAULT_MAX_UPLOAD,
            cancel: net.cancel.clone(),
            abort: net.abort.clone(),
            abandoned: net.abandoned.clone(),
        }
    }

    /// One request. GET, PUT (same bytes) and DELETE are retried on no answer and
    /// 5xx except 507; never on 4xx. POST is never retried: a setup or password
    /// change that landed but lost its reply would fail the second time. Nothing is
    /// sent or retried once `cancel` or `abort` is set.
    fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, Fail> {
        let url = format!("{}/v1/{path}", self.base);
        check_url(&url).map_err(|m| Fail::Status(0, m))?;
        let retry = method != Method::POST;
        let aborted = || self.abort.load(Ordering::SeqCst);
        let cancelled = || self.cancel.load(Ordering::SeqCst) || aborted();
        let mut attempt = 0;
        loop {
            if cancelled() {
                return Err(Fail::Transport("the request was cancelled".into()));
            }
            let out = self.once(&method, &url, token, body, timeout);
            let again = match &out {
                Err(Fail::Transport(_)) => true,
                Err(Fail::Status(s, _)) => (500..600).contains(s) && *s != 507,
                Ok(_) => false,
            };
            if !(retry && again && attempt < BACKOFF.len()) || cancelled() {
                return out;
            }
            // ponytail: an abort during a backoff waits it out (4 s at most).
            std::thread::sleep(BACKOFF[attempt]);
            attempt += 1;
        }
    }

    fn once(
        &self,
        method: &Method,
        url: &str,
        token: Option<&str>,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, Fail> {
        let mut req = Request::builder().method(method.clone()).uri(url);
        if let Some(t) = token.filter(|t| !t.is_empty()) {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        if *method == Method::POST {
            req = req.header("Content-Type", "application/json");
        }
        let req = req.body(body).map_err(|e| Fail::Status(0, e.to_string()))?;
        let req = self
            .agent
            .configure_request(req)
            .timeout_global(Some(timeout))
            .build();
        // On its own thread, so `abort` can give up on it: a blocked read can't be
        // interrupted, and the thread ends by itself at the stall timeout.
        let (agent, max_body) = (self.agent.clone(), self.max_body);
        let req = req.map(<[u8]>::to_vec);
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let answer = agent.run(req).and_then(|mut res| {
                let bytes = res.body_mut().with_config().limit(max_body).read_to_vec()?;
                Ok((res.status().as_u16(), bytes))
            });
            let _ = tx.send(answer);
        });
        let (status, bytes) = loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(answer) => break answer.map_err(fail)?,
                Err(RecvTimeoutError::Timeout) if !self.abort.load(Ordering::SeqCst) => {}
                Err(_) => {
                    self.abandoned.lock().unwrap().push(thread);
                    return Err(Fail::Transport("the request was cancelled".into()));
                }
            }
        };
        if (200..300).contains(&status) {
            return Ok(bytes);
        }
        let msg = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v["error"].as_str().map(String::from))
            .unwrap_or_else(|| format!("the server answered {status}"));
        Err(Fail::Status(status, msg))
    }

    fn post(&self, path: &str, token: Option<&str>, body: &Value) -> Result<Value, String> {
        self.try_post(path, token, body).map_err(Fail::message)
    }

    fn try_post(&self, path: &str, token: Option<&str>, body: &Value) -> Result<Value, Fail> {
        let bytes = self.call(
            Method::POST,
            path,
            token,
            body.to_string().as_bytes(),
            JSON_TIMEOUT,
        )?;
        serde_json::from_slice(&bytes)
            .map_err(|_| Fail::Status(200, "the server sent a bad answer".into()))
    }

    fn token_of(v: Value) -> Result<String, String> {
        v["token"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| "the server sent no token".into())
    }

    /// Salt and key settings for `user`'s password, and whether the account is set up
    /// (always true: the server doesn't tell names apart).
    pub fn prelogin(&self, user: &str) -> Result<(Vec<u8>, KdfParams, bool), String> {
        // Server names are `[a-z0-9_-]`: anything else can't be a user.
        if !user
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err("wrong username or password".into());
        }
        let bytes = self
            .call(
                Method::GET,
                &format!("prelogin?user={user}"),
                None,
                &[],
                JSON_TIMEOUT,
            )
            .map_err(Fail::message)?;
        let bad = || "the server sent a bad answer".to_string();
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
        let salt = v["salt"].as_str().and_then(unhex).ok_or_else(bad)?;
        let kdf = serde_json::from_value(v["kdf"].clone()).map_err(|_| bad())?;
        Ok((salt, kdf, v["set_up"].as_bool().unwrap_or(true)))
    }

    /// First device of a new account. Returns the device token.
    pub fn setup(&self, req: &SetupRequest) -> Result<String, SetupError> {
        let body = json!({
            "user": req.user,
            "code": req.code,
            "salt": hex(&req.salt),
            "kdf": req.kdf,
            "auth_key": hex(&req.auth_key),
            "verifier": hex(&req.verifier),
            "reset_proof": hex(&req.reset_proof),
            "vault_json": req.vault_json,
            "device_name": req.device_name,
            "sync_device_id": req.sync_device_id,
        });
        let answer = self
            .try_post("setup", None, &body)
            .map_err(|f| SetupError {
                unsure: !matches!(f, Fail::Status(300..=499, _)),
                message: f.message(),
            })?;
        Self::token_of(answer).map_err(|message| SetupError {
            message,
            unsure: true,
        })
    }

    /// Returns the device token (replacing any earlier one for this device id).
    pub fn login(
        &self,
        user: &str,
        auth_key: &[u8; 32],
        device_name: &str,
        sync_device_id: &str,
    ) -> Result<String, String> {
        let body = json!({
            "user": user,
            "auth_key": hex(auth_key),
            "device_name": device_name,
            "sync_device_id": sync_device_id,
        });
        Self::token_of(self.post("login", None, &body)?)
    }

    /// The account's `vault.json` for a forgot-password reset on a device with no token,
    /// with the admin's `reset-login` code (not used up).
    pub fn reset_vault(&self, user: &str, code: &str) -> Result<String, String> {
        let v = self.post(
            "password/reset/vault",
            None,
            &json!({"user": user, "code": code}),
        )?;
        v["vault_json"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| "the server sent a bad answer".into())
    }

    /// Forgot password, with the admin's `reset-login` code instead of a device token.
    pub fn reset_password(
        &self,
        user: &str,
        reset_proof: &[u8; 32],
        code: &str,
        new: &NewPassword,
    ) -> Result<(), String> {
        let body = json!({"user": user, "reset_proof": hex(reset_proof), "code": code});
        self.post("password/reset", None, &merge(body, new.fields()))
            .map(drop)
    }
}

/// A device signed in to the server; what `Vault::sync` reads and writes.
pub struct ServerStore {
    client: ServerClient,
    token: String,
    max_upload: u64,
}

/// A signed-in device, from `GET /v1/devices`.
#[derive(Debug, serde::Deserialize)]
pub struct ServerDevice {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub this_device: bool,
}

impl ServerStore {
    pub fn new(base_url: &str, token: &str) -> ServerStore {
        ServerStore::with_net(base_url, token, &Net::default())
    }

    pub fn with_net(base_url: &str, token: &str, net: &Net) -> ServerStore {
        ServerStore::build(
            ServerClient::with_net(base_url, net),
            token,
            DEFAULT_MAX_UPLOAD,
        )
    }

    /// `max_upload`: the server's per-file cap in bytes; bigger files aren't sent
    /// (the server may reset the connection rather than answer 413).
    pub fn with_max_upload(base_url: &str, token: &str, max_upload: u64) -> ServerStore {
        ServerStore::build(ServerClient::new(base_url), token, max_upload)
    }

    fn build(mut client: ServerClient, token: &str, max_upload: u64) -> ServerStore {
        client.max_body = max_upload;
        ServerStore {
            client,
            token: token.to_string(),
            max_upload,
        }
    }

    fn get(&self, path: &str, timeout: Duration) -> Result<Vec<u8>, Fail> {
        self.client
            .call(Method::GET, path, Some(&self.token), &[], timeout)
    }

    fn delete(&self, path: &str) -> Result<(), Fail> {
        self.client
            .call(Method::DELETE, path, Some(&self.token), &[], JSON_TIMEOUT)
            .map(drop)
    }

    fn json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, StoreError> {
        let bytes = self.get(path, JSON_TIMEOUT)?;
        serde_json::from_slice(&bytes)
            .map_err(|_| StoreError::Other("the server sent a bad answer".into()))
    }

    /// The account's `vault.json`.
    pub fn vault_json(&self) -> Result<String, StoreError> {
        let bytes = self.get("blob/vault.json", JSON_TIMEOUT)?;
        String::from_utf8(bytes).map_err(|_| StoreError::Other("vault.json is not text".into()))
    }

    /// Devices with a token (`devices()` is the sync folders under `devices/`).
    pub fn signed_in_devices(&self) -> Result<Vec<ServerDevice>, StoreError> {
        self.json("devices")
    }

    /// Signs another device out and deletes its files; an unknown id is `NotFound`.
    pub fn revoke(&self, id: &str) -> Result<(), StoreError> {
        Ok(self.delete(&format!("devices/{id}"))?)
    }

    /// Signs another device out; its files stay. `NotFound`: the server is too old for this.
    pub fn sign_out_device(&self, id: &str) -> Result<(), StoreError> {
        Ok(self.delete(&format!("devices/{id}/session"))?)
    }

    /// Signs this device out; its files stay.
    pub fn sign_out(&self) -> Result<(), StoreError> {
        Ok(self.delete("session")?)
    }

    pub fn change_password(
        &self,
        old_auth_key: &[u8; 32],
        new: &NewPassword,
        sign_out_others: bool,
    ) -> Result<(), String> {
        let body = json!({"old_auth_key": hex(old_auth_key), "sign_out_others": sign_out_others});
        self.client
            .post("password", Some(&self.token), &merge(body, new.fields()))
            .map(drop)
    }

    /// Forgot password on a device that is still signed in (its token is the second proof).
    pub fn reset_password(
        &self,
        user: &str,
        reset_proof: &[u8; 32],
        new: &NewPassword,
    ) -> Result<(), String> {
        let body = json!({"user": user, "reset_proof": hex(reset_proof)});
        self.client
            .post(
                "password/reset",
                Some(&self.token),
                &merge(body, new.fields()),
            )
            .map(drop)
    }
}

impl SyncStore for ServerStore {
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let n = bytes.len() as u64;
        if n > self.max_upload {
            return Err(StoreError::Other(
                "the file is over the server's size limit".into(),
            ));
        }
        // Same bytes to the same path: safe to retry.
        self.client
            .call(
                Method::PUT,
                &format!("blob/{rel}"),
                Some(&self.token),
                bytes,
                blob_timeout(n),
            )
            .map(drop)
            .map_err(Into::into)
    }

    fn read(&self, rel: &str) -> Result<Vec<u8>, StoreError> {
        // ponytail: the size isn't known before the reply, so a download gets the cap's timeout.
        Ok(self.get(&format!("blob/{rel}"), blob_timeout(self.max_upload))?)
    }

    fn remove(&self, rel: &str) -> Result<(), StoreError> {
        match self.delete(&format!("blob/{rel}")) {
            Err(Fail::Status(404, _)) => Ok(()),
            r => Ok(r?),
        }
    }

    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError> {
        let names: Vec<String> = self.json(&format!("list/{dir}"))?;
        Ok(names.into_iter().filter(|n| n.ends_with(".bin")).collect())
    }

    fn devices(&self) -> Result<Vec<String>, StoreError> {
        self.json("devices-dirs")
    }

    fn remove_device(&self, id: &str) -> Result<(), StoreError> {
        match self.revoke(id) {
            Err(StoreError::NotFound) => Ok(()),
            r => r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_rejects_junk() {
        assert_eq!(
            unhex(&hex(&[0, 1, 0xab, 0xff])).unwrap(),
            [0, 1, 0xab, 0xff]
        );
        assert!(unhex("abc").is_none());
        assert!(unhex("zz").is_none());
        assert!(unhex("é1").is_none());
    }
}
