# Sync Server Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Waymark devices sync through a self-hosted `waymark-server` that stores only sealed files, with one password that signs in and unlocks the notes.

**Architecture:** The core's `Folder` becomes a `SyncStore` trait; today's code is `FolderStore`, and a new `ServerStore` (in `crates/runtime`) talks HTTPS to `crates/server`, an axum blob store with accounts, per-device tokens and a change WebSocket. All merging stays on devices; the server never holds a key that can decrypt.

**Tech Stack:** Rust 2024 workspace. Server: axum (with `ws`), tokio, rusqlite 0.44 (bundled), rustls-acme. Client: ureq (rustls), tungstenite. Keys: argon2, hkdf, hmac, sha2, unicode-normalization. Mac app (SwiftUI over UniFFI), Tauri app (SolidJS).

**Spec:** `docs/superpowers/specs/2026-12-22-sync-server-design.md`, with `docs/superpowers/specs/2026-12-22-shared-rules.md` (wins where they differ).

## Global Constraints

- The server must never be able to read notes, titles, tags, notebook names or images; it never receives the password or `wrap_key`.
- Argon2id defaults 64 MiB, t=3, p=1; clients refuse lower params from prelogin or `vault.json` (params floor).
- Account passwords are at least 12 characters (folder passphrases keep their 8).
- Folder vaults stay `vault.json` version 1; only server vaults use version 2.
- Server blob paths allowed: `vault.json` (read-only via blob API), `devices/<id>/<seq>.bin`, `devices/<id>/state`, `snapshots/<id>-<seq>.bin`, `blobs/<hash>.bin`. A token writes only its own `devices/<own id>/…` and `snapshots/<own id>-…`; `blobs/` is shared and write-once.
- Per-file cap `WAYMARK_MAX_FILE_MB` default 512; JSON bodies capped at 64 KB; quota `WAYMARK_QUOTA_GB` default none.
- Login limits: 5 failures per user+IP then 1 min wait doubling to 1 h; 20 failures per IP per hour; 50 failures per user per day (then admin `reset-login` code or 24 h).
- Writes on the server are temp-then-rename with fsync; a failed write is an error to the client, never a partial file.
- Tests never touch the user's real vault, keychain or sync folder: temp dirs, `keychain: None`, servers on `127.0.0.1:0`.
- Nothing is pushed, deployed, or published to a registry by this plan.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` and `Claude-Session: https://claude.ai/code/session_019yMYMPXg68FENDkkcCbaDV`.
- Work on a branch `sync-server` cut from `main`; never commit on `main`.

## Review Focus

1. **Passwords with Vietnamese (or any non-ASCII) characters** typed on a Mac and on an iPhone: macOS and iOS can produce different Unicode forms (composed `ệ` vs `e` + marks). Expected: the same password unlocks everywhere. Pinned by `password_unicode_forms_derive_the_same_keys` (Task 3): passwords are NFC-normalised before Argon2.
2. **The network drops in the middle of a round** (Wi-Fi off, server restart). Expected: the round fails with an error, nothing is pruned, no image is re-uploaded, and the next round finishes the job. Pinned by `server_dropping_mid_round_prunes_nothing_and_next_round_completes` (Task 10).
3. **The server's disk fills up** during an upload. Expected: the client sees an error ("the server is out of space"), no half file is ever listed or served, and the upload succeeds later. Pinned by `failed_write_leaves_no_partial_file` (Task 6).
4. **A large first upload is interrupted** (a vault with gigabytes of images). Expected: restarting resumes; blobs already uploaded are not sent again; nothing is duplicated. Pinned by `interrupted_move_resumes_without_duplicates` (Task 11).
5. **The WebSocket connection dies or the server restarts** while the app stays open. Expected: the app keeps syncing on the 30 s timer and reconnects with backoff; no busy loop, no stuck "syncing" state. Pinned by `event_listener_reconnects_after_server_restart` (Task 11).

## File Structure

- `crates/core/src/sync.rs` — modify: rounds run against `&dyn SyncStore`; errors stop the round.
- `crates/core/src/sync_store.rs` — create: `SyncStore` trait, `StoreError`, `FolderStore`.
- `crates/core/src/crypto.rs` — modify: version 2 key derivation, verifier, generation, params floor, NFC.
- `crates/server/` — create: `src/lib.rs` (`serve`, router), `src/config.rs`, `src/db.rs`, `src/auth.rs`, `src/blobs.rs`, `src/events.rs`, `src/tls.rs`, `src/main.rs` (CLI), `tests/*.rs`, `Dockerfile`, `README.md`.
- `crates/runtime/src/server_store.rs` — create: `ServerStore` (HTTPS client) and `ServerClient` (account calls).
- `crates/runtime/src/sync.rs` — modify: `SyncTarget`, server sign-in/join/move, event listener.
- `crates/ffi/src/lib.rs`, `apple/Waymark/Settings/SettingsView.swift` — modify: server sign-in UI.
- `app/src-tauri/src/sync.rs`, `app/src/api.ts`, `app/src/components/SyncPanel.tsx` — modify: server mode in the Tauri app.

