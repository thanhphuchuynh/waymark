# Rune App, Plan 1: The Ground — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** From the trial to an app with one window in which the owner can write every day: lists, one note, locks, menus, keys, a safe start and a safe end.

**Architecture:** `desktop/` keeps the trial's editor. The trial's own handling of open notes goes; `Notes`, the state machine in `app-logic`, takes its place. One thread owns the vault and does numbered jobs. A table of commands feeds menus and keys.

**Tech Stack:** Rust 1.99.1 in `desktop/`, stable elsewhere. Rune at commit `1e8b886a0770d29dbcf9d014a9925afad739d33f`. `waymark-core`, `waymark-runtime`, `waymark-app-logic` by path. No other new dependency but `zeroize` (Task 9; the core has it already) and one for tests (Task 5).

**Spec:** [2026-12-31-rune-app-design.md](../specs/2026-12-31-rune-app-design.md). Boards: [rune-app](../../design/rune-app/index.html). What the trial found: `docs/superpowers/specs/2026-12-30-rune-trial.md`, on the trial's branch until Task 1.

**Relies on two branches,** both read for this plan. Names that a last commit there changed win.
- `app-logic`: `crates/app-logic`, and fixes in `core` and `runtime`.
- `rune-app`: the trial in `desktop/`, **with hidden marks finished** (`tests/marks.rs`, `Styles::whole_pairs`, `App::release`).

**What waits.** The person's check of Telex and VoiceOver (design §1) hasn't been made. Tasks 1 and 2 are done anyway: the first is a move, the second serves any app. **Task 3 starts after the check,** or by the owner's word that it may start before.

## Which tasks run at the same time

Tasks in one row share no file. Merge a row, run all checks, then start the next. In row D, Task 7 commits its Step 1 first, and Task 8 starts from that commit.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** one branch, folders, colours · **2** keys, room, and a door for the copy | 1: `desktop/`. 2: `crates/app-logic/src/{keys,layout}.rs`, `crates/runtime/src/{lib,copy}.rs` and their tests |
| B | **3** the vault's thread and open notes · **4** another width, and 1 MB | 3: `app.rs`, `state/worker.rs`, `editor/{pane,input}.rs`, `tests/{common,window,notes}`. 4: `views/editor.rs`, `editor/{place,width,first}.rs`, `examples/measure.rs`, `tests/{place,width}.rs` |
| C | **5** opening and quitting · **6** the editor's rules | 5: `main.rs`, `app.rs`, `state/open.rs`, `views/{window,bar,dialogs}.rs`, `Cargo.toml`, `tests/{common,open,quit,way_back}`. 6: `editor/{input,editing,blocks,pane}.rs`, `views/editor.rs`, `tests/{editor,blocks}.rs` |
| D | **7** commands and menus · **8** lists | 7: `commands.rs`, `editor/input.rs`, `views/{window,help}.rs`, `tests/commands.rs`. 8: `state/library.rs`, `views/{sidebar,list}.rs`, `state/worker.rs`, `app.rs`, `tests/lists.rs` |
| E | **9** locks · **10** package, then the whole check | 9: `state/locks.rs`, `views/{locked,dialogs,window}.rs`, `app.rs`, `tests/locks.rs`. 10: `Cargo.toml`, `main.rs`, `.github/workflows/ci.yml`, `docs/` |

Paths without a folder are under `desktop/src/`, tests under `desktop/tests/`. A task that needs a line in a file of its neighbour asks for it in its report; whoever merges writes it.

## Rulings

Decisions made without asking.

1. **One window, one pane, in this stage.** `PaneId { window: 0, pane: 0 }` everywhere. *Cost:* tabs and panes touch `views/window.rs` again in stage 2; `Notes` is ready for them.
2. **A text from outside can't be undone,** as in the trial. *Cost:* with two panes, stage 2 has to look at this again.
3. **What the person types goes to `Notes` as one edit,** from the first changed letter to the last. With several carets it is several, by `small_edits`. *Cost:* none seen; two devices writing at once merge a little coarser.
4. **The sync key is read where the Mac app put it:** `keychain_service: Some("app.waymark.mac")` in the package. No sync settings in this stage. *Cost:* macOS asks once for each new build.
5. **Closing the window quits.** There is no tray yet.
6. **Nothing of the window is remembered,** neither its size nor the last note. Stage 2 has settings and coming back.
7. **Diagrams and formulas show their source,** and an inline formula too.
8. **No find in the note.** It is the first task of stage 2. *Cost:* a gap one feels every day.
9. **On Windows and Linux a digit with Ctrl is taken as what it types.** On a French keyboard Ctrl+1 then does nothing. Stage 1½ mends it.

## Global Constraints

- **No typed word is lost.** When in doubt keep it, even twice.
- `desktop/` never opens the real vault unless it is built with the feature `packaged` (Task 5). Tests use `tempfile`, checks by hand a folder made with `--fill`, or a copy.
- Only `editor/` and the two text fields' views call `TextEdit`. Only `state/worker.rs` locks the vault. The window's thread never does.
- Places are UTF-8 bytes in the app and in `app-logic`, UTF-16 in the core. `Notes` converts.
- Nothing is drawn at rest. Each task that adds movement checks it, as `tests/window.rs` does.
- Movement: `SNAP` for what is chosen, opens or makes room, `SNAP_EXIT` for what leaves, `POP` only for a tick and an opened lock, all from `rune::tok::motion`. Under `cx.is_reduced_motion()` a fade of 90 ms, or nothing.
- Every control has a name for a screen reader (`El::label`, `El::role`) and can be reached by keyboard.
- **Numbers that must hold,** release build, on the machine the trial used, CPU of the window's thread: a letter in 10 KB under 1.5 ms, 100 KB under 2.5, 1 MB under 10; opening 100 KB under 60 ms.
- Exact words, from `app-logic` where they are there: `words::describe`, `DELETED_ELSEWHERE`, `LOCKED_TYPING`, `SAVES_RETRY`. New ones are in the tasks.
- **Desktop check:** `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`. **Core check:** `cargo test -p waymark-core -p waymark-runtime -p waymark-app-logic` and `cargo clippy --workspace --all-targets -- -D warnings`.
- One target folder for all worktrees (`CARGO_TARGET_DIR`): one build takes about 5 GB.
- One commit a step group, `feat(desktop): …`, `fix(core): …`, `test(desktop): …`.

## Review Focus

1. **A letter that goes into the wrong note, or nowhere:** switching while composing, a note that arrives late, a new note.
2. **The order around quitting and locking,** and what happens when the disk is full in the middle.
3. **What is left in memory** of a locked note: pictures, heights, links, search results, undo.
4. **Input methods** beside each new key, menu command and drawn block.
5. **Work per letter:** nothing that walks the whole text again, no lock on the window's thread.

---

### Task 1: One branch, folders, colours

