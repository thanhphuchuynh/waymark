//! Lock keys (wrapped copies live in the workspace) and the unlocked session.
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto::{Key, LOCK_AAD, LockWrap, keyed_hash, new_key, new_recovery_key, open, seal};
use crate::images::{references, store_media};
use crate::vault::{index_note, locked_aad};
use crate::{Error, NoteMeta, PendingKind, Result, Vault, WorkspaceDoc};

/// Locked notes lock again after this long without use.
pub const LOCK_IDLE_MS: i64 = 300_000;

const MIN_PASSWORD_CHARS: usize = 8;

/// One entry of the workspace's `lock_keys`.
#[derive(Clone, Serialize, Deserialize)]
pub struct LockKeyRecord {
    pub wrap: LockWrap,
    pub hint: Option<String>,
    pub created: i64,
}

#[derive(Debug, Serialize)]
pub struct LockStatus {
    pub set_up: bool,
    pub unlocked: bool,
    /// Oldest first.
    pub keys: Vec<LockKeyInfo>,
}

#[derive(Debug, Serialize)]
pub struct LockKeyInfo {
    pub key_id: String,
    pub hint: Option<String>,
    pub unlocked: bool,
    pub notes: u32,
}

fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(Error::Invalid(
            "Use a lock password of at least 8 characters".into(),
        ));
    }
    Ok(())
}

fn wrong_password() -> Error {
    Error::Invalid("Wrong lock password".into())
}

impl Vault {
    pub fn lock_status(&self) -> LockStatus {
        let locked: Vec<String> = self
            .workspace
            .locked_ids()
            .iter()
            .filter_map(|id| self.workspace.locked_key_id(id))
            .collect();
        let keys: Vec<LockKeyInfo> = self
            .workspace
            .lock_keys()
            .into_iter()
            .map(|(key_id, record)| LockKeyInfo {
                unlocked: self.unlocked.contains_key(&key_id),
                notes: locked.iter().filter(|k| **k == key_id).count() as u32,
                key_id,
                hint: record.hint,
            })
            .collect();
        LockStatus {
            set_up: !keys.is_empty(),
            unlocked: self.is_unlocked(),
            keys,
        }
    }

