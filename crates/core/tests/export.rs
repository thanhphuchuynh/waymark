use std::path::Path;
use waymark_core::*;

fn ins(s: &str) -> Vec<TextChange> {
    vec![TextChange {
        from: 0,
        to: 0,
        insert: s.into(),
    }]
}
fn files(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    fn walk(base: &Path, d: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out)
            } else {
                out.push(
                    p.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                )
            }
        }
    }
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn notes_become_markdown_files_with_frontmatter_in_notebook_folders() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let work = v.create_notebook("Work", None).unwrap();
    let infra = v.create_notebook("infra", Some(&work)).unwrap();
    let id = v.create_note(Some(&infra)).unwrap().id;
    v.set_title(&id, "Deploy: steps / v2").unwrap();
    v.apply_edit(&id, &ins("1. build")).unwrap();
    v.update_meta(
        &id,
        &MetaPatch {
            tags: Some(vec!["ops".into()]),
            status: Some(Some(Status::Active)),
            ..Default::default()
        },
    )
    .unwrap();
    let dup = v.create_note(Some(&infra)).unwrap().id;
    v.set_title(&dup, "Deploy: steps / v2").unwrap();
    let unfiled = v.create_note(None).unwrap().id; // untitled, no notebook
    let evil = v.create_note(None).unwrap().id;
    v.set_title(&evil, "../../escape").unwrap();
    let gone = v.create_note(None).unwrap().id;
    v.set_title(&gone, "trashed one").unwrap();
    v.trash_note(&gone).unwrap();
    let _ = unfiled;

    let r = v.export_markdown(out.path()).unwrap();
    assert_eq!(r.written, 4);
    let f = files(out.path());
    assert!(
        f.contains(&"Work/infra/Deploy- steps - v2.md".to_string()),
        "{f:?}"
    );
    assert!(
        f.contains(&"Work/infra/Deploy- steps - v2 (2).md".to_string()),
        "{f:?}"
    );
    assert!(f.contains(&"Untitled.md".to_string()), "{f:?}");
    assert!(
        f.iter()
            .any(|p| p.ends_with("escape.md") && !p.contains("..")),
        "{f:?}"
    );
    assert!(!f.iter().any(|p| p.contains("trashed")), "{f:?}");
    let text =
        std::fs::read_to_string(out.path().join("Work/infra/Deploy- steps - v2.md")).unwrap();
    assert!(
        text.starts_with(&format!("---\nid: {id}\ntitle: \"Deploy: steps / v2\"\n")),
        "{text}"
    );
    assert!(
        text.contains("tags: [\"ops\"]\nstatus: active\n") && text.ends_with("---\n\n1. build\n"),
        "{text}"
    );
}

#[test]
fn images_are_copied_and_links_rewritten_relative_to_the_file() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let h = v
        .add_image(&[b"\x89PNG\r\n\x1a\n".as_slice(), &[1; 16]].concat())
        .unwrap();
    let nb = v.create_notebook("Work", None).unwrap();
    let id = v.create_note(Some(&nb)).unwrap().id;
    v.set_title(&id, "shot").unwrap();
    v.apply_edit(&id, &ins(&format!("see ![x](wm-img://{h})")))
        .unwrap();
    v.export_markdown(out.path()).unwrap();
    let text = std::fs::read_to_string(out.path().join("Work/shot.md")).unwrap();
    assert!(
        text.contains(&format!("![x](../_images/{h}.png)")),
        "{text}"
    );
    assert!(out.path().join(format!("_images/{h}.png")).exists());
}

#[test]
fn reexport_removes_only_files_it_wrote_before() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, "old name").unwrap();
    std::fs::write(out.path().join("my own notes.md"), "keep me").unwrap();
    v.export_markdown(out.path()).unwrap();
    v.set_title(&id, "new name").unwrap();
    let r = v.export_markdown(out.path()).unwrap();
    assert_eq!(r.removed, 1);
    let f = files(out.path());
    assert!(
        f.contains(&"new name.md".to_string()) && !f.contains(&"old name.md".to_string()),
        "{f:?}"
    );
    assert!(f.contains(&"my own notes.md".to_string()), "{f:?}");
}

