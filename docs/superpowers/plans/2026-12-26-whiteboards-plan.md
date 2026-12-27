# Whiteboards Implementation Plan (1 of 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Lay notes out as cards on an infinite canvas, with text, stickies, shapes, sections and arrows around them, and edit a card's note right there, on the Mac, Windows and Linux.

**Architecture:** A whiteboard is a note document with an empty body and a map of objects, so it syncs, trashes and lists like a note. The core owns merging, undo, search, export and what agents see. Each app draws: Core Animation layers on the Mac, HTML and SVG in Tauri. A card opens in the editor each app has.

**Tech Stack:** Rust (Loro, SQLite, UniFFI), Swift (WaymarkKit, AppKit, Core Animation, Core Text), Tauri 2, SolidJS, Vitest. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-24-whiteboards-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where they differ. Mockup, read only: `docs/design/waymark/MacWhiteboard.dc.html`, states Canvas and Card expanded.

**Relies on `2026-12-25-pdf-highlights-plan.md`, merged before Task 1** (ruling 2), and on what that plan relies on. `properties`, `journal`, `rename-links` and `importers` may land before or after, but not while Tasks 1 to 3 are open: they share `vault.rs` and `index.rs`. If a name changed in a merge, use the merged one.

## Why two plans

This one can be released alone, and needs none of the second:

- **Mind maps:** a layout of their own, folding, a new meaning for Tab and Return, a rule for two devices that hang A under B and B under A at once. Break Down needs them, so the second plan comes before it.
- **Minimap, thumbnails, breadcrumbs, "Recent whiteboards":** Fit and zoom do meanwhile.
- **Pictures and drawings:** they need a cache and blob rules; handwriting isn't built yet.
- **PNG and PDF export.** `.canvas` is here, or a board would be exported as an empty `.md`.
- **Agents that write to boards:** Undo per object needs its own review list. Reading is here.
- `board:"Name"` in search, elbow arrows, fixed arrow sides, dragging notes from the sidebar in Tauri.

## Which tasks run at the same time

Tasks in one row share no file. Merge a row before starting the next.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** the board item | `core/src/{board,model,note,vault,lock,templates,images,lib}.rs`; empty `board_cards.rs`, `canvas.rs` |
| B | **2** undo, words, into notes · **3** search and cards | 2: `board.rs`, `app/src/test/cases/board.json`. 3: `board_cards.rs`, `index.rs`, `query.rs`, `vault.rs` |
| C | **4** agents · **5** export | 4: `tools.rs`, `READ_ONLY_TOOLS` in `runtime/src/lib.rs`. 5: `export.rs`, `canvas.rs` |
| D | **6** FFI · **7** Tauri commands | 6: `crates/ffi`. 7: `app/src-tauri`, `api.ts`, `fakeVault.ts` |
| E | **8** WaymarkKit model · **9** Tauri canvas | 8: `apple/WaymarkKit`, one line each in `Style.swift` and the phone's `LibraryView.swift`. 9: `app/src` |
| F | **10** WaymarkKit drawing · **11** Tauri tools and editing | 10: `BoardLayers.swift`, `CardImages.swift`. 11: `app/src` |
| G | **12** Mac canvas · **13** Tauri library and links | 12: `apple/Waymark`. 13: `app/src` |
| H | **14** Mac library, expanded card, links | `apple/Waymark` |
| I | **15** docs and the whole check | `README.md`, `docs/architecture.md`, the design |
| later | **16** iPhone, **waits for the iPhone** | `apple/WaymarkPhone` |

`vault.rs` belongs to 1, then 3; `App.tsx` to 9, 11 and 13 in turn; `Browser.swift` to 8. Nobody touches `sync.rs` or `StyledEditor.swift`. The Mac and Tauri apps can each be released alone, without the phone.

## Rulings

Decisions made without asking, with their cost. Task 15 adds those made while building.

**The item**

1. **A board is a note document under `note:<id>`, not `boards/<id>.loro` under `board:<id>`.** An older Waymark skips a key it doesn't know, yet its snapshots claim to cover it: a new device that starts from one would never get the board. *Cost:* an older Waymark lists a board as an empty note.
2. **The PDF plan goes first.** It adds the first item that isn't a note, and cards and `.canvas` files point to PDFs. This plan turns its guards into one question, `NoteMeta::is_note()`. *Cost:* boards wait. If the owner wants boards first, `is_note()` is made here, PDF Task 2 uses it, and only the PDF row below waits.
3. **No lock, template or version history for a board,** as for PDFs. *Cost:* secrets belong in locked notes.
4. **Text an older app typed into a board is kept** and shown above it with "Put on Board", which makes a text object, then empties the body. *Cost:* UI almost nobody sees.

**Objects and two devices**

