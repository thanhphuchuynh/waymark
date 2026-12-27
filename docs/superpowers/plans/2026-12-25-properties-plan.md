# Properties and Nested Tags Implementation Plan (1 of 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Tags nest (`#study/english/ets`) and can be renamed, moved, merged and deleted. A tag can carry fields (text, number, date, select, multi-select, checkbox, URL); every note with the tag shows them under its title, search and agents can filter by them, and agents can set them.

**Architecture:** A rename is one record in the workspace document. Notes keep the name they were tagged with, and names are translated when they are read (`crates/core/src/tags.rs`). Field definitions are entries in a workspace map, keyed by field id. Values are a map in each note's own Loro document, so a lock seals them with the text (`crates/core/src/props.rs`). The index gets one column with a note's values; filters run in Rust over it. The Mac app and the Tauri app use the same calls through UniFFI and Tauri commands.

**Tech Stack:** Rust (`crates/core` with Loro and SQLite, `crates/ffi` with UniFFI), Swift (WaymarkKit, Mac SwiftUI), Tauri 2 + SolidJS (`app/`). No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-24-properties-views-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where they differ. Mockup, read only: `docs/design/waymark/MacProperties.dc.html`, states "Note with properties" and "Nested tags".

**Why two plans.** This one is useful alone: fields are filled in, searched and set by agents without a table. It is mostly core work. `2026-12-25-views-plan.md` adds List, Table and Board, which is two large user interfaces over what this one builds. It starts when this one is merged.

**Relies on these being in `main`**, and `main` in this branch, before Task 1: `backlinks-history` with its fix for title, tags and status changed beside a lock (`MetaFields::now`, `take_late`; every `save` marks the note unsent; this was still uncommitted there when the plan was written), `backlinks-mac-history`, `templates`, `templates-mac-list`, `tables-next`, `tables-mac`. `rename-links`, `importers` and `journal` may land before or after. If a name changed in a merge, use the merged one.

