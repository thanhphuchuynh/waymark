use serde_json::json;
use waymark_core::*;

fn call(v: &mut Vault, name: &str, args: serde_json::Value) -> Result<String> {
    tools::call(v, name, &args)
}

fn vault() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

fn create(v: &mut Vault, title: &str, body: &str) -> String {
    call(v, "create_note", json!({ "title": title, "body": body }))
        .unwrap()
        .trim_start_matches("Created note ")
        .to_string()
}

#[test]
fn an_agent_edit_records_who_and_both_versions() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Plan", "one\ntwo\n");
    let before = v.note_with_version(&id).unwrap().1;
    tools::call_as(
        &mut v,
        "Claude Code",
        "update_note",
        &json!({ "id": id, "body": "one\nTWO\n" }),
    )
    .unwrap();
    let edits = v.agent_edits(&id).unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0].agent, "An agent");
    assert_eq!(edits[1].agent, "Claude Code");
    assert_eq!(edits[1].before, before);
    // `after` is the text version right after the change; adding the record itself moves the
    // note's version on once more (meta, not text).
    assert_ne!(edits[1].after, edits[1].before);
}

#[test]
fn typing_does_not_accept_an_agent_edit_but_keep_does() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Plan", "a\n");
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: 0,
            insert: "x".into(),
        }],
    )
    .unwrap();
    assert!(v.note(&id).unwrap().0.agent);
    assert_eq!(v.agent_edits(&id).unwrap().len(), 1);
    assert!(!v.keep_agent_edits(&id).unwrap().agent);
    assert!(!v.note(&id).unwrap().0.agent);
    assert!(v.agent_edits(&id).unwrap().is_empty());
}

#[test]
fn only_the_last_twenty_agent_edits_are_kept() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Log", "");
    for i in 0..25 {
        call(
            &mut v,
            "update_note",
            json!({ "id": id, "append": format!("l{i}") }),
        )
        .unwrap();
    }
    assert_eq!(v.agent_edits(&id).unwrap().len(), 20);
}

#[test]
fn reading_and_searching_record_nothing() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Plan", "a");
    v.keep_agent_edits(&id).unwrap();
    call(&mut v, "read_note", json!({ "id": id })).unwrap();
    call(&mut v, "search_notes", json!({ "query": "plan" })).unwrap();
    assert!(v.agent_edits(&id).unwrap().is_empty());
    assert!(!v.note(&id).unwrap().0.agent);
}

#[test]
fn agent_can_create_find_read_and_update_notes() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let out = call(&mut v, "create_note", json!({ "title": "Deploy steps", "body": "1. build", "notebook": "Work/infra", "tags": ["ops"], "status": "active" })).unwrap();
    let id = out
        .split_whitespace()
        .find(|w| w.len() > 30)
        .unwrap()
        .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .to_string();
    assert_eq!(v.notebooks()[0].name, "Work");
    assert_eq!(v.notebooks()[0].children[0].name, "infra");

    let found = call(&mut v, "search_notes", json!({ "query": "build tag:ops" })).unwrap();
    assert!(
        found.contains("Deploy steps") && found.contains(&id),
        "{found}"
    );

    call(
        &mut v,
        "update_note",
        json!({ "id": id, "append": "2. ship" }),
    )
    .unwrap();
    call(
        &mut v,
        "set_status",
        json!({ "id": id, "status": "completed" }),
    )
    .unwrap();
    let read = call(&mut v, "read_note", json!({ "id": id })).unwrap();
    assert!(read.contains("1. build\n2. ship"), "{read}");
    assert!(
        read.contains("status: completed") && read.contains("notebook: Work/infra"),
        "{read}"
    );
    assert!(v.note(&id).unwrap().0.agent, "agent edits are marked");

    v.set_title(&id, "Deploy steps (reviewed)").unwrap(); // the user edits it in the app
    assert!(
        v.note(&id).unwrap().0.agent,
        "a user edit does not accept the agent's change"
    );

    assert!(
        call(&mut v, "list_notebooks", json!({}))
            .unwrap()
            .contains("Work/infra")
    );
    assert!(
        call(&mut v, "list_tags", json!({}))
            .unwrap()
            .contains("ops")
    );
}

#[test]
fn replacing_a_body_merges_by_diff() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: 0,
            insert: "alpha beta gamma".into(),
        }],
    )
    .unwrap();
    let (_, base) = v.note_with_version(&id).unwrap();
    call(
        &mut v,
        "update_note",
        json!({ "id": id, "body": "alpha BETA gamma" }),
    )
    .unwrap();
    // The user's editor still shows the old text and types at its end:
    v.apply_edit_at(
        &id,
        &[TextChange {
            from: 16,
            to: 16,
            insert: "!".into(),
        }],
        Some(&base),
    )
    .unwrap();
    assert_eq!(v.note(&id).unwrap().1, "alpha BETA gamma!");
}

#[test]
fn bad_arguments_are_errors_not_panics() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert!(call(&mut v, "read_note", json!({ "id": "nope" })).is_err());
    assert!(call(&mut v, "read_note", json!({})).is_err());
    assert!(
        call(
            &mut v,
            "set_status",
            json!({ "id": "x", "status": "done-ish" })
        )
        .is_err()
    );
    assert!(call(&mut v, "no_such_tool", json!({})).is_err());
    assert!(call(&mut v, "search_notes", json!({ "query": "\"unclosed" })).is_ok());
    assert_eq!(tools::definitions().as_array().unwrap().len(), 11);
}

#[test]
fn after_an_agent_edit_the_editor_version_stays_current() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let out = call(
        &mut v,
        "create_note",
        json!({ "title": "t", "body": "abc" }),
    )
    .unwrap();
    let id = out.trim_start_matches("Created note ").to_string();
    let (_, base) = v.note_with_version(&id).unwrap();
    let (_, v1) = v
        .apply_edit_at(
            &id,
            &[TextChange {
                from: 3,
                to: 3,
                insert: "d".into(),
            }],
            Some(&base),
        )
        .unwrap();
    assert_eq!(
        v.note_with_version(&id).unwrap().1,
        v1,
        "the next keystroke must take the fast path, not a fork"
    );
}

