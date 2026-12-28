# PDFs with highlights and notes: design

Status: approved 2026-12-25 (Claude's calls under delegation, 2026-12-24)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: board MacPdf in the Waymark mockup canvas (states Reading, Highlight menu, Highlight in a note).
Plan: `../plans/2026-12-25-pdf-highlights-plan.md`. Its rulings give the reasons for the corrections of 2026-12-25 below.

## Why

The user reads PDFs every week (ETS test books, client briefs, papers for Waymark). Today they live in Preview, and what's learned from them is retyped into notes with no link back. Heptabase makes a PDF a card whose highlights turn into notes. Waymark should too, keeping its rules: the file never changes, local-first, plain Markdown notes.

## Goals

- A PDF is a library item like a note: title, notebook, tags, Trash, sync. It can also be shown inside a note as a card.
- Highlight text in 5 colours, with an optional comment on each highlight. The PDF file stays untouched.
- Turn a highlight into a note quote with a link back that opens the PDF at that highlight: with Make Note, by dragging, or with Copy all as Markdown.
- Search finds words inside PDFs ("Found in PDF, page 3"), including scanned pages on Apple devices.
- Agents can read PDFs and their highlights.

Non-goals: editing the PDF (forms, signatures, ink, page reordering), free-hand or area highlights on images, replacing the file of an existing PDF item, other document formats (EPUB, DOCX), shared highlights between people.

Anti-goals: never write a highlight into the file; never download a PDF to a phone that didn't ask; never let a highlight point at the wrong text (the file is content-hashed and immutable, so saved positions always match).

## Approaches

- (a) **Chosen:** a PDF is a note document holding the file's hash and a Loro map of highlights. Reuses meta, index, Trash, notebooks and sync; the body stays empty.
- (b) A PDF is only a media file in a note (`![](wm-pdf://hash)`), highlights in that note's `media`. Smaller, but no title or notebook of its own, and two notes embedding one file get separate highlights. The user asked for a library item.
- (c) Write standard PDF annotations. Other apps see them, but the hash changes and sync resends the file. Ruled out by the user.

Text extraction, also a choice:
- (i) **Chosen:** the platform viewer (PDFKit, pdf.js) extracts text and hands it to the core, which stores and indexes it. Good with fonts and Vietnamese; no PDF parser in the core.
- (ii) The core parses PDFs with a Rust crate: weak extraction, a large dependency.

## Design

### Data model in the core and Loro

- **The file** is stored by content hash in a folder of its own, `<data>/pdfs/<hash>.pdf`, not in the media store: an older Waymark handles everything it finds in `images/` and `blobs/` as a picture or recording. It is known by `%PDF-` in its first 1,024 bytes, and the limit is 200 MB ("PDFs can be at most 200 MB"), checked before copying. Adding has two steps: the core copies and hashes the file, then the platform viewer opens the copy, and only if it can does the core create the item.
- **The PDF item** is a note document whose meta has `kind: "pdf"` (missing means a note) and `pdf: { hash, name, pages, bytes }`. `pdf` also says whether a password is needed. `name` is the original file name. `title` starts as the PDF's own title metadata if it has a sensible one, otherwise the file name without `.pdf`. It takes every field from shared rules §3 (notebook, tags, status, pinned, trashed, due and reminder too), except `template` and `locked` (below). `NoteMeta` gains `pdf` (the file's facts, the number of highlights, the reading note), so lists can show a PDF icon and page count.
- **Highlights**: a Loro map `highlights` in the item's document, keyed by highlight id (a short random id). Each entry holds:
  - `page` (1-based);
  - `rects`: a list of `[x, y, w, h]`, one per line of text, normalised to 0–1 with a top-left origin (the same convention as `TextLine`);
  - `color`: `yellow`, `green`, `blue`, `pink` or `purple`; a name this version doesn't know is kept and drawn grey;
  - `text`: the quoted text;
  - `comment`: optional;
  - `created_at`;
  - `note_id`: optional, the note made from the highlight with Make Note.
  Deleting a highlight marks its entry `deleted: true`; everything that shows or counts highlights leaves it out, and Undo takes the mark away. The entry itself stays, so that a comment or colour written on another device meanwhile is there after an Undo. Concurrent edits from two devices merge per field.
