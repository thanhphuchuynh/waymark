mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use support::notestore::{Builder, Note, body, gz, note_text, rich, table_data};
use waymark_core::import::apple_notes::proto::{
    self, AttachmentInfo, AttributeRun, Checklist, ParagraphStyle,
};
use waymark_core::import::apple_notes::*;
use waymark_core::import::{
    AttachmentKind, ImportItem, ImportOptions, ImportSession, WriteOutcome,
};
use waymark_core::{Error, FolderStore, crypto};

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

fn att(id: &str, uti: &str) -> AttributeRun {
    AttributeRun {
        attachment_info: Some(AttachmentInfo {
            attachment_identifier: Some(id.into()),
            type_uti: Some(uti.into()),
        }),
        ..Default::default()
    }
}

#[test]
fn attachments_become_placeholders() {
    // No attachment rows: each is still reported, by its identifier.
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
    assert_eq!(
        kinds(&n),
        [
            ("A-1".into(), AttachmentKind::Image, None),
            (
                "A-2".into(),
                AttachmentKind::Unsupported("PDF".into()),
                None
            ),
        ]
    );
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfixture";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0fixture";
const M4A: &[u8] = b"\0\0\0\x18ftypM4A fixture";

/// Scans one note "N-ATT" made of `parts`, after `setup` added rows and files. The temp
/// container is returned so attachment paths stay valid.
fn scan_with<T>(
    parts: &[(&str, AttributeRun)],
    setup: impl FnOnce(&Builder) -> T,
) -> (tempfile::TempDir, AppleNotesScan, T) {
    let dir = tempfile::tempdir().unwrap();
    let b = Builder::new(dir.path());
    let a = b.account("iCloud", 1);
    let notes = b.folder(a, None, "Notes", 0);
    let mut n = Note::new("N-ATT", "Stale title", "");
    n.data = rich(parts);
    b.note(notes, n);
    let t = setup(&b);
    let s = scan_of(dir.path(), false);
    (dir, s, t)
}

fn kinds(i: &ImportItem) -> Vec<(String, AttachmentKind, Option<std::path::PathBuf>)> {
    i.attachments
        .iter()
        .map(|a| (a.name.clone(), a.kind.clone(), a.path.clone()))
        .collect()
}

/// A note "Note" whose second line is the attachments `ids` (with `uti`).
fn objects(ids: &[(&'static str, &'static str)]) -> Vec<(&'static str, AttributeRun)> {
    let mut parts = vec![("Note\n", plain())];
    parts.extend(ids.iter().map(|(id, uti)| ("\u{FFFC}", att(id, uti))));
    parts
}

#[test]
fn photo_attachment_resolves_to_file() {
    let parts = objects(&[("IMG-1", "public.png"), ("IMG-2", "public.heic")]);
    let (_d, s, paths) = scan_with(&parts, |b| {
        let png = b.attachment("IMG-1", "public.png");
        let heic = b.attachment("IMG-2", "public.heic");
        [
            b.media(png, "photo.png", Some(PNG)),
            b.media(heic, "IMG_0001.HEIC", Some(b"heic")),
        ]
    });
    let n = &s.items[0];
    assert_eq!(n.body, "\u{FFFC}0\u{FFFC}\u{FFFC}1\u{FFFC}");
    assert_eq!(
        kinds(n),
        [
            (
                "photo.png".into(),
                AttachmentKind::Image,
                Some(paths[0].clone())
            ),
            (
                "IMG_0001.HEIC".into(),
                AttachmentKind::Image,
                Some(paths[1].clone())
            ),
        ]
    );
}

#[test]
fn scan_gives_one_image_per_page_in_order() {
    let parts = objects(&[("SCAN-1", "com.apple.paper.doc.scan")]);
    let (_d, s, paths) = scan_with(&parts, |b| {
        let scan = b.attachment("SCAN-1", "com.apple.paper.doc.scan");
        let mut paths = Vec::new();
        for id in ["P-1", "P-2", "P-3"] {
            let page = b.attachment(id, "public.jpeg");
            b.set(page, "ZPARENTATTACHMENT", scan);
            // The uncropped original; the cropped page is the fallback image.
            let original = b.media(page, "original.jpg", Some(JPEG));
            paths.push(if id == "P-3" {
                original
            } else {
                b.file(&format!("FallbackImages/{id}.jpg"), Some(JPEG))
            });
        }
        paths
    });
    let n = &s.items[0];
    assert_eq!(
        n.body,
        "\u{FFFC}0\u{FFFC}\n\u{FFFC}1\u{FFFC}\n\u{FFFC}2\u{FFFC}"
    );
    let got: Vec<_> = kinds(n).into_iter().map(|k| (k.1, k.2)).collect();
    let want: Vec<_> = paths
        .into_iter()
        .map(|p| (AttachmentKind::Image, Some(p)))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn drawing_uses_fallback_image() {
    let parts = objects(&[
        ("DRAW-1", "com.apple.drawing.2"),
        ("DRAW-2", "com.apple.paper"),
    ]);
    let (_d, s, paths) = scan_with(&parts, |b| {
        b.attachment("DRAW-1", "com.apple.drawing.2");
        b.attachment("DRAW-2", "com.apple.paper");
        [
            b.file("FallbackImages/DRAW-1.png", Some(PNG)),
            b.file("FallbackImages/DRAW-2/3/FallbackImage.png", Some(PNG)),
        ]
    });
    let got: Vec<_> = kinds(&s.items[0]).into_iter().map(|k| (k.1, k.2)).collect();
    assert_eq!(
        got,
        [
            (AttachmentKind::Image, Some(paths[0].clone())),
            (AttachmentKind::Image, Some(paths[1].clone())),
        ]
    );
}

#[test]
fn recording_is_audio() {
    let parts = objects(&[
        ("REC-1", "com.apple.m4a-audio"),
        ("REC-2", "public.mpeg-4-audio"),
    ]);
    let (_d, s, paths) = scan_with(&parts, |b| {
        let titled = b.attachment("REC-1", "com.apple.m4a-audio");
        b.set(titled, "ZTITLE", "Lecture");
        let untitled = b.attachment("REC-2", "public.mpeg-4-audio");
        [
            b.media(titled, "Audio.m4a", Some(M4A)),
            b.media(untitled, "Audio 2.m4a", Some(M4A)),
        ]
    });
    assert_eq!(
        kinds(&s.items[0]),
        [
            (
                "Lecture".into(),
                AttachmentKind::Audio,
                Some(paths[0].clone())
            ),
            (
                "Recording".into(),
                AttachmentKind::Audio,
                Some(paths[1].clone())
            ),
        ]
    );
}

#[test]
fn pdf_is_unsupported_with_name() {
    let parts = objects(&[("PDF-1", "com.adobe.pdf"), ("ZIP-1", "public.zip-archive")]);
    let (_d, s, _) = scan_with(&parts, |b| {
        let pdf = b.attachment("PDF-1", "com.adobe.pdf");
        b.media(pdf, "report.pdf", Some(b"%PDF-1.4"));
        let zip = b.attachment("ZIP-1", "public.zip-archive");
        b.media(zip, "a.zip", Some(b"PK"));
    });
    let got: Vec<_> = kinds(&s.items[0]).into_iter().map(|k| (k.0, k.1)).collect();
    assert_eq!(
        got,
        [
            (
                "report.pdf".into(),
                AttachmentKind::Unsupported("PDF".into())
            ),
            ("a.zip".into(), AttachmentKind::Unsupported("File".into())),
        ]
    );
}

#[test]
fn url_preview_is_link() {
    let parts = objects(&[("URL-1", "public.url")]);
    let (_d, s, _) = scan_with(&parts, |b| {
        let url = b.attachment("URL-1", "public.url");
        b.set(url, "ZURLSTRING", "https://example.com/a");
        b.set(url, "ZTITLE", "Example");
    });
    let got: Vec<_> = kinds(&s.items[0]).into_iter().map(|k| (k.0, k.1)).collect();
    assert_eq!(
        got,
        [(
            "Example".into(),
            AttachmentKind::Link("https://example.com/a".into())
        )]
    );
}

fn vault() -> (tempfile::TempDir, waymark_core::Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = waymark_core::Vault::open(dir.path()).unwrap();
    (dir, v)
}

fn session(v: &mut waymark_core::Vault) -> ImportSession {
    ImportSession::new(
        v,
        ImportOptions {
            root_name: Some("From Apple Notes".into()),
            keep_dates: true,
            include_trashed: false,
            commit_message: "import:applenotes".into(),
        },
    )
    .unwrap()
}

#[test]
fn missing_media_file_is_issue() {
    let parts = objects(&[("IMG-1", "public.jpeg")]);
    let (_d, s, _) = scan_with(&parts, |b| {
        let pk = b.attachment("IMG-1", "public.jpeg");
        b.media(pk, "gone.jpg", None);
    });
    assert_eq!(
        kinds(&s.items[0]),
        [("gone.jpg".into(), AttachmentKind::Image, None)]
    );
    let (_v, mut v) = vault();
    let mut session = session(&mut v);
    let outcome = session.write(&mut v, s.items[0].clone()).unwrap();
    assert!(matches!(outcome, WriteOutcome::Created(_)), "{outcome:?}");
    let issues: Vec<_> = session.issues.iter().map(|i| i.message.as_str()).collect();
    assert_eq!(issues, ["Image not found: gone.jpg"]);
}

fn cells() -> [[proto::Note; 3]; 2] {
    [
        [
            note_text(&[("Name", plain())]),
            note_text(&[("Qty", plain())]),
            note_text(&[("Note", plain())]),
        ],
        [
            note_text(&[("Apple", plain())]),
            note_text(&[("2", weight(1))]),
            note_text(&[("a|b\nc", plain())]),
        ],
    ]
}

fn table_note() -> Vec<(&'static str, AttributeRun)> {
    vec![
        ("Groceries\n", plain()),
        ("before\n", plain()),
        ("\u{FFFC}", att("TBL-1", "com.apple.notes.table")),
        ("\nafter", plain()),
    ]
}

#[test]
fn table_to_gfm() {
    let [a, b] = cells();
    let data = gz(&table_data(&[&a, &b]));
    let (_d, s, _) = scan_with(&table_note(), |b| {
        let t = b.attachment("TBL-1", "com.apple.notes.table");
        b.set(t, "ZMERGEABLEDATA1", data);
    });
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    let n = &s.items[0];
    assert!(n.attachments.is_empty());
    assert_eq!(
        n.body,
        "before\n\n| Name | Qty | Note |\n| --- | --- | --- |\n| Apple | **2** | a\\|b<br>c |\n\nafter"
    );
}

#[test]
fn broken_table_falls_back_to_text_and_issue() {
    let [a, b] = cells();
    let mut t = table_data(&[&a, &b]);
    // No crRows: the rows' order is lost.
    let root = &mut t
        .mergable_data_object
        .as_mut()
        .unwrap()
        .data
        .as_mut()
        .unwrap()
        .entry[0];
    root.custom_map.as_mut().unwrap().map_entry.remove(0);
    let data = gz(&t);
    let (_d, s, _) = scan_with(&table_note(), |b| {
        let t = b.attachment("TBL-1", "com.apple.notes.table");
        b.set(t, "ZMERGEABLEDATA1", data);
    });
    assert_eq!(
        s.items[0].body,
        "before\n\nName\nApple\nQty\n**2**\nNote\na|b\nc\n\nafter"
    );
    assert_eq!(s.items[0].issues, ["Table couldn't be converted"]);

    // Not even gzip: nothing to show, still an issue.
    let (_d, s, _) = scan_with(&table_note(), |b| {
        let t = b.attachment("TBL-1", "com.apple.notes.table");
        b.set(t, "ZMERGEABLEDATA1", b"junk".to_vec());
    });
    assert_eq!(s.items[0].body, "before\nafter");
    assert_eq!(s.items[0].issues, ["Table couldn't be converted"]);
}

#[test]
fn inline_attachments_become_text_and_hashtags_become_tags() {
    const TAG: &str = "com.apple.notes.inlinetextattachment.hashtag";
    let parts = [
        ("Trip ", plain()),
        ("\u{FFFC}", att("H-1", TAG)),
        ("\n", plain()),
        ("with ", plain()),
        (
            "\u{FFFC}",
            att("M-1", "com.apple.notes.inlinetextattachment.mention"),
        ),
        (" see ", plain()),
        (
            "\u{FFFC}",
            att("L-1", "com.apple.notes.inlinetextattachment.link"),
        ),
        (" ", plain()),
        ("\u{FFFC}", att("H-2", TAG)),
    ];
    let (_d, s, _) = scan_with(&parts, |b| {
        for (id, text) in [
            ("H-1", "#Travel"),
            ("M-1", "@Ann"),
            ("L-1", "Packing *list*"),
            ("H-2", "#gear_2026"),
        ] {
            let pk = b.attachment(id, "");
            b.set(pk, "ZALTTEXT", text);
        }
    });
    let n = &s.items[0];
    assert_eq!(n.title, "Trip #Travel");
    assert_eq!(n.body, "with @Ann see Packing \\*list\\* #gear_2026");
    assert_eq!(n.tags, ["Travel", "gear_2026"]);
    assert!(n.attachments.is_empty());
}

#[test]
fn scan_then_write_imports_everything() {
    let parts = [
        ("Trip\n", plain()),
        ("\u{FFFC}", att("IMG-1", "public.png")),
        ("\n", plain()),
        ("\u{FFFC}", att("REC-1", "com.apple.m4a-audio")),
        ("\n", plain()),
        ("passport\n", check(true, 0)),
        ("\u{FFFC}", att("TBL-1", "com.apple.notes.table")),
    ];
    let [a, c] = cells();
    let data = gz(&table_data(&[&a, &c]));
    let (_d, s, _) = scan_with(&parts, |b| {
        let img = b.attachment("IMG-1", "public.png");
        b.media(img, "photo.png", Some(PNG));
        let rec = b.attachment("REC-1", "com.apple.m4a-audio");
        b.media(rec, "Audio.m4a", Some(M4A));
        let t = b.attachment("TBL-1", "com.apple.notes.table");
        b.set(t, "ZMERGEABLEDATA1", data);
    });
    assert!(s.issues.is_empty(), "{:?}", s.issues);
    let (_v, mut v) = vault();
    let mut first = session(&mut v);
    let WriteOutcome::Created(meta) = first.write(&mut v, s.items[0].clone()).unwrap() else {
        panic!("not created");
    };
    assert!(first.issues.is_empty(), "{:?}", first.issues);
    let body = v.note(&meta.id).unwrap().1;
    for want in [
        "![](wm-img://",
        "![Recording](wm-audio://",
        "- [x] passport",
        "| --- | --- | --- |",
    ] {
        assert!(body.contains(want), "{want} missing from {body}");
    }
    let mut again = session(&mut v);
    assert!(matches!(
        again.write(&mut v, s.items[0].clone()).unwrap(),
        WriteOutcome::AlreadyImported
    ));
}

/// The usual way here: this device and another one sync already, then Apple Notes is imported.
#[test]
fn an_import_reaches_a_device_that_synced_before() {
    let parts = [
        ("Trip\n", plain()),
        ("\u{FFFC}", att("IMG-1", "public.png")),
        ("\u{FFFC}", att("REC-1", "com.apple.m4a-audio")),
    ];
    let (_d, s, _) = scan_with(&parts, |b| {
        let img = b.attachment("IMG-1", "public.png");
        b.media(img, "photo.png", Some(PNG));
        let rec = b.attachment("REC-1", "com.apple.m4a-audio");
        b.media(rec, "Audio.m4a", Some(M4A));
    });
    let ((_a, mut a), (_b, mut b)) = (vault(), vault());
    let shared = tempfile::tempdir().unwrap();
    let store = FolderStore::new(shared.path());
    let key = crypto::Key([7; 32]);
    a.sync(&store, &key, "Mac").unwrap();
    b.sync(&store, &key, "iPhone").unwrap();

    let WriteOutcome::Created(meta) = session(&mut a).write(&mut a, s.items[0].clone()).unwrap()
    else {
        panic!("not created");
    };
    a.sync(&store, &key, "Mac").unwrap();
    b.sync(&store, &key, "iPhone").unwrap();
    assert_eq!(b.notebooks()[0].name, "From Apple Notes");
    let (got, body) = b.note(&meta.id).unwrap();
    assert_eq!(got.updated_at, s.items[0].updated_at.unwrap());
    assert_eq!(body, a.note(&meta.id).unwrap().1);
    let media: Vec<_> = body.split("://").skip(1).map(|r| &r[..64]).collect();
    assert_eq!(media.len(), 2, "{body}");
    for hash in media {
        assert_eq!(b.media(hash).unwrap(), a.media(hash).unwrap());
    }
}

#[test]
fn attachments_in_table_cells_keep_text_tags_and_issues() {
    let row = [
        note_text(&[
            ("buy ", plain()),
            (
                "\u{FFFC}",
                att("H-1", "com.apple.notes.inlinetextattachment.hashtag"),
            ),
        ]),
        note_text(&[("\u{FFFC}", att("IMG-1", "public.png"))]),
    ];
    let data = gz(&table_data(&[&row]));
    let (_d, s, _) = scan_with(&table_note(), |b| {
        let t = b.attachment("TBL-1", "com.apple.notes.table");
        b.set(t, "ZMERGEABLEDATA1", data);
        let h = b.attachment("H-1", "");
        b.set(h, "ZALTTEXT", "#shop");
        let img = b.attachment("IMG-1", "public.png");
        b.media(img, "photo.png", Some(PNG));
    });
    let n = &s.items[0];
    assert_eq!(
        n.body,
        "before\n\n| buy #shop | photo.png |\n| --- | --- |\n\nafter"
    );
    assert_eq!(n.tags, ["shop"]);
    assert_eq!(n.issues, ["Image in a table not imported: photo.png"]);
}

#[test]
fn per_note_problems_are_reported_only_when_the_note_is_created() {
    let row = [note_text(&[("\u{FFFC}", att("IMG-1", "public.png"))])];
    let data = gz(&table_data(&[&row]));
    let mut parts = table_note();
    parts.push(("\n", plain()));
    parts.push(("\u{FFFC}", att("TBL-2", "com.apple.notes.table")));
    let (_d, s, _) = scan_with(&parts, |b| {
        let t = b.attachment("TBL-1", "com.apple.notes.table");
        b.set(t, "ZMERGEABLEDATA1", data);
        let img = b.attachment("IMG-1", "public.png");
        b.media(img, "photo.png", Some(PNG));
        let broken = b.attachment("TBL-2", "com.apple.notes.table");
        b.set(broken, "ZMERGEABLEDATA1", b"junk".to_vec());
    });
    let (_v, mut v) = vault();
    // What the app lists after a run: the scan's issues plus the writer's.
    let mut run = || {
        let mut session = session(&mut v);
        let outcome = session.write(&mut v, s.items[0].clone()).unwrap();
        let mut all = s.issues.clone();
        all.append(&mut session.issues);
        (outcome, all)
    };

    let (WriteOutcome::Created(meta), first) = run() else {
        panic!("not created");
    };
    let issue = |m: &str| waymark_core::import::ImportIssue {
        note_title: "Groceries".into(),
        message: m.into(),
        note_id: Some(meta.id.clone()),
    };
    assert_eq!(
        first,
        [
            issue("Image in a table not imported: photo.png"),
            issue("Table couldn't be converted"),
        ]
    );
    let (again, second) = run();
    assert!(matches!(again, WriteOutcome::AlreadyImported));
    assert_eq!(second, []);
}

#[test]
fn mp3_wav_and_aac_attachments_are_audio() {
    // ID3-tagged MP3, RIFF/WAVE, and AAC in ADTS frames.
    for (uti, file, bytes) in [
        ("public.mp3", "a.mp3", &b"ID3\x04\0\0\0\0\0\0"[..]),
        (
            "com.microsoft.waveform-audio",
            "a.wav",
            b"RIFF\x24\0\0\0WAVEfmt ",
        ),
        ("public.aac-audio", "a.aac", b"\xff\xf1\x50\x80\x01\x3f\xfc"),
    ] {
        let parts = objects(&[("REC-1", uti)]);
        let (_d, s, _) = scan_with(&parts, |b| {
            let rec = b.attachment("REC-1", uti);
            b.media(rec, file, Some(bytes));
        });
        assert_eq!(
            s.items[0].attachments[0].kind,
            AttachmentKind::Audio,
            "{uti}"
        );
        let (_v, mut v) = vault();
        let mut session = session(&mut v);
        let WriteOutcome::Created(meta) = session.write(&mut v, s.items[0].clone()).unwrap() else {
            panic!("not created");
        };
        assert_eq!(session.issues, [], "{uti}");
        let body = v.note(&meta.id).unwrap().1;
        assert!(body.contains("![Recording](wm-audio://"), "{uti}: {body}");
    }
}
