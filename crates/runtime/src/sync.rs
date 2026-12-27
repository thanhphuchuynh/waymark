//! Sync settings and scheduling. The engine lives in `waymark_core::sync`.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, TryLockError};

use serde::{Deserialize, Serialize};
use waymark_core::crypto::{AccountKeys, KdfParams, Key, VaultFile};
use waymark_core::{DeviceInfo, FolderStore, StoreError, SyncReport, SyncStore, now_ms};

use crate::{
    Net, NewPassword, Runtime, ServerClient, ServerStore, SetupError, SetupRequest, events,
};

type Res<T> = Result<T, String>;
const INTERVAL_MS: i64 = 30_000;
const AFTER_EDIT_MS: i64 = 5_000;

enum Target {
    Folder(FolderStore),
    Server {
        store: ServerStore,
        url: String,
        user: String,
        token: String,
    },
}

struct Active {
    target: Target,
    key: Key,
}

impl Active {
    fn store(&self) -> &dyn SyncStore {
        match &self.target {
            Target::Folder(f) => f,
            Target::Server { store, .. } => store,
        }
    }

    /// Before anything is written there: a folder that is unplugged or gone would be made
    /// again, without the vault.json that opens it.
    fn check_there(&self) -> Res<()> {
        let Target::Folder(f) = &self.target else {
            return Ok(());
        };
        // The second name: it is there, but not downloaded just now.
        match ["vault.json", ".vault.json.icloud"].map(|n| f.root().join(n).exists()) {
            [false, false] => Err("Sync folder not found, or its vault.json is missing".into()),
            _ => Ok(()),
        }
    }
}

/// An account vault made on this device for /setup.
struct NewAccount {
    vf: VaultFile,
    master: [u8; 32],
    /// Only for a brand-new master key (a moved folder keeps its recovery key).
    recovery: Option<String>,
    auth_key: [u8; 32],
}

/// The server target's events channel; `listener` is `None` while turned off.
struct Events {
    url: String,
    token: String,
    listener: Option<events::Listener>,
}

/// A sign-in that worked: the account's vault.json, unlocked, and a token for this device's id.
struct Auth {
    vf: VaultFile,
    master: Key,
    token: String,
    auth_key: [u8; 32],
}

/// The recovery key of an account that a /setup from here made, or may have made.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Pending {
    verifier: Vec<u8>,
    recovery: String,
    /// The account is there, and this is its key.
    made: bool,
}

/// The recovery keys that wait for one account, until the person says they saved the right one.
struct Waiting {
    keys: Vec<Pending>,
    /// The keychain has them too, so they outlive this run.
    kept: bool,
    /// What the keychain had is in `keys`. Until then nothing is written over it.
    read: bool,
}

/// A recovery key to show, and the account it opens.
#[derive(Serialize)]
pub struct UnsavedKey {
    pub key: String,
    pub server: String,
    pub user: String,
}

/// What a signed-in server target needs outside the lock.
struct Signed {
    url: String,
    user: String,
    token: String,
    master: [u8; 32],
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub folder: Option<String>,
    /// Server target: its address and the account's username.
    pub server: Option<String>,
    pub user: Option<String>,
    /// A target is configured but its key isn't available (keychain empty): ask for the
    /// passphrase (folder) or sign in again (server).
    pub locked: bool,
    pub last_sync: Option<i64>,
    pub error: Option<String>,
}

/// `sync-config.json`: `{"folder": …}` or `{"server": …, "user": …}`.
#[derive(Default, Serialize, Deserialize)]
struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user: Option<String>,
}

/// Per account in `sync-target.json`: the highest `vault.json` generation seen (rollback guard).
#[derive(Default, Serialize, Deserialize)]
struct Seen {
    generation: u64,
}

/// Keychain account and secret: the master key, then the device token.
fn account(url: &str, user: &str) -> String {
    format!("{url}|{user}")
}

fn keychain_account_of(st: &SyncStatus) -> Option<String> {
    match (&st.folder, &st.server, &st.user) {
        (Some(f), _, _) => Some(f.clone()),
        (None, Some(url), Some(user)) => Some(account(url, user)),
        _ => None,
    }
}

fn check_new_password(p: &str) -> Res<()> {
    if p.chars().count() < 12 {
        return Err("use a password of at least 12 characters".into());
    }
    Ok(())
}

pub(crate) struct SyncCtl {
    active: Mutex<Option<Active>>,
    status: Mutex<SyncStatus>,
    /// Start of the last round, successful or not: a failing round waits like a good one.
    attempted: Mutex<i64>,
    config_path: PathBuf,
    /// `None` for tests and WAYMARK_DATA_DIR libraries: never touch the user's real keychain there.
    keychain: Option<String>,
    seen_path: PathBuf,
    /// Set by the events listener: run a round at the next tick.
    wake: Arc<AtomicBool>,
    /// Its own lock, not `active`'s: `set_events` must not wait out a running round.
    events: Mutex<Option<Events>>,
    events_started: AtomicUsize,
    device_name: String,
    /// By `url|user`, with every /setup sent: one can land unseen, and a later sign-in then
    /// brings its key.
    waiting: Mutex<BTreeMap<String, Waiting>>,
    /// Given to every server client this runtime makes.
    net: Mutex<Net>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn vault_json(folder: &str) -> PathBuf {
    Path::new(folder).join("vault.json")
}

fn write_vault_json(folder: &str, vf: &VaultFile) -> Res<()> {
    let json = serde_json::to_vec_pretty(vf).expect("json");
    write_whole(&vault_json(folder), &json)
}

/// Whole or not at all: a cloud client never uploads a half-written vault.json, a full disk
/// leaves the old file, and a power cut doesn't empty the one whose key was just shown.
fn write_whole(path: &Path, bytes: &[u8]) -> Res<()> {
    let name = path.file_name().expect("a file").to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    let write = || {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        // Not every network drive can do this, and most still say here that they are full.
        if let Err(e) = f.sync_all()
            && matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
        {
            return Err(e);
        }
        drop(f);
        std::fs::rename(&tmp, path)
    };
    write().or_else(|e: std::io::Error| {
        let _ = std::fs::remove_file(&tmp);
        // A network drive can do the rename and lose the answer.
        match std::fs::read(path) {
            Ok(there) if there == bytes => Ok(()),
            _ => Err(err(e)),
        }
    })
}

/// This computer's name as the OS reports it (e.g. "Alices-MacBook"), for the devices list.
pub(crate) fn device_name() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|h| h.trim().trim_end_matches(".local").to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| format!("Waymark on {}", std::env::consts::OS))
}

