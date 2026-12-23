use std::net::SocketAddr;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use waymark_server::config::Config;
use waymark_server::db::Db;
use waymark_server::{AppState, router};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

const SALT: &str = "00112233445566778899aabbccddeeff";
const VERIFIER: &str = "abababababababababababababababababababababababababababababababab";

struct Server {
    dir: tempfile::TempDir,
    addr: SocketAddr,
    http: reqwest::Client,
    /// Devices `dev-1` and `dev-2`.
    one: String,
    two: String,
}

fn key(b: u8) -> String {
    hex::encode([b; 32])
}

fn vault(generation: u64) -> String {
    json!({
        "version": 2, "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "salt": SALT,
        "by_passphrase": "aa", "by_recovery": "bbcc", "verifier": VERIFIER,
        "generation": generation
    })
    .to_string()
}

async fn start_with(ping: Duration) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap().to_string();
    let cfg = Config::from_vars(|k| match k {
        "WAYMARK_DATA_DIR" => Some(d.clone()),
        "WAYMARK_BEHIND_PROXY" => Some("1".into()),
        _ => None,
    })
    .unwrap();
    let app = router(AppState::new(cfg).unwrap().with_ping(ping));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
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
        addr,
        http: reqwest::Client::new(),
        one: String::new(),
        two: String::new(),
    };
    let code = s.db().add_user("me").unwrap();
    let body = s
        .ok(
            Method::POST,
            "/setup",
            "",
            Some(json!({
                "user": "me", "code": code, "salt": SALT,
                "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "auth_key": key(1),
                "verifier": VERIFIER, "reset_proof": key(2), "vault_json": vault(1),
                "device_name": "Mac", "sync_device_id": "dev-1"
            })),
        )
        .await;
    s.one = body["token"].as_str().unwrap().into();
    s.two = s.login("dev-2").await;
    s
}

/// The default ping is long enough that no test sees one.
async fn start() -> Server {
    start_with(Duration::from_secs(30)).await
}

impl Server {
    fn db(&self) -> Db {
        Db::open(self.dir.path()).unwrap()
    }

    async fn ok(&self, method: Method, path: &str, token: &str, body: Option<Value>) -> Value {
        let url = format!("http://{}/v1{path}", self.addr);
        let mut req = self.http.request(method, url).bearer_auth(token);
        if let Some(body) = body {
            req = req.json(&body);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        let body = res.json().await.unwrap_or(Value::Null);
        assert!(status.is_success(), "{path}: {status} {body}");
        body
    }

    async fn login(&self, device: &str) -> String {
        let body = json!({
            "user": "me", "auth_key": key(1), "device_name": "Phone", "sync_device_id": device
        });
        let body = self.ok(Method::POST, "/login", "", Some(body)).await;
        body["token"].as_str().unwrap().into()
    }

    async fn upload(&self, token: &str, path: &str) {
        let url = format!("http://{}/v1/blob/{path}", self.addr);
        let res = self.http.put(url).bearer_auth(token).body("sealed");
        assert_eq!(res.send().await.unwrap().status(), StatusCode::NO_CONTENT);
    }

    async fn try_connect(&self, token: &str, query: &str) -> Result<Socket, u16> {
        let url = format!("ws://{}/v1/events{query}", self.addr);
        let mut req = url.into_client_request().unwrap();
        let auth = format!("Bearer {token}").parse().unwrap();
        req.headers_mut().insert("authorization", auth);
        match connect_async(req).await {
            Ok((socket, _)) => Ok(socket),
            Err(Error::Http(res)) => Err(res.status().as_u16()),
            Err(e) => panic!("{e}"),
        }
    }

    async fn connect(&self, token: &str) -> Socket {
        self.try_connect(token, "").await.unwrap()
    }
}

/// The next text frame, or `None` once the server has closed.
async fn next(socket: &mut Socket) -> Option<Value> {
    let read = async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Text(t))) => return Some(serde_json::from_str(&t).unwrap()),
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return None,
                Some(Ok(_)) => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), read)
        .await
        .expect("no frame within 5 s")
}

#[tokio::test]
async fn another_devices_write_is_pushed() {
    let s = start().await;
    let mut socket = s.connect(&s.one).await;
    let path = "devices/dev-2/000000000004.bin";
    s.upload(&s.two, path).await;
    // The counter: nothing before this upload changed it.
    let frame = next(&mut socket).await.unwrap();
    assert_eq!(frame, json!({"changed": [path], "counter": 1}));
    s.ok(Method::DELETE, &format!("/blob/{path}"), &s.two, None)
        .await;
    let frame = next(&mut socket).await.unwrap();
    assert_eq!(frame, json!({"changed": [path], "counter": 2}));
}

