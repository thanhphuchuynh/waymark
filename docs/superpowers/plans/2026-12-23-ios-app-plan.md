# Waymark for iPhone Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A native SwiftUI iPhone app (`WaymarkPhone`) that opens its own vault, edits notes with the styled Markdown editor, and syncs with the user's Macs through the self-hosted Waymark server.

**Architecture:** The Rust core and `crates/runtime` are reused unchanged except for three new `Options` fields and three FFI calls. `build-core.sh --ios` adds iPhone device and simulator slices to the same XCFramework. WaymarkKit becomes multiplatform (macOS 15 + iOS 18): its two AppKit files move behind `#if os(macOS)`. The iPhone app is a new XcodeGen target with its own SwiftUI views and a UIKit/TextKit 2 editor that reuses `MarkdownStyle`, `TextCommands`, `Browser`, `Library` and `AgentReview`.

**Tech Stack:** Rust (UniFFI), Swift 6, SwiftUI, UIKit (`UITextView` + TextKit 2), XcodeGen, XCTest/XCUITest on the iOS 18.6 simulator (iPhone 16 Pro).

**Spec:** `docs/superpowers/specs/2026-12-22-ios-app-design.md` (with `2026-12-22-shared-rules.md`, which wins where they differ; sync client from `2026-12-22-sync-server-design.md`, already built).

## Global Constraints

- iOS 18+, Swift 6 (`SWIFT_VERSION: "6.0"`), SwiftUI, UIKit only for the editor. Bundle id `app.waymark.ios`; signing team is a local, uncommitted setting.
- WaymarkKit `platforms: [.macOS(.v15), .iOS(.v18)]`. The Mac app's behaviour, build and tests must not change.
- New runtime `Options` default to today's behaviour: `agent_endpoint: true`, `auto_sync: true`, `device_name: None` (hostname). The iPhone app passes `agent_endpoint: false`, `auto_sync: false`, `device_name: Some(<name>)`, default name "iPhone".
- iPhone data folder: `Application Support/Waymark/vault` inside the app container. Keychain on, same service as the Mac (`KEYCHAIN_SERVICE`), default accessibility (readable only while unlocked).
- Sync on iPhone: server only (no folder sync screens). Rounds: launch, foreground, change notification, every 30 s and 5 s after an edit pause while in the foreground, Sync Now, `BGAppRefreshTask` when iOS allows. Background: save, one round if time allows, events socket closed.
- Never lose text: every edit saved as today (500 ms autosave), plus `save_now()` on going to the background.
- Out of scope: iPad layout, Catalyst, extensions (Share, widgets, Shortcuts), agents/MCP and Vim on the phone, importers, folder sync on the phone, TestFlight/App Store.
- Tests never touch the real vault or the Keychain: Rust tests use temp dirs and `keychain_service: None`; Swift/UI tests pass `--data-dir <temp>` (keychain off).
- Downloads need the user's yes: `rustup target add aarch64-apple-ios aarch64-apple-ios-sim` (Task 2) is the only one.

## Review Focus

1. The app goes to the background mid-typing, or iOS kills it: the last keystrokes are on disk (`save_now()` runs on `scenePhase == .background`).
2. A Mac built after this plan behaves exactly as before: agent endpoint on, background sync on, device name from hostname (Task 1 default tests).
3. A sync round while the phone is locked: Keychain read fails → the round is skipped with no error banner, not a sign-out (Task 10).
4. Tapping a checkbox ticks only that task and keeps the cursor and keyboard where they were (Task 8).
5. The iOS editor never writes styling into the text: the note's Markdown after typing equals what was typed (Task 7).

---

### Task 1: Runtime options and FFI for the iPhone

**Files:**
- Modify: `crates/runtime/src/lib.rs` (`Options`, `Runtime::open`, `start`), `crates/runtime/src/sync.rs` (`device_name()` callers, `sync_tick` visibility, events start/stop)
- Modify: `crates/ffi/src/lib.rs` (`SessionOptions`, `Session::open_with`, `save_now`, `sync_tick`, `set_foreground`)
- Modify every `Options {` construction: `crates/runtime/tests/runtime.rs`, `crates/runtime/tests/server_sync.rs`, `crates/ffi/src/lib.rs`, `app/src-tauri/src/lib.rs`
- Test: `crates/runtime/tests/runtime.rs`, `crates/runtime/tests/server_sync.rs`

