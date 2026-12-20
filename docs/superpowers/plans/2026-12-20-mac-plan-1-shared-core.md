# Mac Plan 1: Shared Core Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the Rust core everything the Mac app needs (agent edit records with Show changes and Undo, one shared runtime for sync/export/autosave, and a UniFFI bridge) and prove Swift can open a vault through it. The Tauri app keeps working on the shared runtime.

**Architecture:** Agent edit records live in each note's Loro doc and are written by `waymark-core`'s tool layer, so the app endpoint and `waymark-mcp` record them the same way. `app/src-tauri/src/sync.rs` and `export.rs` move into a new `crates/runtime` (`waymark-runtime`) that owns the vault, its lock, the agent endpoint and a 500 ms background loop; Tauri becomes a thin wrapper. `crates/ffi` (`waymark-ffi`) exposes the runtime to Swift with UniFFI proc-macros; `apple/scripts/build-core.sh` turns it into `WaymarkCore.xcframework` plus generated Swift in the `apple/WaymarkKit` Swift package.

**Tech Stack:** Rust 2024, loro 1.21, keyring 3, uniffi 0.33, Swift 6.3 / SwiftPM, Swift Testing.

**Spec:** `docs/superpowers/specs/2026-12-20-mac-app-design.md` (§2, §3, §4, §15). Later plans: Mac Plan 2 (app shell, sidebar/list, states, Settings, menus), Mac Plan 3 (editor that styles as you type, agent line and review sheet), Mac Plan 4 (quick capture, menu bar, Spotlight, drag and drop, release). Each is written after the previous one lands.

## Global Constraints

- Only one writer per vault: the existing `vault.lock` (`waymark_core::agent::lock_vault_waiting`, 5 s wait in apps, 3 s in `waymark-mcp`).
- UTF-16 offsets end to end (`TextChange` already uses them).
- No new sync file layout, no new encryption, no new MCP tools. A new container inside the note doc is allowed (spec §4).
- Keychain is never touched in tests: `keychain_service: None`, and `WAYMARK_DATA_DIR` / `--data-dir` turn it off.
- Keychain service names: Tauri `app.waymark.desktop` (unchanged), Mac `app.waymark.mac` (spec §3: each app its own item).
- Agent edit records: last 20 per note; unknown agent name is `"An agent"`.
- Agent mark clears only on Keep or Undo agent edit, never on the user's typing, title, tag or status change (spec §4).
- Background loop: every 500 ms autosave; sync 5 s after an edit pause and every 30 s; export mirror 10 s after edits settle (values from today's Tauri code, unchanged).
- Licence `MIT OR Apache-2.0` (workspace); no closed dependencies.
- Commits end with the session's `Co-Authored-By` and `Claude-Session` lines.

## Review Focus

1. **Undo after the user typed elsewhere in the note:** the agent's lines go back, the user's later lines stay. → test `undo_keeps_the_users_later_edits_elsewhere` (Task 2).
2. **Undo after the user rewrote one of the agent's lines:** Undo is refused with the spec's message, nothing changes. → test `undo_is_refused_when_the_user_edited_the_agents_lines` (Task 2).
3. **Agent edit arriving by sync from another Mac:** the record and mark show up on this Mac too. → test `agent_records_travel_with_sync` (Task 1).
4. **Emoji and CJK through the Swift bridge:** a UTF-16 edit after an emoji lands in the right place. → Swift test `editAfterEmojiLandsInPlace` (Task 6).
5. **Second app opening the same vault:** it fails with `VaultInUse` after the wait, never opens a second writer. → test `second_runtime_on_same_dir_is_vault_in_use` (Task 4).

---

### Task 1: Agent edit records in the core

**Files:**
- Modify: `crates/core/src/note.rs` (records container), `crates/core/src/model.rs` (`AgentEdit`), `crates/core/src/vault.rs` (stop clearing the mark in `apply_edit_at`, `set_title`, `update_meta`; add `agent_edits`, `keep_agent_edits`), `crates/core/src/tools.rs` (`call_as`), `crates/core/src/lib.rs` (exports)
- Test: `crates/core/tests/tools.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Produces:
  - `pub struct AgentEdit { pub agent: String, pub at: i64, pub before: String, pub after: String }` (serde, camelCase; versions are the hex strings `NoteDoc::version()` returns)
  - `pub fn tools::call_as(v: &mut Vault, agent: &str, name: &str, args: &Value) -> Result<String>`; `tools::call(v, name, args)` stays and calls `call_as(v, "An agent", …)`
  - `Vault::agent_edits(&mut self, id: &str) -> Result<Vec<AgentEdit>>` (oldest first, unreviewed only)
  - `Vault::keep_agent_edits(&mut self, id: &str) -> Result<NoteMeta>` (marks all records reviewed, clears `meta.agent`)
  - `NoteMeta.agent` keeps its name and now means "has an unreviewed agent edit".

- [ ] **Step 1: Write the failing tests** in `crates/core/tests/tools.rs`. Change the existing assertions at lines 49 and 185 (user edit / user tag-status change clears the mark) to assert the mark **stays**, and rename `the_users_own_tag_or_status_change_clears_the_agent_mark` to `..._keeps_the_agent_mark`. Add two helpers next to the file's existing `call`: `fn vault() -> (tempfile::TempDir, Vault)` and `fn create(v: &mut Vault, title: &str, body: &str) -> String` (runs `create_note` through `tools::call` and returns the new id). Then add:

```rust
#[test]
fn an_agent_edit_records_who_and_both_versions() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Plan", "one\ntwo\n");
    let before = v.note_with_version(&id).unwrap().1;
    tools::call_as(&mut v, "Claude Code", "update_note", &json!({"id": id, "body": "one\nTWO\n"})).unwrap();
    let edits = v.agent_edits(&id).unwrap();
    assert_eq!(edits.len(), 2);                    // create + update
    assert_eq!(edits[1].agent, "Claude Code");
    assert_eq!(edits[1].before, before);
    assert_eq!(edits[1].after, v.note_with_version(&id).unwrap().1);
}

