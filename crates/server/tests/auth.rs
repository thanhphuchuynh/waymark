use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use axum::routing::get;
use reqwest::StatusCode;
use serde_json::{Value, json};
use waymark_server::config::Config;
use waymark_server::db::Db;
use waymark_server::{AppState, Authed, router};

const DAY: i64 = 86400;

struct Server {
    dir: tempfile::TempDir,
    url: String,
    /// Seconds added to the real clock.
    offset: Arc<AtomicI64>,
    http: reqwest::Client,
}

fn config(dir: &std::path::Path, trusted_proxy: Option<&str>) -> Config {
    let dir = dir.to_str().unwrap().to_string();
    Config::from_vars(|k| match k {
        "WAYMARK_DATA_DIR" => Some(dir.clone()),
        "WAYMARK_BEHIND_PROXY" => Some("1".into()),
        "WAYMARK_TRUSTED_PROXY" => trusted_proxy.map(Into::into),
        _ => None,
    })
    .unwrap()
}

async fn start_with(trusted_proxy: Option<&str>) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let offset = Arc::new(AtomicI64::new(0));
    let o = offset.clone();
    let state = AppState::new(config(dir.path(), trusted_proxy))
        .unwrap()
        .with_clock(move || real_now() + o.load(Ordering::SeqCst));
    // A test-only route to see what the `Authed` extractor gives.
    let app = axum::Router::new()
        .route(
            "/me",
            get(|a: Authed| async move { format!("{} {}", a.user_id, a.device_id) }),
        )
        .with_state(state.clone())
        .merge(router(state));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    Server {
        dir,
        url,
        offset,
        http: reqwest::Client::new(),
    }
}

async fn start() -> Server {
    start_with(None).await
}

fn real_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

impl Server {
    fn db(&self) -> Db {
        Db::open(self.dir.path()).unwrap()
    }

    fn advance(&self, secs: i64) {
        self.offset.fetch_add(secs, Ordering::SeqCst);
    }