5. **A position is one value and a size is one value.** Two devices moving one card end with one of the two places, the same on both, never a mix. *Cost:* one move is lost.
6. **What a section holds is worked out, not stored:** an object belongs to the smallest section that contains its centre. Stored, a card dragged out on one device while its section moves on the other could belong to a section it lies outside of. *Cost:* a card dropped into a section that another device is moving stays behind; a section dropped on loose cards takes them in.
7. **Deleting marks an object,** with a hash of the words the person saw. A delete beats a move made elsewhere, but words typed there meanwhile bring the object back. A card's arrows are marked with it; one drawn to it elsewhere waits, unseen, for the card to come back. *Cost:* about 200 bytes stay in the file.
8. **Undo sets a value back only where it is still what you made it,** as the agent review does. What sync changed since stays, and the app says so. The core hands out each step as text and takes it back; each open board has its own stack. *Cost:* no undo after closing.
9. **A drag costs one change, at release:** one position per object that moved. What sync brings meanwhile is drawn, except on what you hold. Arrow-key steps are joined until half a second passes. *Cost:* another device sees the card jump.
10. **Order is a whole number:** front is the highest plus one, back the lowest minus one, ties by id. *Cost:* no "one step forward".
11. **A card is 240×140 until someone resizes it.** The apps lay text out differently, so a size that fits the content would be written anew at each opening. A text object is measured by the app that typed it, and words on the board itself are never cut off. *Cost:* short notes leave empty space.
12. **Arrows are straight, from edge to edge,** with a label and a head at either end. *Cost:* long ones cross cards.

**Cards**

13. **A card never shows a locked note's words, even while it is unlocked,** as lists do. Double-click asks for the password and opens the editor on the board. *Cost:* one more click.

| The card's note | On the board | In `.canvas` | `read_whiteboard` |
|---|---|---|---|
| ordinary | title, start of the text, notebook and date | `file` node | title and id |
| locked | title, "Locked note · unlock to see it on the board" | left out | left out |
| Personal | as ordinary | left out | left out, unless Settings › Agents allows it |
| in the Trash | grey title, "In Trash", Restore | left out | left out |
| deleted | "Deleted note" | left out | left out |
| not synced yet | "This note hasn't arrived yet" | left out | left out |
| a PDF | title, "PDF · 24 pages" | `file` node, if the PDF was exported | title, id, `[pdf]` |
| a whiteboard | ▦ title, "12 objects" | `file` node | title, id, `[whiteboard]` |

Arrows to a card that is left out are left out too, and counts leave both out. Removing a card never touches its note.

**Drawing**

14. **On the Mac, layers in an `NSScrollView`, not a SwiftUI `Canvas`.** A `Canvas` draws and lays out every visible text again at each step of a pan, and has no accessibility for its parts. With layers the system moves what is drawn, and each card's text is drawn once, off the main thread. They fit a `UIScrollView` later. *Cost:* more code.
15. **Three levels of detail:** from 40% cards show title, text and footer; from 12% the title only, at 10 pt on screen; below, plain blocks, section titles, and arrows without labels.
16. **In Tauri, cards are HTML and arrows two SVG paths per colour,** in one container that a pan moves with one style. Only what is in view plus half a window on each side exists. A `<canvas>` would lose text layout and screen readers. *Cost:* a fast pan can show an empty edge for a frame.
17. **Zoom (2–400%) and position are remembered per device,** not synced.

**Editing and keys**

18. **An expanded card is the app's editor, mounted a second time:** a second `Browser` on the Mac, as the PDF's reading note, an `EditorPane` with its own pane id in Tauri. Both already share a note among windows and panes. *Cost:* one at a time.
19. **The canvas has its own `UndoManager`,** because `StyledEditor` clears the window's undo list when it closes.
20. **Tool letters are read by the canvas itself, only while it has focus.** They are not in a menu or the window's key table, so a letter typed elsewhere can't reach them. *Cost:* only Help lists them.
21. **⌥ with an arrow goes to the nearest object, an arrow alone moves it,** ⌘↩ opens it, and Tab leaves the canvas. *Cost:* mind maps will use Tab and must keep a way out.

## Every place that takes an item for a note

The PDF plan's list, now through `is_note()`. In lists, tags, status, reminders, Trash and Personal a board is as a note, with "12 objects" instead of text. What differs:

| Place | What a board does there | Task |
|---|---|---|
| Sidebar | "Whiteboards": all outside the Trash | 8, 13, 14 |
| Lock, template, history, recording | not offered; the core refuses the first two | 1, 12, 13 |
| Today's Note, Journal | a board titled 2026-12-26 is not that day's note | 1 |
| Search, Spotlight | title and words of its objects, not of its cards; `kind:whiteboard` | 3, 8 |
| Backlinks, `[[` list | linked to and listed; never a source or an unlinked mention | 3 |
| Agents, export folder | `read_whiteboard`, text edits refused; `<title>.canvas` | 4, 5 |

**An older Waymark, and the iPhone until its task,** shows a board as an empty note with its title. It syncs the document whole. If it locks the board, the objects are sealed with it, and removing the lock brings them back. If it makes the board a template, the board wins. In turn, an object of a kind this version doesn't know is a grey box, "Made by a newer Waymark", that can be moved and deleted and keeps its fields.

## Global Constraints

