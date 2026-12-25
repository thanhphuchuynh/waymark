use serde::Serialize;

use crate::{Error, MediaText, NewNote, Result, Vault, images::references};

/// A note to open in the editor.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenedNote {
    pub id: String,
    /// UTF-16, in the new text.
    pub cursor: Option<u32>,
    /// false: it was there already.
    pub created: bool,
}

/// `text` with `{{title}}`, `{{date}}` and `{{time}}` filled in and every `{{cursor}}` removed,
/// and where the first one was (UTF-16). Read once, so what is filled in isn't filled again.
fn fill(text: &str, title: &str, date: &str, time: &str) -> (String, Option<u32>) {
    let names = [("{{title}}", title), ("{{date}}", date), ("{{time}}", time)];
    let mut out = String::with_capacity(text.len());
    let (mut rest, mut cursor) = (text, None);
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(after) = rest.strip_prefix("{{cursor}}") {
            cursor.get_or_insert_with(|| out.encode_utf16().count() as u32);
            rest = after;
        } else if let Some((name, value)) = names.iter().find(|(n, _)| rest.starts_with(n)) {
            out.push_str(value);
            rest = &rest[name.len()..];
        } else {
            out.push('{'); // only one: `{{{title}}` has a name at the next brace
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    (out, cursor)
}

/// A template filled in, not saved yet.
pub(crate) struct Filled {
    pub(crate) note: NewNote,
    pub(crate) cursor: Option<u32>,
    pub(crate) media: Vec<(String, MediaText)>,
}

fn not_a_template() -> Error {
    Error::Invalid("That note isn't a template".into())
}

impl Vault {
    /// With no `title`, the template's own; with no notebook, Inbox, but a Personal
    /// template's note stays Personal.
    #[allow(clippy::wrong_self_convention)] // "from a template", not a conversion
    pub(crate) fn from_template(
        &mut self,
        template_id: &str,
        title: Option<&str>,
        notebook_id: Option<&str>,
        date: &str,
        time: &str,
    ) -> Result<Filled> {
        let meta = self.meta_of(template_id).map_err(|e| match e {
            Error::NotFound(_) => not_a_template(),
            e => e,
        })?;
        // A locked note's metadata never says template, so its key isn't asked for.
        if !meta.template || meta.trashed {
            return Err(not_a_template());
        }
        let notebook_id = match (notebook_id, &meta.notebook_id) {
            (Some(chosen), _) => Some(chosen.to_string()),
            (None, Some(own)) if self.is_private(&meta) => match self.workspace.exists(own) {
                true => Some(own.clone()),
                false => Some(self.personal_home()?),
            },
            _ => None,
        };
        let title = match title {
            Some(t) if !t.is_empty() => t.to_string(),
            _ => fill(&meta.title, "", date, time).0.trim().to_string(),
        };
        let doc = self.doc(template_id)?;
        let (body, cursor) = fill(&doc.body(), &title, date, time);
        let mut media = doc.media_texts();
        media.retain(|(hash, _)| references(&body).any(|h| h == hash));
        let note = NewNote {
            title,
            body,
            notebook_id,
            tags: meta.tags,
            status: meta.status,
            ..Default::default()
        };
        Ok(Filled {
            note,
            cursor,
            media,
        })
    }

    /// Saves it, by `agent` (None: the user): the whole note, or none.
    pub(crate) fn create_filled(&mut self, f: &Filled, agent: Option<&str>) -> Result<String> {
        let id = self.create_complete_note_as(&f.note, agent)?.id;
        for (hash, text) in &f.media {
            if let Err(e) = self.set_media_text(&id, hash, text) {
                let _ = self.purge_local(&id); // the first error is the one to report
                return Err(e);
            }
        }
        Ok(id)
    }

    /// A new note from a template, filled in with `title`, `date` and `time`.
    pub fn new_from_template(
        &mut self,
        template_id: &str,
        title: Option<&str>,
        notebook_id: Option<&str>,
        date: &str,
        time: &str,
    ) -> Result<OpenedNote> {
        let filled = self.from_template(template_id, title, notebook_id, date, time)?;
        Ok(OpenedNote {
            id: self.create_filled(&filled, None)?,
            cursor: filled.cursor,
            created: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str) -> (String, Option<u32>) {
        fill(text, "T", "2026-12-26", "09:05")
    }

    #[test]
    fn fills_the_four_names() {
        assert_eq!(t("# {{title}} {{date}} {{time}}").0, "# T 2026-12-26 09:05");
        assert_eq!(
            t("`{{date}}`\n```\n{{time}}\n```").0,
            "`2026-12-26`\n```\n09:05\n```"
        );
        assert_eq!(t("a{{cursor}}b"), ("ab".into(), Some(1)));
    }

    #[test]
    fn leaves_the_rest_as_written() {
        let text = "{{ title }} {{Date}} {{date:YYYY}} {{name}} {{ }} {{{{ {{title} {{";
        assert_eq!(t(text), (text.into(), None));
    }

    #[test]
    fn braces_around_a_name_stay() {
        assert_eq!(t("{{{title}}}").0, "{T}");
    }

    #[test]
    fn what_was_filled_in_is_not_filled_again() {
        let title = "{{date}} {{cursor}}";
        assert_eq!(fill("{{title}}", title, "d", "t"), (title.into(), None));
    }

    #[test]
    fn the_cursor_is_the_first_one_in_utf16() {
        assert_eq!(
            t("👋 {{title}} {{cursor}}x{{cursor}}"),
            ("👋 T x".into(), Some(5))
        );
        assert_eq!(t("e\u{301}{{cursor}}").1, Some(2));
    }

    #[test]
    fn a_long_run_of_braces_is_read_once() {
        let text = "{{".repeat(500_000);
        let start = std::time::Instant::now();
        assert_eq!(t(&text).0, text);
        assert!(start.elapsed().as_secs() < 10);
    }
}