**Interfaces:**
- Produces: `Options { keychain_service, lock_wait, agent_endpoint: bool, auto_sync: bool, device_name: Option<String> }` with `impl Default` (keychain `None`, 5 s, `true`, `true`, `None`).
- Produces: `Runtime::sync_tick(&self)` becomes `pub`; `Runtime::set_events(&self, on: bool)` closes / reopens the server events listener (no-op without a server target).
- Produces FFI: `#[derive(uniffi::Record)] SessionOptions { agent_endpoint: bool, auto_sync: bool, device_name: Option<String> }`; constructor `Session::open_with(data_dir: String, keychain: bool, options: SessionOptions, listener) -> Res<Arc<Session>>` (`Session::open` keeps its signature and calls it with Mac defaults); `save_now(&self) -> Option<String>` (runs `autosave`, returns `save_error`); `sync_tick(&self)`; `set_foreground(&self, on: bool)` (calls `set_events(on)`).

- [ ] **Step 1: Write failing tests**
  - `runtime.rs::no_agent_endpoint_when_turned_off`: open with `agent_endpoint: false`; assert `dir/app-endpoint.json` doesn't exist. `agent_endpoint_is_on_by_default`: `Options::default()` → the file exists.
  - `server_sync.rs::auto_sync_off_never_syncs_by_itself`: signed-in device with `auto_sync: false`, `start()`, create a note, sleep 7 s; a second device signs in and lacks the note; after `sync_tick()` past the 5 s edit pause (or `sync_now()`) it has it.
  - `server_sync.rs::the_given_device_name_reaches_the_server`: `device_name: Some("Test iPhone")`; `server_devices()` lists `"Test iPhone"` for this device.
  - `server_sync.rs::events_off_then_on_reconnects`: `set_events(false)` → `server_events_started()` unchanged after a remote change; `set_events(true)` → count +1 and a round runs.
- [ ] **Step 2: Run** `cargo test -p waymark-runtime` — Expected: the new tests fail to compile (fields missing).
- [ ] **Step 3: Implement.** `device_name` resolved once in `Runtime::open` (`opts.device_name.unwrap_or_else(device_name)`) and stored in `SyncCtl`; every `device_name()` call in `sync.rs` reads it. `agent_endpoint: false` skips `agent::serve`. `auto_sync: false`: the 500 ms loop still autosaves and exports but doesn't call `sync_tick`.
- [ ] **Step 4: Run** `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings` — Expected: all pass, no warnings.
- [ ] **Step 5: Commit** `feat(runtime): options for the iPhone app (no agent endpoint, app-driven sync, device name)`

### Task 2: Build the core for iPhone

**Files:**
- Modify: `apple/scripts/build-core.sh`
- Modify: `.gitignore` if new build paths appear

**Interfaces:**
- Produces: `build-core.sh --ios` → `apple/build/WaymarkCore.xcframework` with slices `macos-arm64` (as today, or universal with `--universal`), `ios-arm64`, `ios-arm64-simulator`. Without `--ios`, output is unchanged.

- [ ] **Step 1: Ask the user, then** `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`.
- [ ] **Step 2: Implement.** With `--ios`: also `cargo build -p waymark-ffi --release --lib --target` each iOS target with `IPHONEOS_DEPLOYMENT_TARGET=18.0`; pass each `.a` as its own `-library … -headers` to `-create-xcframework` (macOS slice still lipo'd). Missing target → the same "Install it with: rustup target add …" message as `--universal`. If `aws-lc-sys` fails to build for iOS, stop and report (don't switch the TLS provider without a ruling).
- [ ] **Step 3: Verify.** `apple/scripts/build-core.sh --ios && ls apple/build/WaymarkCore.xcframework` — Expected: `Info.plist ios-arm64 ios-arm64-simulator macos-arm64`. Then `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit` — Expected: 73 tests pass (Mac path unchanged).
- [ ] **Step 4: Commit** `build: add iPhone device and simulator slices to the core XCFramework`

### Task 3: WaymarkKit on iOS

