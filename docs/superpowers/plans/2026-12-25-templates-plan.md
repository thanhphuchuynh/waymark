# Templates and Today's Note Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Any note can be a template. A new note made from one copies its text, tags and status, with `{{title}}`, `{{date}}` and `{{time}}` filled in and the cursor at `{{cursor}}`. Today's Note opens the note titled with today's date, or makes it from the daily template. Agents can list templates and make notes from them.

**Architecture:** `template` is a value in the note's Loro `meta` map, mirrored in a column of the SQLite index. The core hides templates from search, links, export, reminders and due dates in one place each. Filling a template in and finding the daily note live in a new `crates/core/src/templates.rs`. The apps keep loading every note once and filter templates out of their own lists. The Mac, iPhone and Tauri apps reach the core through UniFFI and Tauri commands.

**Tech Stack:** Rust (`crates/core` with Loro and SQLite FTS5, `crates/runtime`, `crates/ffi` with UniFFI), Swift (WaymarkKit, Mac AppKit/SwiftUI, iPhone UIKit/SwiftUI), Tauri 2 + SolidJS + CodeMirror (`app/`). No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-22-templates-design.md`, with `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where the two differ (§3 note fields, §4 who sees what, §6 settings, §7 shortcuts, §8 iPhone). Mockups, read only: `docs/design/waymark/MacTemplates.dc.html`, and screens 5 and 6 of `docs/design/waymark/iPhoneNext.html`.

**Relies on `2026-12-25-backlinks-history-plan.md`, merged before this starts:**
- In the core (its Tasks 1–4): `Author`, `doc_as`, `Vault::history`, `backlinks`, `unlinked_mentions`, `link_mention`, the `links` table, index `VERSION` 4.
- In the FFI, WaymarkKit and Mac app (5–8): `Session::history` and `backlinks`; `Browser.links`; "Version History…" in the Note and More menus.
- In the iPhone app (9): `NoteInfo.swift`, and `NoteToolbar`'s `open`.
- In the Tauri app (10–11): `LinksSection` in the info panel's Outline tab; "Version History…" next to **Lock Note**.
- In the README (12): "Links between notes" and "Version history".

If a name there changed during the build, use the merged one.

**Left out:**
- "Used 14 times" and "Used every day" in the Mac mockup: the spec has no such count, and nothing records one.
- The daily journal. Task 4's API takes any date, so the journal can use it as it is.
- Shortcuts actions and widgets, which have their own design.

## Rulings

Decisions made without asking. Task 13 copies them into the spec's "Calls made while building".

**The flag**

1. Making or unmaking a template doesn't move `updated_at`: shared rules §3 lists what does. `set_template` calls `index.mark_unsent`, as Done and Snooze do, so sync still sends it. It also saves the workspace, because the export mirror watches that time: the note's file leaves a mirrored folder about 10 seconds later. A mirror on another computer drops it at its next export there.
2. The index version goes up again, from 4 to 5 (one more than whatever the merged branch has), although 4 is unreleased. An index that a build with version 4 made has no `template` column, and `CREATE TABLE IF NOT EXISTS` won't add one. Going from v0.1.0's version 2 is still one rebuild.
3. The column is `NULL` in a row that an older build wrote. Those rows are read again at the next open. Otherwise an old `waymark-mcp` that edits a template would put it back in All Notes.
4. v0.1.0 ignores the flag. It shows a template as an ordinary note, also to its agents and in its export. Its edits keep the flag, because it writes only the fields it knows. The README says to update every device.
5. Deleting a notebook also moves its templates to the Trash, and the confirmation counts them. A Personal template left without a notebook would otherwise become a work note.

**Locked notes and Personal**

6. A locked note can't be a template and a template can't be locked. The core refuses both, and the apps turn the menu items off. A template is text you copy out of, which is the opposite of a lock.
7. If one device locks a note while another makes it a template, the lock wins. The locked record never counts as a template, and the flag is gone after Remove Lock.
8. A template keeps its notebook, and one in Personal is Personal. While agents can't see Personal, `list_templates` leaves it out and `create_note` answers as if it didn't exist, also in the list of titles in the error.
9. A new note goes to the notebook the person or agent chose. When none is chosen and the template is Personal, it goes to the template's own notebook, or to the "Personal" notebook if that is gone, and never to Inbox. Inbox is a work space that agents and the export read. This is in the core, so it also covers Today's Note, the menu bar and agents.

**Reminders and due dates**

10. A template shows no reminder and no due date anywhere. `MetaFields::meta` returns `None` for both while the flag is set, so the index, the schedulers, Reminders, due groups, search and agents all follow, even when another device sets one before it has synced. The stored values stay, and come back with Stop Using as Template. Setting either on a template is refused. The agent review reads the same values, so Undo on a template leaves a reminder that an agent had set before, and it comes back with the others.
11. A new note doesn't copy them. It also doesn't copy the pin.

**Links, history, search, export, media**

12. A template's links and mentions aren't indexed, and it has no backlinks or mentions of its own. The new notes' links are indexed as usual.
13. A new note has a fresh history with one version, named like any first version: "You on <computer>", or "<agent> · agent edit", with the size "created". There is no "from template" label. Typing within five minutes joins that version. The template's own history isn't copied and isn't touched.
14. `template:yes` is the only value with a meaning. Typed in All Notes, or in the iPhone's search, it shows templates too.
15. Both the one-off and the mirrored Markdown export skip templates.
16. The new note points at the same image and recording files, so the template's recognised text and transcripts for them are copied along and nothing is recognised twice.

**Filling in**

17. The text is read once, from left to right. Only the four exact names count: `{{ title }}`, `{{Date}}` and `{{date:…}}` stay as written. A title that contains `{{date}}` is inserted as it is and not filled in again.
18. Every `{{cursor}}` is removed and the first one's position is returned. With none, the apps put the cursor at the end of the text.
19. In a template's own title, `{{title}}` and `{{cursor}}` become nothing and the result is trimmed. In the text, `{{title}}` becomes the new note's title.
20. The core still takes the date and time as text, as the spec says, though it now knows the clock and zone (reminders added them). The journal needs to pass another day. The Swift and TypeScript apps use their existing `localTime` helpers, which give Gregorian digits in every locale. For agents the core uses its own clock.

