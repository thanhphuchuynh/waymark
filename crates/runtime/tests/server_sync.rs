//! `ServerStore` against a real `waymark-server` on 127.0.0.1, two vaults syncing through it.
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::Path;
use std::result::Result;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use axum::response::IntoResponse;
use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi};
use tempfile::TempDir;
use tokio::sync::oneshot;
use waymark_core::crypto::{KDF_FLOOR, Key, VaultFile};
use waymark_core::*;
use waymark_runtime::{
    Listener, Options, Runtime, ServerClient, ServerStore, SetupRequest, Source, SyncStatus,
};
use waymark_server::config::Config;
use waymark_server::db::Db;

const USER: &str = "alice";
const PASSWORD: &str = "correct horse battery";
const NEW_PASSWORD: &str = "staple battery horse";

/// One account (one slow key derivation) for the whole suite; each test has its own server.
struct Account {
    vault: VaultFile,
    master: [u8; 32],
    auth_key: [u8; 32],
}

fn account() -> &'static Account {
    static ACCOUNT: OnceLock<Account> = OnceLock::new();
    ACCOUNT.get_or_init(|| {
        let (vault, master, _, auth_key) = VaultFile::create_account("correct horse battery");
        Account {
            vault,
            master: master.0,
            auth_key,
        }
    })
}

fn key() -> Key {
    Key(account().master)
}

/// The server in a thread with its own runtime, so a test can stop it and start it again.
struct Server {
    dir: TempDir,
    addr: Mutex<SocketAddr>,
    running: Mutex<Option<(oneshot::Sender<()>, JoinHandle<()>)>>,
    code: String,
    /// PUTs still accepted; after that the server answers 507 (disk full).
    puts_left: Arc<AtomicI64>,
    /// /setup commits, then the reply is lost (the client sees a 500).
    drop_setup_reply: Arc<AtomicBool>,
    /// The next /login answers 500 without signing in.
    fail_login: Arc<AtomicBool>,
    /// Like v0.1.0, it can't sign another device out without deleting its files.
    old: Arc<AtomicBool>,
    /// Image uploads (PUT blobs/…) wait this many ms first.
    slow_blobs: Arc<AtomicI64>,
    /// Image uploads begun and finished.
    blob_puts: Arc<(AtomicI64, AtomicI64)>,
    /// The next change-file upload (PUT blob/devices/…) waits this many ms first; and how
    /// many such uploads began.
    slow_change: Arc<(AtomicI64, AtomicI64)>,
}

