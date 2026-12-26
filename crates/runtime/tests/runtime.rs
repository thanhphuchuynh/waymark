use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use waymark_core::crypto::{VaultFile, seal};
use waymark_core::{LOCK_IDLE_MS, NoteFilter, TextChange, now_ms};
use waymark_runtime::*;

#[derive(Default)]
struct Rec(Mutex<Vec<String>>);
impl Listener for Rec {
    fn note_changed(&self, id: &str, source: Source) {
        self.0.lock().unwrap().push(format!("note {id} {source:?}"));
    }
    fn notes_changed(&self) {
        self.0.lock().unwrap().push("notes".into());
    }
    fn sync_status_changed(&self, _: &SyncStatus) {
        self.0.lock().unwrap().push("sync".into());
    }
}

fn opts() -> Options {
    Options {
        keychain_service: None,
        lock_wait: Duration::from_millis(200),
        ..Options::default()
    }
}

fn open(dir: &Path) -> (Arc<Runtime>, Arc<Rec>) {
    let rec = Arc::new(Rec::default());
    let rt = Arc::new(Runtime::open(dir, opts(), rec.clone()).unwrap());
    (rt, rec)
}

#[test]
fn second_runtime_on_same_dir_is_vault_in_use() {
    let d = tempfile::tempdir().unwrap();
    let _first = open(d.path());
    assert!(matches!(
        Runtime::open(d.path(), opts(), Arc::new(Rec::default())),
        Err(OpenError::VaultInUse)
    ));
}

#[test]
fn short_passphrase_is_refused() {
    let (d, f) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (rt, _) = open(d.path());
    assert_eq!(
        rt.sync_setup(f.path().to_str().unwrap(), "short")
            .unwrap_err(),
        "use a passphrase of at least 8 characters"
    );
}

#[test]
fn setup_then_unlock_on_a_second_device_syncs_a_note() {
    let (a, b, f) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let folder = f.path().to_str().unwrap();
    let (ra, rec_a) = open(a.path());
    let id = ra.vault().lock().unwrap().create_note(None).unwrap().id;
    let recovery = ra.sync_setup(folder, "correct horse").unwrap();
    assert!(!recovery.is_empty());
    ra.sync_now().unwrap();
    assert!(
        rec_a.0.lock().unwrap().contains(&"sync".to_string()),
        "a finished round is reported"
    );
    let (rb, rec_b) = open(b.path());
    rb.sync_unlock(folder, "correct horse").unwrap();
    assert!(rb.vault().lock().unwrap().note(&id).is_ok());
    assert!(
        rec_b.0.lock().unwrap().contains(&"notes".to_string()),
        "received changes refresh the UI"
    );
    assert_eq!(rb.sync_status().folder.as_deref(), Some(folder));
}

/// A device with one note "Old", syncing through `folder`.
fn with_old_note(data: &Path, folder: &str) -> (Arc<Runtime>, String) {
    let (rt, _) = open(data);
    let id = rt.vault().lock().unwrap().create_note(None).unwrap().id;
    rt.vault().lock().unwrap().set_title(&id, "Old").unwrap();
    rt.sync_setup(folder, "correct horse").unwrap();
    rt.sync_now().unwrap();
    (rt, id)
}
fn title(rt: &Runtime, id: &str) -> Option<String> {
    let v = rt.vault();
    let mut v = v.lock().unwrap();
    v.note(id).ok().map(|(meta, _)| meta.title)
}
fn set_title(rt: &Runtime, id: &str, title: &str) {
    rt.vault().lock().unwrap().set_title(id, title).unwrap();
}

#[test]
fn a_new_folder_gets_every_note() {
    let dirs: [_; 4] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, b, one, two] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, id) = with_old_note(a.as_ref(), one);
    ra.sync_disconnect().unwrap();
    ra.sync_setup(two, "correct horse").unwrap();
    ra.sync_tick(); // due at once, however short ago the last round was
    let (rb, _) = open(b.as_ref());
    rb.sync_unlock(two, "correct horse").unwrap();
    assert_eq!(title(&rb, &id).as_deref(), Some("Old"));
    // And what comes after.
    set_title(&ra, &id, "New");
    ra.sync_now().unwrap();
    rb.sync_now().unwrap();
    assert_eq!(title(&rb, &id).as_deref(), Some("New"));
}

