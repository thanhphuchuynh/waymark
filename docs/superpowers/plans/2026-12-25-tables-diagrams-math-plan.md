# Tables, Diagrams and Math Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Markdown tables, Mermaid diagrams and TeX formulas show as grids and pictures on the Mac, the iPhone and in the Tauri preview, offline. Tables get their own keys and menus on every platform, and columns line up when you leave a table you edited.

**Architecture:** The text stays plain Markdown; the Mac and iPhone editors only set attributes and draw. Finding blocks, editing tables, laying out grids and rendering pictures live in WaymarkKit, so both editors share one tested implementation. One pair of TypeScript modules in `app/` turns Mermaid and TeX into SVG and HTML: the Tauri preview calls them directly, and a script builds them into one checked-in file that WaymarkKit runs in a hidden, offline web view.

**Tech Stack:** Swift (WaymarkKit, TextKit 2, WebKit, Core Graphics; AppKit and UIKit), TypeScript (SolidJS, CodeMirror 6, `marked`, DOMPurify, Vite). Two new npm packages, Mermaid and KaTeX. No new Rust crate or Swift package, and no change to the core, FFI, sync or export.

**Spec:** `docs/superpowers/specs/2026-12-22-tables-diagrams-math-design.md`, with `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where the two differ (§5 agent edits, §7 shortcuts, §8 iPhone). Mockups, read only: `docs/design/waymark/MacTables.dc.html`, and screens 7, 8 and 9 of `docs/design/waymark/iPhoneNext.html`.

**Relies on two plans, both merged before this starts.** If a name changed while they were built, use the merged one.

| Plan | What this plan uses | Files both change |
|---|---|---|
| `2026-12-25-backlinks-history-plan.md` | `MarkdownTextView.footer` and its share of `fitBottom()` | Kit `Browser.swift`, `Library.swift`; Mac `MarkdownTextView.swift`, `StyledEditor.swift`, `Commands.swift`; iPhone `NoteView.swift`; Tauri `App.tsx`; `README.md`, `docs/architecture.md` |
| `2026-12-25-templates-plan.md` | `MDStyle.placeholder`, `placeholderRuns(_:in:)`, `StyledEditor.isTemplate`, `takeCaret` | Kit `MarkdownStyle.swift`, `Browser.swift`, `Library.swift`; Mac `StyledEditor.swift`, `Theme.swift`, `Commands.swift`, `HelpWindow.swift`; iPhone `PhoneEditor.swift`, `PhoneTheme.swift`, `NoteView.swift`; Tauri `EditorPane.tsx`, `App.tsx`, `App.test.tsx`; `README.md`, `docs/architecture.md` |

**Left out:**
- A grid in the Tauri source editor, and everything under the spec's Non-goals.
- PDF and HTML export. It can use the two TypeScript modules, `render.css` and `Renderer` as they are.
- Formulas and pictures inside the cells of a Mac or iPhone grid (ruling 14).

## New dependencies

Both are npm packages in `app/package.json`, pinned to the exact version. Task 12 also lists `@codemirror/commands` (MIT, `^6.11.2`) as a direct dependency, for `isolateHistory`: it is already installed and shipped through `codemirror`, so nothing is added to the app. Licences and sizes were read from the npm registry and the published packages on 2026-12-25.

| Library | Version | Licence | Size in the app | Why |
|---|---|---|---|---|
| `mermaid` | 13.0.0 | MIT. Its `THIRD_PARTY_NOTICES` adds BSD-3-Clause, ISC and MIT parts | 2.7 MB minified (0.9 MB compressed) | The spec names it. Nothing native draws Mermaid |
| `katex` | 0.19.1 | MIT, fonts included | 273 KB of JavaScript, 25 KB of CSS, 260 KB of fonts (20 `woff2` files) | The spec names it. Nothing native draws TeX |

- **Mac and iPhone:** `apple/scripts/build-render-js.sh` builds `render.js` (about 3 MB) and `render.css` (about 0.4 MB, fonts inlined as data) into WaymarkKit's resources. They are checked in, so Xcode needs no Node, and CI fails when they are out of date. Each app grows by about 3.4 MB.
- **Tauri:** Vite bundles both, about 3.2 MB. Mermaid is a separate worker file that loads when a preview first shows a diagram.
- **Why Mermaid 13 and not 12.4.1:** 13.0.0 came out on 2026-12-16, so it is young. But it draws without a DOM, so it can run in a worker that has no access to the app and can be stopped. It writes labels as SVG text, never HTML. Diagram text can't change its safety settings. It has no third-party runtime packages and is half the size (12.4.1 is 5.8 MB). Its docs call drawing without a DOM a beta, mostly for fonts and non-English text, so Task 1 first proves every diagram type and Vietnamese, Chinese and emoji labels.

## Rulings

Decisions made without asking. Task 13 copies them into the spec's "Calls made while building".

**Rendering**

1. The renderer is a `@MainActor` class in WaymarkKit, not an actor that returns `NSImage`: `WKWebView` belongs to the main thread, and the iPhone needs it too. The drawing itself happens in WebKit's own process. It returns a one-page PDF, which stays sharp at any size and which the PDF export can use.
2. Diagrams use `securityLevel: 'stricter'`, not the spec's `'strict'`: no web links either, since links in a picture can't be clicked. `deterministic: true` measures text with Mermaid's own tables, so a diagram has the same shape on every platform.
3. Mermaid always ends up in an `<img src="data:image/svg+xml;…">`, also in the hidden web view. Script in an SVG image never runs and it loads nothing.
4. A picture that takes over 5 seconds is given up, with "This took too long to draw." The worker or web view is thrown away and the next picture gets a new one.
5. Pictures are scaled down to the text column and to at most 2,000 points in height, never up.

**What opens, and what shows**

6. A block is open (shows its source) when either end of the selection is in it or touches its edge. ⌘A over a note leaves the blocks in the middle closed. A drag opens blocks only when the mouse button is released.
7. On the Mac the selection counts once the text has had the focus or the selection has moved, so a note that starts with a table opens with a grid. On the iPhone it counts while the keyboard is up. While the iPhone's find bar is visible, every block shows its source, because found text would otherwise be highlighted where nothing shows.
8. Clicking a closed block puts the caret in it: in the clicked cell, at the start of the first code line, or at the start of the formula. A link in a cell therefore needs a second click.
9. A closed inline formula shows no `$`. An open one shows its source with faded `$`.
10. Only a closed fence and a closed `$$` block count. While you type a new one, the rest of the note never flips to a diagram. `$$…$$` alone on one line is a block. `$$` in the middle of a line stays text.
11. A broken diagram or `$$` block shows its source with the library's one-line message in red under it. A broken inline formula shows its source in red, with no message.
12. While a picture is being made, the source shows as ordinary code. In an open diagram the last picture stays until the new one is ready.

**Tables**

13. Recognition is GFM's, checked against `marked` by a shared list of cases. On the Mac and iPhone a table must not be inside a list or a quote; there it stays source. A row with more cells than the header shows them all in the grid, so no text is hidden. The Tauri preview leaves them out, as GFM does.
14. Cells in the Mac and iPhone grid show bold, italic, strikethrough, code and links. Formulas stay as text, and images and recordings show as "[image]" and "[recording]". The Tauri preview renders them.
15. A table with more than 200 body rows is never shown as a grid and never lined up.
16. On the Mac the grid is as wide as the text column and cells wrap. On the iPhone cells wrap at 220 points, and a wider table scrolls sideways on its own.
17. ↩ adds a row below in any cell, because a line break inside a row would break the table. ↩ in the header adds the first body row. ↩ in an empty last row removes it and moves below the table, with one blank line between: GFM reads a line right under a table as a row. ↩ at the very start of a table is a normal line break. ⌥↩ stays a plain line break.
18. Tab puts the caret at the end of the cell's text and doesn't select it, so typing never replaces a cell by accident.
19. In the header, Add Row Above and Delete Row are off. So is Delete Column in a table with one column. Rows are deleted by you only: nothing removes a row that has text, except Delete Row.
20. "3×2" is three columns, a header and two empty rows, with the caret in the first header cell.
21. Add Row Below ⌥⌘↓ and Add Column Right ⌥⌘→ are in the approved mockup though not in the shared rules, and clash with nothing there. They are included.
22. The first time lining up touches a table it writes the outer pipes and fills in missing cells. Right-aligned cells are padded on the left, centred ones on both sides.

**Editing and saving**

23. Lining up is its own undo step, made on the next turn of the main loop after the caret leaves. Undo, redo, a reload (sync or an agent) and switching notes don't count as editing or leaving. So ⌘Z takes back the lining up, and leaving again doesn't redo it.
24. A save becomes several small edits when a change covers many lines. Today it is one replacement from the first to the last changed character. Two devices that line up the same table would each delete and insert all of it, and the merge would hold the table twice.
25. An agent's margin mark on a line that is closed moves to the block's visible line. Lining up a table counts as your edit to its lines, as typing in them does, so Undo for an agent's change there may no longer be offered.

**Privacy**

26. Pictures live in memory only: a cache of 200 in `Renderer`, plus the ones the open editor draws. When any note locks, the whole cache and the web view go, as `imageCache` does. The editor of that note is already torn down then, which drops its pictures and grids. A picture that finishes after the lock is thrown away.
27. In Tauri the caches of pictures and formulas are cleared and the worker is stopped where Vim's registers are cleared.

## What is rendered when

| Moment | Tables | Diagrams and formulas |
|---|---|---|
| A key is pressed | One scan of the note for blocks; only the open block and the edited paragraph restyle | Nothing |
| 600 ms after the last key | Nothing | The open diagram or block, once |
| The caret leaves a block | Lined up if you edited it, then the grid | From the cache, or requested now |
| A note opens | Grids at once | Cached ones at once, the others in order from the top, one at a time |
| A picture arrives | Nothing | Only its own lines restyle, never the whole note |

## Global Constraints

- Start from a branch that has both earlier plans merged. Floors: macOS 15 and iOS 18.
- Mermaid is exactly `13.0.0` and KaTeX exactly `0.19.1`, with no `^`. Besides these and the direct `@codemirror/commands`, no new package or crate.
- Nothing loads from the network: no CDN address, no remote script, style or font, and every request of the hidden web view is blocked.
- Mermaid options: `securityLevel: 'stricter'`, `deterministic: true`, `suppressErrorRendering: true`, `startOnLoad: false`, `output: { cssVariables: false }`, theme `default` or `dark`, limits at their defaults. KaTeX options: `trust: false`, `throwOnError: true`, `strict: 'ignore'`, `output: 'html'`, `maxSize: 50`, the default `maxExpand`, and a new `macros: {}` for each call.
- Error text comes from notes. Insert it as text, never as HTML, one line, at most 300 characters.
- Styling never changes a character. The only edits are the ones the person asks for and lining up, each one undo step.
- No text of a note in any log, file, default or WebKit store. The web view uses `WKWebsiteDataStore.nonPersistent()`.
- Speed, in the debug test build: `noteBlocks` on 10,000 lines with 100 tables under 50 ms; no call to the renderer or a `TableLayout` for a table that is unchanged.
- Values: re-render after 600 ms; time limit 5 s; cache 200; 200 rows; idle web view released after 30 s; cell padding 7 × 12 points; grid corner radius 8.
- Colours (light / dark): header row `#ecebe7` / `#303034`; lines `#e2e1dd` / `#38383c`; current row in the source `#dde8fb` / `#3a4a66`; source box `#f4f3f0` / `#2b2b2f`. Errors use the system red.
- Exact copy:
  - fence line: "mermaid" and "Show source", with " · " between them on the iPhone;
  - under an open table on the Mac: "Tab next cell · ⇧Tab previous · ↩ new row · Columns line up when you leave the table";
  - menu: "Insert Table" ⌥⌘T; "Table" with "Add Row Above", "Add Row Below" ⌥⌘↓, "Add Column Left", "Add Column Right" ⌥⌘→, "Align Column" (Left, Center, Right), "Delete Row", "Delete Column", "Line Up Columns" ⌥⌘L;
  - iPhone bar: "⇤ Cell", "Cell ⇥", "+ Row", "+ Column", "Align", "Line Up";
  - too slow: "This took too long to draw."
