//! Inkdrop's notebooks, tags and notes, read from its local server, as `ImportItem`s.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use super::text::{Becomes, Reference, rewrite};
use super::{AttachmentKind, Found, ImportAttachment, ImportIssue, ImportItem};
use crate::{Status, links};

/// How deep notebooks may be nested. A deeper path is cut one level later, so it can be told.
pub const MAX_LEVELS: usize = 64;
const MAX_NOTE_BYTES: usize = 10 * 1024 * 1024;

fn issue(title: &str, message: impl Into<String>) -> ImportIssue {
    ImportIssue {
        note_title: title.into(),
        message: message.into(),
        note_id: None,
    }
}

/// Takes Inkdrop's answers one note at a time.
pub struct Reader {
    /// Name and parent, by id.
    books: HashMap<String, (String, Option<String>)>,
    /// Name, by id.
    tags: HashMap<String, String>,
    seen: HashSet<String>,
    /// Title, by id. Without the trash: it may stay behind.
    titles: HashMap<String, String>,
    found: Found,
}

impl Reader {
    pub fn new(books: &[Value], tags: &[Value]) -> Reader {
        let text = |v: &Value, key: &str| v[key].as_str().map(String::from);
        let mut found = Found {
            root_name: "From Inkdrop".into(),
            commit_message: "import:inkdrop",
            ..Default::default()
        };
        let mut names = HashMap::new();
        // Waymark keeps tags in lower case, so some become one.
        let mut same: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for t in tags {
            let (Some(id), Some(name)) = (text(t, "_id"), text(t, "name")) else {
                continue; // a note that has it says so
            };
            let key = name.trim().to_lowercase();
            if let Some(color) = t["color"].as_str().and_then(nearest) {
                (found.tag_colors.entry(key.clone())).or_insert_with(|| color.into());
            }
            same.entry(key).or_default().insert(name.trim().into());
            names.insert(id, name);
        }
        for spellings in same.into_values().filter(|s| s.len() > 1) {
            let all: Vec<String> = spellings.into_iter().collect();
            let message = format!("{} are one tag in Waymark", all.join(", "));
            found.issues.push(issue("Tags", message));
        }
        let book = |b: &Value| Some((text(b, "_id")?, (text(b, "name")?, text(b, "parentBookId"))));
        Reader {
            books: books.iter().filter_map(book).collect(),
            tags: names,
            seen: HashSet::new(),
            titles: HashMap::new(),
            found,
        }
    }

    /// `false`: this note was there before.
    pub fn add(&mut self, note: &Value) -> bool {
        let id = note["_id"].as_str();
        if id.is_some_and(|id| !self.seen.insert(id.into())) {
            return false;
        }
        if note["bookId"] == "template" {
            return true;
        }
        match self.item(note) {
            Ok(item) => {
                if let Some(id) = id.filter(|_| !item.trashed) {
                    self.titles.insert(id.into(), item.title.clone());
                }
                self.found.items.push(item);
            }
            Err(message) => {
                let shown = match &note["title"] {
                    Value::String(title) => title.clone(),
                    Value::Null => id.unwrap_or("Untitled").into(),
                    odd => odd.to_string(),
                };
                self.found.issues.push(issue(&shown, message));
            }
        }
        true
    }