impl Server {
    fn spawn() -> Server {
        let dir = tempfile::tempdir().unwrap();
        let code = Db::open(dir.path()).unwrap().add_user(USER).unwrap();
        let s = Server {
            dir,
            addr: Mutex::new("127.0.0.1:0".parse().unwrap()),
            running: Mutex::new(None),
            code,
            puts_left: Arc::new(AtomicI64::new(i64::MAX)),
            drop_setup_reply: Arc::new(AtomicBool::new(false)),
            fail_login: Arc::new(AtomicBool::new(false)),
            old: Arc::default(),
            slow_blobs: Arc::new(AtomicI64::new(0)),
            blob_puts: Arc::default(),
            slow_change: Arc::default(),
        };
        s.start();
        s
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr.lock().unwrap())
    }

    /// On the same port and data dir as before.
    fn start(&self) {
        let d = self.dir.path().to_str().unwrap().to_string();
        let cfg = Config::from_vars(|k| match k {
            "WAYMARK_DATA_DIR" => Some(d.clone()),
            "WAYMARK_BEHIND_PROXY" => Some("1".into()),
            _ => None,
        })
        .unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut addr = self.addr.lock().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind(*addr)).unwrap();
        *addr = listener.local_addr().unwrap();
        let (tx, rx) = oneshot::channel();
        let puts_left = self.puts_left.clone();
        let drop_setup = self.drop_setup_reply.clone();
        let fail_login = self.fail_login.clone();
        let old = self.old.clone();
        let (slow_blobs, blob_puts) = (self.slow_blobs.clone(), self.blob_puts.clone());
        let slow_change = self.slow_change.clone();
        let t = std::thread::spawn(move || {
            rt.block_on(async {
                let limit = axum::middleware::from_fn(
                    move |req: axum::extract::Request, next: axum::middleware::Next| {
                        let full = req.method() == axum::http::Method::PUT
                            && puts_left.fetch_sub(1, Ordering::SeqCst) <= 0;
                        let lose = req.uri().path() == "/v1/setup"
                            && drop_setup.swap(false, Ordering::SeqCst);
                        let refuse = req.uri().path() == "/v1/login"
                            && fail_login.swap(false, Ordering::SeqCst);
                        let unknown = req.uri().path().starts_with("/v1/devices/")
                            && req.uri().path().ends_with("/session")
                            && old.load(Ordering::SeqCst);
                        let image = req.method() == axum::http::Method::PUT
                            && req.uri().path().starts_with("/v1/blob/blobs/");
                        let (slow, puts) = (slow_blobs.load(Ordering::SeqCst), blob_puts.clone());
                        let change_wait = if req.method() == axum::http::Method::PUT
                            && req.uri().path().starts_with("/v1/blob/devices/")
                        {
                            slow_change.1.fetch_add(1, Ordering::SeqCst);
                            slow_change.0.swap(0, Ordering::SeqCst)
                        } else {
                            0
                        };
                        async move {
                            tokio::time::sleep(Duration::from_millis(change_wait as u64)).await;
                            if refuse {
                                return axum::http::StatusCode::INTERNAL_SERVER_ERROR
                                    .into_response();
                            }
                            if unknown {
                                return axum::http::StatusCode::NOT_FOUND.into_response();
                            }
                            if full {
                                return axum::http::StatusCode::INSUFFICIENT_STORAGE
                                    .into_response();
                            }
                            if image {
                                puts.0.fetch_add(1, Ordering::SeqCst);
                                tokio::time::sleep(Duration::from_millis(slow as u64)).await;
                            }
                            let res = next.run(req).await;
                            if image {
                                puts.1.fetch_add(1, Ordering::SeqCst);
                            }
                            if lose {
                                axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response()
                            } else {
                                res
                            }
                        }
                    },
                );
                let app = waymark_server::router(waymark_server::AppState::new(cfg).unwrap())
                    .layer(limit)
                    .into_make_service_with_connect_info::<SocketAddr>();
                tokio::select! {
                    r = axum::serve(listener, app) => r.unwrap(),
                    _ = rx => {}
                }
            });
            rt.shutdown_timeout(Duration::from_secs(1));
        });
        *self.running.lock().unwrap() = Some((tx, t));
    }

    fn stop(&self) {
        if let Some((tx, t)) = self.running.lock().unwrap().take() {
            let _ = tx.send(());
            t.join().unwrap();
        }
    }

    fn data(&self) -> &Path {
        self.dir.path()
    }

    /// The one user's files on disk.
    fn files(&self, dir: &str) -> Vec<String> {
        let users = self.data().join("users");
        let user = std::fs::read_dir(&users)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut names: Vec<String> = std::fs::read_dir(user.join(dir))
            .map(|r| {
                r.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.ends_with(".bin"))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn setup(&self, device: &str) -> ServerStore {
        let acc = account();
        let client = ServerClient::new(&self.url());
        let token = client
            .setup(&SetupRequest {
                user: USER.into(),
                code: self.code.clone(),
                salt: acc.vault.salt.clone(),
                kdf: acc.vault.kdf,
                auth_key: acc.auth_key,
                verifier: acc.vault.verifier.clone(),
                reset_proof: VaultFile::reset_proof_for(&key()),
                vault_json: serde_json::to_string(&acc.vault).unwrap(),
                device_name: "A".into(),
                sync_device_id: device.into(),
            })
            .unwrap();
        ServerStore::new(&self.url(), &token)
    }

    /// Same password, so the same `auth_key`: no second derivation.
    fn login(&self, device: &str) -> ServerStore {
        let token = ServerClient::new(&self.url())
            .login(USER, &account().auth_key, "B", device)
            .unwrap();
        ServerStore::new(&self.url(), &token)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A vault and its sync device id (the server's identity for it).
fn vault() -> (TempDir, Vault, String) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    let id = v.sync_device_id().unwrap();
    (d, v, id)
}

fn ins(at: usize, s: &str) -> Vec<TextChange> {
    vec![TextChange {
        from: at,
        to: at,
        insert: s.into(),
    }]
}

fn titles(v: &Vault) -> Vec<String> {
    let mut t: Vec<String> = v
        .list_notes(&NoteFilter::default())
        .unwrap()
        .into_iter()
        .map(|s| s.meta.title)
        .collect();
    t.sort();
    t
}

fn png(seed: u8) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend([seed; 64]);
    b
}

fn other(r: Result<impl std::fmt::Debug, StoreError>) -> String {
    match r {
        Err(StoreError::Other(m)) => m,
        r => panic!("expected Other, got {r:?}"),
    }
}

#[test]
fn two_vaults_sync_notes_through_the_server() {
    let s = Server::spawn();
    let acc = account();
    let (salt, kdf, _) = ServerClient::new(&s.url()).prelogin(USER).unwrap();
    assert_ne!(salt, acc.vault.salt, "before setup: a made-up salt");
    let ((_da, mut a, ida), (_db, mut b, idb)) = (vault(), vault());
    let (sa, sb) = (s.setup(&ida), s.login(&idb));
    let (salt, kdf2, _) = ServerClient::new(&s.url()).prelogin(USER).unwrap();
    assert_eq!(
        (salt, kdf2.m_kib, kdf2.t),
        (acc.vault.salt.clone(), kdf.m_kib, kdf.t)
    );
    assert_eq!(kdf2.m_kib, KDF_FLOOR.m_kib);
    let stored: VaultFile = serde_json::from_str(&sa.vault_json().unwrap()).unwrap();
    assert_eq!(stored.verifier, acc.vault.verifier);

    let k = key();
    let nb = a.create_notebook("Work", None).unwrap();
    let id = a.create_note(Some(&nb)).unwrap().id;
    a.set_title(&id, "Plan").unwrap();
    a.apply_edit(&id, &ins(0, "hello 😀")).unwrap();
    a.update_meta(
        &id,
        &MetaPatch {
            tags: Some(vec!["rust".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    let sent = a.sync(&sa, &k, "A").unwrap();
    assert_eq!(sent.sent, 1, "one change file per round");
    let got = b.sync(&sb, &k, "B").unwrap();
    assert!(got.received >= 1);
    assert_eq!(b.note(&id).unwrap().1, "hello 😀");
    assert_eq!(b.notebooks()[0].name, "Work");
    assert_eq!(b.tags()[0].name, "rust");
    assert_eq!(b.search("hello tag:rust book:work").unwrap().len(), 1);

    let mut ids = sa.devices().unwrap();
    ids.sort();
    let mut both = [ida.clone(), idb.clone()];
    both.sort();
    assert_eq!(ids, both);
    let signed_in = sa.signed_in_devices().unwrap();
    assert_eq!(signed_in.len(), 2);

    // Forgetting B signs it out and deletes its files.
    a.forget_device(&sa, &k, "A", &idb).unwrap();
    assert_eq!(sa.devices().unwrap(), [ida.as_str()]);
    assert_eq!(other(sb.list("blobs")), "signed out of the server");
    let bogus = ServerStore::new(&s.url(), &"00".repeat(32));
    assert!(matches!(
        bogus.read("vault.json"),
        Err(StoreError::Other(_))
    ));
    assert!(matches!(
        sa.read(&format!("devices/{ida}/000000000099.bin")),
        Err(StoreError::NotFound)
    ));
    sa.remove(&format!("devices/{ida}/000000000099.bin"))
        .expect("removing a missing file is Ok");
}

#[test]
fn audio_reaches_the_other_device() {
    let s = Server::spawn();
    let ((_da, mut a, ida), (_db, mut b, idb)) = (vault(), vault());
    let (sa, sb) = (s.setup(&ida), s.login(&idb));
    let k = key();
    // Larger than the image cap, so the download has to use the audio limit.
    let mut talk = b"\0\0\0\x20ftypM4A ".to_vec();
    talk.resize(MAX_IMAGE_BYTES + 1, 7);
    let (h, _) = a.add_media(&talk).unwrap();
    let id = a.create_note(None).unwrap().id;
    a.apply_edit(&id, &ins(0, &format!("![Talk](wm-audio://{h})")))
        .unwrap();
    a.sync(&sa, &k, "A").unwrap();
    b.sync(&sb, &k, "B").unwrap();
    let (bytes, mime) = b.media(&h).unwrap();
    assert!(bytes == talk, "same bytes");
    assert_eq!(mime, "audio/mp4");
}

#[test]
fn images_sync_through_the_server() {
    let s = Server::spawn();
    let ((_da, mut a, ida), (_db, mut b, idb)) = (vault(), vault());
    let (sa, sb) = (s.setup(&ida), s.login(&idb));
    let k = key();
    let h = a.add_image(&png(7)).unwrap();
    let id = a.create_note(None).unwrap().id;
    a.apply_edit(&id, &ins(0, &format!("![](wm-img://{h})")))
        .unwrap();
    a.sync(&sa, &k, "A").unwrap();
    assert_eq!(sa.list("blobs").unwrap().len(), 1);
    b.sync(&sb, &k, "B").unwrap();
    assert_eq!(b.image(&h).unwrap().0, png(7));

    // Over the cap: refused before anything is sent.
    let small = ServerStore::with_max_upload(&s.url(), "00", 10);
    let msg = other(small.write("blobs/x.bin", &[0; 11]));
    assert!(msg.contains("size limit"), "{msg}");
}

#[test]
fn new_device_bootstraps_from_snapshot_after_prune_on_server() {
    let s = Server::spawn();
    let (_da, mut a, ida) = vault();
    let sa = s.setup(&ida);
    let k = key();
    let rounds = |a: &mut Vault, n: usize| {
        for i in 0..n {
            let id = a.create_note(None).unwrap().id;
            a.set_title(&id, &format!("a{i:02}")).unwrap();
            a.sync(&sa, &k, "A").unwrap();
        }
    };
    rounds(&mut a, SNAPSHOT_EVERY as usize);
    assert_eq!(
        sa.list(&format!("devices/{ida}")).unwrap().len(),
        0,
        "alone: everything covered by the snapshot is pruned"
    );
    rounds(&mut a, 1);
    let (_db, mut b, idb) = vault();
    let sb = s.login(&idb);
    b.sync(&sb, &k, "B").unwrap();
    assert_eq!(titles(&b).len(), SNAPSHOT_EVERY as usize + 1);
}

/// Stops the server once the first write has landed: the rest of the round fails.
struct StopAfterFirstWrite<'a> {
    inner: &'a ServerStore,
    server: &'a Server,
    stopped: AtomicBool,
}

impl SyncStore for StopAfterFirstWrite<'_> {
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), StoreError> {
        self.inner.write(rel, bytes)?;
        if !self.stopped.swap(true, Ordering::SeqCst) {
            self.server.stop();
        }
        Ok(())
    }
    fn read(&self, rel: &str) -> Result<Vec<u8>, StoreError> {
        self.inner.read(rel)
    }
    fn remove(&self, rel: &str) -> Result<(), StoreError> {
        self.inner.remove(rel)
    }
    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError> {
        self.inner.list(dir)
    }
    fn devices(&self) -> Result<Vec<String>, StoreError> {
        self.inner.devices()
    }
    fn remove_device(&self, id: &str) -> Result<(), StoreError> {
        self.inner.remove_device(id)
    }
}

#[test]
fn server_dropping_mid_round_prunes_nothing_and_next_round_completes() {
    let s = Server::spawn();
    let ((_da, mut a, ida), (_db, mut b, idb)) = (vault(), vault());
    let (sa, sb) = (s.setup(&ida), s.login(&idb));
    let k = key();
    b.sync(&sb, &k, "B").unwrap(); // B's state: read nothing of A yet, so A keeps its files
    for i in 0..SNAPSHOT_EVERY {
        let id = a.create_note(None).unwrap().id;
        a.set_title(&id, &format!("a{i:02}")).unwrap();
        a.sync(&sa, &k, "A").unwrap();
    }
    b.sync(&sb, &k, "B").unwrap(); // B has read all 50: A's next round would prune them
    let lists = || {
        let l = |d: &str| sa.list(d).unwrap();
        (
            l(&format!("devices/{ida}")),
            l(&format!("devices/{idb}")),
            l("snapshots"),
        )
    };
    let before = lists();
    assert_eq!(
        before.0.len(),
        SNAPSHOT_EVERY as usize,
        "prunable files exist"
    );
    assert_eq!(before.2.len(), 1, "A's snapshot exists");

    let id = a.create_note(None).unwrap().id;
    a.set_title(&id, "Survivor").unwrap();
    let hook = StopAfterFirstWrite {
        inner: &sa,
        server: &s,
        stopped: AtomicBool::new(false),
    };
    assert!(
        a.sync(&hook, &k, "A").is_err(),
        "the server went away mid-round"
    );

    s.start();
    let mut expected = before.clone();
    expected.0.push(format!("{:012}.bin", SNAPSHOT_EVERY + 1)); // the one write that landed
    assert_eq!(lists(), expected, "the failed round pruned nothing");
    a.sync(&sa, &k, "A").unwrap();
    assert_eq!(
        sa.list(&format!("devices/{ida}")).unwrap(),
        [format!("{:012}.bin", SNAPSHOT_EVERY + 1)],
        "the completed round prunes what B has read"
    );
    b.sync(&sb, &k, "B").unwrap();
    assert!(titles(&b).contains(&"Survivor".to_string()));
    assert_eq!(titles(&b).len(), SNAPSHOT_EVERY as usize + 1);
}

/// The round is cut off after the files of `first` and before those of `cut`, as the iPhone does
/// when the app goes to the background.
struct CutBetween<'a> {
    inner: &'a ServerStore,
    first: &'a str,
    cut: &'a str,
}

impl SyncStore for CutBetween<'_> {
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), StoreError> {
        self.inner.write(rel, bytes)
    }
    fn read(&self, rel: &str) -> Result<Vec<u8>, StoreError> {
        match rel.contains(self.cut) {
            true => Err(StoreError::Other("cancelled".into())),
            false => self.inner.read(rel),
        }
    }
    fn remove(&self, rel: &str) -> Result<(), StoreError> {
        self.inner.remove(rel)
    }
    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError> {
        self.inner.list(dir)
    }
    fn devices(&self) -> Result<Vec<String>, StoreError> {
        let mut ids = self.inner.devices()?;
        ids.sort_by_key(|id| id != self.first);
        Ok(ids)
    }
    fn remove_device(&self, id: &str) -> Result<(), StoreError> {
        self.inner.remove_device(id)
    }
}

