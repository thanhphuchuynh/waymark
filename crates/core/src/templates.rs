use serde::Serialize;

use crate::{
    Error, MediaText, NewNote, NoteFilter, NoteMeta, Result, Vault,
    images::references,
    reminder::{check_local, parse_date},
};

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

/// Refuses what isn't a day and a 24-hour time, before it gets into a title or a text.
fn check_stamp(date: &str, time: &str) -> Result<()> {
    // The length too: jiff also reads a year before 0, written with more digits.
    if parse_date(date).is_none() || date.len() != 10 {
        return Err(Error::Invalid(format!("`{date}` is not a YYYY-MM-DD date")));
    }
    check_local(&format!("{date}T{time}"), "UTC").map(drop)
}

fn not_a_template() -> Error {
    Error::Invalid("That note isn't a template".into())
}

impl Vault {
    /// The metadata of `id`, if it is a template that can be used.
    fn live_template(&mut self, id: &str) -> Result<Option<NoteMeta>> {
        let meta = match self.meta_of(id) {
            Err(Error::NotFound(_)) => return Ok(None),
            meta => meta?,
        };
        // A locked note's metadata never says template, so its key isn't asked for.
        Ok((meta.template && !meta.trashed).then_some(meta))
    }

    /// Where a daily or template note goes when no notebook was chosen: Inbox if the template
    /// is here and isn't private, else its own notebook or the "Personal" one. One that isn't
    /// here (purged, not received yet) counts as private.
    fn template_home(&mut self, template: Option<&NoteMeta>) -> Result<Option<String>> {
        if template.is_some_and(|m| !self.is_private(m)) {
            return Ok(None);
        }
        match template.and_then(|m| m.notebook_id.as_deref()) {
            Some(own) if self.workspace.exists(own) => Ok(Some(own.to_string())),
            _ => self.personal_home().map(Some),
        }
    }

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
        check_stamp(date, time)?;
        let meta = self
            .live_template(template_id)?
            .ok_or_else(not_a_template)?;
        let notebook_id = match notebook_id {
            Some(chosen) => Some(chosen.to_string()),
            None => self.template_home(Some(&meta))?,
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

    /// Saves it, by `agent` (None: the user). Once the note is saved it stays: recognised text
    /// that can't be saved with it goes at the next flush, or is recognised again.
    pub(crate) fn create_filled(&mut self, f: &Filled, agent: Option<&str>) -> Result<String> {
        let id = self.create_complete_note_as(&f.note, agent)?.id;
        for (hash, text) in &f.media {
            if self.set_media_text(&id, hash, text).is_err() {
                self.dirty.insert(id.clone());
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

    /// The daily template's id as it was chosen, also when that note can't be used any more.
    pub fn daily_template(&self) -> Option<String> {
        self.workspace.daily_template()
    }

    pub fn set_daily_template(&mut self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id
            && self.live_template(id)?.is_none()
        {
            return Err(not_a_template());
        }
        self.workspace.set_daily_template(id);
        self.save_workspace()
    }

    /// The note titled `date`, made from the daily template if there is none yet: blank when
    /// none is set or it can't be used.
    pub fn daily_note(
        &mut self,
        date: &str,
        time: &str,
        notebook_id: Option<&str>,
    ) -> Result<OpenedNote> {
        check_stamp(date, time)?;
        if let Some(id) = self.find_daily(date)? {
            return Ok(OpenedNote {
                id,
                cursor: None,
                created: false,
            });
        }
        if let Some(id) = self.daily_template()
            && self.live_template(&id)?.is_some()
        {
            return self.new_from_template(&id, Some(date), notebook_id, date, time);
        }
        // Blank, but kept as private as the daily template that was set.
        let notebook_id = match (notebook_id, self.daily_template()) {
            (Some(chosen), _) => Some(chosen.to_string()),
            (None, None) => None,
            (None, Some(id)) => {
                let meta = match self.meta_of(&id) {
                    Err(Error::NotFound(_)) => None,
                    meta => Some(meta?),
                };
                self.template_home(meta.as_ref())?
            }
        };
        let note = NewNote {
            title: date.into(),
            notebook_id,
            ..Default::default()
        };
        Ok(OpenedNote {
            id: self.create_complete_note(&note)?.id,
            cursor: None,
            created: true,
        })
    }

    /// The last created note titled `date`, a locked one too: never one in Trash or a template.
    fn find_daily(&self, date: &str) -> Result<Option<String>> {
        // ponytail: reads every summary; add a title column if ⇧⌘D gets slow
        Ok(self
            .list_notes(&NoteFilter::default())?
            .into_iter()
            .map(|s| s.meta)
            .filter(|m| !m.template && m.title.trim() == date)
            // Ties go to the larger id, so every device opens the same one.
            .max_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)))
            .map(|m| m.id))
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
