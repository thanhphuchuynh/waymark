use std::fs;
use std::path::{Path, PathBuf};

use waymark_core::import::*;
use waymark_core::{NewNote, NoteFilter, NoteMeta, Vault};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfixture";
const M4A: &[u8] = b"\0\0\0\x18ftypM4A fixture";

fn vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    (dir, v)
}

fn opts(root: Option<&str>) -> ImportOptions {
    ImportOptions {
        root_name: root.map(Into::into),
        keep_dates: true,
        include_trashed: false,
        commit_message: "import:applenotes".into(),
    }
}

fn item(source: &str, title: &str, folders: &[&str]) -> ImportItem {
    ImportItem {
        source: source.into(),
        title: title.into(),
        folder_path: folders.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn att(kind: AttachmentKind, name: &str, bytes: Option<&[u8]>) -> ImportAttachment {
    ImportAttachment {
        kind,
        name: name.into(),
        path: None,
        bytes: bytes.map(<[u8]>::to_vec),
    }
}

fn created(o: WriteOutcome) -> NoteMeta {
    match o {
        WriteOutcome::Created(m) => m,
        other => panic!("not created: {other:?}"),
    }
}

fn count(v: &Vault) -> usize {
    v.list_notes(&NoteFilter::default()).unwrap().len()
}

#[test]
fn write_creates_complete_notes_in_folder_tree() {
    let (_d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(Some("From Apple Notes"))).unwrap();
    let mut first = item("applenotes:1", "Deep", &["Work", "Q3"]);
    first.created_at = Some(1_000);
    first.updated_at = Some(2_000);
    first.pinned = true;
    first.tags = vec!["Plan".into()];
    let deep = created(s.write(&mut v, first).unwrap());
    let shallow = item("applenotes:2", "Shallow", &["Work"]);
    let shallow = created(s.write(&mut v, shallow).unwrap());

    let books = v.notebooks();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].name, "From Apple Notes");
    let work = &books[0].children[0];
    assert_eq!((work.name.as_str(), books[0].children.len()), ("Work", 1));
    assert_eq!(work.children[0].name, "Q3");
    assert_eq!(deep.notebook_id.as_ref(), Some(&work.children[0].id));
    assert_eq!(shallow.notebook_id.as_ref(), Some(&work.id));
    assert_eq!((deep.created_at, deep.updated_at), (1_000, 2_000));
    assert!(deep.pinned);
    assert_eq!(deep.tags, ["plan"]);
    assert_eq!(deep.source.as_deref(), Some("applenotes:1"));
}

#[test]
fn second_write_skips_already_imported() {
    let (_d, mut v) = vault();
    let items = [
        item("applenotes:1", "One", &[]),
        item("applenotes:2", "Two", &[]),
    ];
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let one = created(s.write(&mut v, items[0].clone()).unwrap());
    created(s.write(&mut v, items[1].clone()).unwrap());
    v.trash_note(&one.id).unwrap();
    v.empty_trash().unwrap();

    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    for i in items {
        let o = s.write(&mut v, i).unwrap();
        assert!(matches!(o, WriteOutcome::AlreadyImported), "{o:?}");
    }
    assert_eq!(count(&v), 1);
}