**Today's Note**

21. The setting is `settings.daily_template` in the workspace document, as `agents_see_personal` is.
22. "The newest if several" is the one created last. Two devices that each make today's note offline end up with two notes, and all devices then open the same one. A locked note with that title counts, and opens locked.
23. From the menu bar extra there is no selected notebook, so the note goes to Inbox, or where ruling 9 says.

**Apps**

24. The iPhone is in scope through shared rules §8. Its Settings gets the daily template too: the setting belongs to the vault, and the phone may be the only device.
25. **Today's Note** stays in the new-note menu when there are no templates. The spec says the menu then shows "only Blank Note and Manage Templates…". That is read as "no template entries", because on the iPhone this menu is the only way to Today's Note.
26. In the Templates view, ⌘N makes a template, so there the menu's first item reads **Blank Template** and File › New Note reads **New Template**.
27. The Tauri app has no Templates view, Note menu or Settings screen. Templates are a group in the notes tree, whose + makes a template and whose foot holds the daily template picker. ⌘N always makes a note. Make Template is in the info panel. With a template open, new notes go to Unfiled. In the palette there is one "New Note from Template: <title>" per template instead of a second step.
28. The Tauri app gets Ctrl/⌘+Shift+D and no template number keys. Shared rules §7 lists them for the Mac, and Ctrl+Alt+digit is how many keyboards on Windows and Linux type `{` and `}`.

## Global Constraints

- Floors: macOS 15 and iOS 18. The apps are unsigned.
- Offsets that cross into Swift or TypeScript are UTF-16. `vault.lock` keeps one writer.
- Nothing from a locked note reaches the index, an agent, the export or a log.
- Templates "don't appear in notebook lists, Inbox, search results (unless searching inside Templates), backlinks, unlinked mentions, Spotlight, or export", nor in All Notes, tag and status lists, "Edited by agents", notebook counts, recent notes, `[[` completion or link opening. Trashed templates show in the Trash.
- Placeholders: `{{title}}`, `{{date}}` as `YYYY-MM-DD`, `{{time}}` as 24-hour `HH:MM`, `{{cursor}}`. They are filled inside code too.
- Templates are ordered by title, ignoring case, with an untitled one as "Untitled". ⌥⌘1–9 follow that order.
- Mac shortcuts: ⌥⌘1–9 new note from template, ⇧⌘D Today's Note, ⌘N a template in the Templates view.
- Exact copy:
  - Menus: "Make Template", "Stop Using as Template", "New Note from Template", "Today's Note", "Blank Note", "Blank Template", "New Template", "From template", "Manage Templates…", "New Note from This".
  - Banner on the Mac and in Tauri: "This is a template. New notes made from it copy its text, tags and status, and fill in {{date}}, {{time}}, {{title}} and {{cursor}}." On the iPhone: "This is a template. New notes start with a copy of it."
  - List: "Templates", "1 template", "N templates", "Search Templates".
  - Empty: "No templates", then "Make any note a template from Note › Make Template" (Mac), "Make any note a template from More › Make Template" (iPhone), or "Make any note a template with Make Template in its Info panel" (Tauri).
  - Setting: "Daily note template", "Blank", "Blank (template missing)".
  - Errors: "A locked note can't be a template", "Stop using this note as a template before locking it", "A template can't have a reminder or a due date", "That note isn't a template".
  - To an agent: "No template called “X”. Templates: A, B" or "No template called “X”. There are no templates."
- Chips are blue on a light blue background: `#2550b8` on `#e3ecfc` in light mode, `#a9c6ff` on `#2f3d55` in dark mode. The text stays plain, editable characters.
- Tests use temporary data folders with the keychain off, and no network: sync tests use `FolderStore`. No test touches the user's real vault or the OS keychain.
- iPhone tests run only through `apple/scripts/phone-test.sh`, which makes and deletes its own simulator. Never pass `-destination` or use an existing simulator.
- After adding Swift files run `xcodegen --spec apple/project.yml --quiet`. `apple/scripts/build-core.sh` regenerates `waymark_core_ffi.swift`: commit it with the FFI change. Run `apple/scripts/build-core.sh --ios` before iPhone work.
- `docs/design/` is read only.
- Commit trailers on every commit:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **A Personal template used with no notebook chosen:** ⇧⌘D in All Notes, the menu bar, an agent. The new note stays in Personal, where agents and the export can't read it. Tests in Tasks 3, 4 and 5.
2. **New Note from This pressed while still typing in the template.** The new note has the last words, and so does the template. Tests in Tasks 7 and 12.
3. **Changes on another device at the same time:** a template locked there, or given a reminder; the daily template trashed; today's note made on both. Nothing fires, nothing fails, and all devices open the same note. Tests in Tasks 1 and 4.
4. **Awkward text:** emoji before `{{cursor}}`, several cursors, a title that itself contains `{{date}}`, `{{{title}}}`, two templates with one title, a template with no title. Tests in Tasks 3, 5 and 7.
5. **An older Waymark, or an older `waymark-mcp`, edits a template.** The flag survives, and the template isn't back in All Notes when the new app opens. Tests in Tasks 1 and 2.

---

### Task 1: The template flag, and what a template can't have

**Files:**
- Modify:
  - `crates/core/src/model.rs`: `NoteMeta.template`;
  - `crates/core/src/note.rs`: `MetaFields::meta` and a setter (`META_KEYS` already lists `template`);
  - `crates/core/src/vault.rs`: `set_template`; the guard in `untrashed_fields`; `index_locked` and `locked_meta` also set `template: false`;
  - `crates/core/src/lock.rs`: `lock_note` refuses a template.
