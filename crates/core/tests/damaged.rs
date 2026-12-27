//! A note's file that can't be read: cut off by a full disk, or changed by something else than
//! Waymark. The other notes go on, and nothing good is replaced by less.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use waymark_core::crypto::{KdfParams, Key, VaultFile, open, seal};
use waymark_core::*;

type Damage = fn(&[u8]) -> Vec<u8>;
const DAMAGE: [(&str, Damage); 4] = [
    ("cut in half", |b| b[..b.len() / 2].to_vec()),
    ("zeros", |b| vec![0; b.len()]),
    ("empty", |_| vec![]),
    ("one bit", one_bit),
];
/// Each kind of damage, with something else about the case true or false. (Not every pair: each
/// save waits for the disk.)
fn cases() -> [(&'static str, Damage, bool); 5] {
    let case = |i: usize, other| (DAMAGE[i].0, DAMAGE[i].1, other);
    [
        case(0, true),
        case(1, false),
        case(2, true),
        case(3, false),
        case(3, true),
    ]
}
/// Leaves the text readable to anyone who looks into the file.
fn one_bit(b: &[u8]) -> Vec<u8> {
    let mut b = b.to_vec();
    let middle = b.len() / 2;
    b.get_mut(middle).into_iter().for_each(|x| *x ^= 1);
    b
}

const A: usize = 0;
const B: usize = 1;
const C: usize = 2;

struct Devices {
    dirs: Vec<tempfile::TempDir>,
    folder: FolderStore,
    key: Key,
    v: Vec<Vault>,
}
/// A workspace with a lock password, and its key: hashing the password is slow.
struct Lock {
    workspace: Vec<u8>,
    id: String,
    key: [u8; 32],
}
fn lock() -> &'static Lock {
    static LOCK: OnceLock<Lock> = OnceLock::new();
    LOCK.get_or_init(|| {
        let d = tempfile::tempdir().unwrap();
        let mut v = Vault::open(d.path()).unwrap();
        v.set_up_lock("open sesame", None, None).unwrap();
        let id = v.lock_status().keys[0].key_id.clone();
        Lock {
            workspace: std::fs::read(d.path().join("workspace.loro")).unwrap(),
            key: v.lock_key_bytes(&id).unwrap(),
            id,
        }
    })
}
fn devices(n: usize) -> Devices {
    let dirs: Vec<_> = (0..=n).map(|_| tempfile::tempdir().unwrap()).collect();
    let (m_kib, t, p) = (64, 1, 1);
    Devices {
        v: (0..n)
            .map(|i| Vault::open(dirs[i].path()).unwrap())
            .collect(),
        folder: FolderStore::new(dirs[n].path()),
        key: VaultFile::create("pw", KdfParams { m_kib, t, p }).1,
        dirs,
    }
}
impl Devices {
    fn try_sync(&mut self, i: usize) -> waymark_core::Result<SyncReport> {
        self.v[i].sync(&self.folder, &self.key, "device")
    }
    fn sync(&mut self, i: usize) -> SyncReport {
        self.try_sync(i).unwrap()
    }
    /// Everyone has everything.
    fn all(&mut self) {
        for _ in 0..2 {
            for i in 0..self.v.len() {
                self.sync(i);
            }
        }
    }
    fn add(&mut self, i: usize, title: &str, body: &str) -> String {
        let id = self.v[i].create_note(None).unwrap().id;
        self.v[i].set_title(&id, title).unwrap();
        self.edit(i, &id, body);
        id
    }
    fn edit(&mut self, i: usize, id: &str, text: &str) {
        self.v[i].apply_edit(id, &ins(text)).unwrap();
        self.v[i].flush().unwrap();
    }
    fn put(&mut self, i: usize, id: &str, notebook: &str) {
        self.v[i].update_meta(id, &to(notebook)).unwrap();
        self.v[i].flush().unwrap();
    }
    fn body(&mut self, i: usize, id: &str) -> String {
        self.v[i].note(id).unwrap().1
    }
    fn data(&self, i: usize) -> &Path {
        self.dirs[i].path()
    }
    fn reopen(&mut self, i: usize) {
        self.v[i] = Vault::open(self.dirs[i].path()).unwrap();
    }
    /// Damages `notes/<name>` while the app is closed. Returns what is there now.
    fn damage(&mut self, i: usize, name: &str, how: Damage) -> Vec<u8> {
        self.v[i].flush().unwrap();
        let path = self.data(i).join("notes").join(name);
        let bytes = how(&std::fs::read(&path).unwrap());
        std::fs::write(&path, &bytes).unwrap();
        self.reopen(i);
        bytes
    }
    fn device_id(&self, i: usize) -> String {
        self.v[i].sync_device_id().unwrap()
    }
    /// Files kept beside the note's own.
    fn kept(&self, i: usize, id: &str) -> Vec<PathBuf> {
        let mut all = files(&self.data(i).join("notes"));
        let own = [format!("{id}.loro"), format!("{id}.locked")];
        all.retain(|p| {
            let name = p.file_name().unwrap().to_str().unwrap();
            name.starts_with(id) && !own.iter().any(|o| o == name)
        });
        all
    }
    /// The files of changes device `i` sent that are still in the folder.
    fn sent(&self, i: usize) -> Vec<PathBuf> {
        let dir = self.folder.root().join("devices").join(self.device_id(i));
        let mut sent = files(&dir);
        sent.retain(|f| f.extension().is_some_and(|e| e == "bin"));
        sent
    }
    /// Takes the last file device `i` sent out of the folder. The result puts it back.
    fn hold_back(&self, i: usize) -> impl FnOnce() + use<> {
        let last = self.sent(i).pop().unwrap();
        let aside = self.data(i).join("aside");
        std::fs::rename(&last, &aside).unwrap();
        move || std::fs::rename(&aside, &last).unwrap()
    }
    /// Its next round is the first after an update from v0.1.0: nothing says what was sent.
    fn as_from_v0_1_0(&self, i: usize) {
        let path = self.data(i).join("sync.json");
        let state = std::fs::read(&path).unwrap();
        let mut state: serde_json::Value = serde_json::from_slice(&state).unwrap();
        state["version"] = 0.into();
        std::fs::write(&path, state.to_string()).unwrap();
    }
    /// Sets up the lock on `A`, which holds its key; the others do from `unlock` on.
    fn set_up_lock(&mut self) {
        let path = self.data(A).join("workspace.loro");
        std::fs::write(path, &lock().workspace).unwrap();
        self.reopen(A);
        self.unlock(A);
    }
    fn unlock(&mut self, i: usize) {
        self.v[i].unlock_with_key(&lock().id, lock().key).unwrap();
    }
}
fn ins(s: &str) -> Vec<TextChange> {
    vec![TextChange {
        from: 0,
        to: 0,
        insert: s.into(),
    }]
}
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut out = vec![];
    for p in rd.flatten().map(|e| e.path()) {
        match p.is_dir() {
            true => out.extend(files(&p)),
            false => out.push(p),
        }
    }
    out.sort();
    out
}
fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}
/// A move there.
fn to(notebook: &str) -> MetaPatch {
    MetaPatch {
        notebook_id: Some(Some(notebook.into())),
        ..Default::default()
    }
}
/// What an agent gets for it.
fn agent(v: &mut Vault, tool: &str, arg: &str, value: &str) -> String {
    let args = serde_json::json!({ arg: value });
    tools::call(v, tool, &args).unwrap_or_else(|e| e.to_string())
}
fn loro(id: &str) -> String {
    format!("{id}.loro")
}
fn titles(v: &Vault) -> Vec<String> {
    let all = v.list_notes(&NoteFilter::default()).unwrap();
    let mut t: Vec<String> = all.into_iter().map(|s| s.meta.title).collect();
    t.sort();
    t
}

#[test]
fn a_damaged_note_is_put_right_and_the_others_go_on() {
    // Whole in the folder either as changes from the start, or only in a snapshot.
    for (how, damage, snapshot) in cases() {
        let case = format!("{how}, snapshot: {snapshot}");
        let mut t = devices(2);
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        if snapshot {
            t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
            t.all();
            let sent = t.folder.root().join("devices").join(t.device_id(A));
            assert!(!sent.join("000000000001.bin").exists(), "{case}");
        }
        let bad = t.damage(B, &loro(&plans), damage);
        t.edit(A, &plans, "elsewhere ");
        t.add(A, "Later", "from A");
        t.add(B, "Mine", "from B");
        t.sync(A);
        let r = t.sync(B);
        assert!(r.unreadable.is_empty(), "{case}: {:?}", r.unreadable);
        assert_eq!(t.body(B, &plans), "elsewhere zanzibar", "{case}");
        assert_eq!(titles(&t.v[B]), ["Later", "Mine", "Plans"], "{case}");
        assert!(t.v[B].unreadable().is_empty(), "{case}");
        // The damaged file is still there, as it was.
        let kept = t.kept(B, &plans);
        assert_eq!(kept.len(), 1, "{case}: {kept:?}");
        assert_eq!(std::fs::read(&kept[0]).unwrap(), bad, "{case}");

        t.reopen(B);
        assert!(t.v[B].unreadable().is_empty(), "{case}");
        t.edit(B, &plans, "again ");
        t.all();
        for i in [A, B] {
            assert_eq!(t.body(i, &plans), "again elsewhere zanzibar", "{case}");
            assert_eq!(titles(&t.v[i]), ["Later", "Mine", "Plans"], "{case}");
        }
        assert_eq!(t.kept(B, &plans).len(), 1, "{case}");
        assert_eq!((t.sync(A).sent, t.sync(B).sent), (0, 0), "{case}");
    }
}

#[test]
fn a_note_nobody_else_has_is_left_alone_and_named() {
    for (how, damage) in DAMAGE {
        let mut t = devices(2);
        t.add(A, "Shared", "x");
        t.all();
        let plans = t.add(B, "Plans", "zanzibar"); // never sent
        let good = std::fs::read(t.data(B).join("notes").join(loro(&plans))).unwrap();
        let bad = t.damage(B, &loro(&plans), damage);
        for round in 0..2 {
            t.add(A, "Later", "from A");
            t.add(B, "Mine", "from B");
            t.sync(A);
            let r = t.sync(B);
            assert_eq!(r.unreadable, ["Plans"], "{how}");
            assert_eq!(r.received, 1, "{how}");
            t.sync(A);
            assert_eq!(titles(&t.v[A]).len(), 3 + 2 * round, "{how}");
            assert_eq!(titles(&t.v[B]).len(), 4 + 2 * round, "{how}");
            assert!(t.v[A].note(&plans).is_err(), "{how}: sent {round}");
        }
        // Nothing here made another note of it, or wrote to it.
        let says = t.v[B].note(&plans).unwrap_err().to_string();
        assert!(says.contains("damaged"), "{how}: {says}");
        assert!(t.v[B].apply_edit(&plans, &ins("y")).is_err(), "{how}");
        assert!(t.v[B].set_title(&plans, "y").is_err(), "{how}");
        assert!(t.v[B].trash_note(&plans).is_err(), "{how}");
        t.v[B].flush().unwrap();
        let path = t.data(B).join("notes").join(loro(&plans));
        assert_eq!(std::fs::read(&path).unwrap(), bad, "{how}");
        assert!(t.kept(B, &plans).is_empty(), "{how}");
        // Its file comes back from a backup.
        std::fs::write(&path, good).unwrap();
        assert!(t.sync(B).unreadable.is_empty(), "{how}");
        assert_eq!(t.body(B, &plans), "zanzibar", "{how}");
        t.all();
        assert_eq!(t.body(A, &plans), "zanzibar", "{how}");
    }
}

/// The folder has the note, but without a change this device had: that would be half a note.
#[test]
fn a_note_waits_for_a_copy_with_all_it_had() {
    let mut t = devices(3);
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
    t.edit(B, &plans, "beach ");
    t.sync(B);
    t.sync(C);
    assert_eq!(t.body(C, &plans), "beach zanzibar");
    let sent = t.folder.root().join("devices").join(t.device_id(B));
    for f in files(&sent) {
        std::fs::remove_file(f).unwrap(); // the folder's tool lost them
    }
    let bad = t.damage(C, &loro(&plans), |b| b[..b.len() / 2].to_vec());
    t.edit(A, &plans, "sunny ");
    t.sync(A);
    for _ in 0..2 {
        assert_eq!(t.sync(C).unreadable, ["Plans"]);
        assert!(t.v[C].note(&plans).is_err());
        t.reopen(C);
    }
    let path = t.data(C).join("notes").join(loro(&plans));
    assert_eq!(std::fs::read(path).unwrap(), bad);
    // B has it whole.
    t.v[B].write_snapshot_now(&t.folder, &t.key).unwrap();
    assert!(t.sync(C).unreadable.is_empty());
    t.all();
    for i in [A, B, C] {
        let body = t.body(i, &plans); // the two were typed at the same place
        let either = ["sunny beach zanzibar", "beach sunny zanzibar"];
        assert!(either.contains(&body.as_str()), "{body}");
    }
}