**Left out:** everything in the views plan; relations, formulas, rollups (the design's non-goals); giving several notes a value at once; editing properties in the export folder; bringing back a field deleted long ago (Undo is offered right after).

## Which tasks run at the same time

| Task | Needs | Files it owns |
|---|---|---|
| 1 Core: nested tags and moves | merged branches | new `tags.rs`; `workspace.rs`, `vault.rs`, `note.rs` (`set_tags`), `index.rs`, `query.rs`, `tools.rs` (`list_tags`), `model.rs` |
| 2 Core: fields and values | 1 | new `props.rs`; `workspace.rs`, `note.rs`, `index.rs`, `vault.rs`, `templates.rs`, `model.rs` |
| 3 Core: search and rows | 2 | `props.rs`, `query.rs`, `index.rs`, `vault.rs` (`search`) |
| 4 Core: agents, review, export | 3 | `tools.rs`, `review.rs`, `export.rs`, `runtime/src/lib.rs` |
| 5 FFI bridge | 4 | `crates/ffi`, one `switch` in `AgentReview.swift` |
| 6 WaymarkKit | 5 | `apple/WaymarkKit` |
| 7 Mac: tags in the sidebar, tag field | 6 | `SidebarView.swift`, `NoteDetailView.swift` (`TagEditor` only) |
| 8 Mac: property block | 6 | new `PropertyBlock.swift`, `FieldPopover.swift`; one line in `NoteDetailView.swift` |
| 9 Tauri: commands, tags in the sidebar | 3 | `app/src-tauri`, `api.ts`, `fakeVault.ts`, `Sidebar.tsx`, `App.tsx`, `InfoPanel.tsx` |
| 10 Tauri: property block | 9 | new `PropertyBlock.tsx`, `FieldDialog.tsx`; `EditorPane.tsx` |
| 11 Docs and the whole check | 1–10 | `README.md`, `docs/` |
| 12 iPhone, **waits for the iPhone** | 6 | `apple/WaymarkPhone` |

After Task 3: 4 → 5 → 6 in one worktree and 9 → 10 in another. After 6: 7 and 8 in two worktrees (8's one line in `NoteDetailView.swift` is outside `TagEditor`). No task touches `sync.rs`, `Browser.swift` beyond Task 6, or `StyledEditor.swift`.

## What exists and is reused

Tag colours and `TAG_COLORS`; `clean_tags`, which already trims and lowercases; status lists and due dates (not turned into fields); `MetaFields` and the lock record; `index_locked`, `mark_scrub` and `scrub`; `NULL` in a column as the mark of a row an older build wrote; `AgentEdit` and `unwind` for Undo; the front matter writer; the importers, which already accept `/` in tag names.

## Rulings

Decisions made without asking, each with its cost. Task 11 copies them into the spec's "Calls made while building".

**Renaming a tag**

1. **A rename changes no note.** *This replaces a mechanism the user approved: get their yes before Task 1.* It adds one record to a workspace map, `tag_moves`, and every name is translated when it is read. The design rewrote every note. *Why:* a note's save syncs its file and folder to disk, so 2,000 notes hold the vault for tens of seconds, can stop half way, send 2,000 change files, move 2,000 notes to the top of "Date Edited", and on every other device start the same rewrite again. With one record it can't stop half way, a sync round carries about 200 bytes, and Trash, templates, Personal notes, locked notes without their key and notes that arrive next month need nothing. *Cost:* an older Waymark goes on showing the old name on notes tagged before the rename, and the new one on notes tagged after it, until it is updated. Nothing is lost there.
2. **Notes keep a stored name until their tags are edited.** `set_tags` writes only the difference: what was removed goes, what is new is added under its shown name. *Cost:* the name in a `.loro` file can differ from the one on screen. The export folder has the shown one.
3. **The rule for reading names** is in Task 1. It is the same on every device whatever the order of arrival. Two devices that rename the same tag at once end with the later name for all its notes; a parent renamed on one device and its child moved on the other both hold; two tags merged into each other end as one. While planning it was tried on a small Python model, not on Waymark's code: 710,000 random renames, merges, deletes and undos on two devices, among nine names. None left a note under a wrong name on the device that made it, and both devices always agreed. Task 1 repeats that as a Rust test.
4. **Undo of a rename is the reverse rename; undo of a merge or a delete takes the record away,** so the notes are exactly as before. Undo is offered until another move is made here or arrives. If the reverse rename is refused (ruling 6), the record goes instead. *Cost:* notes tagged with the target after a merge stay with the target.
5. **An old name typed again asks first** (design). "Use #learn" is the default. "Keep #study" makes it a tag of its own: only then are notes rewritten, those that still store the old name, 50 at a time with the vault free in between. Until the last is written nothing looks different, so it can stop anywhere. The name of a deleted tag needs no question. Agents, importers and older screens that send an old name get the new one.
6. **Rarely a rename can't be one record,** because a new name was the old name of something else. The core checks every stored name against the wanted result before it saves, for a delete too, and writes out just the notes that would come out wrong. If it still can't (a tag merged into its own parent while a sub-tag has the same last name), it refuses and has changed nothing. *Cost:* in the model, with nine names in all, 1 move in 30 wrote notes out and 1 in 600 was refused; in a real vault, with many more names, it should be much rarer.
7. **Deleting a tag** takes its sub-tags with it after a confirmation. Values stay in the notes. *Cost:* a note tagged with it on an offline device at that moment loses the tag too, until Undo.
8. **A delete and a rename of one tag at the same time:** the later wins.
9. **`tag:` and views count sub-tags.** `tag:ets` also finds `study/english/ets` when no tag is called `ets`: neither app has suggestions in its search field, so the core completes the name. `tag:=study` is exact. *Cost:* in a vault with imported `a/b` tags, `tag:a` finds more than today.
10. **`-tag:x` leaves notes out.** Today the `-` is ignored there and the search finds the opposite. It is the only search typed today whose meaning changes.

**Fields and values**

11. **A field is stored under its own id, with the name of its tag in it,** not under the tag. Its tag is translated like a note's, so a rename or a merge moves no field, and one added offline to the old name turns up under the new one. Each property of a field is a value of its own, so a new name here and a new option there both stay.
12. **Values are a root map, `props`, in the note's document,** not a child of `meta` as the design had it: two devices that each make the child map would lose one of them. `reminder_done` and `peers` are kept the same way. One value per field, the later write wins; for multi-select the whole list. *Cost:* two chips added at once on two devices leave one.
13. **A deleted field or option is only marked.** A value that another device sets meanwhile stays in the note, hidden. A value whose option is deleted shows its name greyed.
14. **Changing a field's type rewrites nothing.** A value is read as the type the field has now, `"4"` as 4. What doesn't fit shows greyed, matches no filter and stays until someone changes it. Text to select makes an option of each different value, up to 50. The design rewrote every note after a confirmation; the confirmation stays. *Cost:* greyed values can linger.
15. **Two fields with one name** (a merge, or two devices at once) both stay: the second shows "State (vocabulary)", after the tag it was made on, or "State 2". Two options with one name count as the first.
16. **A field's name must be new among its tag, the tags above and the tags below.** The design checked only above; below, the same note would show two.
17. **Values:** text is one line of at most 1,000 characters; numbers must be finite, and a range is a rule for the editor and agents, not for values already there; dates are `YYYY-MM-DD`; a URL is kept as typed and only `http`, `https` and `mailto` open. A field of a type this build doesn't know is hidden and kept.

**Who sees what**

18. **Locked:** `props` has one home, the note's own document, and is never in the plain record. So the race that `backlinks-history` just closed for title, tags and status can't happen to it: a value set on another device while this one locks arrives like typing does, is merged with the key or kept sealed until there is one. The index row of a locked note has no values and is scrubbed as today. *Cost:* a locked note shows no values in lists even while it is open; its own block does.
19. **A locked note can't make a new option by typing:** options belong to the tag and are readable. Edit Options does it, on purpose.
20. **A locked note matches no property filter,** `:empty` and negated ones included: "not Done" would say something about it.
21. **Personal** notes and their tags behave in the app as in every list today. There is no Personal space that opens and closes, as the design assumed. Agents don't see a tag, its fields or its options when every note under it is hidden from them.
22. **Trash and templates:** values stay with the note. They are read-only in Trash. A template's values are copied into notes made from it.

**Index**

23. **One new column, `notes.props`, no table.** Filters read it in Rust, as `remind:` does, because fields have types, renamed options and accents that SQL can't compare. *Cost:* a property search reads every note with that tag: fine for 10,000, measured in Task 3.
24. **The version is chosen in the merge into `main`:** whatever `VERSION` `main` has, plus one, even if that number was never released, because an index made by the other branch has the number but not this column. Two branches that both write `6` merge without a word, so Task 2 pins the version together with a hash of `SCHEMA` in a test: two branches that change the schema change that line differently, and git stops. Whoever merges second (this, the journal or another) takes the next number. *Cost:* one rebuild per merge for people who run `main`.

## Global Constraints

- Floors: macOS 15, iOS 18. Offsets into Swift and TypeScript are UTF-16.
- **Nothing readable left behind by a lock:** no value of a locked note in the index file, its log, the export, the workspace document, an agent's answer or a log line. Exception: a name the person gave to an option or typed in a filter, which isn't the note's.
- An older Waymark ignores `tag_moves`, `tag_fields` and `props`, and keeps them: it changes only containers it knows. Its edit of a note's tags writes the names it sees, which are translated here as before.
- Exact copy, both apps:
  - bar, 10 seconds, with **Undo**: "Renamed #study to #learn · 34 notes", "Moved #grammar into #study/english · 3 notes", "Merged #vocabulary into #study/english/vocab · 12 notes", "Deleted #book · 12 notes", "Deleted “Rating”";
  - "Merge #vocabulary into #study/english/vocab?" / "12 notes; its 2 properties move too." / **Merge**;
  - "Delete #study and its 5 sub-tags?" / "34 notes lose the tag. The notes stay, and so do their property values." / **Delete**;
  - "#study was renamed to #learn." / **Use #learn** / **Keep #study**;
  - "#study can't go inside itself"; "Rename the sub-tags of #x first: two of them would get the same name"; "A tag needs a name";
  - "#study already has Source"; "A name can't be empty or contain quotation marks"; "This note has no such property"; "“Author” has 214 different values, too many for options";
  - "Every note tagged #ets (14) gets this field, empty until you fill it in.";
  - "Change “Rating” to Text? 12 notes have a value. What doesn't fit stays in the note, greyed, until you change it.";
  - "Delete “Rating”? 12 notes have a value. It stays in them, hidden."; "Empty".
- Tests use temporary folders with the keychain off and no network (`FolderStore`). None touches the person's vault. Never launch the Mac app as `app.waymark.mac`.
- `waymark_core_ffi.swift` and the Xcode project are generated: `apple/scripts/build-core.sh` before Swift work, `xcodegen --spec apple/project.yml --quiet` after adding Swift files.
- `docs/design/` is read only. No emojis. Comments say why, in the style around them.
- Commit trailers on every commit:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. **A lock on one device while the other sets a value,** in both orders, with and without the key, also when the lock goes away. After it no readable value is in any file of either device, and none is lost. Tests in Task 2.
2. **Two devices rename, move, merge or delete the same corner of the tag tree** before they sync, one of them offline for a month. Same names everywhere, no note without its tag. Tests in Task 1.
3. **A place that answers with the stored name:** a list, a saved note's answer, an agent, the export, a template's copy. Test in Task 1 that walks them all.
4. **Searches typed today** with dots, commas, colons, quotes, `>` and URLs, in a vault with and without fields. Test in Task 3.
5. **An agent learns of a hidden note** through a tag's name, a field, an option, a count or an error text. Tests in Tasks 1 and 4.

---

### Task 1: Core: nested tags, and a rename that is one record

**Files:**
- Create: `crates/core/src/tags.rs`, `crates/core/tests/tags.rs`
- Modify: `crates/core/src/workspace.rs`, `vault.rs`, `note.rs` (`set_tags`), `index.rs` (`Where::tag`, `list`, `search`), `query.rs`, `tools.rs` (`list_tags`), `model.rs`, `lib.rs`
- Test: also `crates/core/tests/sync.rs`, `search.rs`, `tools.rs`, `lock.rs`

**Interfaces:**
- Produces:
  ```rust
  // model.rs
  pub struct TagDef { pub name: String, pub color: String, pub implicit: bool }   // implicit: only a prefix of other tags
  /// What a rename, move, merge or delete did, for the bar and its Undo. `to` is empty for a delete.
  pub struct TagMoved { pub id: String, pub from: String, pub to: String, pub notes: usize, pub merged: bool }
  // tags.rs
  pub(crate) fn clean_path(s: &str) -> String;              // "Study / English/" -> "study/english"
  pub(crate) fn under(tag: &str, parent: &str) -> bool;     // itself or below it
  pub(crate) struct TagTree;                                // built from every move
  impl TagTree { pub(crate) fn new(moves: Vec<TagMove>) -> TagTree; pub(crate) fn now(&self, stored: &str) -> Option<String>; }
  impl Vault {
      pub fn tag_now(&self, name: &str) -> Option<String>;  // the name a typed one stands for; None: deleted
      pub fn rename_tag(&mut self, from: &str, to: &str) -> Result<TagMoved>;
      pub fn delete_tag(&mut self, name: &str) -> Result<TagMoved>;
      pub fn undo_tag_move(&mut self, id: &str) -> Result<()>;
      /// Makes an old name a tag of its own. Writes out at most `batch` notes; answers how many are left.
      pub fn keep_tag(&mut self, name: &str, batch: usize) -> Result<usize>;
      pub(crate) fn shown(&self, meta: NoteMeta) -> NoteMeta;
  }
  // query.rs
  pub struct Query { /* as today */ pub tags: Vec<TagTerm> }  pub struct TagTerm { pub name: String, pub exact: bool, pub not: bool }
  ```
- A move is `tag_moves[<new_id()>]` = JSON `{from, to, at, new}`. `at` is the time in ms, but at least one more than any move already there, so a wrong clock can't put a move before one its author knew. `new`: no shown tag was called `to` or lies under it. `to` empty deletes; `to` equal to `from` starts the name afresh (ruling 5).

**The rule for reading names.** Replay the moves by `(at, id)` on a tree of name parts, whose slots point at tags:
- Leave out a move with `new: false` if a later one has the same `from` and another `to`: only two devices at once make that.
- Find the tag at `from` through the slots, making what is missing. Delete marks it. Afresh removes the first slot on the path that points at a tag living elsewhere, or a deleted one.
- Else find the parent of `to`. Do nothing if that is inside the tag. If the slot is empty, or leads to the tag itself or something in it, the tag moves there and its old slot stays as a pointer. If the slot is empty but `new` is false, make the target first. If another tag is there, merge: the tag points to the target, its sub-tags move over (merging in turn), and its own old names stay with it and are looked up first.
- `now(stored)` follows the slots as far as they go, takes that tag's place in the tree and adds the parts left over. `None` if it or a tag above is deleted.

- [ ] **Step 1: Write the failing tests.**
  - In `tags.rs`, a table over `TagTree::new`, each pair of moves in both time orders:

    | Moves | Expected |
    |---|---|
    | `study→learn` (1), `study→hoc` (2), both new | `study/x`, `learn/x`, `hoc/x` are all `hoc/x`; with the times swapped all `learn/x` |
    | `study→learn` (1, not new), `study→hoc` (2, new) | `study` is `hoc`, `learn` stays `learn`; swapped: all `learn` |
    | `study→learn`, `study/english→languages/english` | `study/english/ets` and `learn/english/ets` are `languages/english/ets`, `study/math` is `learn/math`, both orders |
    | `a→b`, `b→a`, neither new | one tag, the later one's name |
    | `a→b/a`, `b→a/b` | no loop; the later one does nothing |
    | `study→∅` (1), `study→learn` (2) | `learn`; swapped: deleted |
    | `study→learn`, `learn→school`, `school→study` | all three are `study` |
    | `study→learn`, `study→study` | `study` is `study`, `learn` is `learn` |

  - `any_moves_in_any_order_agree`: random renames on two devices from nine short names, with a small generator in the test (no crate): the same names from every order of insertion, `now(now(x)) == now(x)`, each rename, merge and delete exact on the device that made it, Undo gives back every name, a refused one changes nothing, no panic.
  - `tests/tags.rs`: `a_rename_shows_everywhere_at_once` walks every public call that answers with a `NoteMeta` or `NoteSummary` (list, search, note, update, pin, trash, restore, template, reminder, due) for a live, a trashed, a template, a Personal and a locked note without its key; `a_rename_writes_one_file` (modification times of `notes/` unchanged, `updated_at` too); `a_merge_can_be_undone_exactly`; `moving_into_itself_is_refused`; `an_old_name_kept_is_a_new_tag`, with `keep_tag(…, 2)` over five notes stopped after the first call and the vault opened again: nothing looks different, and going on finishes; `a_deleted_name_typed_again_brings_back_no_notes`; `a_name_that_was_something_elses_is_written_out_first`; `the_same_last_name_twice_is_refused` (files unchanged); `a_tag_can_be_renamed_back_by_hand`; `undo_after_another_move_is_refused`; `parents_are_listed_without_an_entry`; `a_child_takes_its_parents_colour`.
  - `tests/search.rs`: `tag:study` finds children and not `studying` or `study_x`; `tag:=study`; `tag:ets` completed; `-tag:`; an old name finds the tag.
  - `tests/sync.rs`: `a_child_added_while_the_parent_is_renamed`; `one_rename_is_one_change` (the round sends the workspace and no note); `an_older_waymark_edits_tags` (raw Loro: clear and push the list on one side): translated, and nothing else in the note changes.
  - `tests/tools.rs`: `list_tags` leaves out a parent whose only children are on hidden notes.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tags --test search --test sync --test tools && cargo test -p waymark-core tags::`. Expected: FAIL (no module `tags`).
- [ ] **Step 3: Implement.**
  - `shown` is used in `meta_of`, `locked_meta`, `save`, `save_locked`, `save_fields`, `listed` and `search`, and nowhere else. `index_note` and `index_locked` go on storing names as the note has them, so a rename touches no row.
  - `to` is translated first, unless it is an old name of `from` itself or of something under it: that is renaming back, and is taken as typed. A `to` whose tag was deleted starts afresh.
  - `rename_tag` and `delete_tag` work out the wanted result for every distinct stored name in the index, try the move on a copy of the moves and names, and compare. For each name that comes out wrong the copy writes it out if it differs from the shown one, else starts the wanted name afresh, and tries again, eight times at most. Only when all come out right is anything saved: first the notes, then the workspace once with all new records. It also gives `to` the tag's colour in `tags` if it has none: an older Waymark lists tags from there.
  - `keep_tag` changes a locked note's record in the same workspace save as the move. A note that can't be read is left out.
  - `set_tags`: with an `over:` pair standing (backlinks-history), write the whole list as now.
  - `tags()`: translate the names in `tags`, drop the old and deleted ones, add the parents. A name without a colour of its own takes the one stored under an old name, else its nearest parent's.
  - `Where::tag` takes the list of stored names that show as the tag or under it, from `SELECT DISTINCT tag`, compared in Rust, so `_` and `%` mean nothing.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): nested tags, and renaming a tag as one record`.

### Task 2: Core: fields on a tag, values in a note

**Files:**
- Create: `crates/core/src/props.rs`, `crates/core/tests/props.rs`
- Modify: `crates/core/src/workspace.rs`, `note.rs`, `index.rs` (column, `VERSION`, `ids`), `vault.rs` (`index_note`, `create_complete_note_as`), `templates.rs`, `model.rs`, `lib.rs`
- Test: also `crates/core/tests/sync.rs`, `lock.rs`, `templates.rs`, `index.rs` (unit)

**Interfaces:**
- Consumes: Task 1 (`TagTree`, `under`, `shown`).
- Produces:
  ```rust
  pub enum FieldKind { Text, Number, Date, Select, Multi, Checkbox, Url }
  pub struct FieldOption { pub id: String, pub name: String, pub color: String }
  /// `tag` is the tag that defines it, as shown now.
  pub struct FieldDef { pub id: String, pub tag: String, pub name: String, pub kind: FieldKind, pub options: Vec<FieldOption>, pub min: Option<f64>, pub max: Option<f64>, pub stars: bool }
  pub struct TagDef { /* Task 1 */ pub fields: Vec<FieldDef> }        // its ancestors' first, root down, then its own
  pub struct NewField { pub name: String, pub kind: FieldKind, pub options: Vec<String>, pub min: Option<f64>, pub max: Option<f64>, pub stars: bool }
  pub struct FieldPatch { pub name: Option<String>, pub kind: Option<FieldKind>, pub range: Option<(Option<f64>, Option<f64>)>, pub stars: Option<bool>, pub before: Option<Option<String>>, pub deleted: Option<bool> }
  pub struct OptionPatch { pub name: Option<String>, pub color: Option<String>, pub before: Option<Option<String>>, pub deleted: Option<bool> }
  /// `Options`: ids, one at most for a select. `Other`: a value that doesn't fit the field's type, as text; never accepted.
  #[serde(tag = "kind", content = "value", rename_all = "lowercase")]
  pub enum PropValue { Text(String), Number(f64), Date(String), Check(bool), Options(Vec<String>), Other(String) }
  pub struct Property { pub field: FieldDef, pub value: Option<PropValue> }
  impl Vault {
      pub fn define_field(&mut self, tag: &str, new: &NewField) -> Result<FieldDef>;
      pub fn edit_field(&mut self, field: &str, patch: &FieldPatch) -> Result<Option<FieldDef>>;   // None: deleted
      pub fn edit_option(&mut self, field: &str, option: Option<&str>, patch: &OptionPatch) -> Result<FieldDef>;  // None: a new one
      pub fn field_usage(&self, field: &str) -> Result<usize>;      // unlocked notes with a value, Trash included
      pub fn properties(&mut self, id: &str) -> Result<Vec<Property>>;  // by tag in path order; an error without the key
      pub fn set_property(&mut self, id: &str, field: &str, value: Option<&PropValue>) -> Result<NoteMeta>;
  }
  pub struct NewNote { /* as today */ pub props: serde_json::Map<String, serde_json::Value> }   // as stored
  pub(crate) fn read_value(raw: &Value, field: &FieldDef) -> Option<PropValue>;                  // ruling 14
  ```
- Stored: `tag_fields[<field id>]` = `ensure_mergeable_map` with `tag`, `name`, `kind`, `pos` (f64, the midpoint when inserted between two), `min`, `max`, `stars`, `deleted`, and a mergeable `options` map of maps `{name, color, pos, deleted}`. In a note, root map `props`: field id to string, f64, bool or list of strings.

- [ ] **Step 1: Write the failing tests.**
  - In `props.rs`: `read_value` as a table: each stored type against each kind (`"4"` as number 4, 4 as text `4`, `"abc"` as number → `Other`, an option id as text → its name, text equal to an option's name → that option, a list of one as select, `"yes"` as checkbox, `2026-13-01` → `Other`).
  - `tests/props.rs`: `a_child_inherits_and_adds` (order STUDY, ENGLISH, ETS, each once with two tags); `values_come_back_with_the_tag`; `the_same_name_above_or_below_is_refused`; `renaming_a_field_or_option_touches_no_note`; `a_merge_keeps_both_fields_of_one_name`; `changing_the_type_touches_no_note` and back again gives the same values; `text_becomes_options`, and 51 values are refused; `bad_values_are_refused` (infinite, no such date, an unknown option, two options for a select, a line break becomes a space); `a_value_moves_the_edit_time_and_makes_no_version`; `a_kind_from_a_newer_waymark_is_kept`; `deleting_a_tag_and_typing_it_again_brings_its_fields_back`.
  - `tests/sync.rs`: `two_devices_add_a_field_and_an_option`; `two_values_of_one_note` (two fields: both stay; one field: the same one on both); `a_field_deleted_while_it_is_filled_in` (hidden, and back after `deleted: false`); `an_older_waymark_edits_the_tags_of_a_note_with_props` (raw Loro clear and push): values intact.
  - Locks, in `tests/lock.rs` and `tests/sync.rs`, each searching every byte under both data folders and the sync folder for the value, the index's `-wal` included: `locking_leaves_no_value_behind`; `a_value_set_while_the_other_device_locks` (B with the key and without: sealed at once, there after unlocking); `a_value_set_while_the_lock_goes_away`; `both_lock_after_setting_a_value`; `the_record_has_no_props` (the workspace document as JSON); `a_locked_note_makes_no_option`.
  - `tests/templates.rs`: `a_templates_values_are_copied`.
  - `index.rs`: `an_older_builds_row_is_read_again` for a `NULL` in `props`; `schema_and_version_go_together`: `assert_eq!((VERSION, hash(SCHEMA)), (…, "…"))`, the first eight hex digits of its SHA-256, with a comment that says ruling 24.
- [ ] **Step 2:** Run `cargo test -p waymark-core`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `props TEXT` in `notes`: the root map as JSON, `{}` when empty and for a locked note. Never `NULL`: that says an older build wrote the row, and it would be read again at every open. `upgrade` drops `notes` already. Set `VERSION` to one more than `main` has.
  - `set_property` goes through `doc_as` and `save`, never `fields`: with a lock and no key it is `NoteLocked`. It refuses a field that none of the note's tags has, and a note in Trash.
  - Text to select: the values come from the column, translated by `read_value`; options go into the definition in the same workspace save as the kind.
  - Clashing names (ruling 15) are worked out when a tag's list is read, never stored.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): fields on tags and values in notes`.

### Task 3: Core: searching values, and a tag's notes as rows

**Files:**
- Modify: `crates/core/src/props.rs`, `query.rs`, `index.rs`, `vault.rs` (`search`), `model.rs`
- Test: `crates/core/tests/search.rs`, `crates/core/tests/props.rs`

**Interfaces:**
- Produces:
  ```rust
  /// Fields and options by id, so a saved filter survives a rename. `values`: option ids, or what was typed.
  pub struct Filter { pub field: String, pub op: FilterOp, pub values: Vec<String>, pub not: bool }
  pub enum FilterOp { Is, Less, AtMost, More, AtLeast, Empty, Any }
  pub struct Query { /* Task 1 */ pub props: Vec<(String, Filter)> }    // the tag it was asked under
  /// `field(path, name)`: the field a qualifier names. `parse_query(s)` is this with no fields.
  pub fn parse_query_with(input: &str, field: &dyn Fn(&str, &str) -> Option<FieldDef>) -> Query;
  /// `sort`: `title`, `edited`, `created`, `tag`, `status` or a field id. `text`: anything the search field takes.
  pub struct RowsQuery { pub tag: String, pub include_subtags: bool, pub filters: Vec<Filter>, pub text: String, pub sort: String, pub descending: bool }
  /// `sub_tags` relative to the tag asked for; `cells` in the order of `TagRows::fields`.
  pub struct TagRow { pub id: String, pub title: String, pub locked: bool, pub status: Option<Status>, pub created_at: i64, pub updated_at: i64, pub sub_tags: Vec<String>, pub cells: Vec<Option<PropValue>> }
  pub struct TagRows { pub tag: String, pub fields: Vec<FieldDef>, pub rows: Vec<TagRow>, pub total: usize, pub in_sub_tags: usize }
  impl Vault { pub fn tag_rows(&self, q: &RowsQuery) -> Result<TagRows>; pub(crate) fn tag_notes(&self, q: &RowsQuery) -> Result<(Vec<FieldDef>, Vec<(NoteMeta, Vec<Option<PropValue>>)>)>; }
  ```
- The grammar. A qualifier is `path.field` and an operator: `:`, `>=`, `<=`, `>`, `<`. The field's name ignores case and accents, with `_` for a space or in quotes, and so can the path be quoted. After `:` or an operator come one or more values with commas between, each bare (up to a space or comma) or quoted. Bare `empty`, `any` and `today` are words; quoted they are values. `:` is equal for select, number, date and checkbox (`yes`/`no`), contains for text and URL, has for multi-select.

- [ ] **Step 1: Write the failing tests.**
  - `query.rs`: `searches_typed_today_mean_the_same`: some 40 strings (`foo.bar:baz`, `https://a.b/c?d=1,2`, `v1.2>v1.1`, `a>=b`, `"book.rating"`, `book.rating`, `1,2`, `e.g.`, `tag:x`, `book:"My Work"`, `due:today`, an open quote) give the same `Query` with and without a vault full of fields, as long as they name none of them. And the grammar as a table: `book.rating>=4`, `book.state:"To read","Reading"`, `ets."target score">=800`, `study/english.progress:"In progress"`, `node.js.state:done` (the last dot splits), `"client work".rate>90`, `-book.state:done`, `book.rating>=` while typing (ignored, as `tag:` is), `book.state:"empty"`.
  - `tests/search.rs`: each operator on each kind; `nguyen` finds "Nguyễn" and `dac` finds "Đắc"; an inherited field on a sub-tag's notes only; a locked note never matches, `:empty` and `-` included; an option's old name finds nothing and its new one does; a value that no option has finds nothing.
  - `tests/props.rs`: `rows_are_sorted`: empty last in both directions, `đ` between `d` and `e`, ties by title then id; `sub_tags_are_relative_and_can_be_left_out`; `rows_count_and_hide` (locked with blank cells, no template, no Trash); `text_narrows_the_rows` (words and qualifiers).
  - `ten_thousand_rows`, `#[ignore]`: note files written with `std::fs::write`, eight fields each; opens the vault, then times `tag_rows` with a filter and a sort, and `set_property` followed by `tag_rows`. Prints both and fails over 150 ms for a query (release).
- [ ] **Step 2:** Run `cargo test -p waymark-core`. Expected: FAIL.
- [ ] **Step 3: Implement.** At the start of each word try the property grammar; if it doesn't name a known tag and field, go back and read the word exactly as today. That is what keeps today's searches. Read the rows of a tag in one query over `note_tags` and `notes`, parse each `props` once, filter and sort in Rust. The ids for `search` go in as one JSON parameter through `json_each`, since a tag can have more notes than SQLite takes parameters. `fold` (compare without case and accents) is NFD without marks, lowercase, `đ` as `d`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`, then `cargo test --release -p waymark-core --test props ten_thousand_rows -- --ignored --nocapture`. Expected: PASS; put the two times in the commit message. Over the limit, stop and say so: the views plan depends on it.
- [ ] **Step 5: Commit** `feat(core): search by property, and a tag's notes as rows`.

### Task 4: Core: agents, their review, and the export folder

**Files:**
- Modify: `crates/core/src/tools.rs`, `review.rs`, `export.rs`, `crates/runtime/src/lib.rs` (`READ_ONLY_TOOLS`), `crates/ffi/src/lib.rs` (the one match on `AgentMetaChange`)
- Test: `crates/core/tests/tools.rs`, `review.rs`, `export.rs`, `crates/mcp/tests/stdio.rs` (two tools more)

**Interfaces:**
- Produces:
  - `list_by_tag {tag, query?, sort?, limit?, include_subtags?}`: JSON `{tag, fields: [{name, type, options, tag}], notes: [{id, title, tags, properties: {name: value}}], more}`. `sort` is a field's name, `title` or `edited`, with `-` in front for descending; `limit` 50, at most 200.
  - `set_property {id, tag, field, value}`: names ignore case; `null` clears. An unknown field or option answers with the ones there are. It makes no options.
  - `read_note` gets a line `properties: {…}` when there are any. `search_notes` describes the qualifiers in one sentence.
  - `AgentMetaChange::Property { name: String, from: Option<String>, to: Option<String> }`, as text to show.
  - Front matter: after `repeat`, per tag that defines fields and has a value here, `<tag>:` with `  "<field>": <value>`. A tag called like a line that is there already (`title`, `status`, `due`…) is written `"#title":`, else the file would have the key twice.

- [ ] **Step 1: Write the failing tests.**
  - `tests/tools.rs`: both tools' answers; `a_hidden_tag_answers_like_none` (Personal and locked notes: no tag, no field, no option, no count, the same error as for a made-up name); rows of hidden notes are neither listed nor counted in `more`; an agent can't rename, merge or define; a locked note's id answers as missing; a template and a trashed note aren't listed.
  - `tests/review.rs`: `an_agents_value_can_be_undone` (3 → 4 → back to 3); `the_persons_value_since_stays`; `two_fields_are_undone_apart`; a field deleted meanwhile isn't listed.
  - `tests/export.rs`: the design's `book:` block; `study:`, `"study/english":` and a tag `title` that has fields; empty and `Other` values; a rename changes only the files of its notes; locked, Personal and Trash as today.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tools --test review --test export && cargo test -p waymark-mcp`. Expected: FAIL.
- [ ] **Step 3: Implement.** `set_property` joins the names in both lists of `call_as` (hidden, and the version before). `unwind` takes a closure, so one value can be followed through the edits by field id with `props` read at each version. Agents' rows come from `tag_notes`, filtered by `hidden_from_agents` before anything is counted.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): agents read and set properties, and the export has them`.

### Task 5: FFI bridge

**Files:** Modify `crates/ffi/src/lib.rs`, `apple/WaymarkKit/Sources/WaymarkKit/AgentReview.swift` (`metaChangeLine`: "Rating 3 → 4", "Rating cleared (was 3)"). Test: `crates/ffi/tests/session.rs`, `ReminderTests.swift` (`metaChangesInReview`).

**Interfaces:** Records and enums as in the core; new fields of `TagDef` have defaults. `Session`: `tag_now`, `rename_tag`, `delete_tag`, `undo_tag_move`, `keep_tag(name, batch: u32) -> u32`, `set_tag_color`, `define_field`, `edit_field`, `edit_option`, `field_usage`, `properties`, `set_property`. `tag_rows` waits for the views plan.

- [ ] **Step 1: Write a failing test** that renames a tag, defines a select, sets it and reads it back through a `Session`.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi --test session`. Expected: FAIL.
- [ ] **Step 3: Implement,** then `apple/scripts/build-core.sh`.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(ffi): tags, fields and values`.

### Task 6: WaymarkKit

**Files:**
- Create: `apple/WaymarkKit/Sources/WaymarkKit/Tags.swift`, `Properties.swift`, `Tests/WaymarkKitTests/TagTests.swift`, `PropertyTests.swift`
- Modify: `Sidebar.swift` (`matches`), `Library.swift`, `Browser.swift`

**Interfaces:**
- Produces:
  ```swift
  public struct TagNode: Identifiable { public let tag: TagDef; public var children: [TagNode]?; public var leaf: String { get } }
  public func tagTree(_ tags: [TagDef]) -> [TagNode]
  public func isUnder(_ tag: String, _ parent: String) -> Bool
  /// Tags to offer for what is typed: whole leaf names first, then beginnings of a part. `taken`: Return takes the first.
  public func tagSuggestions(_ typed: String, in tags: [TagDef]) -> (offers: [String], taken: Bool)
  public func propertyText(_ v: PropValue?, _ f: FieldDef, locale: Locale) -> String   // stars, dates, option names
  public func parseProperty(_ s: String, _ f: FieldDef, locale: Locale) -> PropValue?  // `4,5` in a German locale
  extension Library {
      public func count(tag: String) -> Int          // counted once per refresh, not per row
      public private(set) var tagMoved: TagMoved?    // the bar; gone after 10 seconds or the next change
      public func renameTag(_ from: String, to: String) async; func deleteTag(_ name: String) async; func undoTagMove() async
      public func keepTag(_ name: String) async      // calls the core until nothing is left
      public func oldName(_ typed: String) async -> String?   // the tag it stands for now, if it is an old name
  }
  @Observable public final class PropertyModel     // the open note's block: groups, set, define, edit, reload with the library
  ```
- [ ] **Step 1: Write the failing tests:** the tree with implicit parents; a parent's list and count include its children, `study` isn't the parent of `studying`; suggestions (`ets` offers `study/english/ets` first and Return takes it, `et` offers it and Return makes `et`); the selected tag follows a rename here and one that arrives, and falls back to All Notes when deleted; Undo; text and parsing in two locales; the model drops its values when the note locks and shows none for another note after a quick switch; a value set while the text has unsaved typing loses neither.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter 'Tag|Property'`. Expected: FAIL.
- [ ] **Step 3: Implement.** `Browser` maps `.tag(old)` through `tagNow` in `libraryRefreshed`. Values are set through its queue, as `setTags`. The iPhone uses `matches`, `Library.tags` and `setTags` as they are: its flat list shows parents too, and its build must stay green.
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(kit): tag tree, renames and properties`.

### Task 7: Mac: tags in the sidebar and in a note

**Files:** Modify `apple/Waymark/SidebarView.swift`, `apple/Waymark/NoteDetailView.swift` (`TagEditor`).

- [ ] **Step 1: Implement.**
  - The Tags section is a tree of `DisclosureGroup`s in the tag's colour, the expanded names in `UserDefaults` (`expandedTags`). A parent's badge counts its sub-tags. ⊞ on a tag with fields, read out as "has properties".
  - Drag a tag on a tag to move it in, on the heading for the top level. Its drag text is `tag:<name>`; `noteDrop` and `notebookDrop` must refuse that prefix, or they would look for a note of that name.
  - Menu: **Rename…** (the whole path), **New Sub-tag…** (makes it with its colour, on no note), **Add Property…** (Task 8's popover, wired in the merge), **Colour** (the five), **Delete…**. Merge and delete ask first.
  - The bar sits above the sync line. The window's `UndoManager` gets the same undo, so ⌘Z works from the sidebar.
  - `TagEditor`: suggestions under the field, an extra row "New tag #ets" when Return would take another, and the question for an old name.
- [ ] **Step 2:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet && swift test --package-path apple/WaymarkKit`. Expected: no errors, PASS.
- [ ] **Step 3: Commit** `feat(mac): a tree of tags that can be renamed and moved`.

### Task 8: Mac: the property block

**Files:** Create `apple/Waymark/PropertyBlock.swift`, `apple/Waymark/FieldPopover.swift`. Modify `NoteDetailView.swift` (one view above `AgentBar`, below the title, any rename bar and the reminder).

- [ ] **Step 1: Implement.**
  - One group per tag that defines fields: its leaf name in the tag's colour, the path in the tooltip; rows of icon, name and value as in the mockup. A chevron folds the block to one line, remembered on this Mac. Past 40 % of the height it scrolls by itself, so the text always has room.
  - Editors: a text field in place (text, number, URL, with Return and leaving it saving, Esc not), a graphical `DatePicker` with **Clear**, a searchable list of options that can make one (not in a locked note, ruling 19), a checkbox. Stars are buttons: a click on the present one clears it. A URL opens with ⌘-click or its arrow. What doesn't fit is grey with a tooltip saying so.
  - The name's menu: **Rename…**, **Change Type**, **Edit Options…** (name, colour, order, delete), **Move Up**, **Move Down**, **Delete Property…** (asks with the count, then the bar with Undo). On an inherited field it says whose it is: a change reaches every note under that tag.
  - "＋ Add property to #ets" opens `FieldPopover`: name, type, range and stars, options, the line with the count.
  - Tab from the title goes in, Tab and ⇧Tab through the rows, Esc to the text. Each row is one element for VoiceOver: name, value, "button".
  - Read-only in Trash. Nothing for a note whose tags have no fields.
- [ ] **Step 2:** Run the build and tests of Task 7, Step 2. Expected: no errors, PASS.
- [ ] **Step 3: Commit** `feat(mac): properties under a note's title`.

### Task 9: Tauri: commands, and tags in the sidebar

**Files:**
- Create: `app/src/lib/tags.ts`, `app/src/lib/tags.test.ts`
- Modify: `app/src-tauri/src/commands.rs`, `app/src-tauri/src/lib.rs`, `app/src/api.ts`, `app/src/test/fakeVault.ts`, `app/src/components/Sidebar.tsx`, `InfoPanel.tsx`, `app/src/App.tsx`
- Test: `app/src-tauri/tests/ipc.rs`, `Sidebar.test.tsx`, `InfoPanel.test.tsx`

**Interfaces:** Commands `tag_now`, `rename_tag`, `delete_tag`, `undo_tag_move`, `keep_tag`, `define_field`, `edit_field`, `edit_option`, `field_usage`, `properties`, `set_property` (accepts an agent's edits, as `update_meta` does), and their `api` twins. `tags.ts`: `tagTree`, `isUnder`, `suggest`, as in Task 6, with the same test cases.

- [ ] **Step 1: Write the failing tests:** the commands over IPC; the tree, its counts and stored expansion; F2 or the row's ✎ renames in place, `merge` and `delete` ask in the sidebar's own `alertdialog`; a drop of a tag on a tag moves it, and on a notebook does nothing; the bar with Undo, and Ctrl+Z on a row while it shows; the info panel's tag field with suggestions and the old-name question.
- [ ] **Step 2:** Run `cargo test -p waymark-app --test ipc` and `cd app && pnpm test -- tags Sidebar InfoPanel`. Expected: FAIL. Run the suite first to know what already fails on `main`.
- [ ] **Step 3: Implement.** Row actions as the notebooks have them (`acts`: rename, new sub-tag, delete), so no menu component is needed; colour is a `<select>` there. Dragged as `waymark/tag`. A leaving focus keeps what is half typed, as `leave('.sidebar')` expects.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): a tree of tags that can be renamed and moved`.

### Task 10: Tauri: the property block

**Files:** Create `app/src/components/PropertyBlock.tsx`, `PropertyEditor.tsx`, `FieldDialog.tsx`, `PropertyBlock.test.tsx`, `app/src/lib/props.ts`. Modify `EditorPane.tsx` (between the title and the text), `theme.css`.

**Interfaces:** `PropertyEditor(props: { field: FieldDef; value: PropValue | null; canMake: boolean; onSet: (v: PropValue | null) => void; onDone: () => void })`, which the views plan uses in the table's cells. `props.ts`: `valueText`, `parseValue`.

- [ ] **Step 1: Write the failing tests:** groups and order; each editor sets, clears and cancels; a note switch while an editor is open saves to the note it was opened on; Vim mode and the pane's shortcuts don't get its keys; two panes on one note agree after a change; nothing shows for a locked note without its key, and the values leave the page when it locks; a refused value stays in its field with the reason.
- [ ] **Step 2:** Run `cd app && pnpm test -- PropertyBlock`. Expected: FAIL.
- [ ] **Step 3: Implement** with native controls: `<input type="date">`, `<input type="number">`, `<select>`, checkboxes for multi-select. `FieldDialog` is one more dialog in the app's own list (`dialogOpen`), so shortcuts and typing stay out of the note behind it. A URL opens the way the preview's links do.
- [ ] **Step 4:** Run `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): properties under a note's title`.

### Task 11: Docs and the whole check

**Files:** `README.md` (Organising, Search, Agents: 13 tools, Personal and locked notes: what stays visible, and "Update every device: an older Waymark keeps showing a tag's old name"), `docs/architecture.md`, the design ("Calls made while building").

- [ ] **Step 1:** Write the docs. Everything a person reads says what to do, not how it is stored.
- [ ] **Step 2:** Run `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `apple/scripts/build-core.sh`, `swift test --package-path apple/WaymarkKit`, the Mac build, `apple/scripts/build-core.sh --ios` and the iPhone app's build (it must compile and its tests pass unchanged), `cd app && pnpm test && pnpm build`. Expected: PASS.
- [ ] **Step 3:** In the merge into `main`, set `VERSION` and the pinned hash by ruling 24, then run `cargo test -p waymark-core index`.
- [ ] **Step 4: Commit** `docs: properties and nested tags`.

**Only a person can check:**
- Mac: dragging tags in the sidebar and dropping by mistake on a notebook; ⌘Z after a rename; Tab, Esc and VoiceOver through the block; Vietnamese typing in a text value and an option's name; a long block with a small window.
- Windows and Linux windows: the date field's picker, the drag image of a tag, the `<select>`s' look in both themes, Ctrl+Z in the sidebar.
- Two real devices, one still on v0.1.0: rename there and here, and look at both.

### Task 12: iPhone (waits for the iPhone)

**Files:** `LibraryView.swift`, `NoteView.swift`, new `PropertyBlock.swift`, `apple/WaymarkPhoneUITests`.

- [ ] An outline of tags with a context menu (Rename…, Move to… with a sheet of the tree, New Sub-tag…, Delete…), the bar with Undo; the block folded to "Author · ★★★★☆ · Reading +4" by default, native pickers, `FieldPopover` as a sheet; the tag sheet with suggestions and the old-name question. All from Task 6. Tests through `apple/scripts/phone-test.sh` only.