- Test: `crates/core/tests/vault.rs`, `crates/core/tests/lock.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Produces:
  - `NoteMeta.template: bool` with `#[serde(default)]`; when it is `true`, `due` and `reminder` are `None`;
  - `MetaFields::set_template(&self, on: bool)`: writes only a change, as `set_personal_trash` does;
  - `Vault::set_template(&mut self, id: &str, on: bool) -> Result<NoteMeta>`: `Error::Invalid` for a locked note (when `on`) and for one in the Trash.

- [ ] **Step 1: Write the failing tests.**
  - `tests/vault.rs`:
    - `the_template_flag_survives_a_reopen_and_keeps_updated_at`: `updated_at` is the same after `set_template(id, true)`; `note_with_version` gives the same version after a second identical call;
    - `a_template_shows_no_reminder_or_due_date`: a note with both, then `set_template(true)`: in `list_notes` `meta.due`, `meta.reminder`, `reminder` and `due_bucket` are `None`, and `upcoming_reminders(60, 8)` is empty; `set_reminder` and `set_due` give the "can't have" error; `set_template(false)` brings both back;
    - `a_trashed_template_comes_back_as_one`: trash, restore, `template` is still `true`; `set_template` on it while in the Trash is an error;
    - `deleting_a_notebook_trashes_its_templates`.
  - `tests/lock.rs`: `a_template_is_never_locked`: `lock_note` on a template and `set_template(true)` on a locked note give their two errors, and neither note has changed.
  - `tests/sync.rs`:
    - `making_a_template_reaches_the_other_device`: after a round, B lists it with `template: true`;
    - `a_reminder_set_elsewhere_on_a_new_template_never_fires`: A makes a template while B sets a reminder on the same note; after syncing both ways `upcoming_reminders` is empty on both;
    - `a_note_locked_here_and_made_a_template_there_is_only_locked`: on both devices `locked` is `true` and `template` is `false`, also after `remove_lock`;
    - `an_edit_by_an_older_waymark_keeps_the_flag`: import a text edit made on a bare `LoroDoc`, as `old_waymark` in `history.rs` does.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test vault --test lock --test sync`. Expected: FAIL (no method `set_template`).
- [ ] **Step 3: Implement.** `set_template` returns `meta_of(id)` when nothing changes. Otherwise it sets the flag, then `index.mark_unsent(id)`, `save_fields(id)` and `save_workspace()` (ruling 1; say in a comment that the mirror watches it).
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): a note can be a template`.

### Task 2: Keep templates out of search, links and the export

**Files:**
- Modify:
  - `crates/core/src/index.rs`: the column, `VERSION`, `upsert`, `MENTIONING`, `ids`, `search`;
  - `crates/core/src/query.rs`: `template:yes`;
  - `crates/core/src/vault.rs`: `backlinks`, `mention_title`, `link_mention`;
  - `crates/core/src/export.rs`: skip templates beside locked notes.
- Test: `crates/core/src/index.rs` and `crates/core/src/query.rs` (`#[cfg(test)]`), `crates/core/tests/search.rs`, `crates/core/tests/links.rs`, `crates/core/tests/export.rs`, `crates/runtime/tests/runtime.rs`

**Interfaces:**
- Consumes: `NoteMeta.template`, `Vault::set_template`.
- Produces:
  - `notes.template INTEGER`, with the comment `-- NULL in a row an older build wrote`, and `VERSION` one higher;
  - `Query.template: bool`, `true` only for `template:yes`; any other value is dropped, as for the other qualifiers;
  - `Vault::search` returns only templates with `template:yes`, and none without it. `list_notes` still returns them.

- [ ] **Step 1: Write the failing tests.**
  - `query.rs`: `parses_template_yes`: `template:yes bug` gives `template == true` and the term `bug`; `template:no` and `template:` give `false` and no term.
  - `index.rs`: `a_row_an_older_build_wrote_is_read_again`: after `older_put`, the second list from `ids()` has its id; after `put`, it hasn't.
  - `tests/search.rs`:
    - `templates_are_found_only_when_asked_for`: a note and a template that both say "deploy": `deploy` finds the note, `template:yes deploy` the template, `template:yes` every untrashed template, and `template:yes tag:bug` narrows them;
    - `an_older_builds_row_for_a_template_is_put_right_at_open`: set the row's `template` to `NULL` and remove the key from its `meta_json` with `rusqlite`, reopen: `list_notes` has `template: true` and `deploy` doesn't find it;
    - `an_index_from_before_templates_is_rebuilt`: a file with `user_version` 4 and no `template` column opens, and `template:yes` finds the template.
  - `tests/links.rs`: `a_template_is_neither_source_nor_target`: a template that links `[[Beta]]` and says "Alpha" is in no `backlinks` or `unlinked_mentions`; its own two lists are empty although another note names it; `link_mention` from it returns `false` and its text is unchanged; after `set_template(false)` all of these appear.
  - `tests/export.rs`: `templates_are_not_exported`.
  - `crates/runtime/tests/runtime.rs`: `mirror_drops_a_note_once_it_is_a_template`, as `mirror_drops_a_note_once_it_is_locked` does.
