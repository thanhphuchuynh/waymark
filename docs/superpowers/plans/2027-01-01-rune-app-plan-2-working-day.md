# Rune App, Plan 2: A Working Day — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** From one safe window for writing to an app for the whole day: the owner doesn't open the old app any more.

**Architecture:** The vault's thread, `Notes` and the editor stay as stage 1 left them. Each feature gets its own file for state, for drawing and for tests, and is known to the rest by one line in a list. The rules are in `app-logic` already; most tasks give them a screen.

**Tech Stack:** As in [plan 1](2026-12-31-rune-app-plan-1-ground.md): Rust 1.99.1 in `desktop/`, Rune at commit `1e8b886a0770d29dbcf9d014a9925afad739d33f`. New, both from that same commit: `rune-notify` and `rune-objc` (Task 6a). `serde` and `serde_json`, which the core brings in already, become direct ones (Task 3a). Nothing else.

**Spec:** [2026-12-31-rune-app-design.md](../specs/2026-12-31-rune-app-design.md). Boards: [rune-app](../../design/rune-app/index.html), and [the boards of single features](../../design/README.md). Where both are silent, the present Mac app's meaning and wording win.

**Starts from** the branch `rune-ground` with the last mends of stage 1's whole check in it. Names that a last commit there changed win.

## What keeps the owner in the old app

Only one app can have the vault open. So each thing the new app lacks means: quit it, open the old one, go back. In the order of how often that happens in this owner's day (the order is a judgement, nobody has counted):

| | What is missing | Mended in |
|---|---|---|
| 1 | Looking for a word in the note | Task 2 |
| 2 | The app forgets where one was, and its text size can't be changed | Tasks 3a, 3b |
| 3 | Setting a reminder or a due date, adding a tag, dating a task | Tasks 4a, 4b |
| 4 | Pasting a picture | Task 5b |
| 5 | **A reminder that rings** | Tasks 6a, 6b |
| 6 | Today's Note and templates | Task 7 |
| 7 | The Journal: what is due, what was done, moving it to another day | Task 8 |
| 8 | Renaming a note that others link to: today their links break without a word | Task 9a |

**After Task 9a the owner's trial begins: they leave the old app closed.** It is a trial, and begins only when these hold:

1. Telex by the system, and the input method the owner uses, tried by hand in the note and in each small field.
2. The packaged app on the real notes, after a copy of them was made: opening, the Keychain, a lock, sleep.
3. One day of sync between two Macs through the real folder.
4. Task 6b's hand check: a reminder rings with the app closed.
5. Each line of stage 1's list of what is missing is done, or stands in this plan with its place.

If one fails, it is mended first. Two weeks without the old app are the end of the stage, and no later task waits for them. Until the later tasks are there:

| Until | Instead |
|---|---|
| 9b links to this note, the trail | search for the note's title; scroll |
| 10 version history, changes by agents | agents' notes are in "Edited by agents", with their mark; an older version waits in the vault |
| 11a setting up sync | a Mac that the old app has set up goes on syncing. Only a further Mac waits |
| 12 tabs and panes, 13 palette | the list and its search |

Not in this stage, and a reason to stay for whoever uses them each week: **Quick Capture, the icon in the menu bar, recording and playing sound.** See "The owner's decisions".

The old app stays installed: it is the way back, and the program that agents call (`waymark-mcp`) lies in it.

## Order, size, and who may build beside whom

Sizes are a guess. None is larger than middle. Tasks in one row share no file but the four named below. Merge a row, run all checks, then start the next. No more than one build or test run at a time where memory is short. The numbers keep a feature together; the rows are the order.

| Row | Tasks | Size |
|---|---|---|
| A | **1a** moving code, handing work over · **6a** do planned notifications ring? | middle · small |
| B | **1b** panes · **5a** no plain picture after a lock | middle · small |
| C | **1c** changes beside the text, and locks · **2** find in the note | middle · small |
| D | **3a** settings · **4a** dates, reminders and tags of a note | middle · middle |
| E | **3b** coming back · **5b** pictures | small · middle |
| F | **7** templates and Today's Note | small |
| G | **4b** dates in tasks, the Reminders list · **6b** reminders that ring | small · middle |
| H | **8** the Journal · **9a** renaming | middle · small |
| | **The owner's trial begins** | |
| I | **9b** links to this note, the trail · **10** version history and changes by agents | small · middle |
| J | **11a** setting up sync · **12a** tabs | middle · middle |
| K | **11b** first start · **12b** two panes | small · middle |
| L | **13** palette | small |
| M | **14** the whole check | middle |

Each file has one owner in a row. Where both tasks of a row need something from it, the owner does it for both, from what the other's "Interfaces" names.

| Task | Files it owns while its row runs |
|---|---|
| 1a | all of `desktop/` but the example of 6a |
| 6a | new `examples/ring.rs` |
| 1b | all of `desktop/` |
| 5a | `crates/core/src/{images,lock}.rs` and their tests |
| 1c | `app.rs`, `state/{worker,library,locks,pictures}.rs`; `tests/beside.rs` |
| 2 | new `editor/find.rs`, `views/find.rs`; `state/found.rs`; `tests/find.rs` |
| 3a | new `state/settings.rs`, `views/settings.rs`; `app.rs`, `theme.rs`, `views/editor.rs`, `editor/{pane,markdown,width,input}.rs`, `Cargo.toml`; `tests/settings.rs` |
| 3b | new `state/back.rs`; `app.rs`, `main.rs`, `state/library.rs`; `tests/{back,way_back}.rs` |
| 5b | new `views/picture.rs`; `state/pictures.rs`, `editor/{blocks,input}.rs`, `views/{editor,window}.rs`; `tests/pictures.rs` |
| 4a | new `state/dates.rs`, `views/{dates,month,tags}.rs`; `tests/dates.rs` |
| 7 | new `state/templates.rs`, `views/templates.rs`; `app.rs`, `state/{worker,library}.rs`, `views/{sidebar,list}.rs`, `editor/markdown.rs`, `crates/app-logic/src/notes.rs`; `tests/templates.rs` |
| 4b | new `editor/dates.rs`; `editor/input.rs`, `state/library.rs`, `views/{sidebar,list}.rs`; `tests/task_dates.rs` |
| 6b | new `system/{mod,notify}.rs`, `state/ring.rs`, `views/ring.rs`; `app.rs`, `main.rs`, `state/quit.rs`, `views/dates.rs`, `Cargo.toml`, `crates/app-logic/src/{notifications,settings}.rs`; `tests/ring.rs` |
| 8 | new `state/journal.rs`, `views/journal.rs`; `state/library.rs`, `views/{sidebar,month,window}.rs`; `tests/journal.rs` |
| 9a | new `state/renames.rs`; `app.rs`, `state/quit.rs`, `editor/input.rs`, `views/editor.rs`, `crates/core/src/rename.rs` and who calls it in the other apps; `tests/renames.rs` |
| 9b | new `state/links.rs`, `views/{links,trail}.rs`; `editor/place.rs`, `crates/app-logic/src/keys.rs`; `tests/links.rs` |
| 10 | new `state/{history,agents}.rs`, `views/{history,agents}.rs`; `app.rs`, `editor/pane.rs`; `tests/{history,agents}.rs` |
| 11a | new `state/sync.rs`, `views/sync.rs`; `state/quit.rs`, `crates/runtime/src/sync.rs`; `tests/sync.rs` |
| 12a | `app.rs`, `panes.rs`, `commands.rs`, `state/{back,library}.rs`, `views/{window,titlebar,list}.rs`; `tests/tabs.rs` |
| 11b | new `views/first.rs`; `state/open.rs`, `views/list.rs`; `tests/first.rs` |
| 12b | `app.rs`, `panes.rs`, `commands.rs`, `state/{back,library,quit}.rs`, `views/{window,titlebar,editor}.rs`; `tests/panes.rs` |
| 13 | new `state/palette.rs`, `views/palette.rs`; `panes.rs`, `views/titlebar.rs`; `tests/palette.rs` |
| 14 | `docs/`, `examples/measure.rs`, and what it finds |

Paths without a folder are under `desktop/src/`, tests and examples under `desktop/`. **Four files every task may touch, by its own lines only:** `parts.rs`, `state/mod.rs`, `views/mod.rs`, and its own list in `tests/commands.rs`. Whoever merges joins them.

**Which task gives each command its home.** These are the lists in `tests/commands.rs`.

| Task | Commands |
|---|---|
| 2 | `find` `findReplace` |
| 3a | `settings` `syncSettings`; `privacy`: Settings at Agents; `help`: the sheet that `shortcuts` opens |
| 4a | `remind` `due` |
| 4b | `showReminders` |
| 5b | `openImage` `leaveImage` |
| 7 | `today` `template` `newFromTemplate` `template1`–`template9` `manageTemplates` |
| 8 | `journal` `previousDay` `nextDay` `showCalendar` `tickTask` `openTask` |
| 9a | `renameSetting` |
| 9b | `toggleInfo` leaves the table |
| 10 | `history` `showChanges` |
| 12a | `newTab` `closeTab` `prevTab` `nextTab` |
| 12b | `split` `otherPane` |
| 13 | `palette` |
| stage 3 | `openApp` `quickNote` `saveQuickNote` `discardQuickNote` `closeQuickNote` `record` `playPause` `export` `connectAgent` `toggleVim` `saveClose`; `newWindow` if anybody misses it |

## Rulings

Decisions made without asking.

