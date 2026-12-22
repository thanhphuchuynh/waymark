use std::net::SocketAddr;

use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use waymark_server::blobs::{BlobPath, parse_path};
use waymark_server::config::Config;
use waymark_server::db::Db;
use waymark_server::{AppState, router};

const MB: usize = 1 << 20;
const CHANGE: &str = "devices/dev-1/000000000001.bin";
const BLOB: &str = "blobs/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.bin";

struct Server {
    dir: tempfile::TempDir,
    url: String,
    http: reqwest::Client,
    /// Device `dev-1`'s token.
    token: String,
}

async fn start_with(tune: impl FnOnce(AppState) -> AppState) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap().to_string();
    let cfg = Config::from_vars(|k| match k {
        "WAYMARK_DATA_DIR" => Some(d.clone()),
        "WAYMARK_BEHIND_PROXY" => Some("1".into()),
        "WAYMARK_MAX_FILE_MB" => Some("1".into()),
        _ => None,
    })
    .unwrap();
    let state = tune(AppState::new(cfg).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let app = router(state);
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
    s.token = s.set_up().await;
    s
}

async fn start() -> Server {
    start_with(|s| s).await
}

const SALT: &str = "00112233445566778899aabbccddeeff";
const VERIFIER: &str = "abababababababababababababababababababababababababababababababab";

impl Server {
    fn db(&self) -> Db {
        Db::open(self.dir.path()).unwrap()
    }

    fn user_dir(&self) -> std::path::PathBuf {
        self.db().user_dir(1)
    }

    async fn set_up(&self) -> String {
        let code = self.db().add_user("me").unwrap();
        let vault = json!({
            "version": 2, "kdf": {"m_kib": 65536, "t": 3, "p": 1}, "salt": SALT,
            "by_passphrase": "aa", "by_recovery": "bbcc", "verifier": VERIFIER, "generation": 1
        })
        .to_string();
        let body = json!({
            "user": "me", "code": code, "salt": SALT, "kdf": {"m_kib": 65536, "t": 3, "p": 1},
            "auth_key": hex::encode([1u8; 32]), "verifier": VERIFIER, "reset_proof": "cd".repeat(32),
            "vault_json": vault,
            "device_name": "Mac", "sync_device_id": "dev-1"
        });
        let res = self
            .http
            .post(format!("{}/setup", self.url))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        res.json::<Value>().await.unwrap()["token"]
            .as_str()
            .unwrap()
            .into()
    }

    async fn login(&self, device: &str) -> String {
        let body = json!({"user": "me", "auth_key": hex::encode([1u8; 32]),
                          "device_name": "Phone", "sync_device_id": device});
        let res = self
            .http
            .post(format!("{}/login", self.url))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        res.json::<Value>().await.unwrap()["token"]
            .as_str()
            .unwrap()
            .into()
    }

    async fn put_as(&self, token: &str, path: &str, body: Vec<u8>) -> (StatusCode, Value) {
        let res = self
            .http
            .put(format!("{}/blob/{path}", self.url))
            .bearer_auth(token)
            .body(body)
            .send()
            .await
            .unwrap();
        (res.status(), res.json().await.unwrap_or(Value::Null))
    }

    async fn put(&self, path: &str, body: &[u8]) -> (StatusCode, Value) {
        self.put_as(&self.token.clone(), path, body.to_vec()).await
    }

    async fn get(&self, path: &str) -> (StatusCode, Vec<u8>) {
        let res = self
            .http
            .get(format!("{}/{path}", self.url))
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap();
        (res.status(), res.bytes().await.unwrap().to_vec())
    }

