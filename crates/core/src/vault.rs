use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use loro::VersionVector;

use crate::{
    AgentEdit, Backlink, Error, Index, MENTIONS_MAX, MediaText, MetaPatch, MissingMedia, NewNote,
    NoteDoc, NoteFilter, NoteMeta, NoteSummary, Notebook, Reminder, ReminderState, Repeat, Result,
    Snooze, Store, TagDef, TextChange, WorkspaceDoc, check_local,
    crypto::{Key, keyed_hash, open, seal},
    due_bucket,
    images::{MediaKind, references, sweep_unfinished, typed_references},
    links, new_id,
    note::{Author, MetaFields},
    now_ms, parse_query, reminder_view,
    sync::{Stored, landed},
};

const TAG_COLORS: [&str; 5] = ["#E07A5F", "#7AA7FF", "#5FC4A6", "#F2A93B", "#B79CF2"];

/// The public API of Waymark's data: used by the desktop app and (later) the MCP server.
pub struct Vault {
    pub(crate) store: Store,
    pub(crate) index: Index,
    pub(crate) workspace: WorkspaceDoc,
    pub(crate) notes: HashMap<String, NoteDoc>,
    /// Notes edited in memory but not yet written: typing is applied at once and saved by `flush`.
    pub(crate) dirty: HashSet<String>,
    /// The same for the workspace, after a save that failed.
    pub(crate) workspace_unsaved: bool,
    /// Locked notes' unsaved changes, sealed with their lock key, that couldn't be written when
    /// the vault locked: `flush` moves them to `pending/`, and an unlock merges them back.
    pub(crate) held_sealed: HashMap<String, Vec<u8>>,
    /// The set of imported sources grew: `flush` saves it. Not each note, which would write the
    /// whole workspace every time. A crash before that is made good by `heal_imported_sources`.
    sources_unsaved: bool,
    /// Notes whose file couldn't be read when it was last tried (shown to the user).
    pub(crate) unreadable: Vec<String>,
    /// This device's zone, for reminders made from a due date.
    zone: String,
    /// This computer's name, written beside its text changes. Empty until it is set.
    device: String,
    /// Tests fix the clock here.
    now: Option<i64>,
    /// Lock keys opened this session, by `key_id`: in memory only, zeroed when dropped.
    pub(crate) unlocked: HashMap<String, Key>,
    /// When a locked note was last used (ms), for the idle lock.
    pub(crate) last_locked_use: i64,
    /// The sync vault key, from the app's start or the last round: seals typing that reaches a note
    /// locked elsewhere.
    pub(crate) late_key: Option<Key>,
    /// Notes with a pending change that builds on one not here yet, as they were when that was
    /// last looked at (see `fold_pending`).
    pub(crate) waits: HashMap<String, Waits>,
    /// Snapshots read since the vault was opened: none has to be read twice.
    pub(crate) snapshots_read: HashSet<String>,
    /// What the sync store has of the notes in `unreadable`.
    pub(crate) stored: Stored,
}

/// While none of these change, the pending files needn't be read again.
#[derive(PartialEq)]
pub(crate) struct Waits {
    /// It says which locks were removed.
    pub(crate) workspace: VersionVector,
    pub(crate) note: VersionVector,
    pub(crate) files: Vec<(crate::PendingKind, std::path::PathBuf)>,
}

fn open_index(store: &Store) -> Result<Index> {
    let path = store.index_path();
    match Index::open(&path) {
        Ok(ix) => Ok(ix),
        Err(_) => {
            // The index is only a cache: throw away an unreadable one.
            let _ = std::fs::remove_file(&path);
            Index::open(&path)
        }
    }
}

fn template_has_none() -> Error {
    Error::Invalid("A template can't have a reminder or a due date".into())
}

/// The workspace as it was last saved.
pub(crate) fn read_workspace(store: &Store) -> Result<WorkspaceDoc> {
    let workspace = match store.read_workspace()? {
        Some(b) => WorkspaceDoc::from_snapshot(&b)?,
        None => WorkspaceDoc::new(),
    };
    if let Some(waiting) = store.read_workspace_waiting()? {
        let _ = workspace.doc().import(&waiting); // damaged: no reason not to open
    }
    Ok(workspace)
}

/// A plain note's document; an error if its file is damaged, or another note's.
pub(crate) fn plain_doc(id: &str, bytes: &[u8]) -> Result<NoteDoc> {
    let doc = NoteDoc::from_snapshot(bytes)?;
    match doc.meta().id == id {
        true => Ok(doc),
        false => Err(Error::Invalid("the file holds another note".into())),
    }
}

/// `source`'s line around `hit`.
fn backlink(source: NoteMeta, body: &str, hit: Range<usize>) -> Backlink {
    let (before, hit, after) = links::excerpt(body, hit);
    Backlink {
        id: source.id,
        title: source.title,
        notebook_id: source.notebook_id,
        updated_at: source.updated_at,
        before,
        hit,
        after,
    }
}

/// What seals a locked note's snapshot and its pending entries.
pub(crate) fn locked_aad(id: &str) -> Vec<u8> {
    format!("waymark locked note {id}").into_bytes()
}

/// What seals a pending plain entry (with the vault key).
pub(crate) fn pending_aad(id: &str) -> Vec<u8> {
    format!("waymark pending {id}").into_bytes()
}

fn flatten<'a>(books: &'a [Notebook], out: &mut Vec<&'a Notebook>) {
    for b in books {
        out.push(b);
        flatten(&b.children, out);
    }
}

impl Vault {
    pub fn open(root: &Path) -> Result<Vault> {
        let store = Store::open(root)?;
        let workspace = read_workspace(&store)?;
        let index = open_index(&store)?;
        let mut v = Vault {
            store,
            index,
            workspace,
            notes: HashMap::new(),
            dirty: HashSet::new(),
            workspace_unsaved: false,
            unreadable: vec![],
            zone: jiff::tz::TimeZone::system()
                .iana_name()
                .unwrap_or("UTC")
                .to_string(),
            device: String::new(),
            now: None,
            unlocked: HashMap::new(),
            last_locked_use: 0,
            late_key: None,
            waits: HashMap::new(),
            snapshots_read: HashSet::new(),
            stored: Stored::default(),
            held_sealed: HashMap::new(),
            sources_unsaved: false,
        };
        v.keep_restored(); // before anything asks what was deleted
        let locked: HashSet<String> = v.workspace.locked_ids().into_iter().collect();
        let mut ids = v.store.note_ids()?;
        for id in &locked {
            // Finishes a lock cut short after the sealed copy and the record were saved. What
            // can't be removed or read now (another program holds it) is tried at the next open.
            if v.store.has_plain(id) && matches!(v.store.read_locked(id), Ok(Some(_))) {
                let _ = v.store.delete_note(id);
            }
        }
        ids.retain(|id| !locked.contains(id));
        for id in &ids {
            // Finishes a Remove Lock cut short after the record was removed (here or elsewhere).
            let _ = v.sealed_to_pending(id);
        }
        if v.index.is_empty()? && !(ids.is_empty() && locked.is_empty()) {
            v.rebuild_index(&ids)?;
        } else {
            v.reconcile_index(&ids)?;
        }
        v.purge_deleted(); // cut short, or not possible the last time; the next round says so
        let _ = v.index.scrub_if_due(); // an earlier lock's scrub that didn't finish
        let _ = v.drop_marked_media(); // and its plain media
        sweep_unfinished(&v.images_dir());
        Ok(v)
    }

