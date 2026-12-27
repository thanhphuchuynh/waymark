# List, Table and Board Views Implementation Plan (2 of 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tag opens as a list, a table with editable cells, or a board you drag cards on. Notebooks and status lists get a board by status. Each remembers its view, sort, filter, columns and grouping, on every device.

**Architecture:** The core sorts, filters and counts (`Vault::view_rows`, over `tag_rows` from the first plan) and hands over every row at once; the apps draw only what is on screen. View settings are a workspace map with one value per setting. The Mac table is an `NSTableView` in the middle column, where the list is, with the note beside it. In the Tauri app a view is a tab in a pane.

**Tech Stack:** Rust (`crates/core`, `crates/ffi`), Swift (WaymarkKit, SwiftUI and AppKit), Tauri 2 + SolidJS. No new dependency: the Tauri table draws its own window of rows.

**Spec:** `docs/superpowers/specs/2026-12-24-properties-views-design.md` as corrected with these plans; `docs/superpowers/specs/2026-12-22-shared-rules.md` wins (§4 who sees what, §7 shortcuts). Mockup, read only: `docs/design/waymark/MacProperties.dc.html`, states "Table", "Board", "Nested tags".

**Relies on `2026-12-25-properties-plan.md`, merged before this starts:** `TagTree`, `tag_now`, `FieldDef`, `PropValue`, `Filter`, `TagRows`, `tag_rows`, `set_property`, `edit_field`, `NewNote.props`; in the apps `PropertyModel`, `propertyText`, `PropertyBlock`'s editors, `FieldPopover`, `PropertyEditor.tsx`, `FieldDialog.tsx`. If a name changed there, use the merged one. If `ten_thousand_rows` was over its limit, settle that first.

**Left out:** property chips in the list's rows, which only the mockup shows (the design keeps today's list); an order of cards by hand; calendar and gallery; several saved views per tag; selecting several rows and filling a column; copying a table as CSV.

## Which tasks run at the same time

| Task | Needs | Files it owns |
|---|---|---|
| 1 Core: view settings and rows | the first plan | new `crates/core/src/views.rs`; `workspace.rs`, `tags.rs` (`keep_tag`), `lib.rs` |
| 2 FFI and WaymarkKit | 1 | `crates/ffi`, new `apple/WaymarkKit/…/Views.swift`; `Browser.swift` |
| 3 Mac: header, switcher, filters | 2 | new `ViewHeader.swift`, `FilterBar.swift`; `NoteListView.swift`, `RootView.swift`, `Commands.swift`, `SidebarView.swift` |
| 4 Mac: table | 3 | new `NoteTable.swift`, `TableCells.swift` |
| 5 Mac: board | 3 | new `NoteBoard.swift` |
| 6 Tauri: tabs, header, filters | 1 | `app/src-tauri`, `api.ts`, `fakeVault.ts`, `App.tsx`, `Sidebar.tsx`, `shortcuts.ts`, new `ViewPane.tsx`, `FilterBar.tsx` |
| 7 Tauri: table | 6 | new `TableView.tsx`, `lib/window.ts` |
| 8 Tauri: board | 6 | new `BoardView.tsx` |
| 9 Docs and the whole check | 1–8 | `README.md`, `docs/` |
| 10 iPhone, **waits for the iPhone** | 2 | `apple/WaymarkPhone` |

After Task 1: 2 → 3 in one worktree, 6 in another. After 3: 4 and 5 in two. After 6: 7 and 8 in two. Tasks 3 and 6 leave empty files with the final signatures for the tasks after them, so nobody edits the same line. No task touches `vault.rs`, `sync.rs` or `StyledEditor.swift`.

## What exists and is reused

The scoped search (`Browser.query` within a tag), `noteDrop(.status)` and the status colours, the note list with its toolbar, `NoteDetailView`, the panes and tabs, `fitLayout`, `PropertyEditor`. The index does not change, so there is no `VERSION` to choose.

## Rulings

Decisions made without asking, each with its cost. Task 9 copies them into the spec.

**Ten thousand rows**

