//! `ServerStore` against a real `waymark-server` on 127.0.0.1, two vaults syncing through it.
use std::net::SocketAddr;
use std::result::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use tempfile::TempDir;
use tokio::sync::oneshot;
use waymark_core::crypto::{KDF_FLOOR, Key, VaultFile};
use waymark_core::*;
use waymark_runtime::{ServerClient, ServerStore, SetupRequest};
use waymark_server::config::Config;
use waymark_server::db::Db;

const USER: &str = "alice";
const A: &str = "device-a";
const B: &str = "device-b";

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
        let t = std::thread::spawn(move || {
            rt.block_on(async {
                tokio::select! {
                    r = waymark_server::serve(listener, cfg) => r.unwrap(),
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

    fn setup(&self) -> ServerStore {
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
                sync_device_id: A.into(),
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

/// A vault whose sync device id is known up front (the server's identity for it).
fn vault(device_id: &str) -> (TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let state = SyncState {
        device_id: device_id.into(),
        ..Default::default()
    };
    std::fs::write(
        d.path().join("sync.json"),
        serde_json::to_vec(&state).unwrap(),
    )
    .unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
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
    let (sa, sb) = (s.setup(), s.login(B));
    let (salt, kdf2, _) = ServerClient::new(&s.url()).prelogin(USER).unwrap();
    assert_eq!(
        (salt, kdf2.m_kib, kdf2.t),
        (acc.vault.salt.clone(), kdf.m_kib, kdf.t)
    );
    assert_eq!(kdf2.m_kib, KDF_FLOOR.m_kib);
    let stored: VaultFile = serde_json::from_str(&sa.vault_json().unwrap()).unwrap();
    assert_eq!(stored.verifier, acc.vault.verifier);

    let ((_da, mut a), (_db, mut b)) = (vault(A), vault(B));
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
    assert_eq!(ids, [A, B]);
    let signed_in = sa.signed_in_devices().unwrap();
    assert_eq!(signed_in.len(), 2);

    // Forgetting B signs it out and deletes its files.
    a.forget_device(&sa, B).unwrap();
    assert_eq!(sa.devices().unwrap(), [A]);
    assert_eq!(other(sb.list("blobs")), "signed out of the server");
    let bogus = ServerStore::new(&s.url(), &"00".repeat(32));
    assert!(matches!(
        bogus.read("vault.json"),
        Err(StoreError::Other(_))
    ));
    assert!(matches!(
        sa.read(&format!("devices/{A}/000000000099.bin")),
        Err(StoreError::NotFound)
    ));
    sa.remove(&format!("devices/{A}/000000000099.bin"))
        .expect("removing a missing file is Ok");
}

#[test]
fn images_sync_through_the_server() {
    let s = Server::spawn();
    let (sa, sb) = (s.setup(), s.login(B));
    let ((_da, mut a), (_db, mut b)) = (vault(A), vault(B));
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
    let sa = s.setup();
    let (_da, mut a) = vault(A);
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
        sa.list(&format!("devices/{A}")).unwrap().len(),
        0,
        "alone: everything covered by the snapshot is pruned"
    );
    rounds(&mut a, 1);
    let sb = s.login(B);
    let (_db, mut b) = vault(B);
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
    let (sa, sb) = (s.setup(), s.login(B));
    let ((_da, mut a), (_db, mut b)) = (vault(A), vault(B));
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
            l(&format!("devices/{A}")),
            l(&format!("devices/{B}")),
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
        sa.list(&format!("devices/{A}")).unwrap(),
        [format!("{:012}.bin", SNAPSHOT_EVERY + 1)],
        "the completed round prunes what B has read"
    );
    b.sync(&sb, &k, "B").unwrap();
    assert!(titles(&b).contains(&"Survivor".to_string()));
    assert_eq!(titles(&b).len(), SNAPSHOT_EVERY as usize + 1);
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
