use std::net::SocketAddr;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use waymark_server::config::Config;
use waymark_server::db::Db;
use waymark_server::{AppState, router};

const SALT: &str = "00112233445566778899aabbccddeeff";
const NEW_SALT: &str = "ffeeddccbbaa99887766554433221100";
const VERIFIER: &str = "abababababababababababababababababababababababababababababababab";
/// What `VaultFile::reset_proof_for` gives; not in vault.json.
const PROOF: &str = "5151515151515151515151515151515151515151515151515151515151515151";

struct Server {
    dir: tempfile::TempDir,
    url: String,
    http: reqwest::Client,
    /// Device `dev-1`'s token.
    token: String,
}

fn key(b: u8) -> String {
    hex::encode([b; 32])
}

fn vault(salt: &str, generation: u64, by_recovery: &str) -> String {
    json!({
        "version": 2, "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "salt": salt,
        "by_passphrase": "aa", "by_recovery": by_recovery, "verifier": VERIFIER,
        "generation": generation
    })
    .to_string()
}

async fn start() -> Server {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap().to_string();
    let cfg = Config::from_vars(|k| match k {
        "WAYMARK_DATA_DIR" => Some(d.clone()),
        "WAYMARK_BEHIND_PROXY" => Some("1".into()),
        _ => None,
    })
    .unwrap();
    let app = router(AppState::new(cfg).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let mut s = Server {
        dir,
        url,
        http: reqwest::Client::new(),
        token: String::new(),
    };
    let code = s.db().add_user("me").unwrap();
    let (status, body) = s
        .call(
            Method::POST,
            "/setup",
            None,
            Some(json!({
                "user": "me", "code": code, "salt": SALT,
                "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "auth_key": key(1),
                "verifier": VERIFIER, "reset_proof": PROOF,
                "vault_json": vault(SALT, 1, "bbcc"),
                "device_name": "Mac", "sync_device_id": "dev-1"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    s.token = body["token"].as_str().unwrap().into();
    s
}

impl Server {
    fn db(&self) -> Db {
        Db::open(self.dir.path()).unwrap()
    }

    fn user_dir(&self) -> std::path::PathBuf {
        self.db().user_dir(1)
    }

    fn sql(&self, q: &str) -> i64 {
        let c = rusqlite::Connection::open(self.dir.path().join("waymark.db")).unwrap();
        c.query_row(q, [], |r| r.get(0)).unwrap()
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = self.http.request(method, format!("{}{path}", self.url));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let res = req.send().await.unwrap();
        (res.status(), res.json().await.unwrap_or(Value::Null))
    }

    async fn login(&self, auth_key: &str, device: &str) -> (StatusCode, Value) {
        let body = json!({"user": "me", "auth_key": auth_key,
                          "device_name": "Phone", "sync_device_id": device});
        self.call(Method::POST, "/login", None, Some(body)).await
    }

    async fn token_for(&self, device: &str) -> String {
        let (status, body) = self.login(&key(1), device).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["token"].as_str().unwrap().into()
    }

    async fn put(&self, token: &str, path: &str, bytes: &[u8]) {
        let res = self
            .http
            .put(format!("{}/blob/{path}", self.url))
            .bearer_auth(token)
            .body(bytes.to_vec())
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
    }

    async fn whoami(&self, token: &str) -> StatusCode {
        self.call(Method::GET, "/devices", Some(token), None)
            .await
            .0
    }

    async fn change(
        &self,
        old: &str,
        vault_json: String,
        sign_out_others: bool,
    ) -> (StatusCode, Value) {
        let body = json!({
            "old_auth_key": old, "new_auth_key": key(2), "new_salt": NEW_SALT,
            "new_kdf": {"m_kib": 65536, "t": 3, "p": 1}, "vault_json": vault_json,
            "sign_out_others": sign_out_others
        });
        let token = self.token.clone();
        self.call(Method::POST, "/password", Some(&token), Some(body))
            .await
    }

    async fn reset(
        &self,
        token: Option<&str>,
        proof: &str,
        code: Option<&str>,
    ) -> (StatusCode, Value) {
        let body = json!({
            "user": "me", "reset_proof": proof, "code": code, "new_auth_key": key(3),
            "new_salt": NEW_SALT, "new_kdf": {"m_kib": 65536, "t": 3, "p": 1},
            "vault_json": vault(NEW_SALT, 2, "bbcc")
        });
        self.call(Method::POST, "/password/reset", token, Some(body))
            .await
    }

    fn stored_vault(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.user_dir().join("vault.json")).unwrap()).unwrap()
    }
}

#[tokio::test]
async fn devices_list_marks_this_device() {
    let s = start().await;
    let phone = s.token_for("dev-2").await;
    let (status, body) = s.call(Method::GET, "/devices", Some(&phone), None).await;
    assert_eq!(status, StatusCode::OK);
    let list = body.as_array().unwrap();
    assert_eq!(list.len(), 2);
    for d in list {
        assert!(d["created_at"].is_i64() && d["last_seen"].is_i64(), "{d}");
        assert_eq!(d["this_device"], d["id"] == "dev-2", "{d}");
    }
    assert!(
        list.iter()
            .any(|d| d["id"] == "dev-1" && d["name"] == "Mac")
    );
}

#[tokio::test]
async fn signing_another_device_out_keeps_its_files() {
    let s = start().await;
    let phone = s.token_for("dev-2").await;
    s.put(&phone, "devices/dev-2/000000000001.bin", b"12345")
        .await;
    for (id, status) in [
        ("dev-1", StatusCode::BAD_REQUEST), // its own
        ("dev-2", StatusCode::NO_CONTENT),
        ("dev-2", StatusCode::NO_CONTENT), // signed out already
        ("Dev_2", StatusCode::BAD_REQUEST),
    ] {
        let path = format!("/devices/{id}/session");
        let (got, body) = s.call(Method::DELETE, &path, Some(&s.token), None).await;
        assert_eq!(got, status, "{id}: {body}");
    }
    assert_eq!(s.whoami(&phone).await, StatusCode::UNAUTHORIZED);
    assert_eq!(s.whoami(&s.token).await, StatusCode::OK);
    let file = s.user_dir().join("devices/dev-2/000000000001.bin");
    assert!(file.exists());
}

#[tokio::test]
async fn revoking_a_device_401s_it_and_deletes_its_files() {
    let s = start().await;
    let phone = s.token_for("dev-2").await;
    // `dev-2-b`'s snapshots start with `dev-2-` too; they must stay.
    let other = s.token_for("dev-2-b").await;
    s.put(&phone, "devices/dev-2/000000000001.bin", b"12345")
        .await;
    s.put(&phone, "devices/dev-2/state", b"st").await;
    s.put(&phone, "snapshots/dev-2-000000000001.bin", b"snap")
        .await;
    s.put(&other, "snapshots/dev-2-b-000000000001.bin", b"keep")
        .await;
    s.put(&s.token, "devices/dev-1/000000000001.bin", b"mine")
        .await;
    let used = s.sql("SELECT bytes_used FROM users");
    let counter = s.sql("SELECT counter FROM users");

    let (status, body) = s
        .call(Method::DELETE, "/devices/dev-1", Some(&s.token), None)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "own id: {body}");
    assert!(body["error"].is_string());

    let (status, _) = s
        .call(Method::DELETE, "/devices/dev-2", Some(&s.token), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(s.whoami(&phone).await, StatusCode::UNAUTHORIZED);
    let dir = s.user_dir();
    assert!(!dir.join("devices/dev-2").exists());
    assert!(!dir.join("snapshots/dev-2-000000000001.bin").exists());
    assert!(dir.join("snapshots/dev-2-b-000000000001.bin").exists());
    assert!(dir.join("devices/dev-1/000000000001.bin").exists());
    assert_eq!(s.sql("SELECT bytes_used FROM users"), used - 11);
    assert!(s.sql("SELECT counter FROM users") > counter);
    assert_eq!(s.whoami(&other).await, StatusCode::OK);

    // Signing out keeps the files.
    let (status, _) = s.call(Method::DELETE, "/session", Some(&other), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(s.whoami(&other).await, StatusCode::UNAUTHORIZED);
    assert!(dir.join("snapshots/dev-2-b-000000000001.bin").exists());

    // The admin's revoke-devices signs out like signing out each one: files stay.
    let used = s.sql("SELECT bytes_used FROM users");
    assert_eq!(s.db().revoke_devices("me").unwrap(), 1);
    assert_eq!(s.whoami(&s.token).await, StatusCode::UNAUTHORIZED);
    assert!(dir.join("devices/dev-1/000000000001.bin").exists());
    assert_eq!(s.sql("SELECT bytes_used FROM users"), used);
}

#[tokio::test]
async fn password_change_needs_the_old_key_and_keeps_tokens() {
    let s = start().await;
    let phone = s.token_for("dev-2").await;
    let (status, body) = s.change(&key(9), vault(NEW_SALT, 2, "bbcc"), false).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body, json!({"error": "wrong username or password"}));
    assert_eq!(s.stored_vault()["generation"], 1);
    assert_eq!(
        s.sql("SELECT count(*) FROM failures WHERE key = 'user:me'"),
        1
    );

    let (status, body) = s.change(&key(1), vault(NEW_SALT, 2, "bbcc"), false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.stored_vault()["generation"], 2);
    assert_eq!(s.stored_vault()["salt"], NEW_SALT);
    assert_eq!(s.whoami(&s.token).await, StatusCode::OK);
    assert_eq!(s.whoami(&phone).await, StatusCode::OK);
    let (_, pre) = s.call(Method::GET, "/prelogin?user=me", None, None).await;
    assert_eq!(pre["salt"], NEW_SALT);
}

#[tokio::test]
async fn password_change_can_sign_out_other_devices() {
    let s = start().await;
    let phone = s.token_for("dev-2").await;
    s.put(&phone, "devices/dev-2/state", b"st").await;
    let (status, body) = s.change(&key(1), vault(NEW_SALT, 2, "bbcc"), true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.whoami(&s.token).await, StatusCode::OK);
    assert_eq!(s.whoami(&phone).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn password_change_refuses_stale_generation_or_changed_recovery_wrap() {
    let s = start().await;
    for (v, what) in [
        (vault(NEW_SALT, 1, "bbcc"), "same generation"),
        (vault(NEW_SALT, 3, "bbcc"), "skipped generation"),
        (vault(NEW_SALT, 2, "bbcd"), "other recovery wrap"),
        (vault(SALT, 2, "bbcc"), "salt differs from new_salt"),
        (
            vault(NEW_SALT, 2, "BBCC").replace("\"version\":2", "\"version\":1"),
            "version 1",
        ),
    ] {
        let (status, body) = s.change(&key(1), v, false).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{what}: {body}");
        assert!(body["error"].is_string());
        assert_eq!(s.stored_vault()["generation"], 1, "{what}");
    }
    // Upper-case hex is the same recovery wrap.
    let (status, body) = s.change(&key(1), vault(NEW_SALT, 2, "BBCC"), false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The old file's generation (now 2) is the baseline.
    let (status, _) = s.change(&key(2), vault(NEW_SALT, 2, "bbcc"), false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn reset_needs_reset_proof_plus_token_or_admin_code() {
    let s = start().await;
    let wrong = hex::encode([0xcd; 32]);
    let (status, body) = s.reset(Some(&s.token), &wrong, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "token alone: {body}");
    assert!(body["error"].is_string());
    let (status, body) = s.reset(None, PROOF, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "verifier alone: {body}");
    let (status, _) = s.reset(None, PROOF, Some("AAAA-AAAA")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong code");
    assert_eq!(
        s.sql("SELECT count(*) FROM failures WHERE key = 'user:me'"),
        3
    );
    // Another user's token doesn't count.
    let code = s.db().add_user("other").unwrap();
    let (status, body) = s
        .call(
            Method::POST,
            "/setup",
            None,
            Some(json!({
                "user": "other", "code": code, "salt": SALT,
                "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "auth_key": key(5),
                "verifier": VERIFIER, "reset_proof": PROOF,
                "vault_json": vault(SALT, 1, "bbcc"),
                "device_name": "Mac", "sync_device_id": "o-1"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let theirs = body["token"].as_str().unwrap().to_string();
    let (status, _) = s.reset(Some(&theirs), PROOF, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "another user's token");
    assert_eq!(s.stored_vault()["generation"], 1);

    let code = s.db().reset_login("me").unwrap();
    let (status, body) = s.reset(None, PROOF, Some(&code)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.stored_vault()["generation"], 2);
    let (status, _) = s.login(&key(3), "dev-3").await;
    assert_eq!(status, StatusCode::OK);
    // One time only: the next reset (generation 3) can't use it again.
    let body = json!({
        "user": "me", "reset_proof": PROOF, "code": code, "new_auth_key": key(4),
        "new_salt": SALT, "new_kdf": {"m_kib": 65536, "t": 3, "p": 1},
        "vault_json": vault(SALT, 3, "bbcc")
    });
    let (status, _) = s
        .call(Method::POST, "/password/reset", None, Some(body.clone()))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // With the device's token instead, it works.
    let token = s.token.clone();
    let (status, body) = s
        .call(Method::POST, "/password/reset", Some(&token), Some(body))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn old_password_stops_working_after_change() {
    let s = start().await;
    let (status, _) = s.change(&key(1), vault(NEW_SALT, 2, "bbcc"), false).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = s.login(&key(1), "dev-2").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = s.login(&key(2), "dev-2").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_stolen_token_cannot_reset_with_the_vault_json_verifier() {
    let s = start().await;
    let res = s
        .http
        .get(format!("{}/blob/vault.json", s.url))
        .bearer_auth(&s.token)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v: Value = res.json().await.unwrap();
    let verifier = v["verifier"].as_str().unwrap().to_string();
    let generation = v["generation"].as_u64().unwrap();
    let by_recovery = v["by_recovery"].as_str().unwrap().to_string();
    let body = json!({
        "user": "me", "reset_proof": verifier, "new_auth_key": key(7),
        "new_salt": NEW_SALT, "new_kdf": {"m_kib": 65536, "t": 3, "p": 1},
        "vault_json": vault(NEW_SALT, generation + 1, &by_recovery)
    });
    let token = s.token.clone();
    let (status, body) = s
        .call(Method::POST, "/password/reset", Some(&token), Some(body))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(s.stored_vault()["generation"], 1);
    assert_eq!(s.login(&key(7), "dev-2").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(s.login(&key(1), "dev-2").await.0, StatusCode::OK);
}

#[tokio::test]
async fn setup_without_reset_proof_is_400() {
    let s = start().await;
    let code = s.db().add_user("other").unwrap();
    let (status, body) = s
        .call(
            Method::POST,
            "/setup",
            None,
            Some(json!({
                "user": "other", "code": code, "salt": SALT,
                "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "auth_key": key(5),
                "verifier": VERIFIER, "vault_json": vault(SALT, 1, "bbcc"),
                "device_name": "Mac", "sync_device_id": "o-1"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body, json!({"error": "reset_proof: wrong format"}));
    assert_eq!(
        s.sql("SELECT count(*) FROM users WHERE name = 'other' AND auth_hash IS NULL"),
        1
    );
}

#[tokio::test]
async fn reset_vault_route_needs_a_valid_admin_code_and_keeps_it() {
    let s = start().await;
    let failures = || s.sql("SELECT count(*) FROM failures WHERE key = 'user:me'");
    let fetch = |user: &'static str, code: String| {
        let body = json!({"user": user, "code": code});
        s.call(Method::POST, "/password/reset/vault", None, Some(body))
    };
    let (status, body) = fetch("me", "WRONG-CODE".into()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(failures(), 1, "a wrong code counts as a failed sign-in");
    let (status, _) = fetch("nobody", "WRONG-CODE".into()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let code = s.db().reset_login("me").unwrap();
    for _ in 0..2 {
        let (status, body) = fetch("me", code.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["vault_json"].as_str().unwrap(), vault(SALT, 1, "bbcc"));
    }
    let (status, body) = s.reset(None, PROOF, Some(&code)).await;
    assert_eq!(status, StatusCode::OK, "the code still resets: {body}");
    let (status, _) = fetch("me", code).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "used up by the reset");
}

#[tokio::test]
async fn admin_code_resets_skip_the_daily_user_lockout_but_not_the_ip_limits() {
    let s = start().await;
    let code = s.db().reset_login("me").unwrap();
    // Someone else flooded failed logins for "me" from many addresses: 50 in the last day.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let c = rusqlite::Connection::open(s.dir.path().join("waymark.db")).unwrap();
    for i in 0..50 {
        c.execute(
            "INSERT INTO failures (key, at) VALUES ('user:me', ?1)",
            [now - i],
        )
        .unwrap();
    }
    let (status, _) = s.login(&key(1), "dev-9").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "logins are locked");

    let fetch = |code: &str| {
        let body = json!({"user": "me", "code": code});
        s.call(Method::POST, "/password/reset/vault", None, Some(body))
    };
    let (status, body) = fetch(&code).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = s.reset(None, PROOF, Some(&code)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    for i in 0..5 {
        assert_eq!(
            fetch("WRONG-CODE").await.0,
            StatusCode::FORBIDDEN,
            "attempt {i}"
        );
    }
    assert_eq!(
        fetch("WRONG-CODE").await.0,
        StatusCode::TOO_MANY_REQUESTS,
        "the user+IP limit still applies"
    );
}