    /// Makes the vault's lock key and leaves it unlocked. Without `recovery`, returns a new
    /// recovery key to show once.
    pub fn set_up_lock(
        &mut self,
        password: &str,
        hint: Option<&str>,
        recovery: Option<&str>,
    ) -> Result<Option<String>> {
        if self.workspace.has_lock_keys() {
            return Err(Error::Invalid("a lock password is already set".into()));
        }
        check_password(password)?;
        let new = recovery.is_none().then(new_recovery_key);
        let recovery = recovery.or(new.as_deref()).expect("given or just made");
        let key = new_key();
        let wrap = LockWrap::new(&key, password, recovery)?;
        let id: String = new_key().0[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let hint = hint.map(str::trim).filter(|h| !h.is_empty());
        let record = LockKeyRecord {
            wrap,
            hint: hint.map(str::to_string),
            created: self.clock().0,
        };
        self.change_workspace(|w| w.put_lock_key(&id, &record))?;
        self.hold(id, key);
        Ok(new)
    }

    /// Unlocks every key that `open` can open; `error` if it opens none.
    fn unlock_each(&mut self, open: impl Fn(&LockWrap) -> Result<Key>, error: Error) -> Result<()> {
        let mut opened = false;
        for (id, record) in self.workspace.lock_keys() {
            if let Ok(key) = open(&record.wrap) {
                self.hold(id, key);
                opened = true;
            }
        }
        if opened { Ok(()) } else { Err(error) }
    }

    pub fn unlock(&mut self, password: &str) -> Result<()> {
        self.unlock_each(|w| w.open_password(password), wrong_password())
    }

    pub fn unlock_recovery(&mut self, recovery: &str) -> Result<()> {
        let error = Error::Invalid("Wrong recovery key".into());
        self.unlock_each(|w| w.open_recovery(recovery), error)
    }

    /// Unlocks one key from its bytes (the Touch ID / Face ID copy).
    pub fn unlock_with_key(&mut self, key_id: &str, mut key: [u8; 32]) -> Result<()> {
        let held = Key(key); // zeroed on drop, whether it fits or not
        key.zeroize();
        let fits = self
            .workspace
            .lock_keys()
            .iter()
            .any(|(id, r)| id == key_id && r.wrap.opens_with(&held));
        if !fits {
            return Err(Error::Invalid("that is not this lock's key".into()));
        }
        self.hold(key_id.to_string(), held);
        Ok(())
    }

    /// An unlocked key's bytes, for the Touch ID / Face ID copy.
    pub fn lock_key_bytes(&self, key_id: &str) -> Option<[u8; 32]> {
        self.key_for(key_id).map(|k| k.0)
    }

    pub(crate) fn key_for(&self, key_id: &str) -> Option<&Key> {
        self.unlocked.get(key_id)
    }

    /// `old` picks the key (or keys); the key itself, and so any Touch ID copy, stays the same.
    pub fn change_lock_password(&mut self, old: &str, new: &str) -> Result<()> {
        check_password(new)?;
        let mut changed = vec![];
        for (id, mut record) in self.workspace.lock_keys() {
            if let Ok(key) = record.wrap.open_password(old) {
                record.wrap.rewrap_password(&key, new)?;
                record.hint = None; // it described the old password
                changed.push((id, record));
            }
        }
        if changed.is_empty() {
            return Err(wrong_password());
        }
        self.change_workspace(|w| {
            for (id, record) in &changed {
                w.put_lock_key(id, record);
            }
        })
    }

    /// Moves every note locked with `gone` under `keep` and removes `gone`, so one password
    /// opens them all. Returns how many notes were sealed again. Both keys must be unlocked,
    /// and `keep` must be the older: two devices merging opposite ways would otherwise leave
    /// no key at all. A note that can't be sealed again stops it, with both keys still there.
    pub fn merge_lock_keys(&mut self, keep: &str, gone: &str) -> Result<u32> {
        let ids: Vec<String> = (self.workspace.lock_keys().into_iter())
            .map(|(id, _)| id)
            .collect();
        let at = |key_id: &str| {
            ids.iter()
                .position(|id| id == key_id)
                .ok_or_else(|| Error::Invalid("no such lock password".into()))
        };
        if at(keep)? >= at(gone)? {
            return Err(Error::Invalid("keep the older lock password".into()));
        }
        let (Some(new), Some(old)) = (self.key_for(keep), self.key_for(gone)) else {
            return Err(Error::NoteLocked("Unlock both lock passwords first".into()));
        };
        let new = Key(new.0);
        // First, so that `keep` alone opens whatever an interrupted merge leaves, and whatever
        // is sealed with `gone` from here on (other devices, edits still on their way).
        let sealed = seal(&new, LOCK_AAD, &old.0);
        self.change_workspace(|w| w.retire_lock_key(gone, sealed))?;
        let mut resealed = 0;
        for id in self.workspace.locked_ids() {
            let under = self.workspace.locked_key_id(&id);
            // Under `keep` by its record but not by its file: a merge cut short.
            let cut_short = under.as_deref() == Some(keep)
                && (self.store.read_locked(&id)?)
                    .is_some_and(|b| open(&new, &locked_aad(&id), &b).is_err());
            if under.as_deref() != Some(gone) && !cut_short {
                continue;
            }
            // Read (and sealed pending entries merged) before anything changes. The lock
            // generation stays: it is the same lock, only its key differs.
            if self.doc(&id)?.meta().id != id {
                return Err(Error::Invalid(
                    "a locked note hasn't fully arrived yet".into(),
                ));
            }
            self.change_workspace(|w| w.set_locked_key_id(&id, keep))?;
            let was_dirty = self.dirty.contains(&id);
            if let Err(e) = self.save(&id) {
                if was_dirty {
                    self.dirty.insert(id.clone());
                }
                self.change_workspace(|w| w.set_locked_key_id(&id, gone))?;
                return Err(e);
            }
            resealed += 1;
        }
        self.change_workspace(|w| w.remove_lock_key(gone))?;
        // Other devices get the newly sealed copies from a snapshot.
        if let Some(mut state) = self.store.read_sync_state()? {
            state.snapshot_due = true;
            self.store.write_sync_state(&state)?;
        }
        Ok(resealed)
    }

    /// Holds every merged-away key that a held key opens (and those that one opens in turn).
    pub(crate) fn hold_retired(&mut self) {
        let mut retired = self.workspace.retired_lock_keys();
        loop {
            let found = retired.iter().enumerate().find_map(|(i, (_, sealed))| {
                let bytes =
                    (self.unlocked.values()).find_map(|k| open(k, LOCK_AAD, sealed).ok())?;
                Some((i, Key(bytes.try_into().ok()?)))
            });
            let Some((i, key)) = found else {
                return;
            };
            let (id, _) = retired.swap_remove(i);
            self.unlocked.insert(id, key);
        }
    }

    /// Applies `change` to a copy of the workspace, which replaces the real one only once it is
    /// saved: a failed save changes nothing.
    fn change_workspace(&mut self, change: impl FnOnce(&mut WorkspaceDoc)) -> Result<()> {
        let mut next = WorkspaceDoc::from_snapshot(&self.workspace.snapshot())?;
        change(&mut next);
        self.store.write_workspace(&next.snapshot())?;
        self.workspace = next;
        Ok(())
    }

    pub fn is_unlocked(&self) -> bool {
        !self.unlocked.is_empty()
    }

    /// A locked note was used: the idle time starts again.
    pub fn touch_unlocked(&mut self) {
        self.last_locked_use = self.clock().0;
    }

    /// Saves unsaved typing, then drops (and so zeroes) every lock key and every open locked
    /// note. The keys go even if saving fails: the error is returned, unsaved plain notes wait
    /// for the next flush, and a locked note's typing is kept sealed (see `keep_sealed`).
    pub fn lock_now(&mut self) -> Result<()> {
        let saved = self.flush();
        if saved.is_err() {
            self.keep_sealed();
        }
        let (ws, dirty) = (&self.workspace, &self.dirty);
        // ponytail: a dirty one stays open only when it had no key to be sealed with.
        self.notes
            .retain(|id, _| !ws.is_locked(id) || dirty.contains(id));
        self.unlocked.clear();
        saved
    }

    /// Unsaved locked notes, while their keys are still held: saved again, or else sealed into
    /// `pending/` (merged at the next unlock), or else held sealed in memory for `flush` to retry.
    fn keep_sealed(&mut self) {
        let unsaved: Vec<String> = self
            .dirty
            .iter()
            .filter(|id| self.workspace.is_locked(id))
            .cloned()
            .collect();
        for id in unsaved {
            if self.save(&id).is_ok() {
                continue;
            }
            let (Some(key), Some(doc)) = (
                self.workspace
                    .locked_key_id(&id)
                    .and_then(|k| self.key_for(&k)),
                self.notes.get(&id),
            ) else {
                // No key to seal it with: stays dirty, and its document stays open.
                self.dirty.insert(id);
                continue;
            };
            let sealed = seal(key, &locked_aad(&id), &doc.snapshot());
            let lock_gen = self.workspace.locked_gen(&id);
            if self
                .store
                .add_pending_gen(&id, PendingKind::Sealed, &sealed, lock_gen.as_deref())
                .is_err()
            {
                self.held_sealed.insert(id.clone(), sealed);
            }
            self.dirty.remove(&id);
        }
    }

    /// Locks the note with the oldest unlocked key: its text goes into a sealed file, its
    /// metadata into a record in the workspace, and its index row keeps the title only.
    pub fn lock_note(&mut self, id: &str) -> Result<NoteMeta> {
        if let Some(meta) = self.locked_meta(id) {
            return Ok(meta);
        }
        let key_id = self
            .workspace
            .lock_keys()
            .into_iter()
            .map(|(k, _)| k)
            .find(|k| self.unlocked.contains_key(k))
            .ok_or_else(|| Error::NoteLocked("Unlock locked notes first".into()))?;
        if self.dirty.contains(id) {
            self.save(id)?;
        }
        let doc = self.doc(id)?;
        let fields = doc.fields();
        let snapshot = doc.snapshot();
        let body = doc.body();
        let key = self.key_for(&key_id).expect("found unlocked");
        let media = self.seal_referenced(key, &body)?;
        self.mark_plain_media(id, key, &body)?;
        // Sealed copy, then record, then the plain file goes: a crash in between leaves the note
        // plain (a stray sealed file), or locked with a plain file that the next open deletes.
        self.store
            .write_locked(id, &seal(key, &locked_aad(id), &snapshot))?;
        // Before the record: harmless if the lock then fails, and never missed if it succeeds.
        self.forget_exported(id, true)?;
        let recorded = self.change_workspace(|w| {
            let record = w.new_locked(id, &key_id);
            fields.copy_into(&record);
            w.set_locked_media(id, &media);
            w.doc().commit();
        });
        if let Err(e) = recorded {
            let _ = self.store.delete_locked(id);
            return Err(e);
        }
        // Locked now. What's left is redone at the next open if it fails here: the plain file
        // goes, and a row still holding text is rewritten and scrubbed.
        let _ = self.store.delete_note(id);
        let _ = self.index.mark_unsent(id); // the sealed copy goes out next round
        // The plain files go once this note's row no longer names them.
        let _ = self.index_locked(id).and_then(|_| {
            self.index.scrub_if_due()?;
            self.drop_marked_media()
        });
        Ok(self.locked_meta(id).expect("just locked"))
    }

    /// Makes a locked note plain again, with the record's metadata. Needs its key.
    pub fn remove_lock(&mut self, id: &str) -> Result<NoteMeta> {
        let Some(record) = self.workspace.locked_fields(id) else {
            return self.meta_of(id);
        };
        let doc = self.doc(id)?;
        record.copy_into(&doc.fields());
        doc.doc().commit();
        let snapshot = doc.snapshot();
        let body = doc.body();
        // Plain files, then record, then the sealed files go: a crash in between leaves the note
        // locked (the next open deletes the plain files), or plain with a stray sealed file.
        self.mark_plain_media(id, self.locked_key(id)?, &body)?;
        let done = self.restore_media(id, &body).and_then(|restored| {
            self.store.write_note(id, &snapshot)?;
            if let Err(e) = self.change_workspace(|w| w.remove_locked(id)) {
                let _ = self.store.delete_note(id);
                return Err(e);
            }
            Ok(restored)
        });
        let restored = match done {
            Ok(r) => r,
            Err(e) => {
                let _ = self.drop_marked_media(); // else at the next open
                return Err(e);
            }
        };
        self.dirty.remove(id);
        self.held_sealed.remove(id);
        self.store.delete_locked(id)?;
        // The sealed ones `doc` merged (a held key opens them). Plain ones (late edits) need
        // the vault key, and any other sealed one another key: a later sync round merges them.
        self.store.remove_pending_where(id, |kind, bytes| {
            kind == PendingKind::Sealed && self.open_held(id, bytes).is_some()
        })?;
        let listed = self.listed_media(); // by the other locked notes now
        for blob in restored.iter().filter(|b| !listed.contains(*b)) {
            let _ = std::fs::remove_file(self.locked_media_path(blob)); // else collected later
        }
        // Sent again in full, so a device without the key can rebuild it.
        self.forget_exported(id, false)?;
        self.index.mark_unsent(id)?;
        let doc = &self.notes[id];
        index_note(&self.index, doc)?;
        let meta = doc.meta();
        let _ = self.drop_marked_media(); // the note is plain: this only clears its mark
        Ok(meta)
    }

    /// Writes back to `images/` what the locked note's body references. Returns the blob ids of
    /// those now there.
    fn restore_media(&self, id: &str, body: &str) -> Result<Vec<String>> {
        let key = self.locked_key(id)?;
        let mut restored = vec![];
        for hash in references(body) {
            // One that isn't on this device is left as it is.
            if let Ok((bytes, _)) = self.media(hash) {
                store_media(&self.images_dir(), &bytes)?;
                restored.push(keyed_hash(key, hash.as_bytes()));
            }
        }
        Ok(restored)
    }

    /// Drops what sync last sent of the plain note; `snapshot` asks for a snapshot next round.
    fn forget_exported(&self, id: &str, snapshot: bool) -> Result<()> {
        let Some(mut state) = self.store.read_sync_state()? else {
            return Ok(());
        };
        state.exported.remove(&format!("note:{id}"));
        state.snapshot_due |= snapshot;
        self.store.write_sync_state(&state)
    }

    /// Locks if no locked note was used for `LOCK_IDLE_MS` before `now`. True if it locked.
    pub fn lock_if_idle(&mut self, now: i64) -> Result<bool> {
        if !self.is_unlocked() || now - self.last_locked_use < LOCK_IDLE_MS {
            return Ok(false);
        }
        self.lock_now()?;
        Ok(true)
    }

    fn hold(&mut self, key_id: String, key: Key) {
        self.unlocked.insert(key_id, key);
        self.hold_retired();
        // Sealed edits waiting here show at once, not at the next sync round. Not fatal: that
        // round tries again.
        let _ = self.fold_pending(None);
        // Links moved into plain notes while the key was away.
        for body in self.index.bodies().unwrap_or_default() {
            for hash in references(&body) {
                let _ = self.unseal_for_plain(hash);
            }
        }
        self.touch_unlocked();
    }
}

#[cfg(test)]
mod tests {
    use crate::{TextChange, Vault};

