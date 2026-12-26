use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use loro::{
    Container, ExportMode, LoroDoc, LoroList, LoroMap, LoroText, LoroValue, UpdateOptions,
    UpdateTimeoutError, ValueOrContainer, VersionVector,
};

use crate::{
    AGENT_EDITS_KEPT, AgentEdit, Error, MediaText, MetaPatch, NewNote, NoteMeta, Reminder,
    ReminderState, Result, Snooze, Status, TextChange, last_word::History, occurrence_key,
};

/// One note = one Loro document: `title` and `body` texts, a `meta` map and a `tags` list.
pub struct NoteDoc {
    doc: LoroDoc,
    /// Who makes the next text change.
    author: Author,
    pub(crate) history: RefCell<History>,
}

/// This computer's name, and the agent writing through it, if one is.
#[derive(Clone, Default)]
pub(crate) struct Author {
    pub(crate) device: String,
    pub(crate) agent: Option<String>,
}

/// Every note document: a minute of typing joins one change, so each stretch keeps a date.
fn loro_doc() -> LoroDoc {
    let doc = LoroDoc::new();
    doc.set_change_merge_interval(MERGE_SECONDS);
    doc
}

const MERGE_SECONDS: i64 = 60;

pub(crate) fn loro_err(e: impl std::fmt::Display) -> Error {
    Error::Loro(e.to_string())
}

impl NoteDoc {
    pub fn new(id: &str, notebook_id: Option<&str>, now: i64) -> NoteDoc {
        let n = NoteDoc::uncommitted(id, notebook_id, now);
        n.doc.commit();
        n
    }

    /// A note with all of `new`'s content as a single change.
    pub(crate) fn complete(id: &str, new: &NewNote, now: i64, author: Author) -> NoteDoc {
        let created = new.created_at.unwrap_or(now);
        let mut n = NoteDoc::uncommitted(id, new.notebook_id.as_deref(), created);
        n.author = author;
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
        n.commit_text(now, new.commit_message.as_deref());
        n
    }

    fn uncommitted(id: &str, notebook_id: Option<&str>, now: i64) -> NoteDoc {
        let n = NoteDoc::from_doc(loro_doc());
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
        doc.set_change_merge_interval(MERGE_SECONDS);
        Ok(NoteDoc::from_doc(doc))
    }

    /// A note first seen through sync: built from another device's updates.
    pub fn from_updates(bytes: &[u8]) -> Result<NoteDoc> {
        let doc = loro_doc();
        doc.import(bytes).map_err(loro_err)?;
        Ok(NoteDoc::from_doc(doc))
    }

    /// A note with no content yet, for updates to be imported into.
    pub(crate) fn empty() -> NoteDoc {
        NoteDoc::from_doc(loro_doc())
    }

    fn from_doc(doc: LoroDoc) -> NoteDoc {
        NoteDoc {
            doc,
            author: Author::default(),
            history: RefCell::default(),
        }
    }

