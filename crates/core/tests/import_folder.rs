//! A folder of Markdown files, above all an Obsidian vault, and loose files.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use unicode_normalization::UnicodeNormalization;
use waymark_core::import::*;
use waymark_core::{NewNote, OnRename, Vault};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfixture";
const M4A: &[u8] = b"\0\0\0\x18ftypM4A fixture";

fn put(dir: &Path, rel: &str, bytes: impl AsRef<[u8]>) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// The folder `Notes` with these files, in a temporary one.
fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let top = tempfile::tempdir().unwrap();
    let dir = top.path().join("Notes");
    fs::create_dir(&dir).unwrap();
    for (rel, text) in files {
        put(&dir, rel, text);
    }
    (top, dir)
}

fn read(files: &[(&str, &str)]) -> Found {
    let (_top, dir) = folder(files);
    read_markdown_folder(&dir).unwrap()
}

/// The note `n.md` of a folder that holds nothing else.
fn note(text: &str) -> ImportItem {
    read(&[("n.md", text)]).items.remove(0)
}

fn item<'a>(found: &'a Found, source: &str) -> &'a ImportItem {
    let source = format!(":Notes/{source}");
    let mut items = found.items.iter();
    items.find(|i| i.source.ends_with(&source)).unwrap()
}

fn titles(found: &Found) -> Vec<&str> {
    found.items.iter().map(|i| i.title.as_str()).collect()
}

fn issues(found: &Found) -> Vec<(&str, &str)> {
    (found.issues.iter())
        .map(|i| (i.note_title.as_str(), i.message.as_str()))
        .collect()
}

/// The note's text once it is in a vault, and what there is to check.
fn written(item: &ImportItem) -> (String, Vec<String>) {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let mut s = ImportSession::new(&mut v, ImportOptions::default()).unwrap();
    let made = s.write(&mut v, item.clone()).unwrap();
    let WriteOutcome::Created(meta) = made else {
        panic!("not created: {made:?}")
    };
    let issues = s.issues.into_iter().map(|i| i.message).collect();
    (v.note(&meta.id).unwrap().1, issues)
}

/// What `f` gives, if it does within `limit`.
fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || tx.send(f()));
    rx.recv_timeout(limit).expect("it hangs")
}

#[test]
fn nothing_outside_the_folder_is_read() {
    let (top, dir) = folder(&[]);
    let secret = top.path().join("secret.png");
    fs::write(&secret, PNG).unwrap();
    put(top.path(), "out/private.png", PNG);
    put(top.path(), "out/diary.md", "private");
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&secret, dir.join("link.png")).unwrap();
        symlink(top.path().join("out/diary.md"), dir.join("link.md")).unwrap();
        symlink(top.path().join("out"), dir.join("linked")).unwrap();
    }
    let secret = secret.display();
    let text = format!(
        "![a](../secret.png) ![b]({secret}) ![c](file://{secret}) ![d](%2e%2e/secret.png)\n\
         ![e](..\\secret.png) ![f](sub/../../secret.png) ![g](..%2Fsecret.png) [h](../secret.png)\n\
         ![[../secret.png]] ![[link.png]] ![[linked/private.png]] ![[private.png]]\n\
         <img src=\"../secret.png\"> [[../out/diary]] [diary](../out/diary.md) ![i](link.png)\n"
    );
    put(&dir, "n.md", &text);
    let found = read_markdown_folder(&dir).unwrap();
    assert_eq!(titles(&found), ["n"]);
    let n = &found.items[0];
    assert!(n.attachments.len() > 8, "{:?}", n.attachments);
    for a in &n.attachments {
        assert_eq!((a.path.as_ref(), a.bytes.as_ref()), (None, None), "{a:?}");
    }
    let (body, listed) = written(n);
    assert_eq!(body, text);
    assert_eq!(listed.len(), n.attachments.len());
    #[cfg(unix)]
    assert_eq!(
        issues(&found),
        [
            ("link.md", "Skipped: it is a symbolic link"),
            ("link.png", "Skipped: it is a symbolic link"),
            ("linked", "Skipped: it is a symbolic link"),
        ]
    );
}

#[cfg(unix)]
#[test]
fn odd_files_dont_hang() {
    use std::os::unix::fs::symlink;
    let (_top, dir) = folder(&[("n.md", "text"), ("sub/m.md", "text")]);
    let fifo = std::process::Command::new("mkfifo")
        .arg(dir.join("x.md"))
        .status();
    assert!(fifo.unwrap().success());
    symlink(&dir, dir.join("sub/again")).unwrap();
    symlink(dir.join("gone.md"), dir.join("dangling.md")).unwrap();
    let found = within(Duration::from_secs(20), move || {
        read_markdown_folder(&dir).unwrap()
    });
    assert_eq!(titles(&found), ["n", "m"]);
    let mut listed = issues(&found);
    listed.sort();
    assert_eq!(
        listed,
        [
            ("dangling.md", "Skipped: it is a symbolic link"),
            ("sub/again", "Skipped: it is a symbolic link"),
            ("x.md", "Skipped: it isn't a file"),
        ]
    );
}

