# Mac Vim Mode Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** With "Vim mode" on in Settings › Editor, the Mac app's note editor works with Vim's keys, has a bar with the mode and a `:` line, and keeps all it does today.

**Architecture:** `VimEngine`, a value type in WaymarkKit without AppKit, takes a key, the text and the selection, and answers with one `TextCommand`, something to copy, a request or a message. `VimKeys`, also in WaymarkKit, feeds it from an `NSTextView`, applies the answers with `applyCommand`, and owns input methods, undo steps and the clipboard. The app connects `VimKeys` to its text view and draws the bar.

**Tech Stack:** Swift 6, AppKit with TextKit 2, SwiftUI, Swift Testing; one Vitest file. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-22-mac-vim-design.md`, and `2026-12-22-shared-rules.md`, which wins. Where a ruling below differs from the design, the ruling wins. Mockup: `docs/design/waymark/MacVim.dc.html`. The other app's Vim: `docs/vim.md`.

**Relies on these branches being in `main`,** and `main` in this branch, before Task 1. Names a merge changed win.
- `tables-mac` (read at `add6c85`): `StyledEditor.Coordinator`, `EditorBlocks`, `applyCommand`, `runTable`, `EditedRange`, `app/src/test/cases/`
- `backlinks-history`: `openTab(_:note:)`, `library.tabRequest`; `templates`: `takesFocus`; `layout-settings`: `docs/vim.md`, `editorKeys.test.ts`

**Nothing here is stored in a note or synced.** The switch is a preference of this Mac (shared rules §6), so an older Waymark, the iPhone and agents see no difference. Vim changes a note only where typing can, so Personal notes and the Trash work as today; locked notes: rulings 4 and 14. Vim is Mac only (§8), so there is no iPhone task; the engine only has to compile for iOS.

## Which tasks run at the same time

Tasks in one row share no file. Merge a row before starting the next. In B and C the first task commits its types first, and the second starts from that commit.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** shared cases, proved in Tauri | `app/src/test/cases/vim.json`, `app/src/lib/vimCases.test.ts` |
| B | **2** engine: Normal and Insert · **3** caret and screen | 2: Kit `VimEngine.swift`, `VimText.swift`. 3: Kit `VimLayout.swift` |
| C | **4** engine: Visual, search, `:` · **5** keys, undo, clipboard | 4: `VimEngine.swift`, `VimText.swift`, `VimCommand.swift`. 5: `VimKeys.swift`, `VimClipboard.swift`, `TableKeys.swift` |
| D | **6** in the editor | `StyledEditor.swift`, `MarkdownTextView.swift`, `NoteDetailView.swift`, `SettingsView.swift`, new `VimBar.swift` |
| E | **7** the `:` line | the same but `SettingsView.swift`, and `Commands.swift`, `RootView.swift`, `WaymarkApp.swift`, Kit `Browser.swift`, `Library.swift` |
| F | **8** help, docs, the whole check | `HelpWindow.swift`, `docs/vim.md`, `README.md`, the design |

Rows A to C touch no file of another plan so far, except a few lines of `TableKeys.swift`. Tasks 6 and 7 must not run beside another task that owns `StyledEditor.swift` (journal 2 and 9, PDF 18, clipper 15).

## Rulings

Decisions made without asking. Task 8 copies them into the design.

1. **The design's list, plus other names for what it has:** `D` `C` `Y` (`d$` `c$` `yy`), `o` in Visual, ↩ ⌫ Space, arrows, Home, End, Page Up and Down. *Cost:* macros, marks, named registers, `:s`, block selection, `( )` and ⌃A/⌃X, which the other app has, give a message.
2. **Both apps give the same result, held by shared cases** that run in both. Where Tauri's library isn't Vim (Task 2 lists it), the Mac is. *Cost:* those few differ.
3. **`/` finds plain text,** ignoring capitals unless you type one. `[[`, `*` and `$` mean themselves, and "ế" is found however it is stored. *Cost:* no patterns.
4. **A note opens in Normal mode with a new engine.** `.`, the last search and `gv` last until you leave the note. *Cost:* `n` doesn't go on in the next note; nothing of a locked note is left in memory.
5. **Outside Insert and Replace, no key reaches the input method.** `dd` with Telex deletes a line and never makes "đ". A key is what the keyboard layout types; a key it doesn't know gives a message. *Cost:* a layout without Latin letters has to be switched, `fđ` can't be typed with Telex (`/đ` can), and OpenKey or EVKey, which change keys before any app sees them, have to be off in Normal mode.
6. **While a word is being composed, Esc goes to the input method.** If that hands the key on, as Telex should, the same press leaves Insert mode; if not, a second one does. *Cost:* in Japanese it is two presses.
7. **`:` `/` and `?` open a real text field in the bar,** so Vietnamese titles, ⌘V and VoiceOver work there.
8. **One `u` or ⌘Z takes back one command, or what was typed in one place.** It is the window's undo list: Vim opens a group with the first change and closes it with Esc. Moving the caret by hand, a menu command, a table key, or a change by sync or an agent also closes it, and typing after that is a new step. *Cost:* such a stay in Insert mode is more than one `u`. `u` takes back the newest change whoever made it, as ⌘Z does today; lining up a table is still a step of its own.
9. **After undo and redo the cursor is where the text changed, and nothing is selected.** What AppKit selects would mean Visual.
10. **`j` and `k` go through the lines of a table, diagram or formula.** It opens and closes as with the arrow keys; a jump over it leaves it closed. *Cost:* a 40-line diagram is 40 presses, or `}`.
11. **Visual Line selects up to the last line's break, not with it:** with it, a table on the next line would open. `y` and `d` still take whole lines.
12. **Offering note titles after `[[` (and dates after `@`) happens only while inserting.**
13. **What the system puts in stays the app's:** ⌘V, dictation, the emoji window and dropped pictures work in every mode, insert before the cursor and leave the mode alone.
14. **Every delete and yank goes to the clipboard, as the design says; `p` first uses what Vim itself copied last,** and reads the clipboard only if another app has copied since: reading it without ⌘V can make macOS ask. A locked note's copy stays on this Mac, is marked for clipboard managers to skip, and goes when notes lock or Waymark quits, unless something else was copied since. *Cost:* the first `p` of another app's text can show macOS's question; ⌘C in a locked note stays as the README says.
15. **What another app copied is pasted as lines if it ends with a line break.** Pictures need ⌘V.
16. **`:w` saves to disk now; `:wq` keeps the window if that fails; `:q` closes the tab as ⌘W does.** Whoever shows a `StyledEditor` handles these, so a whiteboard card can close itself.
17. **`:e` lists titles with the first one chosen, and ↩ opens it.** The new note, and the tab from `:sp`, gets the keyboard. *Cost:* the apps differ: Tauri wants the whole title.
18. **Found text is highlighted as part of the styling,** so it follows edits. *Cost:* each new search and `:noh` styles the whole note once.

## Global Constraints

- macOS 15, Swift 6. TextKit 2 only: reading `layoutManager` anywhere turns the view back to TextKit 1.
- **Vim off changes nothing.** `StyledEditor.vim` is then nil and every hook is `vim?.…`. Quick capture and the help window never have it.
- Off by default; `@AppStorage("vim")`.
- Keys with ⌘ and function keys are never Vim's, in any mode. In Insert and Replace only Esc, ⌃[ and ⌃O are.
- Offsets are UTF-16. A character is a Swift `Character`; lines are those of `NSString.getLineStart`, so CRLF is one break.
- **Cost:** in a note of 5,000 lines a held `j` takes under 8 ms of the main thread a press in a release build, Vim's own part under 1 ms. A motion never copies or splits the whole text.
- Exact copy:
  - modes: "NORMAL" · "INSERT" · "REPLACE" · "VISUAL" · "VISUAL LINE" · "COMMAND"; "Ln 8, Col 34"; "2 words" and "3 lines" for what is selected; "Tab to complete";
  - "Saved" · "Couldn't save: <why>" · "E492: Not a command: foo" · "No note called “Nope”" · "Type a title after :e";
  - "Not found: <words>" · "Nothing to undo" · "Nothing to redo" · "Nothing to paste" · "macOS keeps other apps' clipboard from Waymark. ⌘V still pastes." · "Only list items can be indented";
  - "Not in Waymark: macros" (`q` `@`) · "…marks" (`m` `` ` `` `'`) · "…named registers" · "…block selection" (⌃V) · "…:s"; anything else "Not a Vim key here: gz", with " Is another keyboard on?" if it isn't ASCII;
  - Settings: "Vim mode", under it "Help › Markdown & Shortcuts lists the keys."
- A message stays until the next key, and VoiceOver reads it. What isn't possible beeps once. Silent: Esc with nothing to end, and a motion at the end of its way.
- Tests never use `NSPasteboard.general`: `VimClipboard.init` has no default, and only `apple/Waymark` names it.
- After adding a file to the app: `xcodegen --spec apple/project.yml --quiet`. **Kit check:** `swift test --package-path apple/WaymarkKit`. **Mac build:** `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. **Phone build:** the same with `-scheme WaymarkPhone -destination 'generic/platform=iOS Simulator'`. **Tauri check:** `pnpm --dir app test && pnpm --dir app build`.
- Checks by hand use a copy with its own bundle id and `--data-dir` in the scratchpad, never `app.waymark.mac`.
- Commits end with:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **Telex:** `dd` deletes a line, a sentence of composed words is one `u`, and Esc at the end of a word loses no letter (Task 5).
2. **A change by sync or an agent** while inserting, between `d` and `w`, or under a selection: cursor and mode stay, and `u` never mixes the two (Task 5).
3. **An undo group left open** by another note, a closed window, a lock, Vim switched off or a click in the title: ⌘Z works in the title afterwards and nothing throws (Tasks 5, 6).
4. **Selections Vim didn't make:** ⌘A then `d`, Find, a drag, ⌘B, what undo selects (Tasks 4, 5).
5. **A locked note's text after the lock** in `p`, `.`, the search or the clipboard (Tasks 5, 7).

---

### Task 1: The shared cases

**Files:** create `app/src/test/cases/vim.json`, `app/src/lib/vimCases.test.ts`

**Interfaces:**
- Produces: a list of `{ name, before, keys, after, register? }`.
  - ‸ is the cursor. `keys` has one key per entry in Vim's names (`"d"`, `"<Esc>"`, `"<C-r>"`, `"<CR>"`); an entry that starts with `type:` is text typed while inserting.
  - `register` is what the unnamed register holds at the end. Every case ends in Normal mode.

- [ ] **Step 1: Write the test** `the shared Vim cases`, with `test.each` over the file: an `EditorView` with `vim()` and `history()`, `Vim.resetVimGlobalState_()` before each, keys through `Vim.handleKey(cm, key, 'user')`, `type:` as `userEvent: 'input.type'` (as `editorKeys.test.ts` does). It compares text, cursor and register.
- [ ] **Step 2: Write the cases.** Each motion, operator, text object and command of the design plain, with a count where one counts, and at the start or end of the text or line; Vietnamese (composed and decomposed), Japanese and a simple emoji among them. A case is shared only if Vim's own help and the library agree on it. Never `j`, `k`, `+` or `-`: without a layout, as in Vitest, the library runs to the first or last line, so `dj` there deletes everything. No `R`, window motions or `/` either. These are among them (tried with the installed 6.4.0; ⏎ is a line break, ‹x› is typed):
  ```
  one two ‸three⏎four     dw            one two‸ ⏎four
  ‸one two                cw‹x›Esc      ‸x two
  a⏎b‸c                   dd            ‸a
  a⏎‸b⏎c⏎d                2ddp          a⏎d⏎‸b⏎c
  ab‸c d                  D             a‸b
  a‸b cd⏎ef⏎gh            v2Gd          a‸f⏎gh
  a‸b⏎cd⏎ef⏎gh            V2Gd          ‸ef⏎gh
  a "b ‸c" d              da"           a ‸ d
  a⏎⏎‸b⏎c⏎⏎d              dap           a⏎⏎‸d
  one two  ‸three         daw           one tw‸o
  ‸ab                     3i‹x›Esc      xx‸xab
  a ‸b⏎c⏎d                cw‹x›Esc2G.   a x⏎‸x⏎d
  - a‸b                   o‹x›Esc       - ab⏎‸x
  foo ‸bar baz            yiwwviwp      foo bar ba‸r
  one⏎‸two                db            ‸two
  a⏎  - ‸b                <<            a⏎‸- b
  ‸Tiếng Việt hay         wdw           Tiếng ‸hay
  ```
- [ ] **Step 3:** Run `pnpm --dir app test -- vimCases`. Expected: PASS. A case that fails is wrong, or it is one where the library isn't Vim: leave that out and add it to Task 2's list.
- [ ] **Step 4: Commit** `test: shared cases for Vim's keys`.

### Task 2: The engine: Normal and Insert

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/VimEngine.swift` (state, keys, operators), `VimText.swift` (characters, words, motions and text objects as functions over `NSString`)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/VimCaseTests.swift`, `VimEngineTests.swift`

**Interfaces:**
- Consumes: `TextCommand`, `indentList`.
- Produces, without AppKit:
  ```swift
  public enum VimMode: Sendable { case normal, insert, replace, visual, visualLine }
  public enum VimKey: Hashable, Sendable {
      case text(Character), ctrl(Character), esc, enter, backspace, delete, tab, backtab
      case left, right, up, down, home, end, pageUp, pageDown
      init?(name: String)                            // as in vim.json
  }
  public struct VimRegister: Equatable, Sendable { public var text: String, lines: Bool }
  @MainActor public protocol VimScreen {
      var visible: NSRange { get }                   // whole lines that are in view
      func displayLine(from: Int, by: Int) -> Int    // gj, gk
      func page(from: Int, by: Double) -> Int        // ⌃D: 0.5, ⌃B: -1
  }
  public enum VimScroll: Equatable, Sendable { case top, middle, bottom, pages(Double) }
  public enum VimAsk: Equatable, Sendable { case undo(Int), redo(Int), prompt(Character), leave(forward: Bool), scroll(VimScroll) }
  public struct VimAnswer: Equatable, Sendable {
      public var command: TextCommand?               // the edit and the selection after it; an edit of nothing moves
      public var copy: VimRegister?, ask: VimAsk?
      public var message: String?, beeps = false
  }
  @MainActor public struct VimEngine {
      public init()
      public private(set) var mode: VimMode
      public private(set) var pending: String        // "d2", "⌃O"
      public private(set) var cursor: Int            // the character the block is on
      public private(set) var selection: NSRange     // what the text view is to show
      public private(set) var found: String?         // what to highlight
      /// Nil: not Vim's, the text view gets it.
      public mutating func key(_ key: VimKey, in text: NSString, screen: any VimScreen, register: () -> VimRegister?) -> VimAnswer?
      /// The selection changed without the engine, or text did. The selection to set instead.
      public mutating func adopt(_ selection: NSRange, in text: NSString, collapsing: Bool = false) -> NSRange
  }
  ```

- [ ] **Step 1: Write the failing tests.** A small driver applies each `command` to a string and keeps `copy` as the register.
  - `VimCaseTests.theSharedCases`: all of `vim.json`, found as `TableCommandTests` finds its file. Cases with `v` or `V` wait for Task 4: skip them by that key.
  - `verticalMotions`, which can't be shared: `j`, `k`, counts, `$jj` keeps the end, the column over a short line and in a line with emoji; `dj`, `dk`, `y2j`, `>j`; `.` after `j`.
  - Where the library isn't Vim:
    - `aCharacterIsNeverSplit`: `x`, `l`, `r` and `~` over a family emoji, a flag and a decomposed "ế" take all of it; `x` on the last character before CRLF leaves the break.
    - `whatFindsNothingChangesNothing`: `dfz`, `dj` on the last line, `di(` outside brackets, `d%` without one: no edit, no copy, back to Normal with nothing pending.
    - `wholeLinesByMotion`: `d}` from the first word of a paragraph takes its lines and leaves no empty one.
    - `onlyListItemsAreIndented`: `>>` on `- a` gives `  - a`; on a paragraph, heading or table row nothing, with the message; `>j` over an item and a paragraph moves the item only.
  - `windowMotions` with a fake screen: `H` `3H` `M` `L`; `dL` takes whole lines; ⌃D asks to scroll `.pages(0.5)` and moves to `page`; `gj` uses `displayLine`; `zz` `zt` `zb`.
  - `dot`: after `3ix<Esc>`, `A`, `cw`, `o`, `>>`, `p`, `~`, `J`; with a count; only what was typed since the caret last moved by hand; never `u`, `y` or a motion.
  - `replaceMode`: `R`, Esc, `.` types over as many characters again, never over a line break.
  - `oneCommandWhileInserting`: `i`, ⌃O, `D` is back in Insert; `pending` was "⌃O".
  - `insertLeavesTheRest`: letters, ↩, Tab, ⌃A, ⌃K in Insert are nil.
  - `keysItDoesNotHave`: each message of Global Constraints, `beeps` true, nothing pending afterwards. `"+` and `"*` before `y`, `d` and `p` change nothing; `"a` gives its message.
  - `adoptInNormal`: a caret behind a line's last character moves onto it; an offset past the end is clamped; `d`, `adopt` for a change elsewhere, `w` still deletes a word.
  - `aLongNoteIsQuick`: 1,000 `j` in 5,000 lines of 60 letters, and 1,000 `w`, each under 1 second in a debug build.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter Vim`. Expected: FAIL, `cannot find 'VimEngine' in scope`.
- [ ] **Step 3: Implement.**
  - A command is read as `["register] [count] operator [count] motion|object`; counts multiply.
  - Words: letters with their marks, digits and `_` are one kind, other visible characters another, blanks the third.
  - The column `j` and `k` want is counted in characters and forgotten by any other key; `$` keeps to the end.
  - One answer is one edit, over the smallest range: `J` replaces the break and the blanks, `gu` the covered text. Counts of an insert come with Esc.
  - The typed text for `.` lies between where inserting began and as many units before the end as there were then. `adopt` starts it anew.
  - `v`, `V`, `gv`, `/`, `?`, `*`, `#`, `n`, `N` and `:` are Task 4's.
- [ ] **Step 4:** Run the same command, then the phone build. Expected: PASS, no errors.
- [ ] **Step 5: Commit** `feat(apple): a Vim engine for Normal and Insert mode`.

### Task 3: The block caret and the screen

**Files:** create `apple/WaymarkKit/Sources/WaymarkKit/VimLayout.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/VimLayoutTests.swift`, both in `#if os(macOS)`

**Interfaces:**
- Consumes: from Task 2, `VimScreen` and `VimScroll`.
- Produces:
  ```swift
  @MainActor public final class VimLayout: VimScreen {
      public init(_ textView: NSTextView)
      public func scroll(_ scroll: VimScroll, cursor: Int)
      /// The cell of the character at `offset`, and its baseline, in the text view.
      func cell(at offset: Int) -> (frame: CGRect, baseline: CGFloat)?
  }
  @MainActor public final class VimCaret: NSView {      // a subview of the text view; takes no clicks
      /// Nil hides it. `active`: the text has the keyboard.
      public func show(at offset: Int?, active: Bool, in layout: VimLayout)
  }
  ```

- [ ] **Step 1: Write the failing tests** in a window nobody sees, as `aTableCommandShowsTheCaret` has it.
  - `aCellIsAsWideAsItsCharacter`: "i" is narrower than "W"; a decomposed "ế" and a family emoji are one cell; on a line break, an empty line, a tab and at the end of the text it is 0.6 of the font size; a wrapped line's second row has its own `y`.
  - `aCellIsAsHighAsItsLetters`: with `lineHeightMultiple` 1.65 it is the font's ascent and descent around the baseline, and in a 24 pt heading that font's.
  - `theCaretLaysOutOnlyItsLine`: in 5,000 lines, `cell(at:)` in line 4,900 takes under 50 ms.
  - `pages`: `page(from:by: 0.5)` lands on the line half a window further, also over a line with 300 pt of `paragraphSpacing`, and stops at both ends; `scroll(.pages(0.5))` moves the view as far; `.top`, `.middle`, `.bottom` put the cursor's line there.
  - `visible` has only lines wholly in view, or the one line there is.
  - `displayLine` goes to the next row of a wrapped line and then to the next line.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter VimLayoutTests`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `cell`: `enumerateTextSegments(in:type:options:)` over the character, after `ensureLayout` for that range only. Never from the start of the document, as the editor's `fragment(at:)` does.
  - `displayLine`: set the caret, `moveDown(nil)` or `moveUp(nil)`, read it back.
  - The caret fills its cell with `labelColor` and draws the character over it in `textBackgroundColor`, whatever colour it has in the text (a closed block's is clear). Not `active`: the fill is `tertiaryLabelColor` and the character `labelColor`.
- [ ] **Step 4:** Run it again. Expected: PASS. **Step 5: Commit** `feat(mac): Vim's block caret and window motions`.

### Task 4: The engine: Visual, search and `:`

**Files:** create Kit `VimCommand.swift`; modify `VimEngine.swift`, `VimText.swift`; tests `VimCaseTests.swift` (no skips), `VimEngineTests.swift`, new `VimCommandTests.swift`

**Interfaces:**
- Produces:
  ```swift
  extension VimEngine {
      public mutating func search(_ words: String, backwards: Bool, in text: NSString) -> VimAnswer
      public mutating func cancelPrompt()            // forgets a waiting operator
      public mutating func clearFound()              // :noh
  }
  public func vimMatches(_ words: String, in text: NSString, range: NSRange) -> [NSRange]
  public enum VimCommand: Equatable, Sendable { case save, close, saveAndClose, open(String), openTab, clearFound }
  public func vimCommand(_ line: String) -> Result<VimCommand?, VimMessage>   // struct VimMessage: Error { text }
  public func vimTitles(_ typed: String, in notes: [NoteSummary]) -> [NoteSummary]
  ```

- [ ] **Step 1: Write the failing tests.**
  - `theSharedCases` with nothing skipped.
  - `visual`: `v` and `V` switch and end each other; `d c y x s r J p u U ~ > <`, text objects, `f`, `gg`, counts; `Vc` leaves the next line alone; `selection` in Visual Line has no last break, `copy` has; `vj`, `Vj`, `vk`; `v` onto an empty line takes its break; `gv` after `p` replaced it.
  - `adoptInVisual`, by the mode and the selection that comes. Normal: not empty is Visual with the cursor on its last character, or with `collapsing` Normal on its first. Visual: empty is Normal; with one end as before the cursor is at the other; with both moved it is at the same end as before. Insert and Replace stay.
  - `search`: `/` asks for the prompt; `d/two↩` deletes up to it; in Visual it extends; "tiếng" finds the decomposed one; `Word` minds capitals, `word` doesn't; `[[` and `- [ ]` are found as they are; past the end it goes on at the top; `n`, `N`, `3n`; "Not found: zz" leaves the cursor and cancels the operator; `*` and `#` take whole words; `clearFound` keeps what `n` looks for.
  - `VimCommandTests`: `w[rite] q[uit] wq x[it] e[dit] sp[lit] vs[plit] noh[lsearch]`, also with `!`; `:e  Two words ` is `open("Two words")`; `:e` and `:e!` give "Type a title after :e"; `:foo`, `:3` and `:wa` give E492; `:s/a/b/` and `:%s/a/b/` "Not in Waymark: :s"; an empty line is nil.
  - `titles`: for "encr", the whole title first, then those that start with it, then those that contain it, in the order of the `[[` list, 8 at most; no Trash, template or untitled note; two notes with one title, and a locked one, are there.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter Vim`. Expected: FAIL.
- [ ] **Step 3: Implement.** Searching is `NSString.range(of:options:)`, with `.caseInsensitive` unless a capital was typed and without `.literal`. `:` in Visual ends it.
- [ ] **Step 4:** Run it again. Expected: PASS. **Step 5: Commit** `feat(apple): Vim's Visual mode, search and commands`.

### Task 5: Keys, undo and the clipboard

**Files:**
- Create: Kit `VimKeys.swift`, `VimClipboard.swift`, `VimKeysTests.swift`, all in `#if os(macOS)`
- Modify: `TableKeys.swift`

**Interfaces:**
- Consumes: Tasks 2 and 3, `singleEdit`, and Task 4's `search`, `cancelPrompt`, `clearFound` and `vimMatches`. Tests that need Visual mode pass once Task 4 is merged.
- Produces:
  ```swift
  /// What comes next is an undo step of its own. `runTable` and the coordinator's `lineUp` each write this out today.
  @MainActor public func startUndoStep(in tv: NSTextView)

  @MainActor public final class VimClipboard {
      public init(_ pasteboard: NSPasteboard)
      func copy(_ r: VimRegister, locked: Bool)
      func paste() -> VimRegister?
      public func forgetLocked()
  }
  @Observable @MainActor public final class VimKeys {
      public struct Status: Equatable { mode: VimMode, pending: String, message: String?, line: Int, column: Int }
      public private(set) var status: Status
      public private(set) var prompt: Character?     // ":", "/" or "?" while its field is open
      public init(clipboard: VimClipboard)
      public var isLocked: () -> Bool                // the note is a locked one
      public func attach(_ tv: NSTextView)           // a new engine
      public func detach(_ tv: NSTextView)           // nothing if another view was attached since
      public var isInserting: Bool
      public func keyDown(_ event: NSEvent) -> Bool  // true: taken
      public func escape() -> Bool                   // cancelOperation, handed on by an input method
      public func willChange()                       // the delegate's shouldChangeText
      public func didChange()                        // textDidChange, and after undo and redo
      public func selectionChanged()
      public func composing(_ body: () -> Void)      // around setMarkedText
      public func typedOver(_ s: String)             // Replace: after insertText
      public func aside(_ body: () -> Void)          // a change that isn't typing: menus, table keys, reloads
      public func focusChanged()
      public func placeCaret()                       // on layout
      public func say(_ message: String, beeps: Bool = false)
      public func closePrompt(search words: String?) // nil: cancelled
      public func matches(in range: NSRange) -> [NSRange]
      public var onFound: (() -> Void)?              // the highlight changed: style the note again
  }
  ```

- [ ] **Step 1: Pin AppKit's undo first.** `aGroupStaysOpenOverEvents`: after a change in the same event, `startUndoStep`, `groupsByEvent = false`, `beginUndoGrouping()`, text inserted in three turns, `endUndoGrouping()`: one `undo()` takes back the three and not the change before. If AppKit closes the group anyway, give the editor an `UndoManager` of its own with the delegate's `undoManager(for:)`, with Vim on or off, and say so in the design.
- [ ] **Step 2: Write the failing tests** on a page like `TableKeyTests.Note` that calls the hooks as Task 6 will, with real `NSEvent`s and an `NSPasteboard(name:)` with a UUID.
  - `normalKeysNeverReachTheInputMethod`: `d`, `d` are taken, nothing is marked, the line is gone; while inserting they aren't taken.
  - `escWhileComposing`: with "đo" marked, Esc isn't taken and `escape()` is false; once "đỏ" is in, `escape()` is true and the mode Normal, with "đỏ" kept; if the input method keeps Esc, the next is taken.
  - `oneStayIsOneStep`: `i`, a letter, a composed word, ↩, another word, a ⌫, each in its own turn, Esc, `x`. The first `u` undoes `x`, the second all that was typed, then `canUndo` is false; ⌃R twice; the same with ⌘Z. Also `cw`, `3o` and `R` with their typing.
  - `nothingTypedIsNoStep`: `i`, Esc; and a composition that is cancelled: `u` takes back the change before.
  - `undoWhileInserting`: ⌘Z takes back what was typed and stays in Insert; typing after it is a new step.
  - `aChangeFromElsewhere`: `aside` puts a line in at the top between typing "ab" and "c": three `u`, one change each, and the mode stays; with `d` waiting; in Visual the same words stay selected.
  - `movingTheCaret` while inserting starts a new step; `.` repeats only what came after.
  - `theUndoListIsLeftAsItWas`: after typing, each of `detach`, `attach` with another view, `focusChanged` away: `groupsByEvent` is true, `groupingLevel` 0, and another target can register and undo.
  - `undoNeverSelects`: `dw` then `u`, and a deleted selection then ⌘Z: Normal, on the first character that came back; a change further up moves the cursor there.
  - `selections`: ⌘A then `d` empties the note; `aside` that selects (⌘K) in Normal collapses to its start.
  - `keysAsTheyCome`: ⌃[ and Esc; ⌃D by letter; arrows; "[" typed with ⌥ is `[`; a dead `^` (`characters` empty) is `^`; ⌘S, ⌘← and F5 are never taken; a view that isn't editable takes none; Tab and ⇧Tab in Normal go to the next and previous key view, as `selectNextKeyView` does.
  - `clipboard`: `yy` writes the line with its break; `dd`, `p` never reads the pasteboard (count the reads); after another writer `p` does, as lines if it ends with a break; no text gives "Nothing to paste".
  - `aLockedNoteLeavesNothing`: with `isLocked`, the pasteboard also has `org.nspasteboard.ConcealedType`; `forgetLocked()` empties it and what is held, but not what someone else copied since or what came from another note.
  - `status`: "Ln 2, Col 3" behind a family emoji and one letter, after an edit above, `G` and `gg`; in Visual `pending` is "2 words" or "3 lines".
  - `aHeldJ`: 1,000 presses in 5,000 lines, with a layout, under 5 seconds in a debug build.
- [ ] **Step 3:** Run `swift test --package-path apple/WaymarkKit --filter VimKeysTests`. Expected: FAIL.
- [ ] **Step 4: Implement.**
  - `keyDown` returns false at once with ⌘, a function key, or marked text. The text is `character`s: `event.characters`, or `charactersIgnoringModifiers` when that is empty and ⌥ is up.
  - `willChange` opens the group with the first change, not on `i`. It does nothing inside `composing`, during undo and in `aside`, which closes an open group first.
  - The cursor after undo and redo is `singleEdit` of the texts before and after.
  - The selection the engine set is not a change: compare with `engine.selection`.
  - The text view's own caret is hidden with `insertionPointColor = .clear` outside Insert and Replace, and put back by `detach`.
  - The line number counts breaks between the last cursor and this one, and from the top after an edit.
  - A locked copy uses `prepareForNewContents(with: .currentHostOnly)`. `changeCount` tells whose text is on the pasteboard. An empty read with `accessBehavior == .alwaysDeny` (macOS 15.4) gives macOS's message.
  - Mode changes are posted as `announcementRequested`: "Normal mode", "Insert mode"…
- [ ] **Step 5:** Merge Task 4 and run the Kit check. Expected: PASS, `TableKeyTests` unchanged. **Step 6: Commit** `feat(mac): Vim's keys on a text view`.

### Task 6: Vim in the editor

**Files:**
- Create: `apple/Waymark/VimBar.swift`
- Modify: `Editor/MarkdownTextView.swift`, `Editor/StyledEditor.swift`, `NoteDetailView.swift`, `Settings/SettingsView.swift`

**Interfaces:**
- Consumes: Tasks 3 and 5.
- Produces: `StyledEditor.vim: VimKeys? = nil`; `EditorController.vim: VimKeys`; `VimBar(vim:)`.

- [ ] **Step 1: Connect it.**
  - `MarkdownTextView.vim`: `keyDown` and `cancelOperation` ask it before `super`; `setMarkedText` runs in `composing`; `insertText` tells `typedOver`; in Replace ⌫ only moves left; `becomeFirstResponder`, `resignFirstResponder` and the window's key state tell `focusChanged`.
  - Coordinator: `willChange` in `shouldChangeTextIn`, `didChange` in `changed`, `selectionChanged` in `selected()` behind its guard, which waits for a drag and an input method. `placeCaret` on layout and after a restyle.
  - `aside` goes around `take`, `lineUp`, the table keys and menu, `EditorController.run`, a clicked checkbox and `insertImages`. `lineUp` uses `startUndoStep`.
  - `complete(nil)` after `[[` only if `vim?.isInserting ?? true`.
  - `style(_:)` adds `matches(in:)` after the Markdown runs and before `blocks.style`: `findHighlightColor` with black text. `onFound` is `restyleAll`.
  - `updateNSView` attaches or detaches when the switch changes. `dismantleNSView` detaches before `forgetUndo()`.
  - `isLocked` reads the note's flag from `library.allNotes`.
- [ ] **Step 2: Build the bar** under `StyledEditor`, only with Vim on: 30 pt, the mockup's colours, 12 pt fixed-width; mode, message, pending, "Ln, Col". VISUAL LINE has VISUAL's colours, REPLACE those of INSERT. Only it reads `status`: if `NoteDetailView`'s body did, every key would build the editor's view again. One accessibility element: "Vim, Normal mode, line 8, column 34".
- [ ] **Step 3: Settings › Editor:** the switch with its line.
- [ ] **Step 4:** Run `xcodegen --spec apple/project.yml --quiet`, the Kit check and the Mac build. Expected: PASS, no errors.
- [ ] **Step 5: Check by hand** in a scratchpad vault, light and dark:
  - the block on a heading, code, a checkbox, an emoji, a wrapped line, an empty line, the end of the note; no second caret; faded while Find or another window has the keyboard;
  - `j` and `k` through a table, a diagram, a formula, a picture and a recording, held down; edit a cell, leave with `j`: it lines up, `u` takes only that back, `u` again the edit;
  - while inserting: click the title, type, ⌘Z; another note; Vim off and on; Lock Now; an agent's edit; the same note in a second window;
  - Instruments, release build, 5,000 lines with 50 tables: a held `j` against the limit; the number goes into the commit message.
- [ ] **Step 6: Commit** `feat(mac): Vim mode`.

### Task 7: The `:` line

**Files:** modify `VimBar.swift`, `NoteDetailView.swift`, `StyledEditor.swift`, `Commands.swift` (`openTab`), `RootView.swift`, `WaymarkApp.swift`, Kit `Browser.swift`, `Library.swift`; test `apple/WaymarkKit/Tests/WaymarkKitTests/VimFlowTests.swift`

**Interfaces:**
- Produces:
  - `Browser.focusesText: Bool`: the next editor built in this window takes the keyboard, once.
  - `Library.tabFocusesText`, set by `openTab(_:note:focus: Bool = false)` and claimed with `tabRequest`.
  - `Library.onLock: (() -> Void)?`, called in `refresh()` where `renderer.drop()` is.
  - `VimBar(vim:notes:run:)` with `run: (VimCommand) async -> String?`; what comes back is shown in the bar.

- [ ] **Step 1: Write the failing tests** with a temporary vault: `onLockRunsOnceWhenKeysGo`; `focusesTextIsForOneEditor`, also after a locked note's password; `saveNowSaysHowItWent`: `saveError` is set after `saveNow()` when the vault can't write, and nil after the next one that can.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter VimFlowTests`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - The field is an `NSTextField` in the bar after its `:`, `/` or `?`. Its delegate's `doCommandBy` has ↩, Esc, Tab, ⇧Tab, ↑, ↓, and ⌫ in an empty field, which cancels. Losing the keyboard cancels. Closing gives the text the keyboard back, in the mode it had.
  - `:e ` shows `vimTitles` above the bar as in the mockup, each with its notebook, the first chosen; ↩ opens the chosen one by id. No row: "No note called “…”".
  - `Library.saveNow()` today keeps an old error, because `if let` skips the nil of a good save. It takes over what the core says, nil too, then calls `keepUnsavedError()`.
  - Commands: save is `library.saveNow()`, then "Saved" or "Couldn't save: " with `saveError`; close is `window.performClose(nil)`; open is `focusesText = true` and `browser.show(id)`; `:sp` and `:vs` flush, then `openTab` with the note and `focus: true`.
  - `EditorController.vim` uses one app-wide `VimClipboard(.general)`. `onLock` and quitting call `forgetLocked()`.
- [ ] **Step 4:** Run the Kit check and the Mac build. Expected: PASS, no errors.
- [ ] **Step 5: Check by hand:** each command, also with a note that can't be saved; `:e` and `/` with Telex; `:e` with two notes of one name and with a locked one; ⌘V in the field; a click elsewhere while it is open; `:q` in the last window.
- [ ] **Step 6: Commit** `feat(mac): Vim's command line`.

### Task 8: Help, docs and the whole check

**Files:** `HelpWindow.swift`, `docs/vim.md`, `README.md`, `docs/architecture.md`, the design

- [ ] **Step 1: Help.** A part "Vim" in the help note, with Markdown tables: modes, motions, operators, text objects, commands, "Not supported: macros, marks, named registers, `:s`, block selection, plugins", Tab in Normal mode to leave the editor, and ruling 5 in two lines.
- [ ] **Step 2: Docs.** `docs/vim.md` gets a part "On the Mac": what isn't there, and rulings 3, 5, 8, 14 and 17; its first line no longer speaks of Windows and Linux only. README: the feature, Known limits, and the list below. `docs/architecture.md`: the Kit files. The design: status, "Calls made while building".
- [ ] **Step 3: List what only a person can check,** on macOS 15 and the newest. Windows and Linux: nothing, that app doesn't change.
  - Apple's Telex and VNI: "đẹp" then Esc: how many presses, and no letter lost; `dd`, `ff`, `aa` in Normal; a sentence then `u`; OpenKey or EVKey on and off; Japanese with candidates, Esc and ↩;
  - Esc in the `[[` list stays in Insert;
  - `p` of another app's text: macOS's question, then Allow and Don't Allow; Universal Clipboard to an iPhone, and nothing there from a locked note;
  - a German and a US International keyboard: `^`, `` ` ``, `~`, `[`, `{`;
  - holding `j` and `x` with "press and hold for accents" on;
  - ⌘F, ⌘G, replace, ⌘A, a double-click, a drag upwards, ⇧-click, dictation, the emoji window, in Normal and in Insert;
  - Tab and ⇧Tab out of the text and back;
  - VoiceOver: mode changes, messages, the bar, reading by letter and line in Normal.
- [ ] **Step 4: Run** the Kit check, the Mac and phone builds and the Tauri check. Expected: PASS.
- [ ] **Step 5: Commit** `docs: Vim mode on the Mac`.