---

## Part 1: Core

### Task 1: `SyncStore` trait and error-safe rounds

**Files:**
- Create: `crates/core/src/sync_store.rs`
- Modify: `crates/core/src/sync.rs` (all `Folder` uses), `crates/core/src/lib.rs:26` (exports)
- Test: `crates/core/tests/sync.rs`, `crates/core/tests/images.rs`

**Interfaces:**
- Produces:
  ```rust
  pub enum StoreError { NotFound, Other(String) }   // Display; From<StoreError> for Error (NotFound → Error::NotFound(path), Other → Error::Invalid)
  pub trait SyncStore: Send + Sync {
      fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), StoreError>;
      fn read(&self, rel: &str) -> Result<Vec<u8>, StoreError>;
      fn remove(&self, rel: &str) -> Result<(), StoreError>;      // missing file is Ok
      fn list(&self, dir: &str) -> Result<Vec<String>, StoreError>; // names ending .bin; missing dir is Ok(vec![])
      fn devices(&self) -> Result<Vec<String>, StoreError>;
      fn remove_device(&self, id: &str) -> Result<(), StoreError>;
  }
  pub struct FolderStore(PathBuf);  // FolderStore::new(&Path), .root()
  ```
  `Vault::sync(&mut self, store: &dyn SyncStore, key: &Key, device_name: &str)`, `sync_devices(&self, store: &dyn SyncStore, key)`, `forget_device(&self, store: &dyn SyncStore, id)` keep their names and returns. `Folder` is renamed `FolderStore` everywhere (runtime and tests included).

- [ ] **Step 1: Write the failing test** in `crates/core/tests/sync.rs`: a test double `Flaky { inner: FolderStore, fail_list: AtomicBool, fail_read: AtomicBool }` implementing `SyncStore` that returns `StoreError::Other("offline")` when its flag is set.
  ```rust
  #[test]
  fn a_failed_list_stops_the_round_and_prunes_nothing() {
      // a writes SNAPSHOT_EVERY+5 rounds through Flaky (flags off), b reads them all;
      // count a's change files; set fail_list; a.sync(...) must be Err;
      // change file count unchanged; blobs dir unchanged.
  }
  #[test]
  fn a_failed_read_is_not_mistaken_for_a_pruned_file() {
      // b has read nothing from a; set fail_read; b.sync must be Err and
      // b's sync state read_upto for a stays absent (no snapshot import attempted).
  }
  ```
- [ ] **Step 2: Run it to see it fail**
  Run: `cargo test -p waymark-core --test sync a_failed -- --nocapture`
  Expected: compile error, `SyncStore`/`FolderStore` not found.
- [ ] **Step 3: Implement** `sync_store.rs` (move `Folder`'s body in, map `io::ErrorKind::NotFound` → `NotFound`), switch `sync.rs` to `&dyn SyncStore`. In the receive loop only `Err(StoreError::NotFound)` means "nothing new / maybe pruned"; any other error returns `Err` from `sync`. `prune` and `sync_images` propagate list/read errors with `?`; snapshot reads that fail to *open* (decrypt) still `continue`. `forget_device` calls `store.remove_device(id)`.
- [ ] **Step 4: Run the whole core suite**
  Run: `cargo test -p waymark-core`
  Expected: all pass, including the two new tests and every existing sync and image test.
- [ ] **Step 5: Fix the other crates' callers** (`crates/runtime/src/sync.rs`, `crates/ffi`, `app/src-tauri`) to `FolderStore`; run `cargo test --workspace`. Expected: pass.
- [ ] **Step 6: Commit** `refactor(core): sync runs against a SyncStore; store errors stop the round`.

### Task 2: Forced snapshot and copying own files to another store

**Files:**
- Modify: `crates/core/src/sync.rs`
- Test: `crates/core/tests/sync.rs`

**Interfaces:**
- Consumes: `SyncStore`, `FolderStore` (Task 1).
- Produces:
  ```rust
  impl Vault {
      /// Copies this device's unpruned change files and state to `to`, then writes a snapshot there.
      /// Idempotent: files already present on `to` with the same bytes length are skipped.
      pub fn move_sync(&mut self, from: &dyn SyncStore, to: &dyn SyncStore, key: &Key) -> Result<()>;
      pub fn write_snapshot_now(&mut self, store: &dyn SyncStore, key: &Key) -> Result<()>;
  }
  ```
  Sealed files are copied as bytes (their AAD is the relative path, which is identical on both stores), never re-sealed.

- [ ] **Step 1: Write the failing tests**
  ```rust
  #[test]
  fn moving_to_a_new_store_lets_a_fresh_device_catch_up() {
      // a and b sync 3 notes via folder F1. a.move_sync(F1, F2); b.move_sync(F1, F2);
      // a new vault c syncs from F2 only: titles(c) == titles(a).
  }
  #[test]
  fn move_sync_twice_copies_nothing_new() {
      // after one move_sync, record mtimes of F2's files; call again; mtimes unchanged.
  }
  ```
- [ ] **Step 2: Run** `cargo test -p waymark-core --test sync moving move_sync` — Expected: FAIL, method not found.
- [ ] **Step 3: Implement** using the existing `write_snapshot` (make the every-50 rule the caller's, not the function's).
- [ ] **Step 4: Run** `cargo test -p waymark-core` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): move a device's sync files to another store`.

