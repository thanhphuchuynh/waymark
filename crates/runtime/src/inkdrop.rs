//! Requests to Inkdrop's local server, on this computer only.

use std::collections::HashSet;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use serde_json::Value;
use ureq::Agent;
use ureq::http::HeaderValue;
use waymark_core::import::Found;
use waymark_core::import::inkdrop::{MAX_LEVELS, Reader};

use crate::server_store::agent_config;

// Never the HTTP library's own words, nor the server's: the password could be in them.
const CANT_CONNECT: &str = "Can't connect. Is Inkdrop open with its local server on?";
const WRONG_PASSWORD: &str = "Username or password is wrong";
const NOT_INKDROP: &str = "Something else answers at this address, not Inkdrop";
const BAD_ADDRESS: &str = "The address must be on this computer, like http://localhost:19840";
const NO_TLS: &str = "Leave out the s in https://, like http://localhost:19840";
const STOPPED: &str = "Inkdrop stopped answering";
const TOO_LARGE: &str = "Inkdrop's answer is too large";
/// Of a file: asked for twice, while Inkdrop itself answers.
pub(crate) const CANT_READ: &str = "Inkdrop can't read it";

const DEFAULT_PORT: u16 = 19840;
const STALL: Duration = Duration::from_secs(10);
const PAGE: usize = 100;
const MAX_HELLO: u64 = 1024 * 1024;
/// All notebooks, or all tags.
const MAX_LIST: u64 = 10 * 1024 * 1024;
/// 20 MB in base64, with room.
const MAX_FILE: u64 = 32 * 1024 * 1024;

struct Limits {
    /// Bytes of one answer.
    page: u64,
    /// Bytes of all pages of notes.
    text: u64,
    notes: usize,
}

const LIMITS: Limits = Limits {
    page: 100 * 1024 * 1024,
    text: 1024 * 1024 * 1024,
    notes: 200_000,
};

/// No `Debug`: it holds the password.
pub(crate) struct Inkdrop {
    base: String,
    authorization: HeaderValue,
    agent: Agent,
    limits: Limits,
}

#[derive(Debug, PartialEq)]
pub(crate) struct File {
    /// As Inkdrop calls it, if it does.
    pub(crate) name: Option<String>,
    pub(crate) bytes: Vec<u8>,
}

/// Why a file didn't come.
#[derive(Debug, PartialEq)]
pub(crate) enum FileError {
    /// Only this file, a thing to check. No `why`: Inkdrop doesn't have it.
    Bad {
        name: Option<String>,
        why: Option<&'static str>,
    },
    /// Going on would lose the files after it too: the import stops with this.
    Gone(String),
}

enum Failed {
    NoAnswer,
    TooLarge,
}

impl From<ureq::Error> for Failed {
    fn from(e: ureq::Error) -> Failed {
        match e {
            ureq::Error::BodyExceedsLimit(_) => Failed::TooLarge,
            _ => Failed::NoAnswer,
        }
    }
}

impl Inkdrop {
    /// Finds Inkdrop at `address` and gives its version. The password goes only to a server
    /// that is Inkdrop by its first answer, or that asks for one. Where that answer needs
    /// none, a wrong password shows in `read`.
    pub(crate) fn connect(
        address: &str,
        user: &str,
        password: &str,
    ) -> Result<(Inkdrop, String), String> {
        Inkdrop::connect_with(address, user, password, STALL)
    }

    fn connect_with(
        address: &str,
        user: &str,
        password: &str,
        stall: Duration,
    ) -> Result<(Inkdrop, String), String> {
        let basic = BASE64_STANDARD.encode(format!("{user}:{password}"));
        let mut authorization =
            HeaderValue::try_from(format!("Basic {basic}")).expect("base64 is plain text");
        authorization.set_sensitive(true); // kept out of what the HTTP library logs
        for base in servers(address).ok_or_else(|| refuse(address))? {
            let inkdrop = Inkdrop {
                agent: agent_config(&base, stall).build().into(),
                base,
                authorization: authorization.clone(),
                limits: LIMITS,
            };
            match inkdrop.hello() {
                Err(CANT_CONNECT) => continue,
                Err(message) => return Err(message.into()),
                Ok(version) => return Ok((inkdrop, version)),
            }
        }
        Err(CANT_CONNECT.into())
    }

