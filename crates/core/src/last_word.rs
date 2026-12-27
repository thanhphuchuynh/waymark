//! Which change of a note's metadata stays. Lock and Remove Lock move the metadata between two
//! documents: the note's own, and the workspace with the record of a locked note. A device that
//! hasn't heard of it goes on changing the place the metadata left.
//!
//! The rule, for each field: of the changes that no other change of it knew of, one into Personal
//! goes before the others, and else the last one stays. A change knew of those that were on its
//! device when it was made. A lock that comes or goes is no change, and nor is a copy. But who
//! removes the lock of a note in Personal leaves it there, private and now plain: towards a move
//! that didn't know of that, it counts as one into Personal. It goes before no other such move.
//!
//! It begins with a note's first lock, which keeps what shows then. Before that Loro orders changes
//! made at once, and `Vault::import_fields` sees that a move into Personal isn't lost by it.
//!
//! Loro's history says what a change knew of in its own document. What it knew of in the other
//! one follows from the versions noted by
//! - Lock (`base:`) and Remove Lock (`removed_locks`): the note's, when both places held the same;
//! - a device that got news from the other place: its commit says which changes it saw there.
//!
//! If one of those versions isn't here, nothing is judged. But a plain note is what agents read, so
//! until then a move into Personal that nobody is known to have undone holds, also one that only
//! the copy of such a lock tells of.
//!
//! If only a damaged file had one, it never comes, and the repair of the note names another. What was
//! changed before the lost lock and never went out is in that lock's copy alone. So where the copy
//! differs from the note as it was put right, it counts as a change, made at its record's time.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use loro::{
    ContainerID, ContainerTrait, ContainerType, Frontiers, ID, LoroDoc, LoroValue, VersionVector,
};

use crate::note::{META_KEYS, as_str, parse_version, token};
use crate::sync::{Field, Write, writes};
use crate::{NoteDoc, WorkspaceDoc};

/// Starts the message of a commit of copies. The rest names the changes seen in the other document,
/// or is empty if nothing was judged by the rule.
pub(crate) const COPIED: &str = "copied:";
/// Follows it if nothing was judged, but the note went into Personal to be safe: whoever moves it
/// out after that knew of the changes named then.
const UNSURE: char = '?';

/// Commits what was written since the last commit as copies, made after seeing `seen`: a version as
/// `token` writes it.
pub(crate) fn commit_copied(doc: &LoroDoc, seen: &str) {
    doc.set_next_commit_message(&format!("{COPIED}{seen}"));
    doc.commit();
    doc.clear_next_commit_options(); // with nothing to commit, the next one would get them
}

/// Whether a copy of which `commit_copied` noted `seen` was judged by the rule.
fn by_rule(seen: &str) -> bool {
    !seen.is_empty() && !seen.starts_with(UNSURE)
}

/// What the rule needs of a document's history: the writes into the maps of metadata and of removed
/// locks. It grows with the changes made there, not with the text typed.
#[derive(Default)]
pub(crate) struct History {
    upto: VersionVector,
    at: Frontiers,
    maps: HashMap<ContainerID, Vec<Write>>,
}

impl History {
    /// Adds what is new since the last time. Commits what is written.
    pub(crate) fn read(&mut self, doc: &LoroDoc) {
        doc.commit();
        if self.at == doc.oplog_frontiers() {
            return;
        }
        let mut lock = None; // its first write, and the change it is in
        let maps = &mut self.maps;
        writes(doc, &self.upto, |mut w| {
            if w.key == "gen" {
                lock = Some((w.id, w.change));
            }
            w.lock = lock.is_some_and(|(_, change)| change == w.change);
            if w.key.starts_with("base:")
                && !w.deleted
                && let Some((at, _)) = lock.take()
            {
                // Also what is in another change: Loro cuts long ones. (Older builds wrote no `base:`.)
                let all = maps.get_mut(&w.map).into_iter().flatten();
                all.filter(|o| o.id.peer == at.peer && o.id.counter > at.counter)
                    .for_each(|o| o.lock = true);
            }
            if w.map.is_mergeable() || w.map == ContainerID::new_root("meta", ContainerType::Map) {
                keep(maps.entry(w.map.clone()).or_default(), w);
            }
        });
        (self.upto, self.at) = (doc.oplog_vv(), doc.oplog_frontiers());
    }

    /// The writes into a map, each device's in order.
    pub(crate) fn of(&self, map: &ContainerID) -> Vec<&Write> {
        let mut all: Vec<_> = self.maps.get(map).into_iter().flatten().collect();
        all.sort_by_key(|w| (w.id.peer, w.id.counter));
        all
    }
}

