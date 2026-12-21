# Waymark for Mac — Plan 3: the styled editor and agent review

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the Mac app's plain-text editor with one that styles Markdown as you type, like Bear, and show agent edits in the note: an agent line under the title, tinted lines, a review sheet with Show changes, Undo agent edit and Keep.

**Architecture:** Everything that can be pure lives in WaymarkKit and is tested there: a line scanner that turns note text into style runs (UTF-16 ranges), the text commands (indent, checkbox, bold…), and the agent-review state on `Browser`. The app target holds one AppKit editor (`NSTextView` on TextKit 2) that only *applies* attributes from those runs and draws checkboxes, images and agent dots in one custom layout fragment. The text is never changed by styling; the note stays plain Markdown.

**Tech Stack:** Swift 6, SwiftUI + AppKit (TextKit 2), Swift Testing, Rust (`waymark-core`, `waymark-ffi`, UniFFI 0.33), XcodeGen.

**Spec:** `docs/superpowers/specs/2026-12-20-mac-app-design.md` (§4 agent edits, §7 editor, §13 Format/Note/Help menus). Mockups: boards MacMain (agent line, tints) and MacStates panel 6 (review sheet).

## Global Constraints

- macOS 15 minimum; Swift 6 language mode; no warnings in the app target.
- UTF-16 offsets end to end; never convert through Swift `String.Index` without a test (spec Constraints).
- No new sync format, no new encryption, no new MCP tools.
- Keychain is never touched in tests: `VaultStore(dataDir: tempVault(), keychain: false, …)`. Never open the user's real vault.
- Body font: system 15 pt, line height 1.65; code in SF Mono (`NSFont.monospacedSystemFont`). Max line width from the existing `LineWidth` setting (narrow 560 / wide 640 / full).
- Markdown marks are faded (`NSColor.tertiaryLabelColor`), never hidden (spec §7, anti-goal "Hiding Markdown").
- Amber (`Accent.current`) only for agent marks and the selected row (spec §6).
- Agent line copy: `"<Agent> changed N lines · <time>"` then buttons `Show changes`, `Undo agent edit` (spec §7). Disabled-undo copy: `"You've edited these lines since; undo them by hand."` (spec §4).
- The agent marker clears only on Keep or Undo agent edit, never on typing (spec §4).
- A remote change never clears the user's undo history (spec §7): reloads stay one undoable replacement, as `PlainEditor.take` does today.
- No new package dependencies. (Ruling against the spec's "swift-markdown, my call": its source locations are line/UTF-8-column, it knows neither `[[wiki links]]` nor `wm-img://`, and a ~200-line line scanner over `NSString` gives UTF-16 ranges directly. Cost if wrong: odd emphasis edge cases style differently from GitHub; the text is unaffected.)
- Commits end with the session's `Co-Authored-By` / `Claude-Session` lines.

## Review Focus

1. **Emoji, CRLF and combining characters before a styled span** — the bold/heading/link range lands on the right characters (styler tests use 👋 and `\r\n`).
2. **Typing in a 10,000-word note** stays smooth: styling is applied only to the edited paragraphs except when a ``` fence line changes (Task 2 timing test; Task 5 applies by paragraph).
3. **An agent edit arriving while the review sheet is open, or while the user types** — the sheet and line tints refresh; typing never clears the marker (Task 4 tests).
4. **Undo agent edit on a note open in the editor** — the editor shows the reverted text as one undoable replacement, so ⌘Z brings the agent's text back (Task 4 test on the offered reload; Task 6 manual check in the smoke run).
5. **Pasting text that contains `wm-img://` or an image together with text** — text paste stays text; only an image-only pasteboard becomes an image reference (Task 5).

---

### Task 1: The core reports which current lines an agent wrote

**Files:**
- Modify: `crates/core/src/review.rs` (add `agent_lines`)
- Modify: `crates/ffi/src/lib.rs` (export it)
- Test: `crates/core/tests/review.rs`

**Interfaces:**
- Produces (Rust core): `Vault::agent_lines(&mut self, id: &str) -> Result<Vec<u32>>` — 0-based line indices into the **current** body (split as `str::lines`) of lines that an unreviewed agent edit added and that are still there verbatim. Empty when there are no unreviewed records.
- Produces (Swift, generated): `Session.agentLines(id: String) throws -> [UInt32]`.

Algorithm (the tests don't pin it): let `added` = lines of kind `Added` in `diff(body_at(first.before), body_at(last.after))`, as a multiset of strings. Walk the current body's lines in order; a line whose text is in `added` (and the count isn't used up) is reported, and its count decrements. Lines the user rewrote no longer match, so their tint drops (spec §4).

- [ ] **Step 1: Write the failing tests** in `crates/core/tests/review.rs`, reusing `agent_rewrote_line_two`:

```rust
#[test]
fn agent_lines_point_at_the_current_text() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v); // body "a\nB\nc\nd\n"
    assert_eq!(v.agent_lines(&id).unwrap(), vec![1]);
    // The user adds a line above: the agent's line moves down with it.
    v.apply_edit(&id, &[TextChange { from: 0, to: 0, insert: "top\n".into() }]).unwrap();
    assert_eq!(v.agent_lines(&id).unwrap(), vec![2]);
}

#[test]
fn a_rewritten_agent_line_loses_its_mark() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    // "B" is at UTF-16 offset 2; the user retypes it.
    v.apply_edit(&id, &[TextChange { from: 2, to: 3, insert: "mine".into() }]).unwrap();
    assert!(v.agent_lines(&id).unwrap().is_empty());
}

#[test]
fn kept_edits_have_no_agent_lines() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    v.keep_agent_edits(&id).unwrap();
    assert!(v.agent_lines(&id).unwrap().is_empty());
}
```

- [ ] **Step 2: Run them, watch them fail**

Run: `cargo test -p waymark-core --test review agent_lines 2>&1 | tail -5` and the third by name.
Expected: compile error `no method named agent_lines`.

- [ ] **Step 3: Implement `Vault::agent_lines` in `review.rs`** (next to `agent_changes`, reusing the private `diff` and `agent_edits`), then export `Session::agent_lines(&self, id: String) -> Res<Vec<u32>>` in `crates/ffi/src/lib.rs` under `// Agent review`.

- [ ] **Step 4: Run the core tests and regenerate bindings**

Run: `cargo test -p waymark-core --test review 2>&1 | tail -3 && apple/scripts/build-core.sh > /dev/null && grep -c "func agentLines" apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift`
Expected: `test result: ok`, then `1`.

- [ ] **Step 5: Commit** — `feat(core): report which lines unreviewed agent edits wrote`

---

### Task 2: Markdown styler (pure, WaymarkKit)

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/MarkdownStyle.swift`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/MarkdownStyleTests.swift`

**Interfaces:**
- Produces:

```swift
public enum MDStyle: Equatable, Sendable {
    case heading(Int)          // the heading text, level 1–6
    case mark                  // any Markdown syntax: #, **, _, `, ```, >, [[ ]], ](url), list bullets
    case bold, italic, strike, code
    case codeBlock(language: String?)   // whole fenced block incl. fences
    case quote
    case link(url: String)     // the link text of [text](url)
    case wikiLink(title: String)        // the title inside [[title]]
    case checkbox(checked: Bool)        // the "[ ]" / "[x]" three characters
    case done                  // the text of a checked task item
    case image(hash: String)   // the whole ![](wm-img://hash) reference
}
public struct StyleRun: Equatable, Sendable { public let range: NSRange; public let style: MDStyle }
public func markdownRuns(_ text: String) -> [StyleRun]
/// UTF-16 range of the paragraph(s) touching `edited`, widened to the whole text when the
/// edit touched a ``` fence line in `old` or `new` (fences change everything below them).
public func restyleRange(old: String, new: String, edited: NSRange) -> NSRange
```

Approach: scan `text as NSString` line by line (`lineRange(for:)`, which handles `\n` and `\r\n`), tracking whether you're inside a fence. Inside a fence: only `.codeBlock` (and `.mark` for the fence lines). Outside: block prefix (`#{1,6} `, `> `, `- `/`* `/`1. `, task `- [ ] `/`- [x] `), then inline patterns with `NSRegularExpression` over the line, skipping matches inside inline code. Unclosed markers style nothing. Runs are sorted by `range.location`; overlapping is allowed (bold inside a heading gives two runs).

- [ ] **Step 1: Write the failing tests**

```swift
import Foundation
import Testing
@testable import WaymarkKit

func runs(_ t: String) -> [(String, MDStyle)] {
    markdownRuns(t).map { ((t as NSString).substring(with: $0.range), $0.style) }
}

@Test func headingTextAndFadedHashes() {
    let r = runs("## Sync\nbody")
    #expect(r.contains { $0 == ("##", .mark) })
    #expect(r.contains { $0 == ("Sync", .heading(2)) })
    #expect(!r.contains { $0.0 == "body" })
}

@Test func boldAfterEmojiLandsOnTheRightCharacters() {
    let r = runs("👋 **hi** there")
    #expect(r.contains { $0 == ("hi", .bold) })
    #expect(r.filter { $0.1 == .mark }.map(\.0) == ["**", "**"])
}

@Test func crlfLinesStyleTheSameAsLF() {
    #expect(runs("# A\r\n*b*").map(\.0) == runs("# A\n*b*").map(\.0))
}

@Test func nothingInsideACodeFenceIsInlineStyled() {
    let r = runs("```swift\nlet **x** = 1\n```\n**y**")
    #expect(r.contains { $0.1 == .codeBlock(language: "swift") })
    #expect(!r.contains { $0 == ("x", .bold) })
    #expect(r.contains { $0 == ("y", .bold) })
}

@Test func inlineCodeHidesEmphasis() {
    #expect(!runs("`**a**`").contains { $0.1 == .bold })
    #expect(runs("`**a**`").contains { $0 == ("**a**", .code) })
}

@Test func wikiLinkTitleAndBrackets() {
    let r = runs("see [[Sync protocol]].")
    #expect(r.contains { $0 == ("Sync protocol", .wikiLink(title: "Sync protocol")) })
    #expect(r.filter { $0.1 == .mark }.map(\.0) == ["[[", "]]"])
}

@Test func linkTextAndFadedUrl() {
    let r = runs("[site](https://a.b)")
    #expect(r.contains { $0 == ("site", .link(url: "https://a.b")) })
    #expect(r.contains { $0 == ("](https://a.b)", .mark) })
}

@Test func tasksAreCheckboxesAndDoneItemsAreMarked() {
    let r = runs("- [ ] todo\n- [x] shipped")
    #expect(r.contains { $0 == ("[ ]", .checkbox(checked: false)) })
    #expect(r.contains { $0 == ("[x]", .checkbox(checked: true)) })
    #expect(r.contains { $0 == ("shipped", .done) })
}

@Test func vaultImageReference() {
    let r = runs("![](wm-img://abc123)")
    #expect(r.contains { $0 == ("![](wm-img://abc123)", .image(hash: "abc123")) })
}

@Test func unclosedMarkersStyleNothing() {
    #expect(runs("**open and _also").isEmpty)
}

@Test func restyleIsOneParagraphUnlessAFenceMoves() {
    let old = "a\nb\nc", new = "a\nbx\nc"
    #expect(restyleRange(old: old, new: new, edited: NSRange(location: 3, length: 1)) == NSRange(location: 2, length: 3))
    let fenced = "a\n```\nc"
    #expect(restyleRange(old: "a\n``\nc", new: fenced, edited: NSRange(location: 4, length: 1)) == NSRange(location: 0, length: 7))
}

@Test func tenThousandWordsStyleQuickly() {
    let para = "## Heading\nSome **bold** and *italic* text with `code` and [[a link]] here.\n- [ ] task\n\n"
    let text = String(repeating: para, count: 700) // ~10k words
    let t0 = Date()
    _ = markdownRuns(text)
    #expect(Date().timeIntervalSince(t0) < 0.25)
}
```

- [ ] **Step 2: Run, watch them fail**

Run: `swift test --package-path apple/WaymarkKit --filter MarkdownStyleTests 2>&1 | grep -E "error:|passed|failed" | head`
Expected: `error: cannot find 'markdownRuns' in scope`.

- [ ] **Step 3: Implement `MarkdownStyle.swift`** (signatures above; precompile the regexes once as `static let`).

- [ ] **Step 4: Run the whole Swift suite**

Run: `swift test --package-path apple/WaymarkKit 2>&1 | grep "Test run with"`
Expected: all tests pass (23 + 12).

- [ ] **Step 5: Commit** — `feat(mac): Markdown styler with UTF-16 style runs`

---

### Task 3: Text commands (pure, WaymarkKit)

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/TextCommands.swift`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/TextCommandTests.swift`

**Interfaces:**
- Consumes: `TextEdit` (generated: `from: UInt32, to: UInt32, insert: String`).
- Produces (all UTF-16; each returns the edit to apply plus the selection to set after it, or `nil` when it doesn't apply):

```swift
public struct TextCommand: Equatable, Sendable { public let edit: TextEdit; public let selection: NSRange }
public func indentList(_ text: String, selection: NSRange, tabSize: Int = 2, outdent: Bool) -> TextCommand?   // nil if no selected line is a list item
public func toggleCheckbox(_ text: String, at offset: Int) -> TextCommand?          // offset inside "[ ]"/"[x]"
public func toggleTask(_ text: String, selection: NSRange) -> TextCommand          // ⇧⌘L: adds "- [ ] " or removes it
public func wrap(_ text: String, selection: NSRange, marker: String) -> TextCommand // ⌘B "**", ⌘I "_", ⌘E "`"; unwraps if already wrapped
public func setHeading(_ text: String, selection: NSRange, level: Int) -> TextCommand  // ⌘1–⌘3; same level again removes it
public func makeLink(_ text: String, selection: NSRange) -> TextCommand            // ⌘K: "[sel](url)" with "url" selected
public func wikiPrefix(_ text: String, cursor: Int) -> NSRange?                    // range of the typed title after an unclosed "[[" on the cursor's line
```

- [ ] **Step 1: Write the failing tests**

```swift
import Foundation
import Testing
@testable import WaymarkKit

func apply(_ t: String, _ c: TextCommand?) -> String {
    guard let c else { return t }
    return (t as NSString).replacingCharacters(in: NSRange(location: Int(c.edit.from), length: Int(c.edit.to - c.edit.from)), with: c.edit.insert)
}

@Test func tabNestsAListItemAndShiftTabUndoesIt() {
    let t = "- a\n- b"
    let nested = apply(t, indentList(t, selection: NSRange(location: 5, length: 0), outdent: false))
    #expect(nested == "- a\n  - b")
    #expect(apply(nested, indentList(nested, selection: NSRange(location: 7, length: 0), outdent: true)) == t)
}

@Test func tabOutsideAListIsNotOurs() {
    #expect(indentList("plain", selection: NSRange(location: 2, length: 0), outdent: false) == nil)
}

@Test func clickingACheckboxTicksIt() {
    let t = "👋\n- [ ] ship"
    let at = (t as NSString).range(of: "[ ]").location + 1
    #expect(apply(t, toggleCheckbox(t, at: at)) == "👋\n- [x] ship")
}

@Test func boldWrapsAndUnwraps() {
    let t = "say hi"
    let c = wrap(t, selection: NSRange(location: 4, length: 2), marker: "**")
    #expect(apply(t, c) == "say **hi**")
    #expect(c.selection == NSRange(location: 6, length: 2))
    let back = apply(t, c)
    #expect(apply(back, wrap(back, selection: c.selection, marker: "**")) == t)
}

@Test func headingSetsReplacesAndClears() {
    let t = "## Title"
    #expect(apply(t, setHeading(t, selection: NSRange(location: 4, length: 0), level: 1)) == "# Title")
    #expect(apply(t, setHeading(t, selection: NSRange(location: 4, length: 0), level: 2)) == "Title")
}

@Test func linkSelectsThePlaceholderUrl() {
    let t = "docs"
    let c = makeLink(t, selection: NSRange(location: 0, length: 4))
    #expect(apply(t, c) == "[docs](url)")
    #expect((apply(t, c) as NSString).substring(with: c.selection) == "url")
}

@Test func taskToggle() {
    #expect(apply("buy", toggleTask("buy", selection: NSRange(location: 1, length: 0))) == "- [ ] buy")
    #expect(apply("- [ ] buy", toggleTask("- [ ] buy", selection: NSRange(location: 7, length: 0))) == "buy")
}

@Test func wikiPrefixOnlyInsideAnOpenLink() {
    let t = "see [[Sync pro"
    #expect(wikiPrefix(t, cursor: 14).map { (t as NSString).substring(with: $0) } == "Sync pro")
    #expect(wikiPrefix("see [[done]] x", cursor: 14) == nil)
    #expect(wikiPrefix("[[a\nb", cursor: 5) == nil)
}
```

- [ ] **Step 2: Run, watch them fail**

Run: `swift test --package-path apple/WaymarkKit --filter TextCommandTests 2>&1 | grep -E "error:" | head -3`
Expected: `cannot find 'indentList' in scope`.

- [ ] **Step 3: Implement `TextCommands.swift`.**

- [ ] **Step 4: Run the whole Swift suite.** Expected: all pass.

- [ ] **Step 5: Commit** — `feat(mac): text commands for lists, tasks, formatting and links`

---

### Task 4: Agent review state on `Browser`

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/AgentReview.swift`
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/Browser.swift` (load review on `selectNote`, on `externalChange` for the open note, after keep/undo)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/AgentReviewTests.swift` (with an `agentCall` test helper)

**Interfaces:**
- Consumes: `Session.agentEdits/agentChanges/canUndoAgentEdit/undoAgentEdit/keepAgentEdits/agentLines` (Plan 1 + Task 1).
- Produces:

```swift
public struct AgentReview: Equatable, Sendable {
    public let agent: String        // last edit's agent; "Agents" when more than one name
    public let at: Int64            // last edit's time (ms)
    public let lines: [Int]         // current-text line indices to tint (Task 1)
    public let changes: [DiffLine]  // for the review sheet
    public let undo: UndoCheck
}
/// "Claude Code changed 2 lines · 4 min ago" (uses `noteDate` for the time, lowercased "just now").
public func agentLine(_ r: AgentReview, now: Date) -> String
extension Browser {
    public private(set) var agentReview: AgentReview?   // stored property on Browser; nil when nothing unreviewed
    public func keepAgentEdits() async
    public func undoAgentEdit() async                    // flushes typing first; the editor gets the result as a Reload
}
```

Undo goes through the existing reload path: after the core reverts, `Browser` offers a `Reload(from: <text the editor shows>, text: <reverted>)` exactly like an agent change, so the editor applies it as one undoable replacement (⌘Z brings the agent's text back).

Test helper (in the test file): `func agentCall(_ dir: URL, agent: String, tool: String, args: [String: Any]) async throws -> String` — reads `app-endpoint.json` (`{"port":…,"token":…}`) in `dir`, sends one JSON line `{"token","agent","tool","args"}` to 127.0.0.1:port with `NWConnection`, returns the `ok` string or throws on `err`. This drives the same path as `waymark-mcp`.

- [ ] **Step 1: Write the failing tests**

```swift
@MainActor @Test func agentEditShowsALineAndTints() async throws {
    let dir = tempVault(); let lib = await openLibrary(dir); let b = Browser(library: lib)
    await b.createNote(); let id = try #require(b.selectedNoteId)
    var editor = "a\nb\nc"; await b.edit(text: editor)
    _ = try await agentCall(dir, agent: "Claude Code", tool: "update_note", args: ["id": id, "body": "a\nB\nc"])
    lib.listener.noteChanged(id: id, source: .agent)
    try await settle(b, &editor)
    let r = try #require(b.agentReview)
    #expect(r.agent == "Claude Code" && r.lines == [1] && r.undo == .ready)
    #expect(agentLine(r, now: Date(timeIntervalSince1970: Double(r.at) / 1000 + 240)) == "Claude Code changed 1 line · 4 min ago")
}

@MainActor @Test func typingDoesNotClearTheMarker() async throws {
    // same setup as above, then:
    editor += "\nmine"; await b.edit(text: editor); await b.flush()
    #expect(b.agentReview != nil)
}

@MainActor @Test func keepClearsAndUndoReverts() async throws {
    // setup as above, then:
    await b.undoAgentEdit()
    try await settle(b, &editor)
    #expect(editor == "a\nb\nc")
    #expect(b.agentReview == nil)
    #expect(try await body(lib, id) == "a\nb\nc")
}

@MainActor @Test func undoIsRefusedAfterTheUserRewroteTheLine() async throws {
    // setup as above, then the user retypes line 2:
    editor = "a\nmine\nc"; await b.edit(text: editor); await b.flush()
    #expect(b.agentReview?.undo == .userEditedSince)
    #expect(b.agentReview?.lines == [])
}

@Test func twoAgentsAreNamedTogether() {
    let r = AgentReview(agent: "Agents", at: 0, lines: [0, 1], changes: [], undo: .ready)
    #expect(agentLine(r, now: Date(timeIntervalSince1970: 10)) == "Agents changed 2 lines · just now")
}
```

(Write the shared setup as one `func agentSetup() async throws -> (URL, Library, Browser, String, String)` helper instead of repeating it.)

- [ ] **Step 2: Run, watch them fail**

Run: `swift test --package-path apple/WaymarkKit --filter AgentReviewTests 2>&1 | grep -E "error:" | head -3`
Expected: `cannot find type 'AgentReview'` / `value of type 'Browser' has no member 'agentReview'`.

- [ ] **Step 3: Implement** `AgentReview.swift` and the `Browser` changes. Load the review with one `library.run` that calls `agentEdits`, `agentLines`, `agentChanges`, `canUndoAgentEdit`; set `agentReview = nil` when `agentEdits` is empty. After `keepAgentEdits`/`undoAgentEdit` call `library.refresh()` so the list's Agent label and "Edited by agents" count update.

- [ ] **Step 4: Run the whole Swift suite.** Expected: all pass.

- [ ] **Step 5: Commit** — `feat(mac): agent review state, keep and undo`

---

### Task 5: The styled editor

**Files:**
- Create: `apple/Waymark/Editor/StyledEditor.swift` (the `NSViewRepresentable` + coordinator; replaces `PlainEditor`)
- Create: `apple/Waymark/Editor/MarkdownTextView.swift` (`NSTextView` subclass: paste/drop images, Tab, clicks)
- Create: `apple/Waymark/Editor/Theme.swift` (`MDStyle` → attributes)
- Create: `apple/Waymark/Editor/MarkdownFragment.swift` (`NSTextLayoutFragment` subclass: checkbox boxes, agent margin dot, inline images)
- Delete: `apple/Waymark/PlainEditor.swift`
- Modify: `apple/Waymark/NoteDetailView.swift` (use `StyledEditor`, pass `agentLines`)
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/Browser.swift`, `Library.swift` (image and wiki-link helpers below)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/EditorSupportTests.swift`

**Interfaces:**
- Consumes: `markdownRuns`, `restyleRange` (Task 2); `TextCommand` functions (Task 3); `AgentReview.lines` (Task 4); existing `Browser.type`, `Browser.Reload`, `acceptReload`, `declineReload`.
- Produces (WaymarkKit, tested):

```swift
extension Browser {
    public func addImage(_ data: Data) async throws -> String      // returns "![](wm-img://<hash>)"
    public func openNote(titled title: String) async -> Bool       // exact title match, case-insensitive; selects it
}
extension Library {
    public func image(_ hash: String) async -> Data?               // cached in an NSCache
    public var noteTitles: [String] { get }                        // for [[ completion, untrashed, sorted
}
```

- Produces (app): `StyledEditor(noteId:initialText:reload:agentLines:fontSize:lineWidth:spellcheck:browser:)` — same parameters as `PlainEditor` plus `agentLines: [Int]`; and `EditorController` (an `@Observable` holder of a weak `MarkdownTextView`) published with `.focusedSceneValue(\.editor, …)` for Task 6's menus. `EditorController.run(_ make: (String, NSRange) -> TextCommand?)` applies a command through `shouldChangeText`/`didChangeText` so it's undoable and reaches `Browser.type`.

Behaviour the app code must have (checked by build + Task 6's smoke screenshots):
- `NSTextView(usingTextLayoutManager: true)`; `isRichText = false`; automatic quote/dash/text replacement off (as today); spell check from the setting; Find bar on (`usesFindBar = true`, `isIncrementalSearchingEnabled = true`).
- Styling: on `textDidChange` (skipped while `hasMarkedText()`), compute `markdownRuns` for the whole text, then reset and set attributes only inside `restyleRange(old:new:edited:)`; coalesce to one pass per run-loop turn. Attributes never change the string.
- `Theme`: body `.systemFont(ofSize: fontSize)` with `lineHeightMultiple = 1.65`; headings 1–6 at 1.6, 1.4, 1.25, 1.1, 1.0, 1.0 × body, bold; `.mark` → `tertiaryLabelColor`; `.code`/`.codeBlock` → SF Mono 0.9 × body, `quaternarySystemFill` background; `.link`/`.wikiLink` → `linkColor` plus `.link` attribute (`URL` for links, `waymark-note:<percent-encoded title>` for wiki links); `.checkbox` → foreground `.clear` plus `.link` = `waymark-check:<utf16 offset>` and a custom `.wmCheckbox` attribute; `.done` → `secondaryLabelColor` + strikethrough; `.image` → `.wmImage` attribute with the hash; agent lines → `.wmAgent` attribute plus background `Accent.current` at 12 % alpha.
- `MarkdownFragment` (via `NSTextLayoutManagerDelegate.textLayoutManager(_:textLayoutFragmentFor:in:)`, only for paragraphs that carry `.wmCheckbox`, `.wmImage` or `.wmAgent`): draws an SF Symbol `square` / `checkmark.square.fill` over the checkbox glyphs; a 6 pt accent dot in the left margin for agent lines; for images, extends the fragment's height by the image's fitted height (max width = text container width, max height 480 pt) and draws it under the reference text, which stays visible and faded. (Ruling against "Markdown shows only when the cursor is on that line": always visible is simpler and honours "never hidden". Cost: image references take one faded line.)
- Clicks: `textView(_:clickedOnLink:at:)` — `waymark-check:` → `toggleCheckbox`; `waymark-note:` → `browser.openNote(titled:)` (beep if `false`); other URLs open with `NSWorkspace`. (⌘-click "new tab" is deferred — ruling, cost: one extra step to see two notes.)
- Tab / Shift-Tab: `doCommandBy` `insertTab:` / `insertBacktab:` → `indentList`; when it returns `nil`, the default behaviour runs.
- `[[` completion: after each change, if `wikiPrefix` is non-nil, call `complete(nil)`; `completions(forPartialWordRange:…)` returns `library.noteTitles` filtered by the prefix; `rangeForUserCompletion` returns the `wikiPrefix` range; on insert, add the closing `]]` if missing.
- Paste and drop: `MarkdownTextView.readSelection(from:type:)` and `performDragOperation` — when the pasteboard has image data or image file URLs **and no plain string**, convert to PNG, `browser.addImage`, insert the reference (one per image, each on its own line) at the selection / drop point. Everything else falls through to `super`.
- Saving: also `await browser.flush()` on `NSWindow.willCloseNotification` for the editor's window and on `NSApplication.didResignActiveNotification` (spec §7: flush on window close and app deactivate; quit is already drained).
- Code blocks: the fence line (```` ```swift ````) stays visible and faded and serves as the language label. (Ruling: no separate label or Copy button inside the text view in this plan; Edit › Copy on a selection works. Cost: copying a block takes a selection; a hover Copy button can come later as a fragment overlay.)
- Reloads: unchanged from `PlainEditor.take` (one undoable replacement, guarded by `tv.string == r.from`).
- Line tints follow `agentLines` from `browser.agentReview?.lines ?? []`; restyle the whole text when that array changes.

- [ ] **Step 1: Write the failing WaymarkKit tests**

```swift
@MainActor @Test func pastedImageBecomesAReferenceAndReadsBack() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let png = try #require(NSImage(size: NSSize(width: 2, height: 2), flipped: false) { _ in NSColor.red.setFill(); NSBezierPath.fill($0); return true }
        .tiffRepresentation.flatMap { NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:]) })
    let ref = try await b.addImage(png)
    #expect(ref.hasPrefix("![](wm-img://") && ref.hasSuffix(")"))
    let hash = String(ref.dropFirst("![](wm-img://".count).dropLast())
    #expect(await lib.image(hash) == png)
}

@MainActor @Test func wikiLinkOpensTheNoteByTitle() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote(); let first = try #require(b.selectedNoteId)
    await b.setTitle("Sync protocol")
    await b.createNote()
    #expect(await b.openNote(titled: "sync PROTOCOL"))
    #expect(b.selectedNoteId == first)
    #expect(await b.openNote(titled: "nope") == false)
    #expect(lib.noteTitles.contains("Sync protocol"))
}
```

(`import AppKit` at the top of this test file.)

- [ ] **Step 2: Run, watch them fail** — Expected: `value of type 'Browser' has no member 'addImage'`.

- [ ] **Step 3: Implement the WaymarkKit helpers**; run the whole Swift suite. Expected: all pass.

- [ ] **Step 4: Build the editor files** listed above, switch `NoteDetailView` to `StyledEditor`, delete `PlainEditor.swift`, regenerate the project.

Run: `cd apple && xcodegen generate -q && cd .. && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -derivedDataPath apple/build/dd build -quiet 2>&1 | grep -E "error|warning: " | grep -v AppIntents | head`
Expected: no output.

- [ ] **Step 5: Commit** — `feat(mac): styled-as-you-type editor with checkboxes, images and wiki links`

---

### Task 6: Agent bar, review sheet, menus, help, smoke check

**Files:**
- Create: `apple/Waymark/AgentBar.swift` (the line under the title + `ReviewSheet`)
- Create: `apple/Waymark/HelpWindow.swift` (read-only "Markdown & Shortcuts" window)
- Modify: `apple/Waymark/NoteDetailView.swift` (agent bar under the title; sheet)
- Modify: `apple/Waymark/Commands.swift` (Format menu, Note › Show Changes, Help item)
- Modify: `apple/Waymark/WaymarkApp.swift` (a `Window("Markdown & Shortcuts", id: "help")` scene)
- Modify: `apple/scripts/smoke.sh` (an agent edit of an existing styled note + one more screenshot)

**Interfaces:**
- Consumes: `Browser.agentReview`, `keepAgentEdits()`, `undoAgentEdit()`, `agentLine(_:now:)` (Task 4); `EditorController.run` and the `TextCommand` functions (Tasks 3, 5); `StyledEditor` in read-only mode (`isEditable = false`) for the help text.

What to build:
- **Agent bar** (only when `browser.agentReview != nil`): a 6 pt amber dot, `agentLine(r, now:)` in secondary text (refreshed each minute with `TimelineView(.everyMinute)`), then plain link-style buttons **Show changes** and **Undo agent edit**. Undo is disabled with the help tooltip `"You've edited these lines since; undo them by hand."` when `r.undo == .userEditedSince`.
- **Review sheet** (MacStates panel 6): title `"Changes by <agent>"`, the `changes` list in SF Mono — `Removed` lines with a `−` and a red tint, `Added` with `+` and a green tint, `Same` plain; buttons **Undo agent edit** (same disabled rule and copy, shown as text under it), **Keep** (default, ↩), **Close** (Esc). Keep and Undo close the sheet.
- **Format menu** (`CommandMenu("Format")`, disabled when no editor is focused): Heading 1 ⌘1, Heading 2 ⌘2, Heading 3 ⌘3, Bold ⌘B, Italic ⌘I, Code ⌘E, Link ⌘K, Checkbox ⇧⌘L — each `editor.run { setHeading/wrap/makeLink/toggleTask … }`.
- **Note menu:** add **Show Changes** (no shortcut), enabled when `agentReview != nil`; it opens the sheet.
- **Help menu:** **Markdown & Shortcuts** first, then the existing **Connect an Agent…**. The help window shows a fixed Markdown string (headings, emphasis, lists, tasks, links, `[[wiki links]]`, code, and a table of the shortcuts above plus ⌘N, ⌘T, ⇧⌘N, ⌃⌘S, ⌘F) through the styled editor, read-only.
- **Smoke run:** after the existing `create_note`, call `update_note` on that note with a styled body (a `# Heading`, `**bold**`, `- [ ] task`, `[[link]]`, a fenced block), wait 1 s, take `editor.png`; the run still ends with the quit-and-read-back check.

- [ ] **Step 1: Build the views and menus**, regenerate, build.

Run: the Task 5 Step 4 build command.
Expected: no output.

- [ ] **Step 2: Run the whole Swift suite and the Rust review tests**

Run: `swift test --package-path apple/WaymarkKit 2>&1 | grep "Test run with"; cargo test -p waymark-core --test review 2>&1 | tail -1`
Expected: all pass.

- [ ] **Step 3: Run the smoke script once** (it brings the app to the front for about 10 s; say so before running).

Run: `apple/scripts/smoke.sh`
Expected: `smoke: ok`; then look at `editor.png`: heading large, `**` faded, a drawn checkbox, the agent line with Show changes / Undo agent edit, amber dot and tinted line. Fix what the screenshot shows in one batch; at most one more run.

- [ ] **Step 4: Commit** — `feat(mac): agent bar, review sheet, Format menu and help window`
