# Reminders and due dates Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A note can have a due date (a calendar day) and one reminder (a time, an optional repeat and an optional message). Waymark notifies at that time on the Mac and the iPhone even when it isn't running, offers Open, Done and Snooze, and lists reminders and due dates in the sidebar, in search and to agents. All of it syncs.

**Architecture:** The note's Loro document gets `meta.due`, `meta.reminder`, `meta.reminder_snooze` and a root map `reminder_done` used as a set. A new core module `reminder.rs` works out occurrences in the reminder's IANA zone (with `jiff`), plus the "due now" and "next" occurrences and the bucket. The index stores the reminder state and computes these at query time, so `NoteSummary` carries them to every app. WaymarkKit owns scheduling through `UNUserNotificationCenter`, behind a protocol. The Mac and iPhone apps add the panels, chips and Reminders list. The Tauri app runs its own one-minute timer that posts through `tauri-plugin-notification`.

**Tech Stack:** Rust (`crates/core`, one new dependency: `jiff`), UniFFI (`crates/ffi`), Swift (WaymarkKit, plus the AppKit/SwiftUI Mac app and the UIKit/SwiftUI iPhone app), UserNotifications, Tauri 2 + SolidJS (`app/`, plus `tauri-plugin-notification`).

**Spec:** `docs/superpowers/specs/2026-12-22-reminders-design.md` and `docs/superpowers/specs/2026-12-22-due-dates-design.md`, with `docs/superpowers/specs/2026-12-22-shared-rules.md` (binding, and it wins where they differ).

**Left out, because the feature isn't built yet (shared rules §2: build order 6):**
- Locked notes: the reminder and `due` entries in `locked_notes[id]`, the hidden message field, and the "Locked note" notification body.
- Personal notes: the Settings › Agents rule for reminder tools.

Whichever of those is built next carries them, as the reminders design's Order section says. Reminders on checklist lines are a later design.

## Global Constraints

- Floors: macOS 15 and iOS 18 (`Package.swift` `.macOS(.v15), .iOS(.v18)`). The Mac and iPhone apps are unsigned. Use no entitlement that needs a developer account.
- Note fields (shared rules §3):
  - `meta.due` holds `"YYYY-MM-DD"` or null.
  - `meta.reminder` is one JSON string, replaced whole, or null.
  - `meta.reminder_snooze` is a JSON string `{gen, until}` or null.
  - The root map `reminder_done` maps `"<gen>/<occurrence>"` to true.