#[test]
fn typing_does_not_accept_an_agent_edit_but_keep_does() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Plan", "a\n");
    v.apply_edit(&id, &[TextChange { from: 0, to: 0, insert: "x".into() }]).unwrap();
    assert!(v.note(&id).unwrap().0.agent);
    assert_eq!(v.agent_edits(&id).unwrap().len(), 1);
    assert!(!v.keep_agent_edits(&id).unwrap().agent);
    assert!(v.agent_edits(&id).unwrap().is_empty());
}

#[test]
fn only_the_last_twenty_agent_edits_are_kept() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Log", "");
    for i in 0..25 { tools::call(&mut v, "update_note", &json!({"id": id, "append": format!("l{i}")})).unwrap(); }
    assert_eq!(v.agent_edits(&id).unwrap().len(), 20);
}

#[test]
fn reading_and_searching_record_nothing() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Plan", "a");
    v.keep_agent_edits(&id).unwrap();
    tools::call(&mut v, "read_note", &json!({"id": id})).unwrap();
    tools::call(&mut v, "search_notes", &json!({"query": "plan"})).unwrap();
    assert!(v.agent_edits(&id).unwrap().is_empty());
}
```

And in `crates/core/tests/sync.rs`, using that file's two-device helpers:

```rust
#[test]
fn agent_records_travel_with_sync() {
    // device A: agent edits a note, syncs; device B syncs
    // assert B: note(id).agent == true and agent_edits(id)[last].agent == "Claude Code"
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p waymark-core --test tools --test sync 2>&1 | tail -20`
Expected: compile errors for `call_as`, `agent_edits`, `keep_agent_edits`; the two changed assertions fail.

- [ ] **Step 3: Implement.** Records are a `LoroList` named `"agent_edits"` in the note doc, each item a map `{agent, at, before, after, reviewed}`; trim from the front past 20 on insert. `call_as` reads `before` before running a mutating tool (`create_note`, `update_note`, `set_status`) and appends the record after, replacing today's `mark_agent`; `create_note` uses `before = ""`. Remove the mark-clearing branches in `apply_edit_at`, `set_title` and `update_meta`. Keep the existing "editor version stays current" behaviour (test at `tools.rs:118`).

- [ ] **Step 4: Run all core tests**

Run: `cargo test -p waymark-core 2>&1 | grep "test result"`
Expected: every line `ok. … 0 failed`.

- [ ] **Step 5: Commit** `feat(core): record agent edits; mark clears only on keep`

---

### Task 2: Show changes and Undo agent edit

**Files:**
- Create: `crates/core/src/review.rs`
- Modify: `crates/core/src/lib.rs`, `crates/core/src/note.rs` (fork/merge helpers if not already public in-crate)
- Test: `crates/core/tests/review.rs`

**Interfaces:**
- Consumes: `AgentEdit`, `Vault::agent_edits`, `Vault::keep_agent_edits` (Task 1)
- Produces:
  - `pub enum DiffKind { Same, Removed, Added }`; `pub struct DiffLine { pub kind: DiffKind, pub text: String }`
  - `Vault::agent_changes(&mut self, id: &str) -> Result<Vec<DiffLine>>`: line diff from the oldest unreviewed record's `before` to the newest's `after`, with up to 1 unchanged line of context around each change, hunks separated by nothing (the UI draws gaps).
  - `pub enum UndoCheck { Ready, UserEditedSince, NothingToUndo }`; `Vault::can_undo_agent_edit(&mut self, id: &str) -> Result<UndoCheck>`
  - `Vault::undo_agent_edit(&mut self, id: &str) -> Result<NoteMeta>`: `Err(Error::Invalid("You've edited these lines since; undo them by hand."))` when the check isn't `Ready`; on success all unreviewed records become reviewed and `meta.agent` is false.

- [ ] **Step 1: Write the failing tests** in `crates/core/tests/review.rs`:

```rust
#[test]
fn show_changes_lists_removed_and_added_lines() {
    // body "a\nb\nc\nd\n"; agent update_note body "a\nB\nc\nd\n"
    // agent_changes == [Same "a", Removed "b", Added "B", Same "c"]
}

#[test]
fn undo_with_no_later_edits_restores_the_text() {
    // agent changes b→B; undo_agent_edit; body == "a\nb\nc\nd\n"; agent == false; agent_edits empty
}

#[test]
fn undo_keeps_the_users_later_edits_elsewhere() {
    // agent changes line 2; user then edits line 4 ("d"→"D") via apply_edit
    // can_undo_agent_edit == Ready; undo; body == "a\nb\nc\nD\n"
}

#[test]
fn undo_is_refused_when_the_user_edited_the_agents_lines() {
    // agent changes b→B; user edits "B"→"Bee"
    // can_undo_agent_edit == UserEditedSince; undo_agent_edit is Err with the exact message; body unchanged
}

#[test]
fn undo_without_records_is_nothing_to_undo() {
    // fresh user-made note: can_undo_agent_edit == NothingToUndo
}

#[test]
fn undo_survives_reopening_the_vault() {
    // agent edit, flush, drop, Vault::open again; undo works
}
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p waymark-core --test review 2>&1 | tail -5`
Expected: compile errors (`agent_changes`, `undo_agent_edit` missing).

- [ ] **Step 3: Implement.** Line diff: a plain LCS over lines (notes are ≤ ~10k lines; mark it `// ponytail: O(n·m) LCS, Myers if notes get huge`), no new dependency. Check: lines touched by the agent = changed lines of `diff(before, after)`; lines touched since = changed lines of `diff(after, current)` mapped to `after`'s line numbers; any overlap → `UserEditedSince`. Undo: `fork_at(after)`, `revert_to(before)` on the fork, export the fork's new ops and import them into the note doc (the same fork-and-merge `apply_changes_at` uses), then mark records reviewed.

- [ ] **Step 4: Run core tests**

Run: `cargo test -p waymark-core 2>&1 | grep "test result"`
Expected: all `0 failed`.

- [ ] **Step 5: Commit** `feat(core): show and undo agent changes`

---

### Task 3: Agents are named

**Files:**
- Modify: `crates/core/src/agent.rs` (`call_app` sends `agent`; `serve` passes it), `crates/mcp/src/main.rs` (remember `clientInfo.name`, use `call_as`), `app/src-tauri/src/lib.rs` (handler signature)
- Test: `crates/core/tests/tools.rs` (endpoint round trip), `crates/mcp` existing tests if any, else a new `crates/mcp/tests/name.rs`

**Interfaces:**
- Produces:
  - `agent::serve(dir: &Path, handle: impl Fn(&str /*agent*/, &str /*tool*/, &Value) -> Result<String> + Send + 'static) -> Result<()>`
  - `agent::call_app(dir: &Path, agent: &str, tool: &str, args: &Value) -> io::Result<Result<String, String>>`
  - Request JSON gains `"agent": <name>`; a missing or empty field means `"An agent"` (old `waymark-mcp` binaries keep working).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test]
