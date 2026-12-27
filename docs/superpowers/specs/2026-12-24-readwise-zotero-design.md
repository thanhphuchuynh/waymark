# Readwise and Zotero sync: design

Status: approved 2026-12-25 (Claude's calls under delegation, 2026-12-24). Corrected 2026-12-26 with its plan, `../plans/2026-12-26-readwise-zotero-plan.md`; see "Changed with the plan" at the end.
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.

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

- **Source ids** on the note (`source`, from the importers design): `readwise:<user_book_id>` and `zotero:<item key>`. The core writes these notes with `create_complete_note`, so they are also in the workspace's `imported_sources` set. A note is found by its `source` in the index; there is no second list.
- **Workspace document** (synced, per vault) gets a `reading` map with two entries per service:
  - `notebook`: where new notes go. Default: a top-level notebook named "Readwise" or "Zotero", made on the first sync. If the user deletes it, the next sync makes it again by name, Personal again if it was.
  - `runner`: the one computer that checks every hour.
- **`reading.json` in the data folder** (per device, never synced, no token): connected or not, the date or library version of the last complete run, the ids of books that wait, the last run's result, and for Zotero the user ID and name.
  - The date moves only after a run completes. A run that fails half way is simply done again; the highlight map below makes that safe.
- **Note document** gets one meta value `reading` (shared rules §3 field list is extended with it) and a root map `reading_seen`:
  - `reading`: `service`, `id`, `author`, `url` (source URL), `category` (Readwise) or `year` and `citekey` (Zotero). The link (`https://readwise.io/bookreview/<id>` or `zotero://select/library/items/<key>`) is built from the id.
  - `reading_seen`: highlight or annotation id → a short hash of its text and note, saved together with the text.
  - `tail`, in the same map: the date and a hash of the last block the sync appended (see below).
  - This is import bookkeeping: it doesn't move `updated_at` (shared rules §3) and isn't a version in history.
- **Locked notes:** `reading` (not `reading_seen`) is copied into the plain `locked_notes[id]` record like the other fields, so the note's header card still shows the author and link.

### Note format

Title: the book or item title. The header facts (author, category or year, citation key, link) are not body text: the editor shows them as a small header card above the body from the `reading` map ("Open in Readwise ↗", "Open in Zotero ↗"). The export folder and one-off Markdown export write them as YAML front matter, so the link back is in the plain file too.

The body starts with `## Highlights` (`## Annotations` for Zotero). Each highlight is a blockquote:

```
> Trying to solve a problem before being taught the solution leads to better learning.
>
> — Location 1,204

Note: this is why I do the ETS practice test first.
```

- Readwise: location as Readwise names it (Location, Page; Time once its unit is known). The highlight's note follows as `Note: …`; highlight tags go on the location line as `#tags`; book tags become Waymark tags only when the note is first made.
- Zotero: `— p. <page label> · <colour name>` (Zotero's eight colours by name). The comment follows as `Comment: …`. Underlines are quotes too. Image and ink annotations become one line: `[Image annotation on p. 11: open in Zotero](zotero://open-pdf/library/items/<attachment key>?annotation=<key>)`. Standalone note annotations become a paragraph with `— p. N`.
- Text from the services is shown as it is: its Markdown is escaped, only web links stay links, pictures become links.
- Order: by location on first import, then as the source returns them. Created and edited dates: the first and last highlight's times.

### Re-sync rules

For each book or item returned by a run:

1. No note recorded for it: create it with all its live highlights.
2. Note recorded and present: for each highlight,
   - id not in `reading_seen` and not deleted: append it;
   - id present with the same hash: nothing;
   - id present, hash changed, not deleted: append it again with `(updated)` after the quote, and store the new hash;
   - deleted at the source: nothing, and deleted ones aren't asked for. The text stays.
3. Appends go at the very end under `## New highlights · 24 Dec 2026` (the date in English). If the note still ends with exactly the block this sync appended earlier the same day (`tail` matches), the new quotes join that section instead of starting another heading.
4. Note in Trash or purged: the book waits, by its id on this device, and is counted in Settings ("2 books have new highlights, but their notes are in the Trash or deleted." · Import Again). After Restore it is fetched in full. Import Again makes new notes for those books.
5. Note locked: if its key is held, the append goes into the sealed body. Else the book waits the same way. The next run after it is unlocked fetches it in full (Readwise export `ids=`, Zotero the item's children); the highlight map makes the full fetch add only what's new.

Each append is one save committed with message `import:readwise` or `import:zotero`, so version history shows "Imported from Readwise", as it does today. Appends are not agent edits (shared rules §5) and never set the agent mark.

### Readwise

- Connect: paste the access token from readwise.io/access_token. Waymark checks it (`GET /api/v2/auth/`, 204 means good), stores it in the device keychain under the same service the sync key uses (`keyring`, account `readwise`), and shows "Found 214 books and 3,812 highlights." from the counts of `books/` and `highlights/`. Without a keychain the token is kept in memory until Waymark quits. Two buttons: **Import All** and **Only New Highlights** (from now on, per device).
- Fetch: `GET /api/v2/export/?updatedAfter=<date>`, following `nextPageCursor`; the date is the server's clock, less 10 minutes; 429 waits for `Retry-After`; 401 stops with "Readwise rejected the token. Paste a new one." Category `supplementals` (Readwise's samples) is skipped.

### Zotero

- **Local API (Mac, Tauri):** `http://127.0.0.1:23119/api/users/0/…`, GET only. Since Zotero 7. Waymark reads annotations newest first, back to 30 days before the last complete run (Sync Now: all), then their attachment and top-level parent items. Not `since`: an item Zotero hasn't synced yet probably keeps its old version (the plan's probe checks). No key is sent there. If Zotero answers but the local API is off, Settings says "Turn on Zotero › Settings › Advanced › Allow other applications on this computer to communicate with Zotero."
- **Web API:** `https://api.zotero.org/users/<userID>/…` with `Zotero-API-Key`, with `since=<version>`. The key comes from zotero.org/settings/keys (read-only is enough) and tells the user ID (`/keys/current`). The key is in the keychain, the user ID in `reading.json`.
- **Choice:** "Read from" is "Zotero on this Mac when it's open, else the Web API" (default when a key is set) or "Web API only". Without a key and with Zotero closed, the run stops with "Zotero isn't open. Open Zotero or add a Web API key." iPhone has only the Web API.
- Item facts: title, authors, year from `date`, citation key from `citationKey` or else a `Citation Key:` line in Extra (Better BibTeX).
- The `zotero://select` link opens Zotero on Mac and Tauri desktops. On iPhone the card links to `https://www.zotero.org/<username>/items/<key>` instead.

### Schedule

- Mac and Tauri: Sync Now, then hourly while the app is open (a runtime timer, first run a minute after launch); one run per service at a time. Only one computer runs hourly: where Connect or Sync Now was pressed last.
- iPhone: Sync Now only (Settings › Reading, and a ⟳ button in the list header of the Readwise or Zotero notebook).
- Before appending, the device syncs the vault first, so highlights another device already added are seen; if that fails, nothing is appended. Sync Now on two devices within the same seconds can still append one highlight twice: accepted as rare.

### Mac

- New Settings tab **Reading**, after Export (shared rules §6 tab list gains it). Two account cards, each with status (dot, last sync time or the error), Sync Now and Disconnect; rows for Notebook (Change…), Read from (Zotero), the token or key (Replace…), last run ("9 new highlights in 2 notes", Show lists them with Open buttons), and notices (locked notes waiting, books skipped). Footer: which computer checks every hour, "The token is in this Mac's Keychain." No part of the token is shown.
- Disconnect removes the token, the date and the waiting ids; the notes stay. Connecting again asks Import All or Only New, and adds only what's missing.
- File › Sync Reading Highlights (no shortcut). The header card on imported notes.

### iPhone

Settings › Reading with the same two cards in a grouped list. Readwise works fully. Zotero offers only the Web API fields. Header card under the title; tapping the link opens Safari or the Readwise app.

### Tauri

Settings › Reading with the same cards, calling the runtime through Tauri commands; the hourly timer runs in the Rust side. Header card above the editor; its link opens through the opener plugin, called from Rust with the note's id. A `zotero://` link in the text isn't clickable there.

### Agents and MCP

Imported notes are ordinary notes for agents (shared rules §4); `read_note` includes `source` and the `reading` facts, and says that the text comes from elsewhere. No sync or account tool, so agents never touch tokens. Agent edits to imported notes are agent edits as usual.

### Search

Highlights are body text, so they are searched as usual. New filters: `source:readwise`, `source:zotero`, and `cite:<key>` (matches the Zotero citation key).

### Export folder

Imported notes are exported like any normal note, with the `reading` facts as front matter (`author`, `url`, `category` or `year`, `citekey`, `readwise_id` or `zotero_key`, `link`).

### Locked and Personal notes

- Locked: see re-sync rule 5. Nothing from a sync is ever written outside the sealed body, except the facts of its card; the waiting list holds only ids.
- Personal: if the user moves the Readwise notebook (or a note) into Personal, the notes stay Personal and keep receiving appends; agents and the export folder treat them as Personal.

### Sync

Everything two devices must agree on lives in the note documents and the workspace document, so it syncs through the server and folder stores like the rest. Tokens, keys, dates and waiting ids are per device and never synced.

## Left to the builder

- What the plan lists under "Not sure"; its probe answers it.

## Calls made by Claude (not by the user)

- Fetching in `crates/runtime`, formatting and merging in a new core `reading` module, one implementation for all three apps.
- Header facts live in a `reading` meta map shown as a card, not in the body; exports write them as front matter.
- Same-day syncs share one "New highlights" heading only while the note still ends with what the sync wrote.
- Trashed or purged notes are not recreated; their books wait, and Settings offers Import Again.
- Locked notes wait and get a full refetch after unlock.
- Appends don't move the note's edited date (shared rules §3) and show in history as "Imported from Readwise/Zotero".
- First connect asks Import All or Only New Highlights.
- The local Zotero is read by date, the web API by version; no group libraries.
- Readwise supplementals skipped; Zotero image and ink annotations become a link line.
- On iPhone the Zotero link is the zotero.org web page.
- Settings tab named Reading, placed after Export; File › Sync Reading Highlights with no shortcut.
- Vault sync runs before an append, and one computer does the hourly run.
- Search filters `source:` and `cite:`.

## Changed with the plan (2026-12-26)

- **The local Zotero isn't read with `since`** (was: a `local_version` cursor). As far as known without a network, items Zotero hasn't synced keep their old version, for ever without a Zotero account, so new annotations would be missed.
- **Dates, waiting ids and results are per device,** not in the workspace: a synced date could run ahead of notes that never arrive. The workspace keeps the notebook and the one computer that runs hourly, which replaces `devices` and "Also connected on".
- **Books whose note is in the Trash wait** instead of being skipped: what came meanwhile would have been lost after Restore.
- The hash covers the words only (was: also place and colour); the map is a root map of the note, sealed with it.
- Blank lines in the note format: without them Markdown reads place and `Note:` as part of the quote.
- The key tells the Zotero user ID; picture links name the annotation, not a page label; the counts don't come from the export.
- No last four characters of the token, no colour square, no "imported from" in the toolbar, no separate log.
- No entitlement and no ATS entry: requests come from Rust's own sockets, and the Mac app isn't sandboxed.