impl SyncCtl {
    pub fn load(data_dir: &Path, keychain: Option<String>, device_name: String) -> SyncCtl {
        let ctl = SyncCtl {
            active: Mutex::new(None),
            status: Mutex::new(SyncStatus::default()),
            attempted: Mutex::new(0),
            config_path: data_dir.join("sync-config.json"),
            keychain,
            seen_path: data_dir.join("sync-target.json"),
            wake: Arc::new(AtomicBool::new(false)),
            events: Mutex::new(None),
            events_started: AtomicUsize::new(0),
            device_name,
            waiting: Mutex::default(),
            net: Mutex::default(),
        };
        let Some(cfg) = std::fs::read(&ctl.config_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Config>(&b).ok())
        else {
            return ctl;
        };
        let secret = |acct: &str| {
            ctl.keychain
                .as_deref()
                .and_then(|svc| keyring::Entry::new(svc, acct).ok()?.get_secret().ok())
        };
        let mut active = None;
        if let Some(folder) = &cfg.folder {
            if let Some(k) = secret(folder).and_then(|b| <[u8; 32]>::try_from(b).ok()) {
                active = Some(Active {
                    target: Target::Folder(FolderStore::new(Path::new(folder))),
                    key: Key(k),
                });
            }
        } else if let (Some(url), Some(user)) = (&cfg.server, &cfg.user)
            && let Some(b) = secret(&account(url, user)).filter(|b| b.len() > 32)
            && let Ok(token) = String::from_utf8(b[32..].to_vec())
        {
            let master: [u8; 32] = b[..32].try_into().expect("32 bytes");
            active = Some(Active {
                target: ctl.server_target(url, user, &token),
                key: Key(master),
            });
        }
        if let (Some(url), Some(user)) = (&cfg.server, &cfg.user) {
            // One may still have to be shown: also one that a sign-in couldn't look at, with the
            // keychain locked then. The others stay, their account may be made since.
            let here = active.as_ref().map(|a| VaultFile::verifier_for(&a.key));
            ctl.keys(&account(url, user), |keys| {
                for p in keys {
                    p.made |= Some(&p.verifier) == here.as_ref();
                }
            });
        }
        *ctl.status.lock().unwrap() = SyncStatus {
            locked: active.is_none(),
            ..ctl.status_for(&cfg)
        };
        *ctl.active.lock().unwrap() = active;
        ctl
    }

    /// The sync key, if there is a target whose key the keychain gave.
    pub fn key(&self) -> Option<Key> {
        let active = self.active.lock().unwrap();
        active.as_ref().map(|a| Key(a.key.0))
    }

    /// Reads or changes the recovery keys that wait for `acct`. They are as secret as the sync
    /// key and kept beside it in the keychain: never in a file or a log.
    fn keys<T>(&self, acct: &str, f: impl FnOnce(&mut Vec<Pending>) -> T) -> T {
        let name = format!("{acct}|recovery");
        let entry = (self.keychain.as_ref()).map(|svc| keyring::Entry::new(svc, &name));
        let mut waiting = self.waiting.lock().unwrap();
        let w = waiting.entry(acct.into()).or_insert_with(|| Waiting {
            keys: vec![],
            kept: true,
            read: false,
        });
        let mut before = w.keys.clone();
        if !w.read {
            let stored = match &entry {
                None => Some(vec![]),
                Some(Ok(e)) => match e.get_secret() {
                    Ok(b) => Some(serde_json::from_slice(&b).unwrap_or_default()),
                    Err(keyring::Error::NoEntry) => Some(vec![]),
                    Err(_) => None, // locked, or the person said no: asked again next time
                },
                Some(Err(_)) => None,
            };
            if let Some(stored) = stored {
                (w.read, w.kept) = (true, true);
                w.keys.splice(..0, stored.clone());
                before = stored;
            }
        }
        let out = f(&mut w.keys);
        if w.keys != before {
            let json = serde_json::to_vec(&w.keys).expect("json");
            let write = |e: keyring::Entry| match w.keys.is_empty() {
                true => e.delete_credential().is_ok(),
                false => e.set_secret(&json).is_ok(),
            };
            w.kept = w.read && entry.is_some_and(|e| e.is_ok_and(write));
        }
        out
    }

    /// The account is there with this verifier. Returns its recovery key if a /setup from here
    /// made it and nobody said they saved it. The keys of tries that made nothing go.
    fn made_here(&self, acct: &str, verifier: &[u8]) -> Option<String> {
        self.keys(acct, |keys| {
            // The same verifier is the same master key, so the vault made here.
            keys.retain(|p| p.verifier == verifier);
            let p = keys.first_mut()?;
            p.made = true;
            Some(p.recovery.clone())
        })
    }

    /// Why a sign-in failed, and that a key still waits, if one does: a /setup before may have
    /// landed without its answer.
    fn failed(&self, error: String, acct: &str) -> String {
        if self.keys(acct, |keys| keys.is_empty()) {
            return error;
        }
        let kept = self
            .waiting
            .lock()
            .unwrap()
            .get(acct)
            .is_some_and(|w| w.kept);
        let only = match kept {
            true => "",
            false => ", but only while Waymark stays open",
        };
        format!(
            "{error}. If the account was made all the same, its recovery key comes with your next sign-in{only}."
        )
    }

    fn status_for(&self, cfg: &Config) -> SyncStatus {
        SyncStatus {
            folder: cfg.folder.clone(),
            server: cfg.server.clone(),
            user: cfg.user.clone(),
            ..Default::default()
        }
    }

    fn client(&self, url: &str) -> ServerClient {
        ServerClient::with_net(url, &self.net.lock().unwrap())
    }

    fn store(&self, url: &str, token: &str) -> ServerStore {
        ServerStore::with_net(url, token, &self.net.lock().unwrap())
    }

    /// Stops new server requests and retries: a round stuck on the network ends at the
    /// current request's stall timeout.
    pub(crate) fn cancel(&self) {
        self.net
            .lock()
            .unwrap()
            .cancel
            .store(true, Ordering::SeqCst);
    }

