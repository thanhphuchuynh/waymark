# Waymark for Mac — Plan 4: quick capture, menu bar, Spotlight, drag and drop, release

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the Mac-only features (quick capture with a global shortcut, a menu bar icon, Spotlight, drag and drop, File › Import…) and ship the Mac app as the macOS release: an ad-hoc-signed DMG plus a Homebrew cask.

**Architecture:** Each feature's logic lives in WaymarkKit and is tested there: the quick-capture draft, the shortcut model, the Spotlight sync, file import and note moves. The app target adds the thin AppKit/SwiftUI pieces that can't be unit-tested: a Carbon hot key, an `NSPanel`, a `MenuBarExtra`, Core Spotlight calls, drop targets. A package script builds the DMG locally and in the release workflow.

**Tech Stack:** Swift 6, SwiftUI + AppKit, Carbon (`RegisterEventHotKey`), Core Spotlight, Swift Testing, XcodeGen, `hdiutil`, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-20-mac-app-design.md` (§9 quick capture, §10 Spotlight, §12 drag and drop, §13 File › Import…, §14 Settings, §15 shipping). Mockups: boards MacCapture and MacShare (left).

## Global Constraints

- macOS 15 minimum; Swift 6; no warnings in the app target; no new package dependencies.
- Quick capture: default shortcut **⌃⌥Space**, changeable in Settings; Carbon `RegisterEventHotKey` (no Accessibility permission). **Esc hides the panel and keeps the draft**; Discard / ⌘⌫ throws it away; ⌘↩ saves and closes. The draft survives quit (kept in `UserDefaults` until saved or discarded). Notebook defaults to Inbox and remembers the last one.
- Menu bar icon items, in order: New Quick Note, the 3 most recent notes, Open Waymark, Sync Now, Settings…, Quit Waymark. A setting hides the icon.
- Spotlight setting copy: **"Show notes in Spotlight"**: On (title and preview) / Titles only / Off; default On. Next to it: **"Spotlight's index stays on this Mac but isn't encrypted by Waymark."** Preview = first 300 characters of text.
- Tests never touch the user's real vault or the Keychain (`openLibrary(tempVault())`); tests use their own `UserDefaults(suiteName:)`, never `.standard`.
- Release: ad-hoc signed (`codesign -s -`), DMG + Homebrew cask, bundle id `app.waymark.mac`. The Tauri app keeps shipping for Windows and Linux only; its macOS build stays buildable but isn't released.
- Commits end with the session's `Co-Authored-By` / `Claude-Session` lines.

## Review Focus

1. **Saving quick capture when the vault isn't open** (another app holds it, or it's still opening): the save fails with a message and the draft stays (Task 1 test).
2. **The remembered notebook was deleted** since the last capture: the note goes to Inbox instead of failing (Task 1 test).
3. **The chosen shortcut is already taken** by another app: registration fails and Settings says so, keeping the old shortcut (Task 2 behaviour; `KeyCombo` round-trips in Task 1).
4. **Spotlight switched to Titles only or Off**: previews leave the index, or everything does (Task 3 tests).
5. **Importing a file that isn't UTF-8 text**, or dropping an unknown string on the sidebar: nothing is created or moved, and the import says why (Task 4 tests).

---

### Task 1: Quick capture draft, shortcut and recent notes (WaymarkKit)

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/QuickCapture.swift`
- Create: `apple/WaymarkKit/Sources/WaymarkKit/KeyCombo.swift`
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/Library.swift` (`recentNotes`, `openRequest`)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/QuickCaptureTests.swift`

**Interfaces:**
- Produces:

