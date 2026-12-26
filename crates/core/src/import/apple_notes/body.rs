//! Note body (gzipped protobuf) → Markdown.
use std::collections::HashMap;
use std::io::Read;

use flate2::read::GzDecoder;
use prost::Message;

use super::attachments::{HASHTAG, INLINE, Resolved};
use super::proto::{self, AttributeRun, NoteStoreProto, ParagraphStyle};
use crate::import::text::is_tag_char;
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
/// Around a table's Markdown while its line is built.
const BLOCK: char = '\u{0}';

/// What an attachment (identifier, UTI) becomes.
pub type Resolve<'a> = &'a mut dyn FnMut(&str, &str) -> Resolved;

/// What rendering a note gathers.
struct Cx<'a> {
    titles: &'a HashMap<String, String>,
    resolve: Resolve<'a>,
    atts: Vec<ImportAttachment>,
    tags: Vec<String>,
    /// In a table cell, where files can't go: their issues.
    cell_issues: Option<Vec<String>>,
}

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

fn is_inline(run: &AttributeRun) -> bool {
    run.attachment_info
        .as_ref()
        .and_then(|i| i.type_uti.as_deref())
        .is_some_and(|u| u.starts_with(INLINE))
}

/// The first line's text, with inline attachments as their text, and (when `others`) the
/// placeholders of its other attachments.
fn first_line(line: &Line, cx: &mut Cx, others: bool) -> (String, String) {
    let (mut title, mut objects) = (String::new(), String::new());
    for (t, run) in &line.pieces {
        for (i, part) in t.split(OBJECT).enumerate() {
            if i > 0 && is_inline(run) {
                title.push_str(&attach(run, cx, false));
            } else if i > 0 && others {
                objects.push_str(&attach(run, cx, false));
            }
            title.push_str(part);
        }
    }
    (title.trim().into(), objects)
}

/// The title `to_markdown` gives: the first line's text. Only inline attachments are resolved.
pub fn title(gz: &[u8], resolve: Resolve) -> Result<String> {
    let (text, runs) = decode(gz)?;
    let plain = AttributeRun::default();
    let lines = lines(&pieces(&text, &runs, &plain));
    let titles = HashMap::new();
    let mut cx = Cx {
        titles: &titles,
        resolve,
        atts: Vec::new(),
        tags: Vec::new(),
        cell_issues: None,
    };
    Ok(lines
        .first()
        .map(|l| first_line(l, &mut cx, false).0)
        .unwrap_or_default())
}

/// A table cell's lines, as inline Markdown. Note links stay text; a file becomes its name,
/// with an issue in `issues`; hashtags go to `tags`.
pub fn cell_lines(
    note: &proto::Note,
    resolve: Resolve,
    tags: &mut Vec<String>,
    issues: &mut Vec<String>,
) -> Vec<String> {
    let plain = AttributeRun::default();
    let text = note.note_text.as_deref().unwrap_or("");
    let titles = HashMap::new();
    let mut cx = Cx {
        titles: &titles,
        resolve,
        atts: Vec::new(),
        tags: std::mem::take(tags),
        cell_issues: Some(std::mem::take(issues)),
    };
    let out = lines(&pieces(text, &note.attribute_run, &plain))
        .iter()
        .map(|l| escape_line_start(inline(&l.pieces, &mut cx)))
        .collect();
    *tags = cx.tags;
    *issues = cx.cell_issues.unwrap_or_default();
    out
}

/// Adds a rendered line to `out`. A table in it (between `BLOCK`s) gets lines of its own
/// with a blank line on each side; `gap` asks for the blank line after it.
fn push(out: &mut Vec<String>, s: String, gap: &mut bool) {
    if !s.contains(BLOCK) {
        if *gap && !s.is_empty() {
            out.push(String::new());
        }
        *gap = false;
        out.push(s);
        return;
    }
    for (i, part) in s.split(BLOCK).enumerate() {
        if i % 2 == 0 {
            if !part.trim().is_empty() {
                push(out, part.into(), gap);
            }
        } else if !part.is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            out.push(part.into());
            *gap = true;
        }
    }
}

