//! `GET|PUT|DELETE /v1/blob/<path>`, `GET /v1/list/<dir>`, `GET /v1/devices-dirs`.
//!
//! The files are sealed by the clients; the server only stores them, under
//! `users/<id>/<path>`. An upload goes to `users/<id>/.tmp/<random>` and is
//! renamed into place only when it is complete and on disk.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::pin::Pin;

use axum::Json;
use axum::body::{Body, HttpBody};
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::auth::{ApiError, blocking, not_signed_in, valid_device_id};
use crate::db::random;
use crate::{AppState, Authed};

/// The only paths there are. `seq` is 12 digits in the name.
#[derive(Debug, PartialEq)]
pub enum BlobPath {
    Vault,
    Change { dev: String, seq: u64 },
    State { dev: String },
    Snapshot { dev: String, seq: u64 },
    Blob { hash: String },
}

fn seq(s: &str) -> Option<u64> {
    (s.len() == 12 && s.bytes().all(|c| c.is_ascii_digit())).then(|| s.parse().ok())?
}

fn dev(id: &str) -> Option<String> {
    valid_device_id(id).then(|| id.to_string())
}

/// Whitelist, segment by segment: nothing else (`..`, empty segments, other
/// names) gets near the file system.
pub fn parse_path(p: &str) -> Result<BlobPath, StatusCode> {
    let parts: Vec<&str> = p.split('/').collect();
    let parsed = match parts[..] {
        ["vault.json"] => Some(BlobPath::Vault),
        ["devices", d, "state"] => dev(d).map(|dev| BlobPath::State { dev }),
        ["devices", d, name] => (|| {
            Some(BlobPath::Change {
                dev: dev(d)?,
                seq: seq(name.strip_suffix(".bin")?)?,
            })
        })(),
        ["snapshots", name] => (|| {
            let (d, s) = name.strip_suffix(".bin")?.rsplit_once('-')?;
            Some(BlobPath::Snapshot {
                dev: dev(d)?,
                seq: seq(s)?,
            })
        })(),
        ["blobs", name] => name
            .strip_suffix(".bin")
            .filter(|h| h.len() == 64 && h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')))
            .map(|h| BlobPath::Blob { hash: h.into() }),
        _ => None,
    };
    parsed.ok_or(StatusCode::BAD_REQUEST)
}

fn err(status: StatusCode, msg: &str) -> ApiError {
    ApiError(status, json!({"error": msg}))
}

fn parse(p: &str) -> Result<BlobPath, ApiError> {
    parse_path(p).map_err(|s| err(s, "not a sync file path"))
}

fn not_found() -> ApiError {
    err(StatusCode::NOT_FOUND, "no such file")
}

fn too_big() -> ApiError {
    err(
        StatusCode::PAYLOAD_TOO_LARGE,
        "the file is over the server's size limit",
    )
}

fn out_of_space() -> ApiError {
    err(
        StatusCode::INSUFFICIENT_STORAGE,
        "the server is out of space",
    )
}

fn write_error(e: io::Error) -> ApiError {
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => out_of_space(),
        _ => e.into(),
    }
}

/// A device writes and deletes only its own files; `blobs/` is shared.
fn may_write(path: &BlobPath, me: &str) -> Result<(), ApiError> {
    match path {
        BlobPath::Blob { .. } => Ok(()),
        BlobPath::Change { dev, .. } | BlobPath::State { dev } | BlobPath::Snapshot { dev, .. }
            if dev == me =>
        {
            Ok(())
        }
        _ => Err(err(
            StatusCode::FORBIDDEN,
            "this device may not change that file",
        )),
    }
}

