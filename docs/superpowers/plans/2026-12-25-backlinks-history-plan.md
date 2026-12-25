# Backlinks and note history Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every note shows the notes that link to it with `[[its title]]` and the notes that only mention its title, with a button that turns a mention into a link. Every note also has a version history: who changed the text, when, and by how much, with the old text to read, copy or restore.

**Architecture:** Both features live in `crates/core`. Links go into a new `links` table in the SQLite index, filled wherever a note is indexed, so a locked note (indexed with no text) never has rows. History is read from the Loro change list. From now on each text change is dated, and a `peers` map in the note names the computer that made it; `history()` groups the changes into versions when asked. The Mac, iPhone and Tauri apps show the results through UniFFI and Tauri commands.

**Tech Stack:** Rust (`crates/core` with Loro 1.21 and SQLite FTS5, `crates/runtime`, `crates/ffi` with UniFFI), Swift (WaymarkKit, Mac AppKit/SwiftUI, iPhone SwiftUI), Tauri 2 + SolidJS (`app/`). No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-22-backlinks-history-design.md`, with `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where the two differ (§3 locked record, §4 who sees what, §7 shortcuts, §8 iPhone). The locked-note rules come from `docs/superpowers/specs/2026-12-22-personal-locked-audio-images-design.md` §2. Mockups: `docs/design/waymark/MacBacklinks.dc.html` and `docs/design/waymark/MacHistory.dc.html` (read only).

**Left out:**
- Renaming links when a note is renamed, `[[Note#Heading]]`, aliases, a graph view (spec non-goals; the rename-links design builds on this `links` table).
- Hiding templates from backlinks: templates aren't built. The templates design adds that filter.
- Any agent tool for backlinks or history: the spec adds none.
- Vim, Shortcuts, widgets, importers: not touched.

## Rulings

Decisions made without asking. Task 12 copies them into the spec's "Calls made while building".

**Dating and naming changes**

1. A text change is dated with an explicit `set_next_commit_timestamp(now / 1000)` instead of `set_record_timestamp(true)`. The stored result is the same for text, which is all history shows, and tests can set the time. Changes to the title, tags, status and so on stay undated.
2. Loro's merge interval is set to 60 seconds, not left at its default of 1,000. A merged change keeps only its first time, so with the default a break of 5 to 16 minutes, or a change of day, could not be seen. Times are therefore exact to about a minute.
3. `peers` (peer id → computer name) gets its entry in the same commit as a text change, never on open, import or a metadata edit. The name is the one already shown in the devices list. A vault opened without a name (`waymark-mcp` with no app running) writes an empty name.
4. An older Waymark's change is not always time 0: Loro gives it the time of the change it builds on. So a change counts as dated only when its time is above 0 **and** its peer is in `peers`.
5. Undated changes join the next dated change. Those before any dated change form one "Earlier" version. Those after the last dated change form a version of their own with no time and no computer.
6. An agent's text edits carry the commit message `agent:<name>` (name cut to 60 characters, as in `mark_agent`). The agent is passed with the edit, never kept in the vault, so it can't stick to the user's typing.

**Versions**

7. The author is agent + import source + computer name, not the peer id: a note edited in two sessions, or through a fork, on one computer stays one author.
8. Restoring commits with the message `restore`, which always starts a new version. The text from just before it therefore stays a version even when it was typed seconds earlier. Restoring the current text changes nothing. A note in the Trash has its history too, and restoring a version leaves it in the Trash.
9. The spec's `Version` and `restore` are named `NoteVersion` and `restore_version`: `restore_note` already means "out of the Trash".
10. `diff_lines` is the line diff that `review.rs` already has, made public. It now skips the common start and end, and above 4,000,000 table cells it shows the whole changed block as removed then added, so a huge note can't use gigabytes.
11. After the list refreshes, the chosen version is the one with the same token. If that is gone (the version grew), it is the oldest version whose time is at or after the chosen one's.

**Links**

12. Two notes with the same title both show the links to that title.
13. A mention counts only as a whole word or phrase, outside code, `[[…]]`, `[…](…)`, `![…](…)` and `http(s)://` addresses. Titles that contain `[` or `]` have no mentions, because a link can't hold them.
14. At most 200 mentions are returned, newest first; the header then says "200+". Backlinks have no limit. The apps show 20 cards of each, then **Show all**.
15. Backlinks from Personal notes show in the app, as in search. The export and agents get neither backlinks nor history.

**Locked notes**

16. Locking a note removes its `links` rows in the same write as its other index text, and the existing scrub clears them from the file. Remove Lock indexes it again. While locked it is never a backlink, a mention or something **Link** edits, even while unlocked, because none of its text is indexed.
17. A locked note can be linked to. `backlinks(locked)` works without the key: it needs only the note's title and other notes' text. The apps show the section only where the note's text shows, not beside "This note is locked".
18. History, an old version's text and restoring go through `Vault::doc`, so they answer `NoteLocked` without the key. `peers` is inside the note's own document, so it is sealed with it and is not copied into `locked_notes[id]`.
19. When a note locks, its history closes and the loaded text and links are dropped.

**Apps**

20. The iPhone is in scope. The spec names only the Mac and Tauri apps, but shared rules §8 gives the iPhone each feature as it's built, and the iPhone design puts backlinks and history in the note's info sheet.
21. The Tauri app has no note menu. **Version History…** goes in the info panel next to **Lock Note**, and in the ⌘K palette. "Under the outline" is the Outline tab.
22. ⌘-click on a card opens a new tab on the Mac only.

## Global Constraints