    /// Takes notes that live off the list of those deleted for good. v0.1.0 listed them before it
    /// removed them: when that failed, one could be restored and written in. In a vault that has
    /// synced, one can't be told from a note deleted on another device, and stays listed.
    fn keep_restored(&mut self) {
        if self.has_sync_history().unwrap_or(true) {
            return;
        }
        let ids = self.workspace.purged().into_iter();
        let live: Vec<String> = ids.filter(|id| !self.gone_or_trashed(id)).collect();
        live.iter().for_each(|id| self.workspace.unpurge(id));
        if !live.is_empty() {
            let _ = self.save_workspace(); // else with the next change, or the first round
        }
    }

    /// By the note itself. False for one that can't be read: nobody can tell.
    fn gone_or_trashed(&self, id: &str) -> bool {
        if let Some(record) = self.workspace.locked_fields(id) {
            return record.meta(id).trashed;
        }
        let note = self.store.read_note(id);
        match note.and_then(|b| NoteDoc::from_snapshot(&b)) {
            Ok(doc) => doc.meta().trashed,
            Err(e) => matches!(e, Error::NotFound(_)),
        }
    }

    fn rebuild_index(&mut self, ids: &[String]) -> Result<()> {
        self.index.clear()?;
        // First: each one scans the search table, which is still nearly empty.
        self.index_locked_notes()?;
        self.index_files(ids.iter())
    }

