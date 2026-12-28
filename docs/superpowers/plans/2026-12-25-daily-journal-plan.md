# Daily Journal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One page per day that shows what is due (notes and checkbox lines), the note written that day, and what got done, on the Mac and in the Windows and Linux app.

**Architecture:** The core finds every checkbox line when it indexes a note and keeps it in the index under the id Loro gave its `[`. That id names the line on every device, so a tick finds the right line or is refused. When a line was ticked comes from the note's own history. The core answers one question, `journal(day)`; the Mac draws the answer around the normal editor, the Tauri app in its sidebar. Nothing new syncs except the time a note was completed.

**Tech Stack:** Rust (Loro 1.21, SQLite, `jiff`), UniFFI, SwiftUI and AppKit (TextKit 2), Tauri 2, SolidJS, CodeMirror 6, Vitest. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-24-daily-journal-design.md` and `docs/superpowers/specs/2026-12-22-shared-rules.md` (which wins), both corrected together with this plan. Mockups, read only: `docs/design/waymark/MacJournal.dc.html`; `iPhoneNext.html`, screens 1 to 4.

**Relies on these being in `main`**, and `main` in this branch, before Task 1. If a name changed in a merge, use the merged one.

| From | Used here |
|---|---|
| `backlinks-history`, `backlinks-mac-history` | dated changes and the `peers` map, `links::{prose_lines, code_spans}`, the `links_gone` trigger pattern, the editor's `footer`, `pendingReload` |
| `templates`, `templates-mac-list` | `daily_note`, `find_daily`, `NoteMeta.template`, `Browser.make`/`show`, `Library.carets` |
| `tables-next`, `tables-mac` | `StyledEditor` with blocks, `fenceLine`, the shared cases in `app/src/test/cases/` |
| `layout-settings` | `lib/shortcuts.ts`, the panel layout in `App.tsx` |

`rename-links` and `importers` are independent of this. If they are in, their commit messages `links` and `import:…` matter to ruling 9.

**Left out:** the design's non-goals, and undoing a reminder's Done.

## Which tasks run at the same time

Tasks in one row share no file, so each can have its own worktree. Merge a row before starting the next. Task 1 commits its fixture first; 2 and 3 start from that commit.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** task lines and the index · **2** `@` on the Mac · **3** `@` in Tauri | 1: `core/src/{tasks,index,vault,note,history,links,sync,templates}.rs`, the fixture. 2: `WaymarkKit/{TaskDates,TextCommands,MarkdownStyle}.swift`, `StyledEditor.swift`, `MarkdownTextView.swift`, both themes. 3: `lib/taskDates.ts`, `MonthGrid.tsx`, `EditorPane.tsx`, `theme.css` |
| B | **4** ticking and completion | `core/src/{tasks,note,reminder,vault,sync,index}.rs` |
| C | **5** the day, the month, search | `core/src/{journal,query,index,templates}.rs` |
| D | **6** agents · **7** bridge and WaymarkKit · **8** Tauri journal | 6: `core/src/tools.rs`, `runtime/src/lib.rs`, `mcp/tests`. 7: `ffi/src/lib.rs`, `WaymarkKit/{Journal,Browser,Library,Sidebar}.swift`, one line in `Style.swift` and `LibraryView.swift`. 8: `App.tsx`, `JournalPanel.tsx`, `Sidebar.tsx`, `lib/{journal,shortcuts}.ts`, `api.ts`, `fakeVault.ts`, `src-tauri/src/{commands,lib}.rs` |
| E | **9** the Mac page | `apple/Waymark/Journal/`, `RootView`, `SidebarView`, `NoteDetailView`, `Commands`, `HelpWindow`, `StyledEditor`, `MarkdownTextView` |
| F | **10** docs and the whole check | `README.md`, `docs/architecture.md`, the design |
| later | **11**, **12** iPhone: wait for the iPhone | `apple/WaymarkPhone/` |

`vault.rs` and `index.rs` belong to one task at a time, `App.tsx` only to Task 8, `StyledEditor.swift` to 2 and then 9. After row F everything but the iPhone is ready to release.

**Another branch in `index.rs` at the same time:** `properties` and `pdf-highlights` are being planned too. Merge theirs or this first, never both unmerged; see ruling 13.

## Rulings

Decisions made without asking, each with what it costs. Task 10 adds any made during the build.

**Which line is which**

1. **A line is known by the Loro id of its `[`**, not by its text and position (the design's hash). The id is the same on every device, stays when text around it changes, and differs for two equal lines. `LoroText::get_cursor` gives it. *Cost:* a line cut and pasted is a new line, and an editor that sends its changes as one difference can hand the `[` to a similar line typed above; ruling 2 catches that.
2. **A tick needs that box and the same text as shown.** The `key` handed to the apps and agents holds both: `<counter>@<peer>:<first 8 of the text's SHA-256>`. If either doesn't fit, nothing is changed, the person sees "This task changed. Open the note to tick it." with an Open Note button, and the list is drawn again with the line as it is now. There is no search by text alone: it could tick a twin. *Cost:* a line someone reworded a second ago needs a second click.
3. **The tick is an edit of the one character in the box**, through the same path as typing, after every window's typing was sent to the core. An editor that shows the note takes it as one undoable change, or later if the person is typing (`pendingReload` on the Mac, the version token and `RELOAD_EVENT` in Tauri). A line already in the wanted state is a quiet success.
4. **Two devices that tick the same line before they sync make `[xx]`,** because Loro keeps both characters. The journal makes that likely, so the core mends it when it merges: in a box with several marks that were written without knowing of each other it keeps the one written last (by the time of its change), and deletes the others that one didn't know of. Every device picks the same one, so they agree. Not the first `x`: when files arrive one by one, two devices can each keep a mark that the other deletes or has replaced, and the box ends empty. What replaces a mark is always later than it, so the last one is never deleted. A `[xx]` someone typed is left alone. *Cost:* one small extra change per clash; a tick against an untick gives what was done last, not always `[x]`; and a device whose clock is ahead wins a clash.

**When something was done**

5. **The time of a tick is the time of the change that wrote the `x`.** It counts if that change is dated (its peer is in `peers`) and isn't a restore or an import, and if the `x` didn't come together with its brackets. So pasted, imported and templated lines never fill Done today. *Cost:* a line typed as `- [x] did it` isn't sure to count, and a ticked line cut and pasted loses its day.
6. **A tick by a Waymark without dates (0.1.0) gets the time this index first saw it**: the row was undone, now it is done. The first fill of the index sets no such times, so an update never floods Done today with old ticks. *Cost:* those times are lost when the index is rebuilt, and can differ between devices.
7. **Notes: `completed_at`, a time and not a day**, written when the status becomes Completed by a person or an agent, not by an import or a template. Notes completed by an older Waymark follow ruling 6. A reminder's Done keeps its time as the value in `reminder_done`; older versions read only the keys.
8. **Times are stored, days are worked out when asked**, in the zone the device is in. *Cost:* after a flight, a tick made late in the evening can be listed under the day before or after.
9. **"Edited" means the text changed that day**, by a person or an agent. Imports, link updates after a rename, titles, tags and recognised text don't count; nor do locked notes and the day's own daily note. The index keeps the quarter-hours each note was edited in, which fits every time zone. *Cost:* one small row per note and quarter-hour of writing.
10. **A recording belongs to the day its `![…](wm-audio://…)` came into the note**, by the same rule as a tick. Its length is the end of the last transcribed word; without a transcript the Mac asks the file and Tauri shows none.

**What is a task**

11. Items with `-`, `*`, `+`, `1.` or `1)`, at any indent, with `[ ]`, `[x]` or `[X]`, a space and some text. Not in a fenced block, not in a quote, not in a template or the Trash. The Mac and iPhone editors draw a box for numbered items too, which they don't today. *Cost:* a task inside a quote still has a box in the editor but isn't in the journal.
12. **The date is the first `@YYYY-MM-DD` that is a real day**, with a space or the line's start before it, and a space, the end or one of `.,;:!?)` after it, outside `` `code` ``. A daily note is an untrashed note whose title, without outer spaces, is exactly such a date; that is `find_daily`'s rule. Change the title and it stops being one: its undated lines lose their day, its text isn't touched, and changing it back restores all of it.

**The index**

13. **Its version is 6.** `main` has 3, `backlinks-history` 4, `templates` and what builds on it 5. The rule is one more than whatever `main` has when this merges. Two branches that both say 6 merge without a conflict and leave some vaults with half the tables, so a test pins the number together with a hash of the schema: then the second branch does conflict.
14. **The first open after the update rebuilds the index**, as every new version of it does: each note is read once. The aim is at most a quarter more time than the rebuild takes without tasks. *Cost:* that one start is slow on a big vault; measured in Task 1.
15. **A save rewrites the task rows of that note only**, in the transaction that already rewrites its search row. A note without `[` costs one search for a character.

**What the page shows**

16. **A note has one row on a page.** On its due day it shows for its due date, on its reminder's day for the reminder; on today's page a note due today stands under Today for its due date, also when an earlier reminder is still open: an ignored reminder doesn't make a note late. One not due today is placed there by the earlier of the two. *Why:* with one row in all, for the earlier of the two, an open note was missing on the very day it is due, and after a flight west a note due on the 25th was only on the 24th. A reminder due earlier today is under Today, not Overdue: the page goes by days, the Reminders list by the clock. A repeating reminder shows its due or next time. On past days a one-time reminder shows on its day, a repeating one only where it was marked Done. A snoozed reminder stands on the day it was snoozed to: before it rings, after it has rung and once it is Done. *Why:* it rang then, and at its first time the note would jump to Overdue the moment it rings. *Cost:* only the last snooze is kept, so an earlier Done of a repeating one is back on its own day once the next is snoozed. A note with a due date is done only when it is Completed: its reminder's Done alone puts it nowhere under Done, so a tick taken back leaves nothing there. The calendar's dots follow the same rule. *Cost:* one note can stand on two days' pages, and give each a dot; a reminder marked Done in Reminders doesn't show in the journal while the note's due date is open.
17. **Ticking a note with a due date sets Completed and marks a due reminder Done;** without one it marks the reminder Done (the design). Unticking gives back the status it had, as long as the window is open, else Active. A reminder marked Done stays done: its box can't be cleared. *Cost:* as in the Reminders list today.
18. **Lines in a Completed or Dropped note are neither due nor overdue**, and don't colour the calendar: the note is finished. `task:open` still finds them.
19. **What was ticked today stays in Due today, struck through**, until the next day; that is also where a mistake is undone. The count is of open rows without the folded Older ones.
20. Overdue is only on today's page. Any other day shows what was due that day and how it stands now. "Start today's note" is only on today; another day without a note says so.
21. **Red in the calendar is for past days only.** Today and later days with open tasks have a plain dot.
22. A menu entry on a line: Move to Tomorrow and Pick a Date… write the first `@date` anew or add one at the end; the whole word with the space before it is replaced, so two devices moving one line leave two whole dates, of which the first counts. Remove Date shows only for a line with its own date. A row that is there only for its reminder gets the Reminders list's menu instead.

**Today**

23. **The page follows today or stays on a day you chose.** At midnight, on waking, on a new time zone and when the app comes to the front it asks the core again what today is. If that moved, the page moves too. On the Mac, where the page holds the editor, it stays, without the Today chip, while an input method is composing or you typed in the last five minutes, and moves at the next of these moments. So a Mac left open overnight shows the new day, and nothing typed at 00:01 lands in another note. In Tauri only the panel moves; the note stays in its pane.
24. **Two daily notes for one day** (two devices, before they synced): nothing is merged or renamed. The newest is shown, as everywhere; the others are listed as "Also titled 2026-12-25", and a click opens one. The one on the Mac's page stays there until you leave the page or the day, so a newer one arriving doesn't take the text from under you. Lines of both count.

**Who sees what** (shared rules §4)

25. Personal notes show as in All Notes. A locked note shows as a row when it has a due date or reminder, as in Reminders; its lines, edits and recordings never do, also while unlocked, and locking wipes its lines from the index file. A locked daily note shows the usual locked placeholder in its place. Templates and the Trash show nothing. Agents get lines through two tools, never those of hidden notes.
26. In the Tauri app a tick from the journal doesn't accept an agent's edits in that note: nobody looked at them.

**The apps**

27. On the Mac the Journal has no notes list. SwiftUI can't hide only the middle column, so `MainView` switches to two columns. *Cost:* no search field on this page.
28. **Tauri: the Journal is a sidebar list** (the design), and the day's note opens in a pane like any other. Ctrl+0 opens it. Ctrl+[ and Ctrl+] are taken there by the tabs, so days have buttons.

## With an older Waymark on another device

- It shows and edits the text as before: a date is plain text. Ticking works both ways; its undated ticks follow ruling 6.
- It keeps `completed_at` and the times in `reminder_done` without reading them. When it locks a note it copies only the fields it knows, so a note locked there and unlocked by a newer Waymark loses its completion time, and nothing else.
- It can show `[xx]` until a newer Waymark syncs.
- An older build that writes to the same index file (`waymark-mcp`) empties that note's rows through the trigger and leaves `day` empty; the next open reads the note again.
- The iPhone app reads the same core. It rebuilds its index once and ticks count from there too, before it has a Journal.

## Global Constraints

- Floors: macOS 15, iOS 18. Offsets that cross into Swift or TypeScript are UTF-16. `vault.lock` keeps one writer.
- Every app reads `app/src/test/cases/task-lines.json` in its tests: the journal, the chips and the tickable boxes agree on what a task and its date are.
- The core never writes to a note because it was shown, indexed or listed.
- Speed: `journal(day)` under 50 ms and one save in a note of 1,000 task lines under 10 ms, release build, 10,000 notes. Typing doesn't wait for the page: it reloads with the list, 400 ms after the last change.
- Colours and sizes from the mockup: red for Overdue, amber for Today, green tick, round box 16 px for a note, square (radius 4) for a line; red and amber always come with a word.
- Exact copy (the boards call 25 December 2026 a Thursday; it is a Friday, and tests use the real days):
  - "Journal", "Today", "Previous Day", "Next Day", "Show Calendar", "Hide Calendar".
  - "Due today" ("Due" on other days), "Overdue", "Today", "Older (N)", "N to do" until something was done that day, then "N left"; "Nothing due today." and "Nothing was due."
  - Chips: "due Wed 23 Dec", "from yesterday", "from Wed 23 Dec" (for a line), "⏰ 20:00" (the clock is an icon). Where: "line in Client work › Logo", "line in today's note", "line in “Thu 24 Dec”", "Client work", "Inbox".
  - "Today's note" ("Note"), "Start today's note", "No note for this day.", "Also titled 2026-12-25".
  - "Done today" ("Done"), "4 tasks · 1 note finished", "Quote v2 moved to Completed", "5 notes edited · 2 new" with "Logo brief, Quote v2, Plan, +2 more", "Standup, 14 min" with "with transcript"; "Nothing yet. Ticked tasks, finished notes and recordings from today show up here." and "Nothing was ticked, finished or recorded."
  - "This task changed. Open the note to tick it.", "Open Note".
  - Menu: "Open", "Move to Tomorrow", "Pick a Date…", "Remove Date". `@`: "Today", "Tomorrow", "Next Monday", "Pick a date…".
  - "A dot means that day has a note, a task or a recording. Red: something was left undone."
  - Parts that are zero are left out; one is singular ("1 task", "1 note edited").
- Dates and the first day of the week follow the device's language and region.
- Tests use temporary vaults, `set_now_for_tests` and `set_time_zone`, never the person's vault, the keychain, the network, the camera or the microphone. The Mac app is never started under `app.waymark.mac` for a check: use a copy with another bundle id and its own data folder.
- After adding Swift files run `xcodegen --spec apple/project.yml --quiet`. `apple/scripts/build-core.sh` regenerates `waymark_core_ffi.swift`: commit it with the FFI change.
- `docs/design/` is read only.
- Before each commit, "the checks" for what was touched: Rust `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`; Mac `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit`, and `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`; iPhone, only that it still builds: `apple/scripts/build-core.sh --ios && xcodebuild -project apple/Waymark.xcodeproj -scheme WaymarkPhone -destination 'generic/platform=iOS Simulator' build -quiet`; Tauri `cd app && pnpm test && pnpm build`.
- Commit trailers on every commit:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **A tick on a list that is out of date:** a twin line, a line moved or reworded by an agent or another device, a note locked or trashed since, unsent typing in the same line. The right line or none, and no letter lost. Tasks 4, 7, 8.
2. **The same line ticked, unticked or moved on two devices offline.** One box, one mark, and both devices agree. Task 4.
3. **Midnight, a Mac that slept, a flight, a daily note renamed or doubled while it is on screen.** Tasks 5, 7.
4. **`@` where it means something else:** `a@b.com`, `@Component` in code, `[[Note @`, a Vietnamese word being composed, and undo right after a word turned into a date. Tasks 2, 3.
5. **The index:** the first open of a big vault, an older `waymark-mcp` writing to it, a note locked elsewhere whose lines must leave the file. Task 1.

---

### Task 1: Task lines and the index

**Files:**
- Create: `crates/core/src/tasks.rs`, `crates/core/tests/tasks.rs`, `app/src/test/cases/task-lines.json`
- Modify: `crates/core/src/lib.rs` (the module), `links.rs` (`prose_lines`), `history.rs` (`origin`, `written_at`, `edit_times`, beside `changes`; `restore_version`), `index.rs`, `vault.rs` (`index_note`, `index_files`, the edit functions, `index_locked`), `sync.rs` (after an import), `templates.rs` (`find_daily`)
- Test: also `crates/core/src/index.rs` (`#[cfg(test)]`), `tests/lock.rs`; the calls of `Index::upsert` in `tests/links.rs` and `tests/search.rs`

**Interfaces:**
- Produces:
  ```rust
  // tasks.rs. Byte ranges in the body.
  pub(crate) struct Line { pub box_at: usize /* its `[` */, pub mark: Range<usize>, pub text: Range<usize>, pub date: Option<Range<usize>> /* the word `@2026-12-26` */ }
  pub(crate) fn task_lines(body: &str) -> Vec<Line>;

  #[derive(Default)]
  pub(crate) struct Found { pub tasks: Vec<TaskRow>, pub recordings: Vec<RecordingRow>, pub now: i64 }
  pub(crate) struct TaskRow { pub at: u32 /* UTF-16 */, pub id: String, pub text: String, pub done: bool, pub own_date: Option<String>, pub done_at: Option<i64> }

  impl NoteDoc {
      /// Which character this is, by its place (code points).
      fn origin(&self, at: usize) -> Option<ID>;
      /// When it came into the text (ms): `None` if undated, restored or imported.
      fn written_at(&self, id: ID) -> Option<i64>;
      pub(crate) fn found(&self, body: &str, now: i64) -> Found;
      pub(crate) fn edit_times(&self) -> Result<Vec<i64>>;   // quarter-hours, from dated body changes
  }
  ```
  - `Index::upsert` takes `found: &Found` as its last argument. `Index::add_edits(&self, id: &str, at: &[i64])`.
- The index, version 6:
  ```sql
  -- notes gains:
  day TEXT,             -- the date its title is, '' for none; NULL in a row an older build wrote
  completed_at INTEGER
  tasks(note_id, at, box, text, done, date, own_date, done_at)   -- on note_id; on date and on done_at where not NULL
  recordings(note_id, hash, name, at, length_ms, transcript)     -- on note_id, on at
  edits(note_id, at, PRIMARY KEY(note_id, at)) WITHOUT ROWID     -- on at
  CREATE TRIGGER tasks_gone AFTER DELETE ON notes BEGIN DELETE FROM tasks WHERE note_id = old.id; DELETE FROM recordings WHERE note_id = old.id; END;
  ```
  `tasks.date` is the line's own date, else `day`, else `NULL`; `own_date` is 1 for the first.

The fixture is a list of `{ "name", "body", "tasks": [{ "text", "done", "date" }] }`, `text` with its date. Its cases:
- the bullets `-`, `*`, `+`, `1.`, `1)`; two indents and a tab; `[X]`; not `-[ ]`, `- []`, `- [ ]x`, `- [y] a`, `- [ ]` alone;
- a quote; a fence of backticks and of `~`, an unclosed one, a task between and after fences; `` ```npm i``` installs it `` before a task, and a fence whose closing line has a word after it;
- dates: in the middle, at the end, with `.` after it, `(@2026-12-26)` (no), two dates, `@2026-02-30` and `@2026-1-2` (no), `me@2026-12-26` (no), in `` `code` `` (no), `@2026-12-26-beta` (no);
- `mail a@b.com`, an emoji before the box's line, `\r\n` line ends, Vietnamese text in both Unicode forms.

- [ ] **Step 1: Commit the fixture** `test: the shared cases for task lines`.
- [ ] **Step 2: Write the failing tests.**
  - `tasks.rs`: `the_shared_cases`; `a_box_keeps_its_id`: the ids of two equal lines differ, stay the same after typing before, between and after them and after a tick, and are the same in a second document that imported the first. This pins what `get_cursor` returns: if Loro behaves otherwise, stop and say so.
  - `tests/tasks.rs`, reading the table with `rusqlite`:
    - `a_tick_has_the_time_of_its_change`: with the test clock; still that time after an edit elsewhere in the line, a reopen and a sync to a second vault; none after unticking, and the new one after ticking again;
    - `lines_that_came_ticked_have_no_time`: typed whole, pasted, made with `create_complete_note`, restored from history;
    - `an_old_waymarks_tick_gets_the_time_it_was_seen`: a bare `LoroDoc` as `old_waymark` in `history.rs`; the second index write keeps the first time; a new index has none;
    - `a_daily_note_gives_its_lines_its_day`: own date first; retitling moves them; a trashed note and a template have no rows;
    - `edits_are_kept_by_the_quarter_hour`: typing, an agent's edit and a synced one count; a title, a tag, `import:` and a change named `links` don't; a rebuilt index has the same rows.
  - `index.rs`: `a_row_an_older_build_wrote_is_read_again` for `day`; `the_schema_has_this_version`: `(VERSION, first 8 of SCHEMA's SHA-256)` equals a pinned pair, with a comment that says to raise the version.
  - `tests/lock.rs`: `locking_removes_the_lines_from_the_index_file`: the task's words aren't in the file's bytes, also when the lock came by sync.
  - `tests/tasks.rs`: `a_save_in_a_long_checklist_is_quick` (1,000 lines, under 200 ms in a debug build) and, `#[ignore]`d, `filling_the_index_of_a_big_vault`: 10,000 note files, 2,000 of them with ten tasks and 500 with 200 changes; prints the time of `Vault::open` on an empty index.
- [ ] **Step 3:** Run `cargo test -p waymark-core tasks` and `cargo test -p waymark-core --test tasks --test lock`. Expected: FAIL.
- [ ] **Step 4: Implement.**
  - `prose_lines` learns the two rules `fenceLine` in Swift has: a backtick fence can't have a backtick after it, and a closing line holds nothing else. Without this a line such as `` ```npm i``` installs it `` hides every task below it. Links get the fix too.
  - `task_lines` returns at once for a body without `[`.
  - `found` walks the lines once and counts code points and UTF-16 as it goes. An `x` counts as having come with its brackets when its id follows the `[`'s or comes right before the `]`'s, in the same peer.
  - `upsert` reads the note's old `(box, text, done, done_at)` before it deletes them, for ruling 6. `completed_at` stays `NULL` until Task 4; it is here because the version covers both.
  - `touch` doesn't write `edits`; `apply_edit_as`, `apply_edit_at` and `restore_version` add the current quarter-hour, `index_files` and a sync import add `edit_times`. `index_locked` and `remove` delete them.
  - `ids()` reads `dirty` and `day IS NULL`, which replaces `template IS NULL`. `upgrade()` drops the three tables. `find_daily` reads `day`.
- [ ] **Step 5:** Run the Rust checks. Then `cargo test --release -p waymark-core --test tasks filling -- --ignored --nocapture` here and on the commit before with the same generated vault. Put both times in the commit message; if the new one is over a quarter longer, stop and say so.
- [ ] **Step 6: Commit** `feat(core): the index knows every task line`.

### Task 2: `@` dates in the Mac editor

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/TaskDates.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/TaskDateTests.swift`
- Modify: `TextCommands.swift` (`taskItem`), `MarkdownStyle.swift` (`RX.task`, a style `date`), `apple/Waymark/Editor/StyledEditor.swift`, `MarkdownTextView.swift`, `Theme.swift`; `apple/WaymarkPhone/Editor/PhoneTheme.swift` (the same case, so it builds)
- Test: also `MarkdownStyleTests.swift`, `TextCommandTests.swift`

**Interfaces:**
- Consumes: the fixture.
- Produces, in `TaskDates.swift` (UTF-16):
  - `taskLines(_ text: String) -> [TaskLine]` with `text`, `done`, `date`, `dateRange`;
  - `dateRuns(_ text: String, in: NSRange) -> [StyleRun]`, applied after the Markdown runs as `placeholderRuns` is;
  - `datePrefix(_ text: String, cursor: Int) -> NSRange?`: from after `@` to the cursor, only in a task line, with a space or the box before the `@`, no space since, outside code, and `nil` when `wikiPrefix` isn't;
  - `dateChoices(_ typed: String, now: Date, calendar: Calendar) -> [DateChoice]` (`label`, `day: String?`; `nil` is "Pick a date…");
  - `dateWord(_ text: String, cursor: Int, now: Date, calendar: Calendar) -> TextCommand?`: the full word before the cursor as a date.

- [ ] **Step 1: Write the failing tests.**
  - `theSharedCases` (the file is found as `EditorBlockTests` finds `blocks.json`), and `dateRuns` covers exactly those dates.
  - `atMeansADateOnlyInATask`: `nil` for a plain line, a quote, a fence, `` `@`` in code, `a@`, `[[Plan @`, and `- [ ] ask @minh to` past the space; a range for `- [ ] @` and `1. [ ] x @to`.
  - `choices`: on Friday 25 December 2026 nothing typed gives the four: "Today, Fri 25 Dec", "Tomorrow, Sat 26 Dec", "Next Monday, Mon 28 Dec", "Pick a date…"; `to` gives Today and Tomorrow; `sat` the 26th; `fri` 1 January; `Component` and `minh` give none; `TÓM` gives Tomorrow; Monday to Sunday work whatever the week starts with; across a daylight-saving change.
  - `aFullWordBecomesADate`: `@today`, `@tomorrow`, `@fri`, `@friday`; not `@frid`, `@todayish`.
  - `numberedTasksHaveABox`: a `checkbox` run for `1. [ ] a`, and `toggleCheckbox` changes one character.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter 'TaskDate|MarkdownStyle|TextCommand'`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - The menu is the text view's own completion list, as for `[[`: `rangeForUserCompletion` asks `wikiPrefix`, then `datePrefix`; `textDidChange` opens it after a typed `@` and again after each letter while there are choices.
  - `insertCompletion` for a date writes nothing until `isFinal`, and then only for Return, Tab or a click: it replaces from the `@`. Esc or more typing leaves what was typed. "Pick a date…" shows a graphical `DatePicker` in a popover at the caret; closing it changes nothing.
  - A typed space goes in as typed; then `dateWord` is applied with `breakUndoCoalescing`, so one ⌘Z gives back `@today `. Nothing of this runs while `hasMarkedText()`, for a paste, or for text taken from elsewhere.
- [ ] **Step 4:** Run the Mac and iPhone checks.
- [ ] **Step 5: Commit** `feat(mac): dates on checkbox lines with @`.

### Task 3: `@` dates in the Tauri editor

**Files:**
- Create: `app/src/lib/taskDates.ts`, `app/src/lib/taskDates.test.ts`, `app/src/components/MonthGrid.tsx`, `app/src/components/MonthGrid.test.tsx`
- Modify: `app/src/components/EditorPane.tsx` (three extensions), `app/src/theme.css`
- Test: also `EditorPane.test.tsx`

**Interfaces:**
- Consumes: the fixture.
- Produces: `taskLines(text)`, `dateChoices(typed, now, locale?)` and `dateWord(...)` with Task 2's rules; `dateSource: CompletionSource`; `dateWords: Extension`; `dateChips: Extension` (class `cm-task-date`, a light highlight); `MonthGrid(props: { month: string; day?: string; marks?: Record<string, boolean>; onDay(day: string): void; onMonth(month: string): void })`, a grid moved through with the arrow keys.

- [ ] **Step 1: Write the failing tests.** Task 2's, in Vitest, and:
  - `EditorPane`: typing `@` in a task offers four rows and `[[` still offers notes; Enter replaces `@to` with the date and Ctrl+Z gives `@to` back; a typed space turns `@fri` into a date in its own undo step; the same input with `view.composing`, or a pasted `@fri `, changes nothing; deleting a letter and typing it again, as UniKey does, keeps the list open; with Vim on, Esc closes the list and stays in insert mode, as with `[[`.
  - `MonthGrid`: the days of December 2026 for a Monday and a Sunday start; a marked day's name says "has a note, a task or a recording" or "something was left undone"; Enter picks.
- [ ] **Step 2:** Run `cd app && pnpm test -- taskDates MonthGrid EditorPane`. Expected: FAIL.
- [ ] **Step 3: Implement.** `autocompletion({ override: [wikiSource, dateSource] })`; the second returns `null` inside an open `[[`. `dateWords` is an `EditorView.inputHandler` for a single space, with `isolateHistory`. "Pick a date…" shows `MonthGrid` in a tooltip at the caret: WebKitGTK has no dependable picker of its own.
- [ ] **Step 4:** Run the Tauri checks. **Step 5: Commit** `feat(tauri): dates on checkbox lines with @`.

### Task 4: Ticking, moving and finishing

**Files:**
- Modify: `crates/core/src/tasks.rs`, `note.rs` (`META_KEYS`, `MetaFields::{patch_meta, add_reminder_done, copy_into}`, the merge in `apply_changes_at`), `reminder.rs` (`ReminderState.done_at`), `vault.rs` (`update_meta`, `mark_reminder_done`), `sync.rs` (after `import` into a note), `index.rs` (`completed_at`, the note's or first seen, by the old row's `status`), `model.rs` (`NoteMeta.completed_at: Option<i64>`, `#[serde(default)]`)
- Test: `crates/core/tests/tasks.rs`, `tests/sync.rs`, `tests/lock.rs`, `tests/vault.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces:
  ```rust
  pub const TASK_CHANGED: &str = "This task changed. Open the note to tick it.";
  pub(crate) fn task_key(id: &str, text: &str) -> String;
  impl Vault {
      pub fn set_task(&mut self, note_id: &str, key: &str, done: bool) -> Result<NoteMeta>;
      pub fn set_task_date(&mut self, note_id: &str, key: &str, date: Option<&str>) -> Result<NoteMeta>;
      /// `before`: the status to give back when `done` is false; `None` is Active.
      /// `remind_at`: the reminder's time that the row shows. One at another time is left alone, and that is no error.
      pub fn set_note_done(&mut self, note_id: &str, done: bool, before: Option<Status>, remind_at: Option<i64>) -> Result<NoteMeta>;
  }   // set_task_as and set_task_date_as take the agent
  impl NoteDoc { pub(crate) fn mend_boxes(&mut self, now: i64) -> bool; }
  ```
  A key that fits no line is `Error::Invalid(TASK_CHANGED)`, also for a note that is trashed or a template.
  `ReminderState.done_at: BTreeMap<String, i64>`, `#[serde(default)]`.

- [ ] **Step 1: Write the failing tests.**
  - `tests/tasks.rs`:
    - `a_tick_changes_one_character`: of two equal lines the second is ticked and only its mark differs; ticking it again changes nothing, not even the version;
    - `a_line_that_moved_is_found`, `a_line_that_changed_is_refused` (reworded, deleted, moved into a fence, its note trashed): the exact message, and the body is byte for byte the same; a note locked since gives the lock's own message;
    - `a_line_typed_above_is_never_ticked_instead`: insert a similar line above through `apply_edit_at` as an editor sends it (one edit between the common start and end, so the old `[` ends up in the new line): the old key is refused;
    - `a_tick_joins_typing_that_was_under_way`: `set_task`, then an edit whose `base` is from before it: both are in the text;
    - `a_date_is_changed_added_and_removed`: in the middle, at the end, with `.` after it; a line without one gets ` @…` at its end; removing leaves no double space; `2026-13-01` is an error;
  - `tests/sync.rs`: `two_devices_tick_the_same_line`: offline, both sync: `- [x] a` on both, the time is one of the two, and the next rounds send nothing. The same for tick against untick, for three devices, and for two that move the line to different days (both bodies equal, the line has a valid date). `a_box_one_person_typed_twice_is_left_alone`.
  - `tests/vault.rs`: `completing_a_note_is_dated`: set, kept when set again, cleared by another status, none for `create_complete_note`; `an_old_waymarks_completed_gets_the_time_it_was_seen`; `done_has_a_time_and_old_entries_none`; `set_note_done` with a due date, with only a repeating reminder, and back with `before`.
  - `tests/lock.rs`: `completed_at_and_done_times_survive_a_lock_and_an_unlock`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tasks --test sync --test vault --test lock`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `set_task` reads the body now, finds the key among `task_lines`, and calls `apply_edit_as` with one `TextChange`. The date edit covers the word and the space before it.
  - `mend_boxes` looks only at task-shaped lines with two or more marks where neither mark's change has the other among what it builds on (`deps` as a version vector, as `versions` does), and commits like a text edit. It runs where a merge can have made one: after a sync import and in `apply_changes_at` when the base was older.
  - `update_meta` takes its time from `clock()`. Done pressed by a person writes the time; the entry `set_reminder` adds for a past occurrence stays `true`. `copy_into` copies values, not only keys.
- [ ] **Step 4:** Run the Rust checks. **Step 5: Commit** `feat(core): tick, move and finish tasks without touching the wrong line`.

### Task 5: The day, the month and `task:`

**Files:**
- Create: `crates/core/src/journal.rs`, `crates/core/tests/journal.rs`
- Modify: `lib.rs`, `index.rs` (the queries, `Where`), `query.rs`, `templates.rs` (`day(s) -> Option<&str>` shared with `check_stamp`)
- Test: also `tests/search.rs`

**Interfaces:**
- Consumes: Tasks 1 and 4.
- Produces (all `Serialize`, camelCase):
  ```rust
  pub struct Journal { pub date: String, pub today: bool, /** the one to show first */ pub notes: Vec<NoteSummary>,
      pub due: Vec<JournalRow>, pub done: Vec<JournalRow>, /** edited last, at most three */ pub edited: Vec<JournalNote>,
      pub edited_count: u32, pub new_count: u32, pub recordings: Vec<JournalRecording> }
  pub struct JournalRow { pub note: JournalNote, pub item: JournalItem, /** the day it is due */ pub date: Option<String>, pub done: bool, pub done_at: Option<i64> }
  pub struct JournalNote { pub id: String, pub title: String, pub notebook_id: Option<String>, /** its date if it is a daily note */ pub day: Option<String> }
  pub enum JournalItem {
      /** `text` without its date */ Line { key: String, at: u32, text: String, own_date: bool },
      /** `completes`: ticking sets Completed; else it marks the reminder Done */ Note { remind_at: Option<i64>, completes: bool },
  }
  pub struct JournalRecording { pub note: JournalNote, pub hash: String, pub name: String, pub length_ms: Option<i64>, pub transcript: bool }
  pub struct DayMark { pub date: String, pub undone: bool }
  impl Vault {
      pub fn journal(&self, date: Option<&str>) -> Result<Journal>;          // None: today, by the core's clock and zone
      pub fn journal_month(&self, month: &str) -> Result<Vec<DayMark>>;      // "2026-12"; only days with a dot
      pub(crate) fn tasks_between(&self, from: Option<&str>, to: &str, done: bool) -> Result<Vec<JournalRow>>;
  }
  ```
  `due` is sorted by date, then reminder time, then note and place; `done` by `done_at`.
  A note's row carries `remind_at` whenever the note has a reminder, also when it is shown for its due date, and the apps pass it on to `set_note_done`: without it the reminder of a completed note stays due.

- [ ] **Step 1: Write the failing tests** in `tests/journal.rs`, the clock at 25 December 2026, 08:12 in Berlin:
  - `the_mockups_morning_and_evening`: the board's notes and lines give its rows, chips' dates and counts, before and after ticking;
  - `overdue_only_today`; `a_ticked_overdue_line_stays_until_tomorrow`; `another_day_shows_how_it_stands_now`;
  - `one_row_for_a_note`: due and reminder on the same and on different days; a reminder at 07:00 today isn't overdue; a daily one missed three times has one row; an open note is on the page of its due day and on that of its reminder; Completed and Dropped, and lines inside them, aren't due;
  - `days_follow_the_zone`: a tick at 23:30 in Hanoi is on the 25th there and the 25th at 17:30 in Berlin, one at 02:00 in Hanoi on the 24th in Berlin; a day of 23 and of 25 hours; `journal(None)` after the clock passes midnight and after `set_time_zone`;
  - `two_notes_for_one_day`: made on two vaults before syncing: the same one first on both, both in `notes`, the lines of both in `due`;
  - `hidden_things_stay_hidden`: locked (a row for its due date, nothing else, and with the key held too), Personal (shown), template, Trash;
  - `edited_new_and_recordings`: the counts, the three titles, the day's own note left out, a transcript's length;
  - `the_months_dots`: each kind; red only for a past day with something open; an empty month; `2026-13` is an error;
  - `a_big_vault_answers_quickly`: 10,000 rows and 20,000 tasks through `Index::upsert`, both calls under 1 s in a debug build.
  - `tests/search.rs`: `task_filters`: `task:open`, `task:today`, `task:overdue`, with a word beside them; an unknown value is dropped as for `due:`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test journal --test search`. Expected: FAIL.
- [ ] **Step 3: Implement.** A day is the half-open range between two `start_of_day` in `jiff`, never 24 hours. Reminder rows are read and parsed as `reminding()` does. `// ponytail: every open line since ever comes back and the app folds the old ones; page them if someone has thousands`.
- [ ] **Step 4:** Run the Rust checks. **Step 5: Commit** `feat(core): one day's journal, the month's dots and task: in search`.

### Task 6: Agents

**Files:**
- Modify: `crates/core/src/tools.rs`, `crates/runtime/src/lib.rs` (`READ_ONLY_TOOLS` gains `list_tasks`)
- Test: `crates/core/tests/tools.rs`, `crates/mcp/tests/stdio.rs` (the number of tools goes up by two)

**Interfaces:**
- Consumes: `tasks_between`, `set_task_as`, `set_task_date_as`, `mark_agent`.
- Produces:
  - `list_tasks { date?, from?, to?, include_done? }`: checkbox lines, one each: `- [ ] Call Minh @2026-12-26 (Client work/Logo, id: <note>, key: <key>)`. Without days: everything open up to today. At most 200, then "… and 14 more. Ask for fewer days."; "No tasks." The description points to `search_notes due:today` for notes;
  - `set_task { id, key, done?, date? }`, `date: null` removes it; one of the two is needed. A key that no longer fits: "This task changed. Call list_tasks again.";
  - the description of `search_notes` gains `task:open|today|overdue`.

- [ ] **Step 1: Write the failing tests:** a line is ticked, marked as the agent's, shown in the review and put back by Undo; a stale key changes nothing and marks nothing; lines of Personal notes (with the setting off and on), locked ones, templates and the Trash; a title with a line break doesn't make a second row; 201 lines.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tools`. Expected: FAIL.
- [ ] **Step 3: Implement.** `id` is the argument the hidden-note check in `call_as` reads, so a hidden note answers like a missing one. Add `set_task` to the tools whose version is kept before the change.
- [ ] **Step 4:** Run the Rust checks. **Step 5: Commit** `feat(core): agents list and tick tasks`.

### Task 7: The bridge and the page's state

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Journal.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/JournalTests.swift`
- Modify: `crates/ffi/src/lib.rs`, `waymark_core_ffi.swift` (generated), `Sidebar.swift` (`.journal`, which `matches` nothing), `Browser.swift`, `Library.swift`; a title for `.journal` in `apple/Waymark/Style.swift` and `apple/WaymarkPhone/LibraryView.swift`, so both build
- Test: also `crates/ffi/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 4 and 5.
- Produces: on `Session` the five calls and the records above; on `Browser` `let journal: JournalModel`, and `openNotebooks: Set<String>` (which notebooks are unfolded);
  ```swift
  @Observable @MainActor public final class JournalModel {
      public private(set) var page: Journal?
      public private(set) var marks: [String: Bool]          // day: something undone
      public private(set) var notice: Notice?                // the refusal, and its note
      public var month: String
      public func open() async                               // ⌘0: the page, or back to today
      public func go(to day: String) async
      public func step(_ days: Int) async
      public func tick(_ row: JournalRow) async
      public func move(_ row: JournalRow, to day: String?) async
      public func startNote() async
      public func open(_ row: JournalRow) async              // the note, with the caret at the line
  }
  public func groups(_ due: [JournalRow], today: String) -> (older: [JournalRow], overdue: [JournalRow], today: [JournalRow])
  // and the labels: header, chip, place, counts, done line
  ```

- [ ] **Step 1: Write the failing tests** (`JournalTests.swift`, with a real session on a temporary folder):
  - `ticking_sends_typing_first`: letters typed in a second window's editor of the same note are in the text with the tick, and that window is offered the reload;
  - `a_refused_tick_says_so`: `notice` has the exact text and the note; the page is loaded again; the next action clears it;
  - `unticking_gives_the_status_back`; `a_reminder_done_cannot_be_cleared`;
  - `the_page_follows_today`: when today changes, `refresh()` moves the page; not within five minutes of typing, nor on a chosen day; it moves at a later refresh; the typed letters are in yesterday's note;
  - `the_note_on_screen_stays`: a newer note with the same title arrives, or the shown one is renamed: it stays until `step` and back;
  - `leaving_and_opening`: New Note and `show` leave the Journal; `open(row)` puts a caret at the line;
  - `labels`: every form in Global Constraints, in English and German, singular and zero, `Older` from the 15th day;
  - `session.rs`: `the_journal_crosses_the_bridge`, with the refusal's text as it reaches Swift.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi` and `swift test --package-path apple/WaymarkKit --filter Journal`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - The page loads when the Journal is chosen and after `Library.refresh()`, which already runs at midnight (`scheduleWake`), on waking, on a new zone and after every change; add the app coming to the front.
  - Tests change today with `setTimeZone`: Pacific/Niue and Pacific/Kiritimati are 25 hours apart, so never on the same day. The clock for the five minutes is a parameter of `JournalModel`.
  - `tick`: `library.drain()`, the core's call, `noteReplaced(id)`, `refresh()`.
  - The day's note is the browser's selected note, so the editor, history, lock, agent bar and links work on it as they are.
- [ ] **Step 4:** Run the Rust, Mac and iPhone checks.
- [ ] **Step 5: Commit** `feat(kit): the journal's page and what its rows do`.

### Task 8: The Tauri journal

**Files:**
- Create: `app/src/components/JournalPanel.tsx`, `JournalPanel.test.tsx`, `app/src/lib/journal.ts` (groups and labels), `journal.test.ts`
- Modify: `app/src-tauri/src/{commands,lib}.rs`, `app/src/api.ts`, `app/src/test/fakeVault.ts`, `Sidebar.tsx` (the mode `journal`), `App.tsx` (rail button first, palette entry "Journal"), `lib/shortcuts.ts` (`journal`, `Mod-0`)
- Test: also `app/src-tauri/tests/ipc.rs`, `App.test.tsx`, `shortcuts.test.ts`

**Interfaces:**
- Consumes: Tasks 3 (`MonthGrid`), 4, 5; `saves`, `RELOAD_EVENT`, `GOTO_EVENT`, `openToday`.
- Produces: `api.journal(date | null)`, `api.journalMonth(month)`, `api.setTask(id, key, done)`, `api.setTaskDate(id, key, date | null)`, `api.setNoteDone(id, done, before | null, remindAt | null)`; commands of the same names.

The panel, from the top: ‹ Today › with the day's name; `MonthGrid`; Due; the day's note as a row that opens it, or "Start today's note"; Done.

- [ ] **Step 1: Write the failing tests.**
  - `journal.test.ts`: Task 7's labels and groups.
  - `JournalPanel.test.tsx`: the mockup's morning and evening; boxes are checkboxes whose names hold the text and the place; the row menu (a native `<select>`, as Snooze is) has only the entries that apply; the refusal is a `role="alert"` with Open Note; "Older (N)" unfolds.
  - `App.test.tsx`: `a tick sends typing first` (`apply_edit` before `set_task`, then the open pane reloads and keeps its cursor); clicking a line opens its note at the line, also when that note is open already; Ctrl+0 opens the Journal, and again goes to today; after `waymark://synced` and the reminders' day change the panel loads again and follows today, while the pane keeps its note; a tick leaves the agent's mark.
  - `ipc.rs`: the five commands, and that `set_task` doesn't call `accept`.
- [ ] **Step 2:** Run `cd app && pnpm test -- journal JournalPanel App shortcuts` and `cargo test -p waymark-app`. Expected: FAIL.
- [ ] **Step 3: Implement.** For a click on a line: a pane that already shows the note gets `GOTO_EVENT` with the line counted from its text; otherwise `start` carries the offset. The panel loads with `revision`, like `LinksSection`.
- [ ] **Step 4:** Run the Rust and Tauri checks. **Step 5: Commit** `feat(tauri): the journal`.

### Task 9: The Mac page

**Files:**
- Create: `apple/Waymark/Journal/JournalPage.swift` (page, header, Due card, Done section), `apple/Waymark/Journal/JournalCalendar.swift`
- Modify: `RootView.swift`, `SidebarView.swift` (the row "Journal" with a sun, first; unfolded notebooks from `Browser`), `NoteDetailView.swift`, `Commands.swift`, `HelpWindow.swift` (the shortcuts and `@`), `Editor/StyledEditor.swift`, `Editor/MarkdownTextView.swift` (`header`)
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/JournalTests.swift` for anything with logic; the rest by hand

**Interfaces:**
- Consumes: Tasks 2 and 7.
- Produces: `MarkdownTextView.header: NSView?`: like `footer`, above the text, scrolling with it. `textContainerOrigin.y` becomes 8 plus its height.

- [ ] **Step 1: Write the failing test** `sidebar_keeps_its_open_notebooks`: `openNotebooks` survives choosing the Journal and coming back, and drops deleted ones.
- [ ] **Step 2: Implement.**
  - `MainView`: with `.journal` selected a two-column `NavigationSplitView`, else the three it has. Both take the sheets and `onChange`s from one modifier.
  - `NoteDetailView.detail`: for the Journal, `JournalPage`. With a note, the page is its `StyledEditor` with the day, the Due card and the agent bar as `header`, and Done today above the backlinks in `footer`; without one, a `ScrollView` with the same parts and the button. A locked note's placeholder takes the text's place, and Due and Done stay.
  - A click, a key or an edit command in the header or footer never reaches the text (`ImageFocusView`, as the backlinks). When the header's height changes while the caret is in the text, the text stays where it is on screen.
  - View menu: Journal ⌘0, Previous Day ⌘[, Next Day ⌘], Show Calendar. The last three only on the Journal.
  - The calendar is 232 pt wide on the right, on by default and remembered per window; a recording or image panel replaces it while open.
  - Rows are buttons: Space ticks, Return opens, the menu is also in the accessibility actions; the header's clock is a `TimelineView`.
- [ ] **Step 3:** Run the Mac checks.
- [ ] **Step 4: Check by hand** in a copy with its own bundle id and data folder, light and dark: the board's three states; 200 due rows; a long note with an image and a table under the header; Find in the note; the caret at the top line with the arrow key up; VoiceOver order.
- [ ] **Step 5: Commit** `feat(mac): the journal`.

### Task 10: Docs and the whole check

**Files:** `README.md` (a section after "Templates and Today's Note", the agents' line, `task:`), `docs/architecture.md` (`tasks.rs`, `journal.rs`), the design (Status, and "Calls made while planning" from the Rulings above and any made during the build)

- [ ] **Step 1: README:** the page, `@` dates, what counts as done, the shortcuts in each app. Known limits: rulings 5, 6, 8 and 17; checkboxes in the daily template come back under Overdue for every day they weren't ticked; update every device and `waymark-mcp`.
- [ ] **Step 2: Run every check** in Global Constraints. In a release build and the 10,000-note vault of Task 1, note the time of `journal(None)`, `journal_month` and one save in a checklist of 1,000 lines, against the limits there.
- [ ] **Step 3: Commit** `docs: the daily journal`.

---

### Task 11: `@` dates on the iPhone (waits for the iPhone)

**Files:** `apple/WaymarkPhone/Editor/PhoneEditor.swift`, `PhoneTheme.swift` (the chip's look)

- [ ] Reuse `TaskDates.swift`. Where the iPhone shows `[[` suggestions, show the date choices; "Pick a date…" opens a sheet with a graphical `DatePicker`. Nothing runs while `markedTextRange` isn't `nil`. Tests as in Task 2 with the phone's text view. Commit `feat(ios): dates on checkbox lines with @`.

### Task 12: The Journal on the iPhone (waits for the iPhone)

**Files:** Create `apple/WaymarkPhone/JournalView.swift`; modify `LibraryView.swift` (the row "Journal", first), `SyncDriver.swift` if waking needs it. Test: `apple/WaymarkPhoneUITests/`.

- [ ] Boards 1 to 4 over `JournalModel`: a list with Due, the note, Done; swipe a row right for Done and left for Tomorrow (each also in its menu and as an accessibility action); swipe the date, not the page, for another day, as the page's edge is Back; a tap on the date opens the month in a sheet. The note opens in the normal editor. Tests: tick, refusal, midnight, a locked day's note. Commit `feat(ios): the journal`.

## What only a person can check

**Mac:** typing `@to`, `@mai` and `@tomorrow` with the system's Vietnamese Telex and with one that types over (OpenKey, EVKey), choosing by arrow keys and mouse; the Mac asleep over midnight with the Journal open; changing the time zone; whether the page scrolls smoothly with a long Due card; VoiceOver.

**Windows, Linux (real windows):** `@` with UniKey and with IBus or Fcitx (Bamboo); Ctrl+0 on a German and a French keyboard, and that the web view doesn't take it for zoom; the date grid at the caret near the window's edge; the panel at 900×600; a laptop asleep over midnight.

**Between devices:** a line ticked on two devices offline, then synced, also with 0.1.0 on one of them.