- **`updated_at`** also moves for highlight and comment changes (they are a PDF's content). No version history: no body.
- **Page text** goes into a map `pdf_text` of the item's document, one entry `{ text, source }` per page, so that pages read on two devices, or recognised later, merge. `source` is `layer` (the PDF's own text) or `vision` (recognised from a scanned page). It syncs with the item, so a phone can search a PDF it hasn't downloaded. `pdfs_missing_text` lists the pages without text, which feeds a queue like the one for images. A PDF that needs a password has no page text. Each highlight writes the document again: with 2,000 pages of 2,500 characters (a document of 12 MB) that took 27 to 45 ms on a Mac, disk flush included, so the text stays here (the limit was 300 ms).
- **Embedding.** A note embeds a PDF with a line that holds only a PDF link: `[ETS 2026 Test 3, Reading](waymark://pdf/<id>)`. It shows as a card (thumbnail, pages, highlights, Open). Dropping a PDF into a note creates the item in that notebook and inserts the line; into the list or sidebar, the item only. ⇧⌘I accepts PDFs. A file the vault already has opens the item that is there.
- **Links.** The `waymark://` URL scheme starts here (the Shortcuts design adds to it) with `pdf/<id>`, plus the optional `?page=N` and `&h=<hid>`. `h` scrolls to and flashes the highlight; a deleted `h` falls back to `page`; a trashed item shows "This PDF is in Trash" with Restore. The Mac app registers the scheme with the system; in the Tauri app these links work inside Waymark.
- **Quote Markdown**, the same for Make Note, dragging and copying:
  ```
  > Employees who currently park at the Elm Street garage will receive new passes…
  >
  > — [ETS 2026 Test 3, Reading, p. 3](waymark://pdf/7k2m…?page=3&h=h4)
  ```
  The comment, if there is one, follows as a plain paragraph. In Waymark's editors, a blockquote whose last line is a `waymark://pdf` link shows as a quote card: a bar in the highlight's colour, then the quote, then a footer with the PDF title and page. In the Tauri app cards show in Preview; its editor shows the Markdown. Everywhere else it's an ordinary blockquote with a link.
- **Reading note** (decided with the user, 2026-12-24): every PDF can have one companion note, its reading note, kept in the PDF item's meta as `reading_note_id`. It's created on first use in the PDF's notebook, titled "<PDF title> — notes", with a `waymark://pdf/<id>` card on its first line. Opening the PDF shows it beside the pages, split view: Mac, Tauri and iPad side by side (the divider is draggable, ⌃⌘R shows or hides it); iPhone as a sheet pulled up from the bottom. You write in it freely, like any note.
- **Make Note** (⌃⌘N) appends the quote Markdown to the end of the reading note (creating it if needed), scrolls there, and puts the cursor on a new line under the quote so you can write your thought. The highlight's `note_id` is set to the reading note, so the menu reads Open in Notes and the panel shows "↗ in notes". **⌥ Make Note** (⌥⌃⌘N, or holding ⌥ in the menu) makes a separate note instead, as one note per highlight: titled with the first 60 characters of the quote, in the PDF's notebook. If the reading note was trashed, Make Note starts a new one.
- **Later:** page notes, a sticky note pinned anywhere on a page without selecting text.
- **Backlinks** also record `waymark://pdf/<id>` links; the panel shows "N notes link here".

### Mac

