# Update links on rename Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** After you rename a note, Waymark offers to change every `[[Old title]]` in your notes to the new title, and can take that back.

**Architecture:** A new `crates/core/src/rename.rs` finds the notes that hold the old link, changes them as ordinary edits by the user, and undoes them from a record the app hands back. The app calls it once, when the title field is left; the core applies the vault's setting (ask, always, never) and says what to show. The Mac and iPhone apps share the logic, the bar and the setting in WaymarkKit. The Tauri app has its own bar over the same commands.

**Tech Stack:** Rust (`crates/core` with Loro and SQLite, `crates/ffi` with UniFFI), Swift (WaymarkKit, Mac and iPhone SwiftUI), Tauri 2 + SolidJS (`app/`). No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-22-rename-links-design.md`, with `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where the two differ (§3 `updated_at`, §4 who sees what, §6 settings, §8 iPhone). Mockup, read only: `docs/design/waymark/RenameLinks.html`.

**Relies on two plans, both merged before this starts.** If a name changed during their builds, use the merged one.

| From | Used here | Files this plan changes too |
|---|---|---|
| `2026-12-25-backlinks-history-plan.md` | `links::{wiki_links, key, link_to}`, `Index::linking_to`, `Author`, `Vault::history`, commit messages, `NoteDoc::version_text`; in the apps the backlinks that reload after `Library.refresh()` and with `revision` | `links.rs`, `index.rs`, `note.rs`, `history.rs`, `vault.rs`, `tools.rs`, `ffi/src/lib.rs`, `Browser.swift`, `Library.swift`, `NoteDetailView.swift`, `NoteView.swift`, `commands.rs`, `src-tauri/src/lib.rs`, `api.ts`, `App.tsx`, `fakeVault.ts`, `README.md`, `docs/architecture.md` |
| `2026-12-25-templates-plan.md` | `NoteMeta.template`, the `notes.template` column, 11 agent tools | the same files (not `links.rs`, `note.rs` beyond the flag, or `history.rs`), and `workspace.rs`, `EditorPane.tsx`, `SettingsView.swift` (Mac and iPhone) |

**Left out:** headings and aliases (`[[Note#Heading]]`, `[[Note|alias]]`), which the spec leaves alone; a list of the notes to pick from; renaming a notebook or tag.

## Rulings

Decisions made without asking. Task 8 copies them into the spec's "Calls made while building".

**What is changed**

1. A link counts when `links::key` of its whole text equals the key of the old title: case, outer spaces and Unicode form don't matter, and code is skipped. Only the text between the brackets is replaced, by the new title without outer spaces.
2. When the two titles have the same key, the links still work, so nothing is asked.
3. When another live note still has the old title, nothing is asked and nothing is changed, also with "Always update": the links still lead there. When another note already has the *new* title, the question comes as usual.
4. `[[` … `]]` can't hold a title that is empty or contains `[`, `]`, `` ` ``, `|` or a line break (`|` would split a table cell). Then nothing is asked yet, and the old title is kept for the next change of that title, so "A" → "" → "B" asks about "A".
5. The renamed note's links to its own old title are changed and counted too.
6. A template is neither a source nor a target for backlinks, but a dead link in one would be copied into every new note. So a template that holds the link is changed and counted like a note. Renaming a template asks nothing.
7. Notes in the Trash are not changed, and renaming a note in the Trash asks nothing.

**Locked and Personal notes**

8. Links in locked notes are neither counted nor changed, even while unlocked, as with **Link**. The person is told so in the same words every time: whenever the vault has a live locked note, the question ends with "Locked notes aren't checked." It depends only on that, so it says nothing about which one links where. When only locked notes link, no question comes; the setting's caption and the README cover that.
9. A locked note can be renamed as before, and links to it change without its key: titles are not sealed.
10. Personal notes are counted and changed in the app, as they are in search. When a Personal or locked note is renamed, its new title goes into the ordinary notes that link to it, where agents and the export can read it, as they could read the old one.
11. An agent's rename never changes links, whatever the setting, and the user isn't asked. `update_note` answers "N notes still link to the old title" and counts only notes this agent may read. Ruling 3's other note counts only if the agent may read it. With hidden notes alone, the answer is the same as with no links at all.

**When it is asked**