#[test]
fn very_deep_folders_stop() {
    let deep = |levels: usize, name: &str| format!("{}{name}", "d/".repeat(levels));
    let (at_60, at_64, at_70) = (deep(60, "a.md"), deep(64, "b.md"), deep(70, "c.md"));
    let found = read(&[(&at_60, ""), (&at_64, ""), (&at_70, "")]);
    let mut got = titles(&found);
    got.sort();
    assert_eq!(got, ["a", "b"]);
    let stopped = deep(64, "d");
    assert_eq!(
        issues(&found),
        [(
            stopped.as_str(),
            "Folder not read: it is more than 64 folders deep"
        )]
    );
}

#[cfg(unix)]
#[test]
fn names_windows_forbids_are_only_data() {
    let found = read(&[
        ("a:b?/CON.md", "one"),
        ("a:b?/what?.md", "two [[a:b?/CON]]"),
    ]);
    assert_eq!(titles(&found), ["CON", "what?"]);
    assert!(found.items.iter().all(|i| i.folder_path == ["a:b?"]));
    assert_eq!(found.items[1].body, "two [[CON]]");
}

#[test]
fn broken_front_matter_stays() {
    for text in [
        "---\ntitle: X\n\nThe text goes on\n",
        "---\ntitle: X\n",
        "---\nA rule, not front matter\n---\ntext",
        "---\ntitle: X\nno colon here\n---\ntext",
        "---\n- a list\n- [[between]] rules\n---\ntext",
        "---\n# A heading: here\n---\ntext",
        "--- \n\ntext",
        "----\ntitle: X\n----\n",
    ] {
        let n = note(text);
        assert_eq!((n.title.as_str(), n.body.as_str()), ("n", text));
        assert!(n.tags.is_empty(), "{text}");
    }
    for text in [
        "---\r\ntitle: X\r\ntags: [a]\r\n---\r\ntext",
        "\u{feff}---\ntitle: X\ntags: [a]\n---\ntext",
        "---\t\ntitle:\tX\ntags:\n\t- a\n---  \ntext",
        "---\n# a comment\n\ntitle: X\n\ntags:\n\n- a\n...\ntext",
    ] {
        let n = note(text);
        assert_eq!(n.title, "X", "{text:?}");
        assert_eq!(n.tags, ["a"], "{text:?}");
        assert!(n.body.ends_with("text"), "{text:?}");
    }
}

#[test]
fn front_matter_tags_in_every_form() {
    for (lines, tags) in [
        ("tags: [a, b]", &["a", "b"][..]),
        ("tags: [ 'a', \"b\" ] # mine", &["a", "b"]),
        ("tags: [a,\n  b,\n  c\n]", &["a", "b", "c"]),
        ("tags:\n  - a\n  - b/c", &["a", "b/c"]),
        ("tags:\n- a # mine\n- \"#b\"\n- #c", &["a", "b", "c"]),
        ("tags: a, b", &["a", "b"]),
        ("tags: a b", &["a", "b"]),
        ("tags: \"a, b\"", &["a", "b"]),
        ("tags: #a #b", &["a", "b"]),
        ("tags: 'a b'", &["a", "b"]),
        ("tags: \"a\", \"b\"", &["a", "b"]),
        ("tags: # mine\n  - a", &["a"]),
        ("tags: é, Việt/Nam", &["é", "Việt/Nam"]),
        ("tags: é", &["é"]),
        ("Tag: x", &["x"]),
        ("TAGS: x", &["x"]),
        ("tag: \"#a\"", &["a"]),
        ("tags:", &[]),
        ("tags: []", &[]),
        ("tags: null", &[]),
    ] {
        let n = note(&format!("---\n{lines}\n---\ntext"));
        assert_eq!(n.tags, tags, "{lines}");
        assert_eq!(n.body, "text", "{lines}");
    }
    // Whatever is in it, it stays one block.
    let n = note("---\na: ```` ```\n---\ntext");
    assert_eq!(n.body, "`````yaml\na: ```` ```\n`````\n\ntext");
    // What isn't a list of tags stays, as every other key does.
    for lines in [
        "tags:\n  work: a",
        "tags: |\n  a\n  b",
        "tags: [a, b",
        "tags: {a: b}",
        "aliases: [Alpha, \"A\"]",
        "aliases:\n  - Alpha\n# a comment: here\nrelated: \"[[plan]]\"",
        "title:\n  en: Plan",
        "status: active\ncreated: 2024-01-02",
    ] {
        let n = note(&format!("---\ntag: x\n{lines}\n---\ntext"));
        assert_eq!(n.tags, ["x"], "{lines}");
        assert_eq!(n.body, format!("```yaml\n{lines}\n```\n\ntext"));
    }
}

#[test]
fn hashtags_only_where_they_are_tags() {
    for (line, tags) in [
        ("#a in text", &["a"][..]),
        ("text #a, #b/c. #a", &["a", "b/c"]),
        ("## Plan #work", &["work"]),
        ("- [ ] call #home/", &["home"]),
        ("a < b #math", &["math"]),
        ("[ ] #a [x] #b", &["a", "b"]),
        ("`#a`", &[]),
        ("```\n#a\n```", &[]),
        ("[#x](y)", &[]),
        ("[see #x](https://a.b)", &[]),
        ("[x](<a page #x>)", &[]),
        ("(page#part)", &[]),
        ("https://a.b/#c", &[]),
        ("<https://a.b/#c>", &[]),
        ("[[Note#Heading]]", &[]),
        ("[[Note #Heading]] ![[Note #Heading]]", &[]),
        ("<mark style=\"background: #FFB8EBA6;\">x</mark>", &[]),
        ("# Heading", &[]),
        ("##", &[]),
        ("a#b", &[]),
        ("#123", &[]),
        ("\\#a", &[]),
    ] {
        let n = note(line);
        assert_eq!(n.tags, tags, "{line}");
        assert_eq!(n.body, line);
    }
}

