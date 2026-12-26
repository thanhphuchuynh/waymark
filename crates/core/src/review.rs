//! Show changes / Undo agent edit: what the agent's unreviewed edits did to a note's text.
use serde::{Deserialize, Serialize};

use crate::{Error, NoteMeta, Reminder, Result, Vault};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Same,
    Removed,
    Added,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UndoCheck {
    Ready,
    UserEditedSince,
    NothingToUndo,
}

/// An unreviewed agent change to a note's due date or reminder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentMetaChange {
    ReminderSet(Reminder),
    ReminderRemoved,
    DueSet(String),
    DueRemoved,
}

/// `current` with the agents' changes to one field taken back, newest first. It stops at the
/// first value an agent didn't leave there: the user set that one, so it stays.
fn unwind<T: PartialEq + Clone>(
    current: &T,
    edits: &[(NoteMeta, NoteMeta)],
    field: fn(&NoteMeta) -> &T,
) -> T {
    let mut value = current.clone();
    for (before, after) in edits.iter().rev() {
        if field(before) == field(after) {
            continue;
        }
        if *field(after) != value {
            break;
        }
        value = field(before).clone();
    }
    value
}

const REFUSED: &str = "You've edited these lines since; undo them by hand.";

/// The most cells a diff's table may have: 16 MB.
const MAX_CELLS: usize = 4_000_000;

/// The most changed lines `walk` looks for: its rows then take 4 MB at most.
const MAX_EDITS: usize = 1000;

/// Line diff of `old` → `new`, every line included.
// ponytail: O(n·m) LCS table for the lines between the common start and end, `walk` when that
// would be too large, and one removed and one added block when that finds too many changes.
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let ends = a[start..].iter().rev().zip(b[start..].iter().rev());
    let end = ends.take_while(|(x, y)| x == y).count();
    let (same, a) = a.split_at(start);
    let (a, same_end) = a.split_at(a.len() - end);
    let b = &b[start..b.len() - end];
    let mut out: Vec<DiffLine> = same.iter().map(|s| line(DiffKind::Same, s)).collect();
    if a.len() * b.len() <= MAX_CELLS {
        out.extend(diff_table(a, b));
    } else if let Some(rows) = walk(a, b) {
        out.extend(walked(a, b, &rows));
    } else {
        out.extend(a.iter().map(|s| line(DiffKind::Removed, s)));
        out.extend(b.iter().map(|s| line(DiffKind::Added, s)));
    }
    out.extend(same_end.iter().map(|s| line(DiffKind::Same, s)));
    out
}

fn line(kind: DiffKind, text: &str) -> DiffLine {
    DiffLine {
        kind,
        text: text.into(),
    }
}

/// How many lines `diff_lines` shows as added and removed, without its table: a page of
/// history counts 200 versions.
pub(crate) fn line_counts(old: &str, new: &str) -> (u32, u32) {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    if let Some(rows) = walk(&a, &b) {
        let edits = rows.len() - 1;
        let removed = (edits + a.len() - b.len()) / 2;
        return ((edits - removed) as u32, removed as u32);
    }
    let diff = diff_lines(old, new);
    let count = |kind| diff.iter().filter(|l| l.kind == kind).count() as u32;
    (count(DiffKind::Added), count(DiffKind::Removed))
}

/// Myers' diff, quick when little changed: how far into `a` one gets with the fewest edits.
/// Row `d` is for `d` edits, and its entry `r` for `r` of them removing a line; the last row
/// ends with both texts used up. `None`: more than `MAX_EDITS`.
fn walk(a: &[&str], b: &[&str]) -> Option<Vec<Vec<usize>>> {
    let mut rows: Vec<Vec<usize>> = vec![];
    for d in 0..=MAX_EDITS {
        let mut row = Vec::with_capacity(d + 1);
        for r in 0..=d {
            let (mut x, _) = step(rows.last(), r);
            let mut y = x + d - 2 * r;
            while x < a.len() && y < b.len() && a[x] == b[y] {
                (x, y) = (x + 1, y + 1);
            }
            row.push(x);
            if (x, y) == (a.len(), b.len()) {
                rows.push(row);
                return Some(rows);
            }
        }
        rows.push(row);
    }
    None
}

