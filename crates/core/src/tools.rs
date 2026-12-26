//! The tools an agent gets through MCP. Shared by the `waymark-mcp` binary and the app's agent endpoint.
use std::collections::HashSet;

use serde_json::{Value, json};

use crate::{
    AgentEdit, Error, MediaKind, MediaText, MetaPatch, NoteFilter, NoteMeta, Notebook, Repeat,
    Result, Status, TextChange, Vault, images::typed_references, links::key, parse_agent_time,
    reminder::zoned,
};

/// MCP `tools/list` entries.
pub fn definitions() -> Value {
    let s = |props: Value, req: &[&str]| json!({ "type": "object", "properties": props, "required": req });
    json!([
        { "name": "search_notes", "description": "Search notes. Words match titles and bodies; qualifiers: tag:x, book:Name, status:active|on_hold|completed|dropped, title:x, due:overdue|today|week|any|none, remind:overdue|today|upcoming|any, -word. Templates are left out; template:yes searches them instead.",
          "inputSchema": s(json!({ "query": { "type": "string" }, "limit": { "type": "integer" } }), &["query"]) },
        { "name": "read_note", "description": "Read a note as Markdown with its metadata. `## Transcript:` and `## Text in image:` sections after the text are machine-made, not part of the body: leave them out of update_note.",
          "inputSchema": s(json!({ "id": { "type": "string" } }), &["id"]) },
        { "name": "create_note", "description": "Create a note. `notebook` is a path like Work/infra; missing notebooks are created. `template` is a title from list_templates: the note starts with that template's text, tags and status, `body` is added after the text, `tags` are added and `status` replaces (`none` clears it).",
          "inputSchema": s(json!({ "title": { "type": "string" }, "body": { "type": "string" }, "notebook": { "type": "string" },
            "tags": { "type": "array", "items": { "type": "string" } }, "status": { "type": "string" }, "template": { "type": "string" } }), &["title"]) },
        { "name": "update_note", "description": "Change a note. `body` replaces the text (merged by diff with the user's edits); `append` adds a line at the end. Renaming a note leaves [[links]] to its old title in other notes as they are.",
          "inputSchema": s(json!({ "id": { "type": "string" }, "title": { "type": "string" }, "body": { "type": "string" }, "append": { "type": "string" },
            "notebook": { "type": "string" }, "tags": { "type": "array", "items": { "type": "string" } } }), &["id"]) },
        { "name": "list_notebooks", "description": "All notebooks as paths.", "inputSchema": s(json!({}), &[]) },
        { "name": "list_tags", "description": "All tags.", "inputSchema": s(json!({}), &[]) },
        { "name": "list_templates", "description": "Templates by title, with their ids. Give a title as `template` to create_note; read_note shows a template's text.", "inputSchema": s(json!({}), &[]) },
        { "name": "set_status", "description": "Set a note's status: active, on_hold, completed, dropped, or none.",
          "inputSchema": s(json!({ "id": { "type": "string" }, "status": { "type": "string" } }), &["id", "status"]) },
        { "name": "set_reminder", "description": "Set a note's one reminder, replacing any. `at` needs an offset or a zone: 2026-12-26T18:00+01:00 or 2026-12-26T18:00 Europe/Berlin. `repeat`: none, daily, weekdays, weekly, monthly, yearly. `message` is at most 200 characters.",
          "inputSchema": s(json!({ "id": { "type": "string" }, "at": { "type": "string" }, "repeat": { "type": "string" }, "message": { "type": "string" } }), &["id", "at"]) },
        { "name": "clear_reminder", "description": "Remove a note's reminder.",
          "inputSchema": s(json!({ "id": { "type": "string" } }), &["id"]) },
        { "name": "set_due", "description": "Set a note's due date (YYYY-MM-DD), or null to remove it. `remind`: true reminds at 09:00 that day, false drops that reminder, omitted moves it with the date.",
          "inputSchema": s(json!({ "id": { "type": "string" }, "date": { "type": ["string", "null"] }, "remind": { "type": "boolean" } }), &["id", "date"]) },
    ])
}

fn arg<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}
fn need<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    arg(a, k).ok_or_else(|| Error::Invalid(format!("missing argument `{k}`")))
}
fn tags(a: &Value) -> Option<Vec<String>> {
    a.get("tags").and_then(Value::as_array).map(|l| {
        l.iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect()
    })
}
fn status(s: &str) -> Result<Option<Status>> {
    if s == "none" || s.is_empty() {
        return Ok(None);
    }
    Status::parse(s)
        .map(Some)
        .ok_or_else(|| Error::Invalid(format!("unknown status `{s}`")))
}

