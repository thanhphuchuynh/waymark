mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use support::notestore::{Builder, Note, body, rich};
use waymark_core::Error;
use waymark_core::import::apple_notes::proto::{
    AttachmentInfo, AttributeRun, Checklist, ParagraphStyle,
};
use waymark_core::import::apple_notes::*;
use waymark_core::import::{AttachmentKind, ImportItem};

fn scan_of(container: &Path, include_trashed: bool) -> AppleNotesScan {
    let tmp = tempfile::tempdir().unwrap();
    let copy = copy_store(container, tmp.path()).unwrap();
    scan(copy.as_path(), container, &ScanOptions { include_trashed }).unwrap()
}

#[test]
fn scan_reads_accounts_folders_notes() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let icloud = b.account("iCloud", 1);
    let mac = b.account("On My Mac", 3);
    let work = b.folder(icloud, None, "Work", 0);
    let q3 = b.folder(icloud, Some(work), "Q3", 0);
    let smart = b.folder(icloud, None, "Smart", 3);
    let trash = b.folder(icloud, None, "Recently Deleted", 1);
    let local = b.folder(mac, None, "Notes", 0);
    let mut plan = Note::new("N-PLAN", "Plan", "ship it");
    plan.pinned = true;
    plan.modified = 60.0;
    b.note(q3, plan);
    b.note(local, Note::new("N-LOCAL", "Local", "here"));
    b.note(smart, Note::new("N-SMART", "Odd", "smart folder note"));
    b.note(trash, Note::new("N-GONE", "Gone", "deleted"));
    let mut secret = Note::new("N-SECRET", "Secret", "");
    secret.locked = true;
    secret.data = b"encrypted".to_vec();
    b.note(work, secret);

    let s = scan_of(dir.path(), false);
    assert_eq!(
        s.accounts
            .iter()
            .map(|a| (a.name.as_str(), a.note_count))
            .collect::<Vec<_>>(),
        [("iCloud", 2), ("On My Mac", 1)]
    );
    assert_eq!(s.locked, ["Secret"]);
    assert_eq!(s.trashed, 1);
    assert!(s.issues.is_empty() && !s.unsupported_version);
    let got: Vec<_> = s
        .items
        .iter()
        .map(|i| {
            (
                i.source.as_str(),
                i.title.as_str(),
                i.body.as_str(),
                i.folder_path.join(" › "),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "applenotes:N-PLAN",
                "Plan",
                "ship it",
                "iCloud › Work › Q3".to_string()
            ),
            (
                "applenotes:N-LOCAL",
                "Local",
                "here",
                "On My Mac › Notes".to_string()
            ),
            (
                "applenotes:N-SMART",
                "Odd",
                "smart folder note",
                "iCloud".to_string()
            ),
        ]
    );
    let plan = &s.items[0];
    assert!(plan.pinned && !plan.trashed);
    assert_eq!(plan.created_at, Some(978_307_200_000));
    assert_eq!(plan.updated_at, Some(978_307_260_000));
    assert!(!s.items[1].pinned);

    let s = scan_of(dir.path(), true);
    let gone = s.items.iter().find(|i| i.title == "Gone").unwrap();
    assert!(gone.trashed);
    assert_eq!(gone.folder_path, ["iCloud"]);
    assert_eq!(s.trashed, 1);
    assert_eq!(s.accounts[0].note_count, 2);
}

#[test]
fn one_account_has_no_account_folder() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    b.note(notes, Note::new("N-1", "One", ""));
    assert_eq!(scan_of(dir.path(), false).items[0].folder_path, ["Notes"]);
}

fn snapshot(dir: &Path) -> Vec<(Vec<u8>, std::time::SystemTime)> {
    ["", "-wal", "-shm"]
        .iter()
        .map(|s| {
            let p = dir.join(format!("NoteStore.sqlite{s}"));
            (
                fs::read(&p).unwrap(),
                fs::metadata(&p).unwrap().modified().unwrap(),
            )
        })
        .collect()
}

#[test]
fn copy_reads_uncheckpointed_wal_and_leaves_original_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    b.note(notes, Note::new("N-OLD", "Old", ""));
    b.checkpoint();
    b.note(notes, Note::new("N-NEW", "Only in WAL", ""));
    let before = snapshot(dir.path());
    assert!(before[1].0.len() > 32, "the WAL holds the new note");

    let titles: Vec<_> = scan_of(dir.path(), false)
        .items
        .into_iter()
        .map(|i| i.title)
        .collect();
    assert_eq!(titles, ["Old", "Only in WAL"]);
    assert!(snapshot(dir.path()) == before, "original files changed");

    // Notes has quit: the WAL is left on disk with no one holding it.
    drop(b);
    let titles: Vec<_> = scan_of(dir.path(), false)
        .items
        .into_iter()
        .map(|i| i.title)
        .collect();
    assert_eq!(titles, ["Old", "Only in WAL"]);

    // Checkpointed and closed cleanly: no `-wal`/`-shm` to copy.
    let b = Builder::new(&dir.path().join("closed"));
    b.account("iCloud", 1);
    b.checkpoint();
    drop(b);
    for s in ["-wal", "-shm"] {
        fs::remove_file(dir.path().join(format!("closed/NoteStore.sqlite{s}"))).unwrap();
    }
    assert_eq!(scan_of(&dir.path().join("closed"), false).accounts.len(), 1);
}

