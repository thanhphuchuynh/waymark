use serde_json::json;
use waymark_core::*;

fn vault() -> (tempfile::TempDir, Vault) {
    let d = tempfile::tempdir().unwrap();
    let v = Vault::open(d.path()).unwrap();
    (d, v)
}

/// A note the user wrote, then an agent rewrote line 2 ("b" → "B").
fn agent_rewrote_line_two(v: &mut Vault) -> String {
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: 0,
            insert: "a\nb\nc\nd\n".into(),
        }],
    )
    .unwrap();
    tools::call_as(
        v,
        "Claude Code",
        "update_note",
        &json!({ "id": id, "body": "a\nB\nc\nd\n" }),
    )
    .unwrap();
    id
}

fn line(kind: DiffKind, text: &str) -> DiffLine {
    DiffLine {
        kind,
        text: text.into(),
    }
}

#[test]
fn show_changes_lists_removed_and_added_lines() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    assert_eq!(
        v.agent_changes(&id).unwrap(),
        vec![
            line(DiffKind::Same, "a"),
            line(DiffKind::Removed, "b"),
            line(DiffKind::Added, "B"),
            line(DiffKind::Same, "c")
        ]
    );
}

#[test]
fn undo_with_no_later_edits_restores_the_text() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    assert_eq!(v.can_undo_agent_edit(&id).unwrap(), UndoCheck::Ready);
    let meta = v.undo_agent_edit(&id).unwrap();
    assert!(!meta.agent);
    assert_eq!(v.note(&id).unwrap().1, "a\nb\nc\nd\n");
    assert!(v.agent_edits(&id).unwrap().is_empty());
}

#[test]
fn undo_keeps_the_users_later_edits_elsewhere() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    v.apply_edit(
        &id,
        &[TextChange {
            from: 6,
            to: 7,
            insert: "D".into(),
        }],
    )
    .unwrap();
    assert_eq!(v.note(&id).unwrap().1, "a\nB\nc\nD\n");
    assert_eq!(v.can_undo_agent_edit(&id).unwrap(), UndoCheck::Ready);
    v.undo_agent_edit(&id).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "a\nb\nc\nD\n");
}

#[test]
fn undo_is_refused_when_the_user_edited_the_agents_lines() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    v.apply_edit(
        &id,
        &[TextChange {
            from: 2,
            to: 3,
            insert: "Bee".into(),
        }],
    )
    .unwrap();
    assert_eq!(
        v.can_undo_agent_edit(&id).unwrap(),
        UndoCheck::UserEditedSince
    );
    match v.undo_agent_edit(&id) {
        Err(Error::Invalid(m)) => {
            assert_eq!(m, "You've edited these lines since; undo them by hand.")
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(v.note(&id).unwrap().1, "a\nBee\nc\nd\n");
    assert!(
        v.note(&id).unwrap().0.agent,
        "a refused undo leaves the mark"
    );
}

#[test]
fn undo_without_records_is_nothing_to_undo() {
    let (_d, mut v) = vault();
    let id = v.create_note(None).unwrap().id;
    assert_eq!(
        v.can_undo_agent_edit(&id).unwrap(),
        UndoCheck::NothingToUndo
    );
    assert!(v.agent_changes(&id).unwrap().is_empty());
}

#[test]
fn undo_survives_reopening_the_vault() {
    let d = tempfile::tempdir().unwrap();
    let id = {
        let mut v = Vault::open(d.path()).unwrap();
        let id = agent_rewrote_line_two(&mut v);
        v.flush().unwrap();
        id
    };
    let mut v = Vault::open(d.path()).unwrap();
    v.undo_agent_edit(&id).unwrap();
    assert_eq!(v.note(&id).unwrap().1, "a\nb\nc\nd\n");
}

#[test]
fn undoing_a_note_the_agent_created_moves_it_to_trash() {
    let (_d, mut v) = vault();
    let out = tools::call_as(
        &mut v,
        "Claude Code",
        "create_note",
        &json!({ "title": "x", "body": "hi" }),
    )
    .unwrap();
    let id = out.trim_start_matches("Created note ").to_string();
    assert!(v.undo_agent_edit(&id).unwrap().trashed);
}

fn body(v: &mut Vault, id: &str) -> String {
    v.note(id).unwrap().1
}

#[test]
fn undo_keeps_the_users_typing_between_two_agent_edits() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v); // a B c d
    let end = body(&mut v, &id).encode_utf16().count();
    v.apply_edit(
        &id,
        &[TextChange {
            from: end,
            to: end,
            insert: "USER\n".into(),
        }],
    )
    .unwrap();
    tools::call_as(
        &mut v,
        "Claude Code",
        "update_note",
        &json!({ "id": id, "body": "a\nB\nC\nd\nUSER\n" }),
    )
    .unwrap();
    assert_eq!(v.can_undo_agent_edit(&id).unwrap(), UndoCheck::Ready);
    v.undo_agent_edit(&id).unwrap();
    assert_eq!(body(&mut v, &id), "a\nb\nc\nd\nUSER\n");
}

