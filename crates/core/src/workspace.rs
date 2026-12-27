use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use loro::{
    Container, ContainerID, ContainerTrait, ContainerType, ExportMode, ID, LoroDoc, LoroMap,
    LoroTree, LoroValue, TreeID, TreeParentId, ValueOrContainer, VersionVector,
};

use crate::{
    Error, LockKeyRecord, Notebook, OnRename, Result, TagDef,
    last_word::History,
    note::{MetaFields, as_str, field},
};

/// The workspace document: notebook tree (`notebooks`), tag colors (`tags`), purged note ids
/// (`purged`), imported source ids (`imported_sources`), wrapped lock keys (`lock_keys`),
/// vault-wide `settings`, the metadata records of locked notes (`locked_notes`), their removed
/// locks (`removed_locks`), and fields a removed record should have had (`put_back`).
pub struct WorkspaceDoc {
    doc: LoroDoc,
    pub(crate) history: RefCell<History>,
}

fn loro_err(e: impl std::fmt::Display) -> Error {
    Error::Loro(e.to_string())
}

fn parse_id(id: &str) -> Result<TreeID> {
    TreeID::try_from(id).map_err(|_| Error::NotFound(format!("notebook {id}")))
}

impl Default for WorkspaceDoc {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceDoc {
    pub fn new() -> WorkspaceDoc {
        let w = WorkspaceDoc {
            doc: LoroDoc::new(),
            history: RefCell::default(),
        };
        w.tree().enable_fractional_index(0);
        w
    }

    pub fn from_snapshot(bytes: &[u8]) -> Result<WorkspaceDoc> {
        let doc = LoroDoc::from_snapshot(bytes).map_err(loro_err)?;
        let history = RefCell::default();
        Ok(WorkspaceDoc { doc, history })
    }

    pub(crate) fn doc(&self) -> &LoroDoc {
        &self.doc
    }

    /// Other devices' changes that build on one not here yet: a snapshot leaves them out.
    pub(crate) fn waiting(&self) -> Result<Option<Vec<u8>>> {
        self.doc.export_pending_updates().map_err(loro_err)
    }

    /// A copy, with what is `waiting`. It takes along what was read of the history.
    pub(crate) fn copy(&self) -> Result<WorkspaceDoc> {
        let copy = WorkspaceDoc::from_snapshot(&self.snapshot())?;
        copy.history.replace(self.history.take());
        if let Some(waiting) = self.waiting()? {
            copy.doc.import(&waiting).map_err(loro_err)?;
        }
        Ok(copy)
    }

    /// The workspace with these changes, and those they were made knowing.
    pub(crate) fn at(&self, changes: impl Iterator<Item = ID>) -> Result<WorkspaceDoc> {
        let mut vv = VersionVector::default(); // one of them can have known of another
        for known in changes.filter_map(|id| self.doc.frontiers_to_vv(&id.into())) {
            vv.merge(&known);
        }
        let doc = (self.doc.fork_at(&self.doc.vv_to_frontiers(&vv))).map_err(loro_err)?;
        let history = RefCell::default();
        Ok(WorkspaceDoc { doc, history })
    }

    /// Notes deleted forever (Empty Trash): synced, so no device brings them back.
    pub fn purge(&mut self, note_id: &str) {
        self.doc.get_map("purged").insert(note_id, true).unwrap();
        self.doc.commit();
    }

    /// Takes the note off that list.
    pub(crate) fn unpurge(&mut self, note_id: &str) {
        self.doc.get_map("purged").delete(note_id).unwrap();
        self.doc.commit();
    }

    pub fn is_purged(&self, note_id: &str) -> bool {
        self.doc.get_map("purged").get(note_id).is_some()
    }

    pub fn purged(&self) -> Vec<String> {
        self.doc
            .get_map("purged")
            .keys()
            .map(|k| k.to_string())
            .collect()
    }

    /// Source ids already imported: kept after the note is purged, so re-imports skip it. In their
    /// composed form (NFC): one folder's name is decomposed on one computer, composed on another.
    /// `false`: it was there.
    pub fn mark_imported(&mut self, source: &str) -> bool {
        let (map, source) = (self.doc.get_map("imported_sources"), nfc(source));
        let new = map.get(&source).is_none();
        if new {
            map.insert(&source, true).unwrap();
            self.doc.commit();
        }
        new
    }

