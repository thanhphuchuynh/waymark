# Handwriting and drawing: design

Status: draft (Claude's calls under delegation, 2026-12-24; awaiting the user's review)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockups: board "MacHandwriting" in the Waymark mockup canvas (states: iPad drawing, iPhone, Search).

## Why

Heptabase and Apple Notes both let you write by hand and sketch inside a note. The user studies for ETS tests and does client work; quick handwritten notes, arrows and diagrams on an iPad are faster than typing, and Apple Notes users expect them. To replace Apple Notes, Waymark needs drawings that live in notes, sync, and can be found by search.

## Goals

- A drawing is a block in a note, drawn with Apple Pencil (or a finger) on iPad and iPhone.
- The Mac shows drawings and allows light edits; the Tauri app shows them.
- Handwriting inside drawings is searchable ("Found in drawing") and readable by agents.
- Drawings sync, export and lock like images.

Non-goals: a freeform infinite canvas (that's the whiteboards design), shape recognition, handwriting-to-text conversion in place, drawing on top of images or PDFs, pressure-sensitive drawing on the Mac.

Anti-goals: an edit to a drawing on one device must never silently erase strokes made on another; a drawing must never leave a note unreadable in the Tauri app, the export folder or Obsidian (they always get a PNG).

## Approaches

- (a) **Chosen:** a drawing block. A Markdown line `![drawing](waymark://drawing/<id>)` in the body; the PencilKit data and a PNG render in the media store; the note's Loro document maps the id to the current files. Reuses the image pipeline (blocks, sync, export, text recognition).
- (b) A whole note as a drawing (a "drawing note" kind). Simpler editor work, but you can't mix text and sketches, and it adds a note kind every surface has to learn.
- (c) Store strokes as SVG in the body. Portable, but huge bodies, no PencilKit fidelity, and every keystroke-level CRDT merge would churn through stroke text.

## Design

### Data model (core and Loro)

- **The link.** `![drawing](waymark://drawing/<id>)` on its own line. The alt text is the drawing's name ("drawing" by default; renaming it edits the alt text). `<id>` is a random 26-character id, like note ids. Images use `wm-img://<hash>` because an image never changes; a drawing changes, so the body links to a stable id and the bytes live elsewhere. That way a stroke never rewrites the body or makes a version.
- **The `drawings` map.** Each note's Loro document gets a `drawings` map: id → `{ data, png, width, height, edited_at, edited_by }`. `data` is the content hash of the PKDrawing bytes (`PKDrawing.dataRepresentation()`), `png` the hash of its render, `width`/`height` the canvas size in points, `edited_by` the device id. A saved drawing edit is a person editing the note, so it moves `updated_at` (§3's list gains "drawings"), but it isn't a version.
- **Media store.** Both files go into the existing content-addressed store (`<data>/images`). The PNG is a normal image (sniffed, 20 MB limit). The PKDrawing data has no magic bytes, so it isn't accepted through `add_media` (you can't paste one as an image); a new `add_drawing(data, png)` stores it as `<hash>.pkdrawing` and the PNG beside it, and returns both hashes. The kind is known from the `drawings` map, never sniffed.
- **Size limit.** PKDrawing data at most **10 MB** per drawing (a dense full-page iPad sketch is around 1–3 MB). The PNG is rendered at 2× scale, at most 2048 px wide; the canvas is at most 768 pt wide and 3072 pt tall. Over the limit, the editor stops taking strokes and says "This drawing is full. Start a new one below."
- **Saving.** The editor saves when drawing stops for 2 seconds, when you tap Done, or when the note closes: new blobs, then one write to the `drawings` entry. Old blobs become unreferenced and the existing 30-day collection removes them; `collect_images` learns to count the hashes in `drawings` maps (the index keeps them per note, next to the body).
- **Copy and paste.** Copying a drawing line into another note copies its entry under a new id (same blob hashes, so no bytes are duplicated). A `waymark://drawing/<id>` with no entry in the note renders as "Drawing not found".
- **Conflicts.** Loro merges the `drawings` map entry last-writer-wins, which would drop strokes. So each entry also stores `base` (the `data` hash it was edited from). When a device merges a remote entry whose `base` isn't its own current `data`, and it has a local edit of the same drawing that wasn't sent yet, it keeps both: the remote version stays in place, and its own version is inserted as a new drawing block right below, named "drawing (copy from iPad)". Strokes are never lost; the user deletes the copy they don't want.
- **Version history** stays body-only (§3): history shows the drawing line coming and going, and restoring an old body brings back the line, which shows the drawing's current content (or "Drawing not found" if its entry was removed). Drawing versions are left for later.
- **Whiteboards.** A drawing can also be an object on a whiteboard. It uses the same entry shape, the same blobs, limit and recognition, stored in the whiteboard's document; the whiteboards design owns that part.

