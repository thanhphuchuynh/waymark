# Readwise and Zotero sync: design

Status: draft (Claude's calls under delegation, 2026-12-24; awaiting the user's review)
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.

# Readwise and Zotero sync: design

Mockup: Waymark mockup canvas, board MacReadingSync (states Settings, Imported note, Zotero note).

## Why

Heptabase pulls reading highlights in, so what you read sits next to what you write. The user reads books and articles (Readwise) and papers (Zotero) for client work, Waymark (CRDTs, local-first) and English study; today those highlights stay in other apps. In Waymark they become searchable, linkable with `[[...]]` and visible to agents.

## Goals

- Readwise: every book, article, tweet thread and podcast with highlights becomes one Waymark note, kept up to date.
- Zotero: every item with PDF annotations becomes one note, with page numbers, colours and a link back to Zotero.
- Re-sync adds new and changed highlights and never touches text the user wrote or edited.
- Works on Mac, Tauri and iPhone from one implementation.

Non-goals: writing anything back to Readwise or Zotero; Zotero group libraries; importing Zotero notes that are not annotations (child notes), attachments or PDFs; Readwise Reader documents with no highlights; Kindle, Apple Books or Hypothesis directly (Readwise already collects those); a background sync on iPhone.

Anti-goals: a re-sync must never rewrite, reorder or delete a line in an existing note. A deleted highlight at the source must never delete text in Waymark. A token or API key must never be stored in the vault, the sync server or a log.

## Approaches

- (a) **Chosen.** Fetching in `crates/runtime` (it already has `ureq` and `keyring`), and turning highlights into note text in `crates/core` (a new `reading` module, no network). One code path for Mac and iPhone (through `crates/ffi`) and Tauri (through its commands). The core part is plain functions over fetched data, so tests need no network.
- (b) Swift `URLSession` on Apple and Rust on Tauri. Rejected: two implementations of the same merge rules, which is where the bugs would be.
- (c) Reuse the importers pipeline as is (`ImportItem` → `create_complete_note`, skip when the source id was already imported). Rejected as the whole answer: importers skip seen sources and can't append. It is reused for the first creation of each note (one complete save, the `source` field, the commit message).

## Design

### Data model (core and Loro)

- **Source ids** on the note (`source`, from the importers design): `readwise:<user_book_id>` and `zotero:<item key>`. The core writes these notes with `create_complete_note`, so they are also in the workspace's `imported_sources` set.
- **Workspace document** (synced, per vault) gets a `reading` map with one entry per service:
  - `notebook_id`: where new notes go. Default: a top-level notebook named "Readwise" or "Zotero", made on the first sync. If the user deletes it, the next sync makes it again by name.
  - `notes`: source id → note id.
  - Cursors: Readwise `updated_after` (the start time of the last fully successful run); Zotero `local_version` and `web_version` (library versions, kept apart because the local and web libraries number their versions differently).
  - `devices`: device names that have the account connected (for "Also connected on").
  - `last_run`: time, counts, error text, and the notes that got new highlights.
  - Cursors move only after a run completes. A run that fails half way is simply done again; the highlight map below makes that safe.
- **Note document** gets a `reading` meta map (shared rules §3 field list is extended with it):
  - `service`, `id`, `author` (or `authors`), `url` (source URL), `category` (Readwise) or `year` and `citekey` (Zotero), `link` (`https://readwise.io/bookreview/<id>` or `zotero://select/library/items/<key>`).
  - `highlights`: highlight or annotation id → a short hash of its text, note, location and colour.
  - `tail`: the date and a hash of the last block the sync appended (see below).
  - This is import bookkeeping: it doesn't move `updated_at` (shared rules §3) and isn't a version in history.
- **Locked notes:** `reading` (without `highlights` and `tail`) is copied into the plain `locked_notes[id]` record like the other fields, so the note's header card still shows the author and link.

### Note format

Title: the book or item title. The header facts (author, category or year, citation key, link) are not body text: the editor shows them as a small header card above the body from the `reading` map ("Open in Readwise ↗", "Open in Zotero ↗"). The export folder and one-off Markdown export write them as YAML front matter, so the link back is in the plain file too.

