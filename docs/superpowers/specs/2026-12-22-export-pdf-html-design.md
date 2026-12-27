# Export to PDF and HTML: design

Status: approved 2026-12-22; corrected 2026-12-26 to match the code and the plan (`docs/superpowers/plans/2026-12-26-export-plan.md`)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup artifact, row "Reminders, study mode and export" (board MacExport, format PDF / HTML).

## Why

Notes need to leave Waymark as documents: study notes or test answers for a teacher or friend, a design note for a colleague, a printout. Today the only way out is the one-way Markdown export folder, which shows `![](wm-img://…)` links, raw Mermaid and `$` math to anyone without Waymark. Export renders a note the way Waymark shows it, as a PDF or a single HTML file anyone can open.

## Goals

- Export one note or a notebook as one PDF or one HTML file. (Selected notes: once the lists can select several; today both select one.)
- Tables, Mermaid diagrams, math, images, recording cards (with transcripts) and links render as in the app.
- HTML is one self-contained file that works offline in any browser and runs no scripts; recordings can be playable in it.
- A Markdown export of a note with its images, for people who want the source.
- Live preview in the export window, as in the mockup.

## Non-goals

- Custom export themes or CSS (one built-in light style).
- Word/DOCX, EPUB, slides.
- Exporting from agents (no `export_note` tool in v1: it would let an agent write files anywhere).
- Changing the automatic Markdown export folder.
- Printing: a printout is the PDF, or the HTML file printed from a browser, which has the same print styles.
- Word-by-word transcript highlighting in HTML (it would need scripts).

## Anti-goals

- An exported HTML file that runs code or loads anything from the network.
- An exported file that says something about the person, the computer or the vault that they didn't ask for: author, program, times, paths, note ids, content hashes, or where a photo was taken.
- A locked note's content leaving Waymark without the user confirming it.
- Output that looks different on the Mac and in the Tauri app for the same note.

## Approaches

- (a) **Chosen: one HTML renderer, the platform's own PDF printing.** Shared TypeScript (`marked` with GFM, DOMPurify, Mermaid, KaTeX) turns notes into static HTML; Rust puts the page, its styles and its pictures around it. The Tauri app already ships all four; the Mac gets the same code in the drawing bundle that the tables work added. For PDF, each app prints that HTML with its web view's built-in PDF output. Small, same output everywhere, no new heavy dependency.
- (b) Typst in the Rust core: excellent typography and one engine everywhere, but a large dependency, a Markdown→Typst converter to maintain, and Mermaid still needs a web renderer. Rejected for v1.
- (c) A bundled headless Chromium: hundreds of MB. Rejected.

## Design

### Pipeline

