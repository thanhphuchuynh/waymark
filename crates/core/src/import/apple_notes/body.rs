//! Note body (gzipped protobuf) → Markdown.
use std::collections::HashMap;
use std::io::Read;

use flate2::read::GzDecoder;
use prost::Message;

use super::proto::{AttributeRun, NoteStoreProto, ParagraphStyle};
use crate::import::folder::is_tag_char;
use crate::import::{AttachmentKind, ImportAttachment};
use crate::{Error, Result};

const TITLE: i32 = 0;
const HEADING: i32 = 1;
const SUBHEADING: i32 = 2;
const MONOSPACED: i32 = 4;
const DOTTED: i32 = 100;
const DASHED: i32 = 101;
const NUMBERED: i32 = 102;
const CHECKLIST: i32 = 103;
/// U+FFFC: where an attachment sits in the text.
const OBJECT: char = '\u{FFFC}';

type Piece<'a> = (&'a str, &'a AttributeRun);

struct Line<'a> {
    style: Option<&'a ParagraphStyle>,
    pieces: Vec<Piece<'a>>,
}

impl Line<'_> {
    fn raw(&self) -> String {
        self.pieces.iter().map(|p| p.0).collect()
    }
}

fn decode(gz: &[u8]) -> Result<(String, Vec<AttributeRun>)> {
    let mut raw = Vec::new();
    GzDecoder::new(gz).read_to_end(&mut raw)?;
    let proto =
        NoteStoreProto::decode(raw.as_slice()).map_err(|e| Error::Invalid(e.to_string()))?;
    let note = proto
        .document
        .and_then(|d| d.note)
        .ok_or_else(|| Error::Invalid("no note text".into()))?;
    let text = note
        .note_text
        .ok_or_else(|| Error::Invalid("no note text".into()))?;
    Ok((text, note.attribute_run))
}

fn title_of(first_line: &str) -> String {
    first_line.replace(OBJECT, "").trim().into()
}

/// The title `to_markdown` gives: the first line's text.
pub fn title(gz: &[u8]) -> Result<String> {
    let (text, _) = decode(gz)?;
    Ok(title_of(text.split('\n').next().unwrap_or("")))
}

/// `(title, body, tags, attachments)` from a gzipped `NoteStoreProto`. `titles` maps note
/// UUIDs to titles, for note links.
pub fn to_markdown(
    gz: &[u8],
    titles: &HashMap<String, String>,
) -> Result<(String, String, Vec<String>, Vec<ImportAttachment>)> {
    let (text, runs) = decode(gz)?;
    let plain = AttributeRun::default();
    let lines = lines(&pieces(&text, &runs, &plain));
    let mut atts = Vec::new();
    let mut tags = Vec::new();
    for l in &lines {
        if style_type(l) != Some(MONOSPACED) {
            collect_tags(&l.raw(), &mut tags);
        }
    }
    let Some((first, rest)) = lines.split_first() else {
        return Ok((String::new(), String::new(), tags, atts));
    };

    let mut out: Vec<String> = Vec::new();
    // Attachments on the title line go at the top of the body.
    let mut objects = String::new();
    for (t, run) in &first.pieces {
        for _ in t.matches(OBJECT) {
            objects.push_str(&attach(run, &mut atts));
        }
    }
    if !objects.is_empty() {
        out.push(objects);
    }
    let mut code: Vec<String> = Vec::new();
    // Marker width of the latest list item at each indent level.
    let mut widths: Vec<usize> = Vec::new();
    let mut after_block = false;
    for line in rest {
        let st = style_type(line);
        if st == Some(MONOSPACED) {
            code.push(
                line.pieces
                    .iter()
                    .map(|(t, run)| text_of(t, run, &mut atts, false))
                    .collect(),
            );
            continue;
        }
        if !code.is_empty() {
            out.push(fence(&code));
            code.clear();
            after_block = false;
        }
        let style = line.style;
        let indent = style.and_then(|s| s.indent_amount).unwrap_or(0).max(0) as usize;
        let quote = style.and_then(|s| s.block_quote).unwrap_or(0) != 0;
        let marker = match st {
            Some(DOTTED | DASHED) => "- ",
            Some(NUMBERED) => "1. ",
            Some(CHECKLIST) => {
                let done = style
                    .and_then(|s| s.checklist.as_ref())
                    .and_then(|c| c.done)
                    .unwrap_or(0);
                if done != 0 { "- [x] " } else { "- [ ] " }
            }
            Some(TITLE) => "# ",
            Some(HEADING) => "## ",
            Some(SUBHEADING) => "### ",
            _ => "",
        };
        let content = escape_line_start(inline(&line.pieces, titles, &mut atts));
        let mut s = String::new();
        if quote {
            s.push_str("> ");
        }
        if marker.starts_with(['-', '1']) {
            // A child sits under its parent's text, so nesting under `1. ` takes 3 spaces.
            widths.resize(widths.len().max(indent), 2);
            s.push_str(&" ".repeat(widths[..indent].iter().sum()));
            widths.truncate(indent);
            widths.push(if st == Some(NUMBERED) { 3 } else { 2 });
        } else {
            widths.clear();
            // A plain line right after a list item or quote would join it.
            if marker.is_empty() && !quote && after_block && !content.is_empty() {
                out.push(String::new());
            }
        }
        after_block = quote || !widths.is_empty();
        s.push_str(marker);
        s.push_str(&content);
        out.push(s);
    }
    if !code.is_empty() {
        out.push(fence(&code));
    }
    let body = out.join("\n").trim_matches('\n').to_string();
    Ok((title_of(&first.raw()), body, tags, atts))
}