#[test]
fn show_changes_does_not_credit_the_users_lines_to_the_agent() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    let end = body(&mut v, &id).encode_utf16().count();
    v.apply_edit(
        &id,
        &[TextChange {
            from: end,
            to: end,
            insert: "USER\n".into(),
        }],
    )
    .unwrap();
    tools::call_as(
        &mut v,
        "Claude Code",
        "update_note",
        &json!({ "id": id, "body": "a\nB\nC\nd\nUSER\n" }),
    )
    .unwrap();
    let changes = v.agent_changes(&id).unwrap();
    assert!(
        changes
            .iter()
            .all(|l| l.text != "USER" || l.kind == DiffKind::Same),
        "{changes:?}"
    );
    assert!(changes.contains(&line(DiffKind::Added, "C")));
}

#[test]
fn an_agent_editing_its_own_line_twice_can_still_be_undone() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v); // b -> B
    tools::call_as(
        &mut v,
        "Claude Code",
        "update_note",
        &json!({ "id": id, "body": "a\nBee\nc\nd\n" }),
    )
    .unwrap();
    assert_eq!(v.can_undo_agent_edit(&id).unwrap(), UndoCheck::Ready);
    v.undo_agent_edit(&id).unwrap();
    assert_eq!(body(&mut v, &id), "a\nb\nc\nd\n");
}

#[test]
fn undoing_an_agent_created_note_keeps_what_the_user_added() {
    let (_d, mut v) = vault();
    let out = tools::call_as(
        &mut v,
        "Claude Code",
        "create_note",
        &json!({ "title": "x", "body": "hi\n" }),
    )
    .unwrap();
    let id = out.trim_start_matches("Created note ").to_string();
    v.apply_edit(
        &id,
        &[TextChange {
            from: 3,
            to: 3,
            insert: "mine\n".into(),
        }],
    )
    .unwrap();
    let meta = v.undo_agent_edit(&id).unwrap();
    assert!(!meta.trashed, "the user's text is in it");
    assert_eq!(body(&mut v, &id), "mine\n");
}

#[test]
fn agent_lines_point_at_the_current_text() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v); // body "a\nB\nc\nd\n"
    assert_eq!(v.agent_lines(&id).unwrap(), vec![1]);
    // The user adds a line above: the agent's line moves down with it.
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: 0,
            insert: "top\n".into(),
        }],
    )
    .unwrap();
    assert_eq!(v.agent_lines(&id).unwrap(), vec![2]);
}

#[test]
fn a_rewritten_agent_line_loses_its_mark() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    // "B" is at UTF-16 offset 2; the user retypes it.
    v.apply_edit(
        &id,
        &[TextChange {
            from: 2,
            to: 3,
            insert: "mine".into(),
        }],
    )
    .unwrap();
    assert!(v.agent_lines(&id).unwrap().is_empty());
}