    /// Sets who makes the next text changes.
    pub(crate) fn by(&mut self, author: Author) -> &mut NoteDoc {
        self.author = author;
        self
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

    /// The note's metadata containers, for the shared setters and readers.
    pub(crate) fn fields(&self) -> MetaFields {
        MetaFields {
            meta: self.doc.get_map("meta"),
            done: self.doc.get_map("reminder_done"),
            title: self.doc.get_text("title"),
            tags: self.doc.get_list("tags"),
        }
    }

    /// The document's own metadata. Stale for a locked note, whose record holds it: read
    /// `Vault::meta_of` there.
    pub fn meta(&self) -> NoteMeta {
        let id = field(&self.doc.get_map("meta").get_value(), "id").and_then(as_str);
        self.fields().meta(&id.unwrap_or_default())
    }

    pub fn set_due(&mut self, due: Option<&str>, now: i64) {
        self.fields().set_due(due, now);
        self.doc.commit();
    }

    /// The whole reminder is one value, so concurrent edits never mix two of them.
    pub fn set_reminder(&mut self, r: Option<&Reminder>, now: i64) {
        self.fields().set_reminder(r, now);
        self.doc.commit();
    }

    /// Marks an occurrence Done. `updated_at` stays.
    pub fn add_reminder_done(&mut self, key: &str) {
        self.fields().add_reminder_done(key);
        self.doc.commit();
    }

    /// `updated_at` stays.
    pub fn set_reminder_snooze(&mut self, s: Option<&Snooze>) {
        self.fields().set_reminder_snooze(s);
        self.doc.commit();
    }

    /// The reminder with the Done and Snooze entries that belong to its current gen.
    pub fn reminder_state(&self) -> Option<ReminderState> {
        self.fields().reminder_state()
    }

    pub fn set_title(&mut self, title: &str, now: i64) {
        self.fields().set_title(title, now);
        self.doc.commit();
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
        self.write_body(body, now, None);
    }

    /// `set_body` for bringing back an earlier version, marked as such in the history.
    pub fn restore_body(&mut self, body: &str, now: i64) {
        self.write_body(body, now, Some("restore"));
    }

    fn write_body(&mut self, body: &str, now: i64, message: Option<&str>) {
        if self.body() == body {
            return self.touch(now); // no text changes, so nobody to name
        }
        self.update_text(body);
        self.fields().touch(now);
        self.commit_text(now, message);
    }

    /// By character, so that what another device typed in the same paragraph keeps its place.
    /// In a long text with little in common that takes seconds: past the limit, what is left
    /// goes by line.
    fn update_text(&self, body: &str) {
        let text = self.doc.get_text("body");
        let limit = UpdateOptions {
            timeout_ms: Some(100.0),
            ..Default::default()
        };
        match text.update(body, limit) {
            Err(UpdateTimeoutError::Timeout) => text.update_by_line(body, Default::default()),
            done => done,
        }
        .expect("body update");
    }

    /// Commits a text change with its date, its computer (in `peers`, by the peer that made it)
    /// and, for an agent's, its name.
    fn commit_text(&mut self, now: i64, message: Option<&str>) {
        let peers = self.doc.get_map("peers");
        let peer = self.doc.peer_id().to_string();
        if peers.get(&peer).is_none() {
            peers
                .insert(&peer, self.author.device.as_str())
                .expect("peer insert");
        }
        let agent = self.author.agent.as_ref();
        let agent = agent.map(|a| format!("agent:{}", a.chars().take(60).collect::<String>()));
        if let Some(message) = message.or(agent.as_deref()) {
            self.doc.set_next_commit_message(message);
        }
        self.doc.set_next_commit_timestamp(now / 1000);
        self.doc.commit();
    }

    /// Version token for the current text (hex-encoded Loro frontiers).
    pub fn version(&self) -> String {
        token(&self.doc.oplog_frontiers())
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
                author: self.author.clone(),
                history: RefCell::default(),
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
            return Ok(NoteDoc::empty().meta());
        }
        Ok(self.fork(version)?.meta())
    }

    /// The note at the last point all of `versions` have in common. None without any, or while
    /// changes of one of them aren't here yet.
    pub(crate) fn common(&self, versions: &[String]) -> Option<NoteDoc> {
        let mut common: Option<VersionVector> = None;
        for v in versions {
            let vv = self.doc.frontiers_to_vv(&parse_version(v).ok()?)?;
            common = Some(common.map_or(vv.clone(), |c| c.intersection(&vv)));
        }
        self.at(&common?).ok()
    }

    /// Whether the note's history has this version.
    pub(crate) fn has_version(&self, version: &str) -> bool {
        parse_version(version).is_ok_and(|f| self.doc.frontiers_to_vv(&f).is_some())
    }

    /// The note as it was with only these changes.
    pub(crate) fn at(&self, vv: &VersionVector) -> Result<NoteDoc> {
        self.fork(&token(&self.doc.vv_to_frontiers(vv)))
    }

    fn fork(&self, version: &str) -> Result<NoteDoc> {
        let doc = self
            .doc
            .fork_at(&parse_version(version)?)
            .map_err(loro_err)?;
        Ok(NoteDoc {
            doc,
            author: self.author.clone(),
            history: RefCell::default(),
        })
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
        if changes
            .iter()
            .all(|c| c.from == c.to && c.insert.is_empty())
        {
            self.touch(now);
        } else {
            self.fields().touch(now);
            self.commit_text(now, None);
        }
        Ok(())
    }

    pub fn patch_meta(&mut self, patch: &MetaPatch, now: i64) {
        self.fields().patch_meta(patch, now);
        self.doc.commit();
    }