- [ ] **Step 2:** Run `cargo test -p waymark-core` and `cargo test -p waymark-runtime mirror`. Expected: FAIL.
- [ ] **Step 3: Implement.** `ids()` reads `SELECT id FROM dirty UNION SELECT id FROM notes WHERE template IS NULL`. Conditions are written `n.template IS NOT 1`, so a `NULL` counts as a note. `upsert` writes no `links` rows for a template.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): templates stay out of search, links and the export`.

### Task 3: A new note from a template

**Files:**
- Create: `crates/core/src/templates.rs`, `crates/core/tests/templates.rs`
- Modify: `crates/core/src/lib.rs` (`mod templates; pub use templates::*;`), `crates/core/src/vault.rs` (`create_complete_note` becomes a call to `create_complete_note_as(n, None)`; `personal_home` and `is_private` as they are)

**Interfaces:**
- Consumes: Task 1.
- Produces:
  ```rust
  #[derive(Serialize, Clone, Debug, PartialEq, Eq)]
  #[serde(rename_all = "camelCase")]
  pub struct OpenedNote { pub id: String, /** UTF-16, in the new text */ pub cursor: Option<u32>, /** false: it was there already */ pub created: bool }

  fn fill(text: &str, title: &str, date: &str, time: &str) -> (String, Option<u32>);

  /// A template filled in, not saved yet.
  pub(crate) struct Filled { pub(crate) note: NewNote, pub(crate) cursor: Option<u32>, pub(crate) media: Vec<(String, MediaText)> }

  impl Vault {
      pub(crate) fn from_template(&mut self, template_id: &str, title: Option<&str>, notebook_id: Option<&str>, date: &str, time: &str) -> Result<Filled>;
      pub(crate) fn create_filled(&mut self, f: &Filled, agent: Option<&str>) -> Result<String>;
      pub(crate) fn create_complete_note_as(&mut self, n: &NewNote, agent: Option<&str>) -> Result<NoteMeta>;
      pub fn new_from_template(&mut self, template_id: &str, title: Option<&str>, notebook_id: Option<&str>, date: &str, time: &str) -> Result<OpenedNote>;
  }
  ```
  An empty `title` counts as none. A note that isn't an untrashed template (locked ones included) gives "That note isn't a template".

- [ ] **Step 1: Write the failing tests.**
  - `templates.rs`, for `fill` with the title `T`, date `2026-12-26` and time `09:05`:
    - `fills_the_four_names`: `# {{title}} {{date}} {{time}}` gives `# T 2026-12-26 09:05`, also inside `` ` `` and a fence;
    - `leaves_the_rest_as_written`: `{{ title }} {{Date}} {{date:YYYY}} {{name}} {{ }} {{{{`;
    - `braces_around_a_name_stay`: `{{{title}}}` gives `{T}`;
    - `what_was_filled_in_is_not_filled_again`: the title `{{date}} {{cursor}}` appears as it is, and the cursor is `None`;
    - `the_cursor_is_the_first_one_in_utf16`: `👋 {{title}} {{cursor}}x{{cursor}}` gives `👋 T x` and `Some(5)`.
  - `tests/templates.rs`:
    - `a_new_note_copies_text_tags_and_status_only`: from a pinned template with stored due date and reminder; the new note has the tags and status, `pinned`, `template` and `agent` are `false`, `due`, `reminder` and `source` are `None`, and both dates are the test clock's;
    - `without_a_title_the_templates_is_filled_in`: `{{date}} standup {{title}}` gives the title "2026-12-26 standup", and the text's `{{title}}` is the same;
    - `a_new_note_has_one_version_of_its_own`: with `set_device_name("Test Mac")`, `history` has one entry with that device, `agent` and `import` `None`, and `removed == 0`; the template's history has as many as before;
    - `a_personal_templates_note_stays_personal`: with no notebook it goes to the template's; with a work notebook it goes there; when the template's notebook was deleted on another device it goes to "Personal"; after each of the two cases without a chosen notebook, `is_private` holds and the export skips it;
    - `only_a_live_template_can_be_used`: a plain, a trashed, a locked and an unknown id each give an error, and no note is made;
    - `recognised_text_comes_along`: a template with an image that has text: the new note finds it by search, and `missing_media_text` is empty.
- [ ] **Step 2:** Run `cargo test -p waymark-core templates`. Expected: FAIL.
- [ ] **Step 3: Implement.** `fill` walks the template once. At each `{{` it compares with the four exact names, and otherwise copies one character on. `media` holds only entries whose file the filled text still references; `create_filled` writes them with `set_media_text` after the note.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): new notes from a template`.

### Task 4: The daily note

**Files:**
- Modify: `crates/core/src/workspace.rs` (`settings.daily_template`, beside `agents_see_personal`), `crates/core/src/templates.rs`
- Test: `crates/core/tests/templates.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Consumes: Task 3.
- Produces, on `Vault`:
  - `daily_template(&self) -> Option<String>`: the id as stored, also when that note is no longer a usable template;
  - `set_daily_template(&mut self, id: Option<&str>) -> Result<()>`: `Some` must be a live template ("That note isn't a template");
  - `daily_note(&mut self, date: &str, time: &str, notebook_id: Option<&str>) -> Result<OpenedNote>`: for any day. The date must be exactly `YYYY-MM-DD` and exist, else `Error::Invalid`;
  - a private `find_daily(&self, date: &str) -> Result<Option<String>>`.

- [ ] **Step 1: Write the failing tests.**
  - `tests/templates.rs`:
    - `todays_note_is_made_once`: the first call has `created == true`, the title `2026-12-26`, the filled text and the cursor; the second has the same id, `created == false` and `cursor == None`;
    - `the_last_created_of_several_opens`: a template, a trashed note and "2026-12-26 notes" with that date are not candidates;
    - `without_a_usable_template_it_is_blank`: no setting, the template trashed, its flag taken off, and purged: each gives an empty text and no error, and `daily_template()` still has the id in the last three;
    - `any_day_works_and_a_bad_one_does_not`: `2026-12-01` works; `2026-13-01`, `20261226`, `26-12-2026` and an empty string are errors and make no note;
    - `a_locked_daily_note_is_opened_not_doubled`: with the key away;
    - `a_personal_daily_template_keeps_the_note_personal`: with no notebook;
    - `only_a_template_can_be_the_daily_one`.
  - `tests/sync.rs`: `two_devices_open_the_same_daily_note`: both make it offline with the clock a minute apart, sync, and `daily_note` gives the same id on both; the daily template's id has synced too.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test templates --test sync`. Expected: FAIL.