    pub fn was_imported(&self, source: &str) -> bool {
        let map = self.doc.get_map("imported_sources");
        // v0.1.0 kept it as it came: see `Vault::heal_imported_sources`.
        map.get(&nfc(source)).is_some() || map.get(source).is_some()
    }

    pub fn imported_sources(&self) -> BTreeSet<String> {
        self.doc
            .get_map("imported_sources")
            .keys()
            .map(|k| k.to_string())
            .collect()
    }

    pub fn snapshot(&self) -> Vec<u8> {
        self.doc
            .export(ExportMode::Snapshot)
            .expect("snapshot export")
    }

    fn tree(&self) -> LoroTree {
        self.doc.get_tree("notebooks")
    }

    fn live(&self, id: &str) -> Result<TreeID> {
        let t = parse_id(id)?;
        let tree = self.tree();
        if !tree.contains(t) || tree.is_node_deleted(&t).unwrap_or(true) {
            return Err(Error::NotFound(format!("notebook {id}")));
        }
        Ok(t)
    }

    pub fn exists(&self, id: &str) -> bool {
        self.live(id).is_ok()
    }

    pub fn name(&self, id: &str) -> Option<String> {
        let t = self.live(id).ok()?;
        let meta = self.tree().get_meta(t).ok()?;
        match meta.get_value() {
            LoroValue::Map(m) => match m.get("name") {
                Some(LoroValue::String(s)) => Some(s.to_string()),
                _ => None,
            },
            _ => None,
        }
    }

    fn children_of(&self, parent: TreeParentId) -> Vec<TreeID> {
        self.tree().children(parent).unwrap_or_default()
    }

    /// The node's own flag, not the inherited one.
    fn flagged(&self, id: TreeID) -> bool {
        match self.tree().get_meta(id).map(|m| m.get_value()) {
            Ok(LoroValue::Map(m)) => matches!(m.get("personal"), Some(LoroValue::Bool(true))),
            _ => false,
        }
    }

    /// Flagged itself or under a flagged notebook.
    pub fn is_personal(&self, id: &str) -> bool {
        let Ok(mut t) = self.live(id) else {
            return false;
        };
        loop {
            if self.flagged(t) {
                return true;
            }
            match self.tree().parent(t) {
                Some(TreeParentId::Node(p)) => t = p,
                _ => return false,
            }
        }
    }

    /// Every notebook in a Personal subtree.
    pub fn personal_ids(&self) -> HashSet<String> {
        let mut out = HashSet::new();
        let mut stack = self.notebooks();
        while let Some(b) = stack.pop() {
            if b.personal {
                out.insert(b.id);
            }
            stack.extend(b.children);
        }
        out
    }

    /// Personal is a top-level property: the notebook moves to the root either way.
    pub fn set_personal(&mut self, id: &str, on: bool) -> Result<()> {
        let t = self.live(id)?;
        if self.tree().parent(t) != Some(TreeParentId::Root) {
            self.move_notebook(id, None)?;
        }
        let meta = self.tree().get_meta(t).map_err(loro_err)?;
        if on {
            meta.insert("personal", true).map_err(loro_err)?;
        } else {
            meta.delete("personal").map_err(loro_err)?;
        }
        self.doc.commit();
        Ok(())
    }

    pub fn agents_see_personal(&self) -> bool {
        matches!(
            self.doc.get_map("settings").get_value(),
            LoroValue::Map(m) if matches!(m.get("agents_see_personal"), Some(LoroValue::Bool(true)))
        )
    }

    pub fn set_agents_see_personal(&mut self, on: bool) {
        self.doc
            .get_map("settings")
            .insert("agents_see_personal", on)
            .unwrap();
        self.doc.commit();
    }

    /// Anything unknown is `Ask`.
    pub fn on_rename(&self) -> OnRename {
        let settings = self.doc.get_map("settings").get_value();
        match field(&settings, "rename_links").and_then(as_str).as_deref() {
            Some("always") => OnRename::Always,
            Some("never") => OnRename::Never,
            _ => OnRename::Ask,
        }
    }

    pub fn set_on_rename(&mut self, on: OnRename) {
        let on = match on {
            OnRename::Ask => "ask",
            OnRename::Always => "always",
            OnRename::Never => "never",
        };
        let settings = self.doc.get_map("settings");
        settings.insert("rename_links", on).unwrap();
        self.doc.commit();
    }

