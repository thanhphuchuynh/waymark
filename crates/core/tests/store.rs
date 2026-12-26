use waymark_core::*;

#[test]
fn write_then_read() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.write_note("n1", b"abc").unwrap();
    assert_eq!(s.read_note("n1").unwrap(), b"abc");
    assert_eq!(s.note_ids().unwrap(), vec!["n1".to_string()]);
}

#[test]
fn leftover_tmp_file_does_not_hide_good_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.write_note("n1", b"good").unwrap();
    std::fs::write(dir.path().join("notes/n1.loro.tmp"), b"tru").unwrap(); // simulated crash mid-write
    assert_eq!(s.read_note("n1").unwrap(), b"good");
    assert_eq!(s.note_ids().unwrap(), vec!["n1".to_string()]);
}

#[test]
fn deleting_a_note_takes_an_unfinished_write_too() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    s.write_note("n1", b"text").unwrap();
    for id in ["n1", "n2"] {
        std::fs::write(dir.path().join(format!("notes/{id}.loro.tmp")), b"te").unwrap();
        s.delete_note(id).unwrap();
    }
    let left = std::fs::read_dir(dir.path().join("notes")).unwrap().count();
    assert_eq!(left, 0);
}

#[test]
fn missing_note_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    assert!(matches!(s.read_note("nope"), Err(Error::NotFound(_))));
}

#[test]
fn workspace_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    assert!(s.read_workspace().unwrap().is_none());
    s.write_workspace(b"ws").unwrap();
    assert_eq!(s.read_workspace().unwrap().unwrap(), b"ws");
}