```swift
@Observable @MainActor public final class QuickCapture {
    public init(defaults: UserDefaults = .standard)
    public var title: String      // each change is written to defaults ("quickDraft", JSON of title/body/tags)
    public var body: String
    public var tags: [String]
    public var notebookId: String? // remembered in defaults ("quickNotebook"); nil = Inbox
    public var isEmpty: Bool { get }   // title, body and tags all empty after trimming
    /// Creates the note (notebook, title, body, tags), clears the draft, returns the new id.
    /// nil for an empty draft. Throws (and keeps the draft) when the vault can't take it.
    public func save(to library: Library) async throws -> String?
    public func discard()
}
public struct KeyCombo: Codable, Equatable, Sendable {
    public var keyCode: UInt32          // Carbon virtual key code (kVK_Space = 49)
    public var modifiers: UInt          // NSEvent.ModifierFlags raw value (device-independent bits only)
    public static let quickCaptureDefault: KeyCombo   // ⌃⌥Space
    public var display: String { get }  // "⌃⌥Space", modifiers in ⌃⌥⇧⌘ order
    public var carbonModifiers: UInt32 { get }        // controlKey | optionKey | shiftKey | cmdKey
    public static func load(_ d: UserDefaults) -> KeyCombo     // key "quickCaptureKey"; default if absent
    public func save(_ d: UserDefaults)
}
extension Library {
    public func recentNotes(_ n: Int) -> [NoteSummary]   // untrashed, newest updated_at first
    public var openRequest: String? { get set }          // a note the menu bar / Spotlight asks a window to open
}
```

Save algorithm: `createNote(notebookId:)` with the remembered notebook only if it still exists in `library.notebooks` (else nil = Inbox); then `setTitle`, `applyEdit(from: 0, to: 0, insert: body)`, `setTags`; then `library.markStarted()`, `library.refresh()`, and only then clear the draft. Any throw before that leaves the draft untouched.

- [ ] **Step 1: Write the failing tests**

```swift
import Foundation
import Testing
@testable import WaymarkKit

func suite() -> UserDefaults { UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")! }

@MainActor @Test func draftSurvivesARelaunch() {
    let d = suite()
    let q = QuickCapture(defaults: d)
    q.title = "Idea"; q.body = "call Dana"; q.tags = ["inbox"]
    let again = QuickCapture(defaults: d)
    #expect(again.title == "Idea" && again.body == "call Dana" && again.tags == ["inbox"])
}

@MainActor @Test func savingCreatesTheNoteAndClearsTheDraft() async throws {
    let d = suite(); let lib = await openLibrary()
    let book = try await lib.run { try $0.createNotebook(name: "Work", parent: nil) }
    await lib.refresh()
    let q = QuickCapture(defaults: d)
    q.title = "Idea"; q.body = "👋 body"; q.tags = ["a"]; q.notebookId = book
    let id = try #require(try await q.save(to: lib))
    let n = try await lib.run { try $0.note(id: id) }
    #expect(n.meta.title == "Idea" && n.body == "👋 body" && n.meta.tags == ["a"] && n.meta.notebookId == book)
    #expect(q.isEmpty && QuickCapture(defaults: d).isEmpty)
    #expect(QuickCapture(defaults: d).notebookId == book)   // remembered
}

@MainActor @Test func anEmptyDraftSavesNothing() async throws {
    let lib = await openLibrary()
    #expect(try await QuickCapture(defaults: suite()).save(to: lib) == nil)
    #expect(lib.allNotes.isEmpty)
}

@MainActor @Test func aDeletedNotebookFallsBackToInbox() async throws {
    let lib = await openLibrary()
    let q = QuickCapture(defaults: suite())
    q.body = "x"; q.notebookId = "gone"
    let id = try #require(try await q.save(to: lib))
    #expect(try await lib.run { try $0.note(id: id) }.meta.notebookId == nil)
}

@MainActor @Test func aVaultThatIsNotOpenKeepsTheDraft() async {
    let q = QuickCapture(defaults: suite())
    q.body = "keep me"
    await #expect(throws: (any Error).self) { try await q.save(to: Library(defaults: suite())) }
    #expect(q.body == "keep me")
}

@MainActor @Test func discardThrowsTheDraftAway() {
    let d = suite(); let q = QuickCapture(defaults: d)
    q.body = "x"; q.discard()
    #expect(QuickCapture(defaults: d).isEmpty)
}

@Test func shortcutDisplayAndStorage() {
    #expect(KeyCombo.quickCaptureDefault.display == "⌃⌥Space")
    let d = suite()
    #expect(KeyCombo.load(d) == .quickCaptureDefault)
    let k = KeyCombo(keyCode: 40, modifiers: NSEvent.ModifierFlags([.command, .shift]).rawValue) // ⇧⌘K
    k.save(d)
    #expect(KeyCombo.load(d) == k && k.display == "⇧⌘K")
}

@MainActor @Test func recentNotesAreTheNewestThree() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    for t in ["a", "b", "c", "d"] { await b.createNote(); await b.setTitle(t); try await Task.sleep(for: .milliseconds(5)) }
    await lib.refresh()
    #expect(lib.recentNotes(3).map(\.meta.title) == ["d", "c", "b"])
}
```

