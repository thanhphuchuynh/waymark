use std::sync::{Arc, Mutex};

use serde_json::json;
use waymark_ffi::*;

#[derive(Default)]
struct Rec(Mutex<Vec<String>>);
impl SessionListener for Rec {
    fn note_changed(&self, id: String, source: ChangeSource) {
        self.0.lock().unwrap().push(format!("{id} {source:?}"));
    }
    fn notes_changed(&self) {}
    fn sync_status_changed(&self, _: SyncState) {}
}

fn open(dir: &std::path::Path) -> (Arc<Session>, Arc<Rec>) {
    let rec = Arc::new(Rec::default());
    (
        Session::open(dir.to_string_lossy().into(), false, rec.clone()).unwrap(),
        rec,
    )
}

fn edit(from: u32, to: u32, insert: &str) -> TextEdit {
    TextEdit {
        from,
        to,
        insert: insert.into(),
    }
}

#[test]
fn open_create_edit_and_read_back() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let n = s.create_note(None).unwrap();
    s.apply_edit(n.id.clone(), vec![edit(0, 0, "héllo 👋")], None)
        .unwrap();
    assert_eq!(s.note(n.id).unwrap().body, "héllo 👋");
}

#[test]
fn edit_offsets_are_utf16() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let id = s.create_note(None).unwrap().id;
    s.apply_edit(id.clone(), vec![edit(0, 0, "👋x")], None)
        .unwrap();
    s.apply_edit(id.clone(), vec![edit(2, 3, "y")], None)
        .unwrap();
    assert_eq!(s.note(id).unwrap().body, "👋y");
}

#[test]
fn second_session_is_vault_in_use() {
    let d = tempfile::tempdir().unwrap();
    let _first = open(d.path());
    let second = Session::open(
        d.path().to_string_lossy().into(),
        false,
        Arc::new(Rec::default()),
    );
    assert!(matches!(second, Err(WaymarkError::VaultInUse)));
}

#[test]
fn listener_hears_agent_edits() {
    let d = tempfile::tempdir().unwrap();
    let (_s, rec) = open(d.path());
    let out = waymark_core::agent::call_app(
        d.path(),
        "Claude Code",
        "create_note",
        &json!({ "title": "x" }),
    )
    .unwrap()
    .unwrap();
    let id = out.trim_start_matches("Created note ");
    assert_eq!(*rec.0.lock().unwrap(), vec![format!("{id} Agent")]);
}

#[test]
fn undo_agent_edit_round_trips_through_the_ffi_types() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let id = s.create_note(None).unwrap().id;
    s.apply_edit(id.clone(), vec![edit(0, 0, "a\nb\n")], None)
        .unwrap();
    waymark_core::agent::call_app(
        d.path(),
        "Claude Code",
        "update_note",
        &json!({ "id": id, "body": "a\nB\n" }),
    )
    .unwrap()
    .unwrap();
    assert!(s.note(id.clone()).unwrap().meta.agent);
    let kinds: Vec<DiffKind> = s
        .agent_changes(id.clone())
        .unwrap()
        .into_iter()
        .map(|l| l.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![DiffKind::Same, DiffKind::Removed, DiffKind::Added]
    );
    assert_eq!(s.agent_edits(id.clone()).unwrap()[0].agent, "Claude Code");
    s.undo_agent_edit(id.clone()).unwrap();
    assert_eq!(s.note(id.clone()).unwrap().body, "a\nb\n");
    assert_eq!(s.can_undo_agent_edit(id).unwrap(), UndoCheck::NothingToUndo);
}

#[test]
fn open_with_options_and_save_now() {
    let d = tempfile::tempdir().unwrap();
    let options = SessionOptions {
        agent_endpoint: false,
        auto_sync: false,
        device_name: Some("Test iPhone".into()),
    };
    let s = Session::open_with(
        d.path().to_string_lossy().into(),
        false,
        options,
        Arc::new(Rec::default()),
    )
    .unwrap();
    assert!(!d.path().join("app-endpoint.json").exists());
    s.create_note(None).unwrap();
    assert_eq!(s.save_now(), None);
    s.sync_tick();
    s.set_foreground(false);
    s.set_foreground(true);
}