1. **Reminders ring in this stage.** The design had them in stage 3. But a reminder that doesn't ring is a promise broken in silence, and no other gap is like that: the rest one sees. The rules for planning them are written and tested; what talks to the system is left. Whether macOS rings them for an app signed as ours is tried first, in row A (Task 6a), because the answer decides whether the old app can be left at all. Rune can post a notification only now, so planning ahead is our own call, through Rune's small Objective-C crate and not the Swift bridge: one language and one build step less. *Cost:* some unsafe code of our own, on the Mac only.
2. **Setting up sync is in this stage but doesn't hold the leaving up.** The owner's Macs are set up. *Cost:* a new Mac before Task 11a is set up with the old app once.
3. **Coming back to the last note comes early.** It is small, and its lack is felt at every start.
4. **Three first tasks without anything new to see.** In stage 1 every task met in `app.rs`, `state/worker.rs` and `state/library.rs`, and each feature would now find its own way to change a note beside the text that is being typed in. 1a lets each feature be one line in a list, 1b takes the one fixed pane out, and 1c gives all one way to change a note, and one way to be too late after a lock.
5. **No second window for notes.** Two panes and tabs cover two notes at once. A second window would need all of what only a window has (sidebar, list, search, question, sheets) once more, and on a lock Rune leaves the last picture of a covered window standing. `newWindow` stays out of the menu. *Cost:* two screens can't each have a note. `PaneId.window` stays, so nothing is closed off.
6. **Settings are a sheet over the window,** as the help is. The board has a window of its own; that isn't worth a trial now. *Cost:* one can't type in the note with the settings open. A change of text size is seen behind the sheet.
7. **The Journal's note is the same pane.** As in the present Mac app, the day's head lies over the note's text and "Done today" under it. No second editor.
8. **The Journal doesn't begin a note by typing.** The board says "Nothing here yet. Type to begin." But the first key of a Vietnamese word goes to an input method, and there is no text field yet for it. So: "Nothing here yet. Press Return to begin.", and Return or a click makes the note and puts the caret in it. This departs from the approved board. *Cost:* one key more, and no note for a day one only looked at.
9. **Tables stay as they are:** the caret goes in and the whole source shows, at the same height, as the approved board has it. Tab, Return and the commands for rows and columns are there since stage 1. *Cost:* no typing in a drawn cell. The old app has that; this owner's board doesn't.
10. **Diagrams and formulas are a stage of their own, later;** until then they show their source. Learned: Rune's `rune-mermaid` draws 17 kinds without a web view, but on the window's thread, and only its SVG output could be made beside; its kit's `math` draws formulas in a sandbox, but only inside its own Markdown view. Both keep the source of what they drew in a store for the whole program, which we can't empty when a note locks. That has to be solved first.
11. **No Info panel.** What it held has a better place: dates and tags under the title, where tags can be added and taken away too, links under the text, headings at the right edge. `toggleInfo` leaves the table of commands. *Cost:* none seen.
12. **Two panes with the same note:** what comes from the other pane is taken in as any text from outside, and ⌘Z takes back only what was typed in its own pane. This answers what plan 1 left open. *Cost:* to undo in the left pane what one typed in the right one, one has to go there.
13. **Pictures open over the window,** not in a program of their own. Opening one elsewhere needs a plain copy on the disk. *Cost:* no Preview. Copy and Save As… are there, but not for a locked note, whose picture would be a plain file again.
14. **Closing the window still quits,** until there is an icon in the menu bar. Planned reminders ring all the same. *Cost:* while the app is closed it doesn't sync, so a reminder made on another device rings here only after the next start.
15. **A change beside the open text goes to the disk before it is said to be done.** A ticked box, a date, changed links, a version brought back: all by `App::change_note` (Task 1c). If words that wait can't be saved, the change is refused and nothing is half done. *Cost:* a tick waits for a write; on a slow disk that is seen.
16. **What a locked note's notification says:** its title and notebook, never the message or a line of its text, as in the present Mac app. The title of a locked note is no secret in the lists either, and a reminder without one says nothing of what to do. A Personal note's shows title and message, as there.

## What is left out, and why

| | |
|---|---|
| Line numbers | the old app has none, and nobody asked. The field in `settings.json` stays |
| Accent colours | amber means "you are here"; another colour breaks the four meanings the boards settled |
| Vim, PDF, export, Share, Spotlight, Touch ID, imports from other apps | stage 3, as designed |
| Quick Capture, menu bar icon, recording, playing, transcripts, text in pictures | stage 3. See the owner's decisions |
| Diagrams and formulas | a stage of their own, Ruling 10 |
| Signing in to a sync server | the old app can. One that is signed in goes on syncing here, and shows its state |
| "Show…" for the recovery key | the board has it, but the key isn't kept once the person has said that they saved it. It can't be shown |
| "Connect Claude Code" | the command names a program inside the old app. It goes on working; with the packages of stage 3 it gets its own |
| A summary of reminders missed while the app was closed | planned ones ring without the app; those that ran out are late, and counted in coral in the sidebar |
| Typing in a drawn cell of a table; opening a picture in another program | Rulings 9 and 13 |
| The caret's place after an unlock | the design has it go with the text. The top of the note is fine |

## Global Constraints

Those of plan 1 hold, among them: no typed word is lost; places are UTF-8 bytes; nothing is drawn at rest; movement only from `SNAP`, `SNAP_EXIT`, `POP`, and a fade of 90 ms under Reduce Motion; every control has a name for a screen reader and can be reached by keyboard. Changed or new:

- **The vault is locked only inside a closure given to `ask_vault`, `ask_aside` or `change_note`, or in `state/worker.rs`.** The window's thread still never waits for it.
- **A feature that changes a note's text or data other than by typing uses `App::change_note`,** and no other way. A feature that reads a note's words uses `ask_vault`, whose answer a lock makes void.
- Only `editor/` calls `TextEdit` for the note. A small field of a feature (find, palette, a time) is a `TextEdit` in that feature's file.
- Only `system/` calls the operating system past Rune.
- With `--data-dir` nothing outside that folder is touched: no Keychain, no notifications.
- **Numbers that must hold,** release build, CPU of the window's thread: a letter in 10 KB under 1.5 ms, 100 KB under 2.5, 1 MB under 10; opening 100 KB under 60 ms. Also with what a task adds open: find, chips, links, two panes.
- Words on the screen are English, from `app-logic` where they are there. New ones are in the tasks. Each task tries them with Vietnamese titles.
- **Desktop check:** `cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`. **Core check:** `cargo test -p waymark-core -p waymark-runtime -p waymark-app-logic` and `cargo clippy --workspace --all-targets -- -D warnings`.
- **Each worktree has its own target folder.** With a shared one, crates of another branch were linked in stage 1. Delete it when the task is merged.
- One commit a step group: `feat(desktop): …`, `fix(core): …`, `test(desktop): …`.

**The six cases.** What happens on a lock, in Personal, in a trashed note, with a word half composed, with a full disk, and with a change from elsewhere at the same moment. Below is what stage 1 and Tasks 1a to 1c give every feature. Each task says what it does besides; **a case it doesn't name is as always, and is tested all the same:**

| Case | As always |
|---|---|
| Lock | `Part::forget` runs with `Order::Forget`, before the frame is drawn, also for a sheet that is just closing; an answer that was read before the lock is dropped unread, and the feature asks anew |
| Personal | all is shown: the app is the person's own. Only agents, and the export, are kept out, by the core |
| Trash | the note can be read and typed in as today; commands that the core refuses there are grey |
| Half a word | a command waits until the word has ended (`after_word`), then is done to the note it was asked for, or not at all if another is open. `change_note` ends the word itself |
| Full disk | what was typed stays and is tried again. `change_note` refuses while it waits; what it did but couldn't write is said as "not saved yet" and stays with the bar about saving; the screen shows what the vault has |
| Elsewhere | `Told::Changed` runs `Part::changed`; each feature asks anew. An answer carries the number of its question: an older one is dropped |

## Review Focus

1. **A reminder that doesn't ring, rings twice, or says on the lock screen what a locked note has in it.**
2. **Changes that go through the vault beside the open text:** a due date, a ticked Journal row, links changed in other notes, a version brought back. None may take a letter that is still on its way, or say "done" before it is on the disk.
3. **What is left of a locked note** in each new place: find's matches, chips, links' lines, versions, the tint of agents' lines, pictures, plain files, notifications, the file of Task 3b. Also in what was on its way at the lock.
4. **The keyboard** when something small opens and closes: it goes back to where it was, and no late answer takes it.
5. **Work per letter** with each new thing open.

---

### Task 1a: Moving code, and handing work over

Nothing new is seen in 1a to 1c. Each step ends with all tests green, with no change in what they assert.

**Files:** new `src/parts.rs`, `src/app/tests.rs`, `src/state/worker/tests.rs`, `src/state/{pictures,found}.rs`, `tests/parts.rs`; `app.rs`, `commands.rs`, `state/worker.rs`, `views/*.rs`, `editor/*.rs`.
**Interfaces — Produces:**
```rust
// parts.rs. What one feature does for the window; what it doesn't need it leaves as `Part::NONE` has it.
pub struct Part {
    /// As in `commands.rs`: None if the command isn't its own.
    pub state_of: fn(&App, &str) -> Option<State>,
    pub run: fn(&mut App, &str, &mut Tx) -> bool,
    /// A note locks, or all do (None): nothing of its text stays. Before the next frame.
    pub forget: fn(&mut App, Option<&str>),
    /// The vault changed: this note, or any.
    pub changed: fn(&mut App, Option<&str>),
    /// Another note came into this pane, or none.
    pub opened: fn(&mut App, PaneId),
    /// Like `App::wake`: something to be drawn, and how long until the next time.
    pub wake: fn(&mut App, f64) -> (bool, Option<Duration>),
    /// Over the page, under the head, where the bar about saving is.
    pub bar: fn(&App, PaneId, &'static Theme, &mut Cx<App>) -> Option<El>,
    /// Between the note's title and its text, and under its text; both scroll with it.
    pub top: fn(&App, PaneId, &'static Theme, &Cx<App>) -> Option<El>,
    pub end: fn(&App, PaneId, &'static Theme, &Cx<App>) -> Option<El>,
    /// In place of the list and the pane: the Journal. It draws the pane itself, by `views::window::pane`, where it wants it.
    pub page: fn(&App, &'static Theme, &mut Cx<App>) -> Option<El>,
    /// Over the window: a sheet or a small list. The last one has the keyboard.
    pub over: fn(&App, &'static Theme, &mut Cx<App>) -> Option<El>,
}
pub const PARTS: &[Part];             // one line for each feature
#[derive(Default)] pub struct Of {}   // what the features keep for the app, one field each: `app.of.find`
#[derive(Default)] pub struct OfPane {} // the same for a pane: `pane.of.links`

// app.rs
impl App {
    /// `work` on the vault's thread, in turn; then `done` on the window's, with what it gave.
    pub fn ask_vault<T: Send + 'static>(&self,
        work: impl FnOnce(&Arc<Runtime>) -> T + Send + 'static,
        done: impl FnOnce(&mut App, T) + Send + 'static);
    /// The same on a thread of its own: for files and the network. It may lock the vault for moments only.
    pub fn ask_aside<T: Send + 'static>(&self, work: …, done: …);
}
// views/window.rs
pub(crate) fn pane(app: &App, id: PaneId, t: &'static Theme, cx: &mut Cx<App>) -> El;   // head, bars and page
```