- macOS 15; iOS 18; Tauri at 900×600. Colour is never the only sign. What the Interfaces list is public.
- Limits, checked in the core, also on what other devices send: positions ±100,000 · sizes 40–10,000 · 5,000 objects · 20,000 characters an object. What is out of range is read as the limit.
- Colours are `red orange yellow green cyan purple`, which are JSON Canvas 1–6. Any other is drawn grey and kept. Tints are the mockup's.
- **Frame budget** for 500 cards and 1,000 arrows, release build on an M1: 4 ms of main-thread work for a pan step, 8 ms for a zoom step. Tauri: 2 ms of script for a pan step, 8 ms when it brings in cards.
- Keys on the canvas (Ctrl for ⌘ in Tauri): V select · H or held Space hand · N add notes · T text · S sticky · R shape, again for ellipse and diamond · C connect · F section · W whiteboard card · arrows move by 10, with ⇧ by 100 · ⌥arrows next object, with ⇧ adding it · ⌘↩ open or edit · ⌘O open in a tab · ⌘A · ⌘D · ⌘G section around the selection · ⌫ · ⌘Z, ⇧⌘Z · ⌘= ⌘− · ⇧1 fit, ⇧0 100% by key position · Esc clears. New Whiteboard is ⌃⌘B on the Mac and in Tauri's palette.
- Exact copy: "Whiteboards" · "New Whiteboard" · "1 object" · the texts of ruling 13's table · "Press N to add notes, or double-click to write." · "Add notes" · "Convert to Note" · "Delete Section and Contents" · "On whiteboards · 2" · "Choose what to connect it to" · "Made by a newer Waymark" · "Changed on another device since, so it stays." · "Text typed on another device" with "Put on Board" · "This whiteboard was locked by an older Waymark. Remove Lock to open it." · "This whiteboard is in Trash" with "Restore" · "A whiteboard can hold 5,000 objects."
- Tests use temporary vaults and `FolderStore`, never the person's vault, the keychain or the network. Checks by hand on the Mac use a vault in the scratchpad (`--data-dir`), never the bundle id `app.waymark.mac`, after telling the user that a window opens.
- After adding a Swift file: `xcodegen --spec apple/project.yml --quiet`. After changing `crates/ffi`: `apple/scripts/build-core.sh`.
- **Rust check:** `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. **Tauri check:** `pnpm --dir app test && pnpm --dir app build`. **Kit check:** `swift test --package-path apple/WaymarkKit`. **Mac build:** `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. **Phone build:** the same with `-scheme WaymarkPhone -destination 'generic/platform=iOS Simulator'`.
- `docs/design/` is read only. Commits end with:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **Two devices on one board, then Undo:** both end the same, nothing is lost, and Undo never takes back the other's work (Tasks 1, 2).
2. **A hidden note's title or words** in `.canvas`, `read_whiteboard`, a count, an arrow or the index (Tasks 3, 4, 5).
3. **A note open elsewhere, edited in an expanded card** that closes right after the last letter: every letter is saved (Tasks 8, 11).
4. **A letter typed anywhere but on the canvas** never picks a tool or deletes a card, with a Vietnamese input method and in Vim too (Tasks 11, 12).
5. **Showing a board writes nothing** (Tasks 1, 8, 9).

---

### Task 1: The board item and its objects

**Files:** the row A list; test: `crates/core/tests/board.rs`, `sync.rs`

**Interfaces:**
- Produces, in `model.rs` (`camelCase` in JSON):
  ```rust
  struct BoardInfo { objects: u32 }       // without arrows; NoteMeta gains #[serde(default)] board: Option<BoardInfo>
  impl NoteMeta { fn is_note(&self) -> bool } // neither a PDF nor a board
  enum ObjectKind { Card, Text, Sticky, Shape, Section, Arrow, Other }
  struct BoardObject { id: String, kind: ObjectKind, x: i32, y: i32, w: i32, h: i32, z: i64,
      color: Option<String>, text: String /* words, a section's title, an arrow's label */,
      note_id: Option<NoteId>, shape: Option<String> /* rect, ellipse, diamond */,
      from: Option<String>, to: Option<String>, start_head: bool, end_head: bool,
      section: Option<String> /* worked out */ }
  struct Board { meta: NoteMeta, version: String, objects: Vec<BoardObject> /* back to front */, typed: String }
  enum BoardEdit {
      Add { kind: ObjectKind, x: i32, y: i32, w: i32, h: i32, color: Option<String>, text: String, note_id: Option<NoteId>, shape: Option<String> },
      Connect { from: String, to: String } /* a head at the end */, Move { id: String, x: i32, y: i32 }, Resize { id: String, x: i32, y: i32, w: i32, h: i32 },
      Style { id: String, color: Option<String> /* "" clears */, shape: Option<String>, start_head: Option<bool>, end_head: Option<bool> },
      Order { ids: Vec<String>, front: bool }, Delete { ids: Vec<String> }, Duplicate { ids: Vec<String>, dx: i32, dy: i32 } }
  /// `step` undoes it. `kept`: what was left alone because it had changed or gone.
  struct BoardChange { made: Vec<String>, version: String, step: String, kept: u32 }
  ```
- Produces, in `board.rs`, on `Vault`: `create_board(notebook_id: Option<&str>) -> Result<NoteMeta>`, `board(id) -> Result<Board>`, `edit_board(id, edits: Vec<BoardEdit>) -> Result<BoardChange>`.
- In the document: `meta.kind = "board"`; the root map `objects`, id (12 random hex characters) → a map with `kind`, `at` `[x, y]`, `size` `[w, h]`, `z`, `text` (a Loro text, made with the object, or two devices that make it later lose one) and the fields of its kind; `gone`, the first 8 hex digits of the text's SHA-256.