#[test]
fn links_follow_a_changed_title() {
    let plan = "---\ntitle: Plan\n---\ntext";
    let follow = "[[plan-2024]] [[Sub/PLAN-2024]] [[plan-2024.md]] [[./plan-2024]] [[../Sub/plan-2024]]\n\
                  ![[plan-2024]] ![[Sub/plan-2024.md]] [[Notes/Sub/plan-2024]] a[[plan-2024]]b\n\
                  [plan-2024](plan-2024.md) [Plan](../Sub/plan-2024.md) [plan-2024.md](plan-2024.md) \
                  [plan-2024][p]\n\n[p]: plan-2024.md\n";
    let same = "[[plan-2024|the plan]] [[plan-2024#Goals]] [see this](plan-2024.md) [[Plan]]\n\
                [plan-2024](plan-2024.md#goals) [[other/plan-2024]] [[2024]] [plan-2024](gone.md)\n\
                `[[plan-2024]]` `[plan-2024](plan-2024.md)`\n\
                ```\n[[plan-2024]] [plan-2024](plan-2024.md)\n```\n\
                - in a list\n\n    ```\n    [[plan-2024]]\n    ```\n\
                | [[plan-2024\\|the plan]] | [![plan-2024](https://a.b/c.png)](plan-2024.md) |\n";
    let found = read(&[
        ("Sub/plan-2024.md", plan),
        ("Sub/follow.md", follow),
        ("Sub/same.md", same),
        ("top.md", "[[plan-2024]] [Plan](Sub/plan-2024.md) [[top]]"),
    ]);
    assert_eq!(
        item(&found, "Sub/follow.md").body,
        "[[Plan]] [[Plan]] [[Plan]] [[Plan]] [[Plan]]\n\
         [[Plan]] [[Plan]] [[Plan]] a[[Plan]]b\n\
         [[Plan]] [[Plan]] [[Plan]] [[Plan]]\n\n[p]: plan-2024.md\n"
    );
    assert_eq!(item(&found, "Sub/same.md").body, same);
    assert_eq!(item(&found, "top.md").body, "[[Plan]] [[Plan]] [[top]]");
    assert!(found.issues.is_empty(), "{:?}", found.issues);

    // A title that can't stand in a link.
    let bracket = "---\ntitle: \"a [b]\"\n---\ntext";
    let text = "[[plan-2024]] [[Sub/plan-2024]] [plan-2024](Sub/plan-2024.md)";
    let found = read(&[("Sub/plan-2024.md", bracket), ("n.md", text)]);
    assert_eq!(item(&found, "Sub/plan-2024.md").title, "a [b]");
    assert_eq!(item(&found, "n.md").body, text);
}

/// A title that isn't the file's name is no rename: with Always update too, only what comes in
/// is changed.
#[test]
fn an_import_renames_no_links() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    v.set_on_rename(OnRename::Always).unwrap();
    let mine = NewNote {
        title: "Mine".into(),
        body: "see [[Plan]]".into(),
        ..Default::default()
    };
    let mine = v.create_complete_note(&mine).unwrap().id;
    let before = v.note_with_version(&mine).unwrap();
    let mut s = ImportSession::new(&mut v, ImportOptions::default()).unwrap();
    let plan = "---\ntitle: The plan\n---\n";
    let found = read(&[("Plan.md", plan), ("b.md", "[[Plan]]")]);
    assert_eq!(item(&found, "b.md").body, "[[The plan]]");
    for i in &found.items {
        s.write(&mut v, i.clone()).unwrap();
    }
    assert_eq!(v.note_with_version(&mine).unwrap(), before);
}

/// Only a link that names one note is changed: another could open the wrong one.
#[test]
fn a_link_to_one_of_several_files_stays() {
    let found = read(&[
        ("a/index.md", "---\ntitle: Alpha\n---\n"),
        ("b/index.md", "---\ntitle: Beta\n---\n"),
        ("a/n.md", "[[index]] [[a/index]] [[b/index]]"),
        ("n.md", "[[index]] [[a/index]] [[index.md]]"),
    ]);
    assert_eq!(item(&found, "a/n.md").body, "[[Alpha]] [[Alpha]] [[Beta]]");
    assert_eq!(
        item(&found, "n.md").body,
        "[[index]] [[Alpha]] [[index.md]]"
    );
}

#[test]
fn a_title_on_several_notes_is_listed_once() {
    let plan = "---\ntitle: plan\n---\n";
    let twice = [
        ("a/Plan.md", ""),
        ("b/draft.md", plan),
        ("n.md", "[[a/Plan]]"),
        ("o.md", "[[Plan]] [[draft]]"),
        ("x/Log.md", ""),
        ("y/Log.md", "[[Log|another]] `[[Log]]`"),
    ];
    let found = read(&twice);
    assert_eq!(
        issues(&found),
        [(
            "Plan",
            "2 notes are called “Plan”: links to it open one of them"
        )]
    );
    let found = read(&[("a/Plan.md", ""), ("b/draft.md", plan), ("n.md", "Plan")]);
    assert_eq!(issues(&found), []);
}