/// Every key typed sets `updated_at`. `last_words` looks for the first after a change, or the last
/// before it: of more in a row those between go.
fn keep(all: &mut Vec<Write>, w: Write) {
    if w.key == "updated_at" && w.deleted {
        return; // see `MetaFields::touch`
    }
    let time = |w: &Write| w.key == "updated_at" && w.copied.is_none();
    if time(&w) {
        let mut own = all.iter_mut().rev().filter(|o| o.id.peer == w.id.peer);
        if let (Some(last), Some(before)) = (own.next(), own.next())
            && time(last)
            && time(before)
        {
            *last = w;
            return;
        }
    }
    all.push(w);
}

/// Not the template flag: a locked note is no template, whoever made it one. See `take_late`.
fn judged(key: &str) -> bool {
    META_KEYS.contains(&key) && !["updated_at", "template"].contains(&key)
}

/// The changes of fields among `all` writes into a note's metadata, each device's in order: no
/// copies.
fn changes<'a>(all: &'a [&Write]) -> impl Iterator<Item = (usize, &'a Write)> {
    let change = |(i, w): &(usize, &Write)| {
        // How older builds take over: the field, then its `late:`.
        let took = all.get(i + 1).is_some_and(|n| {
            let late = n.key.strip_prefix("late:") == Some(&w.key);
            late && n.copied.is_none() && n.id == w.id.inc(1)
        });
        judged(&w.key) && w.copied.is_none() && !w.lock && !took
    };
    all.iter().copied().enumerate().filter(change)
}

/// The `fields` that no device judged by the rule, knowing all that was written of them but other such
/// copies. One that did may have seen more than this one, so what it wrote stays. Not what a device
/// wrote to be safe either: `Vault::carry` comes next, and sees if that is still needed.
pub(crate) fn unjudged(
    doc: &LoroDoc,
    history: &RefCell<History>,
    mut fields: Vec<Field>,
) -> Vec<Field> {
    if fields.is_empty() {
        return fields; // the usual case
    }
    let mut history = history.borrow_mut();
    history.read(doc);
    fields.retain(|(map, key, value)| {
        let all = history.of(map);
        let from = (all.iter()).filter(|w| w.key == *key && w.value == *value);
        let from = from.max_by_key(|w| w.at).and_then(|w| w.copied.as_deref());
        if from.is_some_and(|seen| seen.starts_with(UNSURE)) {
            return false;
        }
        let mut marks = all.iter().filter(|w| {
            let mark = w.key.strip_prefix("late:") == Some(key);
            mark && w.copied.as_deref().is_some_and(by_rule)
        });
        !marks.any(|m| {
            let known = doc.frontiers_to_vv(&m.id.into()).unwrap_or_default();
            let mut of = (all.iter()).filter(|w| w.key == *key && (w.copied.is_none() || w.lock));
            of.all(|w| known.includes_id(w.id))
        })
    });
    fields
}

/// What a field held in the version `at`, by all writes into its map.
fn held(all: &[&Write], key: &str, at: impl Fn(ID) -> bool) -> LoroValue {
    let writes = all.iter().filter(|w| w.key == key && at(w.id));
    let last = writes.max_by_key(|w| w.at);
    last.map_or(LoroValue::Null, |w| w.value.clone())
}

const NOTE: usize = 0;
const RECORD: usize = 1;

/// A version of both documents. Only of the devices that `last_words` asks about: each lock and
/// each start of the app adds one to the workspace.
type Known = [VersionVector; 2];

/// A change of a field by a person or an agent.
struct Change<'a> {
    place: usize,
    key: &'a str,
    value: LoroValue,
    /// No change: Remove Lock, and the notebook it left the note in. Or a lock that came or went at a
    /// version that isn't here, and the notebook its record had then.
    removal: bool,
    /// `updated_at` as the change set it. None for a removal: any change goes before it.
    time: Option<i64>,
    write: &'a Write,
    known: Known,
}

/// A point at which a device had the field right, for all it knew. `None`: every field.
struct Mark<'a> {
    key: Option<&'a str>,
    /// The version of the place the metadata is in now that held it. Not all of `known`: some of
    /// that the device knew from the other place only.
    held: VersionVector,
    known: Known,
}

/// Whoever has the version `with` of the place `place` also knew `then` of the other, whose last
/// changes are `last`.
struct Link {
    place: usize,
    with: Frontiers,
    last: Frontiers,
    then: VersionVector,
}

