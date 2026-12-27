# Export to PDF and HTML Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Save one note, or a notebook, as a PDF, as one HTML file that opens anywhere, or as Markdown with its pictures, on the Mac, Windows and Linux, with a preview.

**Architecture:** The core decides what goes in and hands over Markdown. One TypeScript renderer for both apps turns it into the page's body. `crates/runtime` writes the page around it: styles, policy, pictures. For a PDF each platform's web view prints that page, and `crates/runtime` cleans the PDF and numbers its pages.

**Tech Stack:** Rust (core, runtime, UniFFI), TypeScript (`marked`, DOMPurify, KaTeX, Mermaid, Lezer), Swift (WaymarkKit, WebKit, PDFKit), Tauri 2, SolidJS. New: `lopdf`; every npm package is in the lock file already.

**Spec:** `docs/superpowers/specs/2026-12-22-export-pdf-html-design.md`, corrected together with this plan, and `docs/superpowers/specs/2026-12-22-shared-rules.md`, which wins where they differ. Mockup, read only: `docs/design/waymark/MacExport.dc.html` (but ruling 14).

**Tasks 1–4 can start once `tables-next` and `tables-mac` are in `main`.** Before Tasks 5 and 6, merge `main` with `pdf-highlights` (`highlights_markdown`, pdf.js, `app/src/lib/pdf.ts`), `whiteboards` (`NoteMeta::is_note()`) and `web-clipper` (`meta.clip`). Use the merged names.

## Which tasks run at the same time

Tasks in one row share no file but `Cargo.lock`, which Cargo writes again after a merge. Merge a row before the next.

| Row | Tasks | Files |
|---|---|---|
| A | **1** the page and the PDF's clean-up · **2** what goes in, Markdown · **3** the renderer | 1: `crates/runtime`, `testdata/export/pages.*`. 2: `core/src/{export_notes,media_clean,export,links,lib}.rs`. 3: `app/src/lib`, `app/package.json`, `app/src/apple`, `Render/render.js`, `testdata/export/notes.*` |
| B | **4** printing on the Mac · **5** printing on Windows and Linux · **6** PDFs, boards, clips; FFI | 4: new files in WaymarkKit, `Renderer.swift`. 5: `app/src-tauri`, `ci.yml`. 6: `crates/ffi`, `core/src/export_notes.rs` |
| C | **7** the Mac's export model · **8** Tauri commands and window | 7: new files in WaymarkKit. 8: `app/src-tauri`, `app/src` |
| D | **9** the Mac's window | `apple/Waymark` |
| E | **10** docs, the whole check | `README.md`, `docs/` |
| later | **11** iPhone, **waits for the iPhone** | `apple/WaymarkPhone` |

`App.tsx` belongs to 8. Nobody touches `vault.rs`, `sync.rs`, `index.rs`, `Browser.swift` or `StyledEditor.swift`. Each app can ship without the other.

## What is reused

`lib/render.ts` (the `marked` setup, sanitizing, `putDrawings`), `lib/diagrams.ts` (5 seconds a picture), `renderMath`, `renderMermaid`; the checked-in `render.js`, `render.css` and their CI check; `Renderer.swift`'s offline web view (`Page`); `safe_name`, `iso`, `wiki_links`, `key`, `media`, `media_text`; the editor's parsers for code; pdf.js and PDFKit for the preview.

**The export folder doesn't change.** Agents get no export tool.

## How each platform makes the PDF

Tauri's and wry's `print()` only open a dialog. So: Tauri's `with_webview`, and on the Mac our own web view.

| | How | Read in the sources we ship | Needs a real window (Tasks 4, 5) |
|---|---|---|---|
| Mac | `WKWebView.printOperation(with:)`, saving to a file, `runModal(for:…)` | wry prints this way, with a window; our `Page` already lays out without one | that a window never shown is enough; the scale (from memory WebKit lays out 1.25 times wider and shrinks); links in the PDF |
| Windows | `ICoreWebView2_7::PrintToPdf` with `ICoreWebView2PrintSettings`: size and margins in inches, backgrounds on, header off | `webview2-com` 0.39 has all of it, and Tauri gives the controller and the environment | that a hidden window prints; the text behind emoji |
| Linux | `webkit2gtk::PrintOperation::print()` with `PrintSettings` (`output-uri`, `output-file-format` = `pdf`) and `PageSetup` | `webkit2gtk` 3.1 has it, with `finished` and `failed` | that GTK finds its file printer, whose name is translated (from memory: `glib::dgettext(Some("gtk30"), "Print to File")`); GTK's `printbackends` in the AppImage; repeated table headers |

Also from memory: WebKit ignores `break-after: avoid`, and shrinks everything when one thing is too wide. Task 1's page needs neither.

CI prints a test page in a real WebView2 and, under `xvfb`, a real WebKitGTK; pdf.js reads the result.

## Rulings

With their cost. Task 10 adds those of the build.

**The file**