#[test]
fn a_file_no_note_links_to_is_counted() {
    let (_top, dir) = folder(&[
        (
            "n.md",
            "![[a.png]] [lease](files/Lease.pdf) [[Board.canvas]]",
        ),
        (
            "m.md",
            "[[Lease.pdf]] [[Terms.pdf#page=2|terms]] [[Terms.pdf]]",
        ),
    ]);
    let linked = ["a.png", "files/Lease.pdf", "Board.canvas", "Terms.pdf"];
    for name in linked.iter().chain(&["b.png", "files/c.pdf", "d.canvas"]) {
        put(&dir, name, PNG);
    }
    let found = read_markdown_folder(&dir).unwrap();
    assert_eq!(
        issues(&found),
        [("Notes", "Not imported: 3 files that no note links to")]
    );
    // A file that is only linked to by its name doesn't come either: it is listed at its note.
    let listed = |rel| written(item(&found, rel)).1;
    assert_eq!(
        listed("n.md"),
        [
            "File not imported: Board.canvas",
            "PDF not imported: Lease.pdf"
        ]
    );
    assert_eq!(listed("m.md"), ["PDF not imported: Terms.pdf"]);

    let found = read(&[("n.md", ""), ("b.csv", "")]);
    assert_eq!(
        issues(&found),
        [("Notes", "Not imported: 1 file that no note links to")]
    );
}

#[test]
fn alt_and_size() {
    let (_top, dir) = folder(&[(
        "n.md",
        "![[a.png|300]] ![Map|300x200](a.png)\n\
         | ![[a.png\\|300]] | ![[a.png\\|Map\\|300]] | ![Map\\|300](a.png) |\n",
    )]);
    put(&dir, "a.png", PNG);
    let n = read_markdown_folder(&dir).unwrap().items.remove(0);
    let alts: Vec<_> = n.attachments.iter().map(|a| a.alt.as_str()).collect();
    assert_eq!(alts, ["", "Map", "", "Map", "Map"]);
    assert!(n.attachments.iter().all(|a| a.path.is_some()));
}

#[test]
fn a_picture_in_an_odd_place_comes_across() {
    let (_top, dir) = folder(&[(
        "n.md",
        "See[^1] ![[a.png|see [1]]] <img alt=x <img src=a.png>\n\n[^1]: ![[a.png]]\n",
    )]);
    put(&dir, "a.png", PNG);
    let n = read_markdown_folder(&dir).unwrap().items.remove(0);
    assert_eq!(
        n.body,
        "See[^1] \u{FFFC}0\u{FFFC} <img alt=x \u{FFFC}1\u{FFFC}\n\n[^1]: \u{FFFC}2\u{FFFC}\n"
    );
    assert!(n.attachments.iter().all(|a| a.path.is_some()));
}

#[test]
fn hostile_lines_are_quick() {
    const MB: usize = 1 << 20;
    let long = |s: &str| s.repeat(MB / s.len());
    let growing: String = (1..1400).map(|n| "`".repeat(n) + "a").collect();
    let tags: String = (0..MB / 8).map(|n| format!("#t{n:05} ")).collect();
    let mut lines = vec![
        ("[", long("[")),
        ("[[", long("[[")),
        ("growing backticks", growing),
        ("tags", tags),
        ("yaml", format!("---\na: {}\n---\n", long("`"))),
    ];
    let odd = [
        "[a", "[a](", "![", "![[", "<img a", "<img a='", "<a", "[a](x", "[a]", "([", "#a[[",
    ];
    lines.extend(odd.map(|s| (s, long(s))));
    // Nested, each closed within reach.
    let nest = |open: &str, close: &str| {
        let deep = 4000 / (open.len() + close.len());
        long(&(open.repeat(deep) + "x" + &close.repeat(deep) + " "))
    };
    lines.push(("nested links", nest("[a", "](x.pdf)")));
    lines.push(("nested targets", nest("[a](x", ")")));
    lines.push(("nested pictures", nest("![a", "](https://a.b)")));
    let half = |s: &str| s.repeat(MB / 2 / s.len());
    lines.push(("nested brackets", half("[a") + &half("]")));
    lines.push(("nested titles", half("[a](") + &half("\")")));
    lines.push(("quotes", long(">")));
    lines.push(("spaces", long(" ")));
    for (name, line) in lines {
        let defined = format!("[x]: y\n\n{line}");
        let (_top, dir) = folder(&[("n.md", &line), ("o.md", &defined), ("x.pdf", "")]);
        let start = Instant::now();
        let found = within(Duration::from_secs(120), move || {
            read_markdown_folder(&dir).unwrap()
        });
        let took = start.elapsed();
        println!("{name}: {took:?}");
        // A busy machine takes 7 seconds here, quadratic time many minutes.
        assert!(took < Duration::from_secs(60), "{name}: {took:?}");
        let kept: usize = (found.items[0].attachments.iter())
            .map(|a| a.original.len())
            .sum();
        assert!(kept < 2 * MB, "{name} keeps {kept} bytes");
    }
}