    async fn post_from(&self, path: &str, body: &Value, xff: Option<&str>) -> (StatusCode, Value) {
        let mut req = self.http.post(format!("{}/v1{path}", self.url)).json(body);
        if let Some(xff) = xff {
            req = req.header("x-forwarded-for", xff);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: &Value) -> (StatusCode, Value) {
        self.post_from(path, body, None).await
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        let res = self
            .http
            .get(format!("{}{path}", self.url))
            .send()
            .await
            .unwrap();
        let status = res.status();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    async fn me(&self, token: &str) -> (StatusCode, String) {
        let res = self
            .http
            .get(format!("{}/me", self.url))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        (res.status(), res.text().await.unwrap())
    }

    async fn login(
        &self,
        user: &str,
        key: &str,
        device: &str,
        xff: Option<&str>,
    ) -> (StatusCode, Value) {
        let body =
            json!({"user": user, "auth_key": key, "device_name": "Mac", "sync_device_id": device});
        self.post_from("/login", &body, xff).await
    }

    /// Adds `name` and sets it up with `key`; returns the first device's token.
    async fn set_up(&self, name: &str, key: &str) -> String {
        let code = self.db().add_user(name).unwrap();
        let (status, body) = self.post("/setup", &setup_body(name, &code, key)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["token"].as_str().unwrap().to_string()
    }
}

const SALT: &str = "00112233445566778899aabbccddeeff";
const VERIFIER: &str = "abababababababababababababababababababababababababababababababab";

fn key(b: u8) -> String {
    hex::encode([b; 32])
}

fn vault_json(salt: &str, m_kib: u32) -> String {
    json!({
        "version": 2,
        "kdf": {"m_kib": m_kib, "t": 3, "p": 1},
        "salt": salt,
        "by_passphrase": "aa",
        "by_recovery": "bbcc",
        "verifier": VERIFIER,
        "generation": 1
    })
    .to_string()
}

fn setup_body(user: &str, code: &str, auth_key: &str) -> Value {
    json!({
        "user": user,
        "code": code,
        "salt": SALT,
        "kdf": {"m_kib": 65536, "t": 3, "p": 1},
        "auth_key": auth_key,
        "verifier": VERIFIER,
        "reset_proof": "cd".repeat(32),
        "vault_json": vault_json(SALT, 65536),
        "device_name": "Mac",
        "sync_device_id": "dev-1"
    })
}

fn assert_token(v: &Value) {
    let t = v["token"].as_str().unwrap();
    assert_eq!(t.len(), 64);
    assert!(hex::decode(t).is_ok());
}

fn assert_wrong(status: StatusCode, body: &Value) {
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body, &json!({"error": "wrong username or password"}));
}

#[tokio::test]
async fn setup_then_login_returns_tokens() {
    // Through the real `serve`, as the binary runs it.
    let dir = tempfile::tempdir().unwrap();
    let code = {
        std::fs::create_dir_all(dir.path()).unwrap();
        Db::open(dir.path()).unwrap().add_user("me").unwrap()
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(waymark_server::serve(listener, config(dir.path(), None)));
    let http = reqwest::Client::new();
    // Typed loosely: lower case, spaces instead of the dash.
    let typed = code.to_lowercase().replace('-', " ");
    let res = http
        .post(format!("{url}/setup"))
        .json(&setup_body("me", &typed, &key(1)))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let first: Value = res.json().await.unwrap();
    assert_token(&first);

    let users = Db::open(dir.path()).unwrap().list_users().unwrap();
    assert!(users[0].set_up);
    assert_eq!(users[0].devices, 1);
    let stored = dir.path().join(format!("users/{}/vault.json", users[0].id));
    assert_eq!(
        std::fs::read_to_string(stored).unwrap(),
        vault_json(SALT, 65536)
    );
    let c = rusqlite::Connection::open(dir.path().join("waymark.db")).unwrap();
    let (code_hash, recovery, verifier): (Option<Vec<u8>>, String, Vec<u8>) = c
        .query_row(
            "SELECT setup_code_hash, recovery_wrap, verifier FROM users",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert!(code_hash.is_none(), "the code is cleared");
    assert_eq!(recovery, "bbcc");
    assert_eq!(hex::encode(verifier), VERIFIER);

    let pre: Value = http
        .get(format!("{url}/prelogin?user=me"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        pre,
        json!({"salt": SALT, "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "set_up": true})
    );

    let res = http
        .post(format!("{url}/login"))
        .json(&json!({"user": "me", "auth_key": key(1), "device_name": "Phone", "sync_device_id": "dev-2"}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let second: Value = res.json().await.unwrap();
    assert_token(&second);
    assert_ne!(first["token"], second["token"]);
    assert_eq!(
        Db::open(dir.path()).unwrap().list_users().unwrap()[0].devices,
        2
    );
}

#[tokio::test]
async fn tokens_authenticate_and_a_new_login_replaces_the_devices_token() {
    let s = start().await;
    let first = s.set_up("me", &key(1)).await;
    let (status, who) = s.me(&first).await;
    assert_eq!(status, StatusCode::OK);
    assert!(who.ends_with(" dev-1"), "{who}");

    let (status, again) = s.login("me", &key(1), "dev-1", None).await;
    assert_eq!(status, StatusCode::OK);
    let again = again["token"].as_str().unwrap();
    assert_eq!(
        s.me(&first).await.0,
        StatusCode::UNAUTHORIZED,
        "old token replaced"
    );
    assert_eq!(s.me(again).await.0, StatusCode::OK);
    assert_eq!(s.db().list_users().unwrap()[0].devices, 1);

    for bad in ["", "nothex", &key(9)] {
        assert_eq!(s.me(bad).await.0, StatusCode::UNAUTHORIZED);
    }
    let res = s.http.get(format!("{}/me", s.url)).send().await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // last_seen moves at most once a minute.
    let c = rusqlite::Connection::open(s.dir.path().join("waymark.db")).unwrap();
    let seen = || -> i64 {
        c.query_row("SELECT last_seen FROM devices", [], |r| r.get(0))
            .unwrap()
    };
    let before = seen();
    s.advance(30);
    s.me(again).await;
    assert_eq!(seen(), before);
    s.advance(31);
    s.me(again).await;
    assert!(seen() >= before + 61);
}

#[tokio::test]
async fn wrong_password_is_401_with_the_same_body_as_unknown_user() {
    let s = start().await;
    s.set_up("me", &key(1)).await;
    let (status, wrong) = s.login("me", &key(2), "dev-2", None).await;
    assert_wrong(status, &wrong);
    let (status, unknown) = s.login("nobody", &key(1), "dev-2", None).await;
    assert_wrong(status, &unknown);
    // Added but not set up yet: no password works.
    s.db().add_user("new").unwrap();
    let (status, pending) = s.login("new", &key(1), "dev-2", None).await;
    assert_wrong(status, &pending);
}

#[tokio::test]
async fn prelogin_for_unknown_name_is_stable_and_floor_params() {
    let s = start().await;
    s.db().add_user("pending").unwrap();
    let (status, a) = s.get("/v1/prelogin?user=alice").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s.get("/v1/prelogin?user=alice").await.1, a);
    let (_, b) = s.get("/v1/prelogin?user=bob").await;
    let (_, pending) = s.get("/v1/prelogin?user=pending").await;
    for v in [&a, &b, &pending] {
        assert_eq!(v["kdf"], json!({"m_kib": 65536, "t": 3, "p": 1}));
        assert_eq!(v["set_up"], json!(true));
        assert_eq!(v["salt"].as_str().unwrap().len(), 32);
        assert_eq!(v.as_object().unwrap().len(), 3);
    }
    assert_ne!(a["salt"], b["salt"]);
    assert_ne!(a["salt"], pending["salt"]);
}

#[tokio::test]
async fn setup_code_works_once_and_expires() {
    let s = start().await;
    let code = s.db().add_user("me").unwrap();
    let (status, _) = s.post("/setup", &setup_body("me", &code, &key(1))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = s.post("/setup", &setup_body("me", &code, &key(2))).await;
    assert_wrong(status, &body);
    // A reset-login code is for password reset, not for /setup.
    let reset = s.db().reset_login("me").unwrap();
    let (status, body) = s.post("/setup", &setup_body("me", &reset, &key(2))).await;
    assert_wrong(status, &body);
    assert_eq!(
        s.login("me", &key(1), "dev-1", None).await.0,
        StatusCode::OK
    );

    let late = s.db().add_user("late").unwrap();
    s.advance(7 * DAY + 1);
    let (status, body) = s.post("/setup", &setup_body("late", &late, &key(1))).await;
    assert_wrong(status, &body);
    let (status, body) = s
        .post("/setup", &setup_body("nobody", &late, &key(1)))
        .await;
    assert_wrong(status, &body);
}

#[test]
fn typed_codes_are_normalised() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let h = db.setup_code_hash("0011-AB1Z");
    for typed in ["0011-AB1Z", "oO1l ab iz", " 0oiL-aBLz ", "00-11-ab-1z"] {
        assert_eq!(db.setup_code_hash(typed), h, "{typed}");
    }
    assert_ne!(db.setup_code_hash("0011-AB1Y"), h);
}

#[tokio::test]
async fn failed_setups_count_toward_the_limits() {
    let s = start().await;
    let code = s.db().add_user("me").unwrap();
    for _ in 0..5 {
        let (status, body) = s
            .post("/setup", &setup_body("me", "AAAA-AAAA", &key(1)))
            .await;
        assert_wrong(status, &body);
    }
    let (status, body) = s.post("/setup", &setup_body("me", &code, &key(1))).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(body["retry_after_s"].as_i64().unwrap() >= 59);
    s.advance(61);
    assert_eq!(
        s.post("/setup", &setup_body("me", &code, &key(1))).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn sixth_failure_from_one_ip_waits_a_minute() {
    let s = start().await;
    s.set_up("me", &key(1)).await;
    for _ in 0..5 {
        assert_eq!(
            s.login("me", &key(2), "d", None).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    let (status, body) = s.login("me", &key(1), "d", None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "even the right password waits"
    );
    assert!(body["retry_after_s"].as_i64().unwrap() >= 59, "{body}");
    assert!(body["error"].is_string());

    // The next failure doubles the wait.
    s.advance(61);
    assert_eq!(
        s.login("me", &key(2), "d", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, body) = s.login("me", &key(1), "d", None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(body["retry_after_s"].as_i64().unwrap() >= 119, "{body}");
    s.advance(121);
    assert_eq!(s.login("me", &key(1), "d", None).await.0, StatusCode::OK);
    // Success cleared the user+IP count.
    for _ in 0..5 {
        assert_eq!(
            s.login("me", &key(2), "d", None).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
}

#[tokio::test]
async fn twenty_one_failures_from_one_ip_across_users_is_limited() {
    let s = start().await;
    s.set_up("me", &key(1)).await;
    for i in 0..20 {
        let (status, _) = s.login(&format!("u{}", i % 5), &key(2), "d", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {i}");
    }
    let (status, body) = s.login("me", &key(1), "d", None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let wait = body["retry_after_s"].as_i64().unwrap();
    assert!((3590..=3600).contains(&wait), "{wait}");
    s.advance(3601);
    assert_eq!(s.login("me", &key(1), "d", None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn fifty_failures_in_a_day_lock_the_user_until_reset_login() {
    let s = start_with(Some("127.0.0.1")).await;
    s.set_up("me", &key(1)).await;
    s.set_up("other", &key(3)).await;
    for i in 0..50 {
        let ip = format!("10.0.0.{}", i / 5);
        let (status, _) = s.login("me", &key(2), "d", Some(&ip)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {i}");
    }
    let fresh = Some("10.0.1.1");
    let (status, body) = s.login("me", &key(1), "d", fresh).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(body["retry_after_s"].as_i64().unwrap() > DAY - 60);
    assert_eq!(
        s.login("other", &key(3), "d", fresh).await.0,
        StatusCode::OK
    );
    s.advance(23 * 3600);
    assert_eq!(
        s.login("me", &key(1), "d", fresh).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );

    s.db().reset_login("me").unwrap();
    assert_eq!(s.login("me", &key(1), "d", fresh).await.0, StatusCode::OK);
}

#[tokio::test]
async fn forwarded_for_is_ignored_unless_from_the_trusted_proxy() {
    // No trusted proxy: the header is the client's to forge.
    let s = start().await;
    s.set_up("me", &key(1)).await;
    for i in 0..5 {
        let ip = format!("10.0.0.{i}");
        assert_eq!(
            s.login("me", &key(2), "d", Some(&ip)).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        s.login("me", &key(1), "d", Some("10.9.9.9")).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );

    // A trusted proxy that isn't the peer: still ignored.
    let s = start_with(Some("10.1.1.1")).await;
    s.set_up("me", &key(1)).await;
    for i in 0..5 {
        let ip = format!("10.0.0.{i}");
        assert_eq!(
            s.login("me", &key(2), "d", Some(&ip)).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        s.login("me", &key(1), "d", Some("10.9.9.9")).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );

    // From the trusted proxy: the last hop counts, earlier ones are the client's.
    let s = start_with(Some("127.0.0.1")).await;
    s.set_up("me", &key(1)).await;
    for i in 0..5 {
        let xff = format!("192.168.0.{i}, 10.0.0.1");
        assert_eq!(
            s.login("me", &key(2), "d", Some(&xff)).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        s.login("me", &key(1), "d", Some("1.2.3.4, 10.0.0.1"))
            .await
            .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        s.login("me", &key(1), "d", Some("10.0.0.1, 10.0.0.2"))
            .await
            .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn setup_refuses_weak_kdf() {
    let s = start().await;
    let code = s.db().add_user("me").unwrap();
    let mut weak = setup_body("me", &code, &key(1));
    weak["kdf"]["m_kib"] = json!(1024);
    weak["vault_json"] = json!(vault_json(SALT, 1024));
    assert_eq!(s.post("/setup", &weak).await.0, StatusCode::BAD_REQUEST);

    // vault.json must agree with the request and be version 2.
    let mut other_salt = setup_body("me", &code, &key(1));
    other_salt["vault_json"] = json!(vault_json("ff112233445566778899aabbccddeeff", 65536));
    assert_eq!(
        s.post("/setup", &other_salt).await.0,
        StatusCode::BAD_REQUEST
    );
    let mut v1 = setup_body("me", &code, &key(1));
    v1["vault_json"] = json!(vault_json(SALT, 65536).replace("\"version\":2", "\"version\":1"));
    assert_eq!(s.post("/setup", &v1).await.0, StatusCode::BAD_REQUEST);
    let mut garbage = setup_body("me", &code, &key(1));
    garbage["vault_json"] = json!("not json");
    assert_eq!(s.post("/setup", &garbage).await.0, StatusCode::BAD_REQUEST);

    // None of that used up the code.
    assert_eq!(
        s.post("/setup", &setup_body("me", &code, &key(1))).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn json_body_over_64_kb_is_413() {
    let s = start().await;
    let big = json!({"user": "me", "auth_key": key(1), "device_name": "x".repeat(65 * 1024), "sync_device_id": "d"});
    assert_eq!(
        s.post("/login", &big).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}