/// Where in `a` the last edit of entry `r` leads from the row `before`, and whether it removes
/// a line.
fn step(before: Option<&Vec<usize>>, r: usize) -> (usize, bool) {
    let Some(before) = before else {
        return (0, false);
    };
    let add = before.get(r).copied();
    let remove = r.checked_sub(1).map(|r| before[r] + 1);
    match remove {
        Some(x) if add.is_none_or(|add| x > add) => (x, true),
        _ => (add.expect("a row has one entry less than the next"), false),
    }
}

/// `walk`'s edits as lines, followed back from the end.
fn walked(a: &[&str], b: &[&str], rows: &[Vec<usize>]) -> Vec<DiffLine> {
    let (mut x, mut y, mut out) = (a.len(), b.len(), vec![]);
    for d in (0..rows.len()).rev() {
        let r = (x + d - y) / 2;
        let (from, removes) = step(d.checked_sub(1).map(|d| &rows[d]), r);
        out.extend(a[from..x].iter().rev().map(|s| line(DiffKind::Same, s)));
        (x, y) = (from, from + d - 2 * r);
        if d == 0 {
            break;
        }
        if removes {
            x -= 1;
            out.push(line(DiffKind::Removed, a[x]));
        } else {
            y -= 1;
            out.push(line(DiffKind::Added, b[y]));
        }
    }
    out.reverse();
    out
}

