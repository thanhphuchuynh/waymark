# Waymark for Mac — design

Status: approved 2026-12-20
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Date: 2026-12-20
Mockups: https://claude.ai/artifact/QZThPjza898MaK3phnrQCj (boards MacMain, MacCapture, MacShare, MacStates)

## Why

Waymark ships today as one Tauri app (web view + CodeMirror) on a Rust core. On the Mac,
that app works but does not feel like a Mac app. The user wants a second client, written in
Swift, that **feels native like Bear and uses Mac-only features**. It sits **alongside** the
Tauri app on the same Rust core (`crates/core`, `waymark-core`); nothing about notes, sync,
encryption or agents is rewritten.

Success: a developer who uses Bear or Apple Notes opens Waymark for Mac and it behaves like
one of those apps (windows, menus, text editing, Spotlight), while keeping Waymark's
own strengths: plain Markdown, statuses, encrypted sync to a folder they own, and coding
agents that can read and edit notes.

## Goals

- A SwiftUI app (AppKit where SwiftUI falls short) for macOS, using the existing Rust core
  through generated bindings.
- Bear-style three columns: sidebar, note list, editor. Native window tabs and windows.
- An editor that **styles Markdown as you type**: headings large, bold bold, the `#`, `**`,
  `[[ ]]` marks faded but still real, editable text. No preview pane.
- Mac features in v1: Spotlight, quick capture (global ⌃⌥Space + menu bar icon), drag and
  drop. The Share extension waits for a signed build (§11).
- Agent edits are visible and reversible: who changed a note, which lines, Show changes,
  Undo agent edit.
- Every state in the MacStates board exists: first launch, locked vault, each sync status,
  empty notebook, no search results.
- Same vault folder as the Tauri app, so a user can switch apps and keep their notes.

## Non-goals (v1)

- Vim mode (needs rebuilding on the native text view; later).
- Widgets, Shortcuts app actions, Services menu, iOS/iPadOS (later; the core and the
  binding layer are written so iOS can reuse them).
- Split panes inside one window (window tabs and separate windows cover "two notes at once").
- Mac App Store distribution.
- The Share extension, until there is an Apple Developer account (user's decision,
  2026-12-20: unsigned for now).
- Any change to the sync format, encryption, or the MCP tool list.

## Anti-goals

- A Mac app that is the Tauri UI in Swift clothing (tree sidebar, Orca-style panes). The
  point is Bear-like native.
- Hiding Markdown. The file stays plain Markdown; nothing is stored as rich text.
- Losing a single keystroke: to a crash, a quit, a dismissed quick capture, or an agent.
- Two sources of truth for app logic. Sync, export and agent-serving rules live in Rust once
  and both clients call them.

## Approaches considered

1. **SwiftUI/AppKit in Swift + Rust core through UniFFI** — chosen by the user. Native
   controls for free, the most examples to learn from (1Password, Mozilla use it), and the
   binding layer is reusable for iOS.
2. AppKit driven directly from Rust (`objc2`). All Rust, but few examples, slow going, and
   no SwiftUI. Rejected.
3. Keep only the Tauri app and theme it to look like a Mac app. Cheapest, but it cannot get
   Spotlight, Share extensions, TextKit text behaviour or native window tabs. Rejected.

## Design

### 1. Repo layout

```
crates/core      waymark-core (unchanged except §3 and §4)
crates/runtime   NEW waymark-runtime: sync controller, export controller, agent endpoint
                 host, moved out of app/src-tauri so both apps share them
crates/ffi       NEW waymark-ffi: UniFFI surface over core + runtime (only crate Swift sees)
crates/mcp       unchanged
app/             Tauri app; its src-tauri now calls waymark-runtime instead of its own
                 sync.rs / export.rs
apple/           NEW Xcode project (generated from apple/project.yml with XcodeGen)
  Waymark/              the app target (SwiftUI)
  WaymarkKit/           Swift package: generated bindings + VaultStore + Markdown styler
  scripts/build-core.sh builds waymark-ffi for arm64+x86_64, makes
                        WaymarkCore.xcframework and the Swift bindings
```

My call: XcodeGen, so the project file is generated and reviewable; extensions need an Xcode
project, SwiftPM alone cannot build them.

### 2. Rust side

- **Move, don't copy:** `app/src-tauri/src/sync.rs` (SyncCtl, keychain use, status) and
  `export.rs` (ExportCtl, `export.json`) move into `crates/runtime` minus the `#[tauri::command]`
  wrappers. The Tauri app keeps thin command wrappers. Its existing tests must still pass.