#[test]
fn a_rejected_create_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert!(
        call(
            &mut v,
            "create_note",
            json!({ "notebook": "A/B", "body": "x" })
        )
        .is_err()
    );
    assert!(
        call(
            &mut v,
            "create_note",
            json!({ "title": "t", "notebook": "A/B", "status": "bogus" })
        )
        .is_err()
    );
    assert!(v.list_notes(&NoteFilter::default()).unwrap().is_empty());
    assert!(v.notebooks().is_empty());
}

#[test]
fn the_users_own_tag_or_status_change_keeps_the_agent_mark() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let out = call(&mut v, "create_note", json!({ "title": "t" })).unwrap();
    let id = out.trim_start_matches("Created note ").to_string();
    v.update_meta(
        &id,
        &MetaPatch {
            status: Some(Some(Status::Completed)),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(v.note(&id).unwrap().0.agent);
    v.keep_agent_edits(&id).unwrap();
    call(
        &mut v,
        "set_status",
        json!({ "id": id, "status": "active" }),
    )
    .unwrap();
    assert!(
        v.note(&id).unwrap().0.agent,
        "the agent's own changes still mark it"
    );
}

#[test]
fn the_agent_endpoint_refuses_huge_lines_and_uses_a_random_token() {
    use std::io::{BufRead, BufReader, Write};
    let dir = tempfile::tempdir().unwrap();
    let ep = waymark_core::agent::serve(dir.path(), |_, _, _| Ok("ok".into())).unwrap();
    assert_eq!(ep.token.len(), 64);
    assert!(
        ep.token.chars().all(|c| c.is_ascii_hexdigit()),
        "hex of 32 random bytes, not UUIDs"
    );
    let s = std::net::TcpStream::connect(("127.0.0.1", ep.port)).unwrap();
    let w = s.try_clone().unwrap();
    std::thread::spawn(move || {
        let _ = writeln!(&w, "{}", "x".repeat(2 << 20));
    });
    let mut line = String::new();
    // Refused either with a reply or by closing on the unread rest; never buffered without limit.
    match BufReader::new(&s).read_line(&mut line) {
        Ok(_) => assert!(line.contains("too long"), "{line}"),
        Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::ConnectionReset),
    }
}

fn serve_vault(dir: &std::path::Path) -> std::sync::Arc<std::sync::Mutex<Vault>> {
    let v = std::sync::Arc::new(std::sync::Mutex::new(Vault::open(dir).unwrap()));
    let h = v.clone();
    waymark_core::agent::serve(dir, move |agent, tool, args| {
        tools::call_as(&mut h.lock().unwrap(), agent, tool, args)
    })
    .unwrap();
    v
}

#[test]
fn the_endpoint_passes_the_agent_name() {
    let dir = tempfile::tempdir().unwrap();
    let v = serve_vault(dir.path());
    let out = waymark_core::agent::call_app(
        dir.path(),
        "Claude Code",
        "create_note",
        &json!({ "title": "x" }),
    )
    .unwrap()
    .unwrap();
    let id = out.trim_start_matches("Created note ").to_string();
    assert_eq!(
        v.lock().unwrap().agent_edits(&id).unwrap()[0].agent,
        "Claude Code"
    );
}

#[test]
fn a_request_without_a_name_is_an_agent() {
    use std::io::{BufRead, BufReader, Write};
    let dir = tempfile::tempdir().unwrap();
    let v = serve_vault(dir.path());
    let ep: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("app-endpoint.json")).unwrap())
            .unwrap();
    let s =
        std::net::TcpStream::connect(("127.0.0.1", ep["port"].as_u64().unwrap() as u16)).unwrap();
    // The shape an older waymark-mcp sends: no "agent" field.
    writeln!(
        &s,
        "{}",
        json!({ "token": ep["token"], "tool": "create_note", "args": { "title": "old" } })
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(&s).read_line(&mut line).unwrap();
    let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
    let id = reply["ok"]
        .as_str()
        .unwrap()
        .trim_start_matches("Created note ")
        .to_string();
    assert_eq!(
        v.lock().unwrap().agent_edits(&id).unwrap()[0].agent,
        "An agent"
    );
}

#[test]
fn read_note_appends_transcript_and_image_text() {
    let (_d, mut v) = vault();
    let (audio, unnamed, named, gone) = (
        "a".repeat(64),
        "b".repeat(64),
        "c".repeat(64),
        "d".repeat(64),
    );
    // A recording before the images: body order, not one kind after the other.
    let body = format!(
        "![Standup](wm-audio://{audio})\n![](wm-img://{unnamed})\n![Whiteboard](wm-img://{named})\n![again](wm-img://{named})"
    );
    let id = create(&mut v, "Plan", &body);
    let image = |lines: &[&str]| MediaText::Image {
        lines: lines
            .iter()
            .map(|t| TextLine {
                text: t.to_string(),
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 0.1,
            })
            .collect(),
    };
    v.set_media_text(&id, &named, &image(&["one", "two"]))
        .unwrap();
    v.set_media_text(&id, &unnamed, &image(&["receipt"]))
        .unwrap();
    v.set_media_text(&id, &gone, &image(&["removed"])).unwrap();
    let spoken = MediaText::Transcript {
        language: "en-US".into(),
        text: "hello there".into(),
        words: vec![],
    };
    v.set_media_text(&id, &audio, &spoken).unwrap();

    let out = call(&mut v, "read_note", json!({ "id": id })).unwrap();
    let want = format!(
        "{body}\n\n## Transcript: Standup\nhello there\n\n## Text in image: image bbbbbbbb\nreceipt\n\n## Text in image: Whiteboard\none\ntwo"
    );
    assert!(out.ends_with(&want), "{out}");
    assert!(!out.contains("removed"), "{out}");
}