- [ ] **Step 1: Tests out of the files.** `mod tests` of `app.rs` and `state/worker.rs` go to files of their own. That alone halves `app.rs`. `words_of`, `found_at`, `around` go to `state/found.rs`.
- [ ] **Step 2: Failing tests, work handed over.** In `tests/parts.rs`: `work_is_done_in_turn`: a letter, `ask_vault` that reads the note, another letter; the work sees the first letter and not the second. `broken_work_is_said_and_the_next_goes_on`: the work panics; `Notice::Failed` shows, and the next work is done. `slow_work_beside_holds_no_letter_up`: `ask_aside` waits for a gate; a letter typed meanwhile is saved. `nothing_comes_back_after_the_end`: the app is dropped while work runs; no panic.
- [ ] **Step 3: One `Ask::Run` and one `Told::Then`,** each a boxed closure, beside the present ones. The old ones stay.
- [ ] **Step 4: `PARTS`.** `library`, `locks`, `editor` and the help become the first parts; `commands::owned`, `App::wake`, `Order::Forget`, `Told::Changed` and the view go through the list. `every_command_has_a_home` walks it. New: `every_part_forgets`: it locks a note that is in the pane, in the list and in a search, and no part's state or element on the screen has the note's secret word. Later tasks add their part to the preparation of this test.
- [ ] **Step 5: `LATER`** in `tests/commands.rs` becomes one list for each task of this plan, and one for stage 3. Each task deletes its own.
- [ ] **Step 6: Measure** as in plan 1 before and after: no number worse by more than a tenth. Both checks. Commit.

### Task 1b: Panes

**Files:** new `src/panes.rs`, `tests/pane_ids.rs`; anything in `desktop/`.
**Interfaces — Produces:**
```rust
// app.rs
impl App {
    pub fn here(&self) -> &Pane;  pub fn here_mut(&mut self) -> &mut Pane;
    pub fn pane(&self, id: PaneId) -> Option<&Pane>;  pub fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane>;
}
// panes.rs
pub struct Pane { pub id: PaneId, pub page: Option<Page>, pub instead: Instead, pub no_title: bool, pub of: OfPane, … }
pub enum Field { Title, Body }
/// "title" and "body" in the first pane, "title-1" and "body-1" in the second.
pub const fn field(pane: PaneId, field: Field) -> &'static str;
// editor/pane.rs
pub struct Page { …, /// Found words, drawn over the text.
    pub hits: Vec<TextHighlight> }
// editor/input.rs: so that features needn't meet here
impl App {
    /// Changes these places in a pane's note as one step of undo. False: the text isn't `version` any more.
    pub fn replace_in(&mut self, pane: PaneId, version: u64, changes: &[(Range<usize>, String)]) -> bool;
    pub fn bring_into_view(&mut self, pane: PaneId, at: Range<usize>, tx: &mut Tx);
}
```

**Decision: no fixed pane any more.** Input, composing, commands, quitting and late answers say which pane. What belongs to one pane goes from `App` into `Pane`: `page`, `instead`, `links` (the list after `[[`), `click`, `tick`, `held`, `focused`, `title_away`, `under_bar`, `leaves`, `arrow`, `rises`, `opened`, `heights`, `pictures`, `lock_opens`, `unlocks`. `composing`, `said` and `events` stay with the app: there is one input method and one `Notes`. The app still shows one pane.

- [ ] **Step 1: `Pane`.** Only moving. `PANE` and `"body"` are left in `panes.rs` and in tests only.
- [ ] **Step 2: Failing tests** in `tests/pane_ids.rs`, with a second pane that only the test makes: `a_late_answer_goes_to_its_pane`, and to none if the pane is gone or has another note since. `quitting_ends_the_word_where_it_is`: composed in the second pane, for all `INPUTS`. `a_command_means_the_pane_with_the_keyboard`. `replace_in_is_one_undo`, and false for an older version.
- [ ] **Step 3: Write it.** Measure as in 1a. Both checks. Commit.

### Task 1c: Changes beside the text, and locks

**Files:** see the table. **Consumes:** `Event::Flush`, `Order::{Flushed, Forget}`, `Vault::{flush, has_unsaved}`, Task 1a's `ask_vault`.
**Interfaces — Produces:**
```rust
// app.rs
pub enum Touches { Notes(Vec<NoteId>), /** Not known before: every open note counts. */ Any }
pub enum Changed<T> {
    /// It was done. `value` is None if a lock came since.
    Done { value: Option<T>, on_disk: bool },
    /// Nothing was done: words typed before couldn't be saved; the note is locked or gone; or the vault said no.
    Unsaved, Away, Refused(String),
}
impl App {
    /// Changes notes beside the open text: due date, tick, links, a version brought back. Ends a word being composed in
    /// them, waits until what was typed is saved, does `work` in one hold of the vault, writes, and says how it went.
    pub fn change_note<T: Send + 'static>(&mut self, touches: Touches,
        work: impl FnOnce(&mut Vault) -> waymark_core::Result<T> + Send + 'static,
        done: impl FnOnce(&mut App, Changed<T>) + Send + 'static);
    /// What most features say when it wasn't `Done` on the disk, in the words of stage 1's notices.
    pub fn say_changed<T>(&mut self, changed: &Changed<T>);
}
```

**Decisions**
- **The lock number.** The vault's thread counts every lock it does or hears of: Lock Now, one note, sleep, idle, from another device. What `ask_vault`, `ask_aside` and the old `Told::*` with words of a note bring carries the number that held when it was read; the window counts on with `Order::Forget`. An answer from before the last lock is wiped and dropped, and `Part::changed` has the feature ask again. `change_note` always tells that it was done, without its value.
- `on_disk` is what `Vault::flush` said, not that the work returned. False: the change is in the vault's memory and is tried again as typed words are.
- Typing isn't held up meanwhile. What is typed after the flush is taken in beside the change as any text from outside, which stage 1 has.

- [ ] **Step 1: Failing tests** in `tests/beside.rs`, each with a change of the open note: `half_a_word_is_ended_and_kept`, for all `INPUTS`. `letters_typed_meanwhile_stay`: before, while and after the work. `a_full_disk_before_refuses`: words wait unsaved; the work is never called. `a_full_disk_after_says_so`: `on_disk` is false; with room again it is written by itself. `another_notes_trouble_is_no_hindrance`, but it is with `Touches::Any`. `killed_after_done_it_is_there`: the process ends right after `on_disk: true`; the next start has the change. `locked_while_it_waits`: nothing is written in the locked note, `Away` comes. `undo_takes_back_only_what_was_typed`.
- [ ] **Step 2: Failing tests,** the number: `an_answer_from_before_the_lock_is_dropped`: a gate holds the answer back, with a lock between reading and telling; for a list with its lines, a picture, a title search, and `ask_vault`. `after_the_unlock_it_asks_again`.
- [ ] **Step 3: Write it.** Measure as in 1a. Both checks. Commit.

**What can be tried:** nothing new; the app as before, also on a full disk.

### Task 2: Find in the note

**Files:** see the table. **Consumes:** `Page::hits`, `Part::{bar,wake,forget,changed,opened}`, `App::{replace_in, bring_into_view}`.
**Interfaces — Produces:**
```rust
// state/found.rs
/// Every place with these words, without regard to case; also inside a word. Letters typed without accents find all,
/// letters typed with accents only themselves.
pub fn all_at(text: &str, words: &str) -> Vec<Range<usize>>;
// editor/find.rs
#[derive(Default)] pub struct Find { pub open: bool, pub replaces: bool, pub words: TextEdit, pub with: TextEdit,
    pub hits: Vec<Range<usize>>, pub at: Option<usize> }
```

**Decisions.** The bar lies under the head: field, "3 of 12", previous, next, Done; with ⌥⌘F a second row: field, Replace, Replace All. ⌘F puts the selected words into it, if they are on one line. Return and ⇧Return go to the next and the previous match and turn round at the end. Esc closes it; the keyboard goes back to the text, and the match one was at is selected. All matches have `here_thin` behind them, the present one `here`. The present one is the note's selection, so the marks of its line show, and a drawn table opens, by the rules there are. Replace All is one step of undo. No patterns, no "whole word", no switch for case: nobody asked.

**The six cases.** *Lock:* The bar closes, its words and matches are dropped. *Trash:* Find as always; replacing as typing there. *Half a word:* In the field: it looks when the word has ended, or 150 ms after the last letter of an input method that writes at once. In the text: Replace waits for its end. *Full disk:* Replaced text is typed text: kept, with the bar about saving. *Elsewhere:* Matches are looked for anew; Replace looks again at the present text before it changes a letter, and leaves a match that is gone.

- [ ] **Step 1: Failing tests** in `tests/find.rs`:
  - `without_accents_all_with_accents_only_those`: in "cà phê, ca phe, Cà Phê": "ca phe" has 3, "cà phê" has 2.
  - `a_match_inside_a_word`, and `two_forms_of_an_accent_are_one`: composed and decomposed letters, in the note and in the field.
  - `return_goes_on_and_turns_round`; `escape_leaves_the_match_selected`: the next letter typed replaces it.
  - `telex_in_the_field_goes_nowhere_else`: for each way of typing of `INPUTS`; the note is unchanged.
  - `a_match_in_hidden_marks_shows_them`: a word in the address of a link.
  - `replace_all_is_one_undo`; `replace_all_with_what_it_finds_ends`: "a" by "aa".
  - `a_line_from_elsewhere_moves_the_matches`: with Replace pressed in the same frame, no wrong letter goes (`replace_in` is false, and it looks again).
  - `the_bar_forgets_a_locked_note`; `another_note_keeps_the_words`: one goes on looking for the same in the next note.
  - `a_letter_with_the_bar_open_reads_nothing`: in 1 MB, matches are looked for when typing rests for 300 ms (`COUNTED`), not for each letter.
- [ ] **Step 2: Write it.** Only matches near the view go into `hits`; the count has them all.
- [ ] **Step 3: Measure** a letter with the bar open in 100 KB and 1 MB. Check, commit.