    pub fn daily_template(&self) -> Option<String> {
        match self.doc.get_map("settings").get_value() {
            LoroValue::Map(m) => match m.get("daily_template") {
                Some(LoroValue::String(id)) => Some(id.to_string()),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn set_daily_template(&mut self, id: Option<&str>) {
        let settings = self.doc.get_map("settings");
        match id {
            Some(id) => settings.insert("daily_template", id).unwrap(),
            None => settings.delete("daily_template").unwrap(),
        }
        self.doc.commit();
    }

    /// Lock keys, oldest first. A record this version can't read is left out.
    pub fn lock_keys(&self) -> Vec<(String, LockKeyRecord)> {
        let LoroValue::Map(m) = self.doc.get_map("lock_keys").get_value() else {
            return vec![];
        };
        let mut keys: Vec<(String, LockKeyRecord)> = m
            .iter()
            .filter_map(|(id, v)| match v {
                LoroValue::String(json) => Some((id.to_string(), serde_json::from_str(json).ok()?)),
                _ => None,
            })
            .collect();
        keys.sort_by(|a, b| (a.1.created, &a.0).cmp(&(b.1.created, &b.0)));
        keys
    }

    /// Whether any lock key exists, including one this version can't read.
    pub(crate) fn has_lock_keys(&self) -> bool {
        !self.doc.get_map("lock_keys").is_empty()
    }

    pub fn put_lock_key(&mut self, id: &str, record: &LockKeyRecord) {
        let json = serde_json::to_string(record).expect("plain data");
        self.doc.get_map("lock_keys").insert(id, json).unwrap();
        self.doc.commit();
    }

    pub fn remove_lock_key(&mut self, id: &str) {
        self.doc.get_map("lock_keys").delete(id).unwrap();
        self.doc.commit();
    }

    /// Merged-away lock keys: each sealed with the key that took its place, so that what was
    /// sealed with it (late edits, other devices' files) still opens.
    pub(crate) fn retired_lock_keys(&self) -> Vec<(String, Vec<u8>)> {
        let LoroValue::Map(m) = self.doc.get_map("retired_lock_keys").get_value() else {
            return vec![];
        };
        m.iter()
            .filter_map(|(id, v)| match v {
                LoroValue::Binary(b) => Some((id.to_string(), b.to_vec())),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn retire_lock_key(&mut self, id: &str, sealed: Vec<u8>) {
        let retired = self.doc.get_map("retired_lock_keys");
        retired.insert(id, sealed).unwrap();
        self.doc.commit();
    }

    pub(crate) fn set_locked_key_id(&mut self, id: &str, key_id: &str) {
        if let Some(rec) = self.locked_record(id) {
            rec.insert("key_id", key_id).unwrap();
            self.doc.commit();
        }
    }

    fn locked_record(&self, id: &str) -> Option<LoroMap> {
        match self.doc.get_map("locked_notes").get(id) {
            Some(ValueOrContainer::Container(Container::Map(m))) => Some(m),
            _ => None,
        }
    }

    pub fn locked_ids(&self) -> Vec<String> {
        let notes = self.doc.get_map("locked_notes");
        let mut ids: Vec<String> = notes
            .keys()
            .map(|k| k.to_string())
            .filter(|k| self.locked_record(k).is_some())
            .collect();
        ids.sort();
        ids
    }

    pub fn is_locked(&self, id: &str) -> bool {
        self.locked_record(id).is_some()
    }

    /// The note's record, also after it was removed, and then only to be read. A mergeable map is
    /// hidden by that, not gone: what a device that doesn't know yet changes in it is still there.
    pub(crate) fn record(&self, id: &str) -> Option<MetaFields> {
        let notes = ContainerID::new_root("locked_notes", ContainerType::Map);
        let rec = ContainerID::new_mergeable(&notes, id, ContainerType::Map);
        let child = |key, kind| ContainerID::new_mergeable(&rec, key, kind);
        let (title, tags, done) = (
            child("title", ContainerType::Text),
            child("tags", ContainerType::List),
            child("reminder_done", ContainerType::Map),
        );
        // In a removed record those that never held anything can't be found: empty ones do.
        Some(MetaFields {
            title: self.doc.try_get_text(title).unwrap_or_default(),
            tags: self.doc.try_get_list(tags).unwrap_or_default(),
            done: self.doc.try_get_map(done).unwrap_or_default(),
            meta: self.doc.try_get_map(rec)?,
        })
    }

    /// Every note that has a record or had one. Not those deleted for good.
    pub(crate) fn record_ids(&self) -> HashSet<String> {
        let removed = self.doc.get_map("removed_locks");
        let ids = removed
            .keys()
            .map(|k| k.to_string())
            .chain(self.locked_ids());
        ids.filter(|id| !self.is_purged(id)).collect()
    }

    /// The maps with what `Vault::carry` reads of a note: its record, Done, and its removed locks.
    pub(crate) fn record_maps(&self, id: &str) -> Vec<ContainerID> {
        let record = self.record(id);
        let mut maps = record.map_or(vec![], |r| vec![r.meta.id(), r.done.id()]);
        maps.push(Self::removed_id(id));
        maps
    }

    /// The map of a note's removed locks, by their generation.
    pub(crate) fn removed_id(id: &str) -> ContainerID {
        let removed = ContainerID::new_root("removed_locks", ContainerType::Map);
        ContainerID::new_mergeable(&removed, id, ContainerType::Map)
    }

    /// The versions of the note at which it held the same metadata as its record: when it was locked,
    /// or, once that lock is removed, then. Several if devices locked it at the same time.
    /// Without those of older builds, which don't note it.
    pub(crate) fn same_at(&self, id: &str) -> Vec<String> {
        let Some(record) = self.record(id) else {
            return vec![];
        };
        let rec = record.meta.get_value();
        let removed = self.tombstones(id);
        let mut gens = record.bases();
        gens.extend(field(&rec, "gen").and_then(as_str));
        gens.iter()
            .filter_map(|g| {
                field(&removed, g)
                    .or_else(|| field(&rec, &format!("base:{g}")))
                    .and_then(as_str)
            })
            .collect()
    }

    /// Names another version for these locks of the note, where `same_at` finds it.
    /// Uncommitted.
    pub(crate) fn set_lock_versions(&self, id: &str, gens: &[String], version: &str) {
        let removed = self.removed_gens(id);
        for g in gens {
            match self.locked_record(id).filter(|_| !removed.contains(g)) {
                Some(rec) => rec.insert(&format!("base:{g}"), version).unwrap(),
                None => {
                    let all = self.doc.get_map("removed_locks");
                    let of_note = all.ensure_mergeable_map(id).expect("a map");
                    of_note.insert(g, version).unwrap();
                }
            }
        }
    }

    /// Generation to version for the note's removed locks; a date from older builds.
    fn tombstones(&self, id: &str) -> LoroValue {
        match self.doc.get_map("removed_locks").get(id) {
            Some(ValueOrContainer::Container(Container::Map(m))) => m.get_value(),
            _ => LoroValue::Null,
        }
    }

    /// The records, removed ones too, of notes that devices locked at the same time.
    pub(crate) fn locked_twice(&self) -> Vec<MetaFields> {
        let ids = self.record_ids().into_iter();
        ids.filter_map(|id| self.record(&id))
            .filter(|r| r.bases().len() > 1)
            .collect()
    }

    /// Writes a field of this record again. Loro lets no one write into a removed record: then it
    /// is noted beside it, by the lock's generation, for the plain note to take over. Uncommitted.
    pub(crate) fn put_back(&self, record: &ContainerID, key: &str, value: LoroValue) -> Result<()> {
        for id in self.record_ids() {
            let Some(rec) = self.record(&id).filter(|r| r.meta.id() == *record) else {
                continue;
            };
            if self.is_locked(&id) {
                rec.meta.insert(key, value).map_err(loro_err)?;
            } else if let Some(lock_gen) = rec.lock_gen() {
                let back = self.doc.get_map("put_back");
                let key = format!("{lock_gen}:{key}");
                back.insert(&key, value).map_err(loro_err)?;
            }
            break;
        }
        Ok(())
    }

    /// What `put_back` noted for the plain note, by field.
    pub(crate) fn put_back_to(&self, id: &str) -> HashMap<String, LoroValue> {
        let lock_gen = self.record(id).and_then(|r| r.lock_gen());
        let (Some(lock_gen), LoroValue::Map(all)) =
            (lock_gen, self.doc.get_map("put_back").get_value())
        else {
            return HashMap::new();
        };
        let of_lock = |k: &String| Some(k.strip_prefix(&lock_gen)?.strip_prefix(':')?.to_string());
        (all.iter())
            .filter_map(|(k, v)| Some((of_lock(k)?, v.clone())))
            .collect()
    }

    /// Drops what `put_back` noted for notes that are deleted for good. True if there was anything.
    pub(crate) fn drop_put_back(&mut self) -> bool {
        let back = self.doc.get_map("put_back");
        if back.is_empty() {
            return false; // the usual case
        }
        let mut gens = HashSet::new();
        for id in self.purged() {
            gens.extend(self.removed_gens(&id));
            gens.extend(self.record(&id).and_then(|r| r.lock_gen()));
        }
        let of_purged = |k: &String| k.split_once(':').is_some_and(|(g, _)| gens.contains(g));
        let keys = back.keys().map(|k| k.to_string()).filter(of_purged);
        let keys: Vec<String> = keys.collect();
        for k in &keys {
            back.delete(k).unwrap();
        }
        self.doc.commit();
        !keys.is_empty()
    }

    /// The record's metadata: the source of truth while the note is locked.
    pub(crate) fn locked_fields(&self, id: &str) -> Option<MetaFields> {
        let rec = self.locked_record(id)?;
        Some(MetaFields {
            title: rec.ensure_mergeable_text("title").ok()?,
            tags: rec.ensure_mergeable_list("tags").ok()?,
            done: rec.ensure_mergeable_map("reminder_done").ok()?,
            meta: rec,
        })
    }

    pub fn locked_key_id(&self, id: &str) -> Option<String> {
        match self.locked_record(id)?.get("key_id") {
            Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()),
            _ => None,
        }
    }

    /// The record for `id`, locked with `key_id`. Uncommitted. Mergeable: two devices
    /// that lock the same note at once share one record. It gets the note's metadata, `fields`, as
    /// they are at `version`. The caller sets its media.
    pub(crate) fn new_locked(
        &mut self,
        id: &str,
        key_id: &str,
        fields: &MetaFields,
        version: &str,
    ) {
        // This lock's generation: its `lnote:` entries carry it, and Remove Lock tombstones it.
        // It names the first change made here, so `lock_removed` can tell if the record came.
        self.doc.commit();
        let peer = self.doc.peer_id();
        let at = self.doc.oplog_vv().get(&peer).copied().unwrap_or(0);
        let lock_gen = format!("{peer}-{at}");
        let rec = self
            .doc
            .get_map("locked_notes")
            .ensure_mergeable_map(id)
            .expect("a map");
        for k in rec.keys().filter(|k| k.starts_with("base:")) {
            rec.delete(&k).unwrap();
        }
        rec.insert("key_id", key_id).unwrap();
        rec.insert("gen", lock_gen.as_str()).unwrap();
        rec.ensure_mergeable_map("media").expect("a map");
        let record = self.locked_fields(id).expect("just made");
        // A mergeable map comes back with what an earlier lock of this note left in it. (Every
        // other field is set here, `media` by the caller.)
        for k in record
            .done
            .keys()
            .map(|k| k.to_string())
            .collect::<Vec<_>>()
        {
            record.done.delete(&k).unwrap();
        }
        fields.copy_into(&record);
        // Last: what this lock wrote from `gen` to here is a copy, see `Vault::under_copies`.
        rec.insert(&format!("base:{lock_gen}"), version).unwrap();
    }

    /// Removes the record and, in the same commit, tombstones its generation: a device that
    /// sees the record gone also learns that entries of that lock may now go plain. `version` is
    /// the note's, with the record's metadata copied into it; `None` if it is deleted.
    pub(crate) fn remove_locked(&mut self, id: &str, version: Option<&str>) {
        if self.doc.get_map("locked_notes").get(id).is_some() {
            // Also those of the devices that locked it at the same time, as far as known here.
            let rec = self.record(id).expect("locked");
            let mut gens = rec.bases();
            gens.extend(self.locked_gen(id));
            if !gens.is_empty() {
                let removed = self.doc.get_map("removed_locks");
                let removed = removed.ensure_mergeable_map(id).expect("a map");
                for lock_gen in gens {
                    let value = version.map_or_else(|| crate::now_ms().into(), LoroValue::from);
                    removed.insert(&lock_gen, value).unwrap();
                }
            }
            self.doc.get_map("locked_notes").delete(id).unwrap();
            self.doc.commit();
        }
    }

    /// The generation of the note's current lock.
    pub(crate) fn locked_gen(&self, id: &str) -> Option<String> {
        match self.locked_record(id)?.get("gen") {
            Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()),
            _ => None,
        }
    }

    /// Generations of the note's locks that were removed.
    pub(crate) fn removed_gens(&self, id: &str) -> Vec<String> {
        match self.doc.get_map("removed_locks").get(id) {
            Some(ValueOrContainer::Container(Container::Map(m))) => {
                m.keys().map(|k| k.to_string()).collect()
            }
            _ => vec![],
        }
    }

    /// Whether the lock of generation `lock_gen` was removed (`None`: unknown, so not known). Also
    /// if its record came here and the note is plain: two devices locked the note, and the
    /// removal of the other's lock had the last word.
    pub(crate) fn lock_removed(&self, id: &str, lock_gen: Option<&str>) -> bool {
        let Some(lock_gen) = lock_gen else {
            return false;
        };
        let came = || {
            let (peer, at) = lock_gen.split_once('-')?;
            let (peer, at): (u64, i32) = (peer.parse().ok()?, at.parse().ok()?);
            self.doc.oplog_vv().get(&peer).map(|next| *next > at)
        };
        self.removed_gens(id).iter().any(|r| r == lock_gen)
            || (!self.is_locked(id) && came() == Some(true))
    }

    /// Blob ids of the locked note's sealed media.
    pub fn locked_media(&self, id: &str) -> Vec<String> {
        match self.locked_record(id).and_then(|r| r.get("media")) {
            Some(ValueOrContainer::Container(Container::Map(m))) => {
                m.keys().map(|k| k.to_string()).collect()
            }
            _ => vec![],
        }
    }

    pub fn set_locked_media(&mut self, id: &str, ids: &[String]) {
        let Some(rec) = self.locked_record(id) else {
            return;
        };
        let media = rec.ensure_mergeable_map("media").expect("a map");
        for old in self.locked_media(id) {
            if !ids.contains(&old) {
                media.delete(&old).unwrap();
            }
        }
        for new in ids {
            if media.get(new).is_none() {
                media.insert(new, true).unwrap();
            }
        }
        self.doc.commit();
    }

    fn build(&self, id: TreeID, inherited: bool) -> Notebook {
        let sid = id.to_string();
        let personal = inherited || self.flagged(id);
        Notebook {
            name: self.name(&sid).unwrap_or_default(),
            children: self
                .children_of(TreeParentId::Node(id))
                .into_iter()
                .map(|c| self.build(c, personal))
                .collect(),
            id: sid,
            personal,
        }
    }

    pub fn notebooks(&self) -> Vec<Notebook> {
        self.children_of(TreeParentId::Root)
            .into_iter()
            .map(|r| self.build(r, false))
            .collect()
    }

    pub fn create_notebook(&mut self, name: &str, parent: Option<&str>) -> Result<String> {
        let tree = self.tree();
        let p = match parent {
            Some(p) => TreeParentId::Node(self.live(p)?),
            None => TreeParentId::Root,
        };
        let n = tree.children_num(p).unwrap_or(0);
        let id = tree.create_at(p, n).map_err(loro_err)?;
        let meta = tree.get_meta(id).map_err(loro_err)?;
        meta.insert("name", name).map_err(loro_err)?;
        // For merging same-name notebooks (the older stays); missing on older notebooks = 0.
        meta.insert("created", crate::now_ms()).map_err(loro_err)?;
        self.doc.commit();
        Ok(id.to_string())
    }

    pub fn rename_notebook(&mut self, id: &str, name: &str) -> Result<()> {
        let t = self.live(id)?;
        self.tree()
            .get_meta(t)
            .map_err(loro_err)?
            .insert("name", name)
            .map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    pub fn move_notebook(&mut self, id: &str, new_parent: Option<&str>) -> Result<()> {
        let t = self.live(id)?;
        let p = match new_parent {
            Some(p) => {
                if self.descendants(id).iter().any(|d| d == p) {
                    return Err(Error::Invalid("cannot move a notebook into itself".into()));
                }
                TreeParentId::Node(self.live(p)?)
            }
            None => TreeParentId::Root,
        };
        // Read before the move: an inherited flag is lost with the parent.
        let keep = new_parent.is_none() && self.is_personal(id);
        let tree = self.tree();
        let n = tree.children_num(p).unwrap_or(0);
        tree.mov_to(t, p, n).map_err(loro_err)?;
        // Under a parent the section is inherited; an own flag would override it.
        if new_parent.is_some() && self.flagged(t) {
            let meta = tree.get_meta(t).map_err(loro_err)?;
            meta.delete("personal").map_err(loro_err)?;
        }
        // At the top level nothing is inherited: keep agents and export out.
        if keep {
            let meta = tree.get_meta(t).map_err(loro_err)?;
            meta.insert("personal", true).map_err(loro_err)?;
        }
        self.doc.commit();
        Ok(())
    }

    /// Deletes the notebook and its subtree; returns all deleted ids.
    pub fn delete_notebook(&mut self, id: &str) -> Result<Vec<String>> {
        let t = self.live(id)?;
        let gone = self.descendants(id);
        self.tree().delete(t).map_err(loro_err)?;
        self.doc.commit();
        Ok(gone)
    }

    fn created(&self, id: TreeID) -> i64 {
        match self.tree().get_meta(id).map(|m| m.get_value()) {
            Ok(LoroValue::Map(m)) => match m.get("created") {
                Some(LoroValue::I64(n)) => *n,
                _ => 0,
            },
            _ => 0,
        }
    }

    /// Two sibling notebooks of the same section whose names differ only in case:
    /// `(older, newer)`.
    pub fn same_name_pair(&self) -> Option<(String, String)> {
        let mut levels = vec![(TreeParentId::Root, false)];
        while let Some((parent, inherited)) = levels.pop() {
            let mut kids: Vec<((String, bool), i64, String)> = self
                .children_of(parent)
                .into_iter()
                .map(|c| {
                    let personal = inherited || self.flagged(c);
                    levels.push((TreeParentId::Node(c), personal));
                    let name = self.name(&c.to_string()).unwrap_or_default();
                    (
                        (name.to_lowercase(), personal),
                        self.created(c),
                        c.to_string(),
                    )
                })
                .collect();
            kids.sort();
            if let Some(w) = kids.windows(2).find(|w| w[0].0 == w[1].0) {
                return Some((w[0].2.clone(), w[1].2.clone()));
            }
        }
        None
    }

    pub fn children(&self, id: &str) -> Vec<String> {
        let Ok(t) = self.live(id) else { return vec![] };
        self.children_of(TreeParentId::Node(t))
            .iter()
            .map(|c| c.to_string())
            .collect()
    }

    /// `id` plus every notebook below it.
    pub fn descendants(&self, id: &str) -> Vec<String> {
        let Ok(t) = self.live(id) else { return vec![] };
        let mut out = vec![];
        let mut stack = vec![t];
        while let Some(n) = stack.pop() {
            out.push(n.to_string());
            stack.extend(self.children_of(TreeParentId::Node(n)));
        }
        out
    }

    pub fn tags(&self) -> Vec<TagDef> {
        match self.doc.get_map("tags").get_value() {
            LoroValue::Map(m) => {
                let mut v: Vec<TagDef> = m
                    .iter()
                    .filter_map(|(k, c)| match c {
                        LoroValue::String(s) => Some(TagDef {
                            name: k.to_string(),
                            color: s.to_string(),
                        }),
                        _ => None,
                    })
                    .collect();
                v.sort_by(|a, b| a.name.cmp(&b.name));
                v
            }
            _ => vec![],
        }
    }

    pub fn has_tag(&self, name: &str) -> bool {
        self.doc.get_map("tags").get(name).is_some()
    }

    pub fn set_tag_color(&mut self, name: &str, color: &str) {
        self.doc.get_map("tags").insert(name, color).unwrap();
        self.doc.commit();
    }
}

/// What source ids are compared by.
pub(crate) fn nfc(source: &str) -> String {
    unicode_normalization::UnicodeNormalization::nfc(source).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_rename_setting_is_ask() {
        let mut w = WorkspaceDoc::new();
        assert_eq!(w.on_rename(), OnRename::Ask);
        for on in [OnRename::Always, OnRename::Never, OnRename::Ask] {
            w.set_on_rename(on);
            assert_eq!(w.on_rename(), on);
        }
        w.set_on_rename(OnRename::Always);
        let settings = w.doc.get_map("settings");
        settings.insert("rename_links", "later").unwrap();
        assert_eq!(w.on_rename(), OnRename::Ask);
    }
}