12. Titles are saved letter by letter. The old title is the one from before the first letter typed since the last answer. The rename ends when the title field loses focus, on Done on the iPhone, or when another note is chosen. Switching to another app doesn't end it.
13. Each rename is asked about once. Unanswered, the question stays and keeps the first old title if you rename again. **Not Now** ends it. Renaming a second note replaces it. Closing the window or quitting is **Not Now**.
14. The question belongs to the window you typed in. If another note is open by then, it shows under that note's title and names both: "3 notes link to “Old”, now “New”."
15. A rename that arrives by sync, from an agent or in another window asks nothing, because nobody typed here. Nor does the first title of a new note, which had none before.
16. **Update Links** changes the notes that link at that moment, to the title the note has at that moment. "Updated N links" counts links; the question counts notes.

**Undo, history, other windows, sync**

17. Each changed note gets one edit by the user, with the commit message `links`, which always starts a version of its own, as `restore` does. Without that, an update within five minutes of typing would join the typing's version. It moves `updated_at` (shared rules §3), so these notes come first when sorted by date edited.
18. An update doesn't accept an agent's unreviewed edits in the notes it changes, in the Tauri app either: the user didn't look at them.
19. **Undo** shows for 10 seconds. It puts back each link as it was spelled and keeps what was typed since. The note keeps its new title. It leaves a note alone when it was locked, trashed or deleted since, or when one of its changed links is gone: those links work, so nothing is lost. Later, each note's history has the text from before.
20. Before an update every window's typing is saved, and afterwards every window showing a changed note gets the new text as one undoable change. Typing in between merges by its base version, as for agent edits.
21. Two devices that rename the same note before syncing both change the links, and Loro keeps both new titles: `[[New ANew B]]`. The title merges the same way. Nothing else in the text is affected, both devices agree, and the README says to fix it by hand. A link deleted elsewhere at the same time leaves its new title behind as plain text.
22. `[[Old]]` written on another device before it learned of the rename isn't asked about.

**Apps**

23. The spec's `rename_links(old_title, new_title) -> Vec<NoteId>` becomes the calls in Tasks 1 and 2: the core needs the note's id for rulings 3 and 16, and Undo needs more than ids.
24. The setting is stored as `settings.rename_links` in the workspace document (shared rules §6: per vault). The iPhone gets it too, because it belongs to the vault.
25. The Tauri app has no Settings › Editor. The setting goes in a "Links" section of the Sync panel, under Export, and the ⌘K entry "When renaming a note…" opens it, as "Export to Markdown…" does.

## Global Constraints

- Floors: macOS 15 and iOS 18. The apps are unsigned.
- Offsets that cross into Swift or TypeScript are UTF-16. `vault.lock` keeps one writer.
- Nothing from a locked note reaches the index, an agent, the export or a log.
- Exact copy:
  - "1 note links to “Old”." and "3 notes link to “Old”."; with another note open "3 notes link to “Old”, now “New”."; then, with a live locked note in the vault, " Locked notes aren't checked."
  - "Update Links", "Not Now"; "Updated 1 link", "Updated 3 links", "Undo";
  - "When renaming a note": "Ask" (default), "Always update", "Never"; caption "Changes [[links]] to it in your other notes. Locked notes stay as they are."
  - To an agent, on a second line after "Updated note <id>": "1 note still links to the old title" or "3 notes still link to the old title".
- The bar stands under the title, above the reminder and agent lines, on the mockup's blue (`#0a63d61a` light, `#4a9dff2b` dark), corners 9. It never covers the text. The old title is shown as written, never as Markdown.
- Tests use temporary data folders with the keychain off, and no network: sync tests use `FolderStore`. No test touches the user's real vault or the OS keychain.
- iPhone tests run only through `apple/scripts/phone-test.sh`, which makes and deletes its own simulator. Never pass `-destination` or use an existing simulator.
- `waymark_core_ffi.swift` and the Xcode project are generated and git-ignored. In each worktree run `apple/scripts/build-core.sh` before Swift work (`--ios` as well for the iPhone), and `xcodegen --spec apple/project.yml --quiet` after adding Swift files.
- `docs/design/` is read only.
- Commit trailers on every commit:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **Another note still has the old title** ("Meeting", "Notes"), or the new title is empty, half typed or holds a bracket. No link is moved to the wrong note or broken, and the old title isn't forgotten. Tests in Tasks 1, 2 and 4.
2. **A linking note is open in another window with typing not saved yet,** and you type on before pressing Undo. Every word survives both. Tests in Tasks 1, 4 and 7.
3. **An agent renames a note that only hidden notes link to,** or whose old title a Personal note shares. Its answer gives neither away. Test in Task 2.
4. **Two devices at once:** both rename the note, or one types in the line whose link the other changes. Both end with the same text and all of the typing. Tests in Task 1.
5. **The title is typed on while an update runs,** or the app is left with the cursor in the title. The next question starts from the right old title, and none appears for a half-typed one. Tests in Tasks 4 and 7, by hand in Tasks 5 and 6.

