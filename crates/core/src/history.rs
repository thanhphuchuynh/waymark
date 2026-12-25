//! Version History: a note's text changes grouped by sitting, computer and agent, the text at
//! each of these versions, and bringing one back.
use loro::{ChangeMeta, ContainerID, ContainerType, Frontiers, ID, VersionVector};
use serde::{Deserialize, Serialize};

use crate::{
    DiffKind, DiffLine, Error, NoteDoc, NoteMeta, Result, Vault, diff_lines,
    note::{as_str, field, loro_err, parse_version, token},
    reminder::date_in,
};

/// How many versions `Vault::history` returns at a time.
pub const HISTORY_PAGE: usize = 200;

/// A longer pause between two edits starts a new version.
const GAP_SECONDS: i64 = 300;

/// Lines changed between two versions up to which `line_counts` does without `diff_lines`.
const MAX_EDITS: isize = 1000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NoteVersion {
    /// For `Vault::version_text`, `version_changes`, `restore_version` and `history`'s `before`.
    pub version: String,
    /// When its last edit was made (ms). `None`: by a Waymark that recorded no dates.
    pub at: Option<i64>,
    /// The computer it was made on, if that is known.
    pub device: Option<String>,
    /// The agent that made it.
    pub agent: Option<String>,
    /// Where it was imported from ("applenotes", "folder").
    pub import: Option<String>,
    /// Lines against the next older version.
    pub added: u32,
    pub removed: u32,
}

/// Who made a change. Not its peer: every load of a note has a new one.
#[derive(Clone, Default, PartialEq)]
struct Origin {
    device: Option<String>,
    agent: Option<String>,
    import: Option<String>,
}

/// A version before its text is read.
struct Group {
    /// Its last text change, as an index into `NoteDoc::changes`.
    end: usize,
    /// When that one was made, in Loro's seconds.
    at: Option<i64>,
    origin: Origin,
}

fn last_id(c: &ChangeMeta) -> ID {
    ID::new(c.id.peer, c.id.counter + c.len as i32 - 1)
}

fn ms(seconds: i64) -> i64 {
    seconds.saturating_mul(1000)
}

/// How many lines `diff_lines` shows as added and removed. In a long note edited at both ends
/// its table takes milliseconds, and a page has 200 versions, so this is Myers' algorithm,
/// quick when little changed. `reached[k]`: how far into `old` that many edits get when `k`
/// more of them remove a line than add one.
fn line_counts(old: &str, new: &str) -> (u32, u32) {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let (n, m) = (a.len() as isize, b.len() as isize);
    let mut reached = vec![0; 2 * MAX_EDITS as usize + 3];
    let at = |k: isize| (k + MAX_EDITS + 1) as usize;
    for edits in 0..=MAX_EDITS {
        for k in (-edits..=edits).step_by(2) {
            let (add, remove) = (reached[at(k + 1)], reached[at(k - 1)] + 1);
            let mut x: isize = match k {
                _ if k == -edits => add,
                _ if k == edits => remove,
                _ => add.max(remove),
            };
            while x < n && x - k < m && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            reached[at(k)] = x;
            if x >= n && k == n - m {
                return (((edits - k) / 2) as u32, ((edits + k) / 2) as u32);
            }
        }
    }
    let diff = diff_lines(old, new);
    let count = |kind| diff.iter().filter(|l| l.kind == kind).count() as u32;
    (count(DiffKind::Added), count(DiffKind::Removed))
}

impl NoteDoc {
    /// Every change, oldest first. Loro never dates a change before one it builds on, so the
    /// changes up to any point here are a complete version of the note.
    fn changes(&self) -> Result<Vec<ChangeMeta>> {
        let mut all = vec![];
        for (&peer, &end) in self.doc().oplog_vv().iter() {
            let mut next = 0;
            while next < end {
                let change = self.doc().try_get_change(ID::new(peer, next));
                let change = change
                    .map_err(loro_err)?
                    .ok_or_else(|| Error::Loro("a change is missing".into()))?;
                next = last_id(&change).counter + 1;
                all.push(change);
            }
        }
        all.sort_by_key(|c| (c.timestamp, c.lamport, c.id.peer));
        Ok(all)
    }

