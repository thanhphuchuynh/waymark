# Templates and Today's Note: design

Status: draft, awaiting approval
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
- Every listing (`list_notes`, Inbox, notebook views, search, backlinks, mentions, Spotlight, export, agents' `search_notes`) excludes templates, except the Templates view and an explicit `template: true` filter.
- `new_from_template(template_id, title, notebook_id: Option<String>, now) -> (note_id, cursor_utf16: Option<u32>)`:
  - Body = template body with `{{title}}` → title, `{{date}}` → `YYYY-MM-DD` (local), `{{time}}` → `HH:mm` (local, 24 h), `{{date:FORMAT}}` not supported (left as is). `{{cursor}}` is removed; its first position is returned as the cursor offset. Unknown `{{…}}` stay as written. Placeholders inside code spans and fences are replaced too (templates often contain them there on purpose).
  - Copies tags and status; not pinned; not a template; `created_at = now`.
  - Title: the given title, or the template's title with placeholders filled if none is given (so a template titled `{{date}} standup` works).
- Templates are ordered by title; ⌥⌘1–9 follow that order.

### Today's Note

- Settings › General: "Daily note template" (a template, or "Blank"), default Blank.
- ⇧⌘D finds an untrashed, non-template note titled today's `YYYY-MM-DD`; opens it if found (the newest if several), else creates it from the daily template with title `YYYY-MM-DD` in the selected notebook (Inbox if none) and opens it.
- Also in the menu bar extra (Mac) and the ⌘K palette.

### Editor

- In a template, `{{title}}`, `{{date}}`, `{{time}}`, `{{cursor}}` are styled as blue chips (the text stays editable characters). A banner above the title: "This is a template…" with **New Note from This**.
- In a new note made from a template, the cursor is placed at the returned offset and the title field is focused if no title was typed.

### Agents (MCP)

- `create_note` gains optional `template` (a template's title, case-insensitive). Unknown template → error listing the template titles. `list_templates` tool returns their titles. Agent-created notes from templates are agent edits as today.

### Tauri

- Templates as a sidebar entry in the tree; the template menu on the new-note button; palette commands "New Note from Template…" and "Today's Note".

## States

- No templates yet: the Templates view shows "Make any note a template from Note › Make Template", and the new-note menu shows only Blank Note and Manage Templates…
- A trashed template disappears from the menu; restoring brings it back.

## Left to the builder

Chip styling details, where the banner sits in each app, palette wording, tests, within the rules above.