#[test]
fn a_tampered_manifest_cannot_delete_outside_the_export() {
    let (data, out, victim) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let precious = victim.path().join("precious.txt");
    std::fs::write(&precious, "keep").unwrap();
    std::fs::write(out.path().join("notes.txt"), "mine").unwrap();
    let manifest = serde_json::json!([precious.to_string_lossy(), "notes.txt", "sub/../../x.md"]);
    std::fs::write(
        out.path().join(".waymark-export.json"),
        manifest.to_string(),
    )
    .unwrap();
    let mut v = Vault::open(data.path()).unwrap();
    v.export_markdown(out.path()).unwrap();
    assert!(
        precious.exists(),
        "absolute path in the manifest was deleted"
    );
    assert!(
        out.path().join("notes.txt").exists(),
        "only .md files and _images/ are ever removed"
    );
}

#[test]
fn the_first_export_never_overwrites_the_users_own_files() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(out.path().join("README.md"), "my readme").unwrap();
    let mut v = Vault::open(data.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, "README").unwrap();
    v.export_markdown(out.path()).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.path().join("README.md")).unwrap(),
        "my readme"
    );
    assert!(out.path().join("README (2).md").exists());
    v.export_markdown(out.path()).unwrap(); // stable on re-export
    assert_eq!(
        std::fs::read_to_string(out.path().join("README.md")).unwrap(),
        "my readme"
    );
    assert!(!out.path().join("README (3).md").exists());
}

#[test]
fn long_non_latin_titles_fit_in_a_file_name() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, &"笔记".repeat(100)).unwrap();
    v.export_markdown(out.path()).unwrap();
    let name = files(out.path())
        .into_iter()
        .find(|f| f.ends_with(".md"))
        .unwrap();
    assert!(name.len() <= 240, "{} bytes", name.len());
}

#[test]
fn a_notebook_named_images_does_not_mix_with_exported_images() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let nb = v.create_notebook("_images", None).unwrap();
    let id = v.create_note(Some(&nb)).unwrap().id;
    v.set_title(&id, "pics").unwrap();
    v.export_markdown(out.path()).unwrap();
    assert!(
        files(out.path()).iter().all(|f| !f.starts_with("_images/")),
        "{:?}",
        files(out.path())
    );
}

#[test]
fn an_export_that_fails_midway_still_records_what_it_wrote() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let a = v.create_note(None).unwrap().id;
    v.set_title(&a, "first").unwrap();
    let nb = v.create_notebook("Work", None).unwrap();
    let b = v.create_note(Some(&nb)).unwrap().id;
    v.set_title(&b, "second").unwrap();
    std::fs::write(out.path().join("Work"), "a file where the folder should go").unwrap();
    assert!(v.export_markdown(out.path()).is_err());
    let m: Vec<String> =
        serde_json::from_slice(&std::fs::read(out.path().join(".waymark-export.json")).unwrap())
            .unwrap();
    assert!(m.contains(&"first.md".to_string()), "{m:?}");
}

#[test]
fn recordings_are_copied_and_links_rewritten() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let (h, _) = v.add_media(b"ID3\x04\0\0talk").unwrap();
    let id = v.create_note(None).unwrap().id;
    v.set_title(&id, "talk").unwrap();
    v.apply_edit(&id, &ins(&format!("![Talk](wm-audio://{h})")))
        .unwrap();
    v.export_markdown(out.path()).unwrap();
    let text = std::fs::read_to_string(out.path().join("talk.md")).unwrap();
    assert!(text.contains(&format!("![Talk](_audio/{h}.mp3)")), "{text}");
    assert!(out.path().join(format!("_audio/{h}.mp3")).exists());
    // A second export removes the copy once nothing links to it.
    v.trash_note(&id).unwrap();
    v.export_markdown(out.path()).unwrap();
    assert!(!out.path().join(format!("_audio/{h}.mp3")).exists());
}