    /// `changes` as versions, oldest first. Only changes to the text count: one to the title
    /// or the tags has the date of whatever it builds on, and names nobody.
    fn groups(&self, changes: &[ChangeMeta], zone: &str) -> Vec<Group> {
        let body = ContainerID::new_root("body", ContainerType::Text);
        let peers = self.doc().get_map("peers").get_value();
        let day = |seconds| date_in(ms(seconds), zone);
        let mut out: Vec<Group> = vec![];
        // The last change an older Waymark made since the last dated one.
        let mut undated = None;
        let undated_group = |end| Group {
            end,
            at: None,
            origin: Origin::default(),
        };
        for (i, c) in changes.iter().enumerate() {
            let touched = self.doc().get_changed_containers_in(c.id, c.len);
            if !touched.contains(&body) {
                continue;
            }
            // An older Waymark's change can carry a time, the one of what it builds on, but its
            // peer isn't in `peers`.
            let device = field(&peers, &c.id.peer.to_string()).and_then(as_str);
            let Some(device) = device.filter(|_| c.timestamp > 0) else {
                undated = Some(i);
                continue;
            };
            let origin = Origin {
                device: Some(device).filter(|d| !d.is_empty()),
                agent: c.message().strip_prefix("agent:").map(str::to_string),
                import: c.message().strip_prefix("import:").map(str::to_string),
            };
            let restore = c.message() == "restore" && !self.continues(c);
            // Undated changes join this version, except those before any date, and those whose
            // text a restore replaced: that text has to stay a version.
            if let Some(end) = undated.take().filter(|_| out.is_empty() || restore) {
                out.push(undated_group(end));
            }
            match out.last_mut() {
                Some(Group {
                    end,
                    at: Some(at),
                    origin: o,
                }) if !restore
                    && *o == origin
                    && c.timestamp.saturating_sub(*at) <= GAP_SECONDS
                    && day(*at) == day(c.timestamp) =>
                {
                    (*end, *at) = (i, c.timestamp);
                }
                _ => out.push(Group {
                    end: i,
                    at: Some(c.timestamp),
                    origin,
                }),
            }
        }
        out.extend(undated.map(undated_group));
        out
    }

    /// Whether `c` is a later piece of one long change, which Loro stores in several.
    fn continues(&self, c: &ChangeMeta) -> bool {
        c.id.counter > 0
            && (self.doc().get_change(ID::new(c.id.peer, c.id.counter - 1)))
                .is_some_and(|p| p.timestamp == c.timestamp && p.message == c.message)
    }

    /// A page of the note's versions, newest first: the newest ones, or those older than the
    /// version `before`.
    pub(crate) fn versions(&self, before: Option<&str>, zone: &str) -> Result<Vec<NoteVersion>> {
        let changes = self.changes()?;
        let groups = self.groups(&changes, zone);
        let older = match before {
            None => groups.len(),
            // By its last change, not by its token: an edit that arrived since can have changed
            // the tokens of the versions after it.
            Some(before) => {
                let seen = self.doc().try_frontiers_to_vv(&self.known(before)?);
                let seen = seen.map_err(loro_err)?.unwrap_or_default();
                let last = changes.iter().rposition(|c| seen.includes_id(c.id));
                groups.partition_point(|g| Some(g.end) < last)
            }
        };
        let first = older.saturating_sub(HISTORY_PAGE);
        // One fork moved from version to version: a fork each would copy the note every time.
        let doc = self.doc().fork();
        let (mut vv, mut next) = (VersionVector::new(), 0);
        let (mut out, mut text) = (vec![], String::new());
        // From one before the page, which its oldest version is counted against.
        for (i, g) in (groups.into_iter().enumerate())
            .take(older)
            .skip(first.saturating_sub(1))
        {
            for c in &changes[next..=g.end] {
                vv.extend_to_include_last_id(last_id(c));
            }
            next = g.end + 1;
            let version = self.doc().try_vv_to_frontiers(&vv).map_err(loro_err)?;
            doc.checkout(&version).map_err(loro_err)?;
            let older_text = std::mem::replace(&mut text, doc.get_text("body").to_string());
            if i < first {
                continue;
            }
            let (added, removed) = line_counts(&older_text, &text);
            out.push(NoteVersion {
                version: token(&version),
                at: g.at.map(ms),
                device: g.origin.device,
                agent: g.origin.agent,
                import: g.origin.import,
                added,
                removed,
            });
        }
        out.reverse();
        Ok(out)
    }