- Floors: macOS 15 and iOS 18. The apps are unsigned.
- Offsets that cross into Swift or TypeScript are UTF-16. `vault.lock` keeps one writer.
- Nothing from a locked note reaches the index, `links`, a snippet, an agent, the export or a log.
- "Backlinks must not slow typing or opening a note in a vault of 10,000 notes." The apps call the core off the main thread, after the note is shown.
- A link is `\[\[([^\[\]\n]+?)\]\]` outside code spans and fenced code. Titles match ignoring case and surrounding spaces. Trashed notes are neither sources nor targets. Titles under 3 characters have no mentions.
- History: 200 versions a page, newest first. A new version starts after a gap of more than 5 minutes, at a new author, and at a new local day.
- Shortcut: Version History… ⌥⌘Y (Mac).
- Exact copy:
  - "Linked from 1 note", "Linked from N notes", "Mentioned without a link · N", "Link", "Show all N";
  - Tauri with nothing to show: "No notes link here yet";
  - "Version History…" (menus), "Version History" (title), "<title> · N versions" ("N+" while older ones remain);
  - "Highlight changes since this version", "+N lines added since", "−N removed", "Show older versions";
  - "Restoring keeps today's text as a new version, so nothing is lost.";
  - "Copy Text", "Done", "Restore This Version", "No versions yet";
  - who: "You on <computer>", "You" (no name), "<agent> · agent edit", "Imported from <source>";
  - import sources: `applenotes` → "Apple Notes", `folder` → "Markdown files", others with a capital first letter;
  - size: "+N lines", "−N lines", "+N −M lines", "created" (the oldest version), "no change";
  - days: "Today", "Yesterday", else the date; with no time "Earlier" for the oldest version, "No date" for any other.
- Diff colours: use the apps' existing red and green tints, always with a sign and, for removed lines, strikethrough. Amber marks agent versions only.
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

1. **A note is locked while its text shows somewhere else:** as a card under another note, in an open history, or in the index file on disk. All three are gone after the lock, and history is refused without the key. Tests in Tasks 2, 3, 6, 9 and 11.
2. **Restore pressed seconds after typing, or with typing not saved yet.** The typed text is saved first and stays as its own version, and ⌘Z brings it back. Tests in Tasks 2 and 6.
3. **A note with mixed history:** written before this change, then edited here, by an older Waymark, by an agent, and on a computer whose clock is wrong. The list never fails or loses text, and its newest version is always the current text. Tests in Task 2.
4. **Awkward titles:** `C++`, quotes, emoji, `ÉTÉ` against `été`, two notes with one title, an empty title, a title with brackets, a title that appears only in code or in a web address. No wrong matches, no FTS error, and **Link** never breaks the text around it. Tests in Tasks 3 and 4.
5. **Size:** 10,000 notes, a note that hundreds link to, a common word as a title, a note with more than 200 versions. Everything answers without holding up typing. Tests in Tasks 2, 3 and 4.

---

### Task 1: Date and name every text change

**Files:**
- Modify:
  - `crates/core/src/note.rs`: the author, the shared `LoroDoc` set-up, and the commit of text changes;
  - `crates/core/src/vault.rs`: the device name, `doc_as`, `apply_edit_as`, and `self.clock().0` in place of `now_ms()` in `create_note`, `create_complete_note`, `apply_edit` and `apply_edit_at`;
  - `crates/core/src/sync.rs`: `hold_late_edit` (author and clock);
  - `crates/core/src/tools.rs`: `create_note` and `update_note` write the body as the agent, with the vault's clock.
- Test: `crates/core/src/note.rs` and `crates/core/src/lock.rs` (`#[cfg(test)]`)

**Interfaces:**
- Produces:
  - `#[derive(Clone, Default)] pub(crate) struct Author { pub(crate) device: String, pub(crate) agent: Option<String> }` in `note.rs`, and `NoteDoc { doc, author }`; forks copy the author;
  - `NoteDoc::by(&mut self, author: Author) -> &mut NoteDoc`;
  - `NoteDoc::complete(id: &str, new: &NewNote, now: i64, author: Author) -> NoteDoc`;
  - `NoteDoc::restore_body(&mut self, body: &str, now: i64)`: `set_body` with the message `restore`;
  - `Vault::set_device_name(&mut self, name: &str)` (public; Task 2 calls it from the runtime);
  - `Vault::doc_as(&mut self, id: &str, agent: Option<&str>) -> Result<&mut NoteDoc>`; `doc(id)` is `doc_as(id, None)`, so the author is set afresh on every call;
  - `Vault::apply_edit_as(&mut self, id: &str, changes: &[TextChange], agent: Option<&str>) -> Result<NoteMeta>`;
  - root map `peers` in each note document: peer id as a decimal string → computer name.

- [ ] **Step 1: Write the failing tests.** `T` is `1_700_000_000_000` (ms). Read the last change with `doc.get_change`.
  - `note.rs`:
    - `a_text_edit_is_dated_and_names_its_computer`: an edit at `T` by "Mac A" gives a change with timestamp `1_700_000_000`, and `peers` is `{ <peer>: "Mac A" }`;
    - `metadata_edits_name_no_computer`: `set_title`, `patch_meta`, `set_due` and `set_media_text` leave `peers` empty;
    - `an_edit_on_an_older_base_names_its_computer`: `apply_changes_at` with an older base adds the fork's peer to `peers`, with the same name;
    - `an_agents_text_edit_carries_its_name`: the message is `agent:Claude Code`, a 70-character name is cut to 60, and the change is separate from typing one second earlier;
    - `typing_joins_one_change_for_a_minute`: edits at `T`, `T + 30 s` and `T + 90 s` make two changes;
    - `an_imported_note_is_dated_and_keeps_its_message`: `complete` with `commit_message: Some("import:folder")` and `created_at` in 2019 is dated `T`.
  - `lock.rs`: `device_names_are_not_in_a_locked_notes_record`: a vault named "Mac A" edits and locks a note; the workspace document's deep value contains no "Mac A", and after unlocking the note's `peers` still has it.