- An occurrence is written as local wall-clock time `YYYY-MM-DDTHH:MM` (`2026-12-26T18:00`) and the zone is an IANA name (`Europe/Berlin`).
- `updated_at` moves for setting, editing or clearing `due` and `reminder`, by a person or an agent. It does not move for Done or Snooze. Those call `index.mark_unsent` instead, as `set_media_text` does.
- Repeats: `none`, `daily`, `weekdays` (Mon–Fri), `weekly` (same weekday), `monthly` (same day; a 31st falls back to the month's last day), `yearly`. A message is at most 200 characters.
- Each note has one reminder. Moving the note to the Trash removes it, and restoring the note doesn't bring it back.
- Search qualifiers: `due:overdue|today|week|any|none` and `remind:overdue|today|upcoming|any`.
- Shortcuts (shared rules §7): ⇧⌘R is Remind Me… and ⇧⌥⌘D is Due Date…. Nothing uses ⌥⌘D.
- Notifications: `UNUserNotificationCenter`, one request per note, identifier `reminder.<noteId>`. Only the 60 soonest are scheduled. Permission is asked only when the user first sets a reminder, never at launch.
- Notification actions: Open, Done, Snooze 10 Minutes, Snooze 1 Hour, Tomorrow 09:00.
- Exact copy:
  - Chip: "Fri 26 Dec, 18:00 · every week", with the date formatted by the system locale (12/24 h).
  - Repeat labels: "every day", "every weekday", "every week", "every month", "every year".
  - Quick choices: "Later today", "Tomorrow", "This weekend", "Next week".
  - Due toggle: "Remind me at 09:00 that day".
  - Denied permission: "Notifications are off for Waymark".
  - Missed summary: "1 reminder is overdue" or "N reminders are overdue".
  - Missed count: "missed N times".
  - Review lines: "Set a reminder: Fri 26 Dec, 18:00", "Removed the reminder", "Set the due date: Fri 26 Dec", "Removed the due date".
  - Note list sort: "Due Date". Group toggle: "Group by Due Date".
  - Due groups: "Overdue", "Today", "This week", "Later", "No due date".
- Tests never touch the user's real vault, Keychain or notification center:
  - a temp `--data-dir` with `keychain: false`;
  - in Swift, the notification center sits behind `NotificationCenterClient` with a fake for tests;
  - no network in tests.
- Mac builds: `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`, then `apple/scripts/build-core.sh --ios` before any iPhone work.
- iPhone UI tests run only through `apple/scripts/phone-test.sh` (Task 9). It creates a new iPhone 16 Pro simulator on iOS 18.6, runs the tests on it and deletes it. Never use the simulator `CF838617` or any existing simulator.

## Review Focus

1. **Daylight saving and travel.** A weekly 18:00 reminder in Europe/Berlin still fires at 18:00 Berlin time after the March and October changes. A time that doesn't exist (02:30 on the spring-forward day) fires at 03:30. Seen from New York, it shows at 12:00. Tests in Task 2.
2. **Done and Snooze from two devices before they sync.** A Done is never lost. A snooze whose occurrence is Done elsewhere is ignored. If the reminder is edited on one device and marked Done on the other, the Done doesn't carry over to the new definition. Tests in Task 3 (`sync.rs`).
3. **The Mac was off or Waymark wasn't running through several occurrences.** Only the newest occurrence is listed, as "missed N times". The next future occurrence is scheduled. The overdue summary shows once, not again at the next launch. Tests in Task 2 and Task 7.
4. **Month ends.** A monthly reminder on the 31st runs 31 Jan, then 28 Feb, then 31 Mar, without drifting to the 28th. A yearly reminder on 29 Feb runs on 28 Feb in non-leap years. Tests in Task 2.
5. **A reminder goes away while its notification is pending or showing.** That happens when the note is trashed, the reminder is removed, it's marked Done on another device, or a 61st sooner reminder pushes it out. Its pending request and its delivered banner are removed. Tests in Task 7.

---

### Task 1: Check that an unsigned build can schedule notifications with actions

The reminders design names this a known risk and asks for an early check. The result decides Task 8.

**Files:**
- Modify (temporarily, not committed): `apple/Waymark/WaymarkApp.swift`

- [ ] **Step 1:** Add a DEBUG-only `-reminderCheck` launch argument in `applicationDidFinishLaunching`. It does four things:
  - registers a `UNNotificationCategory` "reminder" with the five actions;
  - requests authorization;
  - schedules one request with a `UNCalendarNotificationTrigger` 30 s ahead;
  - appends each `didReceive` action identifier to `<data-dir>/reminder-check.log`.
- [ ] **Step 2:** Build the Mac app. Expected: `** BUILD SUCCEEDED **`. Warn the user that a window and a notification will appear. Then run it with `--data-dir` set to a scratchpad folder and `-reminderCheck`, allow notifications, and quit Waymark before the 30 s pass.
- [ ] **Step 3: Check.**
  - The banner appears while Waymark isn't running.
  - Its Options menu lists the five actions.
  - Choosing Done relaunches the app or delivers to it, and `done` is in the log.

  Take a screenshot into the scratchpad.
- [ ] **Step 4:** Revert the file with `git checkout apple/Waymark/WaymarkApp.swift`. Write one `Ruling:` line in the ledger: either "scheduled notifications work unsigned", or "they don't: Task 8 uses the in-app timer fallback". Commit nothing.

### Task 2: Occurrence maths (`reminder.rs`)

**Files:**
- Create: `crates/core/src/reminder.rs`
- Modify: `crates/core/Cargo.toml` (`jiff = { version = "0.2", features = ["tzdb-bundle-always"] }`, which bundles the zone database so iOS and Windows get it too), `crates/core/src/lib.rs` (`mod reminder; pub use reminder::*;`)
- Test: `crates/core/src/reminder.rs` (`#[cfg(test)]`)

**Interfaces:**
- Produces (all serde, `rename_all = "camelCase"`; enums `snake_case`):
  - `enum Repeat { None, Daily, Weekdays, Weekly, Monthly, Yearly }`, with `Repeat::parse(&str) -> Option<Repeat>`.
  - `struct Reminder { gen: String, at: String, zone: String, repeat: Repeat, message: Option<String>, #[serde(default)] from_due: bool }`. `at` is the first occurrence in local time.
  - `struct Snooze { gen: String, until: i64 }`, where `until` is in ms UTC.
  - `struct ReminderState { reminder: Reminder, done: Vec<String>, snooze: Option<Snooze> }`. `done` holds the current gen's keys only.
  - `enum ReminderBucket { Overdue, Today, Upcoming }`.
  - `struct ReminderView { due_at: Option<i64>, due_key: Option<String>, next_at: Option<i64>, next_key: Option<String>, missed: u32, bucket: ReminderBucket }`.
  - `fn reminder_view(s: &ReminderState, now: i64, here: &str) -> Option<ReminderView>`. It returns `None` when the reminder is finished or its zone is unknown. `here` is the device's zone, used to decide what "today" means.
  - `enum DueBucket { Overdue, Today, Week, Later }` and `fn due_bucket(due: &str, now: i64, here: &str) -> Option<DueBucket>`. `Week` means 1–6 days after today.
  - `fn check_local(at: &str, zone: &str) -> Result<()>`.
  - `fn parse_agent_time(at: &str, here: &str) -> Result<(String, String)>`. It returns (local, zone).
  - `fn occurrence_key(gen: &str, local: &str) -> String`, which is `"{gen}/{local}"`.

- [ ] **Step 1: Write the failing tests.** Times are built with `jiff` in the test.
  - `one_off_due_then_finished`: `at` is 1 h ago, so `bucket == Overdue`, and `due_key` is `"g/<at>"`. With that key in `done`, `reminder_view` returns `None`.
  - `weekly_keeps_wall_clock_across_dst`: weekly from 2027-03-26T18:00 Europe/Berlin. The next occurrence after 2027-03-27 is 2027-04-02T18:00 Berlin, at UTC+2 (16:00Z), and the earlier one is at 17:00Z.
  - `gap_time_moves_forward`: 2027-03-28T02:30 Europe/Berlin falls at 03:30 local (01:30Z).
  - `monthly_31st_clamps_without_drift`: from 2027-01-31, the occurrences are 01-31, 02-28, 03-31 and 04-30.
  - `yearly_feb_29`: from 2028-02-29, the next is 2029-02-28.
  - `weekdays_skip_weekend`: from Fri 18:00, the next is Mon 18:00. If `at` is a Saturday, the first occurrence is the Monday after.
  - `missed_counts_older_occurrences`: daily, with `at` 5 days and 1 hour ago and nothing Done. That makes 6 past occurrences, so `missed == 5`, `due_key` is today's, and `next_at` is tomorrow's.
  - `next_is_scheduled_while_overdue`: when an overdue occurrence exists, `next_at` is still the first future occurrence.
  - `snooze_sets_next_and_hides_due`: snoozed 10 min ahead, so `due_at == None`, `next_at == until`, `next_key == ` the snoozed occurrence, and `bucket == Today`.
  - `snooze_ignored_for_old_gen_or_done`: a snooze with another gen, or one whose newest occurrence at or before `until` is Done, changes nothing.
  - `expired_snooze_is_due_again`.
  - `today_uses_here_zone`: a reminder at 23:30 UTC is `Today` in UTC and `Upcoming` in Asia/Tokyo.
  - `due_buckets`: yesterday is Overdue, today is Today, +6 days is Week, +7 days is Later, and a bad string gives `None`.
  - `agent_time_forms`:
    - `"2026-12-26T18:00+01:00"` with `here = "Europe/Berlin"` gives `("2026-12-26T18:00", "Europe/Berlin")`;
    - `"2026-12-26T18:00[America/New_York]"` and `"2026-12-26T18:00 America/New_York"` keep their zone;
    - `"2026-12-26T18:00"` alone is `Err`.
- [ ] **Step 2:** Run `cargo test -p waymark-core reminder::`. Expected: FAIL (module missing).
- [ ] **Step 3: Implement.**
  - Turn each occurrence into a `Zoned` with `civil::DateTime::to_zoned(tz)`. Its compatible disambiguation puts a gap time later and a repeated time at the first of the two.
  - Monthly and yearly: occurrence `n` is `start + n months` (or `n years`), counted from `start` each time, never from the previous occurrence. `jiff` clamps the day.
  - Due now: the newest occurrence ≤ now whose key isn't in `done`, unless a valid snooze has `until > now`.
  - A snooze is valid when its gen matches and the newest occurrence ≤ `until` isn't Done.
  - Next: the earlier of the first occurrence > now and a valid future `until`.
  - Buckets: Overdue when there is a due now. Otherwise Today when `next_at` falls today in `here`. Otherwise Upcoming.
  - `missed`: the number of past undone occurrences after the newest Done, minus one.
  - Iterate forward from `at`, with `// ponytail: walks every occurrence (cap 20 000); jump by whole periods if old daily reminders get slow`.
- [ ] **Step 4:** Run `cargo test -p waymark-core` and `cargo clippy -p waymark-core -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): reminder occurrences across zones and repeats`.

### Task 3: Due date and reminder in the note and the vault

**Files:**
- Modify: `crates/core/src/model.rs` (`NoteMeta`), `crates/core/src/note.rs`, `crates/core/src/vault.rs`
- Test: `crates/core/tests/vault.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Consumes: Task 2 types, `check_local` and `occurrence_key`.
- Produces:
  - `NoteMeta` gains `#[serde(default)] due: Option<String>` and `#[serde(default)] reminder: Option<Reminder>`.
  - `NoteDoc` gains:
    - `set_due(&mut self, due: Option<&str>, now: i64)` and `set_reminder(&mut self, r: Option<&Reminder>, now: i64)`, which both touch `updated_at`;
    - `add_reminder_done(&mut self, key: &str)` and `set_reminder_snooze(&mut self, s: Option<&Snooze>)`, which commit without touching it;
    - `reminder_state(&self) -> Option<ReminderState>`;
    - `meta_at(&self, version: &str) -> Result<NoteMeta>`, via `fork_at` as `body_at` does.
  - `Vault` gains:
    - `set_reminder(&mut self, id, at: &str, zone: &str, repeat: Repeat, message: Option<&str>) -> Result<NoteMeta>`. It makes a new gen (`new_id()`), sets `from_due: false`, trims the message and treats an empty one as `None`. It returns `Error::Invalid` for a message over 200 characters, a bad `at` or an unknown zone.
    - `clear_reminder(&mut self, id) -> Result<NoteMeta>`.
    - `mark_reminder_done(&mut self, id, key: &str) -> Result<NoteMeta>`. It does nothing when the key's gen isn't the current gen.
    - `snooze_reminder(&mut self, id, until: i64) -> Result<NoteMeta>`.
    - `set_due(&mut self, id, due: Option<&str>, remind: Option<bool>) -> Result<NoteMeta>`, with these rules:
      - `due` must parse as a `civil::Date`;
      - `Some(true)` sets the reminder `<due>T09:00` in the vault's zone with `from_due: true`, replacing any reminder;
      - `Some(false)` removes a due-made reminder only;
      - `None` moves a due-made reminder to the new day and leaves a hand-set one alone;
      - clearing `due` removes a due-made reminder.
    - `set_time_zone(&mut self, zone: &str) -> Result<()>`. The default is `jiff::tz::TimeZone::system()`'s IANA name, or `"UTC"`.
    - `#[doc(hidden)] set_now_for_tests(&mut self, now: Option<i64>)`.
    - `pub(crate) fn clock(&self) -> (i64, String)`.
  - `trash_note` also clears `reminder` and `reminder_snooze`.

- [ ] **Step 1: Write the failing tests.**
  - `due_and_reminder_round_trip` (reopen the vault from disk, and the meta matches);
  - `setting_reminder_moves_updated_at`, and `done_and_snooze_keep_updated_at` (`updated_at` and the list order are unchanged);
  - `editing_makes_new_gen`;
  - `done_for_old_gen_is_ignored`;
  - `message_over_200_is_refused`;
  - `bad_zone_is_refused`;
  - `due_with_remind_sets_0900_reminder`;
  - `changing_due_moves_only_due_made_reminder` (in two notes: one due-made, one hand-set);
  - `clearing_due_removes_due_made_reminder`;
  - `trash_removes_reminder_and_restore_does_not_bring_it_back`;
  - in `sync.rs`:
    - `done_on_one_device_snooze_on_other_merges` (both Done keys survive, and `reminder_view` has no due now);
    - `edit_on_one_device_done_on_other` (the new gen has no Done);
    - `two_devices_done_same_occurrence` (one key).
- [ ] **Step 2:** Run `cargo test -p waymark-core --test vault --test sync`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `reminder` and `reminder_snooze` are JSON strings in `meta`, and `due` is a string or null, all read in `meta()`.
  - `reminder_state` keeps only the current gen's Done keys.
  - Done and Snooze go through `index.mark_unsent(id)`, then `save`.
- [ ] **Step 4:** Run `cargo test -p waymark-core`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): due dates and reminders on notes`.

### Task 4: Index, list views and search qualifiers

**Files:**
- Modify: `crates/core/src/index.rs`, `crates/core/src/vault.rs` (`index_note`, `list_notes`, `search`), `crates/core/src/query.rs`, `crates/core/src/model.rs` (`NoteSummary`)
- Test: `crates/core/tests/search.rs`, `crates/core/src/query.rs` tests

**Interfaces:**
- Consumes: Task 3 `reminder_state`, `clock`, and Task 2 `reminder_view` and `due_bucket`.
- Produces:
  - `notes` gains columns `due TEXT` and `reminder_json TEXT` (a `ReminderState` or NULL). `VERSION = 3`.
  - `Index::upsert(meta, body, image_text, transcript, reminder: Option<&ReminderState>)`.
  - `NoteSummary` gains `reminder: Option<ReminderView>` and `due_bucket: Option<DueBucket>`. Both are filled in `Index::run` from the vault's clock, which `list` and `search` now take as `now: i64, here: &str`.
  - `Query` gains `due: Option<DueFilter>` (`Overdue | Today | Week | Any | None`) and `remind: Option<RemindFilter>` (`Overdue | Today | Upcoming | Any`).

- [ ] **Step 1: Write the failing tests.** Set the vault clock with `set_now_for_tests` and `set_time_zone("Europe/Berlin")`.
  - `parses_due_and_remind` (`due:week remind:overdue x`, and an unknown value is ignored);
  - `list_carries_reminder_view_and_due_bucket`;
  - `remind_qualifiers` (overdue, today, upcoming and any over four notes, with a finished one-off in none of them);
  - `due_qualifiers` (overdue, today, week, any and none);
  - `qualifier_with_words` (`remind:any plan` matches only notes with both);
  - `old_index_is_rebuilt_with_reminders` (a version-2 index file, then open, then `remind:any` finds the note).
- [ ] **Step 2:** Run `cargo test -p waymark-core --test search`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `due:` is plain SQL on the `due` column, comparing ISO strings against today in `here` (and today + 6 for `week`).
  - `remind:` runs `SELECT id, reminder_json FROM notes WHERE reminder_json IS NOT NULL AND trashed = 0`, works out the views, and adds `n.id IN (…)` (or `0` when nothing matches).
  - `remind:today` means a due-now occurrence that falls today, or a next occurrence today.
- [ ] **Step 4:** Run `cargo test -p waymark-core`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): reminder and due views in lists and search`.