- Tests use temporary vaults (`tempVault()`, `keychain: false`, `--data-dir`), never the real vault, the OS keychain or the network. A loopback listener is allowed, to prove that nothing calls it. iPhone tests run only through `apple/scripts/phone-test.sh`. Never run `simctl` on another simulator.
- The Mac app has no unit test target, so logic goes into WaymarkKit and the Mac tasks end with a check by hand. Tell the user before a window opens, and use a scratchpad vault.
- Each commit message ends with:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **Two devices, or you and an agent, change the same table before they sync.** Every row is there once and both changes survive; at worst the padding is uneven. Test in Task 4.
2. **⌘Z after leaving a table.** The first press takes back only the lining up. It must not be lined up again when the caret leaves, and the next press takes back your typing. Tests in Task 6 (Swift) and Task 12 (Tauri).
3. **A diagram written to do harm** (from sync, an import or an agent): remote images, `javascript:` links, script, HTML labels, settings in its front matter, or one too heavy to draw. Nothing runs or loads, and typing and the next picture still work. Tests in Tasks 1, 5 and 11.
4. **The vault locks while pictures are being made.** None of them ends up in the cache, and unlocking draws them again. Tests in Tasks 5 and 11.
5. **Text that only looks like math or a table:** `$5 and $10`, a price in each cell of a table, `echo $HOME` in code, `a | b` in a sentence, `\|` and a pipe in a code span, a table on the last line with no line break after it. Shared cases in Tasks 2 and 3, used by both languages.