- [ ] **Step 2:** Run `cargo test -p waymark-core --lib`. Expected: FAIL (`Author` not found).
- [ ] **Step 3: Implement.**
  - One private `fn loro_doc() -> LoroDoc` sets `set_change_merge_interval(60)` and is used by `uncommitted`, `empty` and `from_updates`. `from_snapshot` sets it on the loaded document. Forks inherit it.
  - One private `fn commit_text(&mut self, now: i64, message: Option<&str>)` replaces the final `touch(now)` in `set_body` and `apply_changes`, and the final commit in `complete`. It adds the missing `peers` entry, moves `updated_at` as `touch` does (not in `complete`), sets the timestamp and the message (`message`, else `agent:<name>`, else none), and commits once.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): date text changes and name the computer or agent that made them`.

### Task 2: Versions, old text, restore and the line diff

**Files:**
- Create: `crates/core/src/history.rs`, `crates/core/tests/history.rs`
- Modify:
  - `crates/core/src/review.rs`: `diff` becomes `pub fn diff_lines`;
  - `crates/core/src/lib.rs`: `mod history;`, and export `NoteVersion`, `HISTORY_PAGE`, `diff_lines`;
  - `crates/runtime/src/lib.rs`: `Runtime::open` works out the device name once, gives it to the vault before it serves agents, and passes the same one to `SyncCtl::load`;
  - `crates/core/tests/tools.rs`, `crates/core/tests/lock.rs`, `crates/runtime/tests/runtime.rs`.

**Interfaces:**
- Consumes: `peers`, commit messages, `Vault::set_device_name` and `NoteDoc::restore_body` from Task 1; `Vault::clock()` for the time zone; `reminder::date_in(ms, zone)` for the local day.
- Produces:
  ```rust
  pub const HISTORY_PAGE: usize = 200;

  #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
  pub struct NoteVersion {
      pub version: String,        // a token `NoteDoc::body_at` accepts
      pub at: Option<i64>,        // ms; None: undated
      pub device: Option<String>, // None when unknown or empty
      pub agent: Option<String>,
      pub import: Option<String>, // "applenotes", "folder", …
      pub added: u32,             // lines, against the next older version
      pub removed: u32,
  }

  impl Vault {
      pub fn history(&mut self, id: &str, before: Option<&str>) -> Result<Vec<NoteVersion>>;
      pub fn version_text(&mut self, id: &str, version: &str) -> Result<String>;
      pub fn version_changes(&mut self, id: &str, version: &str) -> Result<Vec<DiffLine>>; // old text → current text
      pub fn restore_version(&mut self, id: &str, version: &str) -> Result<NoteMeta>;
  }
  pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine>;
  ```
  - `before` is the token of the oldest version already shown.
  - An empty or malformed token, or one this note doesn't have, is `Error::Invalid("That version isn't in this note's history")`.

- [ ] **Step 1: Write the failing tests.** In `history.rs` (`#[cfg(test)]`), build notes with `NoteDoc::by` and explicit times. An older Waymark is a plain `LoroDoc` that imports the snapshot, edits `body` and commits with no options.
  - Grouping:
    - `edits_within_five_minutes_are_one_version`: 4 minutes apart gives 1, 6 minutes apart gives 2;
    - `another_computer_or_agent_starts_a_version`: "Mac A", then "Mac B", then agent "Claude Code" on "Mac B" gives 3, with `device` and `agent` set;
    - `two_sessions_on_one_computer_are_one_version`: two peers, one name, 1 minute apart gives 1;
    - `midnight_starts_a_version_in_the_vaults_zone`: 23:58 and 00:01 in `Asia/Ho_Chi_Minh` gives 2; the same instants with zone `UTC` gives 1;
    - `an_import_is_its_own_version` with `import == Some("folder")`;
    - `metadata_and_media_text_make_no_version`; `a_note_with_no_text_has_no_versions`.
  - Undated changes:
    - `history_from_before_dates_is_one_earlier_version`: 3 undated edits, then a dated one gives 2 versions, the oldest with `at`, `device` and `agent` all `None`;
    - `an_older_waymarks_edit_joins_the_next_dated_version`;
    - `an_older_waymarks_last_edit_is_a_version_with_no_time`: the newest version, `at: None`, holding the current text.
  - Text and counts:
    - `the_newest_version_is_the_current_text`: two devices, an agent and an older client edit and merge in 6 fixed orders, one device's clock a year ahead. In each order `version_text` of the newest version equals `body()`, and no version fails;
    - `a_version_holds_other_devices_edits_up_to_then`;
    - `counts_are_against_the_next_older_version`: "a\nb\nc" → "a\nB\nc\nd" is `added: 2, removed: 1`; the oldest version of a 3-line note is `added: 3`.
  - `review.rs`: `a_huge_rewrite_is_shown_as_one_block`: 3,000 lines against 3,000 different lines, sharing the first and the last, gives Same, then 2,998 Removed, then 2,998 Added, then Same.
- [ ] **Step 2: Write the failing vault tests** in `crates/core/tests/history.rs`, driving time with `set_now_for_tests`.
  - `restoring_keeps_the_text_typed_seconds_ago`: type "one", 10 minutes later "two", restore "one" 5 seconds after that. The body is "one", the newest version is "one", the next is "two", and `restore_version` moved `updated_at` but not the title or tags.
  - `restoring_the_current_text_adds_nothing`.
  - `history_pages_by_two_hundred`: 450 versions (edits 6 minutes apart) come as 200, 200 and 50 with no gaps or repeats, counts included.
  - `a_bad_version_is_an_error_not_a_panic`: `""`, `"zz"`, and another note's token, for `history(before)`, `version_text` and `restore_version`.
  - `both_devices_show_the_same_history`: two vaults named "Mac A" and "Mac B" edit in turn through a `FolderStore`. After both have synced, their `(at, device, added, removed)` lists are equal.
  - `history_survives_reopening_the_vault`.
  - In `lock.rs`: `history_of_a_locked_note_needs_the_key`: all four calls give `NoteLocked` after `lock_now`, work after `unlock`, and a restore while unlocked leaves only `notes/<id>.locked`, no `.loro`.
  - In `tools.rs`: `agents_get_no_history_links_or_computer_names`: `definitions()` still has 10 tools, none named for history or links, and `read_note` and `search_notes` on a note with history and a backlink contain neither the device name nor the linking note's title.
  - In `runtime.rs`: `the_runtime_names_the_vaults_edits`: open with `device_name: Some("Mac A")`, edit a note, and call `update_note` through the endpoint. `history` gives a version with `device: Some("Mac A")` and the agent's name, then one with "Mac A" and no agent.