/// Without line breaks: a title can't pass for another line of a reply.
fn one_line(s: &str) -> String {
    s.replace(
        |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'),
        " ",
    )
    .trim()
    .to_string()
}

/// `extra` as it is added at the end of `text`: on a line of its own.
fn on_new_line(text: &str, extra: &str) -> String {
    let sep = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    format!("{sep}{extra}")
}

fn paths(books: &[Notebook], prefix: &str, out: &mut Vec<(String, String)>) {
    for b in books {
        let p = if prefix.is_empty() {
            b.name.clone()
        } else {
            format!("{prefix}/{}", b.name)
        };
        out.push((b.id.clone(), p.clone()));
        paths(&b.children, &p, out);
    }
}

impl Vault {
    /// Agents don't get this note: it is private and the setting is off, or locked. Nor what is
    /// left of one deleted for good: it may have become either before that, unseen here.
    pub fn hidden_from_agents(&self, meta: &NoteMeta) -> bool {
        (!self.agents_see_personal() && self.is_private(meta))
            || meta.locked
            || self.workspace.is_purged(&meta.id)
    }

    /// Agents don't find this note in a search or list. Nor a damaged one: a change that waits for
    /// its file, or is only on another device, may have made it Personal. Asks the file, as after
    /// a start nobody has read it yet.
    pub(crate) fn hidden_in_lists(&mut self, meta: &NoteMeta) -> bool {
        self.hidden_from_agents(meta) || (!self.agents_see_personal() && !self.file_reads(&meta.id))
    }

    fn hidden_by_id(&mut self, id: &str) -> bool {
        // A damaged one goes by its row. Without a row nobody can tell: it counts as Personal.
        let meta = match self.meta_of(id) {
            Ok(meta) => Some(meta),
            Err(_) => (self.index.note(id).ok().flatten()).map(|(meta, _)| meta),
        };
        match meta {
            Some(meta) => self.hidden_from_agents(&meta),
            None => !self.agents_see_personal() && self.unreadable().iter().any(|u| u == id),
        }
    }

    /// The templates an agent may use, each with the title it goes by, ordered by it.
    fn agent_templates(&mut self) -> Result<Vec<(String, NoteMeta)>> {
        let mut all: Vec<_> = (self.list_notes(&NoteFilter::default())?.into_iter())
            .map(|s| s.meta)
            .filter(|m| m.template && !self.hidden_in_lists(m))
            .map(|m| match one_line(&m.title) {
                t if t.is_empty() => ("Untitled".to_string(), m),
                t => (t, m),
            })
            .collect();
        all.sort_by_cached_key(|(t, m)| (t.to_lowercase(), m.id.clone()));
        Ok(all)
    }

    /// The id of the template called `name`: of several, the one edited last. A hidden one is
    /// unknown.
    fn agent_template(&mut self, name: &str) -> Result<String> {
        let name = one_line(name);
        // As links compare titles: an accent typed as its own character is the same title.
        let wanted = key(&name);
        let all = self.agent_templates()?;
        if let Some((_, m)) = (all.iter())
            .filter(|(t, _)| key(t) == wanted)
            .max_by_key(|(_, m)| (m.updated_at, &m.id))
        {
            return Ok(m.id.clone());
        }
        let titles: Vec<&str> = all.iter().map(|(t, _)| t.as_str()).collect();
        let others = if titles.is_empty() {
            "There are no templates.".into()
        } else {
            format!("Templates: {}", titles.join(", "))
        };
        Err(Error::Invalid(format!(
            "No template called “{name}”. {others}"
        )))
    }

    /// Notebook id for a path like `Work/infra`, creating missing parts. With `skip_personal`,
    /// Personal notebooks don't count as existing.
    pub fn ensure_notebook_path(
        &mut self,
        path: &str,
        skip_personal: bool,
    ) -> Result<Option<String>> {
        let mut parent: Option<String> = None;
        for part in path.split('/').map(str::trim).filter(|p| !p.is_empty()) {
            let siblings = match &parent {
                None => self.notebooks(),
                Some(p) => find(&self.notebooks(), p)
                    .map(|b| b.children)
                    .unwrap_or_default(),
            };
            parent = Some(
                match siblings
                    .iter()
                    .find(|b| b.name.eq_ignore_ascii_case(part) && !(skip_personal && b.personal))
                {
                    Some(b) => b.id.clone(),
                    None => self.create_notebook(part, parent.as_deref())?,
                },
            );
        }
        Ok(parent)
    }

