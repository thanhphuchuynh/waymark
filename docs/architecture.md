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
   tools.rs   the agent tools           agent.rs   vault lock + app endpoint
```

## Key ideas

- **The core knows nothing about the UI.** The Tauri app, the MCP binary and a future mobile or native UI all call `waymark_core::Vault`.
- **One writer per vault.** The app holds `vault.lock` while it runs. `waymark-mcp` sends tool calls to the app if it's running, and otherwise takes the lock itself.
- **Every note is a CRDT document.** Edits from several devices, or an agent and the user, merge instead of overwriting each other. The SQLite index is a cache and is rebuilt from the documents whenever it doesn't match.
- **History is read from the note's own changes, with no snapshots.** The CRDT document already holds every edit. Text edits are stamped with a time, and the document keeps a `peers` map of which computer made them; versions are grouped when the history is read. Links, by contrast, are a table in the index, rebuilt like the rest of it.
- **A template is an ordinary note with a flag.** Lists, search, links, agents and export leave it out by that flag in its metadata, and a lock wins over it.
- **Deleting for good is a synced list of note ids.** A note on it whose files can't be removed yet counts as in the Trash (`Vault::shown` alone decides that), takes no edits, is hidden from agents and holds up no sync round.
- **Sync needs no server.** Each device appends sealed change files under `devices/<id>/` in a shared folder and reads everyone else's. Snapshots let new devices catch up quickly, and pruning keeps the folder small. In the vault, a change that builds on one not here yet, or that needs a lock key, waits in `pending/<note id>/` (for the workspace, in `workspace.pending`); a locked note is `notes/<id>.locked`, sealed, instead of `notes/<id>.loro`.
- **Edits are saved in batches.** They land in memory and the index right away, and are written to disk every 500 ms and on quit. Crash marks in the index repair any drift on the next start.

The full design and its reasoning are in [the design doc](superpowers/specs/2026-12-18-waymark-design.md).