(`import AppKit` in this test file for `NSEvent`.) `KeyCombo.display` maps key codes with a small table (Space, Return, letters A–Z, digits 0–9); others show `"Key \(code)"`.

- [ ] **Step 2: Run, watch them fail** — `swift test --package-path apple/WaymarkKit --filter QuickCaptureTests 2>&1 | grep -E "error:" | head -3`. Expected: `cannot find 'QuickCapture' in scope`.
- [ ] **Step 3: Implement** the two files and the `Library` additions.
- [ ] **Step 4: Run the whole Swift suite** — `swift test --package-path apple/WaymarkKit 2>&1 | grep "Test run with"`. Expected: all pass.
- [ ] **Step 5: Commit** — `feat(mac): quick capture draft, shortcut model and recent notes`

---

### Task 2: Quick capture panel, global shortcut, menu bar icon

**Files:**
- Create: `apple/Waymark/Capture/HotKey.swift` (Carbon registration)
- Create: `apple/Waymark/Capture/QuickCapturePanel.swift` (`NSPanel` + SwiftUI `QuickCaptureView`)
- Create: `apple/Waymark/Capture/MenuBarMenu.swift`
- Create: `apple/Waymark/Settings/ShortcutRecorder.swift`
- Modify: `apple/Waymark/Editor/StyledEditor.swift` (an `onText` callback so it can edit text that isn't a note yet)
- Modify: `apple/Waymark/WaymarkApp.swift` (`MenuBarExtra`, hot key at launch), `RootView.swift` (honour `library.openRequest`), `Commands.swift` (File › Quick Note), `Settings/SettingsView.swift` (General: menu bar icon, shortcut)

**Interfaces:**
- Consumes: `QuickCapture`, `KeyCombo`, `Library.recentNotes`, `Library.openRequest` (Task 1); `StyledEditor`, `TagEditor`, `MoveMenu` patterns.
- Produces: `@MainActor final class HotKey { init(); func register(_ k: KeyCombo, action: @escaping @MainActor () -> Void) -> Bool; func unregister() }`; `@MainActor enum QuickCaptureWindow { static func toggle() }` (one shared panel and one shared `QuickCapture`).

What to build:
- **HotKey:** `InstallEventHandler` on the application event target for `kEventHotKeyPressed`, `RegisterEventHotKey(k.keyCode, k.carbonModifiers, …)`. `register` returns `false` when the OS refuses (shortcut taken); the old one stays registered in that case.
- **Panel:** `NSPanel` with `[.titled, .closable, .fullSizeContentView, .nonactivatingPanel]`, `isFloatingPanel = true`, `level = .floating`, `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`, `hidesOnDeactivate = false`, centred on the screen with the mouse, 520 × 360. Subclass `canBecomeKey = true`; `cancelOperation(_:)` (Esc) only hides. Showing it activates nothing else: the frontmost app stays frontmost behind it.
- **QuickCaptureView** (MacCapture board): header "Quick note"; title field (focused on open); body = `StyledEditor` in `onText` mode at 13 pt; a row with the notebook `Picker` (Inbox + `flatNotebooks`), tag chips with "+ tag"; footer: `Esc keeps the draft` hint, **Discard** (⌘⌫), **Save** (⌘↩, default). Save failure shows the error under the footer and keeps the panel open.
- **StyledEditor `onText`:** a new optional `onText: ((String) -> Void)?`; editable when `browser != nil || onText != nil`; `textDidChange` calls it. No other behaviour changes.
- **MenuBarExtra** (`"Waymark"`, the app icon as a template SF Symbol `square.stack.3d.up.fill`), `isInserted` bound to `@AppStorage("showMenuBarIcon")` (default true). Items in the Global Constraints order; a recent note sets `library.openRequest = id`, opens the main window (`openWindow(id: "main")` if none) and activates the app; Sync Now calls `library.syncNow()` (disabled when sync isn't set up).
- **RootView/MainView:** on `library.openRequest` change, select that note (switching the sidebar to All Notes if it isn't visible) and clear the request.
- **File › Quick Note** with the current shortcut shown in its title (`"Quick Note (⌃⌥Space)"`, no menu key equivalent — Carbon owns the key).
- **Settings › General:** "Show Waymark in the menu bar" toggle; "Quick note shortcut" with a `ShortcutRecorder` (click, press keys; requires at least one of ⌃⌥⌘; Esc cancels). If `HotKey.register` returns false: `"That shortcut is in use by another app."` and the old one is kept.

- [ ] **Step 1: Build** — `cd apple && xcodegen generate -q && cd .. && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -derivedDataPath apple/build/dd build -quiet 2>&1 | grep -E "error|warning: " | grep -v AppIntents`. Expected: no output.
- [ ] **Step 2: Swift suite** — Expected: all pass.
- [ ] **Step 3: Commit** — `feat(mac): quick capture panel, global shortcut and menu bar icon`

---

### Task 3: Spotlight

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Spotlight.swift`
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/Library.swift` (an `onRefresh` hook)
- Create: `apple/Waymark/Settings/SpotlightPane.swift`; Modify `SettingsView.swift` (new tab `spotlight`), `WaymarkApp.swift` (start the indexer; `onContinueUserActivity(CSSearchableItemActionType)` → `library.openRequest`)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/SpotlightTests.swift`

**Interfaces:**
- Produces:

```swift
public enum SpotlightMode: String, CaseIterable, Sendable { case on, titlesOnly, off }   // defaults key "spotlight", default .on
public struct SpotlightEntry: Equatable, Sendable {  // what goes into a CSSearchableItem
    public let id: String, title: String, preview: String?, notebook: String?, tags: [String], created: Date, modified: Date
}
public protocol SpotlightIndex: AnyObject { func index(_ entries: [SpotlightEntry]) async; func delete(_ ids: [String]) async; func deleteAll() async }
public final class CoreSpotlightIndex: SpotlightIndex   // CSSearchableIndex.default(), domain "notes", item id = note id
@MainActor public final class SpotlightSync {
    public init(library: Library, index: SpotlightIndex, defaults: UserDefaults = .standard)
    /// Brings the index in line with the library: new or changed notes (by updated_at) are
    /// (re)indexed, trashed or deleted ones removed; a mode change re-indexes everything.
    public func sync() async
}
```

Preview = the note body's first 300 characters (`String.prefix(300)` on the body from `session.note(id:)`, fetched only for notes that changed), `nil` in `.titlesOnly`. `.off` → `deleteAll()` once, then nothing. `SpotlightSync` remembers what it indexed (`[id: updatedAt]`) in memory; on first `sync()` after launch it re-indexes everything (cheap at 10,000 notes as one batch call).

- [ ] **Step 1: Write the failing tests** with a recording fake:

```swift
final class FakeIndex: SpotlightIndex, @unchecked Sendable {
    var items: [String: SpotlightEntry] = [:]
    func index(_ e: [SpotlightEntry]) async { for x in e { items[x.id] = x } }
    func delete(_ ids: [String]) async { for i in ids { items[i] = nil } }
    func deleteAll() async { items = [:] }
}

@MainActor @Test func notesAreIndexedWithAPreview() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib); let idx = FakeIndex()
    await b.createNote(); await b.setTitle("Sync"); await b.edit(text: String(repeating: "x", count: 400))
    await lib.refresh()
    await SpotlightSync(library: lib, index: idx, defaults: suite()).sync()
    let e = try #require(idx.items[b.selectedNoteId!])
    #expect(e.title == "Sync" && e.preview?.count == 300)
}

@MainActor @Test func trashedNotesLeaveTheIndex() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib); let idx = FakeIndex()
    let s = SpotlightSync(library: lib, index: idx, defaults: suite())
    await b.createNote(); let id = b.selectedNoteId!; await lib.refresh(); await s.sync()
    await b.trash(); await s.sync()
    #expect(idx.items[id] == nil)
}

