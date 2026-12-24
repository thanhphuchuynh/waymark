# Personal space and locked notes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Notes can live in a Personal section that agents and the export folder never see. Any note can be locked. A locked note's text, history, transcripts and images are encrypted on disk and in sync with a lock key, opened by a lock password, a lock recovery key, or Touch ID / Face ID. Its title and other metadata stay visible and editable without the key.

**Architecture:** The workspace document gets four things:
- a `personal` flag on top-level notebooks;
- a `settings` map (`agents_see_personal`);
- a `lock_keys` map holding each lock key wrapped twice, once by the password and once by the recovery key;
- a `locked_notes` map with one nested map per locked note. That map is the source of truth for the note's metadata while it is locked.

A locked note's Loro document is sealed into `notes/<id>.locked`. Its media go into `media/<blob id>.locked`, named by `HMAC(lock_key, hash)`. Its index row holds the title only.

Sync sends `lnote:<id>` entries sealed with the lock key. A device without the key keeps what it receives in `pending/<id>/`, still sealed, and merges it at unlock. The core holds the unlocked keys in memory. The runtime locks after 5 idle minutes. WaymarkKit puts Touch ID / Face ID and the Keychain behind protocols. The Mac, iPhone and Tauri apps add the Personal section and the lock UI. Tauri gets the password only.

**Tech Stack:** Rust (`crates/core`, one new direct dependency `zeroize = "1"`, already in `Cargo.lock` through `chacha20poly1305`), UniFFI (`crates/ffi`), `crates/runtime`, Swift (WaymarkKit, Mac AppKit/SwiftUI, iPhone UIKit/SwiftUI), LocalAuthentication, Security (Keychain), Tauri 2 + SolidJS (`app/`).

**Spec:** `docs/superpowers/specs/2026-12-22-personal-locked-audio-images-design.md` §1 (Personal space) and §2 (Locked notes), with `docs/superpowers/specs/2026-12-22-shared-rules.md`. The shared rules are binding and win where the two differ: §3 copies every metadata field into `locked_notes[id]`, §4 says who sees what, §6 says where settings live, §7 gives ⌃⌘L Lock Now, and §8 puts Face ID on the iPhone. The "Calls made while building" from §3/§4 apply: Quick Look and Open in Preview write plain copies, so locked notes must not offer them.

**Left out, because the feature isn't built yet:**
- Shortcuts actions and widgets (shared rules §2: build order 8).
- Backlinks (build order 7). Locked notes put no body into the index, so backlinks will find no links out of them.
- One-off export with a picker (export design).
- Dropping an audio file into a note (not built in §3/§4). When it is built, it uses `add_media_for` from Task 6.

## Rulings

Decisions made without asking. The user said "build all, fix later, keep running". Each ruling is copied into the spec's "Calls made while building" in Task 17.

1. All Notes and in-app search include Personal notes. Inbox stays work. The Personal section lists its notebooks and has no "all Personal" row of its own.
2. `Notebook.personal` is filled in on every node as the inherited value, but only top-level nodes store it. Moving a notebook under a parent clears its own flag. `set_notebook_personal(id, on)` moves the notebook to the top level of that section. Same-name merging pairs only notebooks in the same section.
3. While Personal is hidden from agents, `list_notebooks` leaves out Personal notebooks. An agent's `notebook` path never resolves to a Personal notebook: a work notebook with that name is made instead. `list_tags` stays vault-wide (names only).
4. The export (mirror and one-off, which share one function) skips Personal and locked notes.
5. A lock password has at least 8 characters.
6. The vault recovery key offered at first lock is checked by the runtime against the sync target's `vault.json`. With no sync target, the sheet offers only a new lock recovery key.
7. `locked_notes[id]` is a nested Loro map. It uses the note `meta` map's field names, plus a nested `reminder_done` map, `key_id`, and a nested `media` map (blob id → true). Concurrent edits merge per field. `NoteMeta.locked` is true when the record is present. The note document itself stores no flag.
8. Late plain edits merged into a locked note bring their body and `media` changes. Their metadata changes are ignored, because the record wins.
9. Remove Lock resets the note's exported version, so the full note is sent again as `note:<id>` and a device without the key can rebuild it.
10. Plain stragglers kept in `pending` are sealed with the vault key. They are merged at the first sync round after unlock. Entries sealed with the lock key are merged at unlock.
11. A snapshot carries each locked note's sealed file and its sealed pending entries as `lnote:<id>` entries. Plain stragglers go in as `note:<id>`, because the snapshot is already sealed with the vault key. Receivers treat them as they treat change files.
12. Each device's `devices/<id>/state` gains `version`. A device whose state has no version is outdated (`// ponytail: compare versions once there's a second release`). The runtime refuses `lock_note` while any synced device is outdated. The core doesn't check.
13. Touch ID / Face ID keys are stored with the Security framework as generic passwords: service `app.waymark.lock`, account `<key_id>`. Tests and `--data-dir` runs use an in-memory keychain.
14. The core gets a new error `Error::NoteLocked(String)`, which the FFI maps to `WaymarkError::NoteLocked`. A wrong password is `Error::Invalid("Wrong lock password")`.
15. Images in a locked note are recognised only while it is unlocked, in memory. Recordings in locked notes are never transcribed, because the transcriber writes a temporary file.
16. Locked notes don't offer Quick Look, Open in Preview or drag-out for images.
17. The core stores the snippet "Locked" in the index.
18. The 5-minute idle lock runs in the runtime's 500 ms loop. The apps add sleep, screen lock, Lock Now and quit. The iPhone also locks when it goes to the background.
19. Unlocking with a password tries it on every key. Merging two keys needs both unlocked.
20. Changing the lock password takes the old password, which picks the key, and the new one. The key and any Touch ID copy stay the same.
21. Mac lock settings live in Settings › General › "Locked Notes" (shared rules §6 has no lock tab). Tauri gets a "Privacy" panel with the agents setting and lock settings.
22. Purging a locked note deletes its record, its sealed file and its pending entries. Its sealed media go through the 30-day cleanup.
23. The plain image files of a just-locked note are deleted on the locking device when no unlocked note uses them. Other devices let the 30-day cleanup drop theirs. Plain blobs already uploaded stay (spec known limit).

## Global Constraints

- Floors: macOS 15 and iOS 18. The apps are unsigned. Use no entitlement that needs a developer account.
- Crypto: reuse `crypto.rs` only. That means Argon2id with `KdfParams::default()` (`KDF_FLOOR`), `seal`/`open` (XChaCha20-Poly1305), HMAC-SHA256, and recovery keys in the existing Crockford format. No new primitives. Lock keys are 32 random bytes. `key_id` is 8 random bytes as 16 hex characters.
- AADs (exact):
  - `b"waymark lock key"` wraps a lock key;
  - `"waymark locked note " + id` covers `notes/<id>.locked`, `lnote:<id>` entries and pending sealed entries;
  - `"waymark locked media " + blob_id` covers `media/<blob_id>.locked`;
  - `"waymark pending " + id` covers pending plain entries (vault key).
- Nothing from a locked note is ever written to disk unencrypted. That covers the index, FTS, Spotlight, export, temp files, agents and notifications. Its text lives only in memory while unlocked. Keys are zeroed with `zeroize` when locking.
- Who sees what (shared rules §4):
  - agents: never locked notes; Personal only when `agents_see_personal` is on;
  - Spotlight: never locked notes; Personal yes;
  - export: neither;
  - search: locked notes by title only;
  - notifications: the title and "Locked note" for locked notes.
- `agents_see_personal` is per vault, kept in the workspace `settings` map and off by default. Touch ID / Face ID on/off is per device: UserDefaults `lockTouchID`.
- Idle lock: `LOCK_IDLE_MS = 300_000`. Shortcut: Lock Now ⌃⌘L (Mac menu and toolbar).
- Exact copy:
  - Sidebar: "Personal", "Agents can't see Personal" (when on: "Agents can see Personal").
  - Agents setting: "Let agents see Personal notes".
  - Set-up sheet: title "Set Lock Password", fields "Password", "Verify", "Hint (optional)", toggle "Use Touch ID" (iPhone: "Use Face ID").
  - Recovery step: "Enter your recovery key so it can also open locked notes", button "I don't have it".
  - Warning: "Waymark can't open locked notes without the lock password or the recovery key."
  - New key: "Your lock recovery key", with "Save it somewhere safe. It is shown only once."
  - Help: "Copies made before locking stay in the sync files of devices that haven't synced since, and images already uploaded stay encrypted with your sync key, not your lock password."
  - Locked note: "This note is locked", buttons "Use Touch ID" (iPhone "Use Face ID") and "Use Lock Password…".
  - Menu items: "Lock Note", "Remove Lock", "Lock Now".
  - Record disabled: "Remove the lock to record, or record in another note and move it in."
  - Outdated devices: "Update Waymark on <names> before locking notes".
  - Two keys: "Two lock passwords are in use", button "Merge".
  - Errors: "Wrong lock password", "Use a lock password of at least 8 characters".
  - Snippet: "Locked". Notification body: "Locked note".
- Tests never touch the user's real vault or the OS keychain:
  - a temp data dir with keychain off (`keychain: false`, `keychain_service: None`);
  - in Swift, `LockKeychain` and `BiometricGate` are protocols, with `MemoryLockKeychain` and `FakeBiometricGate` in tests;
  - no LAContext prompt ever runs in a test.
- No network in tests. Sync tests use `FolderStore` in temp dirs. `crates/runtime/tests/server_sync.rs` keeps its in-process loopback server and nothing else.
- iPhone tests run only through `apple/scripts/phone-test.sh`. Never use the simulator `CF838617` or any existing simulator.
- The Xcode project is generated. After adding Swift files, run `xcodegen --spec apple/project.yml --quiet`, then `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. Run `apple/scripts/build-core.sh --ios` before any iPhone work.
- Commit trailers on every commit:
  ```
  Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_019yMYMPXg68FENDkkcCbaDV
  ```

