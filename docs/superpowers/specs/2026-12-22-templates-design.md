# Templates and Today's Note: design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup canvas, board MacTemplates, approved 2026-12-22.

## Intent and why

Developers write the same shapes of note again and again: bug reports, meeting notes, a daily log, design docs. Templates save the typing and keep those notes consistent, and they are expected by people coming from Inkdrop and Obsidian (both have them). Part of winning those users at launch.

## Goals

1. Any note can be a template. Templates are listed under **Templates** in the sidebar (Library section) and are edited like any note.
2. **New note from a template:** from the new-note button's menu, File › New Note from Template, the ⌘K palette (Tauri), ⌥⌘1–⌥⌘9 for the first nine templates, and **New Note from This** on a template.
3. A new note copies the template's body, tags and status, fills in `{{title}}`, `{{date}}`, `{{time}}` and places the cursor at `{{cursor}}`.
4. **Today's Note** (⇧⌘D): opens today's daily note, creating it from the daily template if it doesn't exist.
5. Agents can create notes from a template through MCP.

## Non-goals

- A template language (conditionals, loops, scripts, prompts for values).
- Templates that set the notebook. A new note goes to the selected notebook, as any new note does.
- Template folders or sharing templates between vaults.

## Anti-goals

- Templates must not clutter normal use: they don't appear in notebook lists, Inbox, search results (unless searching inside Templates), backlinks, unlinked mentions, Spotlight, or export.

## Constraints

- Core in Rust, shared by both apps (`crates/core`, `crates/ffi`, Tauri commands). Mac editor from Mac Plan 3; Tauri CodeMirror.
- Notes have `NoteMeta` (title, notebook, tags, status, pinned, trashed, dates, agent).

## Approaches

1. **A template flag on ordinary notes (picked).** `template: bool` on the note; the Templates view lists flagged notes. Syncs, versions, backlinks-exclusion and editing come for free. Cost: every list and search must filter the flag.
2. **A special Templates notebook.** Simple to list, but templates then can't keep their own notebook, and moving a note in or out silently changes what it is.
3. **Template files outside the vault (Settings).** Don't sync, need their own editor. Rejected.

## Design

### Core

- `NoteMeta.template: bool` (serde default false), synced. `set_template(id, bool)`. Notes start as non-templates; "Make Template" / "Stop Using as Template" in the Note menu and the template's banner.
- `list_notes` keeps returning templates, with the flag, because both apps load all notes once and filter views themselves. The apps' filters exclude templates from: All Notes, Inbox, notebook, tag, status and "Edited by agents" views, notebook counts, recent notes (menu bar), `[[` completion and opening a `[[link]]` by title, and Spotlight. Trashed templates do show in Trash, and Empty Trash purges them.
- Core-side searches exclude templates: `search` (both apps and agents' `search_notes`), backlinks and unlinked mentions (whichever of the two features ships second adds the filter), and export. A new query qualifier `template:yes` searches templates only (used by the Mac Templates view's search and the Tauri palette).
- The flag is a column in the search index; adding it rebuilds the index once.
- `new_from_template(template_id, title: Option<String>, notebook_id: Option<String>, date: &str, time: &str, now) -> (note_id, cursor_utf16: Option<u32>)`. The caller (app or MCP host) passes today's local date and time as text, so the core needs no time-zone code:
  - Body = template body with `{{title}}` → title, `{{date}}` → the given date (`YYYY-MM-DD`), `{{time}}` → the given time (`HH:mm`, 24 h), `{{date:FORMAT}}` not supported (left as is). `{{cursor}}` is removed; its first position is returned as the cursor offset. Unknown `{{…}}` stay as written. Placeholders inside code spans and fences are replaced too (templates often contain them there on purpose).
  - Copies tags and status; not pinned; not a template; `created_at = now`.
  - Title: the given title, or the template's title with placeholders filled if none is given (so a template titled `{{date}} standup` works).
- Templates are ordered by title; ⌥⌘1–9 follow that order.

