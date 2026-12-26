//! A note's file that can't be read: cut off by a full disk, or changed by something else than
//! Waymark. The other notes go on, and nothing good is replaced by less.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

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
        assert!(read.unwrap_err().to_string().contains("damaged"), "{case}");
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

/// Whatever happens in whatever order: no round fails, all that was synced is on every device
/// in the end, and typing that wasn't is in the note or in a recovered one.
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
    t.all();
    (B..=C).for_each(|i| t.unlock(i));
    // Words typed at each device since it last synced, and those that went out.
    let mut waiting: Vec<Vec<String>> = vec![vec![]; 3];
    let mut sent: Vec<String> = vec![];
    // Not sent when the file was damaged: only the index has them.
    let mut lost: Vec<String> = vec![];
    // What each device showed after a round: it shows that from then on, or says it can't.
    let mut shown: Vec<String> = vec!["start ".into(); 3];
    let mut ever_locked = false;
    for step in 0..14 {
        let i = rnd(3);
        let act = rnd(12);
        log.push(format!("{step}: device {i} act {act}"));
        let case = format!("seed {seed} {log:#?}");
        match act {
            0..=2 => {
                let word = format!("w{step} ");
                if t.v[i].apply_edit(&id, &ins(&word)).is_ok() {
                    t.v[i].flush().unwrap();
                    waiting[i].push(word);
                }
            }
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
                if t.data(i).join("notes").join(&name).exists() {
                    t.damage(i, &name, DAMAGE[rnd(4)].1);
                    t.unlock(i);
                    log.push(format!("   damaged {name}"));
                    lost.append(&mut waiting[i]);
                }
            }
            9 => t.v[i].write_snapshot_now(&t.folder, &t.key).unwrap(),
            10 => {
                let is_locked = t.v[i].list_notes(&NoteFilter::default()).unwrap();
                let is_locked = is_locked.iter().any(|s| s.meta.id == id && s.meta.locked);
                ever_locked = true;
                let _ = match is_locked {
                    true => t.v[i].remove_lock(&id),
                    false => t.v[i].lock_note(&id),
                };
            }
            _ => {
                t.reopen(i);
                t.unlock(i);
            }
        }
    }
    let case = format!("seed {seed} {log:#?}");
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
    if !ever_locked {
        let all = t.v[A].list_notes(&NoteFilter::default()).unwrap();
        let all: String = (all.iter()).map(|s| t.body(A, &s.meta.id)).collect();
        for w in &lost {
            assert!(all.contains(w), "{w} in {all} {case}");
        }
    }
    let titles = [A, B, C].map(|i| titles(&t.v[i]));
    assert!(titles.iter().all(|x| *x == titles[0]), "{titles:?} {case}");
}
