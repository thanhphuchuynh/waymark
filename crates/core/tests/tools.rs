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
    assert_eq!(tools::definitions().as_array().unwrap().len(), 7);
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