/// The Mac's change builds on the iPad's. The phone gets the Mac's, then iOS ends the app.
#[test]
fn a_round_cut_between_two_devices_files_loses_nothing() {
    for (locked, new) in [(false, false), (true, false), (false, true)] {
        let case = format!("locked: {locked}, first seen by the phone: {new}");
        let s = Server::spawn();
        let ((_dm, mut mac, idm), (_dp, mut pad, idp)) = (vault(), vault());
        let (d, mut phone, idh) = vault();
        let (sm, sp, sh) = (s.setup(&idm), s.login(&idp), s.login(&idh));
        let k = key();
        const PW: &str = "open sesame";
        mac.set_up_lock(PW, None, None).unwrap();
        let note = |v: &mut Vault| {
            let id = v.create_note(None).unwrap().id;
            v.set_title(&id, "Plans").unwrap();
            v.apply_edit(&id, &ins(0, "x")).unwrap();
            id
        };
        let mut id = note(&mut pad);
        for lock in [false, locked] {
            if lock {
                mac.lock_note(&id).unwrap();
            }
            for _ in 0..2 {
                pad.sync(&sp, &k, "iPad").unwrap();
                mac.sync(&sm, &k, "Mac").unwrap();
                phone.sync(&sh, &k, "iPhone").unwrap();
            }
        }
        for v in [&mut pad, &mut phone] {
            v.unlock(PW).unwrap();
        }
        if new {
            id = note(&mut pad);
        }
        pad.apply_edit(&id, &ins(0, "pad ")).unwrap();
        pad.create_notebook("from iPad", None).unwrap();
        pad.sync(&sp, &k, "iPad").unwrap();
        mac.sync(&sm, &k, "Mac").unwrap();
        mac.apply_edit(&id, &ins(0, "mac ")).unwrap();
        mac.create_notebook("from Mac", None).unwrap();
        mac.sync(&sm, &k, "Mac").unwrap();
        let cut = CutBetween {
            inner: &sh,
            first: &idm,
            cut: &idp,
        };
        assert!(phone.sync(&cut, &k, "iPhone").is_err());
        drop(phone);
        let mut phone = Vault::open(d.path()).unwrap();
        phone.unlock(PW).unwrap();
        phone.sync(&sh, &k, "iPhone").unwrap();
        assert_eq!(phone.note(&id).unwrap().1, "mac pad x", "{case}");
        assert_eq!(phone.notebooks().len(), 2, "{case}");
    }
}

#[test]
fn plain_http_to_a_remote_host_is_refused() {
    for url in [
        "http://example.com",
        "http://10.0.0.1:8080",
        "http://127.0.0.1.example.com",
        "http://localhost@example.com",
        "ftp://localhost",
    ] {
        let msg = other(ServerStore::new(url, "00").read("vault.json"));
        assert!(msg.contains("https"), "{url}: {msg}");
        let err = ServerClient::new(url).prelogin(USER).unwrap_err();
        assert!(err.contains("https"), "{url}: {err}");
    }
}

// ---- The runtime's server target ----

struct Quiet;
impl Listener for Quiet {
    fn note_changed(&self, _: &str, _: Source) {}
    fn notes_changed(&self) {}
    fn sync_status_changed(&self, _: &SyncStatus) {}
}

/// A device: its own data dir, never the keychain.
fn device() -> (TempDir, Arc<Runtime>) {
    device_with(Options::default())
}

fn device_with(opts: Options) -> (TempDir, Arc<Runtime>) {
    let d = tempfile::tempdir().unwrap();
    let opts = Options {
        keychain_service: None,
        lock_wait: Duration::from_millis(200),
        ..opts
    };
    let rt = Arc::new(Runtime::open(d.path(), opts, Arc::new(Quiet)).unwrap());
    (d, rt)
}

/// In place of the person's keychain, for this whole test run: secrets by service and account.
/// The service "broken" keeps nothing, like a computer without a keychain.
static SECRETS: Mutex<BTreeMap<(String, String), Vec<u8>>> = Mutex::new(BTreeMap::new());
/// Services whose secrets can't be read just now: a locked keyring, or the person said Deny.
static LOCKED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

struct FakeKeychain;
struct FakeSecret(String, String);

impl CredentialBuilderApi for FakeKeychain {
    fn build(
        &self,
        _: Option<&str>,
        service: &str,
        user: &str,
    ) -> keyring::Result<Box<Credential>> {
        Ok(Box::new(FakeSecret(service.into(), user.into())))
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl FakeSecret {
    fn at(&self) -> (String, String) {
        (self.0.clone(), self.1.clone())
    }
}

impl CredentialApi for FakeSecret {
    fn set_secret(&self, secret: &[u8]) -> keyring::Result<()> {
        if self.0 == "broken" {
            return Err(keyring::Error::NoStorageAccess("no keychain".into()));
        }
        SECRETS.lock().unwrap().insert(self.at(), secret.into());
        Ok(())
    }
    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        if LOCKED.lock().unwrap().contains(&self.0) {
            return Err(keyring::Error::NoStorageAccess("locked".into()));
        }
        let secrets = SECRETS.lock().unwrap();
        secrets
            .get(&self.at())
            .cloned()
            .ok_or(keyring::Error::NoEntry)
    }
    fn delete_credential(&self) -> keyring::Result<()> {
        let gone = SECRETS.lock().unwrap().remove(&self.at());
        gone.map(drop).ok_or(keyring::Error::NoEntry)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Opens the device in `dir`, also again after it was dropped. `service` is one in the fake
/// keychain, which is in place before anything asks for a secret.
fn device_at(dir: &Path, service: &str) -> Arc<Runtime> {
    static FAKE: std::sync::Once = std::sync::Once::new();
    FAKE.call_once(|| keyring::set_default_credential_builder(Box::new(FakeKeychain)));
    let opts = Options {
        keychain_service: Some(service.into()),
        lock_wait: Duration::from_secs(5),
        ..Options::default()
    };
    Arc::new(Runtime::open(dir, opts, Arc::new(Quiet)).unwrap())
}

/// What the fake keychain holds for `service`.
fn secrets(service: &str) -> Vec<String> {
    let all = SECRETS.lock().unwrap();
    all.iter()
        .filter(|((s, _), _)| s == service)
        .map(|((_, user), _)| user.clone())
        .collect()
}

/// The key the start would show, with its account.
fn unsaved(rt: &Runtime) -> Option<(String, String, String)> {
    rt.unsaved_recovery_key().map(|k| (k.key, k.server, k.user))
}

/// Whether a file under `dir` has `text` in it.
fn on_disk(dir: &Path, text: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|e| {
        let p = e.path();
        match p.is_dir() {
            true => on_disk(&p, text),
            false => {
                std::fs::read(&p).is_ok_and(|b| b.windows(text.len()).any(|w| w == text.as_bytes()))
            }
        }
    })
}

fn note(rt: &Runtime, notebook: Option<&str>, title: &str) -> String {
    let v = rt.vault();
    let mut v = v.lock().unwrap();
    let id = v.create_note(notebook).unwrap().id;
    v.set_title(&id, title).unwrap();
    id
}

fn rt_titles(rt: &Runtime) -> Vec<String> {
    titles(&rt.vault().lock().unwrap())
}

fn folder_files(folder: &Path, dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder.join(dir))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".bin"))
        .collect();
    names.sort();
    names
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

#[test]
fn folder_device_moves_to_server_and_second_device_follows() {
    let s = Server::spawn();
    let f = tempfile::tempdir().unwrap();
    let folder = f.path().to_str().unwrap();
    let ((_da, a), (_db, b)) = (device(), device());
    let nb = a
        .vault()
        .lock()
        .unwrap()
        .create_notebook("Work", None)
        .unwrap();
    note(&a, Some(&nb), "from A");
    a.sync_setup(folder, "folder passphrase").unwrap();
    b.sync_unlock(folder, "folder passphrase").unwrap();
    note(&b, None, "from B");
    b.sync_now().unwrap();
    a.sync_now().unwrap();
    let vault_json = std::fs::read(f.path().join("vault.json")).unwrap();

    assert_eq!(
        a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code)),
        Ok(None),
        "moving keeps the folder's recovery key"
    );
    let st = a.sync_status();
    assert_eq!(
        (st.server, st.user, st.folder),
        (Some(s.url()), Some(USER.into()), None)
    );
    assert_eq!(b.server_sign_in(&s.url(), USER, PASSWORD, None), Ok(None));
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    let idb = b.vault().lock().unwrap().sync_device_id().unwrap();
    let snaps = s.files("snapshots");
    for id in [&ida, &idb] {
        assert!(
            snaps.iter().any(|n| n.starts_with(id.as_str())),
            "moved as itself"
        );
    }

    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert_eq!(rt_titles(&c), ["from A", "from B"]);
    assert_eq!(c.vault().lock().unwrap().notebooks()[0].name, "Work");
    note(&b, None, "after the move");
    b.sync_now().unwrap();
    c.sync_now().unwrap();
    assert!(rt_titles(&c).contains(&"after the move".to_string()));

    let devices = c.server_devices().unwrap();
    assert_eq!(devices.len(), 3);
    assert_eq!(devices.iter().filter(|d| d.this_device).count(), 1);

    assert_eq!(
        std::fs::read(f.path().join("vault.json")).unwrap(),
        vault_json,
        "the folder is left as it was"
    );
    assert!(!folder_files(f.path(), &format!("devices/{ida}")).is_empty());
}