#[test]
fn an_obsidian_vault_is_recognised() {
    let (_top, dir) = folder(&[("sub/a.md", "text")]);
    let found = read_markdown_folder(&dir).unwrap();
    assert_eq!(found.items[0].source, "folder:Notes/sub/a.md");
    assert_eq!(found.commit_message, "import:folder");
    assert_eq!(found.root_name, "From Notes");

    put(&dir, ".obsidian/app.json", "{}");
    put(&dir, ".trash/old.md", "gone");
    let found = read_markdown_folder(&dir).unwrap();
    assert_eq!(titles(&found), ["a"]);
    assert_eq!(found.items[0].source, "obsidian:Notes/sub/a.md");
    assert_eq!(found.commit_message, "import:obsidian");
    assert_eq!(found.root_name, "From Notes");
    assert!(found.issues.is_empty(), "{:?}", found.issues);
}

/// v0.1.0 imported a vault as a plain folder, and `.obsidian` comes and goes.
#[test]
fn a_vault_imported_as_a_folder_doesnt_come_twice() {
    let (_top, dir) = folder(&[("a.md", "a"), ("sub/b.md", "b")]);
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    // What the preview says is imported already, and how many the import then makes.
    let mut import = || {
        let items = read_markdown_folder(&dir).unwrap().items;
        let seen = preview(&mut v, &items, 0).unwrap().already_imported;
        let mut s = ImportSession::new(&mut v, ImportOptions::default()).unwrap();
        let written = items.into_iter().map(|i| s.write(&mut v, i).unwrap());
        let made = written.filter(|w| matches!(w, WriteOutcome::Created(_)));
        (seen, made.count())
    };
    assert_eq!(import(), (0, 2));
    put(&dir, ".obsidian/app.json", "{}");
    put(&dir, "c.md", "c");
    assert_eq!(import(), (2, 1));
    fs::remove_dir_all(dir.join(".obsidian")).unwrap();
    assert_eq!(import(), (3, 0));

    let ids = [
        "folder:Notes/a.md",
        "folder:Notes/sub/b.md",
        "obsidian:Notes/c.md",
    ];
    assert!(v.imported_sources().iter().eq(ids));
    for other in ["inkdrop:Notes/a.md", "obsidian:Work/a.md", "Notes/a.md", ""] {
        assert!(!v.was_imported(other), "{other}");
    }
}

/// A Mac gives `ú` as two characters or as one, by the way that led to the folder; other systems
/// give it as it was typed.
#[test]
fn a_vault_comes_in_once_in_either_form_of_its_accents() {
    let forms: [fn(&str) -> String; 2] = [|s| s.nfc().collect(), |s| s.nfd().collect()];
    let accents_in = [
        ("Kho ghi chú", "sub/a.md"),
        ("Notes", "Übersicht/a.md"),
        ("Notes", "sub/Café.md"),
        ("Kho ghi chú", "Übersicht/Café.md"),
    ];
    for (name, file) in accents_in {
        for (first, second) in [(0, 1), (1, 0)] {
            // On two computers, then by two ways to the one folder (Linux makes it two).
            for one_disk in [false, true] {
                let tops = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
                let d = tempfile::tempdir().unwrap();
                let mut v = Vault::open(d.path()).unwrap();
                let mut import = |form: usize| {
                    let dir = tops[if one_disk { 0 } else { form }].path();
                    let dir = dir.join(forms[form](name));
                    put(&dir, &forms[form](file), "a");
                    let items = read_markdown_folder(&dir).unwrap().items;
                    let p = preview(&mut v, &items, 0).unwrap();
                    let mut s = ImportSession::new(&mut v, ImportOptions::default()).unwrap();
                    let written = items.into_iter().map(|i| s.write(&mut v, i).unwrap());
                    let made = written.filter(|w| matches!(w, WriteOutcome::Created(_)));
                    (p.already_imported, p.possible_duplicates, made.count())
                };
                let what = format!("{name}/{file}, {first} first, one disk: {one_disk}");
                assert_eq!(import(first), (0, 0, 1), "{what}");
                assert_eq!(import(second), (1, 0, 0), "{what}");
                assert_eq!(v.imported_sources().len(), 1, "{what}");
            }
        }
    }
}

/// A vault copied to another computer without its dates is the same vault.
#[test]
fn a_copy_without_dates_isnt_another_folder() {
    let text = "---\ntags: [a]\nauthor: me\n---\n[Lease](Lease.pdf) ![[talk.m4a]] ![[gone.png]]\r\n\
        ![a map](p.png) [the map](p.png) <img src=\"p.png\"> [gone](gone.png) [[b]] [b](b.md)\n";
    let (_top, dir) = folder(&[("a.md", text), ("b.md", "b")]);
    put(&dir, "talk.m4a", M4A);
    put(&dir, "Lease.pdf", "%PDF");
    put(&dir, "p.png", PNG);
    let mut items = read_markdown_folder(&dir).unwrap().items;
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    for i in &mut items {
        i.created_at = Some(1_000_000);
    }
    let opts = ImportOptions {
        keep_dates: true,
        ..Default::default()
    };
    let mut s = ImportSession::new(&mut v, opts).unwrap();
    for i in &items {
        s.write(&mut v, i.clone()).unwrap();
    }
    for i in &mut items {
        i.created_at = Some(9_000_000);
    }
    assert_eq!(look_alikes(&mut v, &items).unwrap(), []);
    items[0].body += "more";
    assert_eq!(look_alikes(&mut v, &items).unwrap().len(), 1);
}

