use std::collections::{HashMap, HashSet};
use std::path::Path;

use jiff::ToSpan;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};

use crate::links;
use crate::query::Query;
use crate::reminder::date_in;
use crate::{
    DueFilter, FoundIn, NoteFilter, NoteMeta, NoteSummary, RemindFilter, ReminderBucket,
    ReminderState, ReminderView, Result, due_bucket, reminder_view, upcoming,
};

/// Search index: a disposable cache rebuilt from the note documents.
pub struct Index {
    conn: Connection,
}

/// `user_version` of `SCHEMA`; an older index is dropped, and the vault rebuilds an empty one.
const VERSION: i64 = 4;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes(
  id TEXT PRIMARY KEY, meta_json TEXT NOT NULL, notebook_id TEXT, status TEXT,
  pinned INTEGER NOT NULL, trashed INTEGER NOT NULL, updated_at INTEGER NOT NULL, snippet TEXT NOT NULL,
  due TEXT, reminder_json TEXT);
CREATE TABLE IF NOT EXISTS note_tags(id TEXT NOT NULL, tag TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS note_tags_id ON note_tags(id);
CREATE TABLE IF NOT EXISTS links(src TEXT NOT NULL, target TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS links_src ON links(src);
CREATE INDEX IF NOT EXISTS links_target ON links(target);
CREATE TABLE IF NOT EXISTS dirty(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS unsent(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS scrub_due(x INTEGER PRIMARY KEY);
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(id UNINDEXED, title, body, image_text, transcript, tokenize = 'unicode61 remove_diacritics 2');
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

/// `CROSS JOIN` keeps the search table outside, read once: the other way round it is scanned
/// for every note found.
const LINKING_TO: &str = "
SELECT n.meta_json, f.body FROM notes_fts f CROSS JOIN notes n ON n.id = f.id
WHERE f.id IN (SELECT src FROM links WHERE target = ?1) AND f.id <> ?2 AND n.trashed = 0
ORDER BY n.updated_at DESC, n.id DESC";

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
        self.one_of("n.notebook_id", ids);
    }
    fn one_of(&mut self, column: &str, values: &[String]) {
        if values.is_empty() {
            self.conds.push("0".into());
            return;
        }
        self.conds.push(format!(
            "{column} IN ({})",
            vec!["?"; values.len()].join(",")
        ));
        self.params
            .extend(values.iter().map(|v| Value::Text(v.clone())));
    }
    /// ISO dates compare as strings.
    fn due(&mut self, f: DueFilter, now: i64, here: &str) {
        let Some(today) = date_in(now, here) else {
            return;
        };
        let (cond, days): (&str, &[i64]) = match f {
            DueFilter::Overdue => ("n.due < ?", &[0]),
            DueFilter::Today => ("n.due = ?", &[0]),
            DueFilter::Week => ("n.due > ? AND n.due <= ?", &[0, 6]),
            DueFilter::Any => ("n.due IS NOT NULL", &[]),
            DueFilter::None => ("n.due IS NULL", &[]),
        };
        self.conds.push(cond.into());
        self.params.extend(
            days.iter()
                .map(|d| Value::Text(today.saturating_add(d.days()).to_string())),
        );
    }
}

fn view_of(json: &str, now: i64, here: &str) -> Option<ReminderView> {
    reminder_view(
        &serde_json::from_str::<ReminderState>(json).ok()?,
        now,
        here,
    )
}

fn matches(f: RemindFilter, v: &ReminderView, now: i64, here: &str) -> bool {
    match f {
        RemindFilter::Overdue => v.bucket == ReminderBucket::Overdue,
        // Due now or coming, as long as it falls today.
        RemindFilter::Today => [v.due_at, v.next_at]
            .into_iter()
            .flatten()
            .any(|at| date_in(at, here) == date_in(now, here)),
        RemindFilter::Upcoming => v.bucket == ReminderBucket::Upcoming,
        RemindFilter::Any => true,
    }
}

impl Index {
    pub fn open(path: &Path) -> Result<Index> {
        let conn = Connection::open(path)?;
        // A cache: WAL without fsync per write keeps per-keystroke updates cheap.
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        // Deleted rows are zeroed, so a note's text is gone from the file once it is locked.
        conn.execute_batch("PRAGMA secure_delete=ON;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < VERSION {
            // `unsent` stays: it can't be rebuilt from the notes.
            conn.execute_batch(
                "DROP TABLE IF EXISTS notes; DROP TABLE IF EXISTS note_tags; DROP TABLE IF EXISTS notes_fts; DROP TABLE IF EXISTS links;",
            )?;
            conn.execute_batch(SCHEMA)?;
            conn.pragma_update(None, "user_version", VERSION)?;
        } else {
            conn.execute_batch(SCHEMA)?;
        }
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
            "DELETE FROM notes; DELETE FROM note_tags; DELETE FROM notes_fts; DELETE FROM links; DELETE FROM dirty;",
        )?;
        Ok(())
    }

    pub fn upsert(
        &self,
        meta: &NoteMeta,
        body: &str,
        image_text: &str,
        transcript: &str,
        reminder: Option<&ReminderState>,
        snippet_override: Option<&str>,
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for table in ["notes", "note_tags", "notes_fts"] {
            tx.execute(&format!("DELETE FROM {table} WHERE id = ?"), [&meta.id])?;
        }
        tx.execute("DELETE FROM links WHERE src = ?", [&meta.id])?;
        // A trashed note links to nothing.
        if !meta.trashed {
            let targets: HashSet<String> = links::wiki_links(body)
                .into_iter()
                .map(|r| links::key(&body[r.start + 2..r.end - 2]))
                .filter(|k| !k.is_empty())
                .collect();
            for target in targets {
                tx.execute(
                    "INSERT INTO links(src, target) VALUES (?, ?)",
                    params![meta.id, target],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO notes(id, meta_json, notebook_id, status, pinned, trashed, updated_at, snippet, due, reminder_json)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                meta.id,
                serde_json::to_string(meta).expect("meta json"),
                meta.notebook_id,
                meta.status.map(|s| s.as_str()),
                meta.pinned,
                meta.trashed,
                meta.updated_at,
                snippet_override.map_or_else(|| snippet(body), str::to_string),
                // A date from another device that isn't one counts as no date.
                meta.due
                    .as_deref()
                    .filter(|d| due_bucket(d, 0, "UTC").is_some()),
                // Sync can merge a reminder into a trashed note: it doesn't count.
                reminder
                    .filter(|_| !meta.trashed)
                    .map(|r| serde_json::to_string(r).expect("reminder json"))
            ],
        )?;
        for t in &meta.tags {
            tx.execute(
                "INSERT INTO note_tags(id, tag) VALUES (?, ?)",
                params![meta.id, t],
            )?;
        }
        tx.execute(
            "INSERT INTO notes_fts(id, title, body, image_text, transcript) VALUES (?, ?, ?, ?, ?)",
            params![meta.id, meta.title, body, image_text, transcript],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Removes deleted text from the file itself: merges the search segments (old ones still
    /// hold deleted rows' words) and empties the write-ahead log. For after a note is locked.
    /// Clears the `mark_scrub` mark only once it has worked: a reader of an older snapshot
    /// (another process) keeps the log from being emptied.
    pub fn scrub(&self) -> Result<()> {
        self.conn
            .execute_batch("INSERT INTO notes_fts(notes_fts) VALUES('optimize');")?;
        let busy: i64 = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 {
            return Err(crate::Error::Invalid(
                "the index is in use; it is cleaned later".into(),
            ));
        }
        self.conn.execute("DELETE FROM scrub_due", [])?;
        Ok(())
    }

    /// Durable until `scrub` succeeds: set before a row that held a note's text is overwritten.
    pub fn mark_scrub(&self) -> Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO scrub_due(x) VALUES (1)", [])?;
        Ok(())
    }

    pub fn scrub_if_due(&self) -> Result<()> {
        let due: i64 = self
            .conn
            .query_row("SELECT count(*) FROM scrub_due", [], |r| r.get(0))?;
        if due > 0 { self.scrub() } else { Ok(()) }
    }

    /// Whether the note's row is a locked note's; `None` without a row.
    pub fn row_locked(&self, id: &str) -> Result<Option<bool>> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT meta_json FROM notes WHERE id = ?", [id], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(json.map(|j| serde_json::from_str::<NoteMeta>(&j).is_ok_and(|m| m.locked)))
    }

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

    /// Marks a note as about to be rewritten; `clear_dirty` removes it. A mark left after a crash means the row may be stale.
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
        self.conn.execute("DELETE FROM links WHERE src = ?", [id])?;
        self.conn.execute("DELETE FROM dirty WHERE id = ?", [id])?;
        Ok(())
    }

    /// The live notes linking to the title key `target`, but not `not` itself, each with its
    /// body; newest first.
    pub(crate) fn linking_to(&self, target: &str, not: &str) -> Result<Vec<(NoteMeta, String)>> {
        let mut st = self.conn.prepare(LINKING_TO)?;
        let rows = st.query_map([target, not], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = vec![];
        for row in rows {
            let (json, body) = row?;
            if let Ok(meta) = serde_json::from_str(&json) {
                out.push((meta, body));
            }
        }
        Ok(out)
    }

    /// Ids of live notes whose reminder matches `f`.
    // ponytail: works out every reminder per search; they number a few hundred at most.
    fn reminding(&self, f: RemindFilter, now: i64, here: &str) -> Result<Vec<String>> {
        let mut st = self.conn.prepare(
            "SELECT id, reminder_json FROM notes WHERE reminder_json IS NOT NULL AND trashed = 0",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut ids = vec![];
        for row in rows {
            let (id, json) = row?;
            if view_of(&json, now, here).is_some_and(|v| matches(f, &v, now, here)) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    /// See `Vault::upcoming_reminders`.
    pub fn upcoming(
        &self,
        now: i64,
        here: &str,
        limit: usize,
        per_note: usize,
    ) -> Result<Vec<(String, i64, String)>> {
        let mut st = self.conn.prepare(
            "SELECT id, reminder_json FROM notes WHERE reminder_json IS NOT NULL AND trashed = 0",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut all = vec![];
        for row in rows {
            let (id, json) = row?;
            let Ok(s) = serde_json::from_str::<ReminderState>(&json) else {
                continue;
            };
            for (at, key) in upcoming(&s, now, here, per_note) {
                all.push((id.clone(), at, key));
            }
        }
        all.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
        all.truncate(limit);
        Ok(all)
    }

    fn run(
        &self,
        w: Where,
        limit: Option<usize>,
        now: i64,
        here: &str,
    ) -> Result<Vec<NoteSummary>> {
        let sql = format!(
            "SELECT n.meta_json, n.snippet, n.due, n.reminder_json FROM notes n WHERE {} ORDER BY n.pinned DESC, n.updated_at DESC{}",
            w.conds.join(" AND "),
            limit.map(|l| format!(" LIMIT {l}")).unwrap_or_default()
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(w.params), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut out = vec![];
        for row in rows {
            let (json, snippet, due, reminder) = row?;
            if let Ok(meta) = serde_json::from_str(&json) {
                out.push(NoteSummary {
                    meta,
                    snippet,
                    found_in: None,
                    reminder: reminder.and_then(|j| view_of(&j, now, here)),
                    due_bucket: due.and_then(|d| due_bucket(&d, now, here)),
                });
            }
        }
        Ok(out)
    }

    /// Live notes matching `q`. `book_ids` is the resolved `book:` filter (None = no filter).
    /// `now` (ms) and `here` (a zone) decide what is due.
    pub fn search(
        &self,
        q: &Query,
        book_ids: Option<&[String]>,
        now: i64,
        here: &str,
    ) -> Result<Vec<NoteSummary>> {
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
        if let Some(f) = q.due {
            w.due(f, now, here);
        }
        if let Some(f) = q.remind {
            w.one_of("n.id", &self.reminding(f, now, here)?);
        }
        let mut hits = self.run(w, Some(200), now, here)?;
        // A `title:` term is a title match by definition.
        if q.title_terms.is_empty() && !positive.is_empty() {
            self.mark_found_in(&mut hits, &positive.join(" OR "))?;
        }
        Ok(hits)
    }

    /// Labels the hits where none of the terms (`any`) is in the title or body, and shows
    /// the matching image text or transcript as their snippet.
    fn mark_found_in(&self, hits: &mut [NoteSummary], any: &str) -> Result<()> {
        let mut st = self
            .conn
            .prepare("SELECT id FROM notes_fts WHERE notes_fts MATCH ?")?;
        let written: HashSet<String> = st
            .query_map([format!("{{title body}} : ({any})")], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut rest: Vec<&mut NoteSummary> = hits
            .iter_mut()
            .filter(|h| !written.contains(&h.meta.id))
            .collect();
        // Image first: a hit keeps the first label it gets. `column` is the one `snippet()` reads.
        for (kind, filter, column) in [
            (FoundIn::Image, "{image_text}", 3),
            (FoundIn::Recording, "{transcript}", 4),
        ] {
            if rest.is_empty() {
                break;
            }
            // Only for these ids: `snippet()` is costly on a long text.
            let mut st = self.conn.prepare(&format!(
                "SELECT id, snippet(notes_fts, {column}, '', '', '…', 24) FROM notes_fts WHERE notes_fts MATCH ? AND id IN ({})",
                vec!["?"; rest.len()].join(",")
            ))?;
            let matching = format!("{filter} : ({any})");
            let params =
                std::iter::once(matching.as_str()).chain(rest.iter().map(|h| h.meta.id.as_str()));
            let found: HashMap<String, String> = st
                .query_map(params_from_iter(params), |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<_, _>>()?;
            rest.retain_mut(|hit| {
                let Some(text) = found.get(&hit.meta.id) else {
                    return true;
                };
                hit.found_in = Some(kind);
                hit.snippet = snippet(text);
                false
            });
        }
        Ok(())
    }

    /// Notes matching a sidebar filter. `f.notebook_id` is ignored here: the caller resolves
    /// it (with descendants) into `book_ids`.
    pub fn list(
        &self,
        f: &NoteFilter,
        book_ids: Option<&[String]>,
        now: i64,
        here: &str,
    ) -> Result<Vec<NoteSummary>> {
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
        self.run(w, None, now, here)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backlinks_use_the_links_index_and_read_the_search_table_once() {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(&dir.path().join("index.sqlite")).unwrap();
        let mut st = index
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {LINKING_TO}"))
            .unwrap();
        let plan: Vec<String> = st
            .query_map(["a", "b"], |r| r.get(3))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        // The first table listed is the outer loop.
        assert!(plan[0].starts_with("SCAN f VIRTUAL TABLE"), "{plan:?}");
        assert_eq!(plan.iter().filter(|p| p.contains("SCAN f")).count(), 1);
        assert!(plan.iter().any(|p| p.contains("links_target")), "{plan:?}");
        assert!(plan.iter().any(|p| p.starts_with("SEARCH n ")), "{plan:?}");
    }
}