#[test]
fn the_same_folder_again_goes_on_where_it_stopped() {
    let dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, b, one] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, id) = with_old_note(a.as_ref(), one);
    let (rb, _) = open(b.as_ref());
    rb.sync_unlock(one, "correct horse").unwrap();
    ra.sync_disconnect().unwrap();
    set_title(&ra, &id, "New");
    ra.sync_unlock(one, "correct horse").unwrap();
    rb.sync_now().unwrap();
    assert_eq!(title(&rb, &id).as_deref(), Some("New"));
    assert_eq!(ra.sync_devices().unwrap().len(), 2, "still one per device");
    assert_eq!(rb.sync_now().unwrap().received, 0);
    assert_eq!(ra.sync_now().unwrap().sent, 0);
}

/// Both leave the first folder, B with a change there that A never read. B's file with it isn't
/// in the second folder, and B has nothing newer to send.
#[test]
fn a_folder_another_device_filled_meanwhile_is_read_whole() {
    let dirs: [_; 4] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, b, one, two] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, id) = with_old_note(a.as_ref(), one);
    let (rb, _) = open(b.as_ref());
    rb.sync_unlock(one, "correct horse").unwrap();
    set_title(&rb, &id, "First from B");
    rb.sync_now().unwrap();
    ra.sync_now().unwrap();
    assert_eq!(title(&ra, &id).as_deref(), Some("First from B"));
    let mine = ra.vault().lock().unwrap().create_note(None).unwrap().id;
    set_title(&ra, &mine, "From A");
    ra.sync_disconnect().unwrap();
    set_title(&rb, &id, "From B");
    rb.sync_now().unwrap();
    rb.sync_disconnect().unwrap();
    rb.sync_setup(two, "correct horse").unwrap();
    rb.sync_now().unwrap();
    ra.sync_unlock(two, "correct horse").unwrap();
    assert_eq!(title(&ra, &id).as_deref(), Some("From B"));
    rb.sync_now().unwrap();
    assert_eq!(title(&rb, &mine).as_deref(), Some("From A"));
}

/// Only A got C's last change, which A doesn't send on. A and B go to another folder, C doesn't.
#[test]
fn a_new_folder_brings_what_only_the_other_device_received() {
    let dirs: [_; 5] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, b, c, one, two] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, id) = with_old_note(a.as_ref(), one);
    let ((rb, _), (rc, _)) = (open(b.as_ref()), open(c.as_ref()));
    rb.sync_unlock(one, "correct horse").unwrap();
    rc.sync_unlock(one, "correct horse").unwrap();
    set_title(&rc, &id, "From C");
    rc.sync_now().unwrap();
    ra.sync_now().unwrap();
    ra.sync_disconnect().unwrap();
    ra.sync_setup(two, "correct horse").unwrap();
    ra.sync_now().unwrap();
    rb.sync_disconnect().unwrap();
    assert_eq!(title(&rb, &id).as_deref(), Some("Old"));
    rb.sync_unlock(two, "correct horse").unwrap();
    assert_eq!(title(&rb, &id).as_deref(), Some("From C"));
}

/// The key opens what is in the folder: another device joins with it and gets the note.
fn joins_with(key: &str, folder: &str, id: &str) {
    let d = tempfile::tempdir().unwrap();
    let (rt, _) = open(d.path());
    rt.sync_unlock(folder, key).unwrap();
    assert_eq!(title(&rt, id).as_deref(), Some("Old"));
}

fn names(dir: &Path) -> Vec<String> {
    let all = std::fs::read_dir(dir).unwrap().flatten();
    all.map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// The folder takes vault.json and nothing after it. The recovery key is shown only once, so it
/// can't depend on the first round.
#[cfg(unix)]
#[test]
fn a_first_round_that_fails_does_not_take_the_recovery_key_with_it() {
    let dirs: [_; 2] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, one] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, _) = open(a.as_ref());
    let id = ra.vault().lock().unwrap().create_note(None).unwrap().id;
    set_title(&ra, &id, "Old");
    // Not there yet, and it can't be made.
    std::os::unix::fs::symlink("gone", dirs[1].path().join("devices")).unwrap();
    let key = ra.sync_setup(one, "correct horse").unwrap();
    assert_eq!(ra.sync_status().last_sync, None, "no round was waited for");
    assert_eq!(ra.sync_status().folder.as_deref(), Some(one));
    ra.sync_tick();
    assert!(ra.sync_status().error.is_some(), "the person hears of it");
    std::fs::remove_file(dirs[1].path().join("devices")).unwrap();
    ra.sync_now().unwrap();
    assert_eq!(ra.sync_status().error, None);
    joins_with(&key, one, &id);
}