#[test]
fn front_matter_has_due_remind_repeat() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let mut note = |title: &str, repeat| {
        let id = v.create_note(None).unwrap().id;
        v.set_title(&id, title).unwrap();
        v.set_due(&id, Some("2026-12-26"), None).unwrap();
        v.set_reminder(&id, "2026-12-26T18:00", "Europe/Berlin", repeat, None)
            .unwrap();
    };
    note("weekly", Repeat::Weekly);
    note("once", Repeat::None);
    v.export_markdown(out.path()).unwrap();
    let read = |n: &str| std::fs::read_to_string(out.path().join(n)).unwrap();
    let want = "\ndue: 2026-12-26\nremind: 2026-12-26T18:00 Europe/Berlin\n";
    let weekly = read("weekly.md");
    assert!(
        weekly.contains(&format!("{want}repeat: weekly\n")),
        "{weekly}"
    );
    let once = read("once.md");
    assert!(once.contains(want) && !once.contains("repeat:"), "{once}");
}

#[test]
fn export_skips_personal() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let home = v.create_notebook("Home", None).unwrap();
    let sub = v.create_notebook("sub", Some(&home)).unwrap();
    let h = v
        .add_image(&[b"\x89PNG\r\n\x1a\n".as_slice(), &[1; 16]].concat())
        .unwrap();
    let mut note = |title: &str, nb: Option<&str>| {
        let id = v.create_note(nb).unwrap().id;
        v.set_title(&id, title).unwrap();
        id
    };
    let diary = note("diary", Some(&sub));
    note("work", None);
    v.apply_edit(&diary, &ins(&format!("![x](wm-img://{h})")))
        .unwrap();
    // Exported while still work: the next run takes the files away.
    v.export_markdown(out.path()).unwrap();
    v.set_notebook_personal(&home, true).unwrap();
    // The agents setting does not open export.
    v.set_agents_see_personal(true).unwrap();
    let r = v.export_markdown(out.path()).unwrap();
    assert_eq!(r.written, 1);
    assert_eq!(files(out.path()), [".waymark-export.json", "work.md"]);
}

#[test]
fn export_skips_a_note_in_an_unknown_notebook() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    let nb = v.create_notebook("Work", None).unwrap();
    let id = v.create_note(Some(&nb)).unwrap().id;
    v.set_title(&id, "stray").unwrap();
    // As a sync can leave it: the note is here, its notebook isn't.
    drop(v);
    std::fs::remove_file(data.path().join("workspace.loro")).unwrap();
    let mut v = Vault::open(data.path()).unwrap();
    assert_eq!(v.export_markdown(out.path()).unwrap().written, 0);
}

#[test]
fn export_skips_locked() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    v.set_up_lock("open sesame", None, None).unwrap();
    for title in ["diary", "work"] {
        let id = v.create_note(None).unwrap().id;
        v.set_title(&id, title).unwrap();
        if title == "diary" {
            v.lock_note(&id).unwrap();
        }
    }
    assert_eq!(v.export_markdown(out.path()).unwrap().written, 1);
    v.lock_now().unwrap();
    assert_eq!(v.export_markdown(out.path()).unwrap().written, 1);
    assert_eq!(files(out.path()), [".waymark-export.json", "work.md"]);
}

#[test]
fn templates_are_not_exported() {
    let (data, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut v = Vault::open(data.path()).unwrap();
    for title in ["form", "work"] {
        let id = v.create_note(None).unwrap().id;
        v.set_title(&id, title).unwrap();
        if title == "form" {
            v.set_template(&id, true).unwrap();
        }
    }
    assert_eq!(v.export_markdown(out.path()).unwrap().written, 1);
    assert_eq!(files(out.path()), [".waymark-export.json", "work.md"]);
}