1. **The core sends all rows of a view at once, already filtered and sorted;** the apps never sort. *Why:* `Library.refresh()` and the Tauri lists already fetch every note at each change; a page at a time would add loading states to every scroll. *Cost:* some 3 MB for 10,000 rows of eight fields. Task 1 measures the core, Tasks 4 and 7 the rest; limit 150 ms in the core and 300 ms until drawn. Over that, send the ids and fetch rows as they come into view: the interface already has the ids.
2. **Only rows on screen exist:** `NSTableView` reuses its cells; the Tauri table draws the rows in view and ten more each way, at 32 px each, so a row never grows. *Cost:* long text is cut with an ellipsis and shown whole when edited. The web view's own Find can't see rows out of view; the search field does it.
3. **What a changed value costs:** one note saved (as a tag edit today), the cell shown at once, then the view asked for again once, off the main thread, and only the rows that differ redrawn. All notes aren't fetched again for it: the list follows with its usual delay. Several changes in a row share one request, and an old answer is dropped.
4. **A row that no longer fits the sort or filter moves or goes when the answer comes,** not while its editor is open. The selection stays with the note. *Cost:* a note can leave the table under your hand; ⌘Z brings the value back.
5. **A board lane draws 200 cards** and then "Show 200 more".

**One filter, not two**

6. **The filter bar and the search text are one thing:** a chip is the same `Filter` that the search parser makes from `book.rating>=4`. One function evaluates it, one writes it out. The bar shows the text greyed ("tag:book book.state:"To read","Reading""), and a click copies it.
7. **What is saved is the chips, with ids,** not the text as in the design: a saved filter then survives a new name for a field, an option or the tag. *Cost:* typing a query into the bar isn't possible; the search field takes it.
8. **The search field narrows the view that is open,** with everything it takes elsewhere, and isn't saved.

**Settings**

9. **One value per setting in the vault,** so a sort here and a filter there both stay. They sync, column widths too, as the user asked. A width is written when the mouse is let go. *Cost:* a wide column on the big screen is wide on the laptop.
10. **Settings are found under the tag's old name** after a rename, and written back where they were found. In a merge the target's own win. No rename has to move them.
11. **Defaults:** List; sub-tags included; last edited first; grouped by the first select field, else by status. A setting that names something deleted falls back to these.
12. **An older Waymark** ignores `tag_views` and keeps it.

**Mac**

13. **The table and the board stand where the list stands, and the note stays beside them.** The mockup shows the table over the whole window but not how a note is opened from it. This way selecting a row shows its note, as in the list, and nothing new has to be learned or closed. The middle column may then take all but the note's least width. *Cost:* the table never has the whole window.
14. **A click selects a cell,** and its row's note shows. Return or a letter edits; Esc gives the old value back; Tab and ⇧Tab go on to the next cell; the arrows move; space ticks a checkbox. The title is edited the same way. ⌘Z undoes a cell or a card through the window's undo.
15. **⌃⌘1/2/3** in the View menu, on for a tag, and for a notebook or status without Table.

**Tauri**

16. **A view is a tab in a pane,** beside notes. A click on a tag's name opens it as it was last seen: as a list the group opens in the sidebar as today, as a table or board its tab shows. The arrow always only opens the list. **List** in the tab closes it and opens the group. *Cost:* the list isn't in the pane.
17. **Ctrl+Alt+1/2/3** as designed, on the view in the focused pane or the focused row of the sidebar. On keyboards where Ctrl+Alt with a digit types a sign (German, French and others), the shortcut table lets that sign through and the keys do nothing; the buttons and the palette's "View as Table" work everywhere.

**Boards**