1. **Pictures never pass through JavaScript.** The renderer writes a mark, Rust replaces it while writing the file. *Cost:* a page is made in two places.
2. **Photos lose their place, camera and time,** in all three formats: the vault keeps a photo as it came, GPS included, and a PDF embeds a JPEG whole. Orientation and colour profile stay. M4A loses names, place and dates. *Cost:* MP3, WAV and GIF stay as they are.
3. **The PDF's own data is title and pages, nothing else.** The web views write their version, the system's and the time. That and the page numbers need a PDF library: `lopdf` (MIT, pure Rust), without default features. *Cost:* one crate, also in the iPhone's library. Licence and size are unchecked: Task 1 writes them into the design, and stops if it isn't MIT or Apache, or the Mac app grows by over 1 MB.
4. **No name or number of the vault's:** notes are `n1`, `n2`; files are `image-1.jpg`. `waymark://`, `file:` and other links become text.
5. **Two notes with one title:** a link goes to the pinned one, else the last edited, among those exported. A link to a note that isn't there becomes its title as plain text. *Cost:* nobody sees that it was a link.
6. **A file is replaced only if the save panel asked.** Folders and Markdown files never are: " (2)".
7. **Raw HTML in a note stays, as in the Tauri preview, without `style`, `id`, media and forms;** `<details>` is opened. *Cost:* the Mac's editor shows such HTML as text.
8. **A diagram or formula with a mistake is exported as its text,** and the window says how many.
9. **Keywords, strings and comments in code have colours,** as in the Windows and Linux editor, for a fixed list of languages (Task 3). Others, and blocks over 20,000 characters, stay plain. *Cost:* about 0.6 MB in `render.js`; the Mac's editor stays plain.
10. **The table of contents has links, not page numbers,** which WebKit can't write.
11. **A wide table gets smaller type** (over 6 columns 85%, over 10 columns 70%) and its words wrap. *Cost:* 20 columns are hard to read; HTML scrolls.
12. **Text is put into composed form (NFC),** in the file only, and not in code: in decomposed Vietnamese a search for "Việt" fails in some readers.

**The window**

13. **The PDF preview is the PDF.** Page breaks and page count are true, and Export copies the finished file. Over 200,000 characters it shows the first notes only. *Cost:* each option change prints again.
14. **No choice where there is one answer:** Style and Links are gone; Selected notes wait until a list can select several.
15. **The question about locked notes comes before the preview,** each time, because a preview is a plain file already. *Cost:* one question more.
16. **No Print command.** The design has none; both files print from any viewer or browser. *Cost:* one step more.
17. **No PDF where it can't be made:** in the Tauri app on a Mac, which isn't released, and on Linux if a hidden window doesn't print. The tab says so; there PDF comes later, and HTML and Markdown don't wait.

## Who gets out

| | One note | A notebook |
|---|---|---|
| Ordinary | yes | yes, with nested notebooks |
| Personal | yes: the person's own act | yes if the notebook is Personal; else left out and counted |
| Locked, and the lock is closed | the menu is off | left out: "2 locked notes were left out." |
| Locked, open right now | after the question | Include Them or Leave Them Out |
| Trash | never | never |
| Template | yes, placeholders as text | left out and counted |
| PDF item | its highlights, if any | the same |
| Whiteboard | off, until its own export exists | left out and counted |

Reminders, status, properties and the agent mark are never in a PDF or HTML file. **An older Waymark** isn't affected: nothing new is stored or synced.

## Global Constraints

- macOS 15, Tauri at 900×600. Every control has a name and works from the keyboard. No emojis in the interface.
- An exported page starts with `<!DOCTYPE html>`, `charset`, `<meta name="referrer" content="no-referrer">` and this policy, before anything from a note: `default-src 'none'; img-src data:; media-src data:; style-src 'unsafe-inline'; font-src data:; base-uri 'none'; form-action 'none'`. In folder mode `img-src` and `media-src` are `'self' data: file:`.
- Paper in points: A4 595×842, US Letter 612×792. Margins, all four sides: Narrow 36, Normal 57, Wide 85. Font 10–14, default 11. Default paper: US Letter in the regions US and CA, else A4.
- Options are kept per device: `UserDefaults` key `export`; section `export` in `settings.json`.
- Plain copies on the way live in the system's temporary folder, in `waymark-export/`, which only this user can open (`0700`). They go when the window or the lock closes, and at the next start.
- Never hold the vault's lock while rendering, printing or writing; take it per note and per picture.
- Nothing of a note goes into a log.
- Exact copy:
  - "Export “ETS 2026 test 1”" · "PDF" "HTML" "Markdown" · "Notes": "This note", "This notebook" · "Paper": "A4", "US Letter" · "Margins": "Narrow", "Normal", "Wide" · "Font size" · "Page breaks": "Between notes", "None" · "Files": "One file, images inside", "A folder with the HTML and its images"
  - "Include": "Title, notebook, tags and date" · "Recordings (playable, makes the file larger)" · "Recording transcripts" · "Text found in images" · "Table of contents (several notes)" · "Page numbers"
  - "Preview · A4" · "Preview · opens in any browser, works offline" · "Preview · first 12 of 214 notes" · "2 pages" · "1 file · 3.4 MB" · "Making the preview…" · "Making the PDF…"
  - "Export PDF…" · "Export HTML…" · "Export Markdown…" · "Cancel" · the mockup's two notes
  - "This file won’t be encrypted. Export anyway?" with "Export Anyway" · "2 of these notes are locked, and the file won’t be encrypted." with "Include Them", "Leave Them Out"
  - "2 locked notes were left out." and the same with "Personal notes", "templates", "whiteboards" · "There is nothing to export here."
  - Over 100 MB in one file: "This file would be 140 MB. Turn off playable recordings, or export a folder." · "1 diagram or formula couldn’t be drawn, so its text is exported."
  - "Picture not on this device" · "Recording not on this device" · "Picture can’t be read" · "Recording can’t be read" · "Picture inside the note’s text left out" · "Couldn’t make the PDF. Export HTML and print it from a browser." · "PDF export isn’t available in this version of Waymark."