**What can be tried:** ⌘F, "ca phe", Return; ⌥⌘F in a list of names.

### Task 3a: Settings

**Files:** see the table. **Consumes:** `app_logic::settings::{Settings, read, BROKEN}`; `App::ask_aside`; `Part::over`.
**Interfaces — Produces:**
```rust
// state/settings.rs
impl App {
    pub fn settings(&self) -> &Settings;
    /// At once on the screen; half a second later in the file, which is read again first.
    pub fn set(&mut self, change: impl Fn(&mut Settings) + Send + 'static);
}
// views/settings.rs
pub enum Section { General, Editor, Sync, Agents }
/// One line for each group of rows; later tasks add theirs. In `parts.rs`.
pub const ROWS: &[(Section, fn(&App, &'static Theme, &Cx<App>) -> Vec<El>)];
pub fn show(app: &mut App, section: Section, tx: &mut Tx);
pub fn row(t: &Theme, name: &str, about: Option<&str>, control: El) -> El;   // and `switch`, `choice`, `button`
```

**Decisions**
- `settings.json` is the file beside the vault that the Tauri app uses, as the design says. What the new app doesn't know stays in it, by its meaning: the file is written anew, so spaces and order may change.
- Writes are one after another, each whole or not at all, never two at once. Only the changed row is laid over what the file has now. A file that can't be read goes to `settings.json.broken`, and `BROKEN` is said once. The Mac app keeps its settings elsewhere; the new app begins with its own defaults, which are the same.
- **Rows now.** General: Lock password, Change Password…; Lock Now. Editor: font size 12–20, line width, tab size and spaces, check spelling. Agents: Let agents see Personal notes. Sync gets its state and Sync Now here, the rest in Task 11a. No empty section, and no row that says "later".
- Changing the lock password asks for the old one; `Vault::change_lock_password`. Wrong: the same words as at an unlock.
- **The sheet** has the four headings at the left and the rows at the right. Esc and ⌘, close it, and the keyboard goes back to where it was. Commands that aren't the sheet's are grey while it is open.

**The six cases.** *Lock:* Nothing of a note is in it; fields with passwords are wiped, and the sheet closes. *Half a word:* A change of size ends the word first. *Full disk:* The setting holds until the end of the program, and "Your settings couldn't be saved" is said once. *Elsewhere:* The file was changed by hand or by another app: see above. What changed in it shows at the next start.

- [ ] **Step 1: Failing tests** in `tests/settings.rs`: `a_row_changes_one_value`: unknown keys have the same value after it, nested ones too. `another_known_row_changed_outside_stays`. `a_broken_file_is_kept_aside`. `two_quick_changes_are_one_write`. `quitting_writes_what_waits`; `a_last_write_that_fails`: the old file is whole, and quitting isn't held up. `text_grows_at_the_same_place`: size 15 to 20 in a long note; the line at the top stays at the top. `another_size_keeps_undo`. `no_spelling_when_off`. `tab_writes_four_spaces`, `tab_writes_a_tab`. `the_new_password_opens_and_the_old_does_not`. `agents_seeing_personal_is_the_vaults`: it is in the vault, not in the file. `escape_goes_back_to_the_text`. `a_lock_wipes_the_fields`.
- [ ] **Step 2: Write** the store, then the sheet. Sizes in `theme.rs` are now times the font size; the styles of an open note are made anew. Both checks, measure, commit.

**What can be tried:** ⌘, and the text at 18 pt.

### Task 3b: Coming back

**Files:** see the table. **Consumes:** `layout::Saved`, `App::set`, `App::on_placement`, `App::window_placement`.
**Interfaces — Produces:**
```rust
// state/back.rs
#[derive(Serialize, Deserialize, Default)] pub struct Back { pub frame: Option<[f64; 4]>, pub item: Option<String>,
    pub list: Option<f64>, pub panes: Vec<BackPane>, pub active: usize }
#[derive(Serialize, Deserialize, Default)] pub struct BackPane { pub tabs: Vec<BackTab>, pub on: usize }
/// `version`: the text's, from `Vault::note_with_version`. None, with caret and top 0: no place is kept.
#[derive(Serialize, Deserialize, Default)] pub struct BackTab { pub note: String, pub version: Option<String>, pub caret: usize, pub top: usize }
```

**Decisions**
- A file of its own, `next-window.json`, in the vault's folder: ids, places, versions and numbers, never a title or a word. Written when one goes to another note, at most once in two seconds, and at the end, without holding that up. The sidebar's width and whether it is hidden, and the sort, go into `settings.json`, which has fields for them; the list's width hasn't one, and is here.
- It opens the same list and note, at the same place, the keyboard in the list. If the text has another version than the file says, the place becomes the beginning of the nearest line there is. A note that is gone or in the Trash: the first in the list. A locked one: its locked page, and no question by itself.
- Writes are in turn, by one thread. A lock takes the places of locked notes out and writes at once; a write that was on its way before can't come after it.

**The six cases.** *Lock:* A locked note has its id and no place, also while it is unlocked. *Personal:* The app comes back there as elsewhere: it is the person's own. An id says nothing of it. *Trash:* Not come back to. *Half a word:* Nothing waits for it: the place is where the word began. *Full disk:* The old file stays; nothing is said; the next start is where the last good write was. *Elsewhere:* See the version above.

- [ ] **Step 1: Failing tests** in `tests/back.rs`: `it_opens_where_it_was`: list, note, caret, top line, widths. `a_deleted_or_trashed_note_is_not_missed`. `a_locked_note_asks_nothing`. `it_comes_back_in_personal`. `no_word_is_in_the_file`: titles and text of all notes, Vietnamese too, are searched for in it. `a_text_changed_elsewhere`: shorter, and as long but other words: never inside a letter. `a_slow_write_and_a_lock`: the older write is held by a gate; after both, no place of the locked note is in the file. `a_broken_file_is_a_first_start`. `a_screen_that_is_gone`: the usual size, centred. In `tests/way_back.rs`: core 0.2.0 opens the vault with the new file in it.
- [ ] **Step 2: Write it.** Opening isn't later by more than 10 ms. Both checks, commit.

**What can be tried:** quit in the middle of a long note and start again.

### Task 4a: Dates, reminders and tags of a note

They show and can be set. They ring after Task 6b.

**Files:** see the table. **Consumes:** `app_logic::reminders`; `Vault::{set_due, set_reminder, clear_reminder, snooze_reminder, mark_reminder_done, update_meta, set_time_zone}`; `App::change_note`; `Part::{top, bar}`.
**Interfaces — Produces:**
```rust
// views/month.rs, also for the Journal
pub struct Month<'a> { pub month: &'a str, pub chosen: Option<&'a str>, pub today: &'a str, pub dots: &'a [DayMark] }
pub fn month(t: &Theme, m: &Month, pick: impl Fn(&mut App, &str, &mut Tx) + 'static,
    turn: impl Fn(&mut App, i64, &mut Tx) + 'static) -> El;
// state/dates.rs
impl App {
    pub fn set_due(&mut self, note: &str, due: Option<String>, remind: Option<bool>);
    pub fn set_reminder(&mut self, note: &str, r: Option<NewReminder>);
    pub fn done_reminder(&mut self, note: &str, key: &str);
    /// `key`: the occurrence that was meant. Nothing happens if another one is next by now.
    pub fn snooze(&mut self, note: &str, key: &str, until: i64);
    pub fn set_tags(&mut self, note: &str, tags: Vec<String>);
}
pub struct NewReminder { pub at: String, pub zone: String, pub repeat: Repeat, pub message: Option<String> }
```

**Decisions**
- **Chips** under the title, always there as on the board: "Set status" or the status, with its menu; "Due date" or the date; the reminder, if it has one; the tags; and "Tags". So the text doesn't move when one is set.
- **Tags:** a click on one searches for it. "Tags" opens a small list as the old app's: each with a button that takes it away, and a field "Add tag". A `#` in front is dropped, spaces at the ends too; one that is there already isn't added twice.
- **Due date** (⌥⇧⌘D, a click on the chip): Today, Tomorrow, Next Monday, a month to pick from, "Remind me at 09:00", Remove Due Date.
- **Reminder** (⇧⌘R): `quick_choices`; a day and a time of one's own, typed as `9:30`, `21:05` or `9`; repeat; a message of up to 200 letters. If it has one: Done, Snooze, Remove. What can't be read as a time makes Save grey; it is never guessed.
- **A trashed note** gets the board's bar, "This note is in the Trash." and Restore, in place of its chips. Stage 1 left it out.
- The core refuses a due date for a template and for a trashed note: there the commands are grey.
- The zone is told to the vault at the start, on waking and with each minute's look at the clock, if it changed.

**The six cases.** *Lock:* A locked note shows its dates and status, as its title and dates are no secret, and not the reminder's message. An open form with a message closes and drops it. *Trash:* No chips, grey commands. *Half a word:* In the text: as always. In a field: Return ends the word first, and adds or saves with the next one. *Full disk:* The chip goes back to what the vault has, and the reason is said. *Elsewhere:* The chip follows. A form that is open keeps what was entered and says "This reminder was changed on another device." over its buttons; Save wins.

- [ ] **Step 1: Failing tests** in `tests/dates.rs`:
  - `a_due_date_by_key_menu_and_chip`; `next_monday_on_a_monday_is_in_a_week`; `today_ends_at_midnight`: the chip turns coral as the clock passes it, with no key pressed.
  - `a_time_as_people_type_it`: the three forms; "25", "9:75", "abc" save nothing.
  - `a_reminder_keeps_its_zone`: set in one zone, shown in another; the same moment.
  - `setting_a_date_takes_no_letter`: typing goes on while `set_due` is on its way; text and undo are whole.
  - `a_tag_is_added_and_taken_away`, with accents, with `#`, twice the same; for all `INPUTS`.
  - `a_full_disk_puts_the_chip_back`.
  - `telex_in_the_message`: for all `INPUTS`.
  - `a_message_of_201_letters`: cut by letters, not in the middle of one.
  - `done_goes_to_the_next_of_a_repeat`; `an_old_key_snoozes_nothing`.
  - `no_date_in_the_trash_or_on_a_template`; `restore_from_the_bar`.
  - `a_locked_notes_message_is_not_shown`: on the screen and for a screen reader.