Rules:
- One `edit_board` is one commit and one step, writes only values that differ and moves `updated_at`.
- Refused, with nothing written: over a limit, a card for an unknown note or the board itself, an unknown shape, an arrow to itself or to an arrow.
- An object is shown while `gone` is unset or doesn't match its text; the next edit of its words clears it. `Duplicate` copies the arrows among the objects too.
- `lock_note` and `set_template` refuse what isn't `is_note()`, `find_daily` skips it, and the PDF plan's guards ask the same question. `apply_edit` still takes text (ruling 4).
- A board that an older Waymark locked looks like any locked note until it is unlocked, as its `kind` is sealed too. Then `meta` says `board`, and `board()` is `Error::NoteLocked`.
- `collect_images` counts any `hash` field of an object, so this version never cleans away a picture that a newer one put on a board.

- [ ] **Step 1: Write the failing tests** in `board.rs`, two vaults syncing over a `FolderStore`:
  - `reading_a_board_writes_nothing`: same `version`, not unsent;
  - `both_devices_agree`: 300 random edits on two devices with syncs in between, fixed seed;
  - `one_move_of_the_same_card_wins`: one of the two places, on both devices;
  - `a_section_moves_while_a_card_leaves_it`, in both orders; `objects_belong_to_the_smallest_section_around_them`;
  - `deleting_beats_moving_but_not_words`; `an_arrow_drawn_to_a_deleted_card_waits`;
  - `wrong_values_from_elsewhere_are_tamed`: `at` as text or huge, no `size`, kind `blob`, an arrow to nothing: `board()` answers, and unknown fields survive a move;
  - `a_drag_is_small`: the updates for one moved card ≤ 200 bytes, for a section with 50 cards ≤ 3 KB;
  - `an_older_lock_gives_the_objects_back`; `a_board_is_never_locked_a_template_or_todays_note`;
  - in `sync.rs`, `a_board_travels_in_a_snapshot`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test board --test sync`: FAIL.
- [ ] **Step 3: Implement.** The smallest section is by area, then id. Drawing order: sections, arrows, the rest, each by `(z, id)`.
- [ ] **Step 4: Measure** (`#[ignore]`, `saving_a_big_board`): 500 cards, 1,000 arrows, 5,000 moves; then `edit_board` with `flush`, and `board()`, under 50 ms each in release, or stop and report.
- [ ] **Step 5:** Rust check: PASS. Commit `feat(core): whiteboards as items with objects`.

### Task 2: Undo, words, and turning things into notes

**Files:** `crates/core/src/board.rs`, new `app/src/test/cases/board.json`; test: `crates/core/tests/board.rs`

**Interfaces:**
- Produces, on `Vault`:
  ```rust
  fn undo_board(&mut self, id: &str, steps: Vec<String>) -> Result<BoardChange>;           // newest first; its `step` is Redo
  fn set_object_text(&mut self, id: &str, object: &str, text: &str, base: &str) -> Result<BoardChange>;  // merged as `apply_changes_at` does
  fn object_to_note(&mut self, id: &str, object: &str) -> Result<(NoteMeta, BoardChange)>; // Text, Sticky, Shape
  fn typed_to_board(&mut self, id: &str, x: i32, y: i32) -> Result<BoardChange>;
  ```
- `board.json`, the cases both apps test their geometry with: the section of each object (checked in Rust too), what a moved section takes along, nested ones included, both ends of arrows, the nearest object in each direction, the reading order, the level at each zoom.
- A step is JSON, `[{o, f, was, now}]`. Unknown or damaged steps are `Error::Invalid`.

Rules:
- The nearest object in a direction: centres within 45° of it, smallest distance, ties by id. Reading order: sections by top then left, each with its objects in the same order, then what is free.
- `object_to_note`: the first line is the title, in the board's notebook. The note is saved before the board changes. Undo brings the text back and leaves the note.