## Order and parallel work

| Wave | Tasks that can run at the same time, in separate worktrees |
|---|---|
| 1 | **1** (rendering modules and bundle) · **2** (finding blocks) · **4** (saving) |
| 2 | **3** (table commands, after 2) · **5** (Renderer, after 1) · **11** (Tauri preview, after 1 and 2) |
| 3 | **6** (blocks in the editor, after 3 and 5) · **12** (Tauri tables, after 3 and 11) |
| 4 | **7** then **8** (Mac) · **9** then **10** (iPhone) |
| 5 | **13** (docs, full suite) |

| Tasks | Shared files |
|---|---|
| 1, 2 and 4 | None |
| 3, 5 and 11 | None |
| 6 and 12 | None |
| 7–8 and 9–10 | None: the first pair is `apple/Waymark`, the second `apple/WaymarkPhone` |
| 11 and 12 | `app/src/App.tsx` and `App.test.tsx`, so 12 comes after 11 |

New Swift test files are picked up by `swift test` without a project change. `apple/Waymark.xcodeproj` is generated and not checked in, so new files there don't clash either.

---

### Task 1: The rendering modules and the Apple bundle

**Files:**
- Create:
  - `app/src/lib/renderMath.ts`, `app/src/lib/renderMermaid.ts` (+ `renderMath.test.ts`, `renderMermaid.test.ts`)
  - `app/src/apple/render.ts`: the entry for the Apple bundle
  - `app/katexFonts.ts`: a Vite plugin that keeps only the `woff2` address in each KaTeX `@font-face`
  - `app/vite.render.config.ts`, `apple/scripts/build-render-js.sh`
  - generated: `apple/WaymarkKit/Sources/WaymarkKit/Render/render.js`, `render.css`, `licenses.txt`, and `app/public/licenses.txt`
- Modify: `app/package.json`, `app/pnpm-lock.yaml`, `app/vite.config.ts`, `app/tsconfig.node.json`, `apple/WaymarkKit/Package.swift` (`resources: [.copy("Render")]`), `.github/workflows/ci.yml`, `.gitattributes` (the two generated files are `linguist-generated -diff`)

**Interfaces:**
- Produces:
  - `renderMath(tex: string, display: boolean): { html: string } | { error: string }`
  - `renderMermaid(source: string, dark: boolean): Promise<{ svg: string; width: number; height: number } | { error: string }>`
  - `mermaidOptions(dark: boolean)`: the options above
  - in `render.js`, a global `waymarkRender` with `draw(kind: 'mermaid' | 'inline' | 'block', source: string, dark: boolean): Promise<{ width: number; height: number; baseline: number } | { error: string }>`. It replaces the page's body with the picture at 0,0 and resolves once fonts and image are loaded. `baseline` is the distance from the picture's top, and equals `height` for a diagram or block. Text is 16 px.

- [ ] **Step 1: Write the failing tests** (node environment; no DOM).
  - `renderMermaid.test.ts`:
    - `every diagram type draws`: flowchart, sequence, class, state, ER, Gantt, pie, git graph, mind map, timeline: `svg` starts with `<svg` and both sizes are above 0;
    - `labels in other scripts are kept`: `Khởi động`, `開始` and `🙂` are in the SVG as text;
    - `the same source gives the same svg`;
    - `a mistake gives one line`: `graph TD\n  A -->` gives an `error` with no line break and the line number;
    - `nothing dangerous survives`, for sources with `click A "javascript:alert(1)"`, `click A call f()`, `A["<img src=x onerror=alert(1)>"]`, `A@{ img: "https://example.com/x.png" }`, and front matter that sets `securityLevel: loose` and `imageLabels: true`: the SVG has no `<script`, `<foreignObject`, `<image`, `javascript:` or `on…=` attribute, and no address with a scheme except the `xmlns` ones.
  - `renderMath.test.ts`: `x^2` gives `katex` HTML; `\frac{1}{` gives an `error` without the "KaTeX parse error: " prefix; `\href{javascript:x}{y}`, `\includegraphics{https://example.com/x.png}` and `\htmlStyle{color:red}{x}` leave no address, image or style of their own; `\def\a{\a\a}\a` gives an error; a `\gdef` in one call isn't known in the next.
- [ ] **Step 2:** Run `cd app && pnpm add -E mermaid@13.0.0 katex@0.19.1 && pnpm test -- renderMath renderMermaid`. Expected: FAIL, modules not found.
- [ ] **Step 3: Implement the two modules.** `renderMermaid` returns `shortMessage`, with " (line N)" added if it isn't in the text. If a diagram type or a label fails in 13.0.0, stop and report it: the version is a decision, not a detail.
- [ ] **Step 4: Build the bundle.** `vite.render.config.ts` makes one IIFE file with no dynamic imports, and one CSS file with the fonts as `data:` addresses. The script runs `pnpm install --frozen-lockfile`, builds, and copies the output and the licences: Mermaid's `LICENSE` and `THIRD_PARTY_NOTICES`, and KaTeX's `LICENSE`. It fails if `render.js` is over 4,000,000 bytes, or if `render.css` contains `url(` with anything but `data:`.
- [ ] **Step 5: CI.** In the `test` job, on macOS only: run the script, then `git diff --exit-code apple/WaymarkKit/Sources/WaymarkKit/Render app/public/licenses.txt`.
- [ ] **Step 6:** Run `cd app && pnpm test && pnpm build`, then `apple/scripts/build-render-js.sh` twice. Expected: PASS, and `git status` shows no change after the second run.
- [ ] **Step 7: Commit** `feat: offline Mermaid and KaTeX for every app`.

### Task 2: Find tables, diagrams and formulas

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/NoteBlocks.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/NoteBlockTests.swift`, `app/src/test/cases/blocks.json`
- Modify: `MarkdownStyle.swift` (`MDStyle.math(tex: String)`; `inlineRuns` becomes public), `apple/Waymark/Editor/Theme.swift`, `apple/WaymarkPhone/Editor/PhoneTheme.swift` (one case each: the monospaced font)
- Test: also `MarkdownStyleTests.swift`

**Interfaces:**
- Produces:
  ```swift
  public struct NoteBlock: Equatable, Sendable {
      public enum Kind: Equatable, Sendable { case table(Table), mermaid(source: String), math(tex: String) }
      public let range: NSRange      // whole lines, without the last line break
      public let kind: Kind
  }
  public struct Table: Equatable, Sendable {
      public enum Align: String, Sendable { case none, left, center, right }
      public struct Row: Equatable, Sendable { public let line: NSRange; public let cells: [NSRange] }  // trimmed cell text
      public let header: Row, delimiter: NSRange, aligns: [Align], body: [Row]
  }
  public func noteBlocks(_ text: String) -> [NoteBlock]
  public func inlineRuns(_ text: String, in range: NSRange) -> [StyleRun]
  ```
  - A formula gives three runs, like bold: `.mark`, `.math(tex:)`, `.mark`.
  - An empty cell's range has length 0, one space after its opening pipe.
- `blocks.json` is a list of `{ name, text, tables: [{ text, aligns, rows }], mermaid: [source], math: [tex], inline: [tex] }`, where `rows` holds the header and body cells as strings. Swift reads it by path from `#filePath`; Tauri imports it.

