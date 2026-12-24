//! Sync: each device appends sealed change files to `devices/<id>/<seq>.bin`
//! and imports everyone else's. Loro merges; files never conflict because each
//! device writes only its own directory.
use std::collections::BTreeMap;

use loro::{ExportMode, LoroDoc, VersionVector};
use serde::{Deserialize, Serialize};

use crate::crypto::{Key, open, seal};
use crate::{Error, NoteDoc, Result, StoreError, SyncStore, Vault, new_id, now_ms};

/// A device writes a full snapshot every this many of its own change files, then prunes what it covers.
pub const SNAPSHOT_EVERY: u64 = 50;

/// The image blobs a round found to move. `run` moves them; it needs no vault lock, so a
/// caller can let editing go on meanwhile.
#[must_use]
pub struct ImageWork {
    device_id: String,
    images: std::path::PathBuf,
    /// (blob id, image hash) to upload.
    up: Vec<(String, String)>,
    /// Blob ids to download.
    down: Vec<String>,
}

/// The blob name hides the image hash: without the key nobody can test for a known picture.
fn blob_id(key: &Key, hash: &str) -> String {
    crate::images::sha256_hex(&[&key.0, hash.as_bytes()])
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
        for (id, hash) in &self.up {
            let rel = format!("blobs/{id}.bin");
            let Ok((bytes, _)) = crate::images::read_media(&self.images, hash) else {
                report.skipped += 1;
                continue;
            };
            store.write(&rel, &seal(key, rel.as_bytes(), &bytes))?;
            done(&self.device_id, id)?;
        }
        for id in &self.down {
            let rel = format!("blobs/{id}.bin");
            let sealed = match store.read(&rel) {
                Ok(sealed) => sealed,
                Err(StoreError::NotFound) => {
                    report.skipped += 1; // gone since the listing: retried next round
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            match open(key, rel.as_bytes(), &sealed) {
                // A blob that isn't an image or recording, or doesn't match its name is skipped, never fatal.
                Ok(bytes) => match crate::images::store_media(&self.images, &bytes) {
                    Ok((hash, _)) if blob_id(key, &hash) == *id => done(&self.device_id, id)?,
                    _ => report.skipped += 1,
                },
                Err(_) => report.skipped += 1, // still uploading or damaged: retried next round
            }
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
    pub last_round_ms: i64,
    /// Image blobs already uploaded or downloaded (blob ids).
    #[serde(default)]
    pub blobs: std::collections::BTreeSet<String>,
    /// Last image clean-up (Unix ms).
    #[serde(default)]
    pub last_gc_ms: i64,
    /// A note was locked: the next round writes a snapshot, so the plain copy leaves the folder.
    #[serde(default)]
    pub snapshot_due: bool,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    /// Change files written (0 or 1).
    pub sent: usize,
    /// Change files imported from other devices.
    pub received: usize,
    /// Files that could not be opened this round (still uploading, damaged, or another key).
    pub skipped: usize,
}

#[derive(Serialize, Deserialize)]
struct DeviceState {
    name: String,
    last_seen: i64,
    read_upto: BTreeMap<String, u64>,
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
                    last_seen: ds.map(|d| d.last_seen).unwrap_or(0),
                    id,
                }
            })
            .collect();
        out.sort_by_key(|d| std::cmp::Reverse(d.last_seen));
        Ok(out)
    }

    /// Removes another device's files from the store (it re-joins from snapshots if it ever syncs again).
    pub fn forget_device(&self, store: &dyn SyncStore, id: &str) -> Result<()> {
        let me = self.store.read_sync_state()?.unwrap_or_default().device_id;
        if id == me || id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(Error::Invalid("not a device you can forget".into()));
        }
        Ok(store.remove_device(id)?)
    }
}

