use std::collections::{HashMap, HashSet};
use std::path::Path;

use jiff::ToSpan;
use rusqlite::{
    Connection, OptionalExtension, Params, Transaction, TransactionBehavior, params,
    params_from_iter, types::Value,
};
use unicode_normalization::UnicodeNormalization;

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
const VERSION: i64 = 5;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes(
  id TEXT PRIMARY KEY, meta_json TEXT NOT NULL, notebook_id TEXT, status TEXT,
  pinned INTEGER NOT NULL, trashed INTEGER NOT NULL, updated_at INTEGER NOT NULL, snippet TEXT NOT NULL,
  due TEXT, reminder_json TEXT,
  fts INTEGER, -- the note's notes_fts rowid; NULL in a row an older build wrote
  template INTEGER); -- NULL in a row an older build wrote
CREATE TABLE IF NOT EXISTS note_tags(id TEXT NOT NULL, tag TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS note_tags_id ON note_tags(id);
CREATE TABLE IF NOT EXISTS links(src TEXT NOT NULL, target TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS links_src ON links(src);
CREATE INDEX IF NOT EXISTS links_target ON links(target);
-- In the file, so an older build that writes to it runs it too.
CREATE TRIGGER IF NOT EXISTS links_gone AFTER DELETE ON notes BEGIN DELETE FROM links WHERE src = old.id; END;
CREATE TABLE IF NOT EXISTS dirty(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS unsent(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS scrub_due(x INTEGER PRIMARY KEY); -- 2: with a VACUUM
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(id UNINDEXED, title, body, image_text, transcript, tokenize = 'unicode61 remove_diacritics 2');
";

/// FTS5 string literal: user text is never parsed as FTS syntax.
fn quote(s: &str) -> String {
    // SQLite reads the query only up to a NUL.
    format!("\"{}\"", s.replace('"', "\"\"").replace('\0', " "))
}

fn snippet(body: &str) -> String {
    body.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect()
}

/// The search row is read by its number. By id it is a read of the whole table, left for a row
/// without one; older builds write no links, so a note found here has a number.
const LINKING_TO: &str = "
SELECT n.meta_json, CASE WHEN n.fts IS NULL
  THEN (SELECT body FROM notes_fts WHERE id = n.id)
  ELSE (SELECT body FROM notes_fts WHERE rowid = n.fts) END
FROM notes n
WHERE n.id IN (SELECT src FROM links WHERE target = ?1) AND n.id <> ?2 AND n.trashed = 0
ORDER BY n.updated_at DESC, n.id DESC";

/// Of the ids in the list `?2`, the live notes that link to a title key, and every live template:
/// a template's links aren't in `links`. It goes from those ids to their links (`CROSS JOIN` and
/// `+` hold SQLite to that), so other notes that link make it no slower.
const HOLDING: &str = "
SELECT n.meta_json, CASE WHEN n.fts IS NULL
  THEN (SELECT body FROM notes_fts WHERE id = n.id)
  ELSE (SELECT body FROM notes_fts WHERE rowid = n.fts) END
FROM json_each(?2) known CROSS JOIN notes n ON n.id = known.value
WHERE n.trashed = 0
  AND (n.template IS 1 OR EXISTS (SELECT 1 FROM links WHERE src = n.id AND +target = ?1))
ORDER BY n.updated_at DESC, n.id DESC";

/// The live notes whose body may hold a phrase: the search folds accents and punctuation.
const MENTIONING: &str = "
SELECT n.id, n.meta_json, n.fts FROM notes n
WHERE n.trashed = 0 AND n.template IS NOT 1
  AND n.id IN (SELECT id FROM notes_fts WHERE notes_fts MATCH ?1)
ORDER BY n.updated_at DESC, n.id DESC";

/// Deletes the note's rows; the `links_gone` trigger takes its links.
fn delete_rows(conn: &Connection, id: &str) -> Result<()> {
    let row: Option<Option<i64>> = conn
        .query_row("SELECT fts FROM notes WHERE id = ?", [id], |r| r.get(0))
        .optional()?;
    // Without a note row there is no search row to find: both are written and deleted together.
    // An older build's `remove`, cut short, can leave one; `index_locked` drops it.
    match row {
        None => return Ok(()),
        Some(Some(fts)) => conn.execute("DELETE FROM notes_fts WHERE rowid = ?", [fts])?,
        // By id reads the whole search table.
        Some(None) => conn.execute("DELETE FROM notes_fts WHERE id = ?", [id])?,
    };
    conn.execute("DELETE FROM notes WHERE id = ?", [id])?;
    conn.execute("DELETE FROM note_tags WHERE id = ?", [id])?;
    Ok(())
}

/// Replaces an older version's tables with empty ones, for the vault to rebuild.
fn upgrade(conn: &Connection) -> Result<()> {
    // `unsent` stays: it can't be rebuilt for locked notes.
    conn.execute_batch(
        "DROP TABLE IF EXISTS notes; DROP TABLE IF EXISTS note_tags; DROP TABLE IF EXISTS notes_fts; DROP TABLE IF EXISTS links;",
    )?;
    conn.execute_batch(SCHEMA)?;
    // The dropped tables may hold text of a note whose lock was cut short.
    conn.execute("INSERT OR IGNORE INTO scrub_due(x) VALUES (1)", [])?;
    // v0.1.0 deleted without zeroing: its old text is in free pages, which only this clears.
    // Not fatal (another writer, a full disk): the version stays old, so the next open tries again.
    if conn.execute_batch("VACUUM").is_ok() {
        conn.pragma_update(None, "user_version", VERSION)?;
    }
    Ok(())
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
            upgrade(&conn)?;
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
            "DELETE FROM notes; DELETE FROM note_tags; DELETE FROM notes_fts; DELETE FROM dirty;",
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
        let tx = self.write()?;
        delete_rows(&tx, &meta.id)?;
        // First, so its number can go in the note's row.
        tx.execute(
            "INSERT INTO notes_fts(id, title, body, image_text, transcript) VALUES (?, ?, ?, ?, ?)",
            params![meta.id, meta.title, body, image_text, transcript],
        )?;
        let fts = tx.last_insert_rowid();
        // A trashed note links to nothing, and a template's links are for the notes made from it.
        if !meta.trashed && !meta.template {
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
            "INSERT INTO notes(id, meta_json, notebook_id, status, pinned, trashed, updated_at, snippet, due, reminder_json, fts, template)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
                    .map(|r| serde_json::to_string(r).expect("reminder json")),
                fts,
                meta.template
            ],
        )?;
        for t in &meta.tags {
            tx.execute(
                "INSERT INTO note_tags(id, tag) VALUES (?, ?)",
                params![meta.id, t],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Removes deleted text from the file itself: writes the search segments again (old ones
    /// still hold deleted rows' words) and empties the write-ahead log. For after a note is
    /// locked. Not `optimize`: when a small index was once larger, it keeps those words.
    /// Clears the `mark_scrub` mark only once it has worked: a reader of an older snapshot
    /// (another process) keeps the log from being emptied.
    pub fn scrub(&self) -> Result<()> {
        self.conn
            .execute_batch("INSERT INTO notes_fts(notes_fts) VALUES('rebuild');")?;
        let vacuum: bool =
            self.conn
                .query_row("SELECT count(*) FROM scrub_due WHERE x = 2", [], |r| {
                    r.get(0)
                })?;
        // If it fails (a full disk), the rest is still worth doing.
        let vacuumed = match vacuum {
            true => self.conn.execute_batch("VACUUM"),
            false => Ok(()),
        };
        let busy: i64 = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 {
            return Err(crate::Error::Invalid(
                "the index is in use; it is cleaned later".into(),
            ));
        }
        vacuumed?;
        self.conn.execute("DELETE FROM scrub_due", [])?;
        Ok(())
    }

    /// Durable until `scrub` succeeds: set before a row that held a note's text is overwritten.
    pub fn mark_scrub(&self) -> Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO scrub_due(x) VALUES (1)", [])?;
        Ok(())
    }

    /// The same for rows an older build wrote: it didn't zero what it deleted, which only a
    /// VACUUM clears. Before those rows are read again, as nothing tells of them after that.
    pub(crate) fn mark_older_rows(&self) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO scrub_due(x) SELECT 2 FROM notes WHERE template IS NULL LIMIT 1",
            [],
        )?;
        Ok(())
    }

    pub fn scrub_if_due(&self) -> Result<()> {
        let due: i64 = self
            .conn
            .query_row("SELECT count(*) FROM scrub_due", [], |r| r.get(0))?;
        if due > 0 { self.scrub() } else { Ok(()) }
    }

    /// The note's row as `upsert` writes it for one in the Trash, without needing the note.
    pub(crate) fn trash(&self, id: &str) -> Result<()> {
        let tx = self.write()?;
        tx.execute("DELETE FROM links WHERE src = ?", [id])?;
        tx.execute(
            "UPDATE notes SET trashed = 1, reminder_json = NULL,
             meta_json = json_set(meta_json, '$.trashed', json('true')) WHERE id = ?",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The title in the note's row; `None` without a row.
    pub(crate) fn title(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT json_extract(meta_json, '$.title') FROM notes WHERE id = ?",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Where the imported notes came from, live or trashed.
    pub(crate) fn sources(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare(
            "SELECT json_extract(meta_json, '$.source') FROM notes
             WHERE json_extract(meta_json, '$.source') IS NOT NULL",
        )?;
        let rows = st
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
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

    /// The note's metadata and body as last indexed; a locked one's body is empty.
    pub(crate) fn note(&self, id: &str) -> Result<Option<(NoteMeta, String)>> {
        let row: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT meta_json, CASE WHEN fts IS NULL
                   THEN (SELECT body FROM notes_fts WHERE id = n.id)
                   ELSE (SELECT body FROM notes_fts WHERE rowid = n.fts) END
                 FROM notes n WHERE id = ?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(meta, body)| {
            Some((serde_json::from_str(&meta).ok()?, body.unwrap_or_default()))
        }))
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

    /// Keeps the note in `changed_since` until `sent`, whatever its `updated_at` says: `save`
    /// calls it for whatever there is to send.
    // ponytail: a rebuilt index marks plain notes again, from the sync state; a locked one's
    // change goes out with its next edit if index.sqlite is deleted first.
    pub fn mark_unsent(&self, id: &str) -> Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO unsent(id) VALUES (?)", [id])?;
        Ok(())
    }

    /// Every note in the index, trashed and locked ones too.
    pub(crate) fn mark_all_unsent(&self) -> Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO unsent(id) SELECT id FROM notes", [])?;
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

    /// The notes with a row, and those to read again at startup: marked dirty, or written by an
    /// older build, which leaves the note's links out, or whether it is a template.
    pub fn ids(&self) -> Result<(Vec<String>, Vec<String>)> {
        let col = |sql: &str| -> Result<Vec<String>> {
            let mut st = self.conn.prepare(sql)?;
            let rows = st
                .query_map([], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            Ok(rows)
        };
        Ok((
            col("SELECT id FROM notes")?,
            col(
                "SELECT id FROM dirty UNION SELECT id FROM notes WHERE fts IS NULL OR template IS NULL",
            )?,
        ))
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let tx = self.write()?;
        delete_rows(&tx, id)?;
        tx.execute("DELETE FROM dirty WHERE id = ?", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// A transaction that takes the write lock at once: one that reads first is refused, not
    /// made to wait, when another process writes in between.
    fn write(&self) -> Result<Transaction<'_>> {
        Ok(Transaction::new_unchecked(
            &self.conn,
            TransactionBehavior::Immediate,
        )?)
    }

    /// Deletes every search row of the note, by id: for one that has no note row to name it.
    pub(crate) fn remove_search_rows(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM notes_fts WHERE id = ?", [id])?;
        Ok(())
    }

    /// The live notes linking to the title key `target`, but not `not` itself, each with its
    /// body; newest first.
    pub(crate) fn linking_to(&self, target: &str, not: &str) -> Result<Vec<(NoteMeta, String)>> {
        self.with_bodies(LINKING_TO, [target, not])
    }

    /// Of the notes `known`, the live ones linking to the title key `target`, and every live
    /// template whether it does or not, each with its body.
    pub(crate) fn holding(&self, target: &str, known: &[&str]) -> Result<Vec<(NoteMeta, String)>> {
        let known = serde_json::to_string(known).expect("ids json");
        self.with_bodies(HOLDING, [target, &known])
    }

    fn with_bodies(&self, sql: &str, params: impl Params) -> Result<Vec<(NoteMeta, String)>> {
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map(params, |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        let mut out = vec![];
        for row in rows {
            let (json, body) = row?;
            if let (Ok(meta), Some(body)) = (serde_json::from_str(&json), body) {
                out.push((meta, body));
            }
        }
        Ok(out)
    }

    /// Gives `take` each live note whose body may hold `phrase`, newest first, until it
    /// returns `false`. Bodies are read one at a time, so stopping early saves the rest.
    // ponytail: a title with no letters or digits (emoji, "???") finds nothing.
    pub(crate) fn mentioning(
        &self,
        phrase: &str,
        mut take: impl FnMut(NoteMeta, String) -> bool,
    ) -> Result<()> {
        // Both forms: the tokenizer doesn't compose what it can't strip (Korean).
        let matching = format!(
            "body : ({} OR {})",
            quote(&phrase.nfc().collect::<String>()),
            quote(&phrase.nfd().collect::<String>())
        );
        let mut by_number = self
            .conn
            .prepare("SELECT body FROM notes_fts WHERE rowid = ?")?;
        let mut by_id = self
            .conn
            .prepare("SELECT body FROM notes_fts WHERE id = ?")?;
        let mut st = self.conn.prepare(MENTIONING)?;
        let mut rows = st.query([matching])?;
        while let Some(row) = rows.next()? {
            let (id, json): (String, String) = (row.get(0)?, row.get(1)?);
            let body = match row.get::<_, Option<i64>>(2)? {
                Some(fts) => by_number.query_row([fts], |r| r.get(0)).optional()?,
                None => by_id.query_row([id], |r| r.get(0)).optional()?,
            };
            if let (Ok(meta), Some(body)) = (serde_json::from_str(&json), body)
                && !take(meta, body)
            {
                break;
            }
        }
        Ok(())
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
        // A NULL counts as a note.
        w.conds.push(if q.template {
            "n.template IS 1".into()
        } else {
            "n.template IS NOT 1".into()
        });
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

    fn index() -> (tempfile::TempDir, Index) {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(&dir.path().join("index.sqlite")).unwrap();
        (dir, index)
    }

    fn put(index: &Index, id: &str, body: &str) {
        let meta: NoteMeta = serde_json::from_value(serde_json::json!({
            "id": id, "title": id, "notebookId": null, "tags": [], "status": null,
            "pinned": false, "trashed": false, "createdAt": 0, "updatedAt": 0,
        }))
        .unwrap();
        index.upsert(&meta, body, "", "", None, None).unwrap();
    }

    /// A row as a build from before `notes.fts` writes it: its statements, in its order.
    fn older_put(index: &Index, id: &str, body: &str) {
        for table in ["notes", "note_tags", "notes_fts"] {
            index
                .conn
                .execute(&format!("DELETE FROM {table} WHERE id = ?"), [id])
                .unwrap();
        }
        let json = format!(
            r#"{{"id":"{id}","title":"{id}","notebookId":null,"tags":[],"status":null,"pinned":false,"trashed":false,"createdAt":0,"updatedAt":0}}"#
        );
        index
            .conn
            .execute(
                "INSERT INTO notes(id, meta_json, notebook_id, status, pinned, trashed, updated_at, snippet, due, reminder_json)
                 VALUES (?, ?, NULL, NULL, 0, 0, 0, '', NULL, NULL)",
                [id, &json],
            )
            .unwrap();
        index
            .conn
            .execute(
                "INSERT INTO notes_fts(id, title, body, image_text, transcript) VALUES (?, ?, ?, '', '')",
                [id, id, body],
            )
            .unwrap();
    }

    /// Every search row as (note, text), and that each note's row names its own.
    fn search_rows(index: &Index) -> Vec<(String, String)> {
        let wrong: i64 = index
            .conn
            .query_row(
                "SELECT count(*) FROM notes n WHERE n.fts IS NOT NULL
                 AND n.id IS NOT (SELECT id FROM notes_fts WHERE rowid = n.fts)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(wrong, 0, "a note names another's search row");
        let mut st = index
            .conn
            .prepare("SELECT id, body FROM notes_fts ORDER BY id")
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap()
    }

    fn rows(want: &[(&str, &str)]) -> Vec<(String, String)> {
        want.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn count(index: &Index, sql: &str) -> i64 {
        index.conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// A changed `SCHEMA` needs a higher `VERSION`: `IF NOT EXISTS` leaves an older table as it is.
    #[test]
    fn a_changed_schema_has_a_new_version() {
        let hash = crate::images::sha256_hex(&[SCHEMA.as_bytes()]);
        assert_eq!((VERSION, &hash[..16]), (5, "734d9965899b6e6e"));
    }

    #[test]
    fn a_vacuum_that_fails_still_opens_and_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.sqlite");
        let conn = Connection::open(&path).unwrap();
        let version = |c: &Connection| -> i64 {
            c.query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap()
        };
        {
            // SQLite refuses to VACUUM while a statement is under way.
            let mut busy = conn.prepare("SELECT 1 UNION SELECT 2").unwrap();
            let mut rows = busy.query([]).unwrap();
            rows.next().unwrap();
            upgrade(&conn).unwrap();
        }
        assert_eq!(version(&conn), 0);
        drop(conn);
        assert_eq!(version(&Index::open(&path).unwrap().conn), VERSION);
    }

    #[test]
    fn every_note_keeps_exactly_one_search_row() {
        let (_d, index) = index();
        for id in ["a", "b", "c"] {
            put(&index, id, id);
        }
        put(&index, "a", "a2");
        index.remove("c").unwrap(); // the last row, whose number is free again
        put(&index, "d", "d");
        put(&index, "b", ""); // locked: its row is replaced with no text
        index.remove("a").unwrap();
        put(&index, "e", "e");
        put(&index, "d", "d2");
        index.remove("nobody").unwrap();
        assert_eq!(
            search_rows(&index),
            rows(&[("b", ""), ("d", "d2"), ("e", "e")])
        );
        assert_eq!(
            count(&index, "SELECT count(*) FROM notes WHERE fts IS NULL"),
            0
        );
    }

    #[test]
    fn rows_from_an_older_build_are_found_replaced_and_removed() {
        let (_d, index) = index();
        put(&index, "a", "a");
        put(&index, "b", "b");
        older_put(&index, "a", "old a [[hub]]"); // replaces a row that had a number
        older_put(&index, "c", "old c");
        // Older builds write no links; a note that has one must still be found.
        index
            .conn
            .execute("INSERT INTO links(src, target) VALUES ('a', 'hub')", [])
            .unwrap();
        let found = index.linking_to("hub", "").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].0.id.as_str(), found[0].1.as_str()),
            ("a", "old a [[hub]]")
        );
        put(&index, "d", "d");
        put(&index, "a", "new a");
        index.remove("c").unwrap();
        assert_eq!(
            search_rows(&index),
            rows(&[("a", "new a"), ("b", "b"), ("d", "d")])
        );
        assert_eq!(
            count(&index, "SELECT count(*) FROM notes WHERE fts IS NULL"),
            0
        );
    }

    #[test]
    fn a_row_an_older_build_wrote_is_read_again() {
        let (_d, index) = index();
        older_put(&index, "a", "a");
        assert_eq!(index.ids().unwrap().1, ["a"]);
        put(&index, "a", "a");
        assert!(index.ids().unwrap().1.is_empty());
    }

    #[test]
    fn a_note_row_takes_its_links_with_it() {
        let (_d, index) = index();
        let links = "SELECT count(*) FROM links";
        put(&index, "a", "[[x]] [[y]]");
        index.remove("a").unwrap();
        assert_eq!(count(&index, links), 0, "remove");
        put(&index, "a", "[[x]]");
        index.clear().unwrap();
        assert_eq!(count(&index, links), 0, "clear");
        put(&index, "a", "[[x]]");
        older_put(&index, "a", ""); // as an older build locks it
        assert_eq!(count(&index, links), 0, "an older build");
    }

    #[test]
    fn backlinks_look_each_search_row_up_by_number() {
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
        assert!(plan.iter().any(|p| p.contains("links_target")), "{plan:?}");
        assert!(plan.iter().any(|p| p.starts_with("SEARCH n ")), "{plan:?}");
        // FTS5 shows a lookup by row number as `0:=`; a read of the whole table lacks the `=`.
        // The one read through is for a row with no number.
        let fts: Vec<&String> = plan
            .iter()
            .filter(|p| p.contains("VIRTUAL TABLE"))
            .collect();
        assert!(fts.iter().any(|p| p.ends_with("0:=")), "{plan:?}");
        assert_eq!(fts.len(), 2, "{plan:?}");
    }

    /// An agent is told how many notes link: how long that takes mustn't tell of hidden ones.
    #[test]
    fn notes_that_may_not_be_told_of_cost_nothing() {
        let (_d, index) = index();
        for id in ["a", "b", "c"] {
            put(&index, id, "[[x]]");
        }
        put(&index, "d", "[[y]]");
        let found = index.holding("x", &["b", "d", "gone"]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].0.id.as_str(), found[0].1.as_str()),
            ("b", "[[x]]")
        );
        let mut st = index
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {HOLDING}"))
            .unwrap();
        let plan: Vec<String> = st
            .query_map(["x", "[]"], |r| r.get(3))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        // From the notes asked for to their links, never through all links to a title.
        assert!(plan[0].starts_with("SCAN known "), "{plan:?}");
        assert!(plan[1].starts_with("SEARCH n "), "{plan:?}");
        assert!(plan.iter().any(|p| p.contains("links_src")), "{plan:?}");
        assert!(!plan.iter().any(|p| p.contains("links_target")), "{plan:?}");
    }
}
