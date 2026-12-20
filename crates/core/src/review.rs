//! Show changes / Undo agent edit: what the agent's unreviewed edits did to a note's text.
use serde::{Deserialize, Serialize};

use crate::{Error, NoteMeta, Result, Vault, now_ms};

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

/// Indices of lines in the diff's new text (`Added`) or old text (`Removed`) that changed.
fn touched(d: &[DiffLine], kind: DiffKind) -> Vec<usize> {
    let (mut idx, mut out) = (0, vec![]);
    for l in d {
        if l.kind == kind {
            out.push(idx);
        }
        // Count lines of the side we index: new side for Added, old side for Removed.
        if l.kind == DiffKind::Same || l.kind == kind {
            idx += 1;
        }
    }
    out
}

impl Vault {
    /// (before of the oldest, after of the newest) unreviewed agent edit.
    fn agent_span(&mut self, id: &str) -> Result<Option<(String, String)>> {
        let edits = self.agent_edits(id)?;
        Ok(match (edits.first(), edits.last()) {
            (Some(f), Some(l)) => Some((f.before.clone(), l.after.clone())),
            _ => None,
        })
    }

    /// The agent's unreviewed changes as lines, with one unchanged line around each change.
    pub fn agent_changes(&mut self, id: &str) -> Result<Vec<DiffLine>> {
        let Some((before, after)) = self.agent_span(id)? else {
            return Ok(vec![]);
        };
        let doc = self.doc(id)?;
        let d = diff(&doc.body_at(&before)?, &doc.body_at(&after)?);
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

    pub fn can_undo_agent_edit(&mut self, id: &str) -> Result<UndoCheck> {
        let Some((before, after)) = self.agent_span(id)? else {
            return Ok(UndoCheck::NothingToUndo);
        };
        let doc = self.doc(id)?;
        let at_after = doc.body_at(&after)?;
        let agent = touched(&diff(&doc.body_at(&before)?, &at_after), DiffKind::Added);
        let user = touched(&diff(&at_after, &doc.body()), DiffKind::Removed);
        Ok(if agent.iter().any(|l| user.contains(l)) {
            UndoCheck::UserEditedSince
        } else {
            UndoCheck::Ready
        })
    }

    /// Reverts the agent's unreviewed text changes, keeping the user's later edits elsewhere.
    /// A note the agent created goes to Trash.
    pub fn undo_agent_edit(&mut self, id: &str) -> Result<NoteMeta> {
        match self.can_undo_agent_edit(id)? {
            UndoCheck::Ready => {}
            UndoCheck::UserEditedSince => return Err(Error::Invalid(REFUSED.into())),
            UndoCheck::NothingToUndo => {
                return Err(Error::Invalid("There's no agent change to undo.".into()));
            }
        }
        let (before, after) = self.agent_span(id)?.expect("checked");
        let doc = self.doc(id)?;
        if before.is_empty() {
            doc.review_agent_edits();
            return self.trash_note(id);
        }
        let old = doc.body_at(&before)?;
        doc.set_body_at(&after, &old, now_ms())?;
        doc.review_agent_edits();
        self.save(id)
    }
}