/// The index still has what was typed here, which no other device ever got.
#[test]
fn typing_that_never_went_out_comes_back_as_a_note_of_its_own() {
    for (how, damage) in &DAMAGE[..2] {
        let mut t = devices(2);
        let diary = t.v[B].create_notebook("Diary", None).unwrap();
        t.v[B].set_notebook_personal(&diary, true).unwrap();
        let plans = t.add(B, "Plans", "zanzibar\nbeach");
        let patch = MetaPatch {
            notebook_id: Some(Some(diary.clone())),
            tags: Some(vec!["trip".into()]),
            ..Default::default()
        };
        t.v[B].update_meta(&plans, &patch).unwrap();
        t.all();
        t.edit(B, &plans, "typed offline\n");
        t.damage(B, &loro(&plans), *damage);
        t.edit(A, &plans, "elsewhere\n");
        t.sync(A);
        assert!(t.sync(B).unreadable.is_empty(), "{how}");
        t.all();
        for i in [A, B] {
            assert_eq!(t.body(i, &plans), "elsewhere\nzanzibar\nbeach", "{how}");
            assert_eq!(titles(&t.v[i]), ["Plans", "Plans (recovered)"], "{how}");
            let all = t.v[i].list_notes(&NoteFilter::default()).unwrap();
            let copy = all.into_iter().find(|s| s.meta.id != plans).unwrap().meta;
            assert_eq!(copy.notebook_id.as_ref(), Some(&diary), "{how}");
            assert_eq!(copy.tags, ["trip"], "{how}");
            let text = "typed offline\nzanzibar\nbeach";
            assert_eq!(t.body(i, &copy.id), text, "{how}");
        }
    }
}

/// Wherever the row or the folder is behind: what was Personal, or had just gone there, doesn't
/// come into the open by a repair. Only a move out of there made elsewhere takes it out.
#[test]
fn a_personal_note_is_not_put_right_in_the_open() {
    let cases = [
        "moved elsewhere",
        "moved here",
        "moved here while locked",
        "moved to different notebooks",
        "moved out elsewhere",
        "moved out elsewhere, its notebook deleted",
    ];
    for case in cases {
        let mut t = devices(2);
        t.set_up_lock();
        let [work, club] = ["Work", "Club"].map(|n| t.v[A].create_notebook(n, None).unwrap());
        let diary = t.v[A].create_notebook("Diary", None).unwrap();
        t.v[A].set_notebook_personal(&diary, true).unwrap();
        let plans = t.add(A, "Plans", "zanzibar");
        let out = case.starts_with("moved out");
        t.put(A, &plans, if out { &diary } else { &work });
        t.all();
        t.unlock(B);
        match case {
            "moved elsewhere" => t.put(A, &plans, &diary),
            "moved here" => t.put(B, &plans, &diary),
            "moved here while locked" => {
                t.v[B].lock_note(&plans).unwrap();
                t.put(B, &plans, &diary);
                t.v[B].remove_lock(&plans).unwrap();
            }
            "moved to different notebooks" => {
                t.put(A, &plans, &diary);
                t.put(B, &plans, &club);
            }
            _ => t.put(A, &plans, &work),
        }
        if case.ends_with("deleted") {
            t.v[A].delete_notebook(&diary).unwrap();
        }
        t.edit(B, &plans, "typed offline\n");
        t.damage(B, &loro(&plans), one_bit);
        t.unlock(B);
        assert!(t.v[B].note(&plans).is_err(), "{case}");
        t.sync(A);
        assert!(t.sync(B).unreadable.is_empty(), "{case}");
        for round in 0..2 {
            // A hears of it in the next round.
            for i in [B, A].into_iter().take(1 + round) {
                let case = format!("{case}, device {i}, round {round}");
                let found = agent(&mut t.v[i], "search_notes", "query", "zanzibar");
                let dir = tempfile::tempdir().unwrap();
                t.v[i].export_markdown(dir.path()).unwrap();
                let text = |f: &PathBuf| std::fs::read_to_string(f).unwrap_or_default();
                let mut written: Vec<_> = files(dir.path());
                written.retain(|f| text(f).contains("zanzibar"));
                if out {
                    assert!(found.contains("[Work]"), "{case}: {found}");
                    assert_eq!(found.matches("Plans").count(), 1, "{case}: {found}");
                    assert_eq!(written, [dir.path().join("Work/Plans.md")], "{case}");
                } else {
                    assert_eq!(found, "No notes match.", "{case}");
                    assert!(written.is_empty(), "{case}: {written:?}");
                }
            }
            t.all();
        }
        let both = ["Plans", "Plans (recovered)"];
        assert_eq!(titles(&t.v[B]), both, "{case}");
        assert_eq!(titles(&t.v[A]), both, "{case}");
    }
}

/// Not only the text was in the damaged file. What was changed elsewhere meanwhile stays too.
#[test]
fn what_else_was_changed_here_and_not_sent_holds() {
    let mut t = devices(2);
    let work = t.v[A].create_notebook("Work", None).unwrap();
    let plans = t.add(A, "Plans", "zanzibar");
    let gone = t.add(A, "Gone", "quagga");
    let back = t.add(A, "Back", "okapi");
    let secret = t.add(A, "Secret", "tapir");
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    let tags = |s: &str| MetaPatch {
        tags: Some(s.split(' ').map(String::from).collect()),
        ..Default::default()
    };
    t.v[A].update_meta(&plans, &tags("old")).unwrap();
    t.v[A].trash_note(&back).unwrap();
    let at = "2030-01-02T09:00";
    (t.v[A].set_reminder(&gone, at, "UTC", Repeat::None, None)).unwrap();
    t.all();
    t.put(B, &plans, &work);
    t.v[B].update_meta(&plans, &tags("trip sea")).unwrap();
    let status = |s| MetaPatch {
        status: Some(Some(s)),
        pinned: Some(true),
        ..Default::default()
    };
    t.v[B].update_meta(&plans, &status(Status::Active)).unwrap();
    t.v[B].trash_note(&gone).unwrap();
    t.v[B].restore_note(&back).unwrap();
    t.v[B].trash_note(&secret).unwrap();
    for id in [&plans, &gone, &back, &secret] {
        t.damage(B, &loro(id), one_bit);
        assert!(t.v[B].note(id).is_err());
    }
    t.v[A].set_due(&plans, Some("2030-01-02"), None).unwrap();
    t.v[A].update_meta(&gone, &status(Status::OnHold)).unwrap();
    t.edit(A, &plans, "elsewhere ");
    t.v[A].update_meta(&plans, &tags("old food")).unwrap();
    // It was Personal when it went to the Trash there, and stays so.
    t.put(A, &secret, &diary);
    t.v[A].trash_note(&secret).unwrap();
    t.v[A].set_notebook_personal(&diary, false).unwrap();
    t.sync(A);
    assert!(t.sync(B).unreadable.is_empty());
    t.all();
    for i in [B, A] {
        let m = t.v[i].note(&secret).unwrap().0;
        assert!(m.trashed && t.v[i].hidden_from_agents(&m), "device {i}");
        assert_eq!(titles(&t.v[i]), ["Back", "Plans"], "device {i}");
        let (m, body) = t.v[i].note(&plans).unwrap();
        assert_eq!(body, "elsewhere zanzibar", "device {i}");
        assert_eq!(m.notebook_id.as_ref(), Some(&work), "device {i}");
        assert_eq!(m.tags, ["food", "trip", "sea"], "device {i}");
        assert_eq!((m.status, m.pinned), (Some(Status::Active), true));
        assert_eq!(m.due.as_deref(), Some("2030-01-02"), "device {i}");
        let m = t.v[i].note(&gone).unwrap().0;
        assert_eq!((m.trashed, m.reminder), (true, None), "device {i}");
        assert_eq!(m.status, Some(Status::OnHold), "device {i}");
        assert!(!t.v[i].note(&back).unwrap().0.trashed, "device {i}");
    }
}

/// The row differs as well when a change that came still waits for another: that is no change made
/// here.
#[test]
fn a_change_that_waited_is_not_undone() {
    let mut t = devices(3);
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.edit(A, &plans, "sunny ");
    t.sync(A);
    t.sync(C);
    t.v[C].trash_note(&plans).unwrap(); // knowing A's change
    t.sync(C);
    let back = t.hold_back(A); // it is still on its way to B
    t.sync(B);
    assert_eq!(titles(&t.v[B]), ["Plans"]);
    t.damage(B, &loro(&plans), one_bit);
    back();
    t.sync(B);
    t.all();
    for i in [A, B, C] {
        assert!(t.v[i].note(&plans).unwrap().0.trashed, "device {i}");
    }
}

/// The same with something of its own not sent yet: the move that waits is into Personal.
#[test]
fn a_move_into_personal_that_waited_is_not_undone() {
    let mut t = devices(3);
    let work = t.v[A].create_notebook("Work", None).unwrap();
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    let plans = t.add(A, "Plans", "zanzibar");
    t.put(A, &plans, &work);
    t.all();
    t.edit(A, &plans, "sunny ");
    t.sync(A);
    t.sync(C);
    t.put(C, &plans, &diary); // knowing A's change
    t.sync(C);
    let back = t.hold_back(A);
    t.sync(B);
    t.edit(B, &plans, "typed offline ");
    t.damage(B, &loro(&plans), one_bit);
    back();
    t.sync(B);
    for round in 0..2 {
        for i in [B, A, C].into_iter().take(1 + 2 * round) {
            let found = agent(&mut t.v[i], "search_notes", "query", "zanzibar");
            assert_eq!(found, "No notes match.", "device {i}");
            let all = t.v[i].list_notes(&NoteFilter::default()).unwrap();
            assert!((all.iter()).all(|s| s.meta.notebook_id.as_ref() == Some(&diary)));
            assert_eq!(titles(&t.v[i]), ["Plans", "Plans (recovered)"]);
        }
        t.all();
    }
}