### Task 3: One-password keys (`vault.json` version 2)

**Files:**
- Modify: `crates/core/src/crypto.rs`, `crates/core/Cargo.toml` (add `hkdf = "0.13"`, `hmac = "0.13"`, `unicode-normalization = "0.1"`, matching the `sha2 0.11` line)
- Test: `crates/core/tests/crypto.rs`

**Interfaces:**
- Produces:
  ```rust
  pub const KDF_FLOOR: KdfParams = KdfParams { m_kib: 65536, t: 3, p: 1 };
  impl KdfParams { pub fn meets_floor(&self) -> bool; }
  pub struct AccountKeys { pub auth_key: [u8; 32], pub wrap_key: Key }
  impl AccountKeys { pub fn derive(password: &str, salt: &[u8], kdf: KdfParams) -> Result<AccountKeys>; } // Err if below floor
  // VaultFile gains: #[serde(default)] verifier: Vec<u8> (hex), #[serde(default)] generation: u64
  impl VaultFile {
      pub fn create_account(password: &str) -> (VaultFile, Key, String, [u8; 32]); // v2 file, master, recovery key, auth_key
      pub fn to_account(&self, master: &Key, password: &str) -> (VaultFile, [u8; 32]); // v1→v2, same master and recovery wrap, generation 1
      pub fn unlock_account(&self, wrap_key: &Key) -> Result<Key>;
      pub fn rewrap_account(&mut self, master: &Key, new_password: &str) -> [u8; 32]; // new salt, generation + 1, returns new auth_key
      pub fn verifier_for(master: &Key) -> Vec<u8>;
      pub fn check_newer_than(&self, seen_generation: u64) -> Result<()>; // Err(Locked("vault.json is older than one this device has seen")) when older
  }
  ```
  Derivation: NFC-normalise the password; Argon2id → 64 bytes; HKDF-SHA256 with the 64 bytes as IKM, no salt, info `waymark auth v2` → `auth_key`, info `waymark wrap v2` → `wrap_key`. Verifier = HMAC-SHA256(master, `waymark verifier`). `unlock` (passphrase, v1) returns `Locked("update Waymark to open this vault")` for any version other than 1 or 2, and for version 2 tells the caller to use the account path.

- [ ] **Step 1: Write the failing tests**
  ```rust
  #[test] fn account_keys_split_into_different_halves()            // auth_key != wrap_key.0
  #[test] fn password_unicode_forms_derive_the_same_keys()         // "Mật khẩu dài 12" NFC vs NFD → equal auth_key and wrap_key
  #[test] fn params_below_the_floor_are_refused()                  // m_kib 65535 → Err; KDF_FLOOR → Ok
  #[test] fn to_account_keeps_master_and_recovery()               // v1 → v2; unlock_account(wrap) == master; unlock_recovery still works; generation == 1; version == 2
  #[test] fn rewrap_account_bumps_generation_and_changes_auth()    // generation 2; old auth_key != new; master unchanged
  #[test] fn an_older_vault_json_is_refused()                      // check_newer_than(3) on generation 2 → Err; on 3 → Ok
  #[test] fn unknown_version_asks_to_update()                      // version 3 → unlock and unlock_account give Locked containing "update Waymark"
  ```
  Tests use a fast `KdfParams` only where the floor does not apply (v1 paths); account tests use `KDF_FLOOR` (slow but correct; mark the file `#[cfg_attr(debug_assertions, ignore)]` only if one test exceeds 10 s, and run with `--release` in Step 4).