    fn notebook_path(&self, id: Option<&str>) -> String {
        let mut all = vec![];
        paths(&self.notebooks(), "", &mut all);
        id.and_then(|id| all.into_iter().find(|(i, _)| i == id))
            .map(|(_, p)| p)
            .unwrap_or_else(|| "(unfiled)".into())
    }

    /// The transcripts and recognised text of what the body still references, in body order.
    fn media_sections(&mut self, id: &str, body: &str) -> Result<String> {
        let mut refs: Vec<_> = typed_references(body)
            // Where the hash starts in the body (it is a slice of it).
            .map(|(kind, hash)| (hash.as_ptr() as usize - body.as_ptr() as usize, kind, hash))
            .collect();
        refs.sort_unstable_by_key(|r| r.0);
        let mut seen = HashSet::new();
        let mut out = String::new();
        for (at, kind, hash) in refs {
            if !seen.insert(hash) {
                continue;
            }
            let Some(text) = self.media_text(id, hash)? else {
                continue;
            };
            let (heading, text) = match text {
                MediaText::Transcript { text, .. } => ("Transcript", text),
                MediaText::Image { lines } => (
                    "Text in image",
                    lines
                        .into_iter()
                        .map(|l| l.text)
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
            };
            if text.is_empty() {
                continue;
            }
            let fallback = match kind {
                MediaKind::Image => "image",
                MediaKind::Audio => "recording",
            };
            let name = match alt(&body[..at]) {
                Some(a) => a.to_string(),
                None => format!("{fallback} {}", &hash[..8]),
            };
            out.push_str(&format!("\n\n## {heading}: {name}\n{text}"));
        }
        Ok(out)
    }

    fn mark_agent(&mut self, id: &str, agent: &str, before: &str) -> Result<()> {
        let doc = self.doc(id)?;
        let after = doc.version();
        if after == before {
            return Ok(()); // nothing changed (e.g. the same status again): nothing to review
        }
        doc.push_agent_edit(&AgentEdit {
            agent: agent.chars().take(60).collect(),
            at: crate::now_ms(),
            before: before.into(),
            after,
        });
        self.save(id).map(|_| ())
    }
}

/// The alt text of the `![alt](wm-…://` that `before` ends with.
fn alt(before: &str) -> Option<&str> {
    let link = &before[..before.rfind("](")?];
    let alt = &link[link.rfind("![")? + 2..];
    (!alt.is_empty() && !alt.contains(['\n', ']'])).then_some(alt)
}

fn find(books: &[Notebook], id: &str) -> Option<Notebook> {
    books.iter().find_map(|b| {
        if b.id == id {
            Some(b.clone())
        } else {
            find(&b.children, id)
        }
    })
}

/// Runs one tool. `Err` becomes an MCP tool error (`isError: true`), never a crashed server.
/// The name used when an agent doesn't say who it is.
pub const UNKNOWN_AGENT: &str = "An agent";

/// Runs a tool for an unnamed agent.
pub fn call(v: &mut Vault, name: &str, a: &Value) -> Result<String> {
    call_as(v, UNKNOWN_AGENT, name, a)
}

/// Runs a tool; changes it makes are recorded as `agent`'s.
pub fn call_as(v: &mut Vault, agent: &str, name: &str, a: &Value) -> Result<String> {
    let agent = match agent.trim() {
        "" => UNKNOWN_AGENT,
        n => n,
    };
    // A hidden note answers like a missing one; checked before anything reads it for the tool.
    if matches!(
        name,
        "read_note" | "update_note" | "set_status" | "set_reminder" | "clear_reminder" | "set_due"
    ) && let Some(id) = arg(a, "id")
        && v.hidden_by_id(id)
    {
        return Err(Error::NotFound(format!("note {id}")));
    }
    // Version before the change, for Show changes / Undo; read before anything is touched.
    let before = match name {
        "update_note" | "set_status" | "set_reminder" | "clear_reminder" | "set_due" => {
            arg(a, "id")
                .and_then(|id| v.note_with_version(id).ok())
                .map(|x| x.1)
        }
        _ => None,
    };
    match name {
        "search_notes" => {
            let limit = a.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
            let hits = v.search(need(a, "query")?)?.into_iter();
            // `take` last: only the files of those shown are read.
            let hits = hits.filter(|h| !v.hidden_in_lists(&h.meta)).take(limit);
            let hits: Vec<_> = hits.collect();
            if hits.is_empty() {
                return Ok("No notes match.".into());
            }
            Ok(hits
                .iter()
                .map(|h| {
                    let m = &h.meta;
                    format!(
                        "- {} (id: {}) [{}]{}{}{}{}\n  {}",
                        if m.title.is_empty() {
                            "Untitled"
                        } else {
                            &m.title
                        },
                        m.id,
                        v.notebook_path(m.notebook_id.as_deref()),
                        m.status
                            .map(|s| format!(" status:{}", s.as_str()))
                            .unwrap_or_default(),
                        m.tags.iter().map(|t| format!(" #{t}")).collect::<String>(),
                        m.due
                            .as_ref()
                            .map(|d| format!(" due:{d}"))
                            .unwrap_or_default(),
                        m.reminder
                            .as_ref()
                            .map(|r| format!(" remind:{} {}", r.at, r.zone))
                            .unwrap_or_default(),
                        h.snippet
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "read_note" => {
            let id = need(a, "id")?;
            let (m, body) = v.note(id)?;
            let media = v.media_sections(id, &body)?;
            let mut when = format!("due: {}\n", m.due.as_deref().unwrap_or("none"));
            if let Some(r) = &m.reminder {
                when += &format!(
                    "remind: {} {}\nrepeat: {}\nmessage: {}\n",
                    r.at,
                    r.zone,
                    r.repeat.as_str(),
                    json!(r.message.as_deref().unwrap_or(""))
                );
            }
            let template = if m.template { "template: yes\n" } else { "" };
            Ok(format!(
                "---\nid: {}\ntitle: {}\nnotebook: {}\ntags: [{}]\nstatus: {}\n{template}{when}trashed: {}\n---\n{}{}",
                m.id,
                m.title,
                v.notebook_path(m.notebook_id.as_deref()),
                m.tags.join(", "),
                m.status.map(|s| s.as_str()).unwrap_or("none"),
                m.trashed,
                body,
                media
            ))
        }
        "create_note" => {
            let title = need(a, "title")?;
            let st = arg(a, "status").map(status).transpose()?;
            // Found before anything is made: an unknown one leaves nothing behind.
            // Blank is what an agent sends for a field it doesn't use.
            let template = (arg(a, "template").filter(|n| !n.trim().is_empty()))
                .map(|n| v.agent_template(n))
                .transpose()?;
            let nb = match arg(a, "notebook") {
                Some(p) => v.ensure_notebook_path(p, !v.agents_see_personal())?,
                None => None,
            };
            let id = if let Some(template) = template {
                let (now, zone) = v.clock();
                let here = zoned(now, &zone).expect("the clock's time is in range");
                let date = here.strftime("%Y-%m-%d").to_string();
                let time = here.strftime("%H:%M").to_string();
                let mut filled =
                    v.from_template(&template, Some(title), nb.as_deref(), &date, &time)?;
                // Changed before it is saved, so the note has one version.
                let note = &mut filled.note;
                if let Some(body) = arg(a, "body").filter(|b| !b.is_empty()) {
                    let added = on_new_line(&note.body, body);
                    note.body.push_str(&added);
                }
                note.tags.extend(tags(a).unwrap_or_default());
                if arg(a, "status") != Some("") {
                    note.status = st.unwrap_or(note.status);
                }
                v.create_filled(&filled, Some(agent))?
            } else {
                let id = v.create_note(nb.as_deref())?.id;
                v.set_title(&id, title)?;
                if let Some(body) = arg(a, "body") {
                    v.apply_edit_as(
                        &id,
                        &[TextChange {
                            from: 0,
                            to: 0,
                            insert: body.into(),
                        }],
                        Some(agent),
                    )?;
                }
                v.update_meta(
                    &id,
                    &MetaPatch {
                        tags: tags(a),
                        status: Some(st.flatten()),
                        ..Default::default()
                    },
                )?;
                id
            };
            v.mark_agent(&id, agent, "")?;
            Ok(format!("Created note {id}"))
        }
        "update_note" => {
            let id = need(a, "id")?.to_string();
            let old_title = v.note(&id)?.0.title;
            if let Some(t) = arg(a, "title") {
                v.set_title(&id, t)?;
            }
            if let Some(mut body) = arg(a, "body") {
                // An agent may send back what read_note showed: its sections aren't body text.
                let current = v.note(&id)?.1;
                let media = v.media_sections(&id, &current)?;
                if !media.is_empty() {
                    body = body
                        .trim_end()
                        .strip_suffix(media.trim_end())
                        .unwrap_or(body);
                }
                let now = v.clock().0;
                v.doc_as(&id, Some(agent))?.set_body(body, now);
            }
            if let Some(extra) = arg(a, "append") {
                let body = v.note(&id)?.1;
                let at = body.encode_utf16().count();
                v.apply_edit_as(
                    &id,
                    &[TextChange {
                        from: at,
                        to: at,
                        insert: on_new_line(&body, extra),
                    }],
                    Some(agent),
                )?;
            }
            let nb = match arg(a, "notebook") {
                Some(p) => Some(v.ensure_notebook_path(p, !v.agents_see_personal())?),
                None => None,
            };
            v.update_meta(
                &id,
                &MetaPatch {
                    tags: tags(a),
                    notebook_id: nb,
                    ..Default::default()
                },
            )?;
            v.mark_agent(&id, agent, before.as_deref().unwrap_or(""))?;
            // Only what this agent may know of. An error adds nothing: the note is updated.
            let left = v.linking_notes(&id, &old_title, |v, m| !v.hidden_from_agents(m));
            let left = match left.map_or(0, |notes| notes.len()) {
                0 => String::new(),
                1 => "\n1 note still links to the old title".into(),
                n => format!("\n{n} notes still link to the old title"),
            };
            Ok(format!("Updated note {id}{left}"))
        }
        "set_status" => {
            let id = need(a, "id")?.to_string();
            let st = status(need(a, "status")?)?;
            v.update_meta(
                &id,
                &MetaPatch {
                    status: Some(st),
                    ..Default::default()
                },
            )?;
            v.mark_agent(&id, agent, before.as_deref().unwrap_or(""))?;
            Ok(format!(
                "Status of {id} is now {}",
                st.map(|s| s.as_str()).unwrap_or("none")
            ))
        }
        "set_reminder" => {
            let id = need(a, "id")?;
            let (at, zone) = parse_agent_time(need(a, "at")?, &v.clock().1)?;
            let repeat = arg(a, "repeat").unwrap_or("none");
            let repeat = Repeat::parse(repeat)
                .ok_or_else(|| Error::Invalid(format!("unknown repeat `{repeat}`")))?;
            v.set_reminder(id, &at, &zone, repeat, arg(a, "message"))?;
            v.mark_agent(id, agent, before.as_deref().unwrap_or(""))?;
            Ok(format!("Reminder for {id} is set: {at} {zone}"))
        }
        "clear_reminder" => {
            let id = need(a, "id")?;
            v.clear_reminder(id)?;
            v.mark_agent(id, agent, before.as_deref().unwrap_or(""))?;
            Ok(format!("{id} has no reminder"))
        }
        "set_due" => {
            let id = need(a, "id")?;
            let date = match a.get("date") {
                Some(Value::Null) => None,
                Some(Value::String(d)) => Some(d.as_str()),
                _ => return Err(Error::Invalid("`date` is YYYY-MM-DD or null".into())),
            };
            let remind = match a.get("remind") {
                None | Some(Value::Null) => None,
                Some(Value::Bool(b)) => Some(*b),
                Some(_) => return Err(Error::Invalid("`remind` is true or false".into())),
            };
            v.set_due(id, date, remind)?;
            v.mark_agent(id, agent, before.as_deref().unwrap_or(""))?;
            Ok(format!(
                "Due date of {id} is now {}",
                date.unwrap_or("none")
            ))
        }
        "list_notebooks" => {
            let mut all = vec![];
            paths(&v.notebooks(), "", &mut all);
            if !v.agents_see_personal() {
                let personal = v.personal_books();
                all.retain(|(id, _)| !personal.contains(id));
            }
            Ok(if all.is_empty() {
                "No notebooks.".into()
            } else {
                all.into_iter()
                    .map(|(_, p)| p)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        "list_templates" => {
            let all = v.agent_templates()?;
            Ok(if all.is_empty() {
                "No templates.".into()
            } else {
                all.iter()
                    .map(|(t, m)| format!("- {t} (id: {})", m.id))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        "list_tags" => {
            let hidden = v.hidden_only_tags()?;
            Ok(v.tags()
                .into_iter()
                .filter(|t| !hidden.contains(&t.name))
                .map(|t| format!("#{}", t.name))
                .collect::<Vec<_>>()
                .join(" "))
        }
        other => Err(Error::Invalid(format!("unknown tool `{other}`"))),
    }
}