/// The first round after an update from v0.1.0 knows nothing of what was sent. The damaged note had
/// stopped sync there, and the person went on elsewhere.
#[test]
fn an_old_row_does_not_undo_what_was_changed_elsewhere() {
    for case in ["older", "older, Personal", "newer"] {
        let mut t = devices(2);
        let [work, club] = ["Work", "Club"].map(|n| t.v[A].create_notebook(n, None).unwrap());
        let diary = t.v[A].create_notebook("Diary", None).unwrap();
        t.v[A].set_notebook_personal(&diary, true).unwrap();
        let plans = t.add(A, "Plans", "zanzibar");
        let set = |notebook: &str, tag: &str, status| MetaPatch {
            tags: Some(vec![tag.into()]),
            status: Some(Some(status)),
            ..to(notebook)
        };
        t.v[A]
            .update_meta(&plans, &set(&work, "one", Status::Active))
            .unwrap();
        t.all();
        let here = set(
            if case.ends_with("Personal") {
                &diary
            } else {
                &club
            },
            "two",
            Status::OnHold,
        );
        if case != "newer" {
            t.v[B].update_meta(&plans, &here).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        t.v[A]
            .update_meta(&plans, &set(&work, "done", Status::Completed))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if case == "newer" {
            t.v[B].update_meta(&plans, &here).unwrap();
        }
        t.damage(B, &loro(&plans), one_bit);
        t.as_from_v0_1_0(B);
        t.sync(A);
        assert!(t.sync(B).unreadable.is_empty(), "{case}");
        t.all();
        for i in [A, B] {
            let m = t.v[i].note(&plans).unwrap().0;
            let (nb, tags, status) = match case {
                "older" => (&work, vec!["done"], Status::Completed),
                // Nobody can tell which move was the last.
                "older, Personal" => (&diary, vec!["done"], Status::Completed),
                _ => (&club, vec!["done", "two"], Status::OnHold),
            };
            assert_eq!(m.notebook_id.as_ref(), Some(nb), "{case}, device {i}");
            assert_eq!(
                (m.tags, m.status),
                (tags.iter().map(|t| t.to_string()).collect(), Some(status)),
                "{case}, device {i}"
            );
        }
    }
}

/// Without the lock key the damaged file is sealed with the vault key. It keeps the note's place
/// also when the lock is removed before what it had has come again.
#[test]
fn a_note_does_not_start_anew_once_its_lock_is_removed() {
    for reopened in [false, true] {
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        t.edit(B, &plans, "typed on B ");
        t.sync(B);
        t.damage(B, &loro(&plans), one_bit);
        let back = t.hold_back(B); // on its way to A
        t.v[A].lock_note(&plans).unwrap();
        t.sync(A);
        t.v[A].remove_lock(&plans).unwrap();
        back();
        t.sync(B);
        if reopened {
            t.reopen(B);
        }
        for n in 0..4 {
            t.sync(A);
            t.edit(A, &plans, &format!("{n} "));
            t.sync(A);
            t.sync(B);
        }
        assert!(t.v[B].unreadable().is_empty(), "reopened: {reopened}");
        for i in [A, B] {
            let body = t.body(i, &plans);
            assert_eq!(
                body, "3 2 1 0 typed on B zanzibar",
                "reopened: {reopened}, device {i}"
            );
        }
    }
}

/// While the folder was read, whatever was writing the file finished it.
#[test]
fn a_file_that_is_whole_again_is_not_replaced() {
    type Reply<T> = std::result::Result<T, StoreError>;
    struct Slow<'a>(&'a FolderStore, PathBuf, Vec<u8>, AtomicUsize);
    impl SyncStore for Slow<'_> {
        fn write(&self, rel: &str, bytes: &[u8]) -> Reply<()> {
            self.0.write(rel, bytes)
        }
        fn read(&self, rel: &str) -> Reply<Vec<u8>> {
            self.0.read(rel)
        }
        fn remove(&self, rel: &str) -> Reply<()> {
            self.0.remove(rel)
        }
        fn list(&self, dir: &str) -> Reply<Vec<String>> {
            // The first time is for what others sent, the second for the damaged note.
            if dir == "snapshots" && self.3.fetch_add(1, Relaxed) == 1 {
                std::fs::write(&self.1, &self.2).unwrap();
            }
            self.0.list(dir)
        }
        fn devices(&self) -> Reply<Vec<String>> {
            self.0.devices()
        }
        fn remove_device(&self, id: &str) -> Reply<()> {
            self.0.remove_device(id)
        }
    }
    let mut t = devices(1);
    let plans = t.add(A, "Plans", "zanzibar\nbeach");
    t.sync(A);
    let change = TextChange {
        from: 9,
        to: 14,
        insert: "typed offline".into(),
    };
    t.v[A].apply_edit(&plans, &[change]).unwrap();
    t.v[A].flush().unwrap();
    let path = t.data(A).join("notes").join(loro(&plans));
    let good = std::fs::read(&path).unwrap();
    t.damage(A, &loro(&plans), one_bit);
    assert!(t.v[A].note(&plans).is_err());
    let slow = Slow(&t.folder, path, good, AtomicUsize::new(0));
    let r = t.v[A].sync(&slow, &t.key, "device").unwrap();
    assert!(slow.3.into_inner() > 1);
    assert!(r.unreadable.is_empty());
    assert_eq!(titles(&t.v[A]), ["Plans"]);
    assert_eq!(t.body(A, &plans), "zanzibar\ntyped offline");
    assert!(t.kept(A, &plans).is_empty());
}

#[test]
fn a_damaged_note_trashed_or_deleted_elsewhere() {
    for (how, damage) in [DAMAGE[0], DAMAGE[3]] {
        let mut t = devices(2);
        let plans = t.add(A, "Plans", "zanzibar");
        t.add(A, "Other", "x");
        t.all();
        t.damage(B, &loro(&plans), damage);
        t.v[A].trash_note(&plans).unwrap();
        t.sync(A);
        assert!(t.sync(B).unreadable.is_empty(), "{how}");
        assert_eq!(titles(&t.v[B]), ["Other"], "{how}");
        assert!(t.v[B].note(&plans).unwrap().0.trashed, "{how}");
        // Damaged once more, and deleted for good: neither file stays.
        t.damage(B, &loro(&plans), damage);
        assert!(t.v[B].note(&plans).is_err());
        t.v[A].empty_trash().unwrap();
        t.sync(A);
        let r = t.sync(B);
        assert!(r.unreadable.is_empty(), "{how}: {:?}", r.unreadable);
        assert!(t.v[B].unreadable().is_empty(), "{how}");
        for f in files(&t.data(B).join("notes")) {
            let name = f.file_name().unwrap().to_str().unwrap();
            assert!(!name.starts_with(&plans), "{how}: {name}");
        }
        t.all();
        assert_eq!(titles(&t.v[A]), ["Other"], "{how}");
    }
}

/// The plain file was damaged here before the lock came. What it holds may still be text.
#[test]
fn a_damaged_note_locked_elsewhere_leaves_no_readable_piece() {
    for (how, damage, key_held) in cases() {
        let case = format!("{how}, key held: {key_held}");
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        t.damage(B, &loro(&plans), damage);
        if key_held {
            t.unlock(B);
        }
        t.v[A].lock_note(&plans).unwrap();
        t.add(A, "Later", "from A");
        t.sync(A);
        t.sync(B);
        // It takes the key to see whether what came has all that was here.
        let left: &[&str] = if key_held { &[] } else { &["Plans"] };
        assert_eq!(t.sync(B).unreadable, left, "{case}");
        assert_eq!(titles(&t.v[B]), ["Later", "Plans"], "{case}");
        for f in files(t.data(B)) {
            let bytes = std::fs::read(&f).unwrap();
            assert!(!holds(&bytes, "zanzibar"), "{case}: {f:?}");
        }
        t.unlock(B);
        assert!(t.sync(B).unreadable.is_empty(), "{case}");
        assert_eq!(t.kept(B, &plans).len(), 1, "{case}");
        assert_eq!(t.body(B, &plans), "zanzibar", "{case}");
        t.edit(B, &plans, "beach ");
        t.all();
        assert_eq!(t.body(A, &plans), "beach zanzibar", "{case}");
    }
}

/// Put right first, locked later: the damaged file kept beside it can still show the text.
#[test]
fn locking_a_note_seals_its_damaged_file_too() {
    for by in [A, B] {
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        t.damage(B, &loro(&plans), one_bit);
        t.edit(A, &plans, "beach ");
        t.all();
        let kept = t.kept(B, &plans);
        assert_eq!(kept.len(), 1);
        assert!(holds(&std::fs::read(&kept[0]).unwrap(), "zanzibar"));
        t.unlock(B);
        t.v[by].lock_note(&plans).unwrap();
        t.all();
        for f in files(t.data(B)) {
            let bytes = std::fs::read(&f).unwrap();
            assert!(!holds(&bytes, "zanzibar"), "locked by {by}: {f:?}");
        }
        assert_eq!(t.kept(B, &plans).len(), 1, "locked by {by}");
        assert_eq!(t.body(B, &plans), "beach zanzibar");
    }
}

#[test]
fn a_damaged_locked_note_is_put_right_once_its_key_is_held() {
    for (how, damage, key_held) in cases() {
        let case = format!("{how}, key held: {key_held}");
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.all();
        t.unlock(B);
        assert_eq!(t.body(B, &plans), "zanzibar", "{case}");
        t.sync(B);
        let name = format!("{plans}.locked");
        assert!(t.data(B).join("notes").join(&name).exists(), "{case}");
        let bad = t.damage(B, &name, damage);
        if key_held {
            t.unlock(B);
        }
        t.edit(A, &plans, "elsewhere ");
        t.add(A, "Later", "from A");
        t.sync(A);
        t.sync(B);
        assert_eq!(titles(&t.v[B]), ["Later", "Plans"], "{case}");
        if !key_held {
            t.unlock(B);
            // Until the round after: said in words, with the title only.
            assert!(t.v[B].note(&plans).is_err(), "{case}");
        }
        let r = t.sync(B);
        assert!(r.unreadable.is_empty(), "{case}: {:?}", r.unreadable);
        assert_eq!(t.body(B, &plans), "elsewhere zanzibar", "{case}");
        let kept = t.kept(B, &plans);
        assert_eq!(kept.len(), 1, "{case}");
        assert_eq!(std::fs::read(&kept[0]).unwrap(), bad, "{case}");
        for f in files(t.data(B)) {
            let bytes = std::fs::read(&f).unwrap();
            assert!(!holds(&bytes, "zanzibar"), "{case}: {f:?}");
        }
        t.edit(B, &plans, "again ");
        t.all();
        for i in [A, B] {
            assert_eq!(t.body(i, &plans), "again elsewhere zanzibar", "{case}");
        }
    }
}

/// The locked note exists only here: it stays as it is, and only its title is said.
#[test]
fn a_damaged_locked_note_nobody_has_is_named_by_its_title() {
    let mut t = devices(2);
    t.set_up_lock();
    t.add(A, "Shared", "x");
    t.all();
    let plans = t.add(A, "Plans", "zanzibar");
    t.v[A].lock_note(&plans).unwrap();
    let name = format!("{plans}.locked");
    let bad = t.damage(A, &name, one_bit);
    // Without its key nobody can tell.
    assert!(t.sync(A).unreadable.is_empty());
    t.unlock(A);
    assert!(t.v[A].note(&plans).is_err());
    t.add(B, "Later", "from B");
    t.sync(B);
    for _ in 0..2 {
        assert_eq!(t.sync(A).unreadable, ["Plans"]);
    }
    assert_eq!(titles(&t.v[A]), ["Later", "Plans", "Shared"]);
    let path = t.data(A).join("notes").join(&name);
    assert_eq!(std::fs::read(path).unwrap(), bad);
    // Other devices get no damaged copy in a snapshot, and no empty note.
    t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
    t.unlock(B);
    t.all();
    assert!(files(&t.data(B).join("pending").join(&plans)).is_empty());
    assert!(t.v[B].note(&plans).is_err());
}

/// The only whole copy left in the folder is in this device's own snapshot. The next one takes
/// its place, and has to have the note too.
#[test]
fn a_snapshot_keeps_what_the_folder_has_of_a_damaged_note() {
    let mut t = devices(3);
    let plans = t.add(B, "Plans", "zanzibar");
    t.sync(B);
    t.v[B].write_snapshot_now(&t.folder, &t.key).unwrap();
    t.sync(B);
    t.edit(B, &plans, "beach ");
    t.sync(B);
    let last = files(&t.folder.root().join("devices").join(t.device_id(B)));
    for f in last.iter().filter(|f| f.extension().is_some()) {
        std::fs::remove_file(f).unwrap(); // the folder's tool lost it
    }
    t.damage(B, &loro(&plans), DAMAGE[0].1);
    t.v[B].write_snapshot_now(&t.folder, &t.key).unwrap();
    assert_eq!(t.sync(B).unreadable, ["Plans"]);
    assert_eq!(files(&t.folder.root().join("snapshots")).len(), 1);
    t.sync(C);
    assert_eq!(t.body(C, &plans), "zanzibar");
}

/// The same for a locked note, with its key held or not.
#[test]
fn a_snapshot_keeps_what_the_folder_has_of_a_damaged_locked_note() {
    for key_held in [true, false] {
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.sync(A);
        t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
        t.edit(A, &plans, "beach ");
        t.sync(A);
        for f in files(&t.folder.root().join("devices").join(t.device_id(A))) {
            if f.extension().is_some() {
                std::fs::remove_file(f).unwrap(); // the folder's tool lost it
            }
        }
        t.damage(A, &format!("{plans}.locked"), one_bit);
        t.unlock(A);
        assert!(t.v[A].note(&plans).is_err());
        if !key_held {
            t.v[A].lock_now().unwrap();
        }
        for _ in 0..2 {
            t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
        }
        assert_eq!(t.sync(A).unreadable, ["Plans"], "key held: {key_held}");
        t.sync(B);
        t.unlock(B); // the lock came with that round
        t.sync(B);
        assert_eq!(t.body(B, &plans), "zanzibar", "key held: {key_held}");
    }
}