/// The Mac makes a JPEG of it.
#[test]
fn an_iphone_photo_is_a_picture_by_either_name() {
    let (_top, dir) = folder(&[("n.md", "![[a.heic]] ![](b.HEIF)")]);
    put(&dir, "a.heic", "x");
    put(&dir, "b.HEIF", "x");
    let found = read_markdown_folder(&dir).unwrap();
    let kinds = found.items[0].attachments.iter().map(|a| a.kind.clone());
    assert!(kinds.eq([AttachmentKind::Image, AttachmentKind::Image]));
}

#[test]
fn recordings_come_across() {
    let text = "![[talk.m4a]] ![[Lease.pdf]] ![[Lease.pdf#page=3]] ![[gone.pdf#page=2]]";
    let (_top, dir) = folder(&[("n.md", text)]);
    put(&dir, "files/talk.m4a", M4A);
    put(&dir, "files/Lease.pdf", "%PDF");
    let found = read_markdown_folder(&dir).unwrap();
    assert!(found.issues.is_empty(), "{:?}", found.issues);
    let n = &found.items[0];
    assert_eq!(n.attachments[0].kind, AttachmentKind::Audio);
    let (body, listed) = written(n);
    assert!(body.starts_with("![talk.m4a](wm-audio://"), "{body}");
    assert!(
        body.ends_with(" ![[Lease.pdf]] ![[Lease.pdf#page=3]] ![[gone.pdf#page=2]]"),
        "{body}"
    );
    assert_eq!(
        listed,
        [
            "PDF not imported: Lease.pdf",
            "PDF not imported: Lease.pdf",
            "PDF not imported: gone.pdf"
        ]
    );
}

/// Several files with the name: the one Obsidian shows, else none.
#[test]
fn a_picture_is_never_another_one_of_that_name() {
    let text = "![[x.png]] ![[pics/x.png]] ![](gone/x.png) ![](../../x.png)";
    let (_top, dir) = folder(&[
        ("a/n.md", text),
        ("b/deep/n.md", text),
        (
            "n.md",
            "![[X.png]] ![](b/pics/x.png) ![](/old/Notes/b/pics/x.png) ![](../top.png) ![[a/n#Part]]",
        ),
    ]);
    for rel in [
        "a/pics/x.png",
        "b/deep/more/pics/x.png",
        "b/pics/x.png",
        "top.png",
    ] {
        put(&dir, rel, PNG);
    }
    let found = read_markdown_folder(&dir).unwrap();
    let paths = |rel| -> Vec<Option<String>> {
        let rel_to = |p: &PathBuf| p.strip_prefix(&dir).unwrap().to_str().unwrap().into();
        (item(&found, rel).attachments.iter())
            .map(|a| a.path.as_ref().map(rel_to))
            .collect()
    };
    let (a, b) = (
        Some("a/pics/x.png".to_string()),
        Some("b/pics/x.png".to_string()),
    );
    let deep = Some("b/deep/more/pics/x.png".to_string());
    assert_eq!(paths("a/n.md"), [a.clone(), a.clone(), None, None]);
    assert_eq!(paths("b/deep/n.md"), [deep.clone(), deep, None, None]);
    assert_eq!(paths("n.md"), [b.clone(), b, None]);
    let n = item(&found, "n.md");
    assert!(n.body.starts_with("![[X.png]] ") && n.body.ends_with(" [[a/n#Part]]"));
    assert_eq!(n.issues, ["Several files are called X.png"]);
}

/// Where the name alone doesn't tell: what the path says, else the nearest, else none.
#[test]
fn of_equally_near_pictures_none_is_taken() {
    let pictures = [
        "x.png",
        "a/x.png",
        "img/y.png",
        "a/img/y.png",
        "d/z.png",
        "e/z.png",
        "long/v.png",
        "f/v.png",
        "d/Lease.pdf",
        "e/Lease.pdf",
    ];
    // The link, and what it takes in the note `a/n.md` of a vault and of a plain folder.
    for (link, in_vault, in_folder) in [
        ("![[/x.png]]", Some("x.png"), Some("x.png")),
        ("![](/x.png)", Some("x.png"), Some("x.png")),
        ("![[x.png]]", Some("a/x.png"), Some("a/x.png")),
        ("![](/img/x.png)", None, None),
        ("![[img/y.png]]", Some("img/y.png"), Some("a/img/y.png")),
        ("![](./img/y.png)", Some("a/img/y.png"), Some("a/img/y.png")),
        ("![](../img/y.png)", Some("img/y.png"), Some("img/y.png")),
        ("![[z.png]]", None, None),
        ("[see](z.png)", None, None),
        ("[[z.png]]", None, None),
        ("[[Lease.pdf#page=2]]", None, None),
        ("![[e/z.png]]", Some("e/z.png"), Some("e/z.png")),
        ("![[v.png]]", Some("f/v.png"), None),
    ] {
        for (vault, want) in [(true, in_vault), (false, in_folder)] {
            let (_top, dir) = folder(&[("a/n.md", link)]);
            for rel in pictures {
                put(&dir, rel, PNG);
            }
            if vault {
                put(&dir, ".obsidian/app.json", "{}");
            }
            let found = read_markdown_folder(&dir).unwrap();
            let n = &found.items[0];
            let path = n.attachments.first().and_then(|a| a.path.clone());
            assert_eq!(
                path,
                want.map(|rel| dir.join(rel)),
                "{link}, vault: {vault}"
            );
            let several = want.is_none() && !link.contains("/img/");
            assert_eq!(
                n.issues.len(),
                usize::from(several),
                "{link}, vault: {vault}"
            );
            if several {
                assert_eq!(n.body, link);
                let name = if link.contains("Lease") {
                    "Lease.pdf"
                } else {
                    &link[link.len() - 7..]
                };
                let name = name
                    .trim_end_matches([']', ')'])
                    .trim_start_matches(['[', '(']);
                assert_eq!(n.issues, [format!("Several files are called {name}")]);
            }
            // They are linked to, though none could be taken.
            let unlinked = if several {
                8
            } else {
                10 - usize::from(want.is_some())
            };
            let count = format!("Not imported: {unlinked} files that no note links to");
            assert_eq!(issues(&found), [("Notes", count.as_str())], "{link}");
        }
    }
}