fn note_with_image_text(v: &mut Vault) -> (String, String) {
    let hash = "c".repeat(64);
    let body = format!("intro\n![Board](wm-img://{hash})\n");
    let id = create(v, "Plan", &body);
    let line = TextLine {
        text: "seen".into(),
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 0.1,
    };
    v.set_media_text(&id, &hash, &MediaText::Image { lines: vec![line] })
        .unwrap();
    (id, body)
}

#[test]
fn update_note_drops_appended_media_sections() {
    let (_d, mut v) = vault();
    let (id, body) = note_with_image_text(&mut v);
    let out = call(&mut v, "read_note", json!({ "id": id })).unwrap();
    let read = out.split_once("\n---\n").unwrap().1;
    assert_ne!(read, body);
    for sent in [read.to_string(), format!("{read}\n\n")] {
        call(&mut v, "update_note", json!({ "id": id, "body": sent })).unwrap();
        assert_eq!(v.note(&id).unwrap().1, body);
    }
    // An edit above the sections is kept; only the sections go.
    let edited = read.replace("intro", "changed");
    call(&mut v, "update_note", json!({ "id": id, "body": edited })).unwrap();
    assert_eq!(v.note(&id).unwrap().1, body.replace("intro", "changed"));
}

#[test]
fn update_note_keeps_text_that_only_looks_like_a_section() {
    let (_d, mut v) = vault();
    let (id, body) = note_with_image_text(&mut v);
    let mine = format!("{body}\n\n## Transcript: x\nmy own words");
    call(&mut v, "update_note", json!({ "id": id, "body": mine })).unwrap();
    assert_eq!(v.note(&id).unwrap().1, mine);
}

fn agent_note(v: &mut Vault) -> String {
    v.set_time_zone("Europe/Berlin").unwrap();
    let id = create(v, "Plan", "a\n");
    v.keep_agent_edits(&id).unwrap();
    id
}

#[test]
fn agent_sets_reminder_with_offset() {
    let (_d, mut v) = vault();
    let id = agent_note(&mut v);
    let args = json!({ "id": id, "at": "2026-12-26T18:00Z", "repeat": "weekly", "message": "go" });
    call(&mut v, "set_reminder", args).unwrap();
    let m = v.note(&id).unwrap().0;
    let r = m.reminder.unwrap();
    assert_eq!(
        (r.at.as_str(), r.zone.as_str()),
        ("2026-12-26T19:00", "Europe/Berlin")
    );
    assert_eq!(
        (r.repeat, r.message.as_deref()),
        (Repeat::Weekly, Some("go"))
    );
    assert!(m.agent);
    call(&mut v, "clear_reminder", json!({ "id": id })).unwrap();
    assert!(v.note(&id).unwrap().0.reminder.is_none());
}

#[test]
fn agent_time_without_zone_is_an_error() {
    let (_d, mut v) = vault();
    let id = agent_note(&mut v);
    let before = v.note(&id).unwrap().0;
    let bad = [
        (
            "set_reminder",
            json!({ "id": id, "at": "2026-12-26T18:00" }),
        ),
        (
            "set_reminder",
            json!({ "id": id, "at": "2026-12-26T18:00Z", "repeat": "hourly" }),
        ),
        ("set_due", json!({ "id": id })),
        ("set_due", json!({ "id": id, "date": 5 })),
        (
            "set_due",
            json!({ "id": id, "date": "2026-12-26", "remind": "yes" }),
        ),
    ];
    for (tool, args) in bad {
        assert!(call(&mut v, tool, args.clone()).is_err(), "{args}");
    }
    assert_eq!(v.note(&id).unwrap().0, before);
    v.trash_note(&id).unwrap();
    let at = json!({ "id": id, "at": "2026-12-26T18:00Z" });
    assert!(call(&mut v, "set_reminder", at).is_err());
    assert!(call(&mut v, "set_due", json!({ "id": id, "date": "2026-12-26" })).is_err());
}

#[test]
fn agent_set_due_keeps_due_made_reminder_moving() {
    let (_d, mut v) = vault();
    let id = agent_note(&mut v);
    let args = json!({ "id": id, "date": "2026-12-26", "remind": true });
    call(&mut v, "set_due", args).unwrap();
    call(&mut v, "set_due", json!({ "id": id, "date": "2026-12-28" })).unwrap();
    let m = v.note(&id).unwrap().0;
    assert_eq!(m.reminder.unwrap().at, "2026-12-28T09:00");
    assert!(m.agent);
    call(&mut v, "set_due", json!({ "id": id, "date": null })).unwrap();
    let m = v.note(&id).unwrap().0;
    assert_eq!((m.due, m.reminder), (None, None));
}

#[test]
fn read_note_shows_due_and_reminder() {
    let (_d, mut v) = vault();
    let id = agent_note(&mut v);
    let read = |v: &mut Vault| call(v, "read_note", json!({ "id": id })).unwrap();
    let out = read(&mut v);
    assert!(
        out.contains("\ndue: none\n") && !out.contains("remind:"),
        "{out}"
    );
    call(&mut v, "set_due", json!({ "id": id, "date": "2026-12-26" })).unwrap();
    let args = json!({ "id": id, "at": "2026-12-26T18:00 Europe/Berlin", "message": "say \"hi\"" });
    call(&mut v, "set_reminder", args).unwrap();
    let out = read(&mut v);
    let want = "\ndue: 2026-12-26\nremind: 2026-12-26T18:00 Europe/Berlin\nrepeat: none\nmessage: \"say \\\"hi\\\"\"\n";
    assert!(out.contains(want), "{out}");
}

