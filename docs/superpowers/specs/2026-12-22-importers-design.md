# Importers (Inkdrop, Obsidian, Markdown): design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockup: Waymark mockup canvas, board MacImport ("Import, templates and tables" row), approved 2026-12-22.
Corrected 2026-12-25 for what was built since (the Apple Notes import, recordings, note links, history, Settings), together with `../plans/2026-12-25-importers-plan.md`.

## Intent and why

Win Inkdrop and Obsidian users at launch. Switching cost is the main thing stopping them: if their notebooks, tags, statuses, images and links don't come across, they won't move. Today only the Mac app imports: Apple Notes, a folder of Markdown files, and loose `.md`/`.txt` files (title from the first heading, nothing else kept). The Tauri app can't import at all.

## Goals

1. **Inkdrop:** import everything through Inkdrop's local HTTP server: nested notebooks, tags with colours, statuses, pinned, created/updated dates, images. Fallback: an Inkdrop "Export as Markdown" folder, imported like a Markdown folder.
2. **Obsidian:** pick the vault folder. Subfolders become notebooks, front-matter `tags:` and inline `#tags` become tags, images and `![[embeds]]` become Waymark images or recordings, `[[links]]` open the same notes as before.
3. **Markdown files:** folders on the Mac are built (subfolders become notebooks, front matter, relative image links); the same for loose files and in the Tauri app is new.
4. Safe to run again: a second import adds only notes it hasn't imported before.
5. Same three-step flow (Connect or Choose, Preview, Done) in the Mac app (File › Import…, ⇧⌘I, beside the Apple Notes tab that is there) and the Tauri app (Settings › Import, ⌘K palette).

## Non-goals

- Notion, Evernote, Bear (later). Apple Notes has its own design and is built.
- Two-way sync with Inkdrop or Obsidian, or watching a vault for changes.
- Obsidian plugins' syntax (Dataview, Templater): kept as plain text.
- Non-image attachments: M4A, MP3 and WAV files up to 200 MB become recordings; PDFs and other files are listed under "things to check", not imported, and their link stays in the note.

## Anti-goals

- An import must never change or delete anything in Inkdrop or the Obsidian vault (read-only: only GET requests, only file reads).
- Never overwrite a note that already exists in Waymark.
- A failed import must not leave half-made notes behind: notes are created only once their text and images are ready; a note that fails is listed, not created empty.

## Constraints