- [ ] **Step 3:** Run `cargo test -p waymark-core history`. Expected: FAIL (module not found).
- [ ] **Step 4: Implement.** The rule for the list, in order:
  1. Collect every change of every peer (`oplog_vv`, then `get_change` from counter 0 on) and sort by (timestamp, lamport, peer). Loro never dates a change before one it builds on, so each prefix of this order is a complete version.
  2. Walk the list, adding every change to a running version vector. Only a change whose `get_changed_containers_in` has the root text `body` can start or end a version.
  3. A dated change (Ruling 4) starts a version when there is none open, when it comes more than 300 s after the last dated change, when its author (Ruling 7) or local day differs, or when its message is `restore`.
  4. Undated changes follow Ruling 5.
  5. A version's token is `vv_to_frontiers` of the running vector at its last text change, encoded as in `NoteDoc::version`. Its `at` is that change's time × 1000.

  Read the texts of one page (and the next older version, for counts) with one `fork()` and a `checkout` per version, not a `fork_at` each.
- [ ] **Step 5:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS, with every existing test in `tests/review.rs` unchanged.
- [ ] **Step 6: Commit** `feat(core): note history, old versions and restore`.

### Task 3: The links table and backlinks

**Files:**
- Create: `crates/core/src/links.rs`, `crates/core/tests/links.rs`
- Modify: `crates/core/src/index.rs`, `crates/core/src/model.rs` (`Backlink`), `crates/core/src/lib.rs`, `crates/core/tests/lock.rs`

**Interfaces:**
- Produces:
  ```rust
  /// A note that links to, or mentions, another one: the line, cut around `hit`.
  #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
  #[serde(rename_all = "camelCase")]
  pub struct Backlink {
      pub id: String,
      pub title: String,
      pub notebook_id: Option<String>,
      pub updated_at: i64,
      pub before: String,
      pub hit: String,   // the link's text, without its brackets
      pub after: String,
  }
  impl Vault { pub fn backlinks(&mut self, id: &str) -> Result<Vec<Backlink>>; } // newest first
  ```
  - In `links.rs`, for Task 4: `pub(crate) fn wiki_links(body: &str) -> Vec<Range<usize>>` (byte ranges, brackets included), `pub(crate) fn key(title: &str) -> String` (trimmed, Unicode lower case), `pub(crate) fn excerpt(body: &str, hit: Range<usize>) -> (String, String, String)`.

- [ ] **Step 1: Write the failing tests.**
  - `links.rs` (`#[cfg(test)]`):
    - `links_are_found_outside_code`: finds the links in `see [[A]] and [[b c]]`; none in `` `[[A]]` ``, in a ```` ``` ```` or `~~~` fence, in an unclosed fence, in `[[A\nB]]` or in `[[]]`;
    - `keys_ignore_case_and_spaces`: `key(" ÉTÉ ") == "été"`;
    - `an_excerpt_is_one_line_of_about_160_characters`: a 1,000-character line of `é` with the link in the middle gives at most 160 characters plus "…" at each cut end, with the hit whole; a short line is not cut; a link at the start gives an empty `before`.
  - `tests/links.rs`:
    - `backlinks_list_the_notes_that_link_here`: the source's id, title, notebook and `updated_at`, with `before: "Key handling is in "`, `hit: "Encryption design"`, `after: "."`; the newest source first, each source once even with two links, and never the note itself;
    - `a_link_matches_the_title_ignoring_case_and_spaces`; `an_empty_title_has_no_backlinks`, also against `[[ ]]`;
    - `two_notes_with_one_title_both_show_the_link`;
    - `trashed_notes_are_neither_sources_nor_targets`, and restoring one brings its links back;
    - `editing_a_link_away_removes_the_backlink`; `renaming_the_target_loses_the_backlink`; purging the source removes it;
    - `an_index_from_before_links_is_rebuilt`: set `user_version` to 3 and drop `links`; after `Vault::open` the backlinks are there;
    - `a_synced_note_shows_as_a_backlink` (two vaults, `FolderStore`);
    - `backlinks_answer_fast_in_a_big_vault`: 10,000 rows of 4 KB put in with `Index::upsert`, 300 of them linking to one title. The query takes under 1 second in a debug build and returns 300.
  - `tests/lock.rs`:
    - `locking_removes_a_notes_links`: a note linking to an existing note and to `[[quokka ledger]]`, which doesn't exist, is a backlink of the first; after `lock_note` it isn't, even while unlocked, and the index file and its `-wal` no longer contain "quokka". It stays gone after `lock_now`, `unlock` and an edit, after deleting `index.sqlite`, and it is back after `remove_lock`;
    - `a_locked_note_shows_its_backlinks_without_the_key`.
- [ ] **Step 2:** Run `cargo test -p waymark-core links`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `index.rs`: `VERSION = 4`; `CREATE TABLE IF NOT EXISTS links(src TEXT NOT NULL, target TEXT NOT NULL)` with an index on each column. Add `links` to the drop list, `clear` and `remove`. `upsert` deletes the note's rows and inserts one per distinct target from `links::wiki_links(body)`, unless the note is trashed. `index_locked` already passes an empty body, so it needs no change.
  - `Index::linking_to(&self, target: &str, not: &str) -> Result<Vec<(NoteMeta, String)>>` returns each source with its body, in one query. Read `notes_fts` once and join `notes` by its key (`notes_fts f CROSS JOIN notes n ON n.id = f.id WHERE f.id IN (SELECT src …)`): the other order scans the search table once per hit.
  - Code spans and fences follow the Mac styler (`MarkdownStyle.swift`: `RX.fence`, `RX.code`), written by hand; core has no regex crate.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): backlinks`.