- [ ] **Step 2: Run** `cargo test -p waymark-core --test crypto` — Expected: FAIL, items not found.
- [ ] **Step 3: Implement** in `crypto.rs`.
- [ ] **Step 4: Run** `cargo test -p waymark-core --release --test crypto -- --include-ignored` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): vault.json v2 with one-password account keys`.

---

## Part 2: `waymark-server`

### Task 4: Server crate, database and user commands

**Files:**
- Create: `crates/server/Cargo.toml` (name `waymark-server`, lib + bin; deps: axum `ws`, tokio `full`, rusqlite bundled, serde, serde_json, sha2, hmac, getrandom, tracing, tracing-subscriber, rustls-acme `axum`), `src/lib.rs`, `src/config.rs`, `src/db.rs`, `src/main.rs`
- Modify: root `Cargo.toml` workspace members (add `crates/server`)
- Test: `crates/server/tests/db.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Config { data_dir: PathBuf, domain: Option<String>, port: u16, behind_proxy: bool,
                      trusted_proxy: Option<IpAddr>, bind: IpAddr, max_file_mb: u64, quota_gb: Option<u64> }
  impl Config { pub fn from_env() -> Result<Config, String>; }   // WAYMARK_DATA_DIR (default /data), WAYMARK_DOMAIN, WAYMARK_PORT (8080), WAYMARK_BEHIND_PROXY, WAYMARK_TRUSTED_PROXY, WAYMARK_BIND, WAYMARK_MAX_FILE_MB, WAYMARK_QUOTA_GB
  pub struct Db;  // Db::open(&Path) -> rusqlite::Result<Db>; Mutex<Connection> inside
  impl Db {
      pub fn add_user(&self, name: &str) -> Result<String>;        // returns one-time setup code (8 Crockford chars, groups of 4); name: 1..=32 of [a-z0-9_-]
      pub fn list_users(&self) -> Result<Vec<UserRow>>;            // name, created_at, device count, set_up: bool
      pub fn remove_user(&self, name: &str) -> Result<()>;         // also deletes data_dir/users/<id>
      pub fn reset_login(&self, name: &str) -> Result<String>;     // new one-time code, clears per-user lockout
      pub fn revoke_devices(&self, name: &str) -> Result<usize>;
  }
  ```
  Tables: `users(id, name UNIQUE, salt, kdf_json, auth_hash, auth_salt, verifier, recovery_wrap, setup_code_hash, setup_code_expires, counter, created_at)`, `devices(id TEXT, user_id, name, token_hash UNIQUE, created_at, last_seen, PRIMARY KEY(user_id,id))`, `failures(key TEXT, at INTEGER)`, `server_secret(value)`. Setup codes expire after 7 days. CLI: `waymark-server [serve|add-user <name>|list-users|remove-user <name> --yes|reset-login <name>|revoke-devices <name>]`; `remove-user` without `--yes` prints what it would delete and exits 1.

- [ ] **Step 1: Write failing tests** `add_user_returns_a_code_and_lists_unset_user`, `duplicate_or_bad_names_are_refused` (`"Me"`, `""`, 33 chars, `"a/b"`), `remove_user_deletes_its_files`, `config_refuses_plain_http_without_behind_proxy` (no domain, no `WAYMARK_BEHIND_PROXY` → Err containing "WAYMARK_BEHIND_PROXY"), `proxy_mode_binds_to_loopback_by_default`.
- [ ] **Step 2: Run** `cargo test -p waymark-server --test db` — Expected: FAIL (crate empty).
- [ ] **Step 3: Implement** `config.rs`, `db.rs`, `main.rs` CLI (std `env::args`, no CLI crate).
- [ ] **Step 4: Run** `cargo test -p waymark-server` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(server): crate, database and user commands`.

### Task 5: Prelogin, setup, login and limits

**Files:**
- Create: `crates/server/src/auth.rs`
- Modify: `crates/server/src/lib.rs` (router, `AppState`)
- Test: `crates/server/tests/auth.rs`

**Interfaces:**
- Produces (all JSON, under `/v1`):
  - `pub async fn serve(listener: tokio::net::TcpListener, cfg: Config) -> std::io::Result<()>` and `pub fn router(state: AppState) -> axum::Router` (tests call `serve` on `127.0.0.1:0`).
  - `GET /prelogin?user=` → `{salt: hex, kdf: {m_kib,t,p}, set_up: bool}`; unknown or not-set-up names → fake salt = HMAC(server_secret, name)[..16], `kdf` = floor, `set_up: true` (same shape for every unknown name).
  - `POST /setup {user, code, salt, kdf, auth_key, verifier, vault_json, device_name, sync_device_id}` → `{token}`; only while `setup_code` valid; stores `auth_hash = SHA-256(auth_salt || auth_key)`, writes `users/<id>/vault.json`, clears the code. Refuses `kdf` below floor (400).
  - `POST /login {user, auth_key, device_name, sync_device_id}` → `{token}` or 401 `{error:"wrong username or password"}` / 429 `{error, retry_after_s}`. Constant-time compare; a dummy hash compare for unknown users. Token = 32 random bytes hex; store SHA-256; a login with an existing `sync_device_id` replaces that device's token.
  - Extractor `Authed { user_id: i64, device_id: String }` from `Authorization: Bearer`; 401 otherwise; updates `last_seen` at most once a minute.
  - Client IP: socket address; with `trusted_proxy` set and the socket peer equal to it, the last `X-Forwarded-For` entry.