/// `(title, body, tags, attachments)` from a gzipped `NoteStoreProto`. `titles` maps note
/// UUIDs to titles, for note links; `resolve` says what each attachment becomes.
pub fn to_markdown(
    gz: &[u8],
    titles: &HashMap<String, String>,
    resolve: Resolve,
) -> Result<(String, String, Vec<String>, Vec<ImportAttachment>)> {
    let (text, runs) = decode(gz)?;
    let plain = AttributeRun::default();
    let lines = lines(&pieces(&text, &runs, &plain));
    let mut cx = Cx {
        titles,
        resolve,
        atts: Vec::new(),
        tags: Vec::new(),
        cell_issues: None,
    };
    for l in &lines {
        if style_type(l) != Some(MONOSPACED) {
            collect_tags(&l.raw(), &mut cx.tags);
        }
    }
    let Some((first, rest)) = lines.split_first() else {
        return Ok((String::new(), String::new(), cx.tags, cx.atts));
    };

    let mut out: Vec<String> = Vec::new();
    let mut gap = false;
    // Attachments on the title line go at the top of the body.
    let (title, objects) = first_line(first, &mut cx, true);
    if !objects.is_empty() {
        push(&mut out, objects, &mut gap);
    }
    let mut code: Vec<String> = Vec::new();
    // Marker width of the latest list item at each indent level.
    let mut widths: Vec<usize> = Vec::new();
    let mut after_block = false;
    for line in rest {
        let st = style_type(line);
        if st == Some(MONOSPACED) {
            let s: String = line
                .pieces
                .iter()
                .map(|(t, run)| text_of(t, run, &mut cx, false))
                .collect();
            code.push(s.replace(BLOCK, "\n"));
            continue;
        }
        if !code.is_empty() {
            push(&mut out, fence(&code), &mut gap);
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
        let content = escape_line_start(inline(&line.pieces, &mut cx));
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
        push(&mut out, s, &mut gap);
    }
    if !code.is_empty() {
        push(&mut out, fence(&code), &mut gap);
    }
    let body = out.join("\n").trim_matches('\n').to_string();
    Ok((title, body, cx.tags, cx.atts))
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

/// What an attachment run's U+FFFC becomes: placeholders (one per file, a line each), its
/// text (escaped when `esc`), or a table between `BLOCK`s. Nothing without an attachment.
fn attach(run: &AttributeRun, cx: &mut Cx, esc: bool) -> String {
    let Some(info) = &run.attachment_info else {
        return String::new();
    };
    let id = info.attachment_identifier.as_deref().unwrap_or("");
    let uti = info.type_uti.as_deref().unwrap_or("");
    match (cx.resolve)(id, uti) {
        Resolved::Text(t) => {
            if uti == HASHTAG {
                collect_tags(&t, &mut cx.tags);
            }
            if esc { escape(&t) } else { t }
        }
        Resolved::Block { md, issues, tags } => {
            for t in tags {
                if !cx.tags.contains(&t) {
                    cx.tags.push(t);
                }
            }
            match &mut cx.cell_issues {
                // The scan's resolver reports a note-level table's issues.
                None => format!("{BLOCK}{md}{BLOCK}"),
                Some(sink) => {
                    sink.extend(issues);
                    md.replace('\n', " ")
                }
            }
        }
        Resolved::Files(files) if cx.cell_issues.is_some() => {
            let sink = cx.cell_issues.as_mut().unwrap();
            let mut names = Vec::new();
            for f in files {
                let what = match &f.kind {
                    AttachmentKind::Link(url) => {
                        let text = if f.name.is_empty() { url } else { &f.name };
                        names.push(format!("[{}](<{url}>)", escape(text)));
                        continue;
                    }
                    AttachmentKind::Image => "Image",
                    AttachmentKind::Audio => "Recording",
                    AttachmentKind::Unsupported(what) => what,
                    AttachmentKind::Stored(..) => "File", // no scan makes one
                };
                sink.push(format!("{what} in a table not imported: {}", f.name));
                names.push(escape(&f.name));
            }
            names.join(" ")
        }
        Resolved::Files(files) => {
            let mut refs = Vec::new();
            for f in files {
                refs.push(format!("{OBJECT}{}{OBJECT}", cx.atts.len()));
                cx.atts.push(f);
            }
            refs.join("\n")
        }
    }
}

/// A piece's text, escaped when `escape`, with its U+FFFCs resolved.
fn text_of(text: &str, run: &AttributeRun, cx: &mut Cx, esc: bool) -> String {
    let mut out = String::new();
    for (i, part) in text.split(OBJECT).enumerate() {
        if i > 0 {
            out.push_str(&attach(run, cx, esc));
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
fn inline(pieces: &[Piece], cx: &mut Cx) -> String {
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
            out.push_str(&styled(group, cx));
            continue;
        };
        if let Some(id) = url.strip_prefix("applenotes:note/") {
            let id = id.split(['?', '#', '/']).next().unwrap_or(id);
            match cx
                .titles
                .get(id)
                .or_else(|| cx.titles.get(&id.to_uppercase()))
            {
                Some(t) => out.push_str(&format!("[[{}]]", t.replace(['[', ']'], ""))),
                None => out.push_str(&styled(group, cx)),
            }
            continue;
        }
        let text = styled(group, cx);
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

fn styled(pieces: &[Piece], cx: &mut Cx) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < pieces.len() {
        let run = pieces[i].1;
        if run.attachment_info.is_some() {
            out.push_str(&text_of(pieces[i].0, run, cx, true));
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
            out.push_str(&text_of(&raw, run, cx, true));
            continue;
        }
        // Delimiters must touch the text: `** x **` isn't bold.
        let start = raw.len() - raw.trim_start().len();
        let s = if strike { "~~" } else { "" };
        out.push_str(&raw[..start]);
        out.push_str(&format!(
            "{s}{weight}{}{weight}{s}",
            text_of(core, run, cx, true)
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