/// Removing a device deletes its files, and with them the only whole copy.
#[test]
fn removing_a_device_keeps_what_it_had_of_a_damaged_note() {
    let mut t = devices(3);
    let plans = t.add(A, "Plans", "zanzibar");
    t.sync(A);
    t.sync(B);
    t.damage(B, &loro(&plans), DAMAGE[2].1);
    let a = t.device_id(A);
    t.v[B]
        .forget_device(&t.folder, &t.key, "device", &a)
        .unwrap();
    assert_eq!(t.body(B, &plans), "zanzibar");
    t.sync(C);
    assert_eq!(t.body(C, &plans), "zanzibar");
}

/// Builds the file a device sends next, with `entries` in it.
fn send(t: &Devices, dev: &str, seq: u64, entries: &[(String, Vec<u8>)]) {
    let mut body = vec![];
    for (k, v) in entries {
        for part in [k.as_bytes(), v] {
            body.extend((part.len() as u32).to_le_bytes());
            body.extend(part);
        }
    }
    let rel = format!("devices/{dev}/{seq:012}.bin");
    let sealed = seal(&t.key, rel.as_bytes(), &body);
    let path = t.folder.root().join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, sealed).unwrap();
}

/// v0.1.0 sends a damaged file on, sealed like any other change.
#[test]
fn a_damaged_note_that_arrives_stops_nothing() {
    for (how, damage, locked) in cases() {
        let case = format!("{how}, locked: {locked}");
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        if locked {
            t.v[A].lock_note(&plans).unwrap();
        }
        let other = t.add(A, "Other", "x");
        t.all();
        t.unlock(B);
        t.sync(B);
        let whole = std::fs::read(t.data(A).join("notes").join(loro(&other))).unwrap();
        let bad = damage(&whole);
        let mut sent = vec![
            (format!("note:{plans}"), bad.clone()),
            ("note:0198-never-seen".into(), bad.clone()),
            (format!("note:{other}"), whole.clone()),
            ("note:0198-another".into(), whole.clone()), // not that note
        ];
        if locked {
            let aad = format!("waymark locked note {plans}");
            let sealed = seal(&Key(lock().key), aad.as_bytes(), &bad);
            sent.push((format!("lnote:{plans}"), sealed));
        }
        send(&t, "old-device", 1, &sent);
        t.add(A, "Later", "from A");
        t.sync(A);
        for _ in 0..2 {
            let r = t.sync(B);
            assert!(r.unreadable.is_empty(), "{case}: {:?}", r.unreadable);
        }
        assert_eq!(titles(&t.v[B]), ["Later", "Other", "Plans"], "{case}");
        t.reopen(B);
        t.unlock(B);
        t.edit(A, &plans, "elsewhere ");
        t.all();
        assert_eq!(t.body(B, &plans), "elsewhere zanzibar", "{case}");
        // Nor does it go on from here.
        t.v[B].write_snapshot_now(&t.folder, &t.key).unwrap();
        t.all();
        assert_eq!(titles(&t.v[A]), ["Later", "Other", "Plans"], "{case}");
    }
}

/// A change file or snapshot that is damaged on its way holds up only the device it is from,
/// and is read once it is whole.
#[test]
fn a_damaged_file_in_the_folder_holds_up_only_its_device() {
    for (how, damage, snapshot) in cases() {
        let case = format!("{how}, snapshot: {snapshot}");
        let mut t = devices(3);
        t.add(A, "From A", "x");
        t.sync(A);
        if snapshot {
            t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
            t.sync(A);
        }
        let dir = match snapshot {
            true => t.folder.root().join("snapshots"),
            false => t.folder.root().join("devices").join(t.device_id(A)),
        };
        let file = files(&dir)
            .into_iter()
            .find(|f| f.extension().is_some())
            .unwrap();
        let good = std::fs::read(&file).unwrap();
        std::fs::write(&file, damage(&good)).unwrap();
        t.add(B, "From B", "x");
        t.sync(B);
        for _ in 0..2 {
            assert_eq!(t.sync(C).skipped, 1, "{case}");
            assert_eq!(titles(&t.v[C]), ["From B"], "{case}");
        }
        std::fs::write(&file, good).unwrap();
        assert_eq!(t.sync(C).skipped, 0, "{case}");
        assert_eq!(titles(&t.v[C]), ["From A", "From B"], "{case}");
    }
}

/// An unused image goes after 30 days, but nobody can tell what a damaged note uses.
#[test]
fn images_stay_while_a_note_cannot_be_read() {
    let mut t = devices(1);
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), b"picture"].concat();
    let hash = t.v[A].add_image(&png).unwrap();
    let plans = t.add(A, "Plans", &format!("![](wm-img://{hash})"));
    t.damage(A, &loro(&plans), DAMAGE[0].1);
    std::fs::remove_file(t.data(A).join("index.sqlite")).unwrap();
    t.reopen(A);
    let later = now_ms() + 40 * 24 * 3600 * 1000;
    assert!(t.v[A].collect_images(later).unwrap().is_empty());
    assert!(t.v[A].image(&hash).is_ok());
}

#[test]
fn a_vault_opens_and_works_with_a_damaged_note() {
    for (how, damage, index_gone) in cases() {
        let case = format!("{how}, index gone: {index_gone}");
        let mut t = devices(1);
        let out = tempfile::tempdir().unwrap();
        let plans = t.add(A, "Plans", "zanzibar");
        let other = t.add(A, "Other", "quagga");
        t.add(A, "Links", "[[Other]] and [[Plans]]");
        t.v[A].export_markdown(out.path()).unwrap();
        let before = std::fs::read(out.path().join("Plans.md")).unwrap();
        t.damage(A, &loro(&plans), damage);
        if index_gone {
            std::fs::remove_file(t.data(A).join("index.sqlite")).unwrap();
            t.reopen(A);
            assert_eq!(t.v[A].unreadable(), [plans.as_str()], "{case}");
        }
        assert_eq!(t.v[A].search("quagga").unwrap().len(), 1, "{case}");
        assert_eq!(t.v[A].backlinks(&other).unwrap().len(), 1, "{case}");
        t.edit(A, &other, "striped ");
        t.v[A].set_title(&other, "Zebra").unwrap();
        // Its file from the last export is the newest readable copy there is.
        t.v[A].export_markdown(out.path()).unwrap();
        t.v[A].export_markdown(out.path()).unwrap();
        assert_eq!(
            std::fs::read(out.path().join("Plans.md")).unwrap(),
            before,
            "{case}"
        );
        let zebra = std::fs::read_to_string(out.path().join("Zebra.md")).unwrap();
        assert!(zebra.contains("striped quagga"), "{case}");
        assert!(!out.path().join("Other.md").exists(), "{case}");

        let says = t.v[A].note(&plans).unwrap_err().to_string();
        assert!(says.contains("damaged"), "{case}: {says}");
        assert_eq!(t.v[A].unreadable(), [plans.as_str()], "{case}");
        let args = serde_json::json!({ "id": plans });
        let read = tools::call(&mut t.v[A], "read_note", &args);
        // Without its row it could be a Personal one, for all anyone knows.
        let says = if index_gone { "not found" } else { "damaged" };
        assert!(read.unwrap_err().to_string().contains(says), "{case}");
    }
}

/// Whole, but not this note: put there by a sync tool or by hand.
#[test]
fn a_file_with_another_notes_text_is_damaged_too() {
    let mut t = devices(2);
    let plans = t.add(A, "Plans", "zanzibar");
    let other = t.add(A, "Other", "quagga");
    t.all();
    let notes = t.data(B).join("notes");
    std::fs::copy(notes.join(loro(&other)), notes.join(loro(&plans))).unwrap();
    t.reopen(B);
    t.edit(A, &plans, "beach ");
    t.sync(A);
    assert!(t.sync(B).unreadable.is_empty());
    for i in [A, B] {
        assert_eq!(t.body(i, &plans), "beach zanzibar");
        assert_eq!(t.body(i, &other), "quagga");
    }
    assert_eq!(t.kept(B, &plans).len(), 1);
}

/// Not damaged as far as anyone knows: the round goes on, and the file is left as it is.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_opened_just_now_is_not_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let mut t = devices(2);
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.reopen(B);
    let path = t.data(B).join("notes").join(loro(&plans));
    let may = |mode| std::fs::set_permissions(&path, PermissionsExt::from_mode(mode)).unwrap();
    may(0o000);
    if std::fs::read(&path).is_ok() {
        return; // run by root
    }
    t.edit(A, &plans, "elsewhere ");
    t.add(A, "Later", "from A");
    t.sync(A);
    for _ in 0..2 {
        assert_eq!(t.sync(B).unreadable, ["Plans"]);
    }
    assert_eq!(titles(&t.v[B]), ["Later", "Plans"]);
    assert!(t.kept(B, &plans).is_empty());
    may(0o600);
    assert!(t.sync(B).unreadable.is_empty());
    assert_eq!(t.body(B, &plans), "elsewhere zanzibar");
    assert!(t.kept(B, &plans).is_empty());
}

/// The same for a sealed file, also once its lock is gone.
#[cfg(unix)]
#[test]
fn a_sealed_file_that_cannot_be_opened_just_now_stops_no_round() {
    use std::os::unix::fs::PermissionsExt;
    for removed_elsewhere in [false, true] {
        let case = format!("removed elsewhere: {removed_elsewhere}");
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.all();
        t.unlock(B);
        t.all();
        t.reopen(B);
        t.unlock(B);
        let path = t.data(B).join(format!("notes/{plans}.locked"));
        let may = |mode| std::fs::set_permissions(&path, PermissionsExt::from_mode(mode)).unwrap();
        may(0o000);
        if std::fs::read(&path).is_ok() {
            return; // run by root
        }
        if removed_elsewhere {
            t.v[A].remove_lock(&plans).unwrap();
        }
        t.edit(A, &plans, "beach ");
        t.add(A, "Later", "from A");
        t.sync(A);
        for _ in 0..2 {
            t.try_sync(B).unwrap_or_else(|e| panic!("{e}: {case}"));
            let snapshot = t.v[B].write_snapshot_now(&t.folder, &t.key);
            snapshot.unwrap_or_else(|e| panic!("{e}: {case}, snapshot"));
        }
        assert_eq!(titles(&t.v[B]), ["Later", "Plans"], "{case}");
        may(0o600);
        t.all();
        assert_eq!(t.body(B, &plans), "beach zanzibar", "{case}");
        assert_eq!(t.body(A, &plans), "beach zanzibar", "{case}");
        assert!(t.sync(B).unreadable.is_empty(), "{case}");
    }
}

/// "note 2.loro" and the like, from a sync tool that found two versions of the vault folder.
#[test]
fn a_file_with_a_strange_name_among_the_notes_stops_nothing() {
    let mut t = devices(2);
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    let notes = t.data(A).join("notes");
    for name in [
        format!("{plans} 2.loro"),
        format!("{plans} (conflict).locked"),
        ".loro".into(),
    ] {
        std::fs::copy(notes.join(loro(&plans)), notes.join(name)).unwrap();
    }
    t.reopen(A);
    assert_eq!(titles(&t.v[A]), ["Plans"]);
    t.edit(A, &plans, "beach ");
    t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
    t.all();
    assert_eq!(t.body(B, &plans), "beach zanzibar");
    assert_eq!(files(&notes).len(), 4);
}

/// What `kept` files hold when they had to be sealed can be opened with the same key as the note.
#[test]
fn a_sealed_damaged_file_opens_with_the_lock_key() {
    let mut t = devices(2);
    t.set_up_lock();
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    let bad = t.damage(B, &loro(&plans), one_bit);
    t.unlock(B);
    t.v[A].lock_note(&plans).unwrap();
    t.all();
    let sealed = std::fs::read(&t.kept(B, &plans)[0]).unwrap();
    let aad = format!("waymark locked note {plans}");
    assert_eq!(
        open(&Key(lock().key), aad.as_bytes(), &sealed).unwrap(),
        bad
    );
}

