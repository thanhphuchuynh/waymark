//! What both Waymark apps run around the vault: the vault lock, the agent endpoint, autosave,
//! and sync and export scheduling. The Tauri app and the Mac app (through `waymark-ffi`) share it.
mod events;
mod export;
pub mod import;
pub mod inkdrop;
mod server_store;
mod sync;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use waymark_core::{Error, NoteMeta, Vault, now_ms};

pub use server_store::{
    DEFAULT_MAX_UPLOAD, Net, NewPassword, STALL_TIMEOUT, ServerClient, ServerDevice, ServerStore,
    SetupError, SetupRequest,
};
pub use sync::{SyncStatus, UnsavedKey};

pub struct Options {
    /// Keychain service for the sync key; `None` never touches the keychain (tests, WAYMARK_DATA_DIR).
    pub keychain_service: Option<String>,
    /// How long to wait for `waymark-mcp` to finish a call that holds the vault lock.
    pub lock_wait: Duration,
    /// Serve `waymark-mcp` tool calls while open (desktop only).
    pub agent_endpoint: bool,
    /// The background loop runs sync rounds; `false` when the app calls `sync_tick` itself.
    pub auto_sync: bool,
    /// Name in the devices list and in a note's history; `None` uses the hostname.
    pub device_name: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            keychain_service: None,
            lock_wait: Duration::from_secs(5),
            agent_endpoint: true,
            auto_sync: true,
            device_name: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Local,
    Sync,
    Agent,
}

/// Told about changes the UI didn't make itself. Called with no lock held.
pub trait Listener: Send + Sync {
    fn note_changed(&self, id: &str, source: Source);
    fn notes_changed(&self);
    fn sync_status_changed(&self, status: &SyncStatus);
}

