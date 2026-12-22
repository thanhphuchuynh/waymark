# Tables, Mermaid diagrams and math: design

Status: draft, awaiting approval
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

- Mac: TextKit 2 styled editor (Mac Plan 3) and its scanner (`MarkdownStyle.swift`), macOS 15+. Tauri: CodeMirror 6 source + preview (markdown-it), web view.
- Exports and sync are untouched: they carry the Markdown text.

## Approaches (Mac tables)

1. **Grid when outside, aligned source when inside (picked).** The table is drawn as a grid by a custom text layout fragment over the table's lines while the cursor is elsewhere; inside, it's monospace source with its own padding. Cost: two drawings of one table, a jump in height when entering.
2. **Always source, styled.** Faded pipes, monospace, aligned. Cheap, but doesn't look like a table.
3. **A cell editor overlay** (Notion-style). Most polished, but a second editor with its own undo and IME handling. Rejected for now.

Mermaid and math (both apps): render in a web context (a hidden, offline `WKWebView` on the Mac; the existing web view in Tauri) to SVG, cache by source hash, draw as an image under the block (Mac: like inline images from Plan 3). Picked over native renderers, which don't exist for Mermaid.

## Design

### Tables

- Recognised as GFM tables: a header row, a delimiter row (`:---`, `---:`, `:---:`), body rows; pipes inside code spans or escaped `\|` don't split cells. Leading/trailing pipes optional on input; written with them.
- Grid (Mac, cursor outside): header bold on a tinted row, cell borders, column alignment from the delimiter row, inline styles (bold, code, links) inside cells, wraps long cells. Clicking a cell puts the cursor in that cell's text in source mode.
- Source (cursor inside): monospace, current row tinted.
- **Line up** (on leaving the table, or ⌥⌘L): pads cells with spaces to the widest cell per column (by display width, so CJK and emoji count as 2), rewrites the delimiter row to match. One undo step. Skipped if the table has over 200 rows (stays as typed).
- Tab in a table: next cell (adds a row at the end of the last row); ⇧Tab previous cell; outside tables Tab keeps its current meaning. ↩ in the last cell of a row: new row below with empty cells.
- Tauri: preview renders tables (already, via markdown-it) with the same styles; the same Tab / ↩ / line-up commands in CodeMirror.

### Mermaid

- Fence info `mermaid` (case-insensitive). The fence line shows "mermaid · Show source"; the diagram (SVG → image) is drawn below; the code lines are collapsed while the cursor is outside the block. Cursor inside: source shown, diagram stays below and re-renders 600 ms after typing stops.
- Errors: Mermaid's message in red text under the source, source shown.
- Theme follows light/dark. Diagrams wider than the text column scale down to fit.

### Math

- Inline `$…$`: not when the `$` is followed or preceded by a space or digit on the wrong side (Pandoc's rule) so `$5 and $10` stays text; not in code. Blocks: `$$` on their own lines.
- Rendered with KaTeX to an image (Mac) or HTML (Tauri), baseline aligned for inline. Cursor inside: source shown with faded `$`. Errors: source in red.

### Rendering service (Mac)

- One `Renderer` actor owning a hidden `WKWebView` with bundled mermaid.min.js and katex (+fonts), loaded from the app bundle; no network (content rules block all requests). API: `render(kind, source, dark) async -> NSImage | error`. LRU cache of 200 renders by (kind, source, dark).
- Export (Markdown) is unchanged; PDF/HTML export is out of scope.

## Left to the builder

Fragment drawing details, cache sizes, debounce values within reason, CodeMirror plugin structure, test layout, within the rules above.
