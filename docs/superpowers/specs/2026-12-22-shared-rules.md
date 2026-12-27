# Shared rules for all Waymark designs

Status: approved 2026-12-22 (consistency pass over every design dated 2026-12-20 and 2026-12-22)

Every feature design follows these rules. Where a design says something different, this document wins and the design is read as amended.

## 1. What Waymark is

The user's own daily notes app, replacing Apple Notes on iPhone and Mac, for developers and everyday users alike, with Inkdrop's "notes plus planning" (notebooks as projects, statuses, due dates). Two layers in one app:
- **Everyone (default):** styled-as-you-type writing, checklists, images and text in images, recordings with transcripts, reminders and due dates, locked notes and Personal, iPhone app, sync.
- **Developers (opt-in or out of the way):** Vim, tables/diagrams/math, backlinks, agents over MCP, self-hosted server, export, templates.
Constant for both: local-first, end-to-end encrypted sync, plain Markdown files, open source.

## 2. Build order

1. Sync server (the iPhone syncs only through it).
2. iPhone app.
3. Apple Notes import, with the shared importer foundation and the audio part of the media store (storing and playing recordings).
4. Text in images, recording and transcription (including transcribing imported recordings).
5. Reminders and due dates.
6. Personal and locked notes.
7. Backlinks and version history, templates, tables/diagrams/math, rename links.
8. Inkdrop/Obsidian import, daily journal, properties and views (approved 2026-12-24 and 2026-12-25).
9. PDF highlights, whiteboards, web clipper.
10. Readwise and Zotero, export to PDF/HTML, Vim, Shortcuts actions (widgets need signing), study mode. Highlights, comments, the outline and folding in notes (approved 2026-12-28): the parts for the core, Windows and Linux when there is room, those for the Mac after Vim.
11. AI assistant, then Break Down (it needs the assistant, PDF highlights and whiteboards).
12. Handwriting: iPhone and iPad work, once work on the iPhone app goes on.

Each design's own build-order section orders work inside that feature; where it assumes another feature exists, that piece waits for it.

## 3. Note fields