#[test]
fn kept_edits_have_no_agent_lines() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v);
    v.keep_agent_edits(&id).unwrap();
    assert!(v.agent_lines(&id).unwrap().is_empty());
}

#[test]
fn a_user_line_between_two_agent_edits_is_not_tinted() {
    let (_d, mut v) = vault();
    let id = agent_rewrote_line_two(&mut v); // "a\nB\nc\nd\n"
    v.apply_edit(
        &id,
        &[TextChange {
            from: 8,
            to: 8,
            insert: "mine\n".into(),
        }],
    )
    .unwrap();
    tools::call_as(
        &mut v,
        "Claude Code",
        "update_note",
        &json!({ "id": id, "body": "a\nB\nc\nd\nmine\nagent2\n" }),
    )
    .unwrap();
    assert_eq!(v.agent_lines(&id).unwrap(), vec![1, 5]);
}

fn agent(v: &mut Vault, tool: &str, args: serde_json::Value) {
    tools::call_as(v, "Claude Code", tool, &args).unwrap();
}

fn reviewed_note(v: &mut Vault) -> String {
    v.set_time_zone("Europe/Berlin").unwrap();
    v.create_note(None).unwrap().id
}

fn remind(v: &mut Vault, id: &str, at: &str) {
    v.set_reminder(id, at, "Europe/Berlin", Repeat::None, None)
        .unwrap();
}

#[test]
fn undo_puts_previous_reminder_back() {
    let (_d, mut v) = vault();
    let id = reviewed_note(&mut v);
    remind(&mut v, &id, "2026-12-26T18:00");
    v.set_due(&id, Some("2026-12-26"), None).unwrap();
    let before = v.note(&id).unwrap().0;
    agent(
        &mut v,
        "set_reminder",
        json!({ "id": id, "at": "2027-01-01T10:00Z" }),
    );
    agent(&mut v, "set_due", json!({ "id": id, "date": null }));
    let m = v.undo_agent_edit(&id).unwrap();
    assert_eq!((m.reminder, m.due), (before.reminder, before.due));
    assert!(!m.agent);
}

#[test]
fn undo_leaves_reminder_the_user_changed_since() {
    let (_d, mut v) = vault();
    let id = reviewed_note(&mut v);
    agent(
        &mut v,
        "set_reminder",
        json!({ "id": id, "at": "2027-01-01T10:00Z" }),
    );
    remind(&mut v, &id, "2027-02-02T08:00");
    let m = v.undo_agent_edit(&id).unwrap();
    assert_eq!(m.reminder.unwrap().at, "2027-02-02T08:00");

    // Set by the user between two agent edits that never touched it.
    let id = reviewed_note(&mut v);
    agent(&mut v, "update_note", json!({ "id": id, "append": "one" }));
    remind(&mut v, &id, "2027-02-02T08:00");
    v.set_due(&id, Some("2027-02-02"), None).unwrap();
    agent(&mut v, "update_note", json!({ "id": id, "append": "two" }));
    assert!(v.agent_meta_changes(&id).unwrap().is_empty());
    let m = v.undo_agent_edit(&id).unwrap();
    assert!(m.reminder.is_some() && m.due.is_some());

    // Undo never puts a reminder on a note in Trash.
    let id = reviewed_note(&mut v);
    remind(&mut v, &id, "2027-02-02T08:00");
    agent(&mut v, "clear_reminder", json!({ "id": id }));
    v.trash_note(&id).unwrap();
    assert!(v.undo_agent_edit(&id).unwrap().reminder.is_none());
}

