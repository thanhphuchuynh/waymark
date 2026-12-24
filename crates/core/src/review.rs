//! Show changes / Undo agent edit: what the agent's unreviewed edits did to a note's text.
use serde::{Deserialize, Serialize};

use crate::{Error, NoteMeta, Reminder, Result, Vault, now_ms};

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

/// A field before the agents first changed it and after they last did.
type Span<T> = Option<(T, T)>;

fn span<T: PartialEq>(s: &mut Span<T>, before: T, after: T) {
    if before == after {
        return;
    }
    match s {
        Some((_, to)) => *to = after,
        None => *s = Some((before, after)),
    }
}

type MetaSpans = (Span<Option<Reminder>>, Span<Option<String>>);

const REFUSED: &str = "You've edited these lines since; undo them by hand.";

/// Line diff of `a` → `b`, every line included.
// ponytail: O(n·m) LCS table; switch to Myers if notes with many thousand lines get slow.
fn diff(a: &str, b: &str) -> Vec<DiffLine> {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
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
    let push = |out: &mut Vec<DiffLine>, kind, s: &str| {
        out.push(DiffLine {
            kind,
            text: s.into(),
        })
    };
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            push(&mut out, DiffKind::Same, a[i]);
            (i, j) = (i + 1, j + 1);
        } else if j == b.len() || (i < a.len() && t[i + 1][j] >= t[i][j + 1]) {
            push(&mut out, DiffKind::Removed, a[i]);
            i += 1;
        } else {
            push(&mut out, DiffKind::Added, b[j]);
            j += 1;
        }
    }
    out
}

/// `diff(a, x)` seen from `a`'s lines: which of them are gone in `x`, and which lines `x`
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
    for l in diff(a, x) {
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

    /// What unreviewed agent edits did to the reminder and the due date. Only edits that changed
    /// a field count, so one the user set between two of them isn't taken for the agent's.
    fn agent_meta_spans(&mut self, id: &str) -> Result<MetaSpans> {
        let doc = self.doc(id)?;
        let (mut reminder, mut due) = (None, None);
        for e in doc.agent_edits() {
            let (a, b) = (doc.meta_at(&e.before)?, doc.meta_at(&e.after)?);
            span(&mut reminder, a.reminder, b.reminder);
            span(&mut due, a.due, b.due);
        }
        Ok((reminder, due))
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
        let (reminder, due) = self.agent_meta_spans(id)?;
        let reminder = reminder.filter(|(a, b)| a != b).map(|(_, to)| {
            to.map_or(
                AgentMetaChange::ReminderRemoved,
                AgentMetaChange::ReminderSet,
            )
        });
        let due = due
            .filter(|(a, b)| a != b)
            .map(|(_, to)| to.map_or(AgentMetaChange::DueRemoved, AgentMetaChange::DueSet));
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
        let d = diff(&from, &to);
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
        // positions through diff(last.after, current) if that bites.
        let mut added: std::collections::HashMap<String, usize> = Default::default();
        for e in &edits {
            for l in diff(&doc.body_at(&e.before)?, &doc.body_at(&e.after)?) {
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
        let (reminder, due) = self.agent_meta_spans(id)?;
        let doc = self.doc(id)?;
        let meta = doc.meta();
        // Only what is still as the agents left it; a note in Trash gets no reminder back.
        if let Some((from, to)) = reminder
            && meta.reminder == to
            && !meta.trashed
        {
            doc.set_reminder(from.as_ref(), now_ms());
        }
        if let Some((from, to)) = due
            && meta.due == to
        {
            doc.set_due(from.as_deref(), now_ms());
        }
        doc.set_body(&text, now_ms());
        doc.review_agent_edits();
        if created && text.trim().is_empty() {
            return self.trash_note(id);
        }
        self.save(id)
    }
}