#[test]
fn an_embed_of_nothing_stays_and_is_listed() {
    let gone =
        "![[gone.webm]] ![[gone.canvas]] ![[Gone note#Part]] ![](gone.webm) ![](a.png?raw=1)";
    let text = format!("{gone} ![[m]] ![[m#Part]] ![[#Part]] ![[m.md]] ![m](m.md) [x](gone.webm)");
    let found = read(&[("n.md", &text), ("m.md", "")]);
    let (body, listed) = written(item(&found, "n.md"));
    assert_eq!(
        body,
        format!("{gone} [[m]] [[m#Part]] [[#Part]] [[m]] ![m](m.md) [x](gone.webm)")
    );
    assert_eq!(
        listed,
        [
            "Not found: gone.webm",
            "Not found: gone.canvas",
            "Not found: Gone note",
            "Not found: gone.webm",
            "Not found: a.png?raw=1",
        ]
    );
}

#[test]
fn a_caption_goes_behind_the_alt_text() {
    for (text, want) in [
        ("![](a.png \"The caption\")", "![The caption](@)"),
        ("![Map](a.png 'It \"is\"')", "![Map: It \"is\"](@)"),
        ("![Map|300](a.png \"Map\")", "![Map](@)"),
        ("![Map|300](a.png  \"Old map\" )", "![Map: Old map](@)"),
        ("![](<a.png> \"say \\\"hi\\\"\")", "![say \"hi\"](@)"),
        ("<img src=a.png title=\"Words here\">", "![Words here](@)"),
        ("<img title='Words' alt=Map src=a.png>", "![Map: Words](@)"),
        ("[the map](a.png \"Old\")", "the map ![Old](@)"),
        ("![](a.png \"\") ![](a.png \")", "![](@) ![](@)"),
        ("![Map](gone.png \"cap\")", "![Map](gone.png \"cap\")"),
        (
            "[m](m.md \"A hint\") [m](m.md)",
            "[m](m.md \"A hint\") [[Plan]]",
        ),
    ] {
        let (_top, dir) = folder(&[("n.md", text), ("m.md", "---\ntitle: Plan\n---\n")]);
        put(&dir, "a.png", PNG);
        let found = read_markdown_folder(&dir).unwrap();
        let mut body = written(item(&found, "n.md")).0;
        while let Some(at) = body.find("wm-img://") {
            body.replace_range(at..at + 9 + 64, "@");
        }
        assert_eq!(body, want, "{text}");
    }
}

#[test]
fn code_in_quotes_and_indented_code_is_code() {
    let read = |text: &str| {
        let found = read(&[("n.md", text), ("plan-2024.md", "---\ntitle: Plan\n---\n")]);
        let n = item(&found, "n.md");
        (n.body.clone(), n.tags.clone())
    };
    let link = "[plan-2024](plan-2024.md) [[plan-2024]]";
    for code in [
        "> ```c\n> #define X\n> @\n> ```\n",
        "> [!note] Title\n> ~~~\n> #include\n>\n> @\n> ~~~\n",
        "> > ```\n> > #x @\n> > ```\n",
        "> ```\n> > ```\n> #x @\n",
        "1. step\n\n    > ```\n    > #x @\n    > ```\n",
        "text\n\n    #include\n    @\n\n    @\n",
        "\t#define X\n  \t@\n",
        ">     #x\n>     @\n",
        "- a list\n\nIts end\n\n    #x @\n",
        "- ```c\n  #x @\n  ```\n",
    ] {
        let text = code.replace('@', link);
        assert_eq!(read(&text), (text.clone(), vec![]), "{text}");
    }
    for text in [
        "> ```\n> a fence ends with its quote\n@ #x\n",
        "> > ```\n> @ #x\n",
        "- item\n\n    more\n\n    @ #x\n",
        "> 2) item\n>\n>     @ #x\n",
        "- item\n\n  > quote\n\n    @ #x\n",
        "text\n    @ #x\n",
        "> text\n    @ #x\n",
        "[^1]: a footnote\n\n    @ #x\n",
        "- ```\n  code\n  ```\n@ #x\n",
    ] {
        let (body, tags) = read(&text.replace('@', "[plan-2024](plan-2024.md)"));
        assert_eq!(body, text.replace('@', "[[Plan]]"));
        assert_eq!(tags, ["x"], "{text}");
    }
}