- [ ] **Step 1: Write the cases and the failing tests.** `everyCaseIsFoundAsListed` runs all of `blocks.json`:
  - tables: with and without outer pipes; all four alignments; `` `a|b` `` and `a \| b` in one cell; too few and too many cells; ended by an empty line, a heading or the end of the note; right under a line of text; a delimiter row with the wrong number of columns (no table); `a | b` in a sentence (no table); inside a fence (none);
  - Mermaid: `mermaid` and `Mermaid`, `~~~`, an unclosed fence (none), another language (none);
  - blocks of math: `$$` lines around two lines, `$$x$$` alone on a line, an unclosed `$$` (none), `$$` inside a fence (none);
  - inline: `$x$`, `$a+b$ and $c$`, `\$5$`, `$5 and $10`, `$ x$`, `$x $`, `$x$1`, `` `$x$` ``, `` `echo $HOME/$USER` ``, `$a_1$ and $b_2$` with no italics, `|$5|$10|` as two cells.

  Also `crlfAndEmojiOffsetsAreRight`, `scansTenThousandLinesUnder50ms`, and in `MarkdownStyleTests` `formulaMarksFade`.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter "NoteBlock|MarkdownStyle"`. Expected: FAIL.
- [ ] **Step 3: Implement.** `noteBlocks` is one pass over the UTF-16 text and shares the fence rules with `markdownRuns`. A line is looked at as a table only when the next line is a delimiter row. The inline formula, tried after code spans and before links, is
  `(?<![\\$])\$(?=[^\s$])((?:\\.|[^\\$\n])+?)(?<!\s)\$(?![\d$])`.
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): find tables, diagrams and formulas in a note`.

### Task 3: Table commands

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/TableCommands.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/TableCommandTests.swift`, `app/src/test/cases/table-commands.json`

**Interfaces:**
- Consumes: Task 2 `noteBlocks`, `Table`.
- Produces:
  ```swift
  public enum TableAction: String, CaseIterable, Sendable {
      case nextCell, previousCell, newRow, insertTable, rowAbove, rowBelow, columnLeft, columnRight
      case alignLeft, alignCenter, alignRight, deleteRow, deleteColumn, lineUp
  }
  /// nil: not in a table, or the action isn't possible there. An edit of nothing only moves the caret.
  public func tableCommand(_ text: String, selection: NSRange, _ action: TableAction) -> TextCommand?
  /// Lines up the table that contains `offset` and moves `selection` along. nil when nothing would change, or over 200 rows.
  public func lineUp(_ text: String, tableAt offset: Int, keeping selection: NSRange) -> TextCommand?
  func displayWidth(_ s: String) -> Int
  ```
- `table-commands.json` is a list of `{ name, action, before, after }`. `‸` marks the caret, and `after` is null when the result is nil. Task 12 runs the same file, so the file is where the behaviour is defined.

- [ ] **Step 1: Write the cases and the failing tests.** `everyCommandCaseGivesItsResult` runs the file. The first case, for `lineUp`:

  ```
  | Op | p99 |                    | Op           |    p99 |
  |---|---:|                      | ------------ | -----: |
  | apply_update | 1.9 ms |   →   | apply_update | 1.9 ms |
  | 日本 | 🙂 |                   | 日本         |     🙂 |
  ```

  And cases for:
  - `lineUp`: a table without outer pipes; missing cells filled in; extra cells kept as typed; `\|` and code spans kept; `:-:` becomes `:-:` in a 3-wide column and `:---:` in a 5-wide one; a table already lined up (null); 201 body rows (null);
  - `nextCell`: to the end of the next cell's text; from the header's last cell over the delimiter row; from the last cell a new row `|  |  |`; `previousCell` in the first cell (null);
  - `newRow`: from a middle cell; in the header; in an empty last row the row goes and the caret stands after one blank line; at offset 0 of the table (null); outside a table (null);
  - `insertTable`: in an empty note; with the caret inside a line of text (the line stays whole and the table goes below it, after a blank line); before other text (a blank line after the table);
  - `rowAbove`, `rowBelow`, `columnLeft`, `columnRight`: the text of every other cell stays the same byte for byte; `rowAbove` in the header (null);
  - `align…`: only the delimiter cell changes;
  - `deleteRow` and `deleteColumn`: where the caret lands; the header row and the only column (null).

  Also `displayWidthCountsCJKAndEmojiAsTwo` (`é` as two code points is 1, `👨‍👩‍👧` is 2, `Đ` is 1), and `crlfStaysCrlf`.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter TableCommand`. Expected: FAIL.
- [ ] **Step 3: Implement.** Each command is one `TextCommand` over the smallest whole lines it changes. Display width goes by character: 2 for East Asian wide and full-width characters and for emoji presentation, otherwise 1.
- [ ] **Step 4:** Run the same command. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): table commands and lining up`.

### Task 4: Save a wide change as small edits

**Files:**
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/TextDiff.swift`, `Browser.swift` (`send`)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/EditorSupportTests.swift`, `ReviewFixTests.swift`

**Interfaces:**
- Consumes: the bridge's `applyEdit(id:edits:baseVersion:)`, which already takes several ordered edits with offsets in the old text and merges them against `baseVersion`.
- Produces: `smallEdits(from old: String, to new: String) -> [TextEdit]`, empty when equal. `singleEdit` stays for reloads, which must be one undo step.

- [ ] **Step 1: Write the failing tests.**
  - `smallEditsRebuildTheText`: applying them from last to first gives `new`, for typing, a paste, a deletion, a new column in 50 rows, one emoji replaced by another that starts with the same surrogate, and 200 random pairs from a seeded generator;
  - `lineUpSendsOnlySpacesAndDashes`: every edit's inserted and removed text has only those characters;
  - `twoDevicesLineUpTheSameTable`: apply `smallEdits` for the same lined-up text twice with the same old `baseVersion`: each cell's text is there exactly once and the note still has four table lines;
  - `anAgentEditsACellWhileColumnsLineUp`: `update_note` through `agentCall` changes one cell; the line-up is then saved with the version from before: the agent's cell text and all other cells are there once;
  - `typingStaysOneEdit`: one changed line gives the same edit as `singleEdit`.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter "EditorSupport|ReviewFix"`. Expected: FAIL. `twoDevicesLineUpTheSameTable` must also fail when run with `[singleEdit(…)!]`, which shows the bug it guards against.
