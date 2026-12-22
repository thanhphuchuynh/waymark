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
- Background time is limited to what iOS grants (`BGAppRefreshTask`: often a few times a day, about 30 s each).

## Approaches

1. **Native SwiftUI app sharing WaymarkKit (picked by the user).** WaymarkKit becomes multiplatform; the iPhone app has its own views and its own UIKit editor that reuses the styling rules. Cost: a second editor view and touch handling.
2. **The Tauri app built for iOS.** Fastest, but a web view, against the native goal. Rejected.
3. **One multiplatform app for Mac and iPhone.** Would push the AppKit Mac app onto a phone-first base. Rejected.

## Design

### Code layout

- `apple/WaymarkKit`: `platforms: [.macOS(.v15), .iOS(.v18)]`. `KeyCombo` and the AppKit parts of `Paste` move behind `#if os(macOS)` (or into the Mac app target). Everything else (Library, Browser, Sidebar, AgentReview, TextDiff, TextCommands, Formatting, MarkdownStyle, QuickCapture logic) is shared as is.
- Styling output: `MarkdownStyle` already produces runs; attribute building moves to a small per-platform theme (`NSFont/NSColor` on Mac, `UIFont/UIColor` on iOS).
- `apple/WaymarkPhone/`: the iOS app target (`app.waymark.ios`), sharing the XCFramework and WaymarkKit. Free Apple ID signing (personal team) set locally, not committed.
- Rust: `crates/ffi` builds for iOS. `build-core.sh` gains an iOS mode that builds `aarch64-apple-ios` and `aarch64-apple-ios-sim` with `IPHONEOS_DEPLOYMENT_TARGET=18.0` and passes each as its own `-library` to `-create-xcframework` (the macOS slice stays lipo'd as today).
- New runtime `Options`, defaulting to today's behaviour so the Mac and Tauri apps are unchanged: `agent_endpoint: bool` (off on iOS: no loopback server, no `app-endpoint.json`), `auto_sync: bool` (off on iOS: the app starts rounds), `device_name: Option<String>` (iOS passes one, since `hostname` isn't allowed there; the app asks for a name once, prefilled "iPhone"). `Session.open` takes them.
- New FFI `save_now()` that flushes pending edits without the shutdown work, called when the app goes to the background. (Edits are held in memory and saved every 500 ms today.)
- The iOS app passes its own data folder (Application Support), not `default_data_dir()`.
- `keyring` (apple-native) stores the sync key in the iOS Keychain. Its account is the folder path today; when the bookmark resolves to a different path, the app rewrites the sync config and Keychain entry for the new path.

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
- **Folder access through Swift on iOS.** The core's sync `Folder` (plain `std::fs` today) becomes a trait with two implementations: the existing `std::fs` one (Mac, Tauri; unchanged) and an iOS one implemented in Swift over UniFFI that does every read, write, list and delete through `NSFileCoordinator` inside the security-scoped access. Apple doesn't support uncoordinated writes into provider folders, and an uncoordinated read of a cloud-only file can block while the core holds its lock. The Swift implementation:
  - lists items whether downloaded or not (both the old `.name.icloud` placeholders and dataless files under their real names), so images and clean-up see the true contents;
  - starts downloads for what a round needs and returns "not available yet" instead of blocking; the core treats that like a missing file (checked: a missing or partial change file is never imported, the round stops without advancing).
- Rounds are started by the app: on launch and on returning to the foreground, every 30 s while in the foreground, 5 s after an edit pause, on Sync Now, and from a `BGAppRefreshTask` when iOS allows (often only a few times a day, about 30 s each; not relied on). Going to the background calls `save_now()` and runs one round if time allows.
- A stale bookmark shows "Sync folder not found · Choose Again".

### Signing and install (personal use)

- README section "Run on your own iPhone": turn on Developer Mode on the phone, open the Xcode project, pick your personal team and a bundle id of your own (`app.waymark.ios` may be taken across accounts; the id is a local setting), connect the phone, build, trust the developer profile in Settings. Free provisioning expires after 7 days; rebuild to renew. Data stays in the app's container across rebuilds (same bundle id and team).

## Calls made after the builder check

- Sync folder access on iOS goes through a Swift implementation of a new core `Folder` trait using `NSFileCoordinator`; the Mac and Tauri apps keep the plain file version.
- New runtime options (agent endpoint, auto sync, device name), all defaulting to today's behaviour; the iOS app starts sync rounds itself.
- A `save_now()` call for going to the background.
- The Keychain entry and sync config follow the folder if its path changes.
- The iOS build adds separate device and simulator slices to the XCFramework.

## Left to the builder

Exact view structure, which TextKit pieces are shared vs. copied, background task identifiers, test layout (WaymarkKit tests run on both platforms; the iOS editor gets unit tests for its fragment logic and a simulator smoke run), within the rules above.