fn file_len(path: &Path) -> io::Result<Option<u64>> {
    match std::fs::metadata(path) {
        Ok(m) => Ok(Some(m.len())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

/// Runs `f` under the database's write lock once the device is known to be
/// still signed in. `remove-user` deletes the folder under the same lock, so
/// it is all before (and `f` doesn't run) or all after (and deletes what `f` made).
// ponytail: one write lock for every user, held across rename + fsync; per-user locks
// if many users write at once.
pub(crate) fn locked<T>(
    state: &AppState,
    who: &Authed,
    f: impl FnOnce(&Transaction) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let mut conn = state.db.conn();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.query_row(
        "SELECT 1 FROM devices JOIN users ON users.id = devices.user_id
         WHERE devices.user_id = ?1 AND devices.id = ?2",
        params![who.user_id, who.device_id],
        |_| Ok(()),
    )
    .optional()?
    .ok_or_else(not_signed_in)?;
    let out = f(&tx)?;
    tx.commit()?;
    Ok(out)
}

fn bytes_used(tx: &Transaction, user_id: i64) -> rusqlite::Result<u64> {
    tx.query_row(
        "SELECT bytes_used FROM users WHERE id = ?1",
        [user_id],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n.max(0) as u64)
}

/// Sets `bytes_used` and bumps the change counter; returns the counter.
fn record_change(tx: &Transaction, user_id: i64, used: u64) -> rusqlite::Result<i64> {
    tx.query_row(
        "UPDATE users SET bytes_used = ?1, counter = counter + 1 WHERE id = ?2 RETURNING counter",
        params![used as i64, user_id],
        |r| r.get(0),
    )
}

/// Over the quota once `old` bytes are replaced by `new`.
fn over_quota(state: &AppState, used: u64, old: u64, new: u64) -> bool {
    state
        .quota
        .is_some_and(|q| used.saturating_sub(old) + new > q)
}

/// Deletes the temp file however the upload ends, the client hanging up included.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub async fn get(
    State(state): State<AppState>,
    who: Authed,
    UrlPath(p): UrlPath<String>,
) -> Result<Response, ApiError> {
    parse(&p)?;
    let path = state.db.user_dir(who.user_id).join(&p);
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(not_found()),
        Err(e) => return Err(e.into()),
    };
    let len = file.metadata().await?.len();
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file));
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
        ],
        body,
    )
        .into_response())
}