    /// A server target, with its events listener running.
    fn server_target(&self, url: &str, user: &str, token: &str) -> Target {
        *self.events.lock().unwrap() = Some(Events {
            url: url.into(),
            token: token.into(),
            listener: Some(self.listen(url, token)),
        });
        Target::Server {
            store: self.store(url, token),
            url: url.into(),
            user: user.into(),
            token: token.into(),
        }
    }

    fn listen(&self, url: &str, token: &str) -> events::Listener {
        self.events_started.fetch_add(1, Ordering::SeqCst);
        events::listen(url, token, self.wake.clone())
    }

    fn activate_folder(&self, folder: &str, key: Key, last: impl FnOnce() -> Res<()>) -> Res<()> {
        let cfg = Config {
            folder: Some(folder.into()),
            ..Default::default()
        };
        self.activate(
            cfg,
            folder,
            key.0.to_vec(),
            |_| Target::Folder(FolderStore::new(Path::new(folder))),
            key,
            last,
        )
    }

    fn activate_server(&self, url: &str, user: &str, token: &str, master: Key) -> Res<()> {
        let cfg = Config {
            server: Some(url.into()),
            user: Some(user.into()),
            ..Default::default()
        };
        let secret = [&master.0[..], token.as_bytes()].concat();
        self.activate(
            cfg,
            &account(url, user),
            secret,
            |ctl| ctl.server_target(url, user, token),
            master,
            || Ok(()),
        )
    }

    /// `last` runs after everything else that can fail. If it does, all is as before.
    fn activate(
        &self,
        cfg: Config,
        keychain_account: &str,
        secret: Vec<u8>,
        target: impl FnOnce(&SyncCtl) -> Target,
        key: Key,
        last: impl FnOnce() -> Res<()>,
    ) -> Res<()> {
        let old = std::fs::read(&self.config_path).ok();
        let old_account = keychain_account_of(&self.status.lock().unwrap());
        write_whole(&self.config_path, &serde_json::to_vec(&cfg).expect("json"))?;
        if let Some(svc) = &self.keychain
            && let Err(e) =
                keyring::Entry::new(svc, keychain_account).and_then(|en| en.set_secret(&secret))
        {
            // Still works this session; the secret will be asked for again next launch.
            eprintln!("waymark: keychain unavailable: {e}");
        }
        // No round on the old target from here on: it would take what `last` readies for the new.
        let mut active = self.active.lock().unwrap();
        if let Err(e) = last() {
            let _ = match old {
                Some(cfg) => write_whole(&self.config_path, &cfg),
                None => std::fs::remove_file(&self.config_path).map_err(err),
            };
            if let Some(svc) = &self.keychain
                && old_account.as_deref() != Some(keychain_account)
            {
                let _ =
                    keyring::Entry::new(svc, keychain_account).and_then(|e| e.delete_credential());
            }
            return Err(e);
        }
        if let Some(svc) = &self.keychain
            && let Some(old) = old_account.filter(|a| a != keychain_account)
        {
            let _ = keyring::Entry::new(svc, &old).and_then(|e| e.delete_credential());
        }
        *self.events.lock().unwrap() = None;
        let target = target(self);
        *active = Some(Active { target, key });
        *self.status.lock().unwrap() = self.status_for(&cfg);
        Ok(())
    }