## Review Focus

1. **A note is locked on one device while another device, which hasn't synced yet, edits its plain copy.** No edit is lost. The locking device merges the late body edits into the sealed note when it is unlocked. A device without the key keeps them sealed in `pending/`, and no plain `.loro` file remains on any device after its next round. Tests in Task 7.
2. **A device that never unlocked renames, moves, pins or trashes a locked note offline, while another device changes a different field.** Both changes survive the merge. The note lists in its notebook and searches by title. Deleting `index.sqlite` rebuilds its row from the record. Tests in Task 5 and Task 7.
3. **The lock fires (idle, sleep, Lock Now, background) with unsaved typing in a locked note.** The typing is saved sealed before the keys are zeroed. The editor swaps to "This note is locked", and the next read is refused with `NoteLocked`. Tests in Task 4 and Task 11.
4. **The password is forgotten, or the Touch ID copy is stale** (keys were merged away on another device). The recovery key opens everything. A stale Keychain key is dropped, and the app falls back to the password instead of failing silently. Tests in Task 4 and Task 11.
5. **Leaks.** A locked note's words never match an FTS query. They are absent from `read_note` and `search_notes` even with Personal shown, and from the export folder and Spotlight. A notification for it carries only the title and "Locked note". The plain image of a just-locked note is deleted unless an unlocked note also uses it. Tests in Tasks 5, 6 and 11.

---

### Task 1: Personal notebooks in the workspace

**Files:**
- Modify: `crates/core/src/workspace.rs`, `crates/core/src/model.rs` (`Notebook`), `crates/core/src/vault.rs`
- Test: `crates/core/tests/vault.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Produces:
  - `Notebook` gains `#[serde(default)] personal: bool`, the inherited value.
  - `WorkspaceDoc`:
    - `set_personal(&mut self, id: &str, on: bool) -> Result<()>`: moves to root, sets the tree meta `personal`;
    - `is_personal(&self, id: &str) -> bool`: walks up to the root;
    - `personal_ids(&self) -> HashSet<String>`: every notebook in a Personal subtree;
    - `agents_see_personal(&self) -> bool` and `set_agents_see_personal(&mut self, on: bool)`: root map `settings`, key `agents_see_personal`.
  - `move_notebook` with `Some(parent)` removes the moved node's own `personal` key. `same_name_pair` only pairs siblings whose effective `personal` matches.
  - `Vault`:
    - `set_notebook_personal(&mut self, id, on: bool) -> Result<()>`;
    - `agents_see_personal(&self) -> bool` and `set_agents_see_personal(&mut self, on: bool) -> Result<()>`, both saving the workspace;
    - `pub(crate) fn personal_books(&self) -> HashSet<String>`.

- [ ] **Step 1: Write the failing tests** (`vault.rs`):
  - `personal_flag_is_inherited` (child of a Personal top-level is `personal: true` in `notebooks()`);
  - `set_personal_moves_to_top_level`;
  - `moving_under_work_parent_clears_flag`;
  - `same_name_merge_keeps_sections_apart` (a Personal "Home" and a work "Home" both survive `merge_same_name_notebooks`);
  - `agents_setting_defaults_off_and_round_trips` (reopen from disk).

  In `sync.rs`: `personal_flag_and_setting_sync`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test vault --test sync`. Expected: FAIL.
- [ ] **Step 3: Implement.** The flag is tree-node meta `personal: true`. `build` passes the inherited value down.
- [ ] **Step 4:** Run `cargo test -p waymark-core` and `cargo clippy -p waymark-core -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): Personal notebooks and the agents setting`.

### Task 2: Agents and export skip Personal

**Files:**
- Modify: `crates/core/src/tools.rs`, `crates/core/src/export.rs`
- Test: `crates/core/tests/tools.rs`, `crates/core/tests/export.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces:
  - `Vault::hidden_from_agents(&self, meta: &NoteMeta) -> bool`. It is true when the note's notebook is Personal and `agents_see_personal` is off. Task 5 adds `|| meta.locked`.
  - `call_as` changes:
    - `search_notes` drops hidden hits before `limit`.
    - `read_note`, `update_note`, `set_status`, `set_reminder`, `clear_reminder` and `set_due` on a hidden note return `Error::NotFound("note <id>")`. The check runs before `before` is read.
    - `list_notebooks` leaves out Personal notebooks while hidden.
    - `ensure_notebook_path` takes `skip_personal: bool`, which agents pass as `!agents_see_personal` and every other caller passes as `false`. Ruling 3.
  - `export_markdown` skips notes whose notebook is in `personal_books()`, always (ruling 4).