- **Opening a PDF** shows a PDFKit `PDFView` (continuous scroll) in place of the editor. Toolbar: title, notebook, size, "on this Mac", page field, zoom, Highlight, Highlights toggle with count.
- **Highlighting.** When text is selected, a small menu appears above it: the 5 colour dots, then Add Comment…, Make Note, Copy Quote with Link, and Look Up. ⌃⌘H uses the last colour. Clicking a highlight opens the same menu with its colour checked, plus Delete. Comments show a ✎ in the margin. Highlights are an overlay, never `PDFAnnotation`s saved to the file.
- **The highlights panel** (⌃⌘P, on the right, 300 pt wide) lists the highlights by page with filter chips (All and one per colour in use). Rows show colour bar, quote, comment, linked note; click scrolls there, double-click edits the comment. **Copy all as Markdown** gives `# <title>`, a `## Page N` per page, each highlight as quote Markdown with `(green)` after the link.
- **Dragging** a highlight (panel or page) onto a note inserts the quote Markdown; other apps get it as text. ⌘F finds in the PDF; opening from a search hit selects the first match.
- **Shortcuts** (checked against §7): ⌃⌘H Highlight, ⌃⌘N Make Note, ⌃⌘P panel, ⇧⌘C Copy Quote with Link. Not ⌥⌘H (macOS Hide Others) nor ⌥⌘1–9 (templates).
- **Library:** a "PDFs" item lists all PDFs; notebook lists show them with a thumbnail and "24 pages · 5 highlights".

### iPhone

- PDFKit full screen; highlights in a sheet. The edit menu gains Highlight (a row of 5 colours), Comment, Make Note. Long-press a highlight: Colour, Comment, Make Note, Copy, Delete. Drag on iPad; Copy Quote with Link on iPhone.
- A PDF not on the phone shows title, pages and highlights (from its document) and "Download (6.8 MB)".

### Tauri (Windows/Linux)

- pdf.js (Apache-2.0) bundled with its worker, nothing from the network; canvas plus text layer, highlights as overlay divs. Menu, panel, Make Note, copy and drag as on the Mac, without Look Up. Scripts, forms and links of the PDF aren't loaded.
- The version is `pdfjs-dist` 6.5.438, pinned; 5.x has a hole through which a malicious PDF runs JavaScript (GHSA-hq66-cqwq-w95j). Waymark follows the newest release, and also passes the options that keep a PDF from bringing code (`useWasm: false`, `enableXfa: false`), whatever the content security policy forbids.
- It adds 3.7 MB to the app (the minified legacy build): 1.9 MB of code, of which 1.3 MB is the worker; 1.2 MB of character maps; 0.2 MB of standard fonts; 0.5 MB of picture decoders that work without WebAssembly. Its Liberation Sans is under the GPL and left out: where a system has neither Helvetica nor Arial, a PDF that doesn't embed them shows in the system's sans-serif.
- It extracts the text layer for PDFs without page text; scanned pages wait for an Apple device.

### Search

- New FTS5 table `pdf_text(text)` (same tokenizer) and a table `pdf_pages(id, page, mark, fts)` that says which page a row is. Each search word may be on another page. Hits get `found_in = Pdf { page }`: "Found in PDF, page N" with the matching sentence. Highlight quotes and comments are rows of their page (`mark`), so changing one doesn't index the pages again.
- A page with under 20 characters of text layer is read with Vision on Mac and iPhone: rendered at 2×, recognised, stored with `source: vision`. Only on a device that has the file; the queue never downloads PDFs.
- New search qualifier `kind:pdf`. Pages are capped at 2,000 per PDF for indexing.

### Agents (MCP tools)

- `read_pdf(id, pages)`: `pages` is a range like `"1-5"` or `"3"`, at most 30 pages per call. It returns each page's text under `## Page N`, then the highlights on those pages (colour, quote, comment, highlight id) and the link format. If no text has been extracted yet, it says so.
- `list_highlights(id?, color?, limit)`: the highlights of one PDF, or the newest highlights across all PDFs, each with its PDF title, page and link.
- `search_notes` lists PDF items with `[pdf]` and the page of the match, and `read_note` on a PDF item returns its metadata and says to use `read_pdf`.
- No tool creates, changes or deletes highlights, except Break Down (break-down design), which creates highlights in the violet `ai` colour as one undoable agent edit. Title, notebook, tags and status change through existing tools as agent edits (§5); agents may create notes quoting a PDF.
- Visibility per §4, enforced in `tools.rs`.