18. **Group by** a select field, Status, or Sub-tag. "No State", "No status" and the tag itself have a lane, always last. A note under two sub-tags is in the lane of the first; dragging it changes that tag only, and replaces what was below it.
19. **Locked notes show title and lock, with blank cells** (design), and in "No State" on a board by a field. There they can't be edited or dragged, even while the note is open: you would overwrite what you can't see. On a status board they can.
20. **Dragging isn't the only way:** each card has "Move to ▸" in its menu, for VoiceOver, Narrator and Orca too.
21. **"＋ New book"** makes a note tagged with the tag (or the lane's sub-tag), in the Inbox or the notebook of the view, with the lane's value and those filters that say `is` one value. It opens with the cursor in its title.

## Global Constraints

- No value of a locked note reaches a row. Personal notes show as in every list; templates and Trash never.
- Showing a view writes nothing. Every write is one the person made: a value, a setting, a note.
- Exact copy: "List", "Table", "Board"; "8 of 13 notes"; "22 notes · 19 in sub-tags"; "Include sub-tags"; "Fields (7)", "Fields (4 · 3 inherited)"; "from #study"; "Group by: State"; "＋ Filter", "Remove filter"; "＋ New book"; "No State", "No status"; "Show 200 more"; "Add a property…" in the Fields menu of a tag without any; "No notes match this filter." with **Clear Filter**.
- Filter words: is, is not, is any of, contains, has, before, after, on, at least, at most, is empty, is filled in.
- Tests, generated files, bundle id, comments and commit trailers: as in the first plan's Global Constraints.

## Review Focus

1. **An editor or a drag in progress when rows change** (sync, an agent, your own last value): what is typed goes to the note it was started on, or nowhere. Tests in Tasks 2, 6 and 7; by hand in 4.
2. **A tag renamed, merged or deleted elsewhere while its view is open,** or a field, an option, a notebook. The view follows, or closes with nothing lost. Tests in Tasks 1, 2 and 6.
3. **A filter means the same in the bar, in the copied text and in the search,** also with odd names: `v. no`, `To read, later`, `empty`, `đọc`. Round trip in Task 1.
4. **A locked note** in each view, sort, filter, lane and count. Tests in Tasks 1 and 2.
5. **Speed with 10,000 notes** when typing in the search field, sorting, and changing ten cells quickly. Measured in Tasks 1, 4 and 7.

---

### Task 1: Core: settings of a view, and its rows

**Files:**
- Create: `crates/core/src/views.rs`, `crates/core/tests/views.rs`
- Modify: `crates/core/src/workspace.rs` (`tag_views`), `tags.rs` (`keep_tag` renames the settings' key in its workspace save), `lib.rs`
- Test: also `crates/core/tests/sync.rs`

**Interfaces:**
- Consumes: `tag_rows`, `Filter`, `parse_query_with`, `TagTree`, `create_complete_note`.
- Produces:
  ```rust
  pub enum ViewKind { List, Table, Board }
  pub enum ViewScope { Tag(String), Notebook(String), Status(Status) }
  /// `sort` as in `RowsQuery`. `group_by`: a field id, `status` or `subtag`. `widths` by column: a field id, `title` or `tag`.
  pub struct ViewSettings { pub view: ViewKind, pub include_subtags: bool, pub sort: String, pub descending: bool, pub hidden: Vec<String>, pub widths: BTreeMap<String, f64>, pub group_by: String, pub filters: Vec<Filter> }
  pub struct ViewPatch { /* each of these as an Option; `width: Option<(String, f64)>` for one column */ }
  /// `scope` with the tag's name now. `query`: the filters as search text. No fields for a notebook or a status.
  pub struct ViewRows { pub scope: ViewScope, pub settings: ViewSettings, pub rows: TagRows, pub query: String }
  impl Vault {
      pub fn view_settings(&self, scope: &ViewScope) -> ViewSettings;
      pub fn set_view(&mut self, scope: &ViewScope, patch: &ViewPatch) -> Result<()>;
      pub fn view_rows(&self, scope: &ViewScope, text: &str) -> Result<ViewRows>;
      /// `lane`: an option id, a status or a sub-tag, by `group_by`; None for a table or the lane without a value.
      pub fn new_in_view(&mut self, scope: &ViewScope, lane: Option<&str>) -> Result<NoteMeta>;
      /// The note's first tag under `parent` becomes `parent`, or its sub-tag `sub`.
      pub fn set_sub_tag(&mut self, id: &str, parent: &str, sub: Option<&str>) -> Result<NoteMeta>;
  }
  pub fn filter_text(tag: &str, exact: bool, filters: &[Filter], fields: &[FieldDef]) -> String;
  ```
- Stored: `tag_views["tag:<stored name>" | "notebook:<id>" | "status:<name>"]`, each an `ensure_mergeable_map` of plain values (`w:<column>` for a width, `filters` and `hidden` as JSON).

- [ ] **Step 1: Write the failing tests.**
  - `views.rs`: `filter_text_reads_back`: every operator on every kind, negated or not, with the names of Review Focus 3, gives the same filters through `parse_query_with`; for a sub-tag that inherits the field, too.
  - `tests/views.rs`: `defaults`; `a_setting_of_something_deleted_falls_back`; `settings_follow_a_rename_and_stay_with_a_merge_target`; `a_filter_survives_new_names`; `text_narrows_and_is_not_saved`; `a_notebook_has_its_own_notes_and_those_inside`; `a_status_board_has_every_live_note`; `a_new_note_takes_the_lane_and_the_filter` (`is` one value only; not from `contains`, `at least` or a negated one); `changing_a_lane_changes_one_tag`; `locked_rows_are_blank_and_match_no_filter`; `showing_a_view_writes_nothing` (files and `has_unsaved` before and after).
  - `tests/sync.rs`: `two_devices_change_two_settings`: both stay.
  - Extend `ten_thousand_rows` with `view_rows`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test views --test sync`. Expected: FAIL.
- [ ] **Step 3: Implement.** The key to read: the exact one, else the one whose stored name shows as this tag now (of several, the smallest); writes go to the same one. Notebook and status rows come from `list_notes` and have no cells. `new_in_view` is one `create_complete_note`, so the note has one version.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`, then the ignored timing test as in the first plan. Expected: PASS, within ruling 1's limit.
- [ ] **Step 5: Commit** `feat(core): list, table and board settings, and their rows`.

### Task 2: FFI bridge and WaymarkKit

**Files:** Modify `crates/ffi/src/lib.rs`, `Browser.swift`. Create `apple/WaymarkKit/Sources/WaymarkKit/Views.swift`, `Tests/WaymarkKitTests/ViewTests.swift`.

**Interfaces:**
- `Session`: `view_settings`, `set_view`, `view_rows`, `new_in_view`, `set_sub_tag`; records as in the core.
- Produces:
  ```swift
  @Observable @MainActor public final class ViewModel {     // `browser.view`; nil for a selection that is only a list
      public private(set) var settings: ViewSettings, rows: ViewRows?
      public private(set) var changed: IndexSet?            // rows that differ from the last answer; nil: all may
      public var editing: CellRef?                          // while set, a new answer waits
      public func set(_ patch: ViewPatch) async
      public func setCell(_ row: String, _ field: FieldDef, _ value: PropValue?) async -> UndoStep?
      public var lanes: [Lane] { get }
      public func move(_ row: String, to lane: Lane) async -> UndoStep?
      public func newNote(in lane: Lane?) async
  }
  public struct Lane: Identifiable { public let id: String?, title: String, color: String?; public let rows: [TagRow] }
  public struct UndoStep: Sendable { public let name: String; public let run: @MainActor () async -> Void }   // the value from before
  extension Browser { public var viewKind: ViewKind { get } }
  ```
- [ ] **Step 1: Write the failing tests:** opening a tag shows its last view; ten quick changes ask the core twice at most and end right; an answer for the tag chosen before is dropped; an answer waits while a cell is edited, and the typed value goes to its note although the rows moved; Undo of a cell, a card between fields, statuses and sub-tags; lanes, their order, the last lane, a locked note's; the search text goes along and an emptied field clears it; `changed` names only the rows that differ; an open tag that is renamed, merged or deleted by sync; after Lock Now no row has a value of that note.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi --test session` and `swift test --package-path apple/WaymarkKit --filter View`. Expected: FAIL.
- [ ] **Step 3: Implement.** Reload after `Library.refresh()` and after own changes, one request at a time, the newest wins, as `reloadLinks` does. A changed value goes through the window's queue but not through `library.refresh()`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): list, table and board of a tag`.

### Task 3: Mac: header, switcher and filter bar

**Files:** Create `apple/Waymark/ViewHeader.swift`, `FilterBar.swift`, and `NoteTable.swift` and `NoteBoard.swift` as empty views taking a `Browser`. Modify `NoteListView.swift`, `RootView.swift`, `Commands.swift`, `SidebarView.swift` (⊞).

- [ ] **Step 1: Check the column first.** Give the middle column `min: 260, ideal: 320, max: 480` as a list and `min: 480, ideal: 760, max: .infinity` else, and look at it in a development build (own bundle id, temporary data folder, keychain off): it must grow to its minimum when the view changes, take a drag up to where the note has 320 pt, and get its old width back as a list. If SwiftUI doesn't do that, set the split view item's thickness from an `NSViewRepresentable` in the column, and note it here.
- [ ] **Step 2: Implement.**
  - Inside `NoteListView`, the `List` becomes one of three; title, subtitle, search field, toolbar and file drop stay as they are around it. The header is a `safeAreaInset(edge: .top)`: for a tag its path as buttons (study › english), the count, the segmented control; in Table and Board also Include sub-tags (when there are some), Fields, Group by, ＋. As a list only path and control, which must fit 260 pt.
  - The Fields menu: a check per field to show or hide it, "Add a property…", and for each the submenu of the block's name menu.
  - The bar: chips that open their editor (field, word, value; the values with the block's own editors), ✕, ＋ Filter, the sort in words, the greyed text with a copy on click. It wraps.
  - View menu: "as List", "as Table", "as Board" with ⌃⌘1/2/3.
- [ ] **Step 3:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet && swift test --package-path apple/WaymarkKit`. Expected: no errors, PASS.
- [ ] **Step 4: Commit** `feat(mac): switch a tag between list, table and board`.

### Task 4: Mac: the table

**Files:** `apple/Waymark/NoteTable.swift`, `TableCells.swift`.

- [ ] **Step 1: Implement** an `NSViewRepresentable` around a view-based `NSTableView`, not SwiftUI's `Table`: that can't have columns made at run time with their own editors, widths and menus.
  - Columns: Title, Tag (chips of the relative sub-tags) when there are sub-tags, then the fields not hidden, with "from #study" under an inherited name; a last header ＋. A header click sorts, again reverses; an edge resizes; dragging a header sets the field's place (its own tag's fields only; the drop is refused among inherited ones); its menu is the block's.
  - Row height is fixed. `reloadData(forRowIndexes:columnIndexes:)` for `changed`, `reloadData()` otherwise, then the selection by note id and the scroll position again.
  - The selected cell has a ring; keys as in ruling 14. Text and numbers edit in the cell's own field; dates and options in an `NSPopover` with the block's editors. Losing focus saves, a refused value stays with a red ring and its reason as tooltip.
  - VoiceOver reads "Rating, 4 of 5 stars" and row by row; pressing a cell opens its editor. A locked row says "locked".
  - The last row is "＋ New book". With nothing to show: the empty text and **Clear Filter**.
- [ ] **Step 2:** Run the build and tests of Task 3, Step 3. Expected: no errors, PASS.
- [ ] **Step 3: Measure** with a generated vault of 10,000 notes in a temporary folder (the core test's generator, behind a debug argument): from the click on the tag to rows on screen, scrolling end to end, and one changed value. Write the three numbers in the commit message.
- [ ] **Step 4: Commit** `feat(mac): a tag as a table`.

### Task 5: Mac: the board

**Files:** `apple/Waymark/NoteBoard.swift`.

- [ ] **Step 1: Implement.** Lanes 260 pt wide in a horizontal scroll, each a `LazyVStack`; header with name, count and ＋. A card has the title, the first text value, and up to two more: stars, chips, a date; a sub-tag's chip on a parent's board. `.draggable(id)` and a drop target per lane: the dragged card fades, the lane lights up and its header says "State → Done". A drop on the lane it came from does nothing. A click selects the note, the menu has "Move to ▸" and the list's own entries. A status list's board scrolls to its lane. Colours of options and statuses in both appearances from the mockup.
- [ ] **Step 2:** Run the build and tests of Task 3, Step 3. Expected: no errors, PASS.
- [ ] **Step 3: Commit** `feat(mac): a tag, a notebook or a status as a board`.

### Task 6: Tauri: views as tabs, header and filter bar

**Files:**
- Create: `app/src/components/ViewPane.tsx`, `FilterBar.tsx`, `ViewPane.test.tsx`, `app/src/lib/views.ts`, `views.test.ts`; `TableView.tsx` and `BoardView.tsx` as empty components with the props below
- Modify: `commands.rs`, `src-tauri/src/lib.rs`, `api.ts`, `fakeVault.ts`, `App.tsx`, `Sidebar.tsx`, `lib/shortcuts.ts`
- Test: `app/src-tauri/tests/ipc.rs`, `App.test.tsx`, `Sidebar.test.tsx`

**Interfaces:**
- Commands and `api`: `view_settings`, `set_view`, `view_rows`, `new_in_view`, `set_sub_tag`.
- `views.ts`: a tab is a string, `view:tag:<name>`, `view:notebook:<id>` or `view:status:<name>`; `scopeOf(tab): ViewScope | undefined`, `tabOf(scope)`, `lanes(rows)`.
- `TableView` and `BoardView` take `{ view: ViewRows; selected?: string; onOpen; onSet(row, field, value); onView(patch); onMove(row, lane); onNew(lane?); onFields; onBusy(on) }`. While busy (an editor or a drag), a new answer waits.

- [ ] **Step 1: Write the failing tests:** a tag last seen as a table opens a tab, a second click goes to it; with a view in front `activeId()` is no note, so the info panel, word count, remind, history and the palette's note commands stand still, and `api.note` is never called with it; two panes, one view and one note, and a view in both; closing, splitting and moving tabs; **List** closes the tab and opens the group; the tab follows a rename and closes for a deleted tag or notebook; a new answer waits for `onBusy(false)`; ten changes make two requests at most; `waymark://synced` reloads; Ctrl+Z puts back the last value or card, but not inside a field; the shortcuts and the AltGr case; chips to filters and back.
- [ ] **Step 2:** Run `cargo test -p waymark-app --test ipc` and `cd app && pnpm test -- views ViewPane App Sidebar`. Expected: FAIL.
- [ ] **Step 3: Implement.** In `App.tsx`: `activeTab()` is the pane's tab and `activeId()` only a note's, so today's callers stay right; the pane shows `ViewPane` for a view tab. A click on a row's title opens the note in the other pane if there is one, else in a new tab, so the view stays a tab away. `Sidebar.tsx`: name and arrow by ruling 16; notebooks and statuses get "Open as board" among their row actions.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): open a tag, a notebook or a status as a view`.

### Task 7: Tauri: the table

**Files:** `app/src/components/TableView.tsx`, `TableView.test.tsx`, `app/src/lib/window.ts`, `window.test.ts`, `theme.css`.

**Interfaces:** `rowsIn(scrollTop, height, count, rowHeight = 32, extra = 10): { from: number; to: number }`.

- [ ] **Step 1: Write the failing tests:** `rowsIn` at both ends, with none, and with fewer rows than fit; 10,000 rows draw under 60; the grid's roles, `aria-rowcount`, `aria-rowindex`, `aria-sort`; the keys of ruling 14 with one tab stop for the grid; moving by key to a row out of view scrolls and keeps the focus; an edit that is open while rows change ends on its note; a click on a header sorts, dragging its edge writes the width once; a locked row takes no edit; the ＋ row and the empty text.
- [ ] **Step 2:** Run `cd app && pnpm test -- TableView window`. Expected: FAIL.
- [ ] **Step 3: Implement.** One scroller, a spacer above and below, sticky header and title column, widths as CSS variables, so a resize lays out nothing in JavaScript. Cells edit with `PropertyEditor`.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Measure** as in Task 4, Step 3, in the built app on this Mac with a temporary data folder. **Commit** `feat(app): a tag as a table`, with the numbers.

### Task 8: Tauri: the board

**Files:** `app/src/components/BoardView.tsx`, `BoardView.test.tsx`, `theme.css` (own section).

- [ ] **Step 1: Write the failing tests:** lanes, order and counts; a drop on another lane calls `onMove` once, on its own never, from outside the app never; "Move to…" does the same by keyboard; a locked card doesn't drag on a field's board and does on a status board; 200 cards and "Show 200 more"; rows that change during a drag.
- [ ] **Step 2:** Run `cd app && pnpm test -- BoardView`. Expected: FAIL.
- [ ] **Step 3: Implement** with HTML5 drag and drop, as the sidebar does: `waymark/card`, not `waymark/note`, so a card dropped on a notebook in the sidebar isn't moved by surprise. "Move to…" is a `<select>` that shows on hover and focus, opened with the sidebar's `openList`.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): a tag, a notebook or a status as a board`.

### Task 9: Docs and the whole check

**Files:** `README.md` (Organising; a section "Tables and boards" with the filter words and their search text; the shortcuts), `docs/architecture.md`, the design ("Calls made while building").

- [ ] **Step 1:** Write the docs.
- [ ] **Step 2:** Run the whole list of the first plan's Task 11, Step 2. Expected: PASS.
- [ ] **Step 3: Commit** `docs: table and board views`.

**Only a person can check:**
- Mac: that the note beside the table feels right on a 13-inch screen and with a wide window (ruling 13); editing cells with VoiceOver; dragging a card to a lane out of view; column drag and resize with a trackpad; Vietnamese typing that starts an edit in a cell; both appearances against the mockup.
- Windows and Linux windows: dragging cards (WebKitGTK shows its own drag image), the date and select controls in a cell, scrolling 10,000 rows, Ctrl+Alt+1/2/3 with a German and a US keyboard, 125 % and 150 % scaling.
- Two real devices: a sort on one and a filter on the other.

### Task 10: iPhone (waits for the iPhone)

**Files:** `NoteListView.swift`, `LibraryView.swift`, new `TagTableView.swift`, `TagBoardView.swift`, `SortFilterSheet.swift`, `apple/WaymarkPhoneUITests`.

- [ ] A picker in a tag's screen; the table as a compact list with chips and a swipe action for the first select field; the board one lane wide with the next peeking in, a long press to drag and "Move to ▸"; Sort & Filter as a sheet; "Include sub-tags" in the ⋯ menu. All from Task 2's `ViewModel`. Tests through `apple/scripts/phone-test.sh` only.
