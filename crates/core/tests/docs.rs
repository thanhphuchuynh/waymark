use waymark_core::*;

#[test]
fn edits_apply_in_utf16_offsets() {
    let mut n = NoteDoc::new("n1", None, 0);
    n.apply_changes(
        &[TextChange {
            from: 0,
            to: 0,
            insert: "a😀b".into(),
        }],
        1,
    )
    .unwrap();
    // "😀" is 2 UTF-16 units: replace "b" (offset 3..4)
    n.apply_changes(
        &[TextChange {
            from: 3,
            to: 4,
            insert: "c".into(),
        }],
        2,
    )
    .unwrap();
    assert_eq!(n.body(), "a😀c");
    assert_eq!(n.meta().updated_at, 2);
}

#[test]
fn batch_uses_pre_batch_offsets() {
    let mut n = NoteDoc::new("n1", None, 0);
    n.apply_changes(
        &[TextChange {
            from: 0,
            to: 0,
            insert: "hello world".into(),
        }],
        1,
    )
    .unwrap();
    n.apply_changes(
        &[
            TextChange {
                from: 0,
                to: 5,
                insert: "HELLO".into(),
            },
            TextChange {
                from: 6,
                to: 11,
                insert: "there".into(),
            },
        ],
        2,
    )
    .unwrap();
    assert_eq!(n.body(), "HELLO there");
}

#[test]
fn bad_range_is_rejected_and_doc_unchanged() {
    let mut n = NoteDoc::new("n1", None, 0);
    n.apply_changes(
        &[TextChange {
            from: 0,
            to: 0,
            insert: "abc".into(),
        }],
        1,
    )
    .unwrap();
    assert!(
        n.apply_changes(
            &[TextChange {
                from: 2,
                to: 9,
                insert: "x".into()
            }],
            2
        )
        .is_err()
    );
    assert_eq!(n.body(), "abc");
}

#[test]
fn snapshot_roundtrip_keeps_everything() {
    let mut n = NoteDoc::new("n1", Some("b1"), 0);
    n.set_title("Sync protocol", 1);
    n.patch_meta(
        &MetaPatch {
            tags: Some(vec!["sync".into()]),
            status: Some(Some(Status::Active)),
            ..Default::default()
        },
        2,
    );
    let back = NoteDoc::from_snapshot(&n.snapshot()).unwrap();
    assert_eq!(back.meta(), n.meta());
}

#[test]
fn notebook_tree_ops() {
    let mut w = WorkspaceDoc::new();
    let work = w.create_notebook("Work", None).unwrap();
    let wm = w.create_notebook("waymark", Some(&work)).unwrap();
    assert_eq!(w.notebooks()[0].children[0].name, "waymark");
    assert!(w.move_notebook(&work, Some(&wm)).is_err());
    let gone = w.delete_notebook(&work).unwrap();
    assert_eq!(gone.len(), 2);
    assert!(w.notebooks().is_empty());
}