1. **Core** (`export_notes.rs`) gathers an export bundle: for each note in order its title, the line under it (its notebook's own name, tags, the day it was last edited, due date, a clip's source), Markdown body, a list of the images and recordings it references (not their bytes), its transcripts and image text if asked for, and which of its links lead to another exported note. Locked notes are included only if unlocked and confirmed (below).
2. **The renderer** (`app/src/lib/exportNotes.ts`; on the Mac part of WaymarkKit's `render.js`; no network) turns it into the HTML of the page's body:
   - Markdown via `marked` (GFM: tables, task lists, strikethrough), sanitised with DOMPurify the same way the Tauri Preview is.
   - Mermaid (`securityLevel: 'strict'`) to SVG, inserted as `<img src="data:image/svg+xml;…">`; KaTeX to static HTML spans with the KaTeX CSS and fonts inlined.
   - `wm-img://` → a mark, which Rust replaces with a `data:` URL (or a relative file in folder mode, below) while it writes the file, so pictures never pass through JavaScript. Rust leaves out what a photo or recording says about its origin (place, camera, time, device); a photo keeps its orientation. `wm-audio://` → a recording card: title, length, and, if chosen, the transcript as text below it; in HTML with "playable" on, an `<audio controls>` with a `data:` source.
   - `[[Note]]` links: to an anchor in the file when that note is exported too, otherwise plain text (mockup note). Web links stay links.
   - Checkboxes show as ☐/☑. Keywords, strings and comments in code have colours, the three the Windows and Linux editor shows, in shades that read well on white, for a fixed list of common languages; other code is plain. They are static `<span class>`; the code's text doesn't change. (The Mac's editor shows code plain.) (Notes have no front matter: importers keep it in a `yaml` block.) A PDF item exports its highlights; a whiteboard is left out until its own export exists.
   - Every `<script>`, event-handler attribute, `style`, `id` and remote URL is removed; links keep `http`, `https`, `mailto` and `tel` only. The file starts with `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; media-src data:; style-src 'unsafe-inline'; font-src data:">`.
3. **HTML:** `crates/runtime` writes the page as `<title>.html`.
4. **PDF:** the HTML is loaded into an offscreen web view and printed to a file:
   - Mac (the Mac app; the Tauri app isn't shipped there): `WKWebView.printOperation(with:)` saving to the chosen URL, with `NSPrintInfo` paper size and margins.
   - Windows (Tauri): WebView2 `PrintToPdfAsync`.
   - Linux (Tauri): WebKitGTK print operation to a PDF file.
   Native print headers and footers are turned off everywhere (they differ by platform: WebView2 adds title, URL and date, WebKitGTK adds nothing). `crates/runtime` then stamps "1 of N" centred at the bottom of each page in a post-pass with the `lopdf` crate and the standard Helvetica font (my call), so every platform's PDF looks the same. The same pass removes what the web views write into a PDF about the program, the system and the time, and links that lead nowhere outside this computer.
   - Page breaks between notes and before headings that would end a page come from print CSS (`break-before`, `break-inside: avoid` on cards, diagrams, table rows and tables of up to ten rows). A longer table goes on over the page with its header repeated; a diagram taller than a page is made to fit it.

### Options (mockup)

- **Notes:** This note, This notebook (with nested notebooks, in sidebar order, notes in the list's current sort). Default: This note, or the notebook when it's exported from the sidebar.
- **PDF:** paper A4 / US Letter (default from the system locale); margins Narrow / Normal / Wide; font size 10–14 pt (default 11); page breaks Between notes / None.
- **HTML:** Files: One file, images inside (default) / A folder with the HTML and its images, for large exports. There is one style, light, and links between exported notes always work, so neither is shown as a choice.
- **Include:** title, notebook, tags and date (on); recording transcripts (on); text found in images (off; shown as a caption under the image); table of contents when there are several notes (on); page numbers (PDF, on); playable recordings (HTML, on).
- **Size guard:** if a one-file HTML would pass 100 MB (mostly recordings), the window suggests turning off playable recordings or using a folder (my call).
- Options are remembered per device.

### Markdown tab

Exports each note as `<title>.md` with its images and recordings copied into `<title> files/` as `image-1.jpg`, `recording-1.m4a` and so on, links rewritten to those relative paths; several notes go into one folder. The automatic export folder's converter is split into a per-note function that both use; the folder itself doesn't change. My calls for one-off exports:
- Front matter keeps what's useful elsewhere (Obsidian, static sites): `title`, `tags`, `status`, `created`, `updated`. Internal fields (`id`, `pinned`) are left out. With "Title, notebook, tags and date" off there is no front matter.
- Never overwrites: a name already in the chosen folder gets " (2)", " (3)" and so on.

### Where it lives

- **Mac:** File › Export › PDF… (⇧⌘E opens the window on PDF), HTML…, Markdown…; the note list's and a notebook's context menu; the note's ⋯ menu (the system's Share menu takes no entry from an app itself). The window is a sheet over the main window with the live preview (re-rendered 300 ms after an option changes). Export… opens a save panel.
- **Tauri:** the same window from the ⌘K palette, Ctrl+Shift+E and a button on a notebook's row; the PDF preview with pdf.js.
- **The PDF preview is the PDF itself,** so its page breaks and number of pages are true. Of very long exports it shows the first notes.
- **iPhone:** later, through the Share sheet.

### Privacy rules

- **Locked notes:** can only be exported while unlocked, and Waymark asks "This file won't be encrypted. Export anyway?" each time the window opens with one, before it makes a preview. In a notebook the answers are Include Them and Leave Them Out. Locking closes the window and deletes the preview. Selecting a notebook that contains locked, still-locked notes exports the rest and says "2 locked notes were left out".
- **Personal notes** export normally; it's the user's own action.
- **Templates** are left out of a notebook; one can be exported by itself.
- **Trash:** notes in the Trash are never exported.

## Constraints

- No network during export; content rules in the Mac web view block all requests, and the Tauri web view's CSP already does.
- No new rendering engine. New dependencies (my call): `lopdf` in `crates/runtime`; the web view bindings the Tauri app needs to reach print-to-PDF (`webview2-com` on Windows, `webkit2gtk` and `gtk` on Linux), in the versions Tauri already brings, since Tauri 2 has no print-to-PDF API. The parsers that colour code are those the Tauri editor already has. Measured: the Markdown reader, the sanitiser and the colours make `render.js` 640 KB larger, 3.50 MB in all; the limit is 4 MB. Each web view takes about 15 ms longer to load it. In Tauri the preview and the editor already use these packages.
- **Build:** the renderer is part of the checked-in `render.js` (`apple/scripts/build-render-js.sh`; CI fails if it's out of date). So the Xcode build doesn't need Node.
- **Mac web views:** offscreen, with all network requests blocked, set up as the tables work's Renderer is.
- Output must be identical (apart from fonts) on the Mac and in Tauri for the same note: one renderer, golden-file tests on the HTML.
- **`lopdf`:** 0.48.0, MIT, without default features. It brings 19 packages, all MIT, Apache-2.0, BSD-3-Clause or Unicode-3.0: nom, aes, cbc, ecb, block-padding, md-5, cpubits, core_detect, multiversion_no_op, rangemap, simdutf8, stringprep, unicode-bidi, unicode-properties, encoding_rs, weezl, brotli-decompressor, alloc-stdlib and alloc-no-stdlib. The Mac app's library grows by 0.96 MB with all of the export code in `crates/runtime`; 0.37 MB of that is KaTeX's styles.
- **What WebKit can't do in a PDF** (tried on the Mac; Linux has the same engine): a long table has its header on its first page only, a row can go on over the page, and an emoji is drawn but isn't text that a search finds. No text is lost. *Cost:* on the Mac a long table reads less well in the PDF than in the HTML file. Paper on the Mac has Helvetica Neue, because the system's own font turns "Đ" into another letter there.
- Tests use temp vaults; PDF tests check page count and text extraction, not pixels.

## Build order

Audio, images, locked notes and tables exist by now, so everything comes at once: the page, the bundle and the renderer first, then printing on each platform, then the windows. See the plan.

## Left to the builder

- The print CSS details (heading sizes, code block wrapping).
- The table of contents layout.
- How the preview handles very long notebooks (first pages only is fine).
