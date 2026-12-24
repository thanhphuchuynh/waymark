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

## Calls made while building

- "Remind me at 09:00 that day" can be on, off or left alone; left alone, a reminder made from the due date moves with it.
- "This week" means the next 6 days.
- A note in the Trash can't be given a due date; trying is an error.
- Review and Undo cover only what an agent changed after your own last change to the due date; Undo puts back the date you last had, and a date you have since replaced isn't listed.
- For a note that already has a due date, the reminder switch shows whether a reminder made from it exists; without one, it starts on unless you set a reminder by hand.
- Saving a note's existing due date without touching the switch leaves the reminder as it is, so what was Done stays Done; otherwise the switch's value applies.
