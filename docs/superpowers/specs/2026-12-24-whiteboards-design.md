# Whiteboards: design

Status: approved 2026-12-25 (Claude's calls under delegation, 2026-12-24)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: board MacWhiteboard in the Waymark mockup canvas (states Canvas, Mind map, Card expanded).
Corrected 2026-12-26 with `docs/superpowers/plans/2026-12-26-whiteboards-plan.md`, whose rulings give the reasons.

**Built in two parts.** First: boards with note cards, text, stickies, shapes, sections and arrows, editing on the board, undo, search, "On whiteboards", `.canvas` in the export folder, `read_whiteboard`; Mac and Tauri. Second (marked "second part" below): mind maps, minimap, thumbnails, breadcrumbs, pictures and drawings, PNG and PDF, agents that write, `board:"Name"`, elbow arrows and fixed sides.

## Why

Heptabase is built around whiteboards: notes laid out as cards on an infinite canvas, joined by arrows and grouped into sections, so you can see how ideas fit together. The user wants this for planning (the Waymark roadmap, client work) and study (an ETS listening map). Today Waymark shows one note at a time.

## Goals

- A whiteboard is its own item: title, notebook, sync, Trash, search.
- A note card is the note itself, not a copy. One note can sit on many boards; editing a card edits the note.
- Objects: note cards, text, sticky cards, shapes (rectangle, ellipse, diamond), images, drawings, whiteboard cards (nested boards), sections, connections.
- Mind maps: Tab adds a child, Return a sibling, the layout tidies itself.
- Pan, pinch-zoom from 2% to 400%, marquee select and a minimap on Mac, iPhone and Tauri.
- Boards leave Waymark as JSON Canvas (`.canvas`, the open format Obsidian reads), PNG and PDF.
- Agents can create, read and add to boards, marked and undoable.

Non-goals: freehand drawing straight on the canvas (a drawing object from the handwriting design covers sketches), live cursors of other devices, importing `.canvas` files (with the Obsidian importer later), board templates, locking a whole board, comments.

Anti-goals: removing a card must never delete or trash its note. A board must never show a locked note's text, or a hidden note to an agent or in the export folder. Two devices editing one board must never lose an object or a note's text.

## Approaches

The data model, card rules and export are the same in all three; they differ in how the canvas is drawn.

- (a) **Chosen: a native canvas per toolkit, shared logic in the core.** Mac and iPhone share the drawing in WaymarkKit: Core Animation layers in a scroll view (`NSScrollView`, `UIScrollView`), not a SwiftUI `Canvas`, which lays out all text again at each step of a pan. Tauri draws its own in SolidJS: HTML cards and one SVG layer for connections inside one transformed container. What must agree everywhere lives in the Rust core: the board document, mind-map layout, the JSON Canvas writer, placement helpers. Two canvases to build, but cards edit with the editor each app already has, and gestures feel native.
- (b) One web canvas everywhere, inside a `WKWebView` on Apple. One canvas, but an expanded card would need a second, web editor on Apple (losing the styled editor, Vim, Live Text), and pinch and scroll in a web view feel worse on iPhone. Rejected.
- (c) A library. tldraw needs a paid licence key. Excalidraw draws its own shapes, can't hold live editable notes, and is React (our Tauri app is SolidJS). React Flow and the like are React-only graph editors that still need everything a card is. Rejected.

## Design

### Data model in the core and Loro

- New item type **whiteboard**: a note document with an empty body and `meta.kind = "board"`, stored in `notes/` and synced as `note:<id>`, as a PDF item is. A key of its own (`board:<id>`) would be skipped by an older Waymark whose snapshots still claim to cover it, and the board would never reach a new device.
- Title, notebook, tags, status, Trash and agent edits are the note's own. `updated_at` moves when a person or agent adds, removes, moves or edits an object, or renames the board.
- `objects` map: object id → a map with `kind`, `at` (`[x, y]`, one value), `size` (`[w, h]`, one value), `z` (a whole number, ties by id), optional `color` (six named colours) and `gone` (deleted). Which section an object is in is worked out from where its centre lies, never stored. By kind:
  - `card`: `note_id`, of a note, a PDF or another board. 240×140 unless the user resized it.
  - `text`, `sticky`: `text` as a Loro text, so concurrent typing merges. `shape`: `shape` (rect, ellipse, diamond) and optional `text`.
  - Second part: `image`: `hash` in the media store, `alt`. `drawing`: the handwriting design's entry (`data`, `png`, `width`, `height`, `base`…), same blobs and conflict rule.
  - `section`: its title in `text`; drawn under everything; a section can lie in a larger one.
  - `arrow`: `from`, `to`, its label in `text`, a head at either end. No place of its own. Second part: `from_side`/`to_side`, `route` (straight, elbow).
  - Second part: mind-map fields on card, text and sticky objects: `mm_parent`, `mm_order` (fractional index among siblings), `mm_folded`, and on the root `mm_grow` (right, left, both).
- **Coordinates are absolute, also inside sections.** Moving a section writes its children's x/y in one commit. Relative coordinates would leave a child nowhere if another device deleted its section; JSON Canvas is absolute too.
- An object belongs to the smallest section that contains its centre. ⌫ on a section removes only the frame; "Delete Section and Contents" is in its menu.
- Deleting marks an object and its arrows with `gone`. An arrow whose end is gone is kept and not drawn, so it is back when Undo brings the card back.
- The media clean-up (`images.rs`, which today scans note bodies) also counts images and drawings on boards, from the first part on.

### Cards and notes

- A card shows the note's title, the start of its body styled as the editor shows it (headings, checkboxes; in the second part the first image as a thumbnail), and its notebook and edited date. Long notes fade out.
- Double-click, or ⌘↩ on a selected card, **expands it in place**: at least 520 wide, up to 70% of the window tall, above everything, holding the app's real editor, mounted a second time (a second `Browser` on the Mac, a second `EditorPane` in Tauri). Header: title, ↗ Open (a tab, ⌘O), ⤡ Card (Esc or a click outside). Under the text: "On whiteboards · N" and "Linked from N notes".
- The note's backlinks section (Mac: bottom of the editor; Tauri: info panel) gains **On whiteboards**: each board holding the note; clicking opens the board zoomed to that card.
- Removing a card removes only the object. A trashed note shows as a grey "In Trash" card with Restore; a purged note leaves a "Deleted note" card the user removes, so its connections stay visible until then.
- **Add notes** opens a note search picker (multi-select); notes land in a grid to the right of what's in view. On the Mac notes can also be dragged from the note list or another window. A note already on the board is selected and shown instead of added twice.
- "Convert to Note" on a text or sticky makes a note in the board's notebook and puts its card in the same place.

### Mind maps (second part)

- With a card or text selected: Tab adds a child text node and starts editing it, Return adds a sibling, ⇧Tab moves up a level, Esc stops. Tab on a free object makes it the root of a new map.
- The core computes a tidy tree (`mindmap_layout`) from the tree and the root's position; members' stored x/y are ignored, so nodes added on two devices never overlap. Lines are drawn curved and are not connection objects. Grow right (default), left or both. Dropping a node on another makes it a child. A node with children can fold and shows "+N".
- "Turn into Objects" on the root, or on a node for its branch, writes the computed positions, adds an elbow connection per line, clears the mind-map fields and detaches the branch. Undo puts it back.

### Mac

- Library item **Whiteboards** (all boards; thumbnails and "Recent whiteboards" in the second part); a notebook lists its boards among its notes. New Whiteboard: ⌃⌘B, the File menu and the sidebar + menu.
- Toolbar: notebook chip, object count, Add notes; in the second part a breadcrumb for nested boards and Export…. ⌘-click a whiteboard card opens it in a tab. Left: the tool palette. Bottom-left: zoom (−, %, +, Fit). Bottom-right, second part: the minimap; click or drag it to move the view.
- Keys while the canvas has focus and nothing is being edited: V select, H hand (or hold Space), N note card, T text, S sticky, R shape (again: ellipse, diamond), C connection, F section, I image, W whiteboard card. ⌘= / ⌘− zoom, ⇧1 fit, ⇧0 100% (⌘0 stays Journal), ⌘A, ⌘D duplicate, ⌘G new section around the selection, ⌫ delete, arrows nudge, ⌥ with an arrow goes to the nearest object, Tab leaves the canvas. I and the mind map's keys come with the second part. Checked against shared rules §7: no clashes.
- A selection gets a floating bar: Expand, Open, Connect, Mind map, colour, More (Bring to Front, Send to Back, Copy Link, Convert to Note).
- Drawing: one layer per object in view, card text drawn once with Core Text off the main thread and kept; only what is being edited (an expanded card, a text being typed) is a real view over the canvas. Below 40% cards show only titles, below 12% they are blocks. The scroll view brings trackpad scroll and pinch. Target: smooth with 500 cards and 1,000 arrows on an M1, at most 4 ms of main-thread work for a step of panning.

### iPhone

The same WaymarkKit layers, full screen, from a Library row and notebooks. One finger pans, two pinch, long-press then drag selects. Tools in a bottom bar (Select, Card, Text, Sticky, Shape, Connect, More). Tap selects a card; tap again opens it as a sheet with the editor. Buttons above the keyboard give Child and Sibling for mind maps. Target: 500 objects on an iPhone 13.

### Tauri

Whiteboards in the sidebar, with the same toolbar, tools, keys (Ctrl for ⌘), minimap and floating bar. Cards are HTML in one CSS-transformed container; connections and the minimap are SVG. An expanded card mounts the editor pane. Trackpad pinch arrives as Ctrl+wheel in WebView2; whether it reaches the page in WebKitGTK is unknown, so Ctrl+wheel and the buttons always zoom.

### Agents and MCP tools

- Second part: `create_whiteboard(title, notebook?, note_ids?)`: a new board, optionally with those notes as cards.
- Second part: `add_to_whiteboard(board, items)`: notes, text, stickies, sections and connections; each may give `x`/`y`, `near` (an object id) or nothing (placed right of existing content). Connections may refer to items in the same call. Returns the new ids.
- `read_whiteboard(id)`: text, like the other tools, with objects grouped by section, note cards by id and title, connections as "From → To: label"; mind maps as nested lists in the second part.
- These are agent edits (§5): the board is marked and listed under "Edited by agents"; Show changes lists objects added, moved and removed; Undo removes what the agent added and moves back what it moved, unless the user has changed that object since ("You've changed these since; undo them by hand."). Undoing `create_whiteboard` trashes the board.
- §4 in `tools.rs`: cards of locked, trashed and deleted notes are left out of `read_whiteboard` with their connections; Personal cards and Personal boards follow "Let agents see Personal notes"; trashed boards can't be read.

### Search

- Boards match by title and by the text of their text objects, stickies, shapes, section titles and connection labels, shown with ▦. A card doesn't add its note's text to the board.
- `kind:whiteboard` shows only boards, as `kind:pdf` shows PDFs; in the second part `board:"Name"` shows the notes on a board.
- A board has a row in `notes` and `notes_fts` like any item, a column `notes.board`, and the table `cards(board, note)` for On whiteboards, rebuilt from the documents.

### Export folder and the Export menu

- The export folder writes `<notebook path>/<title>.canvas`, JSON Canvas 1.0: note cards as `file` nodes pointing to their exported `.md`; whiteboard cards to the other `.canvas`; text, stickies (with colour) and shapes as `text` nodes; sections as `group` nodes; connections as `edges` with arrows and labels. In the second part, images and drawings (their PNG) go to `_images/`, and mind maps are written laid out, their lines as edges. The export manifest accepts `.canvas`. A card is written only if the same export wrote its item.
- Second part: Export… (⇧⌘E) on a board: PNG (1×, 2×) or PDF, of the board or the selection. Apple draws the same layers into an image or a PDF context. Tauri prints the board's HTML as one PDF page through the export design's print path, and draws the PNG from the same HTML in an offscreen canvas.

### Locked and Personal notes

- A locked note's card shows only its title (from the plain `locked_notes` record) and a lock: "Locked note · unlock to see it on the board". Expanding it asks for Touch ID / Face ID / the password, and it locks again under the locked-notes rules. The card itself never shows the text, also while the note is unlocked, as lists don't. The text never reaches the board's search text, thumbnail or PNG/PDF.
- Personal doesn't open or close in the app: it is hidden from agents and the export folder (shared rules §4). So a Personal note's card shows as any other, and a board in a Personal notebook is Personal by the same rule.
- The export folder skips Personal boards, and leaves cards whose note it didn't write (and their connections) out of other boards.

### Sync

Boards sync through the server and folder sync as notes do. Each object is its own map: moves of different objects merge; the same object moved on two devices keeps one of the two moves, the same on both; a delete beats a concurrent move, but not words typed meanwhile; Undo leaves what another device has changed since. A drag writes once, at release. Mind-map additions from both devices appear, laid out by the core. A board never holds note text, so a card can't fork a note.

## Left to the builder

- Hit-testing and culling (a plain scan of visible objects first; a grid index if 1,000 objects get slow).
- Snapping and alignment guides while dragging.
- Thumbnail caching (second part).
- How Tauri rasterises the PNG (fonts and images in the offscreen canvas).
- The iPhone sheet layout.

## Calls made by Claude (not by the user)

- A board is a note document under `note:<id>`; `z` is a whole number, as there is only "to front" and "to back".
- Absolute coordinates inside sections; membership worked out from the place; ⌫ removes only the frame.
- A `drawing` object kind, taking over the handwriting design's entry shape.
- Mind-map layout in the core, members' x/y ignored; grow right/left/both; folding with "+N".
- Expanded card at least 520 wide, up to 70% tall; ⌘↩ or double-click; Esc collapses; ⌘O opens a tab.
- Trashed notes as "In Trash" cards; purged notes leave a "Deleted note" card.
- Cards of locked, Personal and trashed notes left out of `read_whiteboard` and the export, without a hint.
- Keys: ⌃⌘B new whiteboard; tool letters V H N T S R C F I W; ⇧1 fit and ⇧0 100% because ⌘0 is Journal; ⌘G section; ⌘D duplicate.
- `kind:whiteboard` and `board:"Name"`; a card's note text isn't part of the board's search text.
- Shapes export as JSON Canvas text nodes; mind maps export laid out.
- Tauri PNG/PDF through HTML, so no new Rust renderer dependency.
- Targets: 500 cards and 1,000 arrows on an M1, 500 objects on an iPhone 13.
- Non-goals: freehand drawing on the canvas, live cursors, `.canvas` import, locking a board.