## Order

| Task | Needs | Files | Shares no files with |
|---|---|---|---|
| 1 Core: change links and undo | both plans merged | `crates/core` | |
| 2 Core: setting, asking, agents | 1 | `crates/core` | |
| 3 FFI bridge | 2 | `crates/ffi` | 7 |
| 4 WaymarkKit | 3 | `apple/WaymarkKit` | 7 |
| 5 Mac app | 4 | `apple/Waymark` | 6, 7 |
| 6 iPhone app | 4 | `apple/WaymarkPhone`, `apple/WaymarkPhoneUITests` | 5, 7 |
| 7 Tauri app | 2 | `app/` | 3, 4, 5, 6 |
| 8 Docs and full suite | 1–7 | `README.md`, `docs/` | |

After Task 2, run 3 → 4 in one worktree and 7 in another; after Task 4, run 5 and 6 in two worktrees.

---

### Task 1: Change links to the new title, and take it back

**Files:**
- Create: `crates/core/src/rename.rs`, `crates/core/tests/rename.rs`
- Modify:
  - `crates/core/src/links.rs`: `links_to`, `holds`;
  - `crates/core/src/index.rs`: `holding`;
  - `crates/core/src/note.rs`: `Author.message`, used by `commit_text`;
  - `crates/core/src/history.rs`: `links` starts a version;
  - `crates/core/src/vault.rs`: `author()` sets the new field to `None`;
  - `crates/core/src/lib.rs`: `mod rename; pub use rename::*;`
