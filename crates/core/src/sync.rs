//! Folder sync: each device appends sealed change files to `devices/<id>/<seq>.bin`
//! and imports everyone else's. Loro merges; files never conflict because each
//! device writes only its own directory.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use loro::{ExportMode, LoroDoc, VersionVector};
use serde::{Deserialize, Serialize};

use crate::crypto::{Key, open, seal};
use crate::{Error, NoteDoc, Result, Vault, new_id, now_ms};

/// The sync target: a folder that some other tool (iCloud Drive, Dropbox, Syncthing…) replicates.
/// A device writes a full snapshot every this many of its own change files, then prunes what it covers.
pub const SNAPSHOT_EVERY: u64 = 50;

pub struct Folder(PathBuf);

impl Folder {
    pub fn new(root: &Path) -> Folder {
        Folder(root.to_path_buf())
    }
    pub fn root(&self) -> &Path {
        &self.0
    }
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<()> {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().expect("has parent"))?;
        let tmp = path.with_file_name(format!(".{}.tmp", new_id()));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }
    fn read(&self, rel: &str) -> Result<Vec<u8>> {
        Ok(fs::read(self.0.join(rel))?)
    }
    fn remove(&self, rel: &str) {
        let _ = fs::remove_file(self.0.join(rel));
    }
    fn list(&self, dir: &str) -> Vec<String> {
        let Ok(rd) = fs::read_dir(self.0.join(dir)) else {
            return vec![];
        };
        rd.flatten()
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .filter(|n| n.ends_with(".bin"))
            .collect()
    }
    /// Other devices' ids (directory names under `devices/`).
    fn devices(&self) -> Vec<String> {
        let Ok(rd) = fs::read_dir(self.0.join("devices")) else {
            return vec![];
        };
        rd.flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .collect()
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

/// A device that syncs through the folder, for the settings list.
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
    pub fn sync_devices(&self, folder: &Folder, key: &Key) -> Result<Vec<DeviceInfo>> {
        let me = self.store.read_sync_state()?.unwrap_or_default().device_id;
        let mut out: Vec<DeviceInfo> = folder
            .devices()
            .into_iter()
            .map(|id| {
                let rel = format!("devices/{id}/state");
                let ds = folder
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

    /// Removes another device's files from the folder (it re-joins from snapshots if it ever syncs again).
    pub fn forget_device(&self, folder: &Folder, id: &str) -> Result<()> {
        let me = self.store.read_sync_state()?.unwrap_or_default().device_id;
        if id == me || id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(Error::Invalid("not a device you can forget".into()));
        }
        let dir = folder.root().join("devices").join(id);
        if dir.is_dir() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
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
    /// One sync round against `folder`: send local changes, import other devices' files.
    pub fn sync(&mut self, folder: &Folder, key: &Key, device_name: &str) -> Result<SyncReport> {
        self.flush()?;
        let mut state: SyncState = self.store.read_sync_state()?.unwrap_or_default();
        if state.device_id.is_empty() {
            state.device_id = new_id();
            self.store.write_sync_state(&state)?; // one identity per vault, even if this round fails
        }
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
            let k = format!("note:{id}");
            let sent = vv_of(&state, &k);
            if let Ok(doc) = self.doc(&id)
                && let Some(u) = updates_since(doc.doc(), &sent)
            {
                entries.push((k, u));
            }
        }
        if !entries.is_empty() {
            let rel = format!("devices/{me}/{}", file_name(state.seq + 1));
            folder.write(&rel, &seal(key, rel.as_bytes(), &encode(&entries)))?;
            state.seq += 1;
            report.sent = 1;
        }
        self.mark_exported(&mut state, entries.iter().map(|(k, _)| k.clone()));
        // Persist at once: a later failure must never make the next round reuse this file number.
        self.store.write_sync_state(&state)?;

        // 2. Receive: each other device's files strictly in order; stop at the first that won't open.
        let mut snapshots_read = false;
        for dev in folder.devices().into_iter().filter(|d| *d != me) {
            let mut next = state.read_upto.get(&dev).copied().unwrap_or(0) + 1;
            loop {
                let rel = format!("devices/{dev}/{}", file_name(next));
                let Ok(sealed) = folder.read(&rel) else {
                    // Usually just "nothing new". It means "pruned" only for a device we've never read
                    // or when later files exist: then catch up from snapshots, once per round.
                    let pruned = !state.read_upto.contains_key(&dev)
                        || folder.list(&format!("devices/{dev}")).iter().any(|n| {
                            n.trim_end_matches(".bin")
                                .parse::<u64>()
                                .is_ok_and(|q| q > next)
                        });
                    if pruned && !snapshots_read {
                        snapshots_read = true;
                        if self.import_snapshots(folder, key, &me, &mut state)? {
                            next = state.read_upto.get(&dev).copied().unwrap_or(0) + 1;
                            continue;
                        }
                    }
                    break;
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

        self.sync_images(folder, key, &mut state, &mut report)?;

        if report.sent == 1 && state.seq.is_multiple_of(SNAPSHOT_EVERY) {
            self.write_snapshot(folder, key, &me, &state)?;
        }
        self.prune(folder, key, &me)?;

        // 3. Tell other devices how far this one has read (used for pruning).
        let rel = format!("devices/{me}/state");
        let ds = DeviceState {
            name: device_name.into(),
            last_seen: now_ms(),
            read_upto: state.read_upto.clone(),
        };
        folder.write(
            &rel,
            &seal(key, rel.as_bytes(), &serde_json::to_vec(&ds).expect("json")),
        )?;
        state.last_round_ms = round_start;
        self.store.write_sync_state(&state)?;
        Ok(report)
    }

    /// Full state of every doc plus what it covers: lets new devices skip pruned change files.
    fn write_snapshot(
        &mut self,
        folder: &Folder,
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
        folder.write(&rel, &seal(key, rel.as_bytes(), &encode(&entries)))?;
        for old in folder
            .list("snapshots")
            .into_iter()
            .filter(|n| n.starts_with(me) && format!("snapshots/{n}") != rel)
        {
            folder.remove(&format!("snapshots/{old}"));
        }
        Ok(())
    }

    /// Imports every readable snapshot; raises `read_upto` to what they cover. Returns whether any helped.
    fn import_snapshots(
        &mut self,
        folder: &Folder,
        key: &Key,
        me: &str,
        state: &mut SyncState,
    ) -> Result<bool> {
        let mut helped = false;
        for name in folder.list("snapshots") {
            let rel = format!("snapshots/{name}");
            let Ok(entries) = folder
                .read(&rel)
                .and_then(|b| open(key, rel.as_bytes(), &b))
                .and_then(|p| decode(&p))
            else {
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
    fn prune(&self, folder: &Folder, key: &Key, me: &str) -> Result<()> {
        let Some(snap) = folder
            .list("snapshots")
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
        for dev in folder.devices().into_iter().filter(|d| d != me) {
            let rel = format!("devices/{dev}/state");
            let read = folder
                .read(&rel)
                .ok()
                .and_then(|b| open(key, rel.as_bytes(), &b).ok());
            match read.and_then(|p| serde_json::from_slice::<DeviceState>(&p).ok()) {
                Some(ds) if ds.last_seen < cutoff => {} // inactive: re-bootstraps from the snapshot if it returns
                Some(ds) => bound = bound.min(ds.read_upto.get(me).copied().unwrap_or(0)),
                None => bound = 0, // unknown progress: keep everything
            }
        }
        for name in folder.list(&format!("devices/{me}")) {
            if name
                .trim_end_matches(".bin")
                .parse::<u64>()
                .is_ok_and(|seq| seq <= bound)
            {
                folder.remove(&format!("devices/{me}/{name}"));
            }
        }
        Ok(())
    }

    /// Uploads new local images, downloads unknown blobs, removes blobs of collected images.
    fn sync_images(
        &mut self,
        folder: &Folder,
        key: &Key,
        state: &mut SyncState,
        report: &mut SyncReport,
    ) -> Result<()> {
        // The blob name hides the image hash: without the key nobody can test for a known picture.
        let blob_id = |hash: &str| crate::images::sha256_hex(&[&key.0, hash.as_bytes()]);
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
            let id = blob_id(&hash);
            folder.remove(&format!("blobs/{id}.bin"));
            state.blobs.remove(&id);
        }
        let present: std::collections::HashSet<String> = folder.list("blobs").into_iter().collect();
        for hash in self.image_hashes() {
            let id = blob_id(&hash);
            if present.contains(&format!("{id}.bin")) {
                state.blobs.insert(id); // already there (another device pasted the same image)
                continue;
            }
            // Missing: never uploaded, or another device collected it while this one may still use it.
            {
                let rel = format!("blobs/{id}.bin");
                let Ok((bytes, _)) = self.image(&hash) else {
                    report.skipped += 1;
                    continue;
                };
                folder.write(&rel, &seal(key, rel.as_bytes(), &bytes))?;
                state.blobs.insert(id);
            }
        }
        for name in folder.list("blobs") {
            let id = name.trim_end_matches(".bin").to_string();
            if state.blobs.contains(&id) {
                continue;
            }
            let rel = format!("blobs/{name}");
            match folder
                .read(&rel)
                .and_then(|b| open(key, rel.as_bytes(), &b))
            {
                // A blob that isn't an image or doesn't match its name is skipped, never fatal.
                Ok(bytes) => match self.add_image(&bytes) {
                    Ok(hash) if blob_id(&hash) == id => {
                        state.blobs.insert(id);
                    }
                    _ => report.skipped += 1,
                },
                Err(_) => report.skipped += 1, // still uploading or damaged: retried next round
            }
        }
        Ok(())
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
                touched.push(k.clone());
            }
        }
        // Only a changed workspace can have new purges; the list only grows, so don't rescan it per file.
        for id in if touched.is_empty() {
            vec![]
        } else {
            self.workspace.purged()
        } {
            if self.store.read_note(&id).is_ok() {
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
