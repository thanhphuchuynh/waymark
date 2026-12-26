use std::fs;
use std::path::{Path, PathBuf};

use loro::{ExportMode, LoroDoc};
use waymark_core::import::*;
use waymark_core::{
    MediaKind, NewNote, NoteDoc, NoteFilter, NoteMeta, Notebook, Status, TextChange, Vault,
};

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
        commit_message: "import:applenotes".into(),
        ..Default::default()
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
        original: String::new(),
        alt: String::new(),
        remote: None,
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

/// It would stand at the top of the list as "Just now" until then.
#[test]
fn a_date_in_the_future_is_today() {
    let (_d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let mut note = item("folder:a.md", "a", &[]);
    (note.created_at, note.updated_at) = (Some(1_000), Some(4_070_908_800_000)); // 2099
    let a = created(s.write(&mut v, note.clone()).unwrap());
    let now = waymark_core::now_ms();
    assert_eq!(a.created_at, 1_000);
    assert!((now - 60_000..=now).contains(&a.updated_at), "{a:?}");
    (note.source, note.created_at) = ("folder:b.md".into(), note.updated_at);
    let b = created(s.write(&mut v, note).unwrap());
    assert!(b.created_at <= waymark_core::now_ms(), "{b:?}");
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
    let found = read_markdown_folder(&fixture()).unwrap();
    assert_eq!((found.trashed, found.tag_colors.len()), (0, 0));
    assert_eq!(found.root_name, "From md-export");
    assert_eq!(found.commit_message, "import:folder");
    let Found { items, issues, .. } = found;
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(items.len(), 2);
    let a = &items[0];
    assert_eq!(a.source, "folder:md-export/a.md");
    assert_eq!(a.title, "Alpha note");
    assert_eq!(a.tags, ["x", "y"]);
    assert_eq!(
        a.body,
        "```yaml\naliases:\n  - first\n```\n\nHello from a.\n"
    );
    assert!(a.folder_path.is_empty());
    assert!(a.created_at.is_some() && a.updated_at.is_some());
    let b = &items[1];
    assert_eq!(b.source, "folder:md-export/sub/b.md");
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

    let Found { items, issues, .. } = read_markdown_folder(&root).unwrap();
    let titles: Vec<_> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["n", "rule"]);
    let mut skipped: Vec<_> = issues.iter().map(|i| i.note_title.as_str()).collect();
    skipped.sort();
    assert_eq!(skipped, ["bad.md", "big.txt", "root"]); // and `image.png.bak`
    assert_eq!(items[1].body, "---\nnot front matter\n---\ntext");

    let n = &items[0];
    assert_eq!(n.tags, ["one", "two", "Công-việc"]);
    assert_eq!(
        n.body,
        "\u{FFFC}0\u{FFFC} \u{FFFC}1\u{FFFC}\n\
         \u{FFFC}2\u{FFFC} ![[Other note]] \u{FFFC}3\u{FFFC} ![w](https://e.com/a.png)\n\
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
        att(AttachmentKind::Audio, "gone", None),
        att(AttachmentKind::Image, "gone", None),
    ];
    a.attachments[0].path = Some("1.png".into());
    a.attachments[1].remote = Some("file:2".into());
    a.attachments[2].path = Some("3.m4a".into());
    let mut b = item("applenotes:3", "B", &["Work"]);
    b.tags = vec!["x".into()];
    // The same ones again.
    b.attachments = a.attachments.clone();
    let mut c = item("applenotes:4", "C", &["Bin"]);
    c.trashed = true;
    let items = [item("applenotes:1", "Seen", &[]), a, b, c];
    assert_eq!(
        preview(&mut v, &items, 5).unwrap(),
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
    let items = read_markdown_folder(&fixture()).unwrap().items;
    v.create_complete_note(&NewNote {
        title: "Alpha note".into(),
        created_at: items[0].created_at,
        source: Some("applenotes:1".into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(preview(&mut v, &items, 0).unwrap().possible_duplicates, 1);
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
    let Found { items, issues, .. } = read_markdown_folder(dir.path()).unwrap();
    // The files that `body` has no link to are counted in one.
    let mut others = issues.iter().map(|i| i.message.as_str());
    let counted = |m: &str| m.starts_with("Not imported: ");
    assert!(others.all(counted), "{issues:?}");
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

/// The app dying: nothing held in memory is written.
fn crash(v: Vault) {
    std::mem::forget(v);
}

fn write(v: &mut Vault, i: ImportItem) -> WriteOutcome {
    let mut s = ImportSession::new(v, opts(None)).unwrap();
    s.write(v, i).unwrap()
}

/// Writes a note whose body is `body`: its text once written, and what there is to check.
fn written(body: &str, attachments: Vec<ImportAttachment>) -> (String, Vec<String>) {
    let (_d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let mut i = item("inkdrop:1", "N", &[]);
    i.body = body.into();
    i.attachments = attachments;
    let m = created(s.write(&mut v, i).unwrap());
    let issues = s.issues.into_iter().map(|i| i.message).collect();
    (v.note(&m.id).unwrap().1, issues)
}

fn from(original: &str, a: ImportAttachment) -> ImportAttachment {
    ImportAttachment {
        original: original.into(),
        ..a
    }
}

#[test]
fn the_imported_set_is_saved_once_per_flush() {
    let (d, mut v) = vault();
    v.create_notebook("Any", None).unwrap();
    let workspace = || fs::read(d.path().join("workspace.loro")).unwrap();
    let before = workspace();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    for n in 0..50 {
        created(
            s.write(&mut v, item(&format!("inkdrop:{n}"), "N", &[]))
                .unwrap(),
        );
    }
    assert!(workspace() == before, "saved again");
    assert!(v.has_unsaved());
    v.flush().unwrap();
    assert!(!v.has_unsaved());
    crash(v);
    let v = Vault::open(d.path()).unwrap();
    assert_eq!(count(&v), 50);
    assert!((0..50).all(|n| v.was_imported(&format!("inkdrop:{n}"))));
}

/// Beside an import the timer writes what is typed at once, and the set every few seconds.
#[test]
fn the_timer_doesnt_save_the_imported_set_each_time() {
    let (d, mut v) = vault();
    let typed = v.create_note(None).unwrap().id;
    let read = |file: &str| fs::read(d.path().join(file)).unwrap();
    v.create_notebook("Any", None).unwrap();
    let now = waymark_core::now_ms();
    let before = read("workspace.loro");

    write(&mut v, item("inkdrop:1", "N", &[]));
    v.set_title(&typed, "Typed").unwrap();
    v.set_now_for_tests(Some(now + 1_000));
    v.flush_on_timer().unwrap();
    assert!(read("workspace.loro") == before, "saved for one note");
    assert!(v.has_unsaved());
    let saved = NoteDoc::from_snapshot(&read(&format!("notes/{typed}.loro"))).unwrap();
    assert_eq!(saved.meta().title, "Typed");

    v.set_now_for_tests(Some(now + 6_000));
    v.flush_on_timer().unwrap();
    assert!(!v.has_unsaved());
    let after = read("workspace.loro");
    assert!(after != before);

    // The clock was set back.
    write(&mut v, item("inkdrop:2", "N", &[]));
    v.set_now_for_tests(Some(now - 3_600_000));
    v.flush_on_timer().unwrap();
    assert!(read("workspace.loro") != after && !v.has_unsaved());
}

#[test]
fn a_crash_before_the_flush_makes_no_duplicates() {
    let (d, mut v) = vault();
    let items: Vec<_> = (0..3)
        .map(|n| item(&format!("inkdrop:{n}"), "N", &["Work"]))
        .collect();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    for i in &items {
        created(s.write(&mut v, i.clone()).unwrap());
    }
    crash(v);

    let mut v = Vault::open(d.path()).unwrap();
    assert!(!v.was_imported("inkdrop:0"), "saved before the flush");
    assert_eq!(preview(&mut v, &items, 0).unwrap().already_imported, 3);
    crash(v);
    // Without a preview too.
    let mut v = Vault::open(d.path()).unwrap();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    for i in items {
        let o = s.write(&mut v, i).unwrap();
        assert!(matches!(o, WriteOutcome::AlreadyImported), "{o:?}");
    }
    assert_eq!(count(&v), 3);
}

#[test]
fn a_note_deleted_for_good_stays_away() {
    for crashed in [false, true] {
        let (d, mut v) = vault();
        let m = created(write(&mut v, item("inkdrop:1", "N", &[])));
        if crashed {
            // The set wasn't saved, and the note that says where it came from goes.
            crash(v);
            v = Vault::open(d.path()).unwrap();
        }
        v.trash_note(&m.id).unwrap();
        v.empty_trash().unwrap();
        drop(v);
        let mut v = Vault::open(d.path()).unwrap();
        let o = write(&mut v, item("inkdrop:1", "N", &[]));
        assert!(
            matches!(o, WriteOutcome::AlreadyImported),
            "crashed: {crashed}, {o:?}"
        );
        assert_eq!(count(&v), 0);
    }
}

/// v0.1.0 kept a source id as it came: `Café` from a Mac is one character longer than elsewhere.
#[test]
fn ids_kept_by_v0_1_0_stay_known() {
    let (mac, typed) = ("folder:Cafe\u{301}/a.md", "folder:Café/a.md");
    // The folder's name in one form, the file's in the other.
    let (mixed, plain) = ("folder:Café/e\u{301}.md", "folder:Café/é.md");
    let (d, mut v) = vault();
    v.create_notebook("Any", None).unwrap();
    drop(v);
    // Of notes that were deleted for good: the set is all that knows them.
    let file = d.path().join("workspace.loro");
    let old = LoroDoc::from_snapshot(&fs::read(&file).unwrap()).unwrap();
    for id in [mac, mixed] {
        old.get_map("imported_sources").insert(id, true).unwrap();
    }
    fs::write(&file, old.export(ExportMode::Snapshot).unwrap()).unwrap();

    let mut v = Vault::open(d.path()).unwrap();
    let items = [mac, typed, mixed, plain].map(|id| item(id, "a", &[]));
    assert_eq!(preview(&mut v, &items, 0).unwrap().already_imported, 4);
    for i in items {
        let o = write(&mut v, i);
        assert!(matches!(o, WriteOutcome::AlreadyImported), "{o:?}");
    }
    assert_eq!(count(&v), 0);
}

#[test]
fn other_sources_ids_stay_as_they_are() {
    let (_d, mut v) = vault();
    let ids = [
        "applenotes:x-coredata://8A1B/ICNote/p12",
        "inkdrop:note:4E5hXHtrB",
    ];
    for id in ids {
        created(write(&mut v, item(id, "N", &[])));
        assert!(v.was_imported(id));
    }
    assert!(v.imported_sources().iter().eq(ids));
}

#[test]
fn a_missing_file_keeps_its_link() {
    let gone = att(AttachmentKind::Image, "gone.png", None);
    let body = "a \u{FFFC}0\u{FFFC} b";
    let (kept, issues) = written(body, vec![from("![x](gone.png)", gone.clone())]);
    assert_eq!(kept, "a ![x](gone.png) b");
    assert_eq!(issues, ["Image not found: gone.png"]);
    // Apple Notes has no link to keep.
    let (kept, issues) = written(body, vec![gone]);
    assert_eq!((kept.as_str(), issues.len()), ("a  b", 1));
}

#[test]
fn a_refused_file_keeps_its_link() {
    let mut big = PNG.to_vec();
    big.resize(21 * 1024 * 1024, 0);
    let (kept, issues) = written(
        "\u{FFFC}0\u{FFFC} \u{FFFC}1\u{FFFC} \u{FFFC}2\u{FFFC}",
        vec![
            from(
                "![[big.png]]",
                att(AttachmentKind::Image, "big.png", Some(&big)),
            ),
            from(
                "<img src=\"text.png\">",
                att(AttachmentKind::Image, "text.png", Some(b"only text")),
            ),
            from(
                "![[Lease.pdf]]",
                att(AttachmentKind::Unsupported("PDF".into()), "Lease.pdf", None),
            ),
        ],
    );
    assert_eq!(kept, "![[big.png]] <img src=\"text.png\"> ![[Lease.pdf]]");
    assert_eq!(issues.len(), 3, "{issues:?}");
    assert!(issues[0].contains("big.png") && issues[0].contains("20 MB"));
    assert!(issues[1].contains("text.png"));
    assert_eq!(issues[2], "PDF not imported: Lease.pdf");
}

/// A folder that can't be written stands in for a full disk.
#[cfg(unix)]
#[test]
fn a_full_disk_stops_the_import() {
    use std::os::unix::fs::PermissionsExt;
    // At the image, at the note, and at the workspace: the notebooks and the new tag.
    for full in ["images", "notes", "."] {
        let (d, mut v) = vault();
        let dir = d.path().join(full);
        fs::create_dir_all(&dir).unwrap();
        let allow = |mode| fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
        let mut i = item("inkdrop:1", "N", &["Work"]);
        i.tags = vec!["new".into()];
        i.body = "\u{FFFC}0\u{FFFC}".into();
        i.attachments = vec![from(
            "![](p.png)",
            att(AttachmentKind::Image, "p.png", Some(PNG)),
        )];
        let mut s = ImportSession::new(&mut v, opts(Some("From notes"))).unwrap();
        allow(0o555);
        let stopped = s.write(&mut v, i.clone());
        // The timer tries what waits, if anything does, and nothing of this note does.
        let _ = v.flush_on_timer();
        allow(0o755);
        assert!(
            matches!(stopped, Err(waymark_core::Error::Io(_))),
            "{full}: {stopped:?}"
        );
        let files = || fs::read_dir(d.path().join("notes")).unwrap().count();
        assert_eq!((count(&v), files()), (0, 0), "{full}");
        assert!(!v.was_imported("inkdrop:1"));
        assert!(s.issues.is_empty());
        v.flush().unwrap();
        assert!(!v.has_unsaved());
        assert_eq!((count(&v), files()), (0, 0), "{full}: it came back");
        // The next run starts with it, also after Waymark was opened again.
        crash(v);
        let mut v = Vault::open(d.path()).unwrap();
        let mut s = ImportSession::new(&mut v, opts(Some("From notes"))).unwrap();
        let m = created(s.write(&mut v, i).unwrap());
        assert!(v.note(&m.id).unwrap().1.contains("wm-img://"));
        let books = v.notebooks();
        assert_eq!((books.len(), books[0].children.len()), (1, 1), "{full}");
        assert_eq!((count(&v), files()), (1, 1), "{full}");
    }
}

#[test]
fn placeholders_in_kept_text_are_text() {
    let (body, _) = written(
        "\u{FFFC}0\u{FFFC} \u{FFFC}1\u{FFFC} \u{FFFC}7\u{FFFC} \u{FFFC}",
        vec![
            from(
                "![\u{FFFC}1\u{FFFC}](gone.png)",
                att(AttachmentKind::Image, "gone.png", None),
            ),
            att(AttachmentKind::Link("https://e.com".into()), "Site", None),
        ],
    );
    // Nor is what looks like a marker, but names no attachment.
    assert_eq!(
        body,
        "![\u{FFFC}1\u{FFFC}](gone.png) [Site](https://e.com) \u{FFFC}7\u{FFFC} \u{FFFC}"
    );
}

#[test]
fn alt_text_is_kept() {
    let (_d, mut v) = vault();
    let img = v.add_image(PNG).unwrap();
    let audio = v.add_media(M4A).unwrap().0;
    let alt = |alt: &str, a: ImportAttachment| ImportAttachment {
        alt: alt.into(),
        ..a
    };
    let png = || att(AttachmentKind::Image, "p.png", Some(PNG));
    let stored = |kind, hash: &str| att(AttachmentKind::Stored(kind, hash.into()), "s", None);
    for (a, want) in [
        (alt("A map", png()), format!("![A map](wm-img://{img})")),
        (
            alt("A [big]\n map", png()),
            format!("![A big map](wm-img://{img})"),
        ),
        // A backslash at the end would take the bracket for itself.
        (
            alt("see \\[1\\]", png()),
            format!("![see \\1](wm-img://{img})"),
        ),
        (
            alt("Talk", att(AttachmentKind::Audio, "m.m4a", Some(M4A))),
            format!("![Talk](wm-audio://{audio})"),
        ),
        (
            alt("A map", stored(MediaKind::Image, &img)),
            format!("![A map](wm-img://{img})"),
        ),
        (
            stored(MediaKind::Audio, &audio),
            format!("![s](wm-audio://{audio})"),
        ),
    ] {
        let (body, issues) = written("\u{FFFC}0\u{FFFC}", vec![a]);
        assert_eq!(body, want);
        assert!(issues.is_empty(), "{issues:?}");
    }
}

#[test]
fn status_and_tag_colours_come_across() {
    let (d, mut v) = vault();
    v.set_tag_color("work", "#111111").unwrap();
    let mut o = opts(None);
    o.tag_colors = [("Work", "#222222"), ("Home", "#333333"), ("x", "#444444")]
        .map(|(t, c)| (t.to_string(), c.to_string()))
        .into();
    let mut s = ImportSession::new(&mut v, o).unwrap();
    let mut i = item("inkdrop:1", "N", &[]);
    i.status = Some(Status::OnHold);
    i.tags = vec!["Work".into(), "Home ".into()];
    let m = created(s.write(&mut v, i).unwrap());
    assert_eq!(m.status, Some(Status::OnHold));
    drop(v);
    let v = Vault::open(d.path()).unwrap();
    let tags = v.tags();
    let tags: Vec<_> = (tags.iter())
        .map(|t| (t.name.as_str(), t.color.as_str()))
        .collect();
    assert_eq!(tags, [("home", "#333333"), ("work", "#111111")]);
}

#[test]
fn notebooks_match_in_any_case() {
    let (_d, mut v) = vault();
    let work = v.create_notebook("Work", None).unwrap();
    let sub = v.create_notebook("Công việc", Some(&work)).unwrap();
    let m = created(write(&mut v, item("inkdrop:1", "N", &["work"])));
    assert_eq!(m.notebook_id.as_ref(), Some(&work));
    // As a Mac's file name spells it.
    let m = created(write(
        &mut v,
        item(
            "inkdrop:2",
            "N",
            &["WORK", "Co\u{302}ng vie\u{323}\u{302}c"],
        ),
    ));
    assert_eq!(m.notebook_id, Some(sub));
    assert_eq!(v.notebooks().len(), 1);

    let (_d, mut v) = vault();
    let work = v.create_notebook("Work", None).unwrap();
    v.set_notebook_personal(&work, true).unwrap();
    let m = created(write(&mut v, item("inkdrop:1", "N", &["work"])));
    assert_eq!(m.notebook_id, Some(work));
    assert!(v.hidden_from_agents(&m));
}

/// The app keeps an open and a Personal notebook of one name apart, and agents read the open one.
#[test]
fn a_folder_goes_into_the_notebook_of_its_exact_name_else_the_personal_one() {
    // The notebooks in order, `true` for Personal; the one the folder "Work" goes into.
    type Case = (&'static [(&'static str, bool)], usize);
    let cases: [Case; 5] = [
        (&[("work", false), ("Work", true)], 1),
        (&[("WORK", true), ("Work", false)], 1),
        (&[("work", false), ("WORK", true)], 1),
        (&[("Work", false), ("Work", true)], 1),
        (&[("work", false), ("WORK", false)], 0),
    ];
    for (names, wanted) in cases {
        let (_d, mut v) = vault();
        let mut ids = vec![];
        for &(name, personal) in names {
            let id = v.create_notebook(name, None).unwrap();
            v.set_notebook_personal(&id, personal).unwrap();
            ids.push(id);
        }
        let m = created(write(&mut v, item("folder:1", "N", &["Work"])));
        assert_eq!(m.notebook_id.as_ref(), Some(&ids[wanted]), "{names:?}");
        assert_eq!(v.hidden_from_agents(&m), names[wanted].1, "{names:?}");
        assert_eq!(v.notebooks().len(), 2, "{names:?}");
    }
}

/// Every other note of the import was going there too. The next run makes it again.
#[test]
fn a_notebook_deleted_meanwhile_stops_the_import() {
    let (_d, mut v) = vault();
    let given = v.create_notebook("Given", None).unwrap();
    let mut o = opts(None);
    o.notebook_id = Some(given.clone());
    let mut into_given = ImportSession::new(&mut v, o).unwrap();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let first = created(s.write(&mut v, item("folder:1", "A", &["Work"])).unwrap());
    v.delete_notebook(&first.notebook_id.unwrap()).unwrap();
    v.delete_notebook(&given).unwrap();
    let before = v.notebooks();
    for (given, folders) in [
        (false, &["Work"][..]),
        (false, &["Work", "Sub"]),
        (true, &[]),
        (true, &["Sub"]),
    ] {
        let s = if given { &mut into_given } else { &mut s };
        let stopped = s.write(&mut v, item("folder:2", "B", folders));
        assert_eq!(
            stopped.unwrap_err().to_string(),
            "not found: the notebook for these notes is no longer there",
            "{folders:?}"
        );
    }
    assert_eq!(v.notebooks(), before);
    assert!(!v.was_imported("folder:2"));
    created(write(&mut v, item("folder:2", "B", &["Work"])));
}

#[test]
fn loose_items_repeat_and_go_to_the_given_notebook() {
    let (_d, mut v) = vault();
    let inbox = v.create_notebook("Drop here", None).unwrap();
    let mut o = opts(None);
    o.notebook_id = Some(inbox.clone());
    let mut s = ImportSession::new(&mut v, o).unwrap();
    for _ in 0..2 {
        let m = created(s.write(&mut v, item("", "Loose", &[])).unwrap());
        assert_eq!((m.notebook_id.as_ref(), m.source), (Some(&inbox), None));
    }
    // A folder of theirs goes in it too.
    let m = created(s.write(&mut v, item("", "Loose", &["Sub"])).unwrap());
    let books = v.notebooks();
    assert_eq!(m.notebook_id.as_ref(), Some(&books[0].children[0].id));
    assert_eq!((count(&v), books.len()), (3, 1));
    assert!(v.imported_sources().is_empty());
}

#[test]
fn possible_duplicates_for_every_source() {
    let (_d, mut v) = vault();
    let day = 24 * 3600 * 1000;
    for title in ["Plan", "Café"] {
        v.create_complete_note(&NewNote {
            title: title.into(),
            created_at: Some(10 * day),
            ..Default::default()
        })
        .unwrap();
    }
    let at = |source: &str, title: &str, created: i64| ImportItem {
        created_at: Some(created),
        ..item(source, title, &[])
    };
    let items = [
        at("inkdrop:1", "Plan", 10 * day + 5000),
        at("inkdrop:2", "Plan", 11 * day),
        at("inkdrop:3", "Other", 10 * day),
        at("inkdrop:4", "Cafe\u{301}", 10 * day), // as a Mac names its file
    ];
    let p = preview(&mut v, &items, 0).unwrap();
    assert_eq!((p.notes, p.possible_duplicates), (4, 2));
}

const DAY: i64 = 24 * 3600 * 1000;

/// A file of a vault called "Notes".
fn todo(text: &str, day: i64) -> ImportItem {
    ImportItem {
        body: text.into(),
        created_at: Some(day * DAY),
        ..item("obsidian:Notes/Todo.md", "Todo", &[])
    }
}

/// Two folders of one name have the same source ids: nobody would hear of the second's note.
#[test]
fn a_note_from_another_folder_of_one_name_is_listed() {
    let (_d, mut v) = vault();
    let here = created(write(&mut v, todo("shopping", 10))).id;
    let picture = ImportItem {
        attachments: vec![att(AttachmentKind::Image, "a.png", Some(PNG))],
        ..todo("\u{FFFC}0\u{FFFC}", 20)
    };
    let as_a_folder = ImportItem {
        source: "folder:Notes/Todo.md".into(),
        ..todo("eight years of ideas", 10)
    };
    let as_a_folder = ImportItem {
        created_at: Some(10 * DAY + 5_000), // the day's note, in both
        ..as_a_folder
    };
    for other in [todo("eight years of ideas", 20), picture, as_a_folder] {
        let new = item("obsidian:Notes/Other.md", "Other", &[]);
        let listed = look_alikes(&mut v, &[other, new]).unwrap();
        let [one] = &listed[..] else {
            panic!("{listed:?}")
        };
        assert_eq!(one.note_title, "Todo");
        assert_eq!(one.note_id.as_ref(), Some(&here));
        assert_eq!(
            one.message,
            "Not imported: a note from “Notes/Todo.md” is already here, with another date and \
             text. If you changed the file since, that is all: a note already here isn't updated. \
             If this is another folder of the same name, rename it and import it again."
        );
    }
}

#[test]
fn a_note_that_changed_since_its_import_isnt_listed() {
    let none = |v: &mut Vault, i: ImportItem, what: &str| {
        let listed = look_alikes(v, &[i]).unwrap();
        assert!(listed.is_empty(), "{what}: {listed:?}");
    };
    let (_d, mut v) = vault();
    let id = created(write(&mut v, todo("shopping", 10))).id;
    none(&mut v, todo("shopping, done", 10), "edited at the source");
    none(&mut v, todo("shopping", 20), "copied without its dates");
    let more = TextChange {
        from: 8,
        to: 8,
        insert: ", and more".into(),
    };
    v.apply_edit(&id, &[more]).unwrap();
    none(&mut v, todo("shopping", 10), "edited in Waymark");
    let other = || todo("eight years of ideas", 20);
    assert_eq!(look_alikes(&mut v, &[other()]).unwrap().len(), 1);
    // Imported on two computers before they synced.
    let twice = NewNote {
        created_at: Some(20 * DAY),
        source: Some("folder:Notes/Todo.md".into()),
        ..Default::default()
    };
    let twice = v.create_complete_note(&twice).unwrap().id;
    none(&mut v, other(), "one of two");
    v.trash_note(&twice).unwrap();
    assert_eq!(look_alikes(&mut v, &[other()]).unwrap().len(), 1);

    v.set_up_lock("open sesame", None, None).unwrap();
    v.lock_note(&id).unwrap();
    none(&mut v, other(), "locked");
    v.remove_lock(&id).unwrap();
    v.trash_note(&id).unwrap();
    none(&mut v, other(), "in the Trash");
    v.empty_trash().unwrap();
    none(&mut v, other(), "deleted for good");

    // The import's own date says nothing about the file.
    let (_d, mut v) = vault();
    let mut s = ImportSession::new(&mut v, ImportOptions::default()).unwrap();
    created(s.write(&mut v, todo("shopping", 10)).unwrap());
    none(&mut v, other(), "imported without dates");
    // An id that no second source can have.
    let of = |text: &str, day| ImportItem {
        source: "inkdrop:note:4E5hXHtrB".into(),
        ..todo(text, day)
    };
    created(write(&mut v, of("shopping", 10)));
    none(&mut v, of("eight years of ideas", 20), "Inkdrop");
}

#[test]
fn many_notes_from_another_folder_are_one_line() {
    let (_d, mut v) = vault();
    let files = |text: &str, day| -> Vec<ImportItem> {
        let one = |n| ImportItem {
            source: format!("folder:Notes/{n}.md"),
            ..todo(text, day)
        };
        (0..11).map(one).collect()
    };
    for i in files("a", 10) {
        created(write(&mut v, i));
    }
    let mut other = files("b", 20);
    let listed = look_alikes(&mut v, &other).unwrap();
    let [one] = &listed[..] else {
        panic!("{listed:?}")
    };
    assert_eq!((one.note_title.as_str(), &one.note_id), ("Notes", &None));
    assert_eq!(
        one.message,
        "Not imported: 11 files. Notes from files of the same names are already here, with other \
         dates and texts. If you changed the files since, that is all: notes already here aren't \
         updated. If this is another folder of the same name, rename it and import it again."
    );
    other.pop();
    assert_eq!(look_alikes(&mut v, &other).unwrap().len(), 10);
}

#[test]
fn the_log_lists_everything_to_check() {
    let (_d, mut v) = vault();
    // Already the next day where the person is.
    v.set_time_zone("Asia/Ho_Chi_Minh").unwrap();
    v.set_now_for_tests(Some(1_798_228_800_000)); // 2026-12-25 20:00 UTC
    let issue = |title: &str, note_id: Option<&String>| ImportIssue {
        note_title: title.into(),
        message: "Image not found: a.png".into(),
        note_id: note_id.cloned(),
    };
    let open = v.create_note(None).unwrap().id;
    let issues = [issue("Plan", Some(&open)), issue("Two\nlines", None)];
    let log = write_log(&mut v, 2, &issues).unwrap();
    assert_eq!(log.title, "Import log 2026-12-26");
    assert_eq!((log.notebook_id.as_ref(), log.source), (None, None));
    assert_eq!(
        v.note(&log.id).unwrap().1,
        "Imported 2 notes\n\n## Things to check\n\n\
         - Plan: Image not found: a.png\n- Two lines: Image not found: a.png\n"
    );
    let log = write_log(&mut v, 1, &[]).unwrap();
    assert_eq!(v.note(&log.id).unwrap().1, "Imported 1 note\n");

    let many: Vec<_> = (0..2003).map(|n| issue(&format!("N{n}"), None)).collect();
    let log = write_log(&mut v, 0, &many).unwrap();
    let body = v.note(&log.id).unwrap().1;
    assert_eq!(body.matches("\n- N").count(), 2000);
    assert!(body.contains("- N1999: ") && body.ends_with("\nand 3 more\n"));

    // It names a private note, one past the last line written, so it is private itself.
    let home = v.create_notebook("Home", None).unwrap();
    v.set_notebook_personal(&home, true).unwrap();
    let secret = v.create_note(Some(&home)).unwrap().id;
    let mut some = many;
    some.push(issue("Secret", Some(&secret)));
    for issues in [&some[..], &some[2003..]] {
        let log = write_log(&mut v, 1, issues).unwrap();
        let books = v.notebooks();
        let home = |b: &&Notebook| b.name == "Personal" && b.personal;
        let personal = books.iter().find(home).unwrap();
        assert_eq!(log.notebook_id.as_ref(), Some(&personal.id));
        assert!(v.hidden_from_agents(&log));
    }
}

/// Agents read what is in Inbox: the log is only there when all it names is known to be open.
#[test]
fn a_log_that_may_name_a_private_note_is_private() {
    let issue = |note_id: Option<&String>| ImportIssue {
        note_title: "2019 diary.md".into(),
        message: "Skipped: the file isn't UTF-8 text".into(),
        note_id: note_id.cloned(),
    };
    let hidden = |v: &mut Vault, issues: &[ImportIssue]| {
        let log = write_log(v, 1, issues).unwrap();
        v.hidden_from_agents(&log)
    };
    let (_d, mut v) = vault();
    let open = v.create_note(None).unwrap().id;
    let locked = v.create_note(None).unwrap().id;
    let gone = v.create_note(None).unwrap().id;
    assert!(!hidden(&mut v, &[issue(None)]), "nothing here is Personal");

    let journal = v.create_notebook("Journal", None).unwrap();
    v.set_notebook_personal(&journal, true).unwrap();
    assert!(!hidden(&mut v, &[]));
    assert!(!hidden(&mut v, &[issue(Some(&open))]));
    // A file that was skipped, or a note that wasn't made: it may have been for Personal.
    assert!(hidden(&mut v, &[issue(Some(&open)), issue(None)]));
    v.set_up_lock("correct horse", None, None).unwrap();
    v.lock_note(&locked).unwrap();
    assert!(hidden(&mut v, &[issue(Some(&locked))]));
    v.trash_note(&gone).unwrap();
    v.empty_trash().unwrap();
    assert!(hidden(&mut v, &[issue(Some(&gone))]));

    // The only Personal notebook was deleted during the import: what it held is in the Trash.
    let (_d, mut v) = vault();
    let journal = v.create_notebook("Journal", None).unwrap();
    v.set_notebook_personal(&journal, true).unwrap();
    v.create_note(Some(&journal)).unwrap();
    v.delete_notebook(&journal).unwrap();
    assert!(hidden(&mut v, &[issue(None)]));
}

#[test]
fn issues_and_previews_cross_to_the_app() {
    let issue = ImportIssue {
        note_title: "Plan".into(),
        message: "m".into(),
        note_id: None,
    };
    let json = serde_json::to_string(&issue).unwrap();
    assert_eq!(json, r#"{"noteTitle":"Plan","message":"m","noteId":null}"#);
    assert_eq!(serde_json::from_str::<ImportIssue>(&json).unwrap(), issue);
    let json = serde_json::to_value(ImportPreview::default()).unwrap();
    assert_eq!(json["alreadyImported"], 0);
}

#[test]
fn folder_reader_keeps_the_original_and_the_alt_text() {
    let (_d, n) = read_note(
        "![A map|300](files/p.png) ![2024](files/p.png) ![[p.png|300x200]] ![[p.png|A map|300]]\n\
         ![a][pic] <img alt=\"x &amp; y\" src=\"files/p.png\"> ![[m.m4a]] [photo](files/p.png)\n\n\
         [pic]: files/p.png\n",
    );
    let got: Vec<_> = (n.attachments.iter())
        .map(|a| (a.original.as_str(), a.alt.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("![A map|300](files/p.png)", "A map"),
            ("![2024](files/p.png)", "2024"),
            ("![[p.png|300x200]]", ""),
            ("![[p.png|A map|300]]", "A map"),
            ("![a][pic]", "a"),
            ("<img alt=\"x &amp; y\" src=\"files/p.png\">", "x & y"),
            ("![[m.m4a]]", ""),
            ("[photo](files/p.png)", ""), // its words are in the text
        ]
    );
}

/// What can't come across is as it was, a plain link's words said once.
#[test]
fn a_folder_keeps_the_links_it_cant_bring() {
    let text = "![x](gone.png) ![[Lease.pdf]] ![y](files/bad.png) see [the *plan*](files/bad.png) \
                [](files/bad.png) [![t](gone.png)](files/bad.png) [lease](files/Lease.pdf)\n";
    let (d, _) = read_note(text);
    fs::write(d.path().join("files/bad.png"), "not a picture").unwrap();
    let items = read_markdown_folder(d.path()).unwrap().items;
    let n = items.into_iter().find(|i| i.title == "n").unwrap();
    let (_v, mut v) = vault();
    let mut s = ImportSession::new(&mut v, opts(None)).unwrap();
    let m = created(s.write(&mut v, n).unwrap());
    assert_eq!(v.note(&m.id).unwrap().1, text);
    assert_eq!(s.issues.len(), 8, "{:?}", s.issues);
}