#[test]
fn attachments_become_links() {
    let (_d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let mut i = item("applenotes:1", "Media", &[]);
    i.body = "\u{FFFC}0\u{FFFC}\u{FFFC}1\u{FFFC}\n\u{FFFC}2\u{FFFC}".into();
    i.attachments = vec![
        att(AttachmentKind::Image, "p.png", Some(PNG)),
        att(AttachmentKind::Audio, "Memo [1]", Some(M4A)),
        att(
            AttachmentKind::Link("https://e.com/a_(b)".into()),
            "Site",
            None,
        ),
    ];
    let m = created(s.write(&mut v, i).unwrap());
    let body = v.note(&m.id).unwrap().1;
    let img = v.add_image(PNG).unwrap();
    let audio = v.add_media(M4A).unwrap().0;
    assert_eq!(
        body,
        format!("![](wm-img://{img})![Memo 1](wm-audio://{audio})\n[Site](<https://e.com/a_(b)>)")
    );
    assert!(s.issues.is_empty());
}

#[test]
fn missing_attachment_is_an_issue_not_a_failure() {
    let (d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let mut i = item("applenotes:1", "Trip", &[]);
    i.body = "before \u{FFFC}0\u{FFFC} after".into();
    let mut a = att(AttachmentKind::Image, "gone.png", None);
    a.path = Some(d.path().join("gone.png"));
    i.attachments = vec![a];
    let m = created(s.write(&mut v, i).unwrap());
    assert_eq!(v.note(&m.id).unwrap().1, "before  after");
    assert_eq!(s.issues.len(), 1);
    assert_eq!(s.issues[0].note_title, "Trip");
    assert_eq!(s.issues[0].note_id.as_ref(), Some(&m.id));
    assert_eq!(s.issues[0].message, "Image not found: gone.png");
}

#[test]
fn unsupported_attachment_listed() {
    let (_d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let mut i = item("applenotes:1", "Flat", &[]);
    i.body = "\u{FFFC}0\u{FFFC}\u{FFFC}1\u{FFFC}".into();
    i.attachments = vec![
        att(AttachmentKind::Unsupported("PDF".into()), "Lease.pdf", None),
        att(
            AttachmentKind::Image,
            "x.bmp",
            Some(b"BM not an image we take"),
        ),
    ];
    let m = created(s.write(&mut v, i).unwrap());
    assert_eq!(v.note(&m.id).unwrap().1, "");
    assert_eq!(s.issues[0].message, "PDF not imported: Lease.pdf");
    assert!(s.issues[1].message.starts_with("Image not imported: x.bmp"));
}

#[test]
fn options_control_dates_and_trash() {
    let (_d, mut v) = vault();
    let mut o = opts(Some("R"));
    o.keep_dates = false;
    let mut s = ImportSession::new(&mut v, o.clone()).unwrap();
    let mut i = item("applenotes:1", "Old", &[]);
    i.created_at = Some(1_000);
    assert!(created(s.write(&mut v, i).unwrap()).created_at > 1_000);

    let mut gone = item("applenotes:2", "Binned", &["Recently Deleted"]);
    gone.trashed = true;
    let out = s.write(&mut v, gone.clone()).unwrap();
    assert!(matches!(out, WriteOutcome::Failed(_)), "{out:?}");
    assert!(!v.was_imported("applenotes:2"));

    o.include_trashed = true;
    let mut s = ImportSession::new(&mut v, o).unwrap();
    let m = created(s.write(&mut v, gone).unwrap());
    assert!(m.trashed);
    assert_eq!(m.notebook_id, None);
    assert!(v.notebooks()[0].children.is_empty());
}

#[test]
fn top_level_merges_into_same_named_notebook() {
    let (_d, mut v) = vault();
    let work = v.create_notebook("Work", None).unwrap();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let m = created(
        s.write(&mut v, item("applenotes:1", "N", &["Work"]))
            .unwrap(),
    );
    assert_eq!(m.notebook_id.as_ref(), Some(&work));
    assert_eq!(v.notebooks().len(), 1);

    let root = v.create_notebook("From Apple Notes", None).unwrap();
    let mut s = ImportSession::new(&mut v, opts(Some("From Apple Notes"))).unwrap();
    let m = created(s.write(&mut v, item("applenotes:2", "M", &[])).unwrap());
    assert_eq!(m.notebook_id, Some(root));
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/md-export")
}

#[test]
fn folder_reader_front_matter_tags_images() {
    let (items, issues) = read_markdown_folder(&fixture(), "Vault").unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(items.len(), 2);
    let a = &items[0];
    assert_eq!(a.source, "folder:Vault/a.md");
    assert_eq!(a.title, "Alpha note");
    assert_eq!(a.tags, ["x", "y"]);
    assert_eq!(
        a.body,
        "```yaml\naliases:\n  - first\n```\n\nHello from a.\n"
    );
    assert!(a.folder_path.is_empty());
    assert!(a.created_at.is_some() && a.updated_at.is_some());
    let b = &items[1];
    assert_eq!(b.source, "folder:Vault/sub/b.md");
    assert_eq!(b.title, "b");
    assert_eq!(b.folder_path, ["sub"]);
    assert_eq!(b.tags, ["inline"]);
    assert_eq!(
        b.body,
        "B with a picture:\n\n\u{FFFC}0\u{FFFC}\n\n#inline tag, `#notatag`\n"
    );
    assert_eq!(b.attachments.len(), 1);
    assert_eq!(b.attachments[0].kind, AttachmentKind::Image);
    assert_eq!(b.attachments[0].path, Some(fixture().join("sub/img/p.png")));
}

#[test]
fn folder_reader_embeds_and_limits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    fs::write(dir.path().join("secret.png"), PNG).unwrap();
    w(".obsidian/x.md", b"no");
    w(".trash/x.md", b"no");
    w(".hidden.md", b"no");
    w("image.png.bak", b"no");
    w("bad.md", &[0xff, 0xfe, 0x00]);
    w("big.txt", &vec![b'a'; 10 * 1024 * 1024 + 1]);
    w("files/My Pic.png", PNG);
    w("files/Lease.pdf", b"%PDF");
    w(
        "n.markdown",
        b"---\r\ntags: one, \"two\"\r\n---\r\n![[My Pic.png|300]] ![a](files/My%20Pic.png \"t\")\n\
          ![[Lease.pdf]] ![[Other note]] ![out](../secret.png) ![w](https://e.com/a.png)\n\
          ```\n#no ![[My Pic.png]]\n```\n[x](#anchor) #2024 #C\xc3\xb4ng-vi\xe1\xbb\x87c\n",
    );
    w("rule.md", b"---\nnot front matter\n---\ntext");

    let (items, issues) = read_markdown_folder(&root, "F").unwrap();
    let titles: Vec<_> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["n", "rule"]);
    let mut skipped: Vec<_> = issues.iter().map(|i| i.note_title.as_str()).collect();
    skipped.sort();
    assert_eq!(skipped, ["bad.md", "big.txt"]);
    assert_eq!(items[1].body, "---\nnot front matter\n---\ntext");

    let n = &items[0];
    assert_eq!(n.tags, ["one", "two", "Công-việc"]);
    assert_eq!(
        n.body,
        "\u{FFFC}0\u{FFFC} \u{FFFC}1\u{FFFC}\n\
         \u{FFFC}2\u{FFFC} [[Other note]] \u{FFFC}3\u{FFFC} ![w](https://e.com/a.png)\n\
         ```\n#no ![[My Pic.png]]\n```\n[x](#anchor) #2024 #Công-việc\n"
    );
    let pic = Some(root.join("files/My Pic.png"));
    assert_eq!(n.attachments[0].path, pic);
    assert_eq!(n.attachments[1].path, pic);
    assert_eq!(
        n.attachments[2].kind,
        AttachmentKind::Unsupported("PDF".into())
    );
    assert_eq!(n.attachments[2].name, "Lease.pdf");
    // Never reaches outside the chosen folder.
    assert_eq!(n.attachments[3].path, None);
}

#[test]
fn preview_counts() {
    let (_d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    created(s.write(&mut v, item("applenotes:1", "Seen", &[])).unwrap());
    let mut a = item("applenotes:2", "A", &["Work", "Q3"]);
    a.tags = vec!["X".into(), "y".into()];
    a.attachments = vec![
        att(AttachmentKind::Image, "1", None),
        att(AttachmentKind::Image, "2", None),
        att(AttachmentKind::Audio, "3", None),
    ];
    let mut b = item("applenotes:3", "B", &["Work"]);
    b.tags = vec!["x".into()];
    let mut c = item("applenotes:4", "C", &["Bin"]);
    c.trashed = true;
    let items = [item("applenotes:1", "Seen", &[]), a, b, c];
    assert_eq!(
        preview(&v, &items, 5),
        ImportPreview {
            notes: 3,
            notebooks: 2,
            images: 2,
            recordings: 1,
            tags: 2,
            already_imported: 1,
            skipped_locked: 5,
            trashed_available: 1,
            possible_duplicates: 0,
        }
    );
}

#[test]
fn folder_preview_warns_about_possible_duplicates() {
    let (_d, mut v) = vault();
    let (items, _) = read_markdown_folder(&fixture(), "Vault").unwrap();
    v.create_complete_note(&NewNote {
        title: "Alpha note".into(),
        created_at: items[0].created_at,
        source: Some("applenotes:1".into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(preview(&v, &items, 0).possible_duplicates, 1);
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    created(s.write(&mut v, items[0].clone()).unwrap());
}

/// Reads one note `n.md` next to `files/{p.png,m.m4a,Lease.pdf,other.md}`.
fn read_note(body: &str) -> (tempfile::TempDir, ImportItem) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("files")).unwrap();
    for (name, bytes) in [
        ("p.png", PNG),
        ("m.m4a", M4A),
        ("Lease.pdf", b"%PDF"),
        ("other.md", b""),
    ] {
        fs::write(dir.path().join("files").join(name), bytes).unwrap();
    }
    fs::write(dir.path().join("n.md"), body).unwrap();
    let (items, issues) = read_markdown_folder(dir.path(), "F").unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    let n = items.into_iter().find(|i| i.title == "n").unwrap();
    (dir, n)
}

fn kinds(i: &ImportItem) -> Vec<(AttachmentKind, &str)> {
    let kind = |a: &ImportAttachment| a.kind.clone();
    i.attachments
        .iter()
        .map(|a| (kind(a), a.name.as_str()))
        .collect()
}

fn pdf() -> AttachmentKind {
    AttachmentKind::Unsupported("PDF".into())
}

#[test]
fn folder_reader_plain_links_to_local_files() {
    let (_d, n) = read_note(
        "[photo](files/p.png) [memo](<files/m.m4a> \"t\")\n\
         [the [signed] lease](files/Lease.pdf#page=2) [n](files/other.md) [gone](gone.pdf)\n\
         [[files/p.png]] `[c](files/p.png)`",
    );
    assert_eq!(
        n.body,
        "photo \u{FFFC}0\u{FFFC} memo \u{FFFC}1\u{FFFC}\n\
         [the [signed] lease](files/Lease.pdf#page=2) [n](files/other.md) [gone](gone.pdf)\n\
         [[files/p.png]] `[c](files/p.png)`"
    );
    assert_eq!(
        kinds(&n),
        [
            (AttachmentKind::Image, "p.png"),
            (AttachmentKind::Audio, "m.m4a"),
            (pdf(), "Lease.pdf"),
        ]
    );
    // The kept link still reports its file once written.
    let (_v, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    created(s.write(&mut v, n).unwrap());
    let messages: Vec<_> = s.issues.iter().map(|i| i.message.as_str()).collect();
    assert_eq!(messages, ["PDF not imported: Lease.pdf"]);
}

#[test]
fn folder_reader_link_around_an_image_keeps_both_visible() {
    let (_d, n) = read_note("[![t](files/p.png)](files/p.png)");
    assert_eq!(n.body, "[\u{FFFC}1\u{FFFC}](files/p.png)");
    assert_eq!(
        kinds(&n),
        [
            (AttachmentKind::Unsupported("Image".into()), "p.png"),
            (AttachmentKind::Image, "p.png"),
        ]
    );
}

#[test]
fn folder_reader_html_images() {
    let (_d, n) = read_note(
        "<img alt=\"a>b\" src=\"files/p.png\" width=3> <IMG\n  src='gone.png'/>\n\
         <img src=\"https://e.com/p.png\"> <imgx src=\"files/p.png\">",
    );
    assert_eq!(
        n.body,
        "\u{FFFC}0\u{FFFC} \u{FFFC}1\u{FFFC}\n\
         <img src=\"https://e.com/p.png\"> <imgx src=\"files/p.png\">"
    );
    assert_eq!(n.attachments[0].kind, AttachmentKind::Image);
    assert!(n.attachments[0].path.is_some());
    assert_eq!(n.attachments[1].path, None);
}

#[test]
fn folder_reader_reference_style() {
    let (_d, n) = read_note(
        "![a][Pic] ![pic][] ![pic] [lease][l] ![w][web] ![x][nope]\n\n\
         [pic]: files/p.png \"t\"\n  [l]: <files/Lease.pdf>\n[web]: https://e.com/p.png\n",
    );
    assert_eq!(
        n.body,
        "\u{FFFC}0\u{FFFC} \u{FFFC}1\u{FFFC} \u{FFFC}2\u{FFFC} [lease][l] ![w][web] ![x][nope]\n\n\
         [pic]: files/p.png \"t\"\n  [l]: <files/Lease.pdf>\n[web]: https://e.com/p.png\n"
    );
    assert_eq!(kinds(&n).len(), 4);
    assert_eq!(kinds(&n)[3], (pdf(), "Lease.pdf"));
}

#[test]
fn folder_reader_leaves_urls_alone() {
    let body = "[m](mailto:p.png) [n](applenotes:note/p.png) [h](HTTPS://e.com/Lease.pdf) \
                ![f](file:///p.png)";
    let (_d, n) = read_note(body);
    assert_eq!(n.body, body);
    assert!(n.attachments.is_empty());
}

#[test]
fn folder_reader_bangs_and_bracketed_prose() {
    // `!` before ordinary text, and a `[x]: …` line that is prose rather than a definition.
    let (_d, n) =
        read_note("Wow! Xin chào!é !]\n\n[Note]: see [the lease](files/Lease.pdf) #todo\n");
    assert_eq!(
        n.body,
        "Wow! Xin chào!é !]\n\n[Note]: see [the lease](files/Lease.pdf) #todo\n"
    );
    assert_eq!(kinds(&n), [(pdf(), "Lease.pdf")]);
    assert_eq!(n.tags, ["todo"]);
}

#[test]
fn folder_reader_link_labels_survive() {
    let (_d, n) = read_note(
        "See [the signed floor plan](files/p.png). [](files/p.png)\n\
         [<img src=\"files/p.png\">](files/p.png)",
    );
    assert_eq!(
        n.body,
        "See the signed floor plan \u{FFFC}0\u{FFFC}. \u{FFFC}1\u{FFFC}\n\
         [\u{FFFC}3\u{FFFC}](files/p.png)"
    );
}
