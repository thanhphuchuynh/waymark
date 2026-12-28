# PDFs with Highlights and Notes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Read PDFs inside Waymark on the Mac, Windows and Linux: a PDF is an item in the vault, highlights and comments are kept beside the file, which never changes, and a highlight becomes a quote in a note that links back to its place.

**Architecture:** A PDF item is a note document with an empty body, one `pdf` value and a map of highlights. The file is stored by its hash in a folder of its own and syncs under a path of its own, so versions of Waymark that don't know PDFs never touch it. PDFKit (Mac) and pdf.js (Windows, Linux) draw pages, read their text and turn selections into rectangles; the core stores, checks, indexes and syncs what they hand over and never parses a PDF.

**Tech Stack:** Rust core with Loro and SQLite FTS5, UniFFI, SwiftUI with AppKit, PDFKit and Vision, Tauri 2, SolidJS, Vitest. One new package: `pdfjs-dist` (ruling 20). No new crate.

**Spec:** `docs/superpowers/specs/2026-12-24-pdf-highlights-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where they differ. Mockup, read only: `docs/design/waymark/MacPdf.dc.html`.

**Relies on these being in `main`**, and `main` in this branch, before Task 1:
- `backlinks-history` and `backlinks-mac-history`: the `links` table, `backlinks`, the links section, every `save` marking the item unsent, the sync state with `gaps`.
- `templates` and `templates-mac-list`: `OpenedNote`, `takeCaret`, `SidebarItem.templates`, `Browser.show`.
- `tables-next`, `tables-mac` and the task of that plan that puts `EditorBlocks` into `StyledEditor`: PDF cards (Task 18) are drawn by it. Tasks 1–17 don't need it.
- `rename-links`: it changes `links.rs`, `index.rs`, `vault.rs`, `tools.rs` and `App.tsx`. The importers plan changes `vault.rs`, `index.rs`, `ffi` and Settings; either may go first, but not at the same time as rows A, B, D and E.

If a name changed in the merge, use the merged one.

## Which tasks run at the same time

Tasks in one row share no file, so each can have its own worktree. Merge a row before starting the next.

| Row | Tasks | Files they own |
|---|---|---|
| A | **1** a place for the files on the server · **2** the PDF item · **3** test PDF and page geometry | 1: `crates/server`, `core/src/sync_store.rs`, `runtime/src/server_store.rs`. 2: `core/src/pdf.rs`, `model.rs`, `note.rs`, `workspace.rs`, `vault.rs`, `lock.rs`, `templates.rs`, `lib.rs`; empty files and `mod` lines for 5 and 6. 3: `testdata/pdf/`, `app/package.json`, `vite.config.ts`, `app/src/lib/pdfGeometry.ts` |
| B | **4** search, index, backlinks · **5** syncing and cleaning up the files | 4: `core/src/index.rs`, `query.rs`, `links.rs`, `vault.rs`, `model.rs`, `lib.rs`, one line in `crates/ffi`. 5: `core/src/pdf_files.rs`, `sync.rs` |
| C | **6** highlights into notes · **7** downloads and status in the runtime | 6: `core/src/pdf_notes.rs`. 7: `runtime/src/lib.rs`, `sync.rs` |
| D | **8** agents · **9** export | 8: `core/src/tools.rs`, `READ_ONLY_TOOLS` in `runtime/src/lib.rs`. 9: `core/src/export.rs` |
| E | **10** FFI · **11** Tauri commands | 10: `crates/ffi`, the generated Swift, one line in `ImageViewerModel.swift`. 11: `app/src-tauri`, `api.ts`, `fakeVault.ts` |
| F | **12** WaymarkKit · **13** Tauri viewer | 12: `apple/WaymarkKit`, one line each in `Style.swift` and the phone's `LibraryView.swift`. 13: `app/src` |
| G | **14** Mac viewer · **15** Tauri panel and notes | 14: `apple/Waymark`. 15: `app/src` |
| H | **16** Mac panel and notes · **17** Tauri library, cards, settings | 16: `apple/Waymark`, `project.yml`. 17: `app/src` |
| I | **18** Mac library, cards, settings | `apple/Waymark`, `EditorBlocks.swift`, `BlockDrawing.swift` |
| J | **19** docs and the whole check | `README.md`, `docs/architecture.md`, the design |
| later | **20**, **21** iPhone, **waits for the iPhone** | `apple/WaymarkPhone` |

The Mac and the Tauri app can be released without each other and without the phone. The sync server is updated first (ruling 3).

## What exists, what changes, what is new

- **Used as it is:** the workspace document's `purged` set, `write_atomic`, `sweep` and its 30 days, `seal`/`open`/`blob_id`, `touch`, `links` and `backlinks`, the found-in label, the reading note as an ordinary note, a second `Browser` for a second editor, `TextRecognizer` (Vision), `wm-img` for pictures in notes, the `katexFonts` Vite plugin as a pattern.
- **Not used:** `store_media`, `MediaKind`, `MediaText` and `MediaTextQueue`. They hold whole files in memory, share a folder and a sync path with older versions, and give one text per file.
- **New:** `pdfs/` and `files/`, the PDF item, page text and its search tables, two viewers, two panels, cards, two agent tools.

## The Windows and Linux viewer

| | Selection and rectangles | WebKitGTK | Size and licence | Scripts and untrusted files |
|---|---|---|---|---|
| **pdf.js, chosen** | text items with positions; we own the overlay | same code as on Windows; the `legacy` build runs on older versions | 1.9 MB of code and 1.8 MB of character maps, fonts and picture decoders, Apache-2.0 | runs in a worker of the web view's own process, under our CSP; form scripts are a separate file we don't ship |
| WebView2's and WebKitGTK's own viewers | none for the page around them | WebKitGTK shows pdf.js of its own or nothing, by distribution | 0 | theirs to decide |
| `pdfium-render` | yes, but a text layer must be built | same everywhere | a native library per system, 5–8 MB, BSD | C++ parser inside our main process, without a sandbox |
| MuPDF | yes | same | AGPL, which our licence can't take | as PDFium |
| Pure Rust crates | page text without reliable positions | same | small, MIT | safe, but not good enough to select from |

Sizes are from memory: Task 3 writes the real ones into the design.

## Rulings

Decisions made without asking, each with what it costs. Task 19 adds any made during the build.

**Files and sync**

1. **PDFs live in `<data>/pdfs/<hash>.pdf` and sync as `files/<blob id>.bin`,** sealed like other media. In `images/` and `blobs/`, where the design put them, an older Waymark on the same folder would upload them as pictures, and every older device and the iPhone would download each PDF again every 30 seconds, refuse it and count it as skipped. *Cost:* the sync server has to learn the path, and the media store's checks are written a second time (about 60 lines).
2. **The workspace document has a map `pdfs`: item id → hash.** It says which files are in use without reading documents, and still does after an older Waymark has locked a PDF item. *Cost:* one more synced entry per PDF, kept after deletion like `purged`.
3. **A sync server that isn't updated answers 400; the round goes on without the files.** Notes and highlights sync, and Sync says so. *Cost:* the user updates the server before PDFs reach other devices.
4. **The limit stays 200 MB, checked before a byte is copied.** A 300 MB scan is refused and stays where it is. The server would take 512 MB; the limit is memory: sealing holds the file about three times. *Cost:* such scans must be made smaller first. **The user can decide otherwise.** `// ponytail: whole file in memory for sealing; seal in parts to raise the limit`.
5. **Copying in is streamed,** 1 MB at a time, hashed on the way, into a temporary file in `pdfs/`, without the vault lock. *Cost:* none.
6. **PDFs are sent after notes and pictures, and one that fails doesn't stop the others.** The round lasts until the last file is sent, as with recordings today. *Cost:* on a slow line, notes written during a large upload wait for it.
7. **Opening a PDF that isn't here downloads it at once,** beside a running round. It shows the size and Cancel, not a percentage: a store reads a file in one call. *Cost:* no progress bar.
8. **A file leaves the sync storage after 30 days without an item** (deleted forever), as pictures do. The day it was first seen unused is kept per device. It goes only if every device active in the last 90 days has written its state in the last 3 days and all it had sent is here: through a cloud folder that stands still, one of them may need what no item here does. A forgotten device doesn't count. *Cost:* the space comes back a month later, and not while a computer is off for some days or its clock is wrong.
9. **With "Keep PDFs downloaded" off, a local copy goes only if this device has read the right bytes from the sync storage.** A listing knows only names, and a cut file is listed too. The clean-up reads each file back; "Remove downloaded PDFs" reads back those this device hasn't read since they were last sent, and says how many stayed. It asks the other devices' states first: a file one of them calls damaged is read again. A file whose item was never sent stays too, and the clean-up leaves one that was deleted for good and added again. Without sync nothing is ever removed. *Cost:* a download per file, once.
10. **The Mac and the Tauri app keep PDFs by default, except those in the Trash. Any other caller of the core doesn't,** so the iPhone never starts to download. *Cost:* one option.
11. **Moving from a folder to a server also moves PDFs this device doesn't hold.** Changing to another folder or turning sync off moves nothing: the confirmation says how many PDFs are only there. A move copies only what the key opens, and stops if an item's PDF is whole neither in the folder nor here. *Cost:* the user may first turn "Keep PDFs downloaded" on.

**The item**