fn file_name(seq: u64) -> String {
    format!("{seq:012}.bin")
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
    pub fn reset_sync_identity(&self, device_id: &str) -> Result<()> {
        self.store.write_sync_state(&SyncState {
            device_id: device_id.into(),
            ..Default::default()
        })
    }

    /// Copies this device's unpruned change files and state to `to`, then writes a snapshot there.
    /// Idempotent: files already present on `to` with the same length are skipped.
    /// Sealed bytes are copied as they are: their AAD is the path, the same on both stores.
    pub fn move_sync(&mut self, from: &dyn SyncStore, to: &dyn SyncStore, key: &Key) -> Result<()> {
        self.flush()?;
        let state = self.own_sync_state()?;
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
            self.write_snapshot(to, key, &state.device_id, &state)?;
        }
        Ok(())
    }

    /// A snapshot of everything on `store` now, whatever the change-file number.
    pub fn write_snapshot_now(&mut self, store: &dyn SyncStore, key: &Key) -> Result<()> {
        self.flush()?;
        let state = self.own_sync_state()?;
        self.write_snapshot(store, key, &state.device_id, &state)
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
        self.flush()?;
        let mut state = self.own_sync_state()?;
        let me = state.device_id.clone();
        let round_start = now_ms();
        let mut report = SyncReport::default();

        // 1. Send: everything changed since the last round, in one file.
        let mut entries = vec![];
        if let Some(u) = updates_since(self.workspace.doc(), &vv_of(&state, "workspace")) {
            entries.push(("workspace".to_string(), u));
        }
        // ponytail: a 1 s margin covers clock steps between rounds; a persisted outbox would be exact.
        for id in self.index.changed_since(state.last_round_ms - 1000)? {
            // ponytail: a locked note sends nothing until it gets its own sealed entries (Task 7).
            if self.workspace.is_locked(&id) {
                continue;
            }
            let k = format!("note:{id}");
            let sent = vv_of(&state, &k);
            if let Ok(doc) = self.doc(&id)
                && let Some(u) = updates_since(doc.doc(), &sent)
            {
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
        for id in entries.iter().filter_map(|(k, _)| k.strip_prefix("note:")) {
            self.index.sent(id)?;
        }

        // 2. Receive: each other device's files strictly in order; stop at the first that won't open.
        let mut snapshots_read = false;
        for dev in store.devices()?.into_iter().filter(|d| *d != me) {
            let mut next = state.read_upto.get(&dev).copied().unwrap_or(0) + 1;
            loop {
                let rel = format!("devices/{dev}/{}", file_name(next));
                let sealed = match store.read(&rel) {
                    Ok(sealed) => sealed,
                    Err(StoreError::NotFound) => {
                        // Usually just "nothing new". It means "pruned" only for a device we've never read
                        // or when later files exist: then catch up from snapshots, once per round.
                        let pruned = !state.read_upto.contains_key(&dev)
                            || store.list(&format!("devices/{dev}"))?.iter().any(|n| {
                                n.trim_end_matches(".bin")
                                    .parse::<u64>()
                                    .is_ok_and(|q| q > next)
                            });
                        if pruned && !snapshots_read {
                            snapshots_read = true;
                            if self.import_snapshots(store, key, &me, &mut state)? {
                                next = state.read_upto.get(&dev).copied().unwrap_or(0) + 1;
                                continue;
                            }
                        }
                        break;
                    }
                    Err(e) => return Err(e.into()),
                };
                let Ok(entries) = open(key, rel.as_bytes(), &sealed).and_then(|p| decode(&p))
                else {
                    report.skipped += 1;
                    break;
                };
                let touched = self.import_entries(&entries)?;
                self.mark_exported(&mut state, touched.into_iter());
                state.read_upto.insert(dev.clone(), next);
                self.store.write_sync_state(&state)?;
                report.received += 1;
                next += 1;
            }
        }

        let images = self.plan_images(store, key, &mut state)?;

        if report.sent == 1 && state.seq.is_multiple_of(SNAPSHOT_EVERY) {
            self.write_snapshot(store, key, &me, &state)?;
        }
        self.prune(store, key, &me)?;

        // 3. Tell other devices how far this one has read (used for pruning).
        let rel = format!("devices/{me}/state");
        let ds = DeviceState {
            name: device_name.into(),
            last_seen: now_ms(),
            read_upto: state.read_upto.clone(),
        };
        store.write(
            &rel,
            &seal(key, rel.as_bytes(), &serde_json::to_vec(&ds).expect("json")),
        )?;
        state.last_round_ms = round_start;
        self.store.write_sync_state(&state)?;
        Ok((report, images))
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
        me: &str,
        state: &SyncState,
    ) -> Result<()> {
        let mut covered = state.read_upto.clone();
        covered.insert(me.to_string(), state.seq);
        let mut entries = vec![(
            "covered".to_string(),
            serde_json::to_vec(&covered).expect("json"),
        )];
        entries.push(("workspace".into(), self.workspace.snapshot()));
        for id in self.store.note_ids()? {
            if let Ok(doc) = self.doc(&id) {
                entries.push((format!("note:{id}"), doc.snapshot()));
            }
        }
        let rel = format!("snapshots/{me}-{}", file_name(state.seq));
        store.write(&rel, &seal(key, rel.as_bytes(), &encode(&entries)))?;
        for old in store
            .list("snapshots")?
            .into_iter()
            .filter(|n| n.starts_with(me) && format!("snapshots/{n}") != rel)
        {
            store.remove(&format!("snapshots/{old}"))?;
        }
        Ok(())
    }

    /// Imports every readable snapshot; raises `read_upto` to what they cover. Returns whether any helped.
    fn import_snapshots(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        me: &str,
        state: &mut SyncState,
    ) -> Result<bool> {
        let mut helped = false;
        for name in store.list("snapshots")? {
            let rel = format!("snapshots/{name}");
            let sealed = match store.read(&rel) {
                Ok(sealed) => sealed,
                Err(StoreError::NotFound) => continue, // its writer just replaced it
                Err(e) => return Err(e.into()),
            };
            let Ok(entries) = open(key, rel.as_bytes(), &sealed).and_then(|p| decode(&p)) else {
                continue;
            };
            let Some((_, cov)) = entries.iter().find(|(k, _)| k == "covered") else {
                continue;
            };
            let covered: BTreeMap<String, u64> =
                serde_json::from_slice(cov).map_err(|e| Error::Invalid(e.to_string()))?;
            let touched = self.import_entries(&entries)?;
            self.mark_exported(state, touched.into_iter());
            for (dev, seq) in covered.into_iter().filter(|(d, _)| d != me) {
                let cur = state.read_upto.entry(dev).or_insert(0);
                if seq > *cur {
                    *cur = seq;
                    helped = true;
                }
            }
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

    /// Removes blobs of collected images; lists new local images to upload and unknown
    /// blobs to download.
    fn plan_images(
        &mut self,
        store: &dyn SyncStore,
        key: &Key,
        state: &mut SyncState,
    ) -> Result<ImageWork> {
        // Clean-up reads every note body: once a day is plenty for a 30-day grace period.
        let gc_due = now_ms() - state.last_gc_ms >= 24 * 3600 * 1000;
        if gc_due {
            state.last_gc_ms = now_ms();
        }
        for hash in if gc_due {
            self.collect_images(now_ms())?
        } else {
            vec![]
        } {
            let id = blob_id(key, &hash);
            store.remove(&format!("blobs/{id}.bin"))?;
            state.blobs.remove(&id);
        }
        let present: std::collections::BTreeSet<String> = store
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
        let down = present
            .into_iter()
            .filter(|id| !state.blobs.contains(id))
            .collect();
        Ok(ImageWork {
            device_id: state.device_id.clone(),
            images: self.images_dir(),
            up,
            down,
        })
    }

    fn mark_exported(&mut self, state: &mut SyncState, keys: impl Iterator<Item = String>) {
        for k in keys {
            let vv = match k.strip_prefix("note:") {
                Some(id) => self.notes.get(id).map(|d| d.doc().oplog_vv()),
                None => Some(self.workspace.doc().oplog_vv()),
            };
            if let Some(vv) = vv {
                state.exported.insert(k, vv.encode());
            }
        }
    }

    /// Imports one change file. Returns the doc keys it touched.
    fn import_entries(&mut self, entries: &[(String, Vec<u8>)]) -> Result<Vec<String>> {
        let mut touched = vec![];
        // Workspace first: it carries the `purged` list that decides which notes to skip.
        for (k, bytes) in entries.iter().filter(|(k, _)| k == "workspace") {
            let before = self.workspace.doc().oplog_vv();
            self.workspace
                .doc()
                .import(bytes)
                .map_err(|e| Error::Loro(e.to_string()))?;
            if self.workspace.doc().oplog_vv() != before {
                self.save_workspace()?;
                // Records may have come or changed: locked rows lose their text, get new titles.
                self.index_locked_notes()?;
                touched.push(k.clone());
            }
        }
        // Only a changed workspace can have new purges; the list only grows, so don't rescan it per file.
        for id in if touched.is_empty() {
            vec![]
        } else {
            self.workspace.purged()
        } {
            if self.store.has_note_files(&id) || self.workspace.is_locked(&id) {
                self.purge_local(&id)?;
            }
        }
        for (k, bytes) in entries {
            let Some(id) = k.strip_prefix("note:") else {
                continue;
            };
            if self.workspace.is_purged(id) {
                continue;
            }
            match self.doc(id) {
                Ok(doc) => {
                    let before = doc.doc().oplog_vv();
                    doc.doc()
                        .import(bytes)
                        .map_err(|e| Error::Loro(e.to_string()))?;
                    if doc.doc().oplog_vv() == before {
                        continue; // already had all of it (e.g. from a snapshot): nothing to write
                    }
                }
                Err(Error::NotFound(_)) => {
                    let doc = NoteDoc::from_updates(bytes)?;
                    if doc.meta().id != id {
                        return Err(Error::Invalid(format!(
                            "change file entry {k} holds another note"
                        )));
                    }
                    self.notes.insert(id.to_string(), doc);
                }
                Err(e) => return Err(e),
            }
            self.save(id)?;
            touched.push(k.clone());
        }
        Ok(touched)
    }
}
