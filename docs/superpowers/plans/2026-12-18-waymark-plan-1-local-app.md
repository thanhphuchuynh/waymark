# Waymark Plan 1 — Local Desktop App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A working, offline-only Waymark desktop app: write Markdown notes in a CodeMirror editor, organize them in nested notebooks with tags and statuses, and search them, with every note stored as a Loro CRDT document on disk.

**Architecture:** A UI-free Rust crate `waymark-core` owns all data: one Loro doc per note, one workspace Loro doc (notebook tree + tag colors), snapshots on disk, and a rebuildable SQLite FTS5 index. A thin Tauri 2 shell exposes `Vault` methods as commands to a SolidJS + CodeMirror 6 frontend. The editor sends text changes (UTF-16 offsets) to Rust; Rust applies them to the note's Loro text.

**Tech Stack:** Rust 1.94, loro 1.21, rusqlite 0.44 (`bundled`), uuid 1.29 (`v7`), serde, thiserror 2, tempfile 3 (tests); Tauri 2.13; SolidJS 2, Vite 8, CodeMirror 6 (`codemirror`, `@codemirror/lang-markdown`, `@replit/codemirror-vim`), `marked`, `dompurify`, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-18-waymark-design.md`

**This is Plan 1 of 5.** Later plans, each on top of this one:
2. Sync + encryption (change files, device registry, vault.json, OpenDAL folder backend, keychain).
3. Images (content-addressed blobs, `wm-img://` protocol, blob sync, GC).
4. MCP server (`crates/mcp`, app↔MCP concurrency).
5. Export + release (Markdown folder export, CI on 3 OSes, unsigned builds, Homebrew cask, updater, CONTRIBUTING, docs site).

## Global Constraints

- Name: **Waymark**. Crates `waymark-core`, `waymark-app`. Bundle id `app.waymark.desktop`.
- License: MIT OR Apache-2.0 (both `LICENSE-MIT` and `LICENSE-APACHE` at repo root).
- `crates/core` must not depend on Tauri or any UI crate (mobile and MCP reuse it).
- IDs are UUIDv7 strings. Timestamps are Unix milliseconds (`i64`).
- Statuses: exactly `active`, `on_hold`, `completed`, `dropped` (serde snake_case); a note may have none.
- The SQLite index is a cache: deleting `index.sqlite` must lose nothing; `Vault::open` rebuilds it when missing or unreadable.
- Look: ground `#111418`, accent `#F2A93B`, Inter for UI, JetBrains Mono for the editor, three panes (sidebar · note list · editor) as in the mockup https://claude.ai/artifact/QZThPjza898MaK3phnrQCj. App icon: "Stacked stones" (amber rounded square, three dark stones narrowing upward).
- Scale target: 10,000 notes; opening a note and typing must stay instant on a 1 MB note.

## Review Focus

1. **Emoji / non-BMP text in edits** — CodeMirror offsets are UTF-16; a mismatch with Loro's index corrupts notes. Expect `"a😀b"` edits to land exactly. Test in Task 6.
2. **HTML or `<script>` inside a note** rendered in preview — the webview can call Tauri commands, so unsanitized HTML is code execution. Expect scripts and `on*` handlers stripped. Test in Task 8.
3. **Crash or power loss mid-save** — expect the previous snapshot intact, never a truncated file. Writes go temp file + fsync + rename. Test in Task 4.
4. **Odd search input** (`"unclosed`, `*`, a lone `-`, `book:` with no value, `NEAR`, `AND`) — expect results or empty, never an error shown to the user. Test in Task 5.
5. **Deleting a notebook that holds notes or sub-notebooks** — expect nothing lost: its notes go to Trash (restorable), sub-notebooks are deleted with it. Test in Task 6.

---

## File Structure

