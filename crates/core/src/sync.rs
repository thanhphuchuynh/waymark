//! Sync: each device appends sealed change files to `devices/<id>/<seq>.bin`
//! and imports everyone else's. Loro merges; files never conflict because each
//! device writes only its own directory.
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use loro::json::MapOp;
use loro::{
    ContainerID, ContainerTrait, ExportMode, Frontiers, ID, IdSpan, JsonOpContent, LoroDoc,
    LoroValue, VersionVector,
};
use serde::{Deserialize, Serialize};

use crate::crypto::{Key, keyed_hash, open, seal};
use crate::images::{media_aad, sha256_hex};
use crate::last_word::{COPIED, History, commit_copied, last_words, unjudged};
use crate::note::{META_KEYS, MetaFields, as_str, loro_err, token};
use crate::store::{pending_gen, write_atomic};
use crate::vault::{Waits, locked_aad, pending_aad, plain_doc, read_workspace};
use crate::{
    Error, MetaPatch, NewNote, NoteDoc, NoteMeta, PendingKind, Result, StoreError, SyncStore,
    TextChange, Vault, new_id, now_ms,
};

/// A device writes a full snapshot every this many of its own change files, then prunes what it covers.
pub const SNAPSHOT_EVERY: u64 = 50;

/// `SyncState::version`; `exported` of an older one can't be trusted.
const STATE_VERSION: u32 = 1;

/// The image blobs a round found to move. `run` moves them; it needs no vault lock, so a
/// caller can let editing go on meanwhile.
#[must_use]
pub struct ImageWork {
    device_id: String,
    images: PathBuf,
    /// Where sealed media of locked notes live (`media/<blob id>.locked`).
    media_dir: PathBuf,
    /// (blob id, image hash) to upload.
    up: Vec<(String, String)>,
    /// Blob ids to download.
    down: Vec<String>,
    /// Blob ids of sealed media files to upload, as they are (already sealed with a lock key).
    up_locked: Vec<String>,
    /// Sealed media to download, and whether the key of a note listing it is held.
    down_locked: Vec<(String, bool)>,
    /// The held lock keys.
    held: Vec<Key>,
}

/// The blob name hides the image hash: without the key nobody can test for a known picture.
fn blob_id(key: &Key, hash: &str) -> String {
    crate::images::sha256_hex(&[&key.0, hash.as_bytes()])
}