#[test]
fn meta_changes_list_set_and_removed() {
    let (_d, mut v) = vault();
    let id = reviewed_note(&mut v);
    agent(
        &mut v,
        "set_reminder",
        json!({ "id": id, "at": "2027-01-01T10:00Z" }),
    );
    agent(&mut v, "set_due", json!({ "id": id, "date": "2027-01-01" }));
    let r = v.note(&id).unwrap().0.reminder.unwrap();
    assert_eq!(
        v.agent_meta_changes(&id).unwrap(),
        vec![
            AgentMetaChange::ReminderSet(r),
            AgentMetaChange::DueSet("2027-01-01".into())
        ]
    );
    v.keep_agent_edits(&id).unwrap();
    agent(&mut v, "clear_reminder", json!({ "id": id }));
    agent(&mut v, "set_due", json!({ "id": id, "date": null }));
    assert_eq!(
        v.agent_meta_changes(&id).unwrap(),
        vec![
            AgentMetaChange::ReminderRemoved,
            AgentMetaChange::DueRemoved
        ]
    );
    // A note an agent created has nothing to list.
    let out = tools::call(&mut v, "create_note", &json!({ "title": "t" })).unwrap();
    let id = out.trim_start_matches("Created note ");
    agent(&mut v, "set_due", json!({ "id": id, "date": "2027-01-01" }));
    assert!(v.agent_meta_changes(id).unwrap().is_empty());
}

#[test]
fn undo_keeps_user_edit_between_agent_edits() {
    let (_d, mut v) = vault();
    let id = reviewed_note(&mut v);
    let set = |v: &mut Vault, day: &str| {
        agent(
            v,
            "set_reminder",
            json!({ "id": id, "at": format!("{day}T10:00 Europe/Berlin") }),
        );
        agent(v, "set_due", json!({ "id": id, "date": day }));
    };
    set(&mut v, "2027-01-01");
    remind(&mut v, &id, "2027-02-02T08:00");
    v.set_due(&id, Some("2027-02-02"), None).unwrap();
    let mine = v.note(&id).unwrap().0;
    set(&mut v, "2027-03-03");
    let now = v.note(&id).unwrap().0;
    assert_eq!(
        v.agent_meta_changes(&id).unwrap(),
        vec![
            AgentMetaChange::ReminderSet(now.reminder.unwrap()),
            AgentMetaChange::DueSet("2027-03-03".into())
        ]
    );
    let m = v.undo_agent_edit(&id).unwrap();
    assert_eq!((m.reminder, m.due), (mine.reminder, mine.due));
}

#[test]
fn review_hides_field_user_replaced() {
    let (_d, mut v) = vault();
    let id = reviewed_note(&mut v);
    agent(&mut v, "set_due", json!({ "id": id, "date": "2027-01-01" }));
    agent(&mut v, "set_due", json!({ "id": id, "date": "2027-03-03" }));
    agent(
        &mut v,
        "set_reminder",
        json!({ "id": id, "at": "2027-01-01T10:00Z" }),
    );
    // The user goes back to the agent's older date: still their choice, not the agent's.
    v.set_due(&id, Some("2027-01-01"), None).unwrap();
    v.clear_reminder(&id).unwrap();
    assert!(v.agent_meta_changes(&id).unwrap().is_empty());
    let m = v.undo_agent_edit(&id).unwrap();
    assert_eq!((m.due.as_deref(), m.reminder), (Some("2027-01-01"), None));
}

#[test]
fn undo_on_a_template_keeps_the_users_reminder_and_due_date() {
    let (_d, mut v) = vault();
    let id = reviewed_note(&mut v);
    remind(&mut v, &id, "2027-01-04T18:00");
    v.set_due(&id, Some("2027-01-04"), None).unwrap();
    agent(&mut v, "clear_reminder", json!({ "id": id }));
    agent(&mut v, "set_due", json!({ "id": id, "date": null }));
    remind(&mut v, &id, "2027-03-03T18:00");
    v.set_due(&id, Some("2027-03-03"), None).unwrap();
    let mine = v.note(&id).unwrap().0;

    v.set_template(&id, true).unwrap();
    assert_eq!(v.agent_meta_changes(&id).unwrap(), vec![]);
    v.undo_agent_edit(&id).unwrap();
    let m = v.set_template(&id, false).unwrap();
    assert_eq!((m.reminder, m.due), (mine.reminder, mine.due));
}