### iPhone and iPad

- **Universal app.** WaymarkPhone becomes universal (`TARGETED_DEVICE_FAMILY` 1,2). On iPhone, and on iPad in compact width (Slide Over, narrow Split View), it keeps today's `NavigationStack`. On iPad in regular width it uses a three-column `NavigationSplitView` (Library, note list, note), modelled on the Mac's `RootView`. The iPhone app has no split view today; this is new for iPad, and it shares the list and note views.
- **Viewing.** A drawing renders inline like an image block, from the PKDrawing, so ink follows Light/Dark. Tapping it once selects it (context menu: Edit Drawing, Rename, Copy, Share as PNG, Delete); tapping it again, or touching it with Apple Pencil, starts editing.
- **Editing.** A `PKCanvasView` takes the block's place in the note, at column width, with a dashed outline, a handle to make it taller, and the system `PKToolPicker` (pen, marker, pencil, eraser, lasso, ruler, colours). The navigation bar shows Undo, Redo and Done. Built on the overlay pattern the editor already uses for images (`PhoneImageOverlay`).
- **Pencil and finger.** On iPad, Apple Pencil draws and a finger scrolls the note (`drawingPolicy = .pencilOnly`). Settings › Editor › "Draw with finger" (per device, off) lets a finger draw too. On iPhone, which has no Pencil, a finger always draws while editing and two fingers scroll.
- **Insert.** A pen button (✎) in the keyboard toolbar (`FormattingBar`), next to Photo and Record. It inserts a new drawing on its own line after the caret and starts editing it. On iPad the note's navigation bar has the same button.
- **Scribble.** Writing with Pencil on the text still turns into typed text (UITextView's Scribble). Inside a drawing block being edited, Pencil draws; the editor turns Scribble off only over that block's frame.

### Mac

- macOS has PencilKit's model (`PKDrawing`, `PKStroke`, `PKInk`, `PKStrokePath`; macOS 11+, checked in the macOS 26.5 SDK) but not `PKCanvasView` or `PKToolPicker`, which are iOS-only.
- **Viewing:** the styled editor renders a drawing block from `PKDrawing.image(from:scale:)`, adapting to Light/Dark; an "Edit Drawing" button shows on hover.
- **Light edits (chosen):** a small Waymark canvas view (AppKit) that turns mouse, trackpad or tablet drags into `PKStroke`s appended to the `PKDrawing`. Tools: pen, marker, stroke eraser, four colours, Undo (⌘Z), Done (Esc or Return). No pressure, pencil texture, lasso or ruler: those stay on iPad. This edits the real PKDrawing, so iPad sees the same strokes.
- **Insert Drawing ⌥⌘P** (Edit › Insert › Drawing). ⌥⌘P is free in §7 and in `Commands.swift` (⇧⌘P is Pin). §7 gains "⌥⌘P insert drawing".

### Tauri (Windows/Linux)

- Shows the PNG, through a core call that resolves `waymark://drawing/<id>` to the entry's PNG; the renderer's allow-list gains the scheme next to `wm-img`.
- Under the drawing, a muted label: "Edit on iPhone, iPad or Mac". The block can be moved or deleted as a line, never edited.

### Search

- The PNG goes through the existing text-in-images queue (`MediaTextQueue`) on Mac, iPhone and iPad: `missing_media_text` also lists each drawing's current PNG, and `TextRecognizer` (Vision, `.accurate`, which reads handwriting) stores the lines in the note's `media` map under the PNG hash, as for images. A new PNG (after an edit) is recognised again; text for old hashes is ignored by the index, as for removed images.
- The index gets a `drawing_text` column; `FoundIn` gets `Drawing`. Results whose match is only in a drawing show "Found in drawing" with the matched line as the snippet. Opening the result scrolls to the drawing and boxes the matched line (the recognised lines already carry boxes).
- Spotlight and Shortcuts treat drawing text like image text (§4).
- Vision's handwriting support depends on the language; English is the case to test. Vietnamese handwriting is read only where Vision supports it on the device.

### Agents and MCP

- `read_note` shows each drawing as a section "Text in drawing" (or "Text in <name>"), in body order, using the same code as "Text in image". A drawing with no text yet shows "Drawing (no text recognised yet)".
- Agents can't draw: no tool writes the `drawings` map. An agent can move or delete a drawing line as a normal, undoable agent edit; Undo puts the line back and the entry is still there (entries are only removed 30 days after no body references them, with the blobs).
- Search tools return the `found_in: "drawing"` label.

### Export

- Automatic export folder and one-off Markdown export: the PNG is copied to `_images/<png hash>.png` and the link rewritten to it, exactly as images. The PKDrawing data is not exported.
- PDF/HTML export embeds the PNG, rendered on a white background.
- The PNG is drawn with Light ink on a transparent background; apps that show it on a dark page (Tauri in Dark) put it on a light card.

### Locked and Personal notes

- **Locked:** the `drawings` map is inside the note's Loro document, so it is sealed with it. The PKDrawing and PNG blobs follow the locked-media rule: sealed with the lock key on disk, uploaded as blobs named by `HMAC(lock_key, hash)`. Drawings in a locked note can be seen and edited only while it is unlocked; recognition runs only while unlocked and the text is sealed with the note. `locked_notes[id]` lists the blob ids as for images.
- **Personal:** as normal notes inside the app; not in the export folder; not for agents unless Settings › Agents allows it (§4).

### Sync

- The `drawings` map syncs with the note. Blobs sync like media: uploaded once by hash, write-once on the server, fetched when a device needs them. A device that has the entry but not the blobs yet shows a grey placeholder with "Downloading drawing…".

## Left to the builder

- How the iPad canvas grows and how the note scrolls while drawing near the bottom edge.
- The exact Mac canvas code (stroke smoothing, eraser hit test).
- Detecting "a local unsent edit of the same drawing" for the conflict copy.
- Prompting about the recognised-language mix (English and Vietnamese) in Vision.
- How the PNG render handles a drawing with no strokes (an empty drawing is allowed and saves a small PNG).

## Calls made by Claude (not by the user)

- The body links a stable id; a `drawings` map in the note's Loro document points at content-hashed blobs.
- Size limit 10 MB of PKDrawing data; PNG at 2×, at most 2048 px wide; canvas at most 768 × 3072 pt.
- Save after 2 seconds idle, on Done, on close.
- A drawing edit moves `updated_at` but isn't a version.
- Concurrent edits of one drawing keep both, as a copy below.
- iPad regular width gets a three-column split view; compact width keeps the stack.
- iPhone: a finger always draws while editing; iPad: Pencil only unless "Draw with finger" is on (per device, Settings › Editor).
- Mac: a small own canvas building `PKStroke`s (pen, marker, eraser, four colours), since `PKCanvasView` isn't on macOS.
- ⌥⌘P Insert Drawing.
- PNG in Light ink on transparent; on dark pages shown on a light card.
- Search: a separate `drawing_text` column and "Found in drawing" label; the match is boxed in the drawing.
- Export copies the PNG only.