- [ ] **Step 3: Implement.** Take the lines between the common start and end. If both sides have the same number of lines and there is more than one, compare line by line with `CollectionDifference` over characters. Otherwise, or for a line over 2,000 characters or over 400 changed lines, use `singleEdit` (`ponytail:` a real line diff if merges of long pastes turn out badly).
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `fix(kit): a change across lines is saved as small edits`.

### Task 5: The renderer

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Renderer.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/RendererTests.swift`
- Modify: `Library.swift` (owns it; `refresh()` drops it), `apple/WaymarkKit/Tests/WaymarkKitTests/LockTests.swift`

**Interfaces:**
- Consumes: Task 1 `render.js`, `render.css`, `waymarkRender.draw`.
- Produces:
  ```swift
  @MainActor public final class Renderer {
      public enum Kind: String, Sendable { case mermaid, inline, block }
      public struct Key: Hashable, Sendable { public let kind: Kind, source: String, dark: Bool }
      public struct Drawing: @unchecked Sendable { public let page: CGPDFPage, size: CGSize, baseline: CGFloat }  // at 16 pt text
      public enum Outcome: Sendable { case drawing(Drawing), failed(String) }
      public init(draw: ((Key) async -> Outcome)? = nil)   // tests pass their own
      public var timeout: Duration = .seconds(5)
      public func cached(_ key: Key) -> Outcome?
      public func render(_ key: Key) async -> Outcome?     // nil: dropped by a lock meanwhile
      public func drop()
      public private(set) var drawn = 0, failed = 0
  }
  // in Library, lazy like `recorder`:
  public private(set) lazy var renderer: Renderer
  ```

- [ ] **Step 1: Prove the web view first.** Write `drawsADiagramAndAFormula`: a flowchart and `\frac{a}{b}` each give a page with a size above 0, and the formula's baseline lies inside it. This needs the hidden web view, the isolated script world and `pdf(configuration:)` to work under `swift test`. If they can't, stop and report before writing the rest.
- [ ] **Step 2: Write the other failing tests.**
  - `aMistakeGivesItsMessage` for both libraries;
  - `nothingIsLoaded`: start a listener on 127.0.0.1, render a diagram and a formula that name `http://127.0.0.1:<port>/x.png` in a label, a link, an image shape, front matter CSS and `\includegraphics`; no connection arrives within a second;
  - `aSlowPictureIsGivenUp`: with `timeout` at 1 ms the result is `.failed("This took too long to draw.")`, and after setting it back the next render works;
  - `theCacheAnswersAtOnceAndKeeps200`: with an injected `draw`, two requests for one key draw once, and the 201st key pushes out the one used longest ago;
  - `aPictureThatFinishesAfterALockIsNotKept`: call `drop()` while `draw` waits: `render` returns nil and `cached` is nil;
  - in `LockTests`, `lockNowDropsPictures`, with a locked note open.
- [ ] **Step 3:** Run `swift test --package-path apple/WaymarkKit --filter "Renderer|Lock"`. Expected: FAIL.
- [ ] **Step 4: Implement.**
  - One web view, made at the first request and released after 30 seconds without work; one picture at a time, in order. Failures are cached too. `drop()` empties the cache, throws the web view away and starts a new generation; a result from an older one is ignored. A crashed web process and a timeout also throw the web view away.
  - The page is a constant string loaded with `loadHTMLString(_, baseURL: nil)` and this policy: `default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:`.
  - `allowsContentJavaScript = false`. `render.js` is a `WKUserScript` in its own `WKContentWorld`, called with `callAsyncJavaScript` and the source as an argument, never put into code. No message handlers. A content rule list blocks every request, and the navigation delegate refuses everything but the first load.
  - The PDF has `allowTransparentBackground = true`.
- [ ] **Step 5:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 6: Commit** `feat(kit): an offline renderer for diagrams and math`.

