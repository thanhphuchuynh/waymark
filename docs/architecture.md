# Architecture

```
app/ (Tauri 2 shell + SolidJS UI)        crates/mcp (waymark-mcp, stdio)
  src/  CodeMirror editor, tree, panes     │  forwards to the running app over
  src-tauri/  commands, sync, export ──┐   │  127.0.0.1 + token, else locks the
                                       ▼   ▼  vault and opens it directly
                         crates/core (waymark-core)
   vault.rs   notes in memory, autosave, crash reconcile
   note.rs / workspace.rs   Loro CRDT documents (text, meta, notebook tree, tags)
   store.rs   atomic file writes        index.rs   SQLite FTS5 search (rebuildable cache)
   sync.rs    encrypted change files    crypto.rs  Argon2id + XChaCha20-Poly1305
   images.rs  content-addressed images  export.rs  one-way Markdown export
   links.rs   [[title]] links, mentions   history.rs  a note's past versions
   templates.rs  notes from a template, today's note
   rename.rs  a renamed note's links in other notes, and Undo
   tools.rs   the agent tools           agent.rs   vault lock + app endpoint
   import/    readers for Apple Notes, Inkdrop and Markdown folders, and one writer
```

## Tables, diagrams and math

- **Drawing.** `app/src/lib/renderMermaid.ts` and `renderMath.ts` turn a source into SVG or HTML, or a one-line error. They are shared: the Tauri app runs them in a worker it can stop (`diagrams.ts`), and `app/src/apple/render.ts` bundles them for the Apple apps.
- **On the Mac,** `Renderer.swift` draws one picture at a time in a hidden, offline `WKWebView` and keeps it as a PDF page in memory. `NoteBlocks.swift` finds the blocks, `EditorBlocks.swift` decides which are open and styles the text, and `BlockDrawing.swift` and `TableLayout.swift` draw them. These and the table commands (`TableCommands.swift`) are shared Swift in WaymarkKit; only the Mac editor uses the drawing so far.
- **Tables exist twice:** `TableCommands.swift` and `app/src/lib/tables.ts` follow the same rules, held together by the cases in `app/src/test/cases/`. The formula rule is also the same in `MarkdownStyle.swift` and `render.ts`.
- **The bundle is committed.** Run `apple/scripts/build-render-js.sh` after a change to `app/src/apple`, `renderMath.ts`, `renderMermaid.ts`, or the Mermaid or KaTeX version. KaTeX carries a small patch (`app/patches/`): check it at each update.

## Key ideas

- **The core knows nothing about the UI.** The Tauri app, the MCP binary and a future mobile or native UI all call `waymark_core::Vault`.
- **One writer per vault.** The app holds `vault.lock` while it runs. `waymark-mcp` sends tool calls to the app if it's running, and otherwise takes the lock itself.
- **Every note is a CRDT document.** Edits from several devices, or an agent and the user, merge instead of overwriting each other. The SQLite index is a cache and is rebuilt from the documents whenever it doesn't match.
- **History is read from the note's own changes, with no snapshots.** The CRDT document already holds every edit. Text edits are stamped with a time, and the document keeps a `peers` map of which computer made them; versions are grouped when the history is read. Links, by contrast, are a table in the index, rebuilt like the rest of it.
- **The app says when a rename is over.** Titles are saved letter by letter, so the core can't tell. `Browser.titleDone` and `app/src/lib/rename.ts` remember the title from before the first letter and call `renamed` when the title is left. `rename.rs` finds the notes that still link to it, and does nothing while another note has that title. **Undo** knows where the changed links stood right after the update and finds those places in the note as it is now. It is worked out on a copy, compared, and only then merged, so a note whose changed link was moved or edited since stays as it is.
- **A template is an ordinary note with a flag.** Lists, search, links, agents and export leave it out by that flag in its metadata, and a lock wins over it.
- **Deleting for good is a synced list of note ids.** A note on it whose files can't be removed yet counts as in the Trash (`Vault::shown` alone decides that), takes no edits, is hidden from agents and holds up no sync round.
- **Settings belong to the computer.** `app/src-tauri/src/settings.rs` owns `settings.json` in the data folder; the page asks with `settings_get` and writes changes with `settings_set`. Each write reads the file again and changes only the keys sent, so a hand edit survives. The core doesn't know the file.
- **Closing can ask first.** The page tells Rust when a recovery key is on the screen (`recovery_key_shown`), because only the page knows; `close_when_saved` then asks before the window closes, as it does when something couldn't be saved.
- **A server account's recovery key waits until it is said to be saved.** The runtime keeps it in the OS keychain, beside the sync key, from before `/setup` is sent until `recovery_key_saved`, so a lost answer or a crash doesn't lose it. What a locked keychain holds is read later, and never written over before that. Where the keychain is off or fails it is only in memory, and quitting asks.
- **Sync needs no server.** Each device appends sealed change files under `devices/<id>/` in a shared folder and reads everyone else's. Snapshots let new devices catch up quickly, and pruning keeps the folder small. In the vault, a change that builds on one not here yet, or that needs a lock key, waits in `pending/<note id>/` (for the workspace, in `workspace.pending`); a locked note is `notes/<id>.locked`, sealed, instead of `notes/<id>.loro`.
- **An import reads in the core and fetches in the runtime.** Each reader in `import/` turns its source into the same list of `ImportItem`s, and one writer (`ImportSession`) makes the notes, each complete in one save: it stops rather than leave half a note. The core has no network: `crates/runtime/src/inkdrop.rs` talks to Inkdrop, on this computer only, and `runtime/src/import.rs` keeps the open imports and gets one image at a time without holding the vault. The apps convert the pictures the core can't keep. Nothing is written at the source: only GET requests and file reads. Each imported note holds its source id, and the workspace a synced set of them all, so a second import, or one after a crash, adds only what is new.
- **Edits are saved in batches.** They land in memory and the index right away, and are written to disk every 500 ms and on quit. What can't be written, because the disk is full, say, waits for the next time and isn't sent before that. Crash marks in the index repair any drift on the next start.

The full design and its reasoning are in [the design doc](superpowers/specs/2026-12-18-waymark-design.md).