- [ ] **Step 3: Implement.** `find_daily` goes through `list_notes`: `// ponytail: reads every summary; add a title column if ⇧⌘D gets slow`. Ties on `created_at` go to the larger id, so every device agrees.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): today's note and the daily template`.

### Task 5: Agents

**Files:**
- Modify: `crates/core/src/tools.rs`, `crates/runtime/src/lib.rs` (`READ_ONLY_TOOLS` gains `list_templates`)
- Test: `crates/core/tests/tools.rs`, `crates/mcp/tests/stdio.rs` (both count 10 tools: now 11)

**Interfaces:**
- Consumes: Task 3 (`from_template`, `create_filled`) and `mark_agent`.
- Produces:
  - `list_templates {}`: one line per template, by title: `- <title> (id: <id>)`, or "No templates.". It skips what `hidden_from_agents` hides;
  - `create_note` with an optional `template`: a title, ignoring case and surrounding spaces. `body` is added after the template's text on a new line, `tags` are added to its tags, `status` replaces its status (`none` clears it). The reply stays `Created note <id>`, which the runtime reads. Of two templates with one title it takes the one edited last;
  - `read_note` adds the line `template: yes` for a template;
  - the descriptions of `search_notes` (`template:yes` searches templates), `create_note` and `list_templates` say so.

- [ ] **Step 1: Write the failing tests** in `tests/tools.rs`.
  - `an_agent_makes_a_note_from_a_template`: `template: " bug REPORT "`, with a title, body, tags and status: the text is the filled template, a line break and the body; the tags are both sets; the status is the agent's; the note has one version, by the agent; it is marked, and `undo_agent_edit` moves it to the Trash;
  - `an_agent_keeps_the_templates_status_unless_told`: without `status` it is the template's, with `none` it is empty;
  - `an_unknown_template_lists_the_others`: the exact error text, with and without templates; no note is made, and a missing `notebook` isn't created either;
  - `personal_templates_are_hidden_from_agents`: they aren't in `list_templates`, `template:yes`, the error's list or `read_note`, and `create_note` can't use them; with `set_agents_see_personal(true)` it can, and with no `notebook` the note lands in the template's notebook;
  - `searching_skips_templates_unless_asked`, and `reading_a_template_says_so`;
  - `an_agent_cannot_give_a_template_a_reminder_or_due_date`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tools`. Expected: FAIL.
- [ ] **Step 3: Implement.** Find the template before anything is created. Add the body, tags and status to `Filled.note` and create it once, so that the note has one version. The date and time come from `clock()`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): agents list templates and make notes from them`.

### Task 6: FFI bridge

**Files:**
- Modify: `crates/ffi/src/lib.rs`, `apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift` (generated)
- Test: `crates/ffi/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 1, 3 and 4.
- Produces: `NoteMeta.template: bool` with `#[uniffi(default = false)]`, a record `OpenedNote { id: String, cursor: Option<u32>, created: bool }`, and on `Session`:
  - `set_template(id: String, on: bool) -> NoteMeta`;
  - `new_from_template(template_id: String, title: Option<String>, notebook_id: Option<String>, date: String, time: String) -> OpenedNote`;
  - `daily_note(date: String, time: String, notebook_id: Option<String>) -> OpenedNote`;
  - `daily_template() -> Option<String>`, `set_daily_template(id: Option<String>)`.

- [ ] **Step 1: Write the failing test** `templates_cross_the_bridge`: make a template, a note from it (the cursor and filled text arrive), choose it as the daily one, and call `daily_note` twice: `created` is `true`, then `false`. `lock_note` on the template is `WaymarkError::Invalid`.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi --test session`. Expected: FAIL.
- [ ] **Step 3: Implement,** then run `apple/scripts/build-core.sh`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(ffi): templates and the daily note`.