```
Cargo.toml                         workspace: crates/core, app/src-tauri
LICENSE-MIT, LICENSE-APACHE, README.md, .gitignore
crates/core/
  Cargo.toml
  src/lib.rs        re-exports
  src/error.rs      Error, Result
  src/model.rs      NoteId, Status, NoteMeta, NoteSummary, TextChange, MetaPatch, Notebook, TagDef, NoteFilter
  src/note.rs       NoteDoc: one Loro doc per note
  src/workspace.rs  WorkspaceDoc: notebook tree + tag colors
  src/store.rs      atomic snapshot files on disk
  src/query.rs      search-query parser
  src/index.rs      SQLite FTS5 index
  src/vault.rs      Vault: the public API used by the app (and later MCP)
  tests/*.rs        integration tests per module
app/
  package.json, vite.config.ts, tsconfig.json, index.html
  src-tauri/Cargo.toml, tauri.conf.json, build.rs, icons/, src/main.rs, src/commands.rs
  src/index.tsx, App.tsx, api.ts, theme.css
  src/components/Sidebar.tsx, NoteList.tsx, EditorPane.tsx, Preview.tsx, Palette.tsx
  src/lib/changes.ts   CodeMirror ChangeSet → TextChange[]
  src/lib/render.ts    Markdown → sanitized HTML
  src/lib/*.test.ts    Vitest
```

## Shared types (defined in Task 2, used everywhere)

```rust
pub type NoteId = String;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status { Active, OnHold, Completed, Dropped }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NoteMeta {
    pub id: NoteId, pub title: String, pub notebook_id: Option<String>,
    pub tags: Vec<String>, pub status: Option<Status>,
    pub pinned: bool, pub trashed: bool, pub created_at: i64, pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NoteSummary { pub meta: NoteMeta, pub snippet: String } // snippet: first 160 chars of body, whitespace collapsed

/// UTF-16 code-unit offsets into the body as it was BEFORE this batch.
/// A batch is sorted by `from`, non-overlapping.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TextChange { pub from: usize, pub to: usize, pub insert: String }

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct MetaPatch {
    pub notebook_id: Option<Option<String>>, pub tags: Option<Vec<String>>,
    pub status: Option<Option<Status>>, pub pinned: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Notebook { pub id: String, pub name: String, pub children: Vec<Notebook> }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TagDef { pub name: String, pub color: String }

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct NoteFilter {
    pub notebook_id: Option<String>, // includes descendant notebooks
    pub tag: Option<String>, pub status: Option<Status>,
    pub trashed: bool,               // false = live notes, true = Trash
}
```

TypeScript mirrors these in `app/src/api.ts` (camelCase via `#[serde(rename_all = "camelCase")]` on structs — add it to every struct above).

---

### Task 1: Repository and workspace scaffold

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `LICENSE-MIT`, `LICENSE-APACHE`, `README.md`, `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/core/src/error.rs`

**Interfaces:**
- Produces: `waymark_core::{Error, Result}`; `Error` variants `Io(std::io::Error)`, `Loro(String)`, `Sqlite(rusqlite::Error)`, `NotFound(String)`, `Invalid(String)` via `thiserror`.

- [ ] **Step 1:** `git init`, workspace `Cargo.toml` with `members = ["crates/core"]` (app added in Task 7), `resolver = "3"`, `edition = "2024"`.
- [ ] **Step 2:** `crates/core/Cargo.toml` deps: `loro = "1.21"`, `rusqlite = { version = "0.44", features = ["bundled"] }`, `uuid = { version = "1.29", features = ["v7"] }`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `thiserror = "2"`; dev-dep `tempfile = "3"`.
- [ ] **Step 3:** `.gitignore`: `target/`, `node_modules/`, `app/dist/`. README: one paragraph from the spec's Intent + "status: pre-alpha".
- [ ] **Step 4:** Run `cargo build -p waymark-core` → builds with no warnings.
- [ ] **Step 5:** Commit `chore: scaffold Waymark workspace`.

### Task 2: Shared model types

**Files:**
- Create: `crates/core/src/model.rs`, `crates/core/tests/model.rs`