**Files:**
- Modify: `apple/WaymarkKit/Package.swift` (`platforms`)
- Modify: `KeyCombo.swift`, `Paste.swift` (whole file `#if os(macOS)`), `DataDir.swift` (`defaultDataDir()` on iOS), `Library.swift` (`open(dataDir:keychain:options:)`), `VaultStore.swift` (`init(dataDir:keychain:options:listener:)`), their tests (`PasteTests.swift`, any `KeyCombo` test → `#if os(macOS)`)
- Create: `apple/WaymarkKit/Sources/WaymarkKit/ImageFit.swift` — `public func fittedImageSize(_ size: CGSize, width: CGFloat) -> CGSize` (moved from the Mac `Theme.fitted`; Mac `Theme.fitted` calls it)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/EditorSupportTests.swift`

**Interfaces:**
- Consumes: FFI `SessionOptions`, `Session.openWith` from Task 1.
- Produces: `Library.open(dataDir: URL, keychain: Bool, options: SessionOptions? = nil) async` (nil → `Session.open`, Mac behaviour); `defaultDataDir()` returns `Application Support/Waymark/vault` on iOS; `fittedImageSize`.

- [ ] **Step 1: Write failing test** `fittedImageSizeKeepsAspectAndCaps`: (1000×500, width 300) → (300×150); (100×1000, width 300) → (48×480); (0×10) → .zero.
- [ ] **Step 2: Run** `swift test --package-path apple/WaymarkKit --filter fittedImage` — Expected: fails to compile.
- [ ] **Step 3: Implement** the move and the `#if os(macOS)` guards; nothing else changes on macOS.
- [ ] **Step 4: Run** `apple/scripts/build-core.sh --ios && swift test --package-path apple/WaymarkKit` — Expected: all pass. Then `cd apple/WaymarkKit && xcodebuild test -scheme WaymarkKit -destination 'platform=iOS Simulator,name=iPhone 16 Pro,OS=18.6'` — Expected: `** TEST SUCCEEDED **` (Paste/KeyCombo tests excluded on iOS). Then the Mac app builds: `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`.
- [ ] **Step 5: Commit** `feat(kit): WaymarkKit builds and tests on iOS 18`

### Task 4: The WaymarkPhone target

**Files:**
- Modify: `apple/project.yml` (target `WaymarkPhone`, `deploymentTarget.iOS: "18.0"`, UI test target `WaymarkPhoneUITests`), `.gitignore` (`apple/WaymarkPhone/Local.xcconfig`)
- Create: `apple/WaymarkPhone/WaymarkPhoneApp.swift`, `apple/WaymarkPhone/Info.plist`, `apple/WaymarkPhone/Local.xcconfig.example` (`DEVELOPMENT_TEAM =`, `PRODUCT_BUNDLE_IDENTIFIER = app.waymark.ios`)
- Create: `apple/WaymarkPhoneUITests/LaunchTests.swift`

**Interfaces:**
- Consumes: `Library.open(dataDir:keychain:options:)`, `resolveDataDir`.
- Produces: `WaymarkPhoneApp` opening the vault with `SessionOptions(agentEndpoint: false, autoSync: false, deviceName: UserDefaults "deviceName" ?? "iPhone")`; launch argument `--data-dir <path>` (keychain off) used by UI tests; app icon from `app/src-tauri/icons` (1024 png).

- [ ] **Step 1: Write failing UI test** `testLaunchesWithATempVault`: launch with `--data-dir <NSTemporaryDirectory()/uuid>`; assert a navigation bar titled "Waymark" exists within 10 s.
- [ ] **Step 2: Run** `xcodegen --spec apple/project.yml && xcodebuild test -project apple/Waymark.xcodeproj -scheme WaymarkPhone -destination 'platform=iOS Simulator,name=iPhone 16 Pro,OS=18.6'` — Expected: fails (no app yet).
- [ ] **Step 3: Implement** the target (pre-build script `build-core.sh --ios`; `configFiles` points at `Local.xcconfig` when present; simulator builds need no team) and a minimal `NavigationStack` titled "Waymark".
- [ ] **Step 4: Run** the same command — Expected: `** TEST SUCCEEDED **`; Mac scheme still builds.
- [ ] **Step 5: Commit** `feat(ios): WaymarkPhone app target`

### Task 5: Library, note list, search

