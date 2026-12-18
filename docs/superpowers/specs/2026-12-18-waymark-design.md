# Waymark — Design

Date: 2026-12-18
Status: approved 2026-12-18

## Intent

An open-source, developer-focused Markdown notes app inspired by Inkdrop
(https://www.inkdrop.app/). Inkdrop is closed-source, subscription-only
($9.98/mo), and syncs only through its own CouchDB-style server. Waymark
keeps what makes Inkdrop good (plain Markdown, notebooks/tags/statuses, fast
search, agent access via MCP) and makes it open, local-first, and
bring-your-own-storage for sync, with no server to run.

## Success (user decision)

Six months after launch: a real open-source community: thousands of GitHub
stars, outside contributors, active users. Not a paid product. This drives:
permissive license (MIT OR Apache-2.0), a contributor-friendly repo
(one-command dev setup, CI on all three desktop OSes, CONTRIBUTING.md,
architecture doc, good-first-issue labels), a small docs site, and
downloadable release builds for every desktop OS from day one.

## Distribution (user decision)

- v1 ships **unsigned** builds: macOS `.dmg` + Homebrew cask (primary install
  path for Mac), Windows `.msi`/`.exe`, Linux AppImage + `.deb`. README
  documents the Gatekeeper / SmartScreen bypass.
- Code signing (Apple Developer ID + notarization, Windows signing) added
  later when funded (GitHub Sponsors / Open Collective). The release pipeline
  should make adding signing a config change, not a rewrite.
- Auto-update via Tauri's updater plugin (signed update manifests with
  Tauri's own key; this works without OS code signing).

## Goals (v1)

- Desktop app for macOS, Windows, Linux.
- Plain-Markdown editor (no WYSIWYG) with live preview.
- Nested notebooks, tags, statuses (Active / On Hold / Completed / Dropped),
  pin, trash.
- Full-text search with qualifiers (`book:`, `tag:`, `status:`, `title:`,
  quoted phrases, `-exclusion`) and a Cmd/Ctrl+K command palette.
- Works fully offline; all data local.
- End-to-end encrypted sync between devices through storage the user already
  has (a folder first, which covers iCloud Drive / Dropbox / Syncthing).
- MCP server so coding agents (Claude Code, Codex, …) can search, read,
  create, and update notes.
- Markdown export (folder mirror of all notes as `.md` with frontmatter).

## Non-goals (v1)

- iOS and Android apps (v2; the core is built so they are UI + packaging work,
  not a rewrite).
- Plugin system, themes marketplace.
- Importers (Evernote, Notion, Bear…), web clipper, public share links.
- Built-in AI assistant / ghost-text suggestions.
- Attachments beyond images.
- A hosted sync service or any server we operate.

## Anti-goals (failure even if it works)

- Losing or silently corrupting a note during sync or a merge.
- Storage provider can read note content (sync must be E2EE).
- Lock-in: user cannot get their notes out as plain Markdown.
- Feeling like a slow web app (cold start or typing lag noticeably worse than
  a native editor).
- Feature bloat; staying a focused developer tool, like Inkdrop.

## Constraints

- Rust for all logic. One codebase for every platform.
- Must later run on iOS and Android from the same core.
- No server to host or maintain.
- Open source.

## Approaches considered

1. **Rust core + fully native UI per platform** (SwiftUI, Compose, WinUI via
   UniFFI). Best native feel, but the Markdown editor would be rebuilt 3–4
   times. Rejected: too much work for the payoff.
2. **Tauri 2 + one web editor (CodeMirror 6)** — **chosen**. One Rust
   backend, one web UI, desktop now and mobile later from the same project.
   Trade-off: Tauri mobile is younger (on-screen keyboard, iOS sandbox quirks).
3. Electron: rejected; heavier, and not Rust.
4. **Rune** (https://github.com/anomalyco/rune), a GPU-rendered pure-Rust UI
   framework: considered and rejected for v1 (user decision). It has no mature
   code editor (we would rebuild CodeMirror's features), is pre-release
   (pin-a-rev, no PRs accepted), and has no mobile track record. Because
   `crates/core` has no UI dependency, a Rune front end can be added later on
   the same core.

Storage / sync options considered:

1. Plain `.md` files in a user-synced folder. Most open, but weak on mobile
   (sandboxed filesystems, no iCloud on Android). Rejected as source of truth;
   kept as an export.
2. Local DB + our own E2EE sync server (Inkdrop's model). Smooth, but we would
   host and maintain a server. Rejected.
3. **Local CRDT docs + encrypted change files on user storage** — **chosen**.
   Automatic merging of concurrent edits, no server, any storage backend.
   Trade-off: CRDTs are younger tech and harder to debug.

Scope: **desktop first** (macOS, Windows, Linux) chosen over all five
platforms at once.

## Design

### Architecture

```
┌──────────── Tauri 2 app ─────────────┐
│  Web UI (TypeScript + CodeMirror 6)  │
│        │  Tauri commands/events      │
│  ┌─────▼────────────────────────┐    │
│  │ waymark-core (Rust crate)    │◄───┼── waymark-mcp (Rust binary,
│  │ store · index · sync · crypto│    │    same core, stdio MCP)
│  └──────────────────────────────┘    │
└──────────────────────────────────────┘
```

Cargo workspace:
- `crates/core` — all logic, no UI or Tauri dependency (so mobile and MCP
  reuse it).
- `crates/mcp` — MCP server binary over stdio, links `core`.
- `app/` — Tauri 2 shell + web frontend.

### Data model (CRDT)

- **Each note = one Loro document**: `title` (text), `body` (Loro text — the
  editor's text is a CRDT so concurrent edits merge character-wise),
  `notebook_id`, `tags` (list), `status`, `pinned`, `trashed`, `created_at`,
  `updated_at`.
- **Workspace doc = one Loro document** holding the notebook tree (movable
  tree), tag definitions (name, color), and settings that sync.
- IDs are UUIDv7.
- Loro is the chosen CRDT library (Rust-native, fast rich text/text).
  Automerge is the fallback if Loro proves unworkable.

### Local storage

- App data dir holds a Loro snapshot + pending updates per doc (files or a
  single SQLite table — builder's call).
- **Search index**: SQLite with FTS5, derived from the docs. It is a cache:
  deletable and rebuildable at any time. Qualifier parsing maps to SQL filters
  plus an FTS match.

### Sync

- Each device has a device id. It appends its CRDT updates as **encrypted,
  immutable change files** under `devices/<device-id>/<seq>.bin` in the sync
  target. **One change file batches updates for all docs changed in that
  sync round** (not one file per doc), keeping file counts low for
  iCloud/Dropbox. Periodically a device writes a **workspace-wide snapshot**
  (all docs) that new devices bootstrap from.
- **Device registry** (`devices/<device-id>/state`, encrypted): device name,
  last-seen time, and the highest seq it has read from every other device.
  A change file may be deleted only once it is covered by a snapshot **and**
  every active device has read it. Devices unseen for 90 days are marked
  inactive (shown in settings, user can remove them); an inactive device that
  returns re-bootstraps from the latest snapshot and re-sends its local
  updates, so no edits are lost.
- Each device reads the other devices' new files, decrypts, imports into Loro.
  Because files are append-only and per-device, there are no write conflicts at
  the storage level; Loro does the merging.
- Storage access via **OpenDAL**. v1 ships the **folder** backend (covers
  iCloud Drive, Dropbox, Syncthing, network drives). S3 and WebDAV are cheap
  follow-ups via the same layer.
- Sync triggers: on change (debounced), on interval, on app focus.

### Encryption

- A random **master key** encrypts all sync files. It is stored in
  `vault.json` in the sync target **wrapped twice**: once by a key derived
  from the user's passphrase (**Argon2id**, salt + params in `vault.json`),
  once by a **recovery key** shown once at setup.
- Changing the passphrase = re-wrap the master key (cheap, no re-encryption).
- Every change/snapshot file encrypted with **XChaCha20-Poly1305**; file names
  reveal only device id and sequence number.
- Lost passphrase + lost recovery key = synced data unrecoverable (local data
  on existing devices is unaffected).
- Revoking a stolen device (master-key rotation + re-encrypt) is **not in v1**;
  the wrapped-master-key design leaves room for it.
- Keys cached in the OS keychain (`keyring` crate).

### Editor & UI

- CodeMirror 6 with Markdown language, GFM, syntax-highlighted fenced code,
  Vim keymap (optional), multiple cursors, `[[note]]` link autocomplete.
- Editor binds to the note's Loro text (via a CodeMirror↔Loro binding; Loro
  has one, or write a thin one) so local edits produce CRDT ops directly.
- Preview: rendered Markdown (GFM, code highlighting); editor / preview /
  side-by-side modes. Mermaid and KaTeX are nice-to-haves.
- Layout: see Visual direction (v2: rail · tree · tabbed split panes · info panel).
- Cmd/Ctrl+K palette: jump to notes, notebooks, tags, commands.
- Frontend framework: SolidJS (small, fast in webviews) — builder may swap for
  Svelte.

### Visual direction (user-approved mockup)

Mockup: https://claude.ai/artifact/QZThPjza898MaK3phnrQCj

- Dark graphite UI (#111418 ground) with one amber accent (#F2A93B);
  Inter for UI, JetBrains Mono for the editor.
- **Layout v2 (user decision, Orca-inspired, replaces the three-pane layout):**
  icon rail (Notes, Search, Statuses, Tags, Trash, Settings) · sidebar tree
  (notebooks with their notes nested inside; status dot, amber dot = edited
  by an agent, relative time) · one or two editor panes, each with its own
  tabs, path breadcrumb, source/preview toggle, split button and formatting
  toolbar · right panel (Info: status, pin, tags, notebook, dates; Outline) ·
  status bar (sync state, word count, cursor, Vim mode). Neutral dark greys
  (#1b1c1f / #212226), amber only for status, active tab and logo.
  Mockup board "Main window v2".
- **App icon: "Stacked stones"** (user decision): amber rounded square with
  three dark stacked stones, narrowing upward. Must stay legible at 16 px.

### MCP server

- Separate binary, stdio transport, opens the same local data dir.
- Tools: `search_notes`, `read_note`, `create_note`, `update_note`,
  `list_notebooks`, `list_tags`, `set_status`.
- Writes go through `core` as CRDT ops, so they merge with the app and sync
  like any other edit. Concurrency between the app and the MCP process on the
  same data dir must be handled (file lock, or MCP talks to the running app
  over a local socket — builder's call).

### Images (in v1, user decision)

- Pasted/dropped images are stored content-addressed (hash of plaintext) in
  the local data dir and referenced from Markdown as `![](wm-img://<hash>)`.
- Synced as separate encrypted blobs under `blobs/<hash-of-ciphertext-id>` in
  the sync target (not inside CRDT change files).
- Garbage collection: a blob is deleted when no note (including trashed
  notes) references it, after a grace period.
- Export copies referenced images next to the `.md` files and rewrites links.
- Size limit per image: 20 MB (builder may tune).

### Export

- "Export to folder": writes every note as
  `<notebook path>/<title>.md` with YAML frontmatter (id, tags, status,
  dates). Optionally kept continuously mirrored.
- **One-way only** (user decision): the app writes the files; edits made to
  them outside the app are ignored and may be overwritten. Agents write notes
  through the MCP server, not the files. Two-way file sync is out of v1.

### Scale targets (v1)

- Up to **10,000 notes**, **5 devices**, years of history (kept bounded by
  snapshots + pruning above).
- Startup loads the search index and note list from SQLite; Loro docs load
  lazily when a note is opened.
- Cold start < 1 s, typing latency indistinguishable from a native editor on
  a 1 MB note.

## Decisions made by Claude (please check)

- Scale targets above; batched change files + workspace snapshots; device
  registry with 90-day inactivity rule.
- Master key wrapped by passphrase and recovery key; device revocation
  deferred.

- Name "Waymark" (user decision; GitHub org `waymark-notes`, crate prefix `waymark-`). "Cairn" rejected: two similar open-source projects already use it.
- Loro over Automerge; OpenDAL for storage; Argon2id + XChaCha20-Poly1305.
- SQLite FTS5 for search.
- SolidJS frontend.
- MCP as a separate binary sharing the core.
- License: MIT OR Apache-2.0 (Rust ecosystem norm).
- Recovery key at setup.

## Left to the builder

- Exact on-disk layout of local docs; compaction thresholds.
- CodeMirror↔Loro binding approach.
- App↔MCP concurrency mechanism.
- UI styling details within the layout above.
- Test strategy (sync/merge correctness needs property or simulation tests).