- [ ] **Step 1: Write failing tests** (each starts a server with a temp data dir):
  `setup_then_login_returns_tokens`, `wrong_password_is_401_with_the_same_body_as_unknown_user`, `prelogin_for_unknown_name_is_stable_and_floor_params`, `setup_code_works_once_and_expires`, `sixth_failure_from_one_ip_waits_a_minute` (5 bad logins → 6th 429 with `retry_after_s` ≥ 59), `twenty_one_failures_from_one_ip_across_users_is_limited`, `fifty_failures_in_a_day_lock_the_user_until_reset_login` (inject time via `AppState::with_clock` test hook), `forwarded_for_is_ignored_unless_from_the_trusted_proxy`, `setup_refuses_weak_kdf`, `json_body_over_64_kb_is_413`.
- [ ] **Step 2: Run** `cargo test -p waymark-server --test auth` — Expected: FAIL.
- [ ] **Step 3: Implement** `auth.rs`; limits counted in the `failures` table keyed `u:<user>|ip:<ip>`, `ip:<ip>`, `u:<user>`; a success clears that user+IP key only.
- [ ] **Step 4: Run** `cargo test -p waymark-server` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(server): prelogin, setup, login and login limits`.

### Task 6: Blob API with scopes, caps and atomic writes

**Files:**
- Create: `crates/server/src/blobs.rs`
- Test: `crates/server/tests/blobs.rs`

**Interfaces:**
- Consumes: `Authed` (Task 5).
- Produces: `GET|PUT|DELETE /v1/blob/<path>`, `GET /v1/list/<dir>` → `["000000000001.bin", …]`, `GET /v1/devices-dirs` → `["<id>", …]`. Errors: 400 bad shape, 403 out of scope (including any `PUT /blob/vault.json`), 404 missing, 413 over `max_file_mb`, 507 `{error:"the server is out of space"}` for quota or disk full. A successful `PUT`/`DELETE` bumps the user's `counter` and calls `Events::notify(user_id, from_device, path, counter)` (a no-op stub until Task 8). `PUT` streams the body to `users/<id>/.tmp/<random>` then fsync + rename; `PUT` on an existing `blobs/…` returns 204 without writing.

- [ ] **Step 1: Write failing tests**
  `round_trip_put_get_list_delete`, `path_shapes_outside_the_list_are_400` (`../x`, `devices/a/../../b`, `blobs/x.txt`, `devices/a/1.bin` non-12-digit), `a_device_cannot_write_another_devices_files` (403), `vault_json_is_read_only_here`, `blobs_are_write_once`, `over_the_file_cap_is_413_and_leaves_nothing`, `failed_write_leaves_no_partial_file` (test hook `AppState::fail_writes_after(bytes)` makes the temp write error mid-stream → 507; `list` and `GET` show nothing; a later PUT succeeds), `quota_is_enforced`.
- [ ] **Step 2: Run** `cargo test -p waymark-server --test blobs` — Expected: FAIL.
- [ ] **Step 3: Implement** `blobs.rs`; path validation is one function `parse_path(&str) -> Result<BlobPath, StatusCode>` with an enum `BlobPath { Vault, Change{dev,seq}, State{dev}, Snapshot{dev,seq}, Blob{hash} }`.
- [ ] **Step 4: Run** `cargo test -p waymark-server` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(server): scoped blob storage with atomic writes`.

### Task 7: Devices, password change and reset

**Files:**
- Modify: `crates/server/src/auth.rs`
- Test: `crates/server/tests/account.rs`

**Interfaces:**
- Produces:
  - `GET /v1/devices` → `[{id, name, created_at, last_seen, this_device}]`.
  - `DELETE /v1/devices/<id>` → revokes token, deletes `devices/<id>/` and `snapshots/<id>-*`; 400 for the caller's own id (use sign-out instead: `DELETE /v1/session`).
  - `POST /v1/password {old_auth_key, new_auth_key, new_salt, new_kdf, vault_json, sign_out_others: bool}`: verifies old key, checks `vault_json.generation` == stored + 1 and its `by_recovery` equals the stored recovery wrap, swaps atomically (one SQLite transaction + rename).
  - `POST /v1/password/reset {user, verifier, code?, new_auth_key, new_salt, new_kdf, vault_json}` with either a valid bearer token for that user or an admin `reset-login` code; `verifier` must equal the stored one (constant time). Same generation and recovery-wrap checks.

- [ ] **Step 1: Write failing tests** `devices_list_marks_this_device`, `revoking_a_device_401s_it_and_deletes_its_files`, `password_change_needs_the_old_key_and_keeps_tokens`, `password_change_can_sign_out_other_devices`, `password_change_refuses_stale_generation_or_changed_recovery_wrap`, `reset_needs_verifier_plus_token_or_admin_code` (token alone with wrong verifier → 403; right verifier, no token, no code → 401; right verifier + code → 200), `old_password_stops_working_after_change`.
- [ ] **Step 2: Run** `cargo test -p waymark-server --test account` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p waymark-server` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(server): devices, password change and reset`.

### Task 8: Change events over WebSocket

**Files:**
- Create: `crates/server/src/events.rs`
- Test: `crates/server/tests/events.rs`

