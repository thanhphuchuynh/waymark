//! Sync settings and scheduling for the desktop app. The engine lives in `waymark_core::sync`.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use waymark_core::crypto::{KdfParams, Key, VaultFile};
use waymark_core::{Folder, SyncReport, now_ms};

type Res<T> = Result<T, String>;
const KEYCHAIN_SERVICE: &str = "app.waymark.desktop";
const INTERVAL_MS: i64 = 30_000;
const AFTER_EDIT_MS: i64 = 5_000;

struct Active {
    folder: Folder,
    key: Key,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    folder: Option<String>,
    /// A folder is configured but its key isn't available (keychain empty): ask for the passphrase.
    locked: bool,
    last_sync: Option<i64>,
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Config {
    folder: String,
}

pub struct SyncCtl {
    active: Mutex<Option<Active>>,
    status: Mutex<SyncStatus>,
    /// Start of the last round, successful or not: a failing round waits like a good one.
    attempted: Mutex<i64>,
    config_path: PathBuf,
    /// Off for tests and WAYMARK_DATA_DIR libraries: never touch the user's real keychain there.
    use_keychain: bool,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn vault_json(folder: &str) -> PathBuf {
    Path::new(folder).join("vault.json")
}

/// Temp file + rename: a cloud client never uploads a half-written vault.json.
fn write_vault_json(folder: &str, vf: &VaultFile) -> Res<()> {
    let tmp = Path::new(folder).join(".vault.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(vf).expect("json")).map_err(err)?;
    std::fs::rename(&tmp, vault_json(folder)).map_err(err)
}

/// This computer's name as the OS reports it (e.g. "Alices-MacBook"), for the devices list.
fn device_name() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|h| h.trim().trim_end_matches(".local").to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| format!("Waymark on {}", std::env::consts::OS))
}

impl SyncCtl {
    pub fn load(data_dir: &Path, use_keychain: bool) -> SyncCtl {
        let ctl = SyncCtl {
            active: Mutex::new(None),
            status: Mutex::new(SyncStatus::default()),
            attempted: Mutex::new(0),
            config_path: data_dir.join("sync-config.json"),
            use_keychain,
        };
        if let Some(cfg) = std::fs::read(&ctl.config_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Config>(&b).ok())
        {
            let key = use_keychain
                .then(|| {
                    keyring::Entry::new(KEYCHAIN_SERVICE, &cfg.folder)
                        .ok()?
                        .get_secret()
                        .ok()
                })
                .flatten()
                .and_then(|b| <[u8; 32]>::try_from(b).ok());
            let mut st = ctl.status.lock().unwrap();
            st.folder = Some(cfg.folder.clone());
            st.locked = key.is_none();
            if let Some(k) = key {
                *ctl.active.lock().unwrap() = Some(Active {
                    folder: Folder::new(Path::new(&cfg.folder)),
                    key: Key(k),
                });
            }
        }
        ctl
    }