/// A vault.json whose key nobody saw must not stay behind.
#[cfg(unix)]
#[test]
fn a_set_up_that_fails_can_be_done_again() {
    let dirs: [_; 4] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, one, b, two] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    // This computer's side can't be written.
    let (ra, _) = open(a.as_ref());
    let id = ra.vault().lock().unwrap().create_note(None).unwrap().id;
    set_title(&ra, &id, "Old");
    let config = dirs[0].path().join("sync-config.json");
    std::fs::create_dir(&config).unwrap();
    assert!(ra.sync_setup(one, "correct horse").is_err());
    assert_eq!(names(one.as_ref()), [""; 0]);
    assert!(!ra.sync_inspect(one), "to set up, not to unlock");
    std::fs::remove_dir(&config).unwrap();
    let key = ra.sync_setup(one, "correct horse").unwrap();
    ra.sync_now().unwrap();
    joins_with(&key, one, &id);

    // The folder can't be: a full disk, or a drive that is read only.
    let (rb, _) = open(b.as_ref());
    let refused = read_only(&[two.as_ref()], || rb.sync_setup(two, "correct horse"));
    assert!(refused.is_err());
    assert_eq!(rb.sync_status().folder, None);
    assert_eq!(names(two.as_ref()), [""; 0]);
    assert!(!dirs[2].path().join("sync-config.json").exists());
    rb.sync_setup(two, "correct horse").unwrap();
}

/// Pressed twice, or another computer was quicker: one vault.json, and the key of that one.
#[test]
fn two_set_ups_at_once_make_one_vault() {
    let dirs: [_; 2] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, one] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, _) = open(a.as_ref());
    let keys: Vec<_> = std::thread::scope(|s| {
        let set_up = || ra.sync_setup(one, "correct horse");
        let both = [s.spawn(set_up), s.spawn(set_up)];
        both.map(|t| t.join().unwrap())
            .into_iter()
            .flatten()
            .collect()
    });
    assert_eq!(keys.len(), 1);
    let json = std::fs::read(dirs[1].path().join("vault.json")).unwrap();
    let vf: VaultFile = serde_json::from_slice(&json).unwrap();
    vf.unlock_recovery(&keys[0]).unwrap();
}

/// The earlier folder stays the one synced with, now and at the next launch.
#[cfg(unix)]
#[test]
fn a_set_up_that_fails_leaves_the_earlier_folder_in_use() {
    let dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, one, two] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, _) = with_old_note(a.as_ref(), one);
    assert!(read_only(&[two.as_ref()], || ra.sync_setup(two, "correct horse")).is_err());
    assert_eq!(ra.sync_status().folder.as_deref(), Some(one));
    ra.sync_now().unwrap();
    drop(ra);
    let (ra, _) = open(a.as_ref());
    assert_eq!(ra.sync_status().folder.as_deref(), Some(one));
}

/// Unplugged, moved or emptied: a round would make the folder again, without the vault.json
/// that opens it, and then nobody could join it or set it up.
#[test]
fn a_round_does_not_fill_a_folder_without_its_vault_json() {
    let dirs: [_; 2] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let folder = dirs[1].path().join("sync");
    let one = folder.to_str().unwrap();
    std::fs::create_dir(&folder).unwrap();
    let (ra, _) = open(dirs[0].path());
    let id = ra.vault().lock().unwrap().create_note(None).unwrap().id;
    set_title(&ra, &id, "Old");
    let key = ra.sync_setup(one, "correct horse").unwrap();
    let away = dirs[1].path().join("unplugged");
    std::fs::rename(&folder, &away).unwrap();
    assert!(ra.sync_now().is_err());
    assert!(!folder.exists());
    let error = ra.sync_status().error.unwrap();
    assert!(error.starts_with("Sync folder not found"), "{error}");
    std::fs::rename(&away, &folder).unwrap();
    ra.sync_now().unwrap();
    joins_with(&key, one, &id);

    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    assert!(ra.sync_now().is_err());
    assert_eq!(names(&folder), [""; 0]);
    let key = ra.sync_setup(one, "correct horse").unwrap();
    ra.sync_now().unwrap();
    joins_with(&key, one, &id);
}