#[test]
fn search_lines_show_due_and_reminder() {
    let (_d, mut v) = vault();
    let id = agent_note(&mut v);
    call(&mut v, "set_due", json!({ "id": id, "date": "2026-12-26" })).unwrap();
    let args = json!({ "id": id, "at": "2026-12-26T18:00 Europe/Berlin" });
    call(&mut v, "set_reminder", args).unwrap();
    let out = call(&mut v, "search_notes", json!({ "query": "due:any" })).unwrap();
    assert!(
        out.contains(" due:2026-12-26 remind:2026-12-26T18:00 Europe/Berlin\n"),
        "{out}"
    );
}

/// A Personal notebook "Home" holding one note, and that note's id.
fn personal(v: &mut Vault) -> (String, String) {
    let home = v.create_notebook("Home", None).unwrap();
    v.set_notebook_personal(&home, true).unwrap();
    let id = v.create_note(Some(&home)).unwrap().id;
    v.set_title(&id, "diary").unwrap();
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: 0,
            insert: "secret".into(),
        }],
    )
    .unwrap();
    (home, id)
}

/// Every tool that takes a note id refuses `id` as unknown and leaves the note alone.
fn assert_invisible(v: &mut Vault, id: &str) {
    let before = v.note_with_version(id).unwrap();
    for (tool, args) in [
        ("read_note", json!({ "id": id })),
        (
            "update_note",
            json!({ "id": id, "title": "x", "body": "x" }),
        ),
        ("set_status", json!({ "id": id, "status": "active" })),
        (
            "set_reminder",
            json!({ "id": id, "at": "2026-12-26T18:00Z" }),
        ),
        ("clear_reminder", json!({ "id": id })),
        ("set_due", json!({ "id": id, "date": "2026-12-26" })),
    ] {
        let e = call(v, tool, args).unwrap_err();
        assert!(
            matches!(&e, Error::NotFound(w) if *w == format!("note {id}")),
            "{tool}: {e}"
        );
    }
    let found = call(v, "search_notes", json!({ "query": "secret" })).unwrap();
    assert_eq!(found, "No notes match.");
    let after = v.note_with_version(id).unwrap();
    assert_eq!(after, before);
}

#[test]
fn personal_notes_are_invisible_to_agents() {
    let (_d, mut v) = vault();
    let (home, id) = personal(&mut v);
    assert_invisible(&mut v, &id);
    // Inherited by sub-notebooks.
    let sub = v.create_notebook("sub", Some(&home)).unwrap();
    let nested = v.create_note(Some(&sub)).unwrap().id;
    v.apply_edit(
        &nested,
        &[TextChange {
            from: 0,
            to: 0,
            insert: "secret".into(),
        }],
    )
    .unwrap();
    assert_invisible(&mut v, &nested);
    // Hidden hits don't use up the limit.
    let work = create(&mut v, "work", "secret");
    let found = call(
        &mut v,
        "search_notes",
        json!({ "query": "secret", "limit": 1 }),
    )
    .unwrap();
    assert!(found.contains(&work) && !found.contains("diary"), "{found}");
}

#[test]
fn a_note_in_an_unknown_notebook_is_hidden_from_agents() {
    let (d, mut v) = vault();
    let nb = v.create_notebook("Work", None).unwrap();
    let id = create(&mut v, "stray", "secret");
    v.update_meta(
        &id,
        &MetaPatch {
            notebook_id: Some(Some(nb)),
            ..Default::default()
        },
    )
    .unwrap();
    // As a sync can leave it: the note is here, its notebook isn't.
    drop(v);
    std::fs::remove_file(d.path().join("workspace.loro")).unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    assert_invisible(&mut v, &id);
    v.set_agents_see_personal(true).unwrap();
    assert!(call(&mut v, "read_note", json!({ "id": id })).is_ok());
}

#[test]
fn create_cannot_target_personal_notebook() {
    let (_d, mut v) = vault();
    let (home, diary) = personal(&mut v);
    let args = json!({ "title": "t", "notebook": "Home" });
    let out = call(&mut v, "create_note", args.clone()).unwrap();
    let id = out.trim_start_matches("Created note ");
    let nb = v.note(id).unwrap().0.notebook_id.unwrap();
    assert_ne!(nb, home);
    let books = v.notebooks();
    assert!(
        books
            .iter()
            .any(|b| b.id == nb && b.name == "Home" && !b.personal),
        "{books:?}"
    );
    // A second create reuses the work notebook; so does a move by update_note.
    call(&mut v, "create_note", args).unwrap();
    call(
        &mut v,
        "update_note",
        json!({ "id": id, "notebook": "home" }),
    )
    .unwrap();
    assert_eq!(v.notebooks().len(), 2);
    assert_eq!(v.note(id).unwrap().0.notebook_id, Some(nb));
    assert_eq!(v.note(&diary).unwrap().0.notebook_id, Some(home));
}

#[test]
fn list_notebooks_hides_personal() {
    let (_d, mut v) = vault();
    let (home, _) = personal(&mut v);
    v.create_notebook("sub", Some(&home)).unwrap();
    let none = call(&mut v, "list_notebooks", json!({})).unwrap();
    assert_eq!(none, "No notebooks.");
    v.create_notebook("Work", None).unwrap();
    let some = call(&mut v, "list_notebooks", json!({})).unwrap();
    assert_eq!(some, "Work");
}

#[test]
fn setting_on_shows_personal() {
    let (_d, mut v) = vault();
    let (home, id) = personal(&mut v);
    v.set_agents_see_personal(true).unwrap();
    let found = call(&mut v, "search_notes", json!({ "query": "secret" })).unwrap();
    assert!(found.contains(&id), "{found}");
    assert!(call(&mut v, "read_note", json!({ "id": id })).is_ok());
    call(
        &mut v,
        "set_status",
        json!({ "id": id, "status": "active" }),
    )
    .unwrap();
    let books = call(&mut v, "list_notebooks", json!({})).unwrap();
    assert_eq!(books, "Home");
    let out = call(
        &mut v,
        "create_note",
        json!({ "title": "t", "notebook": "Home" }),
    )
    .unwrap();
    let new = out.trim_start_matches("Created note ");
    assert_eq!(v.note(new).unwrap().0.notebook_id, Some(home));
}

