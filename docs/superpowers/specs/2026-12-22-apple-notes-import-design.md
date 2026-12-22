# Import from Apple Notes: design

Status: draft, awaiting approval
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Builds on: `2026-12-22-importers-design.md` (the shared `Importer`, `ImportItem`, three-step flow, source ids and dedupe, "things to check").

## Why

The user lives in Apple Notes on iPhone and Mac and is switching to Waymark. Switching only works if every note comes across with its folders, checklists (and which items are ticked), images, tables, attachments and dates. It's step 3 of the build order, right after the server and the iPhone app.

## Goals

- One import on the Mac brings across all notes from Apple Notes' iCloud and On My Mac accounts.
- Folders become notebooks (same nesting); pinned stays pinned; created and modified dates are kept; Notes `#tags` become tags.
- Formatting becomes Markdown: titles and headings, bold, italic, strikethrough, lists, checklists with their ticked state, quotes, monospaced blocks, links, tables.
- Photos, scans and drawings become images; audio becomes recordings (once the media store accepts audio); other files are listed under things to check.
- Safe to run again: only notes not imported before are added.
- A fallback for when reading the database fails: import a folder of Markdown exported by Notes itself.

## Non-goals

- Two-way sync with Apple Notes, or keeping them in step after the import.
- Notes locked with a password in Apple Notes (skipped and listed; unlock them in Notes first).
- Notes that exist only on an iPhone ("On My iPhone"): the Mac doesn't have them; move them to iCloud first (the Connect step says so).
- Importing on Windows, Linux or iPhone. Imported notes reach the phone by sync.
- Apple Notes' own audio transcripts (Waymark transcribes the recording again on the Mac).
- Shared-note collaborators or comments (the note imports as your own copy).

## Anti-goals

- Never write to Apple Notes' data: the database is copied and read from the copy.
- Never create half-made notes (importers rule).
- No silent loss: anything that couldn't be converted (an unknown attachment kind, a table that failed, a locked note) is listed under things to check with the note's name.

## Approaches

The user chose (a) with (b) as the fallback.
- (a) **Read the Notes database directly** (`NoteStore.sqlite` and its media folders), as Obsidian's official Importer plugin does. The only way to get folders and ticked checklist items. Cost: the format isn't documented by Apple and may change with macOS updates, and Waymark needs permission to read Notes' data.
- (b) **Notes' own File › Export as › Markdown** (macOS 26 and later), then a folder import. Official and stable, but per selection, and folders and checklist state may be lost.
- (c) AppleScript: loses checklist state, images and attachments. Rejected.

## Design

### Where the data is, and permission

- Notes keeps everything in `~/Library/Group Containers/group.com.apple.notes/`: `NoteStore.sqlite` (with `-wal` and `-shm`), and attachment files under `Accounts/<account id>/Media/`, `FallbackImages/`, `FallbackPDFs/` and `Previews/`.
- macOS protects another app's container. The Connect step reads it; if macOS refuses (the "access data from other apps" prompt was declined, or the system wants Full Disk Access), it shows how to allow it: a button that opens System Settings › Privacy & Security at the right pane, and "Try Again". The unsigned app may be asked again after updates (known limit).
- The three database files are copied to a temp folder first and opened read-only from the copy, so Notes keeps running untouched and a half-written WAL can't confuse the reader. Attachment files are read in place, read-only.

### Reading the database (core, `import/apple_notes.rs`)