/// The fields to write in the place the metadata is in now, with what they should hold: those that
/// don't, and those with news from the other place, or a choice between changes, that isn't noted
/// yet. And the changes in the other place that are news here, for `commit_copied`. `unsure`:
/// something that another device had when it locked the note, removed the lock or copied isn't here,
/// so this one can't judge. Then the only field is the notebook, if it has to be a Personal one.
#[derive(Default)]
pub(crate) struct LastWords {
    pub(crate) fields: Vec<(&'static str, LoroValue)>,
    pub(crate) seen: String,
    pub(crate) unsure: bool,
    /// The locks that came or went at a version that isn't here: the generation, and the change of
    /// the workspace that names the version.
    pub(crate) missing: Vec<(String, ID)>,
}

pub(crate) fn last_words(
    note: &NoteDoc,
    ws: &WorkspaceDoc,
    id: &str,
    private: impl Fn(&LoroValue) -> bool,
) -> LastWords {
    let docs = [note.doc(), ws.doc()];
    let Some(record) = ws.record(id).filter(|_| !ws.same_at(id).is_empty()) else {
        return LastWords::default(); // never locked
    };
    let here = if ws.is_locked(id) { RECORD } else { NOTE };
    let removed = WorkspaceDoc::removed_id(id);
    let (mut of_note, mut of_ws) = (note.history.borrow_mut(), ws.history.borrow_mut());
    of_note.read(docs[NOTE]);
    of_ws.read(docs[RECORD]);
    let mut all = [of_note.of(&note.fields().meta.id()), vec![]];
    all[RECORD] = [of_ws.of(&record.meta.id()), of_ws.of(&removed)].concat();
    all[RECORD].sort_by_key(|w| (w.id.peer, w.id.counter));

    // The version of the note named by a lock that comes or goes. (A number: deleted for good.)
    let named = |w: &Write| {
        let names = w.map == removed || w.key.starts_with("base:");
        as_str(&w.value).filter(|_| names)
    };
    let ids = |seen: &str| parse_version(seen.trim_start_matches(UNSURE)).unwrap_or_default();
    let mut peers = [HashSet::new(), HashSet::new()];
    for (place, other) in [(NOTE, RECORD), (RECORD, NOTE)] {
        for w in &all[place] {
            peers[place].insert(w.id.peer);
            for version in [named(w), w.copied.clone()].into_iter().flatten() {
                peers[other].extend(ids(&version).iter().map(|id| id.peer));
            }
        }
    }
    let version = |place: usize, at: &Frontiers| {
        let all = docs[place].frontiers_to_vv(at)?;
        let mut version = VersionVector::default();
        for peer in &peers[place] {
            version.insert(*peer, all.get(peer).copied().unwrap_or(0));
        }
        Some(version)
    };
    // What a write knew of in its own document. All of one change have the same past.
    let mut pasts = HashMap::new();
    let mut known = |place: usize, w: &Write| {
        let past = pasts.entry((place, w.change));
        let past = past.or_insert_with(|| version(place, &w.change.into()).unwrap_or_default());
        let mut known = Known::default();
        known[place] = past.clone();
        known[place].insert(w.id.peer, w.id.counter);
        known
    };
    let with = |mut known: Known, place: usize, w: &Write| {
        known[place].insert(w.id.peer, w.id.counter + 1);
        known
    };

    // If only a damaged file had a version, `repair_note` named another one for that lock. The earlier
    // one says nothing from then on, for any device, also should it come after all.
    let names = all[RECORD].iter().copied().filter(|w| named(w).is_some());
    let names: Vec<&Write> = names.collect();
    let mut anew = vec![];
    for n in names.iter().copied() {
        let past = known(RECORD, n)[RECORD].clone();
        let before = |o: &&Write| (&o.map, &o.key) == (&n.map, &n.key) && past.includes_id(o.id);
        if !names.iter().any(before) {
            continue;
        }
        let at = named(n).map(|at| ids(&at)).unwrap_or_default();
        if let Some(has) = version(NOTE, &at) {
            // The note as put right: for a removed lock, before the repair copied the record once more.
            let copies = (at.as_single().filter(|_| n.map == removed))
                .and_then(|id| docs[NOTE].get_change(id))
                .filter(|c| c.message.as_deref().is_some_and(|m| m.starts_with(COPIED)));
            let right = copies.and_then(|c| version(NOTE, &c.deps));
            anew.push((n, past, right.unwrap_or_else(|| has.clone()), has));
        }
    }
    let lock_gen = |w: &Write| w.key.trim_start_matches("base:").to_string();
    // The note as it was put right after what this names was lost.
    let put_right = |w: &Write| {
        let at = ids(&named(w)?);
        let mut anew = anew.iter().filter(|(n, past, _, has)| {
            let of = past.includes_id(w.id) && lock_gen(n) == lock_gen(w);
            of && !at.iter().all(|id| has.includes_id(id))
        });
        anew.next().map(|(_, _, right, _)| right)
    };

    let (mut made, mut marks, mut links, mut unsure) = (vec![], vec![], vec![], false);
    let mut missing = vec![];
    for (place, other) in [(NOTE, RECORD), (RECORD, NOTE)] {
        for (i, w) in all[place].iter().copied().enumerate() {
            let mut link = |last: &Frontiers, then| {
                let (with, last) = (w.id.into(), last.clone());
                links.push(Link {
                    place,
                    with,
                    last,
                    then,
                });
            };
            let first = i == 0 || all[place][i - 1].change != w.change;
            if let Some(seen) = w.copied.as_deref().filter(|_| first) {
                for id in ids(seen).iter() {
                    match version(other, &id.into()) {
                        Some(saw) => link(&id.into(), saw),
                        // Judged without it, this would later look as if it had been known.
                        None => unsure = true,
                    }
                }
            }
            let named = named(w).map(|at| {
                let at = parse_version(&at).ok()?;
                Some((version(other, &at)?, at))
            });
            // One named anew links the two documents, but they didn't hold the same then: no lock
            // changed.
            let is_anew = anew.iter().any(|(n, ..)| n.id == w.id);
            let right = put_right(w);
            let lost = right.is_some();
            if lost || named == Some(None) {
                if !lost {
                    missing.push((lock_gen(w), w.id)); // not here yet
                }
                // What was changed before a lost lock, and never went out, is in its record only.
                let copy = lost && w.key.starts_with("base:");
                let change = copy && w.copied.is_none();
                let of = |k: &&str| *k == "notebook_id" || change && judged(k);
                for key in META_KEYS.into_iter().filter(of) {
                    let known = known(place, w);
                    let then = |key| held(&all[place], key, |id| known[place].includes_id(id));
                    let value = then(key);
                    let had = |v: &VersionVector| held(&all[NOTE], key, |id| v.includes_id(id));
                    if copy && right.is_some_and(|v| had(v) == value) {
                        continue; // nothing was changed there
                    }
                    made.push(Change {
                        place,
                        key,
                        value,
                        removal: !change,
                        time: then("updated_at").as_i64().copied().filter(|_| change),
                        write: w,
                        known,
                    });
                }
                continue;
            }
            let named = named.flatten();
            if w.map == removed {
                if let Some((left, at)) = named {
                    link(&at, left.clone());
                    let before = known(place, w);
                    let then = with(before.clone(), place, w)[place].clone();
                    if !is_anew {
                        made.push(Change {
                            place,
                            key: "notebook_id",
                            value: held(&all[NOTE], "notebook_id", |id| left.includes_id(id)),
                            removal: true,
                            time: None,
                            write: w,
                            known: [left.clone(), before[RECORD].clone()],
                        });
                        if here == NOTE && w.copied.is_none() {
                            let known = [left.clone(), VersionVector::default()];
                            let (key, held) = (None, left);
                            marks.push(Mark { key, held, known });
                        }
                    }
                    links.push(Link {
                        place: NOTE,
                        with: at,
                        last: w.id.into(),
                        then,
                    });
                }
            } else if w.key.starts_with("base:") {
                if let Some((locked_at, at)) = named {
                    link(&at, locked_at.clone());
                    let (key, known) = (None, with(known(place, w), place, w));
                    let held = match here == place {
                        true => known[place].clone(),
                        false => locked_at,
                    };
                    if w.copied.is_none() && !is_anew {
                        marks.push(Mark { key, held, known });
                    }
                }
            } else if let Some(key) = w.key.strip_prefix("late:") {
                let judged = META_KEYS.contains(&key); // not a title or tags
                // Older builds note only the value they saw.
                if judged && w.copied.is_none() && w.value != LoroValue::Null {
                    let same = |o: &&&Write| o.key == key && o.value == w.value;
                    let mut saw = all[other].iter().filter(same).peekable();
                    unsure |= saw.peek().is_none();
                    for saw in saw.map(|o| Frontiers::from(o.id)) {
                        if let Some(then) = version(other, &saw) {
                            link(&saw, then);
                        }
                    }
                }
                // Taken away, it says nothing: that is before what the lock's end writes.
                if place == here && !w.deleted && w.copied.as_deref().is_none_or(by_rule) {
                    let (key, known) = (Some(key), with(known(place, w), place, w));
                    let held = known[place].clone();
                    marks.push(Mark { key, held, known });
                }
            }
        }
        for (i, w) in changes(&all[place]) {
            let (before, after) = all[place].split_at(i);
            let time = |w: &&&Write| w.key == "updated_at";
            let same = |n: &&&Write| n.id.peer == w.id.peer;
            // Older builds wrote none after a change if it was the same as before it.
            let touched = (after.iter().take_while(same).find(time))
                .or_else(|| before.iter().rev().take_while(same).find(time));
            made.push(Change {
                place,
                key: &w.key,
                value: w.value.clone(),
                removal: false,
                time: touched.and_then(|t| t.value.as_i64().copied()),
                write: w,
                known: known(place, w),
            });
        }
    }
    unsure |= !missing.is_empty();
    let has_all =
        |known: &VersionVector, ids: &Frontiers| ids.iter().all(|id| known.includes_id(id));
    let close = |known: &mut Known| {
        loop {
            let mut news = false;
            for l in &links {
                // Merging takes a while with many devices, and mostly brings nothing.
                if has_all(&known[l.place], &l.with) && !has_all(&known[1 - l.place], &l.last) {
                    known[1 - l.place].merge(&l.then);
                    news = true;
                }
            }
            if !news {
                break;
            }
        }
    };
    made.iter_mut().for_each(|c| close(&mut c.known));
    marks.iter_mut().for_each(|m| close(&mut m.known));
    let mut now = Known::default();
    now[here] = version(here, &docs[here].oplog_frontiers()).unwrap_or_default();
    close(&mut now);

    let has = |known: &Known, c: &Change| known[c.place].includes_id(c.write.id);
    let news = |c: &&Change| !has(&now, c);
    let mut fields = vec![];
    for key in META_KEYS {
        let of: Vec<&Change> = made.iter().filter(|c| c.key == key).collect();
        let private = |v: &LoroValue| key == "notebook_id" && private(v);
        let mut open = of.clone();
        open.retain(|c| !of.iter().any(|o| !o.removal && has(&o.known, c)));
        let rank = |c: &&&Change| (private(&c.value), c.time, c.write.at);
        let Some(last) = open.iter().max_by_key(rank) else {
            continue; // never set
        };
        let shown = held(&all[here], key, |_| true);
        if unsure {
            if private(&last.value) && !private(&shown) {
                fields.push((key, last.value.clone())); // the safe side
            }
            continue;
        }
        // Judged once, knowing also of the removals that don't count now: that a notebook becomes
        // Personal later moves no note.
        let judged =
            |m: &&Mark| m.key.is_none_or(|k| k == key) && of.iter().all(|c| has(&m.known, c));
        let judged: Vec<_> = marks.iter().filter(judged).collect();
        // The marks can be from both documents, which count apart: the last of what they held.
        let value = match judged.is_empty() {
            true => last.value.clone(),
            false => held(&all[here], key, |w| {
                judged.iter().any(|m| m.held.includes_id(w))
            }),
        };
        let choice = judged.is_empty() && open.iter().any(|c| c.value != value);
        if value != shown || choice || of.iter().any(news) {
            fields.push((key, value));
        }
    }
    let mut seen = VersionVector::default(); // the last of each device
    for c in made.iter().filter(news) {
        seen.extend_to_include_last_id(c.write.id);
    }
    let seen = match (unsure, token(&seen.get_frontiers())) {
        (false, seen) => seen,
        (true, _) if fields.is_empty() => String::new(),
        (true, seen) => format!("{UNSURE}{seen}"),
    };
    LastWords {
        fields,
        seen,
        unsure,
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Loro cuts a long change in pieces, e.g. a lock that copies a thousand Done keys.
    #[test]
    fn what_a_lock_copied_is_no_change_however_long_it_is() {
        let doc = LoroDoc::new();
        let meta = doc.get_map("meta");
        let write = |k: &str, v: &str| meta.insert(k, v).unwrap();
        write("notebook_id", "Home");
        doc.commit();
        write("gen", "g");
        (0..3000).for_each(|i| write("done", &i.to_string()));
        write("notebook_id", "Work");
        write("base:g", "a version");
        doc.commit();
        write("notebook_id", "Diary");
        let mut history = History::default();
        history.read(&doc);
        let moves = history.of(&meta.id()).into_iter();
        let moves = moves.filter(|w| w.key == "notebook_id").map(|w| w.lock);
        assert_eq!(moves.collect::<Vec<_>>(), [false, true, false]);
    }
}