### Task 7: WaymarkKit

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Templates.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/TemplateTests.swift`
- Modify:
  - `Sidebar.swift`: `SidebarItem.templates`, `matches`, `noteCount`;
  - `Library.swift`: `dailyTemplate` read in `refresh()`; `noteTitles` and `recentNotes` skip templates;
  - `Browser.swift`: `visibleNotes`, `scope()`, `createNote()`, `openNote(titled:)`, and the calls below;
  - `Spotlight.swift`: `run()` skips templates;
  - `MarkdownStyle.swift`: `MDStyle.placeholder` and `placeholderRuns`;
  - `apple/Waymark/Style.swift`, `apple/WaymarkPhone/LibraryView.swift` (`SidebarItem.title`: "Templates") and both themes, so that the new cases compile.

**Interfaces:**
- Consumes: Task 6; `localTime(_:in:)` from `Reminders.swift`, split at "T" into date and time.
- Produces:
  ```swift
  // Templates.swift
  public struct CaretStart: Equatable, Sendable { public let at: Int?; public let focus: Bool }   // at nil: the end of the text
  extension Library {
      public var templates: [NoteSummary]                          // untrashed, by title, then id
      public var dailyTemplateMissing: Bool                        // set, but no template has that id
      public func setDailyTemplate(_ id: String?) async
      public func todaysNote(in notebook: String?, now: Date = .now) async -> String?   // opens or makes it; nil: failed, and reported
      public func takeCaret(_ id: String) -> CaretStart?           // once, for the editor of a note just made
      public func takeTitleFocus(_ id: String) -> Bool             // once, for its title field
  }
  // Library.swift
  public private(set) var dailyTemplate: String?
  // Browser.swift
  public func show(_ id: String) async                             // selects the note, in a list that has it
  public func newNote(from templateId: String) async
  public func openTodaysNote() async
  public func setTemplate(_ on: Bool) async                        // the selected note
  // MarkdownStyle.swift
  public func placeholderRuns(_ text: String, in range: NSRange) -> [StyleRun]   // all `.placeholder`
  ```
  - `matches`: a template is in `.templates` and, when trashed, in `.trash`, and in no other list. `noteCount`, for the delete dialog, counts templates too.
  - `visibleNotes` for `.templates` is `library.templates`, whatever the sort. While searching in `.allNotes` or everywhere, every untrashed result shows, so a typed `template:yes` works.
  - `newNote(from:)` and `openTodaysNote()` call `library.drain()` first, and use the selected notebook or none. After `newNote(from:)` the title is focused and the cursor waits in the text. After a daily note is made, the text is focused at the cursor. One that was there already opens as any note does.
  - `createNote()` in `.templates` makes an empty template with no notebook, and stays in that list.
  - `show(_:)`: the current list if it has the note, else Templates, Trash or All Notes, with the search cleared.

- [ ] **Step 1: Write the failing tests** in `TemplateTests.swift` (`tempVault`, `openLibrary`, `settle`, `agentCall` as in `AgentReviewTests.swift`).
  - `templatesAreOnlyInTheirOwnList`: a tagged, active, agent-marked template in a notebook: `matches` is true for `.templates` alone; it counts in `noteCount`; it isn't in `noteTitles` or `recentNotes`, and `openNote(titled:)` returns `false`; trashed, it is in `.trash` only;
  - `templatesAreSortedByTitle`: "beta", "Alpha", an untitled one, and two called "Same": the order is stable across refreshes and ignores the pin;
  - `templatesSearchStaysInsideTemplates`; `templatesTypedQualifierWorksInAllNotes`;
  - `templatesNewNoteHasTheWordsJustTyped`: `type(text:in:)` in the template without waiting, then `newNote(from:)`: both notes have the last words;
  - `templatesNewNoteStartsWithTitleAndCursor`: `takeTitleFocus` is `true` once, then `false`; `takeCaret` gives the UTF-16 offset once; with no `{{cursor}}` `at` is `nil`;
  - `templatesNewNoteGoesToTheSelectedNotebook`, and from `.templates` to no notebook, with the list changing to one that shows it;
  - `templatesBlankInTheirListIsATemplate`;
  - `templatesTodaysNoteIsMadeOnce`: for `now` at 23:59 and 00:01 in the device's zone, two notes with different titles; a second call at the same time opens the first note and leaves no caret;
  - `templatesDailySettingShowsWhenMissing`: trash the template: `dailyTemplateMissing` is `true` and Today's Note is blank; restore it: `false`;
  - `templatesLeaveSpotlightAndComeBack`, with the fake index of `SpotlightTests.swift`: gone after `setTemplate(true)`, back after `setTemplate(false)`, although `updatedAt` is the same;
  - `templatesNeverScheduleAReminder`: a note with a reminder becomes a template: `FakeNotificationCenter` has nothing pending for it;
  - `placeholdersAreFoundInsideCodeToo`: ranges for the four names in text with an emoji, a code span and a fence, and none for `{{date:X}}`.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter 'templates|placeholders'`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): templates, notes made from them and today's note`.

### Task 8: Mac app: editing a template

**Files:**
- Create: `apple/Waymark/TemplateBar.swift`
- Modify:
  - `apple/Waymark/NoteDetailView.swift`: the banner, the title field's focus, and the toolbar;
  - `apple/Waymark/Editor/StyledEditor.swift`: `isTemplate: Bool = false` and the starting cursor;
  - `apple/Waymark/Editor/Theme.swift`: `.placeholder`.

**Interfaces:**
- Consumes: `newNote(from:)`, `takeCaret`, `takeTitleFocus`, `placeholderRuns`.
- Produces: `TemplateBar(browser: Browser, id: String)`.

- [ ] **Step 1: Build it.**
  - The banner stands above the title, as wide as the text column, in the mockup's colours (`#eaf1fd` light, `#2a3a52` dark), with the names in a monospaced font and **New Note from This** on the right. It is hidden for a template in the Trash.
  - Chips: after the Markdown runs, `placeholderRuns` for the same range when `isTemplate`, in the monospaced font with the chip colours. Restyle everything when the flag changes.
  - A note just made: `takeCaret` sets the selection, and with `focus` the text view becomes first responder once it is in the window. `takeTitleFocus` focuses the title with all of it selected, so typing replaces it (`TextField(_:text:selection:)` exists at our floors).
  - For a template the toolbar has no Lock Note, Due Date or Remind Me, and the More menu has "Stop Using as Template". For other notes it has "Make Template", off for a locked or trashed one.
- [ ] **Step 2:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. Expected: no errors.
- [ ] **Step 3: Check by hand** with `--data-dir` set to a scratchpad vault, after telling the user that a window will open:
  - make a note with `# Bug: {{title}}`, a list and a fence with `{{date}}` a template: chips and banner appear, and go again with Stop Using as Template;
  - type inside a chip, undo, and copy it: the characters are plain;
  - New Note from This: the title is selected, Tab goes to the text, and the cursor is where `{{cursor}}` was;
  - light and dark, narrow and full line width.

  Save screenshots in the scratchpad.
- [ ] **Step 4: Commit** `feat(mac): template banner and placeholder chips`.

### Task 9: Mac app: the Templates list, menus and setting

**Files:**
- Create: `apple/Waymark/TemplateMenu.swift` (the template entries that the toolbar and File menus share)
- Modify:
  - `apple/Waymark/SidebarView.swift`, `apple/Waymark/NoteListView.swift`, `apple/Waymark/States/States.swift`;
  - `apple/Waymark/Commands.swift`, `apple/Waymark/Capture/MenuBarMenu.swift`, `apple/Waymark/RootView.swift` (`openRequest` uses `browser.show`);
  - `apple/Waymark/Settings/SettingsView.swift` (`GeneralPane`), `apple/Waymark/HelpWindow.swift`.

**Interfaces:**
- Consumes: Task 7.
- Produces: `TemplateMenu(browser: Browser)`: the templates, the first nine with ⌥⌘1–9, then a divider and "Manage Templates…", which selects `.templates`.