@MainActor @Test func titlesOnlyDropsPreviewsAndOffEmptiesTheIndex() async throws {
    let d = suite(); let lib = await openLibrary(); let b = Browser(library: lib); let idx = FakeIndex()
    let s = SpotlightSync(library: lib, index: idx, defaults: d)
    await b.createNote(); await b.edit(text: "secret"); await lib.refresh(); await s.sync()
    d.set(SpotlightMode.titlesOnly.rawValue, forKey: "spotlight"); await s.sync()
    #expect(idx.items.values.allSatisfy { $0.preview == nil })
    d.set(SpotlightMode.off.rawValue, forKey: "spotlight"); await s.sync()
    #expect(idx.items.isEmpty)
}
```

- [ ] **Step 2: Run, watch them fail.** Expected: `cannot find type 'SpotlightIndex'`.
- [ ] **Step 3: Implement** `Spotlight.swift`; `Library.onRefresh: (@MainActor () -> Void)?` called at the end of a successful `refresh()`; the app creates one `SpotlightSync(library:index: CoreSpotlightIndex())` and runs `sync()` from `onRefresh`, debounced 2 s, and when the setting changes. `CoreSpotlightIndex` maps an entry to `CSSearchableItemAttributeSet(contentType: .text)` (`title`, `contentDescription` = preview, `keywords` = tags, `containerTitle` = notebook, `contentCreationDate`, `contentModificationDate`).
- [ ] **Step 4: Settings › Spotlight** — a `Picker` "Show notes in Spotlight" with "On (title and preview)", "Titles only", "Off" and the privacy line from Global Constraints. Build (Task 2 Step 1 command), then the Swift suite. Expected: no build output; all pass.
- [ ] **Step 5: Commit** — `feat(mac): Spotlight indexing with a privacy setting`

---

### Task 4: Drag and drop and File › Import…

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Importing.swift`
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/Browser.swift` (`move(note:to:)`)
- Modify: `apple/Waymark/NoteListView.swift` (rows `.draggable`, list `.dropDestination` for files), `SidebarView.swift` (rows `.dropDestination` for note ids), `Commands.swift` (File › Import…)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/ImportTests.swift`

