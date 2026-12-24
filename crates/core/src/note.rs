use loro::{Container, ExportMode, LoroDoc, LoroMap, LoroValue, ValueOrContainer};

use crate::{
    AGENT_EDITS_KEPT, AgentEdit, Error, MediaText, MetaPatch, NewNote, NoteMeta, Reminder,
    ReminderState, Result, Snooze, Status, TextChange, occurrence_key,
};

/// One note = one Loro document: `title` and `body` texts, a `meta` map and a `tags` list.
pub struct NoteDoc {
    doc: LoroDoc,
}

fn loro_err(e: impl std::fmt::Display) -> Error {
    Error::Loro(e.to_string())
}

impl NoteDoc {
    pub fn new(id: &str, notebook_id: Option<&str>, now: i64) -> NoteDoc {
        let n = NoteDoc::uncommitted(id, notebook_id, now);
        n.doc.commit();
        n
    }

    /// A note with all of `new`'s content as a single change.
    pub(crate) fn complete(id: &str, new: &NewNote, now: i64) -> NoteDoc {
        let created = new.created_at.unwrap_or(now);
        let n = NoteDoc::uncommitted(id, new.notebook_id.as_deref(), created);
        let meta = n.doc.get_map("meta");
        if let Some(s) = new.status {
            meta.insert("status", s.as_str()).unwrap();
        }
        meta.insert("pinned", new.pinned).unwrap();
        meta.insert("trashed", new.trashed).unwrap();
        meta.insert("updated_at", new.updated_at.unwrap_or(created))
            .unwrap();
        if let Some(source) = &new.source {
            meta.insert("source", source.as_str()).unwrap();
        }
        n.doc.get_text("title").insert(0, &new.title).unwrap();
        n.doc.get_text("body").insert(0, &new.body).unwrap();
        let tags = n.doc.get_list("tags");
        for t in &new.tags {
            tags.push(t.as_str()).unwrap();
        }
        if let Some(msg) = &new.commit_message {
            n.doc.set_next_commit_message(msg);
        }
        n.doc.commit();
        n
    }

    fn uncommitted(id: &str, notebook_id: Option<&str>, now: i64) -> NoteDoc {
        let n = NoteDoc {
            doc: LoroDoc::new(),
        };
        let meta = n.doc.get_map("meta");
        meta.insert("id", id).unwrap();
        meta.insert("notebook_id", opt_str(notebook_id)).unwrap();
        meta.insert("status", LoroValue::Null).unwrap();
        meta.insert("pinned", false).unwrap();
        meta.insert("trashed", false).unwrap();
        meta.insert("created_at", now).unwrap();
        meta.insert("updated_at", now).unwrap();
        n
    }

    pub fn from_snapshot(bytes: &[u8]) -> Result<NoteDoc> {
        let doc = LoroDoc::from_snapshot(bytes).map_err(loro_err)?;
        Ok(NoteDoc { doc })
    }

    /// A note first seen through sync: built from another device's updates.
    pub fn from_updates(bytes: &[u8]) -> Result<NoteDoc> {
        let doc = LoroDoc::new();
        doc.import(bytes).map_err(loro_err)?;
        Ok(NoteDoc { doc })
    }

    pub(crate) fn doc(&self) -> &LoroDoc {
        &self.doc
    }

    pub fn snapshot(&self) -> Vec<u8> {
        self.doc
            .export(ExportMode::Snapshot)
            .expect("snapshot export")
    }

    pub fn body(&self) -> String {
        self.doc.get_text("body").to_string()
    }

    pub fn meta(&self) -> NoteMeta {
        let m = self.doc.get_map("meta").get_value();
        let tags = match self.doc.get_list("tags").get_value() {
            LoroValue::List(l) => l.iter().filter_map(as_str).collect(),
            _ => vec![],
        };
        NoteMeta {
            id: field(&m, "id").and_then(as_str).unwrap_or_default(),
            title: self.doc.get_text("title").to_string(),
            notebook_id: field(&m, "notebook_id").and_then(as_str),
            tags,
            status: field(&m, "status")
                .and_then(as_str)
                .and_then(|s| Status::parse(&s)),
            pinned: matches!(field(&m, "pinned"), Some(LoroValue::Bool(true))),
            trashed: matches!(field(&m, "trashed"), Some(LoroValue::Bool(true))),
            created_at: field(&m, "created_at").and_then(as_i64).unwrap_or(0),
            updated_at: field(&m, "updated_at").and_then(as_i64).unwrap_or(0),
            agent: matches!(field(&m, "agent"), Some(LoroValue::Bool(true))),
            source: field(&m, "source").and_then(as_str),
            due: field(&m, "due").and_then(as_str),
            reminder: field(&m, "reminder").and_then(parse_json),
            personal_trash: matches!(field(&m, "personal_trash"), Some(LoroValue::Bool(true))),
        }
    }