#[test]
fn recordings_cross_the_ffi() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let added = s.add_media(b"ID3\x04\0\0talk".to_vec()).unwrap();
    assert_eq!(added.kind, MediaKind::Audio);
    let got = s.media(added.hash).unwrap();
    assert_eq!(
        (got.bytes, got.mime.as_str()),
        (b"ID3\x04\0\0talk".to_vec(), "audio/mpeg")
    );
}

#[test]
fn media_text_round_trips_through_the_ffi_types() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let id = s.create_note(None).unwrap().id;
    let (img, audio) = ("a".repeat(64), "b".repeat(64));
    let body = format!("![x](wm-img://{img})\n![r](wm-audio://{audio})");
    s.apply_edit(id.clone(), vec![edit(0, 0, &body)], None)
        .unwrap();
    let mut missing = s.missing_media_text().unwrap();
    missing.sort_by(|a, b| a.hash.cmp(&b.hash));
    assert_eq!(missing.len(), 2);
    assert_eq!(missing[0].note_id, id);
    assert_eq!(missing[1].kind, MediaKind::Audio);

    let seen = MediaTextRecord::Image {
        lines: vec![TextLine {
            text: "zebra".into(),
            x: 0.1,
            y: 0.2,
            w: 0.3,
            h: 0.4,
        }],
    };
    let spoken = MediaTextRecord::Transcript {
        language: "en-US".into(),
        text: "hi".into(),
        words: vec![Word {
            start_ms: 1,
            end_ms: 2,
            from: 0,
            to: 2,
        }],
    };
    assert_eq!(s.media_text(id.clone(), img.clone()).unwrap(), None);
    s.set_media_text(id.clone(), img.clone(), seen.clone())
        .unwrap();
    s.set_media_text(id.clone(), audio.clone(), spoken.clone())
        .unwrap();
    assert_eq!(s.media_text(id.clone(), img).unwrap(), Some(seen));
    assert_eq!(s.media_text(id, audio).unwrap(), Some(spoken));
    assert!(s.missing_media_text().unwrap().is_empty());
    let hits = s.search("zebra".into()).unwrap();
    assert_eq!(hits[0].found_in, Some(FoundIn::Image));
}

#[test]
fn reminder_round_trips_through_the_ffi() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    s.set_time_zone("Europe/Berlin".into()).unwrap();
    assert!(s.set_time_zone("Mars/Olympus".into()).is_err());
    let id = s.create_note(None).unwrap().id;
    let meta = s
        .set_reminder(
            id.clone(),
            "2099-01-01T09:00".into(),
            "Europe/Berlin".into(),
            Repeat::None,
            Some("call".into()),
        )
        .unwrap();
    assert_eq!(meta.reminder.unwrap().message.as_deref(), Some("call"));

    let listed = |s: &Session| s.list_notes(NoteFilter::default()).unwrap().remove(0);
    let view = listed(&s).reminder.unwrap();
    assert_eq!(view.bucket, ReminderBucket::Upcoming);

    s.mark_reminder_done(id.clone(), view.next_key.unwrap())
        .unwrap();
    assert_eq!(listed(&s).reminder, None);
    // Snooze an occurrence that has passed.
    s.set_reminder(
        id.clone(),
        "2000-01-01T09:00".into(),
        "Europe/Berlin".into(),
        Repeat::None,
        None,
    )
    .unwrap();
    assert_eq!(listed(&s).reminder.unwrap().bucket, ReminderBucket::Overdue);
    let until = 4_000_000_000_000;
    s.snooze_reminder(id.clone(), until).unwrap();
    assert_eq!(listed(&s).reminder.unwrap().next_at, Some(until));
    assert_eq!(s.clear_reminder(id.clone()).unwrap().reminder, None);

    let meta = s
        .set_due(id.clone(), Some("2099-01-02".into()), Some(true))
        .unwrap();
    assert_eq!(meta.due.as_deref(), Some("2099-01-02"));
    assert_eq!(meta.reminder.unwrap().zone, "Europe/Berlin");
    assert_eq!(listed(&s).due_bucket, Some(DueBucket::Later));

    s.trash_note(id.clone()).unwrap();
    assert!(matches!(
        s.set_due(id, None, None),
        Err(WaymarkError::Invalid { .. })
    ));
}