### Today's Note

- Settings › General: "Daily note template" (a template, or "Blank"), default Blank. Stored in the vault (workspace doc, by template note id), so it follows you to other devices and between the Mac and Tauri apps. If that template is trashed, deleted or no longer a template, Today's Note uses Blank and Settings shows "Blank (template missing)".
- ⇧⌘D finds an untrashed, non-template note titled today's `YYYY-MM-DD`; opens it if found (the newest if several), else creates it from the daily template with title `YYYY-MM-DD` in the selected notebook (Inbox if none) and opens it.
- Also in the menu bar extra (Mac) and the ⌘K palette.

### Editor

- In a template, `{{title}}`, `{{date}}`, `{{time}}`, `{{cursor}}` are styled as blue chips (the text stays editable characters). A banner above the title: "This is a template…" with **New Note from This**.
- With the Templates view selected, ⌘N makes a new, empty template (flagged, no notebook). New Note from This and ⇧⌘D used from the Templates view put the new note in Inbox.
- In a new note made from a template, the cursor is placed at the returned offset and the title field is focused if no title was typed.

### Agents (MCP)

- `create_note` gains optional `template` (a template's title, case-insensitive). Unknown template → error listing the template titles. With a template: `title` is still required and fills `{{title}}`; `body`, if given, is added after the template's text; `tags` are added to the template's tags; `status` replaces the template's. `{{cursor}}` is removed.
- `list_templates` returns template titles. `read_note` works on templates; `search_notes` skips them unless the query has `template:yes`.
- Agent-created notes from templates are agent edits as today.

### Tauri

- Templates as a sidebar entry in the tree (searchable from the palette with `template:yes`); the template menu on the new-note button; palette commands "New Note from Template…" and "Today's Note".

## States

- No templates yet: the Templates view shows "Make any note a template from Note › Make Template", and the new-note menu shows only Blank Note and Manage Templates…
- A trashed template disappears from the menu; restoring brings it back.

## Calls made after the builder check

- The apps filter templates out of their own views (they load all notes once); the core filters its searches, with a `template:yes` qualifier to search templates.
- `[[` completion and link opening skip templates.
- ⌘N in the Templates view makes a template; other new notes from there go to Inbox.
- The daily template setting is stored in the vault, by id, and falls back to Blank.
- Callers pass the local date and time as text.
- MCP: body appends, tags add, status replaces.

## Calls made while building

These win over the text above.

- **Every app:** undoing an agent's edit to a template doesn't bring back a reminder or due date the agent removed.
- **New notes:** the "Personal" notebook may be made before the note is saved, so a failed save can leave it empty.
- **New notes:** if the text read from a template's images can't be saved with the note, the note stays and the text is read again.
- **Today's Note:** with a daily template set and no notebook chosen, a blank note goes to Inbox only when that template is here and isn't Personal; a template deleted for good sends it to Personal.
- **Mac, banner:** New Note from This keeps a note from a Personal template in the template's notebook, unless the selected notebook is Personal too. In the menus and with ⌥⌘1–9 a selected notebook wins.
- **Mac, search:** a standing search runs again when you choose another list.
- **Mac:** Pin, Restore, Move to Trash and Make Template in a row's menu act on that row's note.
- **Mac, title:** an undone or redone title is saved as shown.
- **Mac, errors:** when something you asked for fails, an alert says so.
- **Windows and Linux, new-note menu, palette and keys:** a note from a template, and today's note, get no notebook: they land in Unfiled, or in Personal if the template is Personal. Ctrl+N and "New note" in the palette still use the open note's notebook.
- **Windows and Linux, dialogs:** app shortcuts do nothing while Sync, Privacy, Remind Me or Version History is open.
- **iPhone:** templates ship without the iPhone's screens for now; it reads the vault and keeps templates out of its lists, Trash aside.

## Left to the builder

Chip styling details, where the banner sits in each app, palette wording, tests, within the rules above.