### Task 5: Agent tools, agent review and export front matter

**Files:**
- Modify: `crates/core/src/tools.rs`, `crates/core/src/review.rs`, `crates/core/src/export.rs`
- Test: `crates/core/tests/tools.rs`, `crates/core/tests/review.rs`, `crates/core/tests/export.rs`

**Interfaces:**
- Consumes: Tasks 2–4.
- Produces:
  - **New tools:**
    - `set_reminder { id, at, repeat?, message? }`: `at` goes through `parse_agent_time` with the vault zone.
    - `clear_reminder { id }`.
    - `set_due { id, date: "YYYY-MM-DD" | null, remind?: bool }`: `remind` is passed through as `Option<bool>`.
  - All three capture `before` and call `mark_agent`, as `set_status` does.
  - `search_notes` describes the new qualifiers, and each hit line adds ` due:<date>` and ` remind:<at> <zone>` when set.
  - `read_note` front matter adds:
    - `due: <date|none>`;
    - when there is a reminder, `remind: <at> <zone>`, `repeat: <repeat>` and `message: <json string>`.
  - `enum AgentMetaChange { ReminderSet(Reminder), ReminderRemoved, DueSet(String), DueRemoved }`.
  - `Vault::agent_meta_changes(&mut self, id) -> Result<Vec<AgentMetaChange>>` compares `meta_at(first.before)` with `meta_at(last.after)`, and is empty for a note an agent created.
  - `undo_agent_edit` also puts back `due` and `reminder` from `meta_at(first.before)`, for each field whose current value still equals the value at `last.after`. Status, tags and notebook are left as they are today.
  - Export front matter adds `due: 2026-12-26` and `remind: 2026-12-26T18:00 Europe/Berlin`, plus `repeat: weekly` only when the repeat isn't `none`.