#[test]
fn agent_due_date_is_listed_for_review() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let id = s.create_note(None).unwrap().id;
    waymark_core::agent::call_app(
        d.path(),
        "Claude Code",
        "set_due",
        &json!({ "id": id, "date": "2099-01-02" }),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        s.agent_meta_changes(id).unwrap(),
        vec![AgentMetaChange::DueSet("2099-01-02".into())]
    );
}

#[test]
fn lock_round_trips_through_the_ffi() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let short = s.set_up_lock("short".into(), None, None);
    assert!(matches!(short, Err(WaymarkError::Invalid { message })
        if message == "Use a lock password of at least 8 characters"));
    let recovery = s
        .set_up_lock("open sesame".into(), Some("hint".into()), None)
        .unwrap()
        .expect("a new recovery key");
    let id = s.create_note(None).unwrap().id;
    s.apply_edit(id.clone(), vec![edit(0, 0, "secret")], None)
        .unwrap();
    assert!(s.lock_note(id.clone()).unwrap().locked);
    assert_eq!(s.note(id.clone()).unwrap().body, "secret");

    let status = s.lock_status();
    assert!(status.set_up && status.unlocked);
    let key_id = status.keys[0].key_id.clone();
    assert_eq!(status.keys[0].hint.as_deref(), Some("hint"));
    assert_eq!(status.keys[0].notes, 1);
    let key = s.lock_key_bytes(key_id.clone()).unwrap();

    s.lock_now().unwrap();
    assert!(!s.lock_status().unlocked);
    assert!(matches!(
        s.note(id.clone()),
        Err(WaymarkError::NoteLocked { .. })
    ));
    assert!(matches!(s.unlock("open says me".into()),
        Err(WaymarkError::Invalid { message }) if message == "Wrong lock password"));
    assert!(matches!(
        s.unlock_with_key(key_id.clone(), vec![0; 31]),
        Err(WaymarkError::Invalid { .. })
    ));
    s.unlock_with_key(key_id, key).unwrap();
    s.touch_unlocked();
    assert_eq!(s.note(id.clone()).unwrap().body, "secret");

    // Media for a locked note is only ever written sealed.
    let png = b"\x89PNG\r\n\x1a\nsealed".to_vec();
    let hash = s.add_media_for(id.clone(), png.clone()).unwrap().hash;
    assert_eq!(s.media(hash.clone()).unwrap().bytes, png);
    assert!(!d.path().join(format!("images/{hash}.png")).exists());

    s.lock_now().unwrap();
    s.unlock_recovery(recovery).unwrap();
    s.change_lock_password("open sesame".into(), "another one".into())
        .unwrap();
    assert!(!s.remove_lock(id).unwrap().locked);
    assert_eq!(s.lock_blockers().unwrap(), Vec::<String>::new());
}

#[test]
fn personal_notebook_flag_in_ffi() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let id = s.create_notebook("Diary".into(), None).unwrap();
    assert!(!s.notebooks()[0].personal);
    s.set_notebook_personal(id, true).unwrap();
    assert!(s.notebooks()[0].personal);
    assert!(!s.agents_see_personal(), "off by default");
    s.set_agents_see_personal(true).unwrap();
    assert!(s.agents_see_personal());
}