    fn item(&self, note: &Value) -> Result<ImportItem, &'static str> {
        let (Some(id), Some(title), Some(body)) = (
            note["_id"].as_str(),
            note["title"].as_str(),
            note["body"].as_str(),
        ) else {
            return Err("Not imported: Inkdrop's answer for this note isn't complete");
        };
        if body.len() > MAX_NOTE_BYTES {
            return Err("Not imported: the note is over 10 MB");
        }
        let mut issues = vec![];
        let trashed = note["bookId"] == "trash";
        let folder_path = match trashed {
            true => vec![],
            false => self.path(note["bookId"].as_str().unwrap_or_default()),
        };
        if folder_path.is_empty() && !trashed {
            issues.push("Its notebook wasn't found".into());
        }
        let mut tags = vec![];
        for t in note["tags"].as_array().into_iter().flatten() {
            match t.as_str().and_then(|id| self.tags.get(id)) {
                Some(name) => tags.push(name.clone()),
                None => issues.push(format!("Tag not found: {}", t.as_str().unwrap_or("?"))),
            }
        }
        let status = match note["status"].as_str() {
            None | Some("none") => None,
            Some(s) => {
                let status = Status::parse(&s.to_lowercase());
                if status.is_none() {
                    issues.push(format!("Status not imported: {s}"));
                }
                status
            }
        };
        let mut date = |key: &str, what: &str| {
            let v = &note[key];
            let ms = v.as_i64().or_else(|| v.as_f64().map(|ms| ms as i64));
            if ms.is_none() {
                issues.push(format!("{what} date not found"));
            }
            ms
        };
        Ok(ImportItem {
            source: format!("inkdrop:{id}"),
            title: title.into(),
            // U+FFFC is what marks attachments from here on.
            body: body.replace("\r\n", "\n").replace('\u{FFFC}', ""),
            folder_path,
            tags,
            status,
            pinned: note["pinned"] == true,
            trashed,
            created_at: date("createdAt", "Created"),
            updated_at: date("updatedAt", "Edited"),
            attachments: vec![],
            issues,
        })
    }

    /// The names from the top down to this notebook. Empty: there is no such notebook.
    fn path(&self, book: &str) -> Vec<String> {
        let (mut path, mut been) = (vec![], HashSet::new());
        let mut at = Some(book);
        while path.len() <= MAX_LEVELS
            && let Some(id) = at
            && let Some((name, parent)) = self.books.get(id)
            && been.insert(id)
        {
            path.push(name.clone());
            at = parent.as_deref();
        }
        path.reverse();
        path
    }

    /// Links are resolved here: any note may link to one that came after it.
    pub fn finish(self) -> Found {
        let Reader {
            titles, mut found, ..
        } = self;
        let mut linked = BTreeMap::new();
        for item in &mut found.items {
            let issues = &mut item.issues;
            (item.body, item.attachments) = rewrite(&item.body, None, &mut |r| {
                resolve(&r, &titles, &mut linked, issues)
            });
        }
        let mut count: HashMap<String, usize> = HashMap::new();
        for title in titles.values() {
            *count.entry(links::key(title)).or_default() += 1;
        }
        for (key, title) in linked {
            let n = count[&key];
            if n > 1 {
                let message =
                    format!("{n} notes are called “{title}”: links to it open one of them");
                found.issues.push(issue(&title, message));
            }
        }
        found.items.sort_by_key(|i| i.trashed);
        found.trashed = found.items.iter().filter(|i| i.trashed).count();
        found
    }
}

/// The nearest of Waymark's tag colours to one of Inkdrop's.
fn nearest(color: &str) -> Option<&'static str> {
    Some(match color {
        "red" | "orange" | "pink" | "brown" => "#E07A5F",
        "yellow" => "#F2A93B",
        "olive" | "green" | "teal" => "#5FC4A6",
        "blue" => "#7AA7FF",
        "violet" | "purple" => "#B79CF2",
        _ => return None,
    })
}