    async fn get_json(&self, path: &str) -> (StatusCode, Value) {
        let (status, body) = self.get(path).await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn delete_as(&self, token: &str, path: &str) -> StatusCode {
        self.http
            .delete(format!("{}/blob/{path}", self.url))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status()
    }

    fn counter(&self) -> i64 {
        let c = rusqlite::Connection::open(self.dir.path().join("waymark.db")).unwrap();
        c.query_row("SELECT counter FROM users WHERE id = 1", [], |r| r.get(0))
            .unwrap()
    }

    /// Nothing left over in `users/1/.tmp`.
    fn assert_no_temp_files(&self) {
        let tmp = self.user_dir().join(".tmp");
        let left: Vec<_> = std::fs::read_dir(&tmp)
            .map(|rd| rd.map(|e| e.unwrap().file_name()).collect())
            .unwrap_or_default();
        assert!(left.is_empty(), "{left:?}");
    }
}

#[tokio::test]
async fn round_trip_put_get_list_delete() {
    let s = start().await;
    assert_eq!(s.put(CHANGE, b"one").await.0, StatusCode::NO_CONTENT);
    assert_eq!(
        s.put("devices/dev-1/state", b"st").await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.put("devices/dev-1/state", b"st2").await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.put("snapshots/dev-1-000000000007.bin", b"snap").await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(s.put(BLOB, b"img").await.0, StatusCode::NO_CONTENT);
    assert_eq!(s.counter(), 5);

    assert_eq!(
        s.get(&format!("blob/{CHANGE}")).await,
        (StatusCode::OK, b"one".to_vec())
    );
    assert_eq!(
        s.get("blob/devices/dev-1/state").await,
        (StatusCode::OK, b"st2".to_vec())
    );
    let (status, vault) = s.get_json("blob/vault.json").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(vault["version"], 2);

    // `state` doesn't end `.bin`, so it isn't listed.
    let list = s.get_json("list/devices/dev-1").await;
    assert_eq!(list, (StatusCode::OK, json!(["000000000001.bin"])));
    assert_eq!(
        s.get_json("list/snapshots").await.1,
        json!(["dev-1-000000000007.bin"])
    );
    assert_eq!(s.get_json("list/blobs").await.1, json!([&BLOB[6..]]));
    assert_eq!(
        s.get_json("list/devices/dev-9").await,
        (StatusCode::OK, json!([]))
    );
    assert_eq!(
        s.get_json("devices-dirs").await,
        (StatusCode::OK, json!(["dev-1"]))
    );

    // A bigger body than the 64 KB JSON cap is fine here.
    let big = vec![7u8; 300 * 1024];
    assert_eq!(
        s.put("devices/dev-1/000000000002.bin", &big).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(s.get("blob/devices/dev-1/000000000002.bin").await.1, big);

    let t = s.token.clone();
    assert_eq!(s.delete_as(&t, CHANGE).await, StatusCode::NO_CONTENT);
    assert_eq!(
        s.get(&format!("blob/{CHANGE}")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(s.delete_as(&t, CHANGE).await, StatusCode::NOT_FOUND);
    assert_eq!(s.counter(), 7);
    s.assert_no_temp_files();

    // Without a token nothing is served.
    let res = s
        .http
        .get(format!("{}/blob/{CHANGE}", s.url))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn path_shapes_outside_the_list_are_400() {
    for bad in [
        "../x",
        "devices/a/../../b",
        "blobs/x.txt",
        "devices/a/1.bin",
        "devices/a/0000000000001.bin",
        "devices/A/000000000001.bin",
        "devices/a/state/x",
        "snapshots/a-1.bin",
        "snapshots/-000000000001.bin",
        "blobs/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.bin",
        "vault.json/x",
        "",
        "/vault.json",
    ] {
        assert_eq!(parse_path(bad), Err(StatusCode::BAD_REQUEST), "{bad}");
    }
    assert_eq!(parse_path("vault.json"), Ok(BlobPath::Vault));
    assert_eq!(
        parse_path("snapshots/0b6c-4e2a-000000000042.bin"),
        Ok(BlobPath::Snapshot {
            dev: "0b6c-4e2a".into(),
            seq: 42
        })
    );

    // Over HTTP too, with the slashes escaped so nothing on the way folds the `..`.
    let s = start().await;
    for bad in [
        "blobs/x.txt",
        "devices/dev-1/1.bin",
        "devices%2Fdev-1%2F..%2F..%2Fb",
    ] {
        let (status, body) = s.put(bad, b"x").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert!(body["error"].is_string());
        assert_eq!(
            s.get(&format!("blob/{bad}")).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(s.get_json("list/devices").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        s.get_json("list/devices%2F..").await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        s.get_json("list/vault.json").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_device_cannot_write_another_devices_files() {
    let s = start().await;
    let other = s.login("dev-2").await;
    assert_eq!(s.put(CHANGE, b"mine").await.0, StatusCode::NO_CONTENT);
    for path in [
        CHANGE,
        "devices/dev-1/state",
        "snapshots/dev-1-000000000001.bin",
    ] {
        let (status, body) = s.put_as(&other, path, b"theirs".to_vec()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert!(body["error"].is_string());
        assert_eq!(
            s.delete_as(&other, path).await,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
    // Reads are for every device of the user.
    let res = s
        .http
        .get(format!("{}/blob/{CHANGE}", s.url))
        .bearer_auth(&other)
        .send()
        .await
        .unwrap();
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"mine");
    // `blobs/` is shared: any device may add and remove.
    assert_eq!(
        s.put_as(&other, BLOB, b"img".to_vec()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(s.delete_as(&s.token, BLOB).await, StatusCode::NO_CONTENT);
    assert_eq!(s.counter(), 3);
}

#[tokio::test]
async fn vault_json_is_read_only_here() {
    let s = start().await;
    let before = s.get("blob/vault.json").await.1;
    let (status, body) = s.put("vault.json", b"{}").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body["error"].is_string());
    assert_eq!(
        s.delete_as(&s.token, "vault.json").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(s.get("blob/vault.json").await.1, before);
    assert_eq!(s.counter(), 0);
}

#[tokio::test]
async fn blobs_are_write_once() {
    let s = start().await;
    assert_eq!(s.put(BLOB, b"first").await.0, StatusCode::NO_CONTENT);
    assert_eq!(s.put(BLOB, b"second").await.0, StatusCode::NO_CONTENT);
    assert_eq!(s.get(&format!("blob/{BLOB}")).await.1, b"first");
    assert_eq!(s.counter(), 1);
    // Own change files may be replaced.
    s.put(CHANGE, b"a").await;
    s.put(CHANGE, b"b").await;
    assert_eq!(s.get(&format!("blob/{CHANGE}")).await.1, b"b");
}

#[tokio::test]
async fn over_the_file_cap_is_413_and_leaves_nothing() {
    let s = start().await;
    // Refused from the Content-Length, before any of the body is sent. (A client
    // sending it all at once may see the connection close instead.)
    let up = s
        .upload_with(&s.token, CHANGE, &format!("content-length: {}", MB + 1))
        .await;
    assert_eq!(up.response().await, Some(413));
    // Chunked, without a Content-Length, so the cap is found while streaming.
    let mut up = s.upload(&s.token, CHANGE).await;
    for _ in 0..17 {
        if !up.chunk(&[0; 64 * 1024]).await {
            break; // the server answered and closed early
        }
    }
    assert_eq!(up.finish().await, Some(413));
    assert_eq!(
        s.get(&format!("blob/{CHANGE}")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(s.get_json("list/devices/dev-1").await.1, json!([]));
    s.assert_no_temp_files();
    assert_eq!(s.counter(), 0);
    // Exactly the cap is fine.
    assert_eq!(s.put(CHANGE, &vec![0; MB]).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn failed_write_leaves_no_partial_file() {
    let s = start_with(|s| s.fail_writes_after(1000)).await;
    let (status, body) = s.put(CHANGE, &vec![1; 5000]).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(body, json!({"error": "the server is out of space"}));
    assert_eq!(
        s.get(&format!("blob/{CHANGE}")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(s.get_json("list/devices/dev-1").await.1, json!([]));
    s.assert_no_temp_files();
    assert_eq!(s.counter(), 0);
    assert_eq!(s.put(CHANGE, &[1; 500]).await.0, StatusCode::NO_CONTENT);
    assert_eq!(s.get(&format!("blob/{CHANGE}")).await.1, vec![1; 500]);
}

#[tokio::test]
async fn quota_is_enforced() {
    let s = start_with(|s| s.with_quota_bytes(1000)).await;
    assert_eq!(s.put(CHANGE, &[0; 600]).await.0, StatusCode::NO_CONTENT);
    let (status, body) = s.put("devices/dev-1/000000000002.bin", &[0; 600]).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(body, json!({"error": "the server is out of space"}));
    s.assert_no_temp_files();
    // Replacing a file counts only the difference.
    assert_eq!(s.put(CHANGE, &[0; 900]).await.0, StatusCode::NO_CONTENT);
    // Deleting frees the space.
    assert_eq!(s.delete_as(&s.token, CHANGE).await, StatusCode::NO_CONTENT);
    assert_eq!(
        s.put("devices/dev-1/000000000002.bin", &[0; 1000]).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.put("devices/dev-1/state", &[0; 1]).await.0,
        StatusCode::INSUFFICIENT_STORAGE
    );
}

#[tokio::test]
async fn an_upload_for_a_removed_user_or_revoked_device_is_discarded() {
    let s = start().await;
    let mut up = s.upload(&s.token, CHANGE).await;
    assert!(up.chunk(b"half").await);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    s.db().revoke_devices("me").unwrap();
    up.chunk(b"rest").await;
    assert_eq!(up.finish().await, Some(401));
    assert!(!s.user_dir().join(CHANGE).exists());
    s.assert_no_temp_files();

    let token = s.login("dev-1").await;
    let mut up = s.upload(&token, CHANGE).await;
    assert!(up.chunk(b"half").await);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    s.db().remove_user("me").unwrap();
    up.chunk(b"rest").await;
    assert_eq!(up.finish().await, Some(401));
    assert!(
        !s.user_dir().exists(),
        "the upload brought the user's folder back"
    );
}

/// A chunked PUT written by hand, so a test can act between chunks.
struct Upload(tokio::net::TcpStream);

impl Server {
    async fn upload(&self, token: &str, path: &str) -> Upload {
        self.upload_with(token, path, "transfer-encoding: chunked")
            .await
    }

    async fn upload_with(&self, token: &str, path: &str, framing: &str) -> Upload {
        let host = self
            .url
            .trim_start_matches("http://")
            .trim_end_matches("/v1");
        let mut tcp = tokio::net::TcpStream::connect(host).await.unwrap();
        let head = format!(
            "PUT /v1/blob/{path} HTTP/1.1\r\nhost: {host}\r\nauthorization: Bearer {token}\r\n\
             {framing}\r\nconnection: close\r\n\r\n"
        );
        tcp.write_all(head.as_bytes()).await.unwrap();
        Upload(tcp)
    }
}

impl Upload {
    /// False once the server has stopped reading.
    async fn chunk(&mut self, bytes: &[u8]) -> bool {
        let mut msg = format!("{:x}\r\n", bytes.len()).into_bytes();
        msg.extend_from_slice(bytes);
        msg.extend_from_slice(b"\r\n");
        self.0.write_all(&msg).await.is_ok()
    }

    /// The response status, after the last chunk.
    async fn finish(mut self) -> Option<u16> {
        let _ = self.0.write_all(b"0\r\n\r\n").await;
        self.response().await
    }

    async fn response(mut self) -> Option<u16> {
        let mut out = vec![];
        let _ = self.0.read_to_end(&mut out).await;
        let text = String::from_utf8_lossy(&out);
        text.strip_prefix("HTTP/1.1 ")?.get(..3)?.parse().ok()
    }
}
