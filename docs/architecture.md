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
   tools.rs   the agent tools           agent.rs   vault lock + app endpoint
```

## Key ideas

- **The core knows nothing about the UI.** The Tauri app, the MCP binary and a future mobile or native UI all call `waymark_core::Vault`.
- **One writer per vault.** The app holds `vault.lock` while it runs. `waymark-mcp` sends tool calls to the app if it's running, and otherwise takes the lock itself.
- **Every note is a CRDT document.** Edits from several devices, or an agent and the user, merge instead of overwriting each other. The SQLite index is a cache and is rebuilt from the documents whenever it doesn't match.
- **Settings belong to the computer.** `app/src-tauri/src/settings.rs` owns `settings.json` in the data folder; the page asks with `settings_get` and writes changes with `settings_set`. Each write reads the file again and changes only the keys sent, so a hand edit survives. The core doesn't know the file.
- **Closing can ask first.** The page tells Rust when a recovery key is on the screen (`recovery_key_shown`), because only the page knows; `close_when_saved` then asks before the window closes, as it does when something couldn't be saved.
- **Sync needs no server.** Each device appends sealed change files under `devices/<id>/` in a shared folder and reads everyone else's. Snapshots let new devices catch up quickly, and pruning keeps the folder small.
- **Edits are saved in batches.** They land in memory and the index right away, and are written to disk every 500 ms and on quit. Crash marks in the index repair any drift on the next start.

The full design and its reasoning are in [the design doc](superpowers/specs/2026-12-18-waymark-design.md).