**Interfaces:**
- Produces: `GET /v1/events?since=<counter>` (bearer auth, WebSocket upgrade). Server → client text frames `{"changed":["devices/<id>/000000000004.bin"],"counter":42}`; on connect, if `since` < current counter, one frame `{"resync":true,"counter":42}`. Changes made by the connected device itself are not echoed. `Events` = per-user `tokio::sync::broadcast` (capacity 256; a lagging receiver gets `{"resync":true}`). Ping every 30 s.

- [ ] **Step 1: Write failing tests** (tokio-tungstenite as a dev-dependency) `another_devices_write_is_pushed`, `own_writes_are_not_echoed`, `reconnecting_with_an_old_counter_gets_resync`, `revoked_token_closes_the_socket`.
- [ ] **Step 2: Run** `cargo test -p waymark-server --test events` — Expected: FAIL.
- [ ] **Step 3: Implement** and replace the Task 6 stub.
- [ ] **Step 4: Run** `cargo test -p waymark-server` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(server): push change events over WebSocket`.

### Task 9: HTTPS, Docker image and README

**Files:**
- Create: `crates/server/src/tls.rs`, `crates/server/Dockerfile`, `crates/server/README.md`
- Modify: `crates/server/src/main.rs` (`serve` picks TLS or proxy mode), `.github/workflows/` (build the image on tags only; no push step until the GitHub org exists — leave it commented with a `ponytail:` note)
- Test: `crates/server/tests/config.rs`

**Interfaces:**
- With `WAYMARK_DOMAIN`: rustls-acme (TLS-ALPN-01, Let's Encrypt production; cache in `data_dir/acme`) on `:443`, plus `:80` that answers every request with a 308 to `https://<domain>`. Otherwise plain HTTP on `bind:port` only when `behind_proxy`.
- Logs: method, status, duration, top folder of the path (`blob/devices`, `blob/blobs`, …); never tokens, bodies, user names in paths, or full paths.
- Dockerfile: multi-stage `rust:1-bookworm` → `debian:bookworm-slim`, non-root user, `VOLUME /data`, `EXPOSE 443 80 8080`.
- README: the two commands from the mockup (`docker run -d --name waymark -p 443:443 -p 80:80 -v waymark:/data -e WAYMARK_DOMAIN=notes.example.com ghcr.io/waymark-notes/server` and `docker exec -it waymark waymark-server add-user me`), proxy mode with a Caddy example, backups (copy `/data` while stopped, or `sqlite3 .backup` + `rsync`), what the server can and can't see (the spec's anti-goals list).

- [ ] **Step 1: Write failing tests** `request_log_lines_hide_paths_and_tokens` (capture tracing output; assert no `Bearer`, no 12-digit file names, no user name), `domain_mode_redirects_http_to_https` (bind the redirect listener on a random port; GET → 308 Location `https://notes.example.com/v1/devices`).
- [ ] **Step 2: Run** `cargo test -p waymark-server --test config` — Expected: FAIL.
- [ ] **Step 3: Implement**; check the image builds: `docker build -f crates/server/Dockerfile .` if Docker is installed (skip with a ledger note if not; do not install it).
- [ ] **Step 4: Run** `cargo test -p waymark-server` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(server): HTTPS, Docker image and README`.

---

## Part 3: Clients

### Task 10: `ServerStore` over HTTPS

**Files:**
- Create: `crates/runtime/src/server_store.rs`
- Modify: `crates/runtime/Cargo.toml` (`ureq = { version = "3", features = ["rustls", "json"] }`, `tungstenite = { version = "0.27", features = ["rustls-tls-webpki-roots"] }`; dev-dep `waymark-server = { path = "../server" }`, `tokio`)
- Test: `crates/runtime/tests/server_sync.rs`

**Interfaces:**
- Consumes: `SyncStore`, `StoreError` (Task 1); server API (Tasks 5–8).
- Produces:
  ```rust
  pub struct ServerStore { base: String, token: String, agent: ureq::Agent }
  impl ServerStore { pub fn new(base_url: &str, token: &str) -> ServerStore; }
  impl SyncStore for ServerStore { … }  // 404 → NotFound; 401 → Other("signed out of the server"); 507 → Other("the server is out of space"); other → Other(text)
  pub struct ServerClient { base: String }  // account calls, no token
  impl ServerClient {
      pub fn prelogin(&self, user: &str) -> Result<(Vec<u8>, KdfParams, bool), String>;
      pub fn setup(&self, req: &SetupRequest) -> Result<String, String>;   // token
      pub fn login(&self, user: &str, auth_key: &[u8;32], device_name: &str, sync_device_id: &str) -> Result<String, String>;
  }
  // and on ServerStore: devices(), revoke(id), sign_out(), change_password(..), reset_password(..), vault_json()
  ```
  Timeouts: connect 10 s, whole request 120 s for JSON and `max(120 s, 1 s per MB)` for blobs. Retries: 3 attempts with 1 s, 4 s backoff on connection errors and 5xx except 507; never on 4xx. Only `https://` URLs are accepted, except `http://127.0.0.1` and `http://localhost` (tests and local proxies).