#[test]
fn agent_call_through_the_endpoint_tells_the_listener() {
    let d = tempfile::tempdir().unwrap();
    let (rt, rec) = open(d.path());
    let out = waymark_core::agent::call_app(
        d.path(),
        "Claude Code",
        "create_note",
        &json!({ "title": "x" }),
    )
    .unwrap()
    .unwrap();
    let id = out.trim_start_matches("Created note ").to_string();
    assert!(rec.0.lock().unwrap().contains(&format!("note {id} Agent")));
    waymark_core::agent::call_app(
        d.path(),
        "Claude Code",
        "search_notes",
        &json!({ "query": "x" }),
    )
    .unwrap()
    .unwrap();
    assert_eq!(rec.0.lock().unwrap().len(), 1, "reads don't refresh");
    assert_eq!(
        rt.vault().lock().unwrap().agent_edits(&id).unwrap()[0].agent,
        "Claude Code"
    );
}

#[test]
fn the_runtime_names_the_vaults_edits() {
    let d = tempfile::tempdir().unwrap();
    let named = Options {
        device_name: Some("Mac A".into()),
        ..opts()
    };
    let rt = Runtime::open(d.path(), named, Arc::new(Rec::default())).unwrap();
    let vault = rt.vault();
    let id = {
        let mut v = vault.lock().unwrap();
        let id = v.create_note(None).unwrap().id;
        let typed = TextChange {
            from: 0,
            to: 0,
            insert: "typed".into(),
        };
        v.apply_edit(&id, &[typed]).unwrap();
        id
    };
    let args = json!({ "id": id, "append": "theirs" });
    waymark_core::agent::call_app(d.path(), "Claude Code", "update_note", &args)
        .unwrap()
        .unwrap();
    let all = vault.lock().unwrap().history(&id, None).unwrap();
    let who: Vec<_> = (all.iter())
        .map(|v| (v.device.as_deref(), v.agent.as_deref()))
        .collect();
    assert_eq!(
        who,
        [(Some("Mac A"), Some("Claude Code")), (Some("Mac A"), None)]
    );
}

#[test]
fn shutdown_writes_unsaved_edits() {
    let d = tempfile::tempdir().unwrap();
    let id = {
        let (rt, _) = open(d.path());
        let v = rt.vault();
        let mut v = v.lock().unwrap();
        let id = v.create_note(None).unwrap().id;
        v.apply_edit(
            &id,
            &[TextChange {
                from: 0,
                to: 0,
                insert: "typed".into(),
            }],
        )
        .unwrap();
        drop(v);
        rt.shutdown();
        id
    };
    let mut v = waymark_core::Vault::open(d.path()).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "typed");
}

#[test]
fn mirror_export_runs_on_shutdown() {
    let (d, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (rt, _) = open(d.path());
    rt.export_markdown(out.path(), true).unwrap();
    assert_eq!(rt.export_status().as_deref(), Some(out.path()));
    let id = rt.vault().lock().unwrap().create_note(None).unwrap().id;
    rt.vault()
        .lock()
        .unwrap()
        .set_title(&id, "Late note")
        .unwrap();
    rt.shutdown();
    let found = walk(out.path())
        .iter()
        .any(|p| p.to_string_lossy().contains("Late note"));
    assert!(found, "the mirror got the note written just before quit");
    assert!(
        rt.vault()
            .lock()
            .unwrap()
            .list_notes(&NoteFilter::default())
            .unwrap()
            .len()
            == 1
    );
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p))
        } else {
            out.push(p)
        }
    }
    out
}

#[test]
fn no_agent_endpoint_when_turned_off() {
    let d = tempfile::tempdir().unwrap();
    let opts = Options {
        agent_endpoint: false,
        ..opts()
    };
    let _rt = Runtime::open(d.path(), opts, Arc::new(Rec::default())).unwrap();
    assert!(!d.path().join("app-endpoint.json").exists());
}

#[test]
fn agent_endpoint_is_on_by_default() {
    let d = tempfile::tempdir().unwrap();
    let _rt = Runtime::open(d.path(), Options::default(), Arc::new(Rec::default())).unwrap();
    assert!(d.path().join("app-endpoint.json").exists());
}