- [ ] **Step 1: Write the failing tests:** `undo_and_redo_go_there_and_back`, each `BoardEdit` and words; `undo_leaves_what_another_device_changed`: the place stays and counts in `kept`, the colour goes back; `undoing_a_new_sticky_keeps_words_typed_elsewhere`; `undoing_a_delete_brings_the_arrows`; `two_devices_type_in_one_sticky`; `text_becomes_a_note_in_the_boards_notebook`, Personal too; `typed_text_moves_once`; `sections_match_the_shared_cases`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test board`: FAIL.
- [ ] **Step 3: Implement,** then the Rust check: PASS. Commit `feat(core): undo on whiteboards, words that merge, text into notes`.

### Task 3: Search, cards and where a note is used

**Files:** `crates/core/src/board_cards.rs`, `index.rs`, `query.rs`, `vault.rs`; test: `crates/core/tests/board_cards.rs`, `search.rs`, `links.rs`

**Interfaces:**
- Produces:
  ```rust
  enum CardState { Shown, Locked, Trashed, Deleted, Missing }
  struct BoardCard { id: NoteId, state: CardState, meta: Option<NoteMeta>, head: String }  // head: the first 1,200 characters
  struct BoardPlace { board: NoteId, title: String, object: String }
  // Vault
  fn board_cards(&self, id: &str) -> Result<Vec<BoardCard>>;   // one per note
  fn boards_with(&self, note_id: &str) -> Result<Vec<BoardPlace>>;   // not in the Trash, newest first
  // Query gains `whiteboard: bool`, beside `pdf`, for kind:whiteboard
  ```
- Index: `notes.board`, `NULL` in an older build's row, which is read again at start, like `template` and `pdf`; the table `cards(board, note)` with a trigger like `links_gone`; a board's words in the `body` column of its search row, without links. `VERSION` is one more than `main` has at the merge, pinned to a hash of `SCHEMA` by the test that `properties` or `journal` brings (add it if neither is in).

Rules: `board_cards` is one query, over `notes` joined to `notes_fts` by `fts`. A locked note has no `head`. `Deleted` is an id in the purge list, `Missing` one that is nowhere. `mentioning` skips what isn't a note.

- [ ] **Step 1: Write the failing tests:** `each_card_says_how_its_note_is`, all rows of ruling 13; `words_on_a_board_are_found_and_its_cards_words_are_not`; `kind_whiteboard_lists_only_boards`; `a_board_is_no_backlink_and_no_mention`, with `[[Beta]]` on a sticky; `boards_with_a_note`, also after the card, the board or the note goes; `rows_from_an_older_build_are_read_again`; `an_older_locked_board_leaves_no_words` after `scrub`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test board_cards --test search --test links`: FAIL.
- [ ] **Step 3: Implement,** then the Rust check; 500 cards among 10,000 notes under 20 ms in release (`#[ignore]`): PASS. Commit `feat(core): find whiteboards, and the boards a note is on`.

### Task 4: Agents read boards

**Files:** `crates/core/src/tools.rs`, `READ_ONLY_TOOLS` in `crates/runtime/src/lib.rs`; test: `crates/core/tests/tools.rs`, `crates/mcp/tests/stdio.rs` (one tool more)

**Interfaces:** produces `read_whiteboard { id }`, text like the other tools: `# <title>`; `## <section>` with `- <title> (note: <id>)` and `- "words" (sticky)`; `## Outside sections`; `## Arrows` with `- From → To: label`. `search_notes` marks boards `[whiteboard]`. `read_note` of a board, and `update_note` with `body` or `append`, answer "This is a whiteboard. Use read_whiteboard." Title, tags, notebook and status work, with Undo.

- [ ] **Step 1: Write the failing tests:** `an_agent_reads_a_board` (exact text); `hidden_cards_are_not_there`: no title, arrow, count or hint that something was left out; Personal shows with `set_agents_see_personal(true)`; `a_hidden_board_answers_like_an_unknown_id`: Personal, in the Trash, locked by an older Waymark; `an_agent_cannot_write_into_a_board`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tools`: FAIL.
- [ ] **Step 3: Implement** through `hidden_from_agents`, then the Rust check: PASS. Commit `feat(core): agents read whiteboards`.

### Task 5: Boards in the export folder

**Files:** `crates/core/src/canvas.rs`, `export.rs`; test: `crates/core/tests/export.rs`

**Interfaces:** produces `canvas::write(objects: &[BoardObject], files: &HashMap<NoteId, String>) -> String`, JSON Canvas 1.0: cards as `file` nodes with the path from the export folder's root; text, stickies and shapes as `text` nodes; sections as `group` with `label`; arrows as `edges` with `label`, `color` and, where a head isn't the default, `fromEnd` or `toEnd`. Nodes go back to front.

Rules: every file name is given out first and boards are written last, so a card is a `file` node exactly if this run wrote its item. `ours()` accepts `.canvas`. Personal, trashed and locked boards aren't written.

- [ ] **Step 1: Write the failing tests:** `a_board_is_a_canvas_file`, exact JSON with each kind; `cards_that_were_not_exported_leave_no_trace`: ruling 13's rows, a template, a PDF that isn't here: neither title, id nor arrow; `two_boards_point_at_each_other`; `a_renamed_note_changes_the_path`; `a_canvas_someone_else_put_there_is_never_touched`; `an_unchanged_board_is_not_written_again`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test export`: FAIL.
- [ ] **Step 3: Implement,** then the Rust check: PASS. Commit `feat(core): whiteboards as .canvas in the export folder`.

### Task 6: FFI bridge

**Files:** `crates/ffi/src/lib.rs`; test: `crates/ffi/tests/session.rs`

**Interfaces:** the records and calls of Tasks 1–3 by the same names, `NoteMeta.board` with `#[uniffi(default = None)]` so that today's callers compile.

