//! After a rename: the `[[old title]]` links in other notes get the new title, and Undo.
use std::ops::Range;

use loro::ExportMode;
use serde::{Deserialize, Serialize};

use crate::{
    Error, NoteDoc, NoteFilter, NoteMeta, Result, TextChange, Vault, links,
    note::{Author, loro_err},
};

/// What a rename changed in one note, for `undo_rename_links`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkEdit {
    pub id: String,
    /// What its links say now.
    pub title: String,
    /// The note right after the change.
    pub version: String,
    /// One per changed link, against the text at `version`.
    pub undo: Vec<TextChange>,
}

/// What to do about the links to a note the user renamed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OnRename {
    #[default]
    Ask,
    Always,
    Never,
}

/// What to show once a rename is finished; nothing when both are empty.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Renamed {
    /// How many notes link to the old title: ask the user.
    pub ask: u32,
    /// Changed already, by "Always update".
    pub edits: Vec<LinkEdit>,
}

/// The edit that makes the `[[links]]` in `body` say `title`, and the one that takes it back.
fn retitle(
    body: &str,
    links: impl Iterator<Item = Range<usize>>,
    title: &str,
) -> (Vec<TextChange>, Vec<TextChange>) {
    let units = |s: &str| s.encode_utf16().count();
    let (mut changes, mut undo) = (vec![], vec![]);
    // Up to where the text is read (bytes), and that place in UTF-16 before and after.
    let (mut read, mut old, mut new) = (0, 0, 0);
    for link in links {
        let inner = link.start + 2..link.end - 2;
        let between = units(&body[read..inner.start]);
        read = inner.end;
        let was = &body[inner];
        let (from, now_from) = (old + between, new + between);
        (old, new) = (from + units(was), now_from + units(title));
        changes.push(TextChange {
            from,
            to: old,
            insert: title.into(),
        });
        undo.push(TextChange {
            from: now_from,
            to: new,
            insert: was.into(),
        });
    }
    (changes, undo)
}

/// The text between the titles of the links to `old` or `new`, piece by piece: joined, an
/// emptied link would look like a changed one.
fn between_titles<'a>(body: &'a str, old: &str, new: &str) -> Vec<&'a str> {
    let (mut pieces, mut read) = (vec![], 0);
    for link in links::wiki_links(body) {
        let title = link.start + 2..link.end - 2;
        let key = links::key(&body[title.clone()]);
        if key == old || key == new {
            pieces.push(&body[read..title.start]);
            read = title.end;
        }
    }
    pieces.push(&body[read..]);
    pieces
}

/// Takes `e` back in `doc`, unless one of its links was deleted, moved or changed since: that
/// would leave the old title behind as stray text. Done on a copy, looked at and then merged:
/// a second run could end differently, as chance orders two texts put in at one place.
fn take_back(doc: &NoteDoc, e: &LinkEdit, now: i64) -> Result<()> {
    let gone = || Error::Invalid("a changed link is gone".into());
    let old = links::key(&e.undo.first().ok_or_else(gone)?.insert);
    let new = links::key(&e.title);
    doc.version_text(&e.version)?; // refuses one this note doesn't have
    let mut copy = doc.fork(&doc.version())?;
    copy.apply_changes_at(&e.undo, Some(&e.version), now)?;
    let (body, undone) = (doc.body(), copy.body());
    let count = |body: &str| links::links_to(body, &old).count();
    if count(&undone) != count(&body) + e.undo.len()
        || between_titles(&undone, &old, &new) != between_titles(&body, &old, &new)
    {
        return Err(gone());
    }
    let here = doc.doc().oplog_vv();
    let undo = copy.doc().export(ExportMode::updates(&here));
    doc.doc()
        .import(&undo.map_err(loro_err)?)
        .map_err(loro_err)?;
    Ok(())
}

impl Vault {
    pub fn on_rename(&self) -> OnRename {
        self.workspace.on_rename()
    }

    pub fn set_on_rename(&mut self, on: OnRename) -> Result<()> {
        self.workspace.set_on_rename(on);
        self.save_workspace()
    }