#[test]
fn agent_running_says_whether_the_endpoint_started() {
    let d = tempfile::tempdir().unwrap();
    let with = |agent_endpoint| {
        let opts = Options {
            agent_endpoint,
            ..opts()
        };
        Runtime::open(d.path(), opts, Arc::new(Rec::default()))
            .unwrap()
            .agent_running()
    };
    assert!(with(true));
    assert!(!with(false));
    // A folder where the endpoint file goes: it can't start.
    std::fs::remove_file(d.path().join("app-endpoint.json")).unwrap();
    std::fs::create_dir(d.path().join("app-endpoint.json")).unwrap();
    assert!(!with(true));
}

#[test]
fn idle_lock_notifies_listener() {
    let d = tempfile::tempdir().unwrap();
    let (rt, rec) = open(d.path());
    let v = rt.vault();
    // Unlocked "5 minutes ago": the tick runs on the real clock.
    v.lock()
        .unwrap()
        .set_now_for_tests(Some(now_ms() - LOCK_IDLE_MS));
    assert!(
        rt.set_up_lock("password1", None, None).unwrap().is_some(),
        "a new recovery key to show"
    );
    rt.lock_tick();
    assert!(!v.lock().unwrap().is_unlocked());
    assert_eq!(*rec.0.lock().unwrap(), ["notes"]);
    rt.lock_tick();
    assert_eq!(rec.0.lock().unwrap().len(), 1, "nothing left to lock");

    v.lock().unwrap().set_now_for_tests(None);
    v.lock().unwrap().unlock("password1").unwrap();
    rt.lock_tick();
    assert!(v.lock().unwrap().is_unlocked(), "just used");
    rt.lock_now().unwrap();
    assert!(!v.lock().unwrap().is_unlocked());
    assert_eq!(rec.0.lock().unwrap().len(), 2);
}

/// The message the app shows for a refused lock action.
fn why(e: waymark_core::Error) -> String {
    match e {
        waymark_core::Error::Invalid(m) => m,
        other => panic!("{other}"),
    }
}

#[test]
fn outdated_device_blocks_locking() {
    let (d, f) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (rt, _) = open(d.path());
    rt.set_up_lock("password1", None, None).unwrap();
    let id = rt.vault().lock().unwrap().create_note(None).unwrap().id;
    assert!(rt.lock_blockers().unwrap().is_empty(), "no sync target");

    rt.sync_setup(f.path().to_str().unwrap(), "correct horse")
        .unwrap();
    assert!(
        rt.lock_blockers().unwrap().is_empty(),
        "this device doesn't block itself"
    );
    let vf: VaultFile =
        serde_json::from_slice(&std::fs::read(f.path().join("vault.json")).unwrap()).unwrap();
    let key = vf.unlock("correct horse").unwrap();
    for (dev, name) in [("old-mac", "Old Mac"), ("old-pc", "Old PC")] {
        let rel = format!("devices/{dev}/state");
        std::fs::create_dir_all(f.path().join("devices").join(dev)).unwrap();
        let state = json!({ "name": name, "last_seen": 1, "read_upto": {} });
        std::fs::write(
            f.path().join(&rel),
            seal(&key, rel.as_bytes(), state.to_string().as_bytes()),
        )
        .unwrap();
    }
    let mut names = rt.lock_blockers().unwrap();
    names.sort();
    assert_eq!(names, ["Old Mac", "Old PC"]);
    let error = why(rt.lock_note(&id).unwrap_err());
    assert!(
        error.starts_with("Update Waymark on Old ") && error.ends_with(" before locking notes"),
        "{error}"
    );
    assert!(error.contains(", "), "{error}");

    rt.sync_forget_device("old-mac").unwrap();
    rt.sync_forget_device("old-pc").unwrap();
    assert!(rt.lock_note(&id).unwrap().locked);
}

#[test]
fn recovery_key_checked_against_vault_json() {
    let dirs: [_; 4] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, b, fa, fb] = &dirs;
    let (ra, _) = open(a.path());
    assert_eq!(
        why(ra
            .set_up_lock("password1", None, Some("anything"))
            .unwrap_err()),
        "Sync isn't set up"
    );
    let mine = ra
        .sync_setup(fa.path().to_str().unwrap(), "correct horse")
        .unwrap();
    let (rb, _) = open(b.path());
    let other = rb
        .sync_setup(fb.path().to_str().unwrap(), "correct horse")
        .unwrap();
    for wrong in [other.as_str(), "not a key"] {
        assert_eq!(
            why(ra.set_up_lock("password1", None, Some(wrong)).unwrap_err()),
            "That recovery key doesn't open this vault"
        );
    }
    assert!(!ra.vault().lock().unwrap().lock_status().set_up);
    assert_eq!(
        ra.set_up_lock("password1", Some("hint"), Some(&mine))
            .unwrap(),
        None
    );
    let v = ra.vault();
    let mut v = v.lock().unwrap();
    v.lock_now().unwrap();
    v.unlock_recovery(&mine).unwrap();
}