#[tokio::test]
async fn own_writes_are_not_echoed() {
    let s = start().await;
    let mut socket = s.connect(&s.one).await;
    s.upload(&s.one, "devices/dev-1/000000000001.bin").await;
    s.upload(&s.two, "devices/dev-2/state").await;
    let frame = next(&mut socket).await.unwrap();
    assert_eq!(frame["changed"], json!(["devices/dev-2/state"]));
}

#[tokio::test]
async fn reconnecting_with_an_old_counter_gets_resync() {
    let s = start().await;
    s.upload(&s.two, "devices/dev-2/state").await;
    let mut old = s.try_connect(&s.one, "?since=0").await.unwrap();
    assert_eq!(
        next(&mut old).await.unwrap(),
        json!({"resync": true, "counter": 1})
    );
    // Current, ahead and missing: the first frame is the next change.
    let mut others = vec![];
    for query in ["?since=1", "?since=99", ""] {
        others.push(s.try_connect(&s.one, query).await.unwrap());
    }
    s.upload(&s.two, "devices/dev-2/state").await;
    for socket in &mut others {
        assert_eq!(next(socket).await.unwrap()["counter"], 2);
    }
}

#[tokio::test]
async fn revoked_token_closes_the_socket() {
    let s = start().await;
    // Revoking the device.
    let mut socket = s.connect(&s.two).await;
    s.ok(Method::DELETE, "/devices/dev-2", &s.one, None).await;
    assert_eq!(next(&mut socket).await, None);
    assert_eq!(s.try_connect(&s.two, "").await.err(), Some(401));

    // Signing out.
    let two = s.login("dev-2").await;
    let mut socket = s.connect(&two).await;
    s.ok(Method::DELETE, "/session", &two, None).await;
    assert_eq!(next(&mut socket).await, None);

    // Signing in again replaces the token.
    let two = s.login("dev-2").await;
    let mut socket = s.connect(&two).await;
    let two = s.login("dev-2").await;
    assert_eq!(next(&mut socket).await, None);

    // A password change that signs the others out; the caller stays.
    let mut mine = s.connect(&s.one).await;
    let mut socket = s.connect(&two).await;
    let body = json!({
        "old_auth_key": key(1), "new_auth_key": key(1), "new_salt": SALT,
        "new_kdf": {"m_kib": 65536, "t": 3, "p": 1}, "vault_json": vault(2),
        "sign_out_others": true
    });
    s.ok(Method::POST, "/password", &s.one, Some(body)).await;
    assert_eq!(next(&mut socket).await, None);
    let two = s.login("dev-2").await;
    s.upload(&two, "devices/dev-2/state").await;
    assert_eq!(
        next(&mut mine).await.unwrap()["changed"],
        json!(["devices/dev-2/state"])
    );
}

/// The admin commands run in another process: only the periodic check sees them.
#[tokio::test]
async fn admin_commands_close_sockets_at_the_next_ping() {
    let s = start_with(Duration::from_millis(100)).await;
    let mut socket = s.connect(&s.one).await;
    s.db().revoke_devices("me").unwrap();
    assert_eq!(next(&mut socket).await, None);

    let one = s.login("dev-1").await;
    let mut socket = s.connect(&one).await;
    s.db().remove_user("me").unwrap();
    assert_eq!(next(&mut socket).await, None);
}

#[tokio::test]
async fn a_socket_that_answers_pings_stays_and_a_silent_one_is_dropped() {
    let s = start_with(Duration::from_millis(200)).await;
    let mut live = s.connect(&s.one).await;
    let mut silent = s.connect(&s.one).await;
    // Reading answers pings; `silent` isn't read, so it answers none.
    let quiet = tokio::time::timeout(Duration::from_millis(1200), next(&mut live)).await;
    assert!(quiet.is_err(), "the live socket closed or sent a frame");
    assert_eq!(next(&mut silent).await, None);
}

#[tokio::test]
async fn open_sockets_per_user_are_capped() {
    let s = start().await;
    let mut open = vec![];
    for _ in 0..32 {
        open.push(s.connect(&s.one).await);
    }
    assert_eq!(s.try_connect(&s.two, "").await.err(), Some(429));
    // A closed socket frees its place.
    open.pop().unwrap().close(None).await.unwrap();
    for _ in 0..50 {
        if s.try_connect(&s.two, "").await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the place was never freed");
}
