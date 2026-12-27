# Properties, table view and board view: design

Status: approved 2026-12-25 (Claude's calls under delegation, 2026-12-24). Corrected 2026-12-25 with the plans `2026-12-25-properties-plan.md` and `2026-12-25-views-plan.md`, where reading the code showed another way. One correction changes an approved choice and waits for the user's yes: a rename is one record and rewrites no notes (approach d, "Rename, move and merge").
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs, except for the one amendment to §3 that this design asks for (see Locked and Personal notes).

Mockup: the board "MacProperties" in the Waymark mockup canvas (states Table, Board, Note with properties, Nested tags).

## Why

Heptabase's "tag database" turns a tag into a small database. The tag defines fields, every note with that tag gets them, and the tag's page shows those notes as a table or a kanban board. The user wants this in Waymark for reading lists (#book), ETS practice (#ets) and client work (#client). Inkdrop's board by status covers the planning side. Heptabase also nests tag databases ("Forge your worldview with nested databases"): the user studies under one roof, #study › #english › #ets, and wants a parent's fields to reach every note below it.

## Goals

- A tag can define properties. Every note with the tag shows them in a block under its title. A note with two tags shows two groups.
- Field types: text, number, date, select, multi-select, checkbox, URL.
- Clicking a tag in the sidebar opens a view switcher: List (today's list), Table, Board.
- Table: sortable, resizable columns, cells edited in place, and a filter bar.
- Board: grouped by a select field or by status. Dragging a card changes the value.
- Notebooks and status lists get Board by status.
- Tags nest as paths (`#study/english/ets`). A child inherits its parents' fields, a parent's view includes its descendants' notes, and renaming or moving a tag reaches every note under it as one undoable, synced operation.
- Search can filter on property values (`book.rating>=4`). Agents can read and set values.
- The same features on the Mac, in the Tauri app and on iPhone (adapted), and in the export folder.

Non-goals: relations, formulas, rollups, manual card order on a board, calendar or gallery views, properties on notes that have no tag, per-note fields outside a tag, and a child overriding or hiding a field it inherits.

Anti-goals: renaming a field or an option must never rewrite notes. Removing a tag must never lose its values. Property data must never reach a surface that §4 of the shared rules keeps the note's text from. Two devices renaming the same tag at once must never leave notes split between two names.

## Approaches

- (a) YAML front matter in the note body, as Obsidian does. Plain text, but the editor would have to hide it, editing a cell would become a text edit that merges badly, and renaming a field would rewrite every note. Rejected.
- (b) **Chosen:** field definitions live on the tag in the workspace document. Values live in each note's Loro document as a map keyed by field id. Renames touch only the definition, values merge per field, and the export folder still gets plain front matter.

For nesting, two approaches were weighed:
- (c) Tags get stable ids and a parent pointer, like notebooks in the workspace tree. Renames would never touch notes, but every note's `tags` list, the index, search and the export would switch from names to ids, and imported `#a/b` tags would need translating. Rejected as too large.
- (d) **Chosen:** a nested tag is one tag whose name contains `/`. Notes keep storing names, parents are implied by the path, and a rename is a record in the workspace document that translates the stored names when they are read (see Nested tags). As approved, the rename also rewrote every note under it. The importers already accept `/` in tag names, so tags from Obsidian and Bear arrive nested with no change.

## Design

### Data model (core and Loro)

**Field definitions** go in a new workspace map, `tag_fields`, keyed by field id (a short random id). The existing `tags` map (name → colour string) stays untouched, so older builds that read only colours keep working. A field has:
- `tag`: the tag that defines it, by its stored name, translated after a rename like a note's tag
- `name`
- `kind`: text | number | date | select | multi | checkbox | url
- `pos`: a float, for column order; inserting between two fields takes the midpoint
- for number fields, optional `min`/`max` and a display style: plain or stars. Rating 1–5 uses stars.
- for select and multi-select, `options`: a map of option id → { name, colour, pos }
- `deleted`, as a tombstone

`TagDef` gains `fields: Vec<FieldDef>`: the fields of its ancestors, root first, then its own. Each says which tag defines it (see Nested tags).

**Tag paths.** A tag name may contain `/`. `clean_tags` already trims and lowercases. It now also trims each segment and drops empty ones, so `Study / English/` becomes `study/english`. A note's `tags` list stores only the full path, never its parents. The `tags` colour map gets an entry for the path itself. Parents are implicit: `Vault::tags()` returns a `TagDef` for every prefix that appears in a path, with `implicit: true` and its nearest parent's colour until the user sets one. A parent gets an entry of its own in `tags` and `tag_views`, and fields in `tag_fields`, only when the user gives it a colour, a view or fields. A new child takes its nearest parent's colour, not the next colour in the palette.

**View settings** go in a second workspace map, `tag_views`, keyed by tag (its stored name): the current view (list | table | board), "Include sub-tags" (default on), column widths and hidden columns, sort field and direction, the filters (by field and option id, so new names don't break them), and the board's group-by (a field id or `status`). Notebook and status boards keep their choice under `notebook:<id>` and `status:<name>`. These are per vault, so they sync, as the user asked.

**Values** go in a root map of the note's Loro document, `props`: field id → value. Not a child map of `meta`: two devices that each create it would lose one device's values.
- text and URL are stored as a string, number as f64, date as `YYYY-MM-DD`, checkbox as a bool.
- select stores an option id, so renaming an option touches no note.
- multi-select stores a list of option ids. The whole list is last-writer-wins, which is fine for a handful of chips.
- Because values are keyed by field id and not by tag, removing #book from a note leaves its values in `props`. They are hidden because no current tag defines those ids. Putting the tag back shows them again. The same goes for a deleted field: its values stay in the notes and are ignored.
- Setting a property moves `updated_at` (§3 is extended: props join title, body, tags and the rest). A property change is not a version in history.

**API.** `Vault::set_property(note, field_id, value | null)`, `Vault::define_field(tag, …)` / `edit_field` / `edit_option`, `Vault::properties(note)` with the fields of the note's current tags and their ancestors, and `Vault::tag_rows(…)`, which returns a tag's notes as rows, filtered and sorted, with each note's tag path relative to the tag that was asked for. `NoteMeta` doesn't change: lists of all notes don't carry values. `Vault::rename_tag(from, to)` covers rename, move and merge, and `delete_tag` and `undo_tag_move` go with it (see Nested tags).

### Nested tags

**Inheritance.** A tag's effective fields are those of each ancestor, root first, then its own. `#study` defines Source, Progress and Last studied. `#study/english` adds Skill. `#study/english/ets` adds Test and Target score. A child can add fields but can't change or hide an inherited one, and a child field can't take an ancestor's field name: the Add property popover says "#study already has Source". Because values are keyed by field id, a note's Progress is one value however many levels define the path to it.

**Property block.** A note shows one group per tag that *defines* fields, in path order: STUDY, ENGLISH, ETS. A note tagged both `#study/english/ets` and `#study/english/grammar` still shows STUDY and ENGLISH once each, then ETS, then nothing for grammar if grammar has no fields of its own. The group header shows the defining tag's leaf name, and the full path is in its tooltip.

**Sidebar.** Tags are shown as a tree with disclosure arrows. A parent's count includes its descendants. The expanded state is per device, kept in UI state like the notebook tree, not in the vault. The ⊞ mark appears on any tag whose effective fields aren't empty.
- Drag a tag onto another tag to move it under it. Drag it onto the Tags heading to make it top-level.
- Right-click gives Rename…, New Sub-tag…, Colour, and Delete…, which takes the sub-tags too, after a confirmation, and can be undone. Rename… edits the full path, so `study/english` → `languages/english` is a move.
- Adding a tag in a note's tag field: typing `ets` offers `study/english/ets` first when that path exists, and Return takes it. A typed `/` starts a new level.

**Views of a parent.**
- Opening `#study/english` shows its own notes and all its descendants' notes. "Include sub-tags" in the header turns this off (it is stored in `tag_views`). The header gives the path as a breadcrumb (study › english) and the count as "22 notes · 19 in sub-tags".
- The table's columns are the parent's effective fields, each header captioned with its source ("from #study"), plus a **Tag** column that shows each note's sub-tag as a chip in that tag's colour (`ets`, `grammar`), or the tag's own name, greyed, for notes on the parent itself. Sorting by Tag groups the notes by sub-tag. A child's own fields (Target score) aren't columns in the parent's view: they are when you open the child.
- The board's cards show the sub-tag chip. "Group by" also offers **Sub-tag**, with one lane per direct child plus a lane for the parent itself. Dragging a card between those lanes changes the note's tag.
- "＋ New note" in a parent's view tags the note with the parent, or with the lane's sub-tag on a Sub-tag board.

**Rename, move and merge.** `rename_tag(from, to)` writes one record, `{ from, to, at, new }`, to a workspace map `tag_moves`, and changes no note. Every place that reads a tag name translates it through these records: lists, the index's answers, the export folder, agents, and the `tag` of a field or a view. So it covers live notes, Trash, templates, Personal notes and locked notes without their key, and also a note that arrives by sync later. It can't stop half way, and a sync round carries one small record. It is one user edit:
- A note keeps the name it was tagged with until someone edits its tags. `updated_at` doesn't move. *Cost:* an older Waymark shows the old name on those notes until it is updated.
- The sidebar shows a bar, "Moved #grammar into #study/english · 3 notes · Undo", and ⌘Z in the sidebar undoes it. Undo of a rename or move is the reverse rename. Undo of a merge or a delete removes the record, so the notes are exactly as before. Both sync. Undo is offered until another tag is renamed, moved, merged or deleted.
- If `to` already exists, the dialog becomes "Merge #vocabulary into #study/english/vocab? 12 notes; its 2 properties move too." The target keeps its colour. Fields keep their ids, so values still show. A field whose name clashes is shown with " (vocabulary)" after it. Notes that end up with the same tag twice show it once.
- Moving a tag under its own descendant is refused.
- Rarely a new name was the old name of another tag. Then the few notes that would come out wrong get their shown name written out first.
- Agents can't rename, move, merge or delete tags, as with fields.

**Safe under sync.** Every device replays the same records in the order of `(at, id)` on a tree of names, so all show the same names whatever order the records arrived in. Nothing is rewritten when a record arrives. The exact rule is in Task 1 of the properties plan.
- **Two devices rename the same tag at once** (`study` → `learn` and `study` → `hoc`): the later one wins, for all its notes. If the earlier one was a merge into a tag that existed, it is left out, so that tag isn't dragged along.
- **One device renames a parent while another moves a child** (`study` → `learn`, `study/english` → `languages/english`): both hold. `study/english/ets` is `languages/english/ets` and `study/math` is `learn/math` on every device.
- **A cycle** (`a` → `b` on one device, `b` → `a` on another): they become one tag, with the later one's name.
- **Offline devices:** a note tagged `#study/english` on a phone that was offline during the rename shows the new name as soon as it syncs, because records are kept. A field added there to the old name turns up under the new one.
- Typing a tag that matches an old name asks "#study was renamed to #learn. Use #learn?" Choosing to keep `#study` first writes the shown name into the notes that still store the old one, a few at a time, and then makes the old name a new tag.

### Index and search

`tag:study` now matches `study` and every `study/…` tag, using the existing `note_tags` rows: the stored names that show as the tag or under it are worked out in Rust, so no new table is needed. `tag:=study` matches the exact tag only. A leaf name finds its full path (`tag:ets` finds `study/english/ets`) when no tag has the short name; neither app has suggestions in its search field. A path with no notes searches as text, as unknown tags do today.

The index gets one column, `notes.props`, with the note's values as they are stored, and no new table. Filters read it in Rust, because fields have types, renamed options and accents that SQL can't compare. Only the fields of the note's current tags count, so hidden values never match. The row of a locked note has no values. An older build's rows are read again when this one opens the vault.

The query parser gains `tag.field` qualifiers. The field is its name, case-insensitive; spaces become `_`, or the name can be quoted (`ets."target score">=800`).
- On a nested tag, the qualifier is the path, and it finds the field among the tag's effective fields, on notes anywhere under it: `study/english.progress:"In progress"` uses #study's Progress field on every English note.
- `:` means equals for select, contains for text, and has for multi-select (`book.state:"Reading"`, `book.topics:dev`).
- `>`, `>=`, `<` and `<=` work on numbers and dates (`book.rating>=4`, `ets.last_practice<today`).
- `:empty` and `:any` test for presence. A leading `-` negates. Today it does so only for words and is ignored before a qualifier, so `-tag:x` changes its meaning to what it says.
- A list such as `book.state:"To read","Reading"` matches any of the values.
- Select values match option names, case-insensitive.

An unknown field is searched as plain text, matching today's rule that the parser never fails.

The table's filter bar is a set of chips (field, operator, value). They are the same filters that the parser makes from this query, which is shown greyed on the right of the bar, so a filter can be copied into search or given to an agent.

### Mac

**Sidebar.** A tag that has fields shows a small ⊞ mark. Clicking any tag opens its notes with a segmented control: List · Table · Board (⌃⌘1 / ⌃⌘2 / ⌃⌘3; the Mac shortcut table in §7 has nothing on ⌃⌘ plus a digit, and ⌘1–3 stay headings). Tags without fields offer List and Board (by status) only, plus "Add a property…" in the header's Fields menu.

**Table.**
- The first column is the title. Then one column per field, in `pos` order. "＋" at the end adds a field.
- Click a header to sort; click again to reverse. Drag a header's edge to resize it, and drag the header to reorder (this changes `pos`). Right-click a header for Rename, Change Type, Edit Options, Hide and Delete Field.
- A click selects a cell. Return or typing edits it in place: text inline, a date with the system date picker, select with a popover that lists the options (typing a new name creates one), a checkbox toggles at once.
- The table and the board stand where the list stands, and the selected row's note stays beside them. The mockup shows them over the whole window, without saying how a note is opened from there.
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

- The Tags section is an outline with disclosure arrows. A tag's context menu has Rename…, Move to… (a sheet with the tag tree) and New Sub-tag…, with no drag on iPhone. A parent's screen has the breadcrumb as its title and "Include sub-tags" in its ⋯ menu.
- A tag screen has a List · Table · Board picker in the navigation bar. In a parent's compact table, the sub-tag chip leads each note's second line.
- Table becomes a compact list: the title, then property chips (stars, select pills, the date) that wrap onto a second line. A Sort & Filter sheet replaces the header and filter bar. Swipe actions: open the note, and set the first select field.
- Board is lanes that scroll horizontally, one lane wide with the next one peeking in. A long press on a card starts a drag between lanes, and a context menu has "Move to ▸" for one-handed use.
- In a note, the property block is collapsed by default to a single line ("Author · ★★★★☆ · Reading +4"). A tap expands it, and editing uses native pickers. Defining fields works on iPhone too, through the same popover as a sheet.

### Tauri

- `Sidebar.tsx` gets the ⊞ mark and the switcher, and its tag list becomes a tree with chevrons: HTML5 drag to move, Rename, New Sub-tag and Delete as row buttons like the notebooks' (the app has no context menus), and Ctrl+Z after a rename. New commands `rename_tag`, `delete_tag`, `undo_tag_move` and `keep_tag`. `TableView` gets the Tag column, and the header gets the breadcrumb and the "Include sub-tags" switch.
- New `TableView` and `BoardView` components (SolidJS) use the same core calls through new commands: `view_rows`, `set_property` and the `define_field` family. A view is a tab in a pane, beside notes. Columns resize with CSS and drag with HTML5 drag and drop.
- The editor pane shows the property block above CodeMirror. Shortcuts are Ctrl+Alt+1/2/3, except where a keyboard types a sign with them (Ctrl+Alt is AltGr on many); the palette has the same commands.

### Agents and MCP

- `list_by_tag(tag, query?, sort?, limit?, include_subtags?)` returns notes with their properties by name (`{"Author": "Lin Lougheed", "State": "Reading"}`), each note's tag path, and the tag's field list, inherited fields included.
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

A tag named like a line that is there already (`title`, `status`, `due`) is written `"#title":`, so no key comes twice. Nested tags stay paths in front matter (`tags: [study/english/ets]`), which Obsidian reads as nested tags. Property blocks are keyed by the tag that defines the fields, so a note under `#study/english/ets` gets `study:`, `study/english:` and `study/english/ets:` blocks, each written once. Empty fields are left out, and so are values of removed tags. Export is one-way, as today: editing front matter in the folder doesn't change properties.

### Locked and Personal notes

- **Locked notes (amendment to shared rules §3):** `props` is sealed with the body. It is *not* copied into the plain `locked_notes` record, because values like a client's rate are as private as the text. While a note is locked, Table and Board show it with its title, a 🔒 icon and blank cells, and it sits in "No value" on boards grouped by a field. The index has no values for it, so no property search finds it, not even `:empty`. This holds while it is open too: only its own property block shows its values then. Status boards still place it, because status stays plain.
- **Personal notes** appear in tag views as they do in every list of the app: there is no Personal space that opens and closes. They are left out of the export folder, and agents see them only if Settings › Agents allows it.
- **Templates:** a template note tagged #book carries default values, which are copied into notes made from it. Templates never appear in tag views.

### Sync

- Field definitions and views sync with the workspace document, and values sync with each note's Loro document, so no new sync channel is needed.
- A field deleted on one device while another edits values merges cleanly: the tombstone wins and the values stay dormant.
- Renaming or moving a tag is one record in `tag_moves`, safe under concurrent renames (see Nested tags).
- Changing a field's kind (number ↔ text, select ↔ text) asks first, with the count, and rewrites no note: a value is read as the kind the field has now. One that doesn't fit shows greyed and stays until someone changes it.

## Left to the builder

- How cell editing works with VoiceOver in the `NSTableView`.
- The iPhone card layout and drag haptics.

## Calls made by Claude (not by the user)

- Definitions in a new `tag_fields` workspace map, not inside `tags`, so older builds keep their colours.
- Select values store option ids; multi-select is last-writer-wins as a whole list.
- Number fields can display as stars, with an optional range.
- Property changes move `updated_at` but aren't versions.
- Locked notes seal `props` with the body: an amendment to shared rules §3 (approved with this design, 2026-12-25).
- Search syntax details: `:` vs comparisons, `_` or quotes for spaces, `:empty`/`:any`, comma lists, `today`.
- The filter bar shows its filters as a search query. What is saved is the filters by id, not the text.
- No manual card order. No group-by on multi-select. A "No value" lane is always there.
- A status list's board shows all statuses.
- Agents can set values but can't change the schema.
- Front matter keyed by tag, then field name, with empty fields left out.
- Changing a field's kind asks first and rewrites nothing.
- iPhone: the property block is collapsed by default; one-lane-wide paging board.
- Shortcuts ⌃⌘1/2/3 (Ctrl+Alt+1/2/3 in Tauri) for List/Table/Board.
- New notes from a view go to the Inbox with values from the filter or lane.
- Nested tags are names containing `/`, not tags with ids and parent pointers. Notes store only the full path, and parents are implicit until they get a colour, fields or a view.
- A new child takes its parent's colour.
- Inherited fields can't be changed or hidden by a child, and a child can't reuse an ancestor's field name.
- The property block groups by the defining tag, each group once per note.
- A parent's table doesn't show its children's own fields. The Tag column shows the relative sub-tag. The board can group by Sub-tag.
- Tree expansion is per device, not synced.
- `rename_tag` covers rename, move and merge. On a merge, clashing field names are shown with the source's name added, and the target keeps its colour.
- A rename is a `tag_moves` record that is replayed when names are read, the later of two wins, and records are kept for offline devices. (Changed 2026-12-25: as approved, the rename also rewrote every note.)
- Reusing an old, renamed-away name asks first, and keeping it writes out the notes that still store it.
- `tag:` matches descendants and `tag:=` matches exactly. A leaf name finds its full path.
- Agents can't rename, move or merge tags.