#[derive(Debug)]
pub enum OpenError {
    /// Another Waymark app (or `waymark-mcp` mid-call) holds the vault.
    VaultInUse,
    Other(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::VaultInUse => f.write_str("Waymark is open in another app"),
            OpenError::Other(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for OpenError {}

const READ_ONLY_TOOLS: [&str; 5] = [
    "search_notes",
    "read_note",
    "list_notebooks",
    "list_tags",
    "list_templates",
];

pub struct Runtime {
    vault: Arc<Mutex<Vault>>,
    listener: Arc<dyn Listener>,
    sync: sync::SyncCtl,
    export: export::ExportCtl,
    imports: import::Imports,
    save_error: Mutex<Option<String>>,
    started: AtomicBool,
    auto_sync: bool,
    agent_running: bool,
    _lock: File,
}

impl Runtime {
    /// Takes the vault lock (waiting up to `lock_wait`), opens the vault and starts the agent
    /// endpoint. Call `start` to run autosave, sync and export in the background.
    pub fn open(
        dir: &Path,
        opts: Options,
        listener: Arc<dyn Listener>,
    ) -> Result<Runtime, OpenError> {
        let lock = match waymark_core::agent::lock_vault_waiting(dir, opts.lock_wait) {
            Ok(f) => f,
            Err(Error::Locked(_)) => return Err(OpenError::VaultInUse),
            Err(e) => return Err(OpenError::Other(e.to_string())),
        };
        let mut vault = Vault::open(dir).map_err(|e| OpenError::Other(e.to_string()))?;
        // Before any edit, an agent's included: a name is recorded once per opened note.
        let device_name = opts.device_name.unwrap_or_else(sync::device_name);
        vault.set_device_name(&device_name);
        let vault = Arc::new(Mutex::new(vault));
        let (v, l) = (vault.clone(), listener.clone());
        // Agents (waymark-mcp) send tool calls here while the app runs; writes refresh the UI.
        let agent_running = opts.agent_endpoint
            && waymark_core::agent::serve(dir, move |agent, tool, args| {
                let out = waymark_core::tools::call_as(
                    &mut v.lock().unwrap_or_else(|p| p.into_inner()),
                    agent,
                    tool,
                    args,
                );
                if !READ_ONLY_TOOLS.contains(&tool) {
                    let id = args["id"].as_str().map(String::from).or_else(|| {
                        out.as_ref()
                            .ok()
                            .and_then(|s| s.strip_prefix("Created note "))
                            .map(String::from)
                    });
                    match id {
                        Some(id) => l.note_changed(&id, Source::Agent),
                        None => l.notes_changed(),
                    }
                }
                out
            })
            .inspect_err(|e| eprintln!("waymark: agent endpoint unavailable: {e}"))
            .is_ok();
        let sync = sync::SyncCtl::load(dir, opts.keychain_service, device_name);
        if let Some(key) = sync.key() {
            let mut v = vault.lock().unwrap_or_else(|p| p.into_inner());
            v.hold_sync_key(&key);
        }
        Ok(Runtime {
            sync,
            auto_sync: opts.auto_sync,
            export: export::ExportCtl::load(dir),
            imports: import::Imports::new(vault.clone()),
            agent_running,
            vault,
            listener,
            save_error: Mutex::new(None),
            started: AtomicBool::new(false),
            _lock: lock,
        })
    }

    /// Whether agents can reach the vault through this app: the endpoint started.
    pub fn agent_running(&self) -> bool {
        self.agent_running
    }

    pub fn vault(&self) -> Arc<Mutex<Vault>> {
        self.vault.clone()
    }

    pub fn imports(&self) -> &import::Imports {
        &self.imports
    }

    fn lock_vault(&self) -> std::sync::MutexGuard<'_, Vault> {
        self.vault.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Every 500 ms: save in-memory edits (a crash loses at most that much typing), lock
    /// idle locked notes, run sync when due (with `auto_sync`), refresh the export mirror when edits settled. Runs until the process ends.
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let rt = Arc::downgrade(self);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let Some(rt) = rt.upgrade() else { return };
                rt.save(Vault::flush_on_timer);
                rt.lock_tick();
                if rt.auto_sync {
                    rt.sync_tick();
                }
                rt.export_tick(false);
            }
        });
    }

    /// Writes edits still held in memory and refreshes the export mirror. Call on quit.
    /// A failure is left in `save_error`: the app can still ask before it exits.
    /// Server requests stop first: a round stuck on the network ends at its current
    /// request's stall timeout instead of retrying while the vault lock is held.
    pub fn shutdown(&self) {
        self.sync.cancel();
        let saved = self.lock_vault().flush();
        if let Err(e) = &saved {
            eprintln!("waymark: could not save on exit: {e}");
        }
        self.set_save_error(saved.err());
        self.export_tick(true);
    }

    /// Writes in-memory edits to disk; a failure is kept for `save_error` instead of being dropped.
    pub fn autosave(&self) {
        self.save(Vault::flush);
    }

    fn save(&self, flush: fn(&mut Vault) -> Result<(), Error>) {
        let mut v = self.lock_vault();
        if v.has_unsaved() {
            self.set_save_error(flush(&mut v).err());
        }
    }

    fn set_save_error(&self, error: Option<Error>) {
        *self.save_error.lock().unwrap_or_else(|p| p.into_inner()) =
            error.map(|e| format!("Couldn't save your notes: {e}"));
    }

    /// After a save that worked: an older failure is over, unless something is still held.
    fn clear_save_error(&self, v: &Vault) {
        if !v.has_unsaved() {
            self.set_save_error(None);
        }
    }

    /// Locks locked notes left unused for `LOCK_IDLE_MS`.
    pub fn lock_tick(&self) {
        {
            let mut v = self.lock_vault();
            match v.lock_if_idle(now_ms()) {
                Ok(false) => return,
                Ok(true) => self.clear_save_error(&v),
                // It locked all the same: only saving failed.
                Err(e) => self.set_save_error(Some(e)),
            }
        }
        self.listener.notes_changed();
    }

    /// Locks locked notes now. They lock even when this returns a failure to save.
    pub fn lock_now(&self) -> Result<(), Error> {
        let saved = {
            let mut v = self.lock_vault();
            let saved = v.lock_now();
            if saved.is_ok() {
                self.clear_save_error(&v);
            }
            saved
        };
        self.listener.notes_changed();
        saved
    }

    /// `Vault::lock_note`, refused while a syncing device is too old to know locked notes.
    pub fn lock_note(&self, id: &str) -> Result<NoteMeta, Error> {
        let old = self.lock_blockers().map_err(Error::Invalid)?;
        if !old.is_empty() {
            return Err(Error::Invalid(format!(
                "Update Waymark on {} before locking notes",
                old.join(", ")
            )));
        }
        self.lock_vault().lock_note(id)
    }

    /// `Vault::set_up_lock`. `vault_recovery` is the sync vault's recovery key, so that it opens
    /// locked notes too: checked first. Without it, returns a new one to show once.
    pub fn set_up_lock(
        &self,
        password: &str,
        hint: Option<&str>,
        vault_recovery: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if let Some(rk) = vault_recovery {
            self.sync.check_recovery_key(rk).map_err(Error::Invalid)?;
        }
        self.lock_vault()
            .set_up_lock(password, hint, vault_recovery)
    }

    /// Last autosave error, until a save succeeds.
    pub fn save_error(&self) -> Option<String> {
        self.save_error.lock().ok().and_then(|g| g.clone())
    }

    /// Re-export the mirror now (`now`) or only when edits happened and have settled.
    pub fn export_tick(&self, now: bool) {
        self.export.tick(&mut self.lock_vault(), now);
    }

    pub fn export_markdown(
        &self,
        folder: &Path,
        mirror: bool,
    ) -> Result<waymark_core::ExportReport, String> {
        self.export.export(&mut self.lock_vault(), folder, mirror)
    }

    pub fn export_status(&self) -> Option<PathBuf> {
        self.export.mirror()
    }

    pub fn export_stop_mirror(&self) -> Result<(), String> {
        self.export.stop()
    }
}