/// A blob's bytes, opened with the vault key; `None` (counted as skipped) if it is gone since
/// the listing, still uploading or damaged: retried next round.
fn fetch_blob(
    store: &dyn SyncStore,
    key: &Key,
    id: &str,
    report: &mut SyncReport,
) -> Result<Option<Vec<u8>>> {
    let rel = format!("blobs/{id}.bin");
    let opened = match store.read(&rel) {
        Ok(sealed) => open(key, rel.as_bytes(), &sealed).ok(),
        Err(StoreError::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    if opened.is_none() {
        report.skipped += 1;
    }
    Ok(opened)
}

impl ImageWork {
    /// Uploads and downloads each blob; `done(device_id, blob_id)` records one (call
    /// `Vault::image_synced`, taking the vault lock just for that).
    pub fn run(
        self,
        store: &dyn SyncStore,
        key: &Key,
        report: &mut SyncReport,
        mut done: impl FnMut(&str, &str) -> Result<()>,
    ) -> Result<()> {
        let locked_path = |id: &str| self.media_dir.join(format!("{id}.locked"));
        let uploads = self.up.iter().map(|(id, hash)| {
            let bytes = crate::images::read_media(&self.images, hash).map(|(b, _)| b);
            (id, bytes.ok())
        });
        let locked_uploads = (self.up_locked.iter()).map(|id| (id, fs::read(locked_path(id)).ok()));
        for (id, bytes) in uploads.chain(locked_uploads) {
            let Some(bytes) = bytes else {
                report.skipped += 1;
                continue;
            };
            let rel = format!("blobs/{id}.bin");
            store.write(&rel, &seal(key, rel.as_bytes(), &bytes))?;
            done(&self.device_id, id)?;
        }
        for id in &self.down {
            let Some(bytes) = fetch_blob(store, key, id, report)? else {
                continue;
            };
            // A blob that isn't an image or recording, or doesn't match its name is skipped, never fatal.
            match crate::images::store_media(&self.images, &bytes) {
                Ok((hash, _)) if blob_id(key, &hash) == *id => done(&self.device_id, id)?,
                _ => report.skipped += 1,
            }
        }
        for (id, checkable) in &self.down_locked {
            let Some(sealed) = fetch_blob(store, key, id, report)? else {
                continue;
            };
            // With the lock key, the file must be the one its name says (under any held key: it
            // may be one since merged away); without it, the vault key's seal is all there is.
            let fits = !checkable
                || self.held.iter().any(|k| {
                    open(k, &media_aad(id), &sealed)
                        .is_ok_and(|b| keyed_hash(k, sha256_hex(&[&b]).as_bytes()) == *id)
                });
            if !fits {
                report.skipped += 1;
                continue;
            }
            fs::create_dir_all(&self.media_dir)?;
            write_atomic(&locked_path(id), &sealed)?;
            done(&self.device_id, id)?;
        }
        Ok(())
    }
}

/// Local, per-device sync bookkeeping (`sync.json` in the data dir; never synced).
#[derive(Default, Serialize, Deserialize)]
pub struct SyncState {
    pub device_id: String,
    pub seq: u64,
    pub read_upto: BTreeMap<String, u64>,
    /// Doc key (`workspace`, `note:<id>`) → version already sent or received, encoded.
    pub exported: BTreeMap<String, Vec<u8>>,
    /// Start of the last round that worked. Until one did, each round looks at every note.
    pub last_round_ms: i64,
    /// Image blobs already uploaded or downloaded (blob ids).
    #[serde(default)]
    pub blobs: BTreeSet<String>,
    /// Last image clean-up (Unix ms).
    #[serde(default)]
    pub last_gc_ms: i64,
    /// A note was locked: the next round writes a snapshot, so the plain copy leaves the folder.
    #[serde(default)]
    pub snapshot_due: bool,
    #[serde(default)]
    pub version: u32,
    /// By device, its first file with a change that waits here for one that hasn't come. The
    /// file is read and the change kept, but a snapshot covers only what comes before.
    #[serde(default)]
    pub waiting_from: BTreeMap<String, u64>,
    /// The store is another one than before: the next round reads every snapshot there.
    #[serde(default)]
    pub read_snapshots: bool,
    /// Own numbers kept for the snapshot that is due: they have no file, and others stop there
    /// until they find it (see `fill_gaps`).
    #[serde(default)]
    pub gaps: BTreeSet<u64>,
}

impl SyncState {
    /// Whether the plain note `id` holds changes this device neither sent nor received.
    pub(crate) fn lacks(&self, id: &str, doc: &NoteDoc) -> bool {
        !vv_of(self, &format!("note:{id}")).includes_vv(&doc.doc().oplog_vv())
    }

    /// `updates` to `key` came from another device: they needn't go out from here, whether they
    /// are in the document now or still wait. Just they are recorded: what was made here and
    /// never went out has to, as other devices can't apply what builds on it.
    fn received(&mut self, key: &str, updates: &[u8]) {
        if let Ok(meta) = LoroDoc::decode_import_blob_meta(updates, false) {
            self.known(key, &meta.partial_end_vv);
        }
    }

    /// Adds to what was sent or received of `key`.
    fn known(&mut self, key: &str, version: &VersionVector) {
        let mut all = vv_of(self, key);
        all.merge(version);
        self.exported.insert(key.into(), all.encode());
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    /// Change files written (0 or 1).
    pub sent: usize,
    /// Change files imported from other devices, and times snapshots brought something.
    pub received: usize,
    /// Files that could not be opened this round (still uploading, damaged, or another key).
    pub skipped: usize,
    /// Notes whose file here can't be read and couldn't be put right (see `Vault::repair`), by
    /// title, or by id if that isn't known.
    pub unreadable: Vec<String>,
    /// Titles of the locked notes whose plain file, or a damaged one, can't be removed here.
    pub readable: Vec<String>,
    /// The first note deleted for good that can't be removed here yet, and why.
    pub stuck: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct DeviceState {
    name: String,
    last_seen: i64,
    read_upto: BTreeMap<String, u64>,
    /// The app version that wrote this; none from versions before locked notes.
    #[serde(default)]
    version: Option<String>,
}

/// A device that syncs through the store, for the settings list.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    /// Unix ms of its last round; 0 if its state file can't be read.
    pub last_seen: i64,
    pub this_device: bool,
    /// The app version of its last round; `None` for one too old to say (or unreadable).
    pub version: Option<String>,
}

impl Vault {
    pub fn sync_devices(&self, store: &dyn SyncStore, key: &Key) -> Result<Vec<DeviceInfo>> {
        let me = self.store.read_sync_state()?.unwrap_or_default().device_id;
        let mut out: Vec<DeviceInfo> = store
            .devices()?
            .into_iter()
            .map(|id| {
                let rel = format!("devices/{id}/state");
                let ds = store
                    .read(&rel)
                    .ok()
                    .and_then(|b| open(key, rel.as_bytes(), &b).ok())
                    .and_then(|p| serde_json::from_slice::<DeviceState>(&p).ok());
                DeviceInfo {
                    this_device: id == me,
                    name: ds
                        .as_ref()
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| "Unknown device".into()),
                    last_seen: ds.as_ref().map(|d| d.last_seen).unwrap_or(0),
                    version: ds.and_then(|d| d.version),
                    id,
                }
            })
            .collect();
        out.sort_by_key(|d| std::cmp::Reverse(d.last_seen));
        Ok(out)
    }

    /// Removes another device's files from the store (it re-joins from snapshots if it ever
    /// syncs again). First they are read and a snapshot is written: what is in them stays, for
    /// devices that haven't read them and for new ones. If that fails, nothing is removed.
    /// Returns how many of its files were not read: a damaged or half delivered one, and those
    /// after it. They go too, as they may never get better.
    pub fn forget_device(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        device_name: &str,
        id: &str,
    ) -> Result<usize> {
        let me = self.store.read_sync_state()?.unwrap_or_default().device_id;
        if id == me || id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(Error::Invalid("not a device you can forget".into()));
        }
        let mut unread = vec![];
        loop {
            // Its images aren't among its files: they come with a later round.
            let _ = self.sync_round(store, key, device_name)?;
            self.write_snapshot_now(store, key)?;
            // Once more: a device still in use may have written something meanwhile.
            let read = self.own_sync_state()?.read_upto.get(id).copied();
            let mut left = store.list(&format!("devices/{id}"))?;
            left.retain(|n| {
                (n.trim_end_matches(".bin").parse::<u64>()).is_ok_and(|n| n > read.unwrap_or(0))
            });
            left.sort();
            if left == unread {
                break;
            }
            unread = left;
        }
        // What waits here for another device's change is in no snapshot, and soon in no file:
        // it goes out from here once it lands.
        let mut state = self.own_sync_state()?;
        for note in self.waits.keys() {
            state.exported.remove(&format!("note:{note}"));
            state.exported.remove(&format!("lnote:{note}"));
        }
        if self.workspace.waiting()?.is_some() {
            state.exported.remove("workspace");
        }
        self.store.write_sync_state(&state)?;
        store.remove_device(id)?;
        Ok(unread.len())
    }
}

fn file_name(seq: u64) -> String {
    format!("{seq:012}.bin")
}

/// A map, a key in it, and the value.
pub(crate) type Field = (ContainerID, String, LoroValue);

/// One write into a map of a document. `Null` also if the key was deleted.
#[derive(Clone)]
pub(crate) struct Write {
    pub(crate) map: ContainerID,
    pub(crate) key: String,
    pub(crate) value: LoroValue,
    pub(crate) deleted: bool,
    pub(crate) id: ID,
    /// Loro keeps the highest.
    pub(crate) at: (u32, u64),
    /// What it was made knowing.
    pub(crate) known: Frontiers,
    /// Loro cuts long ones, and `writes` does.
    pub(crate) change: ID,
    /// Of a copy: what `commit_copied` noted.
    pub(crate) copied: Option<String>,
    /// Copied by Lock Note, from its `gen` to its `base:`. Only `History` says so.
    pub(crate) lock: bool,
}

/// Operations read at a time. As JSON each takes up to some KB.
const PIECE: i32 = 1000;

/// Hands `each` all writes into maps since `from`, each device's in order. In pieces, so that the
/// text of a long history is never in memory at once. Commits what is written.
pub(crate) fn writes(doc: &LoroDoc, from: &VersionVector, mut each: impl FnMut(Write)) {
    doc.commit();
    for (&peer, &end) in doc.oplog_vv().iter() {
        let start = from.get(&peer).copied().unwrap_or(0);
        for at in (start..end).step_by(PIECE as usize) {
            for change in doc.export_json_in_id_span(IdSpan::new(peer, at, end.min(at + PIECE))) {
                let (id, deps) = (change.id, change.deps);
                let copied = change.msg.as_deref().and_then(|m| m.strip_prefix(COPIED));
                for (i, op) in change.ops.into_iter().enumerate() {
                    let (key, value, deleted) = match op.content {
                        JsonOpContent::Map(MapOp::Insert { key, value }) => (key, value, false),
                        JsonOpContent::Map(MapOp::Delete { key }) => (key, LoroValue::Null, true),
                        _ => continue,
                    };
                    let known = match i {
                        0 => deps.clone(),
                        _ => vec![ID::new(peer, op.counter - 1)],
                    };
                    each(Write {
                        map: op.container,
                        key,
                        value,
                        deleted,
                        id: ID::new(peer, op.counter),
                        at: (change.lamport + (op.counter - id.counter) as u32, peer),
                        known: known.into(),
                        change: id,
                        copied: copied.map(str::to_string),
                        lock: false,
                    });
                }
            }
            if end - start > PIECE {
                doc.compact_change_store(); // else Loro keeps all it decoded for this
            }
        }
    }
}

/// Whether each move into `notebook` that `here` has was known to one that left it: two devices can
/// take a note there, and one of them out again.
fn left(
    doc: &LoroDoc,
    history: &RefCell<History>,
    map: &ContainerID,
    here: &VersionVector,
    notebook: &LoroValue,
) -> bool {
    let mut history = history.borrow_mut();
    history.read(doc);
    let mut writes = history.of(map);
    writes.retain(|w| w.key == "notebook_id");
    let away = writes.iter().filter(|w| w.value != *notebook);
    let knew: Vec<_> = (away.filter_map(|w| doc.frontiers_to_vv(&w.known))).collect();
    writes.retain(|w| w.value == *notebook && w.copied.is_none() && !w.lock);
    (writes.iter())
        .filter(|w| here.includes_id(w.id))
        .all(|w| knew.iter().any(|k| k.includes_id(w.id)))
}

/// Change-file body: repeated `[u32 key len][key][u32 len][Loro updates]`.
fn encode(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![];
    for (k, v) in entries {
        for part in [k.as_bytes(), v.as_slice()] {
            out.extend((part.len() as u32).to_le_bytes());
            out.extend(part);
        }
    }
    out
}

fn decode(mut b: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let bad = || Error::Invalid("malformed change file".into());
    let take = |b: &mut &[u8]| -> Result<Vec<u8>> {
        let len = u32::from_le_bytes(b.get(..4).ok_or_else(bad)?.try_into().unwrap()) as usize;
        let v = b.get(4..4 + len).ok_or_else(bad)?.to_vec();
        *b = &b[4 + len..];
        Ok(v)
    };
    let mut out = vec![];
    while !b.is_empty() {
        let k = String::from_utf8(take(&mut b)?).map_err(|_| bad())?;
        out.push((k, take(&mut b)?));
    }
    Ok(out)
}

/// `lgen:<id>`: the lock generation the `lnote:<id>` entries after it were sealed under
/// (empty: unknown). A receiver can put one in a plain note only once that lock was removed.
fn lgen_entry(id: &str, lock_gen: Option<String>) -> (String, Vec<u8>) {
    (
        format!("lgen:{id}"),
        lock_gen.unwrap_or_default().into_bytes(),
    )
}

/// The note a `note:<id>` or `lnote:<id>` entry is for.
fn note_id(key: &str) -> Option<&str> {
    key.strip_prefix("note:")
        .or_else(|| key.strip_prefix("lnote:"))
}

fn vv_of(state: &SyncState, key: &str) -> VersionVector {
    state
        .exported
        .get(key)
        .and_then(|b| VersionVector::decode(b).ok())
        .unwrap_or_default()
}

/// Updates in `doc` not yet sent; `None` if there are none.
fn updates_since(doc: &LoroDoc, sent: &VersionVector) -> Option<Vec<u8>> {
    if sent.includes_vv(&doc.oplog_vv()) {
        return None;
    }
    doc.export(ExportMode::updates(sent)).ok()
}

/// Whether these are updates as Loro wrote them: damage to a note's file can be sealed with it.
fn decodes(updates: &[u8]) -> bool {
    LoroDoc::decode_import_blob_meta(updates, true).is_ok()
}

/// What a store has of some notes, by the file it is in: none has to be read twice.
#[derive(Default)]
pub(crate) struct Stored {
    ids: BTreeSet<String>,
    files: BTreeMap<String, Vec<StoredEntry>>,
}

/// A note's entry, with the lock generation its `lgen:` one gives.
type StoredEntry = (String, Vec<u8>, Option<String>);

/// Imports `updates`. What builds on a change that isn't here yet stays out of the document:
/// Loro keeps it in memory only, and adds it when that change comes. See `landed`.
fn import(doc: &LoroDoc, updates: &[u8]) -> Result<()> {
    doc.import(updates)
        .map(drop)
        .map_err(|e| Error::Loro(e.to_string()))
}

/// Whether all of `updates` is in `doc`. If not, it has to be kept on disk until it is.
pub(crate) fn landed(doc: &LoroDoc, updates: &[u8]) -> bool {
    LoroDoc::decode_import_blob_meta(updates, false)
        .is_ok_and(|meta| doc.oplog_vv().includes_vv(&meta.partial_end_vv))
}

impl Vault {
    /// Sync state with a device id assigned: one identity per vault, even if the caller then fails.
    fn own_sync_state(&self) -> Result<SyncState> {
        let mut state: SyncState = self.store.read_sync_state()?.unwrap_or_default();
        if state.device_id.is_empty() {
            state.device_id = new_id();
            self.store.write_sync_state(&state)?;
        }
        Ok(state)
    }

    /// This vault's identity on a sync store (assigned on first use).
    pub fn sync_device_id(&self) -> Result<String> {
        Ok(self.own_sync_state()?.device_id)
    }

    /// Whether this vault has synced anywhere (sent, read or exported anything).
    pub fn has_sync_history(&self) -> Result<bool> {
        let s = self.store.read_sync_state()?.unwrap_or_default();
        Ok(s.seq > 0 || !s.read_upto.is_empty() || !s.exported.is_empty())
    }

    /// Starts sync over under `device_id`: every local note and image is sent again and
    /// nobody's read position for the old id hides a file. For joining a store this vault's
    /// sync history doesn't belong to.
    pub fn reset_sync_identity(&mut self, device_id: &str) -> Result<()> {
        self.snapshots_read.clear();
        self.stored = Stored::default();
        self.store.write_sync_state(&SyncState {
            device_id: device_id.into(),
            ..Default::default()
        })
    }

    /// For syncing through another folder from now on: the next round that works writes a
    /// snapshot there, for new devices and for those behind (see `write_snapshot_now`), and
    /// reads every one. A device may have received there what never came here, and doesn't send
    /// it on.
    pub fn enter_sync_folder(&mut self) -> Result<()> {
        self.snapshots_read.clear(); // those were another folder's
        self.stored = Stored::default();
        if let Some(mut state) = self.store.read_sync_state()? {
            state.seq += 1;
            state.gaps = BTreeSet::from([state.seq]); // older ones were the other folder's
            state.snapshot_due = true;
            state.read_snapshots = true;
            self.store.write_sync_state(&state)?;
        }
        Ok(())
    }

    /// Copies this device's unpruned change files and state to `to`, then writes a snapshot there.
    /// The next round reads the others' (see `enter_sync_folder`).
    /// Idempotent: files already present on `to` with the same length are skipped.
    /// Sealed bytes are copied as they are: their AAD is the path, the same on both stores.
    pub fn move_sync(&mut self, from: &dyn SyncStore, to: &dyn SyncStore, key: &Key) -> Result<()> {
        self.flush()?;
        self.snapshots_read.clear(); // those were another store's
        // For the snapshot below, which reads every note too: `from` may have a damaged one whole.
        for id in self.store.note_ids()? {
            self.unread(&id);
        }
        self.read_stored(from, key)?;
        let mut state = self.own_sync_state()?;
        let dir = format!("devices/{}", state.device_id);
        for name in from.list(&dir)?.into_iter().chain(["state".to_string()]) {
            let rel = format!("{dir}/{name}");
            let bytes = match from.read(&rel) {
                Ok(bytes) => bytes,
                Err(StoreError::NotFound) => continue, // never synced, so no state file
                Err(e) => return Err(e.into()),
            };
            match to.read(&rel) {
                Ok(old) if old.len() == bytes.len() => {}
                Ok(_) | Err(StoreError::NotFound) => to.write(&rel, &bytes)?,
                Err(e) => return Err(e.into()),
            }
        }
        // Last, so it being there means an earlier move finished.
        let snap = format!("{}-{}", state.device_id, file_name(state.seq));
        if !to.list("snapshots")?.contains(&snap) {
            self.write_snapshot_now(to, key)?;
            state = self.own_sync_state()?;
        }
        state.read_snapshots = true;
        self.store.write_sync_state(&state)
    }

    /// A snapshot of everything on `store` now, under a number no change file has or gets. A
    /// device that read every file from here looks for that number next, finds only this, and
    /// reads it: it may lack what this one received from a third device.
    pub fn write_snapshot_now(&mut self, store: &dyn SyncStore, key: &Key) -> Result<()> {
        self.flush()?;
        let mut state = self.own_sync_state()?;
        self.skip_landed_files(store, &mut state)?;
        let due = state.snapshot_due;
        state.seq += 1;
        state.gaps.insert(state.seq);
        state.snapshot_due = true; // cut off here, the next round writes it: a gap stops others
        self.store.write_sync_state(&state)?;
        let written = self.write_snapshot(store, key, &mut state);
        // The caller hears of it. The rounds go on without one, unless they need it anyway.
        if written.is_err() && !due && self.fill_gaps(store, key, &mut state).is_ok() {
            state.snapshot_due = false;
            self.store.write_sync_state(&state)?;
        }
        written
    }

    /// Writes an empty change file under each number kept for a snapshot the store didn't take
    /// (no room for a big file), so that others read on. Nothing else ever gets that number: the
    /// snapshot may be there after all, its reply lost, and who read it skips the number.
    fn fill_gaps(&self, store: &dyn SyncStore, key: &Key, state: &mut SyncState) -> Result<()> {
        while let Some(n) = state.gaps.first().copied() {
            let rel = format!("devices/{}/{}", state.device_id, file_name(n));
            store.write(&rel, &seal(key, rel.as_bytes(), &encode(&[])))?;
            state.gaps.remove(&n);
        }
        Ok(())
    }

    /// One sync round against `store`: send local changes, import other devices' files,
    /// move images.
    pub fn sync(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        device_name: &str,
    ) -> Result<SyncReport> {
        let (mut report, images) = self.sync_round(store, key, device_name)?;
        images.run(store, key, &mut report, |dev, id| {
            self.image_synced(dev, id)
        })?;
        Ok(report)
    }

    /// `sync` without moving images: returns what to move, for `ImageWork::run`.
    pub fn sync_round(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        device_name: &str,
    ) -> Result<(SyncReport, ImageWork)> {
        // Opening locked notes to send or merge them is not use: the idle lock keeps its time.
        let idle = self.last_locked_use;
        let round = self.round(store, key, device_name);
        self.last_locked_use = idle;
        round
    }

    fn round(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        device_name: &str,
    ) -> Result<(SyncReport, ImageWork)> {
        self.late_key = Some(Key(key.0));
        self.flush()?;
        self.purge_deleted(); // also here: the round that brought the news may have failed
        self.fold_pending(Some(key))?;
        let mut state = self.own_sync_state()?;
        if state.version < STATE_VERSION {
            // Older builds could record as sent what never went out, which nothing here shows:
            // everything goes out once more. The number can be saved before a round has worked:
            // from here on `exported` is right, and `last_round_ms` says there's more to do.
            state.exported.clear();
            state.last_round_ms = 0;
            state.version = STATE_VERSION;
        }
        if state.last_round_ms == 0 {
            // From the first round on, the saved list of deleted notes counts (`keep_restored`). Not
            // again: a try without a connection would have the mirror folder exported.
            if !self.has_sync_history()? {
                self.save_workspace()?;
            }
            // Not by date alone: a locked note without its key goes out later, by its mark.
            self.index.mark_all_unsent()?;
        }
        // Also once per round: a record that came in a round cut short is converted here.
        self.convert_plain_copies(key, &mut state)?;
        let me = state.device_id.clone();
        let round_start = now_ms();
        let mut report = SyncReport::default();

        // 1. Send: everything changed since the last round, in one file.
        let mut entries = vec![];
        if let Some(u) = updates_since(self.workspace.doc(), &vv_of(&state, "workspace")) {
            entries.push(("workspace".to_string(), u));
        }
        // Every save of something to send marks its note. The dates are for a mark lost with the
        // index file (1 s margin: clock steps).
        for id in self.index.changed_since(state.last_round_ms - 1000)? {
            if self.workspace.is_purged(&id) {
                continue; // it can't be removed yet
            }
            // A locked note goes sealed with its lock key; without the key, nothing goes (its
            // metadata rides in the workspace).
            let locked = self.workspace.is_locked(&id);
            if locked && self.locked_key(&id).is_err() {
                continue;
            }
            let k = format!("{}note:{id}", if locked { "l" } else { "" });
            let sent = vv_of(&state, &k);
            let Ok(doc) = self.doc(&id) else { continue };
            let Some(u) = updates_since(doc.doc(), &sent) else {
                // Marked when it was received. (`None` can also be an export that failed.)
                if sent.includes_vv(&doc.doc().oplog_vv()) {
                    self.index.sent(&id)?;
                }
                continue;
            };
            if locked {
                let u = seal(self.locked_key(&id)?, &locked_aad(&id), &u);
                entries.push(lgen_entry(&id, self.workspace.locked_gen(&id)));
                entries.push((k, u));
            } else {
                entries.push((k, u));
            }
        }
        if !entries.is_empty() {
            self.skip_landed_files(store, &mut state)?;
            let rel = format!("devices/{me}/{}", file_name(state.seq + 1));
            store.write(&rel, &seal(key, rel.as_bytes(), &encode(&entries)))?;
            state.seq += 1;
            report.sent = 1;
        }
        self.mark_exported(&mut state, entries.iter().map(|(k, _)| k.clone()));
        // Persist at once: a later failure must never make the next round reuse this file number.
        self.store.write_sync_state(&state)?;
        for (k, _) in &entries {
            if let Some(id) = note_id(k) {
                self.index.sent(id)?;
            }
        }

        // 2. Receive: each other device's files strictly in order; stop at the first that won't open.
        let mut snapshots_read = state.read_snapshots;
        if state.read_snapshots {
            self.import_snapshots(store, key, &me, &mut state, &mut report)?;
            report.received += 1;
            state.read_snapshots = false;
            self.store.write_sync_state(&state)?;
        }
        let snapshots = store.list("snapshots")?;
        for dev in store.devices()?.into_iter().filter(|d| *d != me) {
            let mut next = state.read_upto.get(&dev).copied().unwrap_or(0) + 1;
            loop {
                let rel = format!("devices/{dev}/{}", file_name(next));
                let sealed = match store.read(&rel) {
                    Ok(sealed) => sealed,
                    Err(StoreError::NotFound) => {
                        // Usually just "nothing new". It means "pruned", or sent to another folder,
                        // only for a device we've never read or when a later file or snapshot of
                        // it exists: then catch up from snapshots, once per round.
                        let pruned = !state.read_upto.contains_key(&dev)
                            || store.list(&format!("devices/{dev}"))?.iter().any(|n| {
                                n.trim_end_matches(".bin")
                                    .parse::<u64>()
                                    .is_ok_and(|q| q > next)
                            })
                            || snapshots.iter().any(|n| {
                                n.trim_end_matches(".bin")
                                    .strip_prefix(&format!("{dev}-"))
                                    .and_then(|q| q.parse::<u64>().ok())
                                    .is_some_and(|q| q >= next)
                            });
                        if pruned && !snapshots_read {
                            snapshots_read = true;
                            if self.import_snapshots(store, key, &me, &mut state, &mut report)? {
                                report.received += 1;
                                next = state.read_upto.get(&dev).copied().unwrap_or(0) + 1;
                                continue;
                            }
                        }
                        // One that never sent anything isn't "never read" the next time.
                        state.read_upto.entry(dev.clone()).or_insert(0);
                        break;
                    }
                    Err(e) => return Err(e.into()),
                };
                let Ok(entries) = open(key, rel.as_bytes(), &sealed).and_then(|p| decode(&p))
                else {
                    report.skipped += 1;
                    break;
                };
                if self.import_entries(&entries, key, &mut state)? {
                    state.waiting_from.entry(dev.clone()).or_insert(next);
                }
                state.read_upto.insert(dev.clone(), next);
                self.store.write_sync_state(&state)?;
                report.received += 1;
                next += 1;
            }
        }
        // Not fatal: what is left is in the report, and tried again in the next round.
        report.received += self.repair(store, key, &state).unwrap_or(0);
        self.fold_pending(Some(key))?;
        if !self.awaits_changes()? {
            state.waiting_from.clear();
        }

        // Keys merged away elsewhere: what arrived under one moves to the kept key.
        state.snapshot_due |= self.reseal_retired();

        let images = self.plan_images(store, key, &mut state)?;

        // A lock asks for one at once, so the plain copy leaves the folder with the pruning.
        if state.snapshot_due || (report.sent == 1 && state.seq.is_multiple_of(SNAPSHOT_EVERY)) {
            let written = self.write_snapshot(store, key, &mut state);
            // Others stop at a gap before what was sent since. Filled, it no longer makes them
            // look for the snapshot, so that gets another number.
            if written.is_err()
                && state.gaps.first().is_some_and(|n| *n < state.seq)
                && self.fill_gaps(store, key, &mut state).is_ok()
            {
                self.skip_landed_files(store, &mut state)?;
                state.seq += 1;
                state.gaps.insert(state.seq);
                self.store.write_sync_state(&state)?;
            }
            written?;
        }
        self.prune(store, key, &me)?;

        // 3. Tell other devices how far this one has read (used for pruning).
        let rel = format!("devices/{me}/state");
        let ds = DeviceState {
            name: device_name.into(),
            last_seen: now_ms(),
            read_upto: state.read_upto.clone(),
            version: Some(env!("CARGO_PKG_VERSION").into()),
        };
        store.write(
            &rel,
            &seal(key, rel.as_bytes(), &serde_json::to_vec(&ds).expect("json")),
        )?;
        state.last_round_ms = round_start;
        self.store.write_sync_state(&state)?;
        // What a change here still waits for may come in a snapshot: the next one of the device
        // that sent it has it for sure. Last, and no reason to fail the round: one that can't be
        // read is tried again in the next, and holds up nothing else.
        if self.awaits_changes()? && !snapshots_read {
            match self.read_for_waiting(store, key, &me, state, &mut report) {
                Ok(brought) => report.received += usize::from(brought),
                Err(_) => report.skipped += 1,
            }
        }
        // Said last: what can't be removed here holds up nothing of the round.
        report.stuck = self.purge_deleted();
        report.unreadable = self.names(&self.unreadable)?;
        let mut left = self.workspace.locked_ids();
        left.retain(|id| {
            !self.workspace.is_purged(id)
                && (self.store.has_plain(id) || !self.store.damaged_files(id, "loro").is_empty())
        });
        report.readable = self.names(&left)?;
        Ok((report, images))
    }

    fn read_for_waiting(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        me: &str,
        mut state: SyncState,
        report: &mut SyncReport,
    ) -> Result<bool> {
        let helped = self.import_snapshots(store, key, me, &mut state, report)?;
        self.fold_pending(Some(key))?;
        let landed = !self.awaits_changes()?;
        if landed {
            state.waiting_from.clear();
        }
        self.store.write_sync_state(&state)?;
        Ok(helped || landed)
    }

    /// Records a blob `ImageWork::run` moved, unless sync started over under another id since.
    pub fn image_synced(&self, device_id: &str, blob_id: &str) -> Result<()> {
        let mut state = self.store.read_sync_state()?.unwrap_or_default();
        if state.device_id == device_id && state.blobs.insert(blob_id.into()) {
            self.store.write_sync_state(&state)?;
        }
        Ok(())
    }

    /// A write can land and still report failure (the reply was lost). Others may already have read
    /// that file, so never overwrite it: move `seq` past every own file.
    fn skip_landed_files(&self, store: &dyn SyncStore, state: &mut SyncState) -> Result<()> {
        let dir = format!("devices/{}", state.device_id);
        match store.read(&format!("{dir}/{}", file_name(state.seq + 1))) {
            Err(StoreError::NotFound) => return Ok(()),
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        let last = store
            .list(&dir)?
            .iter()
            .filter_map(|n| n.trim_end_matches(".bin").parse::<u64>().ok())
            .max();
        state.seq = last.unwrap_or(0).max(state.seq + 1);
        self.store.write_sync_state(state)?;
        Ok(())
    }

    /// Full state of every doc plus what it covers: lets new devices skip pruned change files.
    fn write_snapshot(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        state: &mut SyncState,
    ) -> Result<()> {
        let me = state.device_id.as_str();
        let mut covered = state.read_upto.clone();
        for (dev, first) in &state.waiting_from {
            covered.insert(dev.clone(), first - 1); // what waits isn't in the documents below
        }
        covered.insert(me.to_string(), state.seq);
        let mut entries = vec![(
            "covered".to_string(),
            serde_json::to_vec(&covered).expect("json"),
        )];
        entries.push(("workspace".into(), self.workspace.snapshot()));
        let locked = self.workspace.locked_ids();
        for id in self.store.note_ids()? {
            // A locked note's plain file (not converted yet) never goes out, nor does what is
            // left of one deleted for good.
            if !locked.contains(&id)
                && !self.workspace.is_purged(&id)
                && let Ok(doc) = self.doc(&id)
            {
                entries.push((format!("note:{id}"), doc.snapshot()));
            }
        }
        // Locked notes as they are here, sealed: no key needed. Plain pending entries go as
        // plain ones, which the snapshot's seal covers. A plain note's sealed ones go too: typing
        // sealed under a lock that is gone may be nowhere else. (Its plain ones wait for another
        // device's change: see `waiting_from`.)
        let mut ids = self.store.pending_ids()?;
        ids.retain(|id| !locked.contains(id) && !self.workspace.is_purged(id));
        for id in locked.iter().chain(&ids) {
            let is_locked = locked.contains(id);
            let lnote = format!("lnote:{id}");
            let sealed = if is_locked {
                self.store.read_locked(id)
            } else {
                Ok(None)
            };
            if sealed.is_err() {
                self.set_unreadable(id); // it can't be read now: also one of those below
            }
            if let Ok(Some(sealed)) = sealed {
                if self.locked_key(id).is_ok() && self.open_held(id, &sealed).is_none() {
                    self.unread(id); // damaged, it is one of those below
                } else if open(key, &pending_aad(id), &sealed).is_ok() {
                    self.set_unreadable(id); // so is one that `seal_piece` sealed
                }
                if !self.unreadable.contains(id) {
                    entries.push(lgen_entry(id, self.workspace.locked_gen(id)));
                    entries.push((lnote.clone(), sealed));
                }
            }
            for (kind, path, bytes) in self.store.pending(id)? {
                match kind {
                    PendingKind::Sealed => {
                        entries.push(lgen_entry(id, pending_gen(&path)));
                        entries.push((lnote.clone(), bytes));
                    }
                    PendingKind::Plain if !is_locked => {}
                    PendingKind::Plain => {
                        if let Ok(u) = open(key, &pending_aad(id), &bytes)
                            && decodes(&u)
                        {
                            entries.push((format!("note:{id}"), u));
                        }
                    }
                }
            }
        }
        // What the store has of a note that can't be read here goes on: the snapshot that has it
        // may be the one this takes the place of.
        if !self.unreadable.is_empty() {
            self.read_stored(store, key)?;
        }
        for id in &self.unreadable {
            let lnote = format!("lnote:{id}");
            let is_locked = locked.contains(id);
            let doc = self.stored_note(id);
            if doc.meta().id != *id || (is_locked && self.locked_key(id).is_err()) {
                // As it is there, once each: put together it can't be now.
                let all = self.stored.files.values().flatten();
                let sealed: BTreeSet<_> = all
                    .filter(|(k, bytes, _)| *k == lnote && !self.damaged_sealed(id, bytes))
                    .collect();
                for (k, bytes, lock_gen) in sealed {
                    entries.push(lgen_entry(id, lock_gen.clone()));
                    entries.push((k.clone(), bytes.clone()));
                }
                continue;
            }
            if is_locked {
                let sealed = seal(self.locked_key(id)?, &locked_aad(id), &doc.snapshot());
                entries.push(lgen_entry(id, self.workspace.locked_gen(id)));
                entries.push((lnote, sealed));
            } else {
                entries.push((format!("note:{id}"), doc.snapshot()));
            }
        }
        let name = format!("{me}-{}", file_name(state.seq));
        let rel = format!("snapshots/{name}");
        store.write(&rel, &seal(key, rel.as_bytes(), &encode(&entries)))?;
        self.snapshots_read.insert(name); // holds nothing new for this device
        for old in store
            .list("snapshots")?
            .into_iter()
            .filter(|n| n.starts_with(me) && format!("snapshots/{n}") != rel)
        {
            store.remove(&format!("snapshots/{old}"))?;
        }
        state.gaps.clear();
        state.snapshot_due = false;
        self.store.write_sync_state(state)
    }

    /// Imports every readable snapshot not read yet; raises `read_upto` to what they cover.
    /// Returns whether any helped.
    fn import_snapshots(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        me: &str,
        state: &mut SyncState,
        report: &mut SyncReport,
    ) -> Result<bool> {
        let mut helped = false;
        let names = store.list("snapshots")?;
        self.snapshots_read.retain(|n| names.contains(n));
        for name in names {
            if self.snapshots_read.contains(&name) {
                continue;
            }
            let rel = format!("snapshots/{name}");
            let sealed = match store.read(&rel) {
                Ok(sealed) => sealed,
                Err(StoreError::NotFound) => continue, // its writer just replaced it
                Err(e) => return Err(e.into()),
            };
            let Ok(entries) = open(key, rel.as_bytes(), &sealed).and_then(|p| decode(&p)) else {
                report.skipped += 1;
                continue;
            };
            let Some((_, cov)) = entries.iter().find(|(k, _)| k == "covered") else {
                continue;
            };
            let covered: BTreeMap<String, u64> =
                serde_json::from_slice(cov).map_err(|e| Error::Invalid(e.to_string()))?;
            let waits = self.import_entries(&entries, key, state)?;
            for (dev, seq) in covered.into_iter().filter(|(d, _)| d != me) {
                let cur = state.read_upto.entry(dev.clone()).or_insert(0);
                if seq > *cur {
                    if waits {
                        state.waiting_from.entry(dev).or_insert(*cur + 1);
                    }
                    *cur = seq;
                    helped = true;
                }
            }
            // Before it counts as read: a round cut off here goes on from what is saved.
            self.store.write_sync_state(state)?;
            self.snapshots_read.insert(name);
        }
        Ok(helped)
    }

    /// Deletes own change files that the newest own snapshot covers and every active device has read.
    fn prune(&self, store: &dyn SyncStore, key: &Key, me: &str) -> Result<()> {
        let Some(snap) = store
            .list("snapshots")?
            .into_iter()
            .filter(|n| n.starts_with(me))
            .max()
        else {
            return Ok(());
        };
        let mut bound: u64 = snap
            .trim_end_matches(".bin")
            .rsplit('-')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let cutoff = now_ms() - 90 * 24 * 3600 * 1000;
        for dev in store.devices()?.into_iter().filter(|d| d != me) {
            let rel = format!("devices/{dev}/state");
            let read = match store.read(&rel) {
                Ok(b) => open(key, rel.as_bytes(), &b).ok(),
                Err(StoreError::NotFound) => None,
                Err(e) => return Err(e.into()),
            };
            match read.and_then(|p| serde_json::from_slice::<DeviceState>(&p).ok()) {
                Some(ds) if ds.last_seen < cutoff => {} // inactive: re-bootstraps from the snapshot if it returns
                Some(ds) => bound = bound.min(ds.read_upto.get(me).copied().unwrap_or(0)),
                None => bound = 0, // unknown progress: keep everything
            }
        }
        for name in store.list(&format!("devices/{me}"))? {
            if name
                .trim_end_matches(".bin")
                .parse::<u64>()
                .is_ok_and(|seq| seq <= bound)
            {
                store.remove(&format!("devices/{me}/{name}"))?;
            }
        }
        Ok(())
    }

    /// Removes blobs of collected images and sealed media; lists new local ones to upload and
    /// unknown blobs to download.
    fn plan_images(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        state: &mut SyncState,
    ) -> Result<ImageWork> {
        // Clean-up reads every note body: once a day is plenty for a 30-day grace period.
        let gc_due = now_ms() - state.last_gc_ms >= 24 * 3600 * 1000;
        let mut gone = vec![];
        if gc_due {
            state.last_gc_ms = now_ms();
            for hash in self.collect_images(now_ms())? {
                gone.push(blob_id(key, &hash));
            }
            gone.extend(self.collect_locked_media(now_ms())?);
        }
        for id in gone {
            store.remove(&format!("blobs/{id}.bin"))?;
            state.blobs.remove(&id);
        }
        let present: BTreeSet<String> = store
            .list("blobs")?
            .into_iter()
            .map(|n| n.trim_end_matches(".bin").to_string())
            .collect();
        let mut up = vec![];
        for hash in self.image_hashes() {
            let id = blob_id(key, &hash);
            if present.contains(&id) {
                state.blobs.insert(id); // already there (another device pasted the same image)
            } else {
                // Missing: never uploaded, or another device collected it while this one may still use it.
                up.push((id, hash));
            }
        }
        let here: BTreeSet<String> = self.locked_media_ids().into_iter().collect();
        let mut up_locked = vec![];
        for id in &here {
            if present.contains(id) {
                state.blobs.insert(id.clone());
            } else {
                up_locked.push(id.clone());
            }
        }
        // Each listed blob id, and whether the key of a record that lists it is held.
        let mut listed: HashMap<String, bool> = HashMap::new();
        for note in self.workspace.locked_ids() {
            let held = self.locked_key(&note).is_ok();
            for id in self.workspace.locked_media(&note) {
                *listed.entry(id).or_default() |= held;
            }
        }
        let down = present
            .iter()
            .filter(|id| {
                !state.blobs.contains(*id) && !here.contains(*id) && !listed.contains_key(*id)
            })
            .cloned()
            .collect();
        let down_locked = listed
            .into_iter()
            .filter(|(id, _)| present.contains(id) && !here.contains(id))
            .collect();
        Ok(ImageWork {
            device_id: state.device_id.clone(),
            images: self.images_dir(),
            media_dir: self.store.root().join("media"),
            up,
            down,
            up_locked,
            down_locked,
            held: self.unlocked.values().map(|k| Key(k.0)).collect(),
        })
    }

    fn mark_exported(&mut self, state: &mut SyncState, keys: impl Iterator<Item = String>) {
        for k in keys {
            let vv = match note_id(&k) {
                Some(id) => self.notes.get(id).map(|d| d.doc().oplog_vv()),
                None if k == "workspace" => Some(self.workspace.doc().oplog_vv()),
                None => None, // `lgen:` tags: nothing to track
            };
            if let Some(vv) = vv {
                state.known(&k, &vv);
            }
        }
    }

    /// Imports one change file (or snapshot); `key` is the vault key, which seals what this
    /// device keeps pending. True if some of it waits for a change that isn't here yet: that is
    /// on disk then too.
    fn import_entries(
        &mut self,
        entries: &[(String, Vec<u8>)],
        key: &Key,
        state: &mut SyncState,
    ) -> Result<bool> {
        let (mut changed, mut waits) = (false, false);
        // Workspace first: it carries the `purged` list that decides which notes to skip.
        for (k, bytes) in entries.iter().filter(|(k, _)| k == "workspace") {
            let before = self.workspace.doc().oplog_vv();
            let (ws, history) = (self.workspace.doc(), &self.workspace.history);
            let mut back = self.import_fields(ws, history, bytes)?;
            // Always: what is noted for a removed record has to follow what still changes in it.
            for record in self.workspace.locked_twice() {
                let fields = self.under_copies(self.workspace.doc(), &record)?;
                // It knows a move from a copy.
                back.retain(|(m, k, _)| !fields.iter().any(|(map, key, _)| map == m && key == k));
                back.extend(fields);
            }
            for (record, k, value) in unjudged(self.workspace.doc(), &self.workspace.history, back)
            {
                self.workspace.put_back(&record, &k, value)?;
            }
            commit_copied(self.workspace.doc(), "");
            state.received(k, bytes);
            if self.workspace.doc().oplog_vv() != before {
                // The records first: cut off in between, this is read again.
                let carried = self.carry_changed(&before);
                if let Err(e) = carried.and_then(|()| self.save_workspace()) {
                    self.workspace = read_workspace(&self.store)?; // see `save_received`
                    self.workspace_unsaved = false;
                    return Err(e);
                }
                self.hold_retired(); // lock keys may have been merged elsewhere
                // Records may have come or changed: locked rows lose their text, get new titles.
                self.index_locked_notes()?;
                changed = true;
            }
            // After the save, which has what waited until now.
            let waiting = self.workspace.waiting()?;
            self.store.write_workspace_waiting(waiting.as_deref())?;
            waits |= waiting.is_some();
        }
        // Only a changed workspace can have new purges; the list only grows, so don't rescan it per file.
        if changed {
            self.purge_deleted(); // the round's end says what can't go
            self.convert_plain_copies(key, state)?;
        }
        // The lock generation each note's next `lnote:` entries were sealed under.
        let mut gens: HashMap<&str, String> = HashMap::new();
        for (k, bytes) in entries {
            if let Some(id) = k.strip_prefix("lgen:") {
                gens.insert(id, String::from_utf8_lossy(bytes).into_owned());
                continue;
            }
            let Some(id) = note_id(k) else {
                continue;
            };
            if self.workspace.is_purged(id) {
                continue;
            }
            let sealed = k.starts_with("lnote:");
            let lock_gen = gens.get(id).map(String::as_str).filter(|g| !g.is_empty());
            let whole = match sealed {
                true => self.open_held(id, bytes).is_none_or(|u| decodes(&u)),
                false => decodes(bytes),
            };
            // A damaged change, or one for a note that is damaged here: kept, and stops nothing.
            if !whole || self.unread(id) {
                match sealed {
                    true => {
                        (self.store).add_pending_gen(id, PendingKind::Sealed, bytes, lock_gen)?
                    }
                    false => self.keep_plain(id, bytes, key)?,
                }
                waits |= whole; // it goes in once the note is put right
                continue;
            }
            waits |= if sealed {
                self.import_sealed(k, id, bytes, lock_gen, key, state)?
            } else if self.workspace.is_locked(id) {
                self.import_plain_for_locked(id, bytes, key)?
            } else {
                state.received(k, bytes);
                if !matches!(self.store.read_locked(id), Ok(None))
                    || (self.store.pending_files(id)?.iter())
                        .any(|(kind, _)| *kind == PendingKind::Plain)
                {
                    // Sealed entries alone (waiting for a key or for their lock to be seen) don't
                    // need this: the fold merges them once they may go plain.
                    self.import_with_pending(id, bytes, key)?
                } else {
                    self.import_plain(id, bytes, key)?
                }
            };
        }
        Ok(waits)
    }

    /// `carry` for the notes whose record was written to since `before`. That may not show: what
    /// lost to Loro can still be the last change.
    fn carry_changed(&mut self, before: &VersionVector) -> Result<()> {
        let mut new = HashSet::new();
        writes(self.workspace.doc(), before, |w| {
            new.insert(w.map);
        });
        for id in self.workspace.record_ids() {
            if !self
                .workspace
                .record_maps(&id)
                .iter()
                .any(|m| new.contains(m))
            {
                continue;
            }
            let locked = self.workspace.is_locked(&id);
            // A plain note that isn't here yet gets it when it comes. (One still open from when it
            // was locked isn't here as a plain one.)
            let here = locked || self.store.read_note(&id).is_ok();
            if here && self.doc(&id).is_ok() && self.carry(&id) && !locked {
                self.save_received(&id)?;
            }
            if locked {
                self.keep_personal(&id)?;
            }
        }
        Ok(())
    }

    /// For a note that was plain here until now, and whose file is damaged: only its row still says
    /// that it was moved into Personal and that this never went out, and the lock takes the row.
    /// Whether the other device knew that it was Personal nobody can tell, so then it stays so too.
    fn keep_personal(&self, id: &str) -> Result<()> {
        let row = self.index.note(id)?.map(|(m, _)| m).filter(|m| !m.locked);
        let (Some(row), Some(record)) = (row, self.workspace.locked_fields(id)) else {
            return Ok(());
        };
        let private = |m: &NoteMeta| self.is_private_book(m.notebook_id.as_deref());
        let now = record.meta(id);
        if !private(&row)
            || private(&now)
            || !self.index.changed_since(i64::MAX)?.contains(&row.id)
            || !(self.store.read_note(id)).is_ok_and(|b| plain_doc(id, &b).is_err())
        {
            return Ok(());
        }
        let patch = MetaPatch {
            notebook_id: Some(row.notebook_id),
            ..Default::default()
        };
        record.patch_meta(&patch, row.updated_at.max(now.updated_at));
        self.workspace.doc().commit();
        Ok(())
    }

    /// `import`, for a document with notes' metadata. Of two changes made at once Loro keeps one,
    /// and a private note must not come out by that. Returns the notebooks to write again, with the
    /// map they are in.
    fn import_fields(
        &self,
        doc: &LoroDoc,
        history: &RefCell<History>,
        updates: &[u8],
    ) -> Result<Vec<Field>> {
        let (before, heads) = (doc.oplog_vv(), doc.oplog_frontiers());
        import(doc, updates)?;
        let now = doc.oplog_frontiers();
        if doc.oplog_vv() == before || !heads.iter().any(|h| now.contains(&h)) {
            return Ok(vec![]); // the usual case: nothing new, or made knowing all that is here
        }
        // The last move of each note among the new ones, by the map it is in.
        let mut moves: HashMap<ContainerID, Write> = HashMap::new();
        writes(doc, &before, |w| {
            if w.key == "notebook_id" && moves.get(&w.map).is_none_or(|m| m.at < w.at) {
                moves.insert(w.map.clone(), w);
            }
        });
        let mut back = vec![];
        for (id, w) in moves {
            let place = |doc: &LoroDoc| {
                let nb = doc.try_get_map(id.clone())?.get("notebook_id")?;
                nb.into_value().ok()
            };
            let at = |known: &Frontiers| doc.fork_at(known).map_err(loro_err).map(|d| place(&d));
            if place(doc).is_some_and(|nb| self.is_private_place(&nb)) {
                continue;
            }
            if self.is_private_place(&w.value) {
                back.push((id, w.key, w.value)); // what is here won, and that can't have known
            } else if let Some(had) = at(&heads)?.filter(|nb| self.is_private_place(nb))
                && (at(&w.known)?.as_ref() != Some(&had) || !left(doc, history, &id, &before, &had))
            {
                back.push((id, w.key, had));
            }
        }
        Ok(back)
    }

    fn is_private_place(&self, notebook: &LoroValue) -> bool {
        self.is_private_book(as_str(notebook).as_deref())
    }

    /// Devices that lock a note at once share its record, and each copies the metadata into it. Such
    /// a copy is no change, but Loro can keep it over one that was made under the other lock. The
    /// fields as they should be: the last change that no later change or lock knew of, for the
    /// notebook a Personal one first.
    fn under_copies(&self, doc: &LoroDoc, record: &MetaFields) -> Result<Vec<Field>> {
        let mut history = self.workspace.history.borrow_mut();
        history.read(doc);
        let (mut locks, mut changes) = (vec![], vec![]);
        for w in history.of(&record.meta.id()) {
            if w.key == "gen" {
                locks.push(w);
            } else if !w.lock && w.key != "updated_at" && META_KEYS.contains(&w.key.as_str()) {
                changes.push(w);
            }
        }
        let vv = |w: &Write| doc.frontiers_to_vv(&w.known).unwrap_or_default();
        let known: Vec<_> = (locks.iter().map(|w| (None, vv(w))))
            .chain(changes.iter().map(|w| (Some(&w.key), vv(w))))
            .collect();
        let mut last: HashMap<&str, (_, &Write)> = HashMap::new();
        for w in changes.iter().copied() {
            let of = |k: &Option<&String>| k.is_none_or(|k| *k == w.key);
            if known.iter().any(|(k, vv)| of(k) && vv.includes_id(w.id)) {
                continue;
            }
            let rank = (
                w.key == "notebook_id" && self.is_private_place(&w.value),
                w.at,
            );
            if last.get(w.key.as_str()).is_none_or(|(r, _)| *r < rank) {
                last.insert(&w.key, (rank, w));
            }
        }
        let field = |(_, w): (_, &Write)| (w.map.clone(), w.key.clone(), w.value.clone());
        Ok(last.into_values().map(field).collect())
    }

    /// `import` for the note's own document. True if it changed more than the updates did.
    fn import_note(&self, doc: &NoteDoc, updates: &[u8]) -> Result<bool> {
        let back = self.import_fields(doc.doc(), &doc.history, updates)?;
        let back = unjudged(doc.doc(), &doc.history, back);
        for (meta, k, value) in &back {
            let meta = doc.doc().get_map(meta.clone());
            meta.insert(k, value.clone()).map_err(loro_err)?;
        }
        commit_copied(doc.doc(), "");
        Ok(!back.is_empty())
    }

    /// Deletes here what was deleted for good, here or elsewhere. Every note gets its try; for
    /// the first that can't be removed it says why.
    pub(crate) fn purge_deleted(&mut self) -> Option<String> {
        // This device may have noted something for the note before it heard of that.
        if self.workspace.drop_put_back() {
            let _ = self.save_workspace(); // else dropped again after the next open
        }
        // Without files too: a row can be left of a note whose files went some other way.
        let rows = self.index.ids().unwrap_or_default().0;
        let rows: HashSet<String> = rows.into_iter().collect();
        let mut first = None;
        for id in self.workspace.purged() {
            if rows.contains(&id) || self.store.has_note_files(&id) || self.workspace.is_locked(&id)
            {
                first = first.or(self.purge_for_good(&id).err());
            }
        }
        first
    }

    /// Saves what a round merged into the note. If that fails, the copy in memory goes too:
    /// the round fails, and the next one reads the same file again. It would find the text
    /// already there, and take the file as read with nothing on disk. One with something of the
    /// person's that isn't saved yet stays.
    fn save_received(&mut self, id: &str) -> Result<()> {
        self.carry(id);
        let saved = self.save_again(id);
        if saved.is_err() && !self.dirty.contains(id) {
            self.notes.remove(id);
        }
        saved
    }

    /// True if some of it waits, as for the other imports of an entry.
    fn import_plain(&mut self, id: &str, bytes: &[u8], key: &Key) -> Result<bool> {
        let changed = match self.doc(id) {
            Ok(doc) => {
                let before = doc.doc().oplog_vv();
                self.import_note(&self.notes[id], bytes)?;
                // False: already had all of it (e.g. from a snapshot), so nothing to write.
                self.notes[id].doc().oplog_vv() != before
            }
            Err(Error::NotFound(_)) => {
                let doc = NoteDoc::from_updates(bytes)?;
                // Another device's edit of a note whose first file isn't here yet has no id.
                let found = doc.meta().id == id;
                if found {
                    self.notes.insert(id.to_string(), doc);
                }
                found
            }
            Err(e) => return Err(e),
        };
        if changed {
            self.save_received(id)?; // first: read again, the file would change nothing
        }
        let waits = !self.has(id, bytes);
        if waits {
            self.keep_plain(id, bytes, key)?;
        }
        Ok(waits)
    }

    /// Whether all of `updates` is in the note, which is open.
    fn has(&self, id: &str, updates: &[u8]) -> bool {
        (self.notes.get(id)).is_some_and(|doc| landed(doc.doc(), updates))
    }

    /// Keeps updates that can't go into their note yet, under the vault key.
    fn keep_plain(&self, id: &str, updates: &[u8], key: &Key) -> Result<()> {
        if self.pending_holds(id, updates, key)? {
            return Ok(());
        }
        let sealed = seal(key, &pending_aad(id), updates);
        self.store.add_pending(id, PendingKind::Plain, &sealed)
    }

    /// Whether a pending entry holds these updates already: sealing them again would give other
    /// bytes, which `add_pending` can't tell are the same.
    fn pending_holds(&self, id: &str, updates: &[u8], key: &Key) -> Result<bool> {
        let content = |kind, bytes: &[u8]| match kind {
            PendingKind::Plain => open(key, &pending_aad(id), bytes).ok(),
            PendingKind::Sealed => self.open_held(id, bytes),
        };
        Ok((self.store.pending(id)?.iter())
            .any(|(kind, _, bytes)| content(*kind, bytes).is_some_and(|u| u == updates)))
    }

    /// Imports `updates` into the locked note (key held) and saves it sealed. Its record keeps
    /// its fields (ruling 8): the document's own metadata isn't read while it is locked.
    fn merge_locked(&mut self, id: &str, updates: &[u8]) -> Result<bool> {
        if matches!(self.doc(id), Err(Error::NotFound(_))) {
            self.notes.insert(id.to_string(), NoteDoc::empty()); // first seen here
        }
        let before = self.doc(id)?.doc().oplog_vv();
        if self.import_note(&self.notes[id], updates)? {
            self.index.mark_unsent(id)?; // `save` doesn't, for a locked note
        }
        if self.notes[id].doc().oplog_vv() == before {
            if before.is_empty() {
                self.notes.remove(id); // it all waits: the note still isn't here
            }
            // Cut off after the note and before its record, the last round left this undone.
            if !self.carry(id) {
                return Ok(false);
            }
        }
        self.save_received(id)?;
        Ok(true)
    }

    /// An `lnote:` entry of lock generation `lock_gen`: merged when a held key opens it, into
    /// the locked note or, once that lock is known to be removed, into the plain note (which
    /// then goes out). Otherwise kept pending as received: a sealed entry is never dropped, and
    /// never goes plain while its lock may just not have been seen here yet. Also kept if it
    /// builds on a change that isn't here yet.
    fn import_sealed(
        &mut self,
        k: &str,
        id: &str,
        sealed: &[u8],
        lock_gen: Option<&str>,
        key: &Key,
        state: &mut SyncState,
    ) -> Result<bool> {
        let locked = self.workspace.is_locked(id);
        let mut waits = false;
        match self.open_held(id, sealed) {
            Some(u) if locked && self.locked_key(id).is_ok() => {
                state.received(k, &u);
                self.merge_locked(id, &u)?;
                waits = !self.has(id, &u);
                if !waits || self.pending_holds(id, &u, key)? {
                    return Ok(waits);
                }
            }
            Some(u)
                if !locked
                    && self.workspace.lock_removed(id, lock_gen)
                    && self.has_plain_note(id) =>
            {
                self.merge_plain(id, &u)?; // not `received`: this device sends it on as `note:`
                waits = !self.has(id, &u);
                if !waits || self.pending_holds(id, &u, key)? {
                    return Ok(waits);
                }
            }
            _ => {}
        }
        self.store
            .add_pending_gen(id, PendingKind::Sealed, sealed, lock_gen)?;
        Ok(waits)
    }

    /// What a pending entry holds, if this device may merge it now: a plain one with the vault
    /// key; a sealed one with a held lock key, into a plain note only once its lock (the
    /// generation its name notes) is known to be removed.
    fn pending_content(
        &self,
        id: &str,
        key: Option<&Key>,
        kind: PendingKind,
        path: &Path,
        bytes: &[u8],
    ) -> Option<Vec<u8>> {
        let content = match kind {
            PendingKind::Plain => open(key?, &pending_aad(id), bytes).ok(),
            PendingKind::Sealed => {
                let may = self.workspace.is_locked(id)
                    || (self.workspace).lock_removed(id, pending_gen(path).as_deref());
                may.then(|| self.open_held(id, bytes)).flatten()
            }
        };
        content.filter(|u| decodes(u)) // damaged before it was sealed: as if it didn't open
    }

    fn has_plain_note(&self, id: &str) -> bool {
        self.notes.contains_key(id) || self.store.read_note(id).is_ok()
    }

    /// Imports `updates` into the plain note and saves it; it goes out next round.
    fn merge_plain(&mut self, id: &str, updates: &[u8]) -> Result<()> {
        let before = self.doc(id)?.doc().oplog_vv();
        self.import_note(&self.notes[id], updates)?;
        if self.notes[id].doc().oplog_vv() != before {
            self.save_received(id)?;
        }
        Ok(())
    }

    /// A plain `note:` entry for a locked note (sent before its sender knew of the lock, or a
    /// snapshot's pending plain entry): merged with the key, else kept pending under the vault key.
    fn import_plain_for_locked(&mut self, id: &str, updates: &[u8], key: &Key) -> Result<bool> {
        let key_held = self.locked_key(id).is_ok();
        if key_held {
            self.merge_locked(id, updates)?;
            if self.has(id, updates) {
                return Ok(false);
            }
        }
        self.keep_plain(id, updates, key)?; // the fold gives it the lock key
        Ok(key_held)
    }

    /// An edit against the text at `base` of a locked note whose key isn't held: kept, as a late
    /// plain `note:` entry is, sealed with the vault key until the note's key is here. The text
    /// it applies to is what this device still holds under that key (or the plain file, not yet
    /// converted). None when there is no such text or key, so the edit can't be kept.
    pub(crate) fn hold_late_edit(
        &mut self,
        id: &str,
        changes: &[TextChange],
        base: Option<&str>,
    ) -> Result<Option<String>> {
        let (Some(key), Some(_)) = (&self.late_key, base) else {
            return Ok(None);
        };
        let (mut doc, mut found) = match self.store.read_note(id) {
            Ok(plain) => (NoteDoc::from_snapshot(&plain)?, true),
            Err(Error::NotFound(_)) => (NoteDoc::empty(), false),
            Err(e) => return Err(e),
        };
        for (kind, path, bytes) in self.store.pending(id)? {
            if kind != PendingKind::Plain {
                continue;
            }
            if let Some(u) = self.pending_content(id, Some(key), kind, &path, &bytes) {
                import(doc.doc(), &u)?;
                found = true;
            }
        }
        if !found {
            return Ok(None);
        }
        let before = doc.doc().oplog_vv();
        let version = doc
            .by(self.author(None))
            .apply_changes_at(changes, base, self.clock().0)?;
        if let Some(u) = updates_since(doc.doc(), &before) {
            self.keep_plain(id, &u, key)?;
        }
        Ok(Some(version))
    }

    /// A plain `note:` entry for a note with no record that still has a sealed file or plain
    /// pending entries here: Remove Lock happened elsewhere, or the entries wait for a change
    /// that may be this one. The sealed file becomes a pending entry of a removed lock; then the
    /// pending entries this device may merge (see `pending_content`) go into the plain note,
    /// which is saved before they are removed. The rest wait, still sealed: an entry is never
    /// dropped unmerged.
    fn import_with_pending(&mut self, id: &str, updates: &[u8], key: &Key) -> Result<bool> {
        let _ = self.sealed_to_pending(id); // one that can't be read or moved now goes later
        // Open already (it was locked a moment ago), else the plain file, else these updates.
        let doc = match self.notes.remove(id) {
            Some(doc) => doc,
            None => match self.store.read_note(id) {
                Ok(plain) => NoteDoc::from_snapshot(&plain)?,
                Err(Error::NotFound(_)) => NoteDoc::empty(),
                Err(e) => return Err(e),
            },
        };
        let mut merged = vec![];
        for (kind, path, bytes) in self.store.pending(id)? {
            if let Some(u) = self.pending_content(id, Some(key), kind, &path, &bytes) {
                merged.push((path, u));
            }
        }
        for part in merged.iter().map(|(_, u)| u.as_slice()).chain([updates]) {
            self.import_note(&doc, part)?;
        }
        let found = doc.meta().id == id;
        let waits = !found || !landed(doc.doc(), updates);
        if waits {
            self.keep_plain(id, updates, key)?;
        }
        if !found {
            return Ok(true); // the note itself isn't here yet
        }
        self.notes.insert(id.to_string(), doc);
        self.save_received(id)?; // the plain file first: what it merged goes only after
        self.held_sealed.remove(id);
        for (path, part) in merged {
            if self.has(id, &part) {
                fs::remove_file(path)?;
            }
        }
        let _ = fs::remove_dir(self.store.root().join("pending").join(id));
        Ok(waits)
    }

    /// A locked note's plain `.loro` (here from before the lock was known) leaves the device:
    /// with the key merged into the sealed note, without it kept pending under the vault key.
    /// Either way the next snapshot takes this device's plain copy out of the folder.
    ///
    /// A damaged file keeps the note's place either way, until `repair` has all that it had: a note
    /// that starts anew from what comes next could lack some of it, and nobody would know.
    ///
    /// A file that can't be removed is taken in once, and stays until it can go: `readable` in the
    /// report names it.
    fn convert_plain_copies(&mut self, key: &Key, state: &mut SyncState) -> Result<()> {
        for id in self.store.sealed_ids()? {
            if !self.workspace.is_locked(&id) && self.sealed_damage(&id) {
                let _ = self.sealed_to_pending(&id); // tried again each round
            }
        }
        for id in self.workspace.locked_ids() {
            let _ = self.seal_damaged(&id, Some(key)); // tried again each round
            let plain = match self.store.read_note(&id) {
                Ok(plain) => plain,
                Err(e) => {
                    if matches!(e, Error::NotFound(_)) {
                        let _ = self.store.delete_note(&id); // what a write cut short left
                    }
                    continue;
                }
            };
            let sealed_here = matches!(self.store.read_locked(&id), Ok(Some(_)));
            // A plain document opened before the record came is no longer this note's state.
            self.notes.remove(&id);
            let doc = plain_doc(&id, &plain);
            if doc.is_err() {
                if !self.has_sealed(&id, Some(key), &plain) {
                    let sealed = self.seal_piece(&id, Some(key), &plain)?;
                    self.unreadable.retain(|u| *u != id);
                    if self.store.read_locked(&id)?.is_some() {
                        self.store.keep_damaged(&id, "locked", &sealed)?;
                    } else {
                        self.store.write_locked(&id, &sealed)?;
                        self.set_unreadable(&id);
                    }
                    state.snapshot_due = true;
                }
            } else if self.locked_key(&id).is_ok() && !self.unread(&id) {
                let new = self.merge_locked(&id, &plain)?;
                if !new && !sealed_here {
                    self.save(&id)?;
                }
                state.snapshot_due |= new || !sealed_here;
            } else if !self.pending_holds(&id, &plain, key)? {
                // What this device changed before it knew of the lock is in here, and it may be the
                // only one to have both without the lock key. (Once sealed, the note has it: a file
                // that is stuck is no news.)
                if !sealed_here && let Ok(doc) = doc {
                    self.notes.insert(id.clone(), doc);
                    let carried = self.carry(&id);
                    self.notes.remove(&id);
                    if carried {
                        self.save_workspace()?;
                        self.index_locked(&id)?;
                    }
                }
                self.keep_plain(&id, &plain, key)?;
                state.snapshot_due |= !sealed_here; // else asked for when it was sealed
            }
            let _ = self.store.delete_note(&id);
        }
        Ok(())
    }

    /// Reads from the store what it has of the notes in `unreadable`, besides what was read before.
    fn read_stored(&mut self, store: &dyn SyncStore, key: &Key) -> Result<()> {
        if self.unreadable.is_empty() {
            self.stored = Stored::default();
            return Ok(());
        }
        let known = |id| self.stored.ids.contains(id);
        if !self.unreadable.iter().all(known) {
            self.stored = Stored {
                ids: self.unreadable.iter().cloned().collect(),
                files: BTreeMap::new(),
            };
        }
        let mut dirs = vec!["snapshots".to_string()];
        dirs.extend(store.devices()?.iter().map(|dev| format!("devices/{dev}")));
        for dir in dirs {
            for name in store.list(&dir)? {
                let rel = format!("{dir}/{name}");
                if self.stored.files.contains_key(&rel) {
                    continue;
                }
                let sealed = match store.read(&rel) {
                    Ok(sealed) => sealed,
                    Err(StoreError::NotFound) => continue,
                    Err(e) => return Err(e.into()),
                };
                // One that won't open may still be on its way: read again next time.
                let Ok(found) = open(key, rel.as_bytes(), &sealed).and_then(|p| decode(&p)) else {
                    continue;
                };
                let mut lock_gens = HashMap::new();
                let mut kept = vec![];
                for (k, bytes) in found {
                    if let Some(id) = k.strip_prefix("lgen:") {
                        let lock_gen = String::from_utf8_lossy(&bytes).into_owned();
                        lock_gens.insert(id.to_string(), lock_gen);
                    } else if let Some(id) = note_id(&k).filter(|id| self.stored.ids.contains(*id))
                    {
                        let lock_gen = lock_gens.get(id).filter(|g| !g.is_empty()).cloned();
                        kept.push((k, bytes, lock_gen));
                    }
                }
                self.stored.files.insert(rel, kept);
            }
        }
        Ok(())
    }

    /// The note as far as the store has it (see `read_stored`).
    fn stored_note(&self, id: &str) -> NoteDoc {
        let doc = NoteDoc::empty();
        let locked = self.workspace.is_locked(id);
        for (k, bytes, lock_gen) in self.stored.files.values().flatten() {
            if note_id(k) != Some(id) {
                continue;
            }
            // What was sealed only goes into a locked note, or once that lock is known to be gone.
            let may = locked || (self.workspace).lock_removed(id, lock_gen.as_deref());
            let updates = match k.starts_with("lnote:") {
                true if may => self.open_held(id, bytes),
                true => None,
                false => Some(bytes.clone()),
            };
            if let Some(u) = updates.filter(|u| decodes(u)) {
                let _ = self.import_note(&doc, &u);
            }
        }
        doc
    }

    /// Puts right the notes whose file here is damaged, from what the store has of them. Returns
    /// how many.
    fn repair(&mut self, store: &dyn SyncStore, key: &Key, state: &SyncState) -> Result<usize> {
        self.read_stored(store, key)?;
        // Tried again, after what can take long: put back from a backup, or written to its end, a
        // note is no longer one of them. One that can't be read for another reason (`Io`) may be
        // whole, and is left alone.
        let mut damaged = self.unreadable.clone();
        damaged.retain(|id| matches!(self.doc(id), Err(Error::Invalid(_))));
        let mut done = 0;
        for id in damaged {
            // One that fails (a full disk) stops no other.
            done += usize::from(self.repair_note(&id, state).unwrap_or(false));
        }
        Ok(done)
    }

    /// Only a copy that is whole, with all that was here when this device last synced, takes the
    /// place of a damaged file: less would pass for the note. The damaged one is kept.
    fn repair_note(&mut self, id: &str, state: &SyncState) -> Result<bool> {
        let locked = self.workspace.is_locked(id);
        let mut had = vv_of(state, &format!("note:{id}"));
        had.merge(&vv_of(state, &format!("lnote:{id}")));
        let doc = self.stored_note(id);
        if doc.meta().id != id || !doc.doc().oplog_vv().includes_vv(&had) {
            return Ok(false);
        }
        // Lock and Remove Lock name the version at which the note held the same metadata as the lock's
        // record: `carry` tells by it what was changed late. If only a damaged file had that version,
        // no device ever gets it.
        let lost = last_words(&doc, &self.workspace, id, |_| false).missing;
        if !lost.is_empty() && self.workspace_unsaved {
            self.save_workspace()?; // others will wait for what the note says it knew
        }
        let renewed = match lost.is_empty() {
            true => None, // the usual case
            false => Some(self.renewed_version(id, &doc)?),
        };
        // What comes from the record is no change made here, though the row has it, too.
        let doc = match locked || !lost.is_empty() {
            true => doc,
            false => {
                self.notes.insert(id.into(), doc);
                self.carry(id);
                self.notes.remove(id).expect("just put there")
            }
        };
        let mut recovered = None;
        if locked {
            let Some(damaged) = self.store.read_locked(id)? else {
                return Ok(false);
            };
            self.store.keep_damaged(id, "locked", &damaged)?;
        } else {
            let damaged = self.store.read_note(id)?;
            self.store.keep_damaged(id, "loro", &damaged)?;
            // First: the save rewrites the row. A locked note's has no text, and its fields are in
            // the workspace.
            if let Some((row, body)) = self.index.note(id)?.filter(|(m, _)| !m.locked) {
                let then = match had.is_empty() {
                    true => NoteDoc::empty(),
                    false => doc.at(&had)?,
                };
                let mut was = then.meta();
                let now = doc.meta();
                // Nothing is known of what was sent after a lock change, until the next round.
                if vv_of(state, &format!("note:{id}")).is_empty() {
                    if row.updated_at <= now.updated_at {
                        // Older than what the store has: nothing says that it was changed here.
                        was = row.clone();
                    } else if !lost.is_empty() {
                        // The record had the fields until the lock was removed here.
                        let then = self.workspace.at(lost.iter().map(|(_, at)| *at))?;
                        was = then.record(id).map_or(was, |record| record.meta(id));
                    }
                    // A Personal notebook is taken all the same, as nobody can tell.
                    if self.is_private_book(row.notebook_id.as_deref()) {
                        was.notebook_id = now.notebook_id;
                    }
                }
                self.take_unsent(&doc, &row, &was)?;
                recovered = self.recover_typing(row, body, &doc, &then)?;
            }
        }
        self.notes.insert(id.into(), doc);
        self.index.mark_unsent(id)?; // it may have more now than what went out
        if let Err(e) = self.save_received(id) {
            // The next round makes it again.
            recovered.map_or(Ok(()), |new| self.purge_local(&new))?;
            return Err(e);
        }
        self.unreadable.retain(|u| u != id);
        if let Some(version) = renewed {
            // Only now: no device ever gets a version that couldn't be saved. If the workspace
            // can't be, that is tried again: the note is whole, so no other repair comes.
            let gens: Vec<String> = lost.into_iter().map(|(lock_gen, _)| lock_gen).collect();
            self.workspace.set_lock_versions(id, &gens, &version);
            self.workspace.doc().commit();
            self.save_workspace()?;
            if self.carry(id) {
                self.save_again(id)?; // with that version this device can judge
            }
        }
        Ok(true)
    }

    /// The version of the note as it is here, `doc`, that takes the place of lost ones: the caller
    /// names it once `doc` is saved.
    fn renewed_version(&self, id: &str, doc: &NoteDoc) -> Result<String> {
        let seen = token(&self.workspace.doc().oplog_frontiers());
        let before = doc.at(&doc.doc().oplog_vv())?;
        let fields = doc.fields();
        let removed = !self.workspace.is_locked(id);
        let record = self.workspace.record(id).filter(|_| removed);
        if let Some(record) = &record {
            // What Remove Lock did, once more.
            record.copy_once(&fields);
            for (k, v) in self.workspace.put_back_to(id) {
                fields.meta.insert(&k, v).map_err(loro_err)?;
            }
        }
        // As in `make_plain`: a version no other device has yet, and it says what this one knew.
        fields.touch(fields.updated_at());
        commit_copied(doc.doc(), &seen);
        let version = doc.version();
        // If the note was changed later than the record, its title and tags go on top. (Which of the
        // other changes stays, `carry` sees.)
        if record.is_some_and(|r| before.meta().updated_at > r.meta(id).updated_at) {
            before.fields().copy_once(&fields);
            commit_copied(doc.doc(), &seen);
        }
        Ok(version)
    }

    /// Puts what was changed here and never went out into `doc`: Trash, notebook, tags, status and
    /// pin. The index `row` has it, where that isn't as it was `then`, at the last sync.
    fn take_unsent(&self, doc: &NoteDoc, row: &NoteMeta, then: &NoteMeta) -> Result<()> {
        if !self.index.changed_since(i64::MAX)?.contains(&row.id) {
            return Ok(()); // all of it went out: a row that differs is behind
        }
        let (now, f) = (doc.meta(), doc.fields());
        let at = row.updated_at.max(now.updated_at);
        // In Personal by now: that wins, as in `import_fields`. (`then` has it already if the move
        // came here and still waits for another change.)
        let stays = self.is_private_book(now.notebook_id.as_deref())
            && !self.is_private_book(row.notebook_id.as_deref());
        // Tags added elsewhere stay, too.
        let mut tags = now.tags.clone();
        tags.retain(|t| row.tags.contains(t) || !then.tags.contains(t));
        let added = |t: &&String| !then.tags.contains(t) && !now.tags.contains(t);
        tags.extend(row.tags.iter().filter(added).cloned());
        let patch = MetaPatch {
            notebook_id: (row.notebook_id != then.notebook_id && !stays)
                .then(|| row.notebook_id.clone()),
            tags: (tags != now.tags).then_some(tags),
            status: (row.status != then.status).then_some(row.status),
            pinned: (row.pinned != then.pinned).then_some(row.pinned),
        };
        if patch != MetaPatch::default() {
            f.patch_meta(&patch, at);
        }
        if (row.trashed, row.personal_trash) != (then.trashed, then.personal_trash) {
            f.set_personal_trash(row.personal_trash || (row.trashed && now.personal_trash));
            if row.trashed {
                f.set_reminder(None, at); // see `trash_note`
                f.set_reminder_snooze(None);
            }
            f.set_trashed(row.trashed, at);
        }
        doc.doc().commit();
        Ok(())
    }

    /// Typing that never went out was in the damaged file, but the index has the text too. It
    /// becomes a note of its own: merged into `doc`, a row that is behind could undo changes.
    /// `then`: the note as it was at the last sync. Returns the new note's id.
    fn recover_typing(
        &mut self,
        meta: NoteMeta,
        body: String,
        doc: &NoteDoc,
        then: &NoteDoc,
    ) -> Result<Option<String>> {
        let known: Vec<String> = [then, doc]
            .iter()
            .flat_map(|d| {
                let raw = d.doc().get_text("title").to_string(); // see `take_late`
                [d.meta().title, raw, d.body()]
            })
            .collect();
        let known: BTreeSet<&str> = known.iter().flat_map(|t| t.lines()).collect();
        let typed = |l: &str| !l.trim().is_empty() && !known.contains(l);
        if !typed(&meta.title) && !body.lines().any(typed) {
            return Ok(None);
        }
        // Personal if either is: the row doesn't know of a move made elsewhere.
        let now = doc.meta();
        let notebook_id = if self.is_private(&meta) || self.is_private(&now) {
            let mut books = [&meta, &now].into_iter().flat_map(|m| &m.notebook_id);
            match books.find(|nb| self.workspace.is_personal(nb)) {
                Some(nb) => Some(nb.clone()),
                None => Some(self.personal_home()?), // it isn't here, or the note was trashed
            }
        } else {
            meta.notebook_id
        };
        let new = self.create_complete_note(&NewNote {
            title: format!("{} (recovered)", meta.title).trim().into(),
            body,
            notebook_id,
            tags: meta.tags,
            status: meta.status,
            trashed: meta.trashed,
            created_at: Some(meta.created_at),
            updated_at: Some(now_ms()),
            ..Default::default()
        })?;
        Ok(Some(new.id))
    }

    /// The notes by the title the lists show, or by id.
    fn names(&self, ids: &[String]) -> Result<Vec<String>> {
        let name = |id: &String| {
            let meta = match self.locked_meta(id) {
                Some(m) => Some(m),
                None => self.index.note(id)?.map(|(m, _)| m),
            };
            Ok(match meta {
                Some(m) if m.title.trim().is_empty() => "Untitled".into(),
                Some(m) => m.title,
                None => id.clone(),
            })
        };
        ids.iter().map(name).collect()
    }

    /// Whether the note has a sealed file that is known to be damaged, and no plain one.
    fn sealed_damage(&self, id: &str) -> bool {
        match self.store.read_locked(id) {
            Ok(Some(_)) if self.store.read_note(id).is_ok() => false,
            Ok(Some(sealed)) => self.damaged_sealed(id, &sealed),
            _ => false, // not there, or it can't be read now
        }
    }

    fn damaged_sealed(&self, id: &str, sealed: &[u8]) -> bool {
        // A damaged plain file, sealed while the lock key wasn't held (see `seal_piece`).
        let late = |key: &Key| open(key, &pending_aad(id), sealed).is_ok();
        match self.open_held(id, sealed) {
            Some(u) => !decodes(&u),
            None if self.late_key.as_ref().is_some_and(late) => true,
            None => self.is_unlocked() && self.holds_every_key(),
        }
    }

    /// A note's sealed file, once its record is gone, becomes a pending entry: it may hold edits
    /// the plain note lacks, or be all there is of the note, and needs its key to be read.
    pub(crate) fn sealed_to_pending(&self, id: &str) -> Result<()> {
        if self.workspace.is_purged(id) {
            return Ok(()); // there is no note to go into
        }
        if let Some(sealed) = self.store.read_locked(id)? {
            if self.sealed_damage(id) {
                self.store.write_note(id, &sealed)?; // see `convert_plain_copies`
                return self.store.delete_locked(id);
            }
            // The record is gone, so its lock was removed: any removed generation says so.
            let lock_gen = self.workspace.removed_gens(id).pop();
            self.store
                .add_pending_gen(id, PendingKind::Sealed, &sealed, lock_gen.as_deref())?;
            self.store.delete_locked(id)?;
        }
        Ok(())
    }

    /// Merges the pending entries this device may merge now (see `pending_content`) into their
    /// notes, locked or plain, which then go out. Run in each round with the vault key, and at
    /// unlock without it (sealed entries only). The rest wait: for a key, or for a change that
    /// isn't here yet. The latter aren't read again until something changed (see `Waits`).
    /// First, sealed files whose lock was removed elsewhere join them: the removal can come after
    /// the plain note it goes with, and then nothing else would make that note.
    pub(crate) fn fold_pending(&mut self, key: Option<&Key>) -> Result<()> {
        for id in self.store.sealed_ids()? {
            // With no lock ever removed, it is a stray copy of a lock cut short.
            if !self.workspace.is_locked(&id) && !self.workspace.removed_gens(&id).is_empty() {
                let _ = self.sealed_to_pending(&id); // tried again each round
            }
        }
        let mut ids = self.store.pending_ids()?;
        ids.retain(|id| !self.workspace.is_purged(id)); // `purge_deleted` removes those
        self.waits.retain(|id, _| ids.contains(id));
        for id in ids {
            let locked = self.workspace.is_locked(&id);
            if locked && self.locked_key(&id).is_err() {
                continue; // waits for an unlock
            }
            let now = self.waits_now(&id)?;
            if key.is_some() && self.waits.get(&id) == Some(&now) {
                continue;
            }
            self.waits.remove(&id);
            if self.unread(&id) {
                if key.is_some() {
                    self.waits.insert(id, now); // until the note is put right
                }
                continue;
            }
            let mut parts = vec![];
            for (kind, path, bytes) in self.store.pending(&id)? {
                if let Some(u) = self.pending_content(&id, key, kind, &path, &bytes) {
                    parts.push((kind, path, u));
                }
            }
            if parts.is_empty() {
                if key.is_some() && !locked && !self.store.has_note(&id) {
                    self.waits.insert(id, now); // for its key, or a snapshot with the plain note
                }
                continue;
            }
            let new = matches!(self.doc(&id), Err(Error::NotFound(_)));
            let empty = NoteDoc::empty();
            for (_, _, u) in &parts {
                self.import_note(if new { &empty } else { &self.notes[&id] }, u)?;
            }
            // Together they can be all of a plain note. If not, they wait for the rest.
            if new && (locked || empty.meta().id == id) {
                self.notes.insert(id.clone(), empty);
            }
            let (merged, left): (Vec<_>, Vec<_>) =
                (parts.into_iter()).partition(|(_, _, u)| self.has(&id, u));
            if !merged.is_empty() {
                self.index.mark_unsent(&id)?; // before the entries go: they may hold typing from here
                self.carry(&id);
                self.save(&id)?;
                for (_, path, _) in merged {
                    let _ = fs::remove_file(path); // merged; a leftover merges again
                }
            } else if new {
                self.notes.remove(&id);
            }
            // A lock came or went since: what waits gets the key its note has now.
            for (kind, path, u) in &left {
                match (locked, kind, key) {
                    (true, PendingKind::Plain, _) => {
                        let sealed = seal(self.locked_key(&id)?, &locked_aad(&id), u);
                        let lock_gen = self.workspace.locked_gen(&id);
                        self.store.add_pending_gen(
                            &id,
                            PendingKind::Sealed,
                            &sealed,
                            lock_gen.as_deref(),
                        )?;
                    }
                    (false, PendingKind::Sealed, Some(key)) => {
                        let sealed = seal(key, &pending_aad(&id), u);
                        self.store.add_pending(&id, PendingKind::Plain, &sealed)?;
                    }
                    _ => continue,
                }
                fs::remove_file(path)?;
            }
            // Gone once empty, so the note has no pending files left here.
            let _ = fs::remove_dir(self.store.root().join("pending").join(&id));
            if !left.is_empty() && key.is_some() {
                let now = self.waits_now(&id)?;
                self.waits.insert(id, now);
            }
        }
        Ok(())
    }

    fn waits_now(&mut self, id: &str) -> Result<Waits> {
        // Opening a note that isn't here would read the pending files.
        let here = self.notes.contains_key(id) || self.store.has_note(id);
        let note = if here { self.doc(id).ok() } else { None };
        Ok(Waits {
            note: note.map(|d| d.doc().oplog_vv()).unwrap_or_default(),
            workspace: self.workspace.doc().oplog_vv(),
            files: self.store.pending_files(id)?,
        })
    }

    /// Whether a change from another device waits here for one that hasn't come.
    fn awaits_changes(&self) -> Result<bool> {
        Ok(!self.waits.is_empty() || self.workspace.waiting()?.is_some())
    }
}