### Task 4: Unlinked mentions and Link

**Files:**
- Modify: `crates/core/src/links.rs`, `crates/core/src/index.rs`
- Test: `crates/core/src/links.rs` (`#[cfg(test)]`), `crates/core/tests/links.rs`, `crates/core/tests/lock.rs`

**Interfaces:**
- Consumes: Task 3's `Backlink`, `wiki_links`, `key`, `excerpt`; `Vault::apply_edit`.
- Produces:
  - `pub const MENTIONS_MAX: usize = 200;`
  - `Vault::unlinked_mentions(&mut self, id: &str) -> Result<Vec<Backlink>>`: newest first; `hit` keeps the mention's own spelling;
  - `Vault::link_mention(&mut self, src: &str, target: &str) -> Result<bool>`: `false` when there is no plain mention any more, or `src` is locked, trashed or the target itself.

- [ ] **Step 1: Write the failing tests.**
  - `links.rs`: `the_first_plain_mention_is_a_whole_phrase`, for the title "Rust": found in "I like rust.", "(Rust)" and "RUST, then"; not in "Rusty", "trust", `` `Rust` ``, a fence, `[[Rust]]`, `[Rust](x)`, `![Rust](wm-img://a)` or `https://x.dev/Rust`; in "`Rust` and rust" it is the second one. "C++" is found in "use C++ here" and not in "C+". "ÉTÉ" is found in "un été long", with the range on character boundaries.
  - `tests/links.rs`:
    - `mentions_leave_out_linked_notes_and_the_note_itself`;
    - `a_mention_must_match_letters_not_just_words`: "Cafe" is no mention of "Café"; "encryption\ndesign" is no mention of "Encryption design";
    - `titles_with_search_syntax_are_safe`: `say "hi" now`, `a* OR b`, `title:x`, `NEAR(a b)`, `C++`, `???`, `🚀🚀🚀` and `a [b] c` as titles never give an error, and `a [b] c` has no mentions;
    - `short_titles_have_no_mentions`: "Go" has none, "été" (3 characters) can;
    - `linking_wraps_the_mention_and_keeps_its_spelling`: "👋 See ENCRYPTION design." becomes "👋 See [[ENCRYPTION design]].", returns `true`, moves the note from mentions to backlinks, and a second call returns `false`;
    - `linking_is_one_version_and_merges_with_typing`: an edit sent afterwards against the older base keeps both;
    - `a_common_word_gives_at_most_two_hundred_mentions`: 10,000 rows with "meeting", put in with `Index::upsert`, give 200 in under 1 second in a debug build.
  - `tests/lock.rs`: `a_locked_note_is_never_a_mention_or_edited_by_link`: locked but unlocked, it isn't in `unlinked_mentions`, `link_mention` returns `false`, and its body is unchanged.
- [ ] **Step 2:** Run `cargo test -p waymark-core links`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `Index::mentioning(&self, phrase: &str, take: impl FnMut(NoteMeta, String) -> bool) -> Result<()>`: matches `body : <quote(phrase)>`, untrashed, newest first, and stops when `take` returns `false`.
  - Find the mention by comparing lower-cased characters at each position of the original text, so its byte range is exact when lower-casing changes a letter's length.
  - `link_mention` sends two inserts, `[[` and `]]`, in one `apply_edit`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): unlinked mentions and turning one into a link`.

### Task 5: FFI bridge

**Files:**
- Modify: `crates/ffi/src/lib.rs`, `apple/WaymarkKit/Sources/WaymarkKit/waymark_core_ffi.swift` (generated)
- Test: `crates/ffi/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 2–4.
- Produces: records `Backlink` and `NoteVersion` with the core's fields (camelCase in Swift), and on `Session`:
  - `backlinks(id: String) -> Vec<Backlink>`, `unlinked_mentions(id: String) -> Vec<Backlink>`, `link_mention(src: String, target: String) -> bool`;
  - `history(id: String, before: Option<String>) -> Vec<NoteVersion>`, `version_text(id: String, version: String) -> String`, `version_changes(id: String, version: String) -> Vec<DiffLine>` (sharing one conversion with `agent_changes`), `restore_version(id: String, version: String) -> NoteMeta`.

- [ ] **Step 1: Write the failing test** `links_and_history_cross_the_bridge`: open with `device_name: Some("Test Mac")`. Two notes, one linking to and one mentioning a third: `backlinks` and `unlinked_mentions` give one each, and `link_mention` moves the second. Type, make an agent edit through `waymark_core::agent::call_app`, and `history` gives the agent's version, then "Test Mac". `version_text`, `version_changes` and `restore_version` bring the first text back. After `lock_now`, `history` of a locked note is `WaymarkError::NoteLocked`.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi --test session`. Expected: FAIL.
- [ ] **Step 3: Implement,** then run `apple/scripts/build-core.sh`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(ffi): backlinks and history`.

### Task 6: WaymarkKit models

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Backlinks.swift`, `apple/WaymarkKit/Sources/WaymarkKit/History.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/BacklinkTests.swift`, `apple/WaymarkKit/Tests/WaymarkKitTests/HistoryTests.swift`
- Modify:
  - `Browser.swift`: links and history of the open note;
  - `Library.swift`: `refresh()` calls each window's `libraryRefreshed()` at the end; `tabRequest`.