#[test]
fn missing_container_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let err = copy_store(&dir.path().join("group.com.apple.notes"), tmp.path()).unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");
}

#[test]
fn unreadable_container_is_permission_denied() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    b.account("iCloud", 1);
    drop(b);
    let tmp = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o000)).unwrap();
    let err = copy_store(dir.path(), tmp.path()).unwrap_err();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(&err, Error::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied),
        "{err:?}"
    );
}

#[test]
fn undecodable_bodies_mark_unsupported_version() {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    b.note(notes, Note::new("N-OK", "Fine", ""));
    for (i, garbage) in [b"not gzip".to_vec(), vec![0x1f, 0x8b, 0, 1], Vec::new()]
        .into_iter()
        .enumerate()
    {
        let mut n = Note::new(&format!("N-BAD{i}"), &format!("Bad {i}"), "");
        n.data = garbage;
        b.note(notes, n);
    }
    let s = scan_of(dir.path(), false);
    assert!(s.unsupported_version);
    assert_eq!(s.items.len(), 1);
    assert_eq!(
        s.issues
            .iter()
            .map(|i| i.note_title.as_str())
            .collect::<Vec<_>>(),
        ["Bad 0", "Bad 1", "Bad 2"]
    );

    // One bad note in four is an issue, not an unsupported version.
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    for i in 0..3 {
        b.note(notes, Note::new(&format!("N-{i}"), "Fine", ""));
    }
    let mut n = Note::new("N-BAD", "Bad", "");
    n.data = b"junk".to_vec();
    b.note(notes, n);
    let s = scan_of(dir.path(), false);
    assert!(!s.unsupported_version);
    assert_eq!(s.issues.len(), 1);
}

/// The note made of `parts`, imported next to `others` (identifier, raw body text).
fn import_with(parts: &[(&str, AttributeRun)], others: &[(&str, &str)]) -> ImportItem {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    let mut n = Note::new("N-RICH", "Stale title", "");
    n.data = rich(parts);
    b.note(notes, n);
    for (id, text) in others {
        let mut n = Note::new(id, "Stale title", "");
        n.data = body(text);
        b.note(notes, n);
    }
    let s = scan_of(dir.path(), false);
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    s.items
        .into_iter()
        .find(|i| i.source == "applenotes:N-RICH")
        .unwrap()
}

fn import(parts: &[(&str, AttributeRun)]) -> ImportItem {
    import_with(parts, &[])
}

fn plain() -> AttributeRun {
    AttributeRun::default()
}