#[test]
fn odd_titles_in_front_matter() {
    for (lines, title, yaml) in [
        ("title: null", "n", ""),
        ("title: ~", "n", ""),
        ("title: \"  \"", "n", ""),
        ("title: 'null'", "null", ""),
        ("title: Plan # note", "Plan", ""),
        ("title: \"Plan # 1\" # note", "Plan # 1", ""),
        ("title: #1 of them", "#1 of them", ""),
        ("title: C# notes", "C# notes", ""),
        ("title: Plan\ntitle: Other", "Plan", "title: Other"),
        ("title:\ntitle: Other", "Other", ""),
    ] {
        let n = note(&format!("---\n{lines}\n---\ntext"));
        assert_eq!(n.title, title, "{lines}");
        let body = match yaml {
            "" => "text".into(),
            yaml => format!("```yaml\n{yaml}\n```\n\ntext"),
        };
        assert_eq!(n.body, body, "{lines}");
    }
}

#[test]
fn the_older_date_is_the_created_one() {
    let (_top, dir) = folder(&[("n.md", "text"), ("m.md", "text")]);
    let at = |days: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(days * 24 * 3600);
    let ms = |days: i64| Some(days * 24 * 3600 * 1000);
    let set = |name: &str, times: fs::FileTimes| {
        let file = fs::File::options().write(true).open(dir.join(name));
        file.unwrap().set_times(times).unwrap();
    };
    // A copy: made later than it was last edited.
    let times = fs::FileTimes::new().set_modified(at(1000));
    #[cfg(target_os = "macos")]
    let times = std::os::macos::fs::FileTimesExt::set_created(times, at(2000));
    set("n.md", times);
    let found = read_markdown_folder(&dir).unwrap();
    let n = item(&found, "n.md");
    assert_eq!((n.created_at, n.updated_at), (ms(1000), ms(1000)));

    #[cfg(target_os = "macos")]
    {
        let times = fs::FileTimes::new().set_modified(at(2000));
        set(
            "m.md",
            std::os::macos::fs::FileTimesExt::set_created(times, at(1000)),
        );
        let found = read_markdown_folder(&dir).unwrap();
        let m = item(&found, "m.md");
        assert_eq!((m.created_at, m.updated_at), (ms(1000), ms(2000)));
    }
}

#[test]
fn loose_files_look_only_beside_themselves() {
    let (top, dir) = folder(&[
        (
            "a.md",
            "---\ntitle: Alpha\ntags: [x]\n---\n# Heading\n![](p.png)",
        ),
        ("b.txt", "```\n# not this\n```\n# Beta \ntext #y"),
        ("c.d.md", "text [[a]] [a](a.md) ![[p.png]] ![](P.png)"),
        ("other.md", "never read"),
    ]);
    put(&dir, "p.png", PNG);
    put(&dir, "unused.png", PNG);
    put(&dir, "sub/deep.png", PNG);
    put(top.path(), "above.png", PNG);
    let text = "![](../above.png) ![](sub/deep.png) ![[deep.png]] ![[above.png]] ![[link.png]]";
    put(&dir, "links.md", text);
    #[cfg(unix)]
    std::os::unix::fs::symlink(top.path().join("above.png"), dir.join("link.png")).unwrap();
    put(top.path(), "elsewhere/a.md", "![](p.png)");
    put(top.path(), "bad.md", [0xff, 0xfe]);

    let mut paths: Vec<_> = (["a.md", "b.txt", "c.d.md", "links.md", "gone.md", "sub"].iter())
        .map(|name| dir.join(name))
        .collect();
    paths.push(top.path().join("elsewhere/a.md"));
    paths.push(top.path().join("bad.md"));
    let found = read_markdown_files(&paths).unwrap();
    assert_eq!(titles(&found), ["Alpha", "Beta", "c.d", "links", "a"]);
    for i in &found.items {
        assert_eq!((i.source.as_str(), i.folder_path.len()), ("", 0));
        assert!(i.created_at.is_some() && i.updated_at.is_some());
    }
    assert_eq!(found.items[0].tags, ["x"]);
    assert_eq!(found.items[0].body, "# Heading\n\u{FFFC}0\u{FFFC}");
    assert_eq!(found.items[1].tags, ["y"]);
    // Two of the files are called `a`: which one was meant can't be told.
    assert!(found.items[2].body.starts_with("text [[a]] [a](a.md) "));
    let path = |i: usize, n: usize| found.items[i].attachments[n].path.clone();
    let beside = Some(dir.join("p.png"));
    assert_eq!(
        [path(0, 0), path(2, 0), path(2, 1)],
        [beside.clone(), beside.clone(), beside]
    );
    let links = &found.items[3];
    assert_eq!(links.attachments.len(), 5);
    assert!(links.attachments.iter().all(|a| a.path.is_none()));
    assert_eq!(written(links).0, text);
    assert_eq!(path(4, 0), None);
    let listed = issues(&found);
    assert_eq!(listed.len(), 3, "{listed:?}");
    assert!(listed[0].0 == "gone.md" && listed[0].1.starts_with("File not read: "));
    assert_eq!(listed[1], ("sub", "Skipped: it isn't a file"));
    assert_eq!(listed[2], ("bad.md", "Skipped: the file isn't UTF-8 text"));
}

/// Dropped together, their links follow the title each one gets.
#[test]
fn links_between_loose_files_follow_their_titles() {
    let (_top, dir) = folder(&[("a.md", "# Alpha\n"), ("b.md", "[[a]] [a](a.md) [[c]]")]);
    let found = read_markdown_files(&[dir.join("a.md"), dir.join("b.md")]).unwrap();
    assert_eq!(found.items[1].body, "[[Alpha]] [[Alpha]] [[c]]");
}