/// The root notebooks named "Personal" that carry the flag.
fn personal_roots(v: &Vault) -> Vec<Notebook> {
    v.notebooks()
        .into_iter()
        .filter(|b| b.name == "Personal" && b.personal)
        .collect()
}

#[test]
fn a_personal_note_restored_without_its_notebook_lands_in_personal() {
    let (d, mut v) = vault();
    // A work notebook of the same name is not the Personal one.
    let work = v.create_notebook("Personal", None).unwrap();
    let (home, id) = personal(&mut v);
    // In the Trash before its notebook is deleted, not by it.
    let (other_home, earlier) = personal(&mut v);
    v.trash_note(&earlier).unwrap();
    v.delete_notebook(&home).unwrap();
    v.delete_notebook(&other_home).unwrap();
    assert_invisible(&mut v, &id);
    assert_invisible(&mut v, &earlier);

    let nb = v.restore_note(&id).unwrap().notebook_id.unwrap();
    assert_ne!(nb, work);
    assert_eq!(personal_roots(&v).len(), 1);
    assert_eq!(personal_roots(&v)[0].id, nb);
    // The second one reuses it.
    assert_eq!(v.restore_note(&earlier).unwrap().notebook_id, Some(nb));
    assert_eq!(personal_roots(&v).len(), 1);
    assert_invisible(&mut v, &id);
    assert_invisible(&mut v, &earlier);
    let out = tempfile::tempdir().unwrap();
    assert_eq!(v.export_markdown(out.path()).unwrap().written, 0);
    drop(v);
    let mut v = Vault::open(d.path()).unwrap();
    assert_invisible(&mut v, &id);
}

#[test]
fn a_note_trashed_while_work_is_marked_when_its_notebook_is_deleted_as_personal() {
    let (_d, mut v) = vault();
    let nb = v.create_notebook("Home", None).unwrap();
    let id = v.create_note(Some(&nb)).unwrap().id;
    v.trash_note(&id).unwrap();
    v.set_notebook_personal(&nb, true).unwrap();
    v.delete_notebook(&nb).unwrap();
    let restored = v.restore_note(&id).unwrap().notebook_id.unwrap();
    assert_eq!(personal_roots(&v)[0].id, restored);
}

#[test]
fn a_trashed_personal_note_stays_hidden_after_its_notebook_turns_work() {
    let (_d, mut v) = vault();
    let (home, id) = personal(&mut v);
    v.trash_note(&id).unwrap();
    v.set_notebook_personal(&home, false).unwrap();
    assert_invisible(&mut v, &id);
    // Restored into a notebook the user made work: visible again, and the mark is gone.
    assert_eq!(v.restore_note(&id).unwrap().notebook_id, Some(home));
    assert!(call(&mut v, "read_note", json!({ "id": id })).is_ok());
}

#[test]
fn list_tags_hides_tags_used_only_on_personal_notes() {
    let (_d, mut v) = vault();
    let (_, diary) = personal(&mut v);
    let work = create(&mut v, "work", "");
    let tag = |v: &mut Vault, id: &str, tags: &[&str]| {
        v.update_meta(
            id,
            &MetaPatch {
                tags: Some(tags.iter().map(|t| t.to_string()).collect()),
                ..Default::default()
            },
        )
        .unwrap();
    };
    tag(&mut v, &diary, &["therapy", "shared"]);
    tag(&mut v, &work, &["shared", "ops"]);
    let listed = |v: &mut Vault| {
        let out = call(v, "list_tags", json!({})).unwrap();
        let mut t: Vec<_> = out.split_whitespace().map(String::from).collect();
        t.sort();
        t
    };
    assert_eq!(listed(&mut v), ["#ops", "#shared"]);
    v.trash_note(&diary).unwrap();
    assert_eq!(listed(&mut v), ["#ops", "#shared"]);
    v.set_agents_see_personal(true).unwrap();
    assert_eq!(listed(&mut v), ["#ops", "#shared", "#therapy"]);
}