- Readers and the writer are in the Rust core (`crates/core/src/import/`, made for Apple Notes) so both apps share them, exposed through `crates/ffi` and Tauri commands. The core has no network: the Inkdrop client is in `crates/runtime`, with the `ureq` that sync uses, for addresses on this computer only.
- Inkdrop local server (developers.inkdrop.app/data-access/local-http-server): turned on in Inkdrop › Preferences › Local Server (Enabled, port default 19840, bind 127.0.0.1, username, password), HTTP Basic auth. Endpoints: `GET /` (`{"version","ok"}`), `GET /notes?limit&skip`, `/books`, `/tags`, `/files` (bare JSON arrays), `GET /file:<id>?attachments=true` (base64 in `_attachments.index.data`). Note `status` values `none|active|onHold|completed|dropped`; images referenced in bodies as `inkdrop://file:<id>`; times in milliseconds.
- Images and recordings go through the existing media store (`add_media`; plain files on this computer, encrypted when synced) and appear as Waymark links; the core's limits apply (images 20 MB, recordings 200 MB).
- Tags are stored lower-cased and trimmed (`update_meta`), so Inkdrop tags differing only in case become one tag; colours are set with `set_tag_color` after the tag exists, and only on tags Waymark didn't have. There is no limit on a tag's length (the mockup's 64 characters).
- Tests never touch the real vault or a real Inkdrop: an in-process fake HTTP server and fixture folders.

## Approaches

For Inkdrop (chosen with the user): (a) **local server, picked**, full fidelity, one-time setup; (b) **Export as Markdown folder**, the fallback, loses what the export loses; (c) reading Inkdrop's PouchDB files directly, rejected as undocumented and fragile.

For the shape of the code: one core `Importer` that turns any source into the same list of `ImportItem`s (notebook path, title, body, tags, status, pinned, dates, images, source id), then one writer that creates them. Sources are three small readers (Inkdrop HTTP, folder of Markdown, single files). Picked over per-source writers so dedupe, image handling and the result report exist once.

## Design

### Source ids and dedupe

- Every note made by an Inkdrop or folder import records where it came from in the note's `source` (built with Apple Notes) (`inkdrop:<note _id>`, `obsidian:<vault name>/<relative path>`, `folder:<folder name>/<relative path>`), synced with the note.
- The workspace doc keeps a synced set of every source id ever imported (built), which survives emptying the Trash. A folder with `.obsidian` in it is a vault, whichever tab it was chosen on. Preview counts notes whose source id is in that set as "already imported"; they are skipped, never updated, so notes you deleted stay deleted.
- Two Macs that import the same source before they sync will both import it (duplicates). Accepted: rare, and visible.
- Loose files (drag and drop, File › Import… with files) keep today's quick path: no preview, straight into the selected notebook (Unfiled in the Tauri app), no dedupe (each drop is deliberate). They now get front matter, tags and relative images handled like folder imports.

### Inkdrop

- Connect: address (default `http://localhost:19840`), username, password. **Continue** calls `GET /`, reads the notes and goes to the preview, which shows "Connected to Inkdrop <version> · N notes found". Errors: can't connect ("Is Inkdrop open with its local server on?"), 401 ("Username or password is wrong"), another program at that address ("Something else answers at this address, not Inkdrop"). Credentials are kept in memory while the import is open, never saved, and in no error.
- Read all pages of `/books`, `/tags`, `/notes` (limit 100, skip until an empty page). Notes in `bookId: "trash"` are skipped unless "Include notes in Inkdrop's Trash" is on (then imported straight into Waymark's Trash). Inkdrop templates (`bookId: "template"`; `/notes` already excludes them) are skipped.
- Each note is created complete in one save (`create_complete_note`), so no empty note is ever stored and the given dates are kept.
- Mapping: books → notebooks by `parentBookId` (same tree); tags → tags with colour mapped to the nearest Waymark tag colour; `status` `none` → no status, `onHold` → On hold, others by name; `pinned`; `createdAt/updatedAt` (ms → Waymark time) when "Keep created and edited dates" is on.
- Images: every `inkdrop://file:<id>` in a body is fetched once (`GET /file:<id>?attachments=true`), stored, and the link rewritten. An image Inkdrop doesn't have, or that is refused, keeps the original link and adds an issue. If Inkdrop itself no longer answers, the import stops before that note, so a second run brings it with its images. Links to notes (`inkdrop://note/<id>`) become `[[Title]]`.

### Obsidian vault and Markdown folders

- Walk the folder; skip `.obsidian/`, `.trash/`, dotfiles and anything that isn't `.md`/`.markdown`/`.txt`. Folders → notebooks (same nesting).
- Title: front-matter `title:`, else the file name without extension (Obsidian's rule); the first `# heading` is used only for loose `.md` files, as today.
- Front matter is removed from the body; `tags:` (list or comma string) read from it; inline `#tags` outside code, links and URLs become tags too (a heading's own `#` isn't one). All other keys, `aliases` too, stay as a fenced `yaml` block at the top so nothing is lost. Text that starts with `---` but holds no front matter is left as it is.
- Images: `![[name.png]]` and `![alt](relative/path.png)` resolved like Obsidian (same folder, then vault-wide by file name); stored and rewritten. `![[Other note]]` (note embeds) become `[[Other note]]` links. Missing files → issue, and the link stays as written.
- Dates from file creation and modification times when "Keep dates" is on.
- `[[Title]]` opens the note with that title in Waymark (built), so a link by file name or path is rewritten when the note's title is another (front-matter `title:`, `[[folder/Note]]`). Titles never change on import: Waymark allows two notes with one title. `[[Note|alias]]` and `[[Note#Heading]]` stay as text: Waymark doesn't resolve them.

### Preview and result

- Preview: counts of notes, notebooks, tags, images; already-imported count; where notebooks go: inside a new notebook named "From Inkdrop" / "From <vault name>" (default) or at the top level (merging into existing notebooks with the same name); "Keep created and edited dates" (on); Inkdrop only: "Include notes in Inkdrop's Trash (N)" (off).
- Import runs off the main thread with a progress bar and Cancel. Cancel stops before the next note; notes already made stay (and are skipped next time).
- Done: "Imported N new notes …", plus "Things to check": each issue with the note's name and an Open button. Kinds: image not found or failed, image over 20 MB skipped, attachment not imported, file not UTF-8 skipped, file over 10 MB skipped, tags merged because they differ only in case. The full list is saved as a note in Inbox ("Import log <date>") by itself when there is something to check, so it isn't lost when the sheet closes; "Show Import Log" opens it. If a listed note is Personal, the log goes to Personal too.
- Each imported note's single save is committed with the message `import:inkdrop` / `import:obsidian` / `import:folder`, and version history shows "Imported from Inkdrop". The first version's time is the import time; the note's created and edited dates are Inkdrop's.

### Apps

- Mac: the MacImport sheet; existing drop-on-list and File › Import… for loose files go through the same core reader.
- Tauri: the same three steps as a section of the Settings window, which stays open while an import runs; folder picking through Tauri's dialog plugin.
- Agents: no import tool (out of scope).

## Calls made after the builder check

- Imported source ids live in a synced set in the workspace doc, so emptying the Trash doesn't make them come back.
- Loose-file drops stay quick (no preview, no dedupe) but gain front matter and image handling.
- A one-save "create complete note" core call carries the given dates and avoids empty notes.
- Import is marked with a commit message, which history shows.
- Tag case is lost (Waymark stores tags lower-case); merges are listed under things to check.

## Calls made while building

Each with what it costs.

**Running and stopping**

- The set of imported source ids is saved at most every 5 seconds, on quit and before a sync, not after each note: each save writes the whole workspace. A preview or an import first adds the source of every note in the index, so a crash makes no second copy. *Cost:* after a crash the next import looks at some notes again.
- An import stops when going on would lose something for good: Inkdrop is gone, the source folder is gone, the disk is full. The note at hand isn't made, and the next import starts with it. A file that is really missing or refused is a thing to check, and the note keeps its link. This replaces "a failed fetch keeps the original link". *Cost:* the person presses Import again.
- A note is saved after its images are on disk for good, and a new tag before its note, so a full disk leaves neither half a note nor one that is only in the list. *Cost:* the disk sets the pace, some 10 ms for a short note and 40 ms for one with an image.
- An imported note doesn't stay in memory. The text of the source does, between the preview and the end; images are read one at a time. Limits: 10 MB a file, 1 GB of text, 200,000 files, 64 folder levels. *Cost:* over the limits for a whole folder nothing is imported.
- Cancel waits for the note being written, never for an image. Quitting, or closing the window, ends an import the same way, with its log and without a question. *Cost:* who closes by mistake starts again.
- An import is no rename: a title that isn't the file's name changes links in the notes that come in, never in those that are here, whatever **When renaming a note** says.

**What counts as the same note**

- Two folders with one name are one source. A file moved or renamed comes in again.
- A file that stays out while the note with its id has another created date and another text is listed, first of all, in the preview and at the end; more than ten are one line. The date alone would list a vault copied without its dates, the text alone every note edited since. Nothing is said when the note has the import's own date (Keep dates was off), is deleted or locked, or when only pictures differ. *Cost:* a vault copied without its dates lists the notes edited since: a line too many, never a note too few.
- Source ids are kept and compared in NFC, so an accent in a folder's or file's name is the same on every computer. v0.1.0's ids are given that form at the next import. Of two files in one folder that differ only in the form (Linux and Windows allow it) the second gets an id of its own.
- A folder with `.obsidian` in it is a vault, whichever tab it was chosen on. One that came in as a plain folder before (v0.1.0) counts as imported. *Cost:* one more look for each note.
- Inkdrop's server and its exported folder don't recognise each other's notes. The preview's "same title and date" line is there for every source.
- Loose files have no source id: no preview, and twice makes two notes. They keep the files' dates.
- `import_files` takes only `.md`, `.markdown` and `.txt`, checked in Rust.

**Titles, links, tags, pictures**

- `[[folder/Plan]]` and `[[plan-2024]]` become `[[Title]]` of the note they name, when a link can hold that title. `[Plan](Plan.md)` does if its text is the title or the file name. `[[Note|alias]]` and `[[Note#Heading]]` stay as written. *Cost:* those open nothing.
- A title that several linked notes have is listed.
- An Inkdrop note link becomes `[[Title]]`. *Cost:* its own words are lost.
- Colours are set only on tags Waymark didn't have.
- Of front matter only `title` and `tags` are read. What isn't front matter stays in the text. *Cost:* Waymark's own export, imported again, has its status, pin and dates only in the `yaml` block.
- Alt text is kept, and a caption goes behind it; Obsidian's size (`|300`) isn't kept.
- Of equally near pictures with one name none is taken: the wrong picture is worse than a listed one.
- The Mac converts HEIC, TIFF, BMP and SVG. Windows and Linux convert only the SVGs from Inkdrop. *Cost:* iPhone photos in a vault don't come across there.
- Converted photos keep their full size, unless the JPEG is over 20 MB: then 4096 pixels on the longer side.
- An SVG is drawn by the web view, offline, at twice its size, and the PNG says so (144 dots an inch). One that links to another picture file, or that takes too long, is listed. When the web view doesn't start, all are, at once. *Cost:* a drawing shows twice as large on Windows and Linux.
- A date in the future becomes the time of the import.

**Inkdrop**

- The address must be `http://` on this computer, without a user, path or query. No proxy, no redirects.
- The first request goes without the password, which is sent only after Inkdrop's own answer or a 401. *Cost:* a program on this computer that sits at that address and answers 401 can get it. The README says so.
- The password is in Rust's memory while the import is open, and in the field only until Inkdrop has answered. *Cost:* it is typed again next time.
- **Continue** connects, reads and shows the preview, which says "Connected to Inkdrop 5.11 · 412 notes found". The mockup has that line on Connect.
- An Inkdrop that hangs is noticed after up to 20 seconds, as each file is asked for twice.
- An image is given up only when Inkdrop gives another one after it. Ten in a row, a minute without one, or none at all stop the import before the note is made. The next import goes on without the files that didn't come, and says so.
- A note stops two imports at most, a file three: then the file is listed and not asked for again until Waymark is opened again. *Cost:* a sound image can be missing in the notes that come after that.
- A 403 or a 500 for one file is a bad file; a 404 means Inkdrop doesn't have it. *Cost:* a password changed in the middle is noticed only after ten files.

**Screens**

- The import log goes into Personal unless every note it names is known to be open to agents. *Cost:* it can land there without anything private in it.
- A notebook is matched by its exact name first, then in any case. Of two that match alike the Personal one wins.
- The preview's fourth tile is "already imported", not the mockup's "tags": it says what a second import does.
- With the Trash ticked, the number of new notes can be too high, as nobody knows how many of those are here already. Done has the right one.
- Files dropped on the Mac's list show nothing while they come in.

## Left to the builder

Colour mapping table, progress reporting mechanism, view structure and tests, within the rules above.
