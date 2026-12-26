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

## Tables, diagrams and math

- **Drawing.** `app/src/lib/renderMermaid.ts` and `renderMath.ts` turn a source into SVG or HTML, or a one-line error. They are shared: the Tauri app runs them in a worker it can stop (`diagrams.ts`), and `app/src/apple/render.ts` bundles them for the Apple apps.
- **On the Mac,** `Renderer.swift` draws one picture at a time in a hidden, offline `WKWebView` and keeps it as a PDF page in memory. `NoteBlocks.swift` finds the blocks, `EditorBlocks.swift` decides which are open and styles the text, and `BlockDrawing.swift` and `TableLayout.swift` draw them. These and the table commands (`TableCommands.swift`) are shared Swift in WaymarkKit; only the Mac editor uses the drawing so far.
- **Tables exist twice:** `TableCommands.swift` and `app/src/lib/tables.ts` follow the same rules, held together by the cases in `app/src/test/cases/`. The formula rule is also the same in `MarkdownStyle.swift` and `render.ts`.
- **The bundle is committed.** Run `apple/scripts/build-render-js.sh` after a change to `app/src/apple`, `renderMath.ts`, `renderMermaid.ts`, or the Mermaid or KaTeX version. KaTeX carries a small patch (`app/patches/`): check it at each update.

## Key ideas

- **The core knows nothing about the UI.** The Tauri app, the MCP binary and a future mobile or native UI all call `waymark_core::Vault`.
- **One writer per vault.** The app holds `vault.lock` while it runs. `waymark-mcp` sends tool calls to the app if it's running, and otherwise takes the lock itself.
- **Every note is a CRDT document.** Edits from several devices, or an agent and the user, merge instead of overwriting each other. The SQLite index is a cache and is rebuilt from the documents whenever it doesn't match.
- **Sync needs no server.** Each device appends sealed change files under `devices/<id>/` in a shared folder and reads everyone else's. Snapshots let new devices catch up quickly, and pruning keeps the folder small.
- **Edits are saved in batches.** They land in memory and the index right away, and are written to disk every 500 ms and on quit. Crash marks in the index repair any drift on the next start.

The full design and its reasoning are in [the design doc](superpowers/specs/2026-12-18-waymark-design.md).
