# Reminders on notes: design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup artifact, row "Reminders" (board MacReminders: Set reminder, Reminders list, Notification).

## Why

The user wants Waymark to tell them when to come back to a note, the way Apple Notes users lean on Reminders: "retry Part 4 of ETS test 2 on Friday evening, every week". Reminders attach to whole notes now. Reminders on single checklist lines (`- [ ] Call the bank @tomorrow 9am`) come in a later design and reuse this one's storage, Reminders list and notifications.

## Goals

- Set a reminder on a note: a date and time, an optional repeat, an optional message.
- Get a system notification at that time with Open, Snooze and Done, even if Waymark isn't open.
- A Reminders list in the sidebar: Overdue, Today, Upcoming.
- Reminders sync between devices; Done or Snooze on one device clears the notification on the others.
- Agents can set and clear reminders.

## Non-goals

- Reminders on checklist lines (later design, see above).
- Several reminders on one note. One per note.
- Location-based reminders, alarms that ring, calendar sync, sharing reminders with other people.
- Natural-language dates typed in the note text.

## Anti-goals

- A reminder that silently never fires because the Mac was asleep or off. Missed reminders always show up.
- The same reminder notifying again after you marked it Done, on any device.
- Notification text leaking a locked note's content.

## Approaches

- **What a reminder attaches to.** (a) the whole note, (b) checklist lines, (c) notes now and lines later. The user chose (c).
- **Who fires the notification.** (a) The operating system's scheduled local notifications, which fire even when the app isn't running (chosen for Mac and iPhone). (b) The app's own timer, which only works while it runs (used in the Tauri app on Windows and Linux, where scheduled notifications aren't available to it). (c) Push from the sync server: rejected, it would put reminder times and titles on the server and only work with server sync.

## Design

### Data

