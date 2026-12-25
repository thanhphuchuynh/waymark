# notedrive: architecture and UI/UX design

Dec 15, 2026 @Thanh Phuc

notedrive is the home where your thoughts and decisions accumulate, across AI agents and sessions: a notes app for anyone who writes, from developers to UI/UX designers to students. It is one Tauri 2 app: a Rust core owns storage, search and sync, and one web UI (Svelte 5 + CodeMirror 6) draws the screens on macOS, Windows, Linux, iOS and Android. Sync uses option 3: a local database plus CRDT sync files, kept on notedrive Cloud (an optional subscription) or on storage the user already has. The other two options stay in the comparison below for reference.

## Product focus

notedrive is the home where your thoughts and decisions accumulate, across AI agents and sessions. People and their AI agents write into the same notes, so a decision made in one chat or coding session is still there for the next one.

Four things carry that promise:

- **Shared context through an MCP server:** Claude Code and other agents can search, read, write and edit your notes, with guards you control.
- **Encrypted sync:** the same notes on every device, encrypted before they leave it.
- **Every platform:** macOS, Windows, Linux first, then iOS and Android.
- **Plugins and themes:** full plugins that add features, and themes that change the look, both running in a sandbox.

## Who it is for

notedrive is for anyone who keeps notes, not only developers. Every note is plain Markdown underneath, so each group can work the way it likes.

| Who | What they write | What they need from notedrive |
| --- | --- | --- |
| UI/UX designers | User research, design critiques, specs, meeting notes | A visual editor, pasted screenshots, templates, a clean look |
| Developers | Code notes, task lists, decisions | Raw Markdown, code blocks, Vim keys, search qualifiers, MCP for agents |
| Writers, students, everyone else | Drafts, study notes, journals | No Markdown knowledge needed, simple sync, easy reading on the phone |

Five design rules follow from this:

- **Write mode by default:** you see formatted text and use a toolbar; Markdown symbols appear only on the line you are editing. Source mode shows raw Markdown for people who want it.
- **No jargon on screen:** sync offers notedrive Cloud (a paid subscription with one sign-in) first, then Google Drive, Dropbox, iCloud and GitHub by name; WebDAV and S3 sit under Advanced.
- **Images are first-class:** paste or drag a screenshot and it shows in the note.
- **Never a blank start:** templates and a guided first launch.
- **Power features stay, but quietly:** Vim mode, search qualifiers and the MCP server live in Settings and the command palette, out of the way.

**One friendly app for everyone.** Developers and non-developers get the same screens, wording and defaults; there is no separate developer version. Developer extras (Vim mode, search qualifiers, the MCP server) are switches in Settings, off by default, and turning them on adds to the screens without changing them.

## Scope of version 1

Version 1 is a desktop notes app that people and their AI agents share, with plain Markdown underneath. This scope was agreed on Dec 15.

- **In v1:** the desktop app (macOS, Windows, Linux), the two-column layout, Write mode and Markdown (Source) mode, notebooks, tags, search, import from Markdown folders and Obsidian, and the MCP server with read, write and edit access for agents.
- **Small pieces that ride along in v1 (my call, where they are cheap):** statuses, pinned notes, trash, autosave, pasted images, templates and export to .md files.
- **Later, in this order:** sync, phone apps, the other two layouts, full plugins and themes (sandboxed), notedrive Cloud.
- **After that:** more importers (Notion, Bear, Apple Notes, Evernote), a revision history screen, web clipper, share links, PDF and other file attachments.
- **Not planned:** a storage format other than Markdown, a web app.

## Architecture at a glance

The web view only draws the UI. Every read and write goes through a Tauri command into Rust, so Rust is the single source of truth on every platform.