**Files:**
- Create: `apple/WaymarkPhone/LibraryView.swift`, `NoteListView.swift`, `NoteRow.swift`, `States.swift`
- Test: `apple/WaymarkPhoneUITests/NavigationTests.swift`

**Interfaces:**
- Consumes: `Library` (`count`, `notebooks`, `refresh`, `createNotebook`), `Browser` (`select`, `setQuery`, `searchEverywhere`, `createNote`, `selectNote`, `setPinned`, `trash`, `restore`), `SidebarItem`, `noteDate`, `agentLine`.
- Produces: screens per mockup board iOSApp screens 1–2. Library: large "Waymark" title, search field, grouped lists Library (Inbox, Edited by agents, Templates only once that feature exists, Trash), Notebooks (nested, indented), Statuses; bottom bar sync line + new-note button. Note list: title, two lines, date, agent mark; swipe left Trash (Restore in Trash), swipe right Pin; "N notes" + new-note button. Empty notebook and no-results states with the Mac's copy.

- [ ] **Step 1: Write failing UI tests** `testNewNoteAppearsInInbox` (tap new note, type title "Groceries", back → Inbox list has "Groceries"); `testSwipeToTrashAndRestore`; `testSearchFindsBody` (note body "milk", search "milk" → one row); `testEmptyNotebookShowsEmptyState`.
- [ ] **Step 2: Run** the WaymarkPhone test command — Expected: the four fail.
- [ ] **Step 3: Implement** the views. The note screen here is a plain title field + `TextEditor` placeholder; Task 7 replaces the body.
- [ ] **Step 4: Run** — Expected: all UI tests pass.
- [ ] **Step 5: Commit** `feat(ios): library, note list and search`

### Task 6: First launch and Settings

**Files:**
- Create: `apple/WaymarkPhone/FirstLaunchView.swift`, `apple/WaymarkPhone/Settings/SettingsView.swift`, `SyncSettings.swift`, `EditorSettings.swift`
- Test: `apple/WaymarkPhoneUITests/FirstLaunchTests.swift`

**Interfaces:**
- Consumes: `Library.signInToServer(url:user:password:setupCode:)`, `Library.pendingRecoveryKey`, `Library.syncNow`, `runNetwork` (`serverDevices`, `serverRevokeDevice`, `serverChangePassword`, `serverResetPassword`), `syncLine`, `isSignedOut`.
- Produces: first launch (shown while the vault has no notes and no sync target and `UserDefaults "started"` is unset): "Start writing" and "Join a synced vault" (server, username, password, optional setup code; device name field prefilled "iPhone", saved to `"deviceName"`; Sign In). Recovery key shown once in a sheet when returned. Settings › Sync: status line, Sync Now, devices list (sign out another device, with confirm), Change Password, Forgot password (recovery key or admin code), "Sign in again" when revoked, Sign Out. Settings › Editor: font size, spell check (`UserDefaults`). About: version, licence line.