- [ ] **Step 1: Write the failing tests.** In `tools.rs`:
  - `personal_notes_are_invisible_to_agents` (search finds nothing; read, update and set_status give `isError` "not found", and the note is unchanged);
  - `create_cannot_target_personal_notebook` (with Personal "Home", `create_note {notebook:"Home"}` lands in a new work notebook "Home");
  - `list_notebooks_hides_personal`;
  - `setting_on_shows_personal`.

  In `export.rs`: `export_skips_personal`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tools --test export`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace` (the `crates/mcp` stdio test covers the endpoint). Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): agents and export never see Personal notes`.

### Task 3: Lock key wrapping

**Files:**
- Modify: `crates/core/src/crypto.rs`
- Test: `crates/core/tests/crypto.rs`

**Interfaces:**
- Produces (in `crypto`):
  - `pub fn new_key() -> Key` and `pub fn new_recovery_key() -> String` (20 random bytes, `recovery_encode`).
  - `pub fn keyed_hash(key: &Key, data: &[u8]) -> String`: HMAC-SHA256, lowercase hex, 64 characters.
  - `#[derive(Clone, Serialize, Deserialize)] pub struct LockWrap { kdf: KdfParams, salt (hex), by_password (hex), by_recovery (hex), check (hex) }`:
    - `check` is `HMAC(lock, "waymark lock check")`;
    - `LockWrap::new(lock: &Key, password: &str, recovery: &str) -> Result<LockWrap>`: the password is NFC-normalised, then `derive` with `KdfParams::default()`; the recovery side uses `recovery_key(bytes)`; a recovery key that doesn't decode is `Error::Invalid`;
    - `open_password(&self, password) -> Result<Key>`: runs `sane()` first; failure is `Error::Invalid("Wrong lock password")`;
    - `open_recovery(&self, recovery) -> Result<Key>`;
    - `opens_with(&self, lock: &Key) -> bool`;
    - `rewrap_password(&mut self, lock: &Key, new_password: &str)`: new salt.

- [ ] **Step 1: Write the failing tests:**
  - `lock_wrap_opens_with_password_and_recovery` (both give the same 32 bytes);
  - `wrong_lock_password_is_invalid`;
  - `nfc_password_variants_match` ("é" composed and decomposed);
  - `rewrap_keeps_key_and_recovery`;
  - `opens_with_checks_key`;
  - `bad_recovery_key_refused_at_wrap`;
  - `tampered_kdf_refused` (`m_kib: u32::MAX` gives `Err`, not a panic);
  - `keyed_hash_differs_by_key`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test crypto`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test -p waymark-core --test crypto`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(crypto): wrap lock keys by password and recovery key`.

### Task 4: Lock keys and the unlocked session

**Files:**
- Create: `crates/core/src/lock.rs` (`mod lock; pub use lock::{LockStatus, LockKeyInfo, LOCK_IDLE_MS};` in `lib.rs`)
- Modify: `crates/core/Cargo.toml` (`zeroize = "1"`), `crates/core/src/error.rs` (`NoteLocked(String)`), `crates/core/src/workspace.rs`, `crates/core/src/vault.rs` (fields `unlocked: HashMap<String, Key>` and `last_locked_use: i64`)
- Test: `crates/core/tests/lock.rs`

**Interfaces:**
- Consumes: Task 3.
- Produces:
  - `WorkspaceDoc`, root map `lock_keys`, with `key_id` → a JSON string of `LockKeyRecord { wrap: LockWrap, hint: Option<String>, created: i64 }`:
    - `lock_keys(&self) -> Vec<(String, LockKeyRecord)>`, oldest first;
    - `put_lock_key(&mut self, id, &LockKeyRecord)`;
    - `remove_lock_key(&mut self, id)`.
  - `#[derive(Serialize)] struct LockStatus { set_up: bool, unlocked: bool, keys: Vec<LockKeyInfo> }`.
  - `struct LockKeyInfo { key_id: String, hint: Option<String>, unlocked: bool, notes: u32 }`. `notes` stays 0 until Task 5 fills it.
  - `Vault` methods:
    - `lock_status(&self) -> LockStatus`.
    - `set_up_lock(&mut self, password: &str, hint: Option<&str>, recovery: Option<&str>) -> Result<Option<String>>`:
      - returns the new lock recovery key when `recovery` is `None`;
      - errors: `Invalid` when a key already exists, or the password is under 8 characters, or `recovery` doesn't decode;
      - leaves the new key unlocked.
    - `unlock(&mut self, password) -> Result<()>`: every key that opens is unlocked.
    - `unlock_recovery(&mut self, recovery) -> Result<()>`.
    - `unlock_with_key(&mut self, key_id: &str, key: [u8; 32]) -> Result<()>`: `Invalid` unless `opens_with`.
    - `lock_key_bytes(&self, key_id) -> Option<[u8; 32]>`.
    - `change_lock_password(&mut self, old: &str, new: &str) -> Result<()>`: ruling 20.
    - `lock_now(&mut self) -> Result<()>`: it calls `flush()` first, then drops every loaded locked note from `notes`, then zeroizes and clears `unlocked`. Task 5 fills in the locked-note part.
    - `lock_if_idle(&mut self, now: i64) -> Result<bool>`.
    - `touch_unlocked(&mut self)`.
    - `is_unlocked(&self) -> bool`.
    - `pub(crate) fn key_for(&self, key_id: &str) -> Option<&Key>`.
  - Each unlock sets `last_locked_use` from `clock()`.