#[test]
fn links_and_history_cross_the_bridge() {
    let d = tempfile::tempdir().unwrap();
    let options = SessionOptions {
        agent_endpoint: true,
        auto_sync: false,
        device_name: Some("Test Mac".into()),
    };
    let s = Session::open_with(
        d.path().to_string_lossy().into(),
        false,
        options,
        Arc::new(Rec::default()),
    )
    .unwrap();
    let note = |title: &str, body: &str| {
        let id = s.create_note(None).unwrap().id;
        s.set_title(id.clone(), title.into()).unwrap();
        s.apply_edit(id.clone(), vec![edit(0, 0, body)], None)
            .unwrap();
        id
    };
    let target = note("Roadmap", "first");
    let linker = note("Linker", "see [[Roadmap]] today");
    let mentioner = note("Mentioner", "the 👋 roadmap slips");

    let linked = s.backlinks(target.clone()).unwrap();
    assert_eq!(linked.len(), 1);
    assert_eq!(
        (linked[0].id.as_str(), linked[0].hit.as_str()),
        (linker.as_str(), "Roadmap")
    );
    let mentions = s.unlinked_mentions(target.clone()).unwrap();
    assert_eq!(mentions.len(), 1);
    assert_eq!(
        (mentions[0].id.as_str(), mentions[0].hit.as_str()),
        (mentioner.as_str(), "roadmap")
    );
    assert!(s.link_mention(mentioner.clone(), target.clone()).unwrap());
    assert_eq!(s.note(mentioner).unwrap().body, "the 👋 [[roadmap]] slips");
    assert_eq!(s.backlinks(target.clone()).unwrap().len(), 2);
    assert!(s.unlinked_mentions(target.clone()).unwrap().is_empty());

    waymark_core::agent::call_app(
        d.path(),
        "Claude Code",
        "update_note",
        &json!({ "id": target, "body": "second" }),
    )
    .unwrap()
    .unwrap();
    let all = s.history(target.clone(), None).unwrap();
    assert_eq!(
        all.iter()
            .map(|v| (v.device.as_deref(), v.agent.as_deref()))
            .collect::<Vec<_>>(),
        [
            (Some("Test Mac"), Some("Claude Code")),
            (Some("Test Mac"), None),
        ]
    );
    assert!(all[0].at.is_some());
    assert_eq!((all[0].added, all[0].removed), (1, 1));
    let first = all[1].version.clone();
    let older = s
        .history(target.clone(), Some(all[0].version.clone()))
        .unwrap();
    assert_eq!(older, all[1..]);
    assert_eq!(
        s.version_text(target.clone(), first.clone()).unwrap(),
        "first"
    );
    let changes: Vec<(DiffKind, String)> = s
        .version_changes(target.clone(), first.clone())
        .unwrap()
        .into_iter()
        .map(|l| (l.kind, l.text))
        .collect();
    assert_eq!(
        changes,
        [
            (DiffKind::Removed, "first".into()),
            (DiffKind::Added, "second".into()),
        ]
    );
    s.restore_version(target.clone(), first.clone()).unwrap();
    assert_eq!(s.note(target.clone()).unwrap().body, "first");

    s.set_up_lock("open sesame".into(), None, None).unwrap();
    s.lock_note(target.clone()).unwrap();
    s.lock_now().unwrap();
    let locked = |e| matches!(e, Some(WaymarkError::NoteLocked { .. }));
    assert!(locked(s.history(target.clone(), None).err()));
    assert!(locked(s.version_text(target.clone(), first.clone()).err()));
    assert!(locked(
        s.version_changes(target.clone(), first.clone()).err()
    ));
    assert!(locked(s.restore_version(target.clone(), first).err()));
    // Its title is in its record, so its links need no key, and a locked source is refused.
    assert_eq!(s.backlinks(target.clone()).unwrap().len(), 2);
    assert!(s.unlinked_mentions(target.clone()).unwrap().is_empty());
    assert!(!s.link_mention(target, linker).unwrap());
}