### Task 6: Blocks in the editors

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/EditorBlocks.swift`, `TableLayout.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/EditorBlockTests.swift`

**Interfaces:**
- Consumes: Tasks 2, 3 and 5.
- Produces:
  ```swift
  #if canImport(AppKit)
  public typealias PlatformFont = NSFont
  #else
  public typealias PlatformFont = UIFont
  #endif
  extension NSAttributedString.Key { public static let wmBlock: NSAttributedString.Key }   // what a line draws

  public struct BlockLook {
      public var body: PlatformFont, mono: PlatformFont, width: CGFloat, dark: Bool
      public var scrollsWideTables: Bool     // iPhone
      public var hint: String?               // Mac: the line under an open table
      public var attributes: @MainActor (StyleRun, PlatformFont) -> [NSAttributedString.Key: Any]
  }

  /// One per editor. Every method that returns ranges names the lines to restyle.
  @MainActor public final class EditorBlocks {
      public init(renderer: Renderer, look: BlockLook, onChange: @escaping ([NSRange]) -> Void)
      public var look: BlockLook
      public var showsAllSource = false
      public var pause: Duration = .milliseconds(600)
      public func textChanged(_ text: String, byUser: Bool) -> [NSRange]
      public func select(_ selection: NSRange?, in text: String) -> [NSRange]   // nil: nothing is open
      public func style(_ storage: NSTextStorage, in range: NSRange)            // last, after every other run
      public var openTable: Table? { get }
      public func lineUpAfterLeaving(_ text: String, selection: NSRange) -> TextCommand?   // once per leaving
      public func caret(at point: CGPoint, in fragment: NSTextLayoutFragment) -> Int?      // closed blocks only
      public func wideTables() -> [(range: NSRange, layout: TableLayout)]
  }
  /// What a fragment draws for its line, and how far that reaches. Call `drawBlock` after `super.draw`.
  @MainActor public func drawBlock(_ f: NSTextLayoutFragment, at point: CGPoint, in context: CGContext)
  @MainActor public func blockBounds(_ f: NSTextLayoutFragment) -> CGRect?

  public final class TableLayout {
      public let size: CGSize, rowHeights: [CGFloat]
      public func draw(at point: CGPoint, in context: CGContext, dark: Bool)     // all rows, for the iPhone
      public func cell(at point: CGPoint) -> (row: Int, column: Int)?
  }
  ```

- [ ] **Step 1: Prove the layout first**, with an `NSTextContentStorage`, an `NSTextLayoutManager` and a 600-point container, no window:
  - `closedCodeLinesTakeNoRoom`: 100 hidden lines add less than 5 points;
  - `aGridRowIsAsTallAsItsTallestCell`: each row's fragment has the height `TableLayout` gives, within 0.5, also with a 2,000-character row;
  - `aClosedFormulaLeavesRoomForItsPicture`: the text after it starts one picture width after the text before it, within 0.5.

  The means: a 0.1-point clear font; line height for rows and hidden lines from the paragraph style's minimum and maximum, clipped to one line; for a formula `.kern` on its last character, and a minimum line height when the picture is taller than the line. Pictures go into `paragraphSpacing`, as images do. If one of these can't be made to work, stop and report.
- [ ] **Step 2: Write the other failing tests**, with a `Renderer` that has an injected `draw`:
  - `stylingNeverChangesTheText`, over all of `blocks.json`, open and closed;
  - `theBlockWithTheCaretIsOpen`: touching either edge, a selection with one end in it, a selection around it (closed), nil, `showsAllSource`;
  - `movingTheCaretRestylesOnlyWhatChanged`: from one table to another gives those two ranges; inside a table only the two rows, for the current row's tint;
  - `threeHundredFormulasAreDrawnOnceEach`: 300 different ones give 300 calls and the note settles; restyling everything makes no new call;
  - `anOpenDiagramIsDrawnOnceAfterThePause`, with a short `pause`: ten changes give one call, and the last picture shows until then;
  - `aBrokenDiagramShowsItsSourceAndMessage`, and the same for `$$` and inline (red, no message);
  - `onlyATableYouEditedLinesUp`: with `byUser: false`, or with no change, leaving gives nil; after typing it gives a command that keeps the new selection, and the second call gives nil;
  - `undoingALineUpDoesNotRedoIt`;
  - `aClickFindsItsCell`: a point in the second column of the third row gives the end of that cell's text; a click on a diagram gives the start of its first code line;
  - `anAgentsMarkMovesToTheVisibleLine`;
  - `tablesOver200RowsStaySource`;
  - `anUnchangedTableIsMeasuredOnce`, and `textChangedIsFastInALongNote` (10,000 lines, 100 tables, under 50 ms).
- [ ] **Step 3:** Run `swift test --package-path apple/WaymarkKit --filter EditorBlock`. Expected: FAIL.
- [ ] **Step 4: Implement.** `EditorBlocks` holds the pictures the note shows, so a full restyle never asks for one again. What each state draws:
  - closed table: the grid, one row per line, with the delimiter row hidden;
  - open table: the source in the monospaced font on the source box, the caret's row tinted, and `look.hint` under the last line;
  - closed diagram: the fence line drawn as "mermaid" and "Show source", the picture under it, the other lines hidden. Open: the source, and the picture under the closing fence;
  - closed `$$` block: the picture, centred, on the first line, the others hidden. Open: the source only;
  - closed formula: its picture on the text's baseline.

  Closed lines get their attributes set anew, which also removes image, recording, chip and link attributes from them. Column widths start from each cell's natural width; on the Mac they are stretched or shrunk to the column's width, shrinking the widest first. A `TableLayout` is kept per table source, width and font size, in this object only.
- [ ] **Step 5:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 6: Commit** `feat(kit): grids, diagrams and formulas over the note's own text`.

### Task 7: Mac: show tables, diagrams and math

**Files:**
- Modify: `apple/Waymark/Editor/StyledEditor.swift`, `Editor/MarkdownFragment.swift`, `Editor/MarkdownTextView.swift`, `apple/Waymark/HelpWindow.swift`

**Interfaces:**
- Consumes: Task 6, `library.renderer`.
- Produces: the coordinator's `blocks: EditorBlocks`, and `MarkdownTextView.closedCaret: ((NSPoint) -> Int?)?`, used by Task 8's right-click.

- [ ] **Step 1: Connect it.**
  - `restyle()` takes a list of ranges instead of one. Order: base, Markdown runs, template chips, agent lines, recordings, then `blocks.style`.
  - `textDidChange` calls `textChanged(_, byUser:)`, false during undo, redo and `take(_:)`. `textViewDidChangeSelection` calls `select`, sets `typingAttributes` to the base ones so new text never starts hidden, and does nothing while an input method is composing. Ruling 7 says when the selection counts.
  - A change of column width (where `placeImages()` looks at it now), of font size, or of light and dark updates `look` and restyles.
  - `mouseDown` with one click and no modifier keys, over a closed block, sets the selection from `caret(at:in:)`.
  - When a block above the caret opens or closes, scroll so that the caret's line keeps its place in the window.
  - The delegate's `textView(_:shouldSetSpellingState:range:)` returns 0 inside closed blocks, so no red dots show under a grid.
  - Quick Note and the help window (`browser == nil`) use the same code with the app's `library.renderer`. Help is read-only and never lines up.
- [ ] **Step 2: Help text.** Add a "Tables, diagrams and math" part with a small table, a short diagram, a formula, and the lines "Tab next cell · ↩ new row", "Insert Table ⌥⌘T" and "Line Up Columns ⌥⌘L".
- [ ] **Step 3:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. Expected: no errors. `find` the built app for `render.js`: it is there.
- [ ] **Step 4: Check by hand** in a scratchpad vault, with the network off:
  - each block, open and closed, against `MacTables.dc.html`, light and dark, at each line width and while the window is resized;
  - click a cell, a diagram, a formula; arrow keys into and out of each; ⌘F finds text in a closed table and opens it;
  - a wide table, a table next to an image, a recording card, a template with a chip in a table, a note that ends with a table (the Backlinks section stays below it);
  - type in a note with 50 tables, 30 diagrams and 5,000 lines: no delay you can feel;
  - an agent's edit in a table: tint and dot, Keep and Undo;
  - lock the vault with a diagram on screen, then unlock: it is drawn again.

  Save screenshots in the scratchpad.
- [ ] **Step 5: Commit** `feat(mac): tables, diagrams and math in the editor`.

### Task 8: Mac: edit tables

**Files:**
- Modify: `apple/Waymark/Editor/StyledEditor.swift` (keys, lining up, the menu, `EditorController`), `apple/Waymark/Commands.swift`

**Interfaces:**
- Consumes: Task 3 `tableCommand`, Task 6 `openTable`, `lineUpAfterLeaving`.
- Produces: `EditorController.inTable: Bool` (observed) and `EditorController.table(_ action: TableAction)`, which beeps when the command is nil.

- [ ] **Step 1: Build it.**
  - `applyCommand` with an edit of nothing only sets the selection, so Tab makes no undo step.
  - In `doCommandBy`: Tab and ⇧Tab try the table, then the list, then today's behaviour. `insertNewline` tries `newRow`.
  - Lining up runs as ruling 23 says, with `breakUndoCoalescing()` before and after.
  - Format gets a divider, "Insert Table" and the "Table" submenu, which is off unless `inTable`. The delegate's `textView(_:menu:for:at:)` puts the same submenu at the top of the context menu, with impossible items off. A right-click on a grid first moves the caret to that cell.