12. **`NoteMeta` gets `pdf`, not `kind`.** One optional value says both that it is a PDF and what to show in a list. *Cost:* the next kind of item adds its own field.
13. **Page text is stored page by page** in a map of its own, not as one `MediaText` value. Two devices that read different pages both count, and a page recognised later replaces only itself. Limits: 2,000 pages, 20,000 characters a page, 10 MB of text; what is beyond isn't searchable. *Cost:* a long book makes its document several MB, which each highlight writes again. Task 2 measures it: over 300 ms for 2,000 full pages, the text moves to a document of its own before release.
14. **Highlights merge field by field.** The same words highlighted on two devices give two highlights. A deleted highlight stays deleted, also when the other device edited its comment meanwhile. Its entry stays in the document, marked `deleted: true`, so an undo brings back that comment too. *Cost:* a duplicate to delete by hand; the words of deleted highlights stay in the document.
15. **Deleting a highlight a note links to asks nothing.** The quote is the note's own text and stays; its link opens the page, and the bar of its card turns grey. Undo brings the highlight back under the same id. *Cost:* none.
16. **A file can't be replaced.** A new edition is a new item. Adding a file the vault already has opens the item that is there, unless that one is in the Trash, or one is Personal and the other place isn't. *Cost:* highlights don't move to a new edition.
17. **A PDF that needs a password can be added.** The password is asked once to count the pages and at each opening, and kept nowhere. Its page text isn't stored, so it isn't searchable; its highlights are. *Cost:* the password is typed often.
18. **PDFs can't be locked, and in Personal their files are plain on disk,** like other Personal media: encrypted in sync, hidden from agents and export. The media store could seal the file, but page text, highlights, search rows and thumbnails would need it too. *Cost:* a secret PDF belongs elsewhere. If a PDF moves into Personal, its reading note doesn't follow; the app says so. Nothing more is written into that note: it counts as none, and the next one is made in Personal.
19. **No version history, no template** for a PDF item. Due dates and reminders work.

**Viewers**

20. **pdf.js: `pdfjs-dist` 6.5.438 exactly, legacy build, display part and worker only.** Not 5.x: a malicious PDF can run JavaScript in 5.7.284, the last one (GHSA-hq66-cqwq-w95j), and only 6.2.108 fixed that. From now on we follow the newest release. No scripting sandbox, no renderer worker, no annotation layer (so no links or forms from the file), XFA off. The options that keep a PDF from bringing code are passed even where the CSP forbids it already. The CSP gains only `connect-src 'self'`, for the character maps in the app's own bundle. WebAssembly stays forbidden. Its four Liberation Sans fonts are under the GPL and stay out: Waymark carries no GPL files. *Cost:* links inside a PDF don't work on Windows and Linux, JPEG 2000 scans draw slowly, and a PDF that doesn't bring its Helvetica or Arial shows in the system's sans-serif where neither is installed.
21. **PDFKit draws in the Mac app's own process,** as in any app that uses it. Links open only `http` and `https`, and jumps inside the file; form fields are read-only. *Cost:* a fault in PDFKit is a fault in Waymark. macOS updates are the only fix.
22. **A position is a rectangle on the page as shown at rotation 0:** crop box cut to the media box, turned by the page's own `/Rotate`, 0 to 1 from the top left. Neither viewer can turn pages. *Cost:* no Rotate button.
23. **"The same words" is tested,** not looked at: both apps select the same words in one test PDF. A word counts as covered when its centre is, and its neighbours' centres must not be. *Cost:* edges may differ by a few points.

**Notes, links, search**

24. **A highlight's card in a note is drawn on the Mac in the editor, in the Tauri app only in Preview.** Its editor shows the Markdown, as it does for tables and pictures. *Cost:* the two look different while writing.
25. **`waymark://` is registered by the Mac app only.** In the Tauri app it works inside Waymark. Registering it there takes a plugin and an installer entry. *Cost:* a link pasted into another app opens only on a Mac.
26. **`[[Title]]` opens a PDF too and counts as a backlink.** The label of a `waymark://` link stays as written when the PDF is renamed. *Cost:* old labels.
27. **Two devices that each make the reading note keep both.** The PDF shows the one written last; the other is an ordinary note with its text. *Cost:* merge by hand.
28. **Text an older app typed into a PDF item is kept** and shown at the top of the highlights panel, with a button that moves it to the reading note. *Cost:* one line of UI almost nobody sees.
29. **Export downloads nothing.** A missing file is counted: the export folder runs by itself every few minutes and would undo ruling 9. *Cost:* turn on "Keep PDFs downloaded" for a full export.
30. **Spotlight gets title, quotes and comments,** not page text. *Cost:* words inside a PDF are found in Waymark only.
31. **Importers still list PDFs under things to check.** *Cost:* PDFs of an Obsidian vault are added by hand.

## Every place that takes an item for a note

| Place | What a PDF does there | Task |
|---|---|---|
| All Notes, notebooks, tags, status, Reminders | listed and counted; "24 pages · 5 highlights" instead of text | 12, 17, 18 |
| "PDFs" in the sidebar | all that aren't in the Trash, Personal included | 12, 17 |
| Trash, Delete Forever | as a note; the file stays 30 more days | 5 |
| Personal | allowed; hidden from agents and export | 8, 9 |
| Lock, template, version history | not offered; the core refuses the first two | 2, 14 |
| Search, `kind:pdf` | "Found in PDF, page 3" | 4 |
| Backlinks, mentions, `[[` list | linked to, listed, never a source | 4 |
| Agents | `read_pdf`, `list_highlights`; text edits refused | 8 |
| Export folder | `.pdf` and `.highlights.md` | 9 |
| Spotlight | ruling 30 | 12 |
| Agent review, Undo | title, tags, notebook, status as for notes | 8 |

**An older Waymark, and the iPhone until its tasks,** shows a PDF item as an empty note with its title. It syncs the document whole, so highlights and page text come back as they were, and it never sees `files/`. If it locks the item, highlights are sealed with it, `pdfs` keeps the file, and the new app shows "Remove Lock to read it"; removing the lock restores everything. If it makes the item a template, the PDF wins.

## Global Constraints