**Interfaces:**
- Produces:

```swift
public enum ImportError: Error, Equatable { case notText(String), tooLarge(String) }   // file name
/// "# First heading" → that heading; else the file name without extension.
public func importTitle(text: String, fileName: String) -> String
extension Browser {
    /// New notes from .md / .txt files, in the selected notebook (Inbox otherwise); returns their ids.
    /// A file that isn't UTF-8 or is over 10 MB is skipped and reported; the others still import.
    public func importFiles(_ urls: [URL]) async -> (ids: [String], errors: [ImportError])
    /// A note dropped on a sidebar item: a notebook (or Inbox = none) moves it, a status sets it, Trash trashes it.
    /// Unknown ids and other targets do nothing. Returns whether something changed.
    @discardableResult public func move(note id: String, to target: SidebarItem) async -> Bool
}
```

Text or links dropped on the editor are already inserted at the drop point by `NSTextView`; images were done in Plan 3. No code for those here.

- [ ] **Step 1: Write the failing tests**

```swift
@Test func titleFromHeadingOrFileName() {
    #expect(importTitle(text: "intro\n# Plan  \nbody", fileName: "x.md") == "Plan")
    #expect(importTitle(text: "no heading", fileName: "meeting notes.txt") == "meeting notes")
}

@MainActor @Test func filesImportIntoTheSelectedNotebook() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let book = try await lib.run { try $0.createNotebook(name: "Work", parent: nil) }
    await lib.refresh(); await b.select(.notebook(book))
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let good = dir.appending(path: "plan.md"); try "# Plan\n👋".write(to: good, atomically: true, encoding: .utf8)
    let bad = dir.appending(path: "blob.txt"); try Data([0xFF, 0xFE, 0x00, 0xC3]).write(to: bad)
    let r = await b.importFiles([good, bad])
    #expect(r.ids.count == 1 && r.errors == [.notText("blob.txt")])
    let n = try await lib.run { try $0.note(id: r.ids[0]) }
    #expect(n.meta.title == "Plan" && n.body == "# Plan\n👋" && n.meta.notebookId == book)
}

@MainActor @Test func droppingANoteOnSidebarItems() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let book = try await lib.run { try $0.createNotebook(name: "Work", parent: nil) }
    await b.createNote(); let id = b.selectedNoteId!
    #expect(await b.move(note: id, to: .notebook(book)))
    #expect(await b.move(note: id, to: .status(.active)))
    #expect(await b.move(note: id, to: .inbox))            // Inbox = no notebook
    #expect(await b.move(note: id, to: .notebook(book)))
    #expect(await b.move(note: "not-a-note", to: .trash) == false)
    #expect(await b.move(note: id, to: .allNotes) == false)
    #expect(await b.move(note: id, to: .trash))
    let m = try await lib.run { try $0.note(id: id) }.meta
    #expect(m.notebookId == book && m.status == .active && m.trashed)
}
```