#[test]
fn fresh_device_creates_account_and_gets_a_recovery_key() {
    let s = Server::spawn();
    let (_da, a) = device();
    note(&a, None, "first");
    let recovery = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .expect("a new account shows its recovery key");
    assert!(recovery.len() > 20);
    a.sync_now().unwrap();
    // The server's vault.json vouches for it as a lock recovery key.
    assert_eq!(
        a.set_up_lock("password1", None, Some("not a key"))
            .unwrap_err()
            .to_string(),
        "invalid: That recovery key doesn't open this vault"
    );
    assert_eq!(
        a.set_up_lock("password1", None, Some(&recovery)).unwrap(),
        None
    );
    assert_eq!(a.lock_blockers(), Ok(vec![]));
    s.stop();
    assert_eq!(a.lock_blockers(), Err("Can't reach the sync server".into()));
    s.start();
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert_eq!(rt_titles(&c), ["first"]);
}

#[test]
fn wrong_password_and_short_password_messages() {
    let s = Server::spawn();
    let (_da, a) = device();
    assert_eq!(
        a.server_sign_in(&s.url(), USER, "too short", Some(&s.code)),
        Err("use a password of at least 12 characters".into())
    );
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    assert_eq!(
        a.server_change_password(PASSWORD, "too short", false),
        Err("use a password of at least 12 characters".into())
    );
    assert_eq!(
        a.server_change_password("not the password", NEW_PASSWORD, false),
        Err("the current password is wrong".into())
    );
    let (_db, b) = device();
    assert_eq!(
        b.server_sign_in(&s.url(), USER, "not the password", None),
        Err("wrong username or password".into())
    );
    assert_eq!(b.sync_status().server, None, "nothing switched");
}

#[test]
fn server_sending_weak_params_is_refused() {
    let s = Server::spawn();
    let (_da, a) = device();
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    rusqlite::Connection::open(s.data().join("waymark.db"))
        .unwrap()
        .execute(
            "UPDATE users SET kdf_json = '{\"m_kib\":1024,\"t\":3,\"p\":1}'",
            [],
        )
        .unwrap();
    let (_db, b) = device();
    let e = b
        .server_sign_in(&s.url(), USER, PASSWORD, None)
        .unwrap_err();
    assert!(e.contains("key settings"), "{e}");
}

#[test]
fn rolled_back_vault_json_is_refused() {
    let s = Server::spawn();
    let (_da, a) = device();
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    let backup = tempfile::tempdir().unwrap();
    s.stop();
    copy_dir(s.data(), backup.path());
    s.start();
    a.server_change_password(PASSWORD, NEW_PASSWORD, false)
        .unwrap();
    // The server goes back to before the change: old vault.json, old password accepted.
    s.stop();
    std::fs::remove_dir_all(s.data().join("users")).unwrap();
    copy_dir(backup.path(), s.data());
    s.start();
    let e = a
        .server_sign_in(&s.url(), USER, PASSWORD, None)
        .unwrap_err();
    assert!(e.contains("older"), "{e}");
    let (_db, b) = device();
    b.server_sign_in(&s.url(), USER, PASSWORD, None)
        .expect("a device that never saw the newer one can't tell");
}

#[test]
fn local_notes_merge_into_an_existing_account() {
    let s = Server::spawn();
    let (_da, a) = device();
    let work = a
        .vault()
        .lock()
        .unwrap()
        .create_notebook("work", None)
        .unwrap();
    note(&a, Some(&work), "account note");
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    a.sync_now().unwrap();
    let (_dd, d) = device();
    let local = d
        .vault()
        .lock()
        .unwrap()
        .create_notebook("Work", None)
        .unwrap();
    note(&d, Some(&local), "local note");
    d.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    a.sync_now().unwrap();
    for rt in [&a, &d] {
        let v = rt.vault();
        let v = v.lock().unwrap();
        let books = v.notebooks();
        assert_eq!(books.len(), 1, "one notebook");
        assert_eq!(books[0].id, work, "the older one stays");
        let f = NoteFilter {
            notebook_id: Some(work.clone()),
            ..Default::default()
        };
        assert_eq!(v.list_notes(&f).unwrap().len(), 2, "both notes");
    }
}

/// A device syncing by folder: 5 change files, one with an image.
fn folder_device() -> (TempDir, TempDir, Arc<Runtime>, String) {
    let f = tempfile::tempdir().unwrap();
    let (d, a) = device();
    a.sync_setup(f.path().to_str().unwrap(), "folder passphrase")
        .unwrap();
    for i in 0..4 {
        note(&a, None, &format!("n{i}"));
        a.sync_now().unwrap();
    }
    let h = a.vault().lock().unwrap().add_image(&png(3)).unwrap();
    let id = note(&a, None, "with image");
    a.vault()
        .lock()
        .unwrap()
        .apply_edit(&id, &ins(0, &format!("![](wm-img://{h})")))
        .unwrap();
    a.sync_now().unwrap();
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    assert_eq!(folder_files(f.path(), &format!("devices/{ida}")).len(), 5);
    (f, d, a, ida)
}

/// A change that waits for a note's lock key goes in as soon as that is held: also before the first
/// round, as the vault has the sync key from the start.
#[test]
fn the_vault_has_the_sync_key_before_the_first_round() {
    let (f, d) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let folder = f.path().to_str().unwrap();
    let mac = device_at(d.path(), "before the first round");
    mac.sync_setup(folder, "folder passphrase").unwrap();
    let id = note(&mac, None, "Plans");
    mac.sync_now().unwrap();
    let (_p, pad) = device();
    pad.sync_unlock(folder, "folder passphrase").unwrap();
    pad.sync_now().unwrap();
    {
        let v = mac.vault();
        let mut v = v.lock().unwrap();
        v.set_up_lock(PASSWORD, None, None).unwrap();
        v.lock_note(&id).unwrap();
        v.lock_now().unwrap();
    }
    let pads = pad.vault();
    pads.lock()
        .unwrap()
        .apply_edit(&id, &ins(0, "late"))
        .unwrap();
    pad.sync_now().unwrap();
    mac.sync_now().unwrap();
    drop(mac);
    let mac = device_at(d.path(), "before the first round");
    let v = mac.vault();
    let mut v = v.lock().unwrap();
    v.unlock(PASSWORD).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "late");
}

#[test]
fn interrupted_move_resumes_without_duplicates() {
    let counts = |s: &Server, ida: &str| {
        (
            s.files(&format!("devices/{ida}")).len(),
            s.files("blobs").len(),
            s.files("snapshots").len(),
        )
    };
    let clean = Server::spawn();
    let (_f, _d, a, ida) = folder_device();
    a.server_sign_in(&clean.url(), USER, PASSWORD, Some(&clean.code))
        .unwrap();
    let expected = counts(&clean, &ida);
    assert_eq!((expected.1, expected.2), (1, 1));

    let s = Server::spawn();
    let (f, _d, a, ida) = folder_device();
    s.puts_left.store(3, Ordering::SeqCst);
    assert!(
        a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
            .is_err()
    );
    assert_eq!(
        a.sync_status().folder.as_deref(),
        f.path().to_str(),
        "still on the folder"
    );
    assert_eq!(
        s.files(&format!("devices/{ida}")).len(),
        3,
        "cut off mid-move"
    );
    s.puts_left.store(i64::MAX, Ordering::SeqCst);
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    assert_eq!(counts(&s, &ida), expected, "the same files as a clean move");
}

#[test]
fn event_listener_reconnects_after_server_restart() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    a.start();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert_eq!(a.server_events_started(), 1);
    s.stop();
    std::thread::sleep(Duration::from_millis(300));
    s.start();
    note(&b, None, "pushed");
    b.sync_now().unwrap();
    let start = std::time::Instant::now();
    while !rt_titles(&a).contains(&"pushed".to_string()) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "B's change didn't reach A"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        a.server_events_started(),
        1,
        "reconnected on the same thread"
    );
}