**Files:** all of `desktop/`; `Cargo.lock` and `desktop/Cargo.lock` as merges make them.

**Interfaces — Produces:** the folders of the design's §3; `theme::Theme`; `waymark-app-logic` as a dependency.

- [ ] **Step 1: One branch.** From `main`: merge `app-logic`, then `rune-app`. Run the Core check and the Desktop check. Both green before anything moves.
- [ ] **Step 2: Move, change nothing.** `git mv`, then `mod` lines and `use` paths:

  | From | To |
  |---|---|
  | `blocks.rs` `editing.rs` `history.rs` `markdown.rs` `place.rs` | `editor/` |
  | `app.rs`: `Page`, `Drawn`, `Links`, `word_at` | `editor/pane.rs` |
  | `app.rs`: `focus`, `release`, `enter`, `edited`, `complete`, `apply`, `undo`, `pick`, `key`, `press`, `click_again`, `tick_or_link`, `ticked` | `editor/input.rs`, as `impl App` |
  | `view.rs`: `window`, `view` | `views/window.rs` |
  | `view.rs`: `sidebar`, `rail` · `list`, `list_key`, `note_row`, `day`, `slide` · `editor`, `guess`, `block`, `table`, `land`, `show_tick`, `ticked`, `completion`, `spans`, `fills`, `span` | `views/sidebar.rs` · `views/list.rs` · `views/editor.rs` |

  `app.rs` keeps `App`, `new`, `slide`, `poll`, `hear` and the rest. `vault.rs` and `fill.rs` stay. The tests change only their `use` lines and stay green. Commit.
- [ ] **Step 3: Failing tests** in `tests/theme.rs`:
  - `text_can_be_read`: for both themes, `strong`, `ink` and `muted` on `side`, `list` and `page`, and `amber_ink` on `here`, have a contrast of at least 4.5; `faint` and `edge` on `page` at least 3. The formula of WCAG in the test.
  - `dark_and_light_change_the_open_note`: a note with a link is open, then `rt.set_system_dark(false)`: the link's span has the light blue. (`Page::spans` is kept between frames, so it must be made anew.)
- [ ] **Step 4: Write `theme.rs`.** `pub struct Theme { pub side: Color, … }`, all fields `Color`; `pub fn theme(dark: bool) -> &'static Theme` over two `LazyLock`s; `cx.system_dark()` says which. The view functions take `t: &Theme`. Values, light and dark:

  | | | | | | |
  |---|---|---|---|---|---|
  | side | eae8e3 151618 | list | f6f5f2 1a1b1e | page | ffffff 1f2023 |
  | fill | f2f0eb 292b2f | hover | e9e6e0 24262a | sel | dfdbd3 2f3136 |
  | here | f7dfb2 4b3b20 | here_thin | efe0c6 30291c | line | dedad2 313338 |
  | edge | 8b8880 767b84 | strong | 0f1012 f6f7f8 | ink | 232529 dfe1e5 |
  | muted | 53565d adb2ba | faint | 65686f 949aa3 | amber | b96f00 f2a93b |
  | amber_ink | 7f4e00 f5c77a | amber_bg | fbeed6 3b3121 | blue | 2354c4 8fb4ff |
  | blue_bg | e4ecfc 28344c | teal | 146b55 6fd0b3 | on_teal | ffffff 0d211b |
  | coral | ae361b f79b82 | coral_bg | fde7e0 45281f | act | 8f5400 f2a93b |
  | on_act | ffffff 241703 | purple | 7446b3 c0a0ee | pick | cfdffb 2b3d5e |

  Sizes as constants beside them: `BAR 48`, `ROW 27`, `SIDE_W 228`, `LIST_W 296`, `TEXT_W 640`, `PAD_X 44`, `PAD_TOP 32`, `R1 4`, `R2 7`, `R3 12`; text sizes 11.5, 13, 15, 20, 28; body 15 with a line of 24.75; headings 24, 20, 16.5 and from the fourth on 15 in `muted`; mono 13.
- [ ] **Step 5: Use them.** The spans hold colours, so `Page` keeps for which theme they were made and `look` makes them anew when it differs. `RAIL_WIDTH` becomes `SIDE_W`, `LIST_WIDTH` `LIST_W`.
- [ ] **Step 6: Both checks, commit,** with three pictures (`--snap`) in the report: light, dark, 700 wide.

**What can be tried:** the trial, in the colours of the boards, light and dark.

---

### Task 2: Keys, room, and a door for the copy

**Files:** `crates/app-logic/src/keys.rs`, `layout.rs`, `tests/keys.rs`, `tests/layout.rs`; `crates/runtime/src/lib.rs`, new `crates/runtime/src/copy.rs`, new `crates/runtime/tests/copy.rs`. Start from `app-logic`.

**Interfaces — Produces:**

```rust
// waymark_runtime
impl Runtime {
    /// As `open`; `before` runs while the vault's lock is held and before anything in it is opened.
    pub fn open_after(dir: &Path, opts: Options, listener: Arc<dyn Listener>,
        before: impl FnOnce(&Path) -> Result<(), String>) -> Result<Runtime, OpenError>;
}
/// Copies the vault's folder to `to`, unless `to` is there or the vault has no notes yet. True: a copy was made.
pub fn copy_once(vault: &Path, to: &Path) -> std::io::Result<bool>;
```

- [ ] **Step 1: Failing tests, keys.** Change `the_keys_of_both_apps` to the table of the design's §6, every row of it. New: `the_macs_meaning_wins`: for each command with a Mac key made of `Mod`, or `Mod-Shift`, and one letter, digit or sign, `other` has the same key, but for `trashListed`, `toggleSidebar` and `findReplace`. `altgr_types`: with `alt_gr: true` no command is found for any letter. `vim_keeps_its_keys`: with Vim on, in the text, not on a Mac, Ctrl with O P B E H T D Y F N W `[` is no command; Ctrl+K is `link`.
- [ ] **Step 2: Change `COMMANDS`.** Take out `togglePreview`, `focusPane1`, `focusPane2`. Add `c("otherPane", "Go to the Other Pane", View, Window, &["F6"], &["F6"])`. Set every row of §6. In this notation: palette `["Mod-o", "Mod-p"]` on both; sidebar elsewhere `["Mod-Shift-s"]`; tabs on the Mac `["Mod-[", "Ctrl-Shift-Tab"]` and `["Mod-]", "Ctrl-Tab"]`, elsewhere `["Mod-[", "Mod-Shift-Tab"]` and `["Mod-]", "Mod-Tab"]`; redo elsewhere `["Mod-Shift-z", "Mod-y"]`; `addCursor` `["Alt-click"]` on both; quick note elsewhere `["Mod-Alt-Space"]`, quit `["Mod-q"]`, find and replace `["Mod-h"]`; `leaveEditor` `["Esc, then Tab"]` on both. `.vim(…)` marks the keys of the last test. `no_key_is_used_twice_in_the_same_place` stays green: `previousDay` is in the Journal and `prevTab` in the window, so that test gets one named exception for these two pairs. Say in the module's comment that this is the new app's table: the present apps have their own.
- [ ] **Step 3: Room.** `RAIL` goes from `layout.rs`: the new app has no strip of icons. `Saved::default()` has `sidebar_width: 228.0`. The tests' numbers change by 44.
- [ ] **Step 4: Failing tests, copy.**
  - `a_copy_has_everything_but_three_things`: a vault with a note, a locked note, a picture and `sync-config.json`; the copy opens with `Vault::open`, both notes are there, the picture too; no `vault.lock`, `app-endpoint.json`, `index.sqlite*`.
  - `only_once`: a second call returns `false`, and the copy still has the old text.
  - `a_copy_that_broke_off_is_made_again`: a folder `<to>.partial` with half of the files is there; after the call `to` is whole and `.partial` is gone.
  - `an_empty_vault_has_no_copy`: `Ok(false)`, and nothing is made.
  - `nothing_is_open_while_it_runs`: `open_after`'s closure sees that `agent::lock_vault_waiting(dir, Duration::ZERO)` fails; when the closure returns `Err("x")`, `open_after` gives `OpenError::Other("x")`, the lock is free, and no file in the vault has changed.