/// `text` cut by the runs' UTF-16 lengths; text past the last run is unformatted.
fn pieces<'a>(text: &'a str, runs: &'a [AttributeRun], plain: &'a AttributeRun) -> Vec<Piece<'a>> {
    let mut out = Vec::new();
    let mut rest = text;
    for run in runs {
        let mut units = run.length.unwrap_or(0).max(0) as usize;
        let end = rest
            .char_indices()
            .find_map(|(i, c)| {
                if units == 0 {
                    return Some(i);
                }
                units = units.saturating_sub(c.len_utf16());
                None
            })
            .unwrap_or(rest.len());
        out.push((&rest[..end], run));
        rest = &rest[end..];
    }
    if !rest.is_empty() {
        out.push((rest, plain));
    }
    out
}

/// Splits at newlines. A line's paragraph style is its first character's (its newline's
/// when empty).
fn lines<'a>(pieces: &[Piece<'a>]) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let mut cur = Line {
        style: None,
        pieces: Vec::new(),
    };
    let mut styled = false;
    for &(text, run) in pieces {
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                if !styled {
                    cur.style = run.paragraph_style.as_ref();
                }
                lines.push(std::mem::replace(
                    &mut cur,
                    Line {
                        style: None,
                        pieces: Vec::new(),
                    },
                ));
                styled = false;
            }
            if !part.is_empty() {
                if !styled {
                    cur.style = run.paragraph_style.as_ref();
                    styled = true;
                }
                cur.pieces.push((part, run));
            }
        }
    }
    if !cur.pieces.is_empty() {
        lines.push(cur);
    }
    lines
}

fn style_type(line: &Line) -> Option<i32> {
    line.style.and_then(|s| s.style_type)
}