- **`waymark-ffi`** exposes, as UniFFI objects and records:
  - `Session::open(data_dir) -> Session`: takes the vault lock (waits 5 s like today, then
    fails with `VaultInUse`), opens the vault, starts the agent endpoint and the sync loop.
  - Notes: list/search/create/read/`apply_edit(id, changes, base_version)` (UTF-16 offsets,
    which NSTextView uses natively)/set title/update meta/trash/restore.
  - Notebooks, tags, statuses, images (`add_image`, `image`), export, sync status/setup/
    unlock/now/disconnect/devices/forget, agent history (§4).
  - A callback interface `SessionListener` with `note_changed(id, source)`,
    `notes_changed()`, `sync_status_changed(status)`, `unreadable_changed()`. Source is
    `local | sync | agent`.
  - Errors map to one Swift `WaymarkError` enum with a user-facing message per case.
- Threading: `Session` is `Send + Sync` (internal `Mutex<Vault>`). Swift never calls it on
  the main thread.

### 3. Data folder and sharing with the Tauri app

- Same vault folder: `waymark_core::agent::default_data_dir()`
  (`~/Library/Application Support/app.waymark.desktop/vault`). `WAYMARK_DATA_DIR` and a
  `--data-dir` launch argument override it, and turn the Keychain off, exactly as Tauri does.
- Same lock: only one of the two apps (or `waymark-mcp`) writes at a time. If the Tauri app
  has the vault, the Mac app shows "Waymark is open in another app" with Retry.
- Sync key storage: each app keeps its own Keychain item (Keychain items belong to the app
  that made them, and the Tauri app is unsigned). Switching apps asks for the passphrase or
  recovery key once, then remembers it. My call; sharing one item would need both apps
  signed by the same team.
- The main app is **not sandboxed** (Developer ID, not App Store). It needs direct access to
  the vault folder, the lock `waymark-mcp` also uses, and a loopback port for the agent
  endpoint. My call. (The deferred Share extension would be sandboxed.)
- Settings are per app, per Mac: the Mac app uses `UserDefaults` (native, per computer). My
  call; the Tauri `settings.json` plan is unaffected.

### 4. Agent edits: who, what, undo (core change)

Today the core only records `agent: bool` on a note. v1 needs:

- **Who:** `waymark-mcp` passes the MCP client's `clientInfo.name` (e.g. "Claude Code") with
  each tool call; when the app serves the call, it uses that name. Unknown → "An agent".
- **What:** before applying an agent's change, the core stores an **agent edit record** for
  the note in the note's Loro doc: `{agent, at, before: version, after: version}`. Records
  sync with the note. Keep the last 20 per note.
- **Where:** in `waymark-core`'s tool layer, so the record is written the same way whether
  the app serves the call or `waymark-mcp` opened the vault itself (app not running).
- **Sync format:** this adds a container to the note doc. Older clients load and ignore it,
  so it does not count as a sync format change (that rule means the file layout and
  encryption). My call.
- **Show changes:** a line diff between `before` and the current text, limited to lines the
  agent touched (lines changed between `before` and `after`).
- **Undo agent edit:** if nobody edited the note since `after`, revert to `before`. If there
  were later edits, apply the inverse of the agent's change only (Loro diff `before→after`,
  inverted, applied on top); lines the user changed since then are left alone. If the inverse
  can't apply cleanly, the button is disabled with "You've edited these lines since; undo
  them by hand." Undo itself is a normal local edit (so ⌘Z redoes it).
- **Keep:** clears the agent marker for that record (the existing `agent` flag becomes
  "has an unreviewed agent record").
- **When the marker clears:** only on Keep or Undo agent edit, no longer on the user's next
  keystroke. Typing in the note must not silently accept an agent's change. Line tints are
  dropped for lines the user has rewritten since. The Tauri app's amber dot follows the same
  flag; its tests change to match. My call.
- The Tauri app gets the same data for free; its UI can show it later (not in this scope).

### 5. App structure (Swift)

- `@main WaymarkApp` with: a `WindowGroup` (main window, native tabs via ⌘T), a `Settings`
  scene, a `MenuBarExtra` (menu bar icon), and an `NSPanel` for quick capture.
- `VaultStore` (an `actor`) wraps `Session`; an `@Observable @MainActor` `Library` model holds
  sidebar, list and selection state for the UI and refreshes from `SessionListener` events.