- Tests use temporary vaults and folders, never the person's vault, the keychain or the network. The Mac app is never launched under `app.waymark.mac` for a check, only with `--data-dir` in the scratchpad, after telling the user.
- After adding a Swift file: `xcodegen --spec apple/project.yml --quiet`. After changing `crates/ffi`: `apple/scripts/build-core.sh`. After changing `app/src/apple` or what it imports: `apple/scripts/build-render-js.sh`.
- **Rust check:** `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. **Tauri check:** `pnpm --dir app test && pnpm --dir app build`. **Kit check:** `swift test --package-path apple/WaymarkKit`. **Mac build:** `xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark build -quiet`. **Phone build:** the same with `-scheme WaymarkPhone -destination 'generic/platform=iOS Simulator'`.
- **Each task:** write the named tests, run them and see them fail, implement, run the check, commit. Commits end with:
  ```
  Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_016bGCFFdcqrCvn6udKqpBR6
  ```

## Review Focus

1. Something about the person in the file: a photo's place, the PDF's `Creator`, a hash, an id, a path in a link (Tasks 1, 2, 3).
2. A hostile note that runs or loads something in the reader's browser, or reaches Waymark's commands from the print window (Tasks 3, 5).
3. A locked note that nobody noticed in a notebook's export, or its preview left on disk (Tasks 2, 7, 8).
4. The Mac's PDF: blank pages, type at 80% of its size (Task 4).
5. Export over a folder or file that was there (Tasks 1, 2).

---

### Task 1: The page, and cleaning the PDF

**Files:** Create `crates/runtime/src/document.rs`, `crates/runtime/src/document.css`, `crates/runtime/tests/document.rs`, `testdata/export/{pages.html,pages.json}`. Modify `crates/runtime/src/lib.rs`, `Cargo.toml`.

**Interfaces:** Produces, in `waymark_runtime::document` (serde, camelCase):
```rust
pub enum PaperSize { A4, Letter }   pub enum Margins { Narrow, Normal, Wide }
pub struct Look { paper: PaperSize, margins: Margins, font: u8, breaks: bool }
pub struct Paper { width: f64, height: f64, margin: f64 }          // points
impl Look { pub fn paper(&self) -> Paper;  pub fn column(&self) -> f64 }   // the text's width in ems
pub struct ExportPage { title: String, body: String, math: bool, mark: String, media: Vec<String> /* hashes */, look: Look }
pub struct MediaFile { bytes: Vec<u8>, mime: String, ext: String }
pub type Read<'a> = dyn Fn(&str) -> Result<MediaFile, String> + 'a;
pub fn write_page(p: &ExportPage, read: &Read, out: &mut dyn Write) -> Result<(), String>;
pub fn save_file(p: &ExportPage, read: &Read, to: &Path) -> Result<(), String>;
pub fn save_folder(p: &ExportPage, read: &Read, dir: &Path) -> Result<PathBuf, String>;   // <dir>/<dir's name>.html, <dir>/files/
pub fn tidy_pdf(pdf: &Path, title: &str, numbers: bool) -> Result<u32, String>;           // pages
pub fn work_dir(temp: &Path) -> std::io::Result<PathBuf>;   pub fn clear_work_dirs(temp: &Path);
```
In the body, `<mark>-<n>` stands for `media[n]`; `mark` is 32 random hex characters, so no note can contain it.

The body the renderer writes, and `document.css` styles:
```html
<nav class="contents"><h1>English practice</h1><ol><li><a href="#n1">ETS 2026 test 1</a></li></ol></nav>
<article id="n1"><h1 class="title">…</h1><p class="about">English practice · #ets · 21 Dec 2026</p>
  <div class="recording"><b>Questions 98–100</b> <span>1:35</span><audio controls preload="none" src="<mark>-0"></audio><p>transcript</p></div>
  <pre><code><span class="k">let</span> a = <span class="s">"b"</span> <span class="c">// c</span></code></pre>
  <table class="cols-7">…</table>  <img class="diagram">  <div class="math math-block">…</div>
  <span class="box" role="img" aria-label="Done">☑</span>  <p class="image-text">…</p>  <p class="missing">…</p></article>
```

- [ ] **Step 1: Write the failing tests:**
  - `a_page_starts_with_its_policy`: the exact head; the title escaped; KaTeX's styles only with `math`; nothing in the file but `data:` addresses;
  - `marks_become_pictures`, also twice the same; a mark in `title` or a number that isn't in `media` is an error, not a panic;
  - `a_file_is_whole_or_not_there`: `read` fails halfway: the old file is unchanged and nothing lies beside it;
  - `a_folder_is_never_replaced`: `Trip` with a file in it stays, the export is `Trip (2)`; the names are `files/image-1.jpg`, `files/recording-1.m4a`;
  - `a_pdf_says_only_its_title`: a PDF built with `lopdf` with `Info` (author, creator, dates), XMP and an `ID`: only `Title` is left (Vietnamese, as UTF-16); links to `http`, `https`, `mailto`, `tel` and to places inside stay, `about:blank#n1` and `http://wm-export.localhost/1#n1` go;
  - `pages_are_numbered`: "1 of 3" in the middle, 24 points from the bottom; also where fonts come from the parent, or a page leaves its graphics state changed; without `numbers`, nothing is added;
  - `a_damaged_pdf_is_an_error`; `work_dirs_are_private_and_cleared`: mode `0700` on Unix, gone after `clear_work_dirs`;
  - `the_test_page_is_current`: `pages.html` equals what `write_page` gives for the body in the test (`WAYMARK_BLESS=1` writes it).