```
+------------------------------ Tauri 2 app ------------------------------+
|  WebView: TypeScript + Svelte 5                                          |
|  [ Sidebar ] [ Note list ] [ CodeMirror 6 editor ] [ Preview ]           |
|        |  invoke('save_note', ...)          ^  events: note-changed,     |
|        v                                    |          sync-status       |
+--------------------------------------------------------------------------+
|  Rust: app/src-tauri  (thin command layer, menus, tray, mobile entry)    |
|        |                                                                 |
|        v                                                                 |
|  nd-core  (NoteService, NotebookService, SearchService, event bus)       |
|     |            |              |              |                         |
|  nd-store     nd-search     nd-sync        nd-mcp (desktop only)         |
|  (SQLite)     (FTS5)        |   |                                        |
|                             | nd-crypto                                  |
|                             v                                            |
|                  sync target: CRDT files: Google Drive, Dropbox, etc.    |
+--------------------------------------------------------------------------+
```

Two traits keep the design open: `Store` (where notes live) and `SyncBackend` (how they move between devices). The UI and the services never know which sync option is behind them.

## Rust workspace

One Cargo workspace with small crates, so each part can be tested without the app.

| Crate | Job |
| --- | --- |
| nd-model | Types: Note, Notebook, Tag, Status, ids (ULID), serde |
| nd-store | SQLite with rusqlite: migrations, CRUD, trash, revisions |
| nd-search | FTS5 index and the query parser for `book:` `tag:` `status:` `title:` `body:` |
| nd-markdown | Reads frontmatter, title, `[[links]]` and task counts from a note body |
| nd-crypto | Encryption (XChaCha20-Poly1305), key from passphrase with Argon2id, key kept in the OS keychain |
| nd-sync | The `SyncBackend` trait and the chosen backend |
| nd-core | The service API used by both the Tauri commands and the MCP server |
| nd-mcp | MCP server so Claude Code and other agents can read and write notes (desktop, in v1) |
| app/src-tauri | Tauri commands, windows, menus, tray, deep links |

```
notedrive/
  Cargo.toml            (workspace)
  crates/
    nd-model/  nd-store/  nd-search/  nd-markdown/
    nd-crypto/ nd-sync/   nd-core/    nd-mcp/
  app/
    src-tauri/          (Rust: main.rs, commands.rs, lib.rs for mobile)
    src/                (Svelte: screens, components, stores, editor/)
```

Preview HTML is rendered in the web view (markdown-it, Shiki for code, KaTeX, Mermaid loaded only when used, DOMPurify to clean it). Those libraries are JavaScript anyway, and rendering there keeps typing fast. Rust only parses what it needs for search and links.

## Data model

SQLite holds every note, whichever sync option you pick. With option 1 it is a cache rebuilt from files; with options 2 and 3 it is the real store.

```sql
notebooks (id TEXT PRIMARY KEY, parent_id TEXT NULL, name TEXT, icon TEXT,
           sort INTEGER, updated_at INTEGER)
notes     (id TEXT PRIMARY KEY, notebook_id TEXT, title TEXT, body TEXT,
           status TEXT,          -- none | active | on_hold | completed | dropped
           pinned INTEGER, created_at INTEGER, updated_at INTEGER,
           deleted_at INTEGER NULL)   -- not null = in trash
tags      (id TEXT PRIMARY KEY, name TEXT UNIQUE, color TEXT)
note_tags (note_id TEXT, tag_id TEXT)
links     (from_id TEXT, to_id TEXT)  -- [[note links]] and backlinks
revisions (note_id TEXT, created_at INTEGER, body TEXT)
notes_fts USING fts5(title, body, content='notes')  -- search index
```

- **Title:** taken from the first `# heading` of the body, so there is no separate title field to edit.
- **Notebooks:** nested by `parent_id`, any depth. Deleting a notebook moves its notes to trash.
- **Revisions:** a snapshot at most every 5 minutes while editing, the last 50 kept per note.
- **Search:** `tag:rust status:active \"error handling\" -draft` becomes a SQL filter plus an FTS5 MATCH. Results are ranked with bm25 and pinned notes come first.