    /// The version, if this is Inkdrop. Asks without the password first.
    fn hello(&self) -> Result<String, &'static str> {
        let mut answer = self.get("", false, MAX_HELLO);
        if let Ok((401, _)) = answer {
            answer = self.get("", true, MAX_HELLO);
            if let Ok((401 | 403, _)) = answer {
                return Err(WRONG_PASSWORD);
            }
        }
        let hello = match answer {
            Err(Failed::NoAnswer) => return Err(CANT_CONNECT),
            Ok((200, bytes)) => json(bytes).unwrap_or_default(),
            _ => Value::Null,
        };
        // Other programs give a version too, CouchDB for one.
        let version = hello["version"].as_str().filter(|_| hello["ok"] == true);
        Ok(version.ok_or(NOT_INKDROP)?.to_string())
    }

    /// The status and the body of `GET /<path>`.
    fn get(&self, path: &str, password: bool, limit: u64) -> Result<(u16, Vec<u8>), Failed> {
        let mut req = self.agent.get(format!("{}/{path}", self.base));
        if password {
            req = req.header("Authorization", self.authorization.clone());
        }
        let mut res = req.call()?;
        let bytes = res.body_mut().with_config().limit(limit).read_to_vec()?;
        Ok((res.status().as_u16(), bytes))
    }

    /// Everything but the images.
    pub(crate) fn read(&self) -> Result<Found, String> {
        let list = |path: &str| {
            let (mut all, mut seen) = (vec![], HashSet::new());
            self.pages(path, &mut |v| {
                let new = v["_id"]
                    .as_str()
                    .is_some_and(|id| seen.insert(id.to_string()));
                if new {
                    all.push(v);
                }
                new
            })?;
            Ok::<_, String>(all)
        };
        let mut reader = Reader::new(&list("books")?, &list("tags")?);
        self.pages("notes", &mut |note| reader.add(&note))?;
        let found = reader.finish();
        if (found.items.iter()).any(|i| i.folder_path.len() > MAX_LEVELS) {
            return Err(TOO_LARGE.into());
        }
        Ok(found)
    }

    /// Gives `add` each entry of a list, page by page. A server that knows no pages sends the
    /// same one again: the end is where `add` finds nothing new.
    fn pages(&self, path: &str, add: &mut dyn FnMut(Value) -> bool) -> Result<(), String> {
        // An edit must not move a note behind our back. Inkdrop's docs give `sort` for notes only.
        // The other lists are kept whole while they are read.
        let (sort, max) = match path {
            "notes" => ("&sort=createdAt", self.limits.text),
            _ => ("", MAX_LIST),
        };
        let (mut skip, mut text) = (0, 0);
        loop {
            let page = format!("{path}?limit={PAGE}&skip={skip}{sort}");
            let bytes = match self.get(&page, true, max.min(self.limits.page)) {
                Ok((200, bytes)) => bytes,
                Ok((status, _)) => return Err(refused(status).into()),
                Err(Failed::NoAnswer) => return Err(STOPPED.into()),
                Err(Failed::TooLarge) => return Err(TOO_LARGE.into()),
            };
            text += bytes.len() as u64;
            let Some(Value::Array(entries)) = json(bytes) else {
                return Err(NOT_INKDROP.into());
            };
            // Not `PAGE`: the server may have a smaller one.
            skip += entries.len();
            if skip > self.limits.notes || text > max {
                return Err(TOO_LARGE.into());
            }
            let mut new = false;
            for entry in entries {
                new |= add(entry);
            }
            if !new {
                return Ok(());
            }
        }
    }

    /// The image `id` (`file:…`). One that fails while Inkdrop still answers is asked for once
    /// more, and then given up: else every import would stop at its note.
    pub(crate) fn file(&self, id: &str) -> Result<File, FileError> {
        for _ in 0..2 {
            match self.fetch(id) {
                Err(FileError::Gone(why)) => {
                    if why == WRONG_PASSWORD || self.hello().is_err() {
                        return Err(FileError::Gone(why));
                    }
                }
                done => return done,
            }
        }
        Err(FileError::Bad {
            name: None,
            why: Some(CANT_READ),
        })
    }

    /// One try. `Gone`: it may be this file only.
    fn fetch(&self, id: &str) -> Result<File, FileError> {
        let gone = |message: &str| Err(FileError::Gone(message.into()));
        let bad = |name, why| Err(FileError::Bad { name, why });
        let bytes = match self.get(&format!("{id}?attachments=true"), true, MAX_FILE) {
            Ok((200, bytes)) => bytes,
            Ok((400 | 402 | 404..=499, _)) => return bad(None, None),
            // Not the password: the lists came with the same one.
            Ok((403, _)) => return gone(STOPPED),
            Ok((status, _)) => return gone(refused(status)),
            Err(Failed::NoAnswer) => return gone(STOPPED),
            Err(Failed::TooLarge) => return bad(None, Some("over 20 MB")),
        };
        let Some(file) = json(bytes) else {
            return gone(NOT_INKDROP);
        };
        let name = file["name"].as_str().filter(|n| !n.trim().is_empty());
        let name = name.map(String::from);
        let Some(data) = file["_attachments"]["index"]["data"].as_str() else {
            return bad(name, None);
        };
        match BASE64_STANDARD.decode(data) {
            Ok(bytes) => Ok(File { name, bytes }),
            Err(_) => bad(name, Some("Inkdrop's copy is damaged")),
        }
    }
}