- [ ] **Step 1: Build it** as in `MacTemplates.dc.html`:
  - Sidebar: "Templates" with its count, after "Edited by agents".
  - List: "N templates" under the title, and the empty text from Global Constraints with a button that makes a template. The row menu has Make Template or Stop Using as Template, and no Remind Me or Due Date for a template.
  - New-note button: a click makes a note as now, and its arrow opens Blank Note ⌘N, "From template" with the templates, Today's Note ⇧⌘D and Manage Templates… (`Menu` with a `primaryAction`). With no templates there is no "From template" heading.
  - File menu after New Note: "New Note from Template" (a submenu) and "Today's Note" ⇧⌘D. In the Templates view New Note reads "New Template" and the menu's Blank Note reads "Blank Template".
  - Note menu after Pin: Make Template or Stop Using as Template, off without a note and for a locked or trashed one. Lock Note, Remind Me… and Due Date… are off for a template.
  - Menu bar extra: "Today's Note" under New Quick Note: `todaysNote(in: nil)`, then `openRequest` and the main window.
  - Settings › General: a "Daily note template" picker with Blank and the templates, plus "Blank (template missing)" while `dailyTemplateMissing`. Under it: "Used by Today's Note. It follows you to your other devices."
  - Help window: ⇧⌘D, ⌥⌘1–9 and the four placeholders.
- [ ] **Step 2:** Run the build from Task 8, Step 2, and `swift test --package-path apple/WaymarkKit`. Expected: no errors, PASS.
- [ ] **Step 3: Check by hand** in the scratchpad vault, after telling the user:
  - with no templates: the menu, the empty list, ⌘N there;
  - with ten templates: ⌥⌘1 and ⌥⌘9 make the first and the ninth, and the menus show the same order; renaming one moves it;
  - ⌘1 to ⌘3 still make headings, and ⇧⌥⌘D still opens Due Date;
  - ⇧⌘D twice opens one note, also from the menu bar with the window closed;
  - set a daily template, trash it, look at Settings, restore it;
  - delete a notebook that holds a note and a template: the dialog says 2 notes.

  Save screenshots in the scratchpad.
- [ ] **Step 4: Commit** `feat(mac): templates list, new-note menu and today's note`.

### Task 10: iPhone

**Files:**
- Create: `apple/WaymarkPhoneUITests/TemplateTests.swift`
- Modify:
  - `apple/WaymarkPhone/LibraryView.swift`: the Templates row after "Edited by agents", and `NewNoteButton`;
  - `apple/WaymarkPhone/NoteListView.swift`, `apple/WaymarkPhone/States.swift`: count text, empty text, no sort menu, row menu;
  - `apple/WaymarkPhone/NoteView.swift`: the banner, the title's focus and the More menu;
  - `apple/WaymarkPhone/Editor/PhoneEditor.swift`, `Editor/PhoneTheme.swift`: chips and the starting cursor;
  - `apple/WaymarkPhone/Settings/SettingsView.swift`: the "Daily note template" picker.

**Interfaces:**
- Consumes: Task 7; `NoteView.open` for the note that New Note from This made.
- Produces: `NewNoteButton(browser: Browser, blank: () async -> Void, opened: (String) -> Void)`: a `Menu` whose `primaryAction` is `blank`. Its label stays "New Note", which the existing UI tests tap.

- [ ] **Step 1: Write the failing UI tests.** Seed the notes through `VaultStore`, as `LockedNoteTests.seedNotebooks` does.
  - `testHoldingNewNoteMakesANoteFromATemplate`: hold the button in the Library, choose "Bug report": the title field is focused and the text has today's date in place of `{{date}}`;
  - `testTappingNewNoteStillMakesABlankNote`: no menu shows;
  - `testATemplateHasABannerAndNoLockOrReminder`: open Templates, then one: the banner's text is there, and More has "Stop Using as Template" and neither "Lock Note", "Remind Me…" nor "Due Date…"; **New Note from This** opens a new note, and Back returns to the template;
  - `testMakeTemplateMovesANoteToTemplates`: through More; the note is gone from Inbox and in Templates;
  - `testTodaysNoteUsesTheTemplateFromSettings`: pick the daily template in Settings, hold New Note, choose Today's Note: its text is there; going back and choosing it again opens the same note.
- [ ] **Step 2:** Run `apple/scripts/build-core.sh --ios && xcodegen --spec apple/project.yml --quiet && apple/scripts/phone-test.sh -only-testing:WaymarkPhoneUITests/TemplateTests`. Expected: FAIL.
- [ ] **Step 3: Implement** as in screens 5 and 6. The menu is Blank Note, Today's Note, a divider, the templates, a divider, Manage Templates…. The banner stands above the title with a full-width **New Note from This**. Chips and cursor work as on the Mac (Task 8).
- [ ] **Step 4:** Run `apple/scripts/phone-test.sh`. Expected: `** TEST SUCCEEDED **`, and `xcrun simctl list devices | grep waymark-test` prints nothing afterwards.
- [ ] **Step 5: Commit** `feat(phone): templates and today's note`.

### Task 11: Tauri commands

**Files:**
- Modify: `app/src-tauri/src/commands.rs`, `app/src-tauri/src/lib.rs` (handlers), `app/src/api.ts`
- Test: `app/src-tauri/tests/ipc.rs`