/// The device that locks a note, or removes its lock, needn't have all that the damaged file had.
/// What it sends isn't the whole note then, though it is one.
#[test]
fn a_half_note_from_a_lock_change_does_not_pass_for_the_damaged_one() {
    for (locked_before, key_held) in [(false, true), (false, false), (true, true)] {
        let case = format!("locked before: {locked_before}, key held: {key_held}");
        let mut t = devices(3);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        (B..=C).for_each(|i| t.unlock(i));
        if locked_before {
            t.v[A].lock_note(&plans).unwrap();
            t.all();
        }
        t.edit(A, &plans, "beach ");
        t.sync(A);
        t.sync(C);
        assert_eq!(t.body(C, &plans), "beach zanzibar", "{case}");
        let name = match locked_before {
            true => format!("{plans}.locked"),
            false => loro(&plans),
        };
        if locked_before {
            t.v[C].set_title(&plans, "Trips").unwrap();
        }
        t.damage(C, &name, one_bit);
        if key_held {
            t.unlock(C);
        }
        // B doesn't know of the beach yet, nor does what it sends first.
        match locked_before {
            true => drop(t.v[B].remove_lock(&plans).unwrap()),
            false => drop(t.v[B].lock_note(&plans).unwrap()),
        }
        t.sync(B);
        for round in 0..3 {
            let r = t.sync(C);
            if !key_held {
                assert!(t.v[C].note(&plans).is_err(), "{case}");
                t.unlock(C);
                t.sync(C);
            }
            // Until B has sent on what came to it sealed, the note is only named.
            if !(locked_before && round == 0 && r.unreadable.len() == 1) {
                assert_eq!(t.body(C, &plans), "beach zanzibar", "{case}, {round}");
            }
            t.sync(A);
            t.sync(B);
            t.reopen(C);
            if key_held {
                t.unlock(C);
            }
        }
        t.unlock(C);
        for i in [A, B, C] {
            assert_eq!(t.body(i, &plans), "beach zanzibar", "{case}, device {i}");
            assert_eq!(titles(&t.v[i]).len(), 1, "{case}: nothing to recover");
        }
        for f in files(&t.data(C).join("notes")) {
            let readable = holds(&std::fs::read(&f).unwrap(), "zanzibar");
            assert!(locked_before || !readable, "{case}: {f:?}");
        }
    }
}

/// The damaged file may be one that can't be replaced now either.
#[test]
fn each_failed_try_to_put_a_note_right_leaves_nothing_behind() {
    let mut t = devices(2);
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.edit(B, &plans, "typed ");
    let bad = t.damage(B, &loro(&plans), one_bit);
    let blocker = t.data(B).join(format!("notes/{plans}.loro.tmp"));
    std::fs::create_dir(&blocker).unwrap(); // no save of this note gets through
    assert!(t.v[B].note(&plans).is_err());
    for _ in 0..3 {
        assert_eq!(t.sync(B).unreadable, ["Plans"]);
        assert_eq!(titles(&t.v[B]), ["Plans"]);
        let path = t.data(B).join("notes").join(loro(&plans));
        assert_eq!(std::fs::read(path).unwrap(), bad);
    }
    std::fs::remove_dir(&blocker).unwrap();
    assert!(t.sync(B).unreadable.is_empty());
    t.all();
    for i in [A, B] {
        assert_eq!(titles(&t.v[i]), ["Plans", "Plans (recovered)"]);
        assert_eq!(t.body(i, &plans), "zanzibar");
    }
}

/// The same after a removed lock: the version named for it is one that others get, or none.
#[test]
fn a_repair_that_cannot_be_written_sends_nothing_each_round() {
    for file in ["notes/{id}.loro.tmp", "workspace.loro.tmp"] {
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.all();
        t.unlock(B);
        t.v[B].set_title(&plans, "Trip").unwrap();
        t.v[B].remove_lock(&plans).unwrap();
        t.damage(B, &loro(&plans), one_bit);
        t.unlock(B);
        let blocker = t.data(B).join(file.replace("{id}", &plans));
        std::fs::create_dir(&blocker).unwrap();
        let mut left = vec![];
        for _ in 0..5 {
            let _ = t.try_sync(B);
            left.push(files(t.folder.root()));
        }
        assert_eq!(left[1], left[4], "{file}");
        std::fs::remove_dir(&blocker).unwrap();
        assert!(t.sync(B).unreadable.is_empty());
        let late = t.v[A].create_notebook("Late", None).unwrap();
        t.put(A, &plans, &late); // still not knowing that the lock is gone
        t.all();
        for i in [A, B] {
            let (m, body) = t.v[i].note(&plans).unwrap();
            assert_eq!(
                (m.locked, &*body),
                (false, "zanzibar"),
                "{file}, device {i}"
            );
            assert_eq!(m.notebook_id.as_ref(), Some(&late), "{file}, device {i}");
            assert_eq!(titles(&t.v[i]), ["Trip"], "{file}, device {i}");
        }
    }
}

/// Another program holds the note's file for a moment. The change is an error here: it must not go
/// out alone, or this device lacks a change of its own that all later ones build on.
#[test]
fn a_change_that_could_not_be_saved_holds_up_no_later_one() {
    for (what, then) in ["move", "trash", "tag"]
        .iter()
        .flat_map(|w| ["restart", "a change comes", "freed"].map(|t| (*w, t)))
    {
        let case = format!("{what}, {then}");
        let mut t = devices(2);
        let work = t.v[A].create_notebook("Work", None).unwrap();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        let blocker = t.data(B).join(format!("notes/{plans}.loro.tmp"));
        std::fs::create_dir(&blocker).unwrap();
        let tag = MetaPatch {
            tags: Some(vec!["trip".into()]),
            ..Default::default()
        };
        let failed = match what {
            "move" => t.v[B].update_meta(&plans, &to(&work)).is_err(),
            "tag" => t.v[B].update_meta(&plans, &tag).is_err(),
            _ => t.v[B].trash_note(&plans).is_err(),
        };
        assert!(failed && t.v[B].has_unsaved(), "{case}");
        if then != "freed" {
            assert!(t.try_sync(B).is_err(), "{case}: it isn't saved yet");
        }
        if then == "restart" {
            t.reopen(B);
        } else if then == "a change comes" {
            t.edit(A, &plans, "comes ");
            t.sync(A);
            assert!(t.try_sync(B).is_err(), "{case}");
        }
        std::fs::remove_dir(&blocker).unwrap();
        for n in 0..3 {
            t.sync(A);
            t.edit(A, &plans, &format!("{n} "));
            t.sync(A);
            t.sync(B);
        }
        t.sync(A);
        for i in [A, B] {
            let (m, body) = t.v[i].note(&plans).unwrap();
            let case = format!("{case}, device {i}");
            let comes = if then == "a change comes" {
                "comes "
            } else {
                ""
            };
            assert_eq!(body, format!("2 1 0 {comes}zanzibar"), "{case}");
            // Closed before it could be saved, the change is gone, as its error said.
            let kept = then != "restart";
            let has = match what {
                "move" => m.notebook_id.as_ref() == Some(&work),
                "tag" => m.tags == ["trip"],
                _ => m.trashed,
            };
            assert_eq!(has, kept, "{case}");
        }
    }
}

/// The same for the workspace: notebooks, and a locked note's fields.
#[test]
fn a_workspace_that_could_not_be_saved_holds_up_no_later_change() {
    for (what, restart) in ["move", "notebook"]
        .iter()
        .flat_map(|w| [true, false].map(|r| (*w, r)))
    {
        let case = format!("{what}, restart: {restart}");
        let mut t = devices(2);
        t.set_up_lock();
        let work = t.v[A].create_notebook("Work", None).unwrap();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.all();
        let blocker = t.data(B).join("workspace.loro.tmp");
        std::fs::create_dir(&blocker).unwrap();
        let failed = match what {
            "move" => t.v[B].update_meta(&plans, &to(&work)).is_err(),
            _ => t.v[B].create_notebook("New", None).is_err(),
        };
        assert!(failed && t.v[B].has_unsaved(), "{case}");
        assert!(t.try_sync(B).is_err(), "{case}: it isn't saved yet");
        if restart {
            t.reopen(B);
        }
        std::fs::remove_dir(&blocker).unwrap();
        t.v[B].flush().unwrap();
        let shown = t.v[B].list_notes(&NoteFilter::default()).unwrap();
        let book = (what == "move" && !restart).then_some(&work);
        assert_eq!(shown[0].meta.notebook_id.as_ref(), book, "{case}");
        for n in 0..3 {
            t.sync(A);
            t.v[A].create_notebook(&format!("{n}"), None).unwrap();
            t.sync(A);
            t.sync(B);
        }
        t.sync(A);
        for i in [A, B] {
            let case = format!("{case}, device {i}");
            let mut has: Vec<String> = t.v[i].notebooks().into_iter().map(|n| n.name).collect();
            has.sort();
            let new = what == "notebook" && !restart;
            let want = if new { "0 1 2 New Work" } else { "0 1 2 Work" };
            assert_eq!(has.join(" "), want, "{case}");
            let all = t.v[i].list_notes(&NoteFilter::default()).unwrap();
            assert_eq!(all[0].meta.notebook_id.as_ref(), book, "{case}");
        }
    }
}

/// Remove Lock writes the lock's record into the note before anything is saved. If it fails, that must
/// not go out, for the same reason. What was typed before stays.
#[test]
fn a_lock_that_could_not_be_removed_holds_up_no_later_change() {
    for (file, typed, restart) in ["workspace.loro.tmp", "notes/{id}.loro.tmp"]
        .iter()
        .flat_map(|f| ["", "typed "].map(|t| (*f, t)))
        .flat_map(|(f, t)| [true, false].map(|r| (f, t, r)))
    {
        let case = format!("{file}, typed: {typed:?}, restart: {restart}");
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.all();
        t.unlock(B);
        t.v[B].set_title(&plans, "Trip").unwrap();
        t.sync(B);
        if !typed.is_empty() {
            t.v[B].apply_edit(&plans, &ins(typed)).unwrap();
        }
        let blocker = t.data(B).join(file.replace("{id}", &plans));
        std::fs::create_dir(&blocker).unwrap();
        assert!(t.v[B].remove_lock(&plans).is_err(), "{case}");
        std::fs::remove_dir(&blocker).unwrap();
        t.sync(B);
        if restart {
            t.reopen(B);
            t.unlock(B);
        }
        t.sync(A);
        t.edit(A, &plans, "comes ");
        t.all();
        for i in [A, B] {
            let body = t.body(i, &plans);
            let want = format!("comes {typed}zanzibar");
            assert_eq!(body, want, "{case}, device {i}");
            assert_eq!(titles(&t.v[i]), ["Trip"], "{case}, device {i}");
        }
    }
}

/// The app died in a round that had written A's late pin into the locked note, but not into its
/// record. Remove Lock makes up for that and fails: the pin still has to be on disk, as the next
/// round finds nothing new in A's file.
#[test]
fn what_a_failed_remove_lock_took_over_is_on_disk() {
    let mut t = devices(2);
    t.set_up_lock();
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.unlock(B);
    t.v[B].lock_note(&plans).unwrap();
    let pin = MetaPatch {
        pinned: Some(true),
        ..Default::default()
    };
    t.v[A].update_meta(&plans, &pin).unwrap();
    t.sync(A);
    let unwritten = ["workspace.loro", "sync.json"].map(|f| t.data(B).join(f));
    let before = unwritten.each_ref().map(|f| std::fs::read(f).unwrap());
    let sent = t.sent(B);
    t.sync(B);
    for (f, bytes) in unwritten.iter().zip(before) {
        std::fs::write(f, bytes).unwrap();
    }
    for f in t.sent(B).iter().filter(|f| !sent.contains(f)) {
        std::fs::remove_file(f).unwrap();
    }
    t.reopen(B);
    t.unlock(B);
    let blocker = t.data(B).join(format!("notes/{plans}.loro.tmp"));
    std::fs::create_dir(&blocker).unwrap();
    assert!(t.v[B].remove_lock(&plans).is_err());
    std::fs::remove_dir(&blocker).unwrap();
    t.sync(B);
    t.reopen(B);
    t.unlock(B);
    t.sync(B);
    assert!(t.v[B].note(&plans).unwrap().0.pinned);
}

/// A lock change here has the note go out in full again: nothing says any more what was sent.
#[test]
fn a_note_damaged_right_after_a_lock_change_is_put_right() {
    for remove in [true, false] {
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        t.unlock(B);
        t.v[B].lock_note(&plans).unwrap();
        let mut name = format!("{plans}.locked");
        if remove {
            t.all();
            t.v[B].remove_lock(&plans).unwrap();
            name = loro(&plans);
        }
        t.damage(B, &name, one_bit);
        t.unlock(B);
        assert!(t.v[B].note(&plans).is_err());
        t.all();
        t.all();
        for i in [A, B] {
            assert!(
                t.v[i].unreadable().is_empty(),
                "remove: {remove}, device {i}"
            );
            assert_eq!(
                t.body(i, &plans),
                "zanzibar",
                "remove: {remove}, device {i}"
            );
            assert_eq!(titles(&t.v[i]), ["Plans"], "remove: {remove}, device {i}");
        }
    }
}

