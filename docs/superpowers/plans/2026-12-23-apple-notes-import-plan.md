# Apple Notes import Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One import in the Mac app brings every Apple Notes note across (folders, checklists with ticks, images, scans, drawings, recordings, tables, dates, pins, tags), safely re-runnable, with a Markdown-export fallback.

**Architecture:** A new core `import` module turns a source into `ImportItem`s and writes each as one complete note (one save, `source` id recorded in a synced set for dedupe). The Apple Notes reader copies `NoteStore.sqlite` to a temp folder, reads it read-only, decodes the gzip-protobuf bodies and tables, and returns items whose attachments are file paths; the Mac app loads those files (HEIC/TIFF → JPEG with ImageIO) and hands bytes to the core writer. The media store learns audio (`wm-audio://`), shown as a card with play/pause on Mac and iPhone.

**Tech Stack:** Rust (`crates/core`, new deps `prost` and `flate2`; `rusqlite` already there), UniFFI (`crates/ffi`), Swift (WaymarkKit, Mac app AppKit/SwiftUI, ImageIO, AVFoundation).

**Spec:** `docs/superpowers/specs/2026-12-22-apple-notes-import-design.md`, built on `docs/superpowers/specs/2026-12-22-importers-design.md` (foundation parts only) and `docs/superpowers/specs/2026-12-22-personal-locked-audio-images-design.md` §3 (audio in the media store only). `docs/superpowers/specs/2026-12-22-shared-rules.md` wins where they differ.

## Global Constraints