**Interfaces:**
- Consumes: Tasks 1, 3 and 4.
- Produces, as commands and as `api` calls:
  - `set_template { id, on }` → `NoteMeta` (through `accept`, like the app's other edits); `api.setTemplate`;
  - `new_from_template { templateId, title, notebookId, date, time }` and `daily_note { date, time, notebookId }` → `OpenedNote`. `api.newFromTemplate(templateId, notebookId)` and `api.dailyNote(notebookId)` pass `title: null` and fill the date and time from `localTime(new Date())`;
  - `daily_template` → `string | null`, `set_daily_template { id }`; `api.dailyTemplate`, `api.setDailyTemplate`;
  - TypeScript: `NoteMeta.template?: boolean` and `OpenedNote { id: string; cursor: number | null; created: boolean }`.

- [ ] **Step 1: Write the failing test** `template_commands_take_camel_case_args` in `ipc.rs`: make a template, a note from it with `notebookId: null` (`cursor` and `created` arrive), and the daily note twice; `lock_note` on the template answers "Stop using this note as a template before locking it".
- [ ] **Step 2:** Run `cargo test -p waymark-app --test ipc`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): template and daily note commands`.

### Task 12: Tauri frontend

**Files:**
- Create: `app/src/lib/templates.ts` (+ `templates.test.ts`), `app/src/components/Sidebar.test.tsx`, `app/src/components/InfoPanel.test.tsx`
- Modify:
  - `app/src/App.tsx`: the split into notes and templates, the new calls, `onKey`, palette, footer count;
  - `app/src/components/Sidebar.tsx`: the Templates group and the menu beside New note;
  - `app/src/components/EditorPane.tsx`: banner, chips, starting cursor, `wikiSource`;
  - `app/src/components/InfoPanel.tsx`: Make Template or Stop Using as Template beside Lock Note;
  - `app/src/test/fakeVault.ts`: the five commands, and `search` with `template:yes`;
  - `app/src/App.test.tsx`.

**Interfaces:**
- Consumes: Task 11, `saves.flush`.
- Produces:
  - `templates.ts`: `splitTemplates(notes: NoteSummary[]): { notes: NoteSummary[]; templates: NoteSummary[] }`, with templates by title and then id, and `placeholderChips: Extension` (a `MatchDecorator` for the four names, class `cm-placeholder`);
  - `Sidebar` props `templates: NoteSummary[]`, `dailyTemplate: string | null`, `onDailyTemplate(id: string | null)`, `onNewFrom(id: string)`, `onNewTemplate()`, `onToday()`. Its `notes` and `byBook` no longer hold templates;
  - `EditorPane` props `template: boolean`, `onNewFromThis?: () => void`, `takeStart?: (id: string) => { cursor: number | null; title: boolean } | undefined`.

- [ ] **Step 1: Write the failing tests.**
  - `templates.test.ts`: `splitTemplates` order and split; the chips' ranges, with none for `{{date:X}}`.
  - `Sidebar.test.tsx`: a template shows only under Templates; the group's empty text; the menu beside New note calls `onNewFrom`, `onToday` and `onNewNote`, and Manage Templates… opens the group; the daily picker shows "Blank (template missing)" for an unknown id and calls `onDailyTemplate`.
  - `InfoPanel.test.tsx`: Make Template calls `set_template`; a template has no Remind Me, Due date or Lock Note, and a locked note has no Make Template.
  - `App.test.tsx`:
    - New Note from This first saves typing held for the template (`apply_edit` comes before `new_from_template`), passes `notebookId: null`, focuses the title, and puts the cursor at the returned offset;
    - Ctrl+Shift+D calls `daily_note` once and opens the note; Ctrl+Shift+Alt+D doesn't;
    - the palette has "New Note from Template: Bug report" and "Today's Note";
    - after Make Template, the note leaves its notebook in the tree and the footer count;
    - `[[` with nothing typed offers no template.
- [ ] **Step 2:** Run `cd app && pnpm test -- templates Sidebar InfoPanel App`. Expected: the new tests FAIL. Run the suite before changing anything, to know which `App.test.tsx` errors are already on `main`.
- [ ] **Step 3: Implement.**
  - The menu beside New note is a native `<select>` that resets itself, as the Snooze menu is.
  - `onSaved`'s `moved` check includes `template`, so the lists load again. Notes, badges and the reminder groups use the split list; titles and tabs use all notes.
  - Chips sit in a `Compartment`, switched when `template` changes. The banner is above the title.
  - Opening a template opens the Templates group in the tree. The Outline tab doesn't show `LinksSection` for a template.
  - The daily template is read with the other settings, and again on `waymark://synced`.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS, apart from the errors noted in Step 2.
- [ ] **Step 5: Commit** `feat(tauri): templates and today's note`.

### Task 13: Docs and full suite

**Files:**
- Modify:
  - `README.md`: a section "Templates and Today's Note" after "Version history", a line in "Features", and the agents' line, which now has eleven tools;
  - `docs/architecture.md`: `templates.rs`;
  - `docs/superpowers/specs/2026-12-22-templates-design.md`: "Calls made while building" from the Rulings above and any made during the build.

- [ ] **Step 1: Write the README section.**
  - How to make a template and use one in each app; the four placeholders; what is copied and what isn't; the shortcuts.
  - Today's Note: how it finds the note, and the daily template setting.
  - What templates are left out of, and `template:yes`.
  - Agents: `list_templates`, `create_note` with `template`, and that Personal templates are hidden with Personal.
  - **Known limits:**
    - update Waymark on every device, and `waymark-mcp` with it: an older one shows templates as ordinary notes, also to agents and in its export, and an older app ignores `template` when an agent asks for one;
    - a locked note can't be a template;
    - a template hides its reminder and due date until you stop using it as one;
    - two devices that each make today's note while offline make two;
    - a mirrored export folder on another computer drops a note you made a template at its next export there.
  - **Check by hand:** the lists from Tasks 8 and 9, and the same for the Windows and Linux app, with typing `{` and `}` on a keyboard that uses AltGr.
- [ ] **Step 2: Run every suite:**
  - `cargo test --workspace` and `cargo clippy --workspace -- -D warnings`;
  - `apple/scripts/build-core.sh`, then `swift test --package-path apple/WaymarkKit`;
  - `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`;
  - `apple/scripts/build-core.sh --ios`, then `apple/scripts/phone-test.sh`;
  - `cd app && pnpm test && pnpm build`.

  Expected: all pass, apart from any `App.test.tsx` errors already on `main`.
- [ ] **Step 3: Commit** `docs: templates and today's note`.