pub async fn put(
    State(state): State<AppState>,
    who: Authed,
    UrlPath(p): UrlPath<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<StatusCode, ApiError> {
    let path = parse(&p)?;
    may_write(&path, &who.device_id)?;
    let write_once = matches!(path, BlobPath::Blob { .. });
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|n| n > state.max_file) {
        return Err(too_big());
    }
    let user_dir = state.db.user_dir(who.user_id);
    let dest = user_dir.join(&p);
    let tmp_dir = user_dir.join(".tmp");

    // Up front, so a refused upload isn't read: an existing blob, a known-too-big
    // body. The temp folder is made under the lock so it can't bring back a removed user.
    let (state2, who2, dest2, tmp_dir2) =
        (state.clone(), who.clone(), dest.clone(), tmp_dir.clone());
    let exists = blocking(move || {
        locked(&state2, &who2, |tx| {
            let old = file_len(&dest2)?;
            if write_once && old.is_some() {
                return Ok(true);
            }
            let used = bytes_used(tx, who2.user_id)?;
            if over_quota(&state2, used, old.unwrap_or(0), declared.unwrap_or(0)) {
                return Err(out_of_space());
            }
            std::fs::create_dir_all(&tmp_dir2).map_err(write_error)?;
            Ok(false)
        })
    })
    .await?;
    if exists {
        return Ok(StatusCode::NO_CONTENT);
    }

    let tmp = TempFile(tmp_dir.join(hex::encode(random::<16>())));
    let n = receive(&state, body, &tmp.0).await?;

    let state2 = state.clone();
    let who2 = who.clone();
    let counter = blocking(move || {
        let tmp = tmp; // dropped (and so deleted, if still there) on this thread
        locked(&state2, &who2, |tx| {
            let old = file_len(&dest)?;
            if write_once && old.is_some() {
                return Ok(None); // another device sent the same blob meanwhile
            }
            let used = bytes_used(tx, who2.user_id)?;
            if over_quota(&state2, used, old.unwrap_or(0), n) {
                return Err(out_of_space());
            }
            let counter =
                record_change(tx, who2.user_id, used.saturating_sub(old.unwrap_or(0)) + n)?;
            let dir = dest.parent().expect("paths have a folder");
            std::fs::create_dir_all(dir).map_err(write_error)?;
            std::fs::rename(&tmp.0, &dest).map_err(write_error)?;
            sync_dir(dir)?;
            Ok(Some(counter))
        })
    })
    .await?;
    if let Some(counter) = counter {
        state
            .events
            .notify(who.user_id, &who.device_id, &p, counter);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Streams the body into `tmp` and fsyncs it; returns its length.
async fn receive(state: &AppState, mut body: Body, tmp: &Path) -> Result<u64, ApiError> {
    let mut file = tokio::fs::File::create_new(tmp)
        .await
        .map_err(write_error)?;
    let mut n: u64 = 0;
    while let Some(frame) = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
        let frame = frame.map_err(|_| err(StatusCode::BAD_REQUEST, "the upload broke off"))?;
        let Ok(data) = frame.into_data() else {
            continue; // trailers
        };
        n += data.len() as u64;
        if n > state.max_file {
            return Err(too_big());
        }
        if let Some(limit) = state.fail_writes_after.filter(|l| n > *l) {
            let fits = data.len() - (n - limit) as usize;
            file.write_all(&data[..fits]).await.map_err(write_error)?;
            return Err(write_error(ErrorKind::StorageFull.into()));
        }
        file.write_all(&data).await.map_err(write_error)?;
    }
    file.sync_all().await.map_err(write_error)?;
    Ok(n)
}

pub async fn delete(
    State(state): State<AppState>,
    who: Authed,
    UrlPath(p): UrlPath<String>,
) -> Result<StatusCode, ApiError> {
    let path = parse(&p)?;
    may_write(&path, &who.device_id)?;
    let dest = state.db.user_dir(who.user_id).join(&p);
    let (state2, who2) = (state.clone(), who.clone());
    let counter = blocking(move || {
        locked(&state2, &who2, |tx| {
            let old = file_len(&dest)?.ok_or_else(not_found)?;
            let used = bytes_used(tx, who2.user_id)?;
            let counter = record_change(tx, who2.user_id, used.saturating_sub(old))?;
            std::fs::remove_file(&dest)?;
            sync_dir(dest.parent().expect("paths have a folder"))?;
            Ok(counter)
        })
    })
    .await?;
    state
        .events
        .notify(who.user_id, &who.device_id, &p, counter);
    Ok(StatusCode::NO_CONTENT)
}

/// Names in `dir` (`devices/<id>`, `snapshots` or `blobs`) that end `.bin`, sorted.
pub async fn list(
    State(state): State<AppState>,
    who: Authed,
    UrlPath(dir): UrlPath<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    let ok = match dir.split('/').collect::<Vec<_>>()[..] {
        ["snapshots"] | ["blobs"] => true,
        ["devices", d] => valid_device_id(d),
        _ => false,
    };
    if !ok {
        return Err(err(StatusCode::BAD_REQUEST, "not a sync folder"));
    }
    let dir = state.db.user_dir(who.user_id).join(dir);
    blocking(move || names(&dir, |name, is_dir| !is_dir && name.ends_with(".bin")).map(Json)).await
}

/// Device ids that have a folder under `devices/`, sorted.
pub async fn devices_dirs(
    State(state): State<AppState>,
    who: Authed,
) -> Result<Json<Vec<String>>, ApiError> {
    let dir = state.db.user_dir(who.user_id).join("devices");
    blocking(move || names(&dir, |name, is_dir| is_dir && valid_device_id(name)).map(Json)).await
}

/// A missing folder is empty.
fn names(dir: &Path, keep: impl Fn(&str, bool) -> bool) -> Result<Vec<String>, ApiError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut out = vec![];
    for e in entries {
        let e = e?;
        let is_dir = e.file_type()?.is_dir();
        if let Ok(name) = e.file_name().into_string()
            && keep(&name, is_dir)
        {
            out.push(name);
        }
    }
    out.sort();
    Ok(out)
}