    pub fn set_due(&mut self, due: Option<&str>, now: i64) {
        self.doc
            .get_map("meta")
            .insert("due", opt_str(due))
            .unwrap();
        self.touch(now);
    }

    /// The whole reminder is one value, so concurrent edits never mix two of them.
    pub fn set_reminder(&mut self, r: Option<&Reminder>, now: i64) {
        let json = r.map(|r| serde_json::to_string(r).expect("reminder json"));
        self.doc
            .get_map("meta")
            .insert("reminder", opt_str(json.as_deref()))
            .unwrap();
        self.touch(now);
    }

    /// Marks an occurrence Done. `updated_at` stays.
    pub fn add_reminder_done(&mut self, key: &str) {
        self.doc.get_map("reminder_done").insert(key, true).unwrap();
        self.doc.commit();
    }

    /// `updated_at` stays.
    pub fn set_reminder_snooze(&mut self, s: Option<&Snooze>) {
        let json = s.map(|s| serde_json::to_string(s).expect("snooze json"));
        self.doc
            .get_map("meta")
            .insert("reminder_snooze", opt_str(json.as_deref()))
            .unwrap();
        self.doc.commit();
    }

    /// The reminder with the Done and Snooze entries that belong to its current gen.
    pub fn reminder_state(&self) -> Option<ReminderState> {
        let reminder = self.meta().reminder?;
        let prefix = occurrence_key(&reminder.r#gen, "");
        let done = match self.doc.get_map("reminder_done").get_value() {
            LoroValue::Map(m) => m
                .keys()
                .filter(|k| k.starts_with(&prefix))
                .map(|k| k.to_string())
                .collect(),
            _ => vec![],
        };
        let snooze = field(&self.doc.get_map("meta").get_value(), "reminder_snooze")
            .and_then(parse_json::<Snooze>)
            .filter(|s| s.r#gen == reminder.r#gen);
        Some(ReminderState {
            reminder,
            done,
            snooze,
        })
    }

    pub fn set_title(&mut self, title: &str, now: i64) {
        let t = self.doc.get_text("title");
        t.update(title, Default::default()).expect("title update");
        self.touch(now);
    }

    /// Records an agent's change and marks the note. `after` is the version right after the
    /// agent's change (before this record was added).
    pub fn push_agent_edit(&mut self, e: &AgentEdit) {
        let list = self.doc.get_list("agent_edits");
        let m = list.push_container(LoroMap::new()).expect("record");
        m.insert("agent", e.agent.as_str()).unwrap();
        m.insert("at", e.at).unwrap();
        m.insert("before", e.before.as_str()).unwrap();
        m.insert("after", e.after.as_str()).unwrap();
        m.insert("reviewed", false).unwrap();
        if list.len() > AGENT_EDITS_KEPT {
            list.delete(0, list.len() - AGENT_EDITS_KEPT).unwrap();
        }
        self.doc.get_map("meta").insert("agent", true).unwrap();
        self.doc.commit();
    }

    fn agent_records(&self) -> Vec<LoroMap> {
        let list = self.doc.get_list("agent_edits");
        (0..list.len())
            .filter_map(|i| match list.get(i) {
                Some(ValueOrContainer::Container(Container::Map(m))) => Some(m),
                _ => None,
            })
            .collect()
    }

    /// Unreviewed agent edits, oldest first.
    pub fn agent_edits(&self) -> Vec<AgentEdit> {
        self.agent_records()
            .iter()
            .map(|m| m.get_deep_value())
            .filter(|v| !matches!(field(v, "reviewed"), Some(LoroValue::Bool(true))))
            .map(|v| AgentEdit {
                agent: field(&v, "agent").and_then(as_str).unwrap_or_default(),
                at: field(&v, "at").and_then(as_i64).unwrap_or(0),
                before: field(&v, "before").and_then(as_str).unwrap_or_default(),
                after: field(&v, "after").and_then(as_str).unwrap_or_default(),
            })
            .collect()
    }

    /// The user reviewed the agent's changes (Keep, or after Undo): clears the mark.
    pub fn review_agent_edits(&mut self) {
        for m in self.agent_records() {
            m.insert("reviewed", true).unwrap();
        }
        self.doc.get_map("meta").insert("agent", false).unwrap();
        self.doc.commit();
    }

    pub fn set_agent(&mut self, agent: bool) {
        self.doc.get_map("meta").insert("agent", agent).unwrap();
        self.doc.commit();
    }

    /// Stores recognised text or a transcript. Machine-made: `updated_at` and the agent mark stay.
    // ponytail: one JSON string per hash; split word timings out if a 2-hour transcript makes merges slow.
    pub fn set_media_text(&mut self, hash: &str, t: &MediaText) {
        let json = serde_json::to_string(t).expect("media json");
        self.doc
            .get_map("media")
            .insert(hash, json)
            .expect("media insert");
        self.doc.set_next_commit_message("media");
        self.doc.commit();
    }

    pub fn media_text(&self, hash: &str) -> Option<MediaText> {
        field(&self.doc.get_map("media").get_value(), hash).and_then(parse_json)
    }

    /// Every entry, including ones whose reference is no longer in the body.
    pub fn media_texts(&self) -> Vec<(String, MediaText)> {
        match self.doc.get_map("media").get_value() {
            LoroValue::Map(m) => m
                .iter()
                .filter_map(|(k, v)| Some((k.to_string(), parse_json(v.clone())?)))
                .collect(),
            _ => vec![],
        }
    }

    /// Replaces the body by diff, so concurrent edits elsewhere in the text survive.
    pub fn set_body(&mut self, body: &str, now: i64) {
        self.doc
            .get_text("body")
            .update(body, Default::default())
            .expect("body update");
        self.touch(now);
    }

    /// Version token for the current text (hex-encoded Loro frontiers).
    pub fn version(&self) -> String {
        self.doc
            .oplog_frontiers()
            .encode()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Applies `changes` whose offsets refer to the text at `base` (from `version`), even if
    /// the body was edited since: they are applied on a fork at `base` and merged back.
    /// Returns the version matching the editor's text afterwards.
    pub fn apply_changes_at(
        &mut self,
        changes: &[TextChange],
        base: Option<&str>,
        now: i64,
    ) -> Result<String> {
        let base = base.map(parse_version).transpose()?;
        if let Some(f) = base.filter(|f| *f != self.doc.oplog_frontiers()) {
            let mut fork = NoteDoc {
                doc: self.doc.fork_at(&f).map_err(loro_err)?,
            };
            // Same body (only recognised text, the title, tags... moved): the offsets still fit,
            // and the current version goes back, so the editor's next edit needs no fork.
            if fork.body() != self.body() {
                fork.apply_changes(changes, now)?;
                let updates = fork
                    .doc
                    .export(ExportMode::updates(&self.doc.oplog_vv()))
                    .map_err(loro_err)?;
                self.doc.import(&updates).map_err(loro_err)?;
                return Ok(fork.version());
            }
        }
        self.apply_changes(changes, now)?;
        Ok(self.version())
    }

    /// The body as it was at `version` ("" = before the note existed).
    pub fn body_at(&self, version: &str) -> Result<String> {
        if version.is_empty() {
            return Ok(String::new());
        }
        Ok(self.fork(version)?.body())
    }

    /// The meta as it was at `version` ("" = before the note existed).
    pub fn meta_at(&self, version: &str) -> Result<NoteMeta> {
        if version.is_empty() {
            let doc = LoroDoc::new();
            return Ok(NoteDoc { doc }.meta());
        }
        Ok(self.fork(version)?.meta())
    }

    fn fork(&self, version: &str) -> Result<NoteDoc> {
        let doc = self
            .doc
            .fork_at(&parse_version(version)?)
            .map_err(loro_err)?;
        Ok(NoteDoc { doc })
    }

    pub fn apply_changes(&mut self, changes: &[TextChange], now: i64) -> Result<()> {
        let text = self.doc.get_text("body");
        let units: Vec<u16> = text.to_string().encode_utf16().collect();
        let on_boundary = |i: usize| i == units.len() || !(0xDC00..=0xDFFF).contains(&units[i]);
        let mut prev_end = 0;
        for c in changes {
            if c.from > c.to || c.to > units.len() || c.from < prev_end {
                return Err(Error::Invalid(format!(
                    "bad change range {}..{}",
                    c.from, c.to
                )));
            }
            if !on_boundary(c.from) || !on_boundary(c.to) {
                return Err(Error::Invalid("change splits a surrogate pair".into()));
            }
            prev_end = c.to;
        }
        // Descending order keeps earlier offsets valid.
        for c in changes.iter().rev() {
            if c.to > c.from {
                text.delete_utf16(c.from, c.to - c.from).map_err(loro_err)?;
            }
            if !c.insert.is_empty() {
                text.insert_utf16(c.from, &c.insert).map_err(loro_err)?;
            }
        }
        self.touch(now);
        Ok(())
    }

    pub fn patch_meta(&mut self, patch: &MetaPatch, now: i64) {
        let meta = self.doc.get_map("meta");
        if let Some(nb) = &patch.notebook_id {
            meta.insert("notebook_id", opt_str(nb.as_deref())).unwrap();
        }
        if let Some(st) = &patch.status {
            let v = st
                .map(|s| LoroValue::from(s.as_str()))
                .unwrap_or(LoroValue::Null);
            meta.insert("status", v).unwrap();
        }
        if let Some(p) = patch.pinned {
            meta.insert("pinned", p).unwrap();
        }
        if let Some(tags) = &patch.tags {
            let list = self.doc.get_list("tags");
            list.clear().unwrap();
            for t in tags {
                list.push(t.as_str()).unwrap();
            }
        }
        self.touch(now);
    }

    /// `updated_at` stays. Only written when it changes, so another device's mark survives a merge.
    pub fn set_personal_trash(&mut self, on: bool) {
        if on != self.meta().personal_trash {
            self.doc
                .get_map("meta")
                .insert("personal_trash", on)
                .unwrap();
            self.doc.commit();
        }
    }

    pub fn set_trashed(&mut self, trashed: bool, now: i64) {
        self.doc.get_map("meta").insert("trashed", trashed).unwrap();
        self.touch(now);
    }

    fn touch(&mut self, now: i64) {
        self.doc.get_map("meta").insert("updated_at", now).unwrap();
        self.doc.commit();
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(v: LoroValue) -> Option<T> {
    serde_json::from_str(&as_str(v)?).ok()
}

fn opt_str(s: Option<&str>) -> LoroValue {
    s.map(LoroValue::from).unwrap_or(LoroValue::Null)
}

fn parse_version(hex: &str) -> Result<loro::Frontiers> {
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        })
        .collect();
    bytes
        .and_then(|b| loro::Frontiers::decode(&b).ok())
        .ok_or_else(|| Error::Invalid("bad version".into()))
}

fn field(map: &LoroValue, key: &str) -> Option<LoroValue> {
    match map {
        LoroValue::Map(m) => m.get(key).cloned(),
        _ => None,
    }
}

fn as_str(v: impl std::borrow::Borrow<LoroValue>) -> Option<String> {
    match v.borrow() {
        LoroValue::String(s) => Some(s.to_string()),
        _ => None,
    }
}

fn as_i64(v: LoroValue) -> Option<i64> {
    match v {
        LoroValue::I64(i) => Some(i),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Forking to apply an edit leaves a new peer in the history, and syncs it everywhere.
    #[test]
    fn edit_after_media_write_does_not_fork() {
        let mut n = NoteDoc::new("n", None, 0);
        n.set_body("hello", 0);
        let before = n.version();
        n.set_media_text(&"a".repeat(64), &MediaText::Image { lines: vec![] });
        let peers = n.doc.oplog_vv().len();
        let typed = TextChange {
            from: 5,
            to: 5,
            insert: " world".into(),
        };
        let version = n.apply_changes_at(&[typed], Some(&before), 1).unwrap();
        assert_eq!(n.body(), "hello world");
        assert_eq!(n.doc.oplog_vv().len(), peers);
        assert_eq!(version, n.version());
    }

    #[test]
    fn meta_at_reads_the_old_due_date() {
        let mut n = NoteDoc::new("n", None, 0);
        n.set_due(Some("2027-01-05"), 1);
        let version = n.version();
        n.set_due(None, 2);
        assert_eq!(
            n.meta_at(&version).unwrap().due.as_deref(),
            Some("2027-01-05")
        );
        assert_eq!(n.meta_at("").unwrap().due, None);
        assert_eq!(n.meta().due, None);
    }
}