fn the_endpoint_passes_the_agent_name() {
    // serve(dir, |agent, tool, args| tools::call_as(&mut v, agent, tool, args)) on a temp dir
    // call_app(dir, "Claude Code", "create_note", {"title":"x"}) then agent_edits(id)[0].agent == "Claude Code"
}

#[test]
fn a_request_without_a_name_is_an_agent() {
    // send the old JSON shape (no "agent") by hand on the socket; record agent == "An agent"
}
```

And for `waymark-mcp`: an `initialize` with `params.clientInfo.name = "Claude Code"` followed by `tools/call create_note` on a temp `--data-dir` (no app running) records `"Claude Code"`.

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p waymark-core -p waymark-mcp 2>&1 | tail -15`
Expected: compile errors on the new signatures.

- [ ] **Step 3: Implement.** `waymark-mcp` stores the name from `initialize` for the process lifetime; trims it, caps it at 60 chars.

- [ ] **Step 4: Run the workspace tests**

Run: `cargo test --workspace 2>&1 | grep "test result"`
Expected: all `0 failed` (Tauri compiles against the new `serve` signature).

- [ ] **Step 5: Commit** `feat: name the agent behind each edit`

---

### Task 4: `waymark-runtime`, shared by both apps

**Files:**
- Create: `crates/runtime/Cargo.toml`, `crates/runtime/src/lib.rs` (`Runtime`, `Options`, `Listener`, `Source`), `crates/runtime/src/sync.rs` (moved from `app/src-tauri/src/sync.rs` minus `#[tauri::command]`), `crates/runtime/src/export.rs` (moved from `app/src-tauri/src/export.rs`), `crates/runtime/tests/runtime.rs`
- Modify: `Cargo.toml` (workspace members), `app/src-tauri/Cargo.toml` (depend on runtime, drop `keyring`), `app/src-tauri/src/lib.rs`, `sync.rs`, `export.rs` (thin command wrappers), `app/src-tauri/tests/ipc.rs` (only if a type path moved)