Two more pieces serve the wider audience. Pasted images go in `attachments (id, note_id, mime, bytes, hash)` and sync like notes. Templates are ordinary notes in a Templates notebook, so they sync and search like any other note.

## How an edit moves through the app

1. You type in CodeMirror; the UI waits 500 ms after the last key.
2. The UI calls `save_note(id, body, base_rev)`.
3. Rust writes in one transaction: the note row, the FTS index (by triggers), a revision when due, and the sync change (a log row or a CRDT update).
4. Rust sends a `note-changed` event; the note list updates the title, snippet and time.
5. The sync worker sends the change in the background and later pulls changes from other devices, which arrive as the same `note-changed` event.

If `base_rev` no longer matches (the note changed on another device while you typed), the CRDT merges both edits, so nothing is lost and there is no conflict screen.

## Frontend

- **Framework:** Svelte 5 with TypeScript. It is small and simple, which suits mobile web views. Solid would work just as well.
- **State:** stores that mirror Rust: the sidebar tree, the current filter, the note list (virtual scrolling for thousands of notes), and the open note.
- **Editor modes:** one CodeMirror 6 editor with two modes over the same Markdown. Write mode hides Markdown symbols except on the line you are editing, and shows headings, bold, lists, checkboxes, links and images as formatted text (live preview built with CodeMirror decorations). Source mode shows raw Markdown. Tables show as a grid in Write mode and turn back into text when clicked.
- **Editing help:** a formatting toolbar (always on mobile, optional on desktop), a slash menu (`/heading`, `/table`, `/image`, `/task`, `/template`), `[[` autocomplete for note links, and Vim mode as an option.
- **Images:** pasting or dragging an image saves it as an attachment and inserts it; Write mode shows it inline.
- **Commands:** one command registry used by menus, keyboard shortcuts and the Cmd/Ctrl+K palette, so every action exists once.
- **Themes:** CSS variables, light and dark from the OS, a calm default theme with readable fonts rather than a code-editor look, and a user theme as one CSS file.

## AI agents (MCP server)

Agents get read, write and edit access to notes through an MCP server that ships in v1. Three guards keep you in charge: every agent edit is a version you can undo, agent work is labeled, and each agent has per-notebook limits.

**What an agent can do.** The server offers a small set of tools, all built on nd-core so they follow the same rules as the app:

- `search_notes` with the same qualifiers as the search field (`book:`, `tag:`, `status:`).
- `read_note`, `list_notebooks`, `list_tags`.
- `create_note`, `update_note` (whole body) and `edit_note` (replace one passage, so a small change does not rewrite the note).
- `set_tags` and `set_status`.

**The three guards.**

| Guard | What you see | How it is built |
| --- | --- | --- |
| Every agent edit can be undone | An Undo button on the change, and the old text in revision history | Before each agent write, nd-core saves a revision with the agent’s name as its author |
| Agent work is labeled | A small label such as Edited by Claude Code in the note list and the meta bar, with a dot until you open the note | `created_by` on notes and `author` on revisions |
| Per-notebook limits | A table in Settings > AI agents: each notebook set to Full access, Read only or No access, per agent | An `agent_access` table checked by nd-core on every call |

The default for a new agent is full access to every notebook (decided Dec 20); the table narrows it, for example No access to Personal.

**How agents connect.** The MCP server runs inside the desktop app on `127.0.0.1` with a token per agent. A small `notedrive-mcp` command bridges stdio to it for tools such as Claude Code. When the app is closed, the bridge opens the database itself through nd-core, so agents still work.

**Data model additions:**

```sql
agents       (id TEXT PRIMARY KEY, name TEXT, token_hash TEXT, created_at INTEGER)
agent_access (agent_id TEXT, notebook_id TEXT, level TEXT)  -- full | read | none
notes.created_by   TEXT     -- 'me' or an agent id
revisions.author   TEXT     -- 'me' or an agent id
```

