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
    let error = rt.lock_note(&id).unwrap_err();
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
        ra.set_up_lock("password1", None, Some("anything"))
            .unwrap_err(),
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
            ra.set_up_lock("password1", None, Some(wrong)).unwrap_err(),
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
