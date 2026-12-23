use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use reqwest::StatusCode;
use waymark_server::config::Config;
use waymark_server::db::Db;
use waymark_server::{AppState, router, tls};

fn vars(pairs: &[(&str, &str)]) -> Result<Config, String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Config::from_vars(move |k| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()))
}

fn proxy_config(dir: &std::path::Path) -> Config {
    vars(&[
        ("WAYMARK_DATA_DIR", dir.to_str().unwrap()),
        ("WAYMARK_BEHIND_PROXY", "1"),
    ])
    .unwrap()
}

async fn spawn(app: axum::Router) -> String {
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
    url
}

#[tokio::test]
async fn request_log_lines_hide_paths_and_tokens() {
    let dir = tempfile::tempdir().unwrap();
    Db::open(dir.path()).unwrap().add_user("alice").unwrap();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = lines.clone();
    let state = AppState::new(proxy_config(dir.path()))
        .unwrap()
        .with_log(move |line| sink.lock().unwrap().push(line.to_string()));
    let url = spawn(router(state)).await;
    let http = reqwest::Client::new();
    let token = "ab".repeat(32);

    let r = http
        .get(format!("{url}/v1/prelogin?user=alice"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    http.post(format!("{url}/v1/login"))
        .json(&serde_json::json!({"user": "alice", "auth_key": "00", "device_name": "alice's mac", "sync_device_id": "d1"}))
        .send()
        .await
        .unwrap();
    let r = http
        .get(format!("{url}/v1/blob/devices/d1/000000000012.bin"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    http.get(format!("{url}/v1/list/blobs?x=alice"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();

    let lines = lines.lock().unwrap().clone();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines[0].starts_with("GET prelogin 200 "), "{lines:?}");
    assert!(lines[1].starts_with("POST login "), "{lines:?}");
    assert!(lines[2].starts_with("GET blob/devices 401 "), "{lines:?}");
    assert!(lines[3].starts_with("GET list/blobs 401 "), "{lines:?}");
    assert!(lines.iter().all(|l| l.ends_with("ms")), "{lines:?}");
    let all = lines.join("\n");
    for secret in ["Bearer", &token, "000000000012", "alice", "d1", "?"] {
        assert!(!all.contains(secret), "{secret:?} in {all}");
    }
}

#[tokio::test]
async fn domain_mode_redirects_http_to_https() {
    let url = spawn(tls::redirect("notes.example.com".into())).await;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    for (path, want) in [
        ("/v1/devices", "https://notes.example.com/v1/devices"),
        (
            "/v1/prelogin?user=me",
            "https://notes.example.com/v1/prelogin?user=me",
        ),
        ("/", "https://notes.example.com/"),
    ] {
        let r = http.post(format!("{url}{path}")).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(r.headers()["location"], want);
    }
}

#[test]
fn behind_proxy_takes_only_1_or_0() {
    let with = |v| vars(&[("WAYMARK_BEHIND_PROXY", v)]);
    assert!(with("1").unwrap().behind_proxy);
    for bad in ["true", "yes", "01", " 1"] {
        let e = with(bad).unwrap_err();
        assert!(e.contains("WAYMARK_BEHIND_PROXY"), "{e}");
    }
    // 0 means off, which without a domain is the "pick a mode" error.
    let e = with("0").unwrap_err();
    assert!(e.contains("WAYMARK_DOMAIN"), "{e}");
    let cfg = vars(&[
        ("WAYMARK_BEHIND_PROXY", "0"),
        ("WAYMARK_DOMAIN", "a.example"),
    ])
    .unwrap();
    assert!(!cfg.behind_proxy);
}

#[test]
fn proxy_mode_without_trusted_proxy_warns() {
    let w = vars(&[("WAYMARK_BEHIND_PROXY", "1")]).unwrap().warning();
    assert!(w.unwrap().contains("WAYMARK_TRUSTED_PROXY"));
    let trusted = vars(&[
        ("WAYMARK_BEHIND_PROXY", "1"),
        ("WAYMARK_TRUSTED_PROXY", "127.0.0.1"),
    ])
    .unwrap();
    assert_eq!(trusted.warning(), None);
    assert_eq!(
        vars(&[("WAYMARK_DOMAIN", "a.example")]).unwrap().warning(),
        None
    );
}

#[cfg(unix)]
#[test]
fn data_dir_and_database_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    let db = Db::open(&dir).unwrap();
    db.add_user("me").unwrap();
    let mode = |name: &str| {
        std::fs::metadata(dir.join(name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    assert_eq!(mode(""), 0o700);
    for f in ["waymark.db", "waymark.db-wal", "waymark.db-shm"] {
        assert_eq!(mode(f), 0o600, "{f}");
    }
    // A database made before this check (wider modes) is tightened on open.
    drop(db);
    for f in ["", "waymark.db"] {
        std::fs::set_permissions(dir.join(f), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    Db::open(&dir).unwrap();
    assert_eq!(mode(""), 0o700);
    assert_eq!(mode("waymark.db"), 0o600);
}

#[test]
fn startup_deletes_leftover_upload_files() {
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path().join("users/1/.tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("abc"), b"half an upload").unwrap();
    let kept = dir.path().join("users/1/blobs/x.bin");
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, b"stored").unwrap();

    AppState::new(proxy_config(dir.path())).unwrap();
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
    assert!(kept.exists());
}