- Test: also `crates/core/src/links.rs` (`#[cfg(test)]`), `crates/core/tests/lock.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Produces:
  ```rust
  /// What a rename changed in one note, for `undo_rename_links`.
  #[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
  #[serde(rename_all = "camelCase")]
  pub struct LinkEdit {
      pub id: String,
      pub title: String,         // what its links say now
      pub version: String,       // the note right after the change
      pub undo: Vec<TextChange>, // one per changed link, against the text at `version`
  }
  impl Vault {
      /// Empty when nothing is to change (rulings 2, 3, 4, 7).
      pub fn rename_links(&mut self, id: &str, old_title: &str) -> Result<Vec<LinkEdit>>;
      /// The ids of the notes it changed.
      pub fn undo_rename_links(&mut self, edits: &[LinkEdit]) -> Result<Vec<String>>;
      /// The notes and templates that hold a link the rename broke, with their text. `seen`:
      /// what the caller may know of, for the notes and for the one that still has the title.
      pub(crate) fn linking_notes(&mut self, id: &str, old_title: &str, seen: impl Fn(&Vault, &NoteMeta) -> bool) -> Result<Vec<(NoteMeta, String)>>;
  }
  // links.rs
  pub(crate) fn links_to(body: &str, target: &str) -> impl Iterator<Item = Range<usize>>; // `link_to` is its first
  pub(crate) fn holds(title: &str) -> bool; // ruling 4
  // index.rs
  pub(crate) fn holding(&self, target: &str) -> Result<Vec<(NoteMeta, String)>>; // live notes with a `links` row, and every live template
  // note.rs
  pub(crate) struct Author { pub(crate) device: String, pub(crate) agent: Option<String>, pub(crate) message: Option<&'static str> }
  ```

- [ ] **Step 1: Write the failing tests.**
  - `links.rs`: `a_link_holds_most_titles`: `true` for "C++", "C# notes", " a "; `false` for "", " ", "a [b]", "a|b", "a`b", "a\nb".
  - `tests/rename.rs`:
    - `only_whole_links_outside_code_change`: with "New" for "Old", `` 👋 [[Old]] and [[ OLD ]], `[[Old]]`, [[Old|alias]], [[Old#Part]], [[Older]] `` followed by a fence with `[[Old]]` becomes `` 👋 [[New]] and [[New]], `[[Old]]`, … `` with everything else as it was. There is one `LinkEdit` with `title == "New"` and two `undo` entries;
    - `either_unicode_form_matches`: titles and links "Thiết kế" in NFC and NFD, both ways round;
    - `a_rename_that_breaks_no_link_changes_nothing`: "Plan" → " PLAN ", to the other Unicode form, a second live note titled "plan", a trashed note, a template, and an empty old title. With the second note trashed or made a template, the links change;
    - `a_title_a_link_cannot_hold_changes_nothing`;
    - `templates_and_the_note_itself_are_changed`: a template with `[[Old]]` and a self-link; a trashed note with the link isn't;
    - `each_note_gets_one_version_of_its_own`: device "Mac A"; typing at `T`, the update at `T + 10 s`: two versions, the newest with that device, `agent: None`, `added: 1`, `removed: 1`, and the older one is the typed text. Typing at `T + 60 s` leaves two;
    - `undo_puts_back_the_spelling_and_keeps_typing`: `[[New]] [[ OLD ]]` is updated, "typed " is added in front and " end" behind; undo gives `typed [[New]] [[ OLD ]] end` and returns the note's id; the renamed note keeps its title;
    - `undo_leaves_a_note_whose_link_is_gone`: after the user deletes `[[New]]`, undo changes nothing in that note and still puts back the others;
    - `undo_skips_notes_trashed_or_deleted_since`;
    - `a_note_that_cannot_be_read_is_skipped`: delete one linking note's `.loro` file after reopening the vault: the others change, and the result lists only them;
    - `many_links_change_quickly`: 300 notes with one link each, under 10 seconds in a debug build.
  - `tests/lock.rs`: `links_in_a_locked_note_stay`: locked but unlocked, its text and version are unchanged by an update and it isn't in the result; after `lock_now`, renaming the locked note itself changes the links in other notes. A note locked between update and undo is skipped by undo.
  - `tests/sync.rs`:
    - `typing_elsewhere_survives_a_link_update`: A updates `see [[Old]] now` while B types "first " in front and " later" behind. Both end with `first see [[New]] now later`;
    - `two_devices_rename_one_note_at_once`: A to "New A", B to "New B", both update. After syncing both ways the linking note is the same on both, starts with `see [[` and ends with `]] now`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test rename`. Expected: FAIL (no method `rename_links`).
- [ ] **Step 3: Implement.**
  - `linking_notes`, in order: trashed or template → empty; the old key empty or equal to the new → empty; another live, non-template, `seen` note with the old key → empty; else `holding(old key)`, without locked notes (`workspace.is_locked`, as in `link_mention`) and those not `seen`, and only where `links_to` finds one.
  - `rename_links` sets `by(Author { message: Some("links"), ..self.author(None) })` after `doc(id)`, then sends all of a note's changes in one `apply_changes`, then `touch`. A note whose edit fails is skipped.
  - In `commit_text` the message is the argument, else `author.message`, else the agent's. In `history.rs` the test for `"restore"` also accepts `"links"`.
  - `undo_rename_links` uses `apply_changes_at(&e.undo, Some(&e.version), now)` with the same author. It skips a note that is locked, trashed or gone, whose `version_text(&e.version)` fails, or whose body has fewer links to `e.title` than the text at that version: undoing a deleted link would leave the old title behind as stray text.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): change links when a note is renamed, and undo it`.

### Task 2: The setting, when to ask, and what an agent is told

**Files:**
- Modify: `crates/core/src/rename.rs`, `crates/core/src/workspace.rs` (`settings.rename_links`, beside `agents_see_personal`), `crates/core/src/tools.rs`
- Test: `crates/core/src/workspace.rs` (`#[cfg(test)]`), `crates/core/tests/rename.rs`, `crates/core/tests/tools.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Consumes: `rename_links`, `linking_notes`, `links::holds` from Task 1; `hidden_from_agents`.
- Produces:
  ```rust
  #[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
  #[serde(rename_all = "lowercase")]
  pub enum OnRename { #[default] Ask, Always, Never }

  /// What to show once a rename is finished; nothing when both are empty.
  #[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
  #[serde(rename_all = "camelCase")]
  pub struct Renamed {
      pub ask: u32,             // how many notes link to the old title: ask the user
      pub edits: Vec<LinkEdit>, // changed already, by "Always update"
  }
  impl Vault {
      pub fn on_rename(&self) -> OnRename; // anything unknown is Ask
      pub fn set_on_rename(&mut self, on: OnRename) -> Result<()>;
      /// The user finished renaming `id` from `old_title`. `None`: a link can't hold the new
      /// title, so keep `old_title` for the next change.
      pub fn renamed(&mut self, id: &str, old_title: &str) -> Result<Option<Renamed>>;
  }
  ```

- [ ] **Step 1: Write the failing tests.**
  - `workspace.rs`: `an_unknown_rename_setting_is_ask`: store "later" under `settings.rename_links`.
  - `tests/rename.rs`:
    - `the_setting_decides`: two linking notes, one with two links. Ask gives `ask: 2`, no edits and unchanged text; Always gives `ask: 0`, two edits and changed text; Never gives an empty `Renamed` and unchanged text;
    - `nothing_to_ask_is_not_the_same_as_wait`: no linking note gives `Some(Renamed::default())`; the new titles "" and "a [b]" give `None` under each setting, and `renamed` with the first old title still asks once the title is "C".
  - `tests/sync.rs`: `personal_flag_and_setting_sync` also checks `on_rename`.
  - `tests/tools.rs`:
    - `an_agents_rename_says_how_many_notes_still_link`: `update_note` with a title answers exactly `Updated note <id>\n2 notes still link to the old title`, and `1 note still links to the old title` for one; both notes' texts are unchanged, also with `OnRename::Always`; without `title`, or with the same title in capitals, the answer is `Updated note <id>`;
    - `an_agents_rename_gives_no_hidden_note_away`: with one linking Personal note and one linking note that was then locked, the answer is `Updated note <id>`. With an ordinary linking note as well it says 1, also when a Personal note has the old title. With `set_agents_see_personal(true)` the Personal linking note is counted.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test rename --test tools`. Expected: FAIL.
- [ ] **Step 3: Implement.** In `update_note` read the old title before `set_title`, and count at the end with `linking_notes(.., |v, m| !v.hidden_from_agents(m))`. An error while counting adds no line: the note was updated. The tool's description gains "Renaming a note leaves [[links]] to its old title in other notes as they are."
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): ask, always or never update links, and tell agents what still links`.

### Task 3: FFI bridge

**Files:**
- Modify: `crates/ffi/src/lib.rs`
- Test: `crates/ffi/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 1 and 2.
- Produces: `OnRename { Ask, Always, Never }`, records `LinkEdit { id, title, version, undo: Vec<TextEdit> }` and `Renamed { ask: u32, edits: Vec<LinkEdit> }`, and on `Session`:
  - `renamed(id: String, old_title: String) -> Option<Renamed>`, `rename_links(id: String, old_title: String) -> Vec<LinkEdit>`, `undo_rename_links(edits: Vec<LinkEdit>) -> Vec<String>`;
  - `on_rename() -> OnRename`, `set_on_rename(on: OnRename)`.

- [ ] **Step 1: Write the failing test** `renaming_crosses_the_bridge`: rename a note one other links to: `renamed` asks about 1; `rename_links`, then `undo_rename_links` with its result, gives back the first text of a note with an emoji before the link; with `Always`, `renamed` returns the edit; with the title "" it returns `None`.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi --test session`. Expected: FAIL.
- [ ] **Step 3: Implement,** then run `apple/scripts/build-core.sh`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(ffi): update links on rename`.

### Task 4: WaymarkKit: the question, the bar and the setting

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/RenameLinks.swift` (the types and labels), `apple/WaymarkKit/Sources/WaymarkKit/RenameBarView.swift` (the bar and the picker, for both apps, as `ReminderViews.swift` does), `apple/WaymarkKit/Tests/WaymarkKitTests/RenameLinksTests.swift`
- Modify: `Browser.swift` (`queueTitle`, `selectNote`, and the calls below), `Library.swift` (`onRename`, read in `refresh()`)

**Interfaces:**
- Consumes: Task 3; `library.drain()`, `library.noteReplaced(_:)`, `library.refresh()`.
- Produces:
  ```swift
  // RenameLinks.swift
  public struct RenameBar: Equatable, Sendable {
      public enum Phase: Equatable, Sendable { case ask(notes: Int), updating(notes: Int), done([LinkEdit]) }
      public let noteId: String, oldTitle: String
      public var phase: Phase
  }
  public func renameLine(_ bar: RenameBar, open: String?, newTitle: String, lockedNotes: Bool) -> String   // `open`: the open note's id

  // Browser
  public private(set) var renameBar: RenameBar?
  @discardableResult public func titleDone(_ id: String) -> Task<Void, Never>   // the title field was left
  public func updateLinks() async
  public func undoLinks() async
  public func dismissRename()                                                   // Not Now
  var undoShown: Duration = .seconds(10)                                        // tests shorten it

  // Library
  public private(set) var onRename: OnRename
  public func setOnRename(_ on: OnRename) async

  // RenameBarView.swift
  public struct RenameBarView: View { public init(browser: Browser) }           // nothing without a renameBar
  public struct OnRenamePicker: View { public init(library: Library) }          // the picker with its caption
  ```
  - `queueTitle` notes `openNote.meta.title` as the old title in `renamedFrom[id]`, unless one is there already. `selectNote` calls `titleDone` for the note it leaves, and doesn't wait for it.
  - `titleDone`, `updateLinks` and `undoLinks` run one after another, and each waits for `library.drain()` first. They run outside the window's own save queue: waiting for `drain()` inside it would never end. `titleDone` reads `renamedFrom[id]` when its turn comes (none: nothing to do) and calls `renamed`:
    - `nil` keeps the old title and removes a question about this note;
    - `ask > 0` shows the question and keeps the old title until it is answered;
    - edits show `.done`;
    - nothing removes a question about this note, but not a `.done` bar, and forgets the old title.
  - After an update that changed links, `renamedFrom[id]` is `edits[0].title` and not cleared: a title typed on meanwhile counts from what the links say now, and otherwise the next `titleDone` finds nothing. After one that changed none, it stays as it was.
  - After an update or an undo: `noteReplaced` for each changed note, then `refresh()`, which reloads the backlinks. If an update changed nothing, the bar goes. If a call fails, `library.report` and the question stays.

- [ ] **Step 1: Write the failing tests** (`tempVault`, `openLibrary`, `settle`, `body` and `agentCall` as in `AgentReviewTests.swift`).
  - `renameAsksOnceWhenTheTitleIsLeft`: `queueTitle` "K", "Ke", "Key" gives no bar; after `titleDone` it is `.ask(notes: 2)` with the first title; after `dismissRename()` another `titleDone` gives none; a new rename asks from "Key";
  - `renameUnansweredKeepsTheFirstTitle`: "A" → "B" asks, → "C" asks about "A", back to "A" removes the bar;
  - `renameWaitsForATitleALinkCanHold`: "A" → "" and left: no bar; → "C": asks about "A";
  - `renameAsksWhenAnotherNoteIsChosen`: `selectNote(other)` right after `queueTitle`: the bar comes, and its line has "now “Key”";
  - `renameUpdateThenUndo`: `.done` with the edits, both texts changed; `undoLinks()` puts them back and closes the bar;
  - `renameAlwaysUpdatesAtOnce` (also after two `titleDone` calls in a row, which keep the `.done` bar) and `renameNeverAsksNothing`; the setting is there after reopening the vault;
  - `renameKeepsTypingInAnotherWindow`: the second window shows a linking note; `type(text:in:)` there without waiting, then `updateLinks()` in the first: the text has the typing and the new link, and the second editor settles on it. More typing there, then `undoLinks()`: all of the typing and the old link;
  - `renameTypedOnDuringAnUpdateCountsFromTheNewTitle`: queue "B", start `updateLinks()` without awaiting, queue "BC", await, `titleDone`: it asks about the title the links have, and updating leaves no other title in the linking note;
  - `renameByAnAgentOrElsewhereAsksNothing`: `agentCall` `update_note` with a title, then `titleDone`; and a rename in a second window leaves the first without a bar;
  - `renameUndoGoesAwayByItself` with `undoShown = .milliseconds(50)`;
  - `renameLineCopy`: every form in Global Constraints.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter rename`. Expected: FAIL.
- [ ] **Step 3: Implement.** The bar on the Mac is one line that wraps, buttons on the right, **Update Links** prominent. On iOS the question takes the full width with the two buttons side by side below, each at least 44 points high; the "Updated" line has **Undo** beside it. Buttons are off while updating. A new line is also posted as an `AccessibilityNotification.Announcement`. `lockedNotes` is whether `library.allNotes` has one that is locked and not trashed.
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): offer to update links after a rename`.

### Task 5: Mac app

**Files:**
- Modify: `apple/Waymark/NoteDetailView.swift` (`TitleField` and the bar), `apple/Waymark/Settings/SettingsView.swift` (`EditorPane`)

**Interfaces:**
- Consumes: `titleDone`, `RenameBarView`, `OnRenamePicker` from Task 4.

- [ ] **Step 1: Build it** as in screens 1, 2 and 4: `TitleField` calls `titleDone(note.meta.id)` when `focused` turns false; `RenameBarView` directly under the title, as wide as the text column; `OnRenamePicker(library: library)` last in Settings › Editor.
- [ ] **Step 2:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. Expected: no errors.
- [ ] **Step 3: Check by hand** with `--data-dir` set to a scratchpad vault, after telling the user that a window will open:
  - rename a note that three others link to and click in the text: the question; Update Links; Undo; then the same with Not Now;
  - rename, then click another note: the question is under its title and names both;
  - ⌘-Tab away with the cursor still in the title, and back: no question. If there is one, ignore the lost focus while `NSApp.isActive` is false;
  - a second window on a linking note, with typing just before and just after Update Links; ⌘Z there;
  - Version History of a linking note: the update is one version, "You on <computer>";
  - Always update and Never; with a locked note in the vault; a long old title; light and dark; each line width.

  Save screenshots in the scratchpad.
- [ ] **Step 4: Commit** `feat(mac): update links on rename`.

### Task 6: iPhone app

**Files:**
- Create: `apple/WaymarkPhoneUITests/RenameLinksTests.swift`
- Modify: `apple/WaymarkPhone/NoteView.swift` (`TitleField` and the bar), `apple/WaymarkPhone/Settings/EditorSettings.swift` (takes `library`), `apple/WaymarkPhone/Settings/SettingsView.swift` (passes it)

**Interfaces:**
- Consumes: `titleDone`, `RenameBarView`, `OnRenamePicker` from Task 4.

- [ ] **Step 1: Write the failing UI tests.** Seed "Old" and "Linker" (`see [[Old]] now`) through `VaultStore`, as `LockedNoteTests.seedNotebooks` does. Rename by typing " plan" at the end of the title.
  - `testDoneOnTheTitleAsksAndUpdates`: `typeText(" plan\n")` shows "1 note links to “Old”."; Update Links shows "Updated 1 link"; "Linker" then reads `see [[Old plan]] now`;
  - `testUndoPutsTheLinkBack`;
  - `testLeavingTheNoteAsksInTheNextOne`: Back without Done, open "Linker": "1 note links to “Old”, now “Old plan”."; Not Now removes it, and opening "Old plan" doesn't bring it back;
  - `testNeverInSettingsAsksNothing`: choose Never in Settings › Editor.
- [ ] **Step 2:** Run `apple/scripts/build-core.sh --ios && xcodegen --spec apple/project.yml --quiet && apple/scripts/phone-test.sh -only-testing:WaymarkPhoneUITests/RenameLinksTests`. Expected: FAIL.
- [ ] **Step 3: Implement** as in screens 5 and 6. The title field gets `.submitLabel(.done)`, and calls `titleDone` when it loses focus and in `onDisappear`. If a trip to the Home Screen with the cursor in the title ends the rename, ignore the lost focus while `scenePhase` isn't `.active`.
- [ ] **Step 4:** Run `apple/scripts/phone-test.sh`. Expected: `** TEST SUCCEEDED **`, and `xcrun simctl list devices | grep waymark-test` prints nothing afterwards.
- [ ] **Step 5: Commit** `feat(phone): update links on rename`.

### Task 7: Tauri app

**Files:**
- Create: `app/src/lib/rename.ts` (+ `rename.test.ts`), `app/src/components/RenameBar.tsx`
- Modify:
  - `app/src-tauri/src/commands.rs`, `app/src-tauri/src/lib.rs` (handlers), `app/src/api.ts`;
  - `app/src/components/EditorPane.tsx`: the title's typing and blur, and the bar's place;
  - `app/src/App.tsx`: the wiring and the palette entry;
  - `app/src/components/SyncPanel.tsx`: the "Links" section;
  - `app/src/test/fakeVault.ts`: the five commands.
- Test: `app/src-tauri/tests/ipc.rs`, `app/src/App.test.tsx`, `app/src/components/SyncPanel.test.tsx`

**Interfaces:**
- Consumes: Tasks 1 and 2; `saves.flushAll`, `RELOAD_EVENT`, `revision`.
- Produces:
  - commands and `api` calls `renamed { id, oldTitle }` → `Renamed | null`, `rename_links { id, oldTitle }` → `LinkEdit[]`, `undo_rename_links { edits }` → `string[]`, `on_rename` → `OnRename`, `set_on_rename { on }`. None goes through `accept` (ruling 18);
  - TypeScript types `OnRename = 'ask' | 'always' | 'never'`, `LinkEdit { id; title; version; undo: TextChange[] }`, `Renamed { ask: number; edits: LinkEdit[] }`;
  - `rename.ts`:
    ```ts
    export type RenameBarState = { id: string; pane: string; from: string; phase: 'ask' | 'updating' | 'done'; notes: number; edits: LinkEdit[] }
    export function renameLine(b: RenameBarState, open: string | undefined, newTitle: string, lockedNotes: boolean): string
    export function createRename(on: { changed: (ids: string[]) => void; fail: (e: unknown) => void }): {
      bar: Accessor<RenameBarState | undefined>
      typed(id: string, before: string): void       // keeps the first `before`
      left(id: string, pane: string): Promise<void> // the title field was left
      update(): Promise<void>; undo(): Promise<void>; dismiss(): void
    }
    ```
    It follows Task 4's rules for `titleDone`, with `saves.flushAll()` for `drain()`;
  - `EditorPane` props `onTitleTyped(before: string)`, `onTitleLeft()` and `bar?: JSX.Element`, shown between the title and the text.

- [ ] **Step 1: Write the failing tests.**
  - `ipc.rs`: `rename_commands_take_camel_case_args`: ask, update, undo with the JSON that came back, and the setting; a linking note with an unreviewed agent edit still has `agent: true` after the update.
  - `rename.test.ts`: the copy; asks once; keeps the first title while unanswered and while `renamed` gives `null`; typing on during `update()` counts from `edits[0].title`; two `left` calls in a row with Always keep the "Updated" bar; it goes after 10 seconds (fake timers).
  - `App.test.tsx`:
    - typing in the title shows no bar, and leaving it shows "1 note links to “Old”." in that pane;
    - a blur while `document.activeElement` is still the title (the window lost focus) asks nothing;
    - Update Links first sends typing held for a linking note in the other pane (`apply_edit` comes before `rename_links`), and that pane then shows both;
    - opening another note at once shows the bar there with both titles.
  - `SyncPanel.test.tsx`: the select shows the setting and calls `set_on_rename`.
- [ ] **Step 2:** Run `cargo test -p waymark-app --test ipc` and `cd app && pnpm test -- rename App SyncPanel`. Expected: the new tests FAIL. Run the suite before changing anything, to know which `App.test.tsx` errors are already on `main`.
- [ ] **Step 3: Implement** as in screen 3.
  - The bar has `role="status"`. It is in the pane where the title was typed, or in the left one when that pane is gone.
  - `EditorPane` calls `onTitleLeft` on the field's blur and in `onCleanup`.
  - `changed` sends `RELOAD_EVENT` for each id, calls `refreshAll()` and adds 1 to `revision`.
  - The "Links" section has a native `<select>` with the caption below. The palette gets "When renaming a note…".
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings` and `cd app && pnpm test && pnpm build`. Expected: PASS, apart from the errors noted in Step 2.
- [ ] **Step 5: Commit** `feat(tauri): update links on rename`.

### Task 8: Docs and full suite

**Files:**
- Modify:
  - `README.md`: a part "When you rename a note" in "Links between notes", in place of the sentence that a renamed note loses its old links; and the line in "Features";
  - `docs/architecture.md`: `rename.rs`;
  - `docs/superpowers/specs/2026-12-22-rename-links-design.md`: "Calls made while building" from the Rulings above and any made during the build.

- [ ] **Step 1: Write the README part.**
  - When the question comes, what Update Links changes and what it leaves (code, `[[Note|alias]]`, `[[Note#Heading]]`), Undo and version history, and where the setting is in each app.
  - Agents: a rename through `update_note` changes no links and says how many notes still link.
  - **Known limits:**
    - links in locked notes are not checked or changed: look through them yourself after a rename;
    - a title that is empty or has `[`, `]`, `` ` `` or `|` can't be linked to, so nothing is offered until it changes again;
    - if another note still has the old title, the links stay and lead to that one;
    - `[[Old]]` written on another device before it learned of the rename stays;
    - if two devices rename the same note before syncing, the links can end up with both titles together: fix those by hand, or restore the note's earlier version;
    - when you rename a Personal or locked note, its new title goes into the ordinary notes that link to it, which agents and the export can read.
  - **Check by hand:** the list from Task 5, and the same for the iPhone and for Windows and Linux.
- [ ] **Step 2: Run every suite:**
  - `cargo test --workspace` and `cargo clippy --workspace -- -D warnings`;
  - `apple/scripts/build-core.sh`, then `swift test --package-path apple/WaymarkKit`;
  - `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`;
  - `apple/scripts/build-core.sh --ios`, then `apple/scripts/phone-test.sh`;
  - `cd app && pnpm test && pnpm build`.

  Expected: all pass, apart from any `App.test.tsx` errors already on `main`.
- [ ] **Step 3: Commit** `docs: updating links when a note is renamed`.
