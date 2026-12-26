# Importers (Inkdrop, Obsidian, Markdown) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bring notes in from Inkdrop (its local server, or its exported folder), an Obsidian vault and Markdown folders or files, on the Mac and in the Windows and Linux app, with a preview, safe to run again, and without changing anything at the source.

**Architecture:** Each source is a reader in `crates/core/src/import/` that returns the same `Found`; the writer made for Apple Notes creates the notes. The list of open imports moves from `crates/ffi` to `crates/runtime`, so the Mac (through FFI) and the Tauri app (through commands) run the same code. Only `crates/runtime` talks HTTP; the core stays without a network.

**Tech Stack:** Rust, `ureq` 3 (already the sync client), UniFFI, SwiftUI, Tauri 2, SolidJS, Vitest. No new crate in the lock file: `base64` 0.23 is already there through `ureq`, and `crates/runtime` now names it.

**Spec:** `docs/superpowers/specs/2026-12-22-importers-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where they differ. Mockups, read only: `docs/design/waymark/MacImport.dc.html`, `MacImportAppleNotes.dc.html`.

**Relies on these being in `main`**, and `main` in this branch, before Task 1:
- `backlinks-history`: `[[Title]]` resolves; every save marks the note unsent, so an imported note with an old date still syncs; history shows "Imported from …" for `import:<source>`.
- `templates`: `NewNote` and `create_complete_note_as`.
- `rename-links`: `links::holds(title)`, whether a title can stand in `[[…]]`. If it isn't merged, Task 2 adds it as that plan describes (Task 1 there).

If a name changed in the merge, use the merged one.

## Which tasks run at the same time

Tasks in one row share no file, so each can have its own worktree. Merge a row before starting the next. Task 1 creates the module lines and empty files that row B fills, so no two tasks edit a `mod` line.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** what every source shares | `core/src/import/mod.rs`, `text.rs`, `core/src/vault.rs`, `index.rs`, `core/tests/import.rs`; small edits in `folder.rs`, `apple_notes/attachments.rs`, `ffi/src/lib.rs`, `runtime/src/lib.rs`; empty files for row B |
| B | **2** folder and Obsidian reader · **3** open imports in the runtime · **4** Inkdrop | 2: `core/src/import/folder.rs`, `text.rs`, `core/tests/import_folder.rs`. 3: `runtime/src/import.rs`, `runtime/src/lib.rs`, `runtime/tests/import.rs`, `ffi/src/lib.rs`, `ffi/tests/import.rs`. 4: `core/src/import/inkdrop.rs`, `runtime/src/inkdrop.rs`, `runtime/src/server_store.rs`, `runtime/Cargo.toml`, `Cargo.lock` |
| C | **5** the two joined | `runtime/src/import.rs`, `runtime/tests/import.rs`, `ffi/src/lib.rs`, `ffi/tests/import.rs` |
| D | **6** Mac · **7** Windows and Linux | 6: `apple/`. 7: `app/` |
| E | **8** docs and the whole check | `README.md`, `docs/architecture.md`, the design |

## What exists, what changes, what is new

- **Used as it is:** `create_complete_note`, `NewNote`, the synced set of imported sources, notebook creation in `ImportSession`, the media store and its 30-day sweep, history marks, the Mac sheet's Connect, Preview, Done, and its loop with HEIC to JPEG.
- **Made general:** the open-imports list (from `ffi` to `runtime`); the Markdown link scanner (out of `folder.rs`, so Inkdrop uses it); the possible-duplicates warning (every source); the import log (from Swift to the core); saving the imported set (once per flush, not once per note).
- **New:** the Inkdrop client and mapping, Obsidian detection, links that follow a changed title, loose files through the core, the Mac's two tabs, Settings › Import in the Tauri app.

## Rulings

Decisions made without asking, each with what it costs. Task 8 adds any made during the build.

**Running and stopping**

1. **The set of imported sources is saved with the next flush** (every 500 ms, on quit, before sync), not after each note. Today each note rewrites the whole workspace file, which for 10,000 notes is 10,000 growing files. *Cost:* a crash can lose the last half second of the set, so ruling 2.
2. **A preview or an import first adds the `source` of every note in the index to the set.** A note always holds its own source, so a crash never makes a second copy. *Cost:* one query over the index per import.
3. **An imported note doesn't stay in memory** once it is saved. *Cost:* it is read from disk when opened.
4. **When going on would lose something, the import stops:** Inkdrop no longer answers, the source folder is gone, the disk is full. The note at hand isn't made and the next run starts with it. A file that is really missing or refused is a thing to check, and the note keeps the link as it was. This replaces the design's "a failed fetch keeps the original link". *Cost:* the person has to press Import again.
5. **Cancel waits for the note at hand,** up to 10 seconds when Inkdrop hangs. A read before the preview can't be cancelled; closing the sheet drops its result. *Cost:* a closed sheet can go on reading for a moment.
6. **Text is held in memory, images aren't.** All text of the source stays loaded between preview and Done (about the size of its `.md` files); images are only paths or ids, read one at a time. The preview reads every note and opens no image. Limits: 10 MB a file, 1 GB of text, 200,000 files, 64 folder levels. *Cost:* over a limit the read stops with a message and nothing is imported. JPEGs the Mac makes from one note's HEIC photos are still held together, as today.

**What counts as the same note**

7. **Source ids stay as the design has them:** `inkdrop:<_id>`, `obsidian:<vault>/<path>`, `folder:<folder>/<path>`. *Cost:* two folders with one name count as one source; a note moved or renamed at the source comes in again.
8. **`.obsidian` in the folder makes it a vault,** whichever tab was used. *Cost:* none.
9. **Inkdrop's server and its exported folder don't recognise each other's notes.** The preview's "same title and date" line covers it, now for every source. *Cost:* whoever ignores it gets duplicates.
10. **Loose files have no source id:** no preview, no "already imported", as today. *Cost:* dropping a file twice makes two notes.

**Titles, links, tags**

11. **No title changes on import.** Waymark allows two notes with one title. What does change a link's target is a front-matter `title:` or a link by path: `[[folder/Plan]]` and `[[plan-2024]]` become `[[Title]]` of the note they name, when `links::holds` allows it. *Cost:* one title on several linked notes is listed under things to check; the link opens one of them.
12. **`[[Note|alias]]` and `[[Note#Heading]]` stay as written:** Waymark doesn't resolve them, and rewriting would lose the alias or heading. *Cost:* they are plain text.
13. **`[Plan](Plan.md)` becomes `[[Plan]]` only if its text is the title or the file name.** Otherwise the link stays. *Cost:* those don't open a note.
14. **An Inkdrop note link becomes `[[Title]]`,** as Apple Notes' links do. *Cost:* its own text is lost; the title replaces it.
15. **Colours are set only on tags Waymark didn't have.** *Cost:* someone who already has the tag `work` keeps their colour.
16. **Alt text of images is kept;** Obsidian's size (`|300`) isn't. *Cost:* images show at their own size.
17. **Front matter that isn't front matter stays in the text:** no closing `---`, or a top-level line without `:`. Of real front matter only `title` and `tags` are read. *Cost:* Waymark's own export, imported again, has its status, pin, due date and dates only in the `yaml` block.

**Inkdrop**

18. **The address must be `http://` on this computer:** `localhost`, `127.0.0.1` or `[::1]`, without a user, path or query. No proxy, no redirects. *Cost:* an Inkdrop on another computer can't be read.
19. **The first request goes without the password;** it is sent only after Inkdrop's own answer or a 401. *Cost:* one more request.
20. **Continue connects, reads and goes on to the preview,** which shows "Connected to Inkdrop 5.11 · 412 notes found". The mockup shows that line on Connect. *Cost:* one step looks different from the mockup.
21. **The password lives in the open import, in Rust memory only,** and goes when the sheet closes. *Cost:* it is typed again next time.

**Where it goes**

22. **The Mac sheet has four tabs:** Apple Notes, Inkdrop, Obsidian vault, Markdown files, as in `MacImportAppleNotes`. Moving the loose-file drop to the core reader changes `Browser.importFiles`, which the iPhone doesn't use. *Cost:* none.
23. **In the Tauri app it is a section of Settings,** and Settings stays open while it runs, as it does during a sign-in. Loose files go to Unfiled. No shortcut, no drag and drop, no Apple Notes. *Cost:* you can't work in the app during a long import there.
24. **HEIC, SVG, BMP and TIFF are converted on the Mac only.** Elsewhere they are things to check and keep their link. *Cost:* iPhone photos in a vault don't come across on Windows and Linux.

## Global Constraints

- **Read only at the source:** GET requests and file reads. No test may touch a real Inkdrop, a real vault, the person's Waymark vault, the keychain or the network. Use `tempfile` folders and a fake server on `127.0.0.1:0`.
- **A path from a source never leaves its folder and never names a file in Waymark.** Only files the walk listed can be attached; `../`, absolute paths and symlinks resolve to nothing. Images are stored by hash; titles and notebook names are data.
- **The password** never appears in an error, a log, a URL, a `Debug` output, `settings.json` or the keychain. The client type has no `Debug`.
- **Existing rules, no new ones:** what lands in a Personal notebook is Personal (shared rules §4), imports aren't agent edits (§5), an import never changes a note that exists.
- **No network in `crates/core`.** It is also part of `waymark-mcp`.
- **Locks, in this order:** the list of imports (only to look one up), one import, the vault. Never the vault while a file or a request is being read.
- Copy, exact:
  - `Can't connect. Is Inkdrop open with its local server on?`
  - `Username or password is wrong`
  - `Something else answers at this address, not Inkdrop`
  - `The address must be on this computer, like http://localhost:19840`
  - `Inkdrop stopped answering`
  - `Inkdrop's answer is too large`
  - `This folder is too large to import: more than 200,000 files` (or `1 GB of text`)
  - `Import stopped` (the title), then the reason, then `Import again to go on: notes already here are skipped.`
- No emojis. Comments say why, in the style around them. Every commit ends with the two trailers the session was given.

## Review Focus

1. **Run twice, cancelled, or crashed in the middle:** every note is there once, with its images, and nothing half made. Tests in Tasks 1, 3 and 5.
2. **A hostile or odd folder:** `../../.ssh/id_rsa` as an image, a link that loops, a pipe called `x.md`, 100 levels, `Plan.md` beside `plan.md`. Nothing outside the folder is read, nothing hangs. Tests in Task 2.
3. **A server that isn't a well-behaved Inkdrop:** another program, slow, redirecting, endless pages, a huge body; and the password in none of the errors. Tests in Task 4.
4. **Nothing is lost without a word:** a link, a tag, a front-matter key or a file that couldn't come across is still in the text or is listed. Tests in Tasks 1, 2 and 4.
5. **The vault stays usable during a long import:** typing saves, sync runs, memory doesn't grow with images. Tests in Tasks 1 and 3; by hand with a large vault (Task 8).

---

### Task 1: What every source shares

**Files:**
- Modify: `crates/core/src/import/mod.rs`, `crates/core/src/import/folder.rs`, `crates/core/src/import/apple_notes/attachments.rs`, `crates/core/src/vault.rs`, `crates/core/src/index.rs`, `crates/ffi/src/lib.rs` (only what stops compiling), `crates/runtime/src/lib.rs` (module lines)
- Create: `crates/core/src/import/text.rs`; with one doc line each: `crates/core/src/import/inkdrop.rs`, `crates/runtime/src/import.rs`, `crates/runtime/src/inkdrop.rs`
- Test: `crates/core/tests/import.rs`

**Interfaces:**
- Produces, in `import/mod.rs`:
  ```rust
  pub struct ImportItem { /* as today */ pub status: Option<Status> }   // an empty `source`: no dedupe
  pub struct ImportAttachment {
      pub kind: AttachmentKind, pub name: String, pub path: Option<PathBuf>, pub bytes: Option<Vec<u8>>,
      pub original: String,       // the text it came from; goes back in when the file can't
      pub alt: String,
      pub remote: Option<String>, // an id to fetch instead of a path
  }
  pub enum AttachmentKind { /* as today */ Stored(MediaKind, String) }  // already in the media store: hash
  pub struct Found {
      pub items: Vec<ImportItem>,      // what is in the source's trash comes last
      pub trashed: usize,              // how many of them
      pub issues: Vec<ImportIssue>,
      pub root_name: String,           // "From Inkdrop", "From <folder>"
      pub commit_message: &'static str,
      pub tag_colors: HashMap<String, String>,
  }
  pub struct ImportOptions { /* as today */ pub notebook_id: Option<String>, pub tag_colors: HashMap<String, String> }  // Default
  pub fn preview(vault: &mut Vault, items: &[ImportItem], skipped_locked: usize) -> Result<ImportPreview>;
  pub fn write_log(vault: &mut Vault, created: usize, issues: &[ImportIssue]) -> Result<NoteMeta>;
  pub fn read_markdown_folder(dir: &Path) -> Result<Found>;   // was (dir, name) -> (items, issues)
  // ImportSession::write: Err = stop the import; Failed = this note only
  ```
- Produces, in `text.rs`, moved out of `folder.rs`:
  ```rust
  pub(super) struct Reference<'a> { pub embed: bool, pub label: &'a str, pub target: &'a str, pub original: &'a str }
  pub(super) enum Becomes { Attachment(ImportAttachment), Text(String), Unchanged }
  /// Every link, embed and `<img>` outside code goes to `resolve`; `[[x]]` without `!` doesn't.
  /// `tags`: collects inline #tags, if given.
  pub(super) fn rewrite(body: &str, tags: Option<&mut Vec<String>>, resolve: &mut dyn FnMut(Reference) -> Becomes)
      -> (String, Vec<ImportAttachment>);
  ```
- Produces, in `vault.rs`: `pub fn heal_imported_sources(&mut self) -> Result<()>`.

- [ ] **Step 1: Failing tests** in `tests/import.rs`:
  - `the_imported_set_is_saved_once_per_flush`: 50 notes with a source leave the workspace file's bytes as they were, and `has_unsaved()` is true. After `flush()` it is false, and a reopened vault has all 50.
  - `a_crash_before_the_flush_makes_no_duplicates`: write 3 items, `std::mem::forget(vault)`, open again. `preview` says 3 already imported, and `write` gives `AlreadyImported`.
  - `a_note_deleted_for_good_stays_away`: import, trash, empty the Trash, reopen, import: `AlreadyImported`.
  - `a_missing_file_keeps_its_link`: `original` is `![x](gone.png)`; the note's body has it and one issue names `gone.png`. With an empty `original` the place is empty, as Apple Notes has it today.
  - `a_refused_file_keeps_its_link`: 21 MB of PNG, and a `.png` that is text.
  - `a_full_disk_stops_the_import`: a unix test that makes the media folder read-only. `write` returns `Err`, there is no new note, and the source isn't in the set.
  - `placeholders_in_kept_text_are_text`: attachment 0's `original` holds the marker of attachment 1; each is replaced once.
  - `alt_text_is_kept`: `alt: "A map"` gives `![A map](wm-img://…)`; brackets and newlines are taken out.
  - `status_and_tag_colours_come_across`: status `OnHold`; a new tag gets the given colour; a tag that was there keeps its own.
  - `notebooks_match_in_any_case`: "work" goes into the notebook "Work". Next to a Personal "Work" at the top level the note is Personal, by the rule that exists.
  - `loose_items_repeat_and_go_to_the_given_notebook`: `source: ""`, `notebook_id` set, no root: written twice there are two notes, and nothing enters the set.
  - `possible_duplicates_for_every_source`: an `inkdrop:` item with the title and day of an existing note counts.
  - `the_log_lists_everything_to_check`: title `Import log 2026-…`, body `Imported 2 notes`, then `## Things to check` and one line per issue; after 2,000 lines, `and N more`. It is in Inbox; when a listed note is private, it is in the Personal home and `is_private`.
- [ ] **Step 2: Run them.** `cargo test -p waymark-core --test import`. Expected: they don't compile, then fail.
- [ ] **Step 3: Implement.**
  - `vault.rs`: a `sources_unsaved: bool`, set by `create_complete_note_as` instead of saving, read by `has_unsaved`, cleared by `flush` after `save_workspace`. A new tag still saves at once. After a save with a source, the note leaves `self.notes`.
  - `index.rs`: `sources()`, one query: `json_extract(meta_json, '$.source')` where it isn't null. `heal_imported_sources` marks those missing from the set; `preview` and `ImportSession::new` call it.
  - `mod.rs`: replace all markers in one pass over the body. `Error::Io` and `Error::Sqlite` from `add_media` or `create_complete_note` are returned as `Err`; the rest stays an issue or `Failed`. When saving the new note fails, it leaves memory and its file is removed, so the next run can't make a second one. The colours of `opts.tag_colors` are set after the note exists, on tags it created.
  - The log's text is Swift's `writeLog`, and its date uses the vault's time zone like reminders do. It is made with `create_complete_note` without a source.
  - Move the scanner to `text.rs` without changing what it does. `folder.rs` fills `original` and `alt`; Apple Notes leaves them empty. The folder tests that exist must pass as they are, apart from the new signature, alt text and kept links.
  - `pub use folder::*`, so Task 2 adds a function without touching `mod.rs`. `ImportIssue` (both ways) and `ImportPreview` get serde in camelCase, for the Tauri commands.
- [ ] **Step 4: Run** `cargo test -p waymark-core`, `cargo test -p waymark-ffi`, and `cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass.
- [ ] **Step 5: Commit** `feat(core): imports survive a crash, keep links they can't bring, and write their log`.

### Task 2: Folder and Obsidian reader

**Files:**
- Modify: `crates/core/src/import/folder.rs`, `crates/core/src/import/text.rs`; `crates/core/src/links.rs` only if `holds` isn't merged
- Test: `crates/core/tests/import_folder.rs` (new); unit tests in `folder.rs` for `Files` and the limits, which are private

**Interfaces:**
- Consumes: `Found`, `text::rewrite`, `links::{key, wiki_links, holds}`.
- Produces: `pub fn read_markdown_files(paths: &[PathBuf]) -> Result<Found>`: items with an empty `source` and no folders. `import/mod.rs` already re-exports `folder::*`.

- [ ] **Step 1: Failing tests for paths** (fixtures are written into a `tempdir`):
  - `nothing_outside_the_folder_is_read`: a secret beside the folder. `![](../secret.png)`, its absolute path, `file:///…`, `%2e%2e/secret.png`, `..\secret.png`, a symlink to it and a symlinked folder holding it: no attachment has a path outside the folder, and every link is still in the text.
  - `odd_files_dont_hang` (unix): a FIFO called `x.md`, a link to its own folder, a dangling link. Returns; the links are listed.
  - `very_deep_folders_stop`: 70 levels: the note at level 60 comes across, one issue names the folder where it stopped.
  - `limits_stop_the_read`: a unit test with small limits passed in (3 files, 100 bytes): `Err` with the exact copy.
  - `names_that_differ_only_in_case`: a unit test on `Files`, because the Mac's disk can't hold both: `Plan.png` and `plan.png` each resolve to themselves; `PLAN.PNG` to the first.
  - `names_windows_forbids_are_only_data` (unix): folder `a:b?`, file `CON.md`, file `what?.md` keep their names as notebook and title.
- [ ] **Step 2: Failing tests for text:**
  - `broken_front_matter_stays`: no closing `---`; a first line `---` that is a rule; a line without `:`; tabs; `---` with Windows line ends; a BOM. The first three stay in the body whole, the rest are read.
  - `front_matter_tags_in_every_form`: `tags: [a, b]`, a dash list, `a, b`, `a b`, `Tag: x`, `"#a"`. `aliases` and every other key are in the `yaml` block.
  - `hashtags_only_where_they_are_tags`: a table of lines. `#a` in text and `## Plan #work` count. In inline code, a fence, `[#x](y)`, `(page#part)`, `https://a.b/#c`, `[[Note#Heading]]`, `# Heading`, `##`, `a#b`, `#123` they don't.
  - `links_follow_a_changed_title`: `plan-2024.md` with `title: Plan`: `[[plan-2024]]`, `[[sub/plan-2024]]` and `[plan-2024](plan-2024.md)` become `[[Plan]]`. `[[plan-2024|the plan]]`, `[[plan-2024#Goals]]`, `[see this](plan-2024.md)` and links in code don't change. With `title: "a [b]"` nothing changes.
  - `a_title_on_several_notes_is_listed_once`: two linked `Plan` notes, one issue: `2 notes are called “Plan”: links to it open one of them`. Without a link to it, no issue.
  - `a_file_no_note_links_to_is_counted`: one issue, `Not imported: 3 files that no note links to`.
  - `alt_and_size`: `![[a.png|300]]`, `![Map|300x200](a.png)`: alts are "" and "Map".
  - `hostile_lines_are_quick`: a line of 1 MB of `[`, one of `[[`, one of backticks of growing length: done in 5 seconds (minutes if quadratic).
- [ ] **Step 3: Failing tests for the whole folder:** `an_obsidian_vault_is_recognised` (`.obsidian` present: sources `obsidian:<name>/…`, commit `import:obsidian`, root `From <name>`; without it `folder:`); `recordings_come_across` (`![[talk.m4a]]` is `Audio`, a PDF is listed and keeps its link); `the_older_date_is_the_created_one`; `loose_files_look_only_beside_themselves` (title from front matter, then the first `# heading`, then the file name; an image in the same folder is found; one that is only elsewhere, or a symlink, isn't).
- [ ] **Step 4: Run them.** `cargo test -p waymark-core --test import_folder` and `--lib import::folder`. Expected: fail.
- [ ] **Step 5: Implement.**
  - `Files` looks for the exact name first, then `key`. `walk` takes a depth and a running count.
  - After all files are read: a map from path (with and without extension) and from `links::key` of each file name to its item. Rewrite `[[x]]` when `x` names one item whose title has another key and `holds(title)`. `[t](x.md)` by ruling 13.
  - A link, or a pair of code marks, that doesn't close within 4 KB on its line isn't one. This keeps the scanner linear.
  - Drop the first `# heading` rule for folders: there the file name is the title, as today.
  - A folder without a name (`/`, `C:\`) gives the root `From Markdown files`.
- [ ] **Step 6: Run** `cargo test -p waymark-core`. Expected: pass, the older folder tests unchanged. **Commit** `feat(core): read an Obsidian vault, and links that follow a changed title`.

### Task 3: Open imports in the runtime

**Files:**
- Modify: `crates/runtime/src/import.rs`, `crates/runtime/src/lib.rs`, `crates/ffi/src/lib.rs`
- Test: `crates/runtime/tests/import.rs` (new), `crates/ffi/tests/import.rs`

**Interfaces:**
- Consumes: Task 1's `Found`, `preview`, `ImportSession`, `write_log`, `read_markdown_folder(dir)`.
- Produces:
  ```rust
  impl Runtime { pub fn imports(&self) -> &Imports }
  pub struct ScanInfo { pub scan_id: u64, pub count: u32, pub trashed: u32, pub root_name: String,
                        pub version: Option<String>, pub issues: Vec<ImportIssue> }  // Serialize, camelCase
  pub struct WriteOptions { pub root_name: Option<String>, pub keep_dates: bool, pub include_trashed: bool,
                            pub notebook_id: Option<String> }                        // Deserialize, camelCase
  #[serde(tag = "kind")]
  pub enum Written { Created { note_id: String, issues: Vec<ImportIssue> }, AlreadyImported, Failed { issue: ImportIssue } }
  impl Imports {
      /// `trashed_left_out`: notes in the source's trash that `found` doesn't hold (Apple Notes reads again for them).
      pub fn keep(&self, found: Found, locked: u32, trashed_left_out: u32) -> ScanInfo;
      pub fn scan_folder(&self, dir: &Path) -> Result<ScanInfo>;
      pub fn preview(&self, id: u64) -> Result<ImportPreview>;      // counts what isn't in the trash
      pub fn attachments(&self, id: u64, index: u32) -> Result<Vec<(Option<PathBuf>, bool)>>;
      pub fn write_one(&self, id: u64, index: u32, o: &WriteOptions, bytes: Vec<Option<Vec<u8>>>) -> Result<Written>;
      pub fn write_log(&self, created: u32, issues: &[ImportIssue]) -> Result<NoteMeta>;
      pub fn drop_scan(&self, id: u64);
  }
  ```
  `count` is what to walk without the trash; `trashed` more follow. `Err` from `write_one` means stop. FFI's records and methods keep their names; `ScanRecord` gains `trashed`, `root_name`, `version`; `ImportOptionsRecord` gains `notebook_id` (default none); new: `save_import_log(created, issues) -> String`.

- [ ] **Step 1: Failing tests** in `runtime/tests/import.rs`, with folders in a `tempdir`. Those with a FIFO or a symlink are for unix only:
  - `a_second_run_adds_only_what_is_new`: 3 notes with an image; run; add one; run: 1 created, 4 notes in all, the image stored once.
  - `cancel_keeps_what_was_written`: write 2 of 5, drop, scan again: preview says 2 already imported; the other 3 come.
  - `a_folder_that_goes_away_stops_the_import`: rename the folder after the scan: `write_one` of a note with an image is `Err` and makes no note; with the folder back, a new scan imports it.
  - `a_file_deleted_since_the_preview_is_listed`: only the image is gone: the note is created, its link kept, one issue.
  - `a_file_swapped_for_a_link_isnt_read` (unix): after the scan, `a.png` becomes a symlink to a file outside: an issue, and those bytes aren't in the vault.
  - `two_imports_dont_wait_for_each_other`: one stands still reading a FIFO; `preview` of the other answers within 5 seconds, and so does the vault. `ffi`'s `attachment_files_are_read_without_the_vault_lock` keeps passing.
  - `images_are_let_go_one_by_one`: with 3 images, the FIFO as the third: while it waits, the first two are already in the media store.
  - `a_dropped_import_says_so`: any call gives `that import is no longer open`.
  - `ten_thousand_notes`, `#[ignore]`: writes 10,000 small notes, prints the time of scan, preview and import. Run by hand in Task 8.
- [ ] **Step 2: Run them.** `cargo test -p waymark-runtime --test import`. Expected: don't compile, then fail.
- [ ] **Step 3: Implement.** Move `Scan`, `keep`, preview, attachments, `import_one` and `drop_scan` from FFI. The map holds `Arc<Mutex<Scan>>`, so its lock is short. `write_one`, for each attachment: read the bytes without the vault, lock the vault, `add_media`, replace the kind by `Stored`, let the bytes go. Then lock again and `session.write`. Before reading a path in a scan that has a folder: not a symlink, still inside the folder after `canonicalize`, at most 200 MB. (The walk already left out pipes; the tests put one there afterwards, so don't refuse it here.) When a read fails and the scan's folder isn't there any more: `Err`. Before the first attachment, ask `was_imported`. FFI keeps `TempDir` and the Apple Notes scan, and calls `keep`. Don't use anything unix-only here: Windows builds this file.
- [ ] **Step 4: Run** `cargo test -p waymark-runtime`, `cargo test -p waymark-ffi`. Expected: pass. **Commit** `refactor(runtime,ffi): open imports live in the runtime, for both apps`.

### Task 4: Inkdrop

**Files:**
- Modify: `crates/core/src/import/inkdrop.rs`, `crates/runtime/src/inkdrop.rs`, `crates/runtime/src/server_store.rs` (`agent_config` becomes `pub(crate)`), `crates/runtime/Cargo.toml` (`base64 = "0.23"`)
- Test: unit tests in both files

Nothing calls the client before Task 5, so its file starts with `#![allow(dead_code)]`, which Task 5 removes.

**Interfaces:**
- Consumes: `Found`, `text::rewrite`, `agent_config(base, stall)`.
- Produces:
  ```rust
  // core: JSON in, notes out; no network
  impl Reader {
      pub fn new(books: &[Value], tags: &[Value]) -> Reader;
      pub fn add(&mut self, note: &Value) -> bool;   // false: seen before
      pub fn finish(self) -> Found;
  }
  // runtime
  pub(crate) struct Inkdrop { /* base, authorization, agent; no Debug */ }
  pub(crate) enum FileError { Bad(String), Gone(String) }   // this file only; stop
  impl Inkdrop {
      pub(crate) fn connect(address: &str, user: &str, password: &str) -> Result<(Inkdrop, String), String>; // version
      pub(crate) fn read(&self) -> Result<Found, String>;
      pub(crate) fn file(&self, id: &str) -> Result<Vec<u8>, FileError>;
  }
  ```

- [ ] **Step 1: Failing tests for the mapping** (core):
  - `books_become_nested_notebooks`: three levels; a book whose parent is missing goes to the top; two books that are each other's parent don't loop.
  - `every_field_comes_across`: tags by id, all five statuses, `pinned`, dates in milliseconds, source `inkdrop:note:<id>`, commit `import:inkdrop`, root `From Inkdrop`.
  - `images_and_note_links`: `![Map](inkdrop://file:abc)` and `<img src=…>` have `remote: file:abc` and keep their `original`; `[any](inkdrop://note/xyz)`, `inkdrop://note:xyz` and `inkdrop://note/note:xyz` become `[[Title]]`. A link to a note that isn't there stays. Nothing changes in code. `#word` in the text is not a tag.
  - `an_id_is_never_a_path`: `inkdrop://file:../notes`, `file:a?b`, `file:a%2fb` stay as text.
  - `trash_comes_last`: `bookId: "trash"` is at the end and counted; `template` is left out.
  - `an_odd_note_is_listed`: a note without a body, with a number as its title, or `null`: the others come across, one issue each.
  - `colours_are_the_nearest_and_merged_tags_are_listed`: red, orange, pink, brown → `#E07A5F`; yellow → `#F2A93B`; olive, green, teal → `#5FC4A6`; blue → `#7AA7FF`; violet, purple → `#B79CF2`; others none. `Work` and `work` are one tag and one issue.
- [ ] **Step 2: Failing tests for the client** (runtime), against a fake server made with `axum` on `127.0.0.1:0` that records every request:
  - `reads_books_tags_and_all_pages`: 250 notes; every request is a GET; the version comes back.
  - `pages_that_never_end_stop`: a server that ignores `skip`: the second page adds nothing, so it ends with 100 notes.
  - `only_addresses_on_this_computer`: `https://localhost`, `http://example.com`, `http://localhost@example.com`, `http://localhost.example.com`, `http://127.0.0.1:1/path`, `ftp://localhost`, "" are refused before any request. `localhost:19840` without a scheme and a slash at the end are fine.
  - `localhost_reaches_a_server_on_127_0_0_1`.
  - `another_program_is_not_inkdrop`: HTML, JSON without `version`, 404, a 302 elsewhere: the message, the password was never sent, and the redirect's target saw nothing.
  - `a_wrong_password_says_so`: 401 with the password sent.
  - `a_slow_server_gives_up`: the stall time is passed in (200 ms).
  - `a_huge_answer_is_refused`: the page limit is passed in; the message, and the read stops at the limit.
  - `the_password_is_in_no_message`: password `hunter2-Zürich:x`; run every failure above and look for it, and its base64, in each message.
  - `a_file_is_bad_or_the_server_is_gone`: 404, bad base64 and no attachment are `Bad`; a closed port, 401 and 500 are `Gone`.
- [ ] **Step 3: Run them.** `cargo test -p waymark-core --lib import::inkdrop`, `cargo test -p waymark-runtime --lib inkdrop`. Expected: fail.
- [ ] **Step 4: Implement.** Parse the address by hand: scheme, then a host from the list of three, then an optional port, then nothing. `agent_config(base, 10 s)` already has no redirects, no proxy on `http://` and errors as statuses. Limits through `with_config().limit(n)`: 1 MB for `/`, 100 MB for a page, 32 MB for a file (20 MB in base64, with room). Pages of 100 by `skip`; stop at an empty page or one that adds nothing. Each note goes to `Reader::add` and its JSON is let go. The limits of ruling 6 hold here too. Every error becomes one of the messages above; never put `ureq`'s own text in one.
- [ ] **Step 5: Run** both, then `cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass. `git diff Cargo.lock` shows only `base64` under `waymark-runtime`. **Commit** `feat(core,runtime): read Inkdrop through its local server`.

### Task 5: The sources joined

**Files:**
- Modify: `crates/runtime/src/import.rs`, `crates/ffi/src/lib.rs`
- Test: `crates/runtime/tests/import.rs`, `crates/ffi/tests/import.rs`

**Interfaces:**
- Consumes: Tasks 2, 3 and 4.
- Produces: `Imports::scan_files(&self, paths: &[PathBuf]) -> Result<ScanInfo>`, `Imports::scan_inkdrop(&self, address: &str, user: &str, password: &str) -> Result<ScanInfo>`. FFI: `scan_markdown_files(paths: Vec<String>)`, `scan_inkdrop(address, user, password)`, both returning `ScanRecord`; the Swift fixture is unchanged.

- [ ] **Step 1: Failing tests:**
  - `inkdrop_from_connect_to_the_notes`: fake server, 3 notes, one image used by two of them, one note in the trash. Preview: 3 notes, 1 trashed. All written: the notebooks, tags, status, dates and both image links are right, and the image was fetched once.
  - `inkdrop_quits_in_the_middle`: the server goes away after the first note: `Err`, one note; back again, a new scan imports the rest.
  - `an_image_inkdrop_doesnt_have_is_listed`: 404: the note is there with its old link and one issue.
  - `an_imported_note_isnt_fetched_again`: the second run asks for no `/file:`.
  - `loose_files_go_to_the_notebook_given`; again: twice there.
  - `an_import_syncs_once`: two vaults and a shared folder, `keep_dates` with dates in 2019: the second vault has the notes, their notebooks, status and `source`, and there an import says already imported.
  - FFI: `inkdrop_through_ffi`: a refused address is an error whose text is the exact copy.
- [ ] **Step 2: Run,** see them fail. `cargo test -p waymark-runtime --test import`.
- [ ] **Step 3: Implement.** Remove the `allow(dead_code)`. `Scan` holds an optional `Inkdrop` and a map from file id to stored kind and hash. In `write_one` an attachment with `remote` asks the map, then `file()`: `Bad` is an issue, `Gone` is `Err`.
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: pass. **Commit** `feat(runtime,ffi): import from Inkdrop, a vault, a folder or files`.

### Task 6: The Mac's sheet

**Files:**
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/ImportModel.swift`, `Importing.swift`, `apple/Waymark/ImportWindow.swift`, `apple/Waymark/Importer.swift`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/ImportModelTests.swift`, `ImportTests.swift`

**Interfaces:**
- Consumes: Task 5's FFI, through `apple/scripts/build-core.sh`.
- Produces: `ImportModel.connectInkdrop(address:user:password:)`, `ImportModel.source: ScanRecord?` (root name, version), `Browser.importFiles(_:) -> (ids: [String], issues: [ImportIssue])`. `importTitle` and `ImportError` go: the core does both.

- [ ] **Step 1: Failing tests:**
  - `aVaultIsNamedByTheCore`: a folder with `.obsidian`, chosen on either tab: root `From <name>`, history says "Imported from Obsidian".
  - `inkdropErrorsShowOnConnect`: `http://example.com` shows the exact copy, the step stays Connect, and no request is made.
  - `aStoppedImportSaysHowToGoOn`: the folder disappears after the preview: Done has the count so far, and the last issue is `Import stopped` with the reason and the line to go on.
  - `looseFilesGoThroughTheCore`: `filesImportIntoTheSelectedNotebook` keeps its assertions; new ones: front matter gives title and tags, an image beside the file is stored, HEIC becomes JPEG, a 10 MB+ file is an issue.
  - `theLogIsWrittenByTheCore`: `importWithIssuesSavesLogOnce` and `markdownFolderImportsAndSavesALog` pass as they are.
- [ ] **Step 2: Run.** `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit`. Expected: fail.
- [ ] **Step 3: Implement.**
  - The loop (attachments, `jpegIfNeeded`, `importOne`) becomes one function that `run` and `importFiles` share. `importOne` goes through `library.runNetwork`: on the vault's queue, a slow Inkdrop would hold up typing.
  - `ImportWindow`: tabs from an enum, in the order of ruling 22. **Inkdrop**, from the mockup: the text, the box "In Inkdrop, once:", the link "How to turn on Inkdrop's server" (`https://developers.inkdrop.app/data-access/local-http-server`), Address (filled in with `http://localhost:19840`), Username, Password (`SecureField`), and "Can't run the server? Import an exported Markdown folder instead", which opens the Markdown tab. **Continue** needs all three; the password field is emptied once connected and when the sheet closes. **Obsidian vault:** one line and `Choose Vault…`.
  - Preview: the line "Connected to Inkdrop 5.11 · 412 notes found", "Include notes in Inkdrop's Trash (12)" when `trashed > 0`, "Already imported 380 of these. Only the 32 new notes are added. Notes you changed in Waymark are never overwritten." The root name is the scan's. Total is `count`, plus `trashed` when included.
  - Done shows the first 200 issues, then "and N more in the import log".
  - VoiceOver: fields have labels, an error is announced (`AccessibilityNotification.Announcement`), Return is Continue.
- [ ] **Step 4: Run** the tests, then `xcodegen --spec apple/project.yml` and `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -derivedDataPath apple/build/dd build`, and the iPhone scheme. Expected: pass and build. **Commit** `feat(mac): import from Inkdrop and an Obsidian vault`.

### Task 7: Settings › Import on Windows and Linux

**Files:**
- Modify: `app/src-tauri/src/commands.rs`, `app/src-tauri/src/lib.rs`, `app/src/api.ts`, `app/src/test/fakeVault.ts`, `app/src/components/SettingsPanel.tsx`, `app/src/components/SyncPanel.tsx` (exports `createAct`), `app/src/App.tsx`
- Create: `app/src/components/ImportSection.tsx`, `app/src/components/ImportSection.test.tsx`
- Test: also `app/src-tauri/tests/ipc.rs`, `SettingsPanel.test.tsx`, `App.test.tsx`

**Interfaces:**
- Consumes: `Runtime::imports()`, Tasks 3 and 5.
- Produces: commands `import_folder { path }`, `import_files { paths }`, `import_inkdrop { address, user, password }`, `import_preview { scanId }`, `import_one { scanId, index, options }`, `import_log { created, issues }`, `import_drop { scanId }`, all `#[tauri::command(async)]`; `api.importFolder` and so on; `<ImportSection onBlock={(b: Block) => void} onOpen={(id: string) => void} />`; `Section` gains `'import'`.

- [ ] **Step 1: Failing Rust test** in `ipc.rs`: `import_commands_take_camel_case_args`: a folder with a note, a tag and an image goes from `import_folder` to `import_one` and `list_notes`; a refused Inkdrop address is an error string without the password.
- [ ] **Step 2: Failing UI tests** in `ImportSection.test.tsx`:
  - `a folder goes from choose to done`: `open` is asked for a directory; the four counts; Import calls `import_one` for each index; the bar has `role="progressbar"` with its values; Done says "Imported 3 new notes".
  - `cancel stops before the next note`: with a held `import_one`.
  - `a stopped import says how to go on`: `import_one` is rejected: the exact copy, and what was made is counted.
  - `inkdrop's password leaves with the request`: after Continue the field is empty; after a wrong password too, with the focus in it; the error has `role="alert"`; `localStorage` and `settings_set` never see it.
  - `the trash of Inkdrop is only walked when asked`.
  - `things to check are listed and logged`: 250 issues: 200 rows and "and 50 more in the import log"; `import_log` is called once.
  - `the import is let go`: Back, a change of source and unmounting each call `import_drop`.
- [ ] **Step 3: Failing tests for the window:** `SettingsPanel.test.tsx`: Import is in the list between Agents and Export; Esc, the backdrop and Close do nothing while it runs. `App.test.tsx`: "Import Notes…" in the palette opens Settings › Import; Open on an issue closes Settings and opens the note; the list is refreshed after Settings closes.
- [ ] **Step 4: Run.** `cargo test -p waymark-app` and `cd app && pnpm test`. Expected: fail.
- [ ] **Step 5: Implement.** One component with a step signal: source (three radio buttons: Inkdrop, Obsidian vault, Markdown files), preview, running, done, with the Mac's words. `Field`, `Btn` and `Message` come from `ServerSync.tsx`, `createAct` from `SyncPanel.tsx`. Folders and files through `open` of `@tauri-apps/plugin-dialog`; no new permission. The link to Inkdrop's help is text with Copy, as in About. `onBlock('busy')` while it reads or runs. Loose files run at once and show the same Done. `fakeVault.ts` gets the seven commands with a small scan.
- [ ] **Step 6: Run** both again, then `pnpm build`. Expected: pass. **Commit** `feat(tauri): Settings has Import`.

### Task 8: Docs and the whole check

**Files:**
- Modify: `README.md`, `docs/architecture.md`, `docs/superpowers/specs/2026-12-22-importers-design.md`

- [ ] **Step 1: README.** Rename "Import from Apple Notes" to "Import", with Apple Notes as a part of it. Add: how to turn on Inkdrop's server and turn it off again after; what comes across from a vault and what doesn't (aliases, headings, plugins, PDFs, HEIC on Windows and Linux); that a second run adds only new notes and a moved note counts as new; that the server and the exported folder don't know each other's notes; the limits; that a large import into a synced vault uploads its images at the next sync. One line under Features.
- [ ] **Step 2: architecture.md:** `import/` in the drawing's list, and one key idea: readers in the core, HTTP and open imports in the runtime, nothing written at the source.
- [ ] **Step 3: The design:** add "Calls made while building" with the rulings above and any new ones.
- [ ] **Step 4: Run everything:** `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo test -p waymark-runtime --test import -- --ignored --nocapture ten_thousand` (write the times in the README's limits), `cd app && pnpm build && pnpm test`, `apple/scripts/build-core.sh && swift test --package-path apple/WaymarkKit`, both `xcodebuild` schemes. Expected: all pass. CI runs the Rust and UI tests on Windows and Linux.
- [ ] **Step 5: Add "Check import by hand" to the README** with this list, then **commit** `docs: importing from Inkdrop, Obsidian and Markdown`.

**Only a person can check:**

- **A real Inkdrop,** in a spare Waymark vault: the version line; the counts against Inkdrop's own; a wrong password; the server turned off; quitting Inkdrop during the import, then importing again. Whether a copied note link, a pasted image and a drawing look like the forms in Task 4, and the tag colours have those names. Whether `/notes` really holds the Trash and leaves out templates. What "Export as Markdown" writes, and that its folder comes in with its images.
- **A real vault,** a large one if possible: counts, ten notes with images and links compared side by side, time and memory in Activity Monitor, typing in a note meanwhile. A vault in iCloud Drive with files that aren't downloaded. The vault's folder unchanged after (`git status`, if it is in git).
- **Windows:** the folder dialog, a path over 260 characters, a junction, OneDrive files that are online only, a firewall that asks about Inkdrop's port.
- **Linux:** the dialog, `Plan.md` beside `plan.md`, a file name that isn't UTF-8.
- **Both apps:** the keyboard and a screen reader through all three steps; the sheet against the mockup, light and dark.