- [ ] **Step 1: Write failing tests** with a helper `spawn_server() -> (TempDir, String url, String setup_code)` running `waymark_server::serve` on a tokio runtime in a thread:
  `two_vaults_sync_notes_through_the_server` (same assertions as core's `notes_notebooks_and_tags_reach_the_other_device`), `images_sync_through_the_server`, `new_device_bootstraps_from_snapshot_after_prune_on_server` (mirror the core test), `server_dropping_mid_round_prunes_nothing_and_next_round_completes` (stop the server after a's first PUT via a test hook; round is Err; restart on the same data dir; next round Ok and b gets everything), `plain_http_to_a_remote_host_is_refused`.
- [ ] **Step 2: Run** `cargo test -p waymark-runtime --test server_sync` — Expected: FAIL.
- [ ] **Step 3: Implement** `server_store.rs`.
- [ ] **Step 4: Run** `cargo test -p waymark-runtime` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(runtime): sync store backed by waymark-server`.

### Task 11: Runtime server target: sign in, join, move, events

**Files:**
- Modify: `crates/runtime/src/sync.rs`, `crates/runtime/src/lib.rs` (`SyncStatus` gains `server: Option<String>`, `user: Option<String>`)
- Test: `crates/runtime/tests/server_sync.rs`

**Interfaces:**
- Consumes: `ServerStore`, `ServerClient` (Task 10); `AccountKeys`, `VaultFile::{create_account,to_account,unlock_account,rewrap_account,check_newer_than}` (Task 3); `Vault::move_sync` (Task 2).
- Produces (on `Runtime`, `Res<T> = Result<T, String>`):
  ```rust
  pub fn server_sign_in(&self, url: &str, user: &str, password: &str, setup_code: Option<&str>) -> Res<Option<String>>;
      // Some(recovery_key) only when a brand-new account is set up from a device that never synced.
      // Cases: (a) setup code + this device syncs by folder → to_account(master), upload vault.json via /setup, move_sync(folder → server), switch;
      //        (b) setup code + never synced → create_account, /setup, first round, return recovery key;
      //        (c) no code (account exists) → prelogin, derive, login, GET vault.json, check floor + generation, unlock_account;
      //            if this device synced by folder with a different master key, it runs one last folder round, then joins as a new device (local notes upload as changes under the account key);
      //            if it synced by folder with the same master (another device already moved), it runs one last folder round, then move_sync(folder → server).
  pub fn server_devices(&self) -> Res<Vec<DeviceInfo>>;      // GET /devices merged with devices/<id>/state names; this_device set
  pub fn server_revoke_device(&self, id: &str) -> Res<()>;
  pub fn server_change_password(&self, old: &str, new: &str, sign_out_others: bool) -> Res<()>;
  pub fn server_reset_password(&self, url: &str, user: &str, recovery_key: &str, new: &str, code: Option<&str>) -> Res<()>;
  // sync_disconnect() on a server target calls DELETE /v1/session and clears the keychain entry.
  ```
  Config file `sync-config.json` becomes `{"folder": "..."}` or `{"server": "https://…", "user": "me"}` (the old shape still loads). Keychain account: `<url>|<user>`, secret = 32-byte master key || token bytes. The highest seen `generation` is stored in `sync.json`'s sibling `sync-target.json`. While a server target is active a background thread holds `/v1/events?since=` open (tungstenite) and calls `sync_now` on any frame; on disconnect it waits 1 s, 2 s, 4 s … capped at 60 s, and the 30 s timer keeps running. Passwords shorter than 12 characters → `Err("use a password of at least 12 characters")`.
  After joining an account with local notes, notebooks with the same name (case-insensitive) at the same level are merged: notes move to the older notebook, the newer one is deleted (`Vault::merge_same_name_notebooks()` in core; add it with its own test in `crates/core/tests/vault.rs`).

- [ ] **Step 1: Write failing tests** in `crates/runtime/tests/server_sync.rs`:
  `folder_device_moves_to_server_and_second_device_follows` (A and B sync by folder; A signs in with setup code; B signs in with password; a new device C signs in and sees every note; folder untouched),
  `fresh_device_creates_account_and_gets_a_recovery_key`,
  `wrong_password_and_short_password_messages`,
  `server_sending_weak_params_is_refused` (tamper the stored `kdf_json` to m_kib 1024 → sign-in Err containing "key settings"),
  `rolled_back_vault_json_is_refused` (after a password change, restore the old vault.json file on the server; a signed-in device's next unlock is Err),
  `local_notes_merge_into_an_existing_account` (device with notebook "Work" joins account that has "work" → one notebook, both notes),
  `interrupted_move_resumes_without_duplicates` (fail the server after 3 PUTs during move; retry sign-in; blob and change-file counts on the server equal a clean move's),
  `event_listener_reconnects_after_server_restart` (restart server; a change from B reaches A within 5 s without calling sync_now, and A's thread count stays constant),
  `forgot_password_reset_with_recovery_key_and_admin_code`,
  `change_password_keeps_other_devices_syncing`.
  Plus in core `same_name_notebooks_merge_keeping_the_older`.
- [ ] **Step 2: Run** `cargo test -p waymark-runtime --test server_sync` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — Expected: PASS (existing folder-sync runtime tests included).
- [ ] **Step 5: Commit** `feat(runtime): sign in to a Waymark server, move or join a vault`.

### Task 12: Mac app: Settings › Sync with a server

**Files:**
- Modify: `crates/ffi/src/lib.rs` (expose Task 11 calls; `SyncState` gains `server`, `user`), `apple/WaymarkKit/Sources/WaymarkKit/` (regenerated bindings via `apple/scripts/build-core.sh`; `Library` helpers), `apple/Waymark/Settings/SettingsView.swift` (`SyncPane`)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/SyncLineTests.swift` (extend), `crates/ffi` builds