- New core dependencies: `prost` (protobuf) and `flate2` (gzip). SQLite is already there.
- **Accounts and folders:** from the cloud-syncing-object table: accounts (iCloud, On My Mac), folders with their parent folder. Smart folders (saved searches) and "Recently Deleted" are skipped; Recently Deleted can be included with "Include Recently Deleted (N)" (then imported into Waymark's Trash), as with Inkdrop's Trash.
- **Notes:** id (`ZIDENTIFIER`, a UUID), folder, pinned, created and modified dates (Core Data dates: seconds since 2001-01-01), password-protected flag (skip), and the note body: gzip-compressed protobuf (`ZICNOTEDATA.ZDATA`). The body protobuf gives the text plus attribute runs (paragraph style, font weight, strike, link, attachment info).
- **Version check:** the reader recognises the protobuf fields it knows. If a note's body has none of them or fails to decode, that note goes to things to check; if most notes fail, Connect says "This version of Apple Notes isn't supported yet. Use Export as Markdown instead" and offers the fallback (below).

### Converting to Markdown

- **Title:** Apple Notes' first line. It becomes the Waymark title and is removed from the body.
- **Paragraph styles:** Title → `#`, Heading → `##`, Subheading → `###`, monospaced → a fenced code block (consecutive lines joined), bulleted / dashed → `- `, numbered → `1. `, checklist → `- [ ]` or `- [x]` from the item's done flag, block quote → `> `, with indent levels kept as nested lists.
- **Inline:** bold `**`, italic `*`, strikethrough `~~`, underline kept as plain text (Markdown has none), links → `[text](url)`. Links to other notes (`applenotes:note/<id>`) → `[[Title]]` of that note when it's imported too, else plain text.
- **Hashtags** (`#tag` tokens Notes recognises) → Waymark tags; the text stays in the body.
- **Tables** (embedded `com.apple.notes.table` objects) → GFM tables, cell text with inline styles; merged or empty structures that can't map → the table's text as lines plus an issue.
- **Attachments** (the U+FFFC character with its attachment id):
  - Photos and images → stored in the media store, `![](wm-img://…)`.
  - Scans (`com.apple.paper.doc.scan`) → one image per page, from the scan's cropped page images.
  - Drawings and handwriting (`com.apple.drawing`, `com.apple.paper`) → their fallback PNG image.
  - Audio (m4a, recorded in Notes) → a recording `![name](wm-audio://…)` and transcribed on the Mac after the import (personal/locked/audio design). Until audio support exists, listed under things to check.
  - URL previews → a plain link.
  - PDFs and other files → things to check ("PDF not imported: Lease.pdf"), as the importers design does for non-image attachments.
- Images over the media store's limit are skipped with an issue, as in the importers design.

### Flow (Mac)

- File › Import… (⇧⌘I) gains an **Apple Notes** tab next to Inkdrop, Obsidian vault and Markdown files, first in the list.
- **Connect:** "Reads your notes from Apple Notes on this Mac. Notes only on your iPhone need to be in iCloud first." Shows accounts found and note counts, or the permission help.
- **Preview** (as importers): notes, notebooks, images, recordings, tags; already imported; locked notes skipped (N); where notebooks go: inside "From Apple Notes" (default) or the top level; Keep dates (on); Include Recently Deleted (off). One notebook per account only if there's more than one account ("iCloud", "On My Mac").
- **Done:** "Imported N notes", things to check (locked notes skipped, PDFs not imported, failed tables, unsupported notes), Show Import Log.
- Each note's single save carries the commit message `import:applenotes`; source id `applenotes:<note UUID>`, so a second run adds only new notes.

### Fallback: Notes' Markdown export

- Shown in Connect when reading fails, and always as a link: "Or import notes you exported with File › Export as › Markdown".
- Imports the chosen folder through the existing Markdown-folder reader, with Apple-specific cleanup: the title from the file name, attachments from the folder Notes writes next to each file, checklist lines as written. Source ids are `folder:` ids (importers rule), so this path and the database path can't see each other's notes as duplicates; Preview warns if a note with the same title and created date already exists in Waymark.

## Constraints

- macOS only (the Mac app, and the Tauri app on macOS through the same core call).
- Tests use fixture databases made from a test Notes account (committed, small, no personal data) and never read the real Notes container.
- Reading must work on the macOS versions the Mac app supports (15 and later); each supported version gets a fixture.

## Left to the builder

- The exact protobuf message definitions (start from the published community schemas Obsidian's Importer uses, checked against the fixtures).
- How consecutive monospaced lines and nested lists are joined.
- Progress reporting granularity.