- [ ] **Step 1: Write the failing test** `boards_cross_the_bridge`: make one, add, connect, type, undo, delete, read cards.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi --test session`: FAIL.
- [ ] **Step 3: Implement,** run `apple/scripts/build-core.sh`, then the Rust and Kit checks: PASS. Commit `feat(ffi): whiteboards`.

### Task 7: Tauri commands

**Files:** `app/src-tauri/src/{commands,lib}.rs`, `app/src/api.ts`, `app/src/test/fakeVault.ts`; test: `app/src-tauri/tests/ipc.rs`

**Interfaces:** commands `create_board`, `board`, `board_cards`, `edit_board`, `set_object_text`, `undo_board`, `object_to_note`, `typed_to_board`, `boards_with`, typed in `api.ts`. A `BoardEdit` is `{do: 'move', id, x, y}`. The fake vault keeps boards in memory, with undo.

- [ ] **Step 1: Write the failing test** `board_commands_take_camel_case_args`, one call of each and one unknown `do`.
- [ ] **Step 2:** Run `cargo test -p waymark-app --test ipc board`: FAIL.
- [ ] **Step 3: Implement,** then the Rust and Tauri checks: PASS. Commit `feat(tauri): whiteboard commands`.

### Task 8: WaymarkKit: geometry and the open board

**Files:** create `BoardGeometry.swift`, `BoardModel.swift`, `BoardTests.swift`; modify `Browser.swift` (`boardPlaces`, loaded with the links), `Library.swift`, `Sidebar.swift`, `Spotlight.swift`, and `SidebarItem.title` ("Whiteboards") in `Style.swift` and the phone's `LibraryView.swift`

**Interfaces:**
- Produces:
  ```swift
  struct BoardGeometry {   // pure
      init(_ objects: [BoardObject])
      func carried(_ ids: Set<String>) -> Set<String>
      func arrow(_ id: String, moved: [String: CGSize]) -> (from: CGPoint, to: CGPoint)?
      func hit(_ p: CGPoint, slop: CGFloat) -> String?      // a section only by its edge and title
      func inside(_ r: CGRect) -> Set<String>
      func next(from: String?, _ d: BoardDirection) -> String?
      var readingOrder: [String] { get }; var bounds: CGRect { get }
  }
  enum BoardDetail { case full, titles, blocks; init(zoom: CGFloat) }
  enum BoardDirection { case up, down, left, right }
  enum BoardTool { case select, hand, text, sticky, shape(String), connect, section }
  @MainActor @Observable final class BoardModel {
      enum State { case open, trashed, deleted, locked }
      init(library: Library, id: String)
      private(set) var board: Board?, cards: [String: BoardCard], geometry: BoardGeometry, state: State, message: String?
      var selection: Set<String>, tool: BoardTool
      let undo: UndoManager
      private(set) var dragging: [String: CGSize]            // drawn, not saved
      func drag(by: CGSize); func drop() async; func cancelDrag()
      func nudge(_ by: CGSize)
      func edit(_ edits: [BoardEdit], name: String) async
      func type(_ text: String, in object: String); func endTyping(size: CGSize?) async   // one undo step
      func addNotes(_ ids: [String], at: CGPoint) async      // a grid; those already there are selected
      private(set) var expanded: Browser?
      func expand(_ object: String) async; func collapse() async
      func close() async                                     // ends typing, moves and the expanded card
      func label(_ object: String) -> String
  }
  ```
- A label: "Note, Whiteboards, in section Phase 3, arrow to Sync server". `Library` tells models of changes as it tells `PdfReader`s; reloads are joined.

- [ ] **Step 1: Write the failing tests:** `boardGeometryMatchesTheSharedCases`; `boardShowingWritesNothing`; `boardDragIsOneChange`: 60 `drag`s and a `drop`, then Undo; `boardSyncDuringADragMovesTheOthers`, and a card deleted elsewhere while held goes at `drop`; `boardNudgesAreJoined`; `boardTypingIsOneStep`; `boardUndoSaysWhatStayed`; `boardExpandedNoteKeepsEveryLetter`: typed there and in a second `Browser`, collapsed without waiting; `boardExpandedLockedNoteAsks`, and Lock Now drops its text; `boardOnThePhoneIsAnEmptyNote`, as the PDF plan's.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter board`: FAIL.
- [ ] **Step 3: Implement,** then the Kit check, the Mac build and the phone build: PASS, no errors. Commit `feat(kit): an open whiteboard`.

### Task 9: Tauri: the canvas

**Files:** create `app/src/lib/board.ts`, `board.test.ts`, `app/src/components/BoardPane.tsx`, `BoardPane.test.tsx`; modify `App.tsx`, `theme.css`, `preview.tsx`

**Interfaces:**
- Produces, in `board.ts`, pure: `geometry(objects)` with the calls of Task 8; `view: {x, y, zoom}` with `zoomAt(view, point, factor)`, `fit(bounds, size)`; `cull(objects, view, size)`, half a window more on each side; `detail(zoom)`; `arrowPaths(arrows): {color, lines, heads}[]`; `cardText(head)`: lines `{kind: 'heading' | 'todo' | 'done' | 'text', text}` from `marked`'s tokens, without HTML.
- `<BoardPane id focus? onOpenNote />`, shown instead of `EditorPane` when `meta.board` is set.