- [ ] **Step 2: Write** `month.rs` and the chips, then the forms, then the tags. Commit after each. Measure a letter in 100 KB with all chips. Both checks.

**What can be tried:** a due date and a tag for the note one is in. The reminder's form says until Task 6b: "Waymark Next doesn't ring yet."

### Task 4b: Dates in tasks, and the Reminders list

**Files:** see the table. **Consumes:** `app_logic::{task_dates, reminders::reminder_groups}`; the small list that `[[` has; Task 4a's `month`.

**Decisions.** `@` in a to-do's line offers `offered_dates`; the last row is "Pick a Date…". A date in the line is drawn as a link, and a click on it opens the same choice. The text is as today's apps write it, and goes the way of typed text. The Reminders place in the sidebar has the headings of `reminder_groups` (`showReminders`), each row with its time, and in its menu Done, the snoozes and Remove; late ones are counted in coral.

**The six cases.** *Lock:* A locked note stands there with its title and time, never its message; its tasks' dates are nowhere. *Personal, Trash:* As always; trashed ones aren't there. *Half a word:* `@` and a half word offer nothing until it has ended. *Full disk:* A date in the text is typed text; Done as in 4a. *Elsewhere:* The groups are made anew; the chosen row stays chosen while it is there.

- [ ] **Step 1: Failing tests** in `tests/task_dates.rs`: `a_dated_task`: `- [ ] thử phin @` and Return: the line, the caret behind the date, one undo; for all `INPUTS`. `an_address_offers_nothing`: `a@b.vn`. `another_day_by_a_click`. `a_date_in_a_task_of_a_locked_note`: after the lock nowhere. `the_list_groups_and_counts`; `it_goes_on_at_midnight`.
- [ ] **Step 2: Write it.** Measure a letter in 100 KB with 300 dated tasks. Both checks, commit.

**What can be tried:** `@tomorrow` in a list; the Reminders place.

### Task 5a: No plain picture after a lock

In the core, so the old apps get it too. Today: when a note locks, only pictures its text still names are sealed, and their plain files go. One that was pasted and taken out again before the lock stays as a plain file in `images/`, for 30 days and more; so does one that is stored but whose line isn't written yet.

**Files:** see the table. **Consumes:** `seal_referenced`, `mark_plain_media`, `drop_marked_media`, `collect_locked_media`. **Produces:** nothing new to call.

**Decision.** When a note locks, every plain picture and recording that **no plain note names** is sealed with its key, as if the note named it, and its plain file goes. Whose it was isn't known, and needn't be: sealed it can still be opened with the key, so undo in another note brings it back (while locked, only after the next unlock), and after 30 days the present clean-up takes it. So nothing has to be held back while a picture is stored, and no feature has to think of it.

**The six cases.** *Lock:* This is it. A lock that comes from another device while the keys aren't held here can't seal: it is done at the next unlock. *Personal:* No difference. *Trash:* A trashed note's picture is named, and stays as it is. *Full disk:* If one can't be sealed, the lock fails as it does today and says so; its plain file isn't deleted before its sealed one is there. *Elsewhere:* A plain note that names it comes by sync later: opened with the key it gets its plain file back, as today.

- [ ] **Step 1: Failing tests** in the core, each looking into the real folders after the lock: `a_picture_taken_out_before_the_lock_is_not_plain`; `one_stored_and_never_written_in_is_not_plain`; `a_picture_of_another_plain_note_stays_plain`, a trashed one's too; `undo_in_another_note_brings_it_back`, unlocked; `a_recording_too`; `a_full_disk_loses_none`; `ended_between_sealing_and_deleting`: the next start finishes it; `a_lock_from_elsewhere_is_finished_at_the_unlock`.
- [ ] **Step 2: Write it.** The core check, commit.

**What can be tried:** paste, take it out, lock, look into `images/`.

### Task 5b: Pictures

**Files:** see the table. **Consumes:** `Vault::{add_image_for, image, apply_edit_at}`, `task_dates::moved_places`, `waymark_core::MAX_IMAGE_BYTES`; Task 5a; Rune's `on_input_paste`, `on_drop_files`, `ImageCache::load_scaled`.
**Interfaces — Produces:**
```rust
// state/pictures.rs, which Task 1a cut out of app.rs
pub enum Given { Bytes(Vec<u8>), File(PathBuf) }
impl App {
    /// Into this pane's note, at this place, one after another.
    pub fn add_pictures(&mut self, pane: PaneId, at: usize, given: Vec<Given>);
    pub fn show_picture(&mut self, pane: PaneId, hash: &str);
}
```