- [ ] **Step 1: Write the failing tests.**
  - `agent_sets_reminder_with_offset` (local time is converted to the vault zone, and the note is marked);
  - `agent_time_without_zone_is_an_error` (`isError`, and the note is unchanged);
  - `agent_set_due_keeps_due_made_reminder_moving` (`remind` omitted);
  - `read_note_shows_due_and_reminder`;
  - `search_lines_show_due_and_reminder`;
  - in `review.rs`:
    - `undo_puts_previous_reminder_back`;
    - `undo_leaves_reminder_the_user_changed_since`;
    - `meta_changes_list_set_and_removed`;
  - in `export.rs`, `front_matter_has_due_remind_repeat`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tools --test review --test export`. Expected: FAIL.
- [ ] **Step 3: Implement.** Add `"set_reminder" | "clear_reminder" | "set_due"` to the `before` match in `call_as`.
- [ ] **Step 4:** Run `cargo test --workspace` (the `crates/mcp` stdio test lists the tools). Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): agents set reminders and due dates, undoably`.

### Task 6: FFI bridge

**Files:**
- Modify: `crates/ffi/src/lib.rs`, `apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift` (regenerated by `apple/scripts/build-core.sh`)
- Test: `crates/ffi/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 3–5.
- Produces:
  - UniFFI types:
    - `Repeat` (enum);
    - `Reminder` and `ReminderView` (records, Rust names, camelCase in Swift);
    - `ReminderBucket` and `DueBucket` (enums);
    - `AgentMetaChange` (enum with `reminderSet(Reminder)`, `reminderRemoved`, `dueSet(String)` and `dueRemoved`).
  - Fields with `#[uniffi(default = None)]`: `NoteMeta.due: Option<String>`, `NoteMeta.reminder: Option<Reminder>`, `NoteSummary.reminder: Option<ReminderView>` and `NoteSummary.due_bucket: Option<DueBucket>`.
  - `Session` methods:
    - `set_reminder(id, at, zone, repeat, message: Option<String>) -> NoteMeta`;
    - `clear_reminder(id) -> NoteMeta`;
    - `mark_reminder_done(id, key) -> NoteMeta`;
    - `snooze_reminder(id, until_ms: i64) -> NoteMeta`;
    - `set_due(id, due: Option<String>, remind: Option<bool>) -> NoteMeta`;
    - `set_time_zone(zone) -> ()`;
    - `agent_meta_changes(id) -> Vec<AgentMetaChange>`.