#[test]
fn templates_cross_the_bridge() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let id = s.create_note(None).unwrap().id;
    s.set_title(id.clone(), "Standup".into()).unwrap();
    s.apply_edit(
        id.clone(),
        vec![edit(0, 0, "👋 {{title}} {{date}} {{time}}: {{cursor}}")],
        None,
    )
    .unwrap();
    assert!(!s.note(id.clone()).unwrap().meta.template);
    assert!(s.set_template(id.clone(), true).unwrap().template);

    let (date, time) = ("2026-12-26".to_string(), "09:05".to_string());
    let made = s
        .new_from_template(id.clone(), None, None, date.clone(), time.clone())
        .unwrap();
    let body = "👋 Standup 2026-12-26 09:05: ";
    assert_eq!(s.note(made.id).unwrap().body, body);
    assert_eq!(made.cursor, Some(body.encode_utf16().count() as u32));
    assert!(made.created);

    assert_eq!(s.daily_template(), None);
    s.set_daily_template(Some(id.clone())).unwrap();
    assert_eq!(s.daily_template(), Some(id.clone()));
    let first = s.daily_note(date.clone(), time.clone(), None).unwrap();
    let again = s.daily_note(date, time, None).unwrap();
    assert!(first.created && !again.created);
    assert_eq!(first.id, again.id);
    s.set_daily_template(None).unwrap();
    assert_eq!(s.daily_template(), None);

    s.set_up_lock("open sesame".into(), None, None).unwrap();
    assert!(matches!(s.lock_note(id), Err(WaymarkError::Invalid { .. })));
}

#[test]
fn renaming_crosses_the_bridge() {
    let d = tempfile::tempdir().unwrap();
    let (s, _) = open(d.path());
    let note = |title: &str, body: &str| {
        let id = s.create_note(None).unwrap().id;
        s.set_title(id.clone(), title.into()).unwrap();
        s.apply_edit(id.clone(), vec![edit(0, 0, body)], None)
            .unwrap();
        id
    };
    let body = |id: &String| s.note(id.clone()).unwrap().body;
    let rename = |id: &String, title: &str| s.set_title(id.clone(), title.into()).unwrap();
    let text = "the 👋 [[roadmap]] slips";
    let (target, linker) = (note("Roadmap", ""), note("Linker", text));

    rename(&target, "Plan");
    assert_eq!(s.on_rename(), OnRename::Ask);
    let old = || (target.clone(), "Roadmap".to_string());
    let ask = |(id, title)| s.renamed(id, title).unwrap();
    let asked = ask(old()).unwrap();
    assert_eq!((asked.ask, asked.edits.len()), (1, 0));

    let edits = s.rename_links(target.clone(), "Roadmap".into()).unwrap();
    assert_eq!(body(&linker), "the 👋 [[Plan]] slips");
    assert_eq!(
        edits,
        [LinkEdit {
            id: linker.clone(),
            title: "Plan".into(),
            version: s.note(linker.clone()).unwrap().version,
            undo: vec![edit(9, 13, "roadmap")],
        }]
    );
    let undone = s.undo_rename_links(edits).unwrap();
    assert_eq!(undone, std::slice::from_ref(&linker));
    assert_eq!(body(&linker), text);

    s.set_on_rename(OnRename::Never).unwrap();
    assert_eq!(s.on_rename(), OnRename::Never);
    let never = ask(old()).unwrap();
    assert_eq!((never.ask, never.edits.len()), (0, 0));
    s.set_on_rename(OnRename::Always).unwrap();
    rename(&target, "");
    assert_eq!(ask(old()), None);
    rename(&target, "Plan");
    let done = ask(old()).unwrap();
    assert_eq!((done.ask, done.edits.len()), (0, 1));
    assert_eq!(body(&linker), "the 👋 [[Plan]] slips");
}