fn collect_tags(text: &str, tags: &mut Vec<String>) {
    let mut prev = ' ';
    for (i, c) in text.char_indices() {
        if c == '#' && prev.is_whitespace() {
            let tag: String = text[i + 1..]
                .chars()
                .take_while(|&c| is_tag_char(c))
                .collect();
            if tag.chars().any(char::is_alphabetic) && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        prev = c;
    }
}

/// The placeholder for an attachment run's U+FFFC; nothing when the run has no attachment.
fn attach(run: &AttributeRun, atts: &mut Vec<ImportAttachment>) -> String {
    let Some(info) = &run.attachment_info else {
        return String::new();
    };
    let n = atts.len();
    atts.push(ImportAttachment {
        kind: AttachmentKind::Unsupported(
            info.type_uti.clone().unwrap_or_else(|| "Attachment".into()),
        ),
        name: info.attachment_identifier.clone().unwrap_or_default(),
        path: None,
        bytes: None,
    });
    format!("{OBJECT}{n}{OBJECT}")
}

/// A piece's text, escaped when `escape`, with its U+FFFCs made placeholders.
fn text_of(text: &str, run: &AttributeRun, atts: &mut Vec<ImportAttachment>, esc: bool) -> String {
    let mut out = String::new();
    for (i, part) in text.split(OBJECT).enumerate() {
        if i > 0 {
            out.push_str(&attach(run, atts));
        }
        out.push_str(&if esc { escape(part) } else { part.into() });
    }
    out
}

fn escape(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        let intraword = |j: Option<usize>| {
            j.and_then(|j| chars.get(j))
                .is_some_and(|c| c.is_alphanumeric())
        };
        let special = match c {
            '\\' | '*' | '`' | '[' | ']' | '<' | '~' => true,
            // `snake_case` can't become emphasis.
            '_' => !(intraword(i.checked_sub(1)) && intraword(Some(i + 1))),
            _ => false,
        };
        if special {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Keeps a line from starting a heading, list, quote, rule or setext underline.
fn escape_line_start(mut s: String) -> String {
    let at = s.len() - s.trim_start_matches(' ').len();
    let rest = &s[at..];
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let hash = rest.starts_with('#') && !rest[1..].starts_with(is_tag_char);
    if hash || rest.starts_with(['>', '-', '+', '=']) {
        s.insert(at, '\\');
    } else if digits > 0 && rest[digits..].starts_with(['.', ')']) {
        s.insert(at + digits, '\\');
    }
    s
}

/// Runs with the same link become one link; inside, runs with the same style are joined.
fn inline(
    pieces: &[Piece],
    titles: &HashMap<String, String>,
    atts: &mut Vec<ImportAttachment>,
) -> String {
    fn link_of<'a>(p: &Piece<'a>) -> Option<&'a str> {
        p.1.link.as_deref().filter(|l| !l.is_empty())
    }
    let mut out = String::new();
    let mut i = 0;
    while i < pieces.len() {
        let link = link_of(&pieces[i]);
        let n = pieces[i..]
            .iter()
            .take_while(|p| link_of(p) == link)
            .count();
        let group = &pieces[i..i + n];
        i += n;
        let Some(url) = link else {
            out.push_str(&styled(group, atts));
            continue;
        };
        if let Some(id) = url.strip_prefix("applenotes:note/") {
            let id = id.split(['?', '#', '/']).next().unwrap_or(id);
            match titles.get(id).or_else(|| titles.get(&id.to_uppercase())) {
                Some(t) => out.push_str(&format!("[[{}]]", t.replace(['[', ']'], ""))),
                None => out.push_str(&styled(group, atts)),
            }
            continue;
        }
        let text = styled(group, atts);
        if text.trim().is_empty() {
            out.push_str(&text);
        } else if url.contains([' ', '(', ')']) {
            out.push_str(&format!("[{text}](<{url}>)"));
        } else {
            out.push_str(&format!("[{text}]({url})"));
        }
    }
    out
}

fn markers(run: &AttributeRun) -> (&'static str, bool) {
    let weight = match run.font_weight {
        Some(1) => "**",
        Some(2) => "*",
        Some(3) => "***",
        _ => "",
    };
    (weight, run.strikethrough.unwrap_or(0) != 0)
}

fn styled(pieces: &[Piece], atts: &mut Vec<ImportAttachment>) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < pieces.len() {
        let run = pieces[i].1;
        if run.attachment_info.is_some() {
            out.push_str(&text_of(pieces[i].0, run, atts, true));
            i += 1;
            continue;
        }
        let key = markers(run);
        let n = pieces[i..]
            .iter()
            .take_while(|p| p.1.attachment_info.is_none() && markers(p.1) == key)
            .count();
        let raw: String = pieces[i..i + n].iter().map(|p| p.0).collect();
        i += n;
        let (weight, strike) = key;
        let core = raw.trim();
        if core.is_empty() || (weight.is_empty() && !strike) {
            out.push_str(&text_of(&raw, run, atts, true));
            continue;
        }
        // Delimiters must touch the text: `** x **` isn't bold.
        let start = raw.len() - raw.trim_start().len();
        let s = if strike { "~~" } else { "" };
        out.push_str(&raw[..start]);
        out.push_str(&format!(
            "{s}{weight}{}{weight}{s}",
            text_of(core, run, atts, true)
        ));
        out.push_str(&raw[start + core.len()..]);
    }
    out
}

fn fence(lines: &[String]) -> String {
    let longest = lines
        .iter()
        .flat_map(|l| l.split(|c| c != '`'))
        .map(str::len)
        .max()
        .unwrap_or(0);
    let f = "`".repeat(longest.max(2) + 1);
    format!("{f}\n{}\n{f}", lines.join("\n"))
}
