# Properties, table view and board view: design

Status: draft (Claude's calls under delegation, 2026-12-24; awaiting the user's review)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs, except for the one amendment to §3 that this design asks for (see Locked and Personal notes).

Mockup: the board "MacProperties" in the Waymark mockup canvas (states Table, Board, Note with properties).

## Why

Heptabase's "tag database" turns a tag into a small database. The tag defines fields, every note with that tag gets them, and the tag's page shows those notes as a table or a kanban board. The user wants this in Waymark for reading lists (#book), ETS practice (#ets) and client work (#client). Inkdrop's board by status covers the planning side.

## Goals

- A tag can define properties. Every note with the tag shows them in a block under its title. A note with two tags shows two groups.
- Field types: text, number, date, select, multi-select, checkbox, URL.
- Clicking a tag in the sidebar opens a view switcher: List (today's list), Table, Board.
- Table: sortable, resizable columns, cells edited in place, and a filter bar.
- Board: grouped by a select field or by status. Dragging a card changes the value.
- Notebooks and status lists get Board by status.
- Search can filter on property values (`book.rating>=4`). Agents can read and set values.
- The same features on the Mac, in the Tauri app and on iPhone (adapted), and in the export folder.

Non-goals: relations, formulas, rollups, manual card order on a board, calendar or gallery views, properties on notes that have no tag, and per-note fields outside a tag.

Anti-goals: renaming a field or an option must never rewrite notes. Removing a tag must never lose its values. Property data must never reach a surface that §4 of the shared rules keeps the note's text from.

## Approaches

- (a) YAML front matter in the note body, as Obsidian does. Plain text, but the editor would have to hide it, editing a cell would become a text edit that merges badly, and renaming a field would rewrite every note. Rejected.
- (b) **Chosen:** field definitions live on the tag in the workspace document. Values live in each note's Loro `meta` as a map keyed by field id. Renames touch only the definition, values merge per field, and the export folder still gets plain front matter.

## Design

### Data model (core and Loro)

**Field definitions** go in a new workspace map, `tag_fields`, keyed by tag name. The existing `tags` map (name → colour string) stays untouched, so older builds that read only colours keep working. Each tag's entry is a map of fields keyed by field id (a short random id). A field has:
- `name`
- `kind`: text | number | date | select | multi | checkbox | url
- `pos`: a float, for column order; inserting between two fields takes the midpoint
- for number fields, optional `min`/`max` and a display style: plain or stars. Rating 1–5 uses stars.
- for select and multi-select, `options`: a map of option id → { name, colour, pos }
- `deleted`, as a tombstone

`TagDef` gains `fields: Vec<FieldDef>`, read from this map.

**View settings** go in a second workspace map, `tag_views`, keyed by tag name: the current view (list | table | board), column widths and hidden columns, sort field and direction, the filter query, and the board's group-by (a field id or `status`). Notebook and status boards keep their choice under `notebook:<id>` and `status:<name>`. These are per vault, so they sync, as the user asked.

**Values** go in the note's Loro `meta` as a child map, `props`: field id → value.
- text and URL are stored as a string, number as f64, date as `YYYY-MM-DD`, checkbox as a bool.
- select stores an option id, so renaming an option touches no note.
- multi-select stores a list of option ids. The whole list is last-writer-wins, which is fine for a handful of chips.
- Because values are keyed by field id and not by tag, removing #book from a note leaves its values in `props`. They are hidden because no current tag defines those ids. Putting the tag back shows them again. The same goes for a deleted field: its values stay in the notes and are ignored.
- Setting a property moves `updated_at` (§3 is extended: props join title, body, tags and the rest). A property change is not a version in history.

**API.** `Vault::set_property(note, field_id, value | null)`, `Vault::define_field(tag, …)` / `rename_field` / `delete_field` / `set_options`, and `Vault::list_by_tag(tag, query, sort)`, which returns summaries with their values resolved to names. `NoteMeta` gains `props`, with only the fields of the note's current tags, resolved.

### Index and search

A new index table `props(note_id, tag, field_id, num, text)`. A multi-select value gets one row per option. Numbers and dates go in `num`: dates as a day count, so they compare. Rows are written only for the note's current tags, so hidden values never match. The table is rebuilt from meta like `note_tags`.

The query parser gains `tag.field` qualifiers. The field is its name, case-insensitive; spaces become `_`, or the name can be quoted (`ets."target score">=800`).
- `:` means equals for select, contains for text, and has for multi-select (`book.state:"Reading"`, `book.topics:dev`).
- `>`, `>=`, `<` and `<=` work on numbers and dates (`book.rating>=4`, `ets.last_practice<today`).
- `:empty` and `:any` test for presence. A leading `-` negates, as it already does.
- A list such as `book.state:"To read","Reading"` matches any of the values.
- Select values match option names, case-insensitive.

An unknown field is searched as plain text, matching today's rule that the parser never fails.

The table's filter bar is a set of chips (field, operator, value). They compile to exactly this query, which is shown greyed on the right of the bar, so a filter can be copied into search or given to an agent.

### Mac

**Sidebar.** A tag that has fields shows a small ⊞ mark. Clicking any tag opens its notes with a segmented control: List · Table · Board (⌃⌘1 / ⌃⌘2 / ⌃⌘3; the Mac shortcut table in §7 has nothing on ⌃⌘ plus a digit, and ⌘1–3 stay headings). Tags without fields offer List and Board (by status) only, plus "Add a property…" in the header's Fields menu.

**Table.**
- The first column is the title. Then one column per field, in `pos` order. "＋" at the end adds a field.
- Click a header to sort; click again to reverse. Drag a header's edge to resize it, and drag the header to reorder (this changes `pos`). Right-click a header for Rename, Change Type, Edit Options, Hide and Delete Field.
- A click selects a cell. Return or typing edits it in place: text inline, a date with the system date picker, select with a popover that lists the options (typing a new name creates one), a checkbox toggles at once.
- The filter bar sits above the rows, with the active count in the header ("8 of 13 notes").
- "＋ New book" at the bottom, and in the toolbar, creates a note tagged #book in the Inbox, with values taken from the current filter where they are equalities.

**Board.**
- "Group by" lists the tag's select fields and Status. There is one lane per option in `pos` order, plus "No value" (or "No status"). Multi-select can't be a group-by, because a card would be in several lanes.
- Cards show the title, the first text field, and up to two more filled fields: stars, chips and a date.
- Dragging a card to another lane sets the value, or clears it in "No value". A dragged card is shown semi-transparent in its old lane, with a dashed drop slot and a "State → Done" hint. Lanes are sorted by the view's sort: there is no manual order.
- A lane's ＋ creates a note with that value.

**Board by status** for notebooks and status lists. A notebook's header gets the same List · Board switcher, with lanes Active, On hold, Completed, Dropped and No status. On a status list (for example Active), Board shows all statuses across live notes, with the clicked status's lane scrolled into view. Dragging uses the existing status drop code (`noteDrop(.status)`).

**Note with properties.**
- Under the title and tag chips is a property block with one group per tag that has fields, in the tag colour, and one row per field: icon, name, value.
- Clicking a value edits it with the same editors as the table. Empty fields show a faint "Empty".
- "＋ Add property to #ets" under each group opens a popover: name, type (7 choices), range for numbers, options for selects, and a line saying how many notes get the field.
- Keyboard: Tab from the title goes into the block, and Esc returns to the body.

### iPhone

- A tag screen has a List · Table · Board picker in the navigation bar.
- Table becomes a compact list: the title, then property chips (stars, select pills, the date) that wrap onto a second line. A Sort & Filter sheet replaces the header and filter bar. Swipe actions: open the note, and set the first select field.
- Board is lanes that scroll horizontally, one lane wide with the next one peeking in. A long press on a card starts a drag between lanes, and a context menu has "Move to ▸" for one-handed use.
- In a note, the property block is collapsed by default to a single line ("Author · ★★★★☆ · Reading +4"). A tap expands it, and editing uses native pickers. Defining fields works on iPhone too, through the same popover as a sheet.

### Tauri

- `Sidebar.tsx` gets the ⊞ mark and the switcher.
- New `TableView` and `BoardView` components (SolidJS) use the same core calls through new commands: `list_by_tag`, `set_property` and the `define_field` family. Columns resize with CSS and drag with HTML5 drag and drop.
- The editor pane shows the property block above CodeMirror. Shortcuts are Ctrl+Alt+1/2/3.

### Agents and MCP

- `list_by_tag(tag, query?, sort?, limit?)` returns notes with their properties by name (`{"Author": "Lin Lougheed", "State": "Reading"}`) and the tag's field list.
- `set_property(id, tag, field, value)`: field and option are given by name. Setting an unknown option is refused with the list of valid ones, and `null` clears the value. It is an agent edit (§5): the note gets the agent mark, and the review panel shows "Rating 3 → 4" with Undo restoring the old value.
- `read_note` metadata lists the properties. `search_notes` documents the new qualifiers.
- Agents can't define, rename or delete fields: schema changes stay with the user.
- Personal, locked and template notes follow §4, enforced in `tools.rs`.

### Export folder

The front matter gets one block per current tag that has fields, keyed by tag name, then field name as written, with values by name:

```
book:
  "Author": "Lin Lougheed"
  "Rating": 4
  "State": "Reading"
  "Topics": ["english", "ets"]
```

Empty fields are left out, and so are values of removed tags. Export is one-way, as today: editing front matter in the folder doesn't change properties.

### Locked and Personal notes

- **Locked notes (amendment to shared rules §3):** `props` is sealed with the body. It is *not* copied into the plain `locked_notes` record, because values like a client's rate are as private as the text. While a note is locked, Table and Board show it with its title, a 🔒 icon and blank cells, and it sits in "No value" on boards grouped by a field. Search and the index have no rows for it. Status boards still place it, because status stays plain.
- **Personal notes** appear in tag views only while the Personal space is open, as in the journal. They are left out of the export folder, and agents see them only if Settings › Agents allows it.
- **Templates:** a template note tagged #book carries default values, which are copied into notes made from it. Templates never appear in tag views.

### Sync

- Field definitions and views sync with the workspace document, and values sync with each note's Loro document, so no new sync channel is needed.
- A field deleted on one device while another edits values merges cleanly: the tombstone wins and the values stay dormant.
- Changing a field's kind (number ↔ text, select ↔ text) is the one operation that rewrites notes: after a confirmation with the count, converted values are written, one change per note.

## Left to the builder

- How cell editing works with VoiceOver in the `NSTableView`.
- The iPhone card layout and drag haptics.
- Index migration: rebuilding `props` the first time this version opens a vault.

## Calls made by Claude (not by the user)

- Definitions in a new `tag_fields` workspace map, not inside `tags`, so older builds keep their colours.
- Select values store option ids; multi-select is last-writer-wins as a whole list.
- Number fields can display as stars, with an optional range.
- Property changes move `updated_at` but aren't versions.
- Locked notes seal `props` with the body: an amendment to shared rules §3 that needs the user's OK.
- Search syntax details: `:` vs comparisons, `_` or quotes for spaces, `:empty`/`:any`, comma lists, `today`.
- The filter bar compiles to a visible search query.
- No manual card order. No group-by on multi-select. A "No value" lane is always there.
- A status list's board shows all statuses.
- Agents can set values but can't change the schema.
- Front matter keyed by tag, then field name, with empty fields left out.
- Changing a field's kind rewrites values after a confirmation.
- iPhone: the property block is collapsed by default; one-lane-wide paging board.
- Shortcuts ⌃⌘1/2/3 (Ctrl+Alt+1/2/3 in Tauri) for List/Table/Board.
- New notes from a view go to the Inbox with values from the filter or lane.