- Never write to Apple Notes' data. The three files `NoteStore.sqlite`, `-wal`, `-shm` are copied to a temp folder and opened read-only (`SQLITE_OPEN_READ_ONLY`); attachment files are read in place, read-only.
- Tests never read the real container `~/Library/Group Containers/group.com.apple.notes` and never the real Waymark vault or Keychain (temp dirs only). Fixtures are synthetic, built from the community schema, with no personal data.
- New core dependencies: `prost` and `flate2` only. Protobuf messages are hand-written `#[derive(prost::Message)]` structs (no `protoc`, no build script).
- Media store: images PNG/JPEG/GIF/WebP up to 20 MB (`MAX_IMAGE_BYTES`, unchanged); audio M4A/AAC, MP3, WAV up to 200 MB, sniffed by magic bytes. Recording reference: `![name](wm-audio://<64 hex>)`. Image reference unchanged: `![](wm-img://<64 hex>)`.
- Source id `applenotes:<ZIDENTIFIER UUID>`; fallback folder import `folder:<folder name>/<relative path>`. Commit message of the single save: `import:applenotes` (fallback: `import:folder`).
- Default destination: a notebook "From Apple Notes"; one child notebook per account ("iCloud", "On My Mac") only when there is more than one account. Options: Keep dates (on), Include Recently Deleted (off; those go to Waymark's Trash).
- Locked (password-protected) notes are skipped and listed. Nothing is silently lost: every unconverted thing is an issue with the note's title.
- Mac only (macOS 15+). The fallback link "Or import notes you exported with File › Export as › Markdown" shows only on macOS 26+, and always in the unsupported-version message on 26+.
- Imports are not agent edits and don't set the agent mark. Imported notes' `updated_at` is the Apple Notes modified date when Keep dates is on.
- Copy (exact): Connect "Reads your notes from Apple Notes on this Mac. Notes only on your iPhone need to be in iCloud first."; unsupported "This version of Apple Notes isn't supported yet. Use Export as Markdown instead"; Done "Imported N notes".

## Review Focus

1. A second import after new notes were added in Apple Notes creates only the new ones, even after the first batch was trashed and the Trash emptied (synced imported-source set). Test in Task 1 and Task 3.
2. A note whose body fails to decode, or an attachment file that is missing, never stops the import and never creates an empty note: the note is either complete or listed. Test in Task 3 and Task 5.
3. Notes is running and writing while the import reads: the copied WAL is read consistently and the original files are untouched (mtime and bytes unchanged). Test in Task 4.
4. A checklist with nested indent and mixed ticked/unticked items round-trips to `- [x]` / `- [ ]` with the same nesting; a monospaced run of several lines becomes one fenced block. Test in Task 5.
5. Another device receives an imported recording through sync and the card plays there (audio blob downloaded by `store_media`, not rejected as "not an image"). Test in Task 2.

---

### Task 1: Note `source`, imported-source set, one-save complete note

**Files:**
- Modify: `crates/core/src/model.rs`, `crates/core/src/note.rs`, `crates/core/src/workspace.rs`, `crates/core/src/vault.rs`, `crates/core/src/lib.rs`
- Test: `crates/core/tests/vault.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Produces: `pub struct NewNote { title: String, body: String, notebook_id: Option<String>, tags: Vec<String>, status: Option<Status>, pinned: bool, trashed: bool, created_at: Option<i64>, updated_at: Option<i64>, source: Option<String>, commit_message: Option<String> }` (Default); `Vault::create_complete_note(&mut self, n: &NewNote) -> Result<NoteMeta>`; `NoteMeta.source: Option<String>` (`#[serde(default)]`); `Vault::imported_sources(&self) -> BTreeSet<String>`; `Vault::was_imported(&self, source: &str) -> bool`. `create_complete_note` records `source` in the workspace set `imported_sources` (a Loro map, key = source id, value = true) in the same save.

- [ ] **Step 1: Write failing tests**
  - `complete_note_is_one_save_with_given_fields`: create with title "Groceries", body "- [ ] milk", tags ["Home","home"] (stored once as "home"), status Active, pinned, created_at 1_600_000_000_000, updated_at 1_600_000_500_000, source "applenotes:A1"; reopen the vault; meta equals those values, body equals the body, `agent == false`, and the note's Loro doc has exactly one change whose commit message is the given one.
  - `imported_source_survives_empty_trash`: create with source, trash it, `empty_trash()`; `was_imported("applenotes:A1")` is still true.
  - `imported_sources_sync`: in `tests/sync.rs`, device A imports source "applenotes:A1"; after a round, device B's `was_imported` is true.
  - `unknown_notebook_is_refused`: notebook id that doesn't exist → `Error::Invalid`, and no note is stored.
- [ ] **Step 2:** Run `cargo test -p waymark-core complete_note imported_source unknown_notebook` — Expected: FAIL (no `create_complete_note`).
- [ ] **Step 3: Implement.** Tag normalisation reuses `update_meta`'s rule. Commit message via Loro `set_next_commit_message` before the single commit. `trashed: true` is how Recently Deleted notes arrive.
- [ ] **Step 4:** Run `cargo test -p waymark-core` — Expected: all pass.
- [ ] **Step 5: Commit** `feat(core): complete-note create with source and imported-source set`

### Task 2: Audio in the media store, `wm-audio://`, sync and GC

**Files:**
- Modify: `crates/core/src/images.rs` (becomes the media store; keep the file name), `crates/core/src/sync.rs`, `crates/core/src/export.rs` only if it pattern-matches image kinds, `crates/ffi/src/lib.rs`
- Test: `crates/core/tests/images.rs`, `crates/runtime/tests/server_sync.rs`

**Interfaces:**
- Produces: `pub const MAX_AUDIO_BYTES: usize = 200 * 1024 * 1024`; `Vault::add_media(&mut self, bytes: &[u8]) -> Result<(String, MediaKind)>` with `pub enum MediaKind { Image, Audio }`; `Vault::media(&self, hash) -> Result<(Vec<u8>, &'static str)>` (mime `audio/mp4`, `audio/mpeg`, `audio/wav`); `add_image` keeps refusing audio (its error text unchanged). FFI: `Session.addMedia(bytes) -> MediaRef { hash, kind }`, `Session.media(hash) -> ImageData` (same record type). `references()` counts both `wm-img://` and `wm-audio://`.
- Sniffing: M4A = `ftyp` at offset 4 with brand `M4A `, `mp42`, `isom` or `M4B `; MP3 = `ID3` or a frame sync `0xFF 0xE?/0xF?`; WAV = `RIFF....WAVE`.

- [ ] **Step 1: Write failing tests**
  - `audio_is_stored_and_read_back`: a 1 KB synthetic M4A header + payload → `add_media` returns `Audio`; `media(hash)` returns the same bytes with `audio/mp4`. Same for MP3 (`ID3`) and WAV.
  - `audio_over_200_mb_is_refused` (use a length check helper, not a 200 MB allocation: expose `pub(crate) fn check_size(kind, len)` and test it).
  - `add_image_still_refuses_audio`.
  - `gc_keeps_referenced_audio`: a note body `![Talk](wm-audio://<hash>)` keeps the file through `collect_images(now + 31 days)`; unreferenced audio is removed.
  - `audio_reaches_the_other_device` (runtime, server sync): device A adds audio and a note referencing it; after rounds, device B's `media(hash)` returns the bytes (Review Focus 5).
- [ ] **Step 2:** Run the tests — Expected: FAIL.
- [ ] **Step 3: Implement.** Extend `KINDS` with `m4a`, `mp3`, `wav`; `store_image` → `store_media(dir, bytes)` with per-kind limits; the sync download path calls `store_media`. Blob naming and server path shape unchanged.
- [ ] **Step 4:** Run `cargo test --workspace` and `cargo clippy --workspace -- -D warnings` — Expected: pass, clean.
- [ ] **Step 5: Commit** `feat(core): audio in the media store`

### Task 3: Import foundation and Markdown-folder reader

**Files:**
- Create: `crates/core/src/import/mod.rs`, `crates/core/src/import/folder.rs`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/import.rs`, fixtures under `crates/core/tests/fixtures/md-export/`

**Interfaces:**
- Consumes: Task 1 `create_complete_note`, `was_imported`; Task 2 `add_media`.
- Produces:
  - `pub struct ImportItem { source: String, title: String, body: String, folder_path: Vec<String>, tags: Vec<String>, pinned: bool, trashed: bool, created_at: Option<i64>, updated_at: Option<i64>, attachments: Vec<ImportAttachment> }` — `body` contains placeholders `\u{FFFC}<n>\u{FFFC}` for `attachments[n]`.
  - `pub struct ImportAttachment { kind: AttachmentKind, name: String, path: Option<PathBuf>, bytes: Option<Vec<u8>> }`, `pub enum AttachmentKind { Image, Audio, Link(String), Unsupported(String /*what*/) }`.
  - `pub struct ImportIssue { note_title: String, message: String, note_id: Option<String> }`.
  - `pub struct ImportOptions { root_name: Option<String> /* "From Apple Notes"; None = top level */, keep_dates: bool, include_trashed: bool, commit_message: String }`.
  - `pub struct ImportPreview { notes: usize, notebooks: usize, images: usize, recordings: usize, tags: usize, already_imported: usize, skipped_locked: usize, trashed_available: usize, possible_duplicates: usize /* folder imports: same title and created date as an existing note */ }`; `pub fn preview(vault: &Vault, items: &[ImportItem], skipped_locked: usize) -> ImportPreview`.
  - `pub struct ImportSession` with `ImportSession::new(vault: &mut Vault, opts: ImportOptions) -> Result<Self>` (creates/reuses the root and folder notebooks lazily; merging into a same-named existing notebook at the chosen level) and `fn write(&mut self, vault: &mut Vault, item: ImportItem) -> Result<WriteOutcome>` where `WriteOutcome { Created(NoteMeta), AlreadyImported, Failed(ImportIssue) }`, plus `issues: Vec<ImportIssue>` for per-attachment problems on created notes. Attachment placeholders become `![](wm-img://h)`, `![name](wm-audio://h)`, `[name](url)`, or are removed with an issue ("PDF not imported: Lease.pdf"). Media over its limit → issue, placeholder removed.
  - `pub fn read_markdown_folder(dir: &Path, folder_name: &str) -> Result<(Vec<ImportItem>, Vec<ImportIssue>)>`: walk, skip dotfiles/`.obsidian`/`.trash`, `.md`/`.markdown`/`.txt` only, ≤10 MB, UTF-8 only; title = front-matter `title:` else file name without extension; front matter removed, `tags:` read (list or comma string), other keys kept as a fenced `yaml` block at the top; inline `#tags` outside code become tags; relative `![alt](path)` and `![[name.png]]` resolved (same folder, then folder-wide by name) into attachments; Apple's export layout (attachments in a sibling folder per file) resolves through the same rule. Dates from file times.
- [ ] **Step 1: Write failing tests**
  - `write_creates_complete_notes_in_folder_tree`: items with folder paths ["Work","Q3"] and ["Work"] under root "From Apple Notes" → notebooks From Apple Notes › Work › Q3; notes in the right notebooks.
  - `second_write_skips_already_imported` (Review Focus 1): write two items, trash+empty one, write the same two again → both `AlreadyImported`, no new notes.
  - `missing_attachment_is_an_issue_not_a_failure` (Review Focus 2): an image attachment whose path doesn't exist → note created without it, one issue naming the note.
  - `unsupported_attachment_listed`: `Unsupported("PDF")` named "Lease.pdf" → issue text "PDF not imported: Lease.pdf".
  - `top_level_merges_into_same_named_notebook`.
  - `folder_reader_front_matter_tags_images`: fixture folder with `a.md` (front matter `title`, `tags: [x, y]`, extra key `aliases`), `sub/b.md` with `![](img/p.png)` and `#inline` tag → items as described; the yaml block keeps `aliases`.
  - `preview_counts`: counts match the items; `already_imported` counts sources in the set.
  - `folder_preview_warns_about_possible_duplicates`: an existing note with the same title and created date as a folder item → `possible_duplicates == 1` (Preview shows the warning; the item is still imported).
- [ ] **Step 2:** Run `cargo test -p waymark-core --test import` — Expected: FAIL.
- [ ] **Step 3: Implement.** Front matter: parse the leading `---` block by hand (keys `title`, `tags`); no YAML dependency.
- [ ] **Step 4:** Run `cargo test --workspace` — Expected: pass.
- [ ] **Step 5: Commit** `feat(core): import foundation and Markdown-folder reader`

### Task 4: Apple Notes reader — copy, accounts, folders, notes

**Files:**
- Create: `crates/core/src/import/apple_notes/mod.rs`, `crates/core/src/import/apple_notes/db.rs`, `crates/core/tests/support/notestore.rs` (synthetic fixture builder)
- Modify: `crates/core/Cargo.toml` (`prost`, `flate2`)
- Test: `crates/core/tests/apple_notes.rs`

**Interfaces:**
- Produces:
  - `pub fn copy_store(container: &Path, tmp: &Path) -> Result<PathBuf>` copies `NoteStore.sqlite`, `-wal`, `-shm` (WAL/SHM optional) and returns the copy's path. Error kinds distinguish "not found" (`Error::NotFound`) from "permission denied" (`Error::Io` with `PermissionDenied`), which the app turns into the permission help.
  - `pub struct AppleNotesScan { accounts: Vec<Account{id, name, note_count}>, items: Vec<ImportItem>, locked: Vec<String /*titles*/>, trashed: usize, issues: Vec<ImportIssue>, unsupported_version: bool }`.
  - `pub fn scan(db_copy: &Path, container: &Path, opts: &ScanOptions{ include_trashed: bool }) -> Result<AppleNotesScan>`: reads `ZICCLOUDSYNCINGOBJECT` (accounts by `ZACCOUNTTYPE`/`ZNAME`, folders by `ZTITLE2` + `ZPARENT`, skipping smart folders `ZFOLDERTYPE = 3` and treating `ZFOLDERTYPE = 1` as Recently Deleted), notes (`ZIDENTIFIER`, `ZFOLDER`, `ZISPINNED`, `ZCREATIONDATE1`/`ZCREATIONDATE3`, `ZMODIFICATIONDATE1`, `ZISPASSWORDPROTECTED`, `ZNOTEDATA` → `ZICNOTEDATA.ZDATA`). Core Data dates are seconds since 2001-01-01 → Unix ms. Column names vary by macOS version: discover with `PRAGMA table_info` and use the first present of the known alternatives. `folder_path` = account name (only if >1 account) + folder chain. `unsupported_version` = more than half of non-locked notes failed to decode.
  - Body decoding lives in Task 5; here `scan` calls `body::to_markdown` through a stub that returns the plain `note_text`.
- Fixture builder: `notestore::Builder` writes a small SQLite with the tables/columns above (in WAL mode, leaving a non-checkpointed WAL) and gzip-protobuf bodies built with the same prost structs; used by Tasks 4–6.
- [ ] **Step 1: Write failing tests**
  - `scan_reads_accounts_folders_notes`: two accounts, nested folders "Work › Q3", a pinned note, a smart folder (skipped), a Recently Deleted note (counted, not in items unless `include_trashed`, then `trashed: true`), a locked note (in `locked`, not items); dates converted (2001 epoch + 0 s → 978_307_200_000).
  - `copy_reads_uncheckpointed_wal_and_leaves_original_untouched` (Review Focus 3): builder leaves a note only in the WAL; `copy_store` + `scan` sees it; the original three files' bytes and mtimes are unchanged.
  - `missing_container_is_not_found`; `unreadable_container_is_permission_denied` (chmod 000 temp dir).
  - `undecodable_bodies_mark_unsupported_version`: 3 of 4 bodies are garbage → `unsupported_version == true`, garbage notes listed as issues.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test apple_notes` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace`, clippy — Expected: pass, clean.
- [ ] **Step 5: Commit** `feat(core): read accounts, folders and notes from Apple Notes`

### Task 5: Note body protobuf → Markdown

**Files:**
- Create: `crates/core/src/import/apple_notes/proto.rs`, `crates/core/src/import/apple_notes/body.rs`
- Test: `crates/core/tests/apple_notes.rs`

**Interfaces:**
- Consumes: Task 4 builder and `scan`.
- Produces: `pub fn to_markdown(gz: &[u8], titles: &HashMap<String,String> /* note UUID → title */) -> Result<(String /*title*/, String /*body*/, Vec<String> /*tags*/, Vec<ImportAttachment>)>`.
- Messages (community schema): `NoteStoreProto{ document=2 }`, `Document{ version=2, note=3 }`, `Note{ note_text=2, attribute_run=5 }`, `AttributeRun{ length=1, paragraph_style=2, font=3, font_weight=5, underlined=6, strikethrough=7, superscript=8, link=9, color=10, attachment_info=12 }`, `ParagraphStyle{ style_type=1, alignment=2, indent_amount=4, checklist=5, block_quote=8 }`, `Checklist{ uuid=1, done=2 }`, `AttachmentInfo{ attachment_identifier=1, type_uti=2 }`. `style_type`: 0 title, 1 heading, 2 subheading, 4 monospaced, 100 dotted, 101 dashed, 102 numbered, 103 checklist. `font_weight`: 1 bold, 2 italic, 3 bold-italic. `length` counts UTF-16 units.
- Mapping per the spec: first line = title, removed from the body; title/heading/subheading → `#`/`##`/`###`; monospaced runs joined into one fenced block; dotted/dashed `- `, numbered `1. `, checklist `- [ ]`/`- [x]`; `indent_amount` → two spaces per level; block quote `> `; bold `**`, italic `*`, strike `~~`, underline plain; links `[text](url)`; `applenotes:note/<id>` links → `[[Title]]` when the UUID is in `titles`, else plain text; `#tag` tokens → tags (text stays); U+FFFC with `attachment_info` → placeholder for Task 6 to resolve.
- [ ] **Step 1: Write failing tests** (each builds a body with the fixture builder)
  - `headings_and_inline_styles`; `checklist_nesting_and_ticks` (Review Focus 4: three items, one nested, middle ticked → `- [ ] a\n  - [x] b\n- [ ] c`); `monospaced_lines_are_one_block` (Review Focus 4); `numbered_and_quote`; `note_links_become_wiki_links_or_text`; `hashtags_become_tags`; `utf16_lengths_with_emoji_and_vietnamese` (runs over "Việt 🎉 **đậm**" land on the right characters); `markdown_special_chars_escaped` (`*`, `_`, `#` at line start in plain text don't turn into formatting).
- [ ] **Step 2:** Run — Expected: FAIL.
- [ ] **Step 3: Implement**; replace Task 4's stub.
- [ ] **Step 4:** Run `cargo test --workspace` — Expected: pass.
- [ ] **Step 5: Commit** `feat(core): convert Apple Notes bodies to Markdown`

### Task 6: Attachments and tables

**Files:**
- Create: `crates/core/src/import/apple_notes/attachments.rs`, `crates/core/src/import/apple_notes/table.rs`
- Test: `crates/core/tests/apple_notes.rs`

**Interfaces:**
- Consumes: Task 5 placeholders (attachment identifier + UTI).
- Produces: `fn resolve(conn, container: &Path, id: &str, uti: &str) -> Vec<ImportAttachment>` (a scan yields several) used by `scan`:
  - images (`public.jpeg`, `public.png`, `public.heic`, `public.tiff`, `com.compuserve.gif`, …): the media file under `Accounts/<account>/Media/<media id>/…` (path from `ZMEDIA` → `ZICCLOUDSYNCINGOBJECT` of the media row); `kind = Image`, `path` set. HEIC/TIFF are passed as-is; the Mac app converts (Task 7).
  - scans `com.apple.paper.doc.scan`: one `Image` per page from each page's cropped image (`FallbackImages`/`Previews` per the schema), in page order.
  - drawings `com.apple.drawing`, `com.apple.drawing.2`, `com.apple.paper`: the fallback PNG/JPEG under `FallbackImages/`.
  - audio `com.apple.m4a-audio`, `public.mpeg-4-audio`, `com.apple.coreaudio-format`: `Audio` with the media file path; name from the attachment title or "Recording".
  - URL previews `public.url`: `Link(url)`.
  - tables `com.apple.notes.table`: `table::to_gfm(mergeable_data_gz)` → inline GFM text (cell text with inline styles); failure → the cells' text as lines + issue "Table couldn't be converted".
  - anything else (PDF `com.adobe.pdf`, files): `Unsupported("<kind>")` named by the file name.
- [ ] **Step 1: Write failing tests** (builder adds media rows and files in a temp container)
  - `photo_attachment_resolves_to_file`; `scan_gives_one_image_per_page_in_order`; `drawing_uses_fallback_image`; `recording_is_audio`; `pdf_is_unsupported_with_name`; `missing_media_file_is_issue` (Review Focus 2); `table_to_gfm` (2×3 table with bold cell); `broken_table_falls_back_to_text_and_issue`.
  - End to end: `scan_then_write_imports_everything`: scan a fixture with a note holding a photo (PNG), a recording (M4A), a checklist, a table → `ImportSession::write` → note body has `wm-img://`, `wm-audio://`, `- [x]`, a GFM table; second run → `AlreadyImported`.
- [ ] **Step 2:** Run — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace`, clippy — Expected: pass, clean.
- [ ] **Step 5: Commit** `feat(core): Apple Notes attachments, scans, drawings, recordings and tables`

### Task 7: FFI and WaymarkKit import model

**Files:**
- Modify: `crates/ffi/src/lib.rs`
- Create: `apple/WaymarkKit/Sources/WaymarkKit/ImportModel.swift`
- Test: `crates/ffi` tests, `apple/WaymarkKit/Tests/WaymarkKitTests/ImportModelTests.swift`

**Interfaces:**
- Consumes: Tasks 3–6.
- Produces (FFI): `Session.scanAppleNotes(container: String, includeTrashed: Bool) -> AppleNotesScanRecord` (copies to a temp dir itself, deletes it after); `Session.scanMarkdownFolder(path: String) -> ScanRecord`; `Session.importPreview(scanId) -> ImportPreview`; `Session.importOne(scanId, index: u32, opts: ImportOptionsRecord, attachmentBytes: [Option<Vec<u8>>]) -> WriteOutcomeRecord`; `Session.dropScan(scanId)`. The scan's items stay in the session (by `scanId`) so Swift doesn't round-trip bodies; Swift asks for each item's attachment list (`scanAttachments(scanId, index)`) to load files.
- Produces (Swift): `@MainActor final class ImportModel: ObservableObject` with `enum Step { connect, permissionNeeded, unsupported, preview(ImportPreview), running(done: Int, total: Int), done(created: Int, issues: [ImportIssue]) }`, `func connectAppleNotes() async`, `func chooseMarkdownFolder(_ url: URL) async`, `func run(options:) async`, `func cancel()` (stops before the next note), `func saveLog() async -> String /*note id*/` (note "Import log <yyyy-MM-dd>" in Inbox). Attachment loading: read the file; if HEIC/TIFF (by UTType of the path or magic), convert with ImageIO to JPEG quality 0.9 at full resolution; then pass bytes. Container path = `FileManager.default.homeDirectoryForCurrentUser/Library/Group Containers/group.com.apple.notes` (injectable for tests).
- [ ] **Step 1: Write failing tests**
  - FFI: `scan_and_import_one_through_ffi` with the fixture builder (Rust test in `crates/ffi`).
  - Swift: `heicIsConvertedToJPEG` (make a HEIC with ImageIO in the test; converted bytes start with `FF D8 FF`, same pixel size); `connectMissingContainerShowsConnectError`; `permissionDeniedGoesToPermissionStep` (chmod 000 temp container); `cancelStopsBeforeNextNote`; `secondRunImportsOnlyNewNotes` using a fixture container written by a small Rust test helper exposed through FFI only in tests (or a committed tiny fixture generated by Task 4's builder — record which in the report).
- [ ] **Step 2:** Run — Expected: FAIL.
- [ ] **Step 3: Implement.** The import runs on the library's queue; progress updates on the main actor per note.
- [ ] **Step 4:** Run `cargo test --workspace`, `swift test --package-path apple/WaymarkKit` — Expected: pass.
- [ ] **Step 5: Commit** `feat(kit): import model with HEIC conversion`

### Task 8: Recording card and playback (Mac and iPhone)

**Files:**
- Modify: `apple/WaymarkKit/Sources/WaymarkKit/MarkdownStyle.swift` (new `MDStyle.audio(hash:, name:)` for a whole `![name](wm-audio://hash)` reference), `apple/Waymark/Editor/StyledEditor.swift`, `apple/Waymark/Editor/MarkdownFragment.swift`, `apple/WaymarkPhone/Editor/PhoneEditor.swift`, `apple/WaymarkPhone/Editor/PhoneFragment.swift`, `apple/WaymarkPhone/Editor/FormattingBar.swift` (paste HEIC → JPEG)
- Create: `apple/WaymarkKit/Sources/WaymarkKit/AudioPlayer.swift`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/MarkdownStyleTests.swift`, a WaymarkPhone UI test

**Interfaces:**
- Consumes: Task 2 `Session.media`.
- Produces: `MDStyle.audio`; `@MainActor final class AudioPlayer: ObservableObject { func toggle(hash: String) async; @Published var playing: String?; @Published var progress: Double }` (AVAudioPlayer from the media bytes; one recording plays at a time). The card is drawn like images (the reference text stays in the storage, dimmed, the card drawn under it): name, length (`m:ss`), Play/Pause, a progress bar. Click/tap on the card toggles playback. The editor never writes styling into the text.
- [ ] **Step 1: Write failing tests**
  - `audioReferenceIsOneRun`: `![Talk](wm-audio://<64 hex>)` → one `.audio` run with the hash and "Talk"; `wm-img` still `.image`.
  - `playerTogglesAndReportsDuration` with a short WAV generated in the test.
  - Phone UI test `recordingCardShowsAndPlays`: a note seeded with a WAV recording shows a "Play" button; tapping shows "Pause".
- [ ] **Step 2:** Run — Expected: FAIL.
- [ ] **Step 3: Implement**; iPhone paste of HEIC converts with the Task 7 helper (moved into WaymarkKit).
- [ ] **Step 4:** Run `swift test`, Mac build, `apple/scripts/build-core.sh --ios` then WaymarkPhone tests (iPhone 16 Pro, iOS 18.6) — Expected: pass.
- [ ] **Step 5: Commit** `feat(apple): recording card with playback`

### Task 9: Mac Import window

**Files:**
- Create: `apple/Waymark/ImportWindow.swift`
- Modify: `apple/Waymark/Importer.swift`, `apple/Waymark/Commands.swift`, `apple/Waymark/WaymarkApp.swift`
- Test: `apple/WaymarkKit/Tests/WaymarkKitTests/ImportModelTests.swift` (model-level), Mac build

**Interfaces:**
- Consumes: Task 7 `ImportModel`.
- Produces: File › Import… (⇧⌘I) opens a sheet with tabs **Apple Notes** (first) and **Markdown files** (folder; today's loose-file import stays on drag-and-drop and on "Choose Files…" in this tab). Steps per the approved mockup (board "Import from Apple Notes"): Connect (accounts with note counts, the copy from Global Constraints, the macOS 26+ fallback link), Permission needed (three steps, **Open System Settings** opening `x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles`, **Try Again**), Preview (counts; "N locked notes will be skipped"; destination "Inside “From Apple Notes”" / "At the top level"; Keep dates; Include Recently Deleted (N)), Running (progress, Cancel), Done ("Imported N notes", Things to check with Open per issue, Show Import Log). Unsupported version → the message and the fallback (26+) .
- [ ] **Step 1: Write failing tests** at the model level: `doneListsIssuesWithNoteIds`, `showImportLogCreatesInboxNote`, `fallbackHiddenBelowMacOS26` (version injectable).
- [ ] **Step 2:** Run — Expected: FAIL.
- [ ] **Step 3: Implement** the views.
- [ ] **Step 4:** Run `swift test`, Mac build — Expected: pass. Then a smoke run on this Mac with a **synthetic fixture container** (injected path via a DEBUG launch argument `--apple-notes-container <dir>`, compiled out of Release), screenshots of every step in the scratchpad. Never point it at the real container.
- [ ] **Step 5: Commit** `feat(mac): Apple Notes import window`

### Task 10: Docs and full suite

**Files:**
- Modify: `README.md` (Import section: Apple Notes, permission, what's kept/skipped, the fallback), `docs/superpowers/specs/2026-12-22-apple-notes-import-design.md` only to record build-time rulings under "Calls made while building".

- [ ] **Step 1:** Write the README section, including "Check against your own notes": open File › Import… › Apple Notes, stop at Preview, compare note and folder counts with Notes; then import and spot-check a checklist, a table, a scan and a recording.
- [ ] **Step 2:** Run the full suite: `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `swift test --package-path apple/WaymarkKit`, Mac build, `apple/scripts/build-core.sh --ios` + WaymarkPhone tests, `cd app && pnpm test` (13 known errors in `App.test.tsx`). Expected: all pass except the known errors.
- [ ] **Step 3: Commit** `docs: Apple Notes import`

The manual "Preview only" check against the user's real Notes is the user's step after merge (Constraints in the spec); no task here reads the real container.