- [ ] **Step 1: Write the failing tests** (temp vaults, `set_now_for_tests`):
  - `set_up_returns_recovery_and_unlocks`;
  - `second_set_up_is_refused`;
  - `short_password_refused` ("Use a lock password of at least 8 characters");
  - `unlock_after_reopen_with_password`;
  - `unlock_with_recovery_after_reopen`;
  - `wrong_password_keeps_locked`;
  - `unlock_with_key_round_trips_and_rejects_wrong_bytes`;
  - `change_password_keeps_key_bytes`;
  - `idle_locks_after_five_minutes` (it doesn't lock at 299 999 ms and does at 300 001 ms, with `touch_unlocked` resetting it);
  - `two_keys_unlock_by_their_own_password` (two vaults set up, then one workspace imported into the other: `lock_status().keys.len() == 2`).
- [ ] **Step 2:** Run `cargo test -p waymark-core --test lock`. Expected: FAIL.
- [ ] **Step 3: Implement.** Keys never go to disk. Use `Zeroize` on `key.0` before removing a key.
- [ ] **Step 4:** Run `cargo test -p waymark-core` and clippy. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): lock keys and the unlocked session`.

### Task 5: Locking a note (record, sealed file, index)

**Files:**
- Modify:
  - `crates/core/src/note.rs`: a refactor that moves the meta setters to `MetaFields`;
  - `crates/core/src/workspace.rs` (`locked_notes`);
  - `crates/core/src/store.rs`;
  - `crates/core/src/lock.rs`;
  - `crates/core/src/vault.rs`;
  - `crates/core/src/model.rs` (`NoteMeta.locked`);
  - `crates/core/src/tools.rs` and `crates/core/src/export.rs` (one line each).
- Test: `crates/core/tests/lock.rs`, `crates/core/tests/search.rs`, `crates/core/tests/tools.rs`, `crates/core/tests/export.rs`

**Interfaces:**
- Consumes: Task 4.
- Produces:
  - `NoteMeta` gains `#[serde(default)] locked: bool`.
  - `pub(crate) struct MetaFields { meta: LoroMap, done: LoroMap }`:
    - setters: `set_title`, `patch_meta`, `set_trashed`, `set_due`, `set_reminder`, `add_reminder_done`, `set_reminder_snooze` and `touch(now)`, moved from `NoteDoc` without changing behaviour;
    - readers: `meta(&self, id: &str) -> NoteMeta` and `reminder_state(&self) -> Option<ReminderState>`;
    - `NoteDoc` delegates to `MetaFields { meta: doc.get_map("meta"), done: doc.get_map("reminder_done") }` and commits;
    - `copy_into(&self, other: &MetaFields)` copies every field (shared rules §3: title, notebook_id, tags, status, pinned, trashed, created_at, updated_at, agent, source, template, due, reminder, reminder_snooze, and the done keys).
  - `WorkspaceDoc`, root map `locked_notes` (id → nested map via `get_or_create_container`):
    - `locked_ids(&self) -> Vec<String>`;
    - `is_locked(&self, id) -> bool`;
    - `locked_fields(&self, id) -> Option<MetaFields>`, where the record's nested `reminder_done` is `done`;
    - `locked_key_id(&self, id) -> Option<String>`;
    - `new_locked(&mut self, id, key_id: &str) -> MetaFields`;
    - `remove_locked(&mut self, id)`;
    - `locked_media(&self, id) -> Vec<String>` and `set_locked_media(&mut self, id, ids: &[String])`.
  - `Store`:
    - `write_locked(id, &[u8])` and `read_locked(id) -> Result<Option<Vec<u8>>>`, for `notes/<id>.locked`;
    - `delete_locked(id)`;
    - `enum PendingKind { Sealed, Plain }`;
    - `add_pending(id, PendingKind, &[u8])`, which writes `pending/<id>/<new_id()>.sealed|.plain`;
    - `pending(id) -> Result<Vec<(PendingKind, PathBuf, Vec<u8>)>>`;
    - `remove_pending(id)`.
    - `note_ids()` still lists `.loro` only.
  - `Vault`:
    - `lock_note(&mut self, id) -> Result<NoteMeta>`. It needs an unlocked key (else `NoteLocked("Unlock locked notes first")`), and uses the oldest unlocked one. It is a no-op when already locked. The steps, in order:
      1. flush the note;
      2. `new_locked` and `copy_into`;
      3. write the sealed snapshot;
      4. delete the `.loro` file;
      5. remove `exported["note:<id>"]` and set `snapshot_due` in `sync.json` (add `#[serde(default)] pub snapshot_due: bool` to `SyncState` here; Task 7 reads it);
      6. save the workspace and reindex.
    - `remove_lock(&mut self, id) -> Result<NoteMeta>`. It needs the note's key, then:
      1. copies the record's fields into the doc meta;
      2. writes the `.loro`, and deletes the `.locked` and the pending entries;
      3. removes the record and `exported["note:<id>"]` (ruling 9);
      4. reindexes.
    - `doc(id)` for a locked id:
      - without its key, `NoteLocked("the note is locked")`;
      - with it, it opens `.locked`, imports the `Sealed` pending entries, and calls `touch_unlocked`.
    - `save(id)` for a locked id writes `seal(key, locked aad, snapshot)` and indexes the record.
    - Every meta method goes through `fields(id)` and `save_fields(id)`. Those use the record when locked (commit, save the workspace, reindex) and the note otherwise. The methods are `set_title`, `update_meta`, `set_reminder`, `clear_reminder`, `mark_reminder_done`, `snooze_reminder`, `set_due`, `trash_note` and `restore_note`.
    - `note(id)` returns the record's meta for locked notes. `apply_edit` on a locked note also touches the record's `updated_at`.
    - Index:
      - `rebuild_index` and `reconcile_index` also cover `workspace.locked_ids()`;
      - a locked row is `upsert(record meta, "", "", "", record reminder)`, with the snippet "Locked" (add a last parameter `snippet_override: Option<&str>` to `Index::upsert`; every existing caller passes `None`).
    - Purge (Empty Trash and synced purges) deletes the record, `.locked` and pending entries (ruling 22).
    - `lock_status().keys[].notes` counts records per `key_id`.
    - `lock_now` also drops locked docs from `notes` after flushing them.
    - `missing_media_text` skips locked notes while locked, and their audio always (ruling 15).
  - `hidden_from_agents` gains `|| meta.locked`. `export_markdown` skips `meta.locked`.