/// Sealed text never goes plain while its lock may just not have been seen here, though the key
/// is held.
#[test]
fn a_note_is_not_put_right_with_text_of_a_lock_not_seen_yet() {
    let mut t = devices(2);
    t.set_up_lock();
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.v[A].lock_note(&plans).unwrap();
    t.edit(A, &plans, "secret ");
    let sealed = std::fs::read(t.data(A).join(format!("notes/{plans}.locked"))).unwrap();
    let entries = [
        (format!("lgen:{plans}"), b"77-5".to_vec()),
        (format!("lnote:{plans}"), sealed),
    ];
    send(&t, "third", 1, &entries);
    t.damage(B, &loro(&plans), one_bit);
    t.unlock(B);
    for _ in 0..2 {
        assert!(t.sync(B).unreadable.is_empty());
        assert_eq!(t.body(B, &plans), "zanzibar");
    }
    for f in files(t.data(B)) {
        assert!(!holds(&std::fs::read(&f).unwrap(), "secret"), "{f:?}");
    }
}

/// Deleted for good elsewhere, and its damaged file can't be removed here: gone all the same.
#[cfg(unix)]
#[test]
fn a_damaged_note_deleted_for_good_does_not_come_back() {
    use std::os::unix::fs::PermissionsExt;
    let mut t = devices(2);
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.damage(B, &loro(&plans), one_bit);
    assert!(t.v[B].note(&plans).is_err());
    t.v[A].trash_note(&plans).unwrap();
    t.v[A].empty_trash().unwrap();
    t.sync(A);
    let notes = t.data(B).join("notes");
    let mode = |m| std::fs::set_permissions(&notes, PermissionsExt::from_mode(m)).unwrap();
    mode(0o555);
    let rounds: Vec<_> = (0..2)
        .map(|_| {
            let r = t.sync(B);
            t.reopen(B);
            let _ = t.v[B].note(&plans);
            r
        })
        .collect();
    let named = t.v[B].unreadable().to_vec();
    mode(0o755);
    for r in rounds {
        assert!(r.unreadable.is_empty(), "{:?}", r.unreadable);
        assert!(r.stuck.unwrap().contains("“Plans”"));
    }
    assert!(named.is_empty(), "{named:?}");
    assert_eq!(t.sync(B).stuck, None);
    assert!(titles(&t.v[B]).is_empty());
    assert!(files(&notes).is_empty());
}

/// The file kept of it is a piece of the note like any other: named until it is gone, and gone
/// once it can be.
#[test]
fn a_kept_damaged_file_goes_with_its_note() {
    let mut t = devices(2);
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.damage(B, &loro(&plans), one_bit);
    assert!(t.v[B].note(&plans).is_err());
    t.sync(B);
    let kept = t.kept(B, &plans).remove(0);
    let bytes = std::fs::read(&kept).unwrap();
    t.v[A].trash_note(&plans).unwrap();
    t.v[A].empty_trash().unwrap();
    t.sync(A);
    // A folder in its place can't be removed as a file.
    std::fs::remove_file(&kept).unwrap();
    std::fs::create_dir(&kept).unwrap();
    for _ in 0..3 {
        let why = t.sync(B).stuck.expect("still named");
        assert!(why.contains("“Plans”"), "{why}");
        t.reopen(B);
    }
    std::fs::remove_dir(&kept).unwrap();
    std::fs::write(&kept, bytes).unwrap();
    t.reopen(B);
    assert!(files(&t.data(B).join("notes")).is_empty());
    assert_eq!(t.sync(B).stuck, None);
}

/// Unless agents may see Personal notes. A note that nothing is known of counts as Personal.
#[test]
fn an_agent_cannot_tell_a_damaged_personal_note_from_none() {
    let mut t = devices(1);
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    let plans = t.add(A, "Plans", "zanzibar");
    t.put(A, &plans, &diary);
    t.damage(A, &loro(&plans), one_bit);
    for index_gone in [false, true] {
        if index_gone {
            std::fs::remove_file(t.data(A).join("index.sqlite")).unwrap();
            t.reopen(A);
        }
        let mut read = |id: &str| agent(&mut t.v[A], "read_note", "id", id);
        let none = "01890000-0000-7000-8000-000000000000";
        let missing = read(none).replace(none, &plans);
        assert!(missing.contains("not found"), "{missing}");
        assert_eq!(read(&plans), missing, "index gone: {index_gone}");
        t.v[A].set_agents_see_personal(true).unwrap();
        let says = agent(&mut t.v[A], "read_note", "id", &plans);
        assert!(says.contains("damaged"), "{says}");
        t.v[A].set_agents_see_personal(false).unwrap();
    }
}

/// It may have become Personal elsewhere, and only the change that waits here says so. Also right
/// after a start, when nothing has read the file yet.
#[test]
fn agents_do_not_find_a_damaged_note() {
    let mut t = devices(3);
    let work = t.v[A].create_notebook("Work", None).unwrap();
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    let ids = ["Plans", "Recipe"].map(|title| {
        let id = t.add(A, title, "zanzibar");
        t.put(A, &id, &work);
        id
    });
    let [plans, recipe] = &ids;
    let tags = MetaPatch {
        tags: Some(vec!["surprise".into()]),
        ..Default::default()
    };
    t.v[A].update_meta(plans, &tags).unwrap();
    t.v[A].set_template(recipe, true).unwrap();
    t.all();
    t.v[A].write_snapshot_now(&t.folder, &t.key).unwrap();
    ids.iter().for_each(|id| t.edit(B, id, "beach "));
    t.sync(B);
    t.sync(C);
    let found = |t: &mut Devices, i: usize| {
        let mut ask = |tool| agent(&mut t.v[i], tool, "query", "zanzibar");
        [ask("search_notes"), ask("list_tags"), ask("list_templates")].join("\n")
    };
    let says = found(&mut t, C);
    assert!(says.contains("[Work]") && says.contains("#surprise") && says.contains("- Recipe"));
    // The folder has neither whole for now.
    let sent = t.folder.root().join("devices").join(t.device_id(B));
    (files(&sent).iter()).for_each(|f| std::fs::remove_file(f).unwrap());
    for id in &ids {
        t.damage(C, &loro(id), one_bit);
        t.put(A, id, &diary);
    }
    t.sync(A);
    for _ in 0..2 {
        assert_eq!(t.sync(C).unreadable.len(), 2);
        for start in [false, true] {
            if start {
                t.reopen(C);
            }
            let says = found(&mut t, C);
            assert_eq!(says, "No notes match.\n\nNo templates.", "start: {start}");
        }
        // By its id it is as before, and nothing changes for an agent that may see Personal notes.
        assert!(agent(&mut t.v[C], "read_note", "id", plans).contains("damaged"));
        t.v[C].set_agents_see_personal(true).unwrap();
        let says = found(&mut t, C);
        assert!(says.contains("- Plans (id") && says.contains("- Recipe"));
        assert!(says.contains("#surprise"), "{says}");
        t.v[C].set_agents_see_personal(false).unwrap();
    }
    t.v[B].write_snapshot_now(&t.folder, &t.key).unwrap();
    assert!(t.sync(C).unreadable.is_empty());
    assert_eq!(found(&mut t, C), "No notes match.\n\nNo templates.");
    t.put(A, plans, &work);
    t.sync(A);
    t.sync(C);
    assert!(found(&mut t, C).contains("- Plans (id"), "found again");
}

/// Marked "Locked" in the Finder: it can be read, and neither changed nor removed.
#[cfg(target_os = "macos")]
struct Pinned(PathBuf);
#[cfg(target_os = "macos")]
impl Pinned {
    fn new(path: PathBuf) -> Pinned {
        Pinned::flag("uchg", &path);
        Pinned(path)
    }
    fn flag(flag: &str, path: &Path) {
        let mut chflags = std::process::Command::new("chflags");
        let done = chflags.arg(flag).arg(path).status().unwrap();
        assert!(done.success());
    }
}
#[cfg(target_os = "macos")]
impl Drop for Pinned {
    fn drop(&mut self) {
        Pinned::flag("nouchg", &self.0);
    }
}

/// The note is locked, and its plain file can't be removed. All goes on, the note is named, and
/// none of its words show anywhere but in that file.
#[cfg(target_os = "macos")]
#[test]
fn a_locked_notes_plain_file_that_cannot_go_stops_nothing() {
    for (how, key, here, damaged) in [
        ("locked elsewhere", true, false, false),
        ("locked elsewhere, no key", false, false, false),
        ("locked here", true, true, false),
        ("damaged", true, false, true),
        ("damaged, no key", false, false, true),
    ] {
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        if damaged {
            t.damage(B, &loro(&plans), one_bit);
        }
        if key {
            t.unlock(B);
        }
        let plain = t.data(B).join("notes").join(loro(&plans));
        let pinned = Pinned::new(plain.clone());
        t.v[if here { B } else { A }].lock_note(&plans).unwrap();
        t.add(A, "Later", "from A");
        t.add(B, "Mine", "from B");
        t.sync(A);
        // What a round leaves: files here and in the folder, and the snapshots there. (One written
        // again has the same name.)
        let left = |t: &Devices| {
            let snapshots = files(&t.folder.root().join("snapshots"));
            let bytes = snapshots.iter().map(|f| std::fs::read(f).unwrap());
            let (here, folder) = (files(t.data(B)), files(t.folder.root()));
            (bytes.collect::<Vec<_>>(), here, folder)
        };
        let mut after = vec![];
        for round in 0..4 {
            let case = format!("{how}, round {round}");
            if round == 2 {
                t.reopen(B); // tried at the start too
                assert!(plain.exists(), "{case}");
                key.then(|| t.unlock(B));
            }
            let r = t.try_sync(B).unwrap_or_else(|e| panic!("{e}: {case}"));
            assert_eq!(r.readable, ["Plans"], "{case}");
            // (After a start a device without the key can't tell.)
            let put_right = key || !damaged || round > 1;
            assert_eq!(r.unreadable.is_empty(), put_right, "{case}");
            assert_eq!(titles(&t.v[B]), ["Later", "Mine", "Plans"], "{case}");
            after.push(left(&t));

            for f in files(t.data(B)).iter().filter(|f| **f != plain) {
                let bytes = std::fs::read(f).unwrap();
                assert!(!holds(&bytes, "zanzibar"), "{case}: {f:?}");
            }
            for (tool, arg, value) in [
                ("search_notes", "query", "zanzibar"),
                ("read_note", "id", plans.as_str()),
            ] {
                let says = agent(&mut t.v[B], tool, arg, value);
                assert!(says == "No notes match." || says.contains("not found"));
            }
            let out = tempfile::tempdir().unwrap();
            t.v[B].export_markdown(out.path()).unwrap();
            let written = files(out.path());
            assert!(!written.iter().any(|f| f.ends_with("Plans.md")), "{case}");
        }
        // Nothing more each time, nor each time the key goes and comes.
        assert!(after[1] == after[3], "{how}");
        if key {
            let cycles = [(); 2].map(|_| {
                t.v[B].lock_now().unwrap();
                t.sync(B);
                t.unlock(B);
                t.sync(B);
                left(&t)
            });
            assert!(cycles[0] == cycles[1], "{how}");
            t.edit(B, &plans, "beach ");
        }
        t.all();
        let text = if key { "beach zanzibar" } else { "zanzibar" };
        assert_eq!(t.body(A, &plans), text, "{how}");
        drop(pinned);
        let r = t.sync(B);
        assert!(r.readable.is_empty() && !plain.exists(), "{how}");
        t.unlock(B);
        t.all();
        assert_eq!(t.body(B, &plans), text, "{how}");
    }
}

