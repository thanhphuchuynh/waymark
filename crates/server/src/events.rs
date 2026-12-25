//! `GET /v1/events?since=<counter>`: a WebSocket that tells a signed-in device
//! what the user's other devices changed.
//!
//! Frames are `{"changed":[path],"counter":n}`, and `{"resync":true}` (with the
//! counter, on connect) when some may have been missed. Counters can arrive out
//! of order; clients keep the highest.
//!
//! A socket closes as soon as this process revokes its token. The admin
//! commands run in another process, so the token is also re-checked every ping.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::{Instant, interval_at, timeout};

use crate::auth::{ApiError, blocking, not_signed_in};
use crate::{AppState, Authed};

/// Open sockets per user, so one account can't use up the server's memory.
const MAX_SOCKETS: usize = 32;
/// Events a socket may fall behind before it gets a resync instead.
const BACKLOG: usize = 256;
/// Clients send nothing but pongs and closes.
const MAX_INCOMING: usize = 4 * 1024;

#[derive(Clone, Debug)]
enum Event {
    Changed {
        from: Arc<str>,
        path: Arc<str>,
        counter: i64,
    },
    /// Close this device's sockets.
    Disconnect(Arc<str>),
}

/// One broadcast channel per user; each open socket holds one receiver.
#[derive(Default)]
pub struct Events(Mutex<HashMap<i64, broadcast::Sender<Event>>>);

impl Events {
    fn users(&self) -> MutexGuard<'_, HashMap<i64, broadcast::Sender<Event>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, user_id: i64, event: Event) {
        if let Some(tx) = self.users().get(&user_id) {
            let _ = tx.send(event); // an error only means no socket is open
        }
    }

    pub fn notify(&self, user_id: i64, from_device: &str, path: &str, counter: i64) {
        let (from, path) = (from_device.into(), path.into());
        self.send(
            user_id,
            Event::Changed {
                from,
                path,
                counter,
            },
        );
    }

    /// Call once the device's token is revoked or replaced.
    pub fn disconnect(&self, user_id: i64, device_id: &str) {
        self.send(user_id, Event::Disconnect(device_id.into()));
    }

    /// `None` if the user has `MAX_SOCKETS` open already.
    fn subscribe(&self, user_id: i64) -> Option<broadcast::Receiver<Event>> {
        let mut users = self.users();
        let tx = users
            .entry(user_id)
            .or_insert_with(|| broadcast::channel(BACKLOG).0);
        (tx.receiver_count() < MAX_SOCKETS).then(|| tx.subscribe())
    }
}

/// The user's change counter, or `None` if the token no longer signs in.
async fn counter(state: &AppState, who: &Authed) -> Result<Option<i64>, ApiError> {
    let (state, who) = (state.clone(), who.clone());
    blocking(move || {
        Ok(state
            .db
            .conn()
            .query_row(
                "SELECT counter FROM devices JOIN users ON users.id = devices.user_id
                 WHERE devices.user_id = ?1 AND token_hash = ?2",
                params![who.user_id, who.token_hash],
                |r| r.get(0),
            )
            .optional()?)
    })
    .await
}

#[derive(Deserialize)]
pub struct Since {
    since: Option<i64>,
}

pub async fn events(
    State(state): State<AppState>,
    who: Authed,
    Query(q): Query<Since>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let rx = state.events.subscribe(who.user_id).ok_or_else(|| {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            json!({"error": "too many open connections"}),
        )
    })?;
    // Read after subscribing: a change or a revoke from here on arrives on `rx`.
    let now = counter(&state, &who).await?.ok_or_else(not_signed_in)?;
    let resync = q
        .since
        .filter(|since| *since < now)
        .map(|_| json!({"resync": true, "counter": now}));
    Ok(ws
        .max_message_size(MAX_INCOMING)
        .max_frame_size(MAX_INCOMING)
        .on_upgrade(move |socket| run(socket, state, who, rx, resync)))
}

/// False if the client is gone or isn't reading.
async fn send(state: &AppState, socket: &mut WebSocket, message: Message) -> bool {
    matches!(timeout(state.ping, socket.send(message)).await, Ok(Ok(())))
}

async fn send_json(state: &AppState, socket: &mut WebSocket, frame: Value) -> bool {
    send(state, socket, Message::Text(frame.to_string().into())).await
}

async fn run(
    mut socket: WebSocket,
    state: AppState,
    who: Authed,
    mut rx: broadcast::Receiver<Event>,
    resync: Option<Value>,
) {
    if let Some(frame) = resync
        && !send_json(&state, &mut socket, frame).await
    {
        return;
    }
    let mut ping = interval_at(Instant::now() + state.ping, state.ping);
    // Anything from the client since the last ping.
    let mut heard = true;
    loop {
        let ok = tokio::select! {
            event = rx.recv() => match event {
                Ok(Event::Changed { from, .. }) if *from == *who.device_id => true,
                Ok(Event::Changed { path, counter, .. }) => {
                    let frame = json!({"changed": [&*path], "counter": counter});
                    send_json(&state, &mut socket, frame).await
                }
                Ok(Event::Disconnect(device)) => *device != *who.device_id,
                // A dropped event may have been this device's disconnect.
                Err(RecvError::Lagged(_)) => {
                    matches!(counter(&state, &who).await, Ok(Some(_)))
                        && send_json(&state, &mut socket, json!({"resync": true})).await
                }
                Err(RecvError::Closed) => false,
            },
            _ = ping.tick() => {
                std::mem::take(&mut heard)
                    && matches!(counter(&state, &who).await, Ok(Some(_)))
                    && send(&state, &mut socket, Message::Ping(Default::default())).await
            }
            got = socket.recv() => {
                heard = true;
                matches!(got, Some(Ok(_)))
            }
        };
        if !ok {
            break;
        }
    }
    send(&state, &mut socket, Message::Close(None)).await;
}