#[test]
fn forgot_password_reset_with_recovery_key_and_admin_code() {
    let s = Server::spawn();
    let (_da, a) = device();
    note(&a, None, "kept");
    let recovery = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .unwrap();
    a.sync_now().unwrap();
    // A device that never signed in: only the recovery key and the admin's code.
    let (_dc, c) = device();
    assert!(
        c.server_reset_password(&s.url(), USER, &recovery, NEW_PASSWORD, None)
            .is_err(),
        "no token and no code: no second proof"
    );
    let code = Db::open(s.data()).unwrap().reset_login(USER).unwrap();
    assert_eq!(
        c.server_reset_password(&s.url(), USER, "AAAA-BBBB", NEW_PASSWORD, Some(&code)),
        Err("wrong recovery key".into())
    );
    c.server_reset_password(&s.url(), USER, &recovery, NEW_PASSWORD, Some(&code))
        .unwrap();
    assert!(c.server_sign_in(&s.url(), USER, PASSWORD, None).is_err());
    c.server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap();
    assert_eq!(rt_titles(&c), ["kept"]);
    note(&c, None, "after reset");
    c.sync_now().unwrap();
    a.sync_now().unwrap();
    assert!(
        rt_titles(&a).contains(&"after reset".to_string()),
        "A kept syncing"
    );
}

#[test]
fn a_revoked_device_resets_with_the_admin_code() {
    let s = Server::spawn();
    let (_da, a) = device();
    let recovery = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .unwrap();
    let db = Db::open(s.data()).unwrap();
    db.revoke_devices(USER).unwrap();
    assert!(a.sync_now().is_err(), "the token is dead");
    let code = db.reset_login(USER).unwrap();
    a.server_reset_password(&s.url(), USER, &recovery, NEW_PASSWORD, Some(&code))
        .unwrap();
    a.server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap();
    a.sync_now().unwrap();
}

#[test]
fn lost_setup_reply_still_returns_the_recovery_key() {
    let s = Server::spawn();
    let (_da, a) = device();
    note(&a, None, "mine");
    s.drop_setup_reply.store(true, Ordering::SeqCst);
    let recovery = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .expect("the account was made with this device's recovery key");
    a.sync_now().unwrap();
    a.server_reset_password(&s.url(), USER, &recovery, NEW_PASSWORD, None)
        .expect("the key opens the account (signed in: the token is the second proof)");
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap();
    assert_eq!(rt_titles(&c), ["mine"]);
}

#[test]
fn lost_setup_reply_and_a_failing_round_still_return_the_recovery_key() {
    let s = Server::spawn();
    let (_da, a) = device();
    note(&a, None, "mine");
    s.drop_setup_reply.store(true, Ordering::SeqCst);
    s.puts_left.store(0, Ordering::SeqCst); // the flaky network goes on: every upload fails
    let recovery = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .expect("the account exists with this device's recovery key");
    a.sync_tick();
    assert!(a.sync_status().error.is_some(), "the failed round is shown");
    s.puts_left.store(i64::MAX, Ordering::SeqCst);
    let code = Db::open(s.data()).unwrap().reset_login(USER).unwrap();
    let (_dc, c) = device();
    c.server_reset_password(&s.url(), USER, &recovery, NEW_PASSWORD, Some(&code))
        .unwrap();
    c.server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap();
}

#[test]
fn failed_sign_in_to_another_account_leaves_the_current_one_syncing() {
    let s = Server::spawn();
    let bob_code = Db::open(s.data()).unwrap().add_user("bob").unwrap();
    let carol_code = Db::open(s.data()).unwrap().add_user("carol").unwrap();
    let ((_da, a), (_db, b), (_dd, d)) = (device(), device(), device());
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    d.server_sign_in(&s.url(), "bob", PASSWORD, Some(&bob_code))
        .unwrap();
    note(&a, None, "before");
    a.sync_now().unwrap();
    let id = a.vault().lock().unwrap().sync_device_id().unwrap();

    assert!(
        a.server_sign_in(&s.url(), "bob", "not the password", None)
            .is_err()
    );
    let wrong_code = format!("{carol_code}X");
    assert!(
        a.server_sign_in(&s.url(), "carol", PASSWORD, Some(&wrong_code))
            .is_err()
    );
    assert_eq!(a.vault().lock().unwrap().sync_device_id().unwrap(), id);
    assert_eq!(a.sync_status().user.as_deref(), Some(USER));
    note(&a, None, "after");
    a.sync_now().expect("still syncing with alice's account");
    b.sync_now().unwrap();
    assert_eq!(rt_titles(&b), ["after", "before"]);
}

#[test]
fn change_password_keeps_other_devices_syncing() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    a.server_change_password(PASSWORD, NEW_PASSWORD, false)
        .unwrap();
    note(&b, None, "after change");
    b.sync_now().unwrap();
    a.sync_now().unwrap();
    assert_eq!(rt_titles(&a), ["after change"]);
    let (_dc, c) = device();
    assert!(c.server_sign_in(&s.url(), USER, PASSWORD, None).is_err());
    c.server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap();
    assert_eq!(rt_titles(&c), ["after change"]);
}

#[test]
fn a_username_typed_with_capitals_signs_in_to_the_lowercase_account() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    a.server_sign_in(&s.url(), " Alice ", PASSWORD, Some(&s.code))
        .expect("setup with capitals");
    assert_eq!(a.sync_status().user.as_deref(), Some(USER));
    b.server_sign_in(&s.url(), "ALICE", PASSWORD, None)
        .expect("sign-in with capitals");
    assert_eq!(b.sync_status().user.as_deref(), Some(USER));
}

#[test]
fn revoking_every_device_keeps_their_sync_history() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    note(&a, None, "one");
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    note(&a, None, "two");
    a.sync_now().unwrap(); // B hasn't read this one
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    Db::open(s.data()).unwrap().revoke_devices(USER).unwrap();
    assert!(a.sync_now().is_err(), "signed out");
    assert!(
        !s.files(&format!("devices/{ida}")).is_empty(),
        "only the tokens go"
    );
    a.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    note(&a, None, "three");
    a.sync_now().unwrap();
    b.sync_now().unwrap();
    assert_eq!(rt_titles(&b), ["one", "three", "two"]);
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert_eq!(rt_titles(&c), ["one", "three", "two"]);
}

#[test]
fn revoking_a_device_keeps_its_notes_for_new_devices() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    note(&a, None, "from A");
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    note(&a, None, "late");
    a.sync_now().unwrap(); // B hasn't read this one
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    b.server_revoke_device(&ida).unwrap();
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert_eq!(rt_titles(&c), ["from A", "late"], "A never comes back");
}

/// A wrote its last note while C was off. B signs A out.
#[test]
fn signing_a_device_out_keeps_its_last_notes_for_the_others() {
    let s = Server::spawn();
    let ((_da, a), (_db, b), (_dc, c)) = (device(), device(), device());
    note(&a, None, "from A");
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    b.sync_now().unwrap();
    note(&a, None, "late");
    a.sync_now().unwrap();
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    b.server_revoke_device(&ida).unwrap();
    c.sync_now().unwrap();
    assert_eq!(rt_titles(&c), ["from A", "late"]);
}

/// The server has no space for B's snapshot. A may be stolen: it is signed out all the same, but
/// what it wrote stays until B got it out.
#[test]
fn a_device_is_signed_out_even_if_its_notes_cannot_be_kept_yet() {
    let s = Server::spawn();
    let ((_da, a), (_db, b), (_dc, c)) = (device(), device(), device());
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    note(&a, None, "late");
    a.sync_now().unwrap();
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    s.puts_left.store(0, Ordering::SeqCst);
    let error = b.server_revoke_device(&ida).unwrap_err();
    assert!(
        error.starts_with("The device is signed out. Its files stay on the server for now: ")
            && error.ends_with("the server is out of space"),
        "{error}"
    );
    assert!(a.sync_now().unwrap_err().contains("signed out"));
    let listed = |b: &Runtime| b.server_devices().unwrap().iter().any(|d| d.id == ida);
    assert!(listed(&b), "so that it can be tried again");
    s.puts_left.store(i64::MAX, Ordering::SeqCst);
    b.server_revoke_device(&ida).unwrap();
    assert!(!listed(&b));
    assert!(s.files(&format!("devices/{ida}")).is_empty());
    c.sync_now().unwrap();
    assert_eq!(rt_titles(&c), ["late"]);
}

#[test]
fn an_older_server_signs_a_device_out_once_its_notes_are_kept() {
    let s = Server::spawn();
    s.old.store(true, Ordering::SeqCst);
    let ((_da, a), (_db, b)) = (device(), device());
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    note(&a, None, "late");
    a.sync_now().unwrap();
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    s.puts_left.store(0, Ordering::SeqCst);
    let error = b.server_revoke_device(&ida).unwrap_err();
    assert!(!error.contains("signed out"), "{error}");
    s.puts_left.store(i64::MAX, Ordering::SeqCst);
    a.sync_now().expect("nothing changed for it");
    b.server_revoke_device(&ida).unwrap();
    assert!(a.sync_now().unwrap_err().contains("signed out"));
    assert_eq!(rt_titles(&b), ["late"]);
}