fn diff_table(a: &[&str], b: &[&str]) -> Vec<DiffLine> {
    let mut t = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            t[i][j] = if a[i] == b[j] {
                t[i + 1][j + 1] + 1
            } else {
                t[i + 1][j].max(t[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push(line(DiffKind::Same, a[i]));
            (i, j) = (i + 1, j + 1);
        } else if j == b.len() || (i < a.len() && t[i + 1][j] >= t[i][j + 1]) {
            out.push(line(DiffKind::Removed, a[i]));
            i += 1;
        } else {
            out.push(line(DiffKind::Added, b[j]));
            j += 1;
        }
    }
    out
}

/// `diff_lines(a, x)` seen from `a`'s lines: which of them are gone in `x`, and which lines `x`
/// inserts before each of them (index `a.len()` = at the end).
struct Delta {
    removed: Vec<bool>,
    inserted: Vec<Vec<String>>,
}

fn delta(a: &str, x: &str) -> Delta {
    let n = a.lines().count();
    let mut d = Delta {
        removed: vec![false; n],
        inserted: vec![vec![]; n + 1],
    };
    let mut k = 0;
    for l in diff_lines(a, x) {
        match l.kind {
            DiffKind::Same => k += 1,
            DiffKind::Removed => {
                d.removed[k] = true;
                k += 1
            }
            DiffKind::Added => d.inserted[k].push(l.text),
        }
    }
    d
}

/// `text` with the change `before → after` taken back, at line level. `None` when `text`
/// changed one of the lines that change wrote (the user edited the agent's lines since).
fn revert(before: &str, after: &str, text: &str) -> Option<String> {
    let lines: Vec<&str> = after.lines().collect();
    let (agent, user) = (delta(after, before), delta(after, text));
    let mut out: Vec<String> = vec![];
    for k in 0..=lines.len() {
        out.extend(user.inserted[k].iter().cloned());
        out.extend(agent.inserted[k].iter().cloned());
        if k < lines.len() {
            match (agent.removed[k], user.removed[k]) {
                (true, true) => return None,
                (true, false) | (false, true) => {}
                (false, false) => out.push(lines[k].to_string()),
            }
        }
    }
    let mut s = out.join("\n");
    if !out.is_empty() && (text.ends_with('\n') || before.ends_with('\n')) {
        s.push('\n');
    }
    Some(s)
}

impl Vault {
    /// The note's text with every unreviewed agent change taken back (newest first), keeping
    /// the user's own edits. `Ok(None)`: the user changed lines an agent wrote.
    fn without_agent_changes(&mut self, id: &str) -> Result<Option<String>> {
        let doc = self.doc(id)?;
        let mut text = doc.body();
        for e in doc.agent_edits().iter().rev() {
            match revert(&doc.body_at(&e.before)?, &doc.body_at(&e.after)?, &text) {
                Some(t) => text = t,
                None => return Ok(None),
            }
        }
        Ok(Some(text))
    }

    /// The current meta, and what the reminder and due date were before the agent changes that
    /// still stand (equal to the current value when there are none).
    fn without_agent_meta(
        &mut self,
        id: &str,
    ) -> Result<(NoteMeta, Option<Reminder>, Option<String>)> {
        let doc = self.doc(id)?;
        let edits = doc
            .agent_edits()
            .iter()
            .map(|e| Ok((doc.meta_at(&e.before)?, doc.meta_at(&e.after)?)))
            .collect::<Result<Vec<_>>>()?;
        let meta = self.meta_of(id)?; // a locked note's is in its record
        // A template hides both, so `None` here is not an agent's clear: leave what is stored.
        if meta.template {
            let (reminder, due) = (meta.reminder.clone(), meta.due.clone());
            return Ok((meta, reminder, due));
        }
        let reminder = unwind(&meta.reminder, &edits, |m| &m.reminder);
        let due = unwind(&meta.due, &edits, |m| &m.due);
        Ok((meta, reminder, due))
    }

    /// The due date and reminder changes to review; none for a note an agent created.
    pub fn agent_meta_changes(&mut self, id: &str) -> Result<Vec<AgentMetaChange>> {
        if self
            .agent_edits(id)?
            .first()
            .is_none_or(|e| e.before.is_empty())
        {
            return Ok(vec![]);
        }
        let (meta, old_reminder, old_due) = self.without_agent_meta(id)?;
        let reminder = (old_reminder != meta.reminder).then(|| {
            meta.reminder.map_or(
                AgentMetaChange::ReminderRemoved,
                AgentMetaChange::ReminderSet,
            )
        });
        let due = (old_due != meta.due).then(|| {
            meta.due
                .map_or(AgentMetaChange::DueRemoved, AgentMetaChange::DueSet)
        });
        Ok(reminder.into_iter().chain(due).collect())
    }

    /// The agent's unreviewed changes as lines, with one unchanged line around each change.
    pub fn agent_changes(&mut self, id: &str) -> Result<Vec<DiffLine>> {
        let edits = self.agent_edits(id)?;
        let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
            return Ok(vec![]);
        };
        let (from, to) = match self.without_agent_changes(id)? {
            Some(t) => (t, self.doc(id)?.body()),
            // The user rewrote agent lines: show what the agents did, as they did it.
            None => {
                let doc = self.doc(id)?;
                (doc.body_at(&first.before)?, doc.body_at(&last.after)?)
            }
        };
        let d = diff_lines(&from, &to);
        let near = |i: usize| {
            (i.saturating_sub(1)..=(i + 1).min(d.len().saturating_sub(1)))
                .any(|k| d[k].kind != DiffKind::Same)
        };
        Ok(d.iter()
            .enumerate()
            .filter(|(i, l)| l.kind != DiffKind::Same || near(*i))
            .map(|(_, l)| l.clone())
            .collect())
    }

    /// Indices of the current body's lines that unreviewed agent edits added and that are
    /// still there word for word (the user's rewrites drop out), for tinting in the editor.
    pub fn agent_lines(&mut self, id: &str) -> Result<Vec<u32>> {
        let edits = self.agent_edits(id)?;
        if edits.is_empty() {
            return Ok(vec![]);
        }
        let doc = self.doc(id)?;
        // Each edit's own additions: what the user typed between two agent edits isn't theirs.
        // ponytail: matched by text, so a repeated line ("}") can tint an earlier copy; map
        // positions through diff_lines(last.after, current) if that bites.
        let mut added: std::collections::HashMap<String, usize> = Default::default();
        for e in &edits {
            for l in diff_lines(&doc.body_at(&e.before)?, &doc.body_at(&e.after)?) {
                if l.kind == DiffKind::Added {
                    *added.entry(l.text).or_default() += 1;
                }
            }
        }
        let mut out = vec![];
        for (i, line) in doc.body().lines().enumerate() {
            if let Some(n) = added.get_mut(line).filter(|n| **n > 0) {
                *n -= 1;
                out.push(i as u32);
            }
        }
        Ok(out)
    }

    pub fn can_undo_agent_edit(&mut self, id: &str) -> Result<UndoCheck> {
        if self.agent_edits(id)?.is_empty() {
            return Ok(UndoCheck::NothingToUndo);
        }
        Ok(match self.without_agent_changes(id)? {
            Some(_) => UndoCheck::Ready,
            None => UndoCheck::UserEditedSince,
        })
    }

    /// Takes back the agents' unreviewed text, due date and reminder changes, keeping the user's edits. A note an
    /// agent created that holds nothing of the user's goes to Trash.
    pub fn undo_agent_edit(&mut self, id: &str) -> Result<NoteMeta> {
        if self.agent_edits(id)?.is_empty() {
            return Err(Error::Invalid("There's no agent change to undo.".into()));
        }
        let Some(text) = self.without_agent_changes(id)? else {
            return Err(Error::Invalid(REFUSED.into()));
        };
        let created = self.agent_edits(id)?[0].before.is_empty();
        let (meta, reminder, due) = self.without_agent_meta(id)?;
        let f = self.fields(id)?;
        let now = self.clock().0;
        // A note in Trash gets no reminder back.
        if reminder != meta.reminder && !meta.trashed {
            f.set_reminder(reminder.as_ref(), now);
        }
        if due != meta.due {
            f.set_due(due.as_deref(), now);
        }
        // Commits a locked note's record (a plain note's fields are committed with the body
        // below); `save` writes it either way.
        self.workspace.doc().commit();
        let doc = self.doc(id)?;
        doc.set_body(&text, now);
        doc.review_agent_edits();
        if created && text.trim().is_empty() {
            return self.trash_note(id);
        }
        self.index.mark_unsent(id)?; // `save` doesn't, for a locked note
        self.save(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2,500-line note in which an agent changed line 2 and added one at the end.
    fn agent_edited_both_ends() -> (tempfile::TempDir, Vault, String) {
        let d = tempfile::tempdir().unwrap();
        let mut v = Vault::open(d.path()).unwrap();
        let id = v.create_note(None).unwrap().id;
        type_at(&mut v, &id, "", &long_note());
        let body = long_note().replacen("line 2\n", "LINE 2\n", 1) + "the end\n";
        let args = serde_json::json!({ "id": id, "body": body });
        crate::tools::call_as(&mut v, "Claude Code", "update_note", &args).unwrap();
        (d, v, id)
    }

    fn long_note() -> String {
        (1..=2500).map(|i| format!("line {i}\n")).collect()
    }

    /// Types `text` before `place` (ASCII only).
    fn type_at(v: &mut Vault, id: &str, place: &str, text: &str) {
        let at = v.note(id).unwrap().1.find(place).unwrap();
        let typed = crate::TextChange {
            from: at,
            to: at,
            insert: text.into(),
        };
        v.apply_edit(id, &[typed]).unwrap();
    }

    #[test]
    fn a_change_at_both_ends_of_a_long_note_shows_only_those_lines() {
        let (_d, mut v, id) = agent_edited_both_ends();
        let shown = v.agent_changes(&id).unwrap();
        let shown: Vec<_> = shown.iter().map(|l| (l.kind, l.text.as_str())).collect();
        assert_eq!(
            shown,
            [
                (DiffKind::Same, "line 1"),
                (DiffKind::Removed, "line 2"),
                (DiffKind::Added, "LINE 2"),
                (DiffKind::Same, "line 3"),
                (DiffKind::Same, "line 2500"),
                (DiffKind::Added, "the end"),
            ]
        );
        assert_eq!(v.agent_lines(&id).unwrap(), [1, 2500]);
    }

    #[test]
    fn undo_in_a_long_note_leaves_the_users_lines_where_they_are() {
        // A new line in the middle, and a changed one.
        for (place, typed) in [("line 1251\n", "mine\n"), ("line 1251\n", "my ")] {
            let (_d, mut v, id) = agent_edited_both_ends();
            type_at(&mut v, &id, place, typed);
            assert_eq!(v.can_undo_agent_edit(&id).unwrap(), UndoCheck::Ready);
            v.undo_agent_edit(&id).unwrap();
            let expected = long_note().replacen(place, &format!("{typed}{place}"), 1);
            assert!(v.note(&id).unwrap().1 == expected, "{typed:?}");
        }
    }

    /// The table, the walk and the count agree on every pair of short texts over three lines,
    /// and the count past `MAX_EDITS`.
    #[test]
    fn every_way_to_compare_lines_finds_the_fewest_changes() {
        let text = |mut n: usize| {
            let mut s = String::new();
            while n > 0 {
                s.push_str(["a\n", "b\n", "c\n"][n % 3]);
                n /= 3;
            }
            s
        };
        let counts = |d: &[DiffLine]| {
            let count = |kind| d.iter().filter(|l| l.kind == kind).count() as u32;
            (count(DiffKind::Added), count(DiffKind::Removed))
        };
        let short: Vec<String> = (0..243).map(text).collect();
        for (old, new) in (short.iter()).flat_map(|a| short.iter().map(move |b| (a, b))) {
            let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
            let table = counts(&diff_table(&a, &b));
            let walked = walked(&a, &b, &walk(&a, &b).unwrap());
            let without = |kind| -> Vec<&str> {
                let kept = walked.iter().filter(|l| l.kind != kind);
                kept.map(|l| l.text.as_str()).collect()
            };
            assert_eq!(without(DiffKind::Added), a, "{old:?} {new:?}");
            assert_eq!(without(DiffKind::Removed), b, "{old:?} {new:?}");
            assert_eq!(counts(&walked), table, "{old:?} {new:?}");
            assert_eq!(line_counts(old, new), table, "{old:?} {new:?}");
        }
        let long = |name: &str| (0..900).map(|i| format!("{name}{i}\nsame\n")).collect();
        let (old, new): (String, String) = (long("x"), long("y"));
        assert_eq!(line_counts(&old, &new), (900, 900));
    }

    #[test]
    fn a_huge_rewrite_is_shown_as_one_block() {
        let text = |name: &str| {
            let middle: String = (1..2999).map(|i| format!("{name} {i}\n")).collect();
            format!("first\n{middle}last\n")
        };
        let d = diff_lines(&text("old"), &text("new"));
        let kinds: Vec<_> = d.chunk_by(|a, b| a.kind == b.kind).collect();
        assert_eq!(
            kinds
                .iter()
                .map(|k| (k[0].kind, k.len()))
                .collect::<Vec<_>>(),
            [
                (DiffKind::Same, 1),
                (DiffKind::Removed, 2998),
                (DiffKind::Added, 2998),
                (DiffKind::Same, 1),
            ]
        );
        assert_eq!(
            (d[1].text.as_str(), d[2999].text.as_str()),
            ("old 1", "new 1")
        );
    }
}
