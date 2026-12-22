# Export to PDF and HTML: design

Status: draft, awaiting approval
Mockup: Waymark mockup artifact, row "Reminders, study mode and export" (board MacExport, format PDF / HTML).

## Why

Notes need to leave Waymark as documents: study notes or test answers for a teacher or friend, a design note for a colleague, a printout. Today the only way out is the one-way Markdown export folder, which shows `![](wm-img://…)` links, raw Mermaid and `$` math to anyone without Waymark. Export renders a note the way Waymark shows it, as a PDF or a single HTML file anyone can open.

## Goals

- Export one note, the selected notes, or a notebook as one PDF or one HTML file.
- Tables, Mermaid diagrams, math, images, recording cards (with transcripts) and links render as in the app.
- HTML is one self-contained file that works offline in any browser and runs no scripts; recordings can be playable in it.
- A Markdown export of a note with its images, for people who want the source.
- Live preview in the export window, as in the mockup.

## Non-goals

- Custom export themes or CSS (one built-in light style).
- Word/DOCX, EPUB, slides.
- Exporting from agents (no `export_note` tool in v1: it would let an agent write files anywhere).
- Changing the automatic Markdown export folder.
- Word-by-word transcript highlighting in HTML (it would need scripts).

## Anti-goals

- An exported HTML file that runs code or loads anything from the network.
- A locked note's content leaving Waymark without the user confirming it.
- Output that looks different on the Mac and in the Tauri app for the same note.

## Approaches

- (a) **Chosen: one HTML renderer, the platform's own PDF printing.** A shared JavaScript export bundle (`marked` with GFM, Mermaid, KaTeX, our print CSS) turns notes into static HTML. Both apps already run these libraries offline (the tables design's hidden `WKWebView` Renderer on the Mac, the Preview in Tauri). For PDF, each app prints that HTML with its web view's built-in PDF output. Small, same output everywhere, no new heavy dependency.
- (b) Typst in the Rust core: excellent typography and one engine everywhere, but a large dependency, a Markdown→Typst converter to maintain, and Mermaid still needs a web renderer. Rejected for v1.
- (c) A bundled headless Chromium: hundreds of MB. Rejected.

## Design

### Pipeline

1. **Core** (`export.rs`) gathers an export bundle: for each note in order its title, notebook path, tags, dates, Markdown body, the bytes of every image and recording it references, its transcripts and image text (from the `media` map, when that exists), and the set of exported note titles (for links). Locked notes are included only if unlocked and confirmed (below).
2. **Export bundle JS** (`export.js`, shipped in both apps, no network) renders it to one HTML string:
   - Markdown via `marked` (GFM: tables, task lists, strikethrough), sanitised with DOMPurify the same way the Tauri Preview is.
   - Mermaid (`securityLevel: 'strict'`) to SVG, inserted as `<img src="data:image/svg+xml;…">`; KaTeX to static HTML spans with the KaTeX CSS and fonts inlined.
   - `wm-img://` → `data:` URLs (or relative files in folder mode, below). `wm-audio://` → a recording card: title, length, and, if chosen, the transcript as text below it; in HTML with "playable" on, an `<audio controls>` with a `data:` source.
   - `[[Note]]` links: to an anchor in the file when that note is exported too, otherwise plain text (mockup note). Web links stay links.
   - Front matter is dropped; checkboxes show as ☐/☑; code blocks get the app's syntax colours (light theme).
   - Every `<script>`, event-handler attribute and remote URL is removed; the file starts with `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; media-src data:; style-src 'unsafe-inline'; font-src data:">`.
3. **HTML:** the string is saved as `<title>.html`.
4. **PDF:** the HTML is loaded into an offscreen web view and printed to a file:
   - Mac (both apps): `WKWebView.printOperation(with:)` saving to the chosen URL, with `NSPrintInfo` paper size and margins.
   - Windows (Tauri): WebView2 `PrintToPdfAsync`.
   - Linux (Tauri): WebKitGTK print operation to a PDF file.
   Page numbers ("1 of 2") come from the print footer; page breaks between notes and before headings that would end a page come from print CSS (`break-before`, `break-inside: avoid` on tables, cards, diagrams).

### Options (mockup)

- **Notes:** This note, Selected notes (when several are selected in the list), This notebook (with nested notebooks, in sidebar order, notes in the list's current sort). Default: what's selected.
- **PDF:** paper A4 / US Letter (default from the system locale); margins Narrow / Normal / Wide; font size 10–14 pt (default 11); page breaks Between notes / None.
- **HTML:** Files: One file, images inside (default) / A folder with the HTML and its images, for large exports. Style: Light. Links between exported notes: on.
- **Include:** title, notebook, tags and date (on); recording transcripts (on); text found in images (off; shown as a caption under the image); table of contents when there are several notes (on); page numbers (PDF, on); playable recordings (HTML, on).
- **Size guard:** if a one-file HTML would pass 100 MB (mostly recordings), the window suggests turning off playable recordings or using a folder (my call).
- Options are remembered per device.

### Markdown tab

Exports each note as `<title>.md` with its images and recordings copied into `<title> files/`, links rewritten to those relative paths; several notes go into one folder. Same converter as the automatic export folder, which doesn't change.

### Where it lives

- **Mac:** File › Export › PDF… (⇧⌘E opens the window on PDF), HTML…, Markdown…; the note list's context menu; the Share menu's "Export as PDF". The window is a sheet over the main window with the live preview (re-rendered 300 ms after an option changes). Export… opens a save panel.
- **Tauri:** the same window from the ⌘K palette and the note menu; preview in its web view.
- **iPhone:** later, through the Share sheet.

### Privacy rules

- **Locked notes:** can only be exported while unlocked, and the first export of a locked note in a session asks "This file won't be encrypted. Export anyway?". Selecting a notebook that contains locked, still-locked notes exports the rest and says "2 locked notes were left out".
- **Personal notes** export normally; it's the user's own action.
- **Trash:** notes in the Trash are never part of a notebook export.

## Constraints

- No network during export; content rules in the Mac web view block all requests, and the Tauri web view's CSP already does.
- No new native dependency; `export.js` reuses `marked`, DOMPurify, Mermaid and KaTeX already in the app bundles.
- Output must be identical (apart from fonts) on the Mac and in Tauri for the same note: one renderer, golden-file tests on the HTML.
- Tests use temp vaults; PDF tests check page count and text extraction, not pixels.

## Build order

1. Core export bundle + `export.js` + HTML export (both apps).
2. PDF on the Mac, then Windows and Linux.
3. Markdown tab.
4. Recording cards, transcripts and image text once the audio/images work exists; locked-note rules once locked notes exist.

## Left to the builder

- The print CSS details (heading sizes, code block wrapping).
- The table of contents layout.
- How the preview handles very long notebooks (first pages only is fine).