/// What a status other than 200 means, once Inkdrop has answered.
fn refused(status: u16) -> &'static str {
    match status {
        401 | 403 => WRONG_PASSWORD,
        500.. => STOPPED,
        _ => NOT_INKDROP,
    }
}

/// Why `servers` finds none. Inkdrop's own docs write `https://` in places.
fn refuse(address: &str) -> &'static str {
    let address = address.trim().to_ascii_lowercase();
    let plain = address.replacen("https://", "http://", 1);
    match address.starts_with("https://") && servers(&plain).is_some() {
        true => NO_TLS,
        false => BAD_ADDRESS,
    }
}

/// The servers an address stands for: `http://` or nothing, a name for this computer, a port or
/// none, and no more. By hand: a URL parser finds a host in things that only look like one.
fn servers(address: &str) -> Option<Vec<String>> {
    // `localhost` isn't looked up: what a name leads to can be changed.
    const HOSTS: [(&str, &[&str]); 3] = [
        ("localhost", &["127.0.0.1", "[::1]"]),
        ("127.0.0.1", &["127.0.0.1"]),
        ("[::1]", &["[::1]"]),
    ];
    let address = address.trim().to_ascii_lowercase();
    let rest = address.strip_prefix("http://").unwrap_or(&address);
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (hosts, port) =
        (HOSTS.iter()).find_map(|(name, hosts)| Some((*hosts, rest.strip_prefix(name)?)))?;
    let port = match port.strip_prefix(':') {
        Some(n) if n.bytes().all(|b| b.is_ascii_digit()) => n.parse().ok().filter(|&n| n > 0)?,
        None if port.is_empty() => DEFAULT_PORT,
        _ => return None,
    };
    let url = |host: &&str| format!("http://{host}:{port}");
    Some(hosts.iter().map(url).collect())
}

fn json(mut bytes: Vec<u8>) -> Option<Value> {
    mend(&mut bytes);
    serde_json::from_slice(&bytes).ok()
}