/// Its old fields are taken in once. Each time the key goes they are no news.
#[cfg(target_os = "macos")]
#[test]
fn a_plain_file_that_cannot_go_does_not_undo_a_late_change() {
    let mut t = devices(2);
    t.set_up_lock();
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    let _pinned = Pinned::new(t.data(B).join("notes").join(loro(&plans)));
    t.unlock(B);
    t.v[B].lock_note(&plans).unwrap();
    let late = MetaPatch {
        status: Some(Some(Status::Active)),
        ..to(&diary)
    };
    t.v[A].update_meta(&plans, &late).unwrap(); // not knowing of the lock
    for cycle in 0..3 {
        t.all();
        for (i, held) in [(B, true), (B, false), (A, true)] {
            if (i, held) == (B, false) {
                t.v[B].lock_now().unwrap();
                t.sync(B);
                t.sync(A);
            }
            let all = t.v[i].list_notes(&NoteFilter::default()).unwrap();
            let m = &all[0].meta;
            let case = format!("cycle {cycle}, device {i}, key held: {held}");
            assert_eq!(m.notebook_id.as_ref(), Some(&diary), "{case}");
            assert_eq!(m.status, Some(Status::Active), "{case}");
        }
        t.unlock(B);
    }
}

/// One that can't be read either, as nobody can see what is in it.
#[test]
fn a_plain_file_of_a_locked_note_that_cannot_be_read_or_removed_stops_no_round() {
    for name in ["loro", "loro.tmp", "loro.damaged"] {
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.all();
        t.unlock(B);
        t.all();
        let plain = t.data(B).join(format!("notes/{plans}.{name}"));
        std::fs::create_dir(&plain).unwrap();
        t.add(A, "Later", "from A");
        t.sync(A);
        for _ in 0..2 {
            assert_eq!(t.sync(B).readable, ["Plans"], "{name}");
        }
        t.edit(B, &plans, "beach ");
        assert_eq!(titles(&t.v[B]), ["Later", "Plans"], "{name}");
        std::fs::remove_dir(&plain).unwrap();
        assert!(t.sync(B).readable.is_empty(), "{name}");
        t.all();
        assert_eq!(t.body(A, &plans), "beach zanzibar", "{name}");
    }
}

/// Such a device can't tell after a restart, but the damaged file shows it: sealed with the vault
/// key, as nothing else in its place is.
#[test]
fn a_device_without_the_key_sends_no_damaged_piece() {
    let mut t = devices(2);
    t.set_up_lock();
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.damage(B, &loro(&plans), one_bit);
    t.v[A].lock_note(&plans).unwrap();
    t.sync(A);
    assert_eq!(t.sync(B).unreadable, ["Plans"]);
    t.reopen(B);
    t.v[B].write_snapshot_now(&t.folder, &t.key).unwrap();
    let name = |p: &PathBuf| p.strip_prefix(t.folder.root()).unwrap().to_owned();
    let mut sealed = 0;
    for f in files(&t.folder.root().join("snapshots")) {
        let rel = name(&f);
        let rel = rel.to_str().unwrap();
        let plain = open(&t.key, rel.as_bytes(), &std::fs::read(&f).unwrap()).unwrap();
        let kept = std::fs::read(t.data(B).join(format!("notes/{plans}.locked"))).unwrap();
        assert!(!plain.windows(kept.len()).any(|w| w == kept), "{rel}");
        sealed += usize::from(holds(&plain, &format!("lnote:{plans}")));
    }
    assert!(sealed > 0, "what the folder has of it goes on");
}

/// The lock takes the row that has the move, and the damaged file is sealed unread.
#[test]
fn a_move_into_personal_holds_when_the_note_is_locked_elsewhere() {
    for (key_held, sent) in [(true, false), (false, false), (true, true), (false, true)] {
        let case = format!("key held: {key_held}, Personal before: {sent}");
        let mut t = devices(2);
        t.set_up_lock();
        let [work, attic] = ["Work", "Attic"].map(|n| t.v[A].create_notebook(n, None).unwrap());
        let diary = t.v[A].create_notebook("Diary", None).unwrap();
        t.v[A].set_notebook_personal(&diary, true).unwrap();
        let plans = t.add(A, "Plans", "zanzibar");
        t.put(A, &plans, if sent { &diary } else { &work });
        t.all();
        if sent {
            t.put(A, &plans, &attic); // knowing that it was Personal, and nothing is unsent on B
        } else {
            t.put(B, &plans, &diary);
        }
        t.damage(B, &loro(&plans), one_bit);
        if key_held {
            t.unlock(B);
        }
        t.v[A].lock_note(&plans).unwrap();
        t.sync(A);
        t.sync(B);
        // Also when the app is closed before the next round.
        t.reopen(B);
        t.all();
        t.unlock(B);
        t.all();
        let place = if sent { &attic } else { &diary };
        for step in ["locked", "plain"] {
            for i in [A, B] {
                let (m, body) = t.v[i].note(&plans).unwrap();
                let case = format!("{case}, {step}, device {i}");
                assert_eq!(m.notebook_id.as_ref(), Some(place), "{case}");
                assert_eq!((m.locked, &*body), (step == "locked", "zanzibar"), "{case}");
            }
            if step == "locked" {
                t.v[A].remove_lock(&plans).unwrap();
                t.all();
            }
        }
    }
}

/// A record names the note's version when it was locked, or when its lock was removed. If only the
/// damaged file had that, no device could ever tell what was changed late.
#[test]
fn what_was_changed_late_arrives_though_the_locks_version_is_lost() {
    for removed in [false, true] {
        for (key_held, first) in [(true, A), (true, B), (false, A), (false, B)] {
            let case = format!("lock removed: {removed}, key held: {key_held}, first: {first}");
            let mut t = devices(2);
            t.set_up_lock();
            let [work, attic] = ["Work", "Attic"].map(|n| t.v[A].create_notebook(n, None).unwrap());
            let diary = t.v[A].create_notebook("Diary", None).unwrap();
            t.v[A].set_notebook_personal(&diary, true).unwrap();
            let plans = t.add(A, "Plans", "zanzibar");
            t.put(A, &plans, &work);
            if removed {
                t.v[A].lock_note(&plans).unwrap();
            }
            t.all();
            t.unlock(B);
            t.put(B, &plans, &attic);
            let name = if removed {
                t.v[B].remove_lock(&plans).unwrap();
                loro(&plans)
            } else {
                t.v[B].lock_note(&plans).unwrap();
                format!("{plans}.locked")
            };
            t.damage(B, &name, one_bit);
            t.unlock(B);
            if !key_held {
                t.reopen(A);
            }
            t.put(A, &plans, &diary);
            let status = MetaPatch {
                status: Some(Some(Status::Active)),
                ..Default::default()
            };
            t.v[A].update_meta(&plans, &status).unwrap();
            t.sync(first);
            t.all();
            t.unlock(A);
            t.all();
            for step in ["first", "lock changed"] {
                for i in [A, B] {
                    let (m, body) = t.v[i].note(&plans).unwrap();
                    let case = format!("{case}, {step}, device {i}");
                    assert_eq!(m.notebook_id.as_ref(), Some(&diary), "{case}");
                    assert_eq!(body, "zanzibar", "{case}");
                    if first == B {
                        assert_eq!(m.status, Some(Status::Active), "{case}");
                    }
                }
                if step == "first" {
                    let _ = match removed {
                        true => t.v[A].lock_note(&plans).unwrap(),
                        false => t.v[A].remove_lock(&plans).unwrap(),
                    };
                    t.all();
                }
            }
            // From now on a late change is told from an earlier one again.
            t.put(A, &plans, &work);
            t.all();
            for i in [A, B] {
                let m = t.v[i].note(&plans).unwrap().0;
                assert_eq!(m.notebook_id.as_ref(), Some(&work), "{case}, device {i}");
            }
        }
    }
}

/// What was changed after the lock was removed isn't taken for older than the lock's record, nor is
/// what was changed while it was locked lost.
#[test]
fn what_was_changed_since_the_lock_was_removed_holds() {
    for moved in [false, true] {
        let mut t = devices(2);
        t.set_up_lock();
        let diary = t.v[A].create_notebook("Diary", None).unwrap();
        t.v[A].set_notebook_personal(&diary, true).unwrap();
        let plans = t.add(A, "Plans", "zanzibar");
        t.all();
        t.unlock(B);
        t.v[B].lock_note(&plans).unwrap();
        t.v[B].set_title(&plans, "Trip").unwrap();
        let status = MetaPatch {
            status: Some(Some(Status::Active)),
            ..Default::default()
        };
        t.v[B].update_meta(&plans, &status).unwrap();
        t.v[B].remove_lock(&plans).unwrap();
        if moved {
            t.put(B, &plans, &diary);
        }
        t.damage(B, &loro(&plans), one_bit);
        t.all();
        t.all();
        for i in [A, B] {
            let m = t.v[i].note(&plans).unwrap().0;
            let case = format!("moved: {moved}, device {i}");
            assert_eq!(m.notebook_id, moved.then(|| diary.clone()), "{case}");
            assert_eq!(m.status, Some(Status::Active), "{case}");
            assert_eq!(titles(&t.v[i]), ["Trip"], "{case}");
        }
    }
}

/// Until the version named anew comes, A can't judge and puts the note into Personal to be safe. Then
/// it can: the lost version is no reason any more to hold the note there.
#[test]
fn a_note_put_right_after_a_lock_change_can_leave_personal() {
    let mut t = devices(2);
    t.set_up_lock();
    let work = t.v[A].create_notebook("Work", None).unwrap();
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    let plans = t.add(A, "Plans", "zanzibar");
    t.v[A].lock_note(&plans).unwrap();
    t.all();
    t.unlock(B);
    t.put(B, &plans, &diary);
    t.v[B].remove_lock(&plans).unwrap();
    t.damage(B, &loro(&plans), one_bit);
    t.unlock(B);
    assert!(t.v[B].note(&plans).is_err());
    assert!(t.sync(B).unreadable.is_empty());
    t.put(B, &plans, &work);
    t.edit(A, &plans, "typed before "); // so what A writes counts as later to Loro
    t.sync(A);
    let books = |t: &Devices| {
        let all = [A, B].map(|i| t.v[i].list_notes(&NoteFilter::default()).unwrap());
        all.map(|n| (n[0].meta.locked, n[0].meta.notebook_id.clone()))
    };
    let at = |to: &str| (false, Some(to.to_string()));
    assert_eq!(books(&t), [at(&diary), at(&work)]);
    t.all();
    assert_eq!(books(&t), [at(&work), at(&work)]);
}

/// While the note was locked its fields were in the lock's record, not in the note that went out. So
/// what B has of it and the store doesn't isn't taken for a change of B's.
#[test]
fn a_repair_after_a_lock_change_undoes_no_change_from_elsewhere() {
    for (typed, tagged) in [(false, false), (true, false), (true, true)] {
        let case = format!("typed: {typed}, tagged: {tagged}");
        let mut t = devices(2);
        t.set_up_lock();
        let [home, work] = ["Home", "Work"].map(|n| t.v[A].create_notebook(n, None).unwrap());
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.put(A, &plans, &home);
        t.all();
        t.unlock(B);
        t.v[B].remove_lock(&plans).unwrap();
        let pin = MetaPatch {
            pinned: Some(true),
            ..Default::default()
        };
        t.v[A].update_meta(&plans, &pin).unwrap(); // in the record, which B has no more
        t.v[A].remove_lock(&plans).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        t.put(A, &plans, &work);
        std::thread::sleep(std::time::Duration::from_millis(2));
        if typed {
            t.edit(B, &plans, "typed "); // B's is the newer one now
        }
        let tags = MetaPatch {
            tags: Some(vec!["sea".into()]),
            ..Default::default()
        };
        if tagged {
            t.v[B].update_meta(&plans, &tags).unwrap();
        }
        t.damage(B, &loro(&plans), one_bit);
        t.unlock(B);
        assert!(t.v[B].note(&plans).is_err());
        t.all();
        t.all();
        for i in [A, B] {
            let m = t.v[i].note(&plans).unwrap().0;
            assert_eq!(m.notebook_id.as_ref(), Some(&work), "{case}, device {i}");
            assert_eq!(m.tags.len(), usize::from(tagged), "{case}, device {i}");
            assert!(m.pinned, "{case}, device {i}");
        }
    }
}