    fn activate(&self, folder: &str, key: Key) -> Res<()> {
        std::fs::write(
            &self.config_path,
            serde_json::to_vec(&Config {
                folder: folder.into(),
            })
            .expect("json"),
        )
        .map_err(err)?;
        if self.use_keychain
            && let Err(e) =
                keyring::Entry::new(KEYCHAIN_SERVICE, folder).and_then(|en| en.set_secret(&key.0))
        {
            // Still works this session; the passphrase will be asked for again next launch.
            eprintln!("waymark: keychain unavailable: {e}");
        }
        *self.active.lock().unwrap() = Some(Active {
            folder: Folder::new(Path::new(folder)),
            key,
        });
        *self.status.lock().unwrap() = SyncStatus {
            folder: Some(folder.into()),
            ..Default::default()
        };
        Ok(())
    }
}

/// Runs one round now. Emits `waymark://synced` when other devices' changes arrived.
pub fn run<R: Runtime>(app: &AppHandle<R>) -> Res<SyncReport> {
    let ctl = app.state::<SyncCtl>();
    let active = ctl.active.lock().unwrap();
    let Some(a) = active.as_ref() else {
        return Err("sync is not set up".into());
    };
    let started = now_ms();
    *ctl.attempted.lock().unwrap() = started;
    let result = app
        .state::<crate::commands::VaultState>()
        .lock()
        .map_err(err)?
        .sync(&a.folder, &a.key, &device_name());
    let mut st = ctl.status.lock().unwrap();
    match &result {
        Ok(r) => {
            st.last_sync = Some(started);
            st.error = (r.skipped > 0).then(|| {
                format!(
                    "{} file(s) in the sync folder could not be read yet",
                    r.skipped
                )
            });
            if r.received > 0 {
                let _ = app.emit("waymark://synced", ());
            }
        }
        Err(e) => st.error = Some(e.to_string()),
    }
    result.map_err(err)
}

/// Called every ~second by the background thread: sync 5 s after an edit pause, and every 30 s.
pub fn tick<R: Runtime>(app: &AppHandle<R>) {
    let Some(ctl) = app.try_state::<SyncCtl>() else {
        return;
    };
    if ctl.active.lock().unwrap().is_none() {
        return;
    }
    let last = ctl
        .status
        .lock()
        .unwrap()
        .last_sync
        .unwrap_or(0)
        .max(*ctl.attempted.lock().unwrap());
    let edited = app
        .state::<crate::commands::VaultState>()
        .lock()
        .ok()
        .and_then(|v| v.last_update().ok())
        .unwrap_or(0);
    let now = now_ms();
    if now - last >= INTERVAL_MS || (edited > last && now - edited >= AFTER_EDIT_MS) {
        let _ = run(app);
    }
}

#[tauri::command]
pub fn sync_status(ctl: State<SyncCtl>) -> SyncStatus {
    ctl.status.lock().unwrap().clone()
}

/// Whether `folder` already holds a Waymark vault (join it) or not (set one up).
#[tauri::command]
pub fn sync_inspect(folder: String) -> bool {
    vault_json(&folder).exists()
}

/// New sync vault in an empty folder. Returns the recovery key, to show once.
#[tauri::command(async)]
pub fn sync_setup<R: Runtime>(
    app: AppHandle<R>,
    ctl: State<SyncCtl>,
    folder: String,
    passphrase: String,
) -> Res<String> {
    if passphrase.chars().count() < 8 {
        return Err("use a passphrase of at least 8 characters".into());
    }
    if sync_inspect(folder.clone()) {
        return Err("this folder already holds a Waymark vault: unlock it instead".into());
    }
    // vault.json may be a cloud placeholder (iCloud "Optimize storage") or still downloading.
    let f = Path::new(&folder);
    if ["devices", "snapshots", "blobs", ".vault.json.icloud"]
        .iter()
        .any(|n| f.join(n).exists())
    {
        return Err("this folder already holds Waymark data, but its vault.json isn't downloaded yet: wait for your cloud app to finish, then unlock it".into());
    }
    let (vf, key, recovery) = VaultFile::create(&passphrase, KdfParams::default());
    write_vault_json(&folder, &vf)?;
    ctl.activate(&folder, key)?;
    run(&app)?;
    Ok(recovery)
}

/// Joins an existing vault with its passphrase or recovery key.
#[tauri::command(async)]
pub fn sync_unlock<R: Runtime>(
    app: AppHandle<R>,
    ctl: State<SyncCtl>,
    folder: String,
    secret: String,
) -> Res<()> {
    let vf: VaultFile =
        serde_json::from_slice(&std::fs::read(vault_json(&folder)).map_err(err)?).map_err(err)?;
    let key = vf
        .unlock(&secret)
        .or_else(|_| vf.unlock_recovery(&secret))
        .map_err(|_| "wrong passphrase or recovery key".to_string())?;
    ctl.activate(&folder, key)?;
    run(&app).map(|_| ())
}

#[tauri::command(async)]
pub fn sync_now<R: Runtime>(app: AppHandle<R>) -> Res<SyncReport> {
    run(&app)
}

/// Stops syncing on this device. Local notes and the folder are left as they are.
#[tauri::command]
pub fn sync_disconnect(ctl: State<SyncCtl>) -> Res<()> {
    let folder = ctl.status.lock().unwrap().folder.take();
    *ctl.active.lock().unwrap() = None;
    *ctl.status.lock().unwrap() = SyncStatus::default();
    let _ = std::fs::remove_file(&ctl.config_path);
    if let (true, Some(f)) = (ctl.use_keychain, folder) {
        let _ = keyring::Entry::new(KEYCHAIN_SERVICE, &f).and_then(|e| e.delete_credential());
    }
    Ok(())
}

/// Re-wraps the master key: nothing is re-encrypted, other devices keep working.
#[tauri::command(async)]
pub fn change_passphrase(ctl: State<SyncCtl>, old: String, new: String) -> Res<()> {
    if new.chars().count() < 8 {
        return Err("use a passphrase of at least 8 characters".into());
    }
    let folder = ctl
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
        .unlock(&old)
        .map_err(|_| "the current passphrase is wrong".to_string())?;
    vf.rewrap(&master, &new);
    write_vault_json(&folder, &vf)
}

/// Devices syncing through the folder, newest first.
#[tauri::command(async)]
pub fn sync_devices<R: Runtime>(app: AppHandle<R>) -> Res<Vec<waymark_core::DeviceInfo>> {
    let ctl = app.state::<SyncCtl>();
    let active = ctl.active.lock().unwrap();
    let a = active.as_ref().ok_or("sync is not set up")?;
    app.state::<crate::commands::VaultState>()
        .lock()
        .map_err(err)?
        .sync_devices(&a.folder, &a.key)
        .map_err(err)
}

/// Removes another device's files from the sync folder.
#[tauri::command(async)]
pub fn sync_forget_device<R: Runtime>(app: AppHandle<R>, id: String) -> Res<()> {
    let ctl = app.state::<SyncCtl>();
    let active = ctl.active.lock().unwrap();
    let a = active.as_ref().ok_or("sync is not set up")?;
    app.state::<crate::commands::VaultState>()
        .lock()
        .map_err(err)?
        .forget_device(&a.folder, &id)
        .map_err(err)
}