    /// `updated_at` stays. Only written when it changes, so another device's mark survives a merge.
    pub fn set_personal_trash(&mut self, on: bool) {
        self.fields().set_personal_trash(on);
        self.doc.commit();
    }

    pub fn set_trashed(&mut self, trashed: bool, now: i64) {
        self.fields().set_trashed(trashed, now);
        self.doc.commit();
    }

    fn touch(&mut self, now: i64) {
        self.fields().touch(now);
        self.doc.commit();
    }
}

/// A note's metadata: the note document's own containers, or a locked note's record in the
/// workspace. The setters don't commit; the owner of the document does.
pub(crate) struct MetaFields {
    pub(crate) meta: LoroMap,
    pub(crate) done: LoroMap,
    pub(crate) title: LoroText,
    pub(crate) tags: LoroList,
}

/// Plain values of `meta` that make up a note's metadata (shared rules §3), title and tags aside.
pub(crate) const META_KEYS: [&str; 13] = [
    "notebook_id",
    "status",
    "pinned",
    "trashed",
    "created_at",
    "updated_at",
    "agent",
    "source",
    "template",
    "due",
    "reminder",
    "reminder_snooze",
    "personal_trash",
];

/// The others: a text and a list, where the same change made by two devices comes out twice.
pub(crate) const TEXT_KEYS: [&str; 2] = ["title", "tags"];

impl MetaFields {
    pub(crate) fn meta(&self, id: &str) -> NoteMeta {
        let m = self.meta.get_value();
        // Whatever another device set before it synced, a template never fires.
        let template = matches!(field(&m, "template"), Some(LoroValue::Bool(true)));
        NoteMeta {
            id: id.to_string(),
            title: as_str(self.now("title")).unwrap_or_default(),
            notebook_id: field(&m, "notebook_id").and_then(as_str),
            tags: strings(&self.now("tags")),
            status: field(&m, "status")
                .and_then(as_str)
                .and_then(|s| Status::parse(&s)),
            pinned: matches!(field(&m, "pinned"), Some(LoroValue::Bool(true))),
            trashed: matches!(field(&m, "trashed"), Some(LoroValue::Bool(true))),
            created_at: field(&m, "created_at").and_then(as_i64).unwrap_or(0),
            updated_at: field(&m, "updated_at").and_then(as_i64).unwrap_or(0),
            agent: matches!(field(&m, "agent"), Some(LoroValue::Bool(true))),
            source: field(&m, "source").and_then(as_str),
            due: field(&m, "due").and_then(as_str).filter(|_| !template),
            reminder: field(&m, "reminder")
                .and_then(parse_json)
                .filter(|_| !template),
            personal_trash: matches!(field(&m, "personal_trash"), Some(LoroValue::Bool(true))),
            locked: false,
            template,
        }
    }