/// B changed a field and locked the note, and all that is left of it is what the lock copied. That
/// counts as B's change, also if the lock is gone again: it goes before what was there and before an
/// earlier one of A's, and a later one of A's before it.
#[test]
fn a_change_that_only_a_lost_lock_has_stays() {
    let status = |s| MetaPatch {
        status: Some(Some(s)),
        ..Default::default()
    };
    let pause = || std::thread::sleep(std::time::Duration::from_millis(2));
    for n in 0..12 {
        let (first, removed, also) = ([A, B][n % 2], n / 2 % 2 == 1, n / 4);
        let mut t = devices(2);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].update_meta(&plans, &status(Status::OnHold)).unwrap();
        t.all();
        t.unlock(B);
        let done = status(Status::Completed);
        if also == 1 {
            t.v[A].update_meta(&plans, &done).unwrap();
            pause();
        }
        t.v[B].update_meta(&plans, &status(Status::Active)).unwrap();
        t.v[B].lock_note(&plans).unwrap();
        if removed {
            t.v[B].remove_lock(&plans).unwrap();
        }
        let file = [format!("{plans}.locked"), loro(&plans)];
        t.damage(B, &file[usize::from(removed)], one_bit);
        t.unlock(B);
        if also == 2 {
            pause();
            t.v[A].update_meta(&plans, &done).unwrap();
        }
        t.sync(first);
        t.all();
        t.all();
        let also = ["nothing", "one before", "one after"][also];
        let want = match also {
            "one after" => Status::Completed,
            _ => Status::Active,
        };
        for step in ["as it is", "plain"] {
            for i in [A, B] {
                let m = t.v[i].note(&plans).unwrap().0;
                let case = format!("{also} of A's, {first} first, removed: {removed}, {step}");
                assert_eq!(m.status, Some(want), "{case}, device {i}");
            }
            if t.v[A].note(&plans).unwrap().0.locked {
                t.v[A].remove_lock(&plans).unwrap();
                t.all();
            }
        }
    }
}

/// C names the note, not knowing that A locked it and removed the lock again. A's file was the only
/// one that had that. Put right, the note has what the lock copied, and C's title on top.
#[test]
fn a_title_given_beside_a_lost_lock_stays() {
    let mut t = devices(3);
    t.set_up_lock();
    let plans = t.add(A, "Plans", "zanzibar");
    t.all();
    t.v[A].lock_note(&plans).unwrap();
    for i in [B, A, B] {
        t.sync(i);
    }
    t.v[A].remove_lock(&plans).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    t.v[C].set_title(&plans, "Later").unwrap();
    t.sync(C);
    t.damage(A, &loro(&plans), one_bit);
    t.unlock(A);
    t.sync(A);
    t.all();
    t.all();
    for i in [A, B, C] {
        assert_eq!(titles(&t.v[i]), ["Later"], "device {i}");
    }
}

/// Two devices put the same note right, each on its own.
#[test]
fn a_note_put_right_twice_after_a_lock_has_its_title_once() {
    for first in [A, B] {
        let mut t = devices(3);
        t.set_up_lock();
        let plans = t.add(A, "Plans", "zanzibar");
        t.v[A].lock_note(&plans).unwrap();
        t.all();
        (B..=C).for_each(|i| t.unlock(i));
        t.v[B].set_title(&plans, "Trip").unwrap();
        let tags = MetaPatch {
            tags: Some(vec!["sea".into(), "sun".into()]),
            ..Default::default()
        };
        t.v[B].update_meta(&plans, &tags).unwrap();
        t.v[B].remove_lock(&plans).unwrap();
        t.damage(B, &loro(&plans), one_bit);
        t.damage(A, &format!("{plans}.locked"), one_bit);
        (A..=B).for_each(|i| t.unlock(i));
        t.sync(B);
        t.sync(first);
        t.sync(A + B - first);
        t.all();
        t.all();
        for i in [A, B, C] {
            let case = format!("first: {first}, device {i}");
            assert_eq!(titles(&t.v[i]), ["Trip"], "{case}");
            let (m, body) = t.v[i].note(&plans).unwrap();
            assert_eq!(m.tags, ["sea", "sun"], "{case}");
            assert_eq!((m.locked, &*body), (false, "zanzibar"), "{case}");
        }
    }
}

/// The version written anew goes out a round after the lock did. Until then the note is sealed but
/// shown where it was locked, and Remove Lock would copy that.
#[test]
fn a_lock_removed_before_its_version_came_leaves_the_note_personal() {
    let mut t = devices(2);
    t.set_up_lock();
    let [work, attic] = ["Work", "Attic"].map(|n| t.v[A].create_notebook(n, None).unwrap());
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    let plans = t.add(A, "Plans", "zanzibar");
    t.put(A, &plans, &work);
    t.all();
    t.unlock(B);
    t.put(B, &plans, &attic);
    t.v[B].lock_note(&plans).unwrap();
    t.damage(B, &format!("{plans}.locked"), one_bit);
    t.unlock(B);
    t.put(A, &plans, &diary);
    t.sync(B);
    t.sync(A);
    assert!(t.v[A].note(&plans).unwrap().0.locked);
    let m = t.v[A].remove_lock(&plans).unwrap();
    assert_eq!(m.notebook_id.as_ref(), Some(&diary));
    t.all();
    for i in [A, B] {
        let (m, body) = t.v[i].note(&plans).unwrap();
        assert_eq!((m.locked, &*body), (false, "zanzibar"), "device {i}");
        assert_eq!(m.notebook_id.as_ref(), Some(&diary), "device {i}");
    }
}

/// Whatever happens in whatever order: no round fails, all that was synced is on every device
/// in the end, and typing that wasn't is in the note or in a recovered one.
///
/// A seed gives the same steps each time: no draw hangs on what came of an earlier one. Loro's own
/// random numbers still decide which of two changes made at once wins.
#[test]
fn damage_at_any_time_loses_nothing_that_was_synced() {
    let n = std::env::var("SEEDS").map_or(4, |n| n.parse().unwrap());
    for seed in 0..n {
        damage_at_random(seed);
    }
}
fn damage_at_random(seed: u64) {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) + 1;
    let mut rnd = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 33) as usize % n
    };
    let mut log = vec![];
    let mut t = devices(3);
    t.set_up_lock();
    let id = t.add(A, "Plans", "start ");
    let diary = t.v[A].create_notebook("Diary", None).unwrap();
    t.v[A].set_notebook_personal(&diary, true).unwrap();
    t.all();
    (B..=C).for_each(|i| t.unlock(i));
    // Words typed at each device since it last synced, and those that went out.
    let mut waiting: Vec<Vec<String>> = vec![vec![]; 3];
    let mut sent: Vec<String> = vec![];
    // Not sent when the file was damaged: only the index has them.
    let mut lost: Vec<String> = vec![];
    // What each device showed after a round: it shows that from then on, or says it can't.
    let mut shown: Vec<String> = vec!["start ".into(); 3];
    let mut changed_lock = false;
    // In every other story devices can lack the key. One without it can't tell that its sealed file
    // is damaged, and its snapshot takes the place of the plain copies: then one file stays whole.
    let keys_held = rnd(2) == 0;
    let whole = rnd(3);
    let mut moved = [false; 3];
    // In every third story one device hears of nothing until the end.
    let away = (rnd(3) == 0).then_some(C);
    // The last file a device sent, still on its way: changes that build on it wait.
    let mut held: Option<(usize, Box<dyn FnOnce()>)> = None;
    let mut copied = BTreeSet::new();
    for step in 0..14 {
        let [i, act, how, unlocks] = [3, 18, 4, 3].map(&mut rnd);
        let unlocks = keys_held || unlocks > 0;
        // A device never misses its own file.
        if ((3..=5).contains(&act) || act == 9)
            && let Some((_, back)) = held.take_if(|(of, _)| *of == i)
        {
            back();
        }
        log.push(format!("{step}: device {i} act {act} {how} {unlocks}"));
        let case = format!("seed {seed} {log:#?}");
        match act {
            0..=2 => {
                let word = format!("w{step} ");
                if t.v[i].apply_edit(&id, &ins(&word)).is_ok() {
                    t.v[i].flush().unwrap();
                    waiting[i].push(word);
                }
            }
            3..=5 if away == Some(i) => {}
            3..=5 => {
                let r = t.try_sync(i);
                let r = r.unwrap_or_else(|e| panic!("{e}: {case}"));
                if r.unreadable.is_empty()
                    && let Ok((_, body)) = t.v[i].note(&id)
                {
                    sent.append(&mut waiting[i]);
                    for w in shown[i].split_whitespace() {
                        assert!(body.contains(w), "{w} in {body:?} {case}");
                    }
                    shown[i] = body;
                }
            }
            6..=8 => {
                let name = match t.data(i).join("notes").join(loro(&id)).exists() {
                    true => loro(&id),
                    false => format!("{id}.locked"),
                };
                let may = keys_held || i != whole;
                if may && t.data(i).join("notes").join(&name).exists() {
                    t.damage(i, &name, DAMAGE[how].1);
                    if unlocks {
                        t.unlock(i);
                    }
                    log.push(format!("   damaged {name}"));
                    lost.append(&mut waiting[i]);
                }
            }
            9 => t.v[i].write_snapshot_now(&t.folder, &t.key).unwrap(),
            // Also while its file on another device is damaged.
            10..=12 => {
                let is_locked = t.v[i].list_notes(&NoteFilter::default()).unwrap();
                let is_locked = is_locked.iter().any(|s| s.meta.id == id && s.meta.locked);
                let done = match how % 2 {
                    0 if !is_locked => t.v[i].lock_note(&id).is_ok(),
                    1 if is_locked => t.v[i].remove_lock(&id).is_ok(),
                    _ => false,
                };
                changed_lock |= done;
            }
            13 => {
                t.reopen(i);
                if unlocks {
                    t.unlock(i);
                }
            }
            14 if held.is_none() && away != Some(i) => {
                let before = t.sent(i);
                t.try_sync(i).unwrap_or_else(|e| panic!("{e}: {case}"));
                let back: Box<dyn FnOnce()> = match t.sent(i).last() > before.last() {
                    true => Box::new(t.hold_back(i)),
                    false => Box::new(|| ()),
                };
                held = Some((i, back));
            }
            14 => drop(held.take().map(|(_, back)| back())),
            15 => t.as_from_v0_1_0(i),
            // Nobody moves it out again.
            _ => {
                let _ = t.v[i].update_meta(&id, &to(&diary));
            }
        }
        // Personal once, Personal for good, and so is a copy made from it.
        let all = t.v[i].list_notes(&NoteFilter::default()).unwrap();
        let (own, copies): (Vec<_>, _) =
            (all.into_iter().map(|s| s.meta)).partition(|m| m.id == id);
        let is_in = |m: &NoteMeta| m.notebook_id.as_ref() == Some(&diary);
        // A sealed one may be shown where it was locked for a round: see the test above.
        let held = !moved[i] || is_in(&own[0]) || own[0].locked;
        assert!(held, "out of Personal: {case}");
        moved[i] |= is_in(&own[0]);
        for copy in copies {
            // The others get it as it is.
            if copied.insert(copy.id.clone()) {
                assert!(!moved[i] || is_in(&copy), "a copy in the open: {case}");
            }
        }
    }
    let case = format!("seed {seed} {log:#?}");
    if let Some((_, back)) = held.take() {
        back();
    }
    [A, B, C].into_iter().for_each(|i| t.unlock(i));
    for _ in 0..6 {
        for i in [A, B, C] {
            let r = t.try_sync(i);
            r.unwrap_or_else(|e| panic!("{e}: {case}"));
            // Damage to a note nothing comes for shows when it is opened; the next round sees to it.
            let _ = t.v[i].note(&id);
        }
    }
    let bodies = [A, B, C].map(|i| {
        assert!(t.v[i].unreadable().is_empty(), "device {i}: {case}");
        let note = t.v[i].note(&id);
        note.unwrap_or_else(|e| panic!("{e}: device {i}: {case}")).1
    });
    assert!(bodies.iter().all(|b| *b == bodies[0]), "{bodies:?} {case}");
    let typed = sent.iter().chain(waiting.iter().flatten());
    for w in typed.chain([&"start ".to_string()]) {
        assert!(bodies[0].contains(w), "{w} in {bodies:?} {case}");
    }
    if !changed_lock {
        let all = t.v[A].list_notes(&NoteFilter::default()).unwrap();
        let all: String = (all.iter()).map(|s| t.body(A, &s.meta.id)).collect();
        for w in &lost {
            assert!(all.contains(w), "{w} in {all} {case}");
        }
    }
    let titles = [A, B, C].map(|i| titles(&t.v[i]));
    assert!(titles.iter().all(|x| *x == titles[0]), "{titles:?} {case}");
    if moved.contains(&true) {
        for i in [A, B, C] {
            let m = t.v[i].note(&id).unwrap().0;
            assert_eq!(m.notebook_id.as_ref(), Some(&diary), "device {i}: {case}");
        }
    }
}
