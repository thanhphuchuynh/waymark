use std::path::Path;

use rusqlite::{Connection, params, params_from_iter, types::Value};

use crate::query::Query;
use crate::{NoteFilter, NoteMeta, NoteSummary, Result};

/// Search index: a disposable cache rebuilt from the note documents.
pub struct Index {
    conn: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes(
  id TEXT PRIMARY KEY, meta_json TEXT NOT NULL, notebook_id TEXT, status TEXT,
  pinned INTEGER NOT NULL, trashed INTEGER NOT NULL, updated_at INTEGER NOT NULL, snippet TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS note_tags(id TEXT NOT NULL, tag TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS note_tags_id ON note_tags(id);
CREATE TABLE IF NOT EXISTS dirty(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS unsent(id TEXT PRIMARY KEY);
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(id UNINDEXED, title, body, tokenize = 'unicode61 remove_diacritics 2');
";

/// FTS5 string literal: user text is never parsed as FTS syntax.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn snippet(body: &str) -> String {
    body.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect()
}

/// Builds `WHERE` conditions + params shared by search and list.
struct Where {
    conds: Vec<String>,
    params: Vec<Value>,
}

impl Where {
    fn new(trashed: bool) -> Where {
        Where {
            conds: vec!["n.trashed = ?".into()],
            params: vec![Value::Integer(trashed as i64)],
        }
    }
    fn tag(&mut self, tag: &str) {
        self.conds
            .push("EXISTS (SELECT 1 FROM note_tags t WHERE t.id = n.id AND t.tag = ?)".into());
        self.params.push(Value::Text(tag.to_string()));
    }
    fn books(&mut self, ids: &[String]) {
        if ids.is_empty() {
            self.conds.push("0".into());
            return;
        }
        self.conds.push(format!(
            "n.notebook_id IN ({})",
            vec!["?"; ids.len()].join(",")
        ));
        self.params
            .extend(ids.iter().map(|i| Value::Text(i.clone())));
    }
}

impl Index {
    pub fn open(path: &Path) -> Result<Index> {
        let conn = Connection::open(path)?;
        // A cache: WAL without fsync per write keeps per-keystroke updates cheap.
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Index { conn })
    }

    pub fn is_empty(&self) -> Result<bool> {
        let n: i64 = self
            .conn
            .query_row("SELECT count(*) FROM notes", [], |r| r.get(0))?;
        Ok(n == 0)
    }

    pub fn clear(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM notes; DELETE FROM note_tags; DELETE FROM notes_fts; DELETE FROM dirty;",
        )?;
        Ok(())
    }

    pub fn upsert(&self, meta: &NoteMeta, body: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for table in ["notes", "note_tags", "notes_fts"] {
            tx.execute(&format!("DELETE FROM {table} WHERE id = ?"), [&meta.id])?;
        }
        tx.execute(
            "INSERT INTO notes(id, meta_json, notebook_id, status, pinned, trashed, updated_at, snippet)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                meta.id,
                serde_json::to_string(meta).expect("meta json"),
                meta.notebook_id,
                meta.status.map(|s| s.as_str()),
                meta.pinned,
                meta.trashed,
                meta.updated_at,
                snippet(body)
            ],
        )?;
        for t in &meta.tags {
            tx.execute(
                "INSERT INTO note_tags(id, tag) VALUES (?, ?)",
                params![meta.id, t],
            )?;
        }
        tx.execute(
            "INSERT INTO notes_fts(id, title, body) VALUES (?, ?, ?)",
            params![meta.id, meta.title, body],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Marks a note as about to be rewritten; `upsert` clears it. A mark left after a crash means the row may be stale.
    /// Every note's body (live and trashed): used to find which images are still referenced.
    pub fn bodies(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT body FROM notes_fts")?;
        let rows = st
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Newest `updated_at` of any note (0 when empty).
    pub fn last_update(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT coalesce(max(updated_at), 0) FROM notes", [], |r| {
                r.get(0)
            })?)
    }