    /// Writes the rows of plain notes from their files. Marks unsent what sync neither sent nor
    /// received, as the mark is gone with the row: `open_index` replaces an unreadable file, and
    /// a power cut can take its last writes.
    fn index_files<'a>(&mut self, ids: impl Iterator<Item = &'a String>) -> Result<()> {
        let mut ids = ids.peekable();
        if ids.peek().is_none() {
            return Ok(()); // the usual open: no need to read the sync state
        }
        // An unreadable one fails the sync round, not the open.
        let state = self.store.read_sync_state().ok().flatten();
        let state = state.unwrap_or_default();
        for id in ids {
            // A note that can't be read is skipped, not fatal: the rest stay usable.
            if let Ok(doc) = self.read_doc(id) {
                if state.lacks(id, &doc) {
                    self.index.mark_unsent(id)?;
                }
                self.index_note(&doc)?;
            }
        }
        Ok(())
    }

    /// One deleted for good counts as in the Trash while its files can't be removed here. Only
    /// this says so, and all metadata read here goes through it: the rows' (`index_note`,
    /// `index_locked`) and a single note's (`meta_of`).
    fn shown(&self, meta: NoteMeta) -> NoteMeta {
        NoteMeta {
            trashed: meta.trashed || self.workspace.is_purged(&meta.id),
            ..meta
        }
    }

    /// Writes the note's index row, with the text of the images and recordings its body still
    /// references. Returns its metadata.
    // ponytail: parses the note's media JSON on every keystroke; cache per note if long transcripts lag typing.
    pub(crate) fn index_note(&self, doc: &NoteDoc) -> Result<NoteMeta> {
        let meta = self.shown(doc.meta());
        let body = doc.body();
        let (mut image_text, mut transcript) = (vec![], vec![]);
        let mut hashes = references(&body).peekable();
        if hashes.peek().is_some() {
            let mut texts: HashMap<_, _> = doc.media_texts().into_iter().collect();
            // `remove`: a file referenced twice is indexed once.
            for t in hashes.filter_map(|h| texts.remove(h)) {
                match t {
                    MediaText::Image { lines } => {
                        image_text.extend(lines.into_iter().map(|l| l.text))
                    }
                    MediaText::Transcript { text, .. } => transcript.push(text),
                }
            }
        }
        self.index.upsert(
            &meta,
            &body,
            &image_text.join("\n"),
            &transcript.join("\n"),
            doc.reminder_state().as_ref(),
            None,
        )?;
        Ok(meta)
    }

    /// Rewrites every locked note's row from its record. A row that still held a note's text
    /// (locked elsewhere, or a lock cut short) is scrubbed out of the index file too.
    pub(crate) fn index_locked_notes(&self) -> Result<()> {
        for id in self.workspace.locked_ids() {
            self.index_locked(&id)?;
        }
        // Not fatal: the mark stays, and the next call or open tries again.
        let _ = self.index.scrub_if_due();
        Ok(())
    }

    /// A locked note's row: its record's metadata and no text.
    pub(crate) fn index_locked(&self, id: &str) -> Result<()> {
        let (Some(f), Some(meta)) = (self.workspace.locked_fields(id), self.locked_meta(id)) else {
            return Ok(());
        };
        if self.index.row_locked(id)? != Some(true) {
            // What is replaced held the note's text, a search row without a note row included.
            self.index.mark_scrub()?;
            // The note row goes with its search row: left behind by a kill here, it would name
            // a number another note can take.
            self.index.remove(id)?;
            self.index.remove_search_rows(id)?;
        }
        let reminder = f.reminder_state();
        self.index
            .upsert(&meta, "", "", "", reminder.as_ref(), Some("Locked"))
    }

    /// A locked note's metadata, from its record.
    pub(crate) fn locked_meta(&self, id: &str) -> Option<NoteMeta> {
        let f = self.workspace.locked_fields(id)?;
        Some(self.shown(NoteMeta {
            locked: true,
            template: false, // a lock wins over the flag
            ..f.meta(id)
        }))
    }

    /// The note's metadata; for a locked note its record's, which needs no key.
    pub(crate) fn meta_of(&mut self, id: &str) -> Result<NoteMeta> {
        match self.locked_meta(id) {
            Some(m) => Ok(m),
            None => {
                let meta = self.doc(id)?.meta();
                Ok(self.shown(meta))
            }
        }
    }

    /// Nothing is written in a note deleted for good: the next round that can remove its files
    /// would take the words.
    pub(crate) fn refuse_deleted(&mut self, id: &str) -> Result<()> {
        if !self.workspace.is_purged(id) {
            return Ok(());
        }
        self.notes.remove(id); // with what was just written in it
        self.dirty.remove(id);
        Err(Error::Invalid(
            "This note was deleted for good on all devices".into(),
        ))
    }

    /// Where the note's metadata is edited: its record when locked, else the note.
    pub(crate) fn fields(&mut self, id: &str) -> Result<MetaFields> {
        match self.workspace.locked_fields(id) {
            Some(f) => Ok(f),
            None => Ok(self.doc(id)?.fields()),
        }
    }

    /// Commits and saves what was changed through `fields`.
    fn save_fields(&mut self, id: &str) -> Result<NoteMeta> {
        if self.workspace.is_locked(id) {
            self.workspace.doc().commit();
            self.save_workspace()?;
            self.index_locked(id)?;
            return Ok(self.locked_meta(id).expect("locked"));
        }
        self.doc(id)?.doc().commit();
        self.save(id)
    }

    /// Notes whose file couldn't be read when it was last tried: as the vault was opened, or used
    /// since. A sync round puts right those it can.
    pub fn unreadable(&self) -> &[String] {
        &self.unreadable
    }

    /// Repairs what a crash between a file write and its index update can leave behind.
    fn reconcile_index(&mut self, ids: &[String]) -> Result<()> {
        let (indexed, dirty) = self.index.ids()?;
        if !dirty.is_empty() {
            self.index.mark_older_rows()?;
        }
        let locked = self.workspace.locked_ids();
        let on_disk: std::collections::HashSet<&String> = ids.iter().chain(&locked).collect();
        // A locked note deleted for good has no record any more, but may still have files.
        let left = |id: &str| self.workspace.is_purged(id) && self.store.has_note_files(id);
        for id in indexed
            .iter()
            .filter(|id| !on_disk.contains(id) && !left(id))
        {
            self.index.remove(id)?;
        }
        let indexed: std::collections::HashSet<String> = indexed.into_iter().collect();
        self.index_files(
            ids.iter()
                .filter(|id| !indexed.contains(*id) || dirty.contains(id)),
        )?;
        // Always: cheap, and a row left from before the note was locked may hold its text.
        self.index_locked_notes()
    }

    /// Opens a locked note's sealed bytes with whichever held key they were sealed with (after
    /// a merge of lock keys that need not be the record's).
    pub(crate) fn open_held(&self, id: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        (self.unlocked.values()).find_map(|k| open(k, &locked_aad(id), sealed).ok())
    }

    fn open_locked(&self, id: &str, sealed: &[u8]) -> Result<Vec<u8>> {
        self.open_held(id, sealed)
            .ok_or_else(|| Error::Invalid("the locked note can't be opened".into()))
    }

    /// Merges the note's sealed pending entries into `doc`; returns the files merged. Not among
    /// them: one that builds on a change that isn't here yet, which no snapshot of `doc` holds.
    fn merge_sealed_pending(&self, id: &str, doc: &NoteDoc) -> Result<Vec<std::path::PathBuf>> {
        let mut merged = vec![];
        for (kind, path, bytes) in self.store.pending(id)? {
            // One that won't open (key not held, damaged) waits.
            if kind == crate::PendingKind::Sealed
                && let Some(plain) = self.open_held(id, &bytes)
                && doc.doc().import(&plain).is_ok()
            {
                merged.push((path, plain));
            }
        }
        merged.retain(|(_, plain)| landed(doc.doc(), plain));
        Ok(merged.into_iter().map(|(path, _)| path).collect())
    }

    /// A locked note's document with its sealed pending entries merged. Needs its key.
    pub(crate) fn read_locked_doc(&self, id: &str) -> Result<NoteDoc> {
        self.locked_key(id)?;
        let snapshot = match self.store.read_locked(id)? {
            Some(sealed) => self.open_locked(id, &sealed)?,
            // Locked elsewhere and not sealed here yet: the plain file is the full copy, and the
            // next save seals it.
            None => match self.store.read_note(id) {
                Ok(plain) => plain,
                // Received while no key was held: only pending entries so far.
                Err(Error::NotFound(_)) if !self.store.pending(id)?.is_empty() => {
                    let doc = NoteDoc::empty();
                    self.merge_sealed_pending(id, &doc)?;
                    if doc.doc().oplog_vv().is_empty() {
                        return Err(Error::NotFound(format!("note {id}"))); // they all wait
                    }
                    return Ok(doc);
                }
                Err(e) => return Err(e),
            },
        };
        let doc = NoteDoc::from_snapshot(&snapshot)?;
        self.merge_sealed_pending(id, &doc)?;
        Ok(doc)
    }

    /// The key a locked note is sealed with, if it is held.
    pub(crate) fn locked_key(&self, id: &str) -> Result<&Key> {
        self.workspace
            .locked_key_id(id)
            .and_then(|k| self.key_for(&k))
            .ok_or_else(|| Error::NoteLocked("the note is locked".into()))
    }

    pub fn set_device_name(&mut self, name: &str) {
        self.device = name.to_string();
    }

    pub(crate) fn author(&self, agent: Option<&str>) -> Author {
        Author {
            device: self.device.clone(),
            agent: agent.map(str::to_string),
            message: None,
        }
    }

    /// Reads the note from its file. One that is there but damaged is remembered in `unreadable`
    /// until it isn't.
    fn read_doc(&mut self, id: &str) -> Result<NoteDoc> {
        let locked = self.workspace.is_locked(id);
        let read = match locked {
            true => self.read_locked_doc(id),
            false => self.store.read_note(id).and_then(|b| plain_doc(id, &b)),
        };
        let why = match read {
            Err(Error::NoteLocked(_)) => return read, // nobody can tell now
            Ok(_) | Err(Error::NotFound(_)) => {
                self.unreadable.retain(|u| u != id);
                return read;
            }
            // It can be sealed with a key that isn't held, until all of a merge has arrived.
            Err(Error::Invalid(_)) if locked && !self.holds_every_key() => return read,
            // Not known to be damaged: it may be readable again later.
            Err(Error::Io(e)) => Error::Io(std::io::Error::new(
                e.kind(),
                format!("This note's file can't be read: {e}"),
            )),
            Err(_) => Error::Invalid(
                "This note's file on this computer is damaged. Sync puts it right if another \
                 device has the whole note."
                    .into(),
            ),
        };
        self.set_unreadable(id);
        Err(why)
    }

    /// Not one deleted for good whose file is stuck: `repair` would bring it back.
    pub(crate) fn set_unreadable(&mut self, id: &str) {
        if !self.workspace.is_purged(id) && !self.unreadable.iter().any(|u| u == id) {
            self.unreadable.push(id.into());
        }
    }

    /// Whether the note is here but can't be read: nothing can be merged into it, and it must
    /// not start anew.
    pub(crate) fn unread(&mut self, id: &str) -> bool {
        !matches!(
            self.doc(id),
            Ok(_) | Err(Error::NotFound(_) | Error::NoteLocked(_))
        )
    }

    /// Whether the note can be read, if it is here at all. Not kept in memory, as `doc` does.
    pub(crate) fn file_reads(&mut self, id: &str) -> bool {
        self.notes.contains_key(id)
            || matches!(
                self.read_doc(id),
                Ok(_) | Err(Error::NotFound(_) | Error::NoteLocked(_))
            )
    }

    /// The note, for the user: see `doc_as`.
    pub(crate) fn doc(&mut self, id: &str) -> Result<&mut NoteDoc> {
        self.doc_as(id, None)
    }

    /// The note, its next text changes made by `agent` (None: the user). Set on every call, so
    /// an agent's name never stays on a cached note.
    pub(crate) fn doc_as(&mut self, id: &str, agent: Option<&str>) -> Result<&mut NoteDoc> {
        let author = self.author(agent);
        if self.workspace.is_locked(id) {
            if !self.notes.contains_key(id) {
                let doc = self.read_doc(id)?;
                // Typing that couldn't be saved when the vault locked.
                if let Some(held) = self.held_sealed.get(id) {
                    let plain = self.open_locked(id, held)?;
                    doc.doc()
                        .import(&plain)
                        .map_err(|e| Error::Loro(e.to_string()))?;
                    self.dirty.insert(id.to_string());
                }
                self.notes.insert(id.to_string(), doc);
            } else {
                self.locked_key(id)?;
            }
            self.touch_unlocked();
            return Ok(self.notes.get_mut(id).expect("just inserted").by(author));
        }
        if !self.notes.contains_key(id) {
            let doc = self.read_doc(id)?;
            self.notes.insert(id.to_string(), doc);
        }
        Ok(self.notes.get_mut(id).expect("just inserted").by(author))
    }

    /// Writes the note's snapshot and refreshes its index row.
    // ponytail: full snapshot per edit; switch to append-only updates + periodic compaction if large notes make saves slow.
    pub(crate) fn save(&mut self, id: &str) -> Result<NoteMeta> {
        self.refuse_deleted(id)?;
        let typed = self.dirty.remove(id);
        let saved = self.save_now(id, typed);
        if saved.is_err() && self.notes.contains_key(id) {
            // What changed isn't on disk: the next flush tries again, and says so if it can't. No
            // round sends it before that. Gone here after a restart, it would hold up all that
            // other devices build on it.
            self.dirty.insert(id.to_string());
        }
        saved
    }

    /// `save` for what the person didn't change: a failure leaves nothing for the next flush.
    pub(crate) fn save_again(&mut self, id: &str) -> Result<()> {
        let unsaved = self.dirty.contains(id);
        let saved = self.save(id);
        if saved.is_err() && !unsaved {
            self.dirty.remove(id);
        }
        saved.map(drop)
    }

    fn save_now(&mut self, id: &str, typed: bool) -> Result<NoteMeta> {
        let locked = self.workspace.is_locked(id);
        // Before the file, so the app dying in between can't lose it. (A power cut can: the index
        // isn't synced to disk at every write.) `updated_at` doesn't tell sync what to send: an
        // import keeps a note's own date, and a clock can be set back.
        // A locked note is also saved for a new key or another device's text, with nothing to
        // send: what changes one here without `touch` marks it itself.
        if typed || !locked {
            self.index.mark_unsent(id)?;
        }
        if locked {
            return self.save_locked(id);
        }
        let doc = self
            .notes
            .get(id)
            .ok_or_else(|| Error::NotFound(format!("note {id}")))?;
        self.index.mark_dirty(id)?;
        self.store.write_note(id, &doc.snapshot())?;
        let meta = self.index_note(doc)?;
        // A link moved out of a locked note gets its plain copy while the key is held.
        for hash in references(&doc.body()) {
            let _ = self.unseal_for_plain(hash); // else `media` tries again
        }
        // Saved, and its row is right: a mark left behind only has it read again at the next open.
        let _ = self.index.clear_dirty(id);
        Ok(meta)
    }

    /// Seals the snapshot with the note's key; the record (its metadata) goes with the workspace.
    fn save_locked(&mut self, id: &str) -> Result<NoteMeta> {
        let key = self.locked_key(id)?;
        let doc = self
            .notes
            .get(id)
            .ok_or_else(|| Error::NotFound(format!("note {id}")))?;
        let merged = self.merge_sealed_pending(id, doc)?;
        let mut media = self.seal_referenced(key, &doc.body())?;
        self.keep_unarrived(key, id, &doc.body(), &mut media);
        self.store
            .write_locked(id, &seal(key, &locked_aad(id), &doc.snapshot()))?;
        // A plain copy it was opened from. One that can't go is named by each sync round, which
        // tries again.
        let _ = self.store.delete_note(id);
        self.workspace.set_locked_media(id, &media);
        self.save_workspace()?;
        for path in merged {
            let _ = std::fs::remove_file(path); // in the sealed file now; a leftover merges again
        }
        self.held_sealed.remove(id);
        self.index_locked(id)?;
        // A plain copy that turned up after the lock.
        let body = self.notes[id].body();
        if references(&body).any(|h| self.has_plain_media(h)) {
            // Not fatal to the save, which is done: a mark left behind is acted on at open.
            let _ = self
                .mark_plain_media(id, self.locked_key(id)?, &body)
                .and_then(|_| self.drop_marked_media());
        }
        Ok(self.locked_meta(id).expect("locked"))
    }

    /// While a referenced file isn't here to seal (`media` lists its blob under `key` all the
    /// same), what the record listed before stays listed: it may be that file under a
    /// merged-away key, still on its way.
    fn keep_unarrived(&self, key: &Key, id: &str, body: &str, media: &mut Vec<String>) {
        let here = |blob: &String| self.locked_media_path(blob).exists();
        if media.iter().all(here) {
            return;
        }
        // Not those replaced just now.
        let replaced: Vec<String> = references(body)
            .filter(|hash| here(&keyed_hash(key, hash.as_bytes())))
            .flat_map(|hash| (self.unlocked.values()).map(move |k| keyed_hash(k, hash.as_bytes())))
            .collect();
        for old in self.workspace.locked_media(id) {
            if !replaced.contains(&old) && !media.contains(&old) {
                media.push(old);
            }
        }
    }

    /// Writes every note edited since the last flush, and the set of imported sources if it
    /// grew. Called at exit; on a timer see `flush_on_timer`.
    /// An error while any typing is still only in memory.
    pub fn flush(&mut self) -> Result<()> {
        // Sealed typing held since the vault locked: written as pending, which needs no key.
        let held: Vec<String> = self.held_sealed.keys().cloned().collect();
        let mut held_error = None;
        for id in held {
            // Still failing: kept, and tried again next time. The other notes are saved anyway.
            let pending = self.held_sealed[&id].as_slice();
            let lock_gen = self.workspace.locked_gen(&id);
            match self.store.add_pending_gen(
                &id,
                crate::PendingKind::Sealed,
                pending,
                lock_gen.as_deref(),
            ) {
                Ok(_) => drop(self.held_sealed.remove(&id)),
                Err(e) => held_error = Some(e),
            }
        }
        // Every note gets its try: one that can't be saved (no key, bad file) blocks no other.
        let ids: Vec<String> = self.dirty.iter().cloned().collect();
        let mut first = Ok(());
        for id in ids {
            if let Err(e) = self.save(&id) {
                self.dirty.insert(id);
                first = first.and(Err(e));
            }
        }
        if self.workspace_unsaved || self.sources_unsaved {
            let saved = self.save_workspace();
            first = first.and(saved.and_then(|()| self.index_locked_notes()));
        }
        // Unless the note's own save above got it to disk.
        if let Some(e) = held_error.filter(|_| !self.held_sealed.is_empty()) {
            first = first.and(Err(e));
        }
        first
    }

    /// `flush`, but the imported sources wait until the workspace was last written 5 s ago: an
    /// import adds some every time. Shorter than the export mirror waits for things to settle,
    /// so it still waits for the end of the import.
    pub fn flush_on_timer(&mut self) -> Result<()> {
        let since = self.clock().0 - self.workspace_saved();
        let wait = self.sources_unsaved && (0..5_000).contains(&since);
        self.sources_unsaved &= !wait;
        let saved = self.flush();
        self.sources_unsaved |= wait;
        saved
    }

    /// When any note last changed (ms), for scheduling sync after a pause in editing.
    pub fn last_update(&self) -> Result<i64> {
        self.index.last_update()
    }

    /// When the workspace was last saved here (ms): locks, Personal and notebook changes.
    pub fn workspace_saved(&self) -> i64 {
        self.store.workspace_written()
    }

    pub fn has_unsaved(&self) -> bool {
        !self.dirty.is_empty()
            || !self.held_sealed.is_empty()
            || self.workspace_unsaved
            || self.sources_unsaved
    }

    /// The notes that link to this one with `[[its title]]`, newest first. Needs no lock key:
    /// a locked note's own links aren't indexed, and its title is in its record.
    pub fn backlinks(&mut self, id: &str) -> Result<Vec<Backlink>> {
        let meta = self.meta_of(id)?;
        let target = links::key(&meta.title);
        if meta.trashed || meta.template || target.is_empty() {
            return Ok(vec![]);
        }
        let found = self.index.linking_to(&target, id)?;
        Ok(found
            .into_iter()
            .filter_map(|(source, body)| {
                let link = links::link_to(&body, &target)?;
                let mut found = backlink(source, &body, link);
                found.hit = found.hit[2..found.hit.len() - 2].to_string();
                Some(found)
            })
            .collect())
    }

    /// The title other notes can mention this one by; `None` when trashed, a template or
    /// unmentionable.
    fn mention_title(&mut self, id: &str) -> Result<Option<String>> {
        let meta = self.meta_of(id)?;
        let title = meta.title.trim();
        let live = !meta.trashed && !meta.template;
        Ok((live && links::mentionable(title)).then(|| title.to_string()))
    }

    /// The notes that say this one's title without linking to it, newest first. A locked
    /// note's text isn't indexed, so it is never one.
    pub fn unlinked_mentions(&mut self, id: &str) -> Result<Vec<Backlink>> {
        let Some(title) = self.mention_title(id)? else {
            return Ok(vec![]);
        };
        let target = links::key(&title);
        let mut out = vec![];
        self.index.mentioning(&title, |source, body| {
            // An older build's row may still hold the text of a note locked since.
            if source.id != id
                && !self.workspace.is_locked(&source.id)
                && links::link_to(&body, &target).is_none()
                && let Some(hit) = links::mention(&body, &title)
            {
                out.push(backlink(source, &body, hit));
            }
            out.len() < MENTIONS_MAX
        })?;
        Ok(out)
    }

    /// Makes `src`'s first mention of `target`'s title a link, keeping its spelling. `false`
    /// when there is no plain mention, or `src` is locked, trashed, a template or the target itself.
    pub fn link_mention(&mut self, src: &str, target: &str) -> Result<bool> {
        let Some(title) = self.mention_title(target)? else {
            return Ok(false);
        };
        // Locked is refused even while unlocked: links in a locked note aren't indexed.
        if src == target || self.workspace.is_locked(src) {
            return Ok(false);
        }
        let (meta, body) = self.note(src)?;
        let live = !meta.trashed && !meta.template;
        let Some(hit) = links::mention(&body, &title).filter(|_| live) else {
            return Ok(false);
        };
        let from = body[..hit.start].encode_utf16().count();
        let to = from + body[hit].encode_utf16().count();
        let insert = |at, text: &str| TextChange {
            from: at,
            to: at,
            insert: text.into(),
        };
        self.apply_edit(src, &[insert(from, "[["), insert(to, "]]")])?;
        Ok(true)
    }

    /// Records an in-memory edit: the index is updated now (marked dirty), the file at the next flush.
    pub(crate) fn touch(&mut self, id: &str) -> Result<NoteMeta> {
        self.refuse_deleted(id)?;
        self.dirty.insert(id.to_string());
        self.doc(id)?;
        if let Some(f) = self.workspace.locked_fields(id) {
            f.touch(self.clock().0);
            self.workspace.doc().commit();
            self.index_locked(id)?;
            return Ok(self.locked_meta(id).expect("locked"));
        }
        self.index.mark_dirty(id)?;
        self.index_note(&self.notes[id])
    }

    /// What can't be written waits for the next `flush`: see `save`.
    pub(crate) fn save_workspace(&mut self) -> Result<()> {
        self.workspace_unsaved = true;
        self.store.write_workspace(&self.workspace.snapshot())?;
        (self.workspace_unsaved, self.sources_unsaved) = (false, false);
        Ok(())
    }

    fn check_notebook(&self, id: Option<&str>) -> Result<()> {
        match id {
            Some(nb) if !self.workspace.exists(nb) => {
                Err(Error::Invalid(format!("unknown notebook {nb}")))
            }
            _ => Ok(()),
        }
    }

    pub fn create_note(&mut self, notebook_id: Option<&str>) -> Result<NoteMeta> {
        self.check_notebook(notebook_id)?;
        let id = new_id();
        self.notes
            .insert(id.clone(), NoteDoc::new(&id, notebook_id, self.clock().0));
        self.save_new(&id)
    }

    /// A save cut short leaves no half-made note.
    fn save_new(&mut self, id: &str) -> Result<NoteMeta> {
        self.save(id).inspect_err(|_| {
            let _ = self.purge_local(id);
        })
    }

    /// Creates a note with all its content in one save, and records its `source` as imported (on
    /// disk with the next `flush`).
    pub fn create_complete_note(&mut self, n: &NewNote) -> Result<NoteMeta> {
        self.create_complete_note_as(n, None)
    }

    /// `create_complete_note` by `agent` (None: the user).
    pub(crate) fn create_complete_note_as(
        &mut self,
        n: &NewNote,
        agent: Option<&str>,
    ) -> Result<NoteMeta> {
        self.check_notebook(n.notebook_id.as_deref())?;
        let (tags, new_tag) = self.clean_tags(&n.tags);
        if new_tag {
            // Before the note: on a full disk its row can't be taken back either.
            self.save_workspace()?;
        }
        let n = NewNote { tags, ..n.clone() };
        let id = new_id();
        let doc = NoteDoc::complete(&id, &n, self.clock().0, self.author(agent));
        self.notes.insert(id.clone(), doc);
        let meta = self.save_new(&id)?;
        if let Some(source) = &n.source {
            self.workspace.mark_imported(source);
            self.sources_unsaved = true;
            self.notes.remove(&id); // an import would fill the memory with notes nobody opened
        }
        Ok(meta)
    }

    /// Adds the source of every note here to the imported ones. A note holds its own, so those
    /// that a crash kept out of the saved set aren't imported a second time. And v0.1.0's ids get
    /// the form they are looked for in.
    pub fn heal_imported_sources(&mut self) -> Result<()> {
        let known = self.workspace.imported_sources();
        for source in self.index.sources()?.iter().chain(&known) {
            self.sources_unsaved |= self.workspace.mark_imported(source);
        }
        Ok(())
    }

    pub fn imported_sources(&self) -> BTreeSet<String> {
        self.workspace.imported_sources()
    }

    /// A folder and an Obsidian vault of one name are the same: v0.1.0 knew only folders, and
    /// `.obsidian` may come or go.
    pub fn was_imported(&self, source: &str) -> bool {
        let other = match source.split_once(':') {
            Some(("folder", path)) => Some(format!("obsidian:{path}")),
            Some(("obsidian", path)) => Some(format!("folder:{path}")),
            _ => None,
        };
        let was = |source: &str| self.workspace.was_imported(source);
        was(source) || other.is_some_and(|o| was(&o))
    }

    pub fn note(&mut self, id: &str) -> Result<(NoteMeta, String)> {
        let body = self.doc(id)?.body();
        Ok((self.meta_of(id)?, body))
    }

    pub fn apply_edit(&mut self, id: &str, changes: &[TextChange]) -> Result<NoteMeta> {
        self.apply_edit_as(id, changes, None)
    }

    /// `apply_edit` by `agent` (None: the user).
    pub(crate) fn apply_edit_as(
        &mut self,
        id: &str,
        changes: &[TextChange],
        agent: Option<&str>,
    ) -> Result<NoteMeta> {
        let now = self.clock().0;
        self.doc_as(id, agent)?.apply_changes(changes, now)?;
        self.touch(id)
    }

    /// Like `apply_edit`, with offsets relative to the text at `base` (see `NoteDoc::apply_changes_at`).
    /// Typing for a note locked elsewhere, with no key held here, is kept until an unlock: it
    /// succeeds, and the note stays in `locked_away`.
    pub fn apply_edit_at(
        &mut self,
        id: &str,
        changes: &[TextChange],
        base: Option<&str>,
    ) -> Result<(NoteMeta, String)> {
        if self.workspace.is_locked(id)
            && self.locked_key(id).is_err()
            && let Some(version) = self.hold_late_edit(id, changes, base)?
        {
            return Ok((self.locked_meta(id).expect("locked"), version));
        }
        let now = self.clock().0;
        let doc = self.doc(id)?;
        let version = doc.apply_changes_at(changes, base, now)?;
        Ok((self.touch(id)?, version))
    }

    /// Stores recognised text or a transcript for `hash`; nothing happens if it's already there.
    pub fn set_media_text(&mut self, id: &str, hash: &str, t: &MediaText) -> Result<()> {
        let doc = self.doc(id)?;
        if doc.media_text(hash).as_ref() == Some(t) {
            return Ok(());
        }
        doc.set_media_text(hash, t);
        self.index.mark_unsent(id)?; // `save` doesn't, for a locked note
        self.save(id)?;
        Ok(())
    }

    pub fn media_text(&mut self, id: &str, hash: &str) -> Result<Option<MediaText>> {
        Ok(self.doc(id)?.media_text(hash))
    }

    /// Images and recordings in notes outside Trash that have no text yet.
    // ponytail: loads and scans every note; keep a pending list in the index if large vaults feel it.
    pub fn missing_media_text(&mut self) -> Result<Vec<MissingMedia>> {
        let mut missing = vec![];
        let sealed_somewhere = !self.listed_media().is_empty();
        for s in self.listed(&NoteFilter::default(), None)? {
            let note_id = s.meta.id;
            // Read through, not cached: the vault's notes would stay in memory. An unreadable
            // note is skipped, as at open; so is a locked one while its key isn't held.
            let loaded;
            let doc = match self.notes.get(&note_id) {
                Some(doc) => doc,
                None => match if s.meta.locked {
                    self.read_locked_doc(&note_id)
                } else {
                    self.store
                        .read_note(&note_id)
                        .and_then(|b| NoteDoc::from_snapshot(&b))
                } {
                    Ok(doc) => {
                        loaded = doc;
                        &loaded
                    }
                    Err(_) => continue,
                },
            };
            let body = doc.body();
            let mut seen = HashSet::new();
            for (kind, hash) in typed_references(&body) {
                // A transcriber writes a temporary file: never for a locked recording.
                if s.meta.locked && kind == MediaKind::Audio {
                    continue;
                }
                // A plain note's text comes only from a plain file: one that isn't here may be
                // a locked note's, whose key isn't held.
                if !s.meta.locked && sealed_somewhere {
                    let _ = self.unseal_for_plain(hash);
                    if !self.has_plain_media(hash) {
                        continue;
                    }
                }
                if seen.insert(hash) && doc.media_text(hash).is_none() {
                    missing.push(MissingMedia {
                        note_id: note_id.clone(),
                        hash: hash.to_string(),
                        kind,
                    });
                }
            }
        }
        Ok(missing)
    }

    /// Agent changes the user hasn't reviewed yet, oldest first.
    pub fn agent_edits(&mut self, id: &str) -> Result<Vec<AgentEdit>> {
        Ok(self.doc(id)?.agent_edits())
    }

    /// Keep: accepts every unreviewed agent change to the note.
    pub fn keep_agent_edits(&mut self, id: &str) -> Result<NoteMeta> {
        self.doc(id)?.review_agent_edits();
        self.index.mark_unsent(id)?; // `save` doesn't, for a locked note
        self.save(id)
    }

    pub fn note_with_version(&mut self, id: &str) -> Result<(String, String)> {
        let doc = self.doc(id)?;
        Ok((doc.body(), doc.version()))
    }

    pub fn set_title(&mut self, id: &str, title: &str) -> Result<NoteMeta> {
        self.fields(id)?.set_title(title, now_ms());
        if self.workspace.is_locked(id) {
            return self.save_fields(id);
        }
        // Typed: saved at the next flush, like the body.
        self.doc(id)?.doc().commit();
        self.touch(id)
    }

    /// Trimmed, lowercased, deduplicated; unseen tags get a color. True = the workspace
    /// changed and needs saving.
    fn clean_tags(&mut self, tags: &[String]) -> (Vec<String>, bool) {
        let mut clean: Vec<String> = vec![];
        for t in tags {
            let t = t.trim().to_lowercase();
            if !t.is_empty() && !clean.contains(&t) {
                clean.push(t);
            }
        }
        let mut new_tag = false;
        for t in &clean {
            if !self.workspace.has_tag(t) {
                let color = TAG_COLORS[self.workspace.tags().len() % TAG_COLORS.len()];
                self.workspace.set_tag_color(t, color);
                new_tag = true;
            }
        }
        (clean, new_tag)
    }

    pub fn update_meta(&mut self, id: &str, patch: &MetaPatch) -> Result<NoteMeta> {
        if let Some(nb) = &patch.notebook_id {
            self.check_notebook(nb.as_deref())?;
        }
        let mut patch = patch.clone();
        if let Some(tags) = &patch.tags {
            let (clean, new_tag) = self.clean_tags(tags);
            if new_tag {
                self.save_workspace()?;
            }
            patch.tags = Some(clean);
        }
        self.fields(id)?.patch_meta(&patch, now_ms());
        self.save_fields(id)
    }

    pub fn set_time_zone(&mut self, zone: &str) -> Result<()> {
        jiff::tz::TimeZone::get(zone)
            .map_err(|_| Error::Invalid(format!("unknown time zone `{zone}`")))?;
        self.zone = zone.to_string();
        Ok(())
    }

    #[doc(hidden)]
    pub fn set_now_for_tests(&mut self, now: Option<i64>) {
        self.now = now;
    }

    /// The time (ms) and this device's zone.
    pub(crate) fn clock(&self) -> (i64, String) {
        (self.now.unwrap_or_else(now_ms), self.zone.clone())
    }

    /// A note that may get a reminder or a due date: not one in Trash, nor a template.
    fn untrashed_fields(&mut self, id: &str) -> Result<MetaFields> {
        let f = self.fields(id)?;
        let meta = self.meta_of(id)?; // a locked record is never a template
        if meta.trashed {
            return Err(Error::Invalid("the note is in Trash".into()));
        }
        if meta.template {
            return Err(template_has_none());
        }
        Ok(f)
    }

    /// Makes the note a template, or stops using it as one. `updated_at` stays.
    pub fn set_template(&mut self, id: &str, on: bool) -> Result<NoteMeta> {
        let meta = self.meta_of(id)?;
        if on && meta.locked {
            return Err(Error::Invalid("A locked note can't be a template".into()));
        }
        if meta.trashed {
            return Err(Error::Invalid("the note is in Trash".into()));
        }
        if meta.template == on {
            return Ok(meta);
        }
        self.fields(id)?.set_template(on);
        let meta = self.save_fields(id)?;
        // The export mirror watches the workspace's time: the note's file then leaves it.
        self.save_workspace()?;
        Ok(meta)
    }

    /// Sets the note's one reminder, replacing any.
    pub fn set_reminder(
        &mut self,
        id: &str,
        at: &str,
        zone: &str,
        repeat: Repeat,
        message: Option<&str>,
    ) -> Result<NoteMeta> {
        let zone = check_local(at, zone)?;
        let message = message.map(str::trim).filter(|m| !m.is_empty());
        if message.is_some_and(|m| m.chars().count() > 200) {
            return Err(Error::Invalid(
                "a reminder message is at most 200 characters".into(),
            ));
        }
        let r = Reminder {
            r#gen: new_id(),
            at: at.into(),
            zone,
            repeat,
            message: message.map(String::from),
            from_due: false,
        };
        let (now, here) = self.clock();
        // A repeating one starts clean: the newest past occurrence counts as Done, so an
        // edit isn't overdue at once (and, with it, every older one isn't missed).
        let past = (repeat != Repeat::None)
            .then(|| {
                let s = ReminderState {
                    reminder: r.clone(),
                    done: vec![],
                    snooze: None,
                };
                reminder_view(&s, now, &here)?.due_key
            })
            .flatten();
        let f = self.untrashed_fields(id)?;
        f.set_reminder(Some(&r), now);
        if let Some(key) = past {
            f.add_reminder_done(&key);
        }
        self.save_fields(id)
    }

    pub fn clear_reminder(&mut self, id: &str) -> Result<NoteMeta> {
        let now = self.clock().0;
        // A template's stored reminder waits: refused, as setting one is.
        if self.meta_of(id)?.template {
            return Err(template_has_none());
        }
        let f = self.fields(id)?;
        if f.meta(id).reminder.is_none() {
            return self.meta_of(id);
        }
        f.set_reminder(None, now);
        self.save_fields(id)
    }

    /// Marks an occurrence Done; a key from before the reminder's last edit does nothing.
    pub fn mark_reminder_done(&mut self, id: &str, key: &str) -> Result<NoteMeta> {
        let f = self.fields(id)?;
        let applies = f.reminder_state().is_some_and(|s| {
            key.split_once('/')
                .is_some_and(|(r#gen, _)| r#gen == s.reminder.r#gen)
                && !s.done.iter().any(|k| k == key)
        });
        if !applies {
            return self.meta_of(id);
        }
        f.add_reminder_done(key);
        self.save_fields(id)
    }

    /// Moves the due occurrence, or else the next one, to `until` (earlier or later).
    pub fn snooze_reminder(&mut self, id: &str, until: i64) -> Result<NoteMeta> {
        let (now, zone) = self.clock();
        let f = self.fields(id)?;
        let target = f.reminder_state().and_then(|s| {
            let view = reminder_view(&s, now, &zone)?;
            Some((s.reminder.r#gen, view.due_key.or(view.next_key)?))
        });
        let Some((r#gen, key)) = target else {
            return self.meta_of(id);
        };
        f.set_reminder_snooze(Some(&Snooze { r#gen, until, key }));
        self.save_fields(id)
    }

    /// The next occurrences of live notes' reminders as (note id, ms, key), soonest first:
    /// at most `per_note` for each note and `limit` in all.
    pub fn upcoming_reminders(
        &self,
        limit: usize,
        per_note: usize,
    ) -> Result<Vec<(String, i64, String)>> {
        let (now, here) = self.clock();
        self.index.upcoming(now, &here, limit, per_note)
    }

    /// Sets or clears the due date. `remind`: `Some(true)` reminds at 09:00 that day,
    /// `Some(false)` drops that reminder, `None` moves it along. A hand-set reminder is only
    /// replaced by `Some(true)`.
    pub fn set_due(
        &mut self,
        id: &str,
        due: Option<&str>,
        remind: Option<bool>,
    ) -> Result<NoteMeta> {
        let (now, zone) = self.clock();
        if let Some(d) = due.filter(|d| due_bucket(d, now, &zone).is_none()) {
            return Err(Error::Invalid(format!("`{d}` is not a YYYY-MM-DD date")));
        }
        let f = self.untrashed_fields(id)?;
        let meta = f.meta(id);
        let made = meta.reminder.filter(|r| r.from_due);
        let at = due.map(|d| format!("{d}T09:00"));
        // `Some(None)` removes the reminder, `None` leaves it.
        let change = match (at, remind) {
            (Some(at), Some(true)) => Some(Some(Reminder {
                r#gen: new_id(),
                at,
                zone,
                repeat: Repeat::None,
                message: None,
                from_due: true,
            })),
            (Some(_), Some(false)) | (None, _) => made.map(|_| None),
            // An unchanged day keeps the gen, so Done still counts.
            (Some(at), None) => made.filter(|r| r.at != at).map(|r| {
                Some(Reminder {
                    r#gen: new_id(),
                    at,
                    ..r
                })
            }),
        };
        if let Some(r) = change {
            f.set_reminder(r.as_ref(), now);
        }
        f.set_due(due, now);
        self.save_fields(id)
    }

    /// A note's reminder doesn't go to Trash with it.
    pub fn trash_note(&mut self, id: &str) -> Result<NoteMeta> {
        let now = self.clock().0;
        let meta = self.meta_of(id)?;
        let private = self.is_private(&meta);
        let f = self.fields(id)?;
        if private {
            f.set_personal_trash(true);
        }
        f.set_reminder(None, now);
        f.set_reminder_snooze(None);
        f.set_trashed(true, now);
        self.save_fields(id)
    }

    /// Restores from Trash; a note whose notebook is gone comes back with no notebook, or in
    /// the Personal notebook if it was Personal. One deleted for good stays.
    pub fn restore_note(&mut self, id: &str) -> Result<NoteMeta> {
        self.refuse_deleted(id)?;
        let meta = self.meta_of(id)?;
        let orphan = matches!(&meta.notebook_id, Some(nb) if !self.workspace.exists(nb));
        let home = match orphan && meta.personal_trash {
            true => Some(self.personal_home()?),
            false => None,
        };
        let now = now_ms();
        let f = self.fields(id)?;
        if orphan {
            f.patch_meta(
                &MetaPatch {
                    notebook_id: Some(home),
                    ..Default::default()
                },
                now,
            );
        }
        f.set_personal_trash(false);
        f.set_trashed(false, now);
        self.save_fields(id)
    }

    pub fn empty_trash(&mut self) -> Result<usize> {
        let trash = self.listed(
            &NoteFilter {
                trashed: true,
                ..Default::default()
            },
            None,
        )?;
        // All or nothing: without its record, a locked note's unsaved typing would be saved plain.
        self.change_workspace(|w| {
            for s in &trash {
                w.purge(&s.meta.id);
                if let Some(source) = &s.meta.source {
                    w.mark_imported(source); // no note is left to say so
                }
                w.remove_locked(&s.meta.id, None);
            }
            w.drop_put_back();
        })?;
        // These, and what is left of those deleted before.
        match self.purge_deleted() {
            None => Ok(trash.len()),
            Some(why) => Err(Error::Invalid(why)),
        }
    }

    /// Removes what is here of a note deleted for good. The error is for the person: it names
    /// the note.
    pub(crate) fn purge_for_good(&mut self, id: &str) -> std::result::Result<(), String> {
        // First, for what can't be removed: its row says Trash from now on (see `shown`).
        let _ = self.index.trash(id); // else at the next open
        self.purge_local(id).map_err(|e| {
            let title = self.index.title(id).ok().flatten().unwrap_or_default();
            let title = if title.is_empty() { "Untitled" } else { &title };
            let why = match e {
                Error::Io(e) => e.to_string(),
                e => e.to_string(),
            };
            format!(
                "“{title}” was deleted for good, but can't be removed from this device yet: {why}"
            )
        })
    }

    /// Deletes the note's files, row and record here.
    pub(crate) fn purge_local(&mut self, id: &str) -> Result<()> {
        // Memory first: cut short below, what is left must not be sent or saved again, and a
        // locked note without its record would be saved plain.
        self.notes.remove(id);
        self.dirty.remove(id);
        self.held_sealed.remove(id);
        self.unreadable.retain(|u| u != id);
        if self.workspace.is_locked(id) {
            self.workspace.remove_locked(id, None);
            self.save_workspace()?;
        }
        // Each file gets its try.
        let (plain, sealed) = (self.store.delete_note(id), self.store.delete_locked(id));
        let damaged = self.store.delete_damaged(id);
        (self.store.remove_pending(id).and(sealed).and(plain)).and(damaged)?;
        self.index.remove(id)?;
        self.index.sent(id)?; // not in `Index::remove`: locking uses that, and still has to send
        Ok(())
    }

    fn listed(&self, f: &NoteFilter, book_ids: Option<&[String]>) -> Result<Vec<NoteSummary>> {
        let (now, here) = self.clock();
        self.index.list(f, book_ids, now, &here)
    }

    pub fn list_notes(&self, f: &NoteFilter) -> Result<Vec<NoteSummary>> {
        let books = f
            .notebook_id
            .as_deref()
            .map(|nb| self.workspace.descendants(nb));
        self.listed(f, books.as_deref())
    }

    pub fn search(&self, q: &str) -> Result<Vec<NoteSummary>> {
        let q = parse_query(q);
        let books = q.book.as_ref().map(|name| {
            let tree = self.workspace.notebooks();
            let mut all = vec![];
            flatten(&tree, &mut all);
            all.iter()
                .filter(|b| b.name.to_lowercase() == *name)
                .flat_map(|b| self.workspace.descendants(&b.id))
                .collect::<Vec<_>>()
        });
        let (now, here) = self.clock();
        self.index.search(&q, books.as_deref(), now, &here)
    }

    pub fn notebooks(&self) -> Vec<Notebook> {
        self.workspace.notebooks()
    }

    pub fn create_notebook(&mut self, name: &str, parent: Option<&str>) -> Result<String> {
        let id = self.workspace.create_notebook(name, parent)?;
        self.save_workspace()?;
        Ok(id)
    }

    pub fn rename_notebook(&mut self, id: &str, name: &str) -> Result<()> {
        self.workspace.rename_notebook(id, name)?;
        self.save_workspace()
    }

    pub fn set_notebook_personal(&mut self, id: &str, on: bool) -> Result<()> {
        self.workspace.set_personal(id, on)?;
        self.save_workspace()
    }

    pub fn agents_see_personal(&self) -> bool {
        self.workspace.agents_see_personal()
    }

    pub fn set_agents_see_personal(&mut self, on: bool) -> Result<()> {
        self.workspace.set_agents_see_personal(on);
        self.save_workspace()
    }

    /// The top-level Personal notebook named "Personal", created if missing.
    pub(crate) fn personal_home(&mut self) -> Result<String> {
        let found = self
            .notebooks()
            .into_iter()
            .find(|b| b.personal && b.name.eq_ignore_ascii_case("Personal"));
        if let Some(b) = found {
            return Ok(b.id);
        }
        let id = self.create_notebook("Personal", None)?;
        self.set_notebook_personal(&id, true)?;
        Ok(id)
    }

    /// Trashed while Personal, in a Personal notebook, or one that isn't there (deleted, not synced yet): unknown
    /// counts as Personal. Unfiled notes aren't.
    pub(crate) fn is_private(&self, meta: &NoteMeta) -> bool {
        (meta.trashed && meta.personal_trash) || self.is_private_book(meta.notebook_id.as_deref())
    }

    /// See `is_private`.
    pub(crate) fn is_private_book(&self, id: Option<&str>) -> bool {
        id.is_some_and(|nb| !self.workspace.exists(nb) || self.workspace.is_personal(nb))
    }

    /// Tags that are on notes hidden from agents and on no other, trashed ones included.
    pub(crate) fn hidden_only_tags(&mut self) -> Result<HashSet<String>> {
        let (mut private, mut open) = (HashSet::new(), HashSet::new());
        for trashed in [false, true] {
            let f = NoteFilter {
                trashed,
                ..Default::default()
            };
            for s in self.list_notes(&f)? {
                // A note whose tags are all on others needs no reading.
                let new = s.meta.tags.iter().any(|t| !open.contains(t));
                let side = match new && self.hidden_in_lists(&s.meta) {
                    true => &mut private,
                    false => &mut open,
                };
                side.extend(s.meta.tags);
            }
        }
        Ok(&private - &open)
    }

    pub(crate) fn personal_books(&self) -> HashSet<String> {
        self.workspace.personal_ids()
    }

    pub fn move_notebook(&mut self, id: &str, new_parent: Option<&str>) -> Result<()> {
        self.workspace.move_notebook(id, new_parent)?;
        self.save_workspace()
    }

    /// Deletes the notebook and its sub-notebooks; every note in them moves to Trash.
    pub fn delete_notebook(&mut self, id: &str) -> Result<()> {
        let gone = self.workspace.descendants(id);
        // Notes already in the Trash learn now that they were Personal.
        let trash = NoteFilter {
            trashed: true,
            ..Default::default()
        };
        for s in self.listed(&trash, Some(&gone))? {
            // One deleted for good takes no change, and counts as Personal without its notebook.
            if self.is_private(&s.meta) && !self.workspace.is_purged(&s.meta.id) {
                self.fields(&s.meta.id)?.set_personal_trash(true);
                self.save_fields(&s.meta.id)?;
            }
        }
        let affected = self.listed(&NoteFilter::default(), Some(&gone))?;
        for s in affected {
            self.trash_note(&s.meta.id)?;
        }
        self.workspace.delete_notebook(id)?;
        self.save_workspace()
    }

    /// Sibling notebooks named alike (any case) become one: notes and sub-notebooks move to
    /// the older, the newer is deleted. Run after local notes joined an account. Returns merges.
    pub fn merge_same_name_notebooks(&mut self) -> Result<usize> {
        let mut merged = 0;
        while let Some((keep, gone)) = self.workspace.same_name_pair() {
            let into = MetaPatch {
                notebook_id: Some(Some(keep.clone())),
                ..Default::default()
            };
            for trashed in [false, true] {
                let f = NoteFilter {
                    trashed,
                    ..Default::default()
                };
                for s in self.listed(&f, Some(std::slice::from_ref(&gone)))? {
                    if self.workspace.is_purged(&s.meta.id) {
                        continue; // takes no change
                    }
                    self.update_meta(&s.meta.id, &into)?;
                }
            }
            for kid in self.workspace.children(&gone) {
                self.workspace.move_notebook(&kid, Some(&keep))?;
            }
            self.workspace.delete_notebook(&gone)?;
            self.save_workspace()?;
            merged += 1;
        }
        Ok(merged)
    }

    pub fn tags(&self) -> Vec<TagDef> {
        self.workspace.tags()
    }

    pub fn set_tag_color(&mut self, name: &str, color: &str) -> Result<()> {
        self.workspace
            .set_tag_color(&name.trim().to_lowercase(), color);
        self.save_workspace()
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_media_text_caches_no_notes() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "a".repeat(64);
        {
            let mut v = Vault::open(dir.path()).unwrap();
            let id = v.create_note(None).unwrap().id;
            let insert = format!("![x](wm-img://{hash})");
            v.apply_edit(
                &id,
                &[TextChange {
                    from: 0,
                    to: 0,
                    insert,
                }],
            )
            .unwrap();
        }
        let mut v = Vault::open(dir.path()).unwrap();
        assert!(v.notes.is_empty());
        assert_eq!(v.missing_media_text().unwrap().len(), 1);
        assert!(v.notes.is_empty(), "read through, not kept");
    }

    #[test]
    fn an_imported_note_does_not_stay_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        let imported = NewNote {
            title: "A".into(),
            source: Some("folder:a.md".into()),
            ..Default::default()
        };
        let id = v.create_complete_note(&imported).unwrap().id;
        assert!(v.notes.is_empty());
        assert_eq!(v.note(&id).unwrap().0.title, "A");
    }

    #[test]
    fn a_purge_cut_short_writes_no_locked_note_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_up_lock("open sesame", None, None).unwrap();
        let id = v.create_note(None).unwrap().id;
        v.lock_note(&id).unwrap();
        let typed = TextChange {
            from: 0,
            to: 0,
            insert: "secret".into(),
        };
        v.apply_edit(&id, &[typed]).unwrap(); // not saved yet
        // The workspace can't be saved without the note's record.
        std::fs::create_dir(dir.path().join("workspace.loro.tmp")).unwrap();
        assert!(v.purge_local(&id).is_err());
        assert!(v.flush().is_err(), "the workspace still isn't saved");
        assert!(v.store.read_note(&id).is_err(), "written back, and plain");
    }
}