- [ ] **Step 1: Write the failing tests.** In `lock.rs`:
  - `lock_seals_and_deletes_plain` (no `notes/<id>.loro`; the bytes of `notes/<id>.locked` don't contain the body text; `note(id)` works while unlocked and gives `NoteLocked` after `lock_now`);
  - `meta_edits_while_locked_need_no_key` (rename, pin, move, trash and set a due date after `lock_now`; then unlock: the body is intact and the meta shows the edits);
  - `lock_now_saves_unsaved_typing` (apply_edit, then `lock_now` without flush, unlock: the text is there);
  - `remove_lock_restores_plain_with_record_fields`;
  - `rebuild_index_from_records` (delete `index.sqlite`, reopen locked: the title lists in its notebook);
  - `purge_removes_record_and_files`;
  - `lock_without_unlocked_key_refused`.

  In `search.rs`:
  - `locked_body_never_matches` (a body word gives no hit; a title word does, with snippet "Locked");
  - `fts_has_no_locked_text` (a raw `SELECT body FROM notes_fts` has no body text).

  In `tools.rs`, `locked_hidden_even_with_personal_on`. In `export.rs`, `export_skips_locked`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test lock --test search --test tools --test export`. Expected: FAIL.
- [ ] **Step 3: Implement** the `MetaFields` refactor first and run `cargo test -p waymark-core` (expected PASS, with no behaviour change), then the rest.
- [ ] **Step 4:** Run `cargo test -p waymark-core` and clippy. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): lock notes into sealed files with a plain metadata record`.

### Task 6: Media of locked notes

**Files:**
- Modify: `crates/core/src/images.rs`, `crates/core/src/lock.rs`, `crates/core/src/vault.rs`
- Test: `crates/core/tests/lock.rs`, `crates/core/tests/images.rs`

**Interfaces:**
- Consumes: Tasks 3–5.
- Produces:
  - Sealed media live at `<data>/media/<blob_id>.locked`. The content is `seal(lock_key, "waymark locked media " + blob_id, bytes)`, and `blob_id = keyed_hash(lock_key, hash)`.
  - `Vault::add_media_for(&mut self, note_id: &str, bytes) -> Result<(String, MediaKind)>`:
    - for an unlocked note it is `add_media`;
    - for a locked note it sniffs and checks the size as `store_media` does, writes sealed only (nothing in `images/`), and adds the blob id to the record's media;
    - for a locked note without its key it gives `NoteLocked`.
  - `media(hash)` falls back, for each unlocked key, to `media/<keyed_hash(key, hash)>.locked`, opened in memory.
  - At lock time each referenced hash is sealed into `media/`, and its blob id is listed in the record. The plain `images/<hash>.*` file is deleted when no other index body references the hash (ruling 23).
  - `remove_lock` writes each one back to `images/` and drops the sealed copy.
  - Saving a locked note sets the record's media to the blob ids of the hashes its body references.
  - `collect_locked_media(&mut self, now_ms) -> Result<Vec<String>>` returns the removed blob ids. It deletes `media/*.locked` files listed in no record that are older than 30 days by mtime. Listed ones get their mtime refreshed, as in `collect_images`.
  - `pub(crate) fn locked_media_ids(&self) -> Vec<String>` lists the files present.

- [ ] **Step 1: Write the failing tests.** In `lock.rs`:
  - `locking_seals_images_and_drops_plain`;
  - `shared_image_keeps_plain_copy` (the same image in an unlocked note keeps `images/<hash>.png`);
  - `add_media_for_locked_note_writes_no_plain_file`;
  - `media_readable_only_while_unlocked`;
  - `remove_lock_restores_plain_media`.

  In `images.rs`, `locked_media_kept_while_listed_and_collected_after_grace`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test lock --test images`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test -p waymark-core` and clippy. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): images and recordings of locked notes are sealed`.

### Task 7: Sync of locked notes

**Files:**
- Modify: `crates/core/src/sync.rs`
- Test: `crates/core/tests/sync.rs`

**Interfaces:**
- Consumes: Tasks 4–6.
- Produces:
  - **Send.** For a changed locked id with its key unlocked, the entry `("lnote:<id>", seal(key, locked aad, updates_since(doc, vv_of("lnote:<id>"))))`. The `lnote:` keys are tracked in `exported` like `note:` keys. A locked id without its key sends nothing, because its metadata rides in the workspace.
  - **Receive.** `import_entries(&mut self, entries, key: &Key)`. After the workspace is imported:
    - Each locked id with a local `.loro` file is converted:
      - with the key: the plain doc is merged into the sealed one, then sealed;
      - without it: the plain snapshot goes to `add_pending(Plain, seal(vault key, "waymark pending "+id, …))`.

      Either way the `.loro` is deleted and `snapshot_due` is set.
    - An `lnote:<id>` entry:
      - with no record, it is ignored;
      - with the key, it is opened and imported into the doc, then saved sealed;
      - without the key, it becomes `add_pending(Sealed, bytes as received)`.
    - A `note:<id>` entry for a locked id:
      - with the key, it is merged (ruling 8: the record keeps its fields);
      - without it, it becomes pending `Plain`.
    - A `note:<id>` entry for an id with no record but a local `.locked`, which means Remove Lock happened elsewhere:
      - with the key: open, import, save plain;
      - without it: build the note from the (full) updates.

      Then delete `.locked` and the pending entries.
  - **Fold.** The first `sync_round` after unlock merges the `Plain` pending entries (opened with the vault `key`) into their notes and removes them. `Sealed` ones were merged by `doc()` (Task 5), and are removed once the note is saved.
  - **Snapshot.** `write_snapshot` also writes, for every locked id:
    - the `.locked` bytes as `lnote:<id>`;
    - each `Sealed` pending entry as `lnote:<id>`;
    - each `Plain` pending entry, opened, as `note:<id>` (ruling 11).
  - **Forced snapshot.** `SyncState.snapshot_due` (from Task 5). `sync_round` writes a snapshot when `snapshot_due` is set or on the 50th file, clears it, then prunes as now.
  - **Device state.** `DeviceState` gains `#[serde(default)] version: Option<String>`, written as `env!("CARGO_PKG_VERSION")`. `DeviceInfo` gains `version: Option<String>`.
  - **Media blobs.** `plan_images` handles sealed media alongside plain:
    - it uploads `media/<id>.locked` files whose id isn't present, as `seal(vault key, "blobs/<id>.bin", file bytes)`;
    - it downloads present ids listed in some record's media into `media/<id>.locked`. An unlocked device also checks `keyed_hash(key, sha256(open(...))) == id`; a locked one checks the vault seal only;
    - it removes `blobs/<id>.bin` for each id from `collect_locked_media`.

    `ImageWork` gains `media_dir`, `up_locked: Vec<String>` and `down_locked: Vec<(String, Option<Key>)>`, built as `Key(k.0)`.

