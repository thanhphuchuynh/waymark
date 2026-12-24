//! Holds `/v1/events` open while a server target is active and raises `wake` when another
//! device changed something (and on every (re)connect), so the sync loop runs a round.
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tungstenite::client::IntoClientRequest;
use tungstenite::{Connector, Message, WebSocket, stream::MaybeTlsStream};

const MAX_WAIT: Duration = Duration::from_secs(60);
/// How often a quiet socket checks whether it should stop.
const POLL: Duration = Duration::from_secs(1);

/// Stops its thread when dropped.
pub(crate) struct Listener {
    stop: Arc<AtomicBool>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

pub(crate) fn listen(base_url: &str, token: &str, wake: Arc<AtomicBool>) -> Listener {
    let stop = Arc::new(AtomicBool::new(false));
    let (url, token, s) = (base_url.to_string(), token.to_string(), stop.clone());
    std::thread::Builder::new()
        .name("waymark-events".into())
        .spawn(move || run(&url, &token, &wake, &s))
        .expect("spawn events thread");
    Listener { stop }
}

fn run(url: &str, token: &str, wake: &AtomicBool, stop: &AtomicBool) {
    // Frames may arrive out of order: keep the highest counter.
    let mut counter: Option<i64> = None;
    let mut wait = Duration::from_secs(1);
    while !stop.load(Ordering::SeqCst) {
        if let Ok(mut ws) = connect(url, token, counter) {
            wait = Duration::from_secs(1);
            // A round on every (re)connect: changes made while away, or hidden by out-of-order counters.
            wake.store(true, Ordering::SeqCst);
            loop {
                if stop.load(Ordering::SeqCst) {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    return;
                }
                // Reading also sends the pongs tungstenite queued.
                match ws.read() {
                    Ok(Message::Text(t)) => {
                        let n = serde_json::from_str::<serde_json::Value>(&t)
                            .ok()
                            .and_then(|v| v["counter"].as_i64());
                        counter = counter.max(n);
                        wake.store(true, Ordering::SeqCst);
                    }
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => break,
                }
            }
        }
        let until = std::time::Instant::now() + wait;
        while std::time::Instant::now() < until && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        wait = (wait * 2).min(MAX_WAIT);
    }
}

/// `wss://` for an `https://` server, plain `ws://` only to this machine (as for HTTP);
/// never through a proxy from the environment.
fn connect(
    base_url: &str,
    token: &str,
    since: Option<i64>,
) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    crate::server_store::check_url(base_url)?;
    let ws_url = match base_url.split_once("://") {
        Some(("https", rest)) => format!("wss://{rest}"),
        Some((_, rest)) => format!("ws://{rest}"),
        None => return Err("bad server address".into()),
    };
    let query = since.map(|n| format!("?since={n}")).unwrap_or_default();
    let mut req = format!("{ws_url}/v1/events{query}")
        .into_client_request()
        .map_err(|e| e.to_string())?;
    req.headers_mut().insert(
        "Authorization",
        format!("Bearer {token}").parse().map_err(|_| "bad token")?,
    );
    let uri = req.uri();
    let host = uri.host().ok_or("bad server address")?;
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("bad server address")?;
    let tcp =
        TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    let handle = tcp.try_clone().map_err(|e| e.to_string())?;
    let (ws, _) = tungstenite::client_tls_with_config(req, tcp, None, Some(tls()))
        .map_err(|e| e.to_string())?;
    handle
        .set_read_timeout(Some(POLL))
        .map_err(|e| e.to_string())?;
    Ok(ws)
}

/// The same roots as the HTTP client (webpki-roots), with aws-lc-rs.
fn tls() -> Connector {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("aws-lc-rs supports the default versions")
    .with_root_certificates(roots)
    .with_no_client_auth();
    Connector::Rustls(Arc::new(cfg))
}