    /// The text at a version of this note.
    pub(crate) fn version_text(&self, version: &str) -> Result<String> {
        self.known(version)?;
        self.body_at(version)
    }

    /// The version a token stands for, checked to be in this note's history: Loro can panic on
    /// changes it doesn't have.
    fn known(&self, version: &str) -> Result<Frontiers> {
        let ends = self.doc().oplog_vv();
        parse_version(version)
            .ok()
            // As we write them: decoding ignores what follows a complete one.
            .filter(|f| !f.is_empty() && token(f) == version)
            .filter(|f| {
                f.iter().all(|id| {
                    (ends.get(&id.peer)).is_some_and(|end| (0..*end).contains(&id.counter))
                })
            })
            .ok_or_else(|| Error::Invalid("That version isn't in this note's history".into()))
    }
}

impl Vault {
    /// The note's versions, newest first, `HISTORY_PAGE` at a time. `before` is the oldest
    /// version already shown.
    pub fn history(&mut self, id: &str, before: Option<&str>) -> Result<Vec<NoteVersion>> {
        let zone = self.clock().1;
        self.doc(id)?.versions(before, &zone)
    }

    /// The note's text as it was at `version`.
    pub fn version_text(&mut self, id: &str, version: &str) -> Result<String> {
        self.doc(id)?.version_text(version)
    }

    /// What changed in the note's text from `version` to now.
    pub fn version_changes(&mut self, id: &str, version: &str) -> Result<Vec<DiffLine>> {
        let doc = self.doc(id)?;
        Ok(diff_lines(&doc.version_text(version)?, &doc.body()))
    }

    /// Writes the text at `version` back as a new edit, so the text it replaces stays a
    /// version. The title, tags and the rest stay as they are.
    pub fn restore_version(&mut self, id: &str, version: &str) -> Result<NoteMeta> {
        let now = self.clock().0;
        let doc = self.doc(id)?;
        let text = doc.version_text(version)?;
        if text == doc.body() {
            return self.meta_of(id);
        }
        doc.restore_body(&text, now);
        self.touch(id)
    }
}

#[cfg(test)]
mod tests {
    use loro::{ExportMode, Frontiers, ID, LoroDoc};

    use super::*;
    use crate::{AgentEdit, MediaText, NewNote, TextChange, note::Author};

    const T: i64 = 1_700_000_000_000; // 22:13 UTC
    const MIN: i64 = 60_000;

    fn mac(name: &str) -> Author {
        Author {
            device: name.into(),
            agent: None,
        }
    }

    fn agent_on(name: &str) -> Author {
        Author {
            device: name.into(),
            agent: Some("Claude Code".into()),
        }
    }

    fn note() -> NoteDoc {
        NoteDoc::new("n", None, T)
    }

    fn reopened(n: &NoteDoc) -> NoteDoc {
        NoteDoc::from_snapshot(&n.snapshot()).unwrap()
    }

    fn merge(from: &NoteDoc, into: &NoteDoc) {
        let seen = into.doc().oplog_vv();
        let new = ExportMode::updates(&seen);
        let new = from.doc().export(new).unwrap();
        into.doc().import(&new).unwrap();
    }

    /// A text edit by a Waymark that knows nothing of history.
    fn old_waymark(n: &NoteDoc, edit: impl FnOnce(&loro::LoroText)) {
        let doc = LoroDoc::from_snapshot(&n.snapshot()).unwrap();
        edit(&doc.get_text("body"));
        doc.commit();
        let seen = n.doc().oplog_vv();
        let new = ExportMode::updates(&seen);
        n.doc().import(&doc.export(new).unwrap()).unwrap();
    }

    fn append(text: &'static str) -> impl FnOnce(&loro::LoroText) {
        move |t| t.insert(t.len_unicode(), text).unwrap()
    }

    fn versions(n: &NoteDoc) -> Vec<NoteVersion> {
        n.versions(None, "UTC").unwrap()
    }