    /// A locked note whose key isn't held (its record names another key) keeps its typing.
    #[test]
    fn keep_sealed_without_a_key_drops_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_up_lock("open sesame", None, None).unwrap();
        let id = v.create_note(None).unwrap().id;
        v.lock_note(&id).unwrap();
        let typed = TextChange {
            from: 0,
            to: 0,
            insert: "kept".into(),
        };
        v.apply_edit(&id, &[typed]).unwrap();
        let real = v.workspace.locked_key_id(&id).unwrap();
        let record = |v: &Vault, key: &str| {
            let f = v.workspace.locked_fields(&id).unwrap();
            f.meta.insert("key_id", key).unwrap();
            v.workspace.doc().commit();
        };
        record(&v, "ffffffffffffffff");
        assert!(v.lock_now().is_err());
        assert!(v.has_unsaved());
        assert_eq!(v.notes[&id].body(), "kept");
        record(&v, &real);
        v.unlock("open sesame").unwrap();
        v.flush().unwrap();
        assert_eq!(v.note(&id).unwrap().1, "kept");
    }

    #[test]
    fn a_new_lock_starts_without_the_old_records_done_keys() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_up_lock("open sesame", None, None).unwrap();
        let id = v.create_note(None).unwrap().id;
        v.lock_note(&id).unwrap();
        let f = v.workspace.locked_fields(&id).unwrap();
        f.done.insert("stale", true).unwrap();
        v.workspace.doc().commit();
        v.remove_lock(&id).unwrap();
        let doc = v.doc(&id).unwrap();
        doc.fields().done.delete("stale").unwrap();
        doc.doc().commit();
        v.save(&id).unwrap();
        v.lock_note(&id).unwrap();
        let f = v.workspace.locked_fields(&id).unwrap();
        assert!(f.done.get("stale").is_none());
    }

    /// Typing that can't be saved (no key) doesn't stop the other notes from saving.
    #[test]
    fn a_keyless_locked_note_does_not_block_saving_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_up_lock("open sesame", None, None).unwrap();
        let id = v.create_note(None).unwrap().id;
        v.lock_note(&id).unwrap();
        let typed = || TextChange {
            from: 0,
            to: 0,
            insert: "kept".into(),
        };
        v.apply_edit(&id, &[typed()]).unwrap();
        let f = v.workspace.locked_fields(&id).unwrap();
        f.meta.insert("key_id", "ffffffffffffffff").unwrap();
        v.workspace.doc().commit();
        let plain: Vec<String> = (0..8).map(|_| v.create_note(None).unwrap().id).collect();
        for p in &plain {
            v.apply_edit(p, &[typed()]).unwrap();
        }
        assert!(v.flush().is_err());
        for p in &plain {
            assert!(!v.dirty.contains(p), "plain note saved");
        }
        assert!(v.dirty.contains(&id), "the locked one waits");
    }
}