- [ ] **Step 2:** Run the build command from Task 7. Expected: no errors.
- [ ] **Step 3: Check by hand**:
  - make a table with ⌥⌘T, fill it with Tab and ↩ only, leave it with ↩ in the empty last row: it lines up and becomes a grid;
  - ⌘Z: only the lining up goes; leave again: it stays as it is; ⌘Z again: the typing goes;
  - every menu item from the menu bar and the context menu, each undone by one ⌘Z;
  - move through a table without typing: ⌘Z has nothing to undo and the note's date doesn't change;
  - type Japanese or Vietnamese with an input method in a cell, with Tab and ↩ in its candidate window;
  - ⌥⌘T, ⌥⌘L, ⌥⌘↓ and ⌥⌘→ do nothing in the title and search fields.
- [ ] **Step 4: Commit** `feat(mac): table keys and menus`.

### Task 9: iPhone: show tables, diagrams and math

**Files:**
- Create: `apple/WaymarkPhone/Editor/WideTableView.swift`, `apple/WaymarkPhoneUITests/TableTests.swift`
- Modify: `apple/WaymarkPhone/Editor/PhoneEditor.swift`, `Editor/PhoneFragment.swift`, `apple/WaymarkPhone/WaymarkPhoneApp.swift` (debug label)

**Interfaces:**
- Consumes: Task 6, `library.renderer`.
- Produces: `WideTableView: UIScrollView`, identifier `wide-table`. For UI tests, in debug builds with `-showRenders`, a label `renders` that reads "<drawn>/<failed>", made like `FakeRequestsLabel`.

- [ ] **Step 1: Write the failing UI tests.** Seed notes through `VaultStore`, as `LockedNoteTests` does.
  - `testPicturesAreDrawnOnThePhone`: a note with one good diagram, one formula and one broken diagram: `renders` reaches "2/1";
  - `testAWideTableScrollsAndOpens`: `wide-table` exists and scrolls sideways; tapping a cell opens the keyboard, the overlay goes, and typed text lands in that cell; hiding the keyboard brings the overlay back;
  - `testANoteWithPicturesIsSavedUnchanged`: open, scroll and leave the note; the stored text is byte for byte the same;
  - `testLockingRemovesATable`: a locked note with a wide table; Lock Now; no `wide-table` exists.
- [ ] **Step 2:** Run `apple/scripts/build-core.sh --ios && xcodegen --spec apple/project.yml --quiet && apple/scripts/phone-test.sh -only-testing:WaymarkPhoneUITests/TableTests`. Expected: FAIL.
- [ ] **Step 3: Implement** as in Task 7 Step 1, with these differences:
  - the selection counts only while the text view is first responder; `showsAllSource` follows `findInteraction?.isFindNavigatorVisible`, read on each layout pass, since the find bar changes the insets;
  - the tap recogniser also begins over a closed block, and moves the caret with `caret(at:in:)`;
  - `placeTables()` puts a `WideTableView` over each table that is wider than the column and near the visible part, and reuses views, as `placeCards()` does. `dismantleUIView` removes them;
  - if pictures don't draw while the web view is outside a window, `Renderer` puts its view into the key window on iOS, 1 × 1 point, behind everything and hidden from accessibility (then `Renderer.swift` is also in this task's files).
- [ ] **Step 4:** Run `apple/scripts/phone-test.sh`. Expected: `** TEST SUCCEEDED **`, and `xcrun simctl list devices | grep waymark-test` prints nothing afterwards.
- [ ] **Step 5: Commit** `feat(phone): tables, diagrams and math in the editor`.

### Task 10: iPhone: edit tables

**Files:**
- Modify: `apple/WaymarkPhone/Editor/FormattingBar.swift`, `Editor/PhoneEditor.swift`, `apple/WaymarkPhone/NoteView.swift`
- Test: `apple/WaymarkPhoneUITests/TableTests.swift`

**Interfaces:**
- Consumes: Tasks 3, 6 and 9.
- Produces: `EditorAction.table(TableAction)`, `FormattingBar.inTable: Bool`, `EditorHandle.insertTable: () -> Void`.

- [ ] **Step 1: Write the failing UI tests.**
  - `testTheBarChangesInATable`: the six buttons show with the caret in a table and the usual ones outside; **Cell ⇥** then typing fills the next cell; **+ Row**, **+ Column** and **Align › Right** change the text as in `table-commands.json`;
  - `testInsertTableFromTheMoreMenu`: the text has a header, a delimiter row and two empty rows, and the caret is in the first cell;
  - `testLeavingATableLinesItUpOnce`: type in a cell, tap below: the text is lined up; Undo gives back the typed text; tap in and out again: it stays;
  - `testReturnAddsARowAndThenLeaves`.
- [ ] **Step 2:** Run the command from Task 9 Step 2 without `build-core.sh`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - The table buttons replace the formatting row while `inTable`; Hide Keyboard stays at the end, and link suggestions still show above. "Align" is a menu with Left, Center and Right.
  - `shouldChangeTextIn` handles "\n" and "\t" in a table when nothing is being composed. ⇧Tab, ⌥⌘T and ⌥⌘L become key commands.
  - The text's edit menu gets a "Table" submenu with the items that aren't in the bar. It must keep hiding Share for a locked note.
  - "Insert Table" is in More, under "Add Photo". An edit of nothing only moves the caret. Hiding the keyboard counts as leaving the table.
- [ ] **Step 4:** Run `apple/scripts/phone-test.sh`. Expected: as in Task 9 Step 4.
- [ ] **Step 5: Commit** `feat(phone): table bar and commands`.

### Task 11: Tauri: diagrams and math in the preview

