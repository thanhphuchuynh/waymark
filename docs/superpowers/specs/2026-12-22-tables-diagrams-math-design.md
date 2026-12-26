# Tables, Mermaid diagrams and math: design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup canvas, board MacTables, approved 2026-12-22.

## Intent and why

Developers write tables (benchmarks, comparisons), diagrams (flows, sequences) and the odd formula in their notes. Today the Mac styled editor shows table pipes, Mermaid and math as plain text, and the Tauri preview shows tables only. People coming from Inkdrop and Obsidian expect all three to render, offline.

## Goals

1. **Tables (GFM):** shown as a grid in the Mac editor when the cursor is outside the table, as aligned source when inside; rendered in the Tauri preview.
2. **Editing tables:** Tab / ⇧Tab move between cells, ↩ at the end of a row adds a row, columns are lined up (padded) when the cursor leaves the table; a Table menu (right-click and Format › Table): add row above/below, add column left/right, align column left/center/right, delete row/column, Line Up Columns (⌥⌘L); Format › Insert Table (⌥⌘T) inserts a 3×2 table.
3. **Mermaid:** a ```` ```mermaid ```` block renders as a diagram under its fence line, with "Show source" to edit it; errors show under the code.
4. **Math:** `$…$` inline and `$$…$$` blocks render with KaTeX; the `$` marks fade like `**`.
5. All offline: Mermaid and KaTeX are bundled; nothing loads from the network.

## Non-goals

- Spreadsheet features (formulas, sorting, merged cells), CSV import.
- PlantUML, Graphviz, other diagram languages (shown as code).
- Editing diagrams visually.

## Anti-goals

- The file stays plain Markdown. Rendering never changes the text except the explicit edits above (line up, add/delete row or column), each one undoable with ⌘Z.
- Typing must stay fast: no diagram or math rendering on the typing path; renders are cached by source text.

## Constraints

- Mac: TextKit 2 styled editor (Mac Plan 3) and its scanner (`MarkdownStyle.swift`), macOS 15+. Tauri: CodeMirror 6 source + a separate Preview rendered with `marked` (GFM on) and sanitized with DOMPurify (no `<style>`, `<button>`, `<form>`, nothing executable, because the web view can call Tauri commands); dark theme only.
- Mac editor today restyles only on text changes, per paragraph (line); nothing reacts to the cursor, and nothing hides or collapses lines. Plan 3 images are drawn below their paragraph by `MarkdownFragment`, with space reserved through paragraph spacing; their source stays visible.
- Exports and sync are untouched: they carry the Markdown text.

## Approaches (Mac tables)

1. **Grid when outside, aligned source when inside (picked).** The table is drawn as a grid by a custom text layout fragment over the table's lines while the cursor is elsewhere; inside, it's monospace source with its own padding. Cost: two drawings of one table, a jump in height when entering.
2. **Always source, styled.** Faded pipes, monospace, aligned. Cheap, but doesn't look like a table.
3. **A cell editor overlay** (Notion-style). Most polished, but a second editor with its own undo and IME handling. Rejected for now.

Mermaid and math (both apps): render in a web context (a hidden, offline `WKWebView` on the Mac; the existing web view in Tauri) to SVG, cache by source hash, draw as an image under the block (Mac: like inline images from Plan 3). Picked over native renderers, which don't exist for Mermaid.

## Design

### Tables

- Recognised as GFM tables: a header row, a delimiter row (`:---`, `---:`, `:---:`), body rows; an escaped `\|` doesn't split cells; a pipe without a backslash does, also inside a code span, as in GFM and `marked`. Leading/trailing pipes optional on input; written with them.
- Grid (Mac, cursor outside): header bold on a tinted row, cell borders, column alignment from the delimiter row, inline styles (bold, code, links) inside cells, wraps long cells. Clicking a cell puts the cursor in that cell's text in source mode.
- Source (cursor inside): monospace, current row tinted.
- **Line up** (on leaving the table, or ⌥⌘L): pads cells with spaces to the widest cell per column (by display width, so CJK and emoji count as 2), rewrites the delimiter row to match. One undo step. Skipped if the table has over 200 rows (stays as typed).
- Tab in a table: next cell (adds a row at the end of the last row); ⇧Tab previous cell; outside tables Tab keeps its current meaning. ↩ in the last cell of a row: new row below with empty cells.
- **Line up only tables you edited:** on leaving a table, it's lined up only if you changed it since the cursor entered (agent-written, synced or pasted tables are never rewritten by moving through them). ⌥⌘L lines up on demand. Never in read-only views (the help window).
- Tab order on the Mac: inside a table → cell navigation; else list indent as today; else today's behaviour.
- Tauri: Preview renders tables (already, via `marked`) with new CSS for the tinted header and alignment. In the CodeMirror source, Tab / ⇧Tab / ↩ inside a table do cell navigation and new rows (in Vim mode, only in insert mode); outside tables Tab stays as it is today. Insert Table, add/delete row or column, align column and Line Up Columns are ⌘K palette commands. No grid in the source editor.

### Mermaid

- Fence info `mermaid` (case-insensitive). Mac: the fence line shows "mermaid · Show source"; the diagram (SVG → image) is drawn below; the code lines are collapsed (drawn at zero height; the text stays in place) while the selection is outside the block. "Show source" just moves the cursor into the block; there is no separate sticky state. Cursor inside: source shown, diagram stays below and re-renders 600 ms after typing stops.
- Find, spell check and Writing Tools still see the hidden text; when Find selects text inside a collapsed block or a grid, the selection is inside it, so it switches to source as any cursor move does.
- Tauri: Preview only (a `marked` extension). The diagram is rendered by Mermaid (`securityLevel: 'strict'`) to SVG outside the sanitizer and inserted as `<img src="data:image/svg+xml;…">`, which the CSP already allows and which can't run anything. Cost: diagram text can't be selected and links in diagrams don't work. Renders are cached by source so the per-keystroke Preview refresh shows the cached image at once.
- Errors: Mermaid's message in red text under the source, source shown.
- Theme follows the app's appearance (Mac light/dark; Tauri dark). Diagrams wider than the text column scale down to fit.

### Math

- Inline `$…$`: both `$` sit at the edge of a word, so prices and shell names stay text (`$5 and $10`, `$HOME/$USER`, `?$filter=x&$top=5`, `50$/tháng, 60$/năm`); not in code. The same rule in every app: `(?<![\\$\p{L}\p{M}\p{N}])\$(?=[^\s$])((?:\\.|[^\\$\n])+?)(?<!\s)\$(?![\p{L}\p{M}\p{N}${(]|_[\p{L}\p{N}_])`. In words: the opening `$` doesn't come straight after a backslash, `$`, letter or digit and has no space or `$` after it; the closing one has no space before it and isn't followed by `$`, `{`, `(`, a letter, a digit, or a `_` that starts a name. Blocks: `$$` on their own lines, or `$$…$$` alone on one line.
- Mac: rendered with KaTeX to an image drawn by the fragment over its source text, which is drawn invisible while the selection is outside (no `NSTextAttachment`, so the text stays unchanged); baseline aligned for inline. Cursor inside: source shown with faded `$`. Tauri Preview: KaTeX HTML (spans with inline styles, allowed by the sanitizer) plus the bundled KaTeX stylesheet and fonts. Errors: source in red.

### Rendering service (Mac)

- One `Renderer` actor owning a hidden `WKWebView` with bundled mermaid.min.js and katex (+fonts), loaded from the app bundle; no network (content rules block all requests). API: `render(kind, source, dark) async -> NSImage | error`. LRU cache of 200 renders by (kind, source, dark).
- Export (Markdown) is unchanged. PDF/HTML export has its own design and reuses this Renderer.

## Calls made after the builder check

- Tauri gets rendering in the Preview only; its source editor gets the table keys and palette commands, not a grid.
- Mermaid in Tauri is inserted as an SVG image, never as live markup, to keep the sanitizer's guarantee.
- Line-up runs only on tables you edited.
- "Show source" is just a cursor move.
- Hidden source is hidden by drawing only, so Find and spell check still work.
- The Mac editor gains restyling on selection changes and multi-line blocks (tables, `$$`, Mermaid).

## Left to the builder

Fragment drawing details, cache sizes, debounce values within reason, CodeMirror plugin structure, test layout, within the rules above.

## Calls made while building

These win over the text above. Each: the call; why; what it costs. The iPhone editor isn't built yet, so what is said about the iPhone applies when it is.

### Rendering

- The renderer is a `@MainActor` class that returns a PDF page, not an actor returning `NSImage`; `WKWebView` belongs to the main thread, and PDF stays sharp; cost: each result is a PDF to keep and paint.
- `securityLevel: 'stricter'` and `deterministic: true`; links in a picture can't be clicked anyway, and shapes match on every platform; cost: no web links in diagrams, text measured from Mermaid's tables.
- A diagram is always an `<img>` with its real width and height, also in the hidden web view; script in an SVG image never runs and it loads nothing; cost: no selecting or clicking. A formula's wrapper clips and has a height limit; cost: a very wide or tall one is cut.
- A picture over 5 seconds (the whole of it, PDF step included) is given up and its worker or web view thrown away; nothing else stops it; cost: a slow honest one isn't drawn.
- On the Mac a picture is painted once off the main thread before it is the answer, at about the size it is shown, and refused after one second of the processor's time; the main thread paints it whenever it shows, and nothing can stop that; not a second on the clock, so a busy Mac refuses no ordinary one; cost: a Sankey diagram with more than about 1,500 links isn't drawn, and one just under the limit holds the app for over a second.
- On the Mac a time-out or crash gets one more try in a new web view, and only the second is remembered. In Tauri neither is cached; one slow moment must not leave a picture broken; cost: a hopeless one takes 10 s once on the Mac, 5 s at each opening in Tauri.
- Ending a stuck web process uses WebKit's private `_killWebContentProcessAndResetState`, on the Mac only and only if present; nothing public does it; cost: not fit for the Mac App Store, and the iPhone can't end one.
- Pictures are scaled down to the column and 2,000 points of height, never up; cost: a very wide one becomes a stripe.
- Diagram text is 16 px; it matches the note's text; cost: diagrams about 1% wider.
- Errors added: "This formula is too large to draw.", "A diagram can't hold images.", "There is nothing to draw."; the design had no words for these; cost: wording to settle. No link of any kind stays in the SVG.
- Formulas are bounded: source of 3,000 characters with a macro definition, else 20,000; 10,000 nodes (read with `katex.__parse`), 100 levels, 1,000 moved symbols; a few hundred characters can hold a page for minutes; cost: a larger formula shows its source, and `__parse` needs a check at each KaTeX update.
- KaTeX is patched with `pnpm patch` so `alignedat` takes at most 50 columns, and `\message`, `\errmessage` and `\show` do nothing; no pattern on the source catches the first, and no note text belongs in a log; cost: a wider alignment is an error; the patch is checked at each update.
- Tauri draws formulas too in the worker with the 5 s stop; fixed limits can't be the only guard; cost: a formula appears a moment after the text.
- The drawing worker starts from a blob, with `worker-src 'self' blob:`, so it has the page's content security policy; Tauri sends one with HTML only; cost: tried in Chrome, not in the real web views.
- The licence file also holds the notices of `@mermaid-js/core` and the SIL OFL 1.1 for the KaTeX fonts; their packages' licences don't cover them.

### What opens, and what shows

- A block is open when an end of the selection is in it or at its edge; a drag opens only on release; lines don't jump under the pointer; cost: ⌘A leaves the blocks in the middle closed.
- On the Mac the selection counts once the text has had the focus or the selection moved; a note starting with a table opens as a grid; cost: none seen. On the iPhone it counts while the keyboard is up, and its find bar shows every block's source.
- A click on a closed block puts the caret in the clicked cell, the first code line or the formula; cost: a link in a cell needs a second click.
- A closed inline formula shows no `$`; an open one faded ones.
- Only a closed fence and a closed `$$` block count; the rest of the note never flips while you type; cost: nothing is drawn until it is closed. `$$` mid-line stays text.
- A broken diagram or `$$` block shows its source with the one-line message; a broken inline formula is red with no message, as there is no room.
- While a picture is made the source shows as code; an open diagram keeps the last picture; cost: it can be stale for a moment.
- The box and row fills of an open table are translucent, not a view under the selection; the selection stays visible; cost: colours are right only on the system's text background.
- A heading right above a grid or diagram gets 8 pt under it, as in the mockup.

### Tables

- Recognition is GFM's, checked against `marked` by shared cases; every platform finds the same tables. A table in a list or quote stays source on the Mac and iPhone; a table in an HTML block or comment is found though GFM keeps it HTML (rare).
- A pipe without a backslash splits a cell also inside a code span; GFM and `marked` do; cost: write `\|`.
- A row with more cells than the header shows them all in the grid, so no text is hidden; the Tauri preview drops them, as GFM does. `Row.cells` holds cells as written, short or long.
- Grid cells show bold, italic, strikethrough, code and links; formulas stay text, images and recordings show "[image]" and "[recording]"; cost: the Tauri preview renders more.
- Over 200 body rows: no grid, no lining up; speed.
- The Mac grid is as wide as the column; on the iPhone cells wrap at 220 points and a wide table scrolls.
- ↩ and ⇧↩ add a row in every app; a line break would break the table; cost: no plain line break by those keys. ↩ in an empty last row leaves the table with one blank line, as GFM reads the next line as a row. ↩ at the table's very start and ⌥↩ are plain line breaks.
- Tab puts the caret at the end of the cell, without selecting; typing never replaces a cell by accident.
- In a short row, a caret past the trailing pipe and a space is in the missing column; the caret is visibly there, and Delete Column must not remove another column's data.
- Add Row Above and Delete Row are off in the header, Delete Column with one column, column items in an extra cell or with several cells selected; only Delete Row removes a row that has text.
- "3×2" is three columns, a header and two empty rows. ⌥⌘↓ and ⌥⌘→ come from the mockup.
- First lining up adds outer pipes and missing cells; right-aligned cells pad left, centred both sides.
- A table holding U+2028, U+2029 or U+0085 is never rewritten; a line ends there for Waymark and not for GFM; cost: it isn't lined up.
- ⌘B, headings and table commands go to Quick Note when it is in front; cost: whether **Table** is on still follows the note behind.

### Editing and saving

- Lining up is its own undo step, after the caret leaves; undo, redo, reloads and switching notes don't count; ⌘Z takes it back and it isn't redone.
- A table is lined up only when it is surely the one you changed; rewriting an untouched one is worse than a ragged one; cost: a typed table can wait for its next edit (a delimiter slip taken back, a column removed by hand, a cut and paste, a twin, a sync or Replace All that hits it and another place).
- A save becomes several small edits when a change covers many lines, so two devices lining up the same table don't double it. The diff is bounded by the characters left after trimming, not by time (limit 450,000), and falls back to one edit; a line matching under about three quarters is one edit, so two rewrites stay readable. Cost: a word another device changes in such a line stands beside the new line.
- A deleted row goes with the line break before it, so what another device wrote in it is left at the end of the row above, never in the next row's figures; cost: when the first row under the dashes goes, that lands on the dashes and the table is broken.
- Known and left: two devices changing one table before they sync can leave it broken, or put a figure in the wrong cell, when one of them deletes a row or a column or sets a column's alignment, or when the table has no pipes at the ends of its lines or only single dashes under the header. One deletes a column while the other changes 100 to 1000 in it: the next column's 105 becomes 1005, and nothing looks broken. A short row lined up on both gets an extra empty cell. No cheap fix was found: matching cell by cell gave 0105, and taking out whole cells breaks more tables.
- An agent's mark on a hidden line moves to the block's visible line; lining up counts as your edit, so Undo for an agent's change there may no longer be offered.

### Privacy

- Pictures live in memory only (200 in `Renderer`, plus the open editor's); any lock drops them all and the web view, and a picture that finishes later is thrown away. In Tauri the caches are cleared and the worker stopped where Vim's registers are.