- [ ] **Step 5: Implement.** `open` becomes `Self::open_after(dir, opts, listener, |_| Ok(()))`; the closure runs between the lock and `Vault::open`. `copy_once`: the vault has notes if `workspace.loro` is there or `notes/` isn't empty; walk with `std::fs`, `fs::copy` each file (on the Mac this makes a clone, which takes no room), `sync_all` on the files of `notes/` and `pending/`, then rename `.partial`. Links in the folder are not followed: they are an error with the file's name.
- [ ] **Step 6: Core check, commit.**

**What can be tried:** nothing yet.

---

### Task 3: The vault's thread and open notes

The heart of the stage. The trial's saves (`Ask`, `Told`, `sent`, `base`, `outdated`, `behind`, `asked`) go; `Notes` decides.

**Files:** `app.rs`, `state/worker.rs` (new; `vault.rs` goes), `editor/pane.rs`, `editor/input.rs`, `tests/common/mod.rs`, `tests/window.rs`, `tests/marks.rs` as needed, new `tests/notes.rs`; `views/*` only where a name changed.

**Interfaces — Consumes:** `waymark_app_logic::notes::{Notes, Event, Order, Job, Reply, Show, PaneId, Notice, Ticket, Stamp}`, `open_note::Failure`, `edits::small_edits`, `apply`. The model to copy is `crates/runtime/tests/notes/adapter.rs`: its `run`, `read`, `find` and `failure` do each `Job` right.

**Produces:**

```rust
// state/worker.rs
pub enum Ask {
    Do(Ticket, Job),          // of Notes
    Books, List(Listed),      // Task 8 widens these
    Picture(String), Titles(String), Titled(String),
    Change(Change),           // Task 8: move, status, pin, Trash …
    Shutdown,
}
pub enum Told {
    Answer(Ticket, Result<Reply, Failure>),
    WriteError(Option<String>),
    Changed(Option<String>),  // a note, or any
    Books(Vec<Notebook>), List(Vec<NoteSummary>),
    Picture(String, Option<Vec<u8>>), Titles(String, Vec<String>), Titled(Option<String>),
    Sync(SyncStatus),
    Failed(String), Down(Result<(), String>),
}
pub struct Worker { pub told: Receiver<Told>, pub runtime: Arc<Runtime>, /* … */ }
impl Worker {
    pub fn new(runtime: Arc<Runtime>, told: (Sender<Told>, Receiver<Told>)) -> Worker;
    pub fn ask(&self, ask: Ask);
    pub fn wake_with(&self, waker: rune::Waker);
}
// app.rs
pub const PANE: PaneId = PaneId { window: 0, pane: 0 };
impl App {
    pub fn event(&mut self, event: Event);   // handle, then do every order
    pub fn finish_word(&mut self);           // ends composing in the title or text, and says it
}
```

`Listed` is `{ item: Item, query: String }` for now; `Change` an empty enum.

- [ ] **Step 1: Failing tests** in `tests/notes.rs`, with the real vault as the trial's tests have it:
  - `each_letter_is_saved_and_in_the_notes_own_line_ends`: a note `"a\r\nb\r\n"`; the field shows `"a\nb\n"`; type `é` after `a`; the vault has `"aé\r\nb\r\n"`. (`windows_line_ends_stay` in `window.rs` changes to this.)
  - `a_word_is_not_lost_when_another_note_is_chosen`: in each of `INPUTS`, half a word is composed, a click on another row; the first note has the word, the second is untouched.
  - `nothing_can_be_typed_until_the_note_is_there`: hold the vault's lock from the test, choose a note, type; no field has the keyboard and no note has the letters.
  - `a_held_arrow_reads_only_where_it_stops`: thirty notes, thirty times Down within one second of the test's frames; at most five `Job::Read`.
  - `a_change_from_an_agent_keeps_the_caret`, and with a word composed it comes after the word (from `a_change_from_outside_waits_for_the_word`).
  - `a_failed_save_is_tried_again`: take the write permission from the vault's folders, as `crates/runtime/tests/notes/vault.rs` does; type; `App::notes.bar(…)` has `unsaved`; give it back; within three seconds it is saved, once.
  - `a_new_note_takes_the_keyboard_in_its_title`.
  - `random_typing_switching_and_outside_changes`: 2,000 steps with `Dice`; at the end each note in the vault is what the model says.