- [ ] **Step 2: Write the page that Tasks 4 and 5 print,** A4, Normal, 11 pt, and in `pages.json` what must hold of its PDF:
  - a line of forty `0` in Courier: 264 points wide, ±2%;
  - thirty headings, each with a paragraph of another length: none is a page's last line;
  - a table of 120 numbered rows: each row once and in order, no row on two pages, the header on each page (on Linux by eye); one of 8 rows on one page; one of 14 columns, every word there;
  - an SVG picture of 400×3,000: its words "Top" and "Bottom" are on one page;
  - 300 lines of code with colours, one of them 500 characters long: nothing cut, no space added;
  - "Tiếng Việt: Nguyễn, đường, ăn ở", "xong 👩‍💻 rồi": found as text;
  - links to `https://example.org/` and to `#n2`; each note starts a page.
- [ ] **Step 3: Implement.**
  - `base64` is in the lock file already. `render.css` comes in with `include_str!` from WaymarkKit's `Render` folder, before `document.css`.
  - Styles, on screen: system fonts, light only, a column of 46 em; wide tables, code and formulas scroll in their own box. For print: `--font` and `--page` (the height between the margins) come from `Look`; nothing may be wider than the column: `overflow-wrap: anywhere` in cells and code, `pre-wrap`; `img { max-width: 100%; max-height: var(--page); object-fit: contain }`; `tr`, `img` and `table:not(:has(tr:nth-child(11)))` have `break-inside: avoid`; `thead` is `table-header-group`; `audio` is hidden; `orphans` and `widows` are 3.
  - Code: on `#f4f5f6`, `k` (keyword) `#6b3fc4`, `s` (string) `#0b6e55`, `c` (comment) `#5c6168` (contrast 6.1, 5.7, 5.7; the editor's shades are too light for white).
  - A heading keeps with what follows without `break-after`: `break-inside: avoid`, and an `::after` block 5 em high with a margin of −5 em, for print only.
  - Page numbers are drawn as an `/Artifact`, in the standard Helvetica, after the page's own content is wrapped in `q … Q`.
  - `save_file` writes a temporary file beside the target and renames it.
- [ ] **Step 4:** Rust check; `lopdf`'s facts into the design. Commit `feat(runtime): exported pages that say nothing about their maker`.

### Task 2: What goes in, and Markdown

**Files:** Create `crates/core/src/export_notes.rs`, `media_clean.rs`, `crates/core/tests/export_notes.rs`. Modify `export.rs` (`safe_name`, `iso` become `pub(crate)`; the front matter's writer is shared), `links.rs`, `lib.rs`.

**Interfaces:** Produces (serde, camelCase; `ExportScope` tagged by `kind`):
```rust
pub enum ExportScope { Notes { ids: Vec<NoteId> },
                       Notebook { id: Option<String> /* None: Inbox */, ids: Vec<NoteId> /* as listed, nested ones too */ } }
pub struct ExportInclude { about: bool, transcripts: bool, image_text: bool, locked: bool }
pub struct ExportBundle { name: String /* for the file, without extension */, title: String, mark: String,
                          notes: Vec<ExportNote>, media: Vec<ExportMedia> /* by first use */,
                          locked: u32 /* open right now; in `notes` only with include.locked */, left_out: LeftOut }
pub struct LeftOut { locked: u32, personal: u32, templates: u32, boards: u32 }
pub struct ExportNote { title: String, about: Vec<About>, body: String, links: BTreeMap<String /* the words in [[…]], trimmed, composed */, usize> }
pub struct About { text: String, url: Option<String> }
pub struct ExportMedia { hash: String, audio: bool, bytes: Option<u64> /* None: not on this device */, seconds: Option<u32>, text: String }
pub struct MarkdownReport { written: u32, left_out: LeftOut, files: Vec<PathBuf> }
impl Vault {
    pub fn export_bundle(&mut self, scope: &ExportScope, include: &ExportInclude) -> Result<ExportBundle>;
    pub fn export_media(&self, hash: &str) -> Result<(Vec<u8>, &'static str /* mime */, &'static str /* extension */)>;   // cleaned
    pub fn export_notes_markdown(&mut self, scope: &ExportScope, include: &ExportInclude, dest: &Path) -> Result<MarkdownReport>;
}
pub fn without_metadata(bytes: Vec<u8>, mime: &str) -> Vec<u8>;
```

Rules:
- The table "Who gets out", but for its last two rows (Task 6). An id that isn't in the notebook (moved meanwhile) or is in the Trash is skipped without a word.
- `about`, when asked for: the notebook's own name, not its path; tags as `#ets`; the day of the last edit as "21 Dec 2026" in the vault's time zone; "Due 24 Dec 2026".
- `title`: "Untitled" if empty. A body that starts with `# ` and the very title loses that line.
- What `transcripts` and `image_text` leave out isn't in the bundle at all.
- `without_metadata`: JPEG: drops APP1, APP13, comments, `MPF` and whatever follows the picture, and writes an orientation back if it isn't 1; PNG: `tEXt`, `zTXt`, `iTXt`, `eXIf`, `tIME`; WebP: `EXIF`, `XMP ` and their flags; M4A: `udta` and `meta` under `moov` become empty `free` boxes of the same size, dates are 0. What comes after damage is dropped.
- Markdown: `<title>.md`, `<title> files/image-1.jpg`; spaces in links as `%20`; `[[links]]` stay as written. Front matter with `about`: `title`, `tags`, `status`, `created`, `updated`. The export folder's own converter keeps its paths and fields.

- [ ] **Step 1: Write the failing tests:**
  - `one_test_per_row_of_who_gets_out`; `a_locked_note_is_counted_before_it_is_included`; `personal_inside_another_notebook_is_left_out`;
  - `nothing_of_the_vaults_is_in_the_bundle`: serialized without `hash`, it has no id, no path, no device name, no notebook above;
  - `links_lead_to_the_note_the_app_opens`: two notes "Plan", one pinned; case and composed form; not in code; not to a note that was left out;
  - `about_lines`, `the_title_isnt_there_twice`, `text_that_wasnt_asked_for_isnt_there`; `a_missing_picture_has_no_size`; `a_recording_has_its_length`;
  - `names_a_file_system_refuses`: `CON`, `a/b`, `..`, `Trip.`, 300 letters `ế`, an emoji, empty;
  - `a_photo_forgets_where_it_was_taken`: JPEG, PNG and WebP built in the test with GPS, camera and time: none of the words left, the picture's data the same bytes, the orientation still 6; `an_m4a_forgets_its_name`: same length, same sound data; `damaged_files_end`: each cut at every byte gives an answer;
  - `markdown_next_to_what_is_there`: two notes "Trip" and an own file `Trip.md` give `Trip (2).md` and `Trip (3).md`, each with its own files folder; the pictures open from the links;
  - in `tests/export.rs`, `the_folder_is_as_before`: a vault with every kind of note, compared with a fixed listing and bytes written before this change.
- [ ] **Step 2: Implement,** Rust check, commit `feat(core): what an export of a note or notebook holds`.

### Task 3: The renderer

**Files:** Create `app/src/lib/markdown.ts`, `exportNotes.ts`, `codeColours.ts`, their tests, `testdata/export/{notes.json,notes.html,hostile.json}`. Modify `app/src/lib/render.ts`, `diagrams.ts`, `mermaidWorker.ts`, `app/src/apple/render.ts`, `app/package.json`, `pnpm-lock.yaml`, the built `Render/render.js` and `licenses.txt`.

**Interfaces:**
- Consumes: `ExportBundle` as JSON (Task 2's shape), Task 1's body.
- Produces:
  ```ts
  export type Picture = { kind: Kind; source: string }
  export type BodyOptions = { contents: boolean; playable: boolean; column?: number /* ems, PDF only */ }
  export function picturesIn(b: ExportBundle): Picture[]                    // each once, as they appear
  export function exportBody(b: ExportBundle, o: BodyOptions, drawn: (p: Picture) => Drawing | undefined):
    { body: string; math: boolean; failed: number }
  // codeColours.ts: only text nodes and <span class="k|s|c"> are put in; an unknown language changes nothing
  export function colourCode(code: HTMLElement, language: string): void
  // diagrams.ts:  draw(kind, source, dark = true), and `dark` in the cache's key
  // window.waymarkRender gains, for the Mac:
  pictures(bundle: string): Picture[];  picture(kind: Kind, source: string): Promise<Drawing>   // light
  body(bundle: string, options: BodyOptions, drawings: (Drawing | null)[]): { body, math, failed }
  ```
- `markdown.ts` takes `marked` and `putDrawings` out of `render.ts`, which imports Tauri and can't be in the Mac's bundle.

Rules: ruling 7, with a list of allowed attributes. After sanitizing, one pass over all elements decides the addresses: `a[href]` keeps `http`, `https`, `mailto`, `tel`, or loses `href`; `wm-img` becomes `<mark>-n`, `wm-audio` a recording, anything else with an address goes. A picture from the web becomes a link. With `column`, a formula wider than the column is measured in a hidden element and gets the font size that fits.

**Colours in code,** put in after sanitizing:
- `highlightTree` with a `tagHighlighter` for the editor's three tags, and the parsers of `@lezer/javascript` (JavaScript, JSX, TypeScript, TSX), `python`, `rust`, `go`, `java`, `cpp` (C, C++), `html`, `css`, `json`, `yaml`.
- Swift and shell have only stream parsers, and SQL's Lezer parser brings CodeMirror's editor along. So `swift`, `shell` and `pgSQL` come from `@codemirror/legacy-modes`, run line by line with `StringStream` of `@codemirror/streamparser`; if one throws or doesn't move on, the block stays plain.
- Not Markdown: hardly any of it has one of the three tags. Short names (`js`, `py`, `sh`, `yml`…) as in the editor, in any case.
- These twelve packages (MIT) are installed through `language-data`, whose own list would bring over a hundred languages; `package.json` names them now.
- `render.js` grows by about 580 KB (from file sizes: 450 grammars, 60 stream parsers, 70 the rest) to 3.5 MB. Measure it, write it into the design; over 1 MB, stop and ask.

- [ ] **Step 1: Write `notes.json`,** a bundle: headings, nested and task lists, quote, table with alignment, 7 and 11 columns, code in Python, Swift and an unknown language, a mermaid block, inline and block formulas, one of each with a mistake, picture, picture not here, picture from the web, recording with transcript, picture text, `[[links]]` there and not there, `[[A|b]]`, `<details>`, prices with `$`, `@2026-12-26`, a `waymark://` link, decomposed Vietnamese, two notes with one title. **And `hostile.json`,** `[{name, body}]`: `<script>`, `onerror`, `onload` on SVG, `javascript:` and `data:` links, `<iframe>`, `<object>`, `<base>`, `<meta http-equiv=refresh>`, `<link>`, `<style>@import`, `style="background:url(https://…)"`, `srcset`, `poster`, `<form action>`, `<audio src>`, `</article></body>`, a text that looks like a mark, a mermaid `click` and `\href{javascript:…}` in a formula, a title and a tag with HTML in them.
- [ ] **Step 2: Write the failing tests:** `the body is as committed` (`notes.html`, with real KaTeX and Mermaid; `UPDATE=1` writes it); `hostile notes are harmless`: parsed again, no element or attribute outside the list, and no `:` address but the four and `data:image/svg+xml` in an `img` we made; `no hash and no wm- address is left`; `options leave things out`; `contents only for several notes`; `a formula that is too wide shrinks` with a faked width; `colours leave the code as it is`: every language, `textContent` with and without colours the same, with "Tiếng Việt" composed and decomposed, `</span>`, `<script>`, tabs, an emoji, an unfinished string, nothing; `each language has its colours`; `a long block stays plain`; `drawings are light, and the preview's stay dark`; `the preview is as before`.
- [ ] **Step 3: Implement,** `apple/scripts/build-render-js.sh` (`render.js` stays under 4,000,000 bytes), Tauri check, Kit check. Commit `feat(render): notes as a page for others`.

### Task 4: Printing on the Mac

**Files:** Create `apple/WaymarkKit/Sources/WaymarkKit/PdfPrinter.swift` (`#if os(macOS)`), `Tests/WaymarkKitTests/PdfPrinterTests.swift`. Modify `Renderer.swift`: `offlineWebView(size:) async -> WKWebView?`, the set-up `Page` has today (no store, no page scripts, everything blocked), shared by both.

**Interfaces:** Produces:
```swift
@MainActor public final class PdfPrinter {
    public init()
    public func print(_ html: Data, paper: CGSize, margin: CGFloat, to url: URL) async throws   // points
    public func cancel()                                                                       // ends the web process too
}
```

- [ ] **Step 1: Try it first:** `pages.html` in an `offlineWebView` inside an `NSWindow` that is never ordered in; when loaded and `document.fonts` is ready, `printOperation(with:)` with `jobDisposition = .save`, `NSPrintJobSavingURL`, no panels, no header and footer, `runModal(for:delegate:didRun:contextInfo:)`. If pages are blank or it doesn't end, try the window far off the screen. If neither works, stop and report: HTML ships alone.
- [ ] **Step 2: Write the tests** with PDFKit: `printsTheTestPage`, all of `pages.json`; `lettersHaveTheirSize`: 10, 11 and 14 points, A4 and US Letter, set right with the print info's `scalingFactor`; `aLongDocumentPrints`: 2,000 paragraphs, 500 pages or more, and the last words are there; `cancelStops` within a second and leaves no file; `nothingIsLoaded`, as in `RendererTests`; `aCrashIsAnError`.
- [ ] **Step 3: Implement.** If `swift test` can't print without an application, start `NSApplication.shared` with the policy `.prohibited`.
- [ ] **Step 4:** Kit check, phone build. Commit `feat(kit): a page printed to a PDF`.

### Task 5: Printing on Windows and Linux

**Files:** Create `app/src-tauri/src/print.rs`, `app/src-tauri/tests/print.rs` (`harness = false`), `app/src/test/printed.test.ts`. Modify `app/src-tauri/src/lib.rs`, `Cargo.toml`, `.github/workflows/ci.yml`.

**Interfaces:** Produces:
```rust
pub struct Shown(Mutex<Option<(u64, Arc<Vec<u8>>)>>);                       // the one page `wm-export://localhost/<n>` answers with
impl Shown { pub fn put(&self, html: Vec<u8>) -> u64;  pub fn clear(&self) }
/// Blocks: never on the main thread. A second call ends the first.
pub fn print_pdf<R: Runtime>(app: &AppHandle<R>, page: u64, paper: &Paper, to: &Path) -> Result<(), String>;
pub fn cancel_print<R: Runtime>(app: &AppHandle<R>);
```

- [ ] **Step 1: Write the failing tests.** In `lib.rs`: `the_page_is_served_once_and_alone`: right number, wrong number, after `clear`; the headers `content-type`, `content-security-policy` (the page's own), `cache-control: no-store`. `tests/print.rs` starts a real Tauri app with a temporary vault, prints `pages.html` in both papers to `target/print/`, prints 500 pages, cancels one. Without `WAYMARK_PRINT=1`, or on a Mac, it only says so. `printed.test.ts` reads those files with pdf.js against `pages.json`, and is skipped where they aren't there.
- [ ] **Step 2: Implement.**
  - A window `export-print`, `visible(false)`, at the protocol's address. Tauri takes that for its own page, which may call the app's commands, so: `disable_javascript()`, `incognito`, `on_navigation` allows only that address, `on_new_window` denies. It has no capability.
  - On `PageLoadEvent::Finished`, `with_webview` prints as in the table above; margins in inches on Windows, a `PageSetup` in millimetres on Linux. The window is destroyed in every case.
  - Crates, only for their system and in the versions Tauri brings: `webview2-com`, `windows`, `webkit2gtk`, `gtk`, `glib`. All are in the lock file.
- [ ] **Step 3: CI:** after the suites, `cargo test -p waymark-app --test print` with `WAYMARK_PRINT=1` on Windows, under `xvfb-run -a` on Linux, then `pnpm test printed`, and keep the PDFs as artifacts. If a hidden window doesn't print, try one outside the screen. If that fails too: on Linux ruling 17, on Windows stop and report.
- [ ] **Step 4:** Rust check, CI green on all three. Commit `feat(tauri): print a page to a PDF`.

### Task 6: PDFs, whiteboards and clips; FFI

**Files:** Modify `crates/core/src/export_notes.rs`, `crates/ffi/src/lib.rs`; test `crates/core/tests/export_notes.rs`, `crates/ffi/tests/session.rs`.

**In the core:** a PDF item's body is `highlights_markdown`; without highlights there is nothing to export. Whiteboards count in `left_out.boards`. A clip's `about` has its site, with the address; its front matter is the export folder's.

**Interfaces:** Produces, on `Session`:
```rust
fn export_bundle(&self, scope: ExportScope, include: ExportInclude) -> Res<ExportBundleRecord>;   // `json` for the renderer, and name, title, notes, characters, bytes (images, recordings), locked, left_out, mark, media
fn export_page(&self, page: ExportPage) -> Res<Vec<u8>>;
fn save_export_page(&self, page: ExportPage, to: String, folder: bool) -> Res<String>;            // where it is
fn export_notes_markdown(&self, scope: ExportScope, include: ExportInclude, folder: String) -> Res<MarkdownReport>;
// free: export_paper(look) -> ExportPaper { width, height, margin, column }, tidy_pdf(path, title, numbers) -> u32, export_work_dir(temp), clear_export_work_dirs(temp)
```

- [ ] **Step 1: Failing tests:** `highlights_boards_and_clips`, `an_export_crosses_the_bridge`: bundle, page with a picture, file, folder, Markdown; `a_locked_note_needs_its_key`: after `lock_now`, `export_page` with its picture is an error and writes nothing; `typing_goes_on_during_an_export`: `apply_edit` answers while a page with slow media is written.
- [ ] **Step 2: Implement:** the closure `Read` takes the vault's lock for each picture and calls `export_media`. `build-core.sh`, Rust and Kit checks, phone build. Commit `feat(ffi): export, with PDFs and clips`.

### Task 7: The Mac's export model

**Files:** Create `apple/WaymarkKit/Sources/WaymarkKit/ExportModel.swift`, `ExportWebPage.swift` (`#if os(macOS)`), `Tests/WaymarkKitTests/ExportTests.swift`.

**Interfaces:** Produces:
```swift
public struct ExportOptions: Codable, Equatable { format, paper, margins, font, breaks, folder, about, recordings, transcripts, imageText, contents, numbers }
public enum ExportTarget: Hashable { case note(String), notebook(String?) }        // nil: Inbox
@MainActor @Observable public final class ExportModel: Identifiable {
    public enum Preview { case none, working, pdf(URL, pages: Int), html(Data), markdown(String), failed(String) }
    public init(_ target: ExportTarget, format: ExportOptions.Format?, browser: Browser, defaults: UserDefaults = .standard)
    public var options: ExportOptions                     // a change makes the preview again after 300 ms
    public var target: ExportTarget                       // "This note" or "This notebook"
    public private(set) var preview: Preview, notes: String?, shown: (Int, of: Int), bytes: UInt64, closed: Bool
    public var question: Int?                             // open locked notes, until `answer` is called
    public func answer(include: Bool)
    public var suggestedName: String { get }
    public func save(to: URL) async throws; public func cancel(); public func close()
}
```
- `ExportWebPage` runs `waymarkRender.pictures`, `picture` for each with `Renderer`'s limit of 5 seconds (then a new page goes on with the next), then `body`.
- The order of a notebook's notes: its own by `sorted(_:by:)`, then each notebook in it, in the sidebar's order.

- [ ] **Step 1: Failing tests:** `theBodyIsTheSameAsInTheOtherApp`: `notes.json` gives `notes.html`; `aHangingDiagramCostsOnlyItself`; `nothingIsMadeBeforeTheAnswer`: no file, no web view; `lockNowClosesItAndLeavesNoFile`; `aNewOptionReplacesTheOldPreview`, ten quick changes make one more print; `exportCopiesWhatWasShown`, and makes the whole when only a part was; `aFullDiskSaysSo`, the target unchanged; `optionsAreRemembered`, an unknown value is its default; `aNoteTypedInIsSavedFirst`; `workFoldersGoAtTheStart`.
- [ ] **Step 2: Implement,** Kit check, phone build. Commit `feat(kit): make an export and its preview`.

### Task 8: Windows and Linux: commands and window

**Files:** Create `app/src-tauri/src/export_window.rs`, `app/src/components/ExportDialog.tsx`, `ExportDialog.test.tsx`. Modify `app/src-tauri/src/{lib,settings}.rs`, `tauri.conf.json` (`frame-src wm-export: http://wm-export.localhost`), `app/src/{api.ts,App.tsx,theme.css}`, `lib/{settings,shortcuts,pdf}.ts`, `components/Sidebar.tsx`, `test/fakeVault.ts`; test `app/src-tauri/tests/ipc.rs`.

**Interfaces:**
- Commands, all `async`: `export_bundle {scope, include}`; `export_column {look} -> number`; `export_page {page} -> number` (for `wm-export://`); `export_pdf {page, look, title, numbers} -> pages`; `export_pdf_bytes -> ArrayBuffer`; `export_save {page?, to, folder} -> string` (without `page`: the finished PDF); `export_notes_markdown {scope, include, folder}`; `export_cancel`; `export_close`.
- `openPdfBytes(bytes: ArrayBuffer): Promise<PdfDoc>` in `lib/pdf.ts`, beside `openPdf`.
- `<ExportDialog target onClose />`; the shortcut `export`, `Mod-Shift-e`, group Notes, `note: true`, "Export…"; in the palette also "Export Notebook…". A notebook's row gets an Export button beside its others.

Rules: the dialog counts in the window's one check for dialogs. The body is made in the app's page (`picturesIn`, `draw(…, false)`, `exportBody`), loaded when the dialog opens. The HTML preview is `<iframe sandbox="" src="wm-export://…">`; the PDF preview draws pages with pdf.js as they come into view. Paths come from the save dialog of `plugin-dialog`. The window closes, and `export_close` runs, when a note in it is locked away.

- [ ] **Step 1: Failing tests.** `ipc.rs`: `export_commands_take_camel_case_args`; `closing_forgets_the_page_and_the_pdf`; `export_settings_have_defaults`, one bad value falls back alone. `ExportDialog.test.tsx`: `each tab has its options`; `the question comes first`; `an option makes a new preview once`; `what was left out is said`; `Cancel and Esc stop the work and close`; `an error keeps the dialog and its options`; `a locked note's export closes with the lock`; `on a Mac the PDF tab says so`. `App.test.tsx`: `Ctrl+Shift+E`, the palette, the notebook's button, each with its target.
- [ ] **Step 2: Implement,** Rust and Tauri checks. Commit `feat(tauri): export a note or notebook`.

### Task 9: The Mac's window

**Files:** Create `apple/Waymark/ExportWindow.swift`. Modify `Commands.swift`, `NoteDetailView.swift`, `NoteListView.swift`, `SidebarView.swift`, `RootView.swift`, `HelpWindow.swift`.

A sheet over the main window with Task 7's `ExportModel`, 1120×760, smaller down to 860×560: preview left (`PDFView`; an `offlineWebView` for HTML), options right, as the mockup.

- File › Export: "PDF…" ⇧⌘E, "HTML…", "Markdown…", a divider, "Markdown Folder…" (today's "Export as Markdown…", to Settings › Export). In the note list's and a notebook's context menu and the note's ⋯ menu: "Export…", off as in "Who gets out".
- `NSSavePanel` with the suggested name; for a folder or Markdown, `NSOpenPanel`. Esc closes. VoiceOver hears "Preview ready, 2 pages".

- [ ] **Step 1: Build it,** `xcodegen`, Mac build, Kit check.
- [ ] **Step 2: Check by hand:** each tab, light and dark; a note with a diagram, code, 200 table rows, a photo; Lock Now with the window open; a narrow window; keyboard only; 300 notes.
- [ ] **Step 3: Commit** `feat(mac): export to PDF, HTML and Markdown`.

### Task 10: Docs and the whole check

**Files:** `README.md`, `docs/architecture.md`, the design ("Calls made while building").

- [ ] **Step 1: README.** "Export": the formats, what is left out, photos lose place and time, the file isn't encrypted. Correct "Personal": only the export **folder** always skips it. Known limits: the rulings 2, 9, 10, 11 and 16. Both shortcut lists.
- [ ] **Step 2: Run everything:** Rust, Tauri and Kit checks, Mac and phone builds, `apple/scripts/build-render-js.sh && git diff --exit-code`.
- [ ] **Step 3: "Check by hand",** for a person:
  - **On the Mac:** a PDF in Preview and Acrobat: select, search "Việt", click a link in the contents and one to the web; the HTML in Safari, Chrome and Firefox, offline: pictures, formulas, a recording; folder mode in all three from disk; print it from Safari.
  - **Windows 11:** a PDF in Edge and Acrobat; emoji and Vietnamese; display at 150%; a save path with `ế`; no window flashes up while it prints.
  - **Linux,** X11 and Wayland, the AppImage and the `.deb`, in English and in German (the printer's name): a PDF comes out; repeated headers in a long table; colour emoji; the save dialog.
  - **All:** a notebook of 500 pages: time, memory, Cancel; US Letter on paper; VoiceOver, NVDA and Orca; an iPhone photo with a place, the exported file read with `exiftool`.
- [ ] **Step 4: Commit** `docs: export to PDF, HTML and Markdown`.

### Task 11: iPhone (**waits for the iPhone**)

**Files:** `apple/WaymarkPhone/NoteView.swift`, `ExportSheet.swift`; `PdfPrinter` and `ExportModel` without `#if os(macOS)`.

`UIPrintPageRenderer` with the web view's `viewPrintFormatter()` draws the same page into a PDF for the Share sheet. Until then the iPhone app only carries `lopdf` and 0.7 MB more `render.js`, unused.

- [ ] **Step 1:** Tests with `pages.json`; the sheet; the lock rules above.
- [ ] **Step 2:** `apple/scripts/phone-test.sh`, commit `feat(ios): share a note as PDF or HTML`.

**Left out:** landscape, PDF bookmarks, and whiteboards, whose second plan can use `print_pdf` and `PdfPrinter`.
