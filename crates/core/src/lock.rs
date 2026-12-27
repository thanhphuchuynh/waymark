//! Lock keys (wrapped copies live in the workspace) and the unlocked session.
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use std::collections::HashMap;

use loro::LoroValue;

use crate::crypto::{Key, LOCK_AAD, LockWrap, keyed_hash, new_key, new_recovery_key, open, seal};
use crate::images::{references, store_media};
use crate::last_word::{COPIED, commit_copied, last_words};
use crate::note::{META_KEYS, TEXT_KEYS, as_str, token};
use crate::store::pending_gen;
use crate::sync::landed;
use crate::vault::{locked_aad, pending_aad};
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
        let info = |key_id: String, hint: Option<String>| LockKeyInfo {
            unlocked: self.unlocked.contains_key(&key_id),
            notes: locked.iter().filter(|k| **k == key_id).count() as u32,
            key_id,
            hint,
        };
        let mut keys: Vec<LockKeyInfo> = (self.workspace.lock_keys().into_iter())
            .map(|(key_id, record)| info(key_id, record.hint))
            .collect();
        // A merged-away key stays listed, last, while a note still records it (locked with it
        // on a device that hadn't seen the merge, and not moved over yet).
        for (id, _) in self.workspace.retired_lock_keys() {
            if locked.contains(&id) && !keys.iter().any(|k| k.key_id == id) {
                keys.push(info(id, None));
            }
        }
        LockStatus {
            set_up: !keys.is_empty() || self.workspace.has_lock_keys(),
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

    /// The sync vault key, before the first round: what waits here for a lock key goes in as soon as
    /// that is held, not after somebody removed the lock without it.
    pub fn hold_sync_key(&mut self, key: &Key) {
        self.late_key = Some(Key(key.0));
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
        let ids: Vec<String> = (self.lock_status().keys.into_iter())
            .map(|k| k.key_id)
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
            self.move_note(&id, gone, keep)?;
            resealed += 1;
        }
        self.change_workspace(|w| w.remove_lock_key(gone))?;
        self.want_snapshot()?;
        Ok(resealed)
    }

    /// The next round that works writes a snapshot: other devices get newly sealed copies from
    /// it. A vault that never synced sends it all anyway.
    fn want_snapshot(&self) -> Result<()> {
        if let Some(mut state) = self.store.read_sync_state()? {
            state.snapshot_due = true;
            self.store.write_sync_state(&state)?;
        }
        Ok(())
    }

    /// Seals the note (and its media) again under `to`. A failure leaves it recorded under
    /// `from`.
    fn move_note(&mut self, id: &str, from: &str, to: &str) -> Result<()> {
        // Read (and sealed pending entries merged) before anything changes. The lock
        // generation stays: it is the same lock, only its key differs.
        let here = match self.doc(id) {
            Ok(doc) => doc.meta().id == id,
            Err(Error::NotFound(_)) => false, // all of it waits
            Err(e) => return Err(e),
        };
        if !here {
            return Err(Error::Invalid(
                "a locked note hasn't fully arrived yet".into(),
            ));
        }
        self.change_workspace(|w| w.set_locked_key_id(id, to))?;
        if let Err(e) = self.save_again(id) {
            self.change_workspace(|w| w.set_locked_key_id(id, from))?;
            return Err(e);
        }
        Ok(())
    }

    /// The lock password that took a merged-away key's place, if held keys lead to it.
    fn keeper(&self, key_id: &str) -> Option<String> {
        let live = self.workspace.lock_keys();
        let retired = self.workspace.retired_lock_keys();
        let mut at = key_id.to_string();
        for _ in 0..=retired.len() {
            if live.iter().any(|(id, _)| *id == at) {
                return (at != key_id && self.unlocked.contains_key(&at)).then_some(at);
            }
            let (_, sealed) = retired.iter().find(|(id, _)| *id == at)?;
            let opens = |k: &Key| open(k, LOCK_AAD, sealed).map(Zeroizing::new).is_ok();
            at = self.unlocked.iter().find(|(_, k)| opens(k))?.0.clone();
        }
        None
    }

    /// Seals again, under the kept key, whatever is still under a merged-away one: notes locked
    /// with it elsewhere, their media, images added with it, and waiting entries. Run at unlock
    /// and after a sync round's imports; what fails or hasn't arrived waits for the next one.
    /// True if a note changed.
    pub(crate) fn reseal_retired(&mut self) -> bool {
        if self.workspace.retired_lock_keys().is_empty() {
            return false;
        }
        let used = self.last_locked_use; // this is no use of a locked note
        let mut changed = false;
        for id in self.workspace.locked_ids() {
            let Some(under) = self.workspace.locked_key_id(&id) else {
                continue;
            };
            changed |= match self.keeper(&under) {
                Some(to) => self.move_note(&id, &under, &to).is_ok(),
                None => {
                    self.has_retired_media(&id)
                        && self.doc(&id).is_ok()
                        && self.save_again(&id).is_ok()
                }
            };
        }
        // Not fatal: an entry left as it is still opens with the retired key.
        let _ = self.reseal_pending();
        self.last_locked_use = used;
        changed
    }

    /// Whether the note (its key held) lists, and has here, media sealed with a merged-away key.
    // ponytail: opens each locked note that has media, every round, once keys were merged;
    // remember which were checked if that gets slow.
    fn has_retired_media(&self, id: &str) -> bool {
        let listed = self.workspace.locked_media(id);
        if listed.is_empty() || self.locked_key(id).is_err() {
            return false;
        }
        let old: Vec<&Key> = (self.unlocked.iter())
            .filter(|(k, _)| self.keeper(k).is_some())
            .map(|(_, key)| key)
            .collect();
        let body = match self.notes.get(id) {
            Some(doc) => doc.body(),
            None => match self.read_locked_doc(id) {
                Ok(doc) => doc.body(),
                Err(_) => return false,
            },
        };
        references(&body).any(|hash| {
            old.iter().any(|k| {
                let blob = keyed_hash(k, hash.as_bytes());
                listed.contains(&blob) && self.locked_media_path(&blob).exists()
            })
        })
    }

    fn reseal_pending(&self) -> Result<()> {
        for id in self.store.pending_ids()? {
            let aad = locked_aad(&id);
            for (kind, path, bytes) in self.store.pending(&id)? {
                if kind != PendingKind::Sealed {
                    continue;
                }
                let found = self.unlocked.iter().find_map(|(under, k)| {
                    let plain = Zeroizing::new(open(k, &aad, &bytes).ok()?);
                    Some((self.unlocked.get(&self.keeper(under)?)?, plain))
                });
                if let Some((key, plain)) = found {
                    let sealed = seal(key, &aad, &plain);
                    let lock_gen = pending_gen(&path);
                    self.store
                        .add_pending_gen(&id, kind, &sealed, lock_gen.as_deref())?;
                    std::fs::remove_file(path)?;
                }
            }
        }
        Ok(())
    }

    /// Holds every merged-away key that a held key opens (and those that one opens in turn).
    pub(crate) fn hold_retired(&mut self) {
        let mut retired = self.workspace.retired_lock_keys();
        loop {
            let found = retired.iter().enumerate().find_map(|(i, (_, sealed))| {
                let bytes = Zeroizing::new(
                    (self.unlocked.values()).find_map(|k| open(k, LOCK_AAD, sealed).ok())?,
                );
                Some((i, Key(bytes.as_slice().try_into().ok()?)))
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
    pub(crate) fn change_workspace(
        &mut self,
        change: impl FnOnce(&mut WorkspaceDoc),
    ) -> Result<()> {
        let mut next = self.workspace.copy()?;
        change(&mut next);
        self.store.write_workspace(&next.snapshot())?;
        self.workspace = next;
        Ok(())
    }

    pub fn is_unlocked(&self) -> bool {
        !self.unlocked.is_empty()
    }

    /// Whether every lock password's key is held: then a sealed file that none opens is damaged.
    pub(crate) fn holds_every_key(&self) -> bool {
        let live = self.workspace.lock_keys().into_iter().map(|(id, _)| id);
        let retired = (self.workspace.retired_lock_keys().into_iter()).map(|(id, _)| id);
        (live.chain(retired)).all(|id| self.unlocked.contains_key(&id))
    }

    /// Seals the damaged files kept of a note that is locked now, as they can still show text:
    /// with its lock key, or the vault key until that is held.
    pub(crate) fn seal_damaged(&self, id: &str, vault_key: Option<&Key>) -> Result<()> {
        for path in self.store.damaged_files(id, "loro").iter().rev() {
            let bytes = std::fs::read(path)?;
            if !self.has_sealed(id, vault_key, &bytes) {
                let sealed = self.seal_piece(id, vault_key, &bytes)?;
                self.store.keep_damaged(id, "locked", &sealed)?;
            }
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    /// Whether the note's sealed file, or a damaged one kept beside it, is these bytes sealed: the
    /// file they came from can't be removed, and is read again each round.
    pub(crate) fn has_sealed(&self, id: &str, vault_key: Option<&Key>, b: &[u8]) -> bool {
        let kept = self.store.damaged_files(id, "locked");
        let kept = kept.iter().filter_map(|path| std::fs::read(path).ok());
        let own = self.store.read_locked(id).ok().flatten();
        own.into_iter().chain(kept).any(|sealed| {
            let late = || open(vault_key?, &pending_aad(id), &sealed).ok();
            (self.open_held(id, &sealed).or_else(late)).is_some_and(|plain| plain == b)
        })
    }

    pub(crate) fn seal_piece(
        &self,
        id: &str,
        vault_key: Option<&Key>,
        b: &[u8],
    ) -> Result<Vec<u8>> {
        match (self.locked_key(id), vault_key) {
            (Ok(key), _) => Ok(seal(key, &locked_aad(id), b)),
            (Err(_), Some(key)) => Ok(seal(key, &pending_aad(id), b)),
            (Err(e), None) => Err(e),
        }
    }

    /// Locked notes no held key opens: the apps show these as locked.
    pub fn locked_away(&self) -> Vec<String> {
        let held = |id: &String| {
            self.workspace
                .locked_key_id(id)
                .is_some_and(|k| self.key_for(&k).is_some())
        };
        self.workspace
            .locked_ids()
            .into_iter()
            .filter(|id| !held(id))
            .collect()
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
        self.refuse_deleted(id)?;
        if let Some(meta) = self.locked_meta(id) {
            return Ok(meta);
        }
        if self.meta_of(id)?.template {
            return Err(Error::Invalid(
                "Stop using this note as a template before locking it".into(),
            ));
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
        self.doc(id)?;
        let (took, judged) = self.carry_late(id); // the last moment for what came late
        if took {
            self.save(id)?; // should the lock fail
        }
        let doc = &self.notes[id];
        let fields = doc.fields();
        let version = doc.version();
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
            w.new_locked(id, &key_id, &fields, &version);
            if !judged {
                // Else what this device can't see for now would count as given up.
                commit_copied(w.doc(), "");
            }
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
        let _ = self.seal_damaged(id, None);
        let _ = self.index.mark_unsent(id); // the sealed copy goes out next round
        // The plain files go once this note's row no longer names them.
        let _ = self.index_locked(id).and_then(|_| {
            self.index.scrub_if_due()?;
            self.drop_marked_media()
        });
        // A change of this note that waits for another device's gets the lock key now. Else the
        // next round does it.
        if let Some(key) = self.late_key.as_ref().map(|k| Key(k.0)) {
            let _ = self.fold_pending(Some(&key));
        }
        Ok(self.locked_meta(id).expect("just locked"))
    }

    /// Makes a locked note plain again, with the record's metadata. Needs its key.
    pub fn remove_lock(&mut self, id: &str) -> Result<NoteMeta> {
        if !self.workspace.is_locked(id) {
            return self.meta_of(id);
        }
        if self.dirty.contains(id) {
            self.save(id)?;
        }
        let done = self.make_plain(id);
        if done.is_err() {
            // The note as it is on disk is read again: what was written into this one isn't saved.
            self.notes.remove(id);
        }
        done
    }

    /// `remove_lock` of a note with nothing unsaved.
    fn make_plain(&mut self, id: &str) -> Result<NoteMeta> {
        self.doc(id)?;
        // As it is on disk: other devices wait for what the note says it knew.
        let seen = self.workspace.doc().oplog_frontiers();
        let (took, judged) = self.carry_late(id); // the last moment for what came late
        if took {
            self.save_workspace()?; // should this fail, no round sends what isn't on disk
        }
        let record = self.workspace.locked_fields(id).expect("locked");
        let doc = &self.notes[id];
        let same_at = self.workspace.same_at(id);
        record.copy_back(&doc.fields(), doc.common(&same_at).as_ref());
        // A version no other device had yet, even if there was nothing to copy: whoever has it knows
        // that the lock is gone.
        doc.fields().touch(record.updated_at());
        commit_copied(doc.doc(), &token(&seen));
        let version = doc.version();
        let snapshot = doc.snapshot();
        let body = doc.body();
        // Before the record goes: harmless if it then stays, and never missed if it goes. Sent
        // again in full, so a device without the key can rebuild it; and its row is written
        // again at the next open, should this be cut short.
        self.forget_exported(id, false)?;
        self.index.mark_unsent(id)?;
        self.index.mark_dirty(id)?;
        // Plain files, then record, then the sealed files go: a crash in between leaves the note
        // locked (the next open deletes the plain files), or plain with a stray sealed file.
        self.mark_plain_media(id, self.locked_key(id)?, &body)?;
        let done = self.restore_media(id, &body).and_then(|restored| {
            self.store.write_note(id, &snapshot)?;
            if let Err(e) = self.change_workspace(|w| {
                if !judged {
                    // Else what was lost here for now would count as given up.
                    w.doc().set_next_commit_message(COPIED);
                }
                w.remove_locked(id, Some(&version));
            }) {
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
        // the vault key, any other sealed one another key, and some wait for a change that isn't
        // here yet: a later sync round merges them.
        let doc = self.notes[id].doc();
        self.store.remove_pending_where(id, |kind, bytes| {
            kind == PendingKind::Sealed
                && self.open_held(id, bytes).is_some_and(|u| landed(doc, &u))
        })?;
        let listed = self.listed_media(); // by the other locked notes now
        for blob in restored.iter().filter(|b| !listed.contains(*b)) {
            let _ = std::fs::remove_file(self.locked_media_path(blob)); // else collected later
        }
        let meta = self.index_note(&self.notes[id])?;
        self.index.clear_dirty(id)?;
        let _ = self.drop_marked_media(); // the note is plain: this only clears its mark
        Ok(meta)
    }

    /// Takes over what another device changed in the place this note's metadata was copied from at
    /// Lock or Remove Lock, not knowing of it yet: from the note into its record while it is locked,
    /// from the removed record into the note once it is plain. The note has to be open. True if
    /// something was, and the caller has to save it: all of a locked note, or a plain one.
    pub(crate) fn carry(&self, id: &str) -> bool {
        self.carry_late(id).0
    }

    /// `carry`, and whether this device could judge by the rule.
    fn carry_late(&self, id: &str) -> (bool, bool) {
        let ws = &self.workspace;
        let (Some(note), Some(record)) = (self.notes.get(id), ws.record(id)) else {
            return (false, true);
        };
        let same_at = ws.same_at(id);
        let was = || note.common(&same_at);
        let private = |nb: &LoroValue| self.is_private_book(as_str(nb).as_deref());
        let last = last_words(note, ws, id, private);
        let judged = &last.fields;
        // If something that another device saw isn't here, by the values: judged once it is.
        let mut keys = if last.unsure {
            META_KEYS.to_vec()
        } else {
            vec![]
        };
        let fields = note.fields();
        let shown = if ws.is_locked(id) { &record } else { &fields };
        if private(&shown.now("notebook_id")) {
            keys.retain(|k| *k != "notebook_id"); // the safe side: plain, agents would read it
        }
        let (took, doc) = if ws.is_locked(id) {
            let none = HashMap::new();
            let took = record.take_late(&fields, judged, &none, was, keys, private);
            (took, ws.doc())
        } else {
            keys.extend(TEXT_KEYS);
            let back = ws.put_back_to(id);
            let took = fields.take_late(&record, judged, &back, was, keys, private);
            (took, note.doc())
        };
        if took {
            commit_copied(doc, &last.seen);
        }
        (took, !last.unsure)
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
        self.waits.clear(); // the new key may open more
        self.hold_retired();
        if self.reseal_retired() {
            let _ = self.want_snapshot(); // else the next full one carries them
        }
        // Edits waiting here show at once, not at the next sync round (plain ones once a round
        // has given the vault key). Not fatal: that round tries again.
        let late = self.late_key.as_ref().map(|k| Key(k.0));
        let _ = self.fold_pending(late.as_ref());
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

    #[test]
    fn locked_away_lists_notes_no_held_key_opens() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_up_lock("open sesame", None, None).unwrap();
        let (a, b) = (
            v.create_note(None).unwrap().id,
            v.create_note(None).unwrap().id,
        );
        v.create_note(None).unwrap(); // plain: never listed
        v.lock_note(&a).unwrap();
        v.lock_note(&b).unwrap();
        assert!(v.locked_away().is_empty());
        let f = v.workspace.locked_fields(&b).unwrap();
        f.meta.insert("key_id", "ffffffffffffffff").unwrap();
        v.workspace.doc().commit();
        assert_eq!(v.locked_away(), vec![b.clone()]);
        let _ = v.lock_now();
        let mut away = v.locked_away();
        away.sort();
        let mut both = vec![a, b];
        both.sort();
        assert_eq!(away, both);
    }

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
    fn device_names_are_not_in_a_locked_notes_record() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::open(dir.path()).unwrap();
        v.set_device_name("Mac A");
        v.set_up_lock("open sesame", None, None).unwrap();
        let id = v.create_note(None).unwrap().id;
        let typed = TextChange {
            from: 0,
            to: 0,
            insert: "secret".into(),
        };
        v.apply_edit(&id, &[typed]).unwrap();
        v.lock_note(&id).unwrap();
        let record = format!("{:?}", v.workspace.doc().get_deep_value());
        assert!(!record.contains("Mac A"), "{record}");
        v.unlock("open sesame").unwrap();
        let peers = v.doc(&id).unwrap().doc().get_map("peers").get_deep_value();
        assert!(format!("{peers:?}").contains("Mac A"));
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