    /// Notes (live or trashed) updated at or after `ms`, or marked unsent.
    pub fn changed_since(&self, ms: i64) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT id FROM notes WHERE updated_at >= ? UNION SELECT id FROM unsent")?;
        let rows = st
            .query_map([ms], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// For changes that leave `updated_at` alone: keeps the note in `changed_since` until `sent`.
    // ponytail: not rebuildable from the notes (`clear` leaves it); if index.db is deleted first,
    // the change goes out with the note's next edit.
    pub fn mark_unsent(&self, id: &str) -> Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO unsent(id) VALUES (?)", [id])?;
        Ok(())
    }

    pub fn sent(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM unsent WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn mark_dirty(&self, id: &str) -> Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO dirty(id) VALUES (?)", [id])?;
        Ok(())
    }

    pub fn clear_dirty(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM dirty WHERE id = ?", [id])?;
        Ok(())
    }

    /// Ids that need reindexing at startup: marked dirty, or with a row in neither direction.
    pub fn ids(&self) -> Result<(Vec<String>, Vec<String>)> {
        let col = |sql: &str| -> Result<Vec<String>> {
            let mut st = self.conn.prepare(sql)?;
            let rows = st
                .query_map([], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            Ok(rows)
        };
        Ok((col("SELECT id FROM notes")?, col("SELECT id FROM dirty")?))
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM notes WHERE id = ?", [id])?;
        self.conn
            .execute("DELETE FROM note_tags WHERE id = ?", [id])?;
        self.conn
            .execute("DELETE FROM notes_fts WHERE id = ?", [id])?;
        self.conn.execute("DELETE FROM dirty WHERE id = ?", [id])?;
        Ok(())
    }

    fn run(&self, w: Where, limit: Option<usize>) -> Result<Vec<NoteSummary>> {
        let sql = format!(
            "SELECT n.meta_json, n.snippet FROM notes n WHERE {} ORDER BY n.pinned DESC, n.updated_at DESC{}",
            w.conds.join(" AND "),
            limit.map(|l| format!(" LIMIT {l}")).unwrap_or_default()
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(w.params), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = vec![];
        for row in rows {
            let (json, snippet) = row?;
            if let Ok(meta) = serde_json::from_str(&json) {
                out.push(NoteSummary { meta, snippet });
            }
        }
        Ok(out)
    }

    /// Live notes matching `q`. `book_ids` is the resolved `book:` filter (None = no filter).
    pub fn search(&self, q: &Query, book_ids: Option<&[String]>) -> Result<Vec<NoteSummary>> {
        let mut w = Where::new(false);
        // Plain terms match as prefixes so results appear while typing.
        let mut positive: Vec<String> = q.terms.iter().map(|t| format!("{}*", quote(t))).collect();
        positive.extend(q.phrases.iter().map(|p| quote(p)));
        positive.extend(
            q.title_terms
                .iter()
                .map(|t| format!("title : {}*", quote(t))),
        );
        if !positive.is_empty() {
            w.conds
                .push("n.id IN (SELECT id FROM notes_fts WHERE notes_fts MATCH ?)".into());
            w.params.push(Value::Text(positive.join(" AND ")));
        }
        for x in &q.excluded {
            w.conds
                .push("n.id NOT IN (SELECT id FROM notes_fts WHERE notes_fts MATCH ?)".into());
            w.params.push(Value::Text(quote(x)));
        }
        for t in &q.tags {
            w.tag(t);
        }
        if let Some(s) = q.status {
            w.conds.push("n.status = ?".into());
            w.params.push(Value::Text(s.as_str().into()));
        }
        if let Some(ids) = book_ids {
            w.books(ids);
        }
        self.run(w, Some(200))
    }

    /// Notes matching a sidebar filter. `f.notebook_id` is ignored here: the caller resolves
    /// it (with descendants) into `book_ids`.
    pub fn list(&self, f: &NoteFilter, book_ids: Option<&[String]>) -> Result<Vec<NoteSummary>> {
        let mut w = Where::new(f.trashed);
        if let Some(t) = &f.tag {
            w.tag(t);
        }
        if let Some(s) = f.status {
            w.conds.push("n.status = ?".into());
            w.params.push(Value::Text(s.as_str().into()));
        }
        if let Some(ids) = book_ids {
            w.books(ids);
        }
        self.run(w, None)
    }
}
