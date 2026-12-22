# Backlinks and version history: design

Status: draft, awaiting approval
Mockups: Waymark mockup canvas, row "Backlinks and version history" (boards MacBacklinks, MacHistory), approved 2026-12-22.

## Intent and why

Waymark notes already link to each other with `[[Title]]`, but a note can't tell you who links to it, and the core keeps every past edit (Loro) without any way to see or bring one back. Both are things developers expect from a notes app (Obsidian, Bear, Inkdrop), and both mostly reuse data Waymark already has. Version history also backs up the agent story: whatever an agent or a sync did, you can see the older text and restore it.

## Goals

1. **Backlinks:** every note shows the notes that link to it with `[[its title]]`, each with its notebook, date and the sentence holding the link. Clicking one opens that note.
2. **Unlinked mentions:** under the backlinks, notes that contain the title as plain text. A **Link** button turns the first such mention in that note into `[[Title]]`.
3. **Version history:** a list of a note's past versions, newest first, grouped by day, each with time, who made it and how many lines changed. Picking one shows that version's text, with what has changed since highlighted. **Restore This Version** makes the old text current as a new version; **Copy Text** copies it.
4. Both in the Mac app and the Tauri app, built once in the Rust core.

## Non-goals

- Updating links when a note is renamed (later; a renamed note's old links just stop showing as backlinks).
- Backlinks to headings or blocks (`[[Note#Heading]]`), aliases, a graph view.
- Restoring a deleted note from history (Trash already covers it), or history of title, tags and status (body text only).
- Per-keystroke history, branching, or comparing two arbitrary old versions.

## Anti-goals

- Restoring must never lose text: today's text always stays as a version you can go back to.
- History must not make notes or sync files noticeably larger, or make typing slower.
- Backlinks must not slow typing or opening a note in a vault of 10,000 notes.

## Constraints

- Core in Rust (`crates/core`), exposed to Swift through `crates/ffi` (UniFFI) and to the Tauri app through its commands. Same rules as before: UTF-16 offsets, the `vault.lock` single writer, tests never touch the real vault.
- Loro 1.21 is the note format. Notes written before this change have no timestamps in their history.
- Mac: macOS 15+, SwiftUI/AppKit, the styled TextKit 2 editor from Mac Plan 3. Tauri: SolidJS + CodeMirror.
- Agent edits are already recorded per note (`AgentEdit`, last 20).

## Approaches

1. **Core-backed index and Loro history (picked).** Links go in a new `links` table in the existing SQLite index, filled whenever a note is indexed. History reads Loro's own change list, which Waymark starts timestamping. Both apps call the same core functions. Cost: a small index migration, and older notes show their pre-change history as one undated "Earlier" entry.
2. **Each app parses links and keeps snapshots itself.** Swift and TypeScript already find `[[…]]` for styling. Cost: two copies of the logic that drift, snapshots double storage, and agent and sync edits made while an app is closed are missed.
3. **Separate snapshot files per note in the vault.** Simple to list. Cost: duplicates what Loro already stores, makes sync bigger, and needs its own pruning.

Picked 1: the data is already there; only the core needs to learn to read it.

## Design

### Links (core)

- A link is `[[text]]` in the body, same pattern the Mac styler uses (`\[\[([^\[\]\n]+?)\]\]`), outside code spans and fenced code blocks. The target is matched to a note title ignoring case and surrounding spaces; trashed notes are neither sources nor targets.
- New index table `links(src TEXT, target TEXT)` with `target` stored lower-cased; rows for a note are replaced every time it's upserted, and removed when it's trashed or purged. The index rebuild fills it for existing vaults on first open (it's derived data; the index version bumps).
- `backlinks(id) -> Vec<Backlink>`: notes (not the note itself) that link to its current title. `Backlink { id, title, notebook_id, updated_at, before, hit, after }`, where `before/hit/after` is the line holding the first link, cut to about 160 characters around it.
- `unlinked_mentions(id) -> Vec<Backlink>`: notes whose body contains the title as a whole phrase (FTS5 phrase query, then confirmed case-insensitively on the text), excluding notes already in `backlinks` and the note itself. Titles shorter than 3 characters return nothing (too noisy).
- `link_mention(src_id, target_id) -> bool`: wraps the first plain mention of the target's title in `src` as `[[Title]]` (keeping the mention's own spelling inside the brackets), as one normal edit. False if the mention is gone.

### History (core)

- New notes and every note loaded for writing call `set_record_timestamp(true)` and a change merge interval of 5 minutes, so one "version" is a run of edits by one device with no gap over 5 minutes.
- Each device writes with a stable Loro peer id derived from its device id (already in the vault), so a change can be traced to a device name. The `vault.lock` guarantees only one writer per device at a time.
- `history(id) -> Vec<Version>`, newest first, at most 200: `Version { version, at: Option<i64>, device: Option<String>, agent: Option<String>, added: u32, removed: u32 }`.
  - `version` is the existing version token (frontiers), so `body_at(version)` already returns its text.
  - `at` is the change's timestamp; `None` for history from before this change, which is shown as one "Earlier" entry.
  - `device` is the device name for that peer (from the vault's device list); `None` if unknown.
  - `agent` is set when an `AgentEdit` record of this note falls inside that version's time span.
  - `added/removed` are line counts against the version before it.
- `restore(id, version)`: sets the body to `body_at(version)` as a new edit (today's text stays as the version before it). Title, tags and status are untouched. Restoring clears no agent marks by itself; if the restored text drops an agent's lines, their tints go away as with any edit.
- Diff for the right pane: `diff_lines(old, new) -> Vec<DiffLine { kind: same|added|removed, text }>`, line-based, in the core so both apps show the same thing. "Highlight changes since this version" compares the chosen version with the current text.

### Mac app

- **Backlinks** section at the bottom of the editor, after the note's text, as in the MacBacklinks board: "Linked from N notes" (collapsible, remembered per window), cards that open the note on click (⌘-click: new tab), then "Mentioned without a link · N" with **Link** buttons. Not part of the note text, not selectable with it, not exported. Hidden when both lists are empty. Refreshed when the note opens and after any library refresh.
- **Version History…** in the Note menu (⌥⌘Y) and the toolbar's More menu opens the sheet from the MacHistory board: version list on the left, the chosen version on the right with the added/removed highlighting (sign plus colour plus strikethrough), the "Highlight changes" checkbox, and Copy Text / Done / Restore This Version. Restore asks nothing more (it can be undone with ⌘Z in the editor, and the old text stays in history), closes the sheet, and selects nothing else.
- Agent versions show the agent's mark (amber, the one place amber is used besides the agent bar).

### Tauri app

- Backlinks and mentions as a section in the right info panel, under the outline, same content and Link button.
- Version history as a modal dialog with the same layout, opened from the ⌘K palette and the note's menu.

## States

- No backlinks and no mentions: the section is hidden (Mac) or says "No notes link here yet" (Tauri panel).
- History with only one version: the list shows it and Restore is disabled.
- Pre-change notes: an "Earlier" entry with no time or device.
- The note changes (sync or agent) while the history sheet is open: the list refreshes; the chosen version stays chosen.

## Left to the builder

Snippet cutting details, exact FTS query form, how the index version bump triggers the rebuild, the Swift and Solid view structure, and test layout, within the rules above.