- [ ] **Step 1: Write the failing test** `reminder_round_trips_through_the_ffi`. It sets a reminder, lists the notes and checks that `reminder.bucket` is `Upcoming`, marks the `next_key` Done, and checks that the note's summary reminder is `None`.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi`. Expected: FAIL.
- [ ] **Step 3: Implement,** then run `apple/scripts/build-core.sh` to regenerate the bindings.
- [ ] **Step 4:** Run `cargo test --workspace`, `cargo clippy --workspace -- -D warnings` and `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(ffi): reminders and due dates`.

### Task 7: WaymarkKit: scheduler, Library, list logic and shared views

**Files:**
- Create:
  - `apple/WaymarkKit/Sources/WaymarkKit/ReminderScheduler.swift` (protocol, system center, scheduler);
  - `apple/WaymarkKit/Sources/WaymarkKit/Reminders.swift` (labels, quick choices, groups and sort);
  - `apple/WaymarkKit/Sources/WaymarkKit/ReminderViews.swift` (`ReminderChip`, `DueChip`, and the `ReminderForm`/`DueForm` SwiftUI bodies both apps present).
- Modify:
  - `Library.swift`: the scheduler, the actions, a reconcile after every `refresh`, a wake timer, and the time zone.
  - `Sidebar.swift`: `SidebarItem.reminders` and `NoteSort.due`.
  - `Browser.swift`: `groupByDue` and the visible notes for `.reminders`.
  - `AgentReview.swift`: `metaChanges`.
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/ReminderTests.swift`

**Interfaces:**
- Consumes: Task 6 FFI.
- Produces:
  - `protocol NotificationCenterClient: Sendable` with:
    - `authorization() async -> NotificationAuth` (`.notDetermined`, `.denied`, `.allowed`);
    - `requestAuthorization() async -> Bool`;
    - `pending() async -> [Scheduled]` and `delivered() async -> [Scheduled]`, where `Scheduled` is `{id, noteId, key}` and the key is kept in `userInfo`;
    - `add(_ r: ReminderRequest) async throws`;
    - `remove(pending: [String], delivered: [String]) async`;
    - `registerCategories()`.
  - `SystemNotificationCenter` wraps `UNUserNotificationCenter` and is its delegate. It forwards responses as `(ReminderAction, noteId, key)`, where `enum ReminderAction { open, done, snooze10, snooze60, tomorrow9 }`. It shows banners while the app is in front. Tests use `FakeNotificationCenter`.
  - `ReminderRequest { id: "reminder.<noteId>", noteId, key, fireAt: Date, title, subtitle, body }`:
    - the title is the note title, or "Untitled";
    - the body is the message, or else the note's first non-empty line with Markdown markers stripped;
    - the subtitle is "<notebook or Inbox> · <repeat label>", or just the notebook when there's no repeat.
  - `@MainActor final class ReminderScheduler`:
    - `start()`: it sets the delegate and registers the categories. Both apps call it at launch.
    - `reconcile() async`: it keeps the 60 notes with the soonest `nextAt`, adds or replaces a request whose key or fire time changed, and removes the rest. It also removes delivered banners whose key is no longer that note's `dueKey` or `nextKey`.
    - `summarizeMissed() async`: at launch and on wake, it counts overdue `dueKey`s that aren't delivered and aren't in `UserDefaults` `announcedReminders` (pruned to the keys that are still current). If there are any, it posts `reminders.overdue` with the summary copy and then records them.
    - `ensurePermission() async -> Bool`, which `Library.setReminder` calls the first time.
    - `handle(_ action:, noteId:, key:) async`:
      - Open sets `library.openRequest`; the summary's Open sets `library.openReminders = true`.
      - Done calls `markReminderDone`.
      - Snooze 10 Minutes and Snooze 1 Hour call `snoozeReminder` with now + 10 min or now + 1 h.
      - Tomorrow 09:00 snoozes until tomorrow at 09:00 in the device's zone.
  - `Library` gains:
    - `reminders: ReminderScheduler` and `notificationsOff: Bool`;
    - `setReminder(id:, at: Date, repeat:, message:) async`: it converts `at` to local time in `TimeZone.current` and passes that zone;
    - `clearReminder(id:)`, `markDone(id:, key:)`, `snooze(id:, until: Date)` and `setDue(id:, date: DateComponents?, remind: Bool?)`;
    - `openReminders: Bool`;
    - `reminderGroups() -> [(ReminderBucket, [NoteSummary])]`: Overdue is sorted by `dueAt`, oldest first; Today and Upcoming by `nextAt`, soonest first;
    - `reminderBadge -> (count: Int, overdue: Bool)`.
  - After each refresh, the Library sleeps one task until the earliest `nextAt` or the next midnight, then refreshes again. It calls `setTimeZone` at open and on `NSSystemTimeZoneDidChange`.
  - `Reminders.swift`:
    - `quickChoices(now: Date, calendar: Calendar) -> [QuickChoice(label, date)]`:
      - Later today: 18:00, or now + 3 h when it's past 15:00;
      - Tomorrow: 09:00;
      - This weekend: the first Saturday 09:00 after now;
      - Next week: the first Monday 09:00 after today.
    - `reminderLabel(_ view: ReminderView?, _ r: Reminder, now:, locale:) -> String` and `repeatLabel(Repeat) -> String?`.
    - `chipTone(ReminderView) -> ChipTone` (`.plain`, `.today` amber, `.overdue` red).
    - `dueTone(NoteSummary) -> ChipTone`: `.plain` once the status is completed or dropped.
    - `dueSections(_ notes: [NoteSummary]) -> [(DueBucket?, [NoteSummary])]`, in the Global Constraints order.
    - `sorted(by: .due)`: by date, notes with no due date last, ties by edited time.

- [ ] **Step 1: Write the failing tests** against `FakeNotificationCenter` and a temp vault.
  - `reconcileSchedulesOnePerNote`;
  - `onlySixtySoonestAreScheduled` (with 61 reminders, the latest isn't scheduled, and it is scheduled once the soonest is Done);
  - `trashingRemovesPendingAndDelivered`;
  - `doneElsewhereRemovesDeliveredBanner` (change the done set through the session, refresh, and the banner is removed);
  - `overdueIsNotRescheduled` (the request is for the next future occurrence only);
  - `summaryOnlyOncePerOccurrence` (two launches give one summary);
  - `permissionAskedOnFirstSetOnly` (refresh and reconcile never ask; the first `setReminder` asks once);
  - `deniedPermissionKeepsList` (`notificationsOff == true`, and the groups still list the note);
  - `actionsCallTheCore` (Done, the three snoozes and Open);
  - `quickChoicesAt` for Tue 10:00, Tue 16:00, Sat 08:00 and Sun 20:00;
  - `chipLabelAndTone`: the `en_GB` locale gives "Fri 26 Dec, 18:00 · every week", and a Berlin 18:00 reminder shows 12:00 in the America/New_York zone;
  - `dueSectionsAndSort`;
  - `metaChangesInReview`.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter Reminder`. Expected: FAIL.
