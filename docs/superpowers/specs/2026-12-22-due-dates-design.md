# Due dates on notes: design (short)

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.

**Why:** Waymark replaces Apple Notes for the user and keeps Inkdrop's "notes plus planning": notebooks as projects, statuses (Active, On hold, Completed, Dropped). Planning needs one more thing: when a note has to be done.

**Approaches:** (a) reuse the reminder as the deadline: rejected, "when it's due" and "when to tell me" differ. (b) **Chosen:** a separate date-only due date that can create a reminder. (c) A board/kanban view: the user chose status-filtered lists, as in Inkdrop.

**Design:**
- `meta` gains `due`: a calendar date (`2026-12-26`, no time or zone), or null. Shown next to the status at the top of the note; set with Note › Due Date… and the note list's context menu. (Due Date… is ⇧⌥⌘D; Remind Me is ⇧⌘R, see shared rules.)
- Note list: a due chip, amber when due today, red when overdue; no colour once the status is Completed or Dropped. New sort "By due date" (no-due notes last).
- Sidebar status items (Active etc.) can group by Overdue, Today, This week, Later, No due date (a toggle in the list header).
- Search: `due:overdue`, `due:today`, `due:week`, `due:any`, `due:none`.
- Setting a due date offers "Remind me at 09:00 that day" (on by default), which sets the note's reminder (reminders design); the Reminders list shows it like any reminder. Changing the due date moves that reminder only if it was created this way.
- Agents: `set_due(note, date|null)`; `read_note`/`list_notes` show it; agent changes are marked and undoable like reminders.
- Locked notes: `due` lives in the plain `locked_notes[id]` record with the other metadata. Export folder: front matter `due: 2026-12-26`.
- Later: due dates on checklist lines, with line reminders.