#[test]
fn list_tags_hides_tags_of_a_note_in_an_unknown_notebook() {
    let (d, mut v) = vault();
    let nb = v.create_notebook("Work", None).unwrap();
    let id = v.create_note(Some(&nb)).unwrap().id;
    v.update_meta(
        &id,
        &MetaPatch {
            tags: Some(vec!["stray".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    drop(v);
    // The workspace is lost, then learns the tag again without the notebook.
    std::fs::remove_file(d.path().join("workspace.loro")).unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let other = v.create_note(None).unwrap().id;
    for tags in [vec!["stray".to_string()], vec![]] {
        v.update_meta(
            &other,
            &MetaPatch {
                tags: Some(tags),
                ..Default::default()
            },
        )
        .unwrap();
    }
    assert_eq!(call(&mut v, "list_tags", json!({})).unwrap(), "");
}

#[test]
fn locked_hidden_even_with_personal_on() {
    let (_d, mut v) = vault();
    v.set_up_lock("open sesame", None, None).unwrap();
    v.set_agents_see_personal(true).unwrap();
    let id = create(&mut v, "diary", "secret");
    let hush = MetaPatch {
        tags: Some(vec!["hush".into()]),
        ..Default::default()
    };
    v.update_meta(&id, &hush).unwrap();
    v.lock_note(&id).unwrap();
    assert_invisible(&mut v, &id);
    let found = call(&mut v, "search_notes", json!({ "query": "diary" })).unwrap();
    assert_eq!(found, "No notes match.");
    assert!(
        !call(&mut v, "list_tags", json!({}))
            .unwrap()
            .contains("hush")
    );
    // Without the key: still unknown, and its metadata stays as it was.
    v.lock_now().unwrap();
    for (tool, args) in [
        ("read_note", json!({ "id": id })),
        ("update_note", json!({ "id": id, "title": "x" })),
        ("set_status", json!({ "id": id, "status": "active" })),
    ] {
        let e = call(&mut v, tool, args).unwrap_err();
        assert!(matches!(e, Error::NotFound(_)), "{tool}: {e}");
    }
    let listed = v.list_notes(&NoteFilter::default()).unwrap();
    assert_eq!(listed[0].meta.title, "diary");
    assert_eq!(listed[0].meta.status, None);
}

/// Backlinks and history are the user's: agents get neither (shared rules).
#[test]
fn agents_get_no_history_links_or_computer_names() {
    let tools = tools::definitions();
    let names: Vec<_> = (tools.as_array().unwrap().iter())
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 11);
    for word in ["history", "version", "link"] {
        assert!(!names.iter().any(|n| n.contains(word)), "{names:?}");
    }
    let (_d, mut v) = vault();
    v.set_device_name("Studio Mac");
    let id = create(&mut v, "Plan", "alpha");
    create(&mut v, "Weekly review", "see [[Plan]]");
    v.set_now_for_tests(Some(now_ms() + 600_000));
    let typed = TextChange {
        from: 0,
        to: 0,
        insert: "beta ".into(),
    };
    v.apply_edit(&id, &[typed]).unwrap();
    assert_eq!(v.history(&id, None).unwrap().len(), 2);
    for (tool, args) in [
        ("read_note", json!({ "id": id })),
        ("search_notes", json!({ "query": "alpha" })),
    ] {
        let out = call(&mut v, tool, args).unwrap();
        assert!(out.contains("Plan"), "{tool}: {out}");
        assert!(!out.contains("Studio Mac"), "{tool}: {out}");
        assert!(!out.contains("Weekly review"), "{tool}: {out}");
    }
}

/// A template the user made, in Inbox or `notebook`.
fn template(v: &mut Vault, title: &str, body: &str, notebook: Option<&str>) -> String {
    let id = v.create_note(notebook).unwrap().id;
    v.set_title(&id, title).unwrap();
    let text = TextChange {
        from: 0,
        to: 0,
        insert: body.into(),
    };
    v.apply_edit(&id, &[text]).unwrap();
    v.set_template(&id, true).unwrap();
    id
}

fn tagged(v: &mut Vault, id: &str, tags: &[&str], status: Option<Status>) {
    let patch = MetaPatch {
        tags: Some(tags.iter().map(|t| t.to_string()).collect()),
        status: Some(status),
        ..Default::default()
    };
    v.update_meta(id, &patch).unwrap();
}

/// The id of the note `create_note` made.
fn made(v: &mut Vault, args: serde_json::Value) -> String {
    let out = call(v, "create_note", args).unwrap();
    out.strip_prefix("Created note ").unwrap().to_string()
}

#[test]
fn an_agent_makes_a_note_from_a_template() {
    let (_d, mut v) = vault();
    v.set_time_zone("Asia/Tokyo").unwrap();
    // 2026-12-25 23:30 UTC, the next morning in Tokyo.
    v.set_now_for_tests(Some(1_798_241_400_000));
    let text = "# {{title}}\n{{date}} {{time}}\n{{cursor}}";
    let t = template(&mut v, "Bug report", text, None);
    tagged(&mut v, &t, &["bug"], Some(Status::Active));
    let args = json!({ "template": " bug REPORT ", "title": "Crash", "body": "It {{date}}.",
        "tags": ["Ops", "bug"], "status": "on_hold" });
    let out = tools::call_as(&mut v, "Claude Code", "create_note", &args).unwrap();
    let id = out.strip_prefix("Created note ").unwrap().to_string();

    let (m, body) = v.note(&id).unwrap();
    assert_eq!(body, "# Crash\n2026-12-26 08:30\nIt {{date}}.");
    assert_eq!(m.title, "Crash");
    assert_eq!(m.tags, ["bug", "ops"]);
    assert_eq!(m.status, Some(Status::OnHold));
    assert!(m.agent && !m.template);
    let versions = v.history(&id, None).unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].agent.as_deref(), Some("Claude Code"));
    assert_eq!(v.agent_edits(&id).unwrap().len(), 1);
    assert!(v.undo_agent_edit(&id).unwrap().trashed);
    // The template is as it was.
    assert_eq!(v.note(&t).unwrap().1, text);
}

#[test]
fn a_body_starts_on_its_own_line() {
    let (_d, mut v) = vault();
    template(&mut v, "Log", "- one\n", None);
    let id = made(
        &mut v,
        json!({ "template": "log", "title": "a", "body": "- two" }),
    );
    assert_eq!(v.note(&id).unwrap().1, "- one\n- two");
    let id = made(
        &mut v,
        json!({ "template": "log", "title": "b", "body": "" }),
    );
    assert_eq!(v.note(&id).unwrap().1, "- one\n");
}

#[test]
fn an_agent_keeps_the_templates_status_unless_told() {
    let (_d, mut v) = vault();
    let t = template(&mut v, "Task", "do", None);
    tagged(&mut v, &t, &[], Some(Status::Active));
    let kept = made(&mut v, json!({ "template": "Task", "title": "a" }));
    assert_eq!(v.note(&kept).unwrap().0.status, Some(Status::Active));
    let args = json!({ "template": "Task", "title": "b", "status": "none" });
    let cleared = made(&mut v, args);
    assert_eq!(v.note(&cleared).unwrap().0.status, None);
}

#[test]
fn of_two_templates_with_one_title_the_one_edited_last_is_used() {
    let (_d, mut v) = vault();
    let first = template(&mut v, "Weekly", "first", None);
    template(&mut v, "weekly", "second", None);
    v.set_now_for_tests(Some(now_ms() + 60_000));
    v.set_title(&first, "Weekly").unwrap();
    let id = made(&mut v, json!({ "template": "WEEKLY", "title": "a" }));
    assert_eq!(v.note(&id).unwrap().1, "first");
}

#[test]
fn templates_are_listed_by_title_one_line_each() {
    let (_d, mut v) = vault();
    assert_eq!(
        call(&mut v, "list_templates", json!({})).unwrap(),
        "No templates."
    );
    let z = template(&mut v, "zeta", "", None);
    let untitled = template(&mut v, "", "blank", None);
    let a = template(&mut v, "Alpha\nbeta", "", None);
    create(&mut v, "Not one", "");
    let gone = template(&mut v, "Gone", "", None);
    v.trash_note(&gone).unwrap();
    assert_eq!(
        call(&mut v, "list_templates", json!({})).unwrap(),
        format!("- Alpha beta (id: {a})\n- Untitled (id: {untitled})\n- zeta (id: {z})")
    );
    // What is listed can be asked for.
    let id = made(&mut v, json!({ "template": "untitled", "title": "u" }));
    assert_eq!(v.note(&id).unwrap().1, "blank");
    made(&mut v, json!({ "template": "alpha beta", "title": "a" }));
}

#[test]
fn an_unknown_template_lists_the_others() {
    let (_d, mut v) = vault();
    let args = json!({ "template": " Nope ", "title": "t", "notebook": "A/B" });
    let e = call(&mut v, "create_note", args.clone()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "invalid: No template called “Nope”. There are no templates."
    );
    template(&mut v, "B", "", None);
    template(&mut v, "a\r\nc", "", None);
    let e = call(&mut v, "create_note", args).unwrap_err();
    assert_eq!(
        e.to_string(),
        "invalid: No template called “Nope”. Templates: a  c, B"
    );
    assert!(v.list_notes(&NoteFilter::default()).unwrap().len() == 2);
    assert!(v.notebooks().is_empty());
}

#[test]
fn personal_templates_are_hidden_from_agents() {
    let (_d, mut v) = vault();
    let home = v.create_notebook("Home", None).unwrap();
    v.set_notebook_personal(&home, true).unwrap();
    let t = template(&mut v, "Diary", "secret", Some(&home));
    let books = v.notebooks();

    assert_invisible(&mut v, &t);
    assert_eq!(
        call(&mut v, "list_templates", json!({})).unwrap(),
        "No templates."
    );
    let found = call(&mut v, "search_notes", json!({ "query": "template:yes" })).unwrap();
    assert_eq!(found, "No notes match.");
    let ask = |v: &mut Vault, name: &str| {
        let args = json!({ "template": name, "title": "t", "notebook": "A" });
        call(v, "create_note", args).unwrap_err().to_string()
    };
    assert_eq!(
        ask(&mut v, "Diary"),
        "invalid: No template called “Diary”. There are no templates."
    );
    template(&mut v, "Work", "", None);
    assert_eq!(
        ask(&mut v, "Diary"),
        ask(&mut v, "Nope").replace("Nope", "Diary")
    );
    assert_eq!(v.notebooks(), books);

    v.set_agents_see_personal(true).unwrap();
    let listed = call(&mut v, "list_templates", json!({})).unwrap();
    assert!(listed.contains(&format!("- Diary (id: {t})")), "{listed}");
    let id = made(&mut v, json!({ "template": "Diary", "title": "today" }));
    assert_eq!(v.note(&id).unwrap().0.notebook_id, Some(home));
}

#[test]
fn searching_skips_templates_unless_asked() {
    let (_d, mut v) = vault();
    let t = template(&mut v, "Bug", "steps", None);
    let n = create(&mut v, "Real bug", "steps");
    let plain = call(&mut v, "search_notes", json!({ "query": "steps" })).unwrap();
    assert!(plain.contains(&n) && !plain.contains(&t), "{plain}");
    let asked = call(
        &mut v,
        "search_notes",
        json!({ "query": "template:yes steps" }),
    )
    .unwrap();
    assert!(asked.contains(&t) && !asked.contains(&n), "{asked}");
    let tools = tools::definitions();
    for name in ["search_notes", "create_note", "list_templates"] {
        let tool = tools.as_array().unwrap().iter().find(|t| t["name"] == name);
        let text = tool.unwrap()["description"].as_str().unwrap();
        assert!(text.to_lowercase().contains("template"), "{name}: {text}");
    }
}

#[test]
fn reading_a_template_says_so() {
    let (_d, mut v) = vault();
    let t = template(&mut v, "Bug", "steps", None);
    let n = create(&mut v, "Note", "");
    let out = call(&mut v, "read_note", json!({ "id": t })).unwrap();
    assert!(out.contains("\ntemplate: yes\n"), "{out}");
    let out = call(&mut v, "read_note", json!({ "id": n })).unwrap();
    assert!(!out.contains("template:"), "{out}");
}

#[test]
fn an_agent_cannot_give_a_template_a_reminder_or_due_date() {
    let (_d, mut v) = vault();
    let t = template(&mut v, "Bug", "", None);
    for (tool, args) in [
        (
            "set_reminder",
            json!({ "id": t, "at": "2027-12-26T18:00Z" }),
        ),
        ("set_due", json!({ "id": t, "date": "2027-12-26" })),
    ] {
        let e = call(&mut v, tool, args).unwrap_err();
        assert_eq!(
            e.to_string(),
            "invalid: A template can't have a reminder or a due date"
        );
    }
    assert!(v.agent_edits(&t).unwrap().is_empty());
}

#[test]
fn a_template_is_found_however_its_accents_are_typed() {
    let (_d, mut v) = vault();
    let (composed, apart) = ("H\u{1ecd}p", "Ho\u{323}p");
    for (title, asked) in [(apart, composed), (composed, apart)] {
        let t = template(&mut v, title, title, None);
        let id = made(&mut v, json!({ "template": asked, "title": "a" }));
        assert_eq!(v.note(&id).unwrap().1, title);
        v.trash_note(&t).unwrap();
    }
}

#[test]
fn empty_template_arguments_count_as_not_given() {
    let (_d, mut v) = vault();
    let t = template(&mut v, "Task", "do", None);
    tagged(&mut v, &t, &[], Some(Status::Active));
    let args = json!({ "template": "Task", "title": "a", "status": "" });
    let id = made(&mut v, args);
    assert_eq!(v.note(&id).unwrap().0.status, Some(Status::Active));
    for blank in ["", "  "] {
        let args = json!({ "template": blank, "title": "b", "body": "mine", "status": "" });
        let id = made(&mut v, args);
        let (m, body) = v.note(&id).unwrap();
        assert_eq!((body.as_str(), m.status), ("mine", None));
    }
}

#[test]
fn a_note_from_a_template_with_an_image_and_dates_is_one_undoable_version() {
    let (_d, mut v) = vault();
    let hash = "c".repeat(64);
    let body = format!("![Board](wm-img://{hash})\n");
    let t = create(&mut v, "Board", &body);
    let line = TextLine {
        text: "seen".into(),
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 0.1,
    };
    v.set_media_text(&t, &hash, &MediaText::Image { lines: vec![line] })
        .unwrap();
    v.set_reminder(&t, "2027-12-26T18:00", "UTC", Repeat::None, None)
        .unwrap();
    v.set_due(&t, Some("2027-12-26"), None).unwrap();
    v.set_template(&t, true).unwrap();

    let id = made(&mut v, json!({ "template": "Board", "title": "a" }));
    let (m, text) = v.note(&id).unwrap();
    assert_eq!(text, body);
    assert_eq!((m.reminder, m.due), (None, None));
    assert!(v.media_text(&id, &hash).unwrap().is_some());
    assert_eq!(v.history(&id, None).unwrap().len(), 1);
    assert!(v.undo_agent_edit(&id).unwrap().trashed);
}

#[test]
fn list_tags_hides_the_tags_of_a_personal_template() {
    let (_d, mut v) = vault();
    let home = v.create_notebook("Home", None).unwrap();
    v.set_notebook_personal(&home, true).unwrap();
    let t = template(&mut v, "Diary", "", Some(&home));
    tagged(&mut v, &t, &["therapy"], None);
    assert_eq!(call(&mut v, "list_tags", json!({})).unwrap(), "");
    v.set_agents_see_personal(true).unwrap();
    assert_eq!(call(&mut v, "list_tags", json!({})).unwrap(), "#therapy");
}

#[test]
fn an_agents_rename_says_how_many_notes_still_link() {
    let (_d, mut v) = vault();
    let id = create(&mut v, "Plan", "");
    let one = create(&mut v, "a", "[[Plan]] and [[plan]]");
    let two = create(&mut v, "b", "see [[Plan]]");
    let plain = format!("Updated note {id}");
    let update = |v: &mut Vault, args: serde_json::Value| {
        let mut all = json!({ "id": id });
        all.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        call(v, "update_note", all).unwrap()
    };
    // The links still work.
    assert_eq!(update(&mut v, json!({ "append": "x" })), plain);
    assert_eq!(update(&mut v, json!({ "title": "PLAN" })), plain);
    for (on, title) in [(OnRename::Ask, "Roadmap"), (OnRename::Always, "a [b]")] {
        v.set_on_rename(on).unwrap();
        assert_eq!(
            update(&mut v, json!({ "title": title })),
            format!("{plain}\n2 notes still link to the old title")
        );
        assert_eq!(v.note(&one).unwrap().1, "[[Plan]] and [[plan]]");
        assert_eq!(v.note(&two).unwrap().1, "see [[Plan]]");
        update(&mut v, json!({ "title": "Plan" }));
    }
    v.trash_note(&two).unwrap();
    assert_eq!(
        update(&mut v, json!({ "title": "Roadmap" })),
        format!("{plain}\n1 note still links to the old title")
    );
    assert_eq!(update(&mut v, json!({ "title": "Roads" })), plain);
}

#[test]
fn an_agents_rename_gives_no_hidden_note_away() {
    let (_d, mut v) = vault();
    v.set_up_lock("open sesame", None, None).unwrap();
    let id = create(&mut v, "Plan", "");
    let (home, diary) = personal(&mut v);
    let link = |at| TextChange {
        from: at,
        to: at,
        insert: "[[Plan]]".into(),
    };
    v.apply_edit(&diary, &[link(0)]).unwrap();
    let locked = create(&mut v, "a", "[[Plan]]");
    v.lock_note(&locked).unwrap();
    let plain = format!("Updated note {id}");
    let one = format!("{plain}\n1 note still links to the old title");
    let rename = |v: &mut Vault| {
        let done = call(v, "update_note", json!({ "id": id, "title": "Roadmap" })).unwrap();
        v.set_title(&id, "Plan").unwrap();
        done
    };
    assert_eq!(rename(&mut v), plain);
    create(&mut v, "b", "[[Plan]]");
    assert_eq!(rename(&mut v), one);
    // The links lead to a note the agent doesn't know of.
    let other = v.create_note(Some(&home)).unwrap().id;
    v.set_title(&other, "Plan").unwrap();
    assert_eq!(rename(&mut v), one);
    v.set_agents_see_personal(true).unwrap();
    assert_eq!(rename(&mut v), plain);
    v.set_title(&other, "Other").unwrap();
    assert_eq!(
        rename(&mut v),
        format!("{plain}\n2 notes still link to the old title")
    );
}