#[test]
fn a_target_without_a_key_blocks_locking() {
    let (d, f) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let id = {
        let (rt, _) = open(d.path());
        rt.sync_setup(f.path().to_str().unwrap(), "correct horse")
            .unwrap();
        rt.set_up_lock("password1", None, None).unwrap();
        rt.vault().lock().unwrap().create_note(None).unwrap().id
    };
    // No keychain: the next launch has the folder configured but not its key.
    let (rt, _) = open(d.path());
    assert!(rt.sync_status().locked);
    let reason = "Can't check your other devices: sync key unavailable";
    assert_eq!(rt.lock_blockers(), Err(reason.into()));
    rt.vault().lock().unwrap().unlock("password1").unwrap();
    assert_eq!(why(rt.lock_note(&id).unwrap_err()), reason);
}

#[test]
fn a_missing_sync_folder_blocks_locking() {
    let (d, f) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let folder = f.path().join("sync");
    std::fs::create_dir(&folder).unwrap();
    let (rt, _) = open(d.path());
    rt.sync_setup(folder.to_str().unwrap(), "correct horse")
        .unwrap();
    rt.set_up_lock("password1", None, None).unwrap();
    let id = rt.vault().lock().unwrap().create_note(None).unwrap().id;
    std::fs::rename(&folder, f.path().join("unmounted")).unwrap();
    assert_eq!(rt.lock_blockers(), Err("Sync folder not found".into()));
    assert_eq!(why(rt.lock_note(&id).unwrap_err()), "Sync folder not found");
    assert!(!folder.exists());
}

/// B, off since, never read C's last note. A forgets C; the first time, its snapshot can't be
/// written.
#[cfg(unix)]
#[test]
fn forgetting_a_device_in_a_folder_keeps_its_last_notes() {
    let dirs: [_; 4] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, b, c, one] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, id) = with_old_note(a.as_ref(), one);
    let ((rb, told), (rc, _)) = (open(b.as_ref()), open(c.as_ref()));
    rb.sync_unlock(one, "correct horse").unwrap();
    rc.sync_unlock(one, "correct horse").unwrap();
    set_title(&rc, &id, "From C");
    rc.sync_now().unwrap();
    let idc = rc.vault().lock().unwrap().sync_device_id().unwrap();
    let snapshots = dirs[3].path().join("snapshots");
    std::fs::create_dir_all(&snapshots).unwrap();
    assert!(read_only(&[&snapshots], || ra.sync_forget_device(&idc)).is_err());
    assert_eq!(ra.sync_devices().unwrap().len(), 3, "nothing deleted");
    ra.sync_forget_device(&idc).unwrap();
    assert_eq!(ra.sync_devices().unwrap().len(), 2);
    told.0.lock().unwrap().clear();
    rb.sync_now().unwrap();
    assert!(
        told.0.lock().unwrap().contains(&"notes".into()),
        "to show it"
    );
    assert_eq!(title(&rb, &id).as_deref(), Some("From C"));
}

/// C's last file came only in part. C goes all the same, and the person hears what that costs.
#[test]
fn forgetting_a_device_says_what_could_not_be_read() {
    let dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, c, one] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, id) = with_old_note(a.as_ref(), one);
    let (rc, _) = open(c.as_ref());
    rc.sync_unlock(one, "correct horse").unwrap();
    set_title(&rc, &id, "From C");
    rc.sync_now().unwrap();
    let idc = rc.vault().lock().unwrap().sync_device_id().unwrap();
    let files = std::fs::read_dir(dirs[2].path().join("devices").join(&idc)).unwrap();
    let last = (files.flatten().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "bin"))
        .max()
        .unwrap();
    let bytes = std::fs::read(&last).unwrap();
    std::fs::write(&last, &bytes[..bytes.len() / 2]).unwrap();
    assert_eq!(
        ra.sync_forget_device(&idc).unwrap_err(),
        "The device is removed. 1 of its file(s) could not be read, so changes only in them are lost."
    );
    assert_eq!(ra.sync_devices().unwrap().len(), 1);
    ra.sync_now().unwrap();
    assert_eq!(ra.sync_status().error, None);
}