**Interfaces:**
- Consumes: `tools::call_as`, `agent::serve` (Tasks 1, 3)
- Produces (all in `waymark_runtime`):
  - `pub struct Options { pub keychain_service: Option<String>, pub lock_wait: Duration }`
  - `pub enum Source { Local, Sync, Agent }`
  - `pub trait Listener: Send + Sync { fn note_changed(&self, id: &str, source: Source); fn notes_changed(&self); fn sync_status_changed(&self, status: &SyncStatus); }`
  - `pub struct Runtime` with:
    - `Runtime::open(dir: &Path, opts: Options, listener: Arc<dyn Listener>) -> Result<Runtime, OpenError>`; `pub enum OpenError { VaultInUse, Other(String) }`
    - `fn vault(&self) -> Arc<Mutex<Vault>>` (Tauri's `VaultState` stays this type)
    - `fn start(&self)` spawns the 500 ms loop; `fn shutdown(&self)` flushes and runs the mirror export now (Tauri `on_exit`)
    - `fn save_error(&self) -> Option<String>`
    - sync: `sync_status() -> SyncStatus`, `sync_inspect(folder) -> bool`, `sync_setup(folder, passphrase) -> Result<String /*recovery key*/, String>`, `sync_unlock(folder, secret)`, `sync_now() -> Result<SyncReport, String>`, `sync_disconnect()`, `change_passphrase(old, new)`, `sync_devices()`, `sync_forget_device(id)` — same rules and error strings as today's Tauri functions
    - export: `export_markdown(folder, mirror) -> Result<ExportReport, String>`, `export_status() -> Option<PathBuf>`, `export_stop_mirror()`
  - `SyncStatus` moves here unchanged (fields `folder`, `locked`, `last_sync`, `error`; serde camelCase).
  - Agent tool calls served by the runtime call `listener.note_changed(id, Source::Agent)` for mutating tools (or `notes_changed()` when the id isn't known); a sync round that received changes calls `notes_changed()`; every finished round calls `sync_status_changed`.

- [ ] **Step 1: Move the existing Tauri sync/export tests first.** Any test in `app/src-tauri/tests/ipc.rs` that exercises sync or export rules through Tauri stays; add runtime-level tests in `crates/runtime/tests/runtime.rs`:

```rust
#[test] fn second_runtime_on_same_dir_is_vault_in_use() { /* lock_wait 200 ms; second open → Err(OpenError::VaultInUse) */ }
#[test] fn setup_then_unlock_on_a_second_device_syncs_a_note() { /* two temp dirs, one temp folder, keychain None */ }
#[test] fn short_passphrase_is_refused() { /* "use a passphrase of at least 8 characters" */ }
#[test] fn agent_call_through_the_endpoint_tells_the_listener() { /* recording Listener; call_app create_note → note_changed(_, Agent) */ }
#[test] fn shutdown_writes_unsaved_edits() { /* apply_edit, shutdown, reopen, text present */ }
#[test] fn mirror_export_runs_on_shutdown() { /* export_markdown(dir, true), edit, shutdown → file updated */ }
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p waymark-runtime 2>&1 | tail -5`
Expected: crate not found / items missing.

- [ ] **Step 3: Implement** by moving code, not rewriting it: the bodies of `run`, `tick`, `sync_setup`, `sync_unlock`, `change_passphrase`, `ExportCtl::run` keep their logic; `AppHandle` state lookups become fields on `Runtime`. Keychain service comes from `Options` (Tauri passes `Some("app.waymark.desktop")` unless `data_dir` was given). `device_name()` moves too. Tauri: `builder` opens a `Runtime` with a `Listener` that emits `waymark://synced` for all three callbacks, `app.manage(runtime.vault())`, and each `#[tauri::command]` calls the runtime method.

- [ ] **Step 4: Run the whole workspace and the app's UI tests**

Run: `cargo test --workspace 2>&1 | grep "test result"; cargo clippy --workspace -- -D warnings 2>&1 | tail -3; (cd app && pnpm test 2>&1 | grep Tests)`
Expected: all Rust `0 failed`, clippy clean, UI tests `38 passed` (the number on main).

- [ ] **Step 5: Commit** `refactor: move sync, export and autosave into waymark-runtime`

---

### Task 5: `waymark-ffi`, the Swift-facing surface

**Files:**
- Create: `crates/ffi/Cargo.toml` (`crate-type = ["staticlib", "lib"]`, `uniffi = "0.33"` with `cli` feature behind a `bindgen` binary), `crates/ffi/src/lib.rs`, `crates/ffi/src/bin/uniffi-bindgen.rs`, `crates/ffi/tests/session.rs`
- Modify: `Cargo.toml` (members)

**Interfaces:**
- Consumes: `waymark_runtime::{Runtime, Options, Listener, Source, SyncStatus}`; core `Vault` methods and Task 1–2 review methods
- Produces (UniFFI, `#[uniffi::export]`; Swift sees camelCase):
  - `#[derive(uniffi::Object)] pub struct Session`; `#[uniffi::constructor] fn open(data_dir: String, keychain: bool, listener: Arc<dyn SessionListener>) -> Result<Arc<Session>, WaymarkError>` (keychain true → service `app.waymark.mac`; lock wait 5 s; calls `start()`)
  - `#[uniffi::export(with_foreign)] pub trait SessionListener: Send + Sync { fn note_changed(&self, id: String, source: ChangeSource); fn notes_changed(&self); fn sync_status_changed(&self, status: SyncState); }`
  - Records: `NoteMeta`, `NoteSummary`, `Notebook` (recursive children), `TagDef`, `TextEdit { from: u32, to: u32, insert: String }` (UTF-16), `AgentEdit`, `DiffLine`, `SyncState`, `DeviceInfo`, `ExportReport`, `SyncReport`; enums `ChangeSource`, `NoteStatus`, `DiffKind`, `UndoCheck`
  - `#[derive(uniffi::Error)] pub enum WaymarkError { VaultInUse, NotFound, Invalid { message: String }, Sync { message: String }, Io { message: String } }`
  - Session methods (one-to-one with Vault/Runtime; `&self`, internally lock): `list_notes(filter)`, `search(query)`, `create_note(notebook_id)`, `note(id) -> NoteWithVersion { meta, body, version }`, `apply_edit(id, edits, base_version) -> String /*new version*/`, `set_title`, `update_meta(id, patch)`, `trash_note`, `restore_note`, `empty_trash`, `notebooks`, `create_notebook`, `rename_notebook`, `move_notebook`, `delete_notebook`, `tags`, `add_image(bytes) -> String`, `image(hash) -> ImageData { bytes, mime }`, `agent_edits`, `agent_changes`, `can_undo_agent_edit`, `undo_agent_edit`, `keep_agent_edits`, `unreadable`, `save_error`, sync methods, export methods, `shutdown()`
  - `uniffi::setup_scaffolding!("waymark_core_ffi")`

- [ ] **Step 1: Write the failing tests** in `crates/ffi/tests/session.rs` (plain Rust calling the exported API):

```rust
#[test] fn open_create_edit_and_read_back() { /* temp dir, keychain false; create_note; apply_edit "héllo 👋"; note(id).body == "héllo 👋" */ }
#[test] fn edit_offsets_are_utf16() { /* body "👋x"; TextEdit{from:2,to:3,insert:"y"} → "👋y" */ }
#[test] fn second_session_is_vault_in_use() { /* Err(WaymarkError::VaultInUse) */ }
#[test] fn listener_hears_agent_edits() { /* call_app create_note → note_changed(_, ChangeSource::Agent) */ }
#[test] fn undo_agent_edit_round_trips_through_the_ffi_types() { /* agent_changes kinds, undo, can_undo == NothingToUndo */ }
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p waymark-ffi 2>&1 | tail -5`
Expected: crate/items missing.

- [ ] **Step 3: Implement.** Conversions are `From` impls between core/runtime types and the FFI records; no logic lives in this crate beyond conversion and locking.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test --workspace 2>&1 | grep "test result"; cargo clippy --workspace -- -D warnings 2>&1 | tail -3`
Expected: all `0 failed`; clippy clean.

- [ ] **Step 5: Commit** `feat: waymark-ffi, the UniFFI surface for Swift`

---

### Task 6: Swift can open a vault (`WaymarkKit`)

**Files:**
- Create: `apple/scripts/build-core.sh`, `apple/WaymarkKit/Package.swift`, `apple/WaymarkKit/Sources/WaymarkKit/` (generated `waymark_core_ffi.swift`, git-ignored; plus `VaultStore.swift`), `apple/WaymarkKit/Tests/WaymarkKitTests/SessionTests.swift`, `apple/.gitignore` (`build/`, `*.xcframework`, generated Swift)
- Modify: `README.md` (one "Building the Mac app" paragraph), `.github/workflows/ci.yml` (macOS job: `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit`)

**Interfaces:**
- Consumes: everything Task 5 produces, as generated Swift.
- Produces:
  - `apple/scripts/build-core.sh [--universal]`: builds `waymark-ffi` in release for the host arch (or arm64 + x86_64 with `--universal`, joined with `lipo`), runs `uniffi-bindgen generate --library … --language swift`, writes `apple/build/WaymarkCore.xcframework` and the Swift file into `WaymarkKit/Sources/WaymarkKit/`. Exits non-zero with a clear message if `rustup target` for x86_64 is missing in `--universal` mode.
  - `Package.swift`: platforms `.macOS(.v15)`; `binaryTarget(name: "WaymarkCoreFFI", path: "../build/WaymarkCore.xcframework")`; library `WaymarkKit`.
  - `public actor VaultStore { public init(dataDir: URL, keychain: Bool, listener: SessionListener) throws; public func run<T>(_ body: (Session) throws -> T) rethrows -> T }` — the only way app code touches `Session`, so no call runs on the main thread.

- [ ] **Step 1: Write the failing Swift tests** (Swift Testing):

```swift
@Test func createAndReadBack() async throws {
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    let store = try VaultStore(dataDir: dir, keychain: false, listener: NullListener())
    let text = try await store.run { s in
        let n = try s.createNote(notebookId: nil)
        _ = try s.applyEdit(id: n.id, edits: [TextEdit(from: 0, to: 0, insert: "Hello")], baseVersion: nil)
        return try s.note(id: n.id).body
    }
    #expect(text == "Hello")
}

@Test func editAfterEmojiLandsInPlace() async throws {
    // body "👋x"; NSString-style UTF-16 range of "x" is (2,3); replace with "y"; body == "👋y"
}

@Test func secondStoreOnSameFolderIsVaultInUse() async throws {
    // second VaultStore init throws WaymarkError.VaultInUse (after the 5 s wait)
}
```

- [ ] **Step 2: Run to see them fail**

Run: `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit 2>&1 | tail -5`
Expected: first run fails because the script / package doesn't exist yet.

- [ ] **Step 3: Implement** the script, package and `VaultStore`.

- [ ] **Step 4: Run**

Run: `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit 2>&1 | tail -3`
Expected: `3 tests passed`.

- [ ] **Step 5: Commit** `feat(apple): WaymarkKit opens a vault through the Rust core`

---

## Before executing

- `apple/scripts/build-core.sh --universal` needs the `x86_64-apple-darwin` Rust target (`rustup target add x86_64-apple-darwin`, a download). Plan 1 only needs the host build; CI release jobs install it.
- XcodeGen is not needed until Mac Plan 2.