- [ ] **Step 1: Write the failing tests.** Use `two()`, both vaults with the same lock key: B joins by `unlock` with A's password after syncing the workspace.
  - `locked_note_reaches_unlocked_device` (B reads the body; no plain `note:` entry for it in A's later change files: decode them and check the keys).
  - `keyless_device_keeps_pending_sealed` (B is locked: it lists the title, and `pending/<id>/` holds files whose bytes don't contain the body; after B unlocks, the body is there and pending is empty).
  - `plain_edit_before_seeing_lock_survives` (Review Focus 1: B edits its plain copy, A locks, both sync twice: A has B's edit and B has no `.loro`).
  - `meta_edits_on_two_devices_merge` (Review Focus 2: B is locked and renames; A pins; after the merge, both).
  - `remove_lock_reaches_keyless_device` (B becomes plain with the full body).
  - `new_device_bootstraps_locked_note_from_snapshot` (a third vault joins after pruning, gets the title and the sealed note, and opens it after unlock).
  - `locked_media_blob_round_trip` (B downloads `media/<id>.locked`; no `images/<hash>` on B).
  - `device_state_reports_version`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test sync`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace` and clippy. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): sync locked notes sealed, with a pending queue`.

### Task 8: Two lock passwords: merge

**Files:**
- Modify: `crates/core/src/lock.rs`
- Test: `crates/core/tests/lock.rs`

**Interfaces:**
- Consumes: Tasks 4–7.
- Produces: `Vault::merge_lock_keys(&mut self, keep: &str, gone: &str) -> Result<u32>`. It returns the number of notes resealed.
  - Both keys must be unlocked, else `NoteLocked`.
  - For each record with `key_id == gone`, it reseals the note under `keep`, re-stores its media under the new blob ids, and sets `key_id`.
  - Then it calls `remove_lock_key(gone)` and sets `snapshot_due`.
  - A record whose `key_id` isn't in `lock_keys` is never left behind: the merge stops with an error before removing `gone` if any reseal failed.

- [ ] **Step 1: Write the failing tests:**
  - `merge_reseals_and_removes_second_key` (after the merge and a reopen, A's password opens both notes and `keys.len() == 1`);
  - `merge_needs_both_unlocked`;
  - `merged_media_readable_under_kept_key`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test lock`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test -p waymark-core`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): merge two lock passwords into one`.

### Task 9: Runtime: idle lock, outdated devices, recovery check

**Files:**
- Modify: `crates/runtime/src/lib.rs`, `crates/runtime/src/sync.rs`
- Test: `crates/runtime/tests/runtime.rs`

**Interfaces:**
- Consumes: Tasks 4–8.
- Produces (`Runtime`):
  - `lock_tick(&self)`: called in the `start` loop after `autosave`. It runs `vault.lock_if_idle(now_ms())`, then `listener.notes_changed()` when the vault locked.
  - `lock_now(&self) -> Result<(), String>`: the same, plus `notes_changed`.
  - `lock_blockers(&self) -> Result<Vec<String>, String>`: the names of other devices whose `version` is `None`. It is empty when no sync target is set.
  - `lock_note(&self, id) -> Result<NoteMeta, String>`: it fails with "Update Waymark on <names joined by ", "> before locking notes" when there are blockers, and otherwise calls `vault.lock_note`.
  - `set_up_lock(&self, password, hint: Option<&str>, vault_recovery: Option<&str>) -> Result<Option<String>, String>`:
    - with `vault_recovery`, `SyncCtl::check_recovery_key` checks it first, then the core is called with it;
    - otherwise the core makes a new one.
  - `SyncCtl::check_recovery_key(&self, rk) -> Res<()>`:
    - folder: read `vault.json`;
    - server: `fetch_vault`.

    It then requires `vf.unlock_recovery(rk)?.0 == active key.0`. Errors are "That recovery key doesn't open this vault" and "Sync isn't set up".

- [ ] **Step 1: Write the failing tests** (folder targets in temp dirs, `keychain_service: None`):
  - `idle_lock_notifies_listener` (set the vault clock 5 min ahead and call `lock_tick`: the listener got `notes_changed`, and `is_unlocked` is false);
  - `outdated_device_blocks_locking` (write a `devices/<x>/state` without `version`);
  - `recovery_key_checked_against_vault_json` (the right key gives `Ok`, and another vault's key gives `Err`).
- [ ] **Step 2:** Run `cargo test -p waymark-runtime --test runtime`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace` and clippy. Expected: PASS.
- [ ] **Step 5: Commit** `feat(runtime): idle lock, outdated-device check, recovery key check`.

### Task 10: FFI bridge

**Files:**
- Modify: `crates/ffi/src/lib.rs`, `apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift` (regenerated by `apple/scripts/build-core.sh`)
- Test: `crates/ffi/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 1–9.
- Produces:
  - Fields: `Notebook.personal: bool` and `NoteMeta.locked: bool`, both `#[uniffi(default = false)]`; `DeviceInfo.version: Option<String>`, `#[uniffi(default = None)]`.
  - Records: `LockStatus { set_up, unlocked, keys: Vec<LockKeyInfo> }` and `LockKeyInfo { key_id, hint, unlocked, notes: u32 }`.
  - `WaymarkError::NoteLocked { message }`. Core `Error::NoteLocked` maps to it. Core `Error::Locked` stays `VaultInUse`.
  - `Session` methods:
    - `set_notebook_personal(id, personal: bool)`;
    - `agents_see_personal() -> bool` and `set_agents_see_personal(on: bool)`;
    - `lock_status() -> LockStatus`;
    - `set_up_lock(password, hint: Option<String>, vault_recovery_key: Option<String>) -> Option<String>`;
    - `unlock(password)` and `unlock_recovery(key)`;
    - `unlock_with_key(key_id, key: Vec<u8>)`, where a length other than 32 is `Invalid`;
    - `lock_key_bytes(key_id) -> Option<Vec<u8>>`;
    - `change_lock_password(old, new)`;
    - `lock_now()` and `touch_unlocked()`;
    - `lock_note(id) -> NoteMeta` and `remove_lock(id) -> NoteMeta`;
    - `lock_blockers() -> Vec<String>`;
    - `merge_lock_keys(keep, gone) -> u32`;
    - `add_media_for(note_id, bytes) -> MediaRef`.

- [ ] **Step 1: Write the failing test** `lock_round_trips_through_the_ffi`:
  1. set up, create, lock;
  2. `note()` works;
  3. `lock_now`, then `note()` is `Err(NoteLocked)`;
  4. `unlock_with_key` with the saved `lock_key_bytes`, then `note()` works.

  Also `personal_notebook_flag_in_ffi`.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi`. Expected: FAIL.
- [ ] **Step 3: Implement,** then run `apple/scripts/build-core.sh`.
- [ ] **Step 4:** Run `cargo test --workspace`, `cargo clippy --workspace -- -D warnings` and `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(ffi): Personal and locked notes`.

### Task 11: WaymarkKit: lock model, Keychain, biometrics, Personal, Spotlight, notifications

**Files:**
- Create:
  - `apple/WaymarkKit/Sources/WaymarkKit/Locking.swift`: protocols, system implementations and fakes, plus the `Library` extension;
  - `apple/WaymarkKit/Tests/WaymarkKitTests/LockTests.swift`;
  - `apple/WaymarkKit/Tests/WaymarkKitTests/PersonalTests.swift`.
- Modify:
  - `Library.swift`: `lock` state refreshed with `refresh()`, `agentsSeePersonal`, `biometrics`, `lockKeychain` init params, and `MemoryLockKeychain` when `open(keychain: false)`;
  - `Spotlight.swift`: skip `meta.locked`, and delete their ids;
  - `ReminderScheduler.swift`: body "Locked note" when `meta.locked`;
  - `RecordingModel.swift`: refuse to start in a locked note;
  - `AudioPlayer.swift`: `touchUnlocked` every 60 s while a locked note's recording plays;
  - `Sidebar.swift`: `personalNotebooks(_:)` and `workNotebooks(_:)`;
  - `Browser.swift` `addImage(_:)` (the one hook where both apps add an image): with a selected note it calls `addMediaFor(noteId:bytes:)` and refuses a non-image kind with the `add_image` message; with none it calls `addImage` as now.

**Interfaces:**
- Consumes: Task 10.
- Produces:
  - `public protocol BiometricGate: Sendable { var available: Bool { get }; func evaluate(reason: String) async -> Bool }`:
    - `SystemBiometricGate` uses `LAContext` `.deviceOwnerAuthenticationWithBiometrics`;
    - `FakeBiometricGate(available:result:)` counts its calls.
  - `public protocol LockKeychain: Sendable { func save(_ key: Data, id: String) throws; func load(id: String) -> Data?; func delete(id: String) }`:
    - `SystemLockKeychain` uses `SecItem*`, `kSecClassGenericPassword`, service `app.waymark.lock`;
    - `MemoryLockKeychain`.
  - `Library` members:
    - `lock: LockStatus` and `agentsSeePersonal: Bool`;
    - `useTouchID: Bool` (UserDefaults `lockTouchID`, per device);
    - `setUpLock(password:hint:vaultRecoveryKey:) async throws -> String?`, which saves the key to the keychain when `useTouchID`;
    - `unlock(password:) async throws` and `unlock(recoveryKey:) async throws`, which save every unlocked key when `useTouchID`;
    - `unlockWithBiometrics() async -> Bool`. It returns false without prompting when `!useTouchID || !biometrics.available` or no key is saved. On success it calls `unlockWithKey` for each saved id. A key rejected as `Invalid` is deleted from the keychain (Review Focus 4);
    - `setTouchID(_ on: Bool) async`: on saves the unlocked keys, off deletes all;
    - `lockNow() async`;
    - `lockNote(_ id:) async throws` and `removeLock(_ id:) async throws`;
    - `changeLockPassword(old:new:) async throws`;
    - `mergeLockKeys() async throws` (keep = oldest, gone = the other);
    - `lockBlockers() async -> [String]`;
    - `setNotebookPersonal(_ id:, _ on:) async`;
    - `setAgentsSeePersonal(_ on:) async`.
  - `public let lockedRecordMessage = "Remove the lock to record, or record in another note and move it in."` and `RecordingModel.canRecord(in meta: NoteMeta) -> Bool`.
  - `public func previewAllowed(_ meta: NoteMeta) -> Bool { !meta.locked }`. The Quick Look, Open in Preview and drag-out callers use it.

- [ ] **Step 1: Write the failing tests** against a temp vault, `MemoryLockKeychain` and `FakeBiometricGate`. In `LockTests`:
  - `setUpLockSavesKeyWhenTouchIDOn`;
  - `biometricUnlockOpensNotes`;
  - `biometricOffNeverPrompts` (the fake's call count is 0);
  - `staleKeychainKeyIsDroppedAndFallsBack`: save random bytes as the key; `unlockWithBiometrics()` is false, and the keychain entry is gone;
  - `lockNowRefreshesState`;
  - `idleLockArrivesThroughListener` (`notesChanged` makes `lock.unlocked` false);
  - `spotlightSkipsLockedNotes` (with the existing fake index, the locked id is deleted and never indexed);
  - `lockedReminderBodyIsLockedNote`;
  - `recordingRefusedInLockedNote`;
  - `pasteIntoLockedNoteLeavesNoPlainImage` (no file under `<dataDir>/images`).

  In `PersonalTests`:
  - `splitsPersonalAndWorkNotebooks`;
  - `agentsSettingRoundTrips`.
- [ ] **Step 2:** Run `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit --filter 'Lock|Personal'`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): locked notes, Touch ID and Personal in the shared kit`.

### Task 12: Mac app: Personal section and the Agents setting

**Files:**
- Modify:
  - `apple/Waymark/SidebarView.swift`: a "Personal" `Section` between Library and Notebooks, with the quiet line, its notebooks, "New Notebook" in its context menu making a Personal notebook, and drops in or out of the section calling `setNotebookPersonal` or `setNotebook`;
  - `apple/Waymark/Settings/SettingsView.swift`: the "Let agents see Personal notes" toggle in the Agents pane.
- Test: Task 11's model tests, plus the by-hand check in Step 2.

- [ ] **Step 1:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. Expected: `** BUILD SUCCEEDED **`.
- [ ] **Step 2: Check by hand** with `--data-dir` set to a scratchpad vault, warning the user first that a window will open:
  - make a Personal notebook and drag a note into it;
  - run `waymark-mcp`'s `search_notes` through `cargo run -p waymark-mcp -- --data-dir <same>` with a JSON-RPC line, and check that it doesn't list the note;
  - turn the setting on, and it lists the note.

  Take a screenshot into the scratchpad.
- [ ] **Step 3: Commit** `feat(mac): Personal section and agents setting`.

### Task 13: Mac app: locked notes

**Files:**
- Create:
  - `apple/Waymark/LockSheets.swift`: Set Lock Password with the recovery step and the new-key display, the unlock password sheet, and the change-password sheet;
  - `apple/Waymark/LockedNoteView.swift`: "This note is locked", Use Touch ID and Use Lock Password….
- Modify:
  - `NoteDetailView.swift`: show `LockedNoteView` when `meta.locked && !lock.unlocked`; a lock toolbar button (Lock Note / Lock Now); Record disabled with `lockedRecordMessage`; Quick Look and Open in Preview gated by `previewAllowed`;
  - `Editor/ImageOverlay.swift`: no plain temp copy for locked notes;
  - `Commands.swift`: Note › Lock Note, Remove Lock, and Lock Now ⌃⌘L;
  - `WaymarkApp.swift`: `lockNow()` on `NSWorkspace.willSleepNotification`, `NSWorkspace.screensDidSleepNotification` and the distributed `com.apple.screenIsLocked`;
  - `Settings/SettingsView.swift`: General › "Locked Notes" with Use Touch ID, Change Password…, Lock Now, and the two-keys line with Merge when `lock.keys.count == 2`;
  - `NoteListView.swift`: a lock glyph on locked rows.
- Test: Task 11's model tests, plus the by-hand check in Step 2.

**Interfaces:**
- Consumes: Task 11.
- Produces:
  - The first Lock Note asks for a password when `lock.setUp` and `!lock.unlocked`, and shows the set-up sheet when `!lock.setUp`. The set-up sheet:
    - shows `lockBlockers()` names with the outdated-devices copy, and disables Set while any are listed;
    - asks for the recovery key only when sync is set up (ruling 6).
  - Touch ID: it is tried at once when the placeholder appears and `useTouchID` is on; "Use Lock Password…" is always there.

- [ ] **Step 1:** Build as in Task 12, Step 1. Expected: `** BUILD SUCCEEDED **`.
- [ ] **Step 2: Check by hand** with a scratchpad `--data-dir`, warning the user first:
  - set the lock password ("I don't have it" shows a key);
  - lock a note with an image: the editor swaps to the placeholder after ⌃⌘L, the search for a body word finds nothing, and `notes/<id>.loro` is gone;
  - unlock with the password;
  - Record is disabled;
  - Quick Look is absent.

  Touch ID needs a finger, so it is the user's own check and is listed in the README. Take screenshots into the scratchpad.
- [ ] **Step 3:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 4: Commit** `feat(mac): lock notes with a password or Touch ID`.

### Task 14: iPhone app: Personal and locked notes with Face ID

**Files:**
- Create: `apple/WaymarkPhone/LockViews.swift` (the set-up, unlock and placeholder views), `apple/WaymarkPhoneUITests/LockedNoteTests.swift`
- Modify:
  - `LibraryView.swift`: the Personal section and the quiet line;
  - `NoteView.swift`: the placeholder; Lock Note and Remove Lock in More; Record disabled with the copy; no Quick Look for locked notes;
  - `NoteRow.swift`: the lock glyph;
  - `Settings/SettingsView.swift`: Locked Notes with Use Face ID, Change Password and Lock Now;
  - `WaymarkPhoneApp.swift`: `lockNow()` on `.background`;
  - `apple/project.yml`: `NSFaceIDUsageDescription: Waymark uses Face ID to open your locked notes.` in the WaymarkPhone info;
  - DEBUG launch argument `-fakeBiometrics YES|NO`, which uses `FakeBiometricGate(available: true, result:)` and `MemoryLockKeychain`.

**Interfaces:**
- Consumes: Task 11. It uses the same copy as the Mac, with "Face ID" in place of "Touch ID".

- [ ] **Step 1: Write the failing UI tests.** Each launches with `--data-dir <tmp> -didStart YES`.
  - `lockNoteShowsPlaceholderAfterLockNow`: set the password, lock, Lock Now, and "This note is locked" shows.
  - `fakeFaceIDUnlocks` (`-fakeBiometrics YES`).
  - `wrongPasswordStaysLocked` (with `-fakeBiometrics NO`: "Wrong lock password").
  - `personalSectionListsNotebook`.
- [ ] **Step 2:** Run `apple/scripts/build-core.sh --ios && apple/scripts/phone-test.sh -only-testing:WaymarkPhoneUITests/LockedNoteTests`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `apple/scripts/phone-test.sh`. Expected: `** TEST SUCCEEDED **`, and `xcrun simctl list devices | grep waymark-test` prints nothing afterwards.
- [ ] **Step 5: Commit** `feat(phone): Personal and locked notes with Face ID`.

### Task 15: Tauri backend

**Files:**
- Modify: `app/src-tauri/src/commands.rs`, `app/src-tauri/src/lib.rs` (handlers), `app/src-tauri/src/reminders.rs` (body "Locked note")
- Test: `app/src-tauri/src/reminders.rs` (`#[cfg(test)]`), `app/src-tauri/src/commands.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: Tasks 1–9 (`Vault` and `Runtime`).
- Produces commands:
  - `set_notebook_personal { id, personal }`;
  - `agents_see_personal`, which returns a bool, and `set_agents_see_personal { on }`;
  - `lock_status`, which returns the `LockStatus` JSON;
  - `set_up_lock { password, hint, vaultRecoveryKey }`, which returns `Option<String>`;
  - `unlock { password }` and `unlock_recovery { key }`;
  - `change_lock_password { old, new }`;
  - `lock_now`;
  - `lock_note { id }` and `remove_lock { id }`, which return `NoteMeta` through `Runtime` so blockers apply;
  - `lock_blockers`;
  - `merge_lock_keys { keep, gone }`.

  `serve_image` keeps using `image(hash)`: locked media answer 404 while locked.

- [ ] **Step 1: Write the failing tests:**
  - `locked_reminder_body_says_locked_note`;
  - `lock_commands_round_trip` (call the command functions on a temp-dir `Runtime` with `keychain_service: None`).
- [ ] **Step 2:** Run `cargo test -p waymark-app`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace` and clippy. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): Personal and lock commands`.

### Task 16: Tauri frontend

**Files:**
- Create: `app/src/components/PrivacyPanel.tsx` and `app/src/components/PrivacyPanel.test.tsx`, `app/src/components/LockedNote.tsx`
- Modify:
  - `app/src/api.ts`: the types and calls;
  - `app/src/lib/tree.ts` (+ test): `splitPersonal(books) -> { personal, work }`;
  - `app/src/components/Sidebar.tsx`: the Personal section with the quiet line, and "Move to Personal" / "Move to Notebooks" in the notebook menu;
  - `app/src/components/EditorPane.tsx`: `LockedNote` when `meta.locked` and locked;
  - `app/src/components/InfoPanel.tsx`: Lock Note / Remove Lock;
  - `app/src/App.tsx`: a rail button "Privacy" and palette entries "Lock Now" and "Privacy".

**Interfaces:**
- Consumes: Task 15.
- Produces:
  - `PrivacyPanel(props: { onClose })` holds:
    - the "Let agents see Personal notes" checkbox;
    - the set-up form: Password, Verify, Hint, and the recovery choice when sync is set up, else a new key shown once;
    - Change Password, Lock Now, and the two-keys line with Merge.
  - `LockedNote(props: { onUnlocked })` is "This note is locked" with a password field and "Unlock". Password only (spec build order 6).

- [ ] **Step 1: Write the failing tests:**
  - `tree.test.ts`: `splitPersonal` keeps children with their top level;
  - `PrivacyPanel.test.tsx` (mocked `invoke`): a mismatched Verify disables Set; Set calls `set_up_lock` and shows the returned key once; the toggle calls `set_agents_see_personal`;
  - a test that `LockedNote` calls `unlock` and shows "Wrong lock password" on rejection.
- [ ] **Step 2:** Run `cd app && pnpm test -- tree PrivacyPanel`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: the new tests pass, and the only failures are the `App.test.tsx` errors already on `main`.
- [ ] **Step 5: Commit** `feat(tauri): Personal section and locked notes (password)`.

### Task 17: Docs and full suite

**Files:**
- Modify: `README.md` (new sections "Personal" and "Locked notes"), and the spec's "Calls made while building", which gets a §1/§2 block made from the Rulings above and the ledger's `Ruling:` lines.

- [ ] **Step 1: Write the README sections.**
  - **Personal:** what agents and export skip, and the setting.
  - **Locked notes:**
    - the password, the hint and the recovery key;
    - Touch ID / Face ID;
    - when notes lock again;
    - what stays visible;
    - sync with other devices, including "update every device first";
    - merging two passwords.
  - **Known limits:**
    - the spec's plain-copy and uploaded-image help text;
    - Touch ID is a gate in the app until the app is signed;
    - no recording into locked notes;
    - locked recordings aren't transcribed;
    - the Tauri app has the password only;
    - Touch ID wasn't tested by the build (it needs a finger).
- [ ] **Step 2: Run every suite:**
  - `cargo test --workspace` and `cargo clippy --workspace -- -D warnings`;
  - `apple/scripts/build-core.sh`, then `swift test --package-path apple/WaymarkKit`;
  - the Mac build: `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`;
  - `apple/scripts/build-core.sh --ios`, then `apple/scripts/phone-test.sh`;
  - `cd app && pnpm test`.

  Expected: all pass, apart from the `App.test.tsx` errors already on `main`.
- [ ] **Step 3: Commit** `docs: Personal space and locked notes`.