/// The round worked, and its message names the note until its file could go.
#[test]
fn a_note_that_cannot_be_removed_is_named_until_it_can_be() {
    let d = [(); 3].map(|_| tempfile::tempdir().unwrap());
    let folder = d[2].path().to_str().unwrap();
    let (ra, _) = open(d[0].path());
    let (rb, rec) = open(d[1].path());
    let v = ra.vault();
    let id = v.lock().unwrap().create_note(None).unwrap().id;
    set_title(&ra, &id, "Old plan");
    ra.sync_setup(folder, "correct horse").unwrap();
    ra.sync_now().unwrap(); // the setup leaves the first round to the next tick
    rb.sync_unlock(folder, "correct horse").unwrap();
    assert_eq!(title(&rb, &id).as_deref(), Some("Old plan"));
    v.lock().unwrap().trash_note(&id).unwrap();
    v.lock().unwrap().empty_trash().unwrap();
    ra.sync_now().unwrap();
    // A folder in its place can't be deleted as a file.
    let file = d[1].path().join(format!("notes/{id}.loro"));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let before = rb.sync_status().last_sync;
    std::thread::sleep(Duration::from_millis(5));
    for _ in 0..2 {
        rb.sync_now().unwrap();
        let why = rb.sync_status().error.unwrap();
        assert!(why.starts_with("“Old plan” was deleted for good"), "{why}");
        assert!(rb.sync_status().last_sync > before);
    }
    std::fs::remove_dir(&file).unwrap();
    rec.0.lock().unwrap().clear();
    rb.sync_now().unwrap();
    assert_eq!(rb.sync_status().error, None);
    let told = rec.0.lock().unwrap().clone();
    assert!(told.contains(&"notes".to_string()), "it left the lists");
}

/// Runs `f` with `dirs` read-only.
#[cfg(unix)]
fn read_only<T>(dirs: &[&Path], f: impl FnOnce() -> T) -> T {
    use std::os::unix::fs::PermissionsExt;
    let mode = |m| {
        for d in dirs {
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(m)).unwrap();
        }
    };
    mode(0o555);
    let out = f();
    mode(0o755);
    out
}

#[cfg(unix)]
#[test]
fn typing_held_after_a_failed_idle_lock_keeps_its_error_until_saved() {
    let d = tempfile::tempdir().unwrap();
    let notes = d.path().join("notes");
    let (rt, rec) = open(d.path());
    rt.set_up_lock("password1", None, None).unwrap();
    let v = rt.vault();
    let id = v.lock().unwrap().create_note(None).unwrap().id;
    rt.lock_note(&id).unwrap();
    {
        let mut v = v.lock().unwrap();
        v.set_now_for_tests(Some(now_ms() - LOCK_IDLE_MS));
        let typing = TextChange {
            from: 0,
            to: 0,
            insert: "typed".into(),
        };
        v.apply_edit(&id, &[typing]).unwrap();
    }
    // Neither the sealed file nor `pending/` can be written.
    read_only(&[d.path(), &notes], || {
        rt.lock_tick();
        assert!(!v.lock().unwrap().is_unlocked());
        assert_eq!(*rec.0.lock().unwrap(), ["notes"]);
        assert!(rt.save_error().is_some(), "the idle lock reports it");
        rt.autosave();
        assert!(rt.save_error().is_some(), "autosave saved nothing");
        assert!(rt.lock_now().is_err());
        rt.shutdown();
        assert!(rt.save_error().is_some(), "nor did quitting");
        assert!(v.lock().unwrap().has_unsaved());
    });
    rt.autosave();
    assert_eq!(rt.save_error(), None);
    let mut v = v.lock().unwrap();
    assert!(!v.has_unsaved());
    v.unlock("password1").unwrap();
    assert_eq!(v.note(&id).unwrap().1, "typed");
}

