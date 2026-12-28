# Daily journal: design

Status: approved 2026-12-24 (the mockup board "Daily journal" in the Waymark mockup canvas)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.

## Why

The user replaces Apple Notes with Waymark and wants Inkdrop's "notes plus planning". They use the journal twice a day: in the morning to see what has to be done today, in the evening to look back at what got done. Heptabase's journal is the reference.

## Goals

- One page per day: what is due, what you write that day, what got done.
- Tasks are both kinds: notes with a due date or reminder (built), and checkbox lines `- [ ]` inside any note.
- Undone tasks from earlier days show under Overdue today. They stay where they were written; nothing is copied or moved.

Non-goals: a calendar of events, time blocking, carrying tasks forward into today's note, recurring checkbox lines, per-line reminders (a later design).

Anti-goals: the journal must never duplicate a task, and ticking a line from the journal must never lose text in the note it lives in, also when another device edited that note.

## Approaches

- (a) Count only notes with a due date or reminder as tasks. Small, reuses reminders, but misses checklists, which is how Apple Notes users write tasks.
- (b) **Chosen (the user said both):** notes and checkbox lines. A line gets a date with `@YYYY-MM-DD`.
- Overdue handling: (A) **chosen**: undone tasks show under Overdue today and stay in their note. (B) copy them into today's note each morning: rejected, makes two copies of one task.

## Design

### Dates on checkbox lines

- A task line is a Markdown task item: `- [ ] text`, `* [ ]`, `1. [ ]`, at any indent. `[x]`/`[X]` is done.
- A date in the line: `@YYYY-MM-DD` as a separate word anywhere in the line (`- [ ] Call Minh @2026-12-26`). Only the first one counts. Plain text, so it reads the same in the Tauri app, the export folder, Obsidian and in exported files.
- Typing `@` inside a task line opens a small menu: Today, Tomorrow, Next Monday, Pick a date…; `@today`, `@tomorrow` and weekday names (`@fri`) typed in full turn into the date when you type a space. The date shows as a blue chip in the styled editor (Mac, iPhone); the Tauri editor shows the text with a light highlight.
- A task line without a date has no day, except inside a daily note (below): there it belongs to that note's day.

### Today's Note and daily notes

- Today's Note is the one from the templates design: a note titled `YYYY-MM-DD`, created from the daily template (or blank) in the Inbox, or in Personal when that template is Personal. It is built.
- A daily note is any untrashed note whose title is exactly a `YYYY-MM-DD` date. If several share a date, the newest is shown and the others are listed under it as "Also titled 2026-12-25".

### The Journal view

A new Library item "Journal" (sidebar, above All Notes; ⌘0 on the Mac, the first row of the Library on iPhone, which has no tabs). It shows one day at a time:

1. **Header:** "Thursday, 25 December" in the device language, a Today chip, and on the Mac ‹ Today › buttons (⌘[ / ⌘] for the previous/next day; ⌘0 while on the Journal jumps to today). iPhone: swipe left/right between days, Today button in the toolbar.
2. **Due today** (only for today; past days show what was due that day and whether it was done):
   - *Overdue*: notes whose due date or reminder is before today and not Completed/Dropped/Done, and undone task lines whose date (or daily note day) is before today. Items older than 14 days fold under "Older (N)".
   - *Today*: notes due today, reminders set for today (with time), task lines dated today or in today's daily note.
   - A note with a due date and a reminder has one row on a page. If they are on different days it is on both days' pages; on today's, one that is due today is under Today, also with an earlier reminder still open, and for any other the earlier day decides between Overdue and Today.
   - A snoozed reminder stands on the day it was snoozed to, also after it has rung and when it is Done.
   - Each row: a round box for a note, a square box for a line; text; a chip (due date, "from yesterday", ⏰ time); and where it lives ("line in Client work › Logo"). Ticking a note's box sets its status to Completed (or marks its reminder Done if it has no due date); ticking a line's box ticks that line in its note. Clicking the row opens the note at that line. A row's context menu: Open, Move to Tomorrow, Pick a Date…, Remove Date. Moving a line rewrites its `@date`; moving a note changes its due date.
   - The count in the header: "N to do" in the morning, "N left" after the first task is done that day.
3. **Today's note:** the daily note's body, edited in place with the normal editor. If there is none, a "Start today's note" button creates it.
4. **Done today:** filled in by the app:
   - task lines ticked that day, notes set to Completed that day, and notes without a due date whose reminder was marked Done that day, with where they live;
   - "N notes edited · M new" (notes whose body changed that day; the first three titles shown, +N more);
   - recordings made that day, with their length.
   - When empty: "Nothing yet. Ticked tasks, finished notes and recordings from today show up here."
5. **Calendar** (Mac: a panel on the right with its own toolbar button, as the sidebar toggle hides the left sidebar; iPhone: a month sheet from the date title): a dot under every day that has a daily note, a dated task or a recording; a red dot if a task from that day is still undone. Clicking a day shows it.

"Today" and "that day" follow the device's local time zone (the same zone the reminders code sends to the core).

### Where the data lives

- Task lines are parsed from note bodies by the core when it indexes a note. Index table `tasks(note_id, at, box, text, done, date, own_date, done_at)`, rebuilt from the note; nothing new is stored for a line, also not when it is ticked. `box` is the id Loro gave the line's `[` when it was typed: the same on every device, kept when text around it changes, and different for two equal lines.
- **When a line was ticked** (for Done today): the note's history has it. Since version history was built, each change to the text carries its time and its computer, so the time of a tick is the time of the change that put the `x` there. A tick by a Waymark from before that has no time: it gets the time the index first saw the line ticked. A line that came into the note already ticked (pasted, imported, typed as `[x]`) counts for no day. The export folder goes one way, so no tick comes from there.
- Note completion day: the core records `completed_at` (ms) in the note meta when the status becomes Completed (and clears it on any other status), and the time beside each reminder marked Done. Times and not days: the day follows from the zone the device is in when it asks.
- Ticking a line from the journal is a single text edit of the box character at that line in the note's Loro text, located by its box, wherever that is now, and only if the line's text is still the one shown. Otherwise the tick is refused with "This task changed. Open the note to tick it." Concurrent edits from other devices merge as usual; two devices that tick the same line leave one `x`.
- Agents: `list_tasks(date | from, to, include_done)` and `set_task(id, key, done | date)`, for checkbox lines (notes have `due:` in search and `set_status`), marked and undoable like other agent edits. `read_note` shows nothing new.
- Search gains `task:open`, `task:today`, `task:overdue` (notes with matching task lines).
- Locked notes: task lines inside a locked note are not indexed and never show in the journal while locked. Personal notes show, as they do in All Notes and Reminders: the app has no open or closed Personal space.

### Platforms

Mac and iPhone (shared WaymarkKit views where they fit), and the Tauri app (a Journal view in the sidebar with the same three sections; the calendar is a small month grid above Due today, and the day's note opens in a pane). There Ctrl+0 opens the Journal; Ctrl+[ and Ctrl+] are previous and next tab, so days change with buttons.

## Left to the builder

- Exact parsing edge cases of task lines (code blocks and quotes are skipped).
- How the index finds "first seen ticked" days for lines ticked outside Waymark.
- The iPhone layout of a row and its swipe actions (Done, Tomorrow).

## Calls made by Claude (not by the user)

- `@YYYY-MM-DD` as the line date syntax, with `@today`-style shortcuts.
- Undated lines count only inside daily notes.
- Overdue folds after 14 days.
- Ticking a note in the journal sets Completed.
- ⌘0 for Journal (again for today), ⌘[ / ⌘] for days; ⌘T stays New Tab.