**Files:**
- Create: `app/src/lib/diagrams.ts` (+ `diagrams.test.ts`), `app/src/lib/mermaidWorker.ts`
- Modify: `app/src/lib/render.ts`, `app/src/components/Preview.tsx`, `app/src/theme.css`, `app/src/index.tsx` (KaTeX's stylesheet), `app/src/App.tsx` (`refreshLock` only), `app/vite.config.ts` (`worker: { format: 'es' }`)
- Test: `app/src/lib/render.test.ts`, `app/src/components/Preview.test.tsx`, `app/src/App.test.tsx`

**Interfaces:**
- Consumes: Task 1 modules, Task 2 `blocks.json`.
- Produces:
  - `diagrams.ts`: `type Diagram = { svg: string } | { error: string }`, `cachedDiagram(source: string): Diagram | undefined`, `drawDiagram(source: string): Promise<Diagram>`, `clearDiagrams(): void`
  - `render.ts`: `renderMarkdown(src: string, diagram?: (source: string, index: number) => Diagram | undefined): string`, still synchronous, and `clearMath(): void`

- [ ] **Step 1: Write the failing tests.** jsdom has no `Worker`, so tests pass a stand-in with `vi.stubGlobal`.
  - `render.test.ts`: every case of `blocks.json` gives the listed formulas, and `marked`'s own lexer finds the listed tables; `$x^2$` keeps KaTeX's classes and inline styles through DOMPurify, and `\sqrt{x}` its `<svg>`; a broken formula shows its source with class `math-error` and nothing else; a ready diagram is one `<img>` with a `data:image/svg+xml` address; a failed one is its code plus the message as text, also when the message holds `<img onerror>`; ```` ```js ```` is unchanged; `$x$` in code is unchanged.
  - `diagrams.test.ts`: one worker is used again; two calls for one source draw once; after 5 seconds (fake timers) the worker is terminated, the result is "This took too long to draw.", and the next call gets a new worker; `clearDiagrams()` while one is being drawn terminates it and nothing is cached; at most 200 are kept.
  - `Preview.test.tsx`: typing in the text around a diagram never asks for it again; typing in the diagram asks once, 600 ms after the last change, and shows the last picture until then; a locked note's diagram can't be dragged and has no context menu.
  - `App.test.tsx`, `a lock clears the pictures`: cache a diagram, add a note to the fake vault's `away`, emit `waymark://synced`: `cachedDiagram` returns undefined and the stand-in worker is terminated.
- [ ] **Step 2:** Run `cd app && pnpm test -- render diagrams Preview App`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - Formulas are a `marked` extension with Task 2's rule, kept in a map of 500 by source, and go through DOMPurify like everything else. The wrapper has `role="img"` and the TeX as `aria-label`.
  - Diagrams are put in after DOMPurify, on the elements it returned, as `wm-img` images are now. `drawDiagram` runs `renderMermaid(source, true)` in the worker.
  - Tables: a tinted header (`--bg-raise`) and `td, th` that follow the `align` attribute. A wide table scrolls inside its own box. `.katex` uses the text's colour.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS, apart from `App.test.tsx` errors that were there before; run the suite once before changing anything to know them. `dist` has `woff2` fonts only, and the Mermaid worker is a file of its own.
- [ ] **Step 5: Check by hand** with `pnpm tauri dev` and a scratchpad data folder: a note with each kind of block, the network off, and no policy errors in the console. A production build uses the same policy, but check it too: `pnpm tauri build --no-bundle`.
- [ ] **Step 6: Commit** `feat(tauri): diagrams and math in the preview`.

### Task 12: Tauri: edit tables in the source

**Files:**
- Create: `app/src/lib/tables.ts` (+ `tables.test.ts`)
- Modify: `app/src/components/EditorPane.tsx`, `app/src/App.tsx` (the palette's list), `app/tsconfig.json` (`lib` gains `ES2022.Intl`, for `Intl.Segmenter`), `app/package.json` and `app/pnpm-lock.yaml` (`@codemirror/commands`)
- Test: `app/src/App.test.tsx`

**Interfaces:**
- Consumes: Task 3 `table-commands.json`, whose action names are `TableAction`.
- Produces:
  - `tableEdit(text: string, from: number, to: number, action: TableAction): { changes: { from: number; to: number; insert: string }[]; cursor: number } | null`, with only the characters that differ in `changes`
  - `tableEditing(insertMode: () => boolean): Extension`: the keys and the lining up
  - a window event `waymark:table` with the action as `detail`, taken by the focused pane

- [ ] **Step 1: Write the failing tests.**
  - `tables.test.ts`: every case of `table-commands.json`; lining up changes only spaces, dashes and colons; in an `EditorView`: Tab and ⇧Tab move and add a row, and do nothing outside a table or with `insertMode()` false; leaving an edited table lines it up as one undo step of its own; undo, then moving in and out, doesn't line up again; changes marked `Mirrored`, and a table not edited, never line up.
  - `App.test.tsx`: the palette's "Insert Table" puts a table into the note, and the saved change is one insertion.
- [ ] **Step 2:** Run `cd app && pnpm test -- tables App`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
  - The keymap has a higher precedence than `basicSetup`'s but gives way to an open completion list. `insertMode` is true when Vim is off, or on and inserting (`getCM(view)?.state.vim?.insertMode`).
  - Lining up runs in a `setTimeout(0)` after the selection leaves, with `isolateHistory.of('full')`. Only transactions with an `input`, `delete` or `move` user event, or from a table command, count as editing.
  - Palette, in this order: "Insert Table", "Add Table Row Above", "Add Table Row Below", "Add Table Column Left", "Add Table Column Right", "Align Table Column Left", "Align Table Column Center", "Align Table Column Right", "Delete Table Row", "Delete Table Column", "Line Up Columns". The pane switches to the source first and takes the focus.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS, apart from the errors noted before.
- [ ] **Step 5: Commit** `feat(tauri): table keys and commands`.

### Task 13: Docs and full suite

**Files:**
- Modify: `README.md`, `docs/architecture.md`, `CONTRIBUTING.md`, `docs/superpowers/specs/2026-12-22-tables-diagrams-math-design.md`

- [ ] **Step 1: Write the docs.**
  - README: a line under Features, and a section "Tables, diagrams and math": what shows when, the keys, the table bar on the iPhone, the palette commands, `$` rules with `$5 and $10` as the example, and that everything is drawn on the device. "Known limits": rulings 13, 14 and 15; VoiceOver reads the Markdown and not the grid; links in diagrams can't be clicked; Mermaid's math and hand-drawn plugins and icon packs aren't included; `$HOME/$USER` outside code reads as a formula, so put it in backticks. "Check by hand": the lists from Tasks 7 and 8, and Task 11's for Windows and Linux.
  - `architecture.md`: the renderer, the shared modules, and that `apple/scripts/build-render-js.sh` must run after a change to them or to either library. `CONTRIBUTING.md`: one line on the same.
  - The spec: "Calls made while building", with every ruling above.
- [ ] **Step 2: Run everything.** Expected: all pass, apart from `App.test.tsx` errors already on `main`.
  - `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`
  - `apple/scripts/build-render-js.sh && git diff --exit-code apple/WaymarkKit/Sources/WaymarkKit/Render app/public`
  - `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit`
  - `cd app && pnpm test && pnpm build`
  - `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`
  - `apple/scripts/build-core.sh --ios && apple/scripts/phone-test.sh`
- [ ] **Step 3: Check that nothing is left behind.** After the Mac check with a locked note: search the scratchpad vault and the app's WebKit and cache folders for a word that is only in that note's diagram. Expected: nothing found.
- [ ] **Step 4: Commit** `docs: tables, diagrams and math`.