- [ ] **Step 3: Implement.** Triggers are `UNCalendarNotificationTrigger` with `repeats: false` and all date components of `nextAt` in the current calendar. The OS doesn't do the repeating: the next occurrence is scheduled after each change.
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): schedule reminder notifications and list reminders`.

### Task 8: Mac app

**Files:**
- Create: `apple/Waymark/ReminderPanel.swift` (the reminder sheet and the due sheet, wrapping the Task 7 forms)
- Modify:
  - `NoteDetailView.swift`: a ⏰ toolbar button and a due item next to the Status menu; `ReminderChip` under the title, where × removes it and a click opens the panel.
  - `NoteListView.swift`: chips in `NoteRow` with the repeat and notebook on Reminders rows; context menu items Remind Me…, Due Date…, and for Reminders rows Done, a Snooze submenu, Edit and Remove; grouped Sections for `.reminders` and for `.status` when Group by Due Date is on; the "Due Date" sort.
  - `SidebarView.swift`: a Reminders row in Library with `.badge` that turns red when anything is overdue.
  - `Commands.swift`: Note › Remind Me… ⇧⌘R and Due Date… ⇧⌥⌘D; Due Date in the Sort By picker.
  - `RootView.swift`: `library.openReminders` selects `.reminders`.
  - `WaymarkApp.swift`: `library.reminders.start()` at launch, with a reconcile and `summarizeMissed()` after open and on `NSWorkspace.didWakeNotification`.
  - The review sheet: list `metaChanges` with the review-line copy.
- Test: WaymarkKit model tests from Task 7, plus the by-hand check in step 3

**Interfaces:**
- Consumes: Task 7.
- Produces:
  - The reminder panel holds the quick choices, a date-and-time `DatePicker`, a Repeat picker, a Message field (200-character limit with a counter), and Cancel and Set Reminder buttons, plus Remove Reminder when the note already has one.
  - When `notificationsOff` is true, the panel says "Notifications are off for Waymark", with an Open System Settings button to `x-apple.systempreferences:com.apple.Notifications-Settings.extension`.
  - The due panel holds a date-only `DatePicker`, the "Remind me at 09:00 that day" toggle and Remove Due Date. The toggle is on unless the note has a hand-set reminder.
  - **Fallback, only if Task 1 failed:** an `@MainActor` 60 s timer in `AppDelegate` posts immediate notifications for new `dueKey`s while Waymark runs. The menu-bar item keeps it alive after the windows close. The README says so (Task 12).

- [ ] **Step 1:** Build the Mac app. Expected: `** BUILD SUCCEEDED **`. Then run `apple/scripts/build-core.sh --ios`.
- [ ] **Step 2: Check by hand with a made-up vault,** warning the user first. Run with `--data-dir` set to a scratchpad vault.
  - Set "Later today", then a weekly reminder 2 minutes ahead. The chip appears and the Reminders badge counts it.
  - Quit. The notification arrives, and Done from its menu clears it from the Reminders list on the next launch.
  - Snooze 10 Minutes moves it to Today.
  - Set a due date: the toggle creates a 09:00 reminder, the list chip turns amber when the date is today, and Group by Due Date shows the sections.
  - Search `remind:today` and `due:week`.

  Take one screenshot per step into the scratchpad.
- [ ] **Step 3:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 4: Commit** `feat(mac): reminders, due dates and the Reminders list`.

### Task 9: iPhone app

**Files:**
- Create:
  - `apple/scripts/phone-test.sh`: it creates a new simulator, runs `xcodebuild test`, and deletes the simulator on exit;
  - `apple/WaymarkPhone/ReminderSheet.swift`: the reminder and due sheets over the Task 7 forms;
  - `apple/WaymarkPhoneUITests/ReminderTests.swift`.
- Modify:
  - `LibraryView.swift`: a Reminders row in the Library section with its badge; `openReminders` pushes `.list(.reminders)`; `openRequest` pushes `.note(id)`.
  - `NoteListView.swift`: Sections for `.reminders` and grouping by due date; swipe actions Done and Snooze; a context menu with Edit and Remove; the "Due Date" sort.
  - `NoteRow.swift`: the chips.
  - `NoteView.swift`: Remind Me… and Due Date… in More; the chip under the title.
  - `WaymarkPhoneApp.swift`: `library.reminders.start()`, plus a reconcile and `summarizeMissed()` on `.foreground`.
  - `AgentReviewView.swift`: the meta-change lines.
  - DEBUG `-fakeNotifications`, which uses `FakeNotificationCenter` and shows its requests in a hidden `reminder-requests` label for the tests.

`phone-test.sh` (exact):

```sh
#!/bin/sh
# Runs WaymarkPhone UI tests on a new iPhone 16 Pro / iOS 18.6 simulator, deleted afterwards.
# Usage: phone-test.sh [xcodebuild test options, e.g. -only-testing:WaymarkPhoneUITests/ReminderTests]
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
SIM=$(xcrun simctl create "waymark-test-$$" "iPhone 16 Pro" com.apple.CoreSimulator.SimRuntime.iOS-18-6)
trap 'xcrun simctl shutdown "$SIM" 2>/dev/null; xcrun simctl delete "$SIM"' EXIT
xcodebuild test -project "$ROOT/apple/Waymark.xcodeproj" -scheme WaymarkPhone -destination "id=$SIM" "$@"
```

**Interfaces:**
- Consumes: Task 7, and Task 8's sheet layout (the same forms).
- Produces:
  - The sheets use the same controls as the Mac.
  - When notifications are off, the Settings button opens `UIApplication.openNotificationSettingsURLString`.
  - Touch targets are at least 44 pt.

- [ ] **Step 1: Write the failing UI tests.** Each launches with `--data-dir <tmp> -didStart YES`.
  - `setReminderShowsChipAndList` (`-fakeNotifications`): set Tomorrow, the chip shows, Reminders lists the note under Upcoming, and one request is shown.
  - `swipeDoneRemovesOneOff`.
  - `dueDateGroupsActiveList`: set the due date to today with status Active, turn on Group by Due Date, and the note is under "Today".
  - `firstReminderAsksPermission`, with the real center on the fresh simulator: no alert at launch; the first Set Reminder shows the system alert; tap Allow through `addUIInterruptionMonitor` or Springboard.
- [ ] **Step 2:** Run `apple/scripts/build-core.sh --ios && apple/scripts/phone-test.sh -only-testing:WaymarkPhoneUITests/ReminderTests`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `apple/scripts/phone-test.sh`, which runs the whole scheme. Expected: `** TEST SUCCEEDED **`, and `xcrun simctl list devices | grep waymark-test` prints nothing afterwards.
- [ ] **Step 5: Commit** `feat(phone): reminders, due dates and local notifications`.

### Task 10: Tauri backend: commands and the reminder timer

**Files:**
- Create: `app/src-tauri/src/reminders.rs`
- Modify:
  - `app/src-tauri/Cargo.toml` (`tauri-plugin-notification = "2"`);
  - `app/src-tauri/capabilities/default.json` (`"notification:default"`);
  - `app/src-tauri/src/lib.rs` (the plugin, the timer start and the handlers);
  - `app/src-tauri/src/commands.rs`.
- Test: `app/src-tauri/src/reminders.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: Tasks 3–5 `Vault` methods.
- Produces:
  - Commands `set_reminder { id, at, zone, repeat, message }`, `clear_reminder { id }`, `mark_reminder_done { id, key }`, `snooze_reminder { id, until }` and `set_due { id, due, remind }`. They return `NoteMeta`, and each runs through `accept()` like the other user changes.
  - `fn due_to_notify(notes: &[NoteSummary], seen: &mut HashSet<String>) -> Vec<(NoteSummary, String)>` returns the `dueKey`s not seen before.
  - `fn launch_summary(notes: &[NoteSummary]) -> Option<String>` returns the summary copy when anything is overdue.
  - The timer is a thread started in `setup`, ticking every 60 s:
    - at launch it posts the summary, if any, and seeds `seen` with every current `dueKey`;
    - on each tick it lists live notes, posts title + message (or the snippet's first 80 chars) for each new key, and emits `waymark://synced`.
    - Clicking a notification only focuses Waymark, where the plugin supports it. Done and Snooze are in the list.

- [ ] **Step 1: Write the failing tests:**
  - `new_due_key_notifies_once`;
  - `launch_summary_counts_overdue` (`"2 reminders are overdue"`, `"1 reminder is overdue"`, `None`);
  - `seeded_keys_do_not_notify`.
- [ ] **Step 2:** Run `cargo test -p waymark-app reminders`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace` and clippy. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): reminder commands and notification timer`.

### Task 11: Tauri frontend

**Files:**
- Create: `app/src/lib/reminders.ts`, `app/src/lib/reminders.test.ts`, `app/src/components/ReminderPanel.tsx`, `app/src/components/ReminderPanel.test.tsx`
- Modify:
  - `app/src/api.ts`: the types and five calls;
  - `app/src/components/InfoPanel.tsx`: a due `<input type="date">` with the remind checkbox, and a Remind Me button opening the panel;
  - `app/src/components/Sidebar.tsx`: a `'reminders'` `SideMode` with groups, chips in note rows, row buttons Done / Snooze ▾ / Edit / Remove, the status-mode Group by Due Date toggle, and the Due Date sort;
  - `app/src/App.tsx`: a rail button "Reminders" with a count, and a palette entry "Show Reminders".

**Interfaces:**
- Consumes: Task 10 commands, and `NoteSummary.reminder` and `dueBucket` (camelCase, serde).
- Produces:
  - `reminders.ts` exports `quickChoices(now: Date)` (the Task 7 rules), `reminderLabel(r, view, now)`, `chipTone(view)`, `dueTone(summary)`, `dueSections(notes)` and `byDue(a, b)`. The panel takes the zone from `Intl.DateTimeFormat().resolvedOptions().timeZone`.
  - The panel is `ReminderPanel(props: { note: NoteMeta; onClose })`: quick choices, an `<input type="datetime-local">`, a Repeat `<select>`, a Message field (`maxlength=200`), Cancel, Set Reminder and Remove Reminder.

- [ ] **Step 1: Write the failing tests:**
  - in `reminders.test.ts`, the same cases as `quickChoicesAt`, `chipLabelAndTone` and `dueSectionsAndSort` in Task 7;
  - in `ReminderPanel.test.tsx`, with mocked `invoke`:
    - Tomorrow then Set calls `set_reminder` with `T09:00` and the zone;
    - Remove calls `clear_reminder`.
- [ ] **Step 2:** Run `cd app && pnpm test -- reminders ReminderPanel`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: the new tests pass, and the only failures are the `App.test.tsx` errors already on `main`.
- [ ] **Step 5: Commit** `feat(tauri): reminders, due dates and the Reminders list`.

### Task 12: Docs and full suite

**Files:**
- Modify: `README.md` (a new section "Reminders and due dates"), and both designs' "Calls made while building" sections, filled from the ledger's `Ruling:` lines (create the section if it's missing).

- [ ] **Step 1: Write the README section.** It covers:
  - setting a reminder or a due date, and the shortcuts;
  - how repeats behave, including the 31st;
  - that times keep their wall clock and convert when you travel;
  - that notifications are on-device with no server, and that permission is asked at the first reminder;
  - what Done and Snooze do across devices;
  - missed reminders;
  - the search qualifiers;
  - the agent tools.

  **Known limits:**
  - the Tauri app only notifies while it runs, and its notifications only open the app;
  - the 60-request limit;
  - if Task 1 failed, the Mac only notifies while Waymark runs;
  - locked and Personal notes aren't built yet.
- [ ] **Step 2: Run every suite:**
  - `cargo test --workspace` and `cargo clippy --workspace -- -D warnings`;
  - `swift test --package-path apple/WaymarkKit`;
  - the Mac build, then `apple/scripts/build-core.sh --ios`, then `apple/scripts/phone-test.sh`;
  - `cd app && pnpm test`.

  Expected: all pass, apart from the `App.test.tsx` errors already on `main`.
- [ ] **Step 3: Commit** `docs: reminders and due dates`.