    /// Every version's text, newest first.
    fn texts(n: &NoteDoc) -> Vec<String> {
        (versions(n).iter())
            .map(|v| n.version_text(&v.version).unwrap())
            .collect()
    }

    fn who(v: &NoteVersion) -> (Option<&str>, Option<&str>) {
        (v.device.as_deref(), v.agent.as_deref())
    }

    #[test]
    fn edits_within_five_minutes_are_one_version() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("one", T);
        n.set_body("one two", T + 4 * MIN);
        let all = versions(&n);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].at, Some(T + 4 * MIN));
        n.set_body("one two three", T + 10 * MIN);
        assert_eq!(texts(&n), ["one two three", "one two"]);
    }

    #[test]
    fn another_computer_or_agent_starts_a_version() {
        let mut a = note();
        a.by(mac("Mac A")).set_body("a", T);
        let mut b = reopened(&a);
        b.by(mac("Mac B")).set_body("ab", T + MIN);
        b.by(agent_on("Mac B")).set_body("abc", T + 2 * MIN);
        let all = versions(&b);
        assert_eq!(
            all.iter().map(who).collect::<Vec<_>>(),
            [
                (Some("Mac B"), Some("Claude Code")),
                (Some("Mac B"), None),
                (Some("Mac A"), None),
            ]
        );
        assert_eq!(texts(&b), ["abc", "ab", "a"]);
    }

    #[test]
    fn two_sessions_on_one_computer_are_one_version() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("one", T);
        let mut n = reopened(&n);
        n.by(mac("Mac A")).set_body("one two", T + MIN);
        assert_eq!(n.doc().oplog_vv().len(), 2);
        assert_eq!(texts(&n), ["one two"]);
    }

    #[test]
    fn a_computer_without_a_name_has_dates_but_no_name() {
        let mut n = note();
        n.set_body("one", T);
        let all = versions(&n);
        assert_eq!((all[0].at, who(&all[0])), (Some(T), (None, None)));
    }

    #[test]
    fn midnight_starts_a_version_in_the_vaults_zone() {
        // 23:58 in Ho Chi Minh City.
        let late = "2026-12-25T16:58:00Z".parse::<jiff::Timestamp>().unwrap();
        let late = late.as_millisecond();
        let mut n = note();
        n.by(mac("Mac A")).set_body("one", late);
        n.set_body("one two", late + 3 * MIN);
        assert_eq!(n.versions(None, "Asia/Ho_Chi_Minh").unwrap().len(), 2);
        assert_eq!(n.versions(None, "UTC").unwrap().len(), 1);
    }

    #[test]
    fn an_import_is_its_own_version() {
        let new = NewNote {
            body: "old text".into(),
            commit_message: Some("import:folder".into()),
            ..Default::default()
        };
        let mut n = NoteDoc::complete("n", &new, T, mac("Mac A"));
        n.set_body("old text, edited", T + 2 * MIN);
        let all = versions(&n);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].import.as_deref(), Some("folder"));
        assert_eq!(who(&all[1]), (Some("Mac A"), None));
        assert_eq!(all[0].import, None);
    }

    /// Recording an agent's edit is a change without a message, dated like the edit itself:
    /// counted, it would show as a version by the user after each of them.
    #[test]
    fn metadata_and_media_text_make_no_version() {
        let mut n = note();
        n.by(agent_on("Mac A")).set_body("text", T);
        n.push_agent_edit(&AgentEdit {
            agent: "Claude Code".into(),
            at: T,
            before: String::new(),
            after: n.version(),
        });
        n.by(mac("Mac A")).set_title("title", T + 10 * MIN);
        n.set_media_text(&"a".repeat(64), &MediaText::Image { lines: vec![] });
        n.set_body("text", T + 20 * MIN);
        let all = versions(&n);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].at, Some(T));
        assert_eq!(who(&all[0]), (Some("Mac A"), Some("Claude Code")));
    }

    #[test]
    fn a_note_with_no_text_has_no_versions() {
        let mut n = note();
        n.set_title("title", T);
        assert_eq!(versions(&n), []);
    }

    #[test]
    fn history_from_before_dates_is_one_earlier_version() {
        let mut n = note();
        for line in ["one\n", "two\n", "three\n"] {
            old_waymark(&n, append(line));
        }
        n.by(mac("Mac A")).set_body("one\ntwo\n", T);
        let all = versions(&n);
        assert_eq!(all.len(), 2);
        assert_eq!((all[1].at, who(&all[1])), (None, (None, None)));
        assert_eq!((all[1].added, all[1].removed), (3, 0));
        assert_eq!(texts(&n), ["one\ntwo\n", "one\ntwo\nthree\n"]);
    }

    /// Loro gives such an edit the time of the one it builds on, so a time alone proves nothing.
    #[test]
    fn an_older_waymarks_edit_joins_the_next_dated_version() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("one", T);
        old_waymark(&n, append(" old"));
        n.set_body("one old two", T + 10 * MIN);
        assert_eq!(texts(&n), ["one old two", "one"]);
    }

    #[test]
    fn an_older_waymarks_last_edit_is_a_version_with_no_time() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("one", T);
        old_waymark(&n, append(" old"));
        let all = versions(&n);
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].at, who(&all[0])), (None, (None, None)));
        assert_eq!(texts(&n), ["one old", "one"]);
    }

    /// "Restoring keeps today's text as a new version": also when an older Waymark wrote it.
    #[test]
    fn restoring_keeps_an_older_waymarks_text() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("one", T);
        old_waymark(&n, append(" old"));
        n.restore_body("one", T + MIN);
        assert_eq!(texts(&n), ["one", "one old", "one"]);
        assert_eq!(versions(&n)[1].at, None);
    }

    /// Loro stores a long change in pieces: each of them says "restore".
    #[test]
    fn a_long_restore_is_one_version() {
        let line = |i: usize| format!("line {i} {}\n", "x".repeat(60));
        let long: String = (0..400).map(line).collect();
        let mut n = note();
        n.by(mac("Mac A")).set_body(&long, T);
        let all = TextChange {
            from: 0,
            to: long.len(),
            insert: "short".into(),
        };
        n.apply_changes(&[all], T + 10 * MIN).unwrap();
        let before = n.doc().len_changes();
        n.restore_body(&long, T + 10 * MIN + 5000);
        assert!(n.doc().len_changes() > before + 1, "in pieces");
        assert!(texts(&n) == [&long, "short", &long]);
    }

    #[test]
    fn the_newest_version_is_the_current_text() {
        const YEAR: i64 = 365 * 24 * 60 * MIN;
        let orders = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        for order in orders {
            let mut first = note();
            first.by(mac("Mac A")).set_body("start\n", T);
            // 0: Mac A and its agent, 1: Mac B, a year ahead, 2: an older Waymark.
            let mut all = [reopened(&first), reopened(&first), reopened(&first)];
            let mut now = T;
            for round in 0..4 {
                for (turn, &i) in order.iter().enumerate() {
                    now += 3 * MIN;
                    let (by, at) = match i {
                        0 if round % 2 == 0 => (mac("Mac A"), now),
                        0 => (agent_on("Mac A"), now),
                        _ => (mac("Mac B"), now + YEAR),
                    };
                    let line = format!("{i} in round {round}\n");
                    if i == 2 {
                        old_waymark(&all[2], |t| t.insert(0, &line).unwrap());
                    } else {
                        let from = [0, all[i].body().encode_utf16().count()][round % 2];
                        let typed = TextChange {
                            from,
                            to: from,
                            insert: line,
                        };
                        all[i].by(by).apply_changes(&[typed], at).unwrap();
                    }
                    // Not every edit has seen the one before it.
                    if (round + turn) % 2 == 0 {
                        merge(&all[i], &all[order[(turn + 1) % 3]]);
                    }
                }
            }
            for i in [0, 1, 2, 0, 1] {
                merge(&all[i], &all[(i + 1) % 3]);
            }
            let list = versions(&all[0]);
            assert!(list.len() > 3, "{order:?}: {list:?}");
            for n in &all {
                assert_eq!(texts(n)[0], n.body(), "{order:?}");
                assert_eq!(versions(n), list, "{order:?}");
            }
        }
    }

    #[test]
    fn a_version_holds_other_devices_edits_up_to_then() {
        let mut a = note();
        a.by(mac("Mac A")).set_body("a\n", T);
        let mut b = reopened(&a);
        b.by(mac("Mac B")).set_body("a\nb\n", T + 10 * MIN);
        a.set_body("A\na\n", T + 20 * MIN);
        merge(&b, &a);
        assert_eq!(texts(&a), ["A\na\nb\n", "a\nb\n", "a\n"]);
    }

    #[test]
    fn counts_are_against_the_next_older_version() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("a\nb\nc", T);
        n.set_body("a\nB\nc\nd", T + 10 * MIN);
        let counts: Vec<_> = (versions(&n).iter())
            .map(|v| (v.added, v.removed))
            .collect();
        assert_eq!(counts, [(2, 1), (3, 0)]);
    }

    #[test]
    fn line_counts_are_those_of_the_diff() {
        // Every pair of short texts over three lines, and a rewrite past `MAX_EDITS`.
        let text = |mut n: usize| {
            let mut s = String::new();
            while n > 0 {
                s.push_str(["a\n", "b\n", "c\n"][n % 3]);
                n /= 3;
            }
            s
        };
        let short: Vec<String> = (0..243).map(text).collect();
        let long = |name: &str| (0..900).map(|i| format!("{name}{i}\nsame\n")).collect();
        let long: [String; 2] = [long("x"), long("y")];
        let pairs = (short.iter()).flat_map(|a| short.iter().map(move |b| (a, b)));
        for (a, b) in pairs.chain([(&long[0], &long[1]), (&long[0], &short[0])]) {
            let d = diff_lines(a, b);
            let count = |kind| d.iter().filter(|l| l.kind == kind).count() as u32;
            let expected = (count(DiffKind::Added), count(DiffKind::Removed));
            assert_eq!(line_counts(a, b), expected, "{a:?} {b:?}");
        }
    }

    /// An edit made offline arrives between two pages: the token held is no longer in the list.
    #[test]
    fn the_next_page_follows_a_version_that_changed_since() {
        let mut a = note();
        a.by(mac("Mac A")).set_body("1", T);
        let mut b = reopened(&a);
        a.set_body("12", T + 20 * MIN);
        a.set_body("123", T + 40 * MIN);
        let shown = versions(&a)[1].version.clone();
        b.by(mac("Mac B")).set_body("b1", T + 10 * MIN);
        merge(&b, &a);
        assert!(versions(&a).iter().all(|v| v.version != shown));
        let older = a.versions(Some(&shown), "UTC").unwrap();
        assert_eq!(older, versions(&a)[2..]);
        assert_eq!(older[0].device.as_deref(), Some("Mac B"));
    }

    #[test]
    fn a_token_that_is_not_this_notes_is_refused() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("text", T);
        let good = versions(&n)[0].version.clone();
        let mut other = note();
        other.set_body("secret", T);
        let peer = n.doc().peer_id();
        let made_up = |peer, counter| token(&Frontiers::from_id(ID::new(peer, counter)));
        for bad in [
            String::new(),
            "z".into(),
            "zz".into(),
            "é".into(),
            "ff".repeat(40),
            token(&Frontiers::new()),
            format!("{good}00"),
            good.replacen('0', "+", 1),
            versions(&other)[0].version.clone(),
            made_up(peer, 1_000_000),
            made_up(peer, -1),
            made_up(peer, i32::MIN),
            made_up(peer, i32::MAX),
            made_up(peer ^ 1, 0),
        ] {
            for e in [
                n.version_text(&bad).unwrap_err(),
                n.versions(Some(&bad), "UTC").unwrap_err(),
            ] {
                assert!(
                    matches!(&e, Error::Invalid(m) if m == "That version isn't in this note's history"),
                    "{bad:?}: {e}"
                );
            }
        }
        assert_eq!(n.version_text(&good).unwrap(), "text");
    }

    /// Dates come from other computers' clocks.
    #[test]
    fn a_date_beyond_any_calendar_is_shown_not_a_panic() {
        let mut n = note();
        n.by(mac("Mac A")).set_body("one", T);
        n.set_body("two", i64::MAX);
        n.doc().get_text("body").insert(0, "x").unwrap();
        n.doc().set_next_commit_timestamp(i64::MAX);
        n.doc().commit();
        assert_eq!(texts(&n)[0], "xtwo");
        assert_eq!(versions(&n)[0].at, Some(i64::MAX));
    }
}