**Interfaces:**
- Produces: every type in "Shared types" above, plus `pub fn new_id() -> NoteId` (UUIDv7) and `pub fn now_ms() -> i64`.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn status_serializes_snake_case() {
    assert_eq!(serde_json::to_string(&Status::OnHold).unwrap(), "\"on_hold\"");
}
#[test]
fn meta_serializes_camel_case() {
    let m = NoteMeta { id: "x".into(), title: "t".into(), notebook_id: None, tags: vec![],
        status: None, pinned: false, trashed: false, created_at: 1, updated_at: 2 };
    let v = serde_json::to_value(&m).unwrap();
    assert!(v.get("notebookId").is_some() && v.get("createdAt").is_some());
}
#[test]
fn ids_are_v7_and_sortable() {
    let a = new_id(); let b = new_id();
    assert_eq!(uuid::Uuid::parse_str(&a).unwrap().get_version_num(), 7);
    assert!(a < b);
}
```

- [ ] **Step 2:** Run `cargo test -p waymark-core --test model` → FAIL (unresolved items).
- [ ] **Step 3:** Implement `model.rs`; re-export from `lib.rs`.
- [ ] **Step 4:** Run the test → PASS.
- [ ] **Step 5:** Commit `feat(core): shared model types`.

### Task 3: NoteDoc and WorkspaceDoc (Loro documents)

**Files:**
- Create: `crates/core/src/note.rs`, `crates/core/src/workspace.rs`, `crates/core/tests/docs.rs`

**Interfaces:**
- Consumes: Task 2 types.
- Produces:
  - `NoteDoc::new(id: &str, notebook_id: Option<&str>, now: i64) -> NoteDoc`
  - `NoteDoc::from_snapshot(bytes: &[u8]) -> Result<NoteDoc>`; `fn snapshot(&self) -> Vec<u8>`
  - `fn meta(&self) -> NoteMeta`; `fn body(&self) -> String`
  - `fn set_title(&mut self, title: &str, now: i64)`
  - `fn apply_changes(&mut self, changes: &[TextChange], now: i64) -> Result<()>` — `Err(Invalid)` if any `to` > body UTF-16 length, `from > to`, or batch unsorted/overlapping; on error the doc is unchanged.
  - `fn patch_meta(&mut self, patch: &MetaPatch, now: i64)`; `fn set_trashed(&mut self, trashed: bool, now: i64)`
  - `WorkspaceDoc::new() -> WorkspaceDoc`, `from_snapshot`, `snapshot`
  - `fn notebooks(&self) -> Vec<Notebook>` (roots in creation order, children nested)
  - `fn create_notebook(&mut self, name: &str, parent: Option<&str>) -> Result<String>`
  - `fn rename_notebook(&mut self, id: &str, name: &str) -> Result<()>`
  - `fn move_notebook(&mut self, id: &str, new_parent: Option<&str>) -> Result<()>` — `Err(Invalid)` when moving into itself or a descendant
  - `fn delete_notebook(&mut self, id: &str) -> Result<Vec<String>>` — returns ids of it and all descendants
  - `fn descendants(&self, id: &str) -> Vec<String>` (includes `id`)
  - `fn tags(&self) -> Vec<TagDef>`; `fn set_tag_color(&mut self, name: &str, color: &str)`

Doc layout: note doc has `LoroText` containers `"title"` and `"body"` and a `LoroMap` `"meta"` (tags as a `LoroList` of strings). Workspace doc has a `LoroTree` `"notebooks"` (node meta map holds `name`) and a `LoroMap` `"tags"` name→color. Apply edits with Loro's UTF-16 text operations (`insert_utf16` / `delete_utf16` on `LoroText`; confirm names on docs.rs for loro 1.21) in **descending `from` order** so earlier offsets stay valid.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn edits_apply_in_utf16_offsets() {
    let mut n = NoteDoc::new("n1", None, 0);
    n.apply_changes(&[TextChange { from: 0, to: 0, insert: "a😀b".into() }], 1).unwrap();
    // "😀" is 2 UTF-16 units: replace "b" (offset 3..4)
    n.apply_changes(&[TextChange { from: 3, to: 4, insert: "c".into() }], 2).unwrap();
    assert_eq!(n.body(), "a😀c");
    assert_eq!(n.meta().updated_at, 2);
}
#[test]
fn batch_uses_pre_batch_offsets() {
    let mut n = NoteDoc::new("n1", None, 0);
    n.apply_changes(&[TextChange { from: 0, to: 0, insert: "hello world".into() }], 1).unwrap();
    n.apply_changes(&[
        TextChange { from: 0, to: 5, insert: "HELLO".into() },
        TextChange { from: 6, to: 11, insert: "there".into() },
    ], 2).unwrap();
    assert_eq!(n.body(), "HELLO there");
}
#[test]
fn bad_range_is_rejected_and_doc_unchanged() {
    let mut n = NoteDoc::new("n1", None, 0);
    n.apply_changes(&[TextChange { from: 0, to: 0, insert: "abc".into() }], 1).unwrap();
    assert!(n.apply_changes(&[TextChange { from: 2, to: 9, insert: "x".into() }], 2).is_err());
    assert_eq!(n.body(), "abc");
}
#[test]
fn snapshot_roundtrip_keeps_everything() {
    let mut n = NoteDoc::new("n1", Some("b1"), 0);
    n.set_title("Sync protocol", 1);
    n.patch_meta(&MetaPatch { tags: Some(vec!["sync".into()]), status: Some(Some(Status::Active)), ..Default::default() }, 2);
    let back = NoteDoc::from_snapshot(&n.snapshot()).unwrap();
    assert_eq!(back.meta(), n.meta());
}
#[test]
fn notebook_tree_ops() {
    let mut w = WorkspaceDoc::new();
    let work = w.create_notebook("Work", None).unwrap();
    let wm = w.create_notebook("waymark", Some(&work)).unwrap();
    assert_eq!(w.notebooks()[0].children[0].name, "waymark");
    assert!(w.move_notebook(&work, Some(&wm)).is_err());
    let gone = w.delete_notebook(&work).unwrap();
    assert_eq!(gone.len(), 2);
    assert!(w.notebooks().is_empty());
}
```