fn para(style_type: i32, indent: i32) -> AttributeRun {
    AttributeRun {
        paragraph_style: Some(ParagraphStyle {
            style_type: Some(style_type),
            indent_amount: Some(indent),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn weight(w: i32) -> AttributeRun {
    AttributeRun {
        font_weight: Some(w),
        ..Default::default()
    }
}

fn link(url: &str) -> AttributeRun {
    AttributeRun {
        link: Some(url.into()),
        ..Default::default()
    }
}

fn check(done: bool, indent: i32) -> AttributeRun {
    let mut r = para(103, indent);
    r.paragraph_style.as_mut().unwrap().checklist = Some(Checklist {
        uuid: Some(vec![1; 16]),
        done: Some(done as i32),
    });
    r
}

#[test]
fn headings_and_inline_styles() {
    let strike = AttributeRun {
        strikethrough: Some(1),
        ..Default::default()
    };
    let bold_link = AttributeRun {
        font_weight: Some(1),
        ..link("https://example.com/a b")
    };
    let n = import(&[
        ("Title\n", para(0, 0)),
        ("Big\n", para(0, 0)),
        ("Head\n", para(1, 0)),
        ("Sub\n", para(2, 0)),
        ("plain ", plain()),
        ("bo", weight(1)),
        ("ld", weight(1)),
        (" ", plain()),
        ("it", weight(2)),
        (" ", plain()),
        ("both", weight(3)),
        (" ", plain()),
        ("gone", strike),
        (" x", plain()),
        (" y ", weight(1)),
        ("z\n", plain()),
        ("see ", plain()),
        ("the ", link("https://example.com/a b")),
        ("site", bold_link),
        (" or ", plain()),
        ("this", link("https://example.com")),
    ]);
    assert_eq!(n.title, "Title");
    assert_eq!(
        n.body,
        "# Big\n## Head\n### Sub\n\
         plain **bold** *it* ***both*** ~~gone~~ x **y** z\n\
         see [the **site**](<https://example.com/a b>) or [this](https://example.com)"
    );
}

#[test]
fn checklist_nesting_and_ticks() {
    let n = import(&[
        ("Todo\n", plain()),
        ("a\n", check(false, 0)),
        ("b\n", check(true, 1)),
        ("c", check(false, 0)),
    ]);
    assert_eq!(n.body, "- [ ] a\n  - [x] b\n- [ ] c");
}

#[test]
fn monospaced_lines_are_one_block() {
    let n = import(&[
        ("Code\n", plain()),
        ("before\n", plain()),
        ("let a = 1;\n", para(4, 0)),
        ("let *b* = ``` 2;\n", para(4, 0)),
        ("after\n", plain()),
        ("x = 1\n", para(4, 0)),
    ]);
    assert_eq!(
        n.body,
        "before\n````\nlet a = 1;\nlet *b* = ``` 2;\n````\nafter\n```\nx = 1\n```"
    );
}

#[test]
fn numbered_and_quote() {
    let quote = AttributeRun {
        paragraph_style: Some(ParagraphStyle {
            block_quote: Some(1),
            ..Default::default()
        }),
        ..Default::default()
    };
    let n = import(&[
        ("Lists\n", plain()),
        ("one\n", para(102, 0)),
        ("two\n", para(102, 0)),
        ("sub\n", para(100, 1)),
        ("dash\n", para(101, 0)),
        ("quoted\n", quote),
        ("after", plain()),
    ]);
    assert_eq!(
        n.body,
        "1. one\n1. two\n   - sub\n- dash\n> quoted\n\nafter"
    );
}

#[test]
fn note_links_become_wiki_links_or_text() {
    let n = import_with(
        &[
            ("Links\n", plain()),
            ("see ", plain()),
            (
                "words",
                link("applenotes:note/8a3f0c2e-1111-4222-8333-944455556666?ownerIdentifier=x"),
            ),
            (" and ", plain()),
            (
                "lost",
                link("applenotes:note/00000000-0000-4000-8000-000000000000"),
            ),
        ],
        &[("8A3F0C2E-1111-4222-8333-944455556666", "Other [note]\nbody")],
    );
    assert_eq!(n.body, "see [[Other note]] and lost");
}

#[test]
fn hashtags_become_tags() {
    let n = import(&[
        ("Trip #travel\n", plain()),
        ("pack #gear, #gear again; not#this, #123, ", plain()),
        ("#bold", weight(1)),
        ("\n", plain()),
        ("#incode\n", para(4, 0)),
        ("#tag at start", plain()),
    ]);
    assert_eq!(n.title, "Trip #travel");
    assert_eq!(n.tags, ["travel", "gear", "bold", "tag"]);
    assert_eq!(
        n.body,
        "pack #gear, #gear again; not#this, #123, **#bold**\n```\n#incode\n```\n#tag at start"
    );
}

#[test]
fn utf16_lengths_with_emoji_and_vietnamese() {
    let n = import(&[
        ("Tiếng 🇻🇳\n", para(0, 0)),
        ("Việt 🎉 ", plain()),
        ("đậm", weight(1)),
        ("\n", plain()),
        ("👩‍💻", weight(2)),
        (" ở đây", plain()),
    ]);
    assert_eq!(n.title, "Tiếng 🇻🇳");
    assert_eq!(n.body, "Việt 🎉 **đậm**\n*👩‍💻* ở đây");
}

#[test]
fn markdown_special_chars_escaped() {
    let n = import(&[(
        "Odd\n*not bold* and _not it_ 2*3 snake_case\n# not heading\n## nor this\n\
         - not list\n+ nor\n> no quote\n1. not numbered\n[x](y) <b> `c` a\\b ~~s~~\n\
         ---\n#tag stays",
        plain(),
    )]);
    assert_eq!(
        n.body,
        "\\*not bold\\* and \\_not it\\_ 2\\*3 snake_case\n\\# not heading\n\\## nor this\n\
         \\- not list\n\\+ nor\n\\> no quote\n1\\. not numbered\n\
         \\[x\\](y) \\<b> \\`c\\` a\\\\b \\~\\~s\\~\\~\n\\---\n#tag stays"
    );
}

#[test]
fn attachments_become_placeholders() {
    let att = |id: &str, uti: &str| AttributeRun {
        attachment_info: Some(AttachmentInfo {
            attachment_identifier: Some(id.into()),
            type_uti: Some(uti.into()),
        }),
        ..Default::default()
    };
    let n = import(&[
        ("Pics ", plain()),
        ("\u{FFFC}", att("A-1", "public.jpeg")),
        ("\n", plain()),
        ("look ", plain()),
        ("\u{FFFC}", att("A-2", "com.adobe.pdf")),
        (" stray \u{FFFC}", plain()),
    ]);
    assert_eq!(n.title, "Pics");
    assert_eq!(n.body, "\u{FFFC}0\u{FFFC}\nlook \u{FFFC}1\u{FFFC} stray ");
    let got: Vec<_> = n
        .attachments
        .iter()
        .map(|a| (a.name.as_str(), &a.kind))
        .collect();
    assert_eq!(
        got,
        [
            ("A-1", &AttachmentKind::Unsupported("public.jpeg".into())),
            ("A-2", &AttachmentKind::Unsupported("com.adobe.pdf".into())),
        ]
    );
}