    fn seen(&self) -> BTreeMap<String, Seen> {
        std::fs::read(&self.seen_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn seen_generation(&self, acct: &str) -> u64 {
        self.seen().get(acct).map_or(0, |s| s.generation)
    }

    /// Whether `rk` is the recovery key of the vault this device syncs.
    pub fn check_recovery_key(&self, rk: &str) -> Res<()> {
        let active = self.active.lock().unwrap();
        let a = active.as_ref().ok_or("Sync isn't set up")?;
        let vf: VaultFile = match &a.target {
            Target::Folder(f) => {
                serde_json::from_slice(&std::fs::read(f.root().join("vault.json")).map_err(err)?)
                    .map_err(err)?
            }
            Target::Server {
                store, url, user, ..
            } => fetch_vault(store, self.seen_generation(&account(url, user)))?,
        };
        match vf.unlock_recovery(rk) {
            Ok(key) if key.0 == a.key.0 => Ok(()),
            _ => Err("That recovery key doesn't open this vault".into()),
        }
    }

    /// Keeps the highest generation seen for `acct`.
    fn remember(&self, acct: &str, vf: &VaultFile) -> Res<()> {
        let mut all = self.seen();
        let s = all.entry(acct.into()).or_default();
        s.generation = s.generation.max(vf.generation);
        write_whole(&self.seen_path, &serde_json::to_vec(&all).expect("json"))
    }
}

/// What a round that worked couldn't do, for the sync status.
fn problem(r: &SyncReport) -> Option<String> {
    // “A”, “B” and 2 more
    let named = |one: &str, more: &str, titles: &[String]| {
        let names: Vec<_> = titles.iter().take(3).map(|t| format!("“{t}”")).collect();
        let (last, first) = names.split_last()?;
        Some(match titles.len() {
            1 => format!("{one} {last}"),
            n @ 4.. => format!("{more} {} and {} more", names.join(", "), n - 3),
            _ => format!("{more} {} and {last}", first.join(", ")),
        })
    };
    let unread = named("note", "notes", &r.unreadable);
    let left = named("copy of", "copies of", &r.readable);
    let mut said: Vec<_> = (unread.map(|n| format!("Couldn't read the {n} on this computer")))
        .into_iter()
        .chain(left.map(|n| format!("Couldn't remove the readable {n} on this computer")))
        .collect();
    let end = if said.is_empty() { "" } else { "." };
    if r.skipped > 0 {
        said.push(format!(
            "{} synced file(s) could not be read yet",
            r.skipped
        ));
    }
    said.extend(r.stuck.clone());
    if said.len() == 1 && !r.unreadable.is_empty() {
        said.push("The rest is synced".into());
    }
    (!said.is_empty()).then(|| said.join(". ") + end)
}

impl Runtime {
    /// Runs one round now. Tells the listener when other devices' changes arrived.
    pub fn sync_now(&self) -> Res<SyncReport> {
        let changed;
        let result = {
            let active = self.sync.active.lock().unwrap();
            let Some(a) = active.as_ref() else {
                return Err("sync is not set up".into());
            };
            let started = now_ms();
            *self.sync.attempted.lock().unwrap() = started;
            let result = a
                .check_there()
                .and_then(|()| self.round(a.store(), &a.key).map_err(err));
            let mut st = self.sync.status.lock().unwrap();
            let failed = st.error.is_some();
            match &result {
                Ok(r) => {
                    st.last_sync = Some(started);
                    st.error = problem(r);
                }
                Err(e) => st.error = Some(e.clone()),
            }
            // An error that is over: a note that couldn't be removed may have left the Trash.
            changed = failed && st.error.is_none();
            result
        };
        if changed || result.as_ref().is_ok_and(|r| r.received > 0) {
            self.listener.notes_changed();
        }
        self.listener.sync_status_changed(&self.sync_status());
        result
    }

    /// A round at the next tick, not waited for: a new recovery key is about to be shown, and
    /// nothing that fails or takes long may come between. An error goes to the status.
    fn sync_soon(&self) {
        self.sync.wake.store(true, Ordering::SeqCst);
    }

    /// One round on `store`: notes under the vault lock, then images without it (taken per
    /// image only to record it), so editing goes on during a long upload.
    fn round(&self, store: &dyn SyncStore, key: &Key) -> waymark_core::Result<SyncReport> {
        // Before the vault lock: a save mustn't wait out a cancelled round's last upload.
        let net = self.sync.net.lock().unwrap().clone();
        net.settle();
        let (mut report, images) =
            self.lock_vault()
                .sync_round(store, key, &self.sync.device_name)?;
        images.run(store, key, &mut report, |dev, id| {
            self.lock_vault().image_synced(dev, id)
        })?;
        Ok(report)
    }

    /// Syncs when due: 5 s after an edit pause, every 30 s, or when the server said so.
    /// The background loop calls it, or the app itself with `auto_sync` off.
    pub fn sync_tick(&self) {
        if self.sync.active.lock().unwrap().is_none() {
            return;
        }
        if self.sync.wake.swap(false, Ordering::SeqCst) {
            let _ = self.sync_now();
            return;
        }
        let last = self
            .sync
            .status
            .lock()
            .unwrap()
            .last_sync
            .unwrap_or(0)
            .max(*self.sync.attempted.lock().unwrap());
        let edited = self.lock_vault().last_update().unwrap_or(0);
        let now = now_ms();
        if now - last >= INTERVAL_MS || (edited > last && now - edited >= AFTER_EDIT_MS) {
            let _ = self.sync_now();
        }
    }

    /// Closes (`false`) or reopens (`true`) the server events listener, e.g. as an app goes
    /// to the background and back. Nothing without a server target.
    pub fn set_events(&self, on: bool) {
        let mut events = self.sync.events.lock().unwrap();
        let Some(e) = events.as_mut() else { return };
        if !on {
            e.listener = None;
        } else if e.listener.is_none() {
            e.listener = Some(self.sync.listen(&e.url, &e.token));
            // Changes made while closed: round now, not only once connected.
            self.sync.wake.store(true, Ordering::SeqCst);
        }
    }

    /// Ends a round in flight now (it fails; later ones run as usual), so the vault lock is
    /// free for a save: the iPhone going to the background. Returns once the round is over.
    pub fn cancel_sync_round(&self) {
        // A running round holds `active`. With none, leave e.g. a sign-in's requests alone.
        if !matches!(self.sync.active.try_lock(), Err(TryLockError::WouldBlock)) {
            return;
        }
        let abort = self.sync.net.lock().unwrap().abort.clone();
        abort.store(true, Ordering::SeqCst);
        drop(self.sync.active.lock());
        abort.store(false, Ordering::SeqCst);
    }

    pub fn sync_status(&self) -> SyncStatus {
        self.sync.status.lock().unwrap().clone()
    }

    /// Whether `folder` already holds a Waymark vault (join it) or not (set one up).
    pub fn sync_inspect(&self, folder: &str) -> bool {
        vault_json(folder).exists()
    }

    /// New sync vault in an empty folder. Returns the recovery key, to show once: vault.json is
    /// the last thing written, so one that is there has had its key returned.
    pub fn sync_setup(&self, folder: &str, passphrase: &str) -> Res<String> {
        if passphrase.chars().count() < 8 {
            return Err("use a passphrase of at least 8 characters".into());
        }
        let check_free = || {
            if self.sync_inspect(folder) {
                return Err("this folder already holds a Waymark vault: unlock it instead".into());
            }
            // vault.json may be a cloud placeholder (iCloud "Optimize storage") or still downloading.
            let f = Path::new(folder);
            if ["devices", "snapshots", "blobs", ".vault.json.icloud"]
                .iter()
                .any(|n| f.join(n).exists())
            {
                return Err("this folder already holds Waymark data, but its vault.json isn't downloaded yet: wait for your cloud app to finish, then unlock it".to_string());
            }
            Ok(())
        };
        check_free()?;
        let (vf, key, recovery) = VaultFile::create(passphrase, KdfParams::default());
        self.start_in_folder(folder, key, || {
            check_free()?; // another's may have come since, and its key opens only that one
            write_vault_json(folder, &vf)
        })?;
        self.sync_soon();
        Ok(recovery)
    }

    /// Joins an existing vault with its passphrase or recovery key.
    pub fn sync_unlock(&self, folder: &str, secret: &str) -> Res<()> {
        let vf: VaultFile =
            serde_json::from_slice(&std::fs::read(vault_json(folder)).map_err(err)?)
                .map_err(err)?;
        let key = vf
            .unlock(secret)
            .or_else(|_| vf.unlock_recovery(secret))
            .map_err(|_| "wrong passphrase or recovery key".to_string())?;
        self.start_in_folder(folder, key, || Ok(()))?;
        self.sync_now().map(|_| ())
    }

    /// Syncs through `folder` from now on, once `last` worked. What went to an earlier folder
    /// isn't sent again, so this one gets a snapshot, and those there are read: with the first
    /// round that works.
    fn start_in_folder(&self, folder: &str, key: Key, last: impl FnOnce() -> Res<()>) -> Res<()> {
        self.sync.activate_folder(folder, key, || {
            self.lock_vault().enter_sync_folder().map_err(err)?;
            last()
        })
    }

    /// Stops syncing on this device: a server target signs this device out (its files stay).
    /// Local notes and the folder are left as they are.
    pub fn sync_disconnect(&self) -> Res<()> {
        if let Some(server) = self.stop_syncing() {
            // Offline: the token stays valid on the server; revoke it from another device.
            let _ = server.sign_out();
        }
        Ok(())
    }

    /// This device's side of `sync_disconnect`. Returns the server to sign out of.
    fn stop_syncing(&self) -> Option<ServerStore> {
        let ctl = &self.sync;
        let active = ctl.active.lock().unwrap().take();
        *ctl.events.lock().unwrap() = None;
        let st = std::mem::take(&mut *ctl.status.lock().unwrap());
        let _ = std::fs::remove_file(&ctl.config_path);
        if let (Some(svc), Some(acct)) = (&ctl.keychain, keychain_account_of(&st)) {
            let _ = keyring::Entry::new(svc, &acct).and_then(|e| e.delete_credential());
        }
        self.listener.sync_status_changed(&self.sync_status());
        match active?.target {
            Target::Server { store, .. } => Some(store),
            Target::Folder(_) => None,
        }
    }

    /// Re-wraps the master key: nothing is re-encrypted, other devices keep working.
    pub fn change_passphrase(&self, old: &str, new: &str) -> Res<()> {
        if new.chars().count() < 8 {
            return Err("use a passphrase of at least 8 characters".into());
        }
        let folder = self
            .sync
            .status
            .lock()
            .unwrap()
            .folder
            .clone()
            .ok_or("sync is not set up")?;
        let path = vault_json(&folder);
        let mut vf: VaultFile =
            serde_json::from_slice(&std::fs::read(&path).map_err(err)?).map_err(err)?;
        let master = vf
            .unlock(old)
            .map_err(|_| "the current passphrase is wrong".to_string())?;
        vf.rewrap(&master, new);
        write_vault_json(&folder, &vf)
    }

    /// Devices syncing through the folder, newest first.
    pub fn sync_devices(&self) -> Res<Vec<DeviceInfo>> {
        let active = self.sync.active.lock().unwrap();
        let a = active.as_ref().ok_or("sync is not set up")?;
        self.lock_vault()
            .sync_devices(a.store(), &a.key)
            .map_err(err)
    }

    /// Other devices syncing here whose app is too old to know locked notes (or whose state
    /// can't be read). None without a sync target; an error, to show, if they can't be checked.
    pub fn lock_blockers(&self) -> Res<Vec<String>> {
        let active = self.sync.active.lock().unwrap();
        let Some(a) = active.as_ref() else {
            let st = self.sync.status.lock().unwrap();
            if st.folder.is_some() || st.server.is_some() {
                return Err("Can't check your other devices: sync key unavailable".into());
            }
            return Ok(vec![]);
        };
        let why = || match a.target {
            Target::Folder(_) => "Sync folder not found".to_string(),
            Target::Server { .. } => "Can't reach the sync server".to_string(),
        };
        // Asked first, without the vault lock: an unreachable server must not hold up editing.
        a.store().devices().map_err(|_| why())?;
        let devices = self
            .lock_vault()
            .sync_devices(a.store(), &a.key)
            .map_err(|_| why())?;
        // A missing folder lists as empty. Looked at last, so one unmounted meanwhile counts.
        if let Target::Folder(f) = &a.target {
            std::fs::read(f.root().join("vault.json")).map_err(|_| why())?;
        }
        Ok(devices
            .into_iter()
            .filter(|d| !d.this_device && d.version.is_none())
            .map(|d| d.name)
            .collect())
    }

    /// Removes another device's files from the sync folder, once what is in them is safe here
    /// and in a snapshot there. If that fails, they stay. The error can also say that the device
    /// is gone, with files that couldn't be read.
    pub fn sync_forget_device(&self, id: &str) -> Res<()> {
        gone_unread(self.forget_device(id)?)
    }

    /// Returns how many of its files were not read.
    fn forget_device(&self, id: &str) -> Res<usize> {
        let active = self.sync.active.lock().unwrap();
        let a = active.as_ref().ok_or("sync is not set up")?;
        a.check_there()?;
        let done = self
            .lock_vault()
            .forget_device(a.store(), &a.key, &self.sync.device_name, id)
            .map_err(err);
        drop(active);
        self.listener.notes_changed(); // even if it failed: it may have read something new
        done
    }
}

/// What the person has to hear after a device was removed, if anything.
fn gone_unread(files: usize) -> Res<()> {
    match files {
        0 => Ok(()),
        n => Err(format!(
            "The device is removed. {n} of its file(s) could not be read, so changes only in them are lost."
        )),
    }
}

/// The account's `vault.json` from the server, refused if older than one seen before.
fn fetch_vault(store: &ServerStore, seen: u64) -> Res<VaultFile> {
    let vf: VaultFile = serde_json::from_str(&store.vault_json().map_err(err)?)
        .map_err(|_| "the server's vault.json is damaged".to_string())?;
    vf.check_newer_than(seen).map_err(err)?;
    Ok(vf)
}

fn new_password(vf: &VaultFile, auth_key: [u8; 32]) -> NewPassword {
    NewPassword {
        auth_key,
        salt: vf.salt.clone(),
        kdf: vf.kdf,
        vault_json: serde_json::to_string(vf).expect("json"),
    }
}

impl Runtime {
    /// The folder this device syncs with now, and its key.
    fn folder_target(&self) -> Option<(String, [u8; 32])> {
        match self.sync.active.lock().unwrap().as_ref()? {
            Active {
                target: Target::Folder(f),
                key,
            } => Some((f.root().to_string_lossy().into_owned(), key.0)),
            _ => None,
        }
    }

    fn signed_in(&self) -> Res<Signed> {
        match self.sync.active.lock().unwrap().as_ref() {
            Some(Active {
                target: Target::Server {
                    url, user, token, ..
                },
                key,
            }) => Ok(Signed {
                url: url.clone(),
                user: user.clone(),
                token: token.clone(),
                master: key.0,
            }),
            _ => Err("not signed in to a Waymark server".into()),
        }
    }

    /// Signs in to a Waymark server and syncs through it from now on. With `setup_code`
    /// (first device of a new account) the password is set: this device's folder vault moves
    /// to the server, or a new account vault is made (its recovery key is returned: show it, and
    /// call `recovery_key_saved` once the person has it). Without, the account exists: a folder
    /// vault with the same master key moves, anything else joins as a new device and its local
    /// notes are merged in. Then a key comes back too if nobody has saved that account's yet.
    pub fn server_sign_in(
        &self,
        url: &str,
        user: &str,
        password: &str,
        setup_code: Option<&str>,
    ) -> Res<Option<String>> {
        let url = url.trim().trim_end_matches('/');
        // Server names are lowercase.
        let user = user.trim().to_lowercase();
        let user = user.as_str();
        let acct = account(url, user);
        let folder = self.folder_target();
        let Some(code) = setup_code.map(str::trim).filter(|c| !c.is_empty()) else {
            let auth =
                (self.server_auth(url, user, password)).map_err(|e| self.sync.failed(e, &acct))?;
            return self.server_join(url, user, auth, folder.as_ref(), false);
        };
        check_new_password(password)?;
        // Changes nothing there. If nobody answers, no /setup is sent and no key has to wait.
        (self.sync.client(url).prelogin(user)).map_err(|e| self.sync.failed(e, &acct))?;
        let new = self.new_account(password, folder.as_ref())?;
        if let Some(recovery) = &new.recovery {
            let p = Pending {
                verifier: new.vf.verifier.clone(),
                recovery: recovery.clone(),
                made: false,
            };
            self.sync.keys(&acct, |keys| keys.push(p));
        }
        let failed = match self.server_setup(url, user, code, &new, folder.as_ref()) {
            Ok(recovery) => return Ok(recovery),
            Err(e) => e,
        };
        // /setup may have landed with its reply lost, or a move broke off after it: sign in and
        // resume.
        if let Ok(auth) = self.server_auth(url, user, password) {
            let just_made = auth.vf.verifier == new.vf.verifier;
            return self.server_join(url, user, auth, folder.as_ref(), just_made);
        }
        if !failed.unsure {
            self.sync
                .keys(&acct, |keys| keys.retain(|p| p.verifier != new.vf.verifier));
        }
        Err(self.sync.failed(failed.message, &acct))
    }

    /// The account vault a setup uploads: the folder's master key rewrapped, or a new one.
    fn new_account(&self, password: &str, folder: Option<&(String, [u8; 32])>) -> Res<NewAccount> {
        Ok(match folder {
            Some((path, key)) => {
                self.sync_now()?; // one last folder round
                let old: VaultFile =
                    serde_json::from_slice(&std::fs::read(vault_json(path)).map_err(err)?)
                        .map_err(err)?;
                let (vf, auth_key) = old.to_account(&Key(*key), password);
                NewAccount {
                    vf,
                    master: *key,
                    recovery: None,
                    auth_key,
                }
            }
            None => {
                let (vf, master, recovery, auth_key) = VaultFile::create_account(password);
                NewAccount {
                    vf,
                    master: master.0,
                    recovery: Some(recovery),
                    auth_key,
                }
            }
        })
    }

    /// Leaves the current target (signing out of a server) before the sync identity changes,
    /// so no round runs on the old target under the new device id.
    fn leave_current_target(&self) {
        self.cancel_sync_round(); // it may be stuck on a server that is gone
        let st = self.sync_status();
        if (st.folder.is_some() || st.server.is_some())
            && let Some(server) = self.stop_syncing()
        {
            // Not waited for: it may be gone for good, and a new recovery key is still to show.
            std::thread::spawn(move || server.sign_out());
        }
    }

    fn server_setup(
        &self,
        url: &str,
        user: &str,
        code: &str,
        new: &NewAccount,
        folder: Option<&(String, [u8; 32])>,
    ) -> Result<Option<String>, SetupError> {
        // A vault with history elsewhere starts over under a new id, written only once /setup worked.
        let fresh = folder.is_none() && self.lock_vault().has_sync_history().map_err(err)?;
        let id = match fresh {
            true => waymark_core::new_id(),
            false => self.lock_vault().sync_device_id().map_err(err)?,
        };
        let master = Key(new.master);
        let token = self.sync.client(url).setup(&SetupRequest {
            user: user.into(),
            code: code.into(),
            salt: new.vf.salt.clone(),
            kdf: new.vf.kdf,
            auth_key: new.auth_key,
            verifier: new.vf.verifier.clone(),
            reset_proof: VaultFile::reset_proof_for(&master),
            vault_json: serde_json::to_string(&new.vf).expect("json"),
            device_name: self.sync.device_name.clone(),
            sync_device_id: id.clone(),
        })?;
        let finish = || -> Res<()> {
            if fresh {
                self.leave_current_target();
                self.lock_vault().reset_sync_identity(&id).map_err(err)?;
            }
            if let Some((path, _)) = folder {
                self.move_to_server(path, url, &token, &master)?;
            }
            self.sync.remember(&account(url, user), &new.vf)?;
            self.sync
                .activate_server(url, user, &token, Key(new.master))
        };
        let made_here = (self.sync).made_here(&account(url, user), &new.vf.verifier);
        match made_here {
            // The account exists now: never lose its recovery key over a later failure.
            Some(key) => Ok(Some(self.with_key(key, finish()))),
            None => {
                finish()?;
                self.sync_now()?;
                Ok(None)
            }
        }
    }

    /// `recovery`, of an account made here: whatever failed since goes to the status.
    fn with_key(&self, recovery: String, done: Res<()>) -> String {
        match done {
            Ok(()) => self.sync_soon(),
            Err(e) => self.sync.status.lock().unwrap().error = Some(e),
        }
        recovery
    }

    /// Copies this device's folder files to the server, then one round there so images upload.
    fn move_to_server(&self, folder: &str, url: &str, token: &str, master: &Key) -> Res<()> {
        let store = self.sync.store(url, token);
        // Held for the whole move: a folder round during the image upload would send an edit
        // to the folder only and leave a gap in this device's files on the server.
        let mut active = self.sync.active.lock().unwrap();
        self.lock_vault()
            .move_sync(&FolderStore::new(Path::new(folder)), &store, master)
            .map_err(err)?;
        self.round(&store, master).map_err(err)?;
        // Moved: no folder round may run before the caller activates the server.
        // ponytail: if activation then fails, sync stays off until restart restores the config.
        *active = None;
        Ok(())
    }

    /// Signs in and unlocks the account's `vault.json`; changes nothing on this device.
    fn server_auth(&self, url: &str, user: &str, password: &str) -> Res<Auth> {
        let client = self.sync.client(url);
        let (salt, kdf, _) = client.prelogin(user)?;
        // Refuses weak key settings: a server must not make `auth_key` cheap to guess.
        let keys = AccountKeys::derive(password, &salt, kdf).map_err(err)?;
        let id = self.lock_vault().sync_device_id().map_err(err)?;
        let token = client.login(user, &keys.auth_key, &self.sync.device_name, &id)?;
        let store = self.sync.store(url, &token);
        let vf = fetch_vault(&store, self.sync.seen_generation(&account(url, user)))?;
        if vf.salt != salt || (vf.kdf.m_kib, vf.kdf.t, vf.kdf.p) != (kdf.m_kib, kdf.t, kdf.p) {
            return Err("the server's vault.json doesn't match its sign-in settings".into());
        }
        let master = vf
            .unlock_account(&keys.wrap_key)
            .map_err(|_| "the server's vault.json doesn't open with this password".to_string())?;
        Ok(Auth {
            vf,
            master,
            token,
            auth_key: keys.auth_key,
        })
    }

    /// After `server_auth`: goes over to that account and does the first round there. Returns
    /// the recovery key if a /setup from here made the account and nobody saved its key yet.
    /// `just_made`: a moment ago, so nobody else can be in it.
    fn server_join(
        &self,
        url: &str,
        user: &str,
        auth: Auth,
        folder: Option<&(String, [u8; 32])>,
        just_made: bool,
    ) -> Res<Option<String>> {
        let made_here = (self.sync).made_here(&account(url, user), &auth.vf.verifier);
        // Just made and empty: its key doesn't wait for the first round.
        let empty = just_made && made_here.is_some();
        let switched = self.server_switch(url, user, auth, folder);
        let joined = switched.and_then(|moved| match moved || empty {
            true => Ok(()),
            false => self.catch_up(),
        });
        match made_here {
            Some(key) => Ok(Some(self.with_key(key, joined))),
            None => joined.map(|()| None),
        }
    }

    /// The first rounds on an account that was there before.
    fn catch_up(&self) -> Res<()> {
        self.sync_now()?;
        // Its files may have been deleted while it was signed out (revoked): publish
        // everything again so devices behind on them, and new ones, still get it all.
        self.snapshot_now()?;
        // ponytail: merged once, after the first round; if that round fails the merge is skipped.
        if self.lock_vault().merge_same_name_notebooks().map_err(err)? > 0 {
            self.sync_now()?;
            self.listener.notes_changed();
        }
        Ok(())
    }

    /// Moves this device's folder vault (`true`) or joins as a device, then switches.
    fn server_switch(
        &self,
        url: &str,
        user: &str,
        auth: Auth,
        folder: Option<&(String, [u8; 32])>,
    ) -> Res<bool> {
        let Auth {
            vf,
            master,
            mut token,
            auth_key,
        } = auth;
        let acct = account(url, user);
        let store = self.sync.store(url, &token);
        let login = |id: &str| {
            self.sync
                .client(url)
                .login(user, &auth_key, &self.sync.device_name, id)
        };
        // Signed in and unlocked: only now may the current target or the sync identity change.
        let st = self.sync_status();
        let same_account = st.server.as_deref() == Some(url) && st.user.as_deref() == Some(user);
        let moving = folder.is_some_and(|(_, key)| *key == master.0);
        if folder.is_some() {
            self.sync_now()?; // one last folder round
        }
        if let (true, Some((path, _))) = (moving, folder) {
            self.move_to_server(path, url, &token, &master)?;
        } else if !same_account && self.lock_vault().has_sync_history().map_err(err)? {
            // This device's sync history belongs to another vault or account: join as a new device.
            let id = waymark_core::new_id();
            let again = login(&id)?; // before leaving: a failure here changes nothing
            let _ = store.sign_out();
            self.leave_current_target();
            self.lock_vault().reset_sync_identity(&id).map_err(err)?;
            token = again;
        }
        self.sync.remember(&acct, &vf)?;
        self.sync.activate_server(url, user, &token, master)?;
        Ok(moving)
    }

    /// Signed-in devices, merged with the names devices write into their sync state.
    pub fn server_devices(&self) -> Res<Vec<DeviceInfo>> {
        let active = self.sync.active.lock().unwrap();
        let Some(Active {
            target: Target::Server { store, .. },
            key,
        }) = active.as_ref()
        else {
            return Err("not signed in to a Waymark server".into());
        };
        // Asked first, without the vault lock: an unreachable server must not hold up editing.
        let signed_in = store.signed_in_devices().map_err(err)?;
        let mut out = self.lock_vault().sync_devices(store, key).map_err(err)?;
        for d in signed_in {
            let seen = d.last_seen.saturating_mul(1000);
            match out.iter_mut().find(|o| o.id == d.id) {
                Some(o) => {
                    o.this_device |= d.this_device;
                    if o.last_seen == 0 {
                        o.name = d.name;
                    }
                    o.last_seen = o.last_seen.max(seen);
                }
                None => out.push(DeviceInfo {
                    id: d.id,
                    name: d.name,
                    last_seen: seen,
                    this_device: d.this_device,
                    version: None,
                }),
            }
        }
        out.sort_by_key(|d| std::cmp::Reverse(d.last_seen));
        Ok(out)
    }

    /// Signs another device out and deletes its files on the server (see `sync_forget_device`).
    /// It is signed out first, whatever comes after: it may be stolen.
    pub fn server_revoke_device(&self, id: &str) -> Res<()> {
        let s = self.signed_in()?;
        match self.sync.store(&s.url, &s.token).sign_out_device(id) {
            Ok(()) => gone_unread(self.forget_device(id).map_err(|e| {
                format!("The device is signed out. Its files stay on the server for now: {e}")
            })?),
            // An older server signs a device out only together with deleting its files.
            Err(StoreError::NotFound) => self.sync_forget_device(id),
            Err(e) => Err(err(e)),
        }
    }

    /// A snapshot of everything on the current target now.
    fn snapshot_now(&self) -> Res<()> {
        let active = self.sync.active.lock().unwrap();
        let a = active.as_ref().ok_or("sync is not set up")?;
        self.lock_vault()
            .write_snapshot_now(a.store(), &a.key)
            .map_err(err)
    }

    /// New account password; the master key and every device token stay.
    pub fn server_change_password(&self, old: &str, new: &str, sign_out_others: bool) -> Res<()> {
        check_new_password(new)?;
        let s = self.signed_in()?;
        let acct = account(&s.url, &s.user);
        let store = self.sync.store(&s.url, &s.token);
        let vf = fetch_vault(&store, self.sync.seen_generation(&acct))?;
        let old_keys = AccountKeys::derive(old, &vf.salt, vf.kdf).map_err(err)?;
        match vf.unlock_account(&old_keys.wrap_key) {
            Ok(m) if m.0 == s.master => {}
            _ => return Err("the current password is wrong".into()),
        }
        let mut next = vf.clone();
        let auth = next.rewrap_account(&Key(s.master), new);
        store.change_password(
            &old_keys.auth_key,
            &new_password(&next, auth),
            sign_out_others,
        )?;
        self.sync.remember(&acct, &next)
    }

    /// Forgot password: the recovery key opens the master key, then a new password is set.
    /// The second proof is the admin's `reset-login` code (which also fetches the account's
    /// `vault.json`) when one is given, else this device's token if it is signed in to that
    /// account. The code wins: a revoked device still holds its dead token.
    pub fn server_reset_password(
        &self,
        url: &str,
        user: &str,
        recovery_key: &str,
        new: &str,
        code: Option<&str>,
    ) -> Res<()> {
        check_new_password(new)?;
        let url = url.trim().trim_end_matches('/');
        // Server names are lowercase.
        let user = user.trim().to_lowercase();
        let user = user.as_str();
        let acct = account(url, user);
        let seen = self.sync.seen_generation(&acct);
        let token = self
            .signed_in()
            .ok()
            .filter(|s| s.url == url && s.user == user)
            .map(|s| s.token);
        let code = code.map(str::trim).filter(|c| !c.is_empty());
        let vf = match (&token, code) {
            (_, Some(c)) => {
                let vf: VaultFile =
                    serde_json::from_str(&self.sync.client(url).reset_vault(user, c)?)
                        .map_err(|_| "the server's vault.json is damaged".to_string())?;
                vf.check_newer_than(seen).map_err(err)?;
                vf
            }
            (Some(t), None) => fetch_vault(&self.sync.store(url, t), seen)?,
            (None, None) => {
                return Err(
                    "ask the server's admin for a reset code (waymark-server reset-login)".into(),
                );
            }
        };
        let master = vf
            .unlock_recovery(recovery_key)
            .map_err(|_| "wrong recovery key".to_string())?;
        let proof = VaultFile::reset_proof_for(&master);
        let mut next = vf.clone();
        let auth = next.rewrap_account(&master, new);
        let np = new_password(&next, auth);
        match (&token, code) {
            (_, Some(c)) => self.sync.client(url).reset_password(user, &proof, c, &np)?,
            (Some(t), None) => self.sync.store(url, t).reset_password(user, &proof, &np)?,
            (None, None) => unreachable!("returned above"),
        }
        self.sync.remember(&acct, &next)
    }

    /// The recovery key of an account made here, until the person says they saved it. Asked at
    /// launch: Waymark may have ended with it on the screen.
    pub fn unsaved_recovery_key(&self) -> Option<UnsavedKey> {
        let waiting = self.sync.waiting.lock().unwrap();
        waiting.iter().find_map(|(acct, w)| {
            let (server, user) = acct.rsplit_once('|')?;
            let p = w.keys.iter().find(|p| p.made)?;
            Some(UnsavedKey {
                key: p.recovery.clone(),
                server: server.into(),
                user: user.into(),
            })
        })
    }

    /// The person saved this recovery key: nothing of it stays here.
    pub fn recovery_key_saved(&self, key: &str) {
        let acct = {
            let waiting = self.sync.waiting.lock().unwrap();
            let mut all = waiting.iter();
            all.find(|(_, w)| w.keys.iter().any(|p| p.recovery == key))
                .map(|(acct, _)| acct.clone())
        };
        if let Some(acct) = acct {
            // Another one may still wait: the account was removed and made again.
            (self.sync).keys(&acct, |keys| keys.retain(|p| p.recovery != key));
        }
    }

    /// Whether quitting would lose a recovery key: one waits that the keychain didn't take.
    pub fn recovery_key_at_risk(&self) -> bool {
        let waiting = self.sync.waiting.lock().unwrap();
        waiting.values().any(|w| !w.kept && !w.keys.is_empty())
    }

    /// Tests: a short stall timeout for the server clients made from now on.
    #[doc(hidden)]
    pub fn set_server_stall_timeout(&self, stall: std::time::Duration) {
        self.sync.net.lock().unwrap().stall = stall;
    }

    /// Event-listener threads started so far (tests: reconnects reuse the thread).
    #[doc(hidden)]
    pub fn server_events_started(&self) -> usize {
        self.sync.events_started.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_is_said_in_one_line() {
        let say = |names: &[&str], skipped| {
            problem(&SyncReport {
                unreadable: names.iter().map(|n| n.to_string()).collect(),
                skipped,
                ..Default::default()
            })
            .unwrap_or_default()
        };
        assert_eq!(say(&[], 0), "");
        assert_eq!(say(&[], 2), "2 synced file(s) could not be read yet");
        let one = "Couldn't read the note “A” on this computer.";
        assert_eq!(say(&["A"], 0), format!("{one} The rest is synced."));
        assert_eq!(
            say(&["A"], 2),
            format!("{one} 2 synced file(s) could not be read yet.")
        );
        let both = problem(&SyncReport {
            unreadable: vec!["A".into()],
            stuck: Some("“B” can't be removed".into()),
            ..Default::default()
        });
        assert_eq!(both.unwrap(), format!("{one} “B” can't be removed."));
        let mut left = SyncReport {
            readable: vec!["A".into()],
            ..Default::default()
        };
        let copy = "Couldn't remove the readable copy of “A” on this computer.";
        assert_eq!(problem(&left).unwrap(), copy);
        left.skipped = 2;
        let files = "2 synced file(s) could not be read yet.";
        assert_eq!(problem(&left).unwrap(), format!("{copy} {files}"));
        left.unreadable = vec!["A".into()];
        assert_eq!(problem(&left).unwrap(), format!("{one} {copy} {files}"));
        left.readable.push("B".into());
        let copies = "Couldn't remove the readable copies of “A” and “B” on this computer.";
        assert_eq!(problem(&left).unwrap(), format!("{one} {copies} {files}"));
        for (names, text) in [
            (&["A", "B"][..], "“A” and “B”"),
            (&["A", "B", "C"], "“A”, “B” and “C”"),
            (&["A", "B", "C", "D", "E"], "“A”, “B”, “C” and 2 more"),
        ] {
            let all = format!("Couldn't read the notes {text} on this computer.");
            assert_eq!(say(names, 0), format!("{all} The rest is synced."));
        }
    }
}