#[test]
fn a_revoked_device_signing_in_again_republishes_its_notes() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    note(&a, None, "one");
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    note(&a, None, "two");
    a.sync_now().unwrap(); // B hasn't read this one
    let ida = a.vault().lock().unwrap().sync_device_id().unwrap();
    // Revoked by a client that doesn't snapshot first: A's files and snapshot are gone.
    let client = ServerClient::new(&s.url());
    let (salt, kdf, _) = client.prelogin(USER).unwrap();
    let keys = waymark_core::crypto::AccountKeys::derive(PASSWORD, &salt, kdf).unwrap();
    let token = client
        .login(USER, &keys.auth_key, "raw", "raw-client")
        .unwrap();
    ServerStore::new(&s.url(), &token).revoke(&ida).unwrap();
    a.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    note(&a, None, "three");
    a.sync_now().unwrap();
    b.sync_now().unwrap();
    assert_eq!(rt_titles(&b), ["one", "three", "two"]);
}

#[test]
fn lost_setup_reply_and_a_failed_sign_in_keep_the_recovery_key_for_a_retry() {
    let s = Server::spawn();
    let (_da, a) = device();
    note(&a, None, "mine");
    s.drop_setup_reply.store(true, Ordering::SeqCst);
    s.fail_login.store(true, Ordering::SeqCst);
    assert!(
        a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
            .is_err(),
        "the account exists, but this device couldn't sign in"
    );
    let recovery = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .expect("the retry returns the account's recovery key");
    a.sync_now().unwrap();
    a.server_reset_password(&s.url(), USER, &recovery, NEW_PASSWORD, None)
        .expect("the key opens the account");
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap();
    assert_eq!(rt_titles(&c), ["mine"]);
}

/// A note with an image in it.
fn image_note(rt: &Runtime, title: &str) {
    let h = rt.vault().lock().unwrap().add_image(&png(5)).unwrap();
    let id = note(rt, None, title);
    let text = ins(0, &format!("![](wm-img://{h})"));
    let v = rt.vault();
    v.lock().unwrap().apply_edit(&id, &text).unwrap();
}

/// The first round moves every image: the key, shown only once, is there before it.
#[test]
fn the_recovery_key_does_not_wait_for_the_first_round() {
    for lost_reply in [false, true] {
        let s = Server::spawn();
        let (_da, a) = device();
        image_note(&a, "mine");
        s.drop_setup_reply.store(lost_reply, Ordering::SeqCst);
        a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
            .unwrap()
            .expect("a new account shows its recovery key");
        let sent = |s: &Server| s.blob_puts.1.load(Ordering::SeqCst);
        assert_eq!((sent(&s), a.sync_status().last_sync), (0, None));
        assert_eq!(a.sync_status().server, Some(s.url()));
        a.sync_tick(); // due at once
        assert_eq!((sent(&s), a.sync_status().error), (1, None));
    }
}

/// /setup landed, but neither its reply nor the sign-in after it came through. Whatever is
/// typed next, the sign-in that works brings the key.
#[test]
fn a_new_accounts_key_survives_a_mistyped_password_and_a_retry_without_the_code() {
    let s = Server::spawn();
    let (_da, a) = device();
    note(&a, None, "mine");
    s.drop_setup_reply.store(true, Ordering::SeqCst);
    s.fail_login.store(true, Ordering::SeqCst);
    let code = Some(s.code.as_str());
    let sign_in = |password, code| a.server_sign_in(&s.url(), USER, password, code);
    assert!(sign_in(PASSWORD, code).is_err());
    assert!(sign_in(NEW_PASSWORD, code).is_err(), "not the password set");
    let recovery = sign_in(PASSWORD, None)
        .unwrap()
        .expect("the account was made here, and its key never shown");
    a.server_reset_password(&s.url(), USER, &recovery, NEW_PASSWORD, None)
        .expect("the key opens the account");
    assert_eq!(
        sign_in(NEW_PASSWORD, None),
        Ok(Some(recovery.clone())),
        "nobody said it is saved"
    );
    a.recovery_key_saved(&recovery);
    assert_eq!(sign_in(NEW_PASSWORD, None), Ok(None));
}

const MAY_COME: &str =
    "If the account was made all the same, its recovery key comes with your next sign-in";

/// /setup made the account, but neither its answer nor the sign-in right after came through.
fn lose_the_answer(s: &Server, a: &Runtime) -> String {
    s.drop_setup_reply.store(true, Ordering::SeqCst);
    s.fail_login.store(true, Ordering::SeqCst);
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap_err()
}

/// The key waits in the keychain, through restarts, until the person says they saved it.
#[test]
fn a_recovery_key_nobody_saw_comes_after_a_restart() {
    let (s, d) = (Server::spawn(), tempfile::tempdir().unwrap());
    let open = || device_at(d.path(), "restart");
    let a = open();
    note(&a, None, "mine");
    let e = lose_the_answer(&s, &a);
    assert_eq!(e, format!("the server answered 500. {MAY_COME}."));
    assert!(!a.recovery_key_at_risk(), "quitting loses nothing");
    assert_eq!(unsaved(&a), None, "not sure yet that it is one");

    drop(a);
    let a = open();
    let sign_in = |password| a.server_sign_in(&s.url(), USER, password, None);
    assert_eq!(
        sign_in(NEW_PASSWORD),
        Err(format!("wrong username or password. {MAY_COME}."))
    );
    let key = sign_in(PASSWORD)
        .unwrap()
        .expect("the account was made here, and its key never shown");
    let shown = Some((key.clone(), s.url(), USER.to_string()));

    // Shown, but Waymark ended before the person said they saved it.
    drop(a);
    let a = open();
    assert_eq!(a.sync_status().server, Some(s.url()));
    assert_eq!(unsaved(&a), shown);
    a.recovery_key_saved("ANOTHER-KEY");
    assert_eq!(unsaved(&a), shown);
    assert!(!on_disk(d.path(), &key), "never in a file");

    a.recovery_key_saved(&key);
    assert_eq!(unsaved(&a), None);
    assert_eq!(secrets("restart"), [format!("{}|{USER}", s.url())]); // the sync key
    drop(a);
    let a = open();
    assert_eq!(unsaved(&a), None);
    a.server_reset_password(&s.url(), USER, &key, NEW_PASSWORD, None)
        .expect("the key opens the account");
}

/// A new account's key is in the keychain before it is on the screen.
#[test]
fn a_new_accounts_key_waits_until_it_is_saved() {
    let (s, d) = (Server::spawn(), tempfile::tempdir().unwrap());
    let a = device_at(d.path(), "new");
    let key = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .unwrap();
    drop(a);
    let a = device_at(d.path(), "new");
    assert_eq!(unsaved(&a).unwrap().0, key);
    a.recovery_key_saved(&key);
    assert_eq!(unsaved(&a), None);
}

/// Without a keychain, or with one that fails, the key is only in this run: the person is told,
/// and quitting has to ask.
#[test]
fn without_a_keychain_an_unseen_key_is_at_risk() {
    let (d, (_plain, a)) = (tempfile::tempdir().unwrap(), device());
    for a in [a, device_at(d.path(), "broken")] {
        let s = Server::spawn();
        assert!(!a.recovery_key_at_risk());
        let e = lose_the_answer(&s, &a);
        assert!(
            e.ends_with(&format!("{MAY_COME}, but only while Waymark stays open.")),
            "{e}"
        );
        assert!(a.recovery_key_at_risk());
        let sign_in = |password| a.server_sign_in(&s.url(), USER, password, None);
        let e = sign_in(NEW_PASSWORD).unwrap_err();
        assert!(e.starts_with("wrong username or password. If the"), "{e}");
        assert!(a.recovery_key_at_risk());
        let key = sign_in(PASSWORD).unwrap().expect("its key");
        assert!(a.recovery_key_at_risk(), "nobody said it is saved");
        a.recovery_key_saved(&key);
        assert!(!a.recovery_key_at_risk());
    }
}

/// The server said no, or the address can't be one: no account, so no word about a key.
#[test]
fn a_refused_setup_code_leaves_no_key_waiting() {
    let (s, d) = (Server::spawn(), tempfile::tempdir().unwrap());
    let (_plain, a) = device();
    for a in [a, device_at(d.path(), "refused")] {
        let nowhere = "notes.example".to_string();
        for (url, code) in [(s.url(), "WRONG-CODE"), (nowhere, s.code.as_str())] {
            let e = a
                .server_sign_in(&url, USER, PASSWORD, Some(code))
                .unwrap_err();
            assert!(!e.contains("recovery key"), "{e}");
            assert!(!a.recovery_key_at_risk());
        }
    }
    assert!(secrets("refused").is_empty());
}

/// Where nobody answers, nothing was sent: no account, so no word about a key.
#[test]
fn an_address_that_does_not_answer_leaves_no_key_waiting() {
    let s = Server::spawn();
    let (_da, a) = device();
    let no_tls = s.url().replace("http://", "https://");
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    for url in [no_tls, closed] {
        let e = a
            .server_sign_in(&url, USER, PASSWORD, Some(&s.code))
            .unwrap_err();
        assert!(e.starts_with("can't reach the server"), "{e}");
        assert!(!e.contains("recovery key"), "{e}");
        assert!(!a.recovery_key_at_risk());
    }
}