- [ ] **Step 2: Run them.** They fail to build.
- [ ] **Step 3: `state/worker.rs`.** The listener (`note_changed`, `notes_changed`, `sync_status_changed`, `save_error_changed`) only sends `Told` and wakes. `WriteError` goes out before the answer of the job that caused it: after each `Do`, compare `runtime.save_error()` with the last one told, send, then the answer. `Shutdown` calls `runtime.shutdown()` and sends `Down`. The trial's joining of waiting saves goes: `Notes` sends one save at a time for a note.
- [ ] **Step 4: `App::event`.** `now` is milliseconds since the start of the app. Orders in their order:

  | Order | What the app does |
  |---|---|
  | `Vault(ticket, job)` | `ask(Ask::Do(ticket, job))` |
  | `Pane(_, show)` | the pane, below |
  | `Forget { note }` | drops everything made of its text: the page, `pictures`, all of `heights` (its keys don't say whose they are), `links`, `click` |
  | `UnsavedChanged` | the bar is drawn from `notes.bar(note)` |
  | `Say(notice)` | a line under the bar, until the next choice or its × |
  | `Wake(at)` | kept; `poll` sends `Event::Wake` when it is time and asks `tx.wake_after` |
  | `StopSync` | `runtime.cancel_sync_round()` on a thread of its own: it can take 2 s |
  | `AskFirst` | `Event::QuitAnswer(true)`: there is no recording yet |
  | `Flushed`, `AskQuit`, `Quit` | kept in a field for Task 5; until then `Quit` ends as the trial did |

  | Show | The pane |
  |---|---|
  | `Nothing`, `Loading`, `Locked`, `Broken`, `Kept` | no `Page`; what to show instead is an enum `Instead` that the view reads. `Loading` shows nothing for 150 ms, then "Opening…" |
  | `Text { note, stamp, title, text, focus }` | `Page::new`; the keyboard goes to the title if both are empty, else to the text |
  | `Edit(edits)` | `take_in(&mut page.body, &mut page.history, &apply(&page.body.text, &edits))`, then `absorb`, and nothing is said |
  | `Title(t)`, `Focus` | as they say |
  | `FinishWord` | `finish_word()`; its `Typed` and `Composing` are handled after the orders that are left |

  Events that come up while orders are done wait in a queue.
- [ ] **Step 5: The pane tells.** `absorb` keeps its work (styles, blocks, undo) and gives `Vec<Edit>`: one from `difference`, or `small_edits(&sent, &text)` when `body.has_extra_carets()`. The undo step stays the one difference in both cases. `edited()` sends `Event::Typed` with the page's stamp; when `is_composing()` of title or text changes, `Event::Composing` after it. `title_edited` sends `TitleTyped`. A choice of the person calls `finish_word()` first, then `Event::Choose`. Every other click or focus in the list or sidebar sends `Event::Moved`.
- [ ] **Step 6: New, trash, links.**
  - New: `Want { pane, key: format!("new:{n}:{notebook}"), uses: None }`, with `n` counted up, or the second New finds the first note. The worker's `find` makes the note in the notebook that the key names (empty: Inbox).
  - Trash: `CloseNote { note }` first, then the vault's `trash_note`, then the next row is chosen.
  - A `[[link]]`: `Titled(title)` gives the id of the note with that title, as the trial's `OpenTitled` finds it; then `Choose`. No such note: nothing happens, as in the trial.
- [ ] **Step 7: Run all tests; then `measure -- DIR --short`** against the trial's numbers: a letter in 1 MB may cost at most 2 ms more. If `Notes` needs more, find which walk does it before going on. Commit.

**What can be tried:** the same window. Type, switch quickly, edit the note with an agent meanwhile.

---

### Task 4: Another width, and 1 MB

**Files:** `views/editor.rs`, `editor/place.rs`, new `editor/width.rs`, new `editor/first.rs`, `examples/measure.rs`, `tests/place.rs`, new `tests/width.rs`. From `Page` it reads only `body`, `drawn` and `spans`; it adds two fields, `pub width: Width` and `pub first: Option<usize>`. Beside Task 3 it may write only these lines in the neighbour's files: the two fields with their first values in `editor/pane.rs`, and in `app.rs` the lines of Step 5 in `poll`. Merge it after Task 3 and run its tests again.

**Interfaces — Produces:** `width::Width { pub fn new(wide: f32) -> Self; pub fn follow(&mut self, wanted: f32, heavy: bool, now: f64) -> f32; pub fn waits(&self) -> bool }` · `width::heavy(bytes: usize, blocks: usize) -> bool` · `first::cut(text: &str) -> Option<usize>`.

- [ ] **Step 1: Measure first.** Add `--width` to `measure`: a window going from 1180 to 900 in 30 steps, for 100 KB with 20 blocks and 1 MB with 100, all CPU of the drag and of the last frame. Write the numbers down.
- [ ] **Step 2: Failing tests.**
  - `the_text_is_640_at_most`: in a window of 1600 the column is 640, and going to 1700 lays nothing out again (`cx.layout_size` of a block's key is the same and no height is guessed).
  - `a_short_note_follows_at_once`; `a_long_note_follows_when_the_drag_rests`: 60 KB; during 30 frames of dragging the text keeps its width; 120 ms after the last one it has the new one, and `moved()` is at most 0.5 pt.
  - `the_sidebar_too`: closing it in a long note lays the text out once.
  - `a_table_that_wraps_is_guessed_well`: ten tables with cells of 5 to 200 letters at 640, 480 and 360 wide; the guess is off by at most one line of a row, and in at least 8 of 10 it is right.
  - `the_first_screen_of_a_long_note`: 1 MB; the first frame has the title and the text's first lines, `rt.state` has a cut; two frames later the field is there with all of it. A letter typed between them is in the note, at the caret.
- [ ] **Step 3: The column.** `wide = (pane - 2.0 * PAD_X).min(TEXT_W)`, where the pane is the window less sidebar and list. `heavy(bytes, blocks)` is `bytes > 50_000 || blocks > 10`. `follow` returns the old width until `wanted` hasn't changed for 0.12 s; meanwhile the view asks for `tx.wake_after`. The paper is then laid out at that width, at the left edge of the pane, and cut off.
- [ ] **Step 4: The guess for a table.** A row is as high as its highest cell: `ceil(letters * 7.4 / (column - 24.0)).max(1)` lines of 19.75, and 15 around. `column` is `wide / columns`. Take the numbers from what the drawn table really has; 7.4 is a guess for the mean letter at 13 pt.
- [ ] **Step 5: The first screen.** `cut(text)`: `None` under 200,000 bytes, else the last line end before byte 6,000. While `page.first` is some, the view draws `text(&body.text[..cut])` with the same style, width and spans in place of the field. The next `poll` clears it and asks for one more frame. **A key that comes in between clears it first,** and is then handled in the field: the field is mounted and focused by `rt.frame` before the key goes on, or, if that isn't possible from a handler, the key waits in a small queue in `App` that `poll` empties.
- [ ] **Step 6: Measure again.** Wanted: the first screen of 1 MB in under 60 ms; the drag in 100 KB with 20 blocks under 8 ms a frame, and one frame of at most 60 at its end. **If the first screen doesn't come under 60 ms, or a letter could be lost, take Step 5 out again** and write why into the design's §8. Commit with the table of numbers.

**What can be tried:** a note of 1 MB from `--fill`: open it, drag the window's edge, close the sidebar.

---

### Task 5: Opening and quitting

**Files:** `main.rs`, `app.rs`, `state/open.rs` (new), `views/window.rs`, `views/bar.rs` (new), `views/dialogs.rs` (new), `Cargo.toml` (feature `packaged = []`; dev-dependency below), `tests/common/mod.rs`, new `tests/open.rs`, `tests/quit.rs`, `tests/way_back.rs`.

**Interfaces — Consumes:** `Runtime::open_after`, `copy_once`, `Notes`, `Ask::Shutdown`, `Told::Down`. **Produces:**

```rust
// state/open.rs
pub enum Opening { Going, InUse, Failed(String), Open }
pub fn folder(args: &[String], packaged: bool) -> Result<PathBuf, String>;
pub fn copy_folder(vault: &Path) -> PathBuf;   // beside the vault: "<name> before the new app"
pub fn open(dir: PathBuf, packaged: bool, done: impl FnOnce(Result<Runtime, OpenError>) + Send + 'static);
// app.rs
impl App { pub fn quit_asked(&mut self, wait: Duration) -> rune::QuitResponse; }
```

- [ ] **Step 1: Failing tests, opening.** `the_real_vault_only_when_packaged` (from the trial's `the_real_vault_is_refused`; with `packaged` and no `--data-dir` it is `agent::default_data_dir()`, with one it is that one). `a_vault_in_use_says_so_and_opens_after`: the test holds `agent::lock_vault`; the window shows "Waymark is open in another app." and Try Again; let go, press it, the list comes. `a_copy_is_made_once_before_anything_opens`. `without_a_copy_it_doesnt_open`: the folder beside the vault can't be written; the window says "Waymark couldn't make a copy of your notes before opening them: …", the vault's files are unchanged. `the_window_is_there_at_once`: the first frame is drawn while the vault is still being opened.
- [ ] **Step 2: Failing test, the way back.** Dev-dependency `waymark-core-0-2 = { package = "waymark-core", git = "<the public address of this repository>", tag = "v0.2.0" }`. `an_older_waymark_reads_what_this_one_wrote`: a vault made by the old core with a plain and a locked note and a notebook. The app opens it, types in both, makes a note, moves one, quits. The old core opens it: all texts, titles and notebooks are there; it unlocks and reads the locked note; it writes, and the app reads that. Do it once with the index as it is. If the old core can't use the newer index, the test removes `index.sqlite*` first, and the design's sentence on this stays as it is; if it can, say so there.
- [ ] **Step 3: Failing tests, quitting.**
  - `quitting_saves_the_word_being_composed`, for each of `INPUTS`: half a word, `quit_asked`, then the vault is opened anew and has it.
  - `it_waits_for_a_slow_vault_and_says_so`: the test holds the vault for 1.5 s: the answer is `Defer`, the window says "Saving…", then the app ends by itself.
  - `it_asks_when_something_isnt_saved`: the disk can't be written: "Quit without saving?" with the note's title and why, Cancel (default), Copy Text, Quit Anyway. Cancel: everything goes on, and typing works.
  - `an_edit_by_an_agent_after_the_last_save_is_saved_too`.
  - `quitting_twice_is_quitting_once`.
- [ ] **Step 4: Opening.** `open` runs on a thread: it waits for the lock (5 s), makes the copy, opens, and calls `Runtime::start`. Options: `agent_endpoint: true`, `auto_sync: true`, `keychain_service` as in Ruling 4 when packaged and without `--data-dir`, else `None`. `App` starts in `Opening::Going`; `App::new` no longer takes a vault. The tests' `open` waits for `Opening::Open`. If it takes over a second the window says "Opening your notes…", and while the copy is made "Making a copy of your notes first…".
- [ ] **Step 5: Quitting.** `.on_quit_request(|s, _| s.quit_asked(Duration::from_secs(1)))`. `quit_asked`: `finish_word()`, `Event::Quit`, then take answers from the worker, for up to `wait`, and hand each to `Notes`. When `Order::Quit` comes: `Ask::Shutdown`; `Down(Ok)` → `QuitResponse::Quit`. Else `Defer`: `poll` goes on with it and calls `tx.quit()` after `Down(Ok)`. `Down(Err(why))` → say it, and begin again with `Event::Quit`. This is the only place where the window's thread waits. On the Mac `Defer` also stops a logout, so this second is worth it. `on_quit` stays as a last net: it only drops the worker.
- [ ] **Step 6: The bar over the note,** from `Notes::bar`: "The disk is full. Waymark keeps your edits in memory and retries; don't quit until this goes away." when the error says so, else the error and `SAVES_RETRY`; for a note deleted elsewhere `DELETED_ELSEWHERE`. Copy Text calls `tx.copy(notes.copy_text(id))` and sends `Event::Copied`. `role("alert")`. It appears at once, without movement.
- [ ] **Step 7: All checks, commit.**

**What can be tried:** start the app twice. Quit in the middle of a Vietnamese word and look. Fill a small disk image, put the vault there, and type.

---

### Task 6: The editor's rules

The trial has its own rules for Return, Tab, ticks and tables. `app-logic` has the shared ones, with more cases. One set stays.

**Files:** `editor/input.rs`, `editor/editing.rs`, `editor/blocks.rs`, `editor/pane.rs`, `views/editor.rs`, new `tests/editor.rs`, `tests/blocks.rs`.

**Interfaces — Consumes:** `text_commands::*`, `table_commands::{run, TableAction::InsertTable}`, `blocks::{note_blocks, BlockKind, Table}`, `Change`. **Produces:**

```rust
// editor/input.rs
impl App {
    /// One of the text commands of keys::COMMANDS, by its id. False: not one of them, or no text.
    pub fn text_command(&mut self, id: &str) -> bool;
    fn change(&mut self, change: Change) -> bool;   // edits, then anchor and head, as one step of undo
    fn open_link(&mut self, target: &str, tx: &mut Tx);
}
```

- [ ] **Step 1: Failing tests** in `tests/editor.rs`, each in the window, with the text before and after and `|` for the caret:
  - `text_commands_from_their_ids`: `bold italic code link heading1 heading2 heading3 checkbox indent outdent insertTable`, each once, then one undo gives the text from before.
  - `return_and_tab_are_the_shared_rules`: the cases of the trial's `return_tab_and_typing` stay right; new: a numbered list goes on and is numbered anew, Return in a quote, Tab with three items selected.
  - `return_in_a_word_being_composed_is_the_input_methods`, for each of `INPUTS`.
  - `a_command_ends_the_word_first`: a composed word, then `text_command("bold")`: the word is in the text and bold.
  - `spelling_leaves_code_alone`: in `` a `cose` helo `` only `helo` is given to the checker.
  - `three_carets_type_in_three_places`: with `body.add_caret` twice; one undo takes all three back.
  - `a_web_address_opens_only_when_asked`: a plain click puts the caret there; with ⌘ it opens. `javascript:`, `file:` and `data:` never do.
  - `words_are_counted`: `Tiếng Việt đường thật` is 4; a drawn table's words count.
- [ ] **Step 2: Failing tests** in `tests/blocks.rs`: `blocks_are_the_shared_ones`: for each case of `crates/app-logic/tests/blocks.rs` that is a table, the app draws one at the same range; a Mermaid fence and `$$` show their source. `cells_keep_their_side`: `:--`, `:-:`, `--:`.
- [ ] **Step 3: Replace.** `editing::newline` → `text_commands::return_key`; `indent` → `tab` and `shift_tab`; `tick` → `toggle_checkbox` at the box's place; `link_typed` → `wiki_prefix`. What is left of `editing.rs` is `Edit::apply`, `complete_link`, `difference`. `blocks::find` keeps pictures, and takes tables from `note_blocks`. The trial's tests for these functions go where `app-logic` has the same case, and stay where it doesn't; list both in the report.
- [ ] **Step 4: What a letter costs.** `note_blocks` reads the whole text. Call it only when the edit touched a line with `|`, `` ` ``, `~` or `$`, or when a drawn block was touched; else move the known ranges by the edit. `a_letter_costs_the_same`: `measure -- DIR --short` before and after, at most 0.3 ms more in 1 MB. Known limit of the shared rules: one Tab in a table reads the whole table.
- [ ] **Step 5: Spelling, carets, links, words.** `.spellcheck(true).spellcheck_skip(ranges)` with the ranges of code, links, tags and addresses from `Styles`. `.multi_caret_click(MultiCaretClick::Alt)`. `selectNextMatch`: the word at the caret, or the next place of the selected words, with `add_selection`. Links go through one function, `open_link`: `[[…]]` is a note; `http`, `https`, `mailto`, `tel` go to `tx.open_url`; anything else does nothing. The words are counted when typing rests for 300 ms.
- [ ] **Step 6: The footer:** the notebook's path at the left, "128 words" at the right, 11.5 pt, `muted`.
- [ ] **Step 7: Desktop check, commit.**

**What can be tried:** lists, headings, ticks, a table made by typing, several carets with ⌥-click, red lines under misspelt words.

---

### Task 7: Commands and menus

**Files:** `commands.rs` (new), `editor/input.rs` (its `run` and `state_of`), `views/window.rs`, `views/help.rs` (new), new `tests/commands.rs`; stubs in `state/library.rs` and `state/locks.rs`.

**Interfaces — Produces:**

```rust
// commands.rs
pub fn run(app: &mut App, id: &str, tx: &mut Tx) -> bool;
pub fn state_of(app: &App, id: &str) -> State;            // { enabled: bool, checked: bool, title: Option<&'static str> }
pub fn place(app: &App, tx: &Tx) -> Place;                // where the keyboard is
pub fn on_key(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool;
pub fn menus(app: &App) -> Vec<MenuItem<App>>;
// each owner: state/library.rs, state/locks.rs, editor/input.rs
pub fn run(app: &mut App, id: &str, tx: &mut Tx) -> bool; // false: not mine
pub fn state_of(app: &App, id: &str) -> Option<State>;
```

- [ ] **Step 1: The seam, committed first, for Task 8.** `commands::run` asks the owners one after the other. `library::run` has `newNote` and `trash` as they are now; `locks::run` returns `false`. `views/sidebar.rs` gets `pub fn sides(s: &App, t: &Theme, cx: &mut Cx<App>) -> El`, which holds sidebar and list; `views/window.rs` calls only that, so that Task 8 can change how they lie without it. The fields that Task 7 needs in `App` (`handle: Option<AppHandle<App>>`, `menu_was`, `help`) come in this commit too.
- [ ] **Step 2: Failing tests.**
  - `a_key_press_as_app_logic_wants_it`, a table: ⌘B, ⇧⌘Z, ⌃⌘S, ⌘[ on the Mac; Ctrl+B, Ctrl+Shift+Z, Ctrl+/, F6 elsewhere; Ctrl+V on a Russian keyboard (`Command('v')`); AltGr+Q on a German one is no command and types `@`; a held ⌘N makes one note.
  - `every_command_has_a_home`: for each of `COMMANDS` either some owner knows its id, or it is in the test's list `LATER` with its stage. So a new command can't be forgotten.
  - `the_menu_shows_only_what_works`: no item from `LATER`; titles, keys and order are those of the table; what can't be done now is grey.
  - `a_menu_command_first_ends_the_word`: a composed word, the item New Note is invoked (`MenuItem::invoke`): the word is in the old note.
  - `keys_do_nothing_behind_a_dialog`.
  - `pin_says_unpin`.
  - `every_key_of_the_table_is_a_shortcut_for_rune`: each key that isn't a click or "Esc, then Tab" parses as `Shortcut`.
- [ ] **Step 3: From Rune's key to a `Press`.** Rune gives `Key::Command(char)` or `Key::Text`, `Mods`, `tx.key_repeat()` and `tx.key_modifier_state().alt_graph()`. `tx.key_platform()` says which system it is, so that the tests can set it with `rt.set_key_platform`. On the Mac `meta` is `mods.cmd`, `ctrl` is `mods.ctrl`; elsewhere `ctrl` is `mods.ctrl` and `meta` is `mods.logo`. `code` is made from the character: `KeyB` for `b`, `Digit1` for `1` (Ruling 9). Named keys have the names that `keys.rs` uses: `Tab`, `Enter`, `Escape`, `Backspace`, `Delete`, `ArrowDown`, `F6`. `.on_key_capture(commands::on_key)`: it isn't called while a word is composed, which is right. A key of `Place::Editor` counts only when `tx.focused()` is `body`.
- [ ] **Step 4: Menus.** `MenuItem::with_action(name, move |s, tx| { s.finish_word(); run(s, id, tx); }).id(id).menu("File")`, `Menu::App` without `.menu`. Keys: `"Mod-Shift-n"` becomes `"mod+shift+n".parse::<Shortcut>()`. The Mac's own Edit menu from `.standard_menus()` stays; our `undo`, `redo`, `cut`, `copy`, `paste` and `selectAll` are not added, and `Key::Command('z')` still comes to our undo. Check this with a real press on the Mac, as a menu key goes to the menu first. If the standard Undo gets it, put our own `undo` and `redo` in its place. After each event compare `(enabled, checked, title)` of all items with the last ones; only when they differ call `AppHandle::set_menu`. The handle comes from `App::handle()` before `run` and is kept in the state.
- [ ] **Step 5: Elsewhere** one button at the left of the bar opens the same items with `tx.popup_menu(PopupMenu, PopupAnchor::Key("menu".into()), …)`, a submenu for each menu. Alt+F and F10 open it too.
- [ ] **Step 6: The bar.** `.titlebar(Titlebar::new(48.0))`; `cx.chrome_insets()` keeps our buttons away from the system's. Left: the sidebar's button. The note's title in the middle only when its own title has scrolled away. Right: More, with what the Note menu has. The rest of the bar moves the window.
- [ ] **Step 7: Help:** ⌘/ opens a sheet with all commands that work now, by menu, in two columns, with a field to filter them. Escape closes it and gives the keyboard back.
- [ ] **Step 8: Desktop check, commit.** Pictures of the bar on the Mac, and with `KeyPlatform` of Windows if headless can draw it.

**What can be tried:** every menu, every key of the design's §6 that isn't grey; ⌘/.

---

### Task 8: Lists

**Files:** `state/library.rs`, `state/worker.rs`, `views/sidebar.rs`, `views/list.rs`, `app.rs`, new `tests/lists.rs`. Starts from Task 7's first commit.

**Interfaces — Consumes:** `sidebar::{Item, Sort, Row, rows, spaces, sort, matches, descendants, listed, no_match, subtitle, targets, reveal, keep_open, count, delete_message, status_label}`, `words::{note_date, sync_line, SyncFacts}`, `layout::{fit, Saved}`. **Produces:**

```rust
pub struct Library { pub item: Item, pub notes: Vec<NoteSummary>, pub books: Vec<Notebook>, pub open: HashSet<String>,
    pub sort: Sort, pub query: TextEdit, pub search_all: bool, pub chosen: Option<String>, /* … */ }
pub enum Change { Move(String, Option<String>), Status(String, Option<Status>), Pin(String, bool), Trash(String), Restore(String),
    EmptyTrash, NewBook(String, Option<String>), RenameBook(String, String), MoveBook(String, Option<String>), DeleteBook(String),
    Personal(String, bool), Import(Vec<PathBuf>, Option<String>) }
```

- [ ] **Step 1: Failing tests.**
  - `every_view_shows_its_notes`: a vault with two notebooks inside each other, a Personal one, tags, all statuses, Trash; for each `Item` the list has what `matches` says, templates left out.
  - `searching_asks_when_typing_rests`: four letters quickly are one `Ask::List`; the answer of an older search is dropped; no hits: the words of `no_match`; Escape gives the old list and the note back.
  - `a_row_is_one_line`: title, signs, date; a due date in the date's place, coral when late; 34 high; while searching two lines.
  - `the_chosen_row_is_amber_and_the_notebook_thinly`.
  - `moving_a_note_by_drag`, onto a notebook, onto Inbox, not onto Statuses; `moving_a_notebook`, not into itself.
  - `trash_goes_to_the_next_note`: also while a word is composed in the one that goes. `restore` and `empty_trash` ask as the present app does.
  - `files_dropped_become_notes`: two `.md` and a `.png`: two notes in the shown notebook, the picture isn't taken.
  - `personal_says_who_cant_see_it`: the heading "Personal" with "Agents can't see Personal".
  - `ten_thousand_notes`: choosing All Notes costs the window's thread under 8 ms, a step with the arrow under 2.
  - `by_keyboard_only`: Tab reaches search, list, sidebar; arrows in both; right and left open and close a notebook; the row that is chosen is said (`role`, `label`, selected).
- [ ] **Step 2: The worker.** `List(Listed)`: `list_notes(&NoteFilter)` or, with words, `search(q)`; then `matches` and `sort` there, not on the window's thread. A number goes with each `List`, and older answers are dropped. The core makes the filter: `notebook_id` includes what is inside. `Change` calls `update_meta(id, &MetaPatch { … })`, `trash_note`, `restore_note`, `empty_trash`, `create_notebook`, `rename_notebook`, `move_notebook`, `delete_notebook`, `set_notebook_personal`. `Import` uses `runtime.imports().scan_files(&paths)`, `write_one` for each index, `drop_scan`. After each the lists are asked for anew; after typing, when it rests for 400 ms, as in the trial.
- [ ] **Step 3: The sidebar:** All Notes, Inbox, Edited by agents; Personal; Notebooks; Statuses; Tags; Trash. Journal, Templates and Reminders come with their own stage and are not shown. Rows are 27 high. Below it the sync line of `sync_line`, from `SyncStatus` field by field into `SyncFacts`; pressing it syncs now.
- [ ] **Step 4: The list:** a field of 28, then `virtual_rows` as in the trial with `NOTE_HEIGHT` 34. The trial's movement (a row grows in, others close up, the amber back slides) stays, with `SNAP` and `SNAP_EXIT`. The sort menu has the four of `Sort`, and for a status "Group by Due Date" with `sidebar::Sort::Due` and headings. A right click opens `tx.popup_menu` with the Note commands; for a notebook with the `Context` ones. New and renamed notebooks are typed in place.
- [ ] **Step 5: Empty.** "No notes in X", under it "Or drop .md files here. In a note, type [[ to link another note.", the button New Note. No note open: "⌘O finds one" stays away until there is a palette; the text is "No note open".
- [ ] **Step 6: Narrow.** `fit(width - list, &saved, 1, asked)` decides what fits; it knows only the sidebar and the info panel, so the list's width is taken off first, and `info_hidden` is true. Under 900 the sidebar lies over the list and closes on a choice, a press beside it, or Escape. The smallest window is 640 × 480. Its and the list's edges can be dragged, 180 at least.
- [ ] **Step 7: Desktop check, commit,** with pictures: light, dark, narrow, searching, empty.

**What can be tried:** a copy of the real vault: every list, search in Vietnamese with and without accents, drag notes, make and rename notebooks.

---

### Task 9: Locks

**Files:** `state/locks.rs`, `views/locked.rs` (new), `views/dialogs.rs`, `views/window.rs`, `app.rs`, `state/worker.rs`, new `tests/locks.rs`.

**Interfaces — Consumes:** `Event::LockNow`, `Order::Forget`, `Show::Locked`, `Runtime::{lock_now, lock_note, set_up_lock}`, `Vault::{unlock, unlock_recovery, remove_lock, lock_status, touch_unlocked}`. **Produces:** `App::power(&mut self, e: PowerEvent)`; `Change::{LockNote(String), RemoveLock(String), Unlock(Secret), SetUpLock { … }, Used}`; `locks::run` for `lockNote`, `removeLock`, `lockNow`.

- [ ] **Step 1: Failing tests.**
  - `a_locked_note_shows_no_word`: opened while locked: title, "This note is locked", one button "Use Lock Password…". The tree for screen readers has none of its text, nor has the list or the search.
  - `the_password_opens_it`: wrong: the sentence of the core and the field again; right: the text, and the keyboard in it. The recovery key too, by "Use Recovery Key…".
  - `after_lock_now_nothing_is_left`: a locked note with a table, a picture, a link being completed and undo; Lock Now; then `App` has no `Page`, no entry in `pictures`, `heights`, `links`, `click`, and a function in the test that walks every field of `App` that can hold text finds no word of it. (Neither `App` nor `Notes` is ever printed.)
  - `locking_in_the_middle_of_a_word`, for each of `INPUTS`: after the unlock the word is there, once.
  - `sleep_and_the_locked_screen_lock`: `App::power(PowerEvent::WillSleep)`, and `ScreenLocked`.
  - `typing_in_it_keeps_it_open`: with `Vault::set_now_for_tests`, typing sends `Used` at most once in 30 s.
  - `the_first_lock_asks_for_a_password`: at least 8 characters, twice the same, a hint; the recovery key is shown once and can't be closed without "I have saved it".
- [ ] **Step 2: Passwords** live in `TextEdit::secure()` fields with `El::secure()`. On submit the text moves into `pub struct Secret(String)` in `state/locks.rs`, which wipes itself when dropped (`zeroize`) and has no `Debug` that shows it; the field is made anew. Never in `Debug`, never in a message.
- [ ] **Step 3: Locking.** Lock Now: `finish_word()`, then `Event::LockNow`; `Notes` does the rest in the right order. `.on_power(|s, e, _| s.power(e))` does the same. Sleep doesn't wait for it; the words are in the vault's hands by then, or sealed later (design §5, known limits). An idle lock comes from the runtime's own clock as `notes_changed`, and `Notes` asks `Away`.
- [ ] **Step 4: Unlock.** A sheet over the pane (`El::modal`), Cancel by Escape. The lock on the page opens with `POP`. `lock_note` can answer that another device is too old; its sentence is shown as it is.
- [ ] **Step 5: Look at `Forget` once more** with the list in Review Focus 3, and add what later tasks brought: search hits, the title in the bar (that stays), the clipboard (not touched, as today).
- [ ] **Step 6: Desktop check, commit.**

**What can be tried:** lock a note, unlock it, close the lid, open it again.

---

### Task 10: The package, and the whole check

Steps 1 to 3 can run beside Task 9. The rest comes after it.

**Files:** `desktop/Cargo.toml`, `desktop/README.md` (new: build, `--data-dir`, `--fill`, `--snap`, the checks), `main.rs` (the name), `.github/workflows/ci.yml`, `docs/README.md`, `docs/architecture.md`, the design.

- [ ] **Step 1: The package.** `rune bundle` from the pinned commit reads `[package.metadata.rune.bundle]`:

  ```toml
  [package.metadata.rune.bundle]
  name = "Waymark Next"
  id = "app.waymark.next"
  version = "0.3.0"
  features = ["packaged"]
  icon = "../app/src-tauri/icons/icon.icns"
  min_macos = "15.0"
  formats = ["app"]
  ```

  First `rune bundle --dry-run`. These keys are read in its source, not tried: if one is refused, take what its message says. Signed for this Mac only.
- [ ] **Step 2: CI.** A job `desktop` in `ci.yml` on `macos-latest`: toolchain 1.99.1, `rust-cache` for `desktop`, the Desktop check. On `windows-latest` and `ubuntu-latest` only `cargo check --all-targets`, with `continue-on-error: true` until stage 1½.
- [ ] **Step 3: `the_package_and_the_source_never_share_a_vault`:** without the feature, `folder(&[], false)` is an error that names `--data-dir`.
- [ ] **Step 4: The whole check, by hand,** on a copy of a real vault, given with `--data-dir`. Each line gets a result in the report:
  1. `kill -9` while typing: at most the last half second is gone, and the next start is clean.
  2. A disk image of 20 MB, full: the bar comes, Copy Text works, room is made, it is saved.
  3. An agent writes in the open note, in another one, and makes one.
  4. 1 MB: open, type at the end, drag the window's edge, quit at once.
  5. Two devices through a sync folder: the same note at once.
  6. The old app on the same vault afterwards, and back.
  7. Sleep with a locked note open.
  8. The six steps for the person in the trial's document, now in this app.
  9. An hour open: no CPU at rest, memory as in the trial.
- [ ] **Step 5: Numbers.** All of `measure`, beside the trial's. Cold start, which the trial didn't have: from the click to the list, three times.
- [ ] **Step 6: Docs.** The state in `docs/README.md`; a paragraph on `desktop/` in `docs/architecture.md`; the design where the check found something else.
- [ ] **Step 7: The first day.** The packaged app opens the real vault for the first time, with the owner there: the copy is made, it lies beside the vault, and the old app opens the vault after. From then on daily use.

**What can be tried:** all of it. The missing things are in the table below.

---

## After this stage

**Stage 1½, before anything else: Windows and Linux.** Three tasks: build and start on both; Vietnamese (and one Chinese or Japanese) input method on Windows, and with IBus and Fcitx on Wayland and X11, each with the trial's twelve places; what they find, with digits on other keyboards (Ruling 9), AltGr and Ctrl+Space. Its result decides whether stage 2 begins.

Each later stage gets a plan of its own. One line a task; the order is a proposal.

| Stage | Task | In one line |
|---|---|---|
| 2 A full day | Find in the note | bar, next, previous, replace, matches marked |
| | Settings | the store in `settings.json` that keeps unknown keys, the window with seven sections; tab size, line numbers |
| | Coming back | window, panes, last notes, widths; a store of its own |
| | Tabs and two panes | from two tabs a row, F6, split; undo with two panes |
| | More windows | `Tx::open_shared_window`, one state |
| | Palette | open, new, commands, search in all notes |
| | Links | links to this note, mentions, the bar after a rename, the trail of headings |
| | Pictures | paste, drop, text of the hit, the viewer; copies for a preview are removed at lock |
| | Tables | cells, their keys, Markdown in cells |
| | Diagrams and formulas | drawn in place; how formulas are drawn is decided first |
| | Reminders and due dates | words, forms, list, chips, groups |
| | Dates in task lines | `@` offers dates, chips |
| | Journal and calendar | days, tasks to tick, chips |
| | Templates | sidebar, placeholders, Today's Note |
| | Version history | days, differences, bringing back |
| | Changes by agents | review, keep, take back; connect an agent |
| | Sync settings | folder, server, devices, passwords, recovery key |
| | First start, empty and error screens | all texts once more |
| 3 The system | Swift bridge and Touch ID | also remembers the lock's key |
| | Notifications | planned ahead on the Mac, by Rune elsewhere |
| | Tray, shortcut, Quick Capture | the window can close and the app stay; capture without a tray too |
| | Recording | states, the card in the text, playing; ended before a lock |
| | Transcripts and text in pictures | queue, panel |
| | Spotlight, Share, export, mirror folder | off until the switch, but for export |
| | Import | Apple Notes, Inkdrop, folders |
| | Vim: keys and clipboard | the engine is done; input methods outside Insert |
| | Vim: on the screen | cursor, moves by row, bar, `:` and `/` |
| | PDF: pages | pdfium, zoom, scroll, selecting |
| | PDF: highlights | comments, drafts, panel; needs the PDF branch in `main` |
| | VoiceOver and keyboard | every screen, alone, no other task beside it |
| | Packages for Windows and Linux | installers, tray, notifications |
| | Speed and memory | against the old apps, large vault |
| 4 The switch | The switch | the Mac's id, settings, reminders, Spotlight, release job, download page, signing |
| | The old code goes | one release later; the shared cases move from `app/src/test/cases` to `testdata/cases` first |

Rules for the order: Tasks that both change `views/window.rs`, `app.rs` or the table's drawing don't run side by side. Quick Capture needs the settings, notifications need the bridge, recording needs the pictures' block.