/// The id in `inkdrop://note:x`, `inkdrop://note/x` or `inkdrop://note/note:x`, for a `kind`
/// of `note`. A file's id goes into an address, so nothing that means something there is one.
fn id_in(target: &str, kind: &str) -> Option<String> {
    let rest = target.strip_prefix("inkdrop://")?.strip_prefix(kind)?;
    let id = match rest.strip_prefix('/') {
        Some(id) => (id.strip_prefix(kind).and_then(|r| r.strip_prefix(':'))).unwrap_or(id),
        None => rest.strip_prefix(':')?,
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-:".contains(c);
    (!id.is_empty() && id.chars().all(plain)).then(|| format!("{kind}:{id}"))
}

/// What a link or picture becomes. `linked` collects the titles links go to, by their key.
fn resolve(
    r: &Reference,
    titles: &HashMap<String, String>,
    linked: &mut BTreeMap<String, String>,
    issues: &mut Vec<String>,
) -> Becomes {
    if let Some(id) = id_in(r.target, "file") {
        return Becomes::Attachment(ImportAttachment {
            kind: AttachmentKind::Image,
            name: id.clone(),
            path: None,
            bytes: None,
            original: r.original.into(),
            alt: match r.embed {
                true => r.label.into(),
                false => String::new(), // its words are in the text
            },
            remote: Some(id),
        });
    }
    if r.target.starts_with("inkdrop://file") {
        issues.push(format!("Image not imported: {}", r.target));
    }
    // A link around a picture stays: a title in its place would drop the picture.
    let picture = r.label.contains("![") || r.label.to_ascii_lowercase().contains("<img");
    // A link may go to a line of the note: `#L1`.
    let note = r.target.split('#').next().unwrap_or(r.target);
    if let Some(title) = id_in(note, "note").and_then(|id| titles.get(&id))
        && !picture
    {
        let (link, key) = (format!("[[{title}]]"), links::key(title));
        // Not every title can stand in a link: one with a bracket, or none.
        if links::link_to(&link, &key).is_some() {
            linked.entry(key).or_insert_with(|| title.clone());
            return Becomes::Text(link);
        }
    }
    Becomes::Unchanged
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Status;
    use crate::import::{AttachmentKind, ImportItem};

    /// A whole note, with `with` in place of its fields.
    fn note(id: &str, title: &str, with: Value) -> Value {
        let mut note = json!({
            "_id": format!("note:{id}"), "title": title, "body": "", "bookId": "book:a",
            "status": "none", "tags": [], "pinned": false,
            "createdAt": 1_700_000_000_123_i64, "updatedAt": 1_700_000_100_456_i64,
        });
        note.as_object_mut()
            .unwrap()
            .extend(with.as_object().unwrap().clone());
        note
    }

    fn read(books: Value, tags: Value, notes: &[Value]) -> Found {
        let mut reader = Reader::new(books.as_array().unwrap(), tags.as_array().unwrap());
        for note in notes {
            reader.add(note);
        }
        reader.finish()
    }

    fn books() -> Value {
        json!([{"_id": "book:a", "name": "Work", "parentBookId": null}])
    }

    fn item<'a>(found: &'a Found, title: &str) -> &'a ImportItem {
        let item = found.items.iter().find(|i| i.title == title);
        item.unwrap_or_else(|| panic!("{title} isn't there"))
    }

    fn issues(found: &Found) -> Vec<(&str, &str)> {
        (found.issues.iter())
            .map(|i| (i.note_title.as_str(), i.message.as_str()))
            .collect()
    }

    #[test]
    fn books_become_nested_notebooks() {
        let books = json!([
            {"_id": "book:c", "name": "2024", "parentBookId": "book:b"},
            {"_id": "book:a", "name": "Work"},
            {"_id": "book:b", "name": "Plans", "parentBookId": "book:a"},
            {"_id": "book:lost", "name": "Lost", "parentBookId": "book:gone"},
            {"_id": "book:x", "name": "X", "parentBookId": "book:y"},
            {"_id": "book:y", "name": "Y", "parentBookId": "book:x"},
            {"_id": "book:nameless"}, null,
        ]);
        let within = |id: &str| {
            let found = read(
                books.clone(),
                json!([]),
                &[note("n", "N", json!({"bookId": id}))],
            );
            let item = item(&found, "N");
            (item.folder_path.join("/"), item.issues.clone())
        };
        assert_eq!(within("book:c"), ("Work/Plans/2024".into(), vec![]));
        assert_eq!(within("book:a"), ("Work".into(), vec![]));
        assert_eq!(within("book:lost"), ("Lost".into(), vec![]));
        assert_eq!(within("book:x"), ("Y/X".into(), vec![]));
        // The note is there, and says what it lost.
        let lost = vec!["Its notebook wasn't found".to_string()];
        assert_eq!(within("book:gone"), (String::new(), lost.clone()));
        assert_eq!(within("book:nameless"), (String::new(), lost));

        let deep: Vec<Value> = (0..5000)
            .map(|n| json!({"_id": format!("book:{n}"), "name": "b", "parentBookId": format!("book:{}", n + 1)}))
            .collect();
        let deep = read(
            json!(deep),
            json!([]),
            &[note("n", "N", json!({"bookId": "book:0"}))],
        );
        assert_eq!(item(&deep, "N").folder_path.len(), MAX_LEVELS + 1);
    }

    #[test]
    fn every_field_comes_across() {
        let tags = json!([
            {"_id": "tag:1", "name": "Ideas", "color": "blue"},
            {"_id": "tag:2", "name": "later", "color": "default"},
        ]);
        let full = json!({
            "tags": ["tag:2", "tag:1", "tag:gone"], "status": "onHold", "pinned": true,
            "body": "one\r\ntwo\u{FFFC}",
        });
        let found = read(
            books(),
            tags,
            &[
                note("Ab-1_x", "Full", full),
                note("0", "none", json!({})),
                note("1", "active", json!({"status": "active"})),
                note("2", "completed", json!({"status": "completed"})),
                note("3", "dropped", json!({"status": "dropped"})),
                note("4", "unknown", json!({"status": "paused"})),
                note(
                    "5",
                    "dateless",
                    json!({"createdAt": null, "updatedAt": 1.7e12}),
                ),
            ],
        );
        let full = item(&found, "Full");
        assert_eq!(full.source, "inkdrop:note:Ab-1_x");
        assert_eq!(full.tags, ["later", "Ideas"]);
        assert_eq!(full.status, Some(Status::OnHold));
        assert!(full.pinned && !full.trashed);
        assert_eq!(full.created_at, Some(1_700_000_000_123));
        assert_eq!(full.updated_at, Some(1_700_000_100_456));
        assert_eq!(full.body, "one\ntwo");
        assert_eq!(full.issues, ["Tag not found: tag:gone"]);
        let status = |title| item(&found, title).status;
        assert_eq!(status("none"), None);
        assert_eq!(status("active"), Some(Status::Active));
        assert_eq!(status("completed"), Some(Status::Completed));
        assert_eq!(status("dropped"), Some(Status::Dropped));
        assert!(item(&found, "none").issues.is_empty());
        assert!(!item(&found, "none").pinned);
        assert_eq!(status("unknown"), None);
        assert_eq!(
            item(&found, "unknown").issues,
            ["Status not imported: paused"]
        );
        let dateless = item(&found, "dateless");
        assert_eq!(dateless.updated_at, Some(1_700_000_000_000));
        assert_eq!(dateless.issues, ["Created date not found"]);
        assert_eq!(found.root_name, "From Inkdrop");
        assert_eq!(found.commit_message, "import:inkdrop");
        assert!(found.issues.is_empty());
    }

    #[test]
    fn a_note_is_added_once() {
        let mut reader = Reader::new(&[], &[]);
        assert!(reader.add(&note("a", "A", json!({}))));
        assert!(reader.add(&note("b", "B", json!({}))));
        assert!(!reader.add(&note("a", "A again", json!({}))));
        assert_eq!(reader.finish().items.len(), 2);
    }

    #[test]
    fn images_and_note_links() {
        let body = "![Map](inkdrop://file:abc) <img src=\"inkdrop://file:d-e_f\" alt=\"A pic\">\n\
                    [file](inkdrop://file:ghi)\n\
                    [any](inkdrop://note/xyz) [any](inkdrop://note:xyz) [any](inkdrop://note/note:xyz)\n\
                    [gone](inkdrop://note/nobody) [bin](inkdrop://note/bin) [odd](inkdrop://note/br)\n\
                    [![Pic](inkdrop://file:jkl)](inkdrop://note/xyz)\n\
                    `[any](inkdrop://note/xyz)` #word\n\
                    ```\n![Map](inkdrop://file:abc)\n```\n";
        let found = read(
            books(),
            json!([]),
            &[
                note("a", "A", json!({"body": body})),
                note("xyz", "The plan", json!({})),
                note("br", "a [b] c", json!({})),
                note("bin", "Old", json!({"bookId": "trash"})),
            ],
        );
        let a = item(&found, "A");
        assert_eq!(
            a.body,
            "\u{FFFC}0\u{FFFC} \u{FFFC}1\u{FFFC}\n\
             file \u{FFFC}2\u{FFFC}\n\
             [[The plan]] [[The plan]] [[The plan]]\n\
             [gone](inkdrop://note/nobody) [bin](inkdrop://note/bin) [odd](inkdrop://note/br)\n\
             [\u{FFFC}3\u{FFFC}](inkdrop://note/xyz)\n\
             `[any](inkdrop://note/xyz)` #word\n\
             ```\n![Map](inkdrop://file:abc)\n```\n"
        );
        let files: Vec<_> = (a.attachments.iter())
            .map(|f| {
                (
                    f.remote.as_deref().unwrap(),
                    f.alt.as_str(),
                    f.original.as_str(),
                )
            })
            .collect();
        assert_eq!(
            files,
            [
                ("file:abc", "Map", "![Map](inkdrop://file:abc)"),
                (
                    "file:d-e_f",
                    "A pic",
                    "<img src=\"inkdrop://file:d-e_f\" alt=\"A pic\">"
                ),
                ("file:ghi", "", "[file](inkdrop://file:ghi)"),
                ("file:jkl", "Pic", "![Pic](inkdrop://file:jkl)"),
            ]
        );
        for f in &a.attachments {
            assert_eq!(f.kind, AttachmentKind::Image);
            assert_eq!(Some(&f.name), f.remote.as_ref());
            assert!(f.path.is_none() && f.bytes.is_none());
        }
        assert!(a.tags.is_empty() && a.issues.is_empty(), "{:?}", a.issues);
    }

    #[test]
    fn ids_and_links_as_inkdrops_docs_write_them() {
        let body = "![x](inkdrop://file:Bk5Ivk0T:HJu6tyRT) [a](inkdrop://note/Bk5Ivk0T:HJu6tyRT)\n\
                    [b](inkdrop://note:Bk5Ivk0T:HJu6tyRT#L1) [c](inkdrop://note/-dKJeWShi#L12)";
        let found = read(
            books(),
            json!([]),
            &[
                note("a", "A", json!({"body": body})),
                note("Bk5Ivk0T:HJu6tyRT", "Colon", json!({})),
                note("-dKJeWShi", "Dash", json!({})),
            ],
        );
        let a = item(&found, "A");
        assert_eq!(a.body, "\u{FFFC}0\u{FFFC} [[Colon]]\n[[Colon]] [[Dash]]");
        let remote = a.attachments[0].remote.as_deref();
        assert_eq!(remote, Some("file:Bk5Ivk0T:HJu6tyRT"));
        assert!(a.issues.is_empty(), "{:?}", a.issues);
    }

    #[test]
    fn a_link_to_one_of_two_notes_with_its_title_is_listed() {
        let link = json!({"body": "[a](inkdrop://note/1) [b](inkdrop://note/2)"});
        let found = read(
            books(),
            json!([]),
            &[
                note("a", "A", link),
                note("1", "Plan", json!({})),
                note("2", "plan", json!({})),
                note("3", "Other", json!({})),
                note("4", "Other", json!({})),
            ],
        );
        assert_eq!(
            issues(&found),
            [(
                "Plan",
                "2 notes are called “Plan”: links to it open one of them"
            )]
        );
    }

    #[test]
    fn an_id_is_never_a_path() {
        let ids = ["../notes", "a?b", "a%2fb", "a/b", "a#b", "", "..", "ü"];
        let line = |id: &str| format!("![x](inkdrop://file:{id}) [y](inkdrop://note/{id})\n");
        let body: String = ids.iter().map(|id| line(id)).collect();
        let found = read(books(), json!([]), &[note("a", "A", json!({"body": body}))]);
        let a = item(&found, "A");
        // Only behind a note's id a `#` is a line.
        assert_eq!(a.body, body.replace("[y](inkdrop://note/a#b)", "[[A]]"));
        assert!(a.attachments.is_empty());
        // Still in the text, and listed: a picture that doesn't come across is never kept quiet.
        assert_eq!(a.issues.len(), ids.len());
        assert_eq!(a.issues[0], "Image not imported: inkdrop://file:../notes");
    }

    #[test]
    fn trash_comes_last() {
        let found = read(
            books(),
            json!([]),
            &[
                note("1", "One", json!({"bookId": "trash"})),
                note("2", "Two", json!({})),
                note("3", "Three", json!({"bookId": "template"})),
                note("4", "Four", json!({"bookId": "trash"})),
                note("5", "Five", json!({})),
            ],
        );
        let titles: Vec<_> = found.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Two", "Five", "One", "Four"]);
        assert_eq!(found.trashed, 2);
        assert!(found.items[2..].iter().all(|i| i.trashed));
        assert!(found.items[2].folder_path.is_empty() && found.items[2].issues.is_empty());
        assert!(found.issues.is_empty());
    }

    #[test]
    fn an_odd_note_is_listed() {
        let big = "x".repeat(10 * 1024 * 1024 + 1);
        let found = read(
            books(),
            json!([]),
            &[
                note("1", "Fine", json!({})),
                note("2", "No text", json!({"body": null})),
                note("3", "", json!({"title": 7})),
                note("4", "", json!({"title": null})),
                Value::Null,
                note("5", "Big", json!({"body": big})),
                note("6", "Also fine", json!({})),
            ],
        );
        let titles: Vec<_> = found.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Fine", "Also fine"]);
        let odd = "Not imported: Inkdrop's answer for this note isn't complete";
        assert_eq!(
            issues(&found),
            [
                ("No text", odd),
                ("7", odd),
                ("note:4", odd),
                ("Untitled", odd),
                ("Big", "Not imported: the note is over 10 MB"),
            ]
        );
    }

    #[test]
    fn colours_are_the_nearest_and_merged_tags_are_listed() {
        let colors = [
            ("red", Some("#E07A5F")),
            ("orange", Some("#E07A5F")),
            ("pink", Some("#E07A5F")),
            ("brown", Some("#E07A5F")),
            ("yellow", Some("#F2A93B")),
            ("olive", Some("#5FC4A6")),
            ("green", Some("#5FC4A6")),
            ("teal", Some("#5FC4A6")),
            ("blue", Some("#7AA7FF")),
            ("violet", Some("#B79CF2")),
            ("purple", Some("#B79CF2")),
            ("default", None),
            ("grey", None),
            ("black", None),
        ];
        let mut tags: Vec<Value> = (colors.iter())
            .map(|(c, _)| json!({"_id": format!("tag:{c}"), "name": c, "color": c}))
            .collect();
        tags.extend([
            json!({"_id": "tag:1", "name": "Work", "color": "default"}),
            json!({"_id": "tag:2", "name": "work", "color": "blue"}),
            json!({"_id": "tag:3", "name": "red"}),
            json!({"_id": "tag:4"}),
            json!(7),
        ]);
        let both = note("a", "A", json!({"tags": ["tag:1", "tag:2"]}));
        let found = read(books(), json!(tags), &[both]);
        for (name, color) in colors {
            assert_eq!(
                found.tag_colors.get(name).map(String::as_str),
                color,
                "{name}"
            );
        }
        assert_eq!(found.tag_colors["work"], "#7AA7FF");
        assert_eq!(
            issues(&found),
            [("Tags", "Work, work are one tag in Waymark")]
        );
        assert_eq!(item(&found, "A").tags, ["Work", "work"]);
    }
}