    pub(crate) fn reminder_state(&self) -> Option<ReminderState> {
        let reminder = self.meta("").reminder?;
        let prefix = occurrence_key(&reminder.r#gen, "");
        let done = match self.done.get_value() {
            LoroValue::Map(m) => m
                .keys()
                .filter(|k| k.starts_with(&prefix))
                .map(|k| k.to_string())
                .collect(),
            _ => vec![],
        };
        let snooze = field(&self.meta.get_value(), "reminder_snooze")
            .and_then(parse_json::<Snooze>)
            .filter(|s| s.r#gen == reminder.r#gen);
        Some(ReminderState {
            reminder,
            done,
            snooze,
        })
    }

    pub(crate) fn set_title(&self, title: &str, now: i64) {
        self.write_title(title);
        self.touch(now);
    }

    fn write_title(&self, title: &str) {
        self.title
            .update(title, Default::default())
            .expect("title update");
        self.forget("over:title");
    }

    /// Removes a key, if it is there.
    fn forget(&self, key: &str) {
        if self.meta.get(key).is_some() {
            self.meta.delete(key).unwrap();
        }
    }

    pub(crate) fn patch_meta(&self, patch: &MetaPatch, now: i64) {
        if let Some(nb) = &patch.notebook_id {
            self.meta
                .insert("notebook_id", opt_str(nb.as_deref()))
                .unwrap();
        }
        if let Some(st) = &patch.status {
            let v = st
                .map(|s| LoroValue::from(s.as_str()))
                .unwrap_or(LoroValue::Null);
            self.meta.insert("status", v).unwrap();
        }
        if let Some(p) = patch.pinned {
            self.meta.insert("pinned", p).unwrap();
        }
        if let Some(tags) = &patch.tags {
            self.set_tags(tags);
        }
        self.touch(now);
    }

    fn set_tags(&self, tags: &[String]) {
        self.tags.clear().unwrap();
        for t in tags {
            self.tags.push(t.as_str()).unwrap();
        }
        self.forget("over:tags");
    }

    pub(crate) fn set_trashed(&self, trashed: bool, now: i64) {
        self.meta.insert("trashed", trashed).unwrap();
        self.touch(now);
    }

    /// `updated_at` stays. Only written when it changes, so another device's mark survives a merge.
    pub(crate) fn set_personal_trash(&self, on: bool) {
        if on != self.meta("").personal_trash {
            self.meta.insert("personal_trash", on).unwrap();
        }
    }

    /// `updated_at` stays. Only written when it changes, as `set_personal_trash`.
    pub(crate) fn set_template(&self, on: bool) {
        if on != self.meta("").template {
            self.meta.insert("template", on).unwrap();
        }
    }

    pub(crate) fn set_due(&self, due: Option<&str>, now: i64) {
        self.meta.insert("due", opt_str(due)).unwrap();
        self.touch(now);
    }

    pub(crate) fn set_reminder(&self, r: Option<&Reminder>, now: i64) {
        let json = r.map(|r| serde_json::to_string(r).expect("reminder json"));
        self.meta
            .insert("reminder", opt_str(json.as_deref()))
            .unwrap();
        self.touch(now);
    }

    pub(crate) fn add_reminder_done(&self, key: &str) {
        self.done.insert(key, true).unwrap();
    }

    pub(crate) fn set_reminder_snooze(&self, s: Option<&Snooze>) {
        let json = s.map(|s| serde_json::to_string(s).expect("snooze json"));
        self.meta
            .insert("reminder_snooze", opt_str(json.as_deref()))
            .unwrap();
    }

    pub(crate) fn touch(&self, now: i64) {
        if self.updated_at() == now {
            self.forget("updated_at"); // Loro skips what is the same, and `last_words` looks for it
        }
        self.meta.insert("updated_at", now).unwrap();
    }

    /// A field as it is stored. `Null`: not set.
    fn raw(&self, k: &str) -> LoroValue {
        match k {
            "title" => self.title.to_string().into(),
            "tags" => self.tags.get_value(),
            _ => value(&self.meta, k).unwrap_or(LoroValue::Null),
        }
    }

    /// A field as it shows: a title or tags can be shown over the stored ones, see `take_late`.
    pub(crate) fn now(&self, k: &str) -> LoroValue {
        let raw = self.raw(k);
        match TEXT_KEYS
            .contains(&k)
            .then(|| value(&self.meta, &format!("over:{k}")))
        {
            Some(Some(LoroValue::List(l))) if l.first() == Some(&raw) => l[1].clone(),
            _ => raw,
        }
    }

    /// What `take_late` last saw of a field in the other place.
    fn late(&self, k: &str) -> Option<LoroValue> {
        value(&self.meta, &format!("late:{k}"))
    }

    /// The generations of the locks a record was made for, several if they came at the same time.
    pub(crate) fn bases(&self) -> BTreeSet<String> {
        let gens = |k: loro::InternalString| Some(k.strip_prefix("base:")?.to_string());
        self.meta.keys().filter_map(gens).collect()
    }

    /// The generation of the lock a record was made for.
    pub(crate) fn lock_gen(&self) -> Option<String> {
        value(&self.meta, "gen").and_then(as_str)
    }

    pub(crate) fn updated_at(&self) -> i64 {
        as_i64(self.raw("updated_at")).unwrap_or(0)
    }

    /// Lock and Remove Lock copy a note's metadata to another place: `from` is the old one, where
    /// a device that didn't know yet went on changing it. Takes over what changed there since
    /// `was`, the note when both places held the same. True if anything was written.
    ///
    /// Every device that has both does this, and all write the same. `fields`: what `last_words`
    /// decided from the history. `keys`: those to judge by their value alone, that is title and
    /// tags, and all where `last_words` can't. A lock record gets no title or tags, as it isn't
    /// sealed: they stay in the note until `copy_back`. They would come out twice, so
    /// `over:<field>` holds a pair: shown is the second while the first is what is stored, that is
    /// until someone changes it. `late:<field>` keeps what was seen in `from`, taken or not: it
    /// isn't judged again, and what the person changes here afterwards stays. `back`: fields that
    /// go before those in `from`.
    pub(crate) fn take_late(
        &self,
        from: &MetaFields,
        fields: &[(&str, LoroValue)],
        back: &HashMap<String, LoroValue>,
        was: impl FnOnce() -> Option<NoteDoc>,
        mut keys: Vec<&str>,
        private: impl Fn(&LoroValue) -> bool,
    ) -> bool {
        let theirs = |k: &str| back.get(k).cloned().unwrap_or_else(|| from.now(k));
        let newer = from.updated_at() >= self.updated_at();
        // Also one that is the same here: unseen, it would look like a late change once the person
        // sets the field back. Not the template flag: a locked note is no template, also when it was
        // made one beside the lock. Its record never says so, which would hide its due date and
        // reminder, and Remove Lock takes the flag away.
        keys.retain(|k| !["updated_at", "template"].contains(k) && self.late(k) != Some(theirs(k)));
        let mut done: Vec<_> = from.done.keys().collect();
        done.retain(|k| self.done.get(k).is_none());
        // It takes a while. Before anything is written: a fork commits that, and the caller has to.
        let was = match keys.is_empty() && done.is_empty() {
            true => None,
            false => was(),
        };
        for (k, value) in fields {
            if self.raw(k) != *value {
                self.meta.insert(k, value.clone()).unwrap();
            }
            // Always written, as the mark that this was judged. The value is for older builds:
            // they take what differs from it for a late change.
            self.forget(&format!("late:{k}"));
            self.meta.insert(&format!("late:{k}"), theirs(k)).unwrap();
        }
        let mut took = !fields.is_empty();
        if let Some(was) = was {
            let was = was.fields();
            for k in keys {
                let (late, mine) = (theirs(k), self.now(k));
                let base = self.late(k).unwrap_or_else(|| was.now(k));
                if late == base {
                    continue; // changed here only
                }
                if late != mine && (mine == base || goes_first(k, &late, &mine, newer, &private)) {
                    if TEXT_KEYS.contains(&k) {
                        let pair = LoroValue::from(vec![self.raw(k), late.clone()]);
                        self.meta.insert(&format!("over:{k}"), pair).unwrap();
                    } else {
                        self.meta.insert(k, late.clone()).unwrap();
                    }
                }
                self.meta.insert(&format!("late:{k}"), late).unwrap();
                took = true;
            }
            for k in done.iter().filter(|k| was.done.get(k).is_none()) {
                self.done.insert(k, true).unwrap();
                took = true;
            }
        }
        // Also with nothing to take: two removals of a lock each write the time their record had.
        if from.updated_at() > self.updated_at() {
            self.touch(from.updated_at());
            took = true;
        }
        took
    }

    /// `copy_into` for Remove Lock, from the record into its note. `was`: the note when it was
    /// locked. A title or tags changed since by a device that didn't know of the lock are in the
    /// note only; they stay, unless the record's were changed later.
    pub(crate) fn copy_back(&self, note: &MetaFields, was: Option<&NoteDoc>) {
        let newer = note.updated_at() >= self.updated_at();
        let stays = |k: &&str| {
            was.is_some_and(|was| {
                let (late, mine, base) = (note.now(k), self.now(k), was.fields().now(k));
                late != base && (mine == base || newer)
            })
        };
        let keep: Vec<&str> = TEXT_KEYS.into_iter().filter(stays).collect();
        self.copy(note, &keep);
        for k in &keep {
            note.meta.insert(&format!("late:{k}"), self.now(k)).unwrap();
        }
    }

    /// Makes `other` hold the same metadata: every field, the title, the tags and the Done keys.
    pub(crate) fn copy_into(&self, other: &MetaFields) {
        self.copy(other, &[]);
    }

    /// `copy_into` where another device may do the same on its own: a title or tags written on
    /// both would come out twice, so they go in as `take_late` has them.
    pub(crate) fn copy_once(&self, other: &MetaFields) {
        for k in TEXT_KEYS
            .into_iter()
            .filter(|k| other.now(k) != self.now(k))
        {
            let pair = LoroValue::from(vec![other.raw(k), self.now(k)]);
            other.meta.insert(&format!("over:{k}"), pair).unwrap();
        }
        self.copy_into(other);
    }

    fn copy(&self, other: &MetaFields, keep: &[&str]) {
        // From here on both hold the same.
        for k in META_KEYS.iter().chain(&TEXT_KEYS) {
            other.forget(&format!("late:{k}"));
        }
        for k in META_KEYS {
            match self.meta.get(k) {
                Some(ValueOrContainer::Value(v)) => {
                    if other.meta.get(k).and_then(|o| o.into_value().ok()) != Some(v.clone()) {
                        other.meta.insert(k, v).unwrap();
                    }
                }
                None if other.meta.get(k).is_some() => other.meta.delete(k).unwrap(),
                _ => {}
            }
        }
        if !keep.contains(&"title") && other.now("title") != self.now("title") {
            other.write_title(&as_str(self.now("title")).unwrap_or_default());
        }
        if !keep.contains(&"tags") && other.now("tags") != self.now("tags") {
            other.set_tags(&strings(&self.now("tags")));
        }
        for k in self.done.keys() {
            if other.done.get(&k).is_none() {
                other.done.insert(&k, true).unwrap();
            }
        }
    }
}

/// Whether a field changed in the place its note left (`late`) goes before what it was changed to
/// in the new one: a Personal notebook always does, else the `newer`.
fn goes_first(
    k: &str,
    late: &LoroValue,
    mine: &LoroValue,
    newer: bool,
    private: impl Fn(&LoroValue) -> bool,
) -> bool {
    match k == "notebook_id" && private(late) != private(mine) {
        true => private(late),
        false => newer,
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(v: LoroValue) -> Option<T> {
    serde_json::from_str(&as_str(v)?).ok()
}

fn opt_str(s: Option<&str>) -> LoroValue {
    s.map(LoroValue::from).unwrap_or(LoroValue::Null)
}

pub(crate) fn token(version: &loro::Frontiers) -> String {
    (version.encode().iter())
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn parse_version(hex: &str) -> Result<loro::Frontiers> {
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

pub(crate) fn field(map: &LoroValue, key: &str) -> Option<LoroValue> {
    match map {
        LoroValue::Map(m) => m.get(key).cloned(),
        _ => None,
    }
}

fn value(map: &LoroMap, key: &str) -> Option<LoroValue> {
    map.get(key)?.into_value().ok()
}

fn strings(v: &LoroValue) -> Vec<String> {
    match v {
        LoroValue::List(l) => l.iter().filter_map(as_str).collect(),
        _ => vec![],
    }
}

pub(crate) fn as_str(v: impl std::borrow::Borrow<LoroValue>) -> Option<String> {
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
    use crate::Vault;

    const T: i64 = 1_700_000_000_000;

    fn mac_a() -> Author {
        Author {
            device: "Mac A".into(),
            agent: None,
        }
    }

    fn typed(at: usize, s: &str) -> TextChange {
        TextChange {
            from: at,
            to: at,
            insert: s.into(),
        }
    }

    fn last_change(n: &NoteDoc) -> loro::ChangeMeta {
        let head = n.doc.oplog_frontiers().iter().next().unwrap();
        n.doc.get_change(head).unwrap()
    }

    /// The `peers` map as (peer, computer), sorted by peer.
    fn peers(n: &NoteDoc) -> Vec<(String, String)> {
        let LoroValue::Map(m) = n.doc.get_map("peers").get_value() else {
            panic!("peers is a map");
        };
        let mut all: Vec<_> = m
            .iter()
            .map(|(k, v)| (k.to_string(), as_str(v).unwrap()))
            .collect();
        all.sort();
        all
    }

    #[test]
    fn a_text_edit_is_dated_and_names_its_computer() {
        let mut n = NoteDoc::new("n", None, 0);
        n.by(mac_a()).apply_changes(&[typed(0, "hi")], T).unwrap();
        assert_eq!(last_change(&n).timestamp, T / 1000);
        assert_eq!(last_change(&n).message(), "");
        assert_eq!(peers(&n), [(n.doc.peer_id().to_string(), "Mac A".into())]);
        assert_eq!(n.meta().updated_at, T);
        n.restore_body("back", T);
        assert_eq!(last_change(&n).message(), "restore");
        assert_eq!(n.body(), "back");
    }

    /// History counts a change as dated only when its peer is in `peers`.
    #[test]
    fn a_computer_without_a_name_is_still_recorded() {
        let mut n = NoteDoc::new("n", None, 0);
        n.apply_changes(&[typed(0, "hi")], T).unwrap();
        assert_eq!(last_change(&n).timestamp, T / 1000);
        assert_eq!(peers(&n), [(n.doc.peer_id().to_string(), String::new())]);
    }

    #[test]
    fn undoing_an_agent_edit_is_dated_by_the_vaults_clock() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        let id = v.create_note(None).unwrap().id;
        v.apply_edit(&id, &[typed(0, "mine")]).unwrap();
        let args = serde_json::json!({ "id": id, "append": "theirs" });
        crate::tools::call_as(&mut v, "Claude Code", "update_note", &args).unwrap();
        // Later than the edits above, so the undo's date is its own.
        let later = crate::now_ms() + 3_600_000;
        v.set_now_for_tests(Some(later));
        v.undo_agent_edit(&id).unwrap();
        assert_eq!(v.note(&id).unwrap().1, "mine");
        let doc = v.doc(&id).unwrap().doc();
        let newest = (doc.oplog_frontiers().iter())
            .map(|head| doc.get_change(head).unwrap().timestamp)
            .max();
        assert_eq!(newest, Some(later / 1000));
    }

    #[test]
    fn metadata_edits_name_no_computer() {
        let mut n = NoteDoc::new("n", None, 0);
        n.by(mac_a());
        n.set_title("t", T);
        n.patch_meta(
            &MetaPatch {
                pinned: Some(true),
                ..Default::default()
            },
            T,
        );
        n.set_due(Some("2027-01-05"), T);
        n.set_media_text(&"a".repeat(64), &MediaText::Image { lines: vec![] });
        // Writing back the same text changes no text either.
        n.set_body("", T + 1);
        assert_eq!(n.meta().updated_at, T + 1);
        assert!(n.doc.get_map("peers").is_empty());
    }

    #[test]
    fn an_edit_on_an_older_base_names_its_computer() {
        let mut n = NoteDoc::new("n", None, 0);
        n.by(mac_a()).apply_changes(&[typed(0, "ab")], T).unwrap();
        let base = n.version();
        n.apply_changes(&[typed(2, "c")], T).unwrap();
        n.apply_changes_at(&[typed(0, "x")], Some(&base), T)
            .unwrap();
        assert_eq!(n.body(), "xabc");
        let all = peers(&n);
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|(_, name)| name == "Mac A"));
    }

    #[test]
    fn an_agents_text_edit_carries_its_name() {
        let mut n = NoteDoc::new("n", None, 0);
        n.by(mac_a())
            .apply_changes(&[typed(0, "me")], T - 1000)
            .unwrap();
        let changes = n.doc.len_changes();
        let mut agent = mac_a();
        agent.agent = Some("Claude Code".into());
        n.by(agent.clone())
            .apply_changes(&[typed(2, " too")], T)
            .unwrap();
        assert_eq!(n.doc.len_changes(), changes + 1);
        assert_eq!(last_change(&n).message(), "agent:Claude Code");
        agent.agent = Some("é".repeat(70));
        n.by(agent).apply_changes(&[typed(0, "x")], T).unwrap();
        assert_eq!(
            last_change(&n).message(),
            format!("agent:{}", "é".repeat(60))
        );
    }

    #[test]
    fn typing_joins_one_change_for_a_minute() {
        let mut n = NoteDoc::new("n", None, 0);
        let changes = n.doc.len_changes();
        // Loaded notes get the interval too, not only new ones.
        let mut n = NoteDoc::from_snapshot(&n.by(mac_a()).snapshot()).unwrap();
        for (i, at) in [T, T + 30_000, T + 90_000].into_iter().enumerate() {
            n.apply_changes(&[typed(i, "a")], at).unwrap();
        }
        assert_eq!(n.doc.len_changes(), changes + 2);
    }

    #[test]
    fn an_imported_note_is_dated_and_keeps_its_message() {
        let new = NewNote {
            title: "old".into(),
            body: "text".into(),
            created_at: Some(1_550_000_000_000),
            updated_at: Some(1_550_000_000_000),
            commit_message: Some("import:folder".into()),
            ..Default::default()
        };
        let n = NoteDoc::complete("n", &new, T, mac_a());
        assert_eq!(n.doc.len_changes(), 1);
        assert_eq!(last_change(&n).timestamp, T / 1000);
        assert_eq!(last_change(&n).message(), "import:folder");
        assert_eq!(peers(&n).len(), 1);
        assert_eq!(n.meta().updated_at, 1_550_000_000_000);
    }

    /// What another device typed in a paragraph that a restore changed too stays in its sentence.
    #[test]
    fn a_restore_merges_with_typing_in_the_same_paragraph() {
        const AFTER: &str = " after the review with Ana.\n# Risks\n";
        let at = |s: &str| "Ship on Friday".len() + AFTER.find(s).unwrap();
        let (end, with) = (at("\n"), at(" with"));
        let edit = |from, to, insert: &str| TextChange {
            from,
            to,
            insert: insert.into(),
        };
        for (typed, merged) in [
            (
                edit(end, end, " Then Bo signs off."),
                " after the review with Ana. Then Bo signs off.\n# Risks\n",
            ),
            (
                edit(with, with, " meeting"),
                " after the review meeting with Ana.\n# Risks\n",
            ),
            (
                edit(end, end, "\n- [ ] book the room"),
                " after the review with Ana.\n- [ ] book the room\n# Risks\n",
            ),
            (
                edit(with, with + " with Ana".len(), ""),
                " after the review.\n# Risks\n",
            ),
        ] {
            let mut n = NoteDoc::new("n", None, 0);
            n.set_body(&format!("Ship on Friday{AFTER}"), T);
            let mut phone = NoteDoc::from_snapshot(&n.snapshot()).unwrap();
            phone.apply_changes(&[typed], T).unwrap();
            n.restore_body(&format!("Ship on Monday{AFTER}"), T);
            n.doc.import(&phone.snapshot()).unwrap();
            assert_eq!(n.body(), format!("Ship on Monday{merged}"));
        }
    }

    /// Too much to compare by character within the limit.
    #[test]
    fn a_rewrite_of_a_long_note_ends_with_the_new_text() {
        // 28 KB of lines with nothing in common but their ends.
        let text = |letters: &str| -> String {
            let line: String = letters.chars().cycle().take(69).collect();
            format!("{line}\n").repeat(400)
        };
        let (old, new) = (text("aăâbcdđe"), text("oôơpqrstuư🙂"));
        for write in [NoteDoc::set_body, NoteDoc::restore_body] {
            let mut n = NoteDoc::new("n", None, 0);
            n.set_body(&old, T);
            write(&mut n, &new, T);
            assert!(n.body() == new);
        }
    }

    /// The cached document must not keep an agent's name for the user's next edit.
    #[test]
    fn an_agents_name_does_not_stay_on_the_cached_note() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_device_name("Mac A");
        let call = |v: &mut Vault, tool: &str, args: serde_json::Value| {
            crate::tools::call_as(v, "Claude Code", tool, &args).unwrap()
        };
        // Every message in the note's history, one per op.
        let messages = |v: &mut Vault, id: &str| {
            let doc = v.doc(id).unwrap().doc();
            let mut all = vec![];
            for (peer, end) in doc.oplog_vv().iter() {
                for c in 0..*end {
                    let change = doc.get_change(loro::ID::new(*peer, c)).unwrap();
                    all.push((change.message().to_string(), change.timestamp));
                }
            }
            all
        };
        let made = call(
            &mut v,
            "create_note",
            serde_json::json!({ "title": "t", "body": "one" }),
        );
        let id = made.trim_start_matches("Created note ");
        let agent_ops = |all: &[(String, i64)]| {
            all.iter()
                .filter(|(m, at)| m == "agent:Claude Code" && *at > 0)
                .count()
        };
        let mut seen = agent_ops(&messages(&mut v, id));
        assert!(seen > 0, "create_note");
        for args in [
            serde_json::json!({ "id": id, "body": "two" }),
            serde_json::json!({ "id": id, "append": "three" }),
        ] {
            call(&mut v, "update_note", args);
            let now = agent_ops(&messages(&mut v, id));
            assert!(now > seen, "update_note");
            seen = now;
        }
        v.apply_edit(id, &[typed(0, "mine ")]).unwrap();
        assert_eq!(agent_ops(&messages(&mut v, id)), seen);
        let doc = v.doc(id).unwrap();
        assert_eq!(last_change(doc).message(), "");
        assert!(peers(doc).iter().all(|(_, name)| name == "Mac A"));
    }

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
