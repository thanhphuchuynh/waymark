use waymark_core::*;

#[test]
fn status_serializes_snake_case() {
    assert_eq!(
        serde_json::to_string(&Status::OnHold).unwrap(),
        "\"on_hold\""
    );
}

#[test]
fn meta_serializes_camel_case() {
    let m = NoteMeta {
        id: "x".into(),
        title: "t".into(),
        notebook_id: None,
        tags: vec![],
        status: None,
        pinned: false,
        trashed: false,
        created_at: 1,
        updated_at: 2,
        agent: false,
        source: None,
        due: None,
        reminder: None,
        personal_trash: false,
        locked: false,
        template: false,
    };
    let v = serde_json::to_value(&m).unwrap();
    assert!(v.get("notebookId").is_some() && v.get("createdAt").is_some());
}

#[test]
fn ids_are_v7_and_sortable() {
    let a = new_id();
    let b = new_id();
    assert_eq!(uuid::Uuid::parse_str(&a).unwrap().get_version_num(), 7);
    assert!(a < b);
}