**Interfaces:**
- Consumes: Task 11 `Runtime` calls through FFI as `serverSignIn(url:user:password:setupCode:)`, `serverDevices()`, `serverRevokeDevice(id:)`, `serverChangePassword(old:new:signOutOthers:)`, `serverResetPassword(...)`.
- UI (board ServerSync): a segmented **Folder | Waymark server** at the top of `SyncPane`. Server sign-in fields Server, Username, Password, and Setup code (shown with a "First sign-in on a new account?" disclosure); the line "One password signs you in and unlocks your notes. The server never receives it and can't read your notes."; when this Mac already syncs by folder, the box explaining the move and the button **Sign In and Move Vault**, otherwise **Sign In**. Signed in: "Synced just now · changes arrive instantly", Sync Now, devices list with Sign Out per other device, Change Password…, Show Recovery Key… (asks for the password), Sign Out of This Mac. Forgot password link opens a sheet: recovery key, new password, admin code (optional).

- [ ] **Step 1: Write failing test** `syncLine` cases for a server target: `server: "https://notes.example.com"` with `lastSync` now → "Synced just now · changes arrive instantly"; with error "signed out of the server" → "Signed out — sign in again".
- [ ] **Step 2: Run** `swift test --package-path apple/WaymarkKit --filter SyncLine` — Expected: FAIL.
- [ ] **Step 3: Implement** FFI, bindings, `Formatting.swift` lines, `SyncPane`.
- [ ] **Step 4: Run** `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -derivedDataPath apple/build/dd build -quiet` — Expected: tests pass, build has no errors.
- [ ] **Step 5: Commit** `feat(mac): sign in to a Waymark server in Settings › Sync`.

### Task 13: Tauri app: server mode in the sync panel

**Files:**
- Modify: `app/src-tauri/src/sync.rs` + `lib.rs` (commands `server_sign_in`, `server_devices`, `server_revoke_device`, `server_change_password`, `server_reset_password`), `app/src/api.ts`, `app/src/test/fakeVault.ts`, `app/src/components/SyncPanel.tsx`
- Test: `app/src/components/SyncPanel.test.tsx`

**Interfaces:**
- Consumes: Task 11 calls.
- Same fields, copy and states as Task 12, in the existing panel layout.

- [ ] **Step 1: Write failing tests** `signing_in_to_a_server_with_a_setup_code_shows_the_recovery_key_once`, `a_short_password_is_refused_before_calling_the_server`, `server_devices_can_be_signed_out`.
- [ ] **Step 2: Run** `cd app && pnpm test SyncPanel` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cd app && pnpm test && cargo test --workspace` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): sign in to a Waymark server from the sync panel`.

---

## Done means

- All tasks' tests pass on this Mac (`cargo test --workspace`, `pnpm test`, `swift test`, the Xcode build).
- Then a manual check, run by the user or with them: the server on their rented machine (Docker, `WAYMARK_DOMAIN` set), one account, two Macs moved from Syncthing folder sync to the server, one note edited on each, and a fresh vault joining. Nothing is deployed for them without asking.

## Rulings made while planning

- `changed_at` (shared rules §3) is not part of this plan: the server doesn't need it, and the features that do (study mode, reminders) add it. Cost if wrong: one small core change later.
- `ServerStore` lives in `crates/runtime`, so `crates/core` stays free of networking; the server-backed sync tests live in runtime and mirror the core scenarios that matter. Cost if wrong: some core sync cases only run against the folder.
- Passwords are NFC-normalised before key derivation (Review Focus 1). Existing folder passphrases are not, to keep current vaults opening. Cost if wrong: a folder passphrase with accents typed differently on two Macs keeps failing, as today.
- A login with a device id that already has a token replaces that token. Cost if wrong: two machines sharing a copied data folder sign each other out in turn.