#[cfg(unix)]
#[test]
fn a_successful_lock_clears_a_stale_save_error() {
    let d = tempfile::tempdir().unwrap();
    let (rt, _) = open(d.path());
    let v = rt.vault();
    v.lock()
        .unwrap()
        .set_now_for_tests(Some(now_ms() - LOCK_IDLE_MS));
    rt.set_up_lock("password1", None, None).unwrap();
    let id = v.lock().unwrap().create_note(None).unwrap().id;
    for lock in [Runtime::lock_tick, |rt: &Runtime| rt.lock_now().unwrap()] {
        v.lock().unwrap().unlock("password1").unwrap();
        let typing = TextChange {
            from: 0,
            to: 0,
            insert: "x".into(),
        };
        v.lock().unwrap().apply_edit(&id, &[typing]).unwrap();
        read_only(&[&d.path().join("notes")], || rt.autosave());
        assert!(rt.save_error().is_some());
        lock(&rt);
        assert_eq!(rt.save_error(), None);
    }
}

/// A note "Diary", exported to a mirror.
fn mirrored_note(rt: &Runtime, notebook: Option<&str>, out: &Path) -> String {
    let v = rt.vault();
    let id = v.lock().unwrap().create_note(notebook).unwrap().id;
    v.lock().unwrap().set_title(&id, "Diary").unwrap();
    v.lock().unwrap().flush().unwrap();
    rt.export_markdown(out, true).unwrap();
    assert!(
        walk(out)
            .iter()
            .any(|p| p.to_string_lossy().contains("Diary"))
    );
    id
}

#[test]
fn mirror_drops_a_note_once_it_is_locked() {
    let (d, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (rt, _) = open(d.path());
    let id = mirrored_note(&rt, None, out.path());
    rt.set_up_lock("password1", None, None).unwrap();
    rt.vault().lock().unwrap().lock_note(&id).unwrap();
    std::thread::sleep(Duration::from_millis(10_100)); // the mirror's settle time
    rt.export_tick(false);
    assert!(
        !walk(out.path())
            .iter()
            .any(|p| p.to_string_lossy().contains("Diary")),
        "the locked note's plain .md left the mirror"
    );
}

#[test]
fn mirror_drops_notes_once_their_notebook_is_personal() {
    let (d, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (rt, _) = open(d.path());
    let nb = rt
        .vault()
        .lock()
        .unwrap()
        .create_notebook("Home", None)
        .unwrap();
    mirrored_note(&rt, Some(&nb), out.path());
    rt.vault()
        .lock()
        .unwrap()
        .set_notebook_personal(&nb, true)
        .unwrap();
    std::thread::sleep(Duration::from_millis(10_100)); // the mirror's settle time
    rt.export_tick(false);
    assert!(
        !walk(out.path())
            .iter()
            .any(|p| p.to_string_lossy().contains("Diary")),
        "the Personal notebook's notes left the mirror"
    );
}

/// Every app shows this text as it is.
#[test]
fn the_status_names_a_note_that_cannot_be_read() {
    let dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [a, b, f] = dirs.each_ref().map(|d| d.path().to_str().unwrap());
    let (ra, old) = with_old_note(a.as_ref(), f);
    ra.sync_disconnect().unwrap();
    let plans = ra.vault().lock().unwrap().create_note(None).unwrap().id;
    set_title(&ra, &plans, "Plans"); // never sent
    ra.vault().lock().unwrap().flush().unwrap();
    drop(ra);
    std::fs::write(Path::new(a).join(format!("notes/{plans}.loro")), b"").unwrap();
    let (rb, _) = open(b.as_ref());
    rb.sync_unlock(f, "correct horse").unwrap();
    set_title(&rb, &old, "New");
    rb.sync_now().unwrap();

    let (ra, _) = open(a.as_ref());
    ra.sync_unlock(f, "correct horse").unwrap();
    for _ in 0..2 {
        ra.sync_now().unwrap();
        assert_eq!(
            ra.sync_status().error.as_deref(),
            Some("Couldn't read the note “Plans” on this computer. The rest is synced.")
        );
    }
    assert!(ra.sync_status().last_sync.is_some());
    assert_eq!(title(&ra, &old).as_deref(), Some("New"));
}

#[test]
fn mirror_drops_a_note_once_it_is_a_template() {
    let (d, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (rt, _) = open(d.path());
    let id = mirrored_note(&rt, None, out.path());
    rt.vault().lock().unwrap().set_template(&id, true).unwrap();
    std::thread::sleep(Duration::from_millis(10_100)); // the mirror's settle time
    rt.export_tick(false);
    assert!(
        !walk(out.path())
            .iter()
            .any(|p| p.to_string_lossy().contains("Diary")),
        "the template's .md left the mirror"
    );
}