The body starts with `## Highlights` (`## Annotations` for Zotero). Each highlight is a blockquote:

```
> Trying to solve a problem before being taught the solution leads to better learning.
> — Location 1,204
Note: this is why I do the ETS practice test first.
```

- Readwise: location as Readwise names it (Location, Page, Time). The highlight's note follows as `Note: …`; highlight tags go on the location line as `#tags`; book tags become Waymark tags only when the note is first made.
- Zotero: `— p. <page label> · <colour name>` (Zotero's eight colours by name); the editor adds a colour square before the quote. The comment follows as `Comment: …`. Underlines are quotes too. Image and ink annotations become one line: `[Image annotation on p. 11: open in Zotero](zotero://open-pdf/library/items/<attachment key>?page=11)`. Standalone note annotations become a paragraph with `— p. N`.
- Order: by location on first import, then as the source returns them. Created and edited dates: the first and last highlight's times.

### Re-sync rules

For each book or item returned by a run:

1. No note recorded for it: create it with all its live highlights.
2. Note recorded and present: for each highlight,
   - id not in `highlights` and not deleted: append it;
   - id present with the same hash: nothing;
   - id present, hash changed, not deleted: append it again with `(updated)` after the quote, and store the new hash;
   - deleted at the source (`is_deleted` in Readwise; in Zotero's deleted list): nothing. The text stays.
3. Appends go at the very end under `## New highlights · 24 Dec 2026` (device language for the date). If the note still ends with exactly the block this sync appended earlier the same day (`tail` matches), the new quotes join that section instead of starting another heading.
4. Note in Trash or purged: the book is skipped and counted in Settings ("2 books skipped because you deleted their note · Import Again"). Import Again forgets the mapping and the highlight ids for those books.
5. Note locked: skipped while locked; its source id goes into a `waiting` set in the workspace. The next run after it is unlocked fetches those books in full (Readwise export `ids=`, Zotero the item's children); the highlight map makes the full fetch add only what's new.

Each append is one save committed with message `import:readwise` or `import:zotero`, so version history (which lists body changes) shows "Highlights from Readwise". Appends are not agent edits (shared rules §5) and never set the agent mark.

### Readwise

- Connect: paste the access token from readwise.io/access_token. Waymark checks it (`GET /api/v2/auth/`, 204 means good), stores it in the device keychain under the same service the sync key uses (`keyring`, account `readwise`), and shows "Found 214 books with 3,812 highlights" from the export's count. Two buttons: **Import All** and **Only New Highlights** (sets the cursor to now).
- Fetch: `GET /api/v2/export/?updatedAfter=<cursor>`, following `nextPageCursor`; 429 waits for `Retry-After`; 401 stops with "Readwise rejected the token. Paste a new one." Category `supplementals` (Readwise's samples) is skipped.

### Zotero

- **Local API (Mac, Tauri):** `http://127.0.0.1:23119/api/users/0/…`, GET only. Waymark reads annotations (`items?itemType=annotation&since=<local_version>`), then their attachment and top-level parent items. If Zotero answers but the local API is off, Settings says "Turn on Zotero › Settings › Advanced › Allow other applications on this computer to communicate with Zotero."
- **Web API:** `https://api.zotero.org/users/<userID>/…` with `Zotero-API-Key`, the same requests with `since=<web_version>`. User ID and key from zotero.org/settings/keys (read-only key is enough). The key is in the keychain; the user ID in the workspace entry.
- **Choice:** "Read from" is "Zotero on this Mac when it's open, else the Web API" (default when a key is set) or "Web API only". Without a key and with Zotero closed, the run stops with "Zotero isn't open. Open Zotero or add a Web API key." iPhone has only the Web API.
- Item facts: title, authors, year from `date`, citation key from `citationKey` or else a `Citation Key:` line in Extra (Better BibTeX).
- The `zotero://select` link opens Zotero on Mac and Tauri desktops. On iPhone the card links to `https://www.zotero.org/<username>/items/<key>` instead.

### Schedule

- Mac and Tauri: Sync Now, then hourly while the app is open (a runtime timer, first run a minute after launch); one run per service at a time.
- iPhone: Sync Now only (Settings › Reading, and a ⟳ button in the list header of the Readwise or Zotero notebook).
- Before appending, the device syncs the vault first, so highlights another device already added are seen. Two devices running before they sync can still both append one highlight: accepted as rare, and "Also connected on" lets the user keep one device.

### Mac

- New Settings tab **Reading**, after Export (shared rules §6 tab list gains it). Two account cards, each with status (dot, last sync time or the error), Sync Now and Disconnect; rows for Notebook (Change…), Read from (Zotero), the token or key (Replace…), last run ("9 new highlights in 2 notes", Show lists them with Open buttons), and notices (locked notes waiting, books skipped). Footer: the schedule, "Tokens stay in this Mac's Keychain", "Also connected on", Last Sync Log…
- Disconnect removes the token and this device from `devices`; notes and cursors stay, so reconnecting continues.
- File › Sync Reading Highlights (no shortcut). The header card on imported notes; "imported from Readwise" in the toolbar.

### iPhone

Settings › Reading with the same two cards in a grouped list. Readwise works fully. Zotero offers only the Web API fields. Header card under the title; tapping the link opens Safari or the Readwise app.

### Tauri

Settings › Reading with the same cards, calling the runtime through Tauri commands; the hourly timer runs in the Rust side. Header card above the editor; `zotero://` links open through the opener plugin.

### Agents and MCP

Imported notes are ordinary notes for agents (shared rules §4); `read_note` includes `source` and the `reading` facts. No sync or account tool, so agents never touch tokens. Agent edits to imported notes are agent edits as usual.

### Search

Highlights are body text, so they are searched as usual. New filters: `source:readwise`, `source:zotero`, and `cite:<key>` (matches the Zotero citation key).

### Export folder

Imported notes are exported like any normal note, with the `reading` facts as front matter (`author`, `url`, `category` or `year`, `citekey`, `readwise_id` or `zotero_key`, `link`).

### Locked and Personal notes

- Locked: see re-sync rule 5. Nothing from a sync is ever written outside the sealed body while the note is locked; the waiting list holds only source ids.
- Personal: if the user moves the Readwise notebook (or a note) into Personal, the notes stay Personal and keep receiving appends; agents and the export folder treat them as Personal.

### Sync

Everything new lives in the note documents and the workspace document, so it syncs through the server and folder stores like the rest. Tokens and keys are per device and never synced.

## Left to the builder

- Exact JSON field mapping, page sizes, and the hash for `highlights` and `tail`.
- Whether the local Zotero API returns `Last-Modified-Version`; if it doesn't, read all annotations each run and let the highlight map dedupe.
- Network entitlements and ATS on Mac and iPhone for `127.0.0.1` and the two APIs.
- Progress reporting for the first big import, and Cancel (stops before the next book; finished books are kept).

## Calls made by Claude (not by the user)

- Fetching in `crates/runtime`, formatting and merging in a new core `reading` module, one implementation for all three apps.
- Header facts live in a `reading` meta map shown as a card, not in the body; exports write them as front matter.
- Same-day syncs share one "New highlights" heading only while the note still ends with what the sync wrote.
- Trashed or purged notes are not recreated; Settings offers Import Again.
- Locked notes wait and get a full refetch after unlock.
- Appends don't move the note's edited date (shared rules §3) and show in history as "Highlights from Readwise/Zotero".
- First connect asks Import All or Only New Highlights.
- Separate Zotero cursors for the local and web APIs; no group libraries.
- Readwise supplementals skipped; Zotero image and ink annotations become a link line.
- On iPhone the Zotero link is the zotero.org web page.
- Settings tab named Reading, placed after Export; File › Sync Reading Highlights with no shortcut.
- Vault sync runs before an append, and "Also connected on" warns about two devices on one account.
- Search filters `source:` and `cite:`.