- Minimum macOS: **15**. On macOS 26+ the system's Liquid Glass look applies automatically;
  no custom glass. My call.

### 6. Main window (board MacMain)

- `NavigationSplitView`, three columns, standard sidebar toggle (⌃⌘S).
- **Sidebar:** Library (Inbox, Edited by agents), Notebooks (nested, disclosure arrows,
  drag to move, rename, delete → notes go to Trash), Statuses (Active blue, On hold purple,
  Completed green, Dropped grey), Tags, Trash. Icons grey; amber only for the agent item.
  Bottom: sync status line (§8).
- **Note list:** title, two-line snippet, date, tags, "Agent" label for unreviewed agent
  edits. Sort menu: date edited (default), date created, title. Search field searches the
  selected sidebar item; the no-results state offers "Search all notebooks". Query syntax is
  the core's (`tag:` `status:` `book:`). Dates: relative today, weekday this week, else date.
- **Toolbar:** status pop-up button, the note's tags with "+ tag", Share (the system share menu, sending a note out), Note info, More.
- **Amber** (the accent) is reserved for agent marks and the selected list row. Statuses and
  icons never use it.
- Light and dark follow the system. Accent colour is a setting (same four as the mockup).

### 7. Editor (the hard part)

- `NSTextView` on TextKit 2, wrapped for SwiftUI. Body font system 15 pt / 1.65 line height,
  max line width 640 pt (setting: narrow / wide / full). Code in SF Mono.
- **Styling as you type:** parse the note with `swift-markdown` (Apple's cmark-gfm wrapper;
  my call) after each edit, debounced to one parse per run loop turn, and apply attributes by
  source range: headings H1–H6 sizes, bold, italic, strikethrough, inline code, code blocks
  (monospace, background, language label, Copy button), block quotes, lists, links,
  `[[wiki links]]` (link colour, brackets faded, click opens the note, ⌘-click new tab).
  Markdown marks are drawn in a faded colour, never hidden.
- **Checkboxes:** `- [ ]` / `- [x]` draw as a clickable box; clicking edits the text.
- **Images:** `wm-img://<hash>` references render inline as attachments, sized to fit; the
  Markdown text shows when the cursor is on that line. Paste or drop an image → `add_image`
  → insert the reference.
- **Tab / Shift-Tab** indent and outdent list items; `[[` opens note-title completion.
- **Saving:** every edit becomes `apply_edit` with UTF-16 ranges from
  `textStorage` changes. The core already batches writes; additionally flush on window
  close, app deactivate and quit (no keystroke lost). Remote changes (sync, agent) arrive via
  `note_changed`; the editor applies them as a diff preserving selection and undo stack; a
  remote change never clears the user's undo history.
- System text features come free and must keep working: spell check, Writing Tools,
  dictation, Look Up, Find (⌘F) and Find & Replace.
- Agent line under the title (MacMain): "<Agent> changed N lines · time · Show changes ·
  Undo agent edit"; changed lines get a faint accent tint and a margin dot until Keep.
  "Show changes" opens the review sheet (MacStates, panel 6).

### 8. States (board MacStates)

- **First launch** (no vault yet): Start writing / Join a synced vault… / import line.
  Import is a link to the existing Markdown import if present; otherwise hidden (v1 builds
  no new importers).
- **Vault in use** by another app: message + Retry.
- **Locked** (sync key not in Keychain): passphrase field, wrong-passphrase error text,
  "Use recovery key instead", "Remember on this Mac (Keychain)" on by default.
- **Sync status line:** Synced <time> · <folder>; Syncing N changes…; Offline (edits kept);
  Sync folder not found + Locate…; N change files couldn't be read + Details. Copy as in the
  board.
