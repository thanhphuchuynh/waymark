use loro::{ExportMode, LoroDoc, LoroValue};

use crate::{Error, MetaPatch, NoteMeta, Result, Status, TextChange};

/// One note = one Loro document: `title` and `body` texts, a `meta` map and a `tags` list.
pub struct NoteDoc {
    doc: LoroDoc,
}

fn loro_err(e: impl std::fmt::Display) -> Error {
    Error::Loro(e.to_string())
}

impl NoteDoc {
    pub fn new(id: &str, notebook_id: Option<&str>, now: i64) -> NoteDoc {
        let n = NoteDoc { doc: LoroDoc::new() };
        let meta = n.doc.get_map("meta");
        meta.insert("id", id).unwrap();
        meta.insert("notebook_id", opt_str(notebook_id)).unwrap();
        meta.insert("status", LoroValue::Null).unwrap();
        meta.insert("pinned", false).unwrap();
        meta.insert("trashed", false).unwrap();
        meta.insert("created_at", now).unwrap();
        meta.insert("updated_at", now).unwrap();
        n.doc.commit();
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
        self.doc.export(ExportMode::Snapshot).expect("snapshot export")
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
            status: field(&m, "status").and_then(as_str).and_then(|s| Status::parse(&s)),
            pinned: matches!(field(&m, "pinned"), Some(LoroValue::Bool(true))),
            trashed: matches!(field(&m, "trashed"), Some(LoroValue::Bool(true))),
            created_at: field(&m, "created_at").and_then(as_i64).unwrap_or(0),
            updated_at: field(&m, "updated_at").and_then(as_i64).unwrap_or(0),
        }
    }

    pub fn set_title(&mut self, title: &str, now: i64) {
        let t = self.doc.get_text("title");
        t.update(title, Default::default()).expect("title update");
        self.touch(now);
    }

    pub fn apply_changes(&mut self, changes: &[TextChange], now: i64) -> Result<()> {
        let text = self.doc.get_text("body");
        let units: Vec<u16> = text.to_string().encode_utf16().collect();
        let on_boundary = |i: usize| i == units.len() || !(0xDC00..=0xDFFF).contains(&units[i]);
        let mut prev_end = 0;
        for c in changes {
            if c.from > c.to || c.to > units.len() || c.from < prev_end {
                return Err(Error::Invalid(format!("bad change range {}..{}", c.from, c.to)));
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
            let v = st.map(|s| LoroValue::from(s.as_str())).unwrap_or(LoroValue::Null);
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

    pub fn set_trashed(&mut self, trashed: bool, now: i64) {
        self.doc.get_map("meta").insert("trashed", trashed).unwrap();
        self.touch(now);
    }

    fn touch(&mut self, now: i64) {
        self.doc.get_map("meta").insert("updated_at", now).unwrap();
        self.doc.commit();
    }
}

fn opt_str(s: Option<&str>) -> LoroValue {
    s.map(LoroValue::from).unwrap_or(LoroValue::Null)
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
