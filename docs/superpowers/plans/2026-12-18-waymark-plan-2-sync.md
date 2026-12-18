# Waymark Plan 2: Encrypted folder sync

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Two or more desktops that point Waymark at the same folder (iCloud Drive, Dropbox, Syncthing…) see each other's notes, notebooks and tags, merged automatically. The folder only ever holds encrypted files.

**Architecture:**
- **The sync engine:** a pure-Rust engine in `crates/core/src/sync.rs` exports each doc's Loro updates since the last round into one encrypted change file per round, written under `devices/<device-id>/<seq>.bin`. It reads other devices' new files and imports them, then saves and reindexes.
- **Crypto:** `crates/core/src/crypto.rs` holds a random master key, wrapped in `vault.json` by an Argon2id passphrase key and by a recovery key, and seals every file with XChaCha20-Poly1305.
- **The app:** it adds a Sync screen (choose folder, set up or unlock, recovery key), sync triggers, and status in the status bar.

**Tech Stack:** loro 1.21 (`ExportMode::updates`, `VersionVector`), chacha20poly1305 (XChaCha20Poly1305), argon2, getrandom, keyring (OS keychain), tauri-plugin-dialog.

**Spec:** docs/superpowers/specs/2026-12-18-waymark-design.md, sections Sync, Encryption, Anti-goals.

## Global Constraints

- Never lose or silently corrupt a note during sync or a merge (anti-goal 1).
- The storage provider can't read note content: every file except `vault.json` is ciphertext, and file names show only the device id and sequence number.
- One change file per sync round, holding every doc changed in it.
- A device unseen for 90 days is inactive. Change files are pruned only once a snapshot covers them **and** every active device has read them.
- Lost passphrase plus lost recovery key means the synced data can't be recovered. Local data is unaffected.
- Argon2id parameters live in `vault.json`; the default is m=64 MiB, t=3, p=1.

## Review Focus

1. **The same note edited on two devices before either syncs:** both edits survive, merged by character. Test in Task 3.
2. **A note deleted forever (Empty Trash) on device A while device B still has it:** it must not come back on A from B's old updates. Test in Task 3.
3. **A wrong passphrase, or a tampered or swapped file:** a clear error, nothing imported, local notes untouched. Test in Tasks 1 and 3.
4. **A new device joining after old change files were pruned:** it gets everything from the snapshot plus the later files. Test in Task 4.
5. **A half-written file in the folder (a cloud client still uploading):** skipped this round and read next round, never treated as fatal. Test in Task 3.

---

### Task 1: Crypto: master key, wrapping, sealing

**Files:** Create `crates/core/src/crypto.rs`; Test `crates/core/tests/crypto.rs`

**Interfaces:**
- Produces:
  - `pub struct Key([u8; 32])`
  - `pub struct KdfParams { m_kib: u32, t: u32, p: u32 }` with `Default` set to 65536/3/1
  - `pub struct VaultFile` (serde; it is `vault.json`)
  - `VaultFile::create(pass: &str, params: KdfParams) -> (VaultFile, Key /*master*/, String /*recovery key*/)`
  - `VaultFile::unlock(&self, pass: &str) -> Result<Key>`
  - `VaultFile::unlock_recovery(&self, rk: &str) -> Result<Key>`
  - `VaultFile::rewrap(&mut self, master: &Key, new_pass: &str)`
  - `seal(key, aad: &[u8], plain) -> Vec<u8>` (24-byte random nonce followed by the ciphertext)
  - `open(key, aad, sealed) -> Result<Vec<u8>>`
  - `Error::Locked(String)` for a wrong passphrase or key, or a failed authentication check

- [ ] Tests:
  - `wrong_passphrase_fails`
  - `recovery_key_unlocks_same_master`
  - `rewrap_keeps_master`
  - `tampered_or_swapped_file_rejected`: a flipped byte fails; a different `aad` fails.
  - `recovery_key_is_human_typable`: Crockford base32, in groups of 4, ignoring dashes and case when read back.