**Interfaces:**
- Consumes: Task 5.
- Produces:
  ```swift
  // Backlinks.swift
  public struct NoteLinks: Equatable, Sendable { public var linked: [Backlink] = []; public var mentions: [Backlink] = []; public var isEmpty: Bool }
  public let mentionsMax = 200, linksShown = 20
  public func linkedTitle(_ count: Int) -> String      // "Linked from 1 note"
  public func mentionsTitle(_ count: Int) -> String    // "Mentioned without a link · 200+" at mentionsMax

  // Browser
  public private(set) var links: NoteLinks             // of the open note
  public var backlinksOpen = true                      // the section is expanded, per window
  public func link(mentionIn src: String) async
  public private(set) var history: HistoryModel?       // non-nil while the history is open
  public func showHistory()                            // for the open note
  public func closeHistory()
  public func restoreVersion(_ version: String) async  // closes the history

  // Library
  public var tabRequest: String?                       // the note a new tab should show

  // History.swift
  @Observable @MainActor public final class HistoryModel {
      public let noteId: String
      public private(set) var versions: [NoteVersion], hasOlder: Bool, chosen: NoteVersion?
      public private(set) var text: String, lines: [DiffLine], error: String?
      public var highlight = true
      public var canRestore: Bool                      // the chosen version isn't the newest
      public func load() async                         // also the refresh
      public func showOlder() async
      public func choose(_ v: NoteVersion) async
  }
  public func stillChosen(_ old: NoteVersion, in new: [NoteVersion]) -> NoteVersion?   // Ruling 11
  public func versionDays(_ versions: [NoteVersion], now: Date, calendar: Calendar) -> [(String, [NoteVersion])]
  public func versionWho(_ v: NoteVersion) -> String
  public func versionSize(_ v: NoteVersion, oldest: Bool) -> String
  public func sinceLine(_ lines: [DiffLine]) -> (added: String, removed: String)
  ```
  - `load()` sends the window's queued typing first (`flush`), chooses the newest version the first time, and on a refresh loads at least as many versions as were shown, then reloads the chosen text and lines.
  - `showOlder()` loads the list afresh if its cursor is refused.
  - `restoreVersion` follows `undoAgentEdit`: `update`, close, `noteEdited`, `offerReload`, `refresh`.
  - Links load after the note is shown, are cleared when another note is selected, and an answer for a note no longer selected is dropped. `libraryRefreshed()` reloads the links, and the history while it is open.
  - `dropLockedText()` also empties `links` and sets `history` to `nil`; `selectNote` closes the history.

- [ ] **Step 1: Write the failing tests** (`tempVault`, `openLibrary`, `settle` and `agentCall` as in `AgentReviewTests.swift`).
  - `BacklinkTests`:
    - `backlinksOpenNoteShowsWhoLinksHere`: `before`, `hit` and `after` of "see [[Beta]] now";
    - `backlinksLinkButtonMovesTheMention`: `mentions` becomes empty, `linked` gains the note, and its text has the brackets;
    - `backlinksFollowAnEditInAnotherWindow`; `backlinksClearWhenAnotherNoteIsChosen`;
    - `backlinksDropANoteThatIsLocked`: after `lockSelectedNote()` on the linking note in a second window, the first window's `links` is empty;
    - `backlinksOfALockedNoteGoWithLockNow`;
    - `backlinksTitlesCount`: 1, 3, 200.
  - `HistoryTests`:
    - `historyRestoreKeepsTypingThatWasNotSavedYet`: type without waiting, then `restoreVersion`. The editor settles on the old text through one `pendingReload`, and the typed text is the second version;
    - `historyReloadsOtherWindowsAfterARestore`;
    - `historyKeepsTheChosenVersionWhenAnAgentEdits`: an `agentCall` while it is open adds a version on top; the chosen one and its text stay, and `lines` now compares with the new text;
    - `historyChosenVersionThatGrewIsFollowed` (`stillChosen`: by token, by time, with no time, and an empty list);
    - `historyNewestVersionCannotBeRestored`, also with a single version;
    - `historyLoadsOlderVersions`: 205 restores in one `library.run`; `hasOlder`, then all of them;
    - `historyClosesWhenTheNoteLocks`: after `lockNow()`, `history` and `links` are empty, and `showHistory()` does nothing for a note that is locked away;
    - `historyLabels`: every form of the "who", "size" and "days" copy in Global Constraints.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter 'backlinks|history'`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): backlinks and history models`.

### Task 7: Mac app: the Backlinks section

**Files:**
- Create: `apple/Waymark/BacklinksView.swift`
- Modify:
  - `apple/Waymark/Editor/MarkdownTextView.swift` and `Editor/StyledEditor.swift`: a footer view below the text;
  - `apple/Waymark/Commands.swift`: `newTab()` becomes a shared `openTab(_ openWindow: OpenWindowAction, note: String? = nil)`;
  - `apple/Waymark/RootView.swift`: `MainView` claims `library.tabRequest` in `onAppear` only, so the new tab takes it and not a window already open, and keeps `browser.backlinksOpen` in `@SceneStorage("backlinksOpen")`.

**Interfaces:**
- Consumes: `browser.links`, `backlinksOpen`, `link(mentionIn:)`, `library.tabRequest` from Task 6.
- Produces: `BacklinksView(browser: Browser, open: (String, Bool) -> Void)` (note id, in a new tab), and `MarkdownTextView.footer: NSView?`.

- [ ] **Step 1: Build the section** as in `MacBacklinks.dc.html`:
  - a header button with a chevron, the link symbol and `linkedTitle`; then cards with the title, "notebook · when" (`notebookName`, `noteDate`), and the line with the hit highlighted. A click opens the note, ⌘-click opens it in a new tab;
  - then `mentionsTitle` and rows with a dashed border and a **Link** button, labelled "Link the mention in <title>";
  - 20 of each, then "Show all N"; hidden when `links.isEmpty`;
  - each card is one VoiceOver button that reads the title, the notebook and the line.
