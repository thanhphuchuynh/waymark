# Waymark for iPhone: design

Status: draft, awaiting approval
Mockup: Waymark mockup canvas, board iOSApp ("Waymark for iPhone" row), approved 2026-12-22.

## Intent and why

The user wants their Waymark notes on their own iPhone, with full editing like the Mac app, syncing with their Macs through the same folder. First version is for the user only: installed from Xcode with a free Apple ID (the app stops launching after 7 days and is rebuilt), no App Store, no developer account. Built so a public version later is a signing change, not a rewrite.

## Goals

1. A native SwiftUI iPhone app sharing the Rust core and the WaymarkKit Swift package with the Mac app.
2. Library → note list → note navigation (mockup screens 1–2), search, notebooks, statuses, tags, Trash.
3. The styled Markdown editor (headings, bold, faded marks, checkboxes, `[[links]]` with completion, code, images), with a formatting bar above the keyboard (heading, bold, italic, list, checkbox, `[[`, code, indent, hide keyboard).
4. Agent edits that arrive by sync show the agent bar; Review opens the Keep / Undo agent edit screen.
5. Sync through a folder chosen in the Files app (iCloud Drive, or any Files provider), unlocking with the passphrase or recovery key, passphrase kept in the iPhone Keychain.
6. Features from the approved designs (backlinks, version history, templates, tables, rename links) come to iPhone when they're built, through the shared core and WaymarkKit.

## Non-goals

- iPad layout, Mac Catalyst, Apple Watch.
- App extensions: Share sheet, widgets, quick capture from other apps, Shortcuts (each needs a separate signed extension; free accounts allow few).
- Agents / MCP on the phone (Claude Code doesn't run there); Vim mode; importers.
- TestFlight or App Store distribution (needs the developer account).

## Anti-goals

- The Mac app must not get worse: sharing code can't pull iOS compromises into it.
- Never lose text when iOS suspends or kills the app: every edit is saved as today (per keystroke), and the app saves on going to the background.
- Sync must never corrupt the vault if iCloud hasn't downloaded a file yet.

## Constraints

- iOS 18+, Swift 6, SwiftUI with UIKit where needed (the editor). Built with the existing XcodeGen project (a second target) and `apple/scripts/build-core.sh`, extended to build `aarch64-apple-ios` and `aarch64-apple-ios-sim` into the same XCFramework.
- WaymarkKit is macOS-only today (`platforms: [.macOS(.v15)]`); only `KeyCombo.swift` and `Paste.swift` use AppKit. The Mac editor (`MarkdownTextView`, `MarkdownFragment`, `StyledEditor`) is AppKit and lives in the app target.
- The core opens the vault with a lock and starts the loopback agent endpoint; both exist on iOS, but the endpoint must be off there.
- On iOS, an app can only read a folder outside its sandbox through a security-scoped bookmark from the document picker, and iCloud Drive may keep files as not-yet-downloaded placeholders.
- Background time is limited to what iOS grants (`BGAppRefreshTask`, a few times an hour at best).

## Approaches

1. **Native SwiftUI app sharing WaymarkKit (picked by the user).** WaymarkKit becomes multiplatform; the iPhone app has its own views and its own UIKit editor that reuses the styling rules. Cost: a second editor view and touch handling.
2. **The Tauri app built for iOS.** Fastest, but a web view, against the native goal. Rejected.
3. **One multiplatform app for Mac and iPhone.** Would push the AppKit Mac app onto a phone-first base. Rejected.

## Design

### Code layout

- `apple/WaymarkKit`: `platforms: [.macOS(.v15), .iOS(.v18)]`. `KeyCombo` and the AppKit parts of `Paste` move behind `#if os(macOS)` (or into the Mac app target). Everything else (Library, Browser, Sidebar, AgentReview, TextDiff, TextCommands, Formatting, MarkdownStyle, QuickCapture logic) is shared as is.
- Styling output: `MarkdownStyle` already produces runs; attribute building moves to a small per-platform theme (`NSFont/NSColor` on Mac, `UIFont/UIColor` on iOS).
- `apple/WaymarkPhone/`: the iOS app target (`app.waymark.ios`), sharing the XCFramework and WaymarkKit. Free Apple ID signing (personal team) set locally, not committed.
- Rust: `crates/ffi` builds for iOS unchanged; `VaultStore.open` passes "no agent endpoint" on iOS. `keyring` (apple-native) stores the sync key in the iOS Keychain.

### Editor (iOS)

- `UITextView` with TextKit 2, the same layout-fragment approach as the Mac (`MarkdownFragment` ported to UIKit: checkboxes, agent tints, images below their paragraph, code block backgrounds).
- Same edit path as the Mac (`apply_edit_at` with base versions, outside-change reload banner, agent review).
- Formatting bar: an `inputAccessoryView` with the buttons from the mockup, calling the shared `TextCommands`/`Formatting`. Tap a checkbox to tick it. `[[` shows note-title suggestions in a bar above the formatting bar.
- Hardware keyboard: the Mac's ⌘B, ⌘I, ⌘K, ⌘1–3, ⌘N, ⌘F work through `UIKeyCommand`.
- Images: paste and the photo picker (PhotosPicker) add images through the core image store.

### Screens

- Library (sidebar items as grouped lists), note list (title, two lines, date, agent mark; swipe to trash, pin), note (title field, status menu, tags in the More menu, info sheet with dates and backlinks/history when built), Search (Library search field; scoped search inside a notebook), Settings (Sync, Editor: font size, spell check; About).
- First launch: "Start writing" (new local vault) or "Join a synced vault" (choose folder → passphrase or recovery key).
- States from the Mac design apply (empty notebook, no results, sync folder missing).

### Sync on iOS

- Folder chosen with `UIDocumentPickerViewController` (folder mode); a security-scoped bookmark is saved and resolved at launch; access is started around each sync round.
- Before each round the app asks the file provider to download the folder's files (`NSFileCoordinator` reads / `startDownloadingUbiquitousItem`) and waits for them; files still not downloaded are skipped this round and tried next time (the core already tolerates missing files from other devices; the plan must confirm it never treats a placeholder as an empty change file).
- When: on launch and on returning to the foreground, every 30 s while in the foreground, on Sync Now, and a `BGAppRefreshTask` when iOS allows. Going to the background flushes the current note and runs one round if time allows.

### Signing and install (personal use)

- README section "Run on your own iPhone": open the Xcode project, pick your personal team, connect the phone, build. Free provisioning expires after 7 days; rebuild to renew. Data stays in the app's container across rebuilds (same bundle id and team).

## Left to the builder

Exact view structure, which TextKit pieces are shared vs. copied, background task identifiers, test layout (WaymarkKit tests run on both platforms; the iOS editor gets unit tests for its fragment logic and a simulator smoke run), within the rules above.