/// JavaScript cuts text between the halves of an emoji and writes the half that is left as an
/// escape, which isn't text for serde: one of them would cost the whole page. Now U+FFFD.
fn mend(json: &mut [u8]) {
    let escape = |at: Option<&[u8]>| {
        let hex = at?.strip_prefix(b"\\u")?.get(..4)?;
        u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
    };
    let mut i = 0;
    while i < json.len() {
        if json[i] != b'\\' {
            i += 1;
            continue;
        }
        match (escape(json.get(i..)), escape(json.get(i + 6..))) {
            (Some(0xD800..=0xDBFF), Some(0xDC00..=0xDFFF)) => i += 12,
            (Some(0xD800..=0xDFFF), _) => {
                json[i + 2..i + 6].copy_from_slice(b"fffd");
                i += 6;
            }
            _ => i += 2,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use axum::extract::Request;
    use axum::http::{StatusCode, header};
    use axum::response::{IntoResponse, Response};
    use serde_json::{Value, json};

    use super::*;

    const USER: &str = "mia";
    const PASSWORD: &str = "hunter2-Zürich:x";
    /// `mia:hunter2-Zürich:x`, and the password alone.
    const SECRETS: [&str; 4] = [
        "bWlhOmh1bnRlcjItWsO8cmljaDp4",
        "aHVudGVyMi1aw7xyaWNoOng",
        "hunter2",
        "Zürich",
    ];

    #[derive(Clone, Debug)]
    struct Seen {
        method: String,
        /// Path and query.
        uri: String,
        authorization: Option<String>,
    }

    /// An answer with this status is never sent.
    const SILENT: StatusCode = StatusCode::REQUEST_TIMEOUT;

    /// A server on this computer that notes every request.
    pub(crate) struct Fake {
        pub(crate) url: String,
        port: u16,
        seen: Arc<Mutex<Vec<Seen>>>,
        _rt: tokio::runtime::Runtime,
    }

    impl Fake {
        /// `answer` gets the path with its query, and whether the right password came along.
        pub(crate) fn new(
            answer: impl Fn(&str, bool) -> Response + Clone + Send + Sync + 'static,
        ) -> Fake {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let bind = tokio::net::TcpListener::bind("127.0.0.1:0");
            let listener = rt.block_on(bind).unwrap();
            let port = listener.local_addr().unwrap().port();
            let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
            let log = seen.clone();
            let app = axum::Router::new().fallback(move |req: Request| {
                let sent = req.headers().get(header::AUTHORIZATION);
                let one = Seen {
                    method: req.method().to_string(),
                    uri: req.uri().to_string(),
                    authorization: sent.map(|v| v.to_str().unwrap().to_string()),
                };
                log.lock().unwrap().push(one.clone());
                let right = format!("Basic {}", SECRETS[0]);
                let response = answer(&one.uri, one.authorization == Some(right));
                async {
                    if response.status() == SILENT {
                        std::future::pending::<()>().await;
                    }
                    response
                }
            });
            rt.spawn(async { axum::serve(listener, app).await.unwrap() });
            Fake {
                url: format!("http://127.0.0.1:{port}"),
                port,
                seen,
                _rt: rt,
            }
        }

        fn seen(&self) -> Vec<Seen> {
            self.seen.lock().unwrap().clone()
        }

        fn password_sent(&self) -> bool {
            self.seen().iter().any(|s| s.authorization.is_some())
        }

        fn connect(&self) -> Inkdrop {
            let (inkdrop, version) = Inkdrop::connect(&self.url, USER, PASSWORD).unwrap();
            assert_eq!(version, "5.11.0");
            inkdrop
        }
    }

    fn json(v: Value) -> Response {
        ([(header::CONTENT_TYPE, "application/json")], v.to_string()).into_response()
    }

    fn hello() -> Response {
        json(json!({"version": "5.11.0", "ok": true}))
    }

    pub(crate) fn note(n: usize) -> Value {
        json!({
            "_id": format!("note:{n}"), "title": format!("Note {n}"), "body": "![x](inkdrop://file:f)",
            "bookId": "book:a", "status": "none", "tags": ["tag:t"], "pinned": false,
            "createdAt": 1, "updatedAt": 2,
        })
    }

    /// `limit` and `skip` of an address.
    fn page_of(uri: &str) -> (usize, usize) {
        let value = |key: &str| {
            let query = uri.split_once('?').unwrap().1;
            let mut pairs = query.split('&').filter_map(|p| p.split_once('='));
            pairs.find(|p| p.0 == key).unwrap().1.parse().unwrap()
        };
        (value("limit"), value("skip"))
    }

    /// An Inkdrop with `notes`, that asks for the password first.
    pub(crate) fn inkdrop(
        notes: Vec<Value>,
    ) -> impl Fn(&str, bool) -> Response + Clone + Send + Sync {
        move |uri, right| {
            if !right {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            let all = match uri.split('?').next().unwrap() {
                "/" => return hello(),
                "/books" => vec![json!({"_id": "book:a", "name": "Work"})],
                "/tags" => vec![json!({"_id": "tag:t", "name": "idea", "color": "blue"})],
                "/notes" => notes.clone(),
                _ => return StatusCode::NOT_FOUND.into_response(),
            };
            let (limit, skip) = page_of(uri);
            json(all.into_iter().skip(skip).take(limit).collect())
        }
    }

    fn bad(name: Option<&str>, why: Option<&'static str>) -> FileError {
        FileError::Bad {
            name: name.map(String::from),
            why,
        }
    }

    /// The message of a failure, once it is sure that no secret is in it.
    fn message<T>(r: Result<T, String>) -> String {
        let message = r.err().expect("it should have failed");
        for secret in SECRETS {
            assert!(!message.contains(secret), "{message}");
        }
        message
    }

    fn connect(url: &str) -> Result<(Inkdrop, String), String> {
        Inkdrop::connect_with(url, USER, PASSWORD, Duration::from_secs(5))
    }

    /// An address where nothing answers.
    fn closed() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    }

    /// Answers one request with `head`, then `body` over and over. Counts what was taken.
    fn endless(head: &'static str, body: &'static [u8]) -> (String, Arc<AtomicUsize>) {
        const ENOUGH: usize = 512 * 1024 * 1024;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let sent = Arc::new(AtomicUsize::new(0));
        let count = sent.clone();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(head.as_bytes());
            while count.load(Ordering::SeqCst) < ENOUGH && stream.write_all(body).is_ok() {
                count.fetch_add(body.len(), Ordering::SeqCst);
            }
        });
        (url, sent)
    }

    #[test]
    fn reads_books_tags_and_all_pages() {
        let fake = Fake::new(inkdrop((0..250).map(note).collect()));
        let found = fake.connect().read().unwrap();
        assert_eq!(found.items.len(), 250);
        let last = found.items.iter().find(|i| i.title == "Note 249").unwrap();
        assert_eq!(last.folder_path, ["Work"]);
        assert_eq!(last.tags, ["idea"]);
        assert_eq!(last.attachments[0].remote.as_deref(), Some("file:f"));
        assert_eq!(found.tag_colors["idea"], "#7AA7FF");
        assert!(found.issues.is_empty());
        let seen = fake.seen();
        assert!(seen.iter().all(|s| s.method == "GET"), "{seen:?}");
        assert!(
            seen.iter()
                .all(|s| !SECRETS.iter().any(|x| s.uri.contains(x)))
        );
        let pages = seen.iter().filter(|s| s.uri.starts_with("/notes"));
        assert_eq!(pages.count(), 4);
    }

    #[test]
    fn a_server_with_smaller_pages_loses_nothing() {
        let all = inkdrop((0..250).map(note).collect());
        let fake = Fake::new(move |uri, right| all(&uri.replace("limit=100", "limit=30"), right));
        assert_eq!(fake.connect().read().unwrap().items.len(), 250);
    }

    #[test]
    fn a_note_edited_during_the_read_isnt_missed() {
        // Last edited first, unless asked for another order. Note 20 is edited after page 1.
        let fake = Fake::new(|uri, right| {
            let mut all: Vec<usize> = (0..250).rev().collect();
            if uri.starts_with("/notes") && !uri.contains("sort=createdAt") && page_of(uri).1 > 0 {
                all.retain(|&n| n != 20);
                all.insert(0, 20);
            }
            inkdrop(all.into_iter().map(note).collect())(uri, right)
        });
        let found = fake.connect().read().unwrap();
        assert!(found.items.iter().any(|i| i.title == "Note 20"));
        assert_eq!(found.items.len(), 250);
        // The docs give `sort` for notes only.
        let sorted = |s: &Seen| s.uri.contains("sort");
        assert!(
            fake.seen()
                .iter()
                .all(|s| sorted(s) == s.uri.starts_with("/notes"))
        );
    }

    #[test]
    fn pages_that_never_end_stop() {
        let all = inkdrop((0..100).map(note).collect());
        let fake = Fake::new(move |uri, right| {
            let first = uri.split("&skip=").next().unwrap();
            let uri = match first == uri {
                true => uri.to_string(),
                false => format!("{first}&skip=0"),
            };
            all(&uri, right)
        });
        assert_eq!(fake.connect().read().unwrap().items.len(), 100);
        let notes = fake
            .seen()
            .into_iter()
            .filter(|s| s.uri.starts_with("/notes"));
        assert_eq!(notes.count(), 2);

        // New ones without an end: stopped by the number, or by the size.
        let fake = Fake::new(|uri, right| match uri.starts_with("/notes") {
            true => {
                let skip = page_of(uri).1;
                json((skip..skip + 100).map(note).collect())
            }
            false => inkdrop(vec![])(uri, right),
        });
        let mut inkdrop = fake.connect();
        inkdrop.limits.notes = 250;
        assert_eq!(message(inkdrop.read()), TOO_LARGE);
        inkdrop.limits = Limits {
            text: 50_000,
            ..LIMITS
        };
        assert_eq!(message(inkdrop.read()), TOO_LARGE);
    }

    #[test]
    fn notebooks_without_a_bottom_are_refused() {
        let fake = Fake::new(|uri, right| match uri.starts_with("/books") {
            true => {
                let (limit, skip) = page_of(uri);
                let parent = |n: usize| match n {
                    0 => json!("book:a"),
                    n => json!(format!("book:{}", n - 1)),
                };
                let book =
                    |n| json!({"_id": format!("book:{n}"), "name": "b", "parentBookId": parent(n)});
                json((skip..70.min(skip + limit)).map(book).collect())
            }
            false => {
                let mut deep = note(0);
                deep["bookId"] = json!("book:69");
                inkdrop(vec![deep])(uri, right)
            }
        });
        assert_eq!(message(fake.connect().read()), TOO_LARGE);
    }

    #[test]
    fn only_addresses_on_this_computer() {
        let fake = Fake::new(inkdrop(vec![]));
        let port = fake.port;
        for bad in [
            "http://example.com".to_string(),
            "https://example.com".into(),
            format!("https://localhost:{port}/path"),
            "https://http://localhost".into(),
            format!("http://localhost@example.com:{port}"),
            format!("http://localhost:{port}@example.com"),
            format!("http://mia:pw@localhost:{port}"),
            format!("http://localhost.example.com:{port}"),
            "http://localhost.".into(),
            "http://127.0.0.1:1/path".into(),
            format!("http://127.0.0.1:{port}/path"),
            format!("http://127.0.0.1:{port}//"),
            format!("http://127.0.0.1:{port}?a=b"),
            format!("http://127.0.0.1:{port}#a"),
            "http://127.0.0.10".into(),
            "http://[::1".into(),
            "http://::1".into(),
            "http://0.0.0.0".into(),
            "ftp://localhost".into(),
            "http://localhost:".into(),
            "http://localhost:0".into(),
            "http://localhost:+80".into(),
            "http://localhost:99999".into(),
            "http://".into(),
            "/".into(),
            String::new(),
        ] {
            assert_eq!(servers(&bad), None, "{bad}");
            assert_eq!(message(connect(&bad)), BAD_ADDRESS, "{bad}");
        }
        // As Inkdrop's own docs write it in places.
        for tls in [
            "https://localhost".to_string(),
            format!("https://localhost:{port}/"),
            format!(" HTTPS://127.0.0.1:{port}"),
        ] {
            assert_eq!(servers(&tls), None, "{tls}");
            assert_eq!(message(connect(&tls)), NO_TLS, "{tls}");
        }
        assert!(fake.seen().is_empty());

        let v4 = Some(vec!["http://127.0.0.1:19840".to_string()]);
        // `localhost` is never looked up: a name can be made to lead elsewhere.
        let both = ["http://127.0.0.1:19840", "http://[::1]:19840"];
        let both = Some(both.map(String::from).to_vec());
        assert_eq!(servers("localhost:19840"), both);
        assert_eq!(servers(" HTTP://LocalHost:19840/ "), both);
        assert_eq!(servers("http://localhost"), both);
        assert_eq!(servers("127.0.0.1:19840"), v4);
        assert_eq!(servers("http://127.0.0.1/"), v4);
        let v6 = Some(vec!["http://[::1]:80".to_string()]);
        assert_eq!(servers("http://[::1]:80"), v6);
    }

    #[test]
    fn localhost_reaches_a_server_on_127_0_0_1() {
        let fake = Fake::new(inkdrop(vec![note(1)]));
        let (inkdrop, version) = connect(&format!("localhost:{}/", fake.port)).unwrap();
        assert_eq!(version, "5.11.0");
        assert_eq!(inkdrop.read().unwrap().items.len(), 1);
    }

    #[test]
    fn another_program_is_not_inkdrop() {
        let elsewhere = Fake::new(|_, _| hello());
        let target = elsewhere.url.clone();
        let answers: [Arc<dyn Fn() -> Response + Send + Sync>; 7] = [
            Arc::new(|| "<html><body>Hello</body></html>".into_response()),
            Arc::new(|| json(json!({"ok": true}))),
            Arc::new(|| json(json!({"version": {"number": "8.1"}, "ok": true}))),
            Arc::new(|| json(json!({"couchdb": "Welcome", "version": "3.3.3"}))),
            Arc::new(|| StatusCode::NOT_FOUND.into_response()),
            Arc::new(|| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            Arc::new(move || {
                (StatusCode::FOUND, [(header::LOCATION, target.clone())]).into_response()
            }),
        ];
        for answer in answers {
            let fake = Fake::new(move |_, _| answer());
            assert_eq!(message(connect(&fake.url)), NOT_INKDROP);
            assert_eq!(fake.seen().len(), 1);
            assert!(!fake.password_sent());
        }
        assert!(elsewhere.seen().is_empty());

        // One that takes the first step like Inkdrop, then isn't it.
        let target = elsewhere.url.clone();
        let fake = Fake::new(move |uri, _| match uri {
            "/" => hello(),
            _ => (StatusCode::FOUND, [(header::LOCATION, target.clone())]).into_response(),
        });
        assert_eq!(message(fake.connect().read()), NOT_INKDROP);
        assert!(elsewhere.seen().is_empty());
        let fake = Fake::new(|_, _| hello());
        assert_eq!(message(fake.connect().read()), NOT_INKDROP);
    }

    #[test]
    fn a_wrong_password_says_so() {
        // Inkdrop may ask for the password at once, or only before it gives something away.
        let fake = Fake::new(inkdrop(vec![]));
        let r = Inkdrop::connect(&fake.url, "tom", PASSWORD);
        assert_eq!(message(r), WRONG_PASSWORD);
        let sent: Vec<bool> = (fake.seen().iter())
            .map(|s| s.authorization.is_some())
            .collect();
        assert_eq!(sent, [false, true]);

        let open = |uri: &str, right| match uri {
            "/" => hello(),
            _ => inkdrop(vec![])(uri, right),
        };
        let fake = Fake::new(open);
        let (inkdrop, _) = Inkdrop::connect(&fake.url, "tom", PASSWORD).unwrap();
        assert!(!fake.password_sent());
        assert_eq!(message(inkdrop.read()), WRONG_PASSWORD);
        assert!(fake.password_sent());
    }

    #[test]
    fn some_servers_say_403_to_a_wrong_password() {
        let forbidden = |uri: &str, right: bool| match uri {
            "/" if !right => StatusCode::UNAUTHORIZED.into_response(),
            _ => StatusCode::FORBIDDEN.into_response(),
        };
        let fake = Fake::new(forbidden);
        assert_eq!(message(connect(&fake.url)), WRONG_PASSWORD);
        let fake = Fake::new(move |uri, right| match uri {
            "/" => hello(),
            _ => forbidden(uri, right),
        });
        assert_eq!(message(fake.connect().read()), WRONG_PASSWORD);
        // Nobody asked for the password there: it isn't sent to find out.
        let fake = Fake::new(|_, _| StatusCode::FORBIDDEN.into_response());
        assert_eq!(message(connect(&fake.url)), NOT_INKDROP);
        assert!(!fake.password_sent());
    }

    /// They are kept whole while they are read.
    #[test]
    fn the_lists_of_notebooks_and_tags_are_short() {
        for (list, size, fits) in [
            ("/books", 11, false),
            ("/tags", 11, false),
            ("/tags", 9, true),
        ] {
            let name = "x".repeat(size * 1024 * 1024 / 2);
            let fake = Fake::new(move |uri, right| match uri.starts_with(list) {
                // Too large together, not each.
                true => match page_of(uri).1 {
                    n @ 0..2 => json(json!([{"_id": format!("tag:{n}"), "name": name}])),
                    _ => json(json!([])),
                },
                false => inkdrop(vec![])(uri, right),
            });
            match (fake.connect().read(), fits) {
                (Ok(_), true) => {}
                (r, _) => assert_eq!(message(r), TOO_LARGE, "{list}"),
            }
        }
    }

    #[test]
    fn a_slow_server_gives_up() {
        let stall = Duration::from_millis(200);
        // Takes the connection and never says a word.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let start = Instant::now();
        let r = Inkdrop::connect_with(&url, USER, PASSWORD, stall);
        assert_eq!(message(r), CANT_CONNECT);

        let fake = Fake::new(|uri, right| match uri.starts_with("/notes") {
            true => SILENT.into_response(),
            false => inkdrop(vec![])(uri, right),
        });
        let (inkdrop, _) = Inkdrop::connect_with(&fake.url, USER, PASSWORD, stall).unwrap();
        assert_eq!(message(inkdrop.read()), STOPPED);
        let took = start.elapsed();
        assert!(took < Duration::from_secs(6), "{took:?}");
    }

    #[test]
    fn nothing_answers() {
        assert_eq!(message(connect(&closed())), CANT_CONNECT);
        let localhost = closed().replace("127.0.0.1", "localhost");
        assert_eq!(message(connect(&localhost)), CANT_CONNECT);
    }

    #[test]
    fn a_huge_answer_is_refused() {
        const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                            Content-Length: 99999999999\r\n\r\n";
        const FEW: usize = 64 * 1024 * 1024;
        // As the first answer it isn't from Inkdrop.
        let (url, sent) = endless(HEAD, &[b' '; 65536]);
        assert_eq!(message(connect(&url)), NOT_INKDROP);
        assert!(sent.load(Ordering::SeqCst) < FEW);

        let (url, sent) = endless(HEAD, &[b'['; 65536]);
        let mut inkdrop = Fake::new(inkdrop(vec![])).connect();
        inkdrop.base = url;
        inkdrop.limits.page = 100_000;
        assert_eq!(message(inkdrop.read()), TOO_LARGE);
        assert!(sent.load(Ordering::SeqCst) < FEW);

        // A file that is too large is a thing to check, not the end of the import.
        let (url, _) = endless(HEAD, &[b' '; 65536]);
        inkdrop.base = url;
        let too_large = bad(None, Some("over 20 MB"));
        assert_eq!(inkdrop.file("file:a"), Err(too_large));
    }

    #[test]
    fn half_an_emoji_doesnt_stop_the_import() {
        // JavaScript cuts text between the halves of an emoji, and writes the half as an escape.
        let page = r#"[{"_id": "note:1", "title": "cut \ud83d", "body": "\ude00 \\ud83d \ud83d\ude00 \ud83d\n\ud83dx",
                        "bookId": "trash", "createdAt": 1, "updatedAt": 1}]"#;
        let fake = Fake::new(move |uri, right| match uri.starts_with("/notes") {
            true => page.into_response(),
            false => inkdrop(vec![])(uri, right),
        });
        let found = fake.connect().read().unwrap();
        assert_eq!(found.items[0].title, "cut \u{FFFD}");
        assert_eq!(
            found.items[0].body,
            "\u{FFFD} \\ud83d 😀 \u{FFFD}\n\u{FFFD}x"
        );
        for odd in [
            "",
            "\\",
            "\\u",
            "\\ud83",
            "\\ud83d",
            "\\ud83d\\",
            "\\ud83d\\ude0",
            "\\uüü",
        ] {
            mend(&mut odd.as_bytes().to_vec()); // doesn't panic
        }
    }

    #[test]
    fn a_file_is_bad_or_the_server_is_gone() {
        let attached = |name: Value, index: Value| {
            json(json!({"_id": "file:a", "name": name, "_attachments": {"index": index}}))
        };
        let fake = Fake::new(move |uri, right| match uri {
            "/file:good?attachments=true" if right => {
                attached(json!("map.png"), json!({"data": "aGkgw7w="}))
            }
            "/file:nameless?attachments=true" => attached(json!(" "), json!({"data": "aGk="})),
            "/file:garbled?attachments=true" => attached(json!("b.png"), json!({"data": "aGk*"})),
            "/file:stub?attachments=true" => attached(json!("c.png"), json!({"stub": true})),
            "/file:bare?attachments=true" => json(json!({"_id": "file:bare"})),
            "/file:refused?attachments=true" => StatusCode::BAD_REQUEST.into_response(),
            "/file:locked?attachments=true" => StatusCode::UNAUTHORIZED.into_response(),
            "/file:forbidden?attachments=true" => StatusCode::FORBIDDEN.into_response(),
            "/file:page?attachments=true" => "<html>".into_response(),
            _ => inkdrop(vec![])(uri, right),
        });
        let mut inkdrop = fake.connect();
        let file = |name: Option<&str>, bytes: &str| {
            Ok(File {
                name: name.map(String::from),
                bytes: bytes.into(),
            })
        };
        assert_eq!(inkdrop.file("file:good"), file(Some("map.png"), "hi ü"));
        assert_eq!(inkdrop.file("file:nameless"), file(None, "hi"));
        for (id, expected) in [
            ("file:none", bad(None, None)),
            ("file:stub", bad(Some("c.png"), None)),
            ("file:bare", bad(None, None)),
            ("file:refused", bad(None, None)),
            (
                "file:garbled",
                bad(Some("b.png"), Some("Inkdrop's copy is damaged")),
            ),
            ("file:page", bad(None, Some("Inkdrop can't read it"))),
            ("file:locked", FileError::Gone(WRONG_PASSWORD.into())),
            // The lists came with the same password.
            ("file:forbidden", bad(None, Some("Inkdrop can't read it"))),
        ] {
            assert_eq!(inkdrop.file(id), Err(expected), "{id}");
        }
        inkdrop.base = closed();
        let gone = FileError::Gone(STOPPED.into());
        assert_eq!(inkdrop.file("file:good"), Err(gone));
        assert_eq!(message(inkdrop.read()), STOPPED);
    }

    #[test]
    fn a_file_that_fails_is_asked_for_once_more() {
        let unread = || bad(None, Some("Inkdrop can't read it"));
        let quiet = SILENT.as_u16();
        // What the server answers, one by one. The first is for `connect`; between the files it
        // is asked whether it is still Inkdrop.
        let cases = [
            (vec![200, 500, 200, 200], Ok(())),
            (vec![200, quiet, 200, 200], Ok(())),
            (vec![200, 500, 200, 500, 200], Err(unread())),
            (vec![200, quiet, 200, quiet, 200], Err(unread())),
            (vec![200, 302, 200, 302, 200], Err(unread())),
            (vec![200, 500, 200, 404], Err(bad(None, None))),
            (vec![200, 404], Err(bad(None, None))),
            (vec![200, 401], Err(FileError::Gone(WRONG_PASSWORD.into()))),
            (vec![200, 403, 200, 200], Ok(())),
            (
                vec![200, 500, 200, 401],
                Err(FileError::Gone(WRONG_PASSWORD.into())),
            ),
            (vec![200, 500, 500], Err(FileError::Gone(STOPPED.into()))),
            (
                vec![200, quiet, quiet],
                Err(FileError::Gone(STOPPED.into())),
            ),
            // It went away while it was asked again: the image must not be given up.
            (
                vec![200, 500, 200, 500, quiet],
                Err(FileError::Gone(STOPPED.into())),
            ),
        ];
        for (answers, expected) in cases {
            let (all, next) = (answers.clone(), Arc::new(AtomicUsize::new(0)));
            let fake = Fake::new(move |uri, _| {
                let n = next.fetch_add(1, Ordering::SeqCst);
                match (all[n], uri) {
                    (200, "/") => hello(),
                    (200, _) => json(json!({"_attachments": {"index": {"data": "aGk="}}})),
                    (status, _) => StatusCode::from_u16(status).unwrap().into_response(),
                }
            });
            let stall = Duration::from_millis(500);
            let (inkdrop, _) = Inkdrop::connect_with(&fake.url, USER, PASSWORD, stall).unwrap();
            let got = inkdrop.file("file:a").map(|f| assert_eq!(f.bytes, b"hi"));
            assert_eq!(got, expected, "{answers:?}");
            assert_eq!(fake.seen().len(), answers.len(), "{answers:?}");
        }
    }

    /// Every failure at once, each at every step, with a server that sends back what it got.
    #[test]
    fn the_password_is_in_no_message() {
        let echo = |status: u16| {
            Fake::new(move |uri, _| {
                let body = format!("{uri} {PASSWORD} {}", SECRETS[0]);
                let status = StatusCode::from_u16(status).unwrap();
                (status, [(header::LOCATION, "/mia:hunter2@x")], body).into_response()
            })
        };
        let mut inkdrop = Fake::new(super::tests::inkdrop(vec![])).connect();
        for status in [200, 302, 400, 401, 403, 404, 407, 418, 500, 503] {
            let fake = echo(status);
            message(connect(&fake.url));
            inkdrop.base = fake.url.clone();
            message(inkdrop.read());
            match inkdrop.file("file:a").unwrap_err() {
                FileError::Bad { why, .. } => message::<()>(Err(why.unwrap_or_default().into())),
                FileError::Gone(m) => message::<()>(Err(m)),
            };
        }
        for address in [
            format!("http://mia:{PASSWORD}@localhost"),
            format!("http://localhost/{PASSWORD}"),
            closed(),
        ] {
            message(connect(&address));
        }
        // What the HTTP library would print, too.
        assert_eq!(format!("{:?}", inkdrop.authorization), "Sensitive");
    }
}