/// The second try reads as if the set-up had failed: its code is used up. The key still waits.
#[test]
fn every_failure_says_that_a_key_still_waits() {
    let s = Server::spawn();
    let (_da, a) = device();
    lose_the_answer(&s, &a);
    s.fail_login.store(true, Ordering::SeqCst);
    let e = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap_err();
    assert_eq!(
        e,
        format!("wrong username or password. {MAY_COME}, but only while Waymark stays open.")
    );
    a.server_sign_in(&s.url(), USER, PASSWORD, None)
        .unwrap()
        .expect("the key of the first try");
}

/// The keychain refuses to be read for one run. The sign-in in it can't bring the key, but
/// doesn't write over it either: the next start shows it.
#[test]
fn a_keychain_that_is_locked_for_a_while_loses_no_key() {
    for (service, again_with_code) in [("locked", false), ("locked, with the code", true)] {
        let (s, d) = (Server::spawn(), tempfile::tempdir().unwrap());
        let a = device_at(d.path(), service);
        lose_the_answer(&s, &a);
        drop(a);

        LOCKED.lock().unwrap().insert(service.into());
        let a = device_at(d.path(), service);
        let code = again_with_code.then_some(s.code.as_str());
        assert_eq!(a.server_sign_in(&s.url(), USER, PASSWORD, code), Ok(None));
        drop(a);

        LOCKED.lock().unwrap().remove(service);
        let a = device_at(d.path(), service);
        let (key, server, _) = unsaved(&a).expect("this account's key, nobody saw it");
        assert_eq!(server, s.url());
        a.server_reset_password(&s.url(), USER, &key, NEW_PASSWORD, None)
            .expect("the key opens the account");
    }
}

/// A key made while the keychain is locked is only in this run, until it can be written.
#[test]
fn a_key_made_while_the_keychain_is_locked_is_at_risk_until_it_is_kept() {
    let (s, d) = (Server::spawn(), tempfile::tempdir().unwrap());
    LOCKED.lock().unwrap().insert("locked first".into());
    let a = device_at(d.path(), "locked first");
    let e = lose_the_answer(&s, &a);
    assert!(e.ends_with("but only while Waymark stays open."), "{e}");
    assert!(a.recovery_key_at_risk());
    LOCKED.lock().unwrap().remove("locked first");
    let key = a.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert!(!a.recovery_key_at_risk());
    drop(a);
    let a = device_at(d.path(), "locked first");
    assert_eq!(unsaved(&a).map(|k| k.0), key);
}

/// Once the keychain can be read again, the key in it is safe, and nothing says otherwise.
#[test]
fn a_waiting_key_that_is_read_late_is_not_at_risk() {
    let (s, d) = (Server::spawn(), tempfile::tempdir().unwrap());
    let a = device_at(d.path(), "late");
    lose_the_answer(&s, &a);
    drop(a);
    LOCKED.lock().unwrap().insert("late".into());
    let a = device_at(d.path(), "late");
    let sign_in = |code| a.server_sign_in(&s.url(), USER, NEW_PASSWORD, code);
    sign_in(Some(&s.code)).unwrap_err(); // used up, and not the password set
    LOCKED.lock().unwrap().remove("late");
    assert_eq!(
        sign_in(None),
        Err(format!("wrong username or password. {MAY_COME}."))
    );
    assert!(!a.recovery_key_at_risk());
}

/// The admin removed the account and made it again. The new one's key waits while this device
/// still has the old one's sync key: neither a start in between nor saving the old one's key
/// takes it for a stray.
#[test]
fn a_start_keeps_the_waiting_key_of_an_account_that_was_made_again() {
    let (s, d) = (Server::spawn(), tempfile::tempdir().unwrap());
    let a = device_at(d.path(), "again");
    let old = a
        .server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap()
        .unwrap();
    let db = Db::open(s.data()).unwrap();
    db.remove_user(USER).unwrap();
    let code = db.add_user(USER).unwrap();
    s.drop_setup_reply.store(true, Ordering::SeqCst);
    s.fail_login.store(true, Ordering::SeqCst);
    a.server_sign_in(&s.url(), USER, NEW_PASSWORD, Some(&code))
        .unwrap_err();
    drop(a);
    let a = device_at(d.path(), "again");
    assert_eq!(
        unsaved(&a).unwrap().0,
        old,
        "this device's account, for now"
    );
    a.recovery_key_saved(&old);
    assert_eq!(unsaved(&a), None);
    let key = a
        .server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap()
        .expect("the new account's key");
    assert_ne!(key, old);
}

/// The set-up's answer was lost, and another device came to the account first. The key still
/// comes here, and notebooks of the same name become one, as in any account that is in use.
#[test]
fn a_late_sign_in_with_a_waiting_key_joins_an_account_in_use() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    let work = |rt: &Runtime, title| {
        let nb = rt.vault().lock().unwrap().create_notebook("Work", None);
        note(rt, Some(&nb.unwrap()), title);
    };
    work(&a, "from A");
    lose_the_answer(&s, &a);
    work(&b, "from B");
    assert_eq!(b.server_sign_in(&s.url(), USER, PASSWORD, None), Ok(None));
    a.server_sign_in(&s.url(), USER, PASSWORD, None)
        .unwrap()
        .expect("made here");
    a.sync_now().unwrap();
    b.sync_now().unwrap();
    for rt in [&a, &b] {
        assert_eq!(rt_titles(rt), ["from A", "from B"]);
        assert_eq!(rt.vault().lock().unwrap().notebooks().len(), 1);
    }
}

/// Signing in to one account keeps the key that waits for another, whatever the keychain does.
#[test]
fn a_sign_in_to_another_account_keeps_the_waiting_key() {
    let (d, (_plain, a)) = (tempfile::tempdir().unwrap(), device());
    for (a, again) in [(a, false), (device_at(d.path(), "two"), true)] {
        let (first, second) = (Server::spawn(), Server::spawn());
        lose_the_answer(&first, &a);
        let other = a
            .server_sign_in(&second.url(), USER, PASSWORD, Some(&second.code))
            .unwrap()
            .expect("the second account's own key");
        a.recovery_key_saved(&other);
        assert_eq!(a.recovery_key_at_risk(), !again);
        let a = match again {
            true => {
                drop(a);
                device_at(d.path(), "two")
            }
            false => a,
        };
        assert_eq!(unsaved(&a), None, "that account isn't this one");
        let key = a
            .server_sign_in(&first.url(), USER, PASSWORD, None)
            .unwrap()
            .expect("the first account's key");
        assert_ne!(key, other);
        a.server_reset_password(&first.url(), USER, &key, NEW_PASSWORD, None)
            .expect("the key opens its account");
    }
}

/// The first try reached no server. By the second, this device has a folder vault to move.
#[test]
fn a_folder_set_up_between_two_tries_moves_with_its_own_key() {
    let s = Server::spawn();
    let f = tempfile::tempdir().unwrap();
    let (_da, a) = device();
    s.stop();
    assert!(
        a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
            .is_err()
    );
    s.start();
    let key = a
        .sync_setup(f.path().to_str().unwrap(), "folder passphrase")
        .unwrap();
    note(&a, None, "in the folder");
    a.sync_now().unwrap();
    assert_eq!(
        a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code)),
        Ok(None),
        "moving keeps the folder's recovery key"
    );
    a.server_reset_password(&s.url(), USER, &key, NEW_PASSWORD, None)
        .expect("the folder's key opens the account");
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, NEW_PASSWORD, None)
        .unwrap();
    assert_eq!(rt_titles(&c), ["in the folder"]);
    assert_eq!(c.sync_status().error, None, "every file could be read");
}

/// The server left behind may be gone for good: signing out of it is not waited for.
#[test]
fn the_recovery_key_does_not_wait_for_the_server_left_behind() {
    let (old, new) = (Server::spawn(), Server::spawn());
    let (proxy, stall) = stalling_proxy(*old.addr.lock().unwrap());
    let (_da, a) = device();
    note(&a, None, "mine");
    a.set_server_stall_timeout(Duration::from_secs(10));
    a.server_sign_in(&proxy, USER, PASSWORD, Some(&old.code))
        .unwrap();
    a.sync_now().unwrap();
    stall.store(true, Ordering::SeqCst);
    let start = std::time::Instant::now();
    a.server_sign_in(&new.url(), USER, PASSWORD, Some(&new.code))
        .unwrap()
        .expect("a new account shows its recovery key");
    let took = start.elapsed();
    assert!(took < Duration::from_secs(9), "{took:?}");
}

/// Forwards to `to` until the flag is set; from then on requests get no answer and
/// connections stay open (a blackholed network).
fn stalling_proxy(to: SocketAddr) -> (String, Arc<AtomicBool>) {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let stall = Arc::new(AtomicBool::new(false));
    let pump = |mut from: TcpStream, mut to: TcpStream, stall: Option<Arc<AtomicBool>>| {
        let mut buf = [0; 16384];
        while let Ok(n @ 1..) = from.read(&mut buf) {
            if stall.as_ref().is_some_and(|s| s.load(Ordering::SeqCst)) {
                while from.read(&mut buf).is_ok_and(|n| n > 0) {} // swallow, never answer
                return;
            }
            if to.write_all(&buf[..n]).is_err() {
                return;
            }
        }
    };
    let flag = stall.clone();
    std::thread::spawn(move || {
        let mut held = vec![];
        for c in l.incoming().flatten() {
            if flag.load(Ordering::SeqCst) {
                held.push(c);
                continue;
            }
            let up = TcpStream::connect(to).unwrap();
            let (c2, up2, f) = (
                c.try_clone().unwrap(),
                up.try_clone().unwrap(),
                flag.clone(),
            );
            std::thread::spawn(move || pump(c, up, Some(f)));
            std::thread::spawn(move || pump(up2, c2, None));
        }
    });
    (url, stall)
}