- [ ] **Step 1: Write failing UI tests** `testFirstLaunchStartWriting` (both buttons visible; Start writing → Library); `testJoinNeedsTwelveCharacterPassword` (short password → the Mac's "at least 12 characters" message, no network call); `testSecondLaunchSkipsFirstLaunch`.
- [ ] **Step 2: Run** — Expected: fail.
- [ ] **Step 3: Implement.** Copy and error text match the Mac `SyncPane` (shared rules: one wording across apps).
- [ ] **Step 4: Run** — Expected: pass.
- [ ] **Step 5: Commit** `feat(ios): first launch and settings`

### Task 7: The styled editor

**Files:**
- Create: `apple/WaymarkPhone/Editor/PhoneTheme.swift` (UIFont/UIColor version of the Mac `Theme`, same keys `wmCheckbox`, `wmImage`, `wmAgent`, same heading scale and 1.65 line height)
- Create: `apple/WaymarkPhone/Editor/PhoneFragment.swift` (`NSTextLayoutFragment` subclass drawing checkboxes, agent tint + margin dot, images below their paragraph, using UIKit drawing)
- Create: `apple/WaymarkPhone/Editor/PhoneEditor.swift` (`UIViewRepresentable` around `UITextView(usingTextLayoutManager: true)`)
- Modify: `apple/WaymarkPhone/NoteView.swift` (title field, status menu, More menu with tags/notebook/pin/trash, info sheet with dates)
- Test: `apple/WaymarkPhoneUITests/EditorTests.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/MarkdownStyleTests.swift` (existing)

**Interfaces:**
- Consumes: `markdownRuns`, `restyleRange`, `linkURL`, `fittedImageSize`, `Browser.type(text:in:)`, `Browser.edit`, `Browser.Reload` / `acceptReload` / `declineReload`, `Library.image`.
- Produces: `PhoneEditor(browser:noteId:)`; the same edit path and outside-change reload banner as the Mac `StyledEditor`.

- [ ] **Step 1: Write failing UI tests** `testTypedMarkdownIsSavedVerbatim` (type `# Title\n**bold** and [ ] task`; relaunch with the same `--data-dir`; the text view's value equals what was typed); `testWikiLinkOpensNote` (note "B" exists; type `[[B]]` in A, tap the link → note B opens).
- [ ] **Step 2: Run** — Expected: fail.
- [ ] **Step 3: Implement.** Restyling only sets attributes; text storage string is never changed by styling. Images: `wm-img://<hash>` loads via `Library.image`, drawn below the paragraph at `fittedImageSize`.
- [ ] **Step 4: Run** the UI tests and `swift test --package-path apple/WaymarkKit` — Expected: pass.
- [ ] **Step 5: Commit** `feat(ios): styled Markdown editor`

### Task 8: Formatting bar, checkboxes, links, images, keyboard

**Files:**
- Create: `apple/WaymarkPhone/Editor/FormattingBar.swift` (`inputAccessoryView`)
- Create: `apple/WaymarkPhone/Editor/LinkSuggestions.swift`
- Modify: `PhoneEditor.swift`
- Test: `apple/WaymarkPhoneUITests/EditorTests.swift`

**Interfaces:**
- Consumes: `setHeading`, `wrap`, `toggleTask`, `toggleCheckbox`, `indentList`, `makeLink`, `wikiPrefix`, `Library.noteTitles`, `Browser.addImage`.
- Produces: bar buttons (in order) Heading (menu H1–H3), Bold, Italic, List, Checkbox, `[[`, Code, Indent, Outdent, Hide keyboard; each applies a `TextCommand` through one `apply(_:)` that sends the edit and keeps the selection the command returns. Tap on a checkbox ticks it via `toggleCheckbox` without moving the caret or dismissing the keyboard. Typing after `[[` shows up to 5 matching titles in a bar above the formatting bar; tap inserts `Title]]`. `UIKeyCommand`s: ⌘B, ⌘I, ⌘K, ⌘1–3, ⌘N, ⌘F. Photo button in the More menu opens `PhotosPicker`; paste of an image inserts `![](wm-img://<hash>)`.

- [ ] **Step 1: Write failing UI tests** `testBoldButtonWrapsSelection`; `testTapCheckboxTicksOnlyThatTask` (two tasks; tap the second box → text has `[ ]` then `[x]`; keyboard still shown); `testLinkSuggestionCompletesTitle`.
- [ ] **Step 2: Run** — Expected: fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — Expected: pass.
- [ ] **Step 5: Commit** `feat(ios): formatting bar, checkboxes, link suggestions, images`

### Task 9: Agent edits

**Files:**
- Create: `apple/WaymarkPhone/AgentBar.swift`, `apple/WaymarkPhone/AgentReviewView.swift`
- Modify: `NoteView.swift`, `PhoneEditor.swift` (tint lines from `agent_lines`)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/AgentReviewTests.swift` (existing, must stay green), `apple/WaymarkPhoneUITests/AgentTests.swift`

**Interfaces:**
- Consumes: `Browser.keepAgentEdits`, `undoAgentEdit`, `agentLine`, FFI `agentEdits`, `agentChanges`, `agentLines`, `canUndoAgentEdit`.
- Produces: bar "Claude Code changed N lines · Review" above the text when the note has unreviewed agent edits; Review opens before/after lines with Keep and Undo (Undo disabled with the Mac's reason when `canUndoAgentEdit` says no).

- [ ] **Step 1: Write failing UI test** `testAgentEditShowsBarAndKeepClearsIt`: launch with `--data-dir /tmp/<uuid>` and the DEBUG-only argument `--agent-endpoint` (turns `agent_endpoint` on; compiled out of release builds); the test sends one `update_note` call through the endpoint the way `agentCall` in `AgentReviewTests.swift` does (copy that helper into the UI test target); the bar shows; Keep removes it. If the UI test runner can't reach the app's endpoint on the simulator, report it and keep the WaymarkKit `AgentReviewTests` as the gate (ruling).
- [ ] **Step 2: Run** — Expected: fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — Expected: pass.
- [ ] **Step 5: Commit** `feat(ios): agent bar and review`

### Task 10: Sync life cycle

**Files:**
- Modify: `apple/WaymarkPhone/WaymarkPhoneApp.swift` (scene phase, timer, background task), `Info.plist` (`BGTaskSchedulerPermittedIdentifiers: app.waymark.ios.sync`, `UIBackgroundModes: fetch`)
- Create: `apple/WaymarkPhone/SyncDriver.swift`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/SyncDriverTests.swift` (pure scheduling logic lives in WaymarkKit as `SyncSchedule`)

**Interfaces:**
- Consumes: FFI `syncTick`, `saveNow`, `setForeground`, `syncNow`, `syncStatus`.
- Produces: `public struct SyncSchedule` in WaymarkKit: `mutating func phase(_ p: Phase) -> [Action]` where `Phase = .launch | .foreground | .background | .refresh` and `Action = .saveNow | .syncNow | .eventsOn | .eventsOff | .startTicking | .stopTicking | .scheduleRefresh`. `SyncDriver` (app) performs actions: a 1 s timer calling `syncTick()` while ticking (the runtime's 30 s / 5 s rules decide), `BGAppRefreshTask` `app.waymark.ios.sync` (earliest 15 min) running `syncNow` with the task's expiration handler cancelling.
- A round whose error says the Keychain is unavailable (phone locked) is ignored, not shown.

- [ ] **Step 1: Write failing tests** `launchSyncsAndStartsTicking` → `[.eventsOn, .syncNow, .startTicking]`; `backgroundSavesFirst` → `[.saveNow, .stopTicking, .eventsOff, .syncNow, .scheduleRefresh]` (in that order); `foregroundAfterBackgroundResumes` → `[.eventsOn, .syncNow, .startTicking]`; `refreshOnlySyncs` → `[.syncNow, .scheduleRefresh]`.
- [ ] **Step 2: Run** `swift test --package-path apple/WaymarkKit --filter SyncDriver` — Expected: fail.
- [ ] **Step 3: Implement** `SyncSchedule` and `SyncDriver`.
- [ ] **Step 4: Verify end to end on the simulator:** start `cargo run -p waymark-server` on localhost with a temp data dir (`add-user` for a test account), sign in from the simulator app and from a temp-dir Mac `Runtime` test helper; a note typed on the simulator reaches the Mac side within 10 s; stop the server you started. Run all WaymarkKit and WaymarkPhone tests — Expected: pass.
- [ ] **Step 5: Commit** `feat(ios): sync on launch, foreground, timer and background refresh`

### Task 11: Install on your own iPhone

**Files:**
- Modify: `README.md` (section "Run on your own iPhone")
- Test: none (docs) — plus one simulator smoke pass

**Interfaces:** none.

- [ ] **Step 1: Write the README section:** turn on Developer Mode on the phone; copy `Local.xcconfig.example` to `Local.xcconfig`, set your personal team and a bundle id of your own; `xcodegen --spec apple/project.yml`; open the project, pick the WaymarkPhone scheme and your phone, Run; trust the developer profile in Settings › General › VPN & Device Management; free provisioning expires after 7 days, rebuild to renew; data stays across rebuilds with the same bundle id and team.
- [ ] **Step 2: Smoke run** every screen on the iPhone 16 Pro simulator (light and dark), screenshot each into the plan workspace, fix anything broken in one batch.
- [ ] **Step 3: Run the full suite:** `cargo test --workspace`, `swift test --package-path apple/WaymarkKit`, WaymarkKit iOS tests, WaymarkPhone UI tests, Mac app build — Expected: all pass.
- [ ] **Step 4: Commit** `docs: run Waymark on your own iPhone`