- [ ] **Step 2:** Run `cargo test -p waymark-core --test docs` → FAIL.
- [ ] **Step 3:** Implement `note.rs` and `workspace.rs` as specified.
- [ ] **Step 4:** Run the tests → PASS.
- [ ] **Step 5:** Commit `feat(core): note and workspace Loro documents`.

### Task 4: On-disk store with atomic writes

**Files:**
- Create: `crates/core/src/store.rs`, `crates/core/tests/store.rs`

**Interfaces:**
- Produces:
  - `Store::open(root: &Path) -> Result<Store>` — creates `root/notes/` if missing.
  - `fn write_note(&self, id: &str, snapshot: &[u8]) -> Result<()>` → `root/notes/<id>.loro`
  - `fn read_note(&self, id: &str) -> Result<Vec<u8>>` (`Err(NotFound)` if absent)
  - `fn note_ids(&self) -> Result<Vec<String>>` (ignores non-`.loro` files and `*.tmp`)
  - `fn write_workspace(&self, snapshot: &[u8]) -> Result<()>` / `fn read_workspace(&self) -> Result<Option<Vec<u8>>>` → `root/workspace.loro`
  - `fn index_path(&self) -> PathBuf` → `root/index.sqlite`

Every write: write `<name>.tmp`, `sync_all`, `rename` over the target.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn write_then_read() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.write_note("n1", b"abc").unwrap();
    assert_eq!(s.read_note("n1").unwrap(), b"abc");
    assert_eq!(s.note_ids().unwrap(), vec!["n1".to_string()]);
}
#[test]
fn leftover_tmp_file_does_not_hide_good_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.write_note("n1", b"good").unwrap();
    std::fs::write(dir.path().join("notes/n1.loro.tmp"), b"tru").unwrap(); // simulated crash mid-write
    assert_eq!(s.read_note("n1").unwrap(), b"good");
    assert_eq!(s.note_ids().unwrap(), vec!["n1".to_string()]);
}
#[test]
fn missing_note_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    assert!(matches!(s.read_note("nope"), Err(Error::NotFound(_))));
}
```

- [ ] **Step 2:** Run `cargo test -p waymark-core --test store` → FAIL.
- [ ] **Step 3:** Implement `store.rs`.
- [ ] **Step 4:** Run → PASS.
- [ ] **Step 5:** Commit `feat(core): atomic snapshot store`.

### Task 5: Query parser and FTS5 index

**Files:**
- Create: `crates/core/src/query.rs`, `crates/core/src/index.rs`, `crates/core/tests/search.rs`

**Interfaces:**
- Produces:
  - `pub struct Query { pub terms: Vec<String>, pub phrases: Vec<String>, pub excluded: Vec<String>, pub title_terms: Vec<String>, pub book: Option<String>, pub tags: Vec<String>, pub status: Option<Status> }`
  - `pub fn parse_query(input: &str) -> Query` — never fails. Qualifiers `book:`, `tag:`, `status:` (`active|on_hold|onhold|completed|dropped`, else ignored), `title:`; `"quoted phrase"` (unclosed quote = phrase to end of input); `-word` excludes; qualifier values may be quoted (`book:"api design"`); empty qualifier values ignored.
  - `Index::open(path: &Path) -> Result<Index>`; `fn is_empty(&self) -> Result<bool>`; `fn clear(&self) -> Result<()>`
  - `fn upsert(&self, meta: &NoteMeta, body: &str, notebook_path: &[String]) -> Result<()>` — `notebook_path` = names from root to the note's notebook, lowercased.
  - `fn remove(&self, id: &str) -> Result<()>`
  - `fn search(&self, q: &Query, book_ids: Option<&[String]>) -> Result<Vec<NoteSummary>>` — live notes only, pinned first then `updated_at` desc, limit 200. `book_ids` is resolved by the Vault (Task 6) from `q.book`.
  - `fn list(&self, f: &NoteFilter, book_ids: Option<&[String]>) -> Result<Vec<NoteSummary>>` — same order, no limit.

Schema: table `notes(id PRIMARY KEY, meta_json, notebook_id, status, pinned, trashed, updated_at, snippet)`, table `note_tags(id, tag)`, FTS5 virtual table `notes_fts(id UNINDEXED, title, body)` with `tokenize = 'unicode61 remove_diacritics 2'`. Build the FTS `MATCH` string yourself from `Query`: every term/phrase/excluded value wrapped in double quotes with inner `"` doubled, so user text is never parsed as FTS syntax; `title:` terms use the `title :` column filter. If the match string would be empty, skip `MATCH` and filter on columns only.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn parses_qualifiers() {
    let q = parse_query(r#"sync book:"api design" tag:rust -draft status:on_hold "change files" title:proto"#);
    assert_eq!(q.terms, vec!["sync"]);
    assert_eq!(q.book.as_deref(), Some("api design"));
    assert_eq!(q.tags, vec!["rust"]);
    assert_eq!(q.excluded, vec!["draft"]);
    assert_eq!(q.status, Some(Status::OnHold));
    assert_eq!(q.phrases, vec!["change files"]);
    assert_eq!(q.title_terms, vec!["proto"]);
}
#[test]
fn hostile_queries_never_error() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(&dir.path().join("i.sqlite")).unwrap();
    for s in [r#""unclosed"#, "*", "-", "book:", "NEAR", "AND OR NOT", "a\"b", "tag:", "((", "^"] {
        assert!(ix.search(&parse_query(s), None).is_ok(), "query {s:?} errored");
    }
}
#[test]
fn finds_by_body_tag_and_excludes() {
    let dir = tempfile::tempdir().unwrap();
    let ix = Index::open(&dir.path().join("i.sqlite")).unwrap();
    let mut a = meta("a", "Sync protocol"); a.tags = vec!["rust".into()];
    let b = meta("b", "Draft sync idea");
    ix.upsert(&a, "Each device appends change files", &[]).unwrap();
    ix.upsert(&b, "change files maybe draft", &[]).unwrap();
    let ids = |q: &str| ix.search(&parse_query(q), None).unwrap().into_iter().map(|s| s.meta.id).collect::<Vec<_>>();
    assert_eq!(ids("\"change files\" tag:rust"), vec!["a"]);
    assert_eq!(ids("change -draft"), vec!["a"]);
}
// helper in the test file: fn meta(id, title) -> NoteMeta with defaults, updated_at = 1
```

- [ ] **Step 2:** Run `cargo test -p waymark-core --test search` → FAIL.
- [ ] **Step 3:** Implement `query.rs` and `index.rs`.
- [ ] **Step 4:** Run → PASS.
- [ ] **Step 5:** Commit `feat(core): query parser and FTS5 index`.

### Task 6: Vault — the public API

**Files:**
- Create: `crates/core/src/vault.rs`, `crates/core/tests/vault.rs`

**Interfaces:**
- Consumes: Tasks 2–5.
- Produces (all `&mut self` unless noted, all return `Result`):
  - `Vault::open(root: &Path) -> Result<Vault>` — loads workspace (or creates it); rebuilds the index from all note snapshots when the index file is missing, unopenable, or empty while notes exist.
  - `create_note(notebook_id: Option<&str>) -> NoteMeta`
  - `note(id) -> (NoteMeta, String)` (meta, body) — `&mut self`: loads the doc lazily and caches it.
  - `apply_edit(id, changes: &[TextChange]) -> NoteMeta`
  - `set_title(id, title: &str) -> NoteMeta`
  - `update_meta(id, patch: &MetaPatch) -> NoteMeta` — unknown `notebook_id` → `Err(Invalid)`; tags trimmed, lowercased, deduped; unknown tags get a default color in the workspace.
  - `trash_note(id)`, `restore_note(id)` (if its notebook no longer exists, restore with `notebook_id = None`), `empty_trash() -> usize` (deletes snapshot files + index rows).
  - `list_notes(&self, f: &NoteFilter) -> Vec<NoteSummary>`; `search(&self, q: &str) -> Vec<NoteSummary>`
  - `notebooks(&self) -> Vec<Notebook>`, `create_notebook(name, parent: Option<&str>) -> String`, `rename_notebook`, `move_notebook`, `delete_notebook(id)` — trashes every note in it and its descendants.
  - `tags(&self) -> Vec<TagDef>`, `set_tag_color(name, color)`

Every mutation: update the doc, write its snapshot via `Store`, upsert the index. `// ponytail: full snapshot per edit; switch to append-only updates + periodic compaction if large notes make saves slow.`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn note_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut v = Vault::open(dir.path()).unwrap();
        let m = v.create_note(None).unwrap();
        v.apply_edit(&m.id, &[TextChange { from: 0, to: 0, insert: "# Hi 😀".into() }]).unwrap();
        m.id
    };
    let mut v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "# Hi 😀");
}
#[test]
fn deleting_index_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    { let mut v = Vault::open(dir.path()).unwrap();
      let m = v.create_note(None).unwrap();
      v.apply_edit(&m.id, &[TextChange { from: 0, to: 0, insert: "findme".into() }]).unwrap(); }
    std::fs::remove_file(dir.path().join("index.sqlite")).unwrap();
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.search("findme").unwrap().len(), 1);
}
#[test]
fn deleting_notebook_trashes_notes_in_subtree() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let sub = v.create_notebook("waymark", Some(&work)).unwrap();
    let n = v.create_note(Some(&sub)).unwrap();
    v.delete_notebook(&work).unwrap();
    let trash = v.list_notes(&NoteFilter { trashed: true, ..Default::default() }).unwrap();
    assert_eq!(trash[0].meta.id, n.id);
    v.restore_note(&n.id).unwrap();
    assert_eq!(v.note(&n.id).unwrap().0.notebook_id, None);
}
#[test]
fn book_qualifier_includes_sub_notebooks() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let sub = v.create_notebook("waymark", Some(&work)).unwrap();
    let n = v.create_note(Some(&sub)).unwrap();
    v.apply_edit(&n.id, &[TextChange { from: 0, to: 0, insert: "loro".into() }]).unwrap();
    assert_eq!(v.search("loro book:work").unwrap().len(), 1);
    assert_eq!(v.search("loro book:personal").unwrap().len(), 0);
}
#[test]
fn tags_are_normalized() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let n = v.create_note(None).unwrap();
    let m = v.update_meta(&n.id, &MetaPatch { tags: Some(vec![" Rust".into(), "rust".into()]), ..Default::default() }).unwrap();
    assert_eq!(m.tags, vec!["rust"]);
    assert!(v.tags().iter().any(|t| t.name == "rust"));
}
```

- [ ] **Step 2:** Run `cargo test -p waymark-core --test vault` → FAIL.
- [ ] **Step 3:** Implement `vault.rs`. `book:` resolves by case-insensitive notebook name → that notebook's `descendants`, union over all notebooks with that name; no match → empty result.
- [ ] **Step 4:** Run `cargo test -p waymark-core` → all PASS.
- [ ] **Step 5:** Commit `feat(core): Vault API`.

### Task 7: Tauri shell and commands

**Files:**
- Create: `app/` (Vite + Solid + TS), `app/src-tauri/{Cargo.toml, build.rs, tauri.conf.json, src/main.rs, src/commands.rs, icons/}`, `app/src/api.ts`
- Modify: root `Cargo.toml` members += `app/src-tauri`

**Interfaces:**
- Consumes: `Vault` (Task 6).
- Produces: Tauri commands, one per Vault method, snake_case names identical to the Vault methods (`create_note`, `note`, `apply_edit`, `set_title`, `update_meta`, `trash_note`, `restore_note`, `empty_trash`, `list_notes`, `search`, `notebooks`, `create_notebook`, `rename_notebook`, `move_notebook`, `delete_notebook`, `tags`, `set_tag_color`). State: `Mutex<Vault>` opened at `app_data_dir()/vault`. Errors returned to JS as strings.
- `app/src/api.ts`: typed wrappers `api.createNote(notebookId?)`, `api.applyEdit(id, changes)` … returning the TS mirrors of the shared types.

- [ ] **Step 1:** Scaffold with `pnpm create tauri-app` (Solid + TypeScript, pnpm), move into `app/`, set product name `Waymark`, identifier `app.waymark.desktop`, window 1280×800 min 900×600, title bar default.
- [ ] **Step 2:** Generate icons: draw the Stacked stones mark as `app/src-tauri/icons/icon.svg` (100×100 viewBox: rounded rect rx 22 fill `#F2A93B`; rects fill `#111418` at x22 y64 w56 h14, x30 y46 w40 h14, x39 y28 w22 h14, all rx 7), then `pnpm tauri icon app/src-tauri/icons/icon.svg`.
- [ ] **Step 3:** Implement `commands.rs` + register in `main.rs`; `api.ts` wrappers.
- [ ] **Step 4:** Run `pnpm --dir app tauri dev` → window opens; in devtools console `await window.__TAURI__.core.invoke('create_note', {})` returns a note with a UUIDv7 id. (Enable `withGlobalTauri` for dev only, or test via `api.ts` from a temporary button removed before commit.)
- [ ] **Step 5:** Commit `feat(app): Tauri shell exposing Vault commands`.