#[test]
fn a_server_that_stops_answering_is_given_up_on() {
    // Accepts connections (the OS backlog) and never answers.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let stall = Duration::from_millis(300);
    let net = waymark_runtime::Net {
        stall,
        ..Default::default()
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let r = ServerStore::with_net(&url, "00", &net).read("vault.json");
        tx.send((r, start.elapsed())).unwrap();
    });
    let (r, took) = rx
        .recv_timeout(Duration::from_secs(20))
        .expect("a stalled read gives up at the stall timeout");
    let msg = other(r);
    assert!(msg.contains("can't reach"), "{msg}");
    assert!(took < stall * 3 + Duration::from_secs(7), "{took:?}");
    drop(l);
}

#[test]
fn shutdown_does_not_wait_out_a_stuck_round() {
    let s = Server::spawn();
    let (proxy, stall) = stalling_proxy(*s.addr.lock().unwrap());
    let (_da, a) = device();
    a.set_server_stall_timeout(Duration::from_millis(500));
    a.server_sign_in(&proxy, USER, PASSWORD, Some(&s.code))
        .unwrap();
    note(&a, None, "typed before quitting");
    stall.store(true, Ordering::SeqCst);
    let a2 = a.clone();
    std::thread::spawn(move || drop(a2.sync_now()));
    std::thread::sleep(Duration::from_millis(200)); // the round is waiting on the server
    let (tx, rx) = std::sync::mpsc::channel();
    let a3 = a.clone();
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        a3.shutdown();
        tx.send(start.elapsed()).unwrap();
    });
    let took = rx
        .recv_timeout(Duration::from_secs(20))
        .expect("shutdown returned");
    assert!(
        took < Duration::from_secs(3),
        "no retries after quitting: {took:?}"
    );
}

/// The iPhone going to the background: a round stalled on the network holds the vault lock,
/// and the save must not wait out its stall timeout. Later rounds work as before.
#[test]
fn a_cancelled_round_lets_the_vault_be_saved_at_once() {
    let s = Server::spawn();
    let (proxy, stall) = stalling_proxy(*s.addr.lock().unwrap());
    let (_da, a) = device();
    a.server_sign_in(&proxy, USER, PASSWORD, Some(&s.code))
        .unwrap();
    let id = note(&a, None, "typed");
    a.sync_now().unwrap();
    stall.store(true, Ordering::SeqCst);
    let a2 = a.clone();
    let round = std::thread::spawn(move || a2.sync_now());
    std::thread::sleep(Duration::from_millis(500)); // the round is waiting on the server
    assert!(a.vault().try_lock().is_err(), "the round holds the vault");
    let (tx, rx) = std::sync::mpsc::channel();
    let a3 = a.clone();
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        a3.cancel_sync_round();
        a3.vault()
            .lock()
            .unwrap()
            .apply_edit(&id, &ins(0, "last words"))
            .unwrap();
        a3.autosave();
        tx.send(start.elapsed()).unwrap();
    });
    let took = rx
        .recv_timeout(Duration::from_secs(90))
        .expect("the save finished");
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert!(round.join().unwrap().is_err());
    assert_eq!(a.save_error(), None);
    stall.store(false, Ordering::SeqCst);
    a.sync_now().expect("the next round isn't cancelled");
}

#[test]
fn a_late_upload_from_a_cancelled_round_cannot_overwrite_a_newer_one() {
    let s = Server::spawn();
    let (_da, a) = device();
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    note(&a, None, "first");
    a.sync_now().unwrap();
    s.slow_change.0.store(3000, Ordering::SeqCst);
    let begun = s.slow_change.1.load(Ordering::SeqCst);
    note(&a, None, "during the stall");
    let a2 = a.clone();
    let round = std::thread::spawn(move || a2.sync_now());
    let start = std::time::Instant::now();
    while s.slow_change.1.load(Ordering::SeqCst) == begun {
        assert!(start.elapsed() < Duration::from_secs(10), "no upload began");
        std::thread::sleep(Duration::from_millis(20));
    }
    a.cancel_sync_round();
    assert!(round.join().unwrap().is_err());
    note(&a, None, "after the cancel");
    a.sync_now().unwrap();
    std::thread::sleep(Duration::from_secs(4)); // the late upload has landed by now
    a.sync_now().unwrap();
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert_eq!(
        rt_titles(&c),
        ["after the cancel", "during the stall", "first"]
    );
}

#[test]
fn editing_goes_on_while_an_image_uploads() {
    let s = Server::spawn();
    let (_da, a) = device();
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    let h = a.vault().lock().unwrap().add_image(&png(5)).unwrap();
    let id = note(&a, None, "with image");
    a.vault()
        .lock()
        .unwrap()
        .apply_edit(&id, &ins(0, &format!("![](wm-img://{h})")))
        .unwrap();
    s.slow_blobs.store(2000, Ordering::SeqCst);
    let a2 = a.clone();
    let round = std::thread::spawn(move || a2.sync_now());
    let start = std::time::Instant::now();
    while s.blob_puts.0.load(Ordering::SeqCst) == 0 {
        assert!(start.elapsed() < Duration::from_secs(10), "no upload began");
        std::thread::sleep(Duration::from_millis(20));
    }
    note(&a, None, "typed meanwhile");
    assert_eq!(
        s.blob_puts.1.load(Ordering::SeqCst),
        0,
        "the edit didn't wait for the upload"
    );
    round.join().unwrap().unwrap();
    s.slow_blobs.store(0, Ordering::SeqCst);
    a.sync_now().unwrap();
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert_eq!(c.vault().lock().unwrap().image(&h).unwrap().0, png(5));
    assert_eq!(rt_titles(&c), ["typed meanwhile", "with image"]);
}

#[test]
fn an_edit_during_the_moves_image_upload_reaches_the_server() {
    let s = Server::spawn();
    let (_f, _d, a, _ida) = folder_device();
    s.slow_blobs.store(2000, Ordering::SeqCst);
    let (a2, url, code) = (a.clone(), s.url(), s.code.clone());
    let sign_in = std::thread::spawn(move || a2.server_sign_in(&url, USER, PASSWORD, Some(&code)));
    let start = std::time::Instant::now();
    while s.blob_puts.0.load(Ordering::SeqCst) == 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "no upload began");
        std::thread::sleep(Duration::from_millis(20));
    }
    note(&a, None, "typed meanwhile");
    // What the background tick does 5 s after the edit.
    let a3 = a.clone();
    let tick = std::thread::spawn(move || a3.sync_now());
    sign_in.join().unwrap().unwrap();
    let _ = tick.join().unwrap();
    s.slow_blobs.store(0, Ordering::SeqCst);
    a.sync_now().unwrap();
    let (_dc, c) = device();
    c.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert!(
        rt_titles(&c).contains(&"typed meanwhile".to_string()),
        "{:?}",
        rt_titles(&c)
    );
}

#[test]
fn auto_sync_off_never_syncs_by_itself() {
    let s = Server::spawn();
    let (_da, a) = device_with(Options {
        auto_sync: false,
        ..Options::default()
    });
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    a.start();
    note(&a, None, "held back");
    std::thread::sleep(Duration::from_secs(7));
    let (_db, b) = device();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    assert!(!rt_titles(&b).contains(&"held back".to_string()));
    a.sync_now().unwrap();
    b.sync_now().unwrap();
    assert!(rt_titles(&b).contains(&"held back".to_string()));
}

#[test]
fn the_given_device_name_reaches_the_server() {
    let s = Server::spawn();
    let (_da, a) = device_with(Options {
        device_name: Some("Test iPhone".into()),
        ..Options::default()
    });
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    let devices = a.server_devices().unwrap();
    let this = devices.iter().find(|d| d.this_device).unwrap();
    assert_eq!(this.name, "Test iPhone");
}

#[test]
fn events_off_then_on_reconnects() {
    let s = Server::spawn();
    let ((_da, a), (_db, b)) = (device(), device());
    a.set_events(true); // no server target: nothing to do
    a.server_sign_in(&s.url(), USER, PASSWORD, Some(&s.code))
        .unwrap();
    b.server_sign_in(&s.url(), USER, PASSWORD, None).unwrap();
    a.set_events(true); // already listening
    assert_eq!(a.server_events_started(), 1);
    a.set_events(false);
    // The listener thread notices within its 1 s poll; then run any round it had asked for.
    std::thread::sleep(Duration::from_millis(1500));
    a.sync_tick();
    note(&b, None, "while away");
    b.sync_now().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    a.sync_tick();
    assert_eq!(a.server_events_started(), 1);
    assert!(!rt_titles(&a).contains(&"while away".to_string()));
    a.set_events(true);
    assert_eq!(a.server_events_started(), 2);
    a.sync_tick();
    assert!(rt_titles(&a).contains(&"while away".to_string()));
}