### Export folder

- Each PDF item is written as `<notebook path>/<title>.pdf` (a copy of the file) plus `<title>.highlights.md` when it has at least one highlight. The `.md` has frontmatter (`title`, `pdf`, `source: waymark://pdf/<id>`, `tags`) and the Copy all as Markdown text. The manifest tracks both. A file that isn't on this device isn't downloaded for it: only the `.md` is written ("1 PDF not downloaded").
- Personal and Trash follow §4: they are not exported. One-off export of a PDF item gives the `.highlights.md` file only.

### Locked notes and Personal

- PDF items can't be locked (Lock hidden): sealing a 200 MB file and its page text is a lot for a rare need. A locked note may link a PDF; the card shows the title only.
- PDF items can live in Personal and follow its rules. The file is plain on disk, like other Personal media. The reading note doesn't move with its PDF; the app says so. A Personal PDF never writes into a note outside Personal: it gets a new reading note there.

### Sync

- The item's document syncs like a note. The file syncs sealed as `files/<HMAC>.bin`, on demand or kept (below). The path is new, so older versions never see it, and the sync server has to be updated first: until then notes and highlights sync and the files don't. The 512 MB server limit covers it. Opening a PDF downloads it, showing its size and Cancel, without a percentage.
- **Settings › Sync › "Keep PDFs downloaded on this device"** (per device; on by default on Mac and Tauri, off on iPhone). Off: an opened PDF stays until unused for 30 days, then is removed locally only, and only after this device has read it back whole from the sync storage. Plus "Remove downloaded PDFs (1.2 GB)", by the same rule; it says how many stayed.
- The workspace document's map `pdfs` (item id → hash) says which files are in use (Trash included). One no item uses is deleted after 30 days, here and in the sync storage; there only once every device in use has been heard of in the last 3 days. The adding device uploads at once; highlights sync without the file.
- A file damaged in the sync storage is put right by a device that has a whole copy, within a few hours. A damaged one on a device is replaced from the storage when it is opened.

## Left to the builder

- Converting PDFKit selections and pdf.js text-layer ranges into line rects, and drawing the overlay so it stays sharp when zoomed.
- The thumbnail cache (first page, rendered on the device that has the file, stored locally and never synced).
- PDF items in the Journal "N notes edited" count: counted as edited when highlights change.

## Calls made by Claude (not by the user)

- PDF item = note document with `kind: "pdf"`, empty body; not a new document type.
- Viewers extract text; the core stores and indexes it per page. No PDF parser in the core.
- Files in `pdfs/` and `files/`, apart from pictures and recordings, because of older versions.
- Dragging gives plain text: the quote Markdown.
- Colours stored as names; one normalised top-left rect per line, like `TextLine`.
- Highlights move `updated_at`; PDF items aren't in version history.
- Quote format (blockquote, `— [Title, p. N](link)`, then comment), shown as a quote card.
- Make Note appends to the PDF's reading note (one companion note per PDF, shown beside the pages); ⌥ Make Note makes a separate note. Remembers `note_id`. (The reading note was the user's choice; the details are Claude's.)
- Embed = a line holding only a `waymark://pdf/<id>` link.
- "PDFs" Library item; shortcuts ⌃⌘H, ⌃⌘N, ⌃⌘P, ⇧⌘C.
- Keep PDFs downloaded: on for Mac/Tauri, off for iPhone; 30-day local cleanup when off.
- PDFs can't be locked; can be in Personal.
- Scanned page = under 20 characters; 2,000 pages indexed max; `read_pdf` 30 pages per call.
- `.highlights.md` only when there are highlights; one-off export gives the `.md` only.
- Tauri doesn't recognise scanned pages.