- [ ] **Step 1: Write the failing tests:**
  - `board.test.ts`: `matches the shared cases`; `zoom keeps the point under the pointer`; `culling 1,500 objects takes under 5 ms`; `card text holds no HTML`;
  - `BoardPane.test.tsx`, 500 cards and 1,000 arrows: `a pan writes one style` (a `MutationObserver` over 50 steps inside the margin sees only the container's `style`); `at most 250 cards exist, and at most 40 are added in a frame`; `below 12% there are only paths`; `each state of a card says what it is`; `showing a board calls no command that writes`; `one drag calls edit_board once, and Escape puts it back`.
- [ ] **Step 2:** Run `pnpm --dir app test board BoardPane`: FAIL.
- [ ] **Step 3: Implement.**
  - The canvas is a `listbox` with `aria-multiselectable`, each object an `option` with `aria-selected`, `aria-label`, `aria-setsize` and `aria-posinset`, one with `tabindex="0"`. Screen readers then pass keys on, which they don't in a `group`, and still read each object, which the mockup's `application` may prevent. An object is mounted and in view before it gets focus.
  - Wheel pans, Ctrl+wheel zooms, dragging empty canvas selects. `will-change: transform` only while moving, or text stays blurred after a zoom. Hit-testing is maths, not the DOM.
  - `preview.html?board=500&pan` pans and zooms by script for ten seconds, then shows the median and 95th percentile of the frame time.
- [ ] **Step 4:** Tauri check: PASS. Commit `feat(tauri): the whiteboard canvas`.

### Task 10: WaymarkKit: drawing

**Files:** create `BoardLayers.swift`, `CardImages.swift`; test: `BoardDrawingTests.swift`

**Interfaces:**
- Consumes: Task 8.
- Produces:
  ```swift
  @MainActor final class BoardLayers {
      let root: CALayer
      init(images: CardImages)
      func update(_ g: BoardGeometry, cards: [String: BoardCard], visible: CGRect, zoom: CGFloat, dark: Bool,
                         selection: Set<String>, moved: [String: CGSize], hidden: String?)   // hidden: being typed in
      private(set) var changed: Int                         // layers touched by the last update
  }
  final class CardImages: Sendable {                        // drawn with Core Text off the main thread
      init(limit: Int = 64 << 20, ready: @escaping @MainActor () -> Void)
      func image(_ key: CardKey) -> CGImage?                 // nil: asked for, `ready` follows
      func drop()                                            // Lock Now, a new appearance
  }
  ```
- `CardKey`: the words shown, size, colour, level of detail, dark, and the scale (½, 1, 2 or 4 times the screen's). The old picture stays up until the new one comes.

Rules: only objects in view plus half a view around have layers, reused from a pool; implicit animations are off. Words are styled by `markdownRuns`, with its marks left out and a fade under a long note. `// ponytail: a layer per arrow; one picture of all arrows if 1,000 drop frames`.

- [ ] **Step 1: Write the failing tests:** `boardPanInsideTheMarginChangesNothing` (`changed == 0`); `boardLevelsDrawWhatTheyShould`: `root.render(in:)` into a bitmap at 100, 30 and 8%, light and dark, points sampled on a card, an arrow and a section; `boardPicturesStayWithinTheLimit`; `boardLockedCardHasNoPictureOfItsText`; `boardKeepsItsFrameBudget`: 500 cards, 1,000 arrows, pictures ready, 200 pan steps at each level and 50 zoom steps: prints the slowest, fails over three times the budget, as CI runs a debug build.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter board`: FAIL.
- [ ] **Step 3: Implement,** then the Kit check: PASS. Run the budget test with `-c release`; over the budget, stop and report. Commit `feat(kit): draw a whiteboard`.

### Task 11: Tauri: tools and editing

**Files:** create `app/src/components/BoardTools.tsx` (palette, floating bar, zoom), `BoardEditing.test.tsx`; modify `BoardPane.tsx`, `App.tsx`, `ShortcutsPanel.tsx`, `theme.css`

- [ ] **Step 1: Write the failing tests:**
  - `each letter picks its tool` on the canvas, on a Cyrillic layout by key position; `no letter does anything elsewhere`: in a sticky, an expanded card with and without Vim, the title, the palette, a dialog, with `isComposing` and with `keyCode` 229;
  - `a card is added, moved and connected without a mouse`: N, ⌥arrows, arrows, C, ⌥arrow, Enter, each spoken in an `aria-live` line; Tab leaves the canvas;
  - `words are saved after a pause and at the end`, as one undo step;
  - `an expanded card is the editor`: `EditorPane` with `paneId="card"`; typing shows in a pane with the same note and back; Esc and a click outside collapse it once `saves` is empty; with Vim Esc never does, `:q` does; a locked note asks for the password;
  - `undo on the board and in the card are two lists`; `a kept undo says why`; `a PDF or whiteboard card opens instead`; `Convert to Note`; `Delete Section and Contents`.
- [ ] **Step 2:** Run `pnpm --dir app test BoardEditing`: FAIL.
- [ ] **Step 3: Implement.** The canvas's own `onKeyDown` reads the keys. The floating bar is a toolbar that Tab reaches after the canvas.
- [ ] **Step 4:** Tauri check: PASS. By hand in `pnpm --dir app dev`: every tool once, at 900×600. Commit `feat(tauri): work on a whiteboard`.

### Task 12: Mac: the canvas

**Files:** create `apple/Waymark/Board/BoardDetailView.swift`, `BoardCanvasView.swift`, `BoardToolbar.swift`; modify `NoteDetailView.swift`, `Commands.swift`, `HelpWindow.swift`

**Interfaces:** produces `BoardDetailView(browser:id:)`, shown when `meta.board` is set; `BoardCanvasView: NSView`, the document view of an `NSScrollView` with `allowsMagnification`, 0.02 to 4, its frame fixed at ±100,000 points.

- [ ] **Step 1: Build it** as in the mockup's state Canvas, without the parts of the second plan:
  - a change of the clip view's bounds calls `BoardLayers.update`; new pictures after a pinch ends;
  - marquee, drag, resize handles, connect dots; double-click on nothing makes a text; notes dragged from the list land as cards;
  - `keyDown` reads the letters, by key position where the layout isn't Latin; `performKeyEquivalent` takes ⌘ keys only when the canvas is first responder, as ⌘G is Find Next in an editor; `undo:` and `redo:` go to the model's `UndoManager`;
  - words are typed in a plain `NSTextView` over the object, with an `UndoManager` of its own;
  - `accessibilityChildren`: one element per object in reading order, with its label, selected state and the actions Open, Edit, Connect and Delete; a move is announced at its end;
  - the other states in `ContentUnavailableView`s; no Lock Note, Version History, Make Template or Record.
- [ ] **Step 2:** Run `xcodegen --spec apple/project.yml --quiet` and the Mac build: no errors.
- [ ] **Step 3: Check by hand** in a scratchpad vault with 500 cards and 1,000 arrows: Instruments while panning and pinching; every key; "vncs" typed with Telex in a sticky and the title; light and dark.
- [ ] **Step 4:** Commit `feat(mac): whiteboards`.

### Task 13: Tauri: library, Add notes, On whiteboards

**Files:** `Sidebar.tsx`, `Palette.tsx`, `InfoPanel.tsx`, `LinksSection.tsx`, `App.tsx`, `theme.css`, new `AddNotes.tsx`; tests beside them

- [ ] **Step 1: Write the failing tests:** a "Whiteboards" group like PDFs, rows with ▦ and "12 objects"; New Whiteboard in the new-note menu and the palette opens it with the title focused; `Add notes`: search, several with Space, Enter adds them in a grid right of what is in view, one already there is selected, the board itself, templates and the Trash aren't offered; W offers only whiteboards; "On whiteboards · 2" in the info panel opens the board at that card; no lock, template or history for a board.
- [ ] **Step 2:** Run `pnpm --dir app test`: FAIL.
- [ ] **Step 3: Implement,** then the Tauri check and `cargo test -p waymark-app`: PASS. Commit `feat(tauri): whiteboards in the library`.

### Task 14: Mac: library, expanded card, links

**Files:** create `apple/Waymark/Board/ExpandedCard.swift`, `AddNotesSheet.swift`; modify `BoardDetailView.swift`, `SidebarView.swift`, `NoteListView.swift`, `BacklinksView.swift`

- [ ] **Step 1: Build it:** "Whiteboards" and New Whiteboard in the sidebar; rows and the Add notes sheet by Task 13's rules; "On whiteboards · 2" above "Linked from N notes"; the expanded card as mocked up, at least 520 wide and up to 70% of the window high: `TitleField` and `StyledEditor` on `model.expanded`, or `LockedNoteView`, in a view above the canvas and not inside it, closed by `onEscape` or a click outside, then focus back on the canvas.
- [ ] **Step 2:** Run `xcodegen --spec apple/project.yml --quiet`, the Kit check and the Mac build: PASS, no errors.
- [ ] **Step 3: Check by hand** in a scratchpad vault: one note typed in an expanded card and in a second window; ⌘Z in the card, then on the board; Lock Now with a locked note expanded; the board trashed from another window.
- [ ] **Step 4:** Commit `feat(mac): whiteboards in the library, notes open on the board`.

### Task 15: Docs and the whole check

**Files:** `README.md` ("Whiteboards", "Known limits", "Check by hand"), `docs/architecture.md` (`board.rs`, "A board is a note document"), the design (measurements, rulings made while building)

- [ ] **Step 1:** Write them. Known limits: an older Waymark and the iPhone show an empty note; `.canvas` paths work when Obsidian opens the export folder itself as its vault; undo ends with the window; 5,000 objects.
- [ ] **Step 2:** All four checks of Global Constraints and both builds: PASS. Commit `docs: whiteboards`.

### Task 16: iPhone. **Waits for the iPhone**

**Files:** `apple/WaymarkPhone/BoardScreen.swift` (new), `LibraryView.swift`

- [ ] `BoardLayers` in a `UIScrollView`, full screen; a second tap opens the note as a sheet, long press and drag moves; tools in the bottom bar; "Whiteboards" in the library; VoiceOver as on the Mac. Test: `phoneBoardShowsAndMovesACard`. Commit `feat(phone): whiteboards`.

## What only a person can check

- **Mac:** panning and pinching a board of 500 cards on a 120 Hz screen; a mouse without a trackpad; VoiceOver, moving and connecting a card with eyes closed.
- **Windows (WebView2) and Linux (WebKitGTK, X11 and Wayland):** `preview.html?board=500&pan`, on Linux also in GNOME Web, which is the same engine: 95% of frames within 17 ms. Whether a pinch reaches the page on WebKitGTK is unknown; Ctrl+wheel and the buttons always zoom. NVDA and Orca; UniKey and IBus Telex; 125 and 150% scaling; sharp text after a zoom.
- **Between apps:** one board open on two devices, both dragging; the export folder opened in Obsidian.