**Connect an agent (flow).**

1. Open Settings > AI agents and press Add agent, then type a name such as Claude Code.
2. notedrive shows the setup lines to paste into that agent, with a Copy button.
3. Optionally set notebooks to Read only or No access for this agent.
4. The agent’s edits show up labeled in the note list; Undo is one click on any of them.

## Plugins and themes

Plugins are full plugins: they can add features and themes. They come after sync, phone apps and the other layouts, but the plugin API is shaped from the start, because the command registry and the stores are what plugins will use.

- **Written in JavaScript, run in a sandbox:** each plugin runs in its own sandboxed frame with no access to Tauri, files or the network. It talks to notedrive only through the plugin API.
- **Permissions you approve:** a plugin lists what it needs in its manifest, such as reading notes, writing notes, or reaching one web address. notedrive shows that list on install, and asks again the first time a plugin wants to send data out.
- **What plugins can add:** commands, slash menu items, sidebar panels, preview renderers (for example a diagram type) and note actions. Editor additions go through the API, not raw CodeMirror code, because the editor runs in the main page and must stay safe.
- **Themes:** a theme is a plugin made of CSS variables only, with no code, so it needs no permissions.
- **In Rust:** a new crate, nd-plugins, installs plugins, checks manifests and stores which permissions you granted.

```json
{
  "id": "mermaid-preview",
  "name": "Mermaid diagrams",
  "version": "1.0.0",
  "main": "index.js",
  "permissions": ["notes:read", "preview:render"]
}
```

## Importing notes

The first two importers are Markdown folders and Obsidian, both in v1. Notion, Bear, Apple Notes and Evernote come later.

| Source | Notebooks | Tags | Links and images |
| --- | --- | --- | --- |
| Markdown folder | Each subfolder becomes a notebook | From YAML frontmatter | `[[links]]` kept; images copied as attachments |
| Obsidian vault | Each folder becomes a notebook | Frontmatter tags and inline `#tags` | `[[wikilinks]]` kept; `![[embeds]]` of images become attachments |

The `.obsidian/` settings folder and Obsidian plugin data are skipped. The importers live in a new crate, nd-import, so the same code can later run from a command line.

**Import (flow).**

1. Choose File > Import, then Markdown folder or Obsidian vault, and pick the folder.
2. notedrive shows what it found: notes, folders, tags and images.
3. Press Import; everything goes into a new notebook such as Imported from Obsidian, so nothing mixes with existing notes.
4. A short report lists anything skipped, such as unsupported embeds.

## Desktop and mobile

The Rust core and the editor are the same everywhere. The layout and a few native pieces differ.

| Area | Desktop (macOS, Windows, Linux) | Mobile (iOS, Android) |
| --- | --- | --- |
| Layout | Three layouts to pick from: editor first, two columns, three columns | Three screens in a stack: notebooks, list, note |
| Editor | Keyboard shortcuts, split view | Opens in preview first; toolbar above the keyboard |
| Data folder | App data directory | App sandbox |
| Sync timing | In the background and after each change | On open, after each change, when coming back to the app |
| MCP server | Yes (later) | No |
| Native extras | Menu bar, tray, global shortcut for a quick note | Share sheet to save text and links |

Tauri mobile is newer than Tauri desktop. The weak spots are the on-screen keyboard covering the editor and the iOS file sandbox. I suggest trying the editor in the iOS simulator in the first weeks, before the desktop UI is finished, so a problem shows up early.

## Sync: the three options

notedrive uses option 3, chosen on Dec 15. It is the only one that works well on phones without you running a server, edits from two devices merge by themselves, and an export to .md files keeps most of the openness of option 1.