- [ ] **Step 2: Place it.** The footer is a subview of the text view, like the recording cards, as wide as the text column. `fitBottom()` adds its height to the room below the last line. It is not in the text storage, so Select All, Find, copy and the export don't see it. The help window and Quick Note (`browser == nil`) have none.
- [ ] **Step 3:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. Expected: no errors.
- [ ] **Step 4: Check by hand** with `--data-dir` set to a scratchpad vault, after telling the user that a window will open:
  - an empty note, a one-line note, a long note, and one that ends with an image: the section sits below the text, moves as you type, and never covers it;
  - ⌘A then ⌘C copies the note's text only;
  - click, ⌘-click, **Link**, collapse, then switch notes and come back;
  - light and dark, and each line width.

  Save screenshots in the scratchpad.
- [ ] **Step 5: Commit** `feat(mac): backlinks and mentions under the note`.

### Task 8: Mac app: the Version History sheet

**Files:**
- Create: `apple/Waymark/HistorySheet.swift`
- Modify:
  - `apple/Waymark/AgentBar.swift`: `DiffRow` is no longer private, and removed lines are struck through;
  - `apple/Waymark/NoteDetailView.swift`: the sheet, shown while `browser.history` isn't `nil`, and "Version History…" in the More menu;
  - `apple/Waymark/Commands.swift`: Note › "Version History…" ⌥⌘Y after "Show Changes", off when no note is open.

**Interfaces:**
- Consumes: `HistoryModel`, the label functions and `restoreVersion` from Task 6.
- Produces: `HistorySheet(model: HistoryModel, title: String, browser: Browser)`.

- [ ] **Step 1: Build the sheet** as in `MacHistory.dc.html`:
  - the title, "<title> · N versions", and the "Highlight changes since this version" checkbox;
  - on the left, 300 points wide, the versions by day: `AgentMark` for an agent, else a neutral symbol; the time, size and who; then "Show older versions" while `hasOlder`;
  - on the right, the chosen version's day, time and who with the two `sinceLine` counts, then the lines (`DiffRow`), or the plain selectable text when the checkbox is off;
  - at the bottom, the restore sentence, then Copy Text, Done (Esc) and Restore This Version (off unless `canRestore`);
  - resizable from 760 × 480, 1000 × 700 at first. Arrow keys move through the list. `ProgressView` while loading, "No versions yet" when empty, and `model.error` in place of the text.
- [ ] **Step 2:** Run the build from Task 7, Step 3, and `swift test --package-path apple/WaymarkKit`. Expected: no errors, PASS.
- [ ] **Step 3: Check by hand** in the scratchpad vault, after telling the user:
  - edit, let `waymark-mcp` edit the note, edit again: three versions, the agent's in amber;
  - restore the first, then ⌘Z in the editor: the later text is back;
  - type and press ⌥⌘Y at once: the typed text is in the newest version;
  - lock the note, open its history, press ⌃⌘L: the sheet closes and "This note is locked" shows.

  Save screenshots in the scratchpad.
- [ ] **Step 4: Commit** `feat(mac): version history`.

### Task 9: iPhone: backlinks and history in Note Info

**Files:**
- Create: `apple/WaymarkPhone/NoteInfo.swift` (moved out of `NoteView.swift`), `apple/WaymarkPhone/HistoryView.swift`, `apple/WaymarkPhoneUITests/BacklinkHistoryTests.swift`
- Modify: `apple/WaymarkPhone/NoteView.swift` (`NoteToolbar` gets `open`), `apple/WaymarkPhone/AgentReviewView.swift` (`DiffRow` as on the Mac)

**Interfaces:**
- Consumes: Task 6.
- Produces:
  - `NoteInfo(note: NoteMeta, browser: Browser, open: (String) -> Void)`: the dates and notebook as now, then a "Version History" row that pushes `HistoryView`, then the "Linked from N notes" and "Mentioned without a link · N" sections, hidden when empty, with 20 rows each and "Show all N". A tapped row closes the sheet and opens the note. **Link** is its own 44-point button. Detents: medium and large.
  - `HistoryView(browser: Browser)`: the versions by day. A tapped one pushes its text with the highlight switch, "Copy Text" and "Restore This Version"; restoring closes the sheet.
  - `HistoryView` calls `showHistory()` as it appears and `closeHistory()` when you go back. The sheet gets `PrivacyCover`, because it can now show a locked note's old text, and it closes after a restore and when the note locks.

- [ ] **Step 1: Write the failing UI tests.** Seed the notes through `VaultStore`, as `LockedNoteTests.seedNotebooks` does.
  - `testNoteInfoListsBacklinksAndOpensOne`;
  - `testLinkButtonTurnsAMentionIntoALink`;
  - `testRestoreBringsBackAnOldVersion`: seed two versions by editing, then restoring; choose the older one, press Restore This Version, and the body shows its text;
  - `testLockedNoteHistoryIsCoveredAndClosed`: with an unlocked locked note's history open, leaving the app shows `privacy-cover` over the sheet, and coming back shows "This note is locked" with no old text on screen.
- [ ] **Step 2:** Run `apple/scripts/build-core.sh --ios && xcodegen --spec apple/project.yml --quiet && apple/scripts/phone-test.sh -only-testing:WaymarkPhoneUITests/BacklinkHistoryTests`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `apple/scripts/phone-test.sh`. Expected: `** TEST SUCCEEDED **`, and `xcrun simctl list devices | grep waymark-test` prints nothing afterwards.
- [ ] **Step 5: Commit** `feat(phone): backlinks and version history in Note Info`.

### Task 10: Tauri commands

**Files:**
- Modify: `app/src-tauri/src/commands.rs`, `app/src-tauri/src/lib.rs` (handlers), `app/src/api.ts`
- Test: `app/src-tauri/src/commands.rs` (`#[cfg(test)]`), `app/src-tauri/tests/ipc.rs`