- [ ] **Step 2: Run, watch them fail.** Expected: `cannot find 'importTitle' in scope`.
- [ ] **Step 3: Implement** `Importing.swift` and `move(note:to:)` (unknown id = not in `library.allNotes`; refresh the library after a change). Import creates each note with `createNote`, `setTitle`, one `applyEdit` of the whole text, then refreshes once.
- [ ] **Step 4: Wire the UI**: note rows `.draggable(note.meta.id)`; sidebar notebook, status and Trash rows `.dropDestination(for: String.self) { ids, _ in … move(note:to:) for each }` and Inbox; the note list `.dropDestination(for: URL.self)` accepting `.md`, `.markdown`, `.txt` file URLs → `importFiles`, selecting the first imported note; File › **Import…** (`NSOpenPanel`, multiple, those types) → `importFiles`. Import errors show in an alert: `"<name> isn't a text file."` / `"<name> is larger than 10 MB."`. Build and run the Swift suite. Expected: no build output; all pass.
- [ ] **Step 5: Commit** — `feat(mac): drag notes to notebooks, statuses and Trash; import Markdown files`

---

### Task 5: Release packaging

**Files:**
- Create: `apple/scripts/package.sh`
- Modify: `.github/workflows/release.yml`, `packaging/homebrew/waymark.rb`, `README.md`

**Interfaces:**
- Produces: `apple/scripts/package.sh [--universal] <version>` → `apple/build/Waymark-<version>.dmg`, printing its path. Steps: `build-core.sh [--universal]`; `xcodegen`; `xcodebuild -configuration Release MARKETING_VERSION=<version> ONLY_ACTIVE_ARCH=NO ARCHS="<arm64 or arm64 x86_64>"`; with `--universal`, replace `Contents/Helpers/waymark-mcp` with a `lipo` of both targets' `waymark-mcp`; `codesign --force --deep -s -` the app; `hdiutil create -volname Waymark -srcfolder <staging with Waymark.app and an /Applications symlink> -format UDZO`.

Ruling recorded here: there is no Tauri updater feed in this repo (`tauri.conf.json` has none), so "change the updater feed" is a no-op.

- [ ] **Step 1: Write the package script**; run it locally for this Mac's architecture only (the universal build needs the `x86_64-apple-darwin` Rust target, a download — CI has it; locally, ask first).

Run: `apple/scripts/package.sh 0.0.0-test && D=$(hdiutil attach -nobrowse -readonly apple/build/Waymark-0.0.0-test.dmg | tail -1 | cut -f3) && codesign -v "$D/Waymark.app" && test -x "$D/Waymark.app/Contents/Helpers/waymark-mcp" && /usr/libexec/PlistBuddy -c "Print CFBundleShortVersionString" "$D/Waymark.app/Contents/Info.plist"; hdiutil detach "$D" -quiet`
Expected: `0.0.0-test` and no error.

- [ ] **Step 2: Release workflow** — drop the macOS row from the Tauri matrix; add a `mac` job on `macos-latest`: checkout, Rust stable with `aarch64-apple-darwin,x86_64-apple-darwin`, `brew install xcodegen`, `apple/scripts/package.sh --universal "${GITHUB_REF_NAME#v}"`, `gh release upload` the DMG and the universal `waymark-mcp-macos-universal` (moved here from the matrix step), and the cask step pointed at the DMG. Check: `ruby -e 'require "yaml"; YAML.load_file(".github/workflows/release.yml")' && echo ok`. Expected: `ok`.
- [ ] **Step 3: Cask and README** — cask `url ".../v#{version}/Waymark-#{version}.dmg"`, `depends_on macos: ">= :sequoia"`, keep the quarantine postflight, `zap trash: ["~/Library/Preferences/app.waymark.mac.plist", "~/Library/Application Support/app.waymark.desktop"]`. Check: `ruby -c packaging/homebrew/waymark.rb`. Expected: `Syntax OK`. README: install with Homebrew, the macOS-may-ask-for-Keychain-access-after-each-update note (spec §15), and that Windows/Linux use the Tauri app.
- [ ] **Step 4: Commit** — `build(mac): DMG packaging and release workflow for the Mac app`