All live in the note's Loro document (`meta` map unless noted) and sync with it:
- Existing: `title`, `notebook_id`, `tags`, `status`, `pinned`, `trashed`, `created_at`, `updated_at`, `agent`.
- Added by designs: `template` (templates), `source` (importers), `due` (due dates), `reminder` + `reminder_done` + `reminder_snooze` (reminders), `locked` (locked notes), the `media` map (transcripts, image text), the `peers` map (history), the `props` map (properties and views; a change moves `updated_at` and isn't a version), `clip` (web clipper: address, site, time and kind of the page a note was saved from; written once), the `comments` map (comments on words of the note; a change moves `updated_at` and isn't a version, and restoring a version leaves it alone), `completed_at` (daily journal: when the status became Completed). A `reminder_done` entry holds the time Done was pressed; one from before the journal, or written by the app itself, holds `true`. Study answers aren't in the note: they have hidden documents of their own, `study-<month>` (study).
- **Locked notes:** every field above except the body, `media` and history is copied into the plain `locked_notes[id]` record while the note is locked (the personal/locked design's list is extended to all of them: `template`, `source`, `clip`, `due` and the reminder entries included; a record without `clip`, from an older Waymark, never deletes it). Exception: `props` (properties and views) is sealed with the body.
- `updated_at` is the user-visible "edited" time: it moves only for changes to title, body, tags, status, notebook, due or reminder made by a person or agent. Recognised text (`media`), `peers` and import bookkeeping don't move it. Sync keeps its own list of what is unsent. A study review doesn't touch the note.
- **Version history** lists body changes only; changes that touch only metadata, `media` or `peers` are not versions.

## 4. Who sees what

One rule table for every surface. "Yes" means the surface may show or read the note's text.

- **Search inside the app:** normal notes yes; Personal yes; locked: title only; templates only with `template:yes`; Trash only in the Trash view.
- **Daily journal:** as search inside the app, but a locked note shows only as a note with a due date or reminder; its task lines, edits and recordings don't show, also while it is unlocked. Templates and Trash no.
- **Agents (MCP and the agent endpoint):** normal yes; Personal no unless Settings › Agents allows it; locked never; templates only through `list_templates`/`read_note`/`template:yes`; Trash no. Enforced in the core (`tools.rs`).
- **AI assistant:** follows the agents rule, but Personal notes have a setting of their own, per device: never (at first), only to models on this device, or any model.
- **Spotlight:** normal yes; Personal yes; locked no; templates no; Trash no.
- **Shortcuts actions:** normal yes; Personal yes (the user's own automation); locked: title only, never text; templates no; Trash no.
- **Widgets (later):** as Shortcuts, plus the "Show note text in widgets" setting.
- **Automatic export folder:** normal yes; Personal no; locked no; templates no; Trash no.
- **One-off export (PDF/HTML/Markdown):** whatever the user picks; locked only while unlocked and after the confirmation; Trash never.
- **Notifications (reminders):** title and message; locked: title and "Locked note" only.
- **Comments in a note** go where its text goes, with these exceptions: Spotlight and the export folder no; a one-off export by its switch.
- **Backlinks and `[[` completion:** templates and Trash excluded; links out of locked notes not indexed.

## 5. Agent changes

Any change an agent makes is an agent edit: the note gets the agent mark, the review panel lists it, and Undo puts back what was there before. This covers body edits (today), and also status, tags, notebook, due date and reminder changes (the agent-edit record keeps their previous values). Imports are not agent edits.

## 6. Settings: where they're stored

- **Per device** (app preferences, not synced): appearance, editor font and width, Vim on/off, quick-capture shortcut, menu bar icon, Spotlight on/off, export folder location, transcription language, export window options, Touch ID on/off, AI providers and API keys (Keychain).
- **Per vault** (workspace document, synced): daily note template, "Let agents see Personal notes", rename-links behaviour, study settings (desired retention, new cards per day, daily notification time), tag colours, notebooks (including Personal).

Mac Settings tabs: General, Editor, Sync, Agents, Assistant, Recording, Study, Spotlight, Export, Reading, Clipper. Tauri uses the same groups in its Settings screen.

## 7. Mac keyboard shortcuts

macOS reserves ⌥⌘D (show/hide the Dock), so no Waymark command uses it.
- ⌘N new note (a template in the Templates view) · ⇧⌘N new window · ⌘T new tab · ⌘W close
- ⌘1–3 headings · ⌘B ⌘I ⌘E ⌘K formatting and link · ⇧⌘L checkbox
- ⌥⌘1–9 new note from template 1–9 · ⇧⌘D Today's Note
- ⌘0 Journal (again: today) · ⌘[ / ⌘] previous / next day in the Journal
- ⇧⌘R Remind Me… · ⇧⌥⌘D Due Date…
- ⌥⌘R record · ⌃⌘L lock now · ⌥⌘Y version history
- ⇧⌘H highlight · ⌥⌘M comment · ⌥⌘. fold / unfold · ⌥⌘← fold all · ⇧⌥⌘← unfold all
- ⌥⌘T insert table · ⌥⌘L line up columns
- ⇧⌘I import · ⇧⌘E export
- ⌃⌘1/2/3 List / Table / Board view · ⌃⌘B new whiteboard (on a board: V H N T S R C F I W tools, ⇧1 fit, ⇧0 100%, ⌘G section, ⌘D duplicate)
- PDF: ⌃⌘H highlight · ⌃⌘N make note (⌥⌃⌘N separate note) · ⌃⌘P highlights panel · ⌃⌘R reading note · ⇧⌘C copy quote with link
- ⇧⌘K clip from URL · ⌥⌘P insert drawing · ⇧⌘J Break Down… · ⌥⌘N new assistant chat
- ⌘J AI assistant · ⌃⌘S sidebar · ⌃⌥Space quick note (global)

## 8. iPhone

The iPhone app gets each feature as it's built, through the shared core and WaymarkKit. To replace Apple Notes it needs, beyond its own design: images with Live Text (VisionKit on iOS), recording with on-device transcription (Speech on iOS), reminders and due dates with local notifications, locked notes with Face ID, Personal. Mac-only stays: Vim, Shortcuts actions, widgets, agents/MCP, importers (import runs on the Mac; notes reach the phone by sync).

## 9. Sync

The user's devices sync through the self-hosted server (the iPhone only through it). Folder sync stays for Mac/Tauri users who want it. Every design's sync rules (locked inner seal, media blobs, study logs) apply to both stores.
