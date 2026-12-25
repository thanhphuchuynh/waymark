//! The Waymark sync server: a per-user store of encrypted blobs. It never sees
//! passwords or keys, so it can't read what it stores.

pub mod auth;
pub mod blobs;
pub mod config;
pub mod db;
pub mod events;
pub mod tls;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get, post};

pub use auth::Authed;
use config::Config;
use db::Db;
use events::Events;

const JSON_LIMIT: usize = 64 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Db>,
    pub cfg: Arc<Config>,
    pub events: Arc<Events>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// Bytes: `max_file_mb` and `quota_gb` (MiB and GiB).
    max_file: u64,
    quota: Option<u64>,
    fail_writes_after: Option<u64>,
    /// How often an event socket is pinged and its token re-checked.
    ping: Duration,
    log: Arc<dyn Fn(&str) + Send + Sync>,
}

impl AppState {
    pub fn new(cfg: Config) -> std::io::Result<AppState> {
        let db = Db::open(&cfg.data_dir).map_err(std::io::Error::other)?;
        clear_upload_leftovers(&cfg.data_dir);
        Ok(AppState {
            db: Arc::new(db),
            max_file: cfg.max_file_mb.saturating_mul(1 << 20),
            quota: cfg.quota_gb.map(|gb| gb.saturating_mul(1 << 30)),
            cfg: Arc::new(cfg),
            events: Arc::new(Events::default()),
            clock: Arc::new(db::now),
            fail_writes_after: None,
            ping: Duration::from_secs(30),
            log: Arc::new(|line| eprintln!("{line}")),
        })
    }

    /// Test hook: unix seconds from `clock` instead of the system clock.
    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> AppState {
        self.clock = Arc::new(clock);
        self
    }

    /// Test hook: a quota in bytes rather than GiB.
    pub fn with_quota_bytes(mut self, bytes: u64) -> AppState {
        self.quota = Some(bytes);
        self
    }

    /// Test hook: an upload's temp file fails as if the disk were full after `bytes`.
    pub fn fail_writes_after(mut self, bytes: u64) -> AppState {
        self.fail_writes_after = Some(bytes);
        self
    }

    /// Test hook: a ping interval shorter than 30 s.
    pub fn with_ping(mut self, every: Duration) -> AppState {
        self.ping = every;
        self
    }

    /// Test hook: request log lines go to `log` instead of stderr.
    pub fn with_log(mut self, log: impl Fn(&str) + Send + Sync + 'static) -> AppState {
        self.log = Arc::new(log);
        self
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }
}

/// Uploads cut off by a crash or restart leave temp files in `users/*/.tmp/`.
fn clear_upload_leftovers(data_dir: &std::path::Path) {
    let Ok(users) = std::fs::read_dir(data_dir.join("users")) else {
        return;
    };
    for user in users.flatten() {
        let Ok(tmp) = std::fs::read_dir(user.path().join(".tmp")) else {
            continue;
        };
        for f in tmp.flatten() {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// `GET blob/devices 200 3ms`: the route's top folder only, never ids,
/// file names, queries, tokens or bodies.
async fn log_request(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path();
    let mut parts = path.strip_prefix("/v1/").unwrap_or(path).split('/');
    let top = parts.next().unwrap_or_default();
    let route = match (top, parts.next()) {
        ("blob" | "list", Some(folder)) => format!("{top}/{folder}"),
        _ => top.to_string(),
    };
    let start = Instant::now();
    let res = next.run(req).await;
    let ms = start.elapsed().as_millis();
    (state.log)(&format!(
        "{method} {route} {} {ms}ms",
        res.status().as_u16()
    ));
    res
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/prelogin", get(auth::prelogin))
        .route("/v1/setup", post(auth::setup))
        .route("/v1/login", post(auth::login))
        .route(
            "/v1/blob/{*path}",
            get(blobs::get).put(blobs::put).delete(blobs::delete),
        )
        .route("/v1/list/{*dir}", get(blobs::list))
        .route("/v1/devices-dirs", get(blobs::devices_dirs))
        .route("/v1/events", get(events::events))
        .route("/v1/devices", get(auth::devices))
        .route("/v1/devices/{id}", delete(auth::revoke_device))
        .route("/v1/devices/{id}/session", delete(auth::sign_out_device))
        .route("/v1/session", delete(auth::sign_out))
        .route("/v1/password", post(auth::change_password))
        .route("/v1/password/reset", post(auth::reset_password))
        .route("/v1/password/reset/vault", post(auth::reset_vault))
        .layer(DefaultBodyLimit::max(JSON_LIMIT))
        .layer(middleware::from_fn_with_state(state.clone(), log_request))
        .with_state(state)
}

/// Plain HTTP (proxy mode); the client address comes from the socket (see `auth::ClientIp`).
pub async fn serve(listener: tokio::net::TcpListener, cfg: Config) -> std::io::Result<()> {
    let app = router(AppState::new(cfg)?);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}