- **Unreadable notes** (core's `unreadable()`): a banner in the note list, as in Tauri.
- **Empty notebook**, **no search results**: as in the board.

### 9. Quick capture (board MacCapture)

- Global hotkey ⌃⌥Space (changeable in Settings), registered with Carbon
  `RegisterEventHotKey`, which needs no Accessibility permission.
- A floating `NSPanel` over any app: title, body (same editor, smaller), notebook picker
  (default Inbox, remembers last), tag chips. ⌘↩ saves and closes.
- **Esc hides the panel and keeps the draft**; reopening restores it. Discard button / ⌘⌫
  throws it away. A draft survives app quit (kept in `UserDefaults` until saved or discarded).
- Menu bar icon (`MenuBarExtra`): New quick note, 3 recent notes, Open Waymark, Sync now,
  Settings…, Quit. Setting to hide the icon.

### 10. Spotlight (board MacShare, left)

- Index each note with Core Spotlight (`CSSearchableItem`): title, first 300 characters of
  text, notebook, tags, dates. Re-index on change; delete on trash. Opening a result opens
  the note.
- **Privacy:** Spotlight's index is on this Mac only but is not encrypted by Waymark.
  Setting: "Show notes in Spotlight": On (title and preview) / Titles only / Off. Default On.
  My call; it says so next to the switch.

### 11. Share extension (board MacShare, right) — deferred

**Not in v1.** App extensions and App Groups need a signed app with an Apple Team ID, and the
user chose to ship unsigned for now. Keep the mockup and this section as the plan for when
the account exists. No `WaymarkShare` target, no App Group, no inbox import in v1.

- `WaymarkShare` accepts URLs, plain text and images. Sheet: title (page title), quote
  (selected text), link, notebook (default Inbox), tag chips, Cancel / Save.
- An extension is sandboxed and cannot take the vault lock. It writes the shared item as a
  JSON file (images alongside) into the App Group container's `inbox/` folder and posts a
  Darwin notification. The app imports and deletes these files when notified, at launch,
  and every time it becomes active. Import creates a normal note. Nothing is lost if the app
  isn't running.

### 12. Drag and drop

- Image onto a note → stored encrypted, inserted at the drop point.
- `.md` / `.txt` file onto the note list → new note in that notebook (title from first
  heading or filename).
- Text or link onto a note → inserted at the drop point.
- Note from the list onto a sidebar notebook → move; onto a status → set status; onto
  Trash → trash.

### 13. Menus and shortcuts

Standard App/File/Edit/Format/View/Window/Help menus. File: New Note ⌘N, New Window ⇧⌘N,
New Tab ⌘T, Quick Note ⌃⌥Space, Import…, Export…, Close ⌘W. Format: Heading 1–3 ⌘1–⌘3,
Bold ⌘B, Italic ⌘I, Code ⌘E, Link ⌘K, Checkbox ⇧⌘L. View: sidebar ⌃⌘S, sort. Note: Status
submenu, Move to Notebook…, Pin, Show Changes. Help: Markdown & shortcuts (a built-in help
note), Connect an agent.

### 14. Settings (native Settings window)

General (accent, menu bar icon, quick capture shortcut), Editor (font size, line width,
spell check), Sync (the same flows as Tauri: choose folder, passphrase, devices with Forget,
stop syncing), Agents (status of the agent endpoint, the `claude mcp add` command with Copy),
Spotlight (§10), Export (folder, keep up to date).

### 15. Building, testing, shipping

- `apple/scripts/build-core.sh` runs as an Xcode pre-build phase; CI runs it on the macOS
  runner, then `xcodebuild test`.
- Tests: Rust tests for runtime and ffi (move the existing Tauri sync/export tests with the
  code); Swift Testing for `Library`, the Markdown styler (input text → attribute runs), the
  edit-to-`TextChange` mapping (emoji, CRLF, IME composition); one
  UI test that types, quits, relaunches and reads the note back.
- **Distribution: unsigned for now** (user's decision, 2026-12-20). The app is ad-hoc signed
  (`codesign -s -`), installed through the Homebrew cask, which avoids most of the Gatekeeper
  warning. Known cost: an ad-hoc signature changes with every build, so macOS may ask once
  per update before the app can read its Keychain item. The README says so. When an account
  exists: Developer ID signing, notarisation, then §11.
- The release is a DMG plus a Homebrew cask. The bundle id is `app.waymark.mac`.
  The Tauri app keeps shipping for Windows and Linux. Its macOS build stays buildable for
  contributors but is not released. My call. Changing `release.yml`, the Homebrew cask and
  the updater feed to match is part of this work.

## Constraints

- Only one writer per vault: the existing `vault.lock`.
- UTF-16 offsets end to end; never convert through Swift `String.Index` without a test.
- No new sync format, no new encryption, no new MCP tools.
- Keychain is never touched in tests (`WAYMARK_DATA_DIR` turns it off, as today).
- Open source, MIT/Apache like the rest; no closed dependencies.

## Left to the builder

- Exact UniFFI types, error case names, file names inside `apple/`.
- Debounce and parsing details of the styler, as long as typing stays smooth at 10,000-word
  notes.
- How the review sheet draws its diff.
- Icon rendering sizes (use the stacked-stones icon B).