- The note document gains three entries (my call: separate so concurrent Done, Snooze and edits never overwrite each other):
  - `reminder`: the definition, one value replaced as a whole (last writer wins), or null:
    - `gen`: a random id, new every time the reminder is set or edited.
    - `at`: the first occurrence as local wall-clock time (`2026-12-26T18:00`) plus an IANA time zone (`Europe/Berlin`), the zone the Mac was in when it was set (my call). A repeating reminder keeps its wall-clock time across daylight-saving changes. When you travel, times show converted to the current zone.
    - `repeat`: none, daily, weekdays (Mon–Fri), weekly (same weekday), monthly (same day; a 31st falls back to the month's last day), yearly.
    - `message`: optional, up to 200 characters.
  - `reminder_done`: a Loro map used as a set: key `<gen>/<occurrence>` → true. Marking Done adds the occurrence being acknowledged (not "now"). Sets merge by union, so a Done from any device is never lost, and a Done for an old `gen` simply doesn't apply to the new definition.
  - `reminder_snooze`: `{gen, until, key}` (last writer wins; `key` is the snoozed occurrence, which fires at `until` whether that is earlier or later), ignored if its `gen` is old or it's earlier than an occurrence already Done.
- **Occurrences roll forward** (my call): missing a Friday doesn't stop next Friday.
  - **Due now** = the newest past occurrence that isn't Done (only the newest one; older missed ones are counted, "missed 3 times", not listed).
  - **Next** = the first future occurrence, or the snooze time if snoozed. That's what's scheduled with the system, whether or not an older one is still overdue.
  - A non-repeating reminder whose single occurrence is Done is finished: the chip disappears and it leaves the list.
- Editing the reminder makes a new `gen`, so Done and Snooze start fresh.
- **Index.** A `reminder_json` column (definition, Done set and snooze), kept up to date with the note and rebuilt with the rest of the index. Because "due" and "next" depend on the current time, the core computes them when the Reminders list or a `remind:` search runs, over the notes whose `reminder_json` isn't null (a few hundred at most); nothing time-dependent is stored.
- **Locked notes.** The three reminder entries live in the plain `locked_notes[id]` record (the personal/locked design is amended to list them and to copy them on lock and Remove Lock), so a locked device can still fire it. A locked note's reminder can't have a message (the field is hidden in the panel), and its notification shows only the title and "Locked note".
- **Trash.** Moving a note to the Trash removes its reminder (my call); restoring it doesn't bring it back.

### Mac app

- **Setting** (mockup "Set reminder"): ⏰ Remind Me in the toolbar, Note › Remind Me… (⇧⌘R), and the note list's context menu. The panel has quick choices (Later today 18:00 or in 3 hours if it's past 15:00; Tomorrow 09:00; This weekend Sat 09:00; Next week Mon 09:00), a date and time field, Repeat, Message, Cancel and Set Reminder. A note that already has a reminder opens the same panel with Remove Reminder.
- **Chip** under the title: "⏰ Fri 26 Dec, 18:00 · every week"; amber when due today, red when overdue, × removes. Clicking it opens the panel.
- **Reminders list** (mockup "Reminders list"): a Library item with a count of overdue plus today's reminders, red when anything is overdue. Groups: Overdue (oldest first), Today, Upcoming (soonest first), then nothing further than that. Each row shows the title, the chip, the repeat and the notebook. Right-click: Done, Snooze, Edit, Remove.
- **Notifications** (mockup "Notification"): `UNUserNotificationCenter`, the next occurrences of each note's reminder (at most 8 per note, the 60 soonest in all) as one request each, identified by note id and occurrence, rescheduled whenever the reminder changes or a sync brings a change. Title = note title, body = message (or the first line of the note if no message; neither for locked notes), subtitle = notebook and repeat. Actions: Open, Done, Snooze 10 Minutes, Snooze 1 Hour, Tomorrow 09:00 (the system shows them under a menu). Personal notes notify like any other; they're the user's own.
- **When the change comes from another device,** the Mac removes its pending and delivered notification for that note and schedules the new next occurrence. That's how Done on the iPhone clears the banner on the Mac once both have synced.
- **Missed reminders.** At launch and on wake, any reminder whose next occurrence is in the past and not Done shows under Overdue. If there are any that weren't delivered while the app was asleep or quit, one notification says "2 reminders are overdue" and opens the Reminders list. Overdue reminders don't notify again until snoozed.
- **Permission.** The first reminder asks for notification permission. If it's refused, the panel says "Notifications are off for Waymark" with a button to System Settings, and reminders still appear in the list. Known risk of the unsigned (ad-hoc) build: confirm early in the build that scheduled notifications and their actions work without a developer signature; if they don't, fall back to approach (b), the app's own timer while the menu-bar part runs, and say so in the README.
- **Limit.** Only the 60 soonest reminders are scheduled with the system at a time (my call, under the iPhone's 64 limit); the rest are scheduled as earlier ones pass.

### Other apps

- **Tauri app.** Same chip, panel, Reminders list and search. Notifications come from the app's own timer through the Tauri notification plugin while it runs (approach b). At launch it shows overdue reminders as above. Its notifications have Open only; Done and Snooze are in the list.
- **iPhone.** The same as the Mac, through `UNUserNotificationCenter`, once the iOS app exists.

### Search, agents, export

- **Search qualifiers.** `remind:overdue`, `remind:today`, `remind:upcoming`, `remind:any`.
- **Agent tools.** `set_reminder(note, at, repeat?, message?)` with `at` as ISO 8601 with offset or a local time plus zone; `clear_reminder(note)`; `read_note` and `list_notes` show the reminder. Personal notes are refused unless the Personal setting allows it; locked notes always are. An agent-set or agent-cleared reminder is marked like other agent edits (amber dot). The agent-edit record keeps the reminder as it was before; the review panel shows "Set a reminder: Fri 26 Dec, 18:00" (or "Removed the reminder"), and Undo puts the previous reminder back. Status changes keep today's behaviour (marked, not undone).
- **Export folder.** Front matter gains `remind: 2026-12-26T18:00 Europe/Berlin` and `repeat: weekly` when set.

## Order

Reminders don't depend on Personal or locked notes and can be built first. Whichever of the two is built second carries the reminder fields in `locked_notes` and the Personal rule for agents.

## Constraints

- No server-side scheduling; reminders work offline and with folder sync.
- Mac minimum stays macOS 15; unsigned app.
- Times shown in the user's locale format (12/24 h) from the system.
- Tests use temp vaults and never post real notifications (the notification center is behind a protocol with a test double).

## Left to the builder

- Exact quick-choice times beyond the ones named.
- How often the Tauri timer checks (a minute is enough).
- The wording of the overdue summary for one vs several reminders.

## Calls made while building

- Where this design left gaps, the choices made in the implementation plan stand (the lines below marked "plan").
- Plan: agents have no `list_notes`, so search results show a note's reminder and due date.
- Plan: the agent tools name a note by its id.
- Plan: Done and Snooze don't change the note's edited time, but they still sync.
- Plan: a snooze is dropped if the reminder was edited since, or if a later occurrence is already Done.
- Plan: each device shows the overdue summary for itself, once (the Windows and Linux app shows it at every start).
- Plan: the apps tell the core which time zone the device is in.
- Two new libraries are part of the build: one for time zones (with its own zone data) and one for notifications in the Windows and Linux app. The app is larger for it.
- The live check of notifications from the unsigned Mac app was not run, because it needs someone to allow notifications and click a banner; the Mac relies on scheduled system notifications with no timer fallback, so check this by hand (README).
- The next occurrence skips ones already marked Done, so nothing notifies again after Done.
- A note in the Trash can't be given a reminder; trying is an error.
- Review and Undo cover only what an agent changed after your own last change to the reminder; Undo puts back the value you last had, and a reminder you have since replaced isn't listed.
- Snooze on an upcoming reminder moves when that occurrence fires, earlier or later; then it is due, Done clears it, and the repeat carries on.
- The stored snooze also records which occurrence was snoozed; snoozes saved without it are still read.
- A single missed occurrence before the newest one reads "missed 1 time".
- Clicking a notification in the Windows and Linux app brings Waymark forward and opens the note.