- macOS 15; iOS 18; Tauri at 900×600. Every control has a name for VoiceOver and works from the keyboard. Colour is never the only sign: rows and chips also name it.
- The PDF file is never written to after it is stored. Nothing is ever saved as a `PDFAnnotation`.
- PDFs are untrusted: sizes, page counts, rectangles and text are checked in the core, also when they come from another device.
- Limits: 200 MB · 2,000 pages of text · 20,000 characters a page · 200 rectangles, 10,000 characters of quote and 10,000 of comment a highlight · scanned page: under 20 characters · `read_pdf` 30 pages.
- Colours, as names `yellow green blue pink purple`, tint and solid, the same in light and dark: `#ffe066aa` `#e8b400` · `#8ce99a99` `#2fb344` · `#74c0fc88` `#2f86d6` · `#faa2c188` `#e64980` · `#d0bfff99` `#7950f2`. Any other name (`ai` comes with Break Down) is stored and drawn grey `#8e8e9366` `#8e8e93`.
- Mac shortcuts as in shared rules §7. Tauri: Highlight `Mod-Shift-h`, Make Note `Mod-Shift-m`, separate note `Mod-Shift-Alt-m`, panel `Mod-Shift-p`, reading note `Mod-Shift-o`, Copy Quote with Link `Mod-Shift-c`, find `Mod-f`, all with `pdf: true` in `SHORTCUTS`. If one is taken by then, change it there.
- Exact copy:
  - "PDFs can be at most 200 MB" · "This file isn't a PDF, or it is damaged." · "This PDF needs a password." · "This PDF doesn't allow copying its text." (a selection without text can't be a highlight) · "The PDF itself isn't locked."
  - "Download (6.8 MB)" · "Downloading 6.8 MB…" · "This PDF isn't in your sync storage yet. Open Waymark on the device that added it." · "This PDF isn't on this device."
  - "This PDF is in Trash" with "Restore" · "This PDF was deleted." · "This PDF can't be shown here." with "Save a Copy…" · "This PDF was locked by an older Waymark. Remove Lock to read it."
  - "Found in PDF, page 3" · "24 pages · 5 highlights" · "2 PDFs · 9 notes" · "PDFs" · "No PDFs yet. Drop one here."
  - "Add Comment…" · "Make Note" · "Make Separate Note" · "Open in Notes" · "Copy Quote with Link" · "Look Up" · "Delete Highlight" · "Copy all as Markdown" · "No highlights yet. Select text to start."
  - "Text typed on another device" with "Move to Reading Note" · "Its reading note stays in “Inbox”."
  - Sync: "Keep PDFs downloaded on this device" with "Off: a PDF you open stays until you haven't used it for 30 days." · "Remove downloaded PDFs (1.2 GB)" · "Update your Waymark server to sync PDFs." · "2 PDFs couldn't be sent: <why>" · "4 PDFs are only in the old sync storage and won't be on this device."
  - Export: "2 PDFs not downloaded"
- Tests use temporary vaults, `FolderStore` on a temporary folder or a server started in the test, and `testdata/pdf/`. None touches the person's vault, the keychain, the network, the camera or the microphone. The Mac app is never launched under `app.waymark.mac` for a check: `--data-dir` in the scratchpad, after telling the user that a window opens.
- After adding a Swift file: `xcodegen --spec apple/project.yml --quiet`. After changing `crates/ffi`: `apple/scripts/build-core.sh`.
- Commits end with:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

Most likely first. Each is pinned by a test in the task named.

1. A page that is turned or cropped: the highlight must sit on the words, not beside them, in both apps (Tasks 3 and 12, `words…`).
2. Quotes and titles with Markdown signs, `]`, Vietnamese or a line that starts with `1.`: the note shows the words, and the link still opens (Task 6, `a_quote_shows_the_words_as_they_are`).
3. The disk is full, or the app quits, while a PDF is added or downloaded: no half file under a hash, and the original untouched (Task 2, `a_copy_that_stops_leaves_nothing`; Task 5, `a_damaged_download_is_not_kept`).
4. The same PDF open in two windows, and a highlight deleted in one while its comment is edited in the other: no error, no highlight that comes back (Task 12, `pdfTwoWindows…`).
5. A page that is only a picture: Highlight is off, and its words are found once a Mac has read them, not before (Task 12, `pdfTextIsReadOnce…`; Task 13, `a page without text…`).

---

### Task 1: A place for the files on the server

**Files:**
- Modify: `crates/server/src/blobs.rs`, `crates/server/README.md` (the list of paths), `crates/core/src/sync_store.rs`, `crates/runtime/src/server_store.rs`
- Test: `crates/server/tests/blobs.rs`, `crates/runtime/tests/server_sync.rs`

**Interfaces:**
- Produces:
  - server path `files/<64 hex>.bin`: `parse_path` gives the `BlobPath::Blob` it gives for `blobs/`, so the same rules hold: shared by the account's devices, written once, counted against the quota, any device may delete it. `list` accepts `files`;
  - `StoreError::Unsupported(String)`: the store doesn't know this path. `ServerStore` returns it for status 400; `From<StoreError> for Error` treats it as `Other`. `FolderStore` never returns it.

- [ ] **Step 1: Write the failing tests.**
  - `blobs.rs`: `files_are_shared_and_written_once` (device A puts, B gets the same bytes, a second put of other bytes changes nothing, B deletes, the list is empty); add `files/x.bin`, `files/../vault.json`, `files/a/b.bin` to `path_shapes_outside_the_list_are_400`; `a_file_over_the_cap_is_413`.
  - `server_sync.rs`: `a_path_the_server_does_not_know_is_unsupported`: `ServerStore::list("nothing")` is `Err(StoreError::Unsupported(_))`, while a wrong token stays the error it is today.
- [ ] **Step 2:** Run `cargo test -p waymark-server --test blobs && cargo test -p waymark-runtime --test server_sync`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(server): a place for PDF files`.

### Task 2: The PDF item

**Files:**
- Create: `crates/core/src/pdf.rs`, `crates/core/tests/pdf.rs`
- Create, empty: `crates/core/src/pdf_files.rs`, `pdf_notes.rs`, with their `mod` lines, so that Tasks 4 to 6 don't meet in `lib.rs`
- Modify: `model.rs`, `note.rs`, `workspace.rs`, `vault.rs`, `lock.rs`, `templates.rs`, `lib.rs` in `crates/core/src`

**Interfaces:**
- Produces, in `model.rs` (all `camelCase` in JSON):
  ```rust
  pub struct PdfInfo { pub hash: String, pub name: String, pub pages: u32, pub bytes: u64, pub protected: bool,
                       pub highlights: u32, pub reading_note_id: Option<NoteId> }
  // NoteMeta gains: #[serde(default)] pub pdf: Option<PdfInfo>
  pub struct PdfRect { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
  pub struct Highlight { pub id: String, pub page: u32, pub rects: Vec<PdfRect>, pub color: String, pub text: String,
                         pub comment: Option<String>, pub created_at: i64, pub note_id: Option<NoteId> }
  pub struct PdfItem { pub meta: NoteMeta, pub highlights: Vec<Highlight>,   // by page, then top, then left
                       pub typed: String,                                   // the body, from an older app
                       pub here: bool }                                     // the file is on this device
  pub struct NewPdf { pub hash: String, pub name: String, pub title: Option<String> /* as in the file */, pub pages: u32, pub protected: bool,
                      pub notebook_id: Option<String> }
  pub enum PdfTextSource { Layer, Vision }
  pub struct PdfPageText { pub page: u32, pub text: String, pub source: PdfTextSource }
  pub struct MissingPdfText { pub id: NoteId, pub hash: String, pub pages: Vec<u32> }
  ```
- Produces, in `pdf.rs`:
  ```rust
  pub fn store_pdf(pdfs_dir: &Path, from: &Path) -> Result<(String, u64)>;   // hash, bytes; needs no vault
  pub fn pdf_title(metadata: Option<&str>, file_name: &str) -> String;       // create_pdf uses it
  impl Vault {
      pub fn pdfs_dir(&self) -> PathBuf;
      pub fn pdf_path(&self, hash: &str) -> Option<PathBuf>;                 // None: not on this device
      pub fn pdf_with_hash(&self, hash: &str, notebook_id: Option<&str>) -> Result<Option<NoteId>>;   // ruling 16
      pub fn create_pdf(&mut self, new: NewPdf) -> Result<NoteMeta>;
      pub fn drop_pdf(&mut self, hash: &str) -> Result<()>;                  // only if no item has it
      pub fn pdf(&self, id: &str) -> Result<PdfItem>;
      pub fn add_highlight(&mut self, id: &str, page: u32, rects: Vec<PdfRect>, color: &str, text: &str) -> Result<Highlight>;
      pub fn put_back_highlight(&mut self, id: &str, h: Highlight) -> Result<()>;                     // Undo
      pub fn edit_highlight(&mut self, id: &str, hid: &str, color: Option<&str>, comment: Option<&str>) -> Result<Highlight>;  // "" clears the comment
      pub fn delete_highlight(&mut self, id: &str, hid: &str) -> Result<Highlight>;
      pub fn add_pdf_text(&mut self, id: &str, pages: Vec<PdfPageText>) -> Result<()>;
      pub fn pdf_text(&self, id: &str, from: u32, to: u32) -> Result<Vec<PdfPageText>>;
      pub fn pdfs_missing_text(&self, vision: bool) -> Result<Vec<MissingPdfText>>;
      pub fn set_pdf_thumbnail(&mut self, hash: &str, picture: &[u8]) -> Result<()>;                  // PNG or JPEG, 500 KB at most
      pub fn pdf_thumbnail(&self, hash: &str) -> Result<Option<Vec<u8>>>;
  }
  // WorkspaceDoc
  pub fn set_pdf(&mut self, id: &str, hash: &str);
  pub fn pdfs(&self) -> Vec<(NoteId, String)>;
  ```
- In the document: `meta.kind = "pdf"`; `meta.pdf`, one JSON string `{hash, name, pages, bytes, protected}` that never changes; `meta.reading_note_id`; the map `highlights`, one map per id (12 hex characters, random), whose `rects` are one value, and which gets `deleted: true` instead of being removed; the map `pdf_text`, page number → `{text, source}`.

Rules:
- `store_pdf` wants a regular file; checks the size before it opens it and again while copying; takes `%PDF-` anywhere in the first 1,024 bytes; writes `.incoming-<uuid>` and renames it. Leftovers older than a day are deleted when the vault opens. A file that is already there is kept.
- `create_pdf` writes the workspace entry and the document and flushes. Without the file in `pdfs/` it is an error.
- `pdf_title`: the metadata if, trimmed, it has 3–200 characters, doesn't start with "Microsoft Word", "Microsoft PowerPoint", "Untitled" or "untitled", and doesn't end in a file extension of letters after a dot; else the file name without `.pdf`.
- A rectangle is cut to the page; one that isn't finite or has no area is refused, and skipped when read from a document. A colour is 1–16 lowercase letters. A page is 1 to `pages`. A quote may not be empty.
- Highlight changes `touch` the item. `note_id`, `reading_note_id`, page text and thumbnails don't.
- `pdfs_missing_text(false)`: pages without an entry. `true`: also those with `Layer` text under 20 characters. Only for items with the file here, not protected, not in the Trash, not locked. Pages past a limit are stored as empty, so they aren't asked for again; `Vision` text is never replaced by `Layer`.
- An item in `pdfs` that an older Waymark locked has `meta.pdf` with its hash and zeros, so the apps know what it is; `pdf(id)` is `Error::NoteLocked`.
- `lock_note` and `set_template` refuse a PDF item with `Error::Invalid`. `apply_edit` doesn't: the phone's core is this one (ruling 28).

- [ ] **Step 1: Write the failing tests** in `tests/pdf.rs`, with a 300-byte `%PDF-` file made in the test:
  - `a_pdf_is_an_item_with_an_empty_body`; `the_stored_file_is_byte_for_byte_the_original`; `what_is_not_a_pdf_is_refused` (text, empty, a folder, `%PDF-` at byte 1,020 is taken, at 1,030 it isn't);
  - `over_200_mb_is_refused_before_copying`: a sparse file of 200 MB + 1; nothing is in `pdfs/`;
  - a unit test in `pdf.rs`, `a_copy_that_stops_leaves_nothing`, over the inner `copy_in(from: impl Read, pdfs_dir, limit)`: a reader that fails after 1 MB, and one that goes on past the limit: `pdfs/` is empty after both;
  - `the_same_file_opens_the_item_that_is_there`, and not one in the Trash, nor across Personal, in both directions;
  - `bad_rectangles_colours_and_pages_are_refused`: NaN, no area, page 0 and pages + 1, colour `Yellow!`, an empty quote; and a document with such an entry, written with `loro` directly, reads without it;
  - `two_devices_edit_one_highlight`: colour on one, comment on the other: both stay. `deleting_wins_over_an_edit`. `the_same_words_twice_stay_twice`;
  - `an_undone_deletion_has_the_same_id`; `an_undone_deletion_keeps_what_another_device_wrote`;
  - `highlights_move_the_edited_time_and_page_text_does_not`;
  - `recognised_text_is_not_replaced`, `pages_past_the_limits_are_not_asked_for_again`;
  - `a_pdf_is_never_locked_or_a_template`; `an_older_lock_gives_the_highlights_back`: seal the document as `lock_note` did before this task, remove the lock: `pdf()` is as before;
  - `titles_come_from_the_metadata_when_they_say_something`: a table of ten.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test pdf`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Measure** (`#[ignore]` test `saving_a_highlight_in_a_long_pdf`): 2,000 pages of 2,500 different characters, then `add_highlight` and `flush`; run with `cargo test --release -p waymark-core --test pdf -- --ignored --nocapture`. Over 300 ms: stop and report (ruling 13). Write the number into the design.
- [ ] **Step 5:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 6: Commit** `feat(core): PDF items with highlights and page text`.

### Task 3: The test PDF and page geometry for the web view

**Files:**
- Create: `testdata/pdf/make.py`, `testdata/pdf/words.pdf`, `testdata/pdf/words.json`, `testdata/pdf/quotes.json`, `app/src/lib/pdfGeometry.ts`, `app/src/lib/pdfGeometry.test.ts`, `app/pdfFiles.ts`, `app/pdfFiles.test.ts`, `apple/scripts/pdfjs-mit-licenses.txt`
- Modify: `app/package.json`, the lock file, `app/vite.config.ts`, `app/public/licenses.txt` and what writes it, `apple/scripts/build-render-js.sh`

**Interfaces:**
- Produces:
  - `make.py`, standard library only, writes both files the same each time. Courier 12, so every letter is 7.2 points wide. Pages: 1 plain; 2 with `/Rotate 90` and a crop box; 3 with a crop box that starts at (50, 80) inside the media box; the four margins of a crop all differ, so that a wrong one, or a crop after the turn, shows; 4 a picture without text; 5 two columns. `words.json`: `[{page, word, box: [x, y, w, h]}]`, boxes as in ruling 22, and `selections: [{page, from, to, text}]` by word index, one across two lines on each page with text;
  - `quotes.json`: `[{markdown, kind, id, page, highlight, label, quote}]`, for Tasks 4, 6, 12 and 17. `kind` is `card` (a line with only the link, not in a blockquote), `quote` (a blockquote whose last line is only the link, with or without `— ` before it; a comment is a paragraph after it and not in `quote`), `link` (anywhere else, another line of a blockquote too) or `null`, and then all else but `markdown` is `null`: in code, or a bad id, page or `h`, for which the whole link is none. It has: a card line, a quote card, one without `— `, escapes, no `h`, an unknown extra parameter (ignored), a comment after a quote, a link in the middle of a sentence and one in a blockquote above its last line, a bad id, `page=0` and `100001`, a bad `h`, `WAYMARK://`, one in a fence and one in inline code, and `https://waymark://pdf/…`;
  - in `pdfGeometry.ts`:
    ```ts
    export type Item = { str: string; dir: string; transform: number[]; width: number; height: number }        // pdf.js TextItem
    export type Point = { item: number; offset: number }
    export type Rect = [x: number, y: number, w: number, h: number]
    /** One rectangle per line of text between two points, 0 to 1 on the page as shown. */
    export function rectsFor(items: Item[], viewport: { width: number; height: number; transform: number[] },
      start: Point, end: Point, measure: (text: string) => number): Rect[]
    export function quoteFor(items: Item[], start: Point, end: Point): string   // lines joined by a space, a hyphen at a line's end kept
    ```
  - `pdfFiles()` in `app/pdfFiles.ts`, a Vite plugin like `katexFonts`: the package's `cmaps/`, `standard_fonts/` without Liberation Sans, and `wasm/*_nowasm_fallback.js` under `/pdfjs/` in dev and in the build.

- [ ] **Step 1: Install** `pdfjs-dist` 6.5.438, exact version (`pnpm add -E`; this needs the network once). Add its Apache-2.0 text and the notices of its fonts and character maps to `licenses.txt`, and the sizes to the design.
- [ ] **Step 2: Write the failing tests.** Load `words.pdf` with the legacy build in Vitest's `node` environment (text needs no canvas) and `measure` = the string's length:
  - `words of a selection are covered and their neighbours are not`: for every entry of `selections`, each selected word's centre is in a rectangle and no other word's centre is;
  - `a selection backwards is the same`; `half a word covers half of it`; `a picture has no items`;
  - `rectangles stay on the page`, also for a text item that runs over the edge.
- [ ] **Step 3:** Run `pnpm --dir app test pdfGeometry`. Expected: FAIL.
- [ ] **Step 4: Implement.** Items belong to one line when their baselines are less than half a text height apart and they are next to each other in the stream; so columns stay apart.
- [ ] **Step 5:** Run `pnpm --dir app test && pnpm --dir app build`. Expected: PASS; `dist/pdfjs/cmaps` is there.
- [ ] **Step 6: Commit** `feat(tauri): pdf.js and where words are on a page`.

### Task 4: Search, index and backlinks

**Files:**
- Modify: `crates/core/src/index.rs`, `query.rs`, `links.rs`, `vault.rs`, `model.rs`, `lib.rs` (`pub use links::{PdfLink, parse_pdf_link}`), one line in `crates/ffi/src/lib.rs`
- Test: `crates/core/tests/search.rs`, `links.rs`, the unit tests in `index.rs`

**Interfaces:**
- Consumes: Task 2.
- Produces:
  - `FoundIn::Pdf { page: u32 }`, in JSON `{"pdf":{"page":3}}`; until Task 10 the FFI maps it to `None`;
  - `Query.pdf: bool` for `kind:pdf`; another word after `kind:` is searched as text;
  - `links::PdfLink { id, page: Option<u32>, highlight: Option<String> }`, `links::parse_pdf_link(url: &str) -> Option<PdfLink>` (public), `links::pdf_links(body) -> Vec<(Range<usize>, PdfLink)>` outside code. Strict: lowercase scheme, a 36-character id, page 1–100,000, highlight 1–32 lowercase letters and digits; unknown parameters are ignored;
  - `Index::upsert` takes the item's marks and page text; `backlinks(id)` of a PDF joins title links and PDF links, `hit` being the link's label.

The tables, with `VERSION` + 1:
- `notes.pdf` 0 or 1; `NULL` is a row from an older build and is read again at start, as `template` does;
- `pdf_pages(id, page, mark, fts)` and the FTS5 table `pdf_text(text)` with the tokenizer of `notes_fts`, joined by `fts` = its rowid. `mark` 1 is a highlight's quote and comment;
- `pdf_stamp(id, stamp)`: the SHA-256 of all page text. While it is the same, only the mark rows are written, so a highlight doesn't index 2,000 pages again.

A word is found if it is in the item's own row or in any of its pages; every word must be found; `-word` looks in both. The page shown is the first with all the words, else the first with one. `remove`, `clear`, `upgrade`, `remove_search_rows` and `scrub` cover the new tables, and rows without an item are deleted at start.

- [ ] **Step 1: Write the failing tests.**
  - `search.rs`: `words_in_a_pdf_are_found_with_their_page`; `two_words_on_two_pages_are_found`; `a_word_in_the_title_and_one_on_a_page`; `a_quote_or_comment_names_its_page`; `minus_leaves_out_pdfs_with_the_word`; `kind_pdf_lists_only_pdfs`; `vietnamese_without_accents_finds_the_page`; `a_trashed_pdf_is_only_in_trash`;
  - `index.rs`: `a_highlight_does_not_write_the_pages_again` (rowids of `pdf_text` unchanged); `an_older_locked_pdf_leaves_no_words` (after `scrub` the bytes of the file don't contain the word); `rows_from_an_older_build_are_read_again`;
  - `links.rs`: `a_pdf_lists_what_links_to_it`: a quote, a card line, a `[[Title]]` and one of each in a fence, a locked note and the Trash: three hits; `only_real_pdf_links_count`, over `quotes.json`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test search --test links && cargo test -p waymark-core --lib index`. Expected: FAIL.
- [ ] **Step 3: Implement.** Without a PDF in the vault, search runs the query it runs today.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): search inside PDFs, and links to them`.

### Task 5: Syncing and cleaning up the files

**Files:**
- Fill: `crates/core/src/pdf_files.rs`; create `crates/core/tests/pdf_sync.rs`
- Modify: `crates/core/src/sync.rs`

**Interfaces:**
- Consumes: Tasks 1 and 2, `seal`, `open`, `blob_id`, `sweep`.
- Produces:
  ```rust
  pub fn fetch_pdf(store: &dyn SyncStore, key: &Key, hash: &str, pdfs_dir: &Path) -> Result<bool>;   // false: not in the store
  impl Vault {
      pub fn keep_pdfs(&self) -> bool;
      pub fn set_keep_pdfs(&mut self, on: bool) -> Result<()>;
      pub fn pdf_opened(&mut self, hash: &str) -> Result<()>;
      pub fn downloaded_pdfs(&self) -> Result<(u32, u64)>;          // how many can be removed, and their bytes
      pub fn downloads_to_remove(&self) -> Result<RemoveDownloads>;  // then, without the vault: run(store, key) -> Result<u32>, how many stayed
      pub fn remove_downloaded_pdfs(&mut self, store: &dyn SyncStore, key: &Key) -> Result<u32>;   // both, with the vault held
      pub fn pdfs_to_move(&self) -> Result<MovePdfs>;                // then, without the vault: run(from, to, key) -> Result<()>
      pub fn retry_pdfs(&self);                                      // the person asks for a round: no file waits for its next try
      pub fn pdfs_only_in_store(&self) -> Result<u32>;
  }
  // SyncState gains:  files: BTreeSet<String>            the last listing
  //                   files_unused: BTreeMap<String, i64> first seen without an item
  // SyncReport gains: pdfs_unsent: usize, pdfs_missing: usize, pdf_error: Option<String>, pdfs_unsupported: bool
  // DeviceState gains: seq, damaged (blob id → when this device last found it damaged)
  // SyncStore gains: replace(rel, bytes): the server keeps the first file it gets, so there it removes first
  // ImageWork gains the PDFs to move; `run` moves them last
  ```
  `keep`, the times of opening and what this device knows of the stored files (read whole, found damaged) are in `<data>/pdfs.json`, never synced. The last part starts anew with another storage or identity, and a file sent again loses its "read whole". Without the file, `keep_pdfs()` is `false`.

What a round does, when the vault has a PDF or `state.files` isn't empty:
- lists `files` into `state.files`. `Unsupported` sets `pdfs_unsupported` and skips the rest;
- sends each file here that an item (Trash included) uses and the listing lacks;
- with `keep` on, fetches each listed file an item outside the Trash uses and that isn't here. Bytes whose hash isn't the item's are thrown away and counted as skipped;
- a failure of one file is put in `pdf_error` and the next one is tried, unless the storage can't be listed either: then the line is broken and the round ends. A picture that fails doesn't stop the PDFs;
- a device that finds a stored file damaged names it in its `devices/<id>/state`. A device with a copy here reads the stored file itself, after 1 hour and then 2, 4 and up to 64 (from the start again if it is found damaged after more than 64 hours of silence), and replaces it only if it is damaged for it too and the copy here is whole. A file still on its way through a cloud folder is therefore read a few times, and not sent again by the device it came from;
- a file here that isn't what its name says is replaced when it is opened or added again and, with `keep` on, once a day if its size is wrong;
- once a day, with the pictures: `sweep` over the thumbnails; PDFs here that no known item has needed for 30 days, each read back from the storage first (another device may have an item this one hasn't heard of), or, if the storage has none, once every device was heard of (ruling 8); with `keep` off, files not opened for 30 days, each read back from the storage first; store files whose items are all purged, 30 days after they were first seen so (ruling 8).

`reset_sync_identity` and `enter_sync_folder` clear both new fields. `move_sync` copies all of `files/*` that the new storage lacks (same key, same path), each opened and checked. The runtime does that without the vault, before and after `move_notes`, the rest of `move_sync`. A device's state is the first file it writes in a storage, so that one never seen again can't hold up the clean-up; an old directory without a state has to be forgotten by hand ("Unknown device").

- [ ] **Step 1: Write the failing tests** with two vaults and a `FolderStore`:
  - `a_pdf_reaches_a_device_that_keeps_them_and_not_one_that_does_not`, whose highlights and page text arrive all the same;
  - `the_name_and_bytes_in_the_store_say_nothing`; `a_damaged_download_is_not_kept`: cut the stored file, then swap two stored files;
  - `a_store_without_a_place_for_pdfs_still_syncs_notes`: a store that returns `Unsupported`; `one_pdf_that_fails_does_not_stop_the_next`;
  - `an_older_waymark_never_sees_a_pdf_file`: `blobs/` and `images/` hold no PDF bytes;
  - `nothing_is_removed_that_is_not_in_the_store`: never synced, unsent, and listed once but gone from the store by now: the file stays;
  - `an_unused_download_goes_after_30_days` and comes back with `fetch_pdf`; `one_opened_yesterday_stays`;
  - `a_deleted_pdf_leaves_the_store_after_30_days`, and not while a second item has the same file, also one locked by an older Waymark;
  - `moving_to_a_server_brings_every_pdf`; `trashed_pdfs_are_not_downloaded`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test pdf_sync`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(sync): PDF files, on demand or kept`.

### Task 6: Highlights into notes

**Files:**
- Fill: `crates/core/src/pdf_notes.rs`; create `crates/core/tests/pdf_notes.rs`

**Interfaces:**
- Consumes: Tasks 2 and 4, `OpenedNote { id, cursor, created }`, `create_complete_note`.
- Produces:
  ```rust
  pub fn pdf_link(id: &str, page: Option<u32>, highlight: Option<&str>) -> String;
  pub fn card_markdown(title: &str, id: &str) -> String;                         // [Title](waymark://pdf/<id>)
  pub fn quote_markdown(title: &str, id: &str, h: &Highlight) -> String;
  pub fn highlights_markdown(item: &PdfItem) -> String;                          // Copy all as Markdown
  impl Vault {
      pub fn reading_note(&mut self, pdf_id: &str) -> Result<OpenedNote>;        // opens or makes it
      pub fn note_from_highlight(&mut self, pdf_id: &str, hid: &str, separate: bool) -> Result<OpenedNote>;
      pub fn move_typed_text(&mut self, pdf_id: &str) -> Result<OpenedNote>;
  }
  ```

Rules:
- The quote is the design's, with white space joined to single spaces. A sign gets a backslash only where the note would show something else than the words, as the Mac's editor shows every backslash: `*`, `_`, `~`, `` ` `` and `$` where they could pair up; `<` before a letter, `/`, `!` or `?`; `[` in `[[…]]` and `[^`, and the `(` of `](`; `&` of an entity; `\` before another sign; and the sign that would start a list, heading, quote or link definition at its beginning. So `p < 0.05`, `[12]` and `$5` stay. A web address stays whole, and may become a link. In the label `[`, `]` and `` ` `` always get one. An empty title is "Untitled".
- The reading note is titled `<PDF title> — notes`, in the PDF's notebook, and starts with the card line. A new one is made when the old one is in the Trash or deleted. Of a locked one, `reading_note` returns the id and `note_from_highlight` is `Error::NoteLocked`: the apps then offer to unlock it, or Make Separate Note.
- `note_from_highlight` adds a blank line (always a line break of its own, so that letters arriving at the same moment never stand on the quote's line), the quote, a blank line and an empty line; `cursor` is on that line, in UTF-16 units. With `separate`: a note titled with the first 60 characters of the quote, cut at a word. Both set the highlight's `note_id`.
- `move_typed_text` adds the item's body to the reading note, saves that, then empties the item, in this order. It counts as moved already only if it stands at the very end of the note.

- [ ] **Step 1: Write the failing tests** in `tests/pdf_notes.rs`:
  - `a_quote_is_what_the_design_shows`: the exact text for the design's example, with and without a comment;
  - `a_quote_shows_the_words_as_they_are`: `1. a*b [c] <d> $5 \ n`, "Tiếng Việt", a title `A [draft] \`: `parse_pdf_link` still gives the link, and removing the backslashes gives the words;
  - `the_reading_note_is_made_once`, a new one after the Trash, and the title with an empty PDF title;
  - `make_note_adds_at_the_end_and_says_where_to_write`: twice, with an emoji before it: `cursor` is the end, in UTF-16;
  - `a_locked_reading_note_is_left_alone`; `a_personal_pdfs_notes_are_personal`;
  - `two_devices_make_the_reading_note`: after sync both notes exist, and both devices name the same one;
  - `copy_all_groups_by_page_and_names_the_colour`: the exact text for three highlights on two pages;
  - `text_from_an_older_app_moves_once`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test pdf_notes`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): highlights become notes`.

### Task 7: Downloads and status in the runtime

**Files:**
- Modify: `crates/runtime/src/lib.rs`, `crates/runtime/src/sync.rs`
- Test: `crates/runtime/tests/runtime.rs`, `server_sync.rs`

**Interfaces:**
- Consumes: Task 5, `store_pdf` and `pdf_with_hash` of Task 2.
- Produces:
  ```rust
  // Options gains keep_pdfs: bool, default true. It is written to pdfs.json while nobody has chosen (`keep` is null or the file isn't there).
  // Call fetch_pdf before every opening, also when the file is here: it checks it. Hold `active` while the button works.
  pub struct StoredPdf { pub hash: String, pub bytes: u64, pub path: PathBuf, pub existing: Option<NoteId> }
  impl Runtime {
      pub fn store_pdf(&self, path: &Path, notebook_id: Option<&str>) -> Result<StoredPdf, Error>;   // copies without the vault lock
      pub fn fetch_pdf(&self, id: &str) -> Result<(), String>;      // blocks; Ok when the file is here
      pub fn cancel_pdf_fetch(&self, id: &str);
      pub fn remove_downloaded_pdfs(&self) -> Result<u32, String>;   // how many stayed; Task 5's `downloads_to_remove`, run without the vault lock
  }
  // SyncStatus gains pdf_problem: Option<String>, the text about the server or about PDFs not sent; last_sync still moves
  ```
- `pdfs.json` that can't be parsed counts as none, so the default is written again.
- `fetch_pdf` uses a second handle on the target and key, not the lock a round holds. Two calls for one PDF share the download. Its errors are the two "isn't" texts of Global Constraints, "Cancelled", or the store's own. It refuses an item in the Trash.

- [ ] **Step 1: Write the failing tests.**
  - `runtime.rs`: `a_download_does_not_wait_for_a_round` (a store whose upload blocks until the test lets it go: `fetch_pdf` ends first); `two_windows_share_one_download` (one read of the file); `a_cancelled_download_leaves_nothing`; `typing_goes_on_while_a_pdf_is_copied` (the vault lock is free during `store_pdf`); `keep_pdfs_is_only_a_default` (turned off, it stays off after a restart with `true`);
  - `server_sync.rs`: `a_pdf_reaches_the_other_computer_through_the_server`; `a_server_without_files_syncs_notes_and_says_so`: a server wrapped to answer 400 for `files`.
- [ ] **Step 2:** Run `cargo test -p waymark-runtime`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(runtime): PDFs download when they are opened`.

### Task 8: Agents

**Files:**
- Modify: `crates/core/src/tools.rs`, `READ_ONLY_TOOLS` in `crates/runtime/src/lib.rs`
- Test: `crates/core/tests/tools.rs`, `crates/mcp/tests/stdio.rs` (the number of tools, 2 more)

**Interfaces:**
- Consumes: Tasks 2, 4 and 6.
- Produces:
  - `read_pdf { id, pages }`, `pages` `"3"` or `"1-5"`, 30 at most: `# <title>` and the link form, then `## Page N` with its text and `- (green) "quote" — comment (highlight: <id>)` lines. A page without text says "No text has been read from this page yet."; a protected PDF says that its text isn't stored;
  - `list_highlights { id?, color?, limit? }`, 50 by default and 200 at most, newest first over all PDFs, by page within one: colour, quote, comment, PDF title, page, link;
  - `search_notes` lines with `[pdf]` after the title and `page:N`; `read_note` of a PDF: its fields, "24 pages, 5 highlights. Use read_pdf for its text.";
  - `update_note` with `body` or `append` on a PDF: "This is a PDF. Its text can't be changed; make a note that links to it: <link>". Title, tags, notebook and status work, as agent edits with Undo.

- [ ] **Step 1: Write the failing tests** in `tools.rs`: `an_agent_reads_pages_and_highlights` (exact text); `more_than_30_pages_are_refused`, with `0`, `5-3`, `x` and a page past the end; `highlights_across_pdfs_newest_first`; `hidden_pdfs_are_not_there`: Personal, in the Trash, locked by an older Waymark, for `read_pdf`, `list_highlights` with and without `id`, `search_notes` and `read_note`, with the answer an unknown id gets; Personal shows with `set_agents_see_personal(true)`; `an_agent_cannot_write_into_a_pdf`; `an_agents_title_on_a_pdf_can_be_undone`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test tools`. Expected: FAIL.
- [ ] **Step 3: Implement.** Both tools go through the check `read_note` has.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): agents read PDFs and highlights`.

### Task 9: Export

**Files:**
- Modify: `crates/core/src/export.rs`; test: `crates/core/tests/export.rs`

**Interfaces:**
- Consumes: Tasks 2 and 6.
- Produces: per PDF outside Personal, Trash and locks, `<title>.pdf` and, with a highlight, `<title>.highlights.md` (front matter `title`, `pdf`, `source: waymark://pdf/<id>`, `tags`, then `highlights_markdown`). The report gains `pdfs_missing: usize`. `ours()` accepts `.pdf` too, so a renamed or deleted PDF leaves the folder; only paths in the manifest are ever removed, as now.

- [ ] **Step 1: Write the failing tests:** `a_pdf_and_its_highlights_are_exported`; `a_pdf_and_a_note_with_one_title_keep_both`, also a note called `Plan.highlights`; `an_unchanged_pdf_is_not_copied_again` (same mtime after the second run); `a_pdf_someone_else_put_there_is_never_touched`; `a_missing_file_is_counted_and_an_exported_copy_stays`; `personal_trashed_and_locked_pdfs_leave_the_folder`.
- [ ] **Step 2:** Run `cargo test -p waymark-core --test export`. Expected: FAIL.
- [ ] **Step 3: Implement.** The file is copied (`fs::copy` to a temporary name, then renamed) when it isn't there or its length differs.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): PDFs in the export folder`.

### Task 10: FFI bridge

**Files:**
- Modify: `crates/ffi/src/lib.rs`, the generated `waymark_core_ffi.swift`; test: `crates/ffi/tests/session.rs`

**Interfaces:**
- Consumes: Tasks 2 and 4–9.
- Produces: the records of Task 2 with the same names; `NoteMeta.pdf` and the new fields of `SyncStatus` and the export report with `#[uniffi(default = …)]`, so that today's callers compile; `FoundIn::Pdf { page }`; `SessionOptions.keep_pdfs`, default `false` (ruling 10), `Session::open` passing `true`. On `Session`, by the names of Tasks 2, 5, 6 and 7: `store_pdf`, `create_pdf`, `drop_pdf`, `pdf`, `pdf_path(id) -> Option<String>` (also notes the opening), `add_highlight`, `put_back_highlight`, `edit_highlight`, `delete_highlight`, `add_pdf_text`, `pdf_text`, `pdfs_missing_text`, `set_pdf_thumbnail`, `pdf_thumbnail`, `fetch_pdf`, `cancel_pdf_fetch`, `keep_pdfs`, `set_keep_pdfs`, `downloaded_pdfs`, `remove_downloaded_pdfs`, `pdfs_only_in_store`, `reading_note`, `note_from_highlight`, `move_typed_text`, `quote_markdown(pdf_id, hid)`, `highlights_markdown(pdf_id)`, `card_markdown(pdf_id)`, `parse_pdf_link`.

- [ ] **Step 1: Write the failing test** `pdfs_cross_the_bridge`: add, highlight, comment, Make Note, search (`FoundIn::Pdf`), delete and put back; `lock_note` on it is `WaymarkError::Invalid`. `the_phone_does_not_keep_pdfs`: `open_with` with the default options.
- [ ] **Step 2:** Run `cargo test -p waymark-ffi --test session`. Expected: FAIL.
- [ ] **Step 3: Implement,** then run `apple/scripts/build-core.sh`. `FoundIn.label` in `ImageViewerModel.swift` gets its third case here, so that the Kit compiles.
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && swift test --package-path apple/WaymarkKit`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(ffi): PDFs`.

### Task 11: Tauri commands

**Files:**
- Modify: `app/src-tauri/src/commands.rs`, `lib.rs`, `tauri.conf.json`, `app/src/api.ts`, `app/src/test/fakeVault.ts`; test: `app/src-tauri/tests/ipc.rs`

**Interfaces:**
- Consumes: Tasks 2, 4–7 and 9.
- Produces:
  - commands with the names of Task 10 and typed calls in `api.ts`. `store_pdf`, `fetch_pdf`, `remove_downloaded_pdfs` and `save_pdf_copy(id, path)` are `async`, off the main thread;
  - `add_pdf_part`: raw body, headers `upload` (a UUID) and `last`; it appends to `.incoming-<upload>`, refuses beyond 200 MB and deletes it then; the last part returns `StoredPdf`. For dropped files, which the web view gives as bytes without a path;
  - `pdf_bytes(hash, from, len) -> tauri::ipc::Response`, 1 MB at most, read from the file at each call, also before there is an item for it; `pdf_opened(hash)`, which the viewer calls once per opening;
  - the CSP's `connect-src 'self' ipc: http://ipc.localhost`;
  - types `PdfInfo`, `Highlight`, `PdfItem`, `foundIn: 'image' | 'recording' | { pdf: { page: number } } | null`; the fake vault keeps PDFs in memory.

- [ ] **Step 1: Write the failing tests** in `ipc.rs`: `pdf_commands_take_camel_case_args`; `a_dropped_pdf_arrives_in_parts`, with one that never ends and one too large: nothing stays; `parts_of_a_pdf_are_the_files_bytes`: the start, the end, past the end, a hash that isn't here, one with `../`.
- [ ] **Step 2:** Run `cargo test -p waymark-app --test ipc`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && pnpm --dir app test`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): PDF commands`.

### Task 12: WaymarkKit

**Files:**
- Create: `Pdf.swift`, `PdfReader.swift`, `PdfText.swift` in `apple/WaymarkKit/Sources/WaymarkKit`, `PdfTests.swift` beside the tests
- Modify: `Sidebar.swift`, `Library.swift`, `Browser.swift`, `Importing.swift`, `Spotlight.swift`, `NoteBlocks.swift`; `apple/Waymark/Style.swift` and `apple/WaymarkPhone/LibraryView.swift` (`SidebarItem.title`: "PDFs")

**Interfaces:**
- Consumes: Task 10.
- Produces:
  ```swift
  // Pdf.swift
  public func pdfRects(_ s: PDFSelection, on page: PDFPage) -> [PdfRect]      // one per line, ruling 22
  public func pdfRect(_ r: PdfRect, on page: PDFPage) -> CGRect               // back to the page's own space, for drawing
  extension Browser {
      public func addPdfs(_ urls: [URL], password: (String) async -> String?) async -> (ids: [String], errors: [String])
      public func openLink(_ link: PdfLink) async                             // selects the PDF, then `pdfTarget`
      public var pdfTarget: PdfLink? { get }                                  // where the viewer goes, once
  }
  // PdfReader.swift: one per open PDF and window
  @MainActor @Observable public final class PdfReader {
      public enum File: Equatable { case here(URL), elsewhere(bytes: UInt64), downloading(bytes: UInt64), trashed, deleted, locked, failed(String) }
      public init(library: Library, id: String)
      public private(set) var item: PdfItem?, file: File, backlinks: [Backlink]
      public var color: String                                                // the last one used, kept in UserDefaults
      public var filter: String?                                              // a colour, nil: all
      public var shown: [Highlight] { get }
      public func highlight(_ rects: [PdfRect], page: Int, text: String, color: String) async -> Highlight?
      public func edit(_ hid: String, color: String?, comment: String?) async
      public func delete(_ hid: String, undo: UndoManager?) async
      public func makeNote(_ hid: String, separate: Bool) async -> String?    // drains the editors first
      public private(set) var reading: Browser?                               // the reading note beside the pages
      public func showReading(_ on: Bool) async
      public func download() async; public func cancelDownload()
  }
  // PdfText.swift
  public actor PdfTextQueue { public init(library: Library, recognize: …); public func backfill() async; public func pause(); public func resume() }
  // NoteBlocks.swift
  // NoteBlock.Kind gains pdfCard(PdfLink, label: String), pdfQuote(PdfLink, label: String, quote: String)
  ```
- `SidebarItem.pdfs`: every PDF outside the Trash. `Library.countLine(_:)` gives "2 PDFs · 9 notes". A notebook's delete dialog counts PDFs as items.
- `addPdfs` stores the file, opens the stored copy (pages, title, password), makes a thumbnail 184 px wide and creates the item; when PDFKit can't open it, or the password is cancelled, `dropPdf`. `importFiles` sends `.pdf` here.
- `PdfTextQueue` works like `MediaTextQueue`, on a `PDFDocument` of its own, off the main thread, in groups of up to 50 pages or 2 seconds: a page's text first; under 20 characters Vision on the page drawn at 2×, at most 4,000 px. One page at a time, one PDF at a time, stopped by `pause()`. A page that fails twice is stored empty.
- Library's changes reach every reader: `drain` and `noteReplaced` reload `item`; a highlight that is gone closes its menu without an error.
- Spotlight's preview of a PDF: quotes and comments, 300 characters.

- [ ] **Step 1: Write the failing tests** in `PdfTests.swift`, with `testdata/pdf/`:
  - `wordsOfASelectionAreCovered`: for each entry of `selections`, `PDFPage.selection(from:to:)` over the words' boxes; same rule as Task 3; and `wordsGoThereAndBack`: `pdfRect(pdfRects(…))` covers the selection's own bounds within 1 point;
  - `pdfLinksAndQuotesAreFound`, over `quotes.json`;
  - `pdfAddsOnceAndLeavesTheOriginal`; `pdfThatCannotBeOpenedLeavesNothing`: a file of `%PDF-` and noise; `pdfWithAPasswordAsksOnce`: a file the test encrypts with PDFKit; cancelled: nothing is added;
  - `pdfTwoWindowsDeleteAndEdit`: two readers; one deletes, the other edits the comment: no error is reported, both show none; Undo in the first shows it in both;
  - `pdfMakeNoteKeepsWordsJustTyped`: type in the reading note without waiting, then `makeNote`: both are in it, and `takeCaret` is under the quote;
  - `pdfTextIsReadOnceAndScansGoToVision`: page 4 goes to the injected `recognize`; a second `backfill` asks nothing; without the file nothing runs;
  - `pdfsHaveTheirOwnList`: `matches` for `.pdfs`, a notebook, `.inbox`, `.trash`; `countLine` for 0, 1 and 2 of each;
  - `pdfLeavesSpotlightWithTheTrash`; `pdfFoundInNamesThePage`;
  - `pdfOnThePhoneIsAnEmptyNote`: a session opened with the options the phone uses, synced through a folder with a Mac's: the item has its title and an empty body, `pdfs/` stays empty after two rounds, and what is typed into it arrives on the Mac as `typed`.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter 'pdf|words'`. Expected: FAIL.
- [ ] **Step 3: Implement.** `pdfRects` takes `selectionsByLine()`, `bounds(for:)`, then `page.transform(for: .cropBox)`, and turns y over.
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit`, and `xcodebuild -project apple/Waymark.xcodeproj -scheme WaymarkPhone -destination 'generic/platform=iOS Simulator' build -quiet`. Expected: PASS, no errors.
- [ ] **Step 5: Commit** `feat(kit): reading PDFs, their text and highlights`.

### Task 13: Tauri viewer

**Files:**
- Create: `app/src/lib/pdf.ts` (the only file that imports pdf.js), `app/src/components/PdfPane.tsx`, `PdfPane.test.tsx`
- Modify: `app/src/App.tsx`, `lib/shortcuts.ts`, `theme.css`

**Interfaces:**
- Consumes: Tasks 3 and 11.
- Produces:
  - `openPdf(file: { hash: string; bytes: number }, password?: string): Promise<PdfDoc>`, for the viewer and for adding a file; `PdfDoc { pages, title, page(n): Promise<PdfPage>, close() }`; `PdfPage { size, items, draw(canvas, scale): Drawing }`, `Drawing.cancel()`. Errors are `'password' | 'damaged' | 'missing'`;
  - `<PdfPane id target onOpenNote />`, shown by a pane instead of `EditorPane` when `meta.pdf` is set. `target: { page?, highlight?, find? }`.

- [ ] **Step 1: Write the failing tests** with a fake `lib/pdf.ts`:
  - `only pages near the window are drawn`, and drawings of pages scrolled past are cancelled;
  - `each state says what it is`: not here with its size, downloading with Cancel, not in the store, trashed, deleted, password, damaged with Save a Copy, locked by an older Waymark;
  - `a comment shows in the margin`;
  - `selecting words makes a highlight`: the menu, five named colours, the command's exact arguments; `a page without text turns Highlight off`;
  - `a highlight opens its menu by click and by Enter`; `Delete can be undone`;
  - `a link scrolls to its highlight, else to its page`;
  - `text is sent for pages that have none`, in groups of 50, not for a protected PDF, and stops when the pane closes;
  - `an unknown colour is grey`.
- [ ] **Step 2:** Run `pnpm --dir app test PdfPane`. Expected: FAIL.
- [ ] **Step 3: Implement.** The options of ruling 20, always passed, also where the CSP already forbids the same: `useWasm: false`, which also keeps pdf.js from compiling the PostScript functions in a PDF, and `enableXfa: false`; `rendererSrc` stays unset. 6.x has no `isEvalSupported`: it evaluates no text. A newer version is searched for new options of this kind. Then `disableAutoFetch: true`, `disableStream: true`, `cMapUrl`, `standardFontDataUrl` and `wasmUrl` under `/pdfjs/`, bytes through `PDFDataRangeTransport` and `pdf_bytes`. pdf.js loads with the first PDF, not with the app. Each page has a canvas, the overlay and pdf.js's text layer above it; the selection becomes two `Point`s, and `rectsFor` the rectangles. Page sizes come from page 1 until a page is near, so that 2,000 pages open at once. Zoom 50–400 %; a canvas has at most 16 million pixels. `Mod-f` searches the page text with case and accents folded.
- [ ] **Step 4:** Run `pnpm --dir app test && pnpm --dir app build`. Expected: PASS.
- [ ] **Step 5: Check by hand** in `pnpm --dir app dev` with the fake vault and `words.pdf`: highlights on pages 1, 2, 3 and 5 at 50, 110 and 400 %; no CSP message in the console of a `tauri dev` window on a scratchpad vault. Try a PDF with an Arial it doesn't embed on a system without Arial.
- [ ] **Step 6: Commit** `feat(tauri): read and highlight PDFs`.

### Task 14: Mac viewer

**Files:**
- Create: `apple/Waymark/Pdf/PdfDetailView.swift` (states, toolbar), `PdfPagesView.swift` (`PDFView` and the overlay), `HighlightMenu.swift`
- Modify: `NoteDetailView.swift`, `Commands.swift`, `HelpWindow.swift`

**Interfaces:**
- Consumes: Task 12.
- Produces: `PdfDetailView(browser:id:)`, shown by `NoteDetailView` when `meta.pdf` is set; `@FocusedValue(\.pdfReader)` for the menus.

- [ ] **Step 1: Build it** as in the mockup's states Reading and Highlight menu:
  - `PDFView`, continuous, 1 page wide; toolbar: title, "English practice · 24 pages · 6.8 MB · on this Mac", page field "3 / 24" with arrows, zoom, Highlight, Highlights with the count;
  - the overlay through `PDFPageOverlayViewProvider`, one view per visible page that draws `pdfRect`s with `.multiply`, so that text stays readable and sharp; in it one accessibility element per highlight: "Green highlight, page 3: <quote>";
  - the menu above the selection as mocked up; over a highlight with its colour checked, plus Delete Highlight; Look Up through `PDFView`'s own `showDefinition`; Esc closes it;
  - a ✎ in the margin for a comment; ⌃⌘H with the last colour; ⌘Z;
  - the delegate opens only `http`, `https` and jumps in the file; widgets are set read-only in memory; `remoteGoTo` and other actions do nothing;
  - ⌘F with `beginFindString`; from a search hit the first match on that page;
  - a password field in place of the pages; the other states of `PdfReader.File` in `ContentUnavailableView`s;
  - no Lock Note, Version History or Make Template; Record is off. A new "PDF" menu holds Highlight, Make Note, Make Separate Note, Copy Quote with Link, Highlights and Reading Note, off without a PDF.
- [ ] **Step 2:** Run `xcodegen --spec apple/project.yml --quiet && xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. Expected: no errors.
- [ ] **Step 3: Check by hand** in a scratchpad vault: `words.pdf` as in Task 13; a highlight made in the Tauri app on the same vault folder (one app at a time) sits on the same words, and the other way round; zoom to 400 %; a 1,000-page PDF opens in about a second; light and dark. Save screenshots in the scratchpad.
- [ ] **Step 4: Commit** `feat(mac): read and highlight PDFs`.

### Task 15: Tauri highlights panel, notes and links

**Files:**
- Create: `app/src/components/HighlightsPanel.tsx`, `HighlightsPanel.test.tsx`
- Modify: `App.tsx`, `PdfPane.tsx`, `lib/shortcuts.ts`, `Preview.tsx`, `lib/render.ts`, `theme.css`

**Interfaces:**
- Consumes: Tasks 11 and 13; `open(id, where)` of `App.tsx`.
- Produces: `openPdfLink(url)` in `App.tsx`, used by Preview, cards (Task 17) and the panel.

- [ ] **Step 1: Write the failing tests.**
  - Panel: rows by page with colour name, quote, comment and "↗ <note>"; chips only for colours in use, with counts; click goes there, Enter on a row too; double-click or F2 edits the comment; `Copy all as Markdown` copies what the core returned; the text typed on another device with its button; the empty text;
  - `Make Note opens the reading note beside the PDF`: the other pane shows it, scrolled to the end, the cursor on `cursor`; words still queued in that editor are saved first; a locked note offers Unlock and Make Separate Note;
  - `a PDF brings its reading note only into a free pane`: unsplit: it splits; both panes in use: nothing moves; `Mod-Shift-o` always shows it;
  - `render.test.ts`: `waymark://pdf/…` survives sanitizing, `waymark://other` and `WAYMARK://pdf` don't; a click opens the PDF at its page; a trashed one shows Restore, a deleted one its text;
  - dragging a row puts the quote Markdown in `text/plain`, and dropping it in the editor inserts it.
- [ ] **Step 2:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Run `pnpm --dir app test && pnpm --dir app build`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): highlights panel, and highlights into notes`.

### Task 16: Mac highlights panel, reading note and links

**Files:**
- Create: `apple/Waymark/Pdf/HighlightsPanel.swift`, `apple/Waymark/Pdf/ReadingNoteView.swift`
- Modify: `PdfDetailView.swift`, `Editor/StyledEditor.swift` (`clickedOnLink`: a `waymark` case), `RootView.swift` (`onOpenURL`), `apple/project.yml` (`CFBundleURLTypes`: `waymark`), `Commands.swift`

**Interfaces:**
- Consumes: Tasks 12 and 14; `Browser.openLink`, `PdfReader.reading`, `takeCaret`.

- [ ] **Step 1: Build it** as in the mockup:
  - the panel, 300 pt, ⌃⌘P: "5 · 2 notes link here" (the second part opens the list of backlinks), chips, rows, "Copy all as Markdown" and a "···" menu; double-click edits the comment in place; rows can be dragged as plain text with the quote Markdown, highlights on the page too; the typed text of ruling 28;
  - ⌃⌘R: the pages left, the reading note right in an `HSplitView`: title field and `StyledEditor` on `reader.reading`, a locked note with `LockedNoteView`. The width is kept per device. A PDF that has a reading note opens with it if the window is at least 1,100 pt wide;
  - Make Note first saves the words still queued in every editor that shows the reading note, as in Task 15, and so does Move to Reading Note; it then scrolls the note to the end with the cursor under the quote; its menu entry then reads Open in Notes; ⌥ changes it to Make Separate Note;
  - moving a PDF with a reading note into or out of Personal shows "Its reading note stays in “Inbox”.";
  - `waymark://pdf/…` from the editor, Preview, another app: only through `parsePdfLink`; anything else with this scheme does nothing. A link to a PDF in the Trash shows it there with Restore.
- [ ] **Step 2:** Run the build of Task 14 and `swift test --package-path apple/WaymarkKit`. Expected: no errors, PASS.
- [ ] **Step 3: Check by hand** in a scratchpad vault: ten highlights in a row with ⌃⌘H, ⌃⌘N and typing between them; the same reading note open in a second window shows each letter; drag a row into TextEdit and into a note; the window at its smallest with sidebar, pages, note and panel.
- [ ] **Step 4: Commit** `feat(mac): highlights panel and the reading note beside the pages`.

### Task 17: Tauri library, cards and settings

**Files:**
- Modify: `Sidebar.tsx`, `Palette.tsx`, `EditorPane.tsx`, `InfoPanel.tsx`, `lib/render.ts`, `Preview.tsx`, `SyncPanel.tsx`, `SettingsPanel.tsx`, `App.tsx`, `theme.css`; tests beside them

**Interfaces:**
- Consumes: Tasks 11 and 15.

- [ ] **Step 1: Write the failing tests.**
  - Sidebar: a "PDFs" group like Templates; rows with a PDF sign and "24 pages · 5 highlights"; "Add PDF…" in the new-note menu; PDFs dropped on the list are added to the chosen notebook, others are refused with their text;
  - Palette: "Found in PDF, page 3" opens that page with the words found;
  - EditorPane: a PDF dropped into a note adds it and puts the card line on a line of its own at the drop, once it is stored, where the text has moved to by then. The item goes to the note's notebook. In a locked note that is open, it says "The PDF itself isn't locked.";
  - `render.test.ts` over `quotes.json`: a card has thumbnail, title, "PDF · 24 pages · 5 highlights" and Open; a quote card the bar in the highlight's present colour; a deleted highlight or PDF is grey and keeps its text; an unknown id shows only the label; in a locked note a card shows only the title;
  - InfoPanel: no lock, template or history for a PDF;
  - Settings › Sync: the switch, "Remove downloaded PDFs (…)" off at 0, `pdfProblem` under the status, and the number of PDFs in the text that confirms leaving the sync storage. Export: "2 PDFs not downloaded".
- [ ] **Step 2:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Implement.** Thumbnails are `data:` URLs; one is made when a PDF is added or first shown without one. Titles are always text, never HTML.
- [ ] **Step 4:** Run `pnpm --dir app test && pnpm --dir app build && cargo test -p waymark-app`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(tauri): PDFs in the library, in notes and in Settings`.

### Task 18: Mac library, cards and settings

**Files:**
- Modify: `SidebarView.swift`, `NoteListView.swift`, `Importer.swift`, `States/States.swift`, `Settings/SettingsView.swift`, `Editor/MarkdownTextView.swift` (drop), `Editor/StyledEditor.swift`, and `EditorBlocks.swift`, `BlockDrawing.swift` in the Kit
- Test: `EditorBlockTests.swift`

**Interfaces:**
- Consumes: Tasks 12 and 16; the wired `EditorBlocks`.
- Produces: `EditorBlocks.pdfCard: ((PdfLink) -> PdfCard?)?` and `struct PdfCard { title, detail: String; color: String?; thumbnail: CGImage?; state: missing | trashed | here }`, given by the editor from the library.

- [ ] **Step 1: Write the failing tests** in `EditorBlockTests.swift`: `pdfCardShowsItsSourceWhenOpen` (the cursor in the line shows the Markdown; the text itself never changes); `pdfQuoteCardFollowsTheColour`: a new colour draws again without touching the text; `pdfUnknownCardKeepsItsLabel`.
- [ ] **Step 2:** Run `swift test --package-path apple/WaymarkKit --filter pdf`. Expected: FAIL.
- [ ] **Step 3: Implement** the two kinds of block as in the mockup's state Highlight in a note, a card 60 pt high. Then the rest:
  - sidebar "PDFs" with its count after "Templates"; rows with the thumbnail 46×60 and "24 pages · 5 highlights"; the count line; the empty text;
  - `.pdf` in `importExtensions`, on the list, on a notebook in the sidebar, in ⇧⌘I, and dropped into a note at the drop's line, with the rules of Task 17;
  - Settings › Sync and Export as in Task 17.
- [ ] **Step 4:** Run `swift test --package-path apple/WaymarkKit` and the build of Task 14. Expected: PASS, no errors.
- [ ] **Step 5: Check by hand** in a scratchpad vault: five PDFs dropped at once, one of them damaged and one with a password; a note with twenty quote cards scrolls and types as before; copy a card's line: it is the Markdown.
- [ ] **Step 6: Commit** `feat(mac): PDFs in the library, in notes and in Settings`.

### Task 19: Docs and the whole check

**Files:** `README.md` ("PDFs", "Known limits of PDFs", "Check by hand"), `docs/architecture.md` (`pdf.rs`, `pdf_files.rs`, "Files have a sync path of their own"), `crates/server/README.md` (update the server first), the design (sizes, the measurement, rulings made while building)

- [ ] **Step 1:** Write them. Known limits: 200 MB, scans without text on Windows and Linux until a Mac has read them, no links in PDFs there, protected PDFs not searchable, files plain on disk, `waymark://` only on the Mac, an older Waymark shows an empty note.
- [ ] **Step 2:** Is `pdfjs-dist` the newest release, and are there advisories for it? This goes into "Check by hand" too, for every release.
- [ ] **Step 3:** Run `cargo test --workspace && cargo clippy --workspace -- -D warnings && pnpm --dir app test && pnpm --dir app build && swift test --package-path apple/WaymarkKit`, both `xcodebuild` builds. Expected: PASS.
- [ ] **Step 4: Commit** `docs: PDFs`.

### Task 20: iPhone reading. **Waits for the iPhone**

**Files:** `apple/WaymarkPhone/PdfScreen.swift` (new), `LibraryView.swift`, the note screen, `Settings`

- [ ] `PdfReader` with `PDFView` full screen; "Download (6.8 MB)" and Cancel; title, pages and highlights without the file; "PDFs" in the library; the setting, off by default; `waymark://` in the app; a PDF never opens in the editor. `PdfTextQueue` runs only for files that are there. Test: `phonePdfNeverDownloadsByItself`; the Mac's tests stay green. Commit `feat(phone): read PDFs`.

### Task 21: iPhone highlights and the reading note. **Waits for the iPhone**

**Files:** `apple/WaymarkPhone/PdfScreen.swift`, `PdfHighlightsSheet.swift` (new), `Editor/`

- [ ] Highlight, Comment and Make Note in the edit menu; long press on a highlight; the reading note as a sheet from the bottom, beside the pages on iPad; cards in notes; Copy Quote with Link. Commit `feat(phone): highlight PDFs`.

## What only a person can check

- **Mac:** real PDFs of the week, an ETS book of 300 pages and a scan among them: scrolling, sharpness at 400 %, selection across columns, Look Up, VoiceOver through highlights, the reading note beside the pages on a small screen, a `waymark://` link clicked in Mail.
- **Windows (WebView2) and Linux (WebKitGTK, one old and one new version):** the same PDFs: selection follows the pointer, Vietnamese and embedded fonts, a 200 MB scan and the memory it takes, dropping a file from Explorer and Files, `Ctrl+Shift+C` in a release build, the clipboard, 125 and 150 % scaling.
- **Between apps:** one PDF, ten highlights made in each app, opened in the other.
- **The person's own server:** updated, then a 150 MB PDF from one computer to the other, over the line it really has.

## Left out

Page notes, area highlights; links, forms and Look Up inside PDFs on Windows and Linux; rotating pages, moving highlights to a new edition, PDFs from importers, percent of a download, `waymark://` in the system on Windows and Linux. One-off export and the Journal's count of a PDF item come with those features, which aren't built yet.