**Decisions**
- **Paste:** files first, then a picture, then text. If the clipboard has text and a picture of it, as some programs put there, text wins. The hook says "taken" only for a picture or picture files; for all else the editor pastes as today.
- **Drop** from the Finder on a note: pictures go in where the mouse lets go, also over a drawn picture or table (behind its lines); without a place, at the caret. Markdown files of the same drop are imported as today; others are named as not taken. So the page takes all files and sorts them, as Rune gives the innermost target only what it accepts. Anywhere else the window takes them as today.
- Files are read, and pictures stored, beside (`ask_aside`), so typing goes on. The place is held while the text changes around it (`moved_places`). If the place is gone, the picture goes to the end of the note.
- What is written is the line today's apps write, on a line of its own. It goes the way of every edit, so it can be undone; the stored picture is then the core's to clean up (Task 5a covers a lock).
- Once the line is saved, the bytes still in hand are stored again if the plain file went with another note's lock meanwhile (`has_plain_media`).
- If the person has left the note, the line is added to the end of that note by `change_note`, with `apply_edit_at`, which counts in UTF-16 from a version.
- A file over 20 MB, or none of the kinds the core knows: said by name; the others of the same drop go in.
- **The viewer:** Space or a double click on a picture, or its command. Over the whole window: fits, zooms with ⌘+ and ⌘− and a pinch, drags, Esc and click beside it close. Copy and Save As…, which are grey for a locked note, also while it is unlocked. The keyboard goes back to where it was.
- Pictures are decoded no larger than they are drawn (`load_scaled` with the longer side and the screen's scale), and only those near the view (the note in `app.rs` about that goes). The viewer decodes its own, whole.

**The six cases.** *Lock:* The viewer closes and its picture is dropped. One on its way into a note that locks: its line isn't written and no plain file stays, and "The picture wasn't added: the note is locked." is said. The clipboard still has it. *Trash:* As typing there. *Half a word:* The word is ended, then the picture goes behind it. *Full disk:* Nothing is written in the text; the reason is said; the clipboard or file still has the picture. *Elsewhere:* Its place moves with the text; a picture deleted elsewhere closes the viewer.

- [ ] **Step 1: Failing tests** in `tests/pictures.rs`: `a_pasted_picture_is_its_line_and_drawn`; `text_wins_over_its_picture`; `three_files_in_their_order`; `letters_typed_while_it_is_stored`: before and behind the place, for all `INPUTS`; the line stands between them. `left_before_it_was_stored`: it is at the end of the first note, and nothing is in the second. `its_line_was_deleted_meanwhile`. `too_large_is_said_by_name`. `a_full_disk_writes_no_line`. `locked_meanwhile`: before, while and after it is stored, with a look into the folders. `mixed_files_are_sorted`. `dropped_on_a_drawn_table`, and with accented letters before it. `no_copy_of_a_locked_one`. `undo_takes_the_line`. `space_opens_and_escape_goes_back`: caret and scroll as before. `nothing_of_a_locked_picture_stays`: cache, viewer, screen reader. `many_pictures_take_little`: 40 pictures of 4000 by 3000: only those near the view are decoded.
- [ ] **Step 2: Write** storing, then drawing by size, then the viewer. Commit after each.
- [ ] **Step 3: Measure** opening a note with 40 pictures, and memory before and after. Both checks, commit.

**What can be tried:** a screenshot with ⌃⇧⌘4 and ⌘V; a photo from the Finder; Space on it.

### Task 6a: Do planned notifications ring for our app?

A day at most, beside Task 1a. The owner does the hand part, with made-up notes; no vault is opened.

**Files:** new `examples/ring.rs`; the two crates in `desktop/Cargo.toml` come with the merge. **Produces:** an answer, and the calls that worked, for 6b.

- [ ] **Step 1: The program.** One window with a button for each step. It is packaged by the app's own command, with its name, id and signature, but with this program in it. It takes the click before the app's loop starts, or a click that starts it is lost. It plans a calendar time with a zone; Rune itself can't.
- [ ] **Step 2: By hand,** each yes or no: permission is asked. One in two minutes rings with sound and its five buttons, with the program closed. So does one planned in another zone; one after a restart of the Mac; one while the Mac slept. Each button, and a click, starts the closed program and gives it the right id and key. What is planned can be listed, replaced and taken out. A new build over the old one: does it ask again, and do planned ones still ring?
- [ ] **Step 3: Write the answers** in this task. **If a planned one doesn't ring for an app signed only for this Mac,** an Apple account (design §13) is needed now: the owner is asked, the other tasks go on, and the trial waits for it.

### Task 6b: Reminders that ring

**Files:** see the table. **Consumes:** 6a; `app_logic::notifications::{plan, Plan, Planned, Scheduled, ACTIONS, LIMIT, PER_NOTE}`; `Vault::upcoming_reminders`; Task 4a's `done_reminder`, `snooze`; `rune_notify::on_click`; `settings::ROWS`.
**Interfaces — Produces:**
```rust
// system/notify.rs: the Mac's notification centre. Elsewhere `Center::None` until stage 3.
pub enum Center { None, System, Fake(Arc<Mutex<Fake>>) }   // Fake: for tests
pub enum Allowed { Yes, No, NotAsked }
pub struct Held { pub allowed: Allowed, pub pending: Vec<Scheduled>, pub shown: Vec<Scheduled> }
pub struct Press { pub action: String, pub note: String, pub key: String }
impl Center {
    pub fn held(&self, done: impl FnOnce(Held) + Send + 'static);
    pub fn change(&self, plan: Plan, done: impl FnOnce(Result<(), String>) + Send + 'static);
    pub fn ask(&self, done: impl FnOnce(bool) + Send + 'static);
    pub fn pressed(&self, heard: impl Fn(Press) + Send + Sync + 'static);
}
// state/ring.rs
#[derive(Default)] pub struct Ring { … }   // app.of.ring: one pass at a time, and one more if something changed in it
```

**Decisions**
- **The smallest form.** Up to 60 notifications, 8 for each note, are planned with the system. So they come while the app is closed: of a daily reminder the next eight days. After that it is silent until the app is opened, and Settings says so: "Reminders are planned ahead: open Waymark Next at least once a week." One that was missed isn't rung later; it stands as late in the Reminders list.
- Title, "notebook · repeats", and the message or the first line of the note. Ruling 16 for locked and Personal notes: `notifications::request` leaves message and first line out of a locked note's. A click opens the note. The five buttons are one list, registered once.
- **Off until turned on in this app** (design §10). `settings.json` may say `reminders: true` from the Tauri app, and that doesn't count: a value of our own, `next.ring`. Turning it on asks macOS, and says: "Turn notifications off for the old Waymark in System Settings, or each reminder rings twice." with a button that opens that page. What the old app has planned goes on ringing after it is closed, and doesn't know of changes made here. **Turning it off** takes out all that this app has planned and shown.
- **A pass** reads the vault and what the system holds, then changes the system. It runs after each change of a reminder, title or place, here or from elsewhere, after a lock, at the start, on waking. Each has the lock number of when it read: if a lock came since, nothing of it is handed over. What was handed over in that same moment is taken out by the pass that follows each lock. Quitting waits for a pass that runs, inside its one second.
- **A button pressed twice, or for an occurrence that is no longer the next:** nothing happens (`snooze` has the key), and the banner goes. One pressed while the vault is still opening waits for it.
- If macOS says no: the form and the Reminders list say "Notifications are off for Waymark Next", with the same button.
- Only the packaged app with the real vault has `Center::System`. With `--data-dir` nothing is asked and nothing planned.

**The six cases.** *Lock:* What is planned for that note, and what is shown with its words, is replaced at once. What macOS has on the screen in that second can't be taken back sooner. *Personal:* Its title and message are on the lock screen, as in the old app. Who doesn't want that locks the note. *Trash:* Its notifications are taken out, also from the centre. *Half a word:* Nothing of this touches the text. A click that opens another note ends the word first. *Full disk:* The reminder isn't in the vault, so it isn't planned, and that is said at the form. *Elsewhere:* A sync brings a change: one pass. Done on another device: the banner goes.

- [ ] **Step 1: Failing tests** in `tests/ring.rs`, with `Fake`:
  - `off_plans_nothing`: a vault full of reminders, the old setting on, ours off: no call. The same with `--data-dir` and ours on.
  - `turning_it_on_plans_them`; `turning_it_off_takes_ours_out`, and nobody else's; `a_no_from_the_system_is_shown`.
  - `a_changed_time_is_replaced`, `done_and_snoozed`, `trashed_ones_go`.
  - `a_locked_note_says_its_title_only`: no word of its text or message, in what is planned and in what is shown.
  - `a_lock_in_the_middle_of_a_pass`: between reading and handing over, and while the centre is slow: in the end nothing of the note is there. The same with a move to Personal and a new title: in the end what is true now.
  - `a_burst_is_one_pass_more`: 50 changes while the centre is slow: two passes.
  - `set_just_before_quitting`: it is planned before the program ends.
  - `a_click_opens_the_note_and_keeps_the_word`: half a word in the first note is saved there.
  - `pressed_twice`, `an_old_banners_snooze`, `pressed_before_the_vault_was_open`.
  - `a_failed_one_is_tried_again`.
- [ ] **Step 2: Write** `notify.rs`, each unsafe block with its reason, then `ring.rs`, then the switch. Task 4a's line "doesn't ring yet" goes.
- [ ] **Step 3: Both checks, commit.** Then 6a's hand check once more, with the real app in another account of the Mac, whose vault is made up.

**What can be tried:** a reminder in two minutes, then quit.

### Task 7: Templates and Today's Note

**Files:** see the table. **Consumes:** `app_logic::templates`; `Vault::{new_from_template, daily_note, daily_template, set_daily_template, set_template}`; `Event::Want { uses }`.

**Interfaces — Produces:** in `app-logic/notes.rs` the key of `Event::Want` and `Job::Find` is no longer a `String`, which a time like `09:30` would break, but `pub enum Wanted { …, Today { date, time }, Template { template, date, time, notebook: Option<NotebookId> } }`, with what stage 1 had; `Reply::Found` gets `caret: Option<u32>`, so the caret belongs to its ticket; `App::want(wanted, uses: Option<NoteId>)`; `App::today(&mut self)`.

**Decisions.** ⇧⌘D opens today's note, made from the daily template if there is one. ⌥⌘1–9 and a menu at the list's plus make a note from a template; placeholders are filled by the core, the caret stands where the template says. Templates is a place in the sidebar as on the board; a note becomes one by the Note menu. Inside a template, a line over the text says "This is a template", with "Use as Daily Note". `{{…}}` is drawn as code is. The template itself is saved first (`uses` is the template's id, not the note's one comes from), so it is used as it is on the screen.

**Where the new note goes.** The notebook that is open is handed over only if the template isn't in Personal, or that notebook is in Personal too; else the core puts the note beside its template. So nothing of a Personal template gets into a notebook that agents and the export read. This is asked once more in the same hold of the vault that makes the note.

**The six cases.** *Lock:* A locked note can't be a template. A locked daily note shows its locked page. *Personal:* See above. *Trash:* A trashed daily template is as if there were none; Settings says so (`daily_missing`). *Half a word:* It is ended and saved before the new note comes. *Full disk:* No note is made, and that is said; no letter goes anywhere else. *Elsewhere:* Two devices each made today's note: the later one opens; the Journal names the other (`also_titled`).

- [ ] **Step 1: Failing tests** in `tests/templates.rs`: `todays_note_twice_is_one`; `the_daily_template_is_filled`: date and time as the old app writes them; `the_caret_is_where_the_template_says`, also with accented letters before it; `typed_at_once`: letters typed after ⇧⌘D land in the new note, for all `INPUTS`; `an_unsaved_template_is_used_as_seen`; `one_in_personal_stays_there`: chosen from a public notebook, and moved to Personal while it is asked for; `two_at_once_each_their_caret`; `at_half_past_nine`; `midnight`: asked for at 23:59:59, one note with one date; `a_locked_note_is_no_template`; `a_template_is_not_in_lists_or_links`; `nine_by_key`.
- [ ] **Step 2: Write it.** Both checks, commit.

**What can be tried:** ⇧⌘D in the morning.

### Task 8: The Journal

**Files:** see the table. **Consumes:** `app_logic::journal`, `Vault::{journal, journal_month, set_task, set_note_done, set_task_date, task_place}`, Task 4a's `month` and `set_due`, Task 7's `Wanted`, `App::change_note`, `Part::{page,top,end}`, `Pane::no_title`.

**Interfaces — Produces:** `app.of.journal: JournalPage { day: Option<String>, page: Option<Journal>, asked: u64, calendar: bool, month: String }`; `App::show_day(&mut self, day: &str)`.

**Decisions**
- ⌘0 or the sidebar. It takes the place of the list and the page. At the top ‹ Today ›; ⌘[ and ⌘] go by days. From left to right: the day, at the right the month with a dot for each day that has a note; the calendar can be hidden and goes by itself when it is narrow.
- On a day: its title; "Due today", with late ones before it under a fold (`groups`, `older_title`); the day's note as a full editor with its head over it and no title field (Ruling 7); "Done today"; "Edited" in one line. Words from `journal::words`.
- **A row's menu,** as in the old app: Open; Move to Tomorrow; Pick a Date…; Remove Date, where the line has a date of its own; for a row that is there for its reminder Done, the snoozes and Remove. A date goes to the line (`set_task_date`) or is the note's due date (`set_due`). A moved row leaves the day.
- **A box ticked here** goes to the vault by `change_note`, not through the text. If that note is open, what it changes comes into the page as a change from outside. A row that was ticked stays where it is, struck through, until the day is left: nothing jumps away under the mouse.
- ↑ ↓ go through the rows, Space ticks, Return opens the row's note in the list it is in, with the caret at the line (`task_place`).
- No note for the day: Ruling 8 for today; for another day "No note for this day."
- The day follows the clock: if today was shown at midnight and nobody types, the new day is shown; if somebody types, the page stays and "Today" gets the amber.

**The six cases.** *Lock:* A locked note is there only as a note with a due date or reminder, never its lines, edits or recordings, also while it is unlocked (shared rules §4). Rows, refusals beside them and the day one is just leaving are wiped. Today's note locked: its locked page between the two lists. *Personal:* As always, with its notebook's name. *Trash:* Not there. Today's note trashed elsewhere: it stays until the day is left, with Restore. *Half a word:* Going to another day ends the word where it was typed. *Full disk:* The box or date goes back, and that is said beside the row. *Elsewhere:* The day is asked for anew; the order of rows on the screen changes only when no row has the keyboard or the mouse.

- [ ] **Step 1: Failing tests** in `tests/journal.rs`: `a_day_has_what_the_old_app_shows`: a vault with due notes, dated tasks, late ones, done ones, in Personal, in the Trash, locked, templates; each once, in its group. `a_locked_notes_lines_never`: also unlocked. `a_tick_goes_into_the_open_note`: typed letters stay, undo is whole. `a_tick_twice_quickly`. `a_tick_on_a_full_disk`. `tomorrow_another_day_no_day`: for a line, a due note, a late one. `a_lock_while_a_day_is_read`, and while one goes to another day. `a_ticked_row_stays`. `return_goes_to_the_line`. `return_begins_todays_note`: then a Vietnamese word for all `INPUTS`, all in the new note. `looking_makes_no_note`: 30 days back and forth, not one note more. `another_day_takes_no_letter`. `midnight_while_typing` and `midnight_at_rest`. `the_calendars_dots`. `an_answer_for_the_day_before_is_dropped`. `nothing_is_drawn_at_rest`.
- [ ] **Step 2: Write it.** The day comes in from its side, 14 points, `SNAP`; held keys jump.
- [ ] **Step 3: Measure** opening a day in a vault of 5,000 notes: the window isn't held; the day is there within 100 ms. Both checks, commit.

**What can be tried:** ⌘0 in the morning: what is late, what is due, a word into today's note, two boxes.

### Task 9a: Renaming

**Files:** see the table. **Consumes:** `app_logic::rename::{Renames, line}`; `Vault::{renamed, on_rename, set_on_rename}`; `App::change_note` with `Touches::Any`.

**Interfaces — Produces:** `app.of.renames: Renames`. In the core, as `rename_links` leaves out without a word what it couldn't change:

```rust
pub struct Relinked { pub edits: Vec<LinkEdit>, /** Id and title of those that still have the old link. */ pub left: Vec<(String, String)> }
pub fn rename_links(&mut self, id: &str, old_title: &str) -> Result<Relinked>;   // the other apps take `.edits`
pub fn undo_rename_links(&mut self, edits: &[LinkEdit]) -> Result<Vec<String>>;  // as today: the ids it changed
```

**Decisions**
- **After a title was changed** and its field left, the bar under the head asks, in the words of `rename::line`: Update Links, Not Now; then "Updated 3 links", Undo, for ten seconds. If some couldn't be changed: "Updated 2 of 3 links", and their titles. Undo says the same of itself: "2 of 3 taken back". Said only when it is on the disk. Settings, Editor: "When renaming a note": Ask, Always, Never. It is the vault's.
- While the app quits, a title that wasn't answered for: with Always the links are changed before the last write; else nothing is asked, and the links stay as they are, as in the old app.

**The six cases.** *Lock:* Locked notes aren't looked at, and the bar says "Locked notes aren't checked."; the question goes when its note locks. *Trash:* Trashed notes aren't changed; renaming one asks nothing. *Half a word:* Nothing is asked before the title's word has ended and its field was left. *Full disk:* With words that wait nothing is changed; if the writing fails after it, "not saved yet". *Elsewhere:* The note was renamed again elsewhere: the core counts for the title it finds. A linked note that is open gets its change as from outside.

- [ ] **Step 1: Failing tests** in the core: `what_could_not_be_changed_is_named`. In `tests/renames.rs`: `a_renamed_notes_links_are_asked_for`, and no bar if none link there; `each_letter_asks_nothing`; `update_then_undo_is_as_before`, byte for byte; `some_changed_some_not`, and the same for Undo; `a_linked_note_that_is_typed_in`: no letter lost, its undo whole; `a_name_with_accents_and_brackets`; `always_never`; `quitting_from_the_title`: with Always the links are changed on the disk; `killed_before_it_was_written`: nothing had said "Updated"; `the_bar_waits_for_a_held_mouse`.
- [ ] **Step 2: Write it.** Both checks, commit.

**What can be tried:** rename a note that others link to, then Undo.

**From here on: the owner's trial.** See what has to hold first, at the top.

### Task 9b: Links to this note, and the trail of headings

**Files:** see the table. **Consumes:** `app_logic::{links::Links, outline::outline}`; `Vault::{backlinks, unlinked_mentions, link_mention}`; `Part::end`.

**Interfaces — Produces:** `pane.of.links: Links`.

**Decisions.** **Links to this note** stand under its text: "3 notes link here", folded at first if there are none; a row has title, notebook, date and the line with the hit. Under them, mentions without a link, each with Link (`change_note`). They are asked for 250 ms after the typing rests, and only once they are in sight. **The trail:** with more than one heading, short strokes at the right edge, as on the board: the one being read in amber, its words when the mouse or keyboard is there, a click goes there. `toggleInfo` leaves the table of commands.

**The six cases.** *Lock:* Rows with words of a note that locks go at once, and the trail with its note; links out of locked notes aren't known. *Trash:* Trashed notes and templates have no row; a trashed note shows none. *Half a word:* Nothing is asked before it has ended. *Full disk:* Link is refused, and that is said. *Elsewhere:* Asked anew.

- [ ] **Step 1: Failing tests** in `tests/links.rs`: `who_links_here`; `a_mention_becomes_a_link`; `a_letter_asks_for_no_links`; `an_answer_for_another_note_is_dropped`; `a_locked_notes_line_is_gone`; `headings_in_code_are_none`; `a_click_in_the_trail`: the heading is at the top, the caret where it was; `the_trail_in_a_megabyte`: the outline is made anew when typing rests.
- [ ] **Step 2: Write it.** Measure a letter in 1 MB with 200 headings and 50 links. Both checks, commit.

**What can be tried:** the strokes at the right of a long note.

### Task 10: Version history, and changes by agents

**Files:** see the table. **Consumes:** `app_logic::{history, agent_review}`; `Vault::{history, version_text, version_changes, restore_version, agent_edits, agent_lines, agent_changes, agent_meta_changes, can_undo_agent_edit, undo_agent_edit, keep_agent_edits}`; `App::change_note`, for Restore, Undo and Keep; `Part::{bar, over}`.

**Interfaces — Produces:** `pane.of.review: Option<Review>`; `app.of.history: Option<HistorySheet>`; `views/history.rs`: `pub fn differences(t: &Theme, lines: &[DiffLine]) -> El`, for both.

**Decisions.** History (⌥⌘Y) is a sheet: at the left the days and versions, who and how much; at the right the text of one, with what has changed since if one wants; Copy Text, Restore This Version. Restoring saves what is typed first, and makes a new version, so nothing is lost. Changes by agents are a bar over the text: "Claude Code changed 2 lines · 4 min ago", Show Changes, Undo, Keep; their lines have a thin amber ground until then. If the person wrote in the same lines since, Undo is grey with `UNDO_REFUSED`. Dates and reminders that an agent changed are listed too. The bar comes without a movement and never under a held mouse.

**The six cases.** *Lock:* The sheet closes, versions and differences are wiped, also those on their way and of a sheet that is still closing; an unlocked note's history can be read while it is unlocked. *Personal:* As always; agents don't get there unless the setting lets them. *Trash:* History can be read; Restore This Version is grey. *Half a word:* Restore and Undo wait for its end, and for the save. *Full disk:* With words that wait the text isn't brought back, and that is said; the sheet stays. "Restored" is said only when it is on the disk. *Elsewhere:* A new version joins the list, the chosen one stays (`still_chosen`); an agent that writes on makes the bar's words anew.

- [ ] **Step 1: Failing tests** in `tests/history.rs`: `the_days_and_who`; `restore_keeps_what_was_typed`: typed in the same moment: it is a version of its own; `restore_can_be_taken_back`; `older_ones_come_when_asked`; `a_locked_notes_versions_go`: at rest, while one is read, while the sheet closes; `restore_on_a_full_disk`; `a_version_of_a_megabyte`: the window isn't held.
- [ ] **Step 2: Failing tests** in `tests/agents.rs`: `an_agents_lines_are_marked`; `undo_keeps_mine`; `undo_is_refused_where_i_wrote`; `undo_with_half_a_word`, for all `INPUTS`; `a_lock_while_the_differences_are_read`; `keep_takes_the_mark_from_the_list`; `an_agent_writes_while_i_type`: no letter lost, the bar doesn't move the line I am in; `a_changed_due_date_is_named`.
- [ ] **Step 3: Write it.** Both checks, measure, commit.

**What can be tried:** let an agent add a line; take it back. Bring back the note of yesterday.

### Task 11a: Setting up sync

**Files:** see the table. **Consumes:** `Runtime::{sync_inspect, sync_setup, sync_unlock, sync_disconnect, sync_devices, sync_forget_device, change_passphrase, check_recovery_key}`; the sheet with a recovery key of `state/locks.rs`; `Tx::open_folder`; `App::ask_aside`; `settings::ROWS`.

**Interfaces — Produces:** `App::choose_sync_folder(&mut self, tx: &mut Tx)`. In the runtime, where `unsaved_recovery_key`, `recovery_key_saved` and `recovery_key_at_risk` know only accounts on a server today: a folder's key waits with them, under the folder's path, and is in the Keychain **before** `vault.json` is written.

**Decisions**
- Settings, Sync. Without sync: one sentence and "Choose a Folder…". An empty folder: a passphrase twice, at least 8 letters, then the recovery key, which goes only with "I've Saved It". A folder with a vault: its passphrase or recovery key, and Join. With sync: folder, state, Sync Now, Change Passphrase…, devices with Forget…, Stop Syncing on This Mac. Words as in the old app. A vault that syncs by a server shows its account, state and Sync Now.
- Everything here can hang on a folder in a cloud: all of it runs beside, says "Joining…", and can be left. Closing the sheet doesn't end it.
- A recovery key that wasn't confirmed is shown again at the next start; while the Keychain doesn't have it, quitting asks. If the Keychain refuses it before the folder is set up, nothing is set up.
- **Two at the same folder at once.** Each writes `vault.json` by a temporary file of its own name, then reads it back: whoever finds the other's there stops, drops its key and is told to join. This holds for one disk. Two Macs that haven't seen each other's file yet, in a cloud, can't be kept apart by anybody; then the cloud keeps one and the other Mac's next round says that its key doesn't fit.
- With `--data-dir` the section says that a copy doesn't sync.

**The six cases.** *Lock:* Passphrases and keys in fields are wiped when the sheet closes, and on a lock; a recovery key that waits stays covered until it is confirmed. *Personal:* Synced, encrypted, as now. *Half a word:* Fields for passphrases take no input method: what is typed is what is sent. *Full disk:* It fails before `vault.json` is there, and says so; nothing half done stays, in the folder or the Keychain. *Elsewhere:* See above.

- [ ] **Step 1: Failing tests** in the runtime: `a_folders_key_waits_for_its_yes`, over a restart; `ended_right_after_vault_json`: the key is there at the next start; `a_keychain_that_refuses_sets_nothing_up`; `both_at_once_one_wins`; `a_full_folder_leaves_nothing`. In `tests/sync.rs`, with two vaults and a folder: `set_up_then_join`: all notes on both; `the_key_goes_only_by_its_button`: not by Esc, a lock or a closed sheet; `a_wrong_passphrase`; `a_folder_that_hangs`: letters are saved meanwhile, and quitting takes no longer than before; `stop_keeps_the_notes`; `forget_a_device`; `no_secret_stays`: in the state after closing; `a_copy_does_not_sync`.
- [ ] **Step 2: Write it,** the runtime first. Both checks, commit.

**What can be tried:** only with the package, on a second Mac or in a second account of this one.

### Task 11b: The first start

**Files:** see the table. **Consumes:** Task 11a's `choose_sync_folder`; `Part::page`.

**Decisions.** A vault without a note shows "Welcome to Waymark", with Start Writing and Join a Synced Vault… . Every empty list and every error of the opening gets the words of the old app's screens, once over, in one place. The six cases have nothing of their own here: there is no note yet. A note that comes by sync ends the welcome, but not while the person is in the sheet for joining.

- [ ] **Step 1: Failing tests** in `tests/first.rs`: `an_empty_vault_welcomes`; `start_writing_is_a_note_with_the_caret`; `joining_from_there`; `a_first_note_from_elsewhere`; `each_empty_place_says_its_own`.
- [ ] **Step 2: Write it.** Both checks, commit.

**What can be tried:** the first start, with an empty folder and `--data-dir`.

### Task 12a: Tabs

**Files:** see the table. **Consumes:** Task 1b's `Pane` and `field`; Task 3b's `Back`, which has room for tabs already.
**Interfaces — Produces:**
```rust
// panes.rs
pub struct Tab { pub note: NoteId, pub version: Option<String>, pub caret: usize, pub top: usize }
impl Pane { pub tabs: Vec<Tab>, pub on: usize }
impl App {
    pub fn open_in(&mut self, note: &str, to: Where);   pub enum Where { Here, Tab }   // 12b adds `Other`
    pub fn close_tab(&mut self, pane: PaneId, at: usize, tx: &mut Tx);
}
```

**Decisions**
- A pane has one page: that of the tab in front. The others are an id and a place, so twenty tabs cost nothing and a locked note leaves nothing in them. Going to a tab is `Event::Choose`, as with the list.
- Tabs show from two on; the bar's height doesn't change. ⌘-click on a row and ⌘T open one (⌘T with a new note, until the palette is there). A note that has a tab in this pane is gone to, not opened twice. ⌘W closes the tab; the last one closes the window, as now.

**The six cases.** *Lock:* A tab keeps the title and drops the place. *Trash:* A note put there closes its tabs. *Half a word:* Changing the tab ends the word in the tab it is in. *Full disk:* A tab's note with unsaved words is named in the question at quitting, as now. *Elsewhere:* A note deleted for good: its tab goes; one with unsaved words stays and says so.

- [ ] **Step 1: Failing tests** in `tests/tabs.rs`: `a_tab_keeps_its_place`; `twenty_tabs_one_page`; `closing_goes_to_the_neighbour`; `held_ctrl_tab_opens_only_the_last`: reads as with held arrows; `half_a_word_and_another_tab`, for all `INPUTS`; `a_late_note_goes_to_no_other_tab`; `a_lock_drops_the_places`; `it_comes_back_with_its_tabs`, without the one that was deleted.
- [ ] **Step 2: Write it.** Movement as on the board. Both checks, measure, commit.

**What can be tried:** ⌘-click on three notes, ⌃Tab.

### Task 12b: Two panes

**Files:** see the table. **Consumes:** Tasks 1b and 12a; `layout::{fit, Saved::split, PANE_MIN}`.

**Interfaces — Produces:** `App::split(&mut self)`, `App::other_pane(&mut self, tx: &mut Tx)`, `Where::Other`.

**Decisions**
- ⌘\ splits, with the same note at the right, and takes the split back. ⌘W on the right pane's last tab closes that pane.
- **Two show when both fit:** the window's width less the list and the line between is at least twice `PANE_MIN`. `fit` doesn't know the list, so it gets the width without it, as `Library::sides` does already; the sidebar gives way first. Else the pane with the keyboard shows and the other waits. The line can be dragged and is remembered.
- F6 goes to the other pane. The list, the chips, find, history and every command mean the active pane. Its tab is amber, the other's grey.
- Two panes with the same note: Ruling 12.

**The six cases.** *Lock:* Both panes hide their locked notes in the same frame. *Trash:* A note put there closes its tabs in both. *Half a word:* Changing the pane ends the word in the pane it is in. *Full disk:* Each pane's unsaved note is named in the question at quitting. *Elsewhere:* Both panes take the change in; each caret stays in its word.

- [ ] **Step 1: Failing tests** in `tests/panes.rs`: `f6_and_a_half_word`: the word stays in the left note, the next letter goes into the right one, for all `INPUTS`; `a_late_note_does_not_take_the_keyboard`; `a_late_answer_after_the_pane_was_closed_and_made_again`; `the_same_note_twice`: typed left, seen right, the right caret stays in its word; `undo_is_each_panes_own`; `a_lock_empties_both`; `narrow_and_wide_again`: the second pane, its note and its caret are back; `both_fit_or_one_shows`: with and without list and sidebar, at the width where it turns; `it_comes_back_with_both`; `a_command_means_the_active_pane`: for each command of `COMMANDS`; `quitting_with_a_word_in_the_other_pane`; `quitting_with_two_unsaved`.
- [ ] **Step 2: Write it.** Measure all numbers with two panes of 100 KB. Both checks, commit.

**What can be tried:** an English text at the left, one's own notes at the right.

### Task 13: The palette

**Files:** see the table. **Consumes:** `keys::COMMANDS`, `commands::{state_of, run}`, `App::{search_everywhere, new_note, open_in, ask_vault}`. Not `Ask::Titles`: that gives eight titles without their ids, for `[[`.

**Interfaces — Produces:** `palette::open(app: &mut App, tab: bool, tx: &mut Tx)`; `tab`: what is chosen opens in a new tab. Its question: `fn asked(vault: &Vault, words: &str) -> Vec<Row>`, a `Row` with the note's id, title, notebook and date.

**Decisions.** ⌘O and ⌘P, in the middle over the window: one field, one list. At first the notes opened last. With letters: notes by title, without regard to accents, best first (begins with it, a word begins with it, has it); tags; commands that can be done now, with their keys; then "Search all notes for “…”" and "New note “…”", which are always there. Return does it, ⌘Return opens in a tab. Two notes of one title are told apart by notebook and date. The plus in the bar and ⌘T open it from now on. Esc gives the keyboard back to where it was. Commands that are grey aren't shown. Notes' texts aren't searched here; the line below it does that.

**The six cases.** *Lock:* Locked notes are found by title, and open their locked page; the palette closes on a lock, its words are wiped, and a late list is dropped. *Trash:* Not found, nor are templates. *Half a word:* In the field the list follows each letter that can be seen; Return ends the word first and only then, with a second Return, chooses. *Full disk:* "New note" says that it couldn't. *Elsewhere:* A note deleted meanwhile: "This note is gone", and the list is asked for anew.

- [ ] **Step 1: Failing tests** in `tests/palette.rs`: `ca_phe_finds_cà_phê`; `telex_and_return`: for all `INPUTS`, Return takes the word and opens nothing; `a_late_list_keeps_the_choice`; `a_late_list_after_a_lock_or_a_deletion`; `two_of_one_title`; `a_command_is_done_to_the_note_behind`; `grey_ones_are_not_there`; `escape_goes_back_to_the_caret`; `new_note_has_its_title`; `five_thousand_notes`: a letter under 1.5 ms; `no_text_of_a_locked_note`.
- [ ] **Step 2: Write it.** Both checks, commit.

**What can be tried:** ⌘O, three letters, Return.

### Task 14: The whole check

**Files:** `docs/`, `examples/measure.rs`, and what it finds.

- [ ] **Step 1:** Every command in `COMMANDS` has a home or is in the list for stage 3. Every row of stage 1's list of what is missing is either there, or in "What is left out", with its reason.
- [ ] **Step 2:** The runs of stage 1's whole check once more, now with two panes, the Journal and an agent at work: two devices and one folder, a full disk, sleep with half a word, an hour at rest, 1 MB.
- [ ] **Step 3:** What is left of a locked note, by a search through the program's state and the vault's folder for a secret word, with each new thing open at the lock.
- [ ] **Step 4:** All numbers, against plan 1's. The package, built and looked at by a person. Pictures of every screen in both colours beside the boards.
- [ ] **Step 5:** The design's §8, §9, §11 and §12 say what is true now. `docs/README.md` too. Commit.

**Done** when the owner has worked for two weeks without the old app, and each reason that sent them back is mended or has its line in stage 3.

## What only a person can try

| What | When |
|---|---|
| Telex and VNI by the system, and one of UniKey, EVKey, OpenKey: in the note, and in find, a tag, a reminder's message, today's first word; later in the palette. VoiceOver through lists and text. **Still owed from the design's §1** | before real notes are opened |
| Planned reminders that ring: the list in Task 6a; then again with the real app | Tasks 6a and 6b, before the trial |
| Whether macOS asks for the Keychain again with each new build | before the trial |
| Sleep, a locked screen and another user with real keys, and what the Dock shows of a locked note in a minimized window | before the trial |
| Pasting from a browser, Preview, a screenshot, a chat program, a spreadsheet | Task 5b |
| Look Up with a hard press or ⌃⌘D on an English word; spelling in a text with both languages | before the trial: an English learner will miss it |
| Two Macs and a real folder in a cloud, for a day, with the lid closed in between | before the trial |
| A passphrase typed with Telex on | Task 11a |
| Two weeks of use | the end |

## The owner's decisions

| Question | Advice | If not |
|---|---|---|
| Design §12 puts Windows and Linux (stage 1½) before this stage. Begin with this one? | **Yes, both beside each other.** You work on a Mac, and the tasks up to 9a are kept whatever the others say. What their input methods can change is in `editor/`, not here | you wait, and go on in two apps |
| Do you use these of the old app each week: Quick Capture, the menu bar icon, recordings, text in pictures, Look Up? | If not, nothing. If so, **begin the trial all the same, and that one is the first task of stage 3.** For Quick Capture hide the window (⌘H) and don't close it: ⌘N is one key away | the trial waits for that task |
| Turn notifications off for the old app once Task 6b rings? | **Yes, the same day.** What it has planned rings on by itself | each reminder comes twice, or at a time you have changed |
| Today's first word needs Return before it (Ruling 8) | **Yes.** Or today's note is made by opening the Journal, and there is an empty note for each day you look at | – |
| If Task 6a says no without an Apple Developer account: get one now? | **Yes.** The design needs it before the switch anyway | the old app stays for reminders |

## After this stage

Stage 3 as in plan 1's table, without notifications on the Mac, which are done, and with Quick Capture first. Diagrams and formulas are a stage of their own after it. Notifications elsewhere, signing in to a server, connecting an agent, and a second window if anybody misses it, are added to it.
