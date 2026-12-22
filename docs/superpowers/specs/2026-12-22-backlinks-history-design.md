# Backlinks and version history: design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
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
- Agent edits are already recorded per note (`AgentEdit`, last 20); history does not depend on them.
- Devices still on an older Waymark keep writing undated changes after this ships.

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

Facts this design has to live with (checked against Loro 1.21 and the current code):
- Every load of a note gets a random Loro peer id, and edits typed against an older base go through a `fork_at` copy with yet another random peer. Reusing a peer id across sessions is unsafe (a restored backup or a copied data folder would reuse op ids), so peers stay random.
- A merged Loro change keeps only its first timestamp, in seconds. Loro never merges changes whose commit messages differ.
- The device id lives in `sync.json` and is empty until the first sync; device names come from sealed sync files.

So:
- **Timestamps:** every note doc (new, loaded, or forked for an edit) calls `set_record_timestamp(true)`. Loro's merge interval stays at its default; grouping is done when history is read.
- **Who:** each note doc gets a `peers` map (peer id → this computer's name, e.g. "MacBook Pro"), written by the core the first time a doc, or a fork of it, writes in a session. It syncs with the note. A few bytes per session per note. Unknown peers (older clients, pre-change history) have no name.
- **Agents:** edits made for an agent (the tool path, and `apply_changes` from the agent endpoint) are committed with the commit message `agent:<name>`, so they never merge with the user's typing and are attributed exactly. `AgentEdit` records are not used for this.
- **Grouping into versions** happens in `history(id)`: all changes, from any peer, sorted by time; a new version starts when the gap to the previous change is over 5 minutes, when the author changes (device or agent), or at a day boundary. Undated changes (older clients) join the next dated change in causal order; undated changes before any dated one form a single "Earlier" version.
- **What a version's text is:** the note as it stood at the end of that version, meaning all changes from any device up to that point (the version vector of every change in it and before it). That is what "the note at 10:15" means to a person, including edits other devices had made by then.
- `history(id) -> Vec<Version>`, newest first, at most 200 (older ones are reached with a `before` cursor: "Show older versions"): `Version { version, at: Option<i64>, device: Option<String>, agent: Option<String>, import: Option<String>, added: u32, removed: u32 }`; `import` is set from an `import:<source>` commit message (see the importers design).
  - `version` is a version token `body_at(version)` accepts.
  - `added/removed` are line counts against the previous version in the list (the one just older).
- `restore(id, version)`: sets the body to `body_at(version)` as one new edit by this device. Today's text stays as the version before it; edits made since (on any device) are dropped from the current text but stay in history. Title, tags and status are untouched.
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

## Calls made after the builder check

- Peers stay random; device names travel in a per-note `peers` map instead (no device id needed, works in vaults that never synced).
- Agent versions are marked by commit message, not by matching `AgentEdit` times.
- Versions are grouped when history is read (5-minute gap, author change, day boundary), not by Loro's merge interval, so the editor's fork path doesn't fragment the list.
- A version's text includes every device's edits up to that time; restoring drops later edits from the current text only.
- Undated changes from older clients fold into the next dated version.

## Left to the builder

Snippet cutting details, exact FTS query form, how the index version bump triggers the rebuild, the Swift and Solid view structure, and test layout, within the rules above.