- [ ] Watch them fail, implement, watch them pass, commit.

### Task 2: Device identity and local sync state

**Files:** Create `crates/core/src/sync.rs` (state part); modify `store.rs`

**Interfaces:**
- Produces:
  - `SyncState { device_id, seq: u64, read_upto: BTreeMap<String,u64>, exported: BTreeMap<String /*doc key*/, Vec<u8> /*encoded VV*/> }`, persisted atomically at `<data>/sync.json`
  - The doc keys are `note:<id>` and `workspace`.
- Test: `sync_state_roundtrips_and_device_id_is_stable`.

### Task 3: A sync round (folder backend)

**Files:** `crates/core/src/sync.rs`, `vault.rs`, `workspace.rs`; Test `crates/core/tests/sync.rs`

**Interfaces:**
- Produces:
  - `pub struct Folder(PathBuf)`, used for list, read and atomic write.
  - `Vault::sync(&mut self, folder: &Folder, key: &Key) -> Result<SyncReport { sent: usize, received: usize, skipped: usize }>`
- A round, under the vault lock:
  1. `flush()`.
  2. For each doc whose `oplog_vv` is past its `exported` VV, export the updates.
  3. If there are any, seal one change file at `devices/<me>/<seq:012>.bin`. Its `aad` is the relative path, and its body is length-prefixed `(key, bytes)` entries.
  4. For each other device, open every file with seq greater than `read_upto` in order. If opening fails (partial or foreign), stop reading that device this round and count it as skipped. Otherwise import each entry: workspace, or note (load or create from updates), skipping ids listed in the workspace map `purged`.
  5. Save and reindex the touched notes, then set `exported` to the current VV of every touched doc.
  6. Write the encrypted `devices/<me>/state`: name, last_seen, read_upto.
- `empty_trash` records the ids in the workspace `purged` map (synced) before deleting them.
- Tests use two Vaults in two temp dirs sharing one temp folder:
  - `notes_notebooks_and_tags_reach_the_other_device`
  - `concurrent_edits_to_one_note_merge`: both texts present.
  - `purged_note_is_not_resurrected`
  - `tampered_change_file_is_skipped_not_fatal`: local data unchanged; the next round still works once the file is fixed or removed.
  - `half_written_file_is_retried_next_round`
  - `nothing_changed_writes_no_file`

### Task 4: Snapshots and pruning

**Interfaces:**
- Every 50 own change files, write the sealed `snapshots/<me>-<seq>.bin`: every doc's full snapshot plus a `covered: device→seq` map.
- A device whose `read_upto` is empty bootstraps from the newest snapshot, then reads the change files after `covered`.
- Prune own change files with seq ≤ min(the newest own snapshot's covered[me], each active device's state.read_upto[me]). Inactive means last_seen older than 90 days.
- Tests:
  - `new_device_bootstraps_from_snapshot_after_prune`
  - `files_not_yet_read_by_an_active_device_are_kept`
  - `inactive_device_does_not_block_pruning`: inject last_seen.

### Task 5: App: Sync screen, triggers, status

**Files:**
- `app/src-tauri/src/sync.rs`: commands `sync_status`, `sync_setup(folder, passphrase) -> recovery key`, `sync_unlock(folder, passphrase|recovery)`, `sync_now`, `sync_disconnect`, `change_passphrase`.
- The master key is cached in the keychain (`keyring`, service `app.waymark.desktop`, user = folder path).
- A background thread syncs every 30 s, 5 s after a change, and on window focus. A `waymark://synced` event makes the UI refetch.
- `app/src/components/SyncPanel.tsx` is opened from the Settings icon on the rail. The status bar shows Local only / Synced · <folder name> · time / Sync error.
- Tests:
  - an IPC test: setup on device A, unlock on B, a note created on A appears on B after `sync_now` on both.
  - a jsdom test: the setup flow shows the recovery key once and requires the "I saved it" confirmation.