**Interfaces:**
- Consumes: Tasks 2–4.
- Produces, as commands and as `api` calls:
  - `backlinks { id }`, `unlinked_mentions { id }` → `Backlink[]`; `link_mention { src, target }` → `boolean`;
  - `history { id, before }` → `NoteVersion[]`; `version_text { id, version }` → `string`; `version_changes { id, version }` → `DiffLine[]`; `restore_version { id, version }` → `NoteMeta`;
  - TypeScript types `Backlink`, `NoteVersion` and `DiffLine { kind: 'same' | 'added' | 'removed'; text: string }`.
  - `restore_version` and a successful `link_mention` go through `accept`, like the app's other edits.

- [ ] **Step 1: Write the failing tests:** `history_and_link_commands_round_trip` in `commands.rs` (two versions, restore the first, and a locked note's `history` error is "the note is locked"), and `link_and_history_commands_take_camel_case_args` in `ipc.rs` (`notebookId` and `updatedAt` in a backlink, `before: null`).
- [ ] **Step 2:** Run `cargo test -p waymark-app`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): backlink and history commands`.

### Task 11: Tauri frontend

**Files:**
- Create: `app/src/lib/history.ts` (+ `history.test.ts`), `app/src/components/LinksSection.tsx`, `app/src/components/HistoryDialog.tsx` (+ `LinksSection.test.tsx`, `HistoryDialog.test.tsx`)
- Modify:
  - `app/src/components/InfoPanel.tsx`: `LinksSection` in the Outline tab under the headings; "Version History…" next to Lock Note;
  - `app/src/App.tsx`: the dialog, the palette entry "Version History…" (only with a note open that isn't locked away), and `revision`;
  - `app/src/test/fakeVault.ts`: the seven commands.

**Interfaces:**
- Consumes: Task 10.
- Produces:
  - `history.ts`: `versionDays`, `versionWho`, `versionSize`, `stillChosen` and `sinceLine`, with the same results as Task 6's;
  - `LinksSection(props: { id: string; title: string; revision: number; books: { id: string; label: string }[]; onOpen: (id: string) => void; onError: (e: unknown) => void })`: loads when shown, and again when `id`, `title` or `revision` changes. "No notes link here yet" when both lists are empty. **Link** flushes the other note's typing (`saves.flush`), calls `link_mention`, sends `RELOAD_EVENT` for that note, and loads again;
  - `HistoryDialog(props: { note: NoteMeta; revision: number; onClose: () => void; onRestored: (m: NoteMeta) => void })`: the Mac sheet's layout, `role="dialog"` with `aria-modal`, Esc closes, focus starts in the list. It flushes the note's typing before loading and before restoring.
  - `App` adds 1 to `revision` in `refreshAll`, after `onSaved` (400 ms after the last one) and after a lock change. After a restore it sends `RELOAD_EVENT`, so the editor takes the text as one undoable change. The dialog closes as soon as its note is in `away()`, and `LinksSection` isn't shown for such a note.

- [ ] **Step 1: Write the failing tests.**
  - `history.test.ts`: the same label and `stillChosen` cases as Task 6.
  - `LinksSection.test.tsx`: shows a backlink and a mention with the hit marked; the empty text; **Link** calls `link_mention` with both ids and loads again; a card calls `onOpen`; an answer for the previous note is dropped.
  - `HistoryDialog.test.tsx`: lists by day with the agent marked; choosing a version shows its lines; the checkbox off shows the plain text; Restore is off for the newest version; restoring flushes first, then calls `restore_version` with the token; "Show older versions" passes the oldest token as `before`; a new `revision` keeps the chosen version.
  - `App.test.tsx`: the history dialog closes and its text is gone when the note's id appears in `locked_away`.
- [ ] **Step 2:** Run `cd app && pnpm test -- history LinksSection HistoryDialog`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS, apart from any `App.test.tsx` errors already on `main` (run the suite before changing anything, to know them).
- [ ] **Step 5: Commit** `feat(tauri): backlinks in the info panel and version history`.

### Task 12: Docs and full suite

**Files:**
- Modify:
  - `README.md`: new sections "Links between notes" and "Version history" after "Reminders and due dates", plus a line in "Features";
  - `docs/architecture.md`: `links.rs`, `history.rs`, and one key idea: history is read from the note's own changes, with no snapshots;
  - `docs/superpowers/specs/2026-12-22-backlinks-history-design.md`: a "Calls made while building" section from the Rulings above and any made during the build.

- [ ] **Step 1: Write the README sections.**
  - **Links between notes:** what counts as a link and as a mention; where the list is in each app; **Link**; ⌘-click; that a renamed note loses its old links.
  - **Version history:** how to open it in each app; how versions are grouped; what restoring does and how to undo it; that agents' versions are marked.
  - **Known limits:**
    - text from before this version is one "Earlier" entry;
    - edits from an older Waymark have no time or computer of their own: update every device;
    - times are exact to about a minute, and follow each computer's own clock;
    - only the text has a history, not the title, tags or status;
    - a locked note is not listed as a link or mention in other notes, and its history opens only while it's unlocked;
    - each note keeps the names of the computers that edited it. They sync encrypted with the note, and the export leaves them out.
  - **Check by hand:** the lists from Tasks 7 and 8, and the same for the Windows and Linux app.
- [ ] **Step 2: Run every suite:**
  - `cargo test --workspace` and `cargo clippy --workspace -- -D warnings`;
  - `apple/scripts/build-core.sh`, then `swift test --package-path apple/WaymarkKit`;
  - `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`;
  - `apple/scripts/build-core.sh --ios`, then `apple/scripts/phone-test.sh`;
  - `cd app && pnpm test && pnpm build`.

  Expected: all pass, apart from any `App.test.tsx` errors already on `main`.
- [ ] **Step 3: Commit** `docs: backlinks and version history`.