    /// The user finished renaming `id` from `old_title`. `None`: a link can't hold the new
    /// title, so keep `old_title` for the next change.
    pub fn renamed(&mut self, id: &str, old_title: &str) -> Result<Option<Renamed>> {
        if !links::holds(&self.meta_of(id)?.title) {
            return Ok(None);
        }
        let mut done = Renamed::default();
        match self.on_rename() {
            OnRename::Ask => {
                done.ask = self.linking_notes(id, old_title, |_, _| true)?.len() as u32;
            }
            OnRename::Always => done.edits = self.rename_links(id, old_title)?,
            OnRename::Never => {}
        }
        Ok(Some(done))
    }

    /// Makes the notes and templates that link to `old_title` link to the title `id` has now.
    /// Empty when nothing is to change: the links still work, or can't hold the new title.
    pub fn rename_links(&mut self, id: &str, old_title: &str) -> Result<Vec<LinkEdit>> {
        let title = self.meta_of(id)?.title.trim().to_string();
        if !links::holds(&title) {
            return Ok(vec![]);
        }
        let old = links::key(old_title);
        let mut edits = vec![];
        for (note, _) in self.linking_notes(id, old_title, |_, _| true)? {
            // One that can't be read or changed doesn't stop the others.
            let changed = self.edit_links(&note.id, |doc, now| {
                let body = doc.body();
                let (changes, undo) = retitle(&body, links::links_to(&body, &old), &title);
                doc.apply_changes(&changes, now)?;
                Ok((doc.version(), undo))
            });
            if let Ok((version, undo)) = changed {
                edits.push(LinkEdit {
                    id: note.id,
                    title: title.clone(),
                    version,
                    undo,
                });
            }
        }
        Ok(edits)
    }

    /// Puts the links back as they were spelled, and keeps what was typed since. The ids of the
    /// notes it changed: one that was locked, trashed or deleted since, or that lost one of
    /// these links, stays as it is.
    pub fn undo_rename_links(&mut self, edits: &[LinkEdit]) -> Result<Vec<String>> {
        let mut undone = vec![];
        for e in edits {
            // Locked is refused even while unlocked, as in `linking_notes`.
            if self.workspace.is_locked(&e.id) || !self.meta_of(&e.id).is_ok_and(|m| !m.trashed) {
                continue;
            }
            let changed = self.edit_links(&e.id, |doc, now| take_back(doc, e, now));
            if changed.is_ok() {
                undone.push(e.id.clone());
            }
        }
        Ok(undone)
    }

    /// `edit` on the note's text by the user, as a version of its own.
    fn edit_links<T>(
        &mut self,
        id: &str,
        edit: impl FnOnce(&mut NoteDoc, i64) -> Result<T>,
    ) -> Result<T> {
        let now = self.clock().0;
        let author = Author {
            message: Some("links"),
            ..self.author(None)
        };
        let done = edit(self.doc(id)?.by(author), now)?;
        match self.touch(id) {
            // Only the index failed: the text is changed, and the next flush saves it.
            Err(_) if self.dirty.contains(id) => Ok(done),
            touched => touched.map(|_| done),
        }
    }

    /// The notes and templates that hold a link the rename broke, with their text. `seen`:
    /// what the caller may know of, for the notes and for the one that still has the title.
    pub(crate) fn linking_notes(
        &mut self,
        id: &str,
        old_title: &str,
        seen: impl Fn(&Vault, &NoteMeta) -> bool,
    ) -> Result<Vec<(NoteMeta, String)>> {
        let meta = self.meta_of(id)?;
        let old = links::key(old_title);
        if meta.trashed || meta.template || old.is_empty() || old == links::key(&meta.title) {
            return Ok(vec![]);
        }
        // ponytail: reads every summary, as `find_daily`; add a title column if it gets slow
        let mut notes = self.list_notes(&NoteFilter::default())?;
        // First, so that the others make no difference below, not even in time.
        notes.retain(|s| seen(self, &s.meta));
        let has_title = |m: &NoteMeta| m.id != id && !m.template && links::key(&m.title) == old;
        if notes.iter().any(|s| has_title(&s.meta)) {
            return Ok(vec![]); // the links still lead there
        }
        // An older build's row may still hold the text of a note locked since.
        notes.retain(|s| !self.workspace.is_locked(&s.meta.id));
        let known: Vec<&str> = notes.iter().map(|s| s.meta.id.as_str()).collect();
        let mut found = self.index.holding(&old, &known)?;
        found.retain(|(_, body)| links::link_to(body, &old).is_some());
        Ok(found)
    }
}
