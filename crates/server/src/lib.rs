//! The Waymark sync server: a per-user store of encrypted blobs. It never sees
//! passwords or keys, so it can't read what it stores.

pub mod auth;
pub mod config;
pub mod db;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};

pub use auth::Authed;
use config::Config;
use db::Db;

const JSON_LIMIT: usize = 64 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Db>,
    pub cfg: Arc<Config>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl AppState {
    pub fn new(cfg: Config) -> std::io::Result<AppState> {
        std::fs::create_dir_all(&cfg.data_dir)?;
        let db = Db::open(&cfg.data_dir).map_err(std::io::Error::other)?;
        Ok(AppState {
            db: Arc::new(db),
            cfg: Arc::new(cfg),
            clock: Arc::new(db::now),
        })
    }

    /// Test hook: unix seconds from `clock` instead of the system clock.
    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> AppState {
        self.clock = Arc::new(clock);
        self
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/prelogin", get(auth::prelogin))
        .route("/v1/setup", post(auth::setup))
        .route("/v1/login", post(auth::login))
        .layer(DefaultBodyLimit::max(JSON_LIMIT))
        .with_state(state)
}

/// Plain HTTP; the client address comes from the socket (see `auth::ClientIp`).
pub async fn serve(listener: tokio::net::TcpListener, cfg: Config) -> std::io::Result<()> {
    let app = router(AppState::new(cfg)?);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}