|  | 1. Plain .md files | 2. Local DB + own server | 3. Local DB + CRDT sync files |
| --- | --- | --- | --- |
| How it works | One .md file per note, folders as notebooks, tags and status in YAML frontmatter. The user syncs the folder with git, Syncthing or iCloud. | SQLite on each device sends changes to a server you write and host (Inkdrop's model). | Each note is a CRDT document (Loro or Automerge). Each device writes encrypted update files to S3, WebDAV or iCloud and merges the others' files. |
| Source of truth | The files; SQLite is only an index | SQLite on device, server copy | CRDT documents; SQLite holds a readable copy for lists and search |
| Two devices edit the same note | The sync tool makes a conflict copy; the app has to show it | You write the merge rules (keep both, or a text merge) | Merged automatically, letter by letter |
| Mobile | Weak: iOS and Android lock down folders; iCloud needs native code; Android has no simple equivalent | Good | Good with S3 and WebDAV (plain HTTP); iCloud needs native code |
| Server you run | None | Yes: accounts, login, storage, backups, uptime | None |
| Encryption | Left to the user's sync tool | End-to-end, built by you | End-to-end, built by you, one key per vault |
| What you build in Rust | File watcher (notify crate), frontmatter reader, index rebuild | Sync protocol, change log, a server (for example axum + Postgres) | Loro or Automerge integration, upload and download of update files, compaction of old files |
| Effort | Low on desktop, high on mobile | High, and it never ends because the server needs care | Medium to high, mostly at the start |
| Main risk | Bad mobile experience | Hosting cost and running a service for strangers | CRDTs are harder to debug; storage grows until you compact it |

With option 3, the first storage targets are Google Drive and Dropbox, because most people already have one and both work on every platform through a sign-in page. iCloud comes next, since it needs native code on Apple devices. WebDAV and S3-compatible storage (Nextcloud, Cloudflare R2, MinIO) sit under Advanced for people who host their own. If CRDTs turn out to be too much, the `SyncBackend` trait lets you swap in option 2 without touching the UI.

## Ways to sync

Every way to sync stores the same encrypted CRDT files; only the place the files go changes. People pick one in Settings and can switch later.

| Way | Suits | Sign-in | Cost to the user | Notes |
| --- | --- | --- | --- | --- |
| notedrive Cloud | Anyone who wants it to just work | notedrive account (email, Apple or Google) | Monthly or yearly subscription | The easiest choice for non-developers; pays for the project |
| Google Drive | People with a Google account | Google's own sign-in page | Free within their Drive space | Files go in a hidden app folder |
| Dropbox | Dropbox users | Dropbox's own sign-in page | Free within their Dropbox space | Files go in an app folder |
| iCloud | iPhone and Mac users | None; uses the Apple ID on the device | Free within their iCloud space | Needs native Swift code; Apple devices only |
| GitHub | Developers | GitHub's own sign-in page | Free private repository | Encrypted sync files, plus an optional readable .md copy of every note |
| WebDAV, S3 (Advanced) | People who host their own storage | Address and key | Their own server | Nextcloud, Cloudflare R2, MinIO |

**notedrive Cloud** is a small service you run: accounts, login, billing, and a storage bucket for each user's encrypted files. It never sees note text and needs no merge logic, because the CRDT merges happen on the devices. In the repo it is a `server/` folder (for example axum, Postgres and S3-compatible storage); in the app it is one more `SyncBackend`. The app stays free and open source, the subscription pays for hosting, and people can still run the server themselves.

**Billing.** On desktop, sell the subscription on a website through a payment provider such as Stripe or Paddle. Inside the iOS and Android apps, the stores' own billing usually applies, and the stores take a share (about 15% for small developers). Someone who subscribed on the website can sign in on the phone and sync without paying again.

**GitHub** sync uses the GitHub API over HTTP, so it works on phones without git installed. Each device writes its own update files into a private repository, and old files are compacted so the repository stays small. Developers can also turn on a readable folder of .md files in the same repository, so their notes look normal on github.com.

## Main screens

Layout C in the next section is three panes (the default is layout B, two columns): the sidebar picks a set of notes, the list picks one note, the editor shows it.

```
+----------------+----------------------+------------------------------------+
| Search   Cmd+K | notedrive        [=] | [Write] [Source] [Preview]     ... |
|                |----------------------|------------------------------------|
| Pinned         | * Tauri setup        | # Tauri setup                      |
| All notes      |   Active - rust      |                                    |
|                |   2 hours ago        | Steps to create the app:           |
| NOTEBOOKS      |----------------------| 1. cargo create-tauri-app          |
| v Work         |   Sync research      | 2. ...                             |
|   > notedrive  |   On hold - sync     |                                    |
| > Personal     |   yesterday          |                                    |
|                |----------------------|                                    |
| STATUS         |   Svelte notes       |                                    |
| Active      12 |   Completed          |------------------------------------|
| On hold      3 |                      | Notebook: notedrive  Status: Active|
| Completed   40 |                      | Tags: rust  tauri  [+]             |
| Dropped      2 |                      |                                    |
| TAGS           |                      |                                    |
| # rust  # sync |                      |                                    |
| Trash          | [+ New note]         |              Synced 1 minute ago   |
+----------------+----------------------+------------------------------------+
```

Mobile shows the same three parts as three screens, one at a time.

```
+------------------+   +------------------+   +------------------+
| notedrive    [+] |   | < Work   notedr..|   | < Back   [Edit]  |
| [ Search...    ] |   | [ Search...    ] |   | # Tauri setup    |
| Pinned           |   | * Tauri setup    |   |                  |
| All notes        |   |   Active - rust  |   | Steps to create  |
| NOTEBOOKS        |   | Sync research    |   | the app:         |
| > Work           |   |   On hold        |   | 1. cargo ...     |
| > Personal       |   | Svelte notes     |   |                  |
| STATUS  TAGS     |   |                  |   |------------------|
| Trash            |   |            [+]   |   | H  -  [ ]  [[  < |
+------------------+   +------------------+   +------------------+
   1. Notebooks           2. Note list           3. Note (toolbar
                                                    shows while editing)
```

| Screen | What it does |
| --- | --- |
| Sidebar | Pinned, All notes, nested notebooks, statuses with counts, tags, trash, sync status |
| Note list | Title, status, tags, time, a one-line snippet; sort by updated, created or title; multi-select |
| Editor | Write, Source or Preview mode with a formatting toolbar; a meta bar for notebook, status and tags; autosave |
| Command palette | Cmd/Ctrl+K: notes, notebooks, tags, commands, headings in the open note |
| Settings | Sync, editor (default mode, font, line width, Vim), layout, theme, shortcuts, export |
| Welcome | Shown once: writing style, starter templates, sync |

## Desktop layouts

notedrive has three desktop layouts, and people switch between them in Settings. All three show the same parts (notebooks and tags, the note list, the editor); only where those parts sit changes. Phones always use the stacked mobile layout.

| Layout | Best for | Notebooks and tags | Note list |
| --- | --- | --- | --- |
| A. Editor first | Writing with no distractions, small laptop screens | Drawer that slides in from the left | Same drawer, beside the notebooks |
| B. Two columns (default) | Most everyday use | Menu at the top of the note list | Left column |
| C. Three columns | Seeing everything at once, like Inkdrop | Left column | Middle column |

**Layout A, editor first.** The note fills the window. The menu button opens notebooks and the note list together as a drawer over the editor; picking a note or pressing Esc closes it.

```
+--------------------------------------------------------------------------+
| [=]  [ Search...                              ]  [Write] [Source] [Prev] |
|--------------------------------------------------------------------------|
|                                                                          |
|          # Tauri setup                                                   |
|                                                                          |
|          Steps to create the app:                                        |
|          1. cargo create-tauri-app                                       |
|                                                                          |
|--------------------------------------------------------------------------|
| Notebook: notedrive   Status: Active   Tags: rust tauri    Synced 1m ago |
+--------------------------------------------------------------------------+

[=] opens:
+-------------------+--------------------+
| Notebooks, tags,  | Note list          |  slides over the editor,
| statuses, trash   |                    |  closes on pick or Esc
+-------------------+--------------------+
```

**Layout B, two columns.** The note list sits beside the editor. Notebooks, statuses, tags and trash move into a menu at the top of the list.

```
+-------------------------+------------------------------------------------+
| [Work > notedrive  v]   | [Write] [Source] [Preview]                 ... |
| [ Search...           ] |------------------------------------------------|
|-------------------------| # Tauri setup                                  |
| * Tauri setup           |                                                |
|   Active - rust         | Steps to create the app:                       |
| Sync research           | 1. cargo create-tauri-app                      |
|   On hold               |                                                |
| Svelte notes            |------------------------------------------------|
|                         | Notebook: notedrive   Status: Active           |
| [+ New note]            | Tags: rust tauri [+]          Synced 1m ago    |
+-------------------------+------------------------------------------------+

[Work > notedrive v] opens a menu with notebooks, statuses, tags and trash.
```

**Layout C, three columns** is the desktop wireframe in Main screens, with calmer spacing and fewer lines between panes.

### Where people change it

- **Settings > Appearance > Layout:** three picture cards, one per layout; the window changes as soon as one is clicked.
- **View menu and command palette:** View > Layout, or Cmd/Ctrl+K then type layout.
- **Narrow windows:** below about 900 px wide, layouts B and C show as layout A until the window is wider again. The saved setting does not change.

### How it is stored

The layout is a device setting, not a synced one, because the right layout for a small laptop is often wrong for a big monitor. It lives in `settings.toml` in the app's config folder, which Tauri gives each platform.

```toml
[ui]
layout = "two-column"       # "editor-first" | "two-column" | "three-column"
sidebar_width = 240
list_width = 300
```

In Rust, nd-core reads this file into a `Settings` struct with serde, falls back to two-column when the value is missing or unknown, and saves changes with `set_settings`. Every change sends a `settings-changed` event, so all open windows switch together.

### What it means for the frontend

- **One shell, not three apps:** `AppShell.svelte` draws the window with CSS grid. Each layout is a small config (where the sidebar goes: column, menu or drawer; where the list goes: column or drawer) plus a grid template.
- **Shared parts:** Sidebar (NotebookTree, StatusList, TagList), NoteList, Editor, MetaBar and SyncStatus are the same components in every layout. They read the shared stores and never check which layout is on.
- **Small layout-only pieces:** a Drawer wrapper for layout A and a NotebookMenu wrapper for layout B. Each wraps the shared Sidebar; neither copies it.
- **The editor is never rebuilt:** switching layouts moves panes around the editor but keeps the same CodeMirror instance, so the cursor, undo history and scroll position stay put.
- **Keyboard:** shortcuts work the same in every layout. Cmd/Ctrl+1 focuses the notebooks (opening the drawer or menu when needed), Cmd/Ctrl+2 the note list and Cmd/Ctrl+3 the editor.

## Key user flows

**First launch.** No account is needed to start.

1. The welcome screen asks one question: how do you like to write? Visual (Write mode, the default) or Markdown (Source mode). It can be changed later in Settings.
2. It offers starter templates: Design work (user research, design critique, meeting notes), Dev notes (bug report, decision record) and Personal (journal, reading notes). Skipping is fine.
3. Two buttons follow: Start writing (local only) and Set up sync. Start writing opens a Getting started note written for beginners, with a short tour of the toolbar and search.

**Create and edit a note.**

1. Press Cmd/Ctrl+N or the + button. The note is made in the notebook you are looking at, with the cursor on the title line.
2. Type. There is no save button; the sync status in the corner shows Saved, then Synced.
3. Set status and tags in the meta bar under the editor, or type `/status` in the editor.

**Start from a template.**

1. Press the arrow next to the + button, or type `/template` in an empty note.
2. Pick a template, for example Design critique; the note opens with its headings and checklist ready.
3. Save any note as a template from its menu; it goes into the Templates notebook.

**Search.**

1. Press Cmd/Ctrl+K or tap the search field.
2. Type words and qualifiers, for example `tag:rust status:active tauri`. Filter chips under the field (Notebook, Tag, Status) do the same without typing. Results update as you type, with the matching words highlighted.
3. Press Enter or tap a result to open it with the match in view.

**Organize.**

1. Drag a note onto a notebook in the sidebar to move it (on mobile: long-press, then Move).
2. Select several notes with Shift or Cmd (long-press on mobile) to move, tag, change status or delete them together.
3. Right-click a notebook to add a sub-notebook, rename it, pick an icon or delete it. Deleted notes wait 30 days in Trash.

**Set up sync (option 3).**

```
Settings > Sync   (or Set up sync on the welcome screen)
   |
   v
Where should your notes sync?
  [notedrive Cloud - easiest, paid]
  [Google Drive] [Dropbox] [iCloud] [GitHub]
  Advanced: [WebDAV] [S3-compatible]
   |
   v
notedrive Cloud: sign in or create an account --> pick monthly or yearly --> pay
Others: sign in on that service's own page --(cancelled)--> back here, nothing changed
   |
   v
First device: create a sync password
   + save the recovery key (shown once; a lost password cannot be reset)
Other device: scan a QR code shown on the first device, or type the password
   |
   v
First sync with a progress bar --> Synced, then it runs by itself
```

**Mobile navigation.**

1. The app opens on the note list you used last, not on the notebooks screen.
2. Tapping a note opens it in preview, because on a phone you read more than you write.
3. Tap Edit to type. The toolbar above the keyboard has heading, list, task, link, `[[` and undo.
4. Swipe back to leave; the note is already saved.

**A note edited on two devices.**

1. Both devices keep working offline, each saving its own edits.
2. On the next sync, the CRDT merges both sets of edits letter by letter; there is nothing to choose.
3. If both devices changed the same sentence, both versions stay in the text and the note shows a small Merged label until you open it. Revision history can undo the merge.

## Build order

1. **Desktop core:** workspace, nd-store, nd-search, Tauri commands, app shell with layout B (two columns), Write and Markdown modes with autosave, notebooks, tags, search. Statuses, pinned notes, trash, pasted images and templates fit in here where they are cheap.
2. **Imports and agents:** Markdown folder and Obsidian import, and the MCP server with versions, labels and per-notebook limits. This finishes version 1. Try it with a designer friend and with Claude Code before moving on.
3. **Sync:** CRDT sync files, encryption with QR device linking, export to .md files, revision history. Backends in this order: Google Drive, GitHub, Dropbox, then iCloud, WebDAV and S3.
4. **Phone apps:** iOS first, then Android, using the stacked layout and the keyboard toolbar.
5. **More layouts:** layout A (editor first) and layout C (three columns).
6. **Plugins and themes:** the sandboxed plugin runtime, permissions, and a plugin directory.
7. **notedrive Cloud:** the account and sync service, a website, and billing on desktop and in the app stores. It comes late because it costs money to run every month.
8. **More importers:** Notion, Bear, Apple Notes, Evernote.

## Open questions

- Svelte 5 or Solid for the UI (my pick is Svelte 5).
- Licence: MIT or Apache-2.0 lets anyone reuse the code; AGPL makes forks stay open.
- CRDT library: Loro or Automerge. I'd try Loro first, because its text type is fast and it is written in Rust.
- First cloud to support: Google Drive or Dropbox. I'd start with Google Drive, since most people already have a Google account.
- notedrive Cloud price and storage limit. Inkdrop's site lists $9.98 a month with 30 GB; text notes need far less space, so a lower price may fit.