### Task 8: Editor pane with live preview

**Files:**
- Create: `app/src/components/EditorPane.tsx`, `app/src/components/Preview.tsx`, `app/src/lib/changes.ts`, `app/src/lib/render.ts`, `app/src/lib/changes.test.ts`, `app/src/lib/render.test.ts`

**Interfaces:**
- Consumes: `api.note`, `api.applyEdit`, `api.setTitle`, `api.updateMeta`.
- Produces: `toTextChanges(changes: ChangeSet): TextChange[]` (uses `iterChanges` `fromA/toA` — CodeMirror positions are already UTF-16, so no conversion); `renderMarkdown(src: string): string` (marked with GFM, then DOMPurify with default config + `FORBID_TAGS: ['style']`, `FORBID_ATTR` for all `on*` is DOMPurify's default).

Behavior: title input above the editor; Edit / Split / Preview toggle (default Split); status picker; tag input; pin toggle. Typing `[[` opens CodeMirror autocomplete over `api.search` titles and inserts `[[Title]]`; the preview renders `[[Title]]` as a link that opens the first note with that title. Edits are batched and sent every 300 ms or on blur (compose batches with `ChangeSet.compose` before converting so offsets stay pre-batch). Vim keymap toggle persisted in `localStorage` (shown in status bar as "Vim · NORMAL" when on). Editor font JetBrains Mono 13px/22px; preview Inter.

- [ ] **Step 1: Write the failing tests**

```ts
test('composed batch uses pre-batch UTF-16 offsets', () => {
  const s = EditorState.create({ doc: 'a😀b' })
  const c1 = s.changes({ from: 3, to: 4, insert: 'c' })      // replace b
  const c2 = c1.compose(s.update({ changes: c1 }).state.changes({ from: 0, insert: 'X' }))
  expect(toTextChanges(c2)).toEqual([{ from: 0, to: 0, insert: 'X' }, { from: 3, to: 4, insert: 'c' }])
})
test('preview strips scripts and handlers', () => {
  const html = renderMarkdown('<script>alert(1)</script><img src=x onerror="alert(1)">\n\n# Hi')
  expect(html).not.toMatch(/<script|onerror/i)
  expect(html).toContain('<h1')
})
test('preview renders GFM task lists and tables', () => {
  expect(renderMarkdown('- [x] done')).toContain('type="checkbox"')
  expect(renderMarkdown('|a|b|\n|-|-|\n|1|2|')).toContain('<table')
})
```

- [ ] **Step 2:** Run `pnpm --dir app vitest run` → FAIL.
- [ ] **Step 3:** Implement `changes.ts`, `render.ts`, `EditorPane.tsx`, `Preview.tsx`.
- [ ] **Step 4:** Run vitest → PASS. Then `pnpm --dir app tauri dev`: type `# Hello 😀`, quit, relaunch → text is still there.
- [ ] **Step 5:** Commit `feat(app): CodeMirror editor with sanitized preview`.

### Task 9: Sidebar, note list, command palette

**Files:**
- Create: `app/src/App.tsx`, `app/src/theme.css`, `app/src/components/Sidebar.tsx`, `app/src/components/NoteList.tsx`, `app/src/components/Palette.tsx`

**Interfaces:**
- Consumes: all `api.*` wrappers; `EditorPane` (Task 8).

Behavior, matching the mockup:
- Sidebar (248 px): Notebooks tree (create, rename inline, drag to re-parent, delete with confirm "Notes move to Trash"), Statuses with counts, Tags as colored chips, Trash at the bottom with "Empty Trash" (confirm).
- Note list (320 px): header with notebook name + count + New note button; rows show title, time, 2-line snippet, status chip, tags; pinned first. Selecting a sidebar item sets the `NoteFilter`.
- ⌘K / Ctrl+K palette: search box over `api.search` (debounced 120 ms) plus commands "New note", "Toggle Vim", "Show Trash"; arrows + Enter, Esc closes.
- Colors and fonts from Global Constraints; text contrast ≥ 4.5:1.

- [ ] **Step 1:** Build the three-pane layout and wire filters.
- [ ] **Step 2:** Build the palette.
- [ ] **Step 3:** Manual check in `pnpm --dir app tauri dev`, each must hold:
  - create notebooks Work › waymark, add 3 notes with tags/status → counts update;
  - ⌘K `tag:rust "change files"` finds the right note; `"unclosed` shows no error;
  - delete Work → its notes appear in Trash; restore one → it appears with no notebook;
  - window at 900×600 → no overlapping or clipped panes.
- [ ] **Step 4:** Run `cargo test` and `pnpm --dir app vitest run` → all PASS.
- [ ] **Step 5:** Commit `feat(app): sidebar, note list and command palette`.
