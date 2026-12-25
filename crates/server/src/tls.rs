//! HTTPS mode (`WAYMARK_DOMAIN`): a Let's Encrypt certificate fetched and renewed
//! over TLS-ALPN-01 on :443, and :80 only redirecting to https.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{StatusCode, Uri, header};
use axum::response::IntoResponse;
use axum::serve::ListenerExt;
use futures_util::StreamExt;
use rustls_acme::caches::DirCache;
use rustls_acme::{AcmeConfig, is_tls_alpn_challenge};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::LazyConfigAcceptor;
use tokio_rustls::rustls::server::Acceptor;
use tokio_rustls::server::TlsStream;

use crate::AppState;
use crate::config::Config;

/// Answers every request with a 308 to the same path and query on `https://<domain>`.
pub fn redirect(domain: String) -> Router {
    Router::new().fallback(move |uri: Uri| async move {
        let rest = uri.path_and_query().map_or("/", |p| p.as_str());
        let to = format!("https://{domain}{rest}");
        (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, to)]).into_response()
    })
}

/// Serves the API over HTTPS on `https` and redirects on `http`.
pub async fn serve(https: TcpListener, http: TcpListener, cfg: Config) -> io::Result<()> {
    let domain = cfg
        .domain
        .clone()
        .ok_or_else(|| io::Error::other("no domain"))?;
    let local = https.local_addr()?;
    let state = AppState::new(cfg)?;
    let mut acme = AcmeConfig::new([domain.clone()])
        .cache(DirCache::new(state.cfg.data_dir.join("acme")))
        .directory_lets_encrypt(true)
        .state();
    let challenge = acme.challenge_rustls_config();
    let default = acme.default_rustls_config();
    tokio::spawn(async move {
        while let Some(event) = acme.next().await {
            match event {
                Ok(ok) => eprintln!("certificate: {ok:?}"),
                Err(e) => eprintln!("certificate error: {e}"),
            }
        }
    });
    tokio::spawn(async move {
        if let Err(e) = axum::serve(http, redirect(domain)).await {
            eprintln!("http redirect listener stopped: {e}");
        }
    });

    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        loop {
            let (tcp, peer) = match https.accept().await {
                Ok(c) => c,
                Err(e) => {
                    // Out of file descriptors and the like: wait rather than spin.
                    eprintln!("accept: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let (tx, challenge, default) = (tx.clone(), challenge.clone(), default.clone());
            tokio::spawn(async move {
                let handshake = handshake(tcp, challenge, default);
                if let Ok(Ok(Some(tls))) = tokio::time::timeout(HANDSHAKE, handshake).await {
                    let _ = tx.send((tls, peer)).await;
                }
            });
        }
    });
    let app = crate::router(state);
    // `tap_io` only because axum gives `ConnectInfo<SocketAddr>` for wrapped listeners.
    let listener = TlsListener { rx, local }.tap_io(|_| {});
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}

/// Long enough for a slow phone link, short enough that idle sockets don't pile up.
const HANDSHAKE: Duration = Duration::from_secs(10);

/// `None` for Let's Encrypt's validation connections, which end after the handshake.
async fn handshake(
    tcp: TcpStream,
    challenge: Arc<tokio_rustls::rustls::ServerConfig>,
    default: Arc<tokio_rustls::rustls::ServerConfig>,
) -> io::Result<Option<TlsStream<TcpStream>>> {
    let start = LazyConfigAcceptor::new(Acceptor::default(), tcp).await?;
    if is_tls_alpn_challenge(&start.client_hello()) {
        start.into_stream(challenge).await?.shutdown().await?;
        return Ok(None);
    }
    Ok(Some(start.into_stream(default).await?))
}

/// Finished TLS connections, handshaken in their own tasks so one slow client
/// doesn't hold up the others.
struct TlsListener {
    rx: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    local: SocketAddr,
}

impl axum::serve::Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.rx.recv().await {
            Some(conn) => conn,
            // The accept task never ends while the listener is open.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.local)
    }
}
